//! Where Claude Code keeps a folder's conversations: ~/.claude/projects/<the folder's key>/<session id>.jsonl.

use std::path::{Path, PathBuf};

pub fn is_conversation_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(at, byte)| if matches!(at, 8 | 13 | 18 | 23) { byte == b'-' } else { matches!(byte, b'0'..=b'9' | b'a'..=b'f') })
}

/// A folder's key in ~/.claude/projects: its path with every character but letters and digits turned into "-".
pub fn project_key(cwd: &str) -> String {
    cwd.chars().flat_map(|c| if c.is_ascii_alphanumeric() { std::iter::repeat_n(c, 1) } else { std::iter::repeat_n('-', c.len_utf16()) }).collect()
}

pub fn project_folder(cwd: &str, home: &Path) -> PathBuf {
    home.join(".claude").join("projects").join(project_key(cwd))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// finds the folder of a project the way Claude Code names it
    #[test]
    fn finds_the_folder_of_a_project() {
        let folder = project_folder("/Users/me/code/my_app", Path::new("/home/me"));
        assert_eq!(folder, Path::new("/home/me/.claude/projects/-Users-me-code-my-app"));
        // as `replace(/[^a-zA-Z0-9]/g, '-')`, which counts in UTF-16 units
        assert_eq!(project_key("C:\\été 😀"), "C---t----");
    }
}
