//! Checkpoints: what a session's repository held at the end of each of its turns, kept as commits under
//! refs/atrium/<session>/<n>, so the user can bring its files back to a turn (going back before a message). Nothing the
//! user sees in git moves: the commits are made through a temporary index (a copy of theirs), never on a branch, and a
//! restore only writes and removes files of the working tree; HEAD, the index, the branches and the stashes stay as they
//! were. The untracked files git does not ignore are kept too, up to a size; the ignored ones are never touched. Git runs
//! without any hook (those of the hooks folder and those a config names) and without signing, never inside a submodule
//! (its config is its own), and not at all in a repository whose config names a filter (clean / smudge commands run on
//! add and checkout), nor in the user's home folder or one that holds Snowkite's data folder.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, FileTimes};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::base::order;
use crate::files::guard::paths::real_path;

#[cfg(test)]
pub(crate) mod tests;

/// Checkpoints kept per session: older ones are pruned after each new one.
pub const CHECKPOINT_LIMIT: usize = 50;
/// An untracked file larger than this is left out of a checkpoint (and so never written nor removed by a restore).
pub const UNTRACKED_SIZE_LIMIT: u64 = 8 * 1024 * 1024;
/// At most this many untracked files per checkpoint.
const UNTRACKED_COUNT_LIMIT: usize = 5000;
/// At most this many bytes of untracked files per checkpoint, all of them together.
pub const UNTRACKED_TOTAL_LIMIT: u64 = 16 * 1024 * 1024;
/// Past this many bytes of modified tracked files, no checkpoint is kept: each one would copy them whole into `.git`.
pub const TRACKED_TOTAL_LIMIT: u64 = 32 * 1024 * 1024;
/// The untracked files left out that a checkpoint names, at most: past it, it only says there were more.
const SKIPPED_NAMED_LIMIT: usize = 5000;
/// The mode git gives a submodule: a commit of another repository, never a file to write or remove.
const SUBMODULE_MODE: &str = "160000";
/// Where git looks for hooks: nowhere.
const NO_HOOKS: &str = if cfg!(windows) { "core.hooksPath=NUL" } else { "core.hooksPath=/dev/null" };
/// Git's empty tree: what a repository without any commit is compared with.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const NAMESPACE: &str = "refs/atrium";
/// The ref that holds what the working tree is known to be now: what the next checkpoint counts its files against.
const CURRENT: &str = "current";
const IDENTITY: [(&str, &str); 4] =
    [("GIT_AUTHOR_NAME", "Snowkite"), ("GIT_AUTHOR_EMAIL", "snowkite@localhost"), ("GIT_COMMITTER_NAME", "Snowkite"), ("GIT_COMMITTER_EMAIL", "snowkite@localhost")];
const NOTE_TITLE: &str = "Snowkite checkpoint";
/// How long one git command may take.
const GIT_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint {
    /// its number in the session, from 1
    pub number: u64,
    /// files that differ from the state before (the last checkpoint or restore, else the last commit)
    pub files: u64,
    /// the oldest checkpoint of the session still kept
    pub oldest: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Restored {
    /// the checkpoint of the files as they were just before (to come back to them)
    pub before: Checkpoint,
    /// files written or removed
    pub files: u64,
}

/// What a checkpoint stays out of: a repository that is the user's home folder, or that holds Snowkite's data folder.
#[derive(Debug, Clone, Default)]
pub struct Guard {
    pub home: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
}

/// Why a checkpoint was not kept or the files not brought back. Nothing was written, unless `Interrupted`.
#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// no such checkpoint
    Gone,
    /// it was made in another folder than the repository it is asked in
    Elsewhere,
    NotRepository,
    /// checkpoints are not kept there
    Off,
    /// files the state before does not hold are in the way (ignored, too big, past the caps)
    Blocked(Vec<String>),
    /// the tracked files modified since the index weigh more than TRACKED_TOTAL_LIMIT
    TooBig,
    /// a restore that failed once it had begun: some files may be back and others not; `restored.before` keeps them all
    /// as they were
    Interrupted {
        restored: Restored,
        why: String,
    },
    /// what git or the disk said
    Said(String),
}

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        Self::Said(error.to_string())
    }
}

/// Runs the checkpoint work of one session one after the other (a turn's checkpoint, a restore, the drop when it goes).
#[derive(Default)]
pub struct Turns(RefCell<HashMap<String, Rc<tokio::sync::Mutex<()>>>>);

