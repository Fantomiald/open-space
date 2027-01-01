//! Worktrees and branches of a session: git for the sessions that work on a branch of their own, in a worktree of their
//! repository (docs/superpowers/specs/2026-10-21-worktrees-design.md). Snowkite makes the worktree itself, where Claude
//! Code's own `claude --worktree` would (<repo>/.claude/worktrees/<name>), so the terminal and Claude Code find the same
//! folders, and it keeps the part that must be safe: checking and moving the base branch, never losing work without saying
//! so. The part that needs judgement (one clean commit, catching up, conflicts) is asked of the session itself.
//!
//! What Snowkite remembers of a branch lives in the repository's own config (branch.<name>.openspace-*, local, never
//! committed): who it is for, its base, the conversation that works on it. `git branch -D` takes it away with the branch.

pub mod caches;
pub mod code_repo;
pub(crate) mod exec;
mod local_files;
pub mod pending_git;
pub mod rebase;
pub mod starts;

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
#[cfg(unix)]
use std::ffi::CString;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::future::Future;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use fancy_regex::Regex;
use futures_util::future::join_all;
use shared::lists::worktrees::{BRANCH_PREFIX, WORKTREES_FOLDER, is_inside, worktree_names};
use shared::types::{BranchRow, BranchStatus, FolderRepo, MergeProblem, Num};
use tokio::sync::oneshot;
use tokio::task::spawn_local;

use self::exec::{Ran, exec, git as git_command};
pub use self::local_files::local_files;
use self::starts::BaseRefs;
use crate::base::claude_folders::project_folder;
use crate::base::config::resolve;
use crate::base::environment::DELIMITER;
use crate::base::text;
use crate::claude::transcripts::last_branch;
use crate::files::guard::paths::{is_within, real_path};
use crate::git::repo::in_turn;
use crate::i18n::st;

/// Git said no; the text is its last words.
#[derive(Debug, Clone, PartialEq)]
pub struct GitError(pub String);

/// A worktree of a repository, as `git worktree list --porcelain` tells it (the main checkout first); `lock`: why it is
/// locked, "" when no reason was given.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorktreeEntry {
    pub path: PathBuf,
    pub head: String,
    pub branch: Option<String>,
    pub locked: bool,
    pub lock: String,
}

/// What Snowkite keeps of a branch, in the repository's config.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BranchNote {
    pub name: Option<String>,
    pub base: Option<String>,
    pub sub: Option<String>,
    pub conversation: Option<String>,
    /// Snowkite made the branch itself, whatever its name, and may delete it; "no": it was the user's before a session
    /// worked in it
    pub made: Option<String>,
    /// its commits come from a fork: what they would run on their own never runs
    pub fork: Option<String>,
}

