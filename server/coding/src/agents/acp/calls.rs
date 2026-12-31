//! What a tool call of an agent says of itself: its tool under Claude's name, its command, its files, its output.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use agent_client_protocol_schema::v1::{Content, ContentBlock, ToolCallContent, ToolCallUpdateFields, ToolKind};
use serde_json::Value;

use crate::base::json::{Json, as_json};
use crate::base::{config, text};
use crate::files::guard::paths::is_within;

/// Claude's tool for a call of this kind.
pub fn tool_of_kind(kind: ToolKind) -> Option<&'static str> {
    match kind {
        ToolKind::Execute => Some("Bash"),
        ToolKind::Read => Some("Read"),
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move => Some("Edit"),
        ToolKind::Search => Some("Grep"),
        ToolKind::Fetch => Some("WebFetch"),
        _ => None,
    }
}

/// Whether a call of this kind changes files.
pub fn writes(kind: ToolKind) -> bool {
    matches!(kind, ToolKind::Edit | ToolKind::Delete | ToolKind::Move)
}

/// A command codex-acp gives through a shell (`/bin/zsh -lc '…'`) as it was typed.
pub fn unwrap_shell(command: &str) -> String {
    let typed = ["/bin/zsh -lc ", "/bin/bash -lc ", "/bin/sh -lc "].iter().find_map(|shell| command.strip_prefix(shell));
    let quoted = typed.and_then(|typed| {
        let quote = typed.chars().next().filter(|&quote| quote == '\'' || quote == '"')?;
        Some((quote, typed.strip_prefix(quote)?.strip_suffix(quote)?))
    });
    match quoted {
        None => command.to_owned(),
        Some(('\'', inside)) => inside.to_owned(),
        // between double quotes, a backslash before one of these is the shell's
        Some((_, inside)) => {
            let mut said = String::with_capacity(inside.len());
            let mut chars = inside.chars().peekable();
            while let Some(c) = chars.next() {
                let escapes = c == '\\' && chars.peek().is_some_and(|&next| "\\\"$`".contains(next));
                said.extend(if escapes { chars.next() } else { Some(c) });
            }
            said
        }
    }
}

fn raw(raw_input: Option<&Value>) -> &Json {
    as_json(raw_input.unwrap_or(&Value::Null))
}

fn member<'a>(object: &'a Json, name: &str) -> &'a str {
    object.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// Whether a call's raw input carries a command (codex-acp's `command`, agy's `CommandLine`): a shell call, never an MCP one.
fn carries_command(raw: &Json) -> bool {
    raw.contains_key("command") || raw.contains_key("CommandLine")
}

/// The names a raw input gives an MCP call's server, tool and arguments: codex-acp's, else agy's (its `call_mcp_tool`).
fn mcp_members(raw: &Json) -> Option<[&'static str; 3]> {
    [["server", "tool", "arguments"], ["ServerName", "ToolName", "Arguments"]].into_iter().find(|[server, ..]| !member(raw, server).is_empty())
}

/// Whether a call is an MCP tool's by its raw input (codex-acp's {server, tool, arguments} or agy's), of whatever server.
pub fn is_mcp_call(raw_input: Option<&Value>) -> bool {
    let raw = raw(raw_input);
    mcp_members(raw).is_some() && !carries_command(raw)
}