impl Turns {
    pub async fn run<T>(&self, session_id: &str, work: impl Future<Output = T>) -> T {
        // tokio's lock serves who waits in the order they asked
        let turn = self.0.borrow_mut().entry(session_id.to_owned()).or_default().clone();
        let done = {
            let _held = turn.lock().await;
            work.await
        };
        let mut turns = self.0.borrow_mut();
        // the list's and this one: nobody else waits
        if Rc::strong_count(&turn) == 2 {
            turns.remove(session_id);
        }
        done
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }
}

/// How a git command ended without its output: its exit code (None: it did not run to its end) and what it said.
struct GitFailed {
    code: Option<i32>,
    said: String,
}

impl From<GitFailed> for Failure {
    fn from(failed: GitFailed) -> Self {
        Self::Said(failed.said)
    }
}

/// git in `cwd`, without any hook, without signing, never waiting for a password.
async fn git(cwd: &Path, args: &[&str], env: &[(&str, &str)], input: &str) -> Result<String, GitFailed> {
    let off = hooks_off(cwd, env).await?;
    let env: Vec<(&str, &str)> = env.iter().copied().chain(off.iter().map(|(name, value)| (name.as_str(), value.as_str()))).collect();
    spawn_git(cwd, args, &env, input).await
}

/// The variables that turn off each hook a config names: git 2.54 and later runs those whatever core.hooksPath says, and
/// only a switch by their name stops them in every version. Through the environment, where a name may hold a "=".
async fn hooks_off(cwd: &Path, env: &[(&str, &str)]) -> Result<Vec<(String, String)>, GitFailed> {
    let named = match spawn_git(cwd, &["config", "-z", "--includes", "--name-only", "--get-regexp", r"^hook\..*\.(command|event)$"], env, "").await {
        Ok(named) => named,
        // none
        Err(failed) if failed.code == Some(1) => return Ok(Vec::new()),
        Err(failed) => return Err(failed),
    };
    let names: BTreeSet<&str> = listed(&named).filter_map(|key| key.rsplit_once('.')).map(|(hook, _)| hook).collect();
    // after those the server was itself started with
    let first = std::env::var("GIT_CONFIG_COUNT").ok().and_then(|count| count.parse::<usize>().ok()).unwrap_or(0);
    let mut off = vec![("GIT_CONFIG_COUNT".to_owned(), (first + names.len()).to_string())];
    for (at, hook) in (first..).zip(names) {
        off.push((format!("GIT_CONFIG_KEY_{at}"), format!("{hook}.enabled")));
        off.push((format!("GIT_CONFIG_VALUE_{at}"), "false".to_owned()));
    }
    Ok(off)
}

async fn spawn_git(cwd: &Path, args: &[&str], env: &[(&str, &str)], input: &str) -> Result<String, GitFailed> {
    let not_run = |said: String| GitFailed { code: None, said };
    let mut command = Command::new("git");
    command.args(["-c", "core.quotepath=off", "-c", "core.fsmonitor=false", "-c", NO_HOOKS, "-c", "commit.gpgSign=false"]).args(args).current_dir(cwd);
    command.envs([("GIT_OPTIONAL_LOCKS", "0"), ("LC_ALL", "C"), ("GIT_TERMINAL_PROMPT", "0")]).envs(env.iter().copied());
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let mut child = command.spawn().map_err(|error| not_run(error.to_string()))?;
    let stdin = child.stdin.take();
    let feed = async {
        if let Some(mut pipe) = stdin {
            // it may end without reading it all: its code tells
            let _ = pipe.write_all(input.as_bytes()).await;
        }
    };
    let (_, output) =
        tokio::time::timeout(GIT_LIMIT, async { tokio::join!(feed, child.wait_with_output()) }).await.map_err(|_| not_run(format!("git {} took too long", args[0])))?;
    let output = output.map_err(|error| not_run(error.to_string()))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let said = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let code = output.status.code();
    Err(GitFailed { code, said: if said.is_empty() { format!("git {} exited with {}", args[0], code.unwrap_or(-1)) } else { said } })
}

async fn run(cwd: &Path, args: &[&str]) -> Result<String, GitFailed> {
    git(cwd, args, &[], "").await
}

/// The names of a `-z` output.
fn listed(output: &str) -> impl Iterator<Item = &str> {
    output.split('\0').filter(|name| !name.is_empty())
}

/// Names for `--pathspec-file-nul` and `checkout-index --stdin -z`.
fn nul_ended(names: &[String]) -> String {
    names.iter().map(|name| format!("{name}\0")).collect()
}