impl BranchNote {
    fn is_made(&self) -> bool {
        self.made.as_deref().is_some_and(|made| made != "no")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewWorktree {
    pub root: PathBuf,
    pub branch: String,
}

pub struct NewBranch<'a> {
    pub main_root: &'a Path,
    pub name: &'a str,
    pub about: &'a str,
    pub base: &'a str,
    /// the commit or the ref it starts at
    pub start: &'a str,
    pub note: BranchNote,
    /// what the branch starts with (Preferences.branchPrefix)
    pub prefix: &'a str,
    /// the folder holding the worktrees, '' for the repository's own (Preferences.worktreesFolder)
    pub folder: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CopyResult {
    pub copied: u32,
    pub failed: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Landing {
    pub main_root: PathBuf,
    pub worktree_root: PathBuf,
    pub branch: String,
    pub base: String,
    /// the commit its check ran on: the branch lands only if it is still that one
    pub checked: Option<String>,
}

/// Where a borrowed conversation goes on: `root` None, a folder is to be made for the branch.
#[derive(Debug, Clone, PartialEq)]
pub struct Borrowed {
    pub root: Option<PathBuf>,
    pub branch: String,
}

const GIT_TIMEOUT: Duration = Duration::from_secs(60);
/// Filling or emptying the folder of a large repository, its hooks included.
const FOLDER_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const NO_COMMIT: &str = "0000000000000000000000000000000000000000";
const NO_HOOKS: &str = if cfg!(windows) { "core.hooksPath=NUL" } else { "core.hooksPath=/dev/null" };
const CONFIG_TRIES: u32 = 20;
const MAX_OUTPUT: usize = 32 * 1024 * 1024;
/// A clone or a copy of one dependency folder.
const COPY_TIMEOUT: Duration = Duration::from_secs(120);
/// The keys of the branches in the repository's config, named after the app's first name.
const NOTE: &str = "openspace";

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GitError {}

impl From<io::Error> for GitError {
    fn from(error: io::Error) -> Self {
        Self(error.to_string())
    }
}

/// Runs git in `cwd`; never fails (the code says how it went).
async fn run(cwd: &Path, args: &[impl AsRef<OsStr>], input: Option<&str>) -> Ran {
    exec(git_command(cwd, args), input, GIT_TIMEOUT, MAX_OUTPUT).await
}

/// Runs git and gives what it wrote; fails with git's last words.
async fn git(cwd: &Path, args: &[impl AsRef<OsStr>]) -> Result<String, GitError> {
    git_within(cwd, args, GIT_TIMEOUT).await
}

async fn git_within(cwd: &Path, args: &[impl AsRef<OsStr>], limit: Duration) -> Result<String, GitError> {
    let ran = exec(git_command(cwd, args), None, limit, MAX_OUTPUT).await;
    if ran.code == 0 {
        return Ok(ran.stdout);
    }
    let said = [last_line(&ran.stderr), last_line(&ran.stdout)].into_iter().find(|line| !line.is_empty()).map(str::to_owned);
    let verb = args.first().map(|arg| arg.as_ref().to_string_lossy().into_owned()).unwrap_or_default();
    Err(GitError(said.unwrap_or_else(|| format!("git {verb} failed"))))
}

fn last_line(text: &str) -> &str {
    text.split('\n').map(text::trim).rfind(|line| !line.is_empty()).unwrap_or_default()
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').map(text::trim).filter(|line| !line.is_empty())
}

/// `realpathSync`, else the path as `path.resolve` writes it.
fn real(folder: &Path) -> PathBuf {
    real_path(folder).unwrap_or_else(|_| resolve(&folder.to_string_lossy()))
}

fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn worktrees_folder(main_root: &Path) -> PathBuf {
    main_root.join(".claude").join("worktrees")
}

/// Where a repository's worktrees go: `folder`/<repository>, or in the repository itself when the user chose no folder.
fn holder_of(main_root: &Path, folder: &str) -> PathBuf {
    match main_root.file_name() {
        Some(name) if !folder.is_empty() => Path::new(folder).join(name),
        _ => worktrees_folder(main_root),
    }
}

fn local(branch: &str) -> String {
    format!("refs/heads/{branch}")
}

/// What a regular file holds: a folder someone else wrote may hold a pipe where git's file is expected.
fn read_regular(file: &Path) -> Option<String> {
    fs::metadata(file).ok().filter(fs::Metadata::is_file)?;
    fs::read(file).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// What follows `key` on each line that starts with it, trimmed.
fn line_after<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = &'a str> {
    text.split(['\n', '\r', '\u{2028}', '\u{2029}']).filter_map(move |line| line.strip_prefix(key).map(text::trim))
}

/// The folder a `.git` file names.
fn gitdir_of(dot_git: &str) -> Option<&str> {
    line_after(dot_git, "gitdir:").find(|folder| !folder.is_empty())
}

pub fn parse_worktree_list(text: &str) -> Vec<WorktreeEntry> {
    let mut entries: Vec<WorktreeEntry> = Vec::new();
    for line in text.split('\n') {
        if let Some(path) = line.strip_prefix("worktree ") {
            entries.push(WorktreeEntry { path: path.into(), ..WorktreeEntry::default() });
            continue;
        }
        let Some(current) = entries.last_mut() else { continue };
        if let Some(head) = line.strip_prefix("HEAD ") {
            current.head = head.to_owned();
        } else if let Some(branch) = line.strip_prefix("branch ") {
            current.branch = Some(branch.strip_prefix("refs/heads/").unwrap_or(branch).to_owned());
        } else if line == "locked" || line.starts_with("locked ") {
            current.locked = true;
            current.lock = line.strip_prefix("locked ").unwrap_or_default().to_owned();
        }
    }
    entries
}

/// A locked worktree is in use: by a program still running, when its reason names a process ("claude session x (pid 465
/// start …)" is what `claude --worktree` leaves, and keeps after it ended: checked with 2.1.306), or for good, locked by
/// hand. Snowkite never removes one.
pub fn in_use(entry: &WorktreeEntry, alive: impl Fn(i32) -> bool) -> bool {
    if !entry.locked {
        return false;
    }
    let pid = entry.lock.split("(pid ").skip(1).map(|rest| &rest[..rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len()]).find(|digits| !digits.is_empty());
    // a number no process can have is that of none
    pid.is_none_or(|digits| digits.parse().is_ok_and(alive))
}

#[cfg(unix)]
pub fn is_alive(pid: i32) -> bool {
    // SAFETY: kill takes two numbers and touches no memory
    unsafe { libc::kill(pid, 0) == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
}

#[cfg(windows)]
pub fn is_alive(pid: i32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    let Ok(pid) = u32::try_from(pid) else { return false };
    // SAFETY: takes numbers, and gives a handle or nothing
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if process.is_null() {
        // SAFETY: reads this thread's own last error
        return unsafe { GetLastError() } == ERROR_ACCESS_DENIED;
    }
    // SAFETY: the handle is open, waited on for no time, then closed once
    unsafe {
        let running = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
        CloseHandle(process);
        running
    }
}

pub async fn worktree_list(cwd: &Path) -> Result<Vec<WorktreeEntry>, GitError> {
    let mut entries = parse_worktree_list(&git(cwd, &["worktree", "list", "--porcelain"]).await?);
    for entry in &mut entries {
        entry.path = real(&entry.path);
    }
    Ok(entries)
}

/// The same place in the main checkout when `folder` is in a linked worktree (git worktree add): its .git is a file
/// naming <repo>/.git/worktrees/<name>, which names the repository's common folder. None in a main checkout, outside git,
/// in a submodule (no commondir) or in a worktree of a bare repository (no main checkout). Reads files, runs no git.
pub fn checkout_home(folder: &Path) -> Option<PathBuf> {
    let start = real(folder);
    for top in start.ancestors() {
        let dot_git = top.join(".git");
        let Ok(found) = fs::metadata(&dot_git) else { continue };
        if !found.is_file() {
            return None;
        }
        let beside = |from: &Path, to: &str| resolve(&shown(&from.join(to)));
        let own = beside(top, gitdir_of(&read_regular(&dot_git)?)?);
        let common = beside(&own, text::trim(&read_regular(&own.join("commondir"))?));
        if common.file_name() != Some(OsStr::new(".git")) || !common.is_dir() {
            return None;
        }
        // git's own link back: the repository lists this worktree, and its entry names this very folder (a file written
        // by hand to name another repository has neither)
        if real(own.parent()?) != real(&common.join("worktrees")) {
            return None;
        }
        if real(&beside(&own, text::trim(&read_regular(&own.join("gitdir"))?))) != real(&dot_git) {
            return None;
        }
        let main = real(common.parent()?);
        let inside = start.strip_prefix(top).ok()?;
        // joined with nothing, a path would end with a separator
        let home = if inside.as_os_str().is_empty() { main.clone() } else { main.join(inside) };
        return Some(if home.exists() { real(&home) } else { main });
    }
    None
}

/// The project a folder belongs to, for the keys kept "for this project" (keys/vault/): the main checkout of its git
/// repository (a linked worktree's too), else the top of the repository it is in, else the folder itself. Real paths,
/// compared whole (never as a prefix). Reads files, runs no git.
pub fn project_of(folder: &Path) -> PathBuf {
    let start = real(folder);
    for top in start.ancestors() {
        let Ok(found) = fs::metadata(top.join(".git")) else { continue };
        let main = if found.is_file() { checkout_home(top) } else { None };
        return main.unwrap_or_else(|| top.to_owned());
    }
    start
}

/// Files with changes not committed in a checkout ("M  a.ts", "?? b.ts"), by path.
async fn uncommitted(cwd: &Path) -> Result<Vec<String>, GitError> {
    let out = git(cwd, &["status", "--porcelain", "-z", "--untracked-files=all"]).await?;
    let mut paths = Vec::new();
    let mut parts = out.split('\0');
    while let Some(entry) = parts.next() {
        let Some(path) = entry.get(3..).filter(|path| !path.is_empty()) else { continue };
        paths.push(path.to_owned());
        // a rename gives its old name next: it is not a file of its own
        if entry.starts_with(['R', 'C']) {
            parts.next();
        }
    }
    Ok(paths)
}

/// What the launcher needs to know of a folder; `merged`, the branches left to tidy, is for the caller to count. None
/// when it is not in a git repository.
pub async fn folder_repo(folder: &Path) -> Result<Option<FolderRepo>, GitError> {
    let top = run(folder, &["rev-parse", "--show-toplevel"], None).await;
    if top.code != 0 {
        return Ok(None);
    }
    let checkout = real(Path::new(text::trim(&top.stdout)));
    let Some(main) = worktree_list(&checkout).await.unwrap_or_default().into_iter().next() else { return Ok(None) };
    let notes = branch_notes(&main.path).await;
    let ours = |name: &str| name.starts_with(BRANCH_PREFIX) || notes.iter().any(|(branch, note)| branch == name && note.is_made());
    let refs = git(&main.path, &["for-each-ref", "--format=%(refname:short)", "refs/heads"]).await?;
    let branches = lines(&refs).filter(|name| !ours(name)).map(str::to_owned).collect();
    // a folder inside a worktree goes back to the same place in the main checkout
    let folder = real(folder);
    let sub = if is_within(&checkout, &folder) { folder.components().skip(checkout.components().count()).collect() } else { PathBuf::new() };
    // a repository without any commit has a branch name but nothing to start a branch from
    let born = main.head.is_empty() || main.head.bytes().any(|byte| byte != b'0');
    let dirty = uncommitted(&main.path).await.map_or(0, |files| files.len());
    Ok(Some(FolderRepo {
        root: shown(&main.path),
        sub: shown(&sub),
        branch: if born { main.branch.unwrap_or_default() } else { String::new() },
        branches,
        dirty: Num(dirty as f64),
        merged: Num(0.0),
        project: None,
    }))
}

/// The worktrees' folder in the repository's own exclude file (local, nothing committed), once; nothing when it is
/// elsewhere.
async fn exclude_worktrees(main_root: &Path, holder: &Path) -> Result<(), GitError> {
    let Ok(inside) = holder.strip_prefix(main_root) else { return Ok(()) };
    let common = git(main_root, &["rev-parse", "--git-common-dir"]).await?;
    let file = resolve(&shown(&main_root.join(text::trim(&common)))).join("info").join("exclude");
    let parts: Vec<_> = inside.components().map(|part| part.as_os_str().to_string_lossy()).collect();
    let line = format!("{}/", parts.join("/"));
    let written = read_regular(&file).unwrap_or_default();
    if written.split('\n').map(text::trim).any(|entry| entry.strip_prefix('/').unwrap_or(entry) == line) {
        return Ok(());
    }
    fs::create_dir_all(file.parent().expect("a file in info/"))?;
    let gap = if written.is_empty() || written.ends_with('\n') { "" } else { "\n" };
    let mut exclude = fs::OpenOptions::new().create(true).append(true).open(&file)?;
    exclude.write_all(format!("{gap}# Open Space: the sessions' own folders\n{line}\n").as_bytes())?;
    Ok(())
}

async fn branch_exists(main_root: &Path, branch: &str) -> bool {
    run(main_root, &["show-ref", "--verify", "--quiet", &local(branch)], None).await.code == 0
}

async fn is_ancestor(main_root: &Path, commit: &str, of: &str) -> bool {
    run(main_root, &["merge-base", "--is-ancestor", commit, of], None).await.code == 0
}

pub async fn set_branch_note(main_root: &Path, branch: &str, note: &BranchNote) -> Result<(), GitError> {
    let fields = [("name", &note.name), ("base", &note.base), ("sub", &note.sub), ("conversation", &note.conversation), ("made", &note.made), ("fork", &note.fork)];
    for (key, value) in fields {
        if let Some(value) = value.as_deref().filter(|value| !value.is_empty()) {
            set_config(main_root, &format!("branch.{branch}.{NOTE}-{key}"), value).await?;
        }
    }
    Ok(())
}

/// Another git may be writing the config at this very moment: it is tried again for a while.
async fn set_config(main_root: &Path, key: &str, value: &str) -> Result<(), GitError> {
    let mut tries = 0;
    loop {
        match git(main_root, &["config", key, value]).await {
            Err(error) if tries < CONFIG_TRIES && error.0.contains("could not lock config file") => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            written => return written.map(drop),
        }
    }
}

/// One worktree at a time in a repository: two made together would take the same name, or git's own locks.
async fn worktree_turn<T>(main_root: &Path, work: impl Future<Output = T>) -> T {
    in_turn(&format!("{}\0worktrees", shown(&real(main_root))), work).await
}

/// The notes of the branches, in the order of the config.
pub async fn branch_notes(main_root: &Path) -> Vec<(String, BranchNote)> {
    let found = run(main_root, &["config", "--local", "--get-regexp", &format!("^branch\\..*\\.{NOTE}-")], None).await;
    let mut notes: Vec<(String, BranchNote)> = Vec::new();
    let mark = format!(".{NOTE}-");
    for line in lines(&found.stdout) {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        let Some((branch, field)) = key.strip_prefix("branch.").and_then(|key| key.rsplit_once(&mark)) else { continue };
        let at = notes.iter().position(|(known, _)| known == branch);
        let mut note = at.map(|at| notes[at].1.clone()).unwrap_or_default();
        let slot = match field {
            "name" => &mut note.name,
            "base" => &mut note.base,
            "sub" => &mut note.sub,
            "conversation" => &mut note.conversation,
            "made" => &mut note.made,
            "fork" => &mut note.fork,
            _ => continue,
        };
        *slot = Some(value.to_owned());
        match at {
            Some(at) => notes[at].1 = note,
            None => notes.push((branch.to_owned(), note)),
        }
    }
    notes
}

pub async fn create_worktree(new: NewBranch<'_>) -> Result<NewWorktree, GitError> {
    let main_root = new.main_root;
    worktree_turn(main_root, make_worktree(new)).await
}

async fn make_worktree(new: NewBranch<'_>) -> Result<NewWorktree, GitError> {
    let NewBranch { main_root, name, about, base, start, note, prefix, folder } = new;
    let holder = holder_of(main_root, folder);
    let mut names = worktree_names(name, about, 1, prefix);
    let mut suffix = 2;
    while holder.join(&names.folder).exists() || branch_exists(main_root, &names.branch).await {
        names = worktree_names(name, about, suffix, prefix);
        suffix += 1;
    }
    let root = holder.join(&names.folder);
    let note = BranchNote { base: Some(base.to_owned()), made: Some("yes".to_owned()), ..note };
    add_branch(main_root, &holder, &root, &names.branch, start, &note, &[]).await?;
    Ok(NewWorktree { root: real(&root), branch: names.branch })
}

/// A new branch in a folder of its own, with its note and what git is told of it; nothing is left of them when those
/// cannot be written.
async fn add_branch(main_root: &Path, holder: &Path, root: &Path, branch: &str, start: &str, note: &BranchNote, config: &[(String, String)]) -> Result<(), GitError> {
    exclude_worktrees(main_root, holder).await?;
    fs::create_dir_all(holder)?;
    let args: [&OsStr; 7] = ["worktree".as_ref(), "add".as_ref(), "--no-track".as_ref(), "-b".as_ref(), branch.as_ref(), root.as_ref(), start.as_ref()];
    git_within(main_root, &args, FOLDER_TIMEOUT).await?;
    let described = async {
        set_branch_note(main_root, branch, note).await?;
        for (key, value) in config {
            set_config(main_root, key, value).await?;
        }
        Ok(())
    };
    if let Err(error) = described.await {
        remove_worktree(main_root, root, true).await?;
        delete_branch(main_root, branch, None).await?;
        return Err(error);
    }
    Ok(())
}

/// A worktree again for a branch kept without one (a session switched off with "Keep the branch", then resumed);
/// `chosen`: the folder the user keeps the worktrees in, '' for the repository's own.
pub async fn recreate_worktree(main_root: &Path, branch: &str, chosen: &str) -> Result<PathBuf, GitError> {
    worktree_turn(main_root, folder_for(main_root, branch, chosen)).await
}

/// A folder no other branch has in `holder`, named after this one.
fn free_folder(holder: &Path, branch: &str) -> PathBuf {
    static NOT_IN_A_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new("[^A-Za-z0-9_-]+").expect("the pattern compiles"));
    let stem = branch.strip_prefix(BRANCH_PREFIX).map_or_else(|| NOT_IN_A_NAME.replace_all(branch, "-"), Cow::Borrowed);
    let mut folder = format!("os-{stem}");
    let mut suffix = 2;
    while holder.join(&folder).exists() {
        folder = format!("os-{stem}-{suffix}");
        suffix += 1;
    }
    holder.join(folder)
}

/// A folder for a branch that is there already.
async fn folder_for(main_root: &Path, branch: &str, chosen: &str) -> Result<PathBuf, GitError> {
    let holder = holder_of(main_root, chosen);
    exclude_worktrees(main_root, &holder).await?;
    let root = free_folder(&holder, branch);
    fs::create_dir_all(&holder)?;
    git_within(main_root, &[OsStr::new("worktree"), "add".as_ref(), root.as_ref(), branch.as_ref()], FOLDER_TIMEOUT).await?;
    Ok(real(&root))
}

/// Where a conversation of another tool's worktree (a Claude Desktop session, its transcripts under the key `key`) goes
/// on: that worktree, still there on a branch; else the branch it last worked on, in no worktree (a folder is made for it
/// again, see `recreate_worktree`); else nowhere (None), and it goes on in the main checkout.
pub async fn borrowed_place(main_root: &Path, key: &Path, id: &str, home: &Path) -> Result<Option<Borrowed>, GitError> {
    let list = worktree_list(main_root).await?;
    let name = |path: &Path| path.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    let same = |entry: &&WorktreeEntry| name(&project_folder(&shown(&entry.path), home)) == name(key);
    if let Some(entry) = list.iter().skip(1).find(same) {
        return Ok(entry.branch.clone().map(|branch| Borrowed { root: Some(entry.path.clone()), branch }));
    }
    let branch = last_branch(key, id);
    if branch.is_empty() || list.iter().any(|entry| entry.branch.as_ref() == Some(&branch)) || !branch_exists(main_root, &branch).await {
        return Ok(None);
    }
    Ok(Some(Borrowed { root: None, branch }))
}

/// What a new worktree gets from the main checkout that git does not carry: with a `.worktreeinclude` at the root
/// (gitignore patterns, Claude Code's convention), the ignored files it names; else the .env files (outside node_modules)
/// and the node_modules and Pods folders. Relative paths, a folder ending with "/".
pub async fn included_entries(main_root: &Path) -> Vec<String> {
    let rules = main_root.join(".worktreeinclude");
    let ignored = |from: OsString| async move {
        let args = ["ls-files", "-z", "--others", "--ignored", "--directory"].map(OsString::from);
        let ran = run(main_root, &args.into_iter().chain([from]).collect::<Vec<_>>(), None).await;
        ran.stdout.split('\0').filter(|entry| !entry.is_empty()).map(str::to_owned).collect::<Vec<_>>()
    };
    let bare = |entry: &str| entry.strip_suffix('/').unwrap_or(entry).to_owned();
    let entries = if rules.exists() {
        let mut from = OsString::from("--exclude-from=");
        from.push(&rules);
        let named = ignored(from).await;
        // only what git ignores: a file it tracks or could track goes with the branch already
        let input = named.iter().map(|entry| bare(entry)).collect::<Vec<_>>().join("\0");
        let checked = run(main_root, &["check-ignore", "-z", "--stdin"], Some(&input)).await;
        let kept: HashSet<&str> = checked.stdout.split('\0').filter(|entry| !entry.is_empty()).collect();
        named.into_iter().filter(|entry| kept.contains(bare(entry).as_str())).collect()
    } else {
        let mut all = ignored("--exclude-standard".into()).await;
        all.retain(|entry| {
            let entry_bare = bare(entry);
            let name = entry_bare.rsplit('/').next().unwrap_or_default();
            if entry.ends_with('/') {
                return name == "node_modules" || name == "Pods";
            }
            name.starts_with(".env") && !entry_bare.split('/').any(|part| part == "node_modules")
        });
        all
    };
    let own = |entry: &str| is_inside(&format!("/{}", bare(entry)), &format!("/{WORKTREES_FOLDER}")) || entry.starts_with(".git/");
    entries.into_iter().filter(|entry| !own(entry)).collect()
}

/// `fs.cp` of Node, with `errorOnExist` and `verbatimSymlinks`: a link is copied as a link, nothing is written over, and
/// a pipe or a socket is refused.
fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
    let found = fs::symlink_metadata(source)?;
    if found.is_dir() {
        match fs::create_dir(target) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists || !fs::symlink_metadata(target)?.is_dir() => return Err(error),
            _ => {}
        }
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_tree(&entry.path(), &target.join(entry.file_name()))?;
        }
        // once filled: a folder may be closed to writing
        return fs::set_permissions(target, found.permissions());
    }
    if fs::symlink_metadata(target).is_ok() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "already there"));
    }
    if found.is_symlink() {
        let leads_to = fs::read_link(source)?;
        #[cfg(unix)]
        return std::os::unix::fs::symlink(leads_to, target);
        #[cfg(windows)]
        return if source.is_dir() { std::os::windows::fs::symlink_dir(leads_to, target) } else { std::os::windows::fs::symlink_file(leads_to, target) };
    }
    if !found.is_file() {
        return Err(io::Error::other("neither a file, a folder nor a link"));
    }
    fs::copy(source, target).map(drop)
}