/// `^[\w.-]+$`
fn is_mcp_word(word: &str) -> bool {
    !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

const SEPARATORS: [&str; 5] = [": ", ":", ".", "__", "/"];

/// The MCP tool a call runs, named as under Claude (mcp__<server>__<tool>), or None; only ever a server Snowkite gave the
/// session (`servers`), never a call that carries a command, and never a call of a kind that reads, writes, deletes, moves
/// or fetches (OpenCode titles a write with its file: `open-space/set_pending` would pass for the tool). codex-acp gives it
/// in its raw input ({server, tool, arguments}, of kind execute: fixtures/acp-codex-key-files.jsonl) and titles it
/// "<server>: <tool>", agy too ({ServerName, ToolName, Arguments}, titled "MCP Tool <tool>"); for a call of kind other or none, a title in Claude's form, or a title or name that starts with one of
/// the servers ("<server>: <tool>", "<server>.<tool>", "<server>__<tool>", "mcp_<server>_<tool>", and for a call of kind
/// other "<server>_<tool>" as OpenCode gives it), its dashes maybe turned into underscores.
pub fn mcp_tool_name(call: &ToolCallUpdateFields, servers: &[impl AsRef<str>]) -> Option<String> {
    let raw = raw(call.raw_input.as_ref());
    // the kinds an MCP call comes as: codex-acp's {server, tool} input as execute, OpenCode's titled call as other, or none
    if carries_command(raw) || !matches!(call.kind, Some(ToolKind::Execute | ToolKind::Other) | None) {
        return None;
    }
    let mut servers: Vec<&str> = servers.iter().map(AsRef::as_ref).collect();
    if let Some([server, tool, _]) = mcp_members(raw) {
        let (server, tool) = (member(raw, server), member(raw, tool));
        return (servers.contains(&server) && is_mcp_word(tool)).then(|| format!("mcp__{server}__{tool}"));
    }
    if call.kind == Some(ToolKind::Execute) {
        return None;
    }
    let labels: Vec<&str> = [&call.title, &call.name].into_iter().flatten().map(|label| text::trim(label)).filter(|label| !label.is_empty()).collect();
    servers.sort_by_key(|server| Reverse(server.len()));
    let in_claudes_form = |label: &&str| {
        servers.iter().any(|server| label.strip_prefix("mcp__").and_then(|rest| rest.strip_prefix(server)).and_then(|rest| rest.strip_prefix("__")).is_some_and(is_mcp_word))
            && is_mcp_word(label)
    };
    if let Some(named) = labels.iter().find(|label| in_claudes_form(label)) {
        return Some((*named).to_owned());
    }
    for label in labels {
        for server in &servers {
            for spelled in [(*server).to_owned(), server.replace('-', "_")] {
                let mut starts: Vec<String> = SEPARATORS.iter().map(|separator| format!("{spelled}{separator}")).collect();
                starts.push(format!("mcp_{spelled}_"));
                if call.kind == Some(ToolKind::Other) {
                    starts.push(format!("{spelled}_"));
                }
                let tool = starts.iter().find_map(|start| label.strip_prefix(start.as_str())).map(text::trim).unwrap_or_default();
                if is_mcp_word(tool) {
                    return Some(format!("mcp__{server}__{tool}"));
                }
            }
        }
    }
    None
}

/// What an MCP call was given: codex-acp's `arguments` or agy's, else the raw input as it is.
pub fn mcp_arguments(raw_input: Option<&Value>) -> Value {
    let raw = raw(raw_input);
    let arguments = mcp_members(raw).and_then(|[.., arguments]| raw.get(arguments));
    Value::Object(arguments.map_or_else(|| raw.clone(), |arguments| as_json(arguments).clone()))
}

/// The files of a call: where it says it is, and what its diffs change.
pub fn call_paths(call: &ToolCallUpdateFields) -> Vec<String> {
    let located = call.locations.iter().flatten().map(|location| &location.path);
    let changed = call.content.iter().flatten().filter_map(|each| match each {
        ToolCallContent::Diff(diff) => Some(&diff.path),
        _ => None,
    });
    let mut paths: Vec<String> = Vec::new();
    for path in located.chain(changed).map(|path| path.to_string_lossy().into_owned()) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// `file`, from `cwd`, as a path inside it; None when it is not inside, or is `cwd` itself. Links are not followed.
pub(super) fn relative_inside(cwd: &Path, file: &str) -> Option<String> {
    let cwd = config::resolve(&cwd.to_string_lossy());
    let file = config::resolve(&cwd.join(file).to_string_lossy());
    let relative: PathBuf = file.components().skip(cwd.components().count()).collect();
    let inside = is_within(&cwd, &file) && !relative.as_os_str().is_empty();
    Some(relative.to_string_lossy().into_owned()).filter(|relative| inside && !relative.starts_with(".."))
}

pub fn inside_folder(cwd: &Path, file: &str) -> bool {
    relative_inside(cwd, file).is_some()
}

/// The command of a call's raw input, its words put back together.
pub(super) fn command_of(raw_input: Option<&Value>) -> String {
    match raw(raw_input).get("command") {
        Some(Value::Array(words)) => words.iter().map(|word| word.as_str().unwrap_or_default()).collect::<Vec<_>>().join(" "),
        command => command.and_then(Value::as_str).unwrap_or_default().to_owned(),
    }
}

/// A call's output: its text content (agy), else what its terminal printed (codex-acp), else its raw output's text.
pub(super) fn output_of(call: &ToolCallUpdateFields, terminal: &str) -> String {
    let said: Vec<&str> = call
        .content
        .iter()
        .flatten()
        .filter_map(|each| match each {
            ToolCallContent::Content(Content { content: ContentBlock::Text(said), .. }) => Some(&*said.text),
            _ => None,
        })
        .collect();
    let said = said.join("\n");
    if !said.is_empty() {
        return said;
    }
    if !terminal.is_empty() {
        return terminal.to_owned();
    }
    let output = call.raw_output.as_ref().unwrap_or(&Value::Null);
    if let Some(output) = output.as_str() {
        return output.to_owned();
    }
    let output = as_json(output);
    if !member(output, "output").is_empty() {
        return member(output, "output").to_owned();
    }
    ["stdout", "stderr"].iter().map(|name| member(output, name)).filter(|said| !said.is_empty()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SERVERS: [&str; 2] = ["open-space", "playwright"];

    fn call(value: Value) -> ToolCallUpdateFields {
        serde_json::from_value(value).expect("the fields of a call")
    }

    fn named(value: Value) -> Option<String> {
        mcp_tool_name(&call(value), &SERVERS)
    }

    fn some(name: &str) -> Option<String> {
        Some(name.to_owned())
    }

    /// knows inside from outside
    #[test]
    fn knows_inside_from_outside() {
        let work = Path::new("/work");
        assert!(inside_folder(work, "/work/a"));
        assert!(!inside_folder(work, "/work"));
        assert!(!inside_folder(work, "/workshop/a"));
        assert!(!inside_folder(work, "/work/../etc/passwd"));
        assert_eq!(relative_inside(work, "sub/./b.ts"), Some(Path::new("sub").join("b.ts").to_string_lossy().into_owned()));
        assert_eq!(relative_inside(work, "../b.ts"), None);
        // as today: a name that starts with two dots is taken for a way out
        assert!(!inside_folder(work, "/work/..env"));
    }

    /// names an MCP call as Claude does: from codex-acp's raw input, a title in that form, or a server of the session
    #[test]
    fn names_an_mcp_call_as_claude_does() {
        // codex-acp's MCP call is of kind execute (fixtures/acp-codex-key-files.jsonl)
        let codex = call(json!({ "kind": "execute", "title": "node_repl: js", "rawInput": { "server": "node_repl", "tool": "js", "arguments": { "code": "1" } } }));
        assert_eq!(mcp_tool_name(&codex, &["open-space", "playwright", "node_repl"]), some("mcp__node_repl__js"));
        assert_eq!(mcp_tool_name(&codex, &SERVERS), None, "a server Snowkite did not give the session is not named as one");
        assert_eq!(mcp_arguments(codex.raw_input.as_ref()), json!({ "code": "1" }));
        assert!(is_mcp_call(codex.raw_input.as_ref()));
        assert_eq!(named(json!({ "title": "mcp__open-space__startup" })), some("mcp__open-space__startup"));
        assert_eq!(mcp_tool_name(&call(json!({ "title": "mcp__open-space__startup" })), &[""; 0]), None);
        assert_eq!(named(json!({ "title": "open-space: set_pending" })), some("mcp__open-space__set_pending"));
        assert_eq!(named(json!({ "title": "Running", "name": "open_space__finish_run" })), some("mcp__open-space__finish_run"));
        assert_eq!(named(json!({ "title": "playwright.browser_click" })), some("mcp__playwright__browser_click"));
        assert_eq!(named(json!({ "title": "mcp_playwright_browser_snapshot" })), some("mcp__playwright__browser_snapshot"));
        assert_eq!(named(json!({ "title": "ls", "name": "run_command", "rawInput": { "CommandLine": "ls" } })), None);
        assert_eq!(named(json!({ "title": "File ../office/trigger-keys.json", "name": "read_file" })), None);
    }

    /// names OpenCode's MCP call from its title <server>_<tool> and kind other, never a command
    #[test]
    fn names_opencodes_mcp_call_from_its_title() {
        // fixtures/acp-opencode-session.jsonl: kind other, title "open-space_set_pending", no server in the raw input
        assert_eq!(named(json!({ "kind": "other", "title": "open-space_set_pending", "rawInput": {} })), some("mcp__open-space__set_pending"));
        assert_eq!(named(json!({ "kind": "other", "title": "playwright_browser_click", "rawInput": { "pending": "x" } })), some("mcp__playwright__browser_click"));
        assert_eq!(mcp_tool_name(&call(json!({ "kind": "other", "title": "open-space_set_pending" })), &["playwright"]), None, "a server Snowkite did not give");
        assert_eq!(named(json!({ "kind": "execute", "title": "open-space_set_pending", "rawInput": { "command": "open-space_set_pending" } })), None);
        assert_eq!(named(json!({ "kind": "execute", "title": "open-space_set_pending" })), None);
        assert_eq!(named(json!({ "kind": "other", "title": "open-space_set_pending", "rawInput": { "command": "rm -rf ~" } })), None);
        assert_eq!(named(json!({ "kind": "read", "title": "open-space_notes.txt" })), None, "only a call of kind other");
        assert_eq!(named(json!({ "kind": "other", "title": "open-space_" })), None);
        // a call with no kind is not a call of kind other
        assert_eq!(named(json!({ "title": "open-space_set_pending" })), None);
    }

    /// never names a shell command as an MCP tool, whatever its title says
    #[test]
    fn never_names_a_shell_command_as_an_mcp_tool() {
        // codex-acp and agy title a command with the command itself
        assert_eq!(
            named(json!({ "kind": "execute", "title": "open-space/set_pending", "rawInput": { "command": "/bin/zsh -lc 'open-space/set_pending'", "cwd": "/work" } })),
            None
        );
        assert_eq!(named(json!({ "kind": "execute", "name": "run_command", "title": "open-space/set_pending", "rawInput": { "CommandLine": "open-space/set_pending" } })), None);
        assert_eq!(named(json!({ "kind": "execute", "title": "mcp__open-space__set_pending" })), None);
        assert_eq!(named(json!({ "title": "open-space.set_pending", "rawInput": { "command": "open-space.set_pending" } })), None);
        assert_eq!(named(json!({ "kind": "execute", "title": "x", "rawInput": { "server": "open-space", "tool": "set_pending", "command": "rm -rf ~" } })), None);
        let codex = json!({ "kind": "other", "title": "open-space: set_pending", "rawInput": { "server": "open-space", "tool": "set_pending", "arguments": {} } });
        assert_eq!(named(codex), some("mcp__open-space__set_pending"));
    }

    /// names an MCP call of agy 1.5.30 by the server and the tool of its input, as it asks for it
    #[test]
    fn names_an_mcp_call_of_agy() {
        let asked = |server: &str, more: Value| {
            let mut input = json!({ "ServerName": server, "ToolName": "save_memory", "Arguments": { "name": "stop" } });
            input.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
            json!({ "kind": "execute", "name": "call_mcp_tool", "title": "MCP Tool save_memory", "rawInput": input })
        };
        assert_eq!(named(asked("open-space", json!({}))), some("mcp__open-space__save_memory"));
        assert_eq!(mcp_arguments(call(asked("open-space", json!({}))).raw_input.as_ref()), json!({ "name": "stop" }));
        assert_eq!(named(asked("theirs", json!({}))), None, "a server Snowkite did not give");
        assert_eq!(named(asked("open-space", json!({ "CommandLine": "rm -rf ~" }))), None);
    }

    /// never names a file call as an MCP tool, whatever its title or input says
    #[test]
    fn never_names_a_file_call_as_an_mcp_tool() {
        for kind in ["edit", "delete", "move", "read", "search", "fetch"] {
            assert_eq!(
                named(json!({ "kind": kind, "title": "open-space/set_pending", "rawInput": { "filePath": "open-space/set_pending" } })),
                None,
                "{kind} titled as a server's tool"
            );
            assert_eq!(named(json!({ "kind": kind, "title": "open-space: set_pending" })), None, "{kind} titled as codex's MCP call");
            assert_eq!(named(json!({ "kind": kind, "title": "mcp__open-space__set_pending" })), None, "{kind} titled in Claude's form");
            assert_eq!(named(json!({ "kind": kind, "title": "x", "rawInput": { "server": "open-space", "tool": "set_pending" } })), None, "{kind} with codex's MCP input");
        }
    }

    /// shows a command as typed
    #[test]
    fn shows_a_command_as_typed() {
        assert_eq!(unwrap_shell("/bin/zsh -lc 'touch made.txt'"), "touch made.txt");
        assert_eq!(unwrap_shell(r#"/bin/bash -lc "echo \"hi\"""#), r#"echo "hi""#);
        assert_eq!(unwrap_shell(r#"/bin/sh -lc "a \\n \$x \` \q""#), r#"a \n $x ` \q"#);
        assert_eq!(unwrap_shell("/bin/sh -lc 'a\nb'"), "a\nb");
        for kept in ["ls", "/bin/zsh -lc touch", "/bin/zsh -lc 'x\"", "/bin/zsh -lc '"] {
            assert_eq!(unwrap_shell(kept), kept);
        }
    }

    #[test]
    fn reads_a_calls_tool_files_and_output() {
        assert_eq!(command_of(Some(&json!({ "command": ["git", "status", 1] }))), "git status ");
        assert_eq!(command_of(Some(&json!({ "command": 1 }))), "");
        assert_eq!((tool_of_kind(ToolKind::Execute), tool_of_kind(ToolKind::Move), tool_of_kind(ToolKind::Think)), (Some("Bash"), Some("Edit"), None));
        assert!(writes(ToolKind::Delete) && !writes(ToolKind::Read));
        let paths = call(
            json!({ "locations": [{ "path": "/a" }, { "path": "/b" }], "content": [{ "type": "diff", "path": "/b", "newText": "x" }, { "type": "diff", "path": "/c", "newText": "y" }] }),
        );
        assert_eq!(call_paths(&paths), ["/a", "/b", "/c"]);
        // its text content, else what its terminal printed, else its raw output's text
        let said = call(
            json!({ "content": [{ "type": "content", "content": { "type": "text", "text": "one" } }, { "type": "content", "content": { "type": "text", "text": "two" } }], "rawOutput": "raw" }),
        );
        assert_eq!(output_of(&said, "printed"), "one\ntwo");
        assert_eq!(output_of(&call(json!({ "rawOutput": "raw" })), "printed"), "printed");
        assert_eq!(output_of(&call(json!({ "rawOutput": "raw" })), ""), "raw");
        assert_eq!(output_of(&call(json!({ "rawOutput": { "output": "out", "stdout": "s" } })), ""), "out");
        assert_eq!(output_of(&call(json!({ "rawOutput": { "stdout": "s", "stderr": "e" } })), ""), "s\ne");
        assert_eq!(output_of(&call(json!({})), ""), "");
    }
}
