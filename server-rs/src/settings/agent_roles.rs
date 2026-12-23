//! Claude Code's roles (sub-agents): .claude/agents/<name>.md, a Markdown file whose frontmatter names the role and says
//! what it is for. Read for the external runs' folder and for a trigger's project (a trigger may run as a role, --agent)
//! (server/agent-roles.ts).

use std::fs;
use std::path::{Path, PathBuf};

use shared::automation::triggers::is_role_name;

use crate::base::text;
use shared::types::AgentRole;

const MAX_FILE: u64 = 64 * 1024;
const MAX_ROLES: usize = 200;

/// JavaScript's `\s`.
fn is_space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

/// What JavaScript's `.` does not take.
fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `replace(/^["']|["']$/g, '')`: one quote off each end.
fn unquoted(text: &str) -> &str {
    let text = text.strip_prefix(['"', '\'']).unwrap_or(text);
    text.strip_suffix(['"', '\'']).unwrap_or(text)
}

/// A frontmatter value: quotes taken off, a list ("[a, b]" or "- a" lines) joined with ", ".
fn front_value(value: &str, items: &[String]) -> String {
    let text = text::trim(value);
    if text.is_empty() && !items.is_empty() {
        return items.join(", ");
    }
    let between = |open: char, close: char| text.strip_prefix(open)?.strip_suffix(close).filter(|inner| !inner.contains(is_line_end));
    if let Some(list) = between('[', ']') {
        return list.split(',').map(|item| unquoted(text::trim(item))).filter(|item| !item.is_empty()).collect::<Vec<_>>().join(", ");
    }
    between('"', '"').or_else(|| between('\'', '\'')).unwrap_or(text).to_owned()
}

/// The text between the two "---" lines a role starts with, and what follows the closing dashes.
fn frontmatter(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix("---")?;
    let rest = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n'))?;
    let (front, after) = rest.split_once("\n---")?;
    Some((front.strip_suffix('\r').unwrap_or(front), after))
}

/// `key: value`, the key starting with a letter.
fn pair(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    let named = key.starts_with(|c: char| c.is_ascii_alphabetic()) && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    let value = value.trim_start_matches(is_space);
    (named && !value.contains(is_line_end)).then_some((key, value))
}

/// An indented "- item" line.
fn item(line: &str) -> Option<&str> {
    let indented = line.trim_start_matches(is_space);
    let after = indented.strip_prefix('-').filter(|_| indented.len() < line.len())?;
    let item = after.trim_start_matches(is_space);
    (item.len() < after.len() && !item.contains(is_line_end)).then_some(item)
}

struct Field {
    key: String,
    value: String,
    items: Vec<String>,
}

/// A role (<name>.md): its frontmatter, simple "key: value" lines; None without one.
pub fn parse_role(text: &str, file_name: &str) -> Option<AgentRole> {
    let (front, _) = frontmatter(text.strip_prefix('\u{feff}').unwrap_or(text))?;
    let mut fields: Vec<Field> = Vec::new();
    for line in front.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)) {
        if let Some((key, value)) = pair(line) {
            fields.push(Field { key: key.to_ascii_lowercase(), value: value.to_owned(), items: Vec::new() });
            continue;
        }
        let Some(last) = fields.last_mut() else { continue };
        if let Some(item) = item(line) {
            last.items.push(unquoted(text::trim(item)).to_owned());
        } else if line.starts_with(is_space) && !text::trim(line).is_empty() {
            // a folded value ("description: >" then indented lines) goes on
            let so_far = match last.value.strip_prefix(['>', '|']) {
                Some("" | "-") => "",
                _ => &last.value,
            };
            last.value = text::trim(&format!("{so_far} {}", text::trim(line))).to_owned();
        }
    }
    let field = |key: &str, max: i64| {
        let found = fields.iter().rev().find(|field| field.key == key);
        found.map(|field| text::slice(&front_value(&field.value, &field.items), 0, Some(max))).unwrap_or_default()
    };
    let name = Some(field("name", 80)).filter(|name| !name.is_empty());
    let stem = match file_name.len().checked_sub(3) {
        Some(at) if file_name.as_bytes()[at..].eq_ignore_ascii_case(b".md") => &file_name[..at],
        _ => file_name,
    };
    Some(AgentRole { name: name.unwrap_or_else(|| stem.to_owned()), description: field("description", 1000), model: field("model", 80) })
}

/// The role files of a folder, by name; none when it does not exist.
fn role_files(folder: &Path) -> Vec<(String, PathBuf)> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<(String, PathBuf)> =
        entries.filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path()))).filter(|(name, _)| name.strip_suffix(".md").is_some_and(is_role_name)).collect();
    files.sort();
    files
}

/// The text of a role file; None for what is no file, too big, or gone meanwhile.
fn role_source(file: &Path) -> Option<String> {
    fs::metadata(file).ok().filter(|info| info.is_file() && info.len() <= MAX_FILE)?;
    Some(String::from_utf8_lossy(&fs::read(file).ok()?).into_owned())
}

/// The roles of one .claude/agents folder, by name.
pub fn read_roles(folder: &Path) -> Vec<AgentRole> {
    let files = role_files(folder).into_iter().take(MAX_ROLES);
    files.filter_map(|(name, file)| parse_role(&role_source(&file)?, &name)).filter(|role| is_role_name(&role.name)).collect()
}