/// Removes a file or a folder; none there is as good.
fn remove_all(target: &Path) -> io::Result<()> {
    let removed = match fs::symlink_metadata(target) {
        Ok(found) if found.is_dir() => fs::remove_dir_all(target),
        Ok(_) => fs::remove_file(target),
        Err(error) => Err(error),
    };
    removed.or_else(|error| if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) })
}

/// Off the server's one thread.
async fn apart<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work).await.expect("moving files does not panic")
}

/// An APFS clone on a Mac (`cp -c`: at once, without taking room), a plain copy elsewhere.
async fn copy_one(source: PathBuf, target: PathBuf) -> bool {
    if cfg!(target_os = "macos") {
        let mut clone = tokio::process::Command::new("/bin/cp");
        clone.args(["-c", "-R"]).arg(source).arg(target);
        return exec(clone, None, COPY_TIMEOUT, MAX_OUTPUT).await.code == 0;
    }
    apart(move || copy_tree(&source, &target).is_ok()).await
}

/// Copies the included entries into the new worktree. When a clone fails, nothing of it is left and the session installs
/// what it needs.
pub async fn copy_included(main_root: &Path, worktree_root: &Path) -> Result<CopyResult, GitError> {
    let mut result = CopyResult { copied: 0, failed: 0 };
    for entry in included_entries(main_root).await {
        let relative = entry.strip_suffix('/').unwrap_or(&entry);
        let target = worktree_root.join(relative);
        if target.exists() {
            continue;
        }
        fs::create_dir_all(target.parent().expect("a path inside the worktree"))?;
        if copy_one(main_root.join(relative), target.clone()).await {
            result.copied += 1;
        } else {
            result.failed += 1;
            apart(move || remove_all(&target)).await?;
        }
    }
    Ok(result)
}

