//! Folders and repositories for the tests of this folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::files::guard::paths::real_path;

/// A temporary folder under its real name (a Mac's is behind a link), removed when dropped.
pub struct Scratch {
    pub path: PathBuf,
    _folder: tempfile::TempDir,
}

pub fn scratch() -> Scratch {
    let folder = tempfile::tempdir().unwrap();
    Scratch { path: real_path(folder.path()).unwrap(), _folder: folder }
}

pub fn git(cwd: &Path, args: &[&str]) -> String {
    let done = Command::new("git").args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(cwd).output().unwrap();
    assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
    String::from_utf8_lossy(&done.stdout).into_owned()
}

pub fn write(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// A repository holding these files in one commit.
pub fn repo_with(files: &[(&str, &str)]) -> Scratch {
    let repo = scratch();
    git(&repo.path, &["init", "-q"]);
    for (name, content) in files {
        write(&repo.path.join(name), content);
    }
    git(&repo.path, &["add", "."]);
    git(&repo.path, &["commit", "-qm", "first"]);
    repo
}

/// A program a test runs, written by another process: a file this one still holds open for writing cannot be run on Linux
/// ("Text file busy") while another test forks.
#[cfg(unix)]
pub fn program(file: &Path, script: &str) {
    use std::io::Write;
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut writer = Command::new("/bin/sh").args(["-c", "cat > \"$0\" && chmod 755 \"$0\""]).arg(file).stdin(std::process::Stdio::piped()).spawn().unwrap();
    writer.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
    assert!(writer.wait().unwrap().success());
}