fn folders(cwd: &Path, home: &Path) -> [PathBuf; 2] {
    [cwd, home].map(|base| base.join(".claude").join("agents"))
}

/// The roles a session of `cwd` can run as: the project's, then the user's (~/.claude/agents) not shadowed by them.
pub fn roles_for(cwd: &Path, home: &Path) -> Vec<AgentRole> {
    let [own, user] = folders(cwd, home).map(|folder| read_roles(&folder));
    let others: Vec<AgentRole> = user.into_iter().filter(|role| !own.iter().any(|mine| mine.name == role.name)).collect();
    own.into_iter().chain(others).collect()
}

/// A role's instructions, its file without the frontmatter, for an agent other than Claude Code (no --agent there): the
/// project's role of that name, else the user's; "" when there is none.
pub fn role_text(cwd: &Path, name: &str, home: &Path) -> String {
    for (file_name, file) in folders(cwd, home).iter().flat_map(|folder| role_files(folder)) {
        let Some(source) = role_source(&file) else { continue };
        let source = source.strip_prefix('\u{feff}').unwrap_or(&source);
        if parse_role(source, &file_name).is_some_and(|role| role.name == name) {
            let body = frontmatter(source).map_or(source, |(_, after)| after.split_once('\n').map_or("", |(_, body)| body));
            return text::trim(body).to_owned();
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use serde_json::json;

    use super::*;

    fn role(text: &str, file: &str) -> Option<(String, String, String)> {
        parse_role(text, file).map(|role| (role.name, role.description, role.model))
    }

    fn said(name: &str, description: &str, model: &str) -> Option<(String, String, String)> {
        Some((name.into(), description.into(), model.into()))
    }

    /// reads a role from its frontmatter
    #[test]
    fn reads_a_role_from_its_frontmatter() {
        let text = "---\nname: code-reviewer\ndescription: \"Reads a diff and says what is wrong.\"\nmodel: sonnet\ntools: [Read, Grep]\nauthority:\n  - read\n  - comment\n---\n\nYou review code.\n";
        let read = parse_role(text, "code-reviewer.md").unwrap();
        assert_eq!(serde_json::to_value(read).unwrap(), json!({ "name": "code-reviewer", "description": "Reads a diff and says what is wrong.", "model": "sonnet" }));
        assert_eq!(parse_role("no frontmatter", "x.md"), None);
        assert_eq!(role("---\ndescription: >\n  Two lines\n  folded.\n---\n", "planner.md"), said("planner", "Two lines folded.", ""));
    }

    // every expected value here was printed by node
    #[test]
    fn reads_values_as_the_old_server_does() {
        assert_eq!(role("\u{feff}---\r\nName: 'QA'\r\nDescription:\r\n  - \"a\"\r\n  - b\r\nmodel: [x, \"y\", ]\r\n---\r\n", "f.MD"), said("QA", "a, b", "x, y"));
        assert_eq!(role("---\nname:\ndescription: \"open\n---", "f.md"), said("f", "\"open", ""));
        assert_eq!(role("---\nname: a\nname: b\ndescription: |-\n  one\n---", "f.md"), said("b", "one", ""));
        assert_eq!(role("---\n  - lost\n  folded\nmodel: m\n---", "f.MD"), said("f", "", "m"));
        assert_eq!(role("---\n---", "f.md"), None);
        assert_eq!(role("---\n\n---", "f.md"), said("f", "", ""));
        assert_eq!(role(" ---\nname: a\n---", "f.md"), None);
        let long = format!("---\nname: {}\n---", "é".repeat(90));
        assert_eq!(parse_role(&long, "f.md").unwrap().name.chars().count(), 80);
    }

    fn write(folder: &Path, name: &str, text: &str) {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join(name), text).unwrap();
    }

    #[test]
    fn gives_the_roles_of_the_project_then_the_users() {
        let base = tempfile::tempdir().unwrap();
        let (project, home) = (base.path().join("project"), base.path().join("home"));
        let (own, user) = (project.join(".claude/agents"), home.join(".claude/agents"));
        write(&own, "b.md", "---\nname: shared\ndescription: project\n---\nDo the project.\n");
        write(&own, "a.md", "---\nname: first\n---\n");
        write(&own, "no-front.md", "nothing");
        write(&own, "bad name.md", "---\nname: hidden\n---\n");
        write(&own, "c.md", "---\nname: not a name\n---\n");
        write(&own, "big.md", &format!("---\nname: big\n---\n{}", "x".repeat(64 * 1024)));
        write(&own, "notes.txt", "---\nname: text\n---\n");
        fs::create_dir(own.join("folder.md")).unwrap();
        write(&user, "a.md", "---\nname: shared\ndescription: user\n---\nDo the user's.\n");
        write(&user, "z.md", "---\nname: mine\n---\n\n  Do mine.  \n");
        let roles = roles_for(&project, &home);
        let seen: Vec<_> = roles.iter().map(|role| (role.name.as_str(), role.description.as_str())).collect();
        assert_eq!(seen, [("first", ""), ("shared", "project"), ("mine", "")]);
        assert_eq!(role_text(&project, "shared", &home), "Do the project.");
        assert_eq!(role_text(&project, "mine", &home), "Do mine.");
        assert_eq!(role_text(&project, "big", &home), "");
        assert_eq!(role_text(&project, "nobody", &home), "");
        assert!(read_roles(&base.path().join("nowhere")).is_empty());
    }
}