/// Fails unless the worktree is on `branch` with no rebase, merge, cherry-pick or revert under way: otherwise what it
/// holds is not on the branch (a detached HEAD, another branch), and removing the folder would lose it.
pub async fn check_on_branch(worktree_root: &Path, branch: &str) -> Result<(), GitError> {
    let head = run(worktree_root, &["symbolic-ref", "-q", "HEAD"], None).await;
    if head.code != 0 || text::trim(&head.stdout) != local(branch) {
        return Err(GitError((st().worktree.not_on_branch)(branch)));
    }
    for state in ["rebase-merge", "rebase-apply", "MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD"] {
        let at = git(worktree_root, &["rev-parse", "--git-path", state]).await?;
        if worktree_root.join(text::trim(&at)).exists() {
            return Err(GitError(st().worktree.mid_operation.to_owned()));
        }
    }
    Ok(())
}

async fn commit_of(cwd: &Path, rev: &[&str]) -> Result<String, GitError> {
    let args: Vec<&str> = std::iter::once("rev-parse").chain(rev.iter().copied()).collect();
    git(cwd, &args).await.map(|out| text::trim(&out).to_owned())
}

async fn count_commits(cwd: &Path, args: &[&str]) -> Result<f64, GitError> {
    let args: Vec<&str> = ["rev-list", "--count"].into_iter().chain(args.iter().copied()).collect();
    git(cwd, &args).await.map(|out| text::trim(&out).parse().unwrap_or(0.0))
}