fn text_of(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Whether a session's id can name refs (it always can for Snowkite's ids; anything else is refused rather than escaped).
pub fn valid_session_id(id: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    id.len() <= 100 && id.starts_with(|c: char| c.is_ascii_alphanumeric()) && id.chars().all(|c| word(c) || c == '-')
}

fn ref_of(session_id: &str, name: impl std::fmt::Display) -> String {
    format!("{NAMESPACE}/{session_id}/{name}")
}

/// A folder as git prints it (forward slashes, on Windows too), with this system's `separator`.
fn native_folder(printed: &str, separator: char) -> PathBuf {
    PathBuf::from(printed.replace('/', &separator.to_string()))
}

/// Where a file of the repository at `top` is on disk; None when its path leads outside.
fn file_in(top: &Path, file: &str) -> Option<PathBuf> {
    let inside = !file.is_empty() && Path::new(file).components().all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    inside.then(|| top.join(file))
}

/// The repository's root for a folder, or None outside any git repository.
pub async fn repository_of(cwd: &Path) -> Option<PathBuf> {
    let top = run(cwd, &["rev-parse", "--show-toplevel"]).await.ok()?;
    Some(top.trim()).filter(|top| !top.is_empty()).map(|top| native_folder(top, std::path::MAIN_SEPARATOR))
}

/// Whether a config the repository controls (its own, its worktree's, what they include) names a filter: none means exit 1.
/// The user's global and system filters (git-lfs) are theirs, run in every repository anyway.
async fn names_filters(top: &Path) -> bool {
    match run(top, &["config", "--show-scope", "--includes", "--get-regexp", r"^filter\."]).await {
        Ok(found) => found.lines().any(|line| !line.trim().is_empty() && !matches!(line.split('\t').next(), Some("global" | "system"))),
        Err(failed) => failed.code != Some(1),
    }
}

fn real(folder: &Path) -> PathBuf {
    real_path(folder).unwrap_or_else(|_| folder.to_path_buf())
}

/// Whether checkpoints may be kept in the repository at `top`: not the home folder, not around the data folder, no filter.
async fn checkpointable(top: &Path, guard: &Guard) -> bool {
    let root = real(top);
    if guard.home.as_deref().is_some_and(|home| real(home) == root) {
        return false;
    }
    if guard.data_dir.as_deref().is_some_and(|data| real(data).starts_with(&root)) {
        return false;
    }
    !names_filters(top).await
}

/// What a checkpoint says of itself, in its commit's message.
#[derive(Serialize, Deserialize)]
struct Note {
    /// the repository's root it was made in: it is never restored in another (a worktree's, in its main checkout)
    top: String,
    /// the untracked files that were there and it does not hold (too big, past the caps)
    #[serde(default)]
    skipped: Vec<String>,
    /// more were left out than it names
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    more: bool,
}

/// The message of a checkpoint's commit: its note on one line of ASCII, whatever encoding git is told to write in.
fn note_message(note: &Note) -> Result<String, Failure> {
    let json = serde_json::to_string(note).map_err(|error| Failure::Said(error.to_string()))?;
    let mut ascii = String::with_capacity(json.len());
    for c in json.chars() {
        match c.is_ascii() {
            true => ascii.push(c),
            false => c.encode_utf16(&mut [0; 2]).iter().for_each(|unit| ascii.push_str(&format!("\\u{unit:04x}"))),
        }
    }
    Ok(format!("{NOTE_TITLE}\n\n{ascii}\n"))
}

/// The note in a checkpoint's message; None when there is none to read.
fn parse_note(text: &str) -> Option<Note> {
    serde_json::from_str(text.trim()).ok()
}

async fn note_of(top: &Path, commit: &str) -> Result<Option<Note>, Failure> {
    let written = run(top, &["cat-file", "commit", commit]).await?;
    Ok(written.split_once(&format!("\n\n{NOTE_TITLE}\n\n")).and_then(|(_, note)| parse_note(note)))
}

/// A session's refs by their last name (a number, or CURRENT), each with whether it was made in the repository at `top`.
async fn session_refs(top: &Path, session_id: &str) -> Result<HashMap<String, bool>, Failure> {
    let output = run(top, &["for-each-ref", "--format=%(refname)%0a%(contents:body)", &format!("{NAMESPACE}/{session_id}/")]).await?;
    let top = text_of(top);
    let mut refs = HashMap::new();
    let mut name = String::new();
    for line in output.lines() {
        if line.starts_with(&format!("{NAMESPACE}/")) {
            line.rsplit('/').next().unwrap_or_default().clone_into(&mut name);
            refs.insert(name.clone(), false);
        } else if !line.is_empty() {
            refs.insert(name.clone(), parse_note(line).is_some_and(|note| note.top == top));
        }
    }
    Ok(refs)
}

