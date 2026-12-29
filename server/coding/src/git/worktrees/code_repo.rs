//! The repository a file or a command works in.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fancy_regex::Regex;
use shared::types::CodeRepo;

use super::{gitdir_of, line_after, project_of, read_regular};
use crate::base::config::resolve;
use crate::files::guard::paths::real_path;

fn git_folder_of(root: &Path) -> Option<PathBuf> {
    let dot_git = root.join(".git");
    if fs::metadata(&dot_git).ok()?.is_dir() {
        return Some(dot_git);
    }
    gitdir_of(&read_regular(&dot_git)?).map(|folder| resolve(&root.join(folder).to_string_lossy()))
}

pub fn branch_at(root: &Path) -> Option<String> {
    let head = read_regular(&git_folder_of(root)?.join("HEAD"))?;
    let name = line_after(&head, "ref:").find_map(|rest| rest.strip_prefix("refs/heads/"))?;
    (!name.is_empty()).then(|| name.to_owned())
}

/// JavaScript's `\s`, which is not quite Unicode's.
const SPACE: &str = r"\t\n\x0B\x0C\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}";
/// JavaScript's `.`: all but what ends a line.
const ANY: &str = r"[^\n\r\x{2028}\x{2029}]";

static COMMAND_FOLDER: LazyLock<Regex> = LazyLock::new(|| {
    let bare = format!(r#"(?:\\{ANY}|[^{SPACE};&|()<>"'\\])+"#);
    let pattern = format!(r#"(?:^|[;&|(\n])[{SPACE}]*(?:cd|git[{SPACE}]+-C)[{SPACE}]+(?:"([^"\n]+)"|'([^'\n]+)'|({bare}))"#);
    Regex::new(&pattern).expect("the pattern compiles")
});
static ESCAPED: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"\\({ANY})")).expect("the pattern compiles"));

/// `$HOME` (with `tilde`, `~` too) at the start of a folder, as the shell would read it.
fn expanded(folder: &str, home: &str, tilde: bool) -> String {
    let after = |mark: &str| folder.strip_prefix(mark).filter(|rest| rest.is_empty() || rest.starts_with('/'));
    let rest = after("$HOME").or_else(|| after("${HOME}")).or_else(|| if tilde { after("~") } else { None });
    rest.map_or_else(|| folder.to_owned(), |rest| format!("{home}{rest}"))
}

/// The folders a command goes to (`cd`, `git -C`), those written in full.
pub fn command_folders(command: &str, home: &str) -> Vec<String> {
    let mut folders: Vec<String> = Vec::new();
    for found in COMMAND_FOLDER.captures_iter(command).map_while(Result::ok) {
        let group = |at| found.get(at).map(|part| part.as_str());
        let folder = match (group(1), group(2), group(3)) {
            (_, Some(single), _) => single.to_owned(),
            (Some(double), _, _) => expanded(double, home, false),
            (_, _, bare) => expanded(&ESCAPED.replace_all(bare.unwrap_or_default(), "$1"), home, true),
        };
        // `path.isAbsolute`: on Windows "/x" too
        if Path::new(&folder).has_root() && !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

fn real(folder: &Path) -> PathBuf {
    real_path(folder).unwrap_or_else(|_| folder.to_owned())
}

/// The repository of a file, or of a folder itself (where an agent runs a command).
pub fn code_repo_of(file: &Path) -> Option<CodeRepo> {
    if !file.has_root() {
        return None;
    }
    let target = real(&resolve(&file.to_string_lossy()));
    repo_around(if target.is_dir() { &target } else { target.parent()? })
}

pub fn code_repo_of_command(command: &str, home: &str) -> Option<CodeRepo> {
    command_folders(command, home).iter().find_map(|folder| repo_around(&real(Path::new(folder))))
}

fn repo_around(folder: &Path) -> Option<CodeRepo> {
    let top = folder.ancestors().find(|top| fs::metadata(top.join(".git")).is_ok())?;
    let text = |path: &Path| path.to_string_lossy().into_owned();
    Some(CodeRepo { root: text(top), main: text(&project_of(top)), branch: branch_at(top) })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;
    use std::rc::Rc;

    use serde_json::json;

    use super::super::testing::{scratch, write};
    use super::*;
    use crate::claude::stream::normalizer::{Host, Normalizer, Output};

    fn folders(command: &str) -> Vec<String> {
        command_folders(command, "/Users/me")
    }

    /// reads the folders of cd and git -C
    #[test]
    fn reads_the_folders_of_cd_and_git_c() {
        assert_eq!(folders("cd ~/work/app && git push"), ["/Users/me/work/app"]);
        assert_eq!(folders("ls; git -C /srv/app status; cd \"$HOME/my app\""), ["/srv/app", "/Users/me/my app"]);
        assert_eq!(folders("(cd '/srv/my app' && ls)\ncd /srv/other\\ app"), ["/srv/my app", "/srv/other app"]);
    }

    /// leaves out relative folders, variables and other words
    #[test]
    fn leaves_out_relative_folders_variables_and_other_words() {
        assert_eq!(folders("cd src && git -C \"$d\" status; echo cd /srv/app; cat /srv/app/a.ts"), Vec::<String>::new());
    }

    /// what is a space, or ends a line, is what JavaScript says
    #[test]
    fn spaces_and_line_ends_are_javascripts() {
        assert_eq!(folders("cd\u{feff}/a; cd /b\u{a0}c"), ["/a", "/b"]);
        assert_eq!(folders("cd /a\u{85}b"), ["/a\u{85}b"]);
        assert_eq!(folders("cd /a\\\u{2028}; cd /b\\\rc"), ["/a", "/b"]);
    }

    /// finds the repository a command works in, past the folders without one
    #[test]
    fn finds_the_repository_a_command_works_in() {
        let root = scratch();
        let repo = root.path.join("app");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir(repo.join("src")).unwrap();
        fs::create_dir(root.path.join("plain")).unwrap();
        write(&repo.join(".git").join("HEAD"), "ref: refs/heads/export\n");
        let found = Some(CodeRepo { root: repo.to_string_lossy().into_owned(), main: repo.to_string_lossy().into_owned(), branch: Some("export".to_owned()) });
        let typed = |folder: &Path| folder.to_string_lossy().replace('\\', "/");
        let of = |command: String| code_repo_of_command(&command, "/Users/me");
        assert_eq!(of(format!("cd {}/plain; cd {} && git push", typed(&root.path), typed(&repo))), found);
        assert_eq!(of(format!("cd {}/src && ls", typed(&repo))), found);
        assert_eq!(code_repo_of(&repo.join("src").join("a.ts")), found);
        assert_eq!(of(format!("cd {}/plain && ls", typed(&root.path))), None);
        assert_eq!(code_repo_of(Path::new("src/a.ts")), None);
    }

    struct Session;
    impl Host for Session {}

    /// is given the commands of Bash only
    #[test]
    fn is_given_the_commands_of_bash_only() {
        let mut reader = Normalizer::new(None, Rc::new(RefCell::default()));
        let mut commands = Vec::new();
        for (name, input) in [("Bash", json!({ "command": "cd /srv/app" })), ("Read", json!({ "file_path": "/srv/app/a.ts" }))] {
            let line = json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": name, "name": name, "input": input }] } });
            commands.extend(reader.handle(&Session, &line).out.into_iter().filter_map(|told| match told {
                Output::Command(command) => Some(command),
                _ => None,
            }));
        }
        assert_eq!(commands, ["cd /srv/app"]);
    }
}