/// What a session's branch holds against its base (see `BranchStatus`): its own commits, those of the base as last
/// fetched left out.
pub async fn branch_status(worktree_root: &Path, base: &str) -> Result<BranchStatus, GitError> {
    let refs = BaseRefs::of(worktree_root, base).await;
    let (tip, all) = (refs.tip(), refs.all());
    let own: Vec<&str> = ["HEAD", "--not"].into_iter().chain(all.iter().copied()).collect();
    let behind_of = [format!("HEAD..{tip}")];
    let behind_of = [behind_of[0].as_str()];
    let (head, ahead, behind, dirty, local_files) = tokio::try_join!(
        commit_of(worktree_root, &["HEAD"]),
        count_commits(worktree_root, &own),
        count_commits(worktree_root, &behind_of),
        uncommitted(worktree_root),
        local_files(worktree_root)
    )?;
    let from: Vec<&str> = ["merge-base", "HEAD"].into_iter().chain(all).collect();
    let start = git(worktree_root, &from).await?;
    let committed = git(worktree_root, &["diff", "--name-only", "--no-renames", text::trim(&start), "HEAD", "--"]).await?;
    let files: HashSet<&str> = lines(&committed).chain(dirty.iter().map(String::as_str)).collect();
    Ok(BranchStatus { head, ahead: Num(ahead), behind: Num(behind), dirty: Num(dirty.len() as f64), files: Num(files.len() as f64), local_files })
}

/// True when an executable called `name` is on the PATH given.
fn on_path(name: &str, search_path: &str) -> bool {
    search_path.split(DELIMITER).map(Path::new).filter(|folder| folder.is_absolute()).any(|folder| {
        #[cfg(unix)]
        {
            let Ok(file) = CString::new(folder.join(name).into_os_string().into_encoded_bytes()) else { return false };
            // SAFETY: a text ended by a nul, only read
            unsafe { libc::access(file.as_ptr(), libc::X_OK) == 0 }
        }
        #[cfg(windows)]
        folder.join(format!("{name}.exe")).exists()
    })
}