fn numbers_of(refs: &HashMap<String, bool>, own: bool) -> Vec<u64> {
    let mut numbers: Vec<u64> = refs.iter().filter(|(_, made_here)| **made_here == own).filter_map(|(name, _)| name.parse().ok()).collect();
    numbers.sort_unstable();
    numbers
}

/// The numbers of a session's checkpoints made in the repository at `top`, oldest first.
pub async fn checkpoint_numbers(top: &Path, session_id: &str) -> Vec<u64> {
    session_refs(top, session_id).await.map(|refs| numbers_of(&refs, true)).unwrap_or_default()
}

async fn resolve_commit(top: &Path, reference: &str) -> Option<String> {
    let sha = run(top, &["rev-parse", "--verify", "--quiet", &format!("{reference}^{{commit}}")]).await.ok()?;
    Some(sha.trim().to_owned()).filter(|sha| !sha.is_empty())
}

/// A temporary folder for an index of its own, removed when dropped.
fn index_folder() -> Result<(tempfile::TempDir, String), Failure> {
    let folder = tempfile::Builder::new().prefix("snowkite-checkpoint-").tempdir()?;
    let index = text_of(&folder.path().join("index"));
    Ok((folder, index))
}

/// The untracked files git does not ignore: those small enough to keep, up to UNTRACKED_COUNT_LIMIT and
/// UNTRACKED_TOTAL_LIMIT, and the others.
async fn untracked_files(top: &Path) -> Result<(Vec<String>, Vec<String>), Failure> {
    let output = run(top, &["ls-files", "-z", "--others", "--exclude-standard"]).await?;
    let (mut kept, mut skipped) = (Vec::new(), Vec::new());
    let mut total = 0;
    for file in listed(&output) {
        if kept.len() >= UNTRACKED_COUNT_LIMIT {
            skipped.push(file.to_owned());
            continue;
        }
        let Ok(info) = fs::symlink_metadata(top.join(file)) else { continue };
        if !(info.is_symlink() || info.is_file()) {
            continue;
        }
        if info.len() > UNTRACKED_SIZE_LIMIT || total + info.len() > UNTRACKED_TOTAL_LIMIT {
            skipped.push(file.to_owned());
            continue;
        }
        total += info.len();
        kept.push(file.to_owned());
    }
    Ok((kept, skipped))
}

/// A copy of the user's index that keeps its modification time: git trusts the cached file times only when they are older
/// than the index itself, so a copy dated now would hide a file changed in the same second (racy git).
fn copy_index(from: &Path, to: &str) -> std::io::Result<()> {
    fs::copy(from, to)?;
    let info = fs::metadata(from)?;
    fs::File::options().write(true).open(to)?.set_times(FileTimes::new().set_accessed(info.accessed()?).set_modified(info.modified()?))
}

/// The tracked files that differ from the index, submodules left out: git would look inside them, running what their own
/// config names.
async fn modified_files(top: &Path, env: &[(&str, &str)]) -> Result<Vec<String>, Failure> {
    let _ = git(top, &["update-index", "-q", "--refresh"], env, "").await;
    let output = git(top, &["diff-files", "-z", "--name-only", "--ignore-submodules"], env, "").await?;
    // one in conflict is listed twice
    let files: BTreeSet<&str> = listed(&output).collect();
    Ok(files.into_iter().map(str::to_owned).collect())
}

/// Whether a folder on the way to `file` is a link: what is on disk there is not this file.
fn beyond_a_link(top: &Path, file: &str) -> bool {
    Path::new(file).ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty()).any(|folder| fs::symlink_metadata(top.join(folder)).is_ok_and(|info| info.is_symlink()))
}

/// Their bytes, as they are on disk.
fn size_of(top: &Path, files: &[String]) -> u64 {
    files.iter().filter_map(|file| fs::symlink_metadata(top.join(file)).ok()).filter(fs::Metadata::is_file).map(|info| info.len()).sum()
}

/// The tracked files the user told git not to look at (skip-worktree, assume-unchanged): what is on disk may be theirs
/// alone, and a checkpoint holds the index's version instead.
async fn hidden_files(top: &Path) -> Result<HashSet<String>, Failure> {
    let output = run(top, &["ls-files", "-v", "-z"]).await?;
    let hidden = listed(&output).filter(|entry| entry.starts_with(|flag: char| flag == 'S' || flag.is_ascii_lowercase()));
    Ok(hidden.filter_map(|entry| entry.get(2..)).map(str::to_owned).collect())
}

