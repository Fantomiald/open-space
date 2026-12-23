//! Throwaway repositories for the tests of this folder.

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

/// git as a user runs it, with an identity of its own; what it wrote. Err: what it said.
pub fn try_sh(cwd: &Path, args: &[&str]) -> Result<String, String> {
    let done = Command::new("git").args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(cwd).output().unwrap();
    if done.status.success() { Ok(String::from_utf8_lossy(&done.stdout).into_owned()) } else { Err(String::from_utf8_lossy(&done.stderr).into_owned()) }
}

pub fn sh(cwd: &Path, args: &[&str]) -> String {
    try_sh(cwd, args).unwrap_or_else(|said| panic!("git {args:?}: {said}"))
}

pub fn write(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

pub fn read(file: &Path) -> String {
    fs::read_to_string(file).unwrap()
}

/// Writes it and commits all there is, under the message "change <file>".
pub fn commit(cwd: &Path, file: &str, text: &str) {
    write(&cwd.join(file), text);
    sh(cwd, &["add", "."]);
    sh(cwd, &["commit", "-q", "-m", &format!("change {file}")]);
}

/// A repository on main with one commit, a .gitignore for node_modules and .env, and what a project leaves around.
pub fn repository(folder: &Scratch) -> PathBuf {
    let root = folder.path.join("repo");
    fs::create_dir(&root).unwrap();
    sh(&root, &["init", "-q", "-b", "main"]);
    sh(&root, &["config", "core.autocrlf", "false"]);
    write(&root.join(".gitignore"), "node_modules/\n.env*\nPods/\n");
    write(&root.join("app.ts"), "export const a = 1;\n");
    write(&root.join("mobile").join("index.ts"), "export const b = 2;\n");
    sh(&root, &["add", "."]);
    sh(&root, &["commit", "-q", "-m", "init"]);
    root
}