/// A pull request can be opened: the repository has a remote, and GitHub's `gh` is installed.
pub async fn can_open_pull_request(main_root: &Path, search_path: &str) -> bool {
    let remotes = run(main_root, &["remote"], None).await;
    lines(&remotes.stdout).next().is_some() && (on_path("gh", search_path) || ["/opt/homebrew/bin", "/usr/local/bin"].into_iter().any(|folder| on_path("gh", folder)))
}

thread_local! {
    /// The last landing of each repository, over when its sender is gone.
    static LANDINGS: RefCell<HashMap<PathBuf, oneshot::Receiver<()>>> = RefCell::default();
}

/// Brings the base up to a branch the session made ready (one clean commit on top of it): checked first (the worktree
/// clean, the base an ancestor of the branch), then a fast-forward. In the main checkout when the base is checked out
/// there (`merge --ff-only`, refused when its uncommitted files are among those the branch changes); `update-ref` when it
/// is checked out nowhere; never when it is checked out in another worktree.
///
/// Its turn is taken at the call, and it goes on even if nobody waits for it: to be called inside the server's LocalSet.
pub fn land_branch(landing: Landing) -> impl Future<Output = Result<(), MergeProblem>> {
    // one at a time per repository: two sessions done together do not fight over the main checkout's index, and the
    // second one finds the base moved (and catches up) rather than failing on git's lock
    let (over, next) = oneshot::channel::<()>();
    let previous = LANDINGS.with_borrow_mut(|landings| landings.insert(landing.main_root.clone(), next));
    let task = spawn_local(async move {
        if let Some(previous) = previous {
            // an error: its sender is gone, which is the word it is over
            let _ = previous.await;
        }
        let outcome = land(&landing).await.unwrap_or_else(|error| Err(MergeProblem::Git { text: error.0 }));
        drop(over);
        outcome
    });
    async { task.await.unwrap_or_else(|error| Err(MergeProblem::Git { text: error.to_string() })) }
}

/// The outer error is git's, the inner one a reason of ours.
async fn land(landing: &Landing) -> Result<Result<(), MergeProblem>, GitError> {
    let Landing { main_root, worktree_root, branch, base, checked } = landing;
    let dirty = uncommitted(worktree_root).await?;
    if !dirty.is_empty() {
        return Ok(Err(MergeProblem::Dirty { count: Num(dirty.len() as f64) }));
    }
    // what is landed is the branch: work left on a detached HEAD or in a rebase under way would be lost with the folder
    check_on_branch(worktree_root, branch).await?;
    // read once, then checked and moved from these very commits: another merge into the same base in between makes
    // update-ref refuse, rather than drop its commit
    let refs = BaseRefs::of(main_root, base).await;
    let before = commit_of(main_root, &["--verify", refs.local().unwrap_or(refs.tip())]).await?;
    let after = commit_of(main_root, &["--verify", &local(branch)]).await?;
    if checked.as_ref().is_some_and(|checked| *checked != after) || !is_ancestor(main_root, &before, &after).await {
        return Ok(Err(MergeProblem::Behind));
    }
    let holder = worktree_list(main_root).await?.into_iter().find(|entry| entry.branch.as_ref() == Some(base));
    match holder {
        Some(holder) if holder.path != real(main_root) => return Ok(Err(MergeProblem::Elsewhere { folder: shown(&holder.path) })),
        Some(_) => {
            let changes = git(main_root, &["diff", "--name-only", "--no-renames", &before, &after, "--"]).await?;
            let changed: HashSet<&str> = lines(&changes).collect();
            let common = uncommitted(main_root).await?.iter().filter(|file| changed.contains(file.as_str())).count();
            if common > 0 {
                return Ok(Err(MergeProblem::Overlap { count: Num(common as f64) }));
            }
            git(main_root, &["merge", "--ff-only", "--quiet", &after]).await?;
        }
        None => {
            // a base only the remote had gets its branch here
            let known = if refs.local().is_some() { before.as_str() } else { NO_COMMIT };
            git(main_root, &["update-ref", &local(base), &after, known]).await?;
        }
    }
    Ok(Ok(()))
}

/// Commits what is left in a worktree as "wip: <name>", so nothing stays only in a folder about to go; false when there
/// was nothing.
pub async fn commit_work(worktree_root: &Path, name: &str) -> Result<bool, GitError> {
    if uncommitted(worktree_root).await?.is_empty() {
        return Ok(false);
    }
    git(worktree_root, &["add", "-A"]).await?;
    // a safety commit: the repository's hooks (lint, tests) must not keep the work from being saved
    let wip = format!("wip: {name}");
    // --no-verify leaves some of them, and a relative core.hooksPath names those of the branch itself
    let message = ["-c", NO_HOOKS, "commit", "--no-verify", "--quiet", "-m", &wip];
    if run(worktree_root, &message, None).await.code == 0 {
        return Ok(true);
    }
    // no identity set up for git on this computer: Snowkite signs it
    let signed: Vec<&str> = ["-c", "user.name=Snowkite", "-c", "user.email=open-space@localhost"].into_iter().chain(message).collect();
    git(worktree_root, &signed).await?;
    Ok(true)
}

/// What Windows says of a folder another process still stands in.
fn folder_is_busy(said: &str) -> bool {
    let said = said.to_ascii_lowercase();
    ["permission denied", "being used by another process", "resource busy", "directory not empty"].iter().any(|words| said.contains(words))
}

/// Removes a worktree's folder (`force`: even with changes, which the caller decided to lose).
pub async fn remove_worktree(main_root: &Path, worktree_root: &Path, force: bool) -> Result<(), GitError> {
    let forced: &[&str] = if force { &["--force", "--force"] } else { &[] };
    let mut args: Vec<&OsStr> = ["worktree", "remove"].iter().chain(forced).map(OsStr::new).collect();
    args.push(worktree_root.as_os_str());
    let result = exec(git_command(main_root, &args), None, FOLDER_TIMEOUT, MAX_OUTPUT).await;
    // Windows refuses to delete a folder another process still stands in (a git status of the branch card ending), and
    // git has already forgotten the worktree by then: finish the deletion, retried while the folder is busy
    if result.code != 0 && folder_is_busy(&result.stderr) && worktree_root.exists() {
        for attempt in 1.. {
            let target = worktree_root.to_owned();
            match apart(move || remove_all(&target)).await {
                Ok(()) => break,
                Err(error) if attempt > 5 => return Err(error.into()),
                Err(_) => tokio::time::sleep(attempt * Duration::from_millis(200)).await,
            }
        }
    }
    if result.code == 0 {
        return Ok(());
    }
    // already gone from the disk: git only needs to forget it
    if !worktree_root.exists() {
        run(main_root, &["worktree", "prune"], None).await;
        return Ok(());
    }
    let said = last_line(&result.stderr);
    Err(GitError(if said.is_empty() { "git worktree remove failed".to_owned() } else { said.to_owned() }))
}