/// A commit of the working tree as it is now (tracked files, and the untracked ones kept), made without touching the
/// user's index.
async fn commit_working_tree(top: &Path, head: Option<&str>) -> Result<String, Failure> {
    let real_index = top.join(run(top, &["rev-parse", "--git-path", "index"]).await?.trim());
    let (_folder, index) = index_folder()?;
    let env = [("GIT_INDEX_FILE", index.as_str())];
    if copy_index(&real_index, &index).is_err()
        && let Some(head) = head
    {
        git(top, &["read-tree", head], &env, "").await?;
    }
    // a tracked folder replaced by a link: its files are gone, and `update-index` will only take them out by force
    let (linked, modified): (Vec<_>, Vec<_>) = modified_files(top, &env).await?.into_iter().partition(|file| beyond_a_link(top, file));
    if !linked.is_empty() {
        git(top, &["update-index", "--force-remove", "-z", "--stdin"], &env, &nul_ended(&linked)).await?;
    }
    if size_of(top, &modified) > TRACKED_TOTAL_LIMIT {
        return Err(Failure::TooBig);
    }
    // not `add -u`, which asks each submodule whether it changed
    if !modified.is_empty() {
        git(top, &["update-index", "--add", "--remove", "--replace", "-z", "--stdin"], &env, &nul_ended(&modified)).await?;
    }
    let (untracked, mut skipped) = untracked_files(top).await?;
    if !untracked.is_empty() {
        let list = format!("{index}.paths");
        fs::write(&list, nul_ended(&untracked))?;
        git(top, &["--literal-pathspecs", "add", "--pathspec-from-file", &list, "--pathspec-file-nul"], &env, "").await?;
    }
    let tree = git(top, &["write-tree"], &env, "").await?;
    let more = skipped.len() > SKIPPED_NAMED_LIMIT;
    skipped.truncate(SKIPPED_NAMED_LIMIT);
    let message = note_message(&Note { top: text_of(top), skipped, more })?;
    let mut args = vec!["commit-tree", tree.trim()];
    if let Some(head) = head {
        args.extend(["-p", head]);
    }
    args.extend(["-F", "-"]);
    Ok(git(top, &args, &IDENTITY, &message).await?.trim().to_owned())
}

struct Change {
    /// git's letter: A, M, D, T (another type)
    status: char,
    file: String,
    /// the content on the side of `to`
    blob: String,
    submodule: bool,
}

/// Files that differ between two commits (or trees), by path relative to the root.
async fn differences(top: &Path, from: &str, to: &str) -> Result<Vec<Change>, Failure> {
    let output = run(top, &["diff-tree", "-r", "-z", "--no-renames", "--raw", from, to]).await?;
    let mut fields = output.split('\0').skip_while(|field| !field.starts_with(':'));
    let mut found = Vec::new();
    while let (Some(about), Some(file)) = (fields.next(), fields.next()) {
        let words: Vec<&str> = about.trim_start_matches(':').split(' ').collect();
        if let [old_mode, new_mode, _, blob, status] = words[..]
            && let Some(status) = status.chars().next()
        {
            let submodule = old_mode == SUBMODULE_MODE || new_mode == SUBMODULE_MODE;
            found.push(Change { status, file: file.to_owned(), blob: blob.to_owned(), submodule });
        }
    }
    Ok(found)
}

async fn delete_refs(top: &Path, names: impl Iterator<Item = String>) -> Result<(), Failure> {
    let input: String = names.map(|name| format!("delete {name}\n")).collect();
    if !input.is_empty() {
        git(top, &["update-ref", "--stdin"], &[], &input).await?;
    }
    Ok(())
}

/// Keeps the last `keep` checkpoints of a session made in the repository at `top`, deleting the older ones and those made
/// in another folder; returns the oldest kept (0: none).
pub async fn prune_checkpoints(top: &Path, session_id: &str, keep: usize) -> Result<u64, Failure> {
    let refs = session_refs(top, session_id).await?;
    let numbers = numbers_of(&refs, true);
    let (gone, kept) = numbers.split_at(numbers.len().saturating_sub(keep));
    let elsewhere = numbers_of(&refs, false);
    delete_refs(top, gone.iter().chain(&elsewhere).map(|number| ref_of(session_id, number))).await?;
    Ok(kept.first().copied().unwrap_or(0))
}

/// What is in the way of a restore: on disk, but not in the state before. `folder`: it is on the path of the file.
struct Obstacle {
    step: String,
    folder: bool,
    plain: bool,
}

/// The files a restore would write or remove whose path exists on disk while the state before (`current`) does not hold
/// it, a folder on their way included: files git ignores, untracked ones past the caps, `hidden` ones.
async fn obstacles(top: &Path, current: &str, hidden: &HashSet<String>, files: &[&str]) -> Result<HashMap<String, Obstacle>, Failure> {
    let output = run(top, &["ls-tree", "-r", "-z", "--name-only", current]).await?;
    let held: HashSet<&str> = listed(&output).filter(|file| !hidden.contains(*file)).collect();
    let mut found = HashMap::new();
    for file in files {
        let ends = file.match_indices('/').map(|(at, _)| at).chain([file.len()]);
        for end in ends {
            let step = &file[..end];
            if held.contains(step) {
                continue;
            }
            let Ok(info) = fs::symlink_metadata(top.join(step)) else { break };
            if end == file.len() || !info.is_dir() {
                found.insert((*file).to_owned(), Obstacle { step: step.to_owned(), folder: end < file.len(), plain: info.is_file() });
                break;
            }
        }
    }
    Ok(found)
}

/// Whether two paths are the very same file on disk.
fn same_file(one: &Path, other: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!((fs::symlink_metadata(one), fs::symlink_metadata(other)), (Ok(one), Ok(other)) if one.ino() == other.ino() && one.dev() == other.dev())
    }
    #[cfg(not(unix))]
    {
        matches!((fs::canonicalize(one), fs::canonicalize(other)), (Ok(one), Ok(other)) if one == other)
    }
}

/// The files that are, on a disk that ignores case, the very file the restore removes under another case.
fn renamed_by_case<'a>(top: &Path, changes: &[&'a Change]) -> Vec<&'a str> {
    let removed: HashMap<String, &str> = changes.iter().filter(|change| change.status == 'D').map(|change| (change.file.to_lowercase(), change.file.as_str())).collect();
    changes
        .iter()
        .filter(|change| change.status != 'D')
        .filter(|change| removed.get(&change.file.to_lowercase()).is_some_and(|twin| same_file(&top.join(&change.file), &top.join(twin))))
        .map(|change| change.file.as_str())
        .collect()
}

/// Those of the changes whose file on disk already is what the restore would write.
async fn already_there(top: &Path, changes: &[&Change]) -> Result<HashSet<String>, Failure> {
    let asked: Vec<&&Change> = changes.iter().filter(|change| !change.file.contains('\n')).collect();
    if asked.is_empty() {
        return Ok(HashSet::new());
    }
    let input: String = asked.iter().map(|change| format!("{}\n", change.file)).collect();
    let blobs = git(top, &["hash-object", "--stdin-paths"], &[], &input).await?;
    Ok(asked.iter().zip(blobs.lines()).filter(|(change, blob)| change.blob == *blob).map(|(change, _)| change.file.clone()).collect())
}

/// Those of `files` the .gitignore files of a commit ignore (and the user's own excludes), whatever the ones on disk say
/// now.
async fn ignored_at(top: &Path, commit: &str, files: &[String]) -> Result<HashSet<String>, Failure> {
    if files.is_empty() {
        return Ok(HashSet::new());
    }
    let output = run(top, &["ls-tree", "-r", "-z", "--name-only", commit]).await?;
    let rules: Vec<String> = listed(&output).filter(|file| file.rsplit('/').next() == Some(".gitignore")).map(str::to_owned).collect();
    let repository = run(top, &["rev-parse", "--absolute-git-dir"]).await?;
    let (folder, index) = index_folder()?;
    let tree = folder.path().join("tree");
    fs::create_dir(&tree)?;
    if !rules.is_empty() {
        let env = [("GIT_INDEX_FILE", index.as_str())];
        git(top, &["read-tree", commit], &env, "").await?;
        let prefix = format!("--prefix={}/", text_of(&tree));
        git(top, &["checkout-index", "-f", &prefix, "-z", "--stdin"], &env, &nul_ended(&rules)).await?;
    }
    let tree_text = text_of(&tree);
    let env = [("GIT_DIR", repository.trim()), ("GIT_WORK_TREE", tree_text.as_str())];
    match git(&tree, &["check-ignore", "--no-index", "-z", "--stdin"], &env, &nul_ended(files)).await {
        Ok(ignored) => Ok(listed(&ignored).map(str::to_owned).collect()),
        // none of them
        Err(failed) if failed.code == Some(1) => Ok(HashSet::new()),
        Err(failed) => Err(failed.into()),
    }
}