/// Deletes a branch; with `merged_into`, only when all of it is in that branch (else it is kept, and false says so).
pub async fn delete_branch(main_root: &Path, branch: &str, merged_into: Option<&str>) -> Result<bool, GitError> {
    if !branch_exists(main_root, branch).await {
        return Ok(true);
    }
    if let Some(into) = merged_into.filter(|into| !into.is_empty())
        && !is_ancestor(main_root, &local(branch), &local(into)).await
    {
        return Ok(false);
    }
    git(main_root, &["branch", "-D", "--quiet", branch]).await?;
    Ok(true)
}

/// The branches Snowkite may delete: its own, and those `claude --worktree` makes; any other is the user's.
fn is_session_branch(branch: &str) -> bool {
    branch.starts_with(BRANCH_PREFIX) || branch.starts_with("worktree-")
}

/// Snowkite made this branch, and its folder: before `made` was noted, all of its own were os/*.
pub fn is_made(branch: &str, note: &BranchNote) -> bool {
    note.is_made() || (note.made.is_none() && branch.starts_with(BRANCH_PREFIX) && *note != BranchNote::default())
}

pub async fn is_from_fork(main_root: &Path, branch: &str) -> bool {
    branch_notes(main_root).await.iter().any(|(noted, note)| noted == branch && note.fork.is_some())
}

/// Deletes a branch unless it was the user's before a session worked on it.
pub async fn delete_made_branch(main_root: &Path, branch: &str, merged_into: Option<&str>) -> Result<bool, GitError> {
    let notes = branch_notes(main_root).await;
    let made = notes.iter().any(|(noted, note)| noted == branch && is_made(branch, note));
    if made || is_session_branch(branch) { delete_branch(main_root, branch, merged_into).await } else { Ok(true) }
}

/// The branch a kept conversation worked on, when it has no worktree any more: it gets one again when resumed.
pub async fn kept_branch_of(main_root: &Path, conversation: &str) -> Result<Option<(String, BranchNote)>, GitError> {
    let notes = branch_notes(main_root).await;
    let checked_out: HashSet<String> = worktree_list(main_root).await?.into_iter().filter_map(|entry| entry.branch).collect();
    for (branch, note) in notes {
        if note.conversation.as_deref() == Some(conversation) && !checked_out.contains(&branch) && branch_exists(main_root, &branch).await {
            return Ok(Some((branch, note)));
        }
    }
    Ok(None)
}

pub async fn kept_folder_of(main_root: &Path, conversation: &str) -> Result<Option<(PathBuf, String, BranchNote)>, GitError> {
    let notes = branch_notes(main_root).await;
    let kept = worktree_list(main_root).await?.into_iter().skip(1).find_map(|entry| {
        let (branch, note) = notes.iter().find(|(branch, note)| entry.branch.as_ref() == Some(branch) && note.conversation.as_deref() == Some(conversation))?;
        Some((entry.path.clone(), branch.clone(), note.clone()))
    });
    Ok(kept)
}

pub async fn forget_conversation(main_root: &Path, branch: &str) {
    run(main_root, &["config", "--unset-all", &format!("branch.{branch}.{NOTE}-conversation")], None).await;
}

/// A line of the cleaning panel before it is counted.
struct Found {
    branch: String,
    folder: Option<PathBuf>,
    head: String,
    in_use: bool,
}

/// The branches of a repository worth tidying: every worktree in .claude/worktrees (Snowkite's and Claude Code's), and every
/// os/* branch without one. The base of a branch is the one noted when it was made, else the main checkout's.
pub async fn list_branches(main_root: &Path) -> Result<Vec<BranchRow>, GitError> {
    let list = worktree_list(main_root).await?;
    let main_branch = list.first().and_then(|entry| entry.branch.clone()).unwrap_or_default();
    let notes = branch_notes(main_root).await;
    let holder = worktrees_folder(&real(main_root));
    let made = |branch: &str| notes.iter().any(|(noted, note)| noted == branch && note.is_made());
    let mut rows: Vec<Found> = list
        .iter()
        .skip(1)
        .filter(|entry| (is_inside(&shown(&entry.path), &shown(&holder)) && entry.path != holder) || entry.branch.as_deref().is_some_and(made))
        .map(|entry| Found { branch: entry.branch.clone().unwrap_or_default(), folder: Some(entry.path.clone()), head: entry.head.clone(), in_use: in_use(entry, is_alive) })
        .collect();
    let checked_out: HashSet<&String> = list.iter().filter_map(|entry| entry.branch.as_ref()).collect();
    // an os/* branch Snowkite did not make (no note of it) is the user's own; before `made` was noted, all of its own were os/*
    let refs = git(main_root, &["for-each-ref", "--format=%(refname:short)%09%(objectname)", "refs/heads"]).await?;
    for line in lines(&refs) {
        let Some((branch, head)) = line.split_once('\t') else { continue };
        let ours = notes.iter().any(|(noted, note)| noted == branch && is_made(branch, note));
        if !checked_out.contains(&branch.to_owned()) && ours {
            rows.push(Found { branch: branch.to_owned(), folder: None, head: head.to_owned(), in_use: false });
        }
    }
    let counted = rows.into_iter().map(|row| {
        let note = notes.iter().find(|(branch, _)| *branch == row.branch).map(|(_, note)| note.clone()).unwrap_or_default();
        counted_row(main_root, &main_branch, note, row)
    });
    Ok(join_all(counted).await)
}

/// Commits of `reference` not in `base`; None when that cannot be told (the base deleted since).
async fn ahead_of(main_root: &Path, base: &str, reference: &str) -> Option<f64> {
    if base.is_empty() {
        return None;
    }
    let refs = BaseRefs::of(main_root, base).await;
    let args: Vec<&str> = ["rev-list", "--count", reference, "--not"].into_iter().chain(refs.all()).collect();
    let result = run(main_root, &args, None).await;
    (result.code == 0).then(|| text::trim(&result.stdout).parse().unwrap_or(0.0))
}