/// What a restore writes and removes.
struct Plan {
    written: Vec<String>,
    removed: Vec<String>,
    files: u64,
}

/// What a restore has to write and remove to go from the working tree (`current`, a commit of it) to `target`. Left as
/// they are: submodules, the files that were there at `target` without being kept (ignored then, or too big), those
/// already as they should be, and the hidden ones missing on disk (a sparse checkout). Failure::Blocked otherwise.
async fn restore_plan(top: &Path, current: &str, target: &str) -> Result<Plan, Failure> {
    let hidden = hidden_files(top).await?;
    let mut changes = differences(top, current, target).await?;
    changes.retain(|change| !change.submodule && !(hidden.contains(&change.file) && fs::symlink_metadata(top.join(&change.file)).is_err()));
    let gone: Vec<String> = changes.iter().filter(|change| change.status == 'D').map(|change| change.file.clone()).collect();
    let note = note_of(top, target).await?;
    let left: HashSet<String> = match note {
        Some(note) if note.more => gone.into_iter().collect(),
        note => {
            let mut left = ignored_at(top, target, &gone).await?;
            left.extend(note.map(|note| note.skipped).unwrap_or_default());
            left
        }
    };
    let wanted: Vec<&Change> = changes.iter().filter(|change| change.status != 'D' || !left.contains(&change.file)).collect();
    let files: Vec<&str> = wanted.iter().map(|change| change.file.as_str()).collect();
    let mut in_the_way = obstacles(top, current, &hidden, &files).await?;
    for file in renamed_by_case(top, &wanted) {
        in_the_way.remove(file);
    }
    let plain: Vec<&Change> =
        wanted.iter().copied().filter(|change| change.status != 'D' && in_the_way.get(&change.file).is_some_and(|obstacle| obstacle.plain && !obstacle.folder)).collect();
    let same = already_there(top, &plain).await?;
    let mut blocked: Vec<String> = in_the_way.into_iter().filter(|(file, _)| !same.contains(file)).map(|(_, obstacle)| obstacle.step).collect();
    if !blocked.is_empty() {
        blocked.sort_by(|a, b| order::compare(a, b));
        blocked.dedup();
        return Err(Failure::Blocked(blocked));
    }
    let kept: Vec<&Change> = wanted.into_iter().filter(|change| !same.contains(&change.file)).collect();
    Ok(Plan {
        written: kept.iter().filter(|change| change.status != 'D').map(|change| change.file.clone()).collect(),
        removed: kept.iter().filter(|change| matches!(change.status, 'D' | 'T')).map(|change| change.file.clone()).collect(),
        files: kept.len() as u64,
    })
}

/// Deletes every checkpoint of a session (it is switched off): their commits go with git's next gc.
pub async fn drop_checkpoints(cwd: &Path, session_id: &str) -> Result<(), Failure> {
    if !valid_session_id(session_id) {
        return Ok(());
    }
    let Some(top) = repository_of(cwd).await else { return Ok(()) };
    let refs = run(&top, &["for-each-ref", "--format=%(refname)", &format!("{NAMESPACE}/{session_id}/")]).await?;
    delete_refs(&top, refs.lines().filter(|line| !line.is_empty()).map(str::to_owned)).await
}

/// Names `commit` the session's next checkpoint, past `floor` when it has none left (its thread may name older ones).
async fn record(top: &Path, session_id: &str, commit: &str, head: Option<&str>, keep: usize, floor: impl Future<Output = u64>) -> Result<Checkpoint, Failure> {
    let refs = session_refs(top, session_id).await?;
    let known = numbers_of(&refs, true).into_iter().chain(numbers_of(&refs, false)).max();
    let current = match refs.get(CURRENT) {
        Some(true) => resolve_commit(top, &ref_of(session_id, CURRENT)).await,
        _ => None,
    };
    let before = current.as_deref().or(head).unwrap_or(EMPTY_TREE);
    let files = differences(top, before, commit).await?.len() as u64;
    let number = match known {
        Some(known) => known,
        None => floor.await,
    } + 1;
    let update = format!("update {} {commit}\nupdate {} {commit}\n", ref_of(session_id, number), ref_of(session_id, CURRENT));
    git(top, &["update-ref", "--stdin"], &[], &update).await?;
    Ok(Checkpoint { number, files, oldest: prune_checkpoints(top, session_id, keep).await? })
}

/// Keeps what the session's repository holds now as its next checkpoint. None when its folder is not in a git repository,
/// or in one where checkpoints are not kept (`guard`, a filter). `floor`: the highest number its thread names, asked when
/// none is left in the repository.
pub async fn take_checkpoint(cwd: &Path, session_id: &str, keep: usize, guard: &Guard, floor: impl Future<Output = u64>) -> Result<Option<Checkpoint>, Failure> {
    if !valid_session_id(session_id) {
        return Ok(None);
    }
    let Some(top) = repository_of(cwd).await else { return Ok(None) };
    if !checkpointable(&top, guard).await {
        return Ok(None);
    }
    let head = resolve_commit(&top, "HEAD").await;
    let commit = commit_working_tree(&top, head.as_deref()).await?;
    record(&top, session_id, &commit, head.as_deref(), keep, floor).await.map(Some)
}

/// Removes a file and the folders it leaves empty, up to the repository's root.
fn remove_file(top: &Path, file: &str) -> std::io::Result<()> {
    let Some(target) = file_in(top, file) else { return Ok(()) };
    match fs::remove_file(&target) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    for folder in target.ancestors().skip(1).take_while(|folder| *folder != top && folder.starts_with(top)) {
        if fs::remove_dir(folder).is_err() {
            break;
        }
    }
    Ok(())
}

async fn restorable(cwd: &Path, session_id: &str, number: u64, guard: &Guard) -> Result<(PathBuf, String), Failure> {
    if !valid_session_id(session_id) || number < 1 {
        return Err(Failure::Gone);
    }
    let top = repository_of(cwd).await.ok_or(Failure::NotRepository)?;
    if !checkpointable(&top, guard).await {
        return Err(Failure::Off);
    }
    let target = resolve_commit(&top, &ref_of(session_id, number)).await.ok_or(Failure::Gone)?;
    if note_of(&top, &target).await?.is_none_or(|note| note.top != text_of(&top)) {
        return Err(Failure::Elsewhere);
    }
    Ok((top, target))
}

async fn write_back(top: &Path, target: &str, plan: &Plan) -> Result<(), Failure> {
    for file in &plan.removed {
        remove_file(top, file)?;
    }
    if plan.written.is_empty() {
        return Ok(());
    }
    let (_folder, index) = index_folder()?;
    let env = [("GIT_INDEX_FILE", index.as_str())];
    git(top, &["read-tree", target], &env, "").await?;
    git(top, &["checkout-index", "-f", "-z", "--stdin"], &env, &nul_ended(&plan.written)).await?;
    Ok(())
}

/// Brings the files of the session's repository back to checkpoint `number`: what differs is written back, what was not
/// there is removed (restore_plan says what is left alone). The state before is kept first as a new checkpoint.
pub async fn restore_checkpoint(cwd: &Path, session_id: &str, number: u64, keep: usize, guard: &Guard) -> Result<Restored, Failure> {
    let (top, target) = restorable(cwd, session_id, number, guard).await?;
    let head = resolve_commit(&top, "HEAD").await;
    let current = commit_working_tree(&top, head.as_deref()).await?;
    let plan = restore_plan(&top, &current, &target).await?;
    let before = record(&top, session_id, &current, head.as_deref(), keep + 1, async { 0 }).await?;
    let done = async {
        write_back(&top, &target, &plan).await?;
        run(&top, &["update-ref", &ref_of(session_id, CURRENT), &target]).await?;
        prune_checkpoints(&top, session_id, keep).await
    };
    match done.await {
        Ok(oldest) => Ok(Restored { before: Checkpoint { oldest, ..before }, files: plan.files }),
        Err(error) => {
            let why = match error {
                Failure::Said(why) => why,
                other => format!("{other:?}"),
            };
            Err(Failure::Interrupted { restored: Restored { before, files: plan.files }, why })
        }
    }
}

/// The files a restore to checkpoint `number` would write or remove, nothing changed; fails as restore_checkpoint does.
pub async fn preview_checkpoint(cwd: &Path, session_id: &str, number: u64, guard: &Guard) -> Result<Vec<String>, Failure> {
    let (top, target) = restorable(cwd, session_id, number, guard).await?;
    let head = resolve_commit(&top, "HEAD").await;
    let current = commit_working_tree(&top, head.as_deref()).await?;
    let plan = restore_plan(&top, &current, &target).await?;
    let mut files: Vec<String> = plan.written.into_iter().chain(plan.removed).collect();
    files.sort_by(|a, b| order::compare(a, b));
    files.dedup();
    Ok(files)
}