async fn counted_row(main_root: &Path, main_branch: &str, note: BranchNote, row: Found) -> BranchRow {
    let filled = |value: Option<String>| value.filter(|value| !value.is_empty());
    let is_made = note.is_made();
    let noted = filled(note.base).unwrap_or_else(|| main_branch.to_owned());
    // a base deleted since: counted against the main checkout's branch; and when even that cannot be told, all of it
    let mut base = noted.clone();
    let mut ahead = ahead_of(main_root, &noted, &row.head).await;
    if ahead.is_none() && noted != main_branch {
        base = main_branch.to_owned();
        ahead = ahead_of(main_root, main_branch, &row.head).await;
    }
    let known = ahead.is_some();
    let ahead = match ahead {
        Some(ahead) => ahead,
        None => text::trim(&run(main_root, &["rev-list", "--count", &row.head], None).await.stdout).parse().unwrap_or(0.0),
    };
    let written = run(main_root, &["log", "-1", "--format=%ct", &row.head], None).await;
    let at = text::trim(&written.stdout).parse::<f64>().unwrap_or(0.0) * 1000.0;
    let held = match row.folder.as_ref().filter(|folder| folder.exists()) {
        Some(folder) => tokio::try_join!(uncommitted(folder), local_files(folder)).ok(),
        None => Some((Vec::new(), Vec::new())),
    };
    let unread = held.is_none();
    let (dirty, local_files) = held.unwrap_or_default();
    let claude = !is_made && row.folder.as_ref().is_some_and(|folder| !folder.file_name().is_some_and(|name| name.to_string_lossy().starts_with("os-")));
    BranchRow {
        branch: row.branch,
        folder: row.folder.as_deref().map(shown),
        base: if base.is_empty() { noted } else { base },
        name: filled(note.name),
        conversation: filled(note.conversation),
        at: Num(at),
        head: row.head,
        ahead: Num(ahead),
        dirty: Num(dirty.len() as f64),
        merged: known && ahead == 0.0 && dirty.is_empty() && local_files.is_empty() && !unread,
        local_files,
        unread,
        claude,
        in_use: row.in_use,
    }
}

/// Removes a worktree and its branch (what the cleaning panel was told to; `merged_into`: the branch only when it is all
/// in that one). A branch that is not a session's (the user's own, checked out in .claude/worktrees) is left.
pub async fn drop_branch(main_root: &Path, branch: &str, folder: Option<&Path>, merged_into: Option<&str>) -> Result<(), GitError> {
    let made = branch_notes(main_root).await.iter().any(|(noted, note)| noted == branch && note.is_made());
    if let Some(folder) = folder {
        remove_worktree(main_root, folder, true).await?;
    }
    if !branch.is_empty() && (made || is_session_branch(branch)) {
        delete_branch(main_root, branch, merged_into).await?;
    }
    Ok(())
}

/// Whether all a branch brings is already in its base, here or as last fetched, even squashed into another commit:
/// merging it would change nothing. False when git cannot tell (before 2.38, a base gone).
pub async fn is_absorbed(main_root: &Path, base: &str, head: &str) -> bool {
    for target in [local(base), format!("refs/remotes/origin/{base}")] {
        let tree_of = format!("{target}^{{tree}}");
        let (asked, merging) = (["rev-parse", "--verify", "--quiet", tree_of.as_str()], ["merge-tree", "--write-tree", target.as_str(), head]);
        let (tree, merged) = tokio::join!(run(main_root, &asked, None), run(main_root, &merging, None));
        if tree.code == 0 && merged.code == 0 && lines(&merged.stdout).next() == Some(text::trim(&tree.stdout)) {
            return true;
        }
    }
    false
}

/// When a worktree was made, in epoch ms (its .git file is written once, by git); 0 when that cannot be told.
pub fn worktree_made_at(root: &Path) -> f64 {
    let made = fs::metadata(root.join(".git")).and_then(|found| found.modified()).ok();
    made.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

/// Moves a conversation's transcripts from where Claude Code keeps those of one folder to another's
/// (~/.claude/projects/<folder key>/<id>.jsonl, and <id>/ for its sub-agents), its process stopped: Snowkite looks for them
/// by the session's folder, and the next launch, from the new folder, finds them there (checked with 2.1.306). A file
/// already there (written by a resume from the other folder) is kept if it is the larger one.
pub async fn move_conversation(from_cwd: &str, to_cwd: &str, ids: &[&str], home: &Path) -> io::Result<()> {
    let (from, to) = (project_folder(from_cwd, home), project_folder(to_cwd, home));
    if from == to {
        return Ok(());
    }
    let ids: Vec<String> = ids.iter().map(|&id| id.to_owned()).collect();
    apart(move || move_transcripts(&from, &to, &ids)).await
}

/// `fs.cp` with `force: false`: what is already there stays. It fails where the two cannot both be kept (a folder on one
/// side only, a link where a file is), so that the source is not removed.
fn copy_missing(source: &Path, target: &Path) -> io::Result<()> {
    let found = fs::symlink_metadata(source)?;
    if let Ok(there) = fs::symlink_metadata(target) {
        if there.is_dir() != found.is_dir() || (found.is_symlink() && !there.is_symlink()) {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("something else is already at {}", target.display())));
        }
        if !found.is_dir() {
            return Ok(());
        }
    }
    if !found.is_dir() {
        return copy_tree(source, target);
    }
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        copy_missing(&entry.path(), &target.join(entry.file_name()))?;
    }
    Ok(())
}

fn move_transcripts(from: &Path, to: &Path, ids: &[String]) -> io::Result<()> {
    fs::create_dir_all(to)?;
    let mut done = HashSet::new();
    for id in ids.iter().filter(|id| done.insert(*id)) {
        let file = format!("{id}.jsonl");
        let (source, target) = (from.join(&file), to.join(&file));
        if source.exists() {
            if target.exists() && fs::metadata(&target)?.len() >= fs::metadata(&source)?.len() {
                let mut beside = target.into_os_string();
                beside.push(".from-");
                beside.push(from.file_name().unwrap_or_default());
                fs::rename(source, beside)?;
            } else {
                fs::rename(source, target)?;
            }
        }
        if from.join(id).exists() {
            // the source goes only once all of it is copied
            copy_missing(&from.join(id), &to.join(id))?;
            remove_all(&from.join(id))?;
        }
    }
    // the worktree's own key, left empty, goes too
    if from.exists() && fs::read_dir(from)?.next().is_none() {
        let _ = fs::remove_dir(from);
    }
    Ok(())
}

#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
