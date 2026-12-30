//! The repositories a session works in, for the Git panel: what is not committed (its own files apart from the others),
//! the branch's commits, how far it is from its base, and what the user does there: commit the files they ticked, push,
//! take the base in, put a file back. Nothing here is asked of an agent: a click runs git itself, never with --force.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;
use std::thread::LocalKey;
use std::time::{Duration, Instant};

use fancy_regex::Regex;
use shared::types::{GitCommit, GitFile, GitFileStatus, GitOperation, GitOutcome, GitRange, GitRemote, GitRepo, Num, RefusedStep};

use super::changes::{apart, cut_patch, parse_numstat, split_patch, units, untracked};
use super::remotes::{ASKED, Remotes, repository_of};
use super::words::words;
use super::worktrees::exec::{Ran, exec, git};
use super::worktrees::starts::push_target;
use crate::base::config::resolve;
use crate::base::secrets::random_id;
use crate::base::{order, text};

#[cfg(test)]
#[path = "repo_tests.rs"]
mod tests;

const READ_TIMEOUT: Duration = Duration::from_secs(15);
/// a commit runs the repository's hooks (a lint, the tests)
const HOOKS_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const NETWORK_TIMEOUT: Duration = Duration::from_secs(2 * 60);
const MOST_OUTPUT: usize = 32 * 1024 * 1024;
const FILE_LIMIT: usize = 300;
/// counted in UTF-16 units, as the page does
const TOTAL_LIMIT: usize = 900 * 1024;
const COMMIT_LIMIT: usize = 50;
const OUTPUT_LINES: usize = 40;
const REMEMBERED: Duration = Duration::from_secs(30);
const UNDO_LIMIT: usize = 30;
const UNDO_BYTES: u64 = 20 * 1024 * 1024;
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// What a command of git runs with.
#[derive(Default)]
struct With<'a> {
    input: Option<&'a str>,
    limit: Option<Duration>,
    /// it may take the locks of the repository
    writes: bool,
}

/// Runs git without a shell; never fails, never prompts. A path is always taken as written, never as a pattern.
async fn run(cwd: &Path, args: &[&str], with: With<'_>) -> Ran {
    let mut command = git(cwd, args);
    command.envs([("GIT_LITERAL_PATHSPECS", "1"), ("GIT_EDITOR", "true")]);
    if with.writes {
        command.env_remove("GIT_OPTIONAL_LOCKS");
    }
    exec(command, with.input, with.limit.unwrap_or(READ_TIMEOUT), MOST_OUTPUT).await
}

async fn write(cwd: &Path, args: &[&str]) -> Ran {
    run(cwd, args, With { writes: true, ..With::default() }).await
}

/// What git printed; None when it failed.
async fn read(cwd: &Path, args: &[&str]) -> Option<String> {
    let ran = run(cwd, args, With::default()).await;
    (ran.code == 0).then_some(ran.stdout)
}

/// Whether git's command ends well.
pub async fn succeeds(root: &str, args: &[&str]) -> bool {
    run(Path::new(root), args, With::default()).await.code == 0
}

/// The remotes a branch works with, as git's configuration says.
pub async fn remotes_of(root: &str, branch: &str) -> Remotes {
    Remotes::read(&read(Path::new(root), &ASKED).await.unwrap_or_default(), branch)
}

/// The repository on a forge a pull request of this branch goes to.
pub async fn project_of(root: &str, remotes: &Remotes) -> Option<GitRemote> {
    repository_of(read(Path::new(root), &["remote", "get-url", &remotes.base]).await.as_deref())
}

/// The repository on a forge this branch is pushed to.
pub async fn pushed_to(root: &str, remotes: &Remotes) -> Option<GitRemote> {
    let address = read(Path::new(root), &["remote", "get-url", &remotes.push]).await;
    repository_of(Some(address.as_deref().unwrap_or(&remotes.push)))
}

fn lines(text: Option<&str>) -> Vec<&str> {
    text.unwrap_or_default().split('\n').filter(|line| !line.is_empty()).collect()
}

fn fields(text: Option<&str>) -> Vec<String> {
    text.unwrap_or_default().split('\0').filter(|field| !field.is_empty()).map(str::to_owned).collect()
}

fn count(text: Option<&str>) -> usize {
    text.and_then(|text| text::trim(text).parse().ok()).unwrap_or(0)
}

fn full(root: &str, name: &str) -> String {
    resolve(&Path::new(root).join(name).to_string_lossy()).to_string_lossy().into_owned()
}

type Kept = RefCell<HashMap<String, (Instant, Option<String>)>>;

/// A read that hardly ever changes, kept for a short while: a panel asks it for every folder and every file.
async fn remembered(kept: &'static LocalKey<Kept>, key: &str, work: impl Future<Output = Option<String>>) -> Option<String> {
    let known = kept.with(|kept| kept.borrow().get(key).filter(|(at, _)| at.elapsed() < REMEMBERED).map(|(_, answer)| answer.clone()));
    if let Some(answer) = known {
        return answer;
    }
    let answer = work.await;
    kept.with(|kept| {
        let mut kept = kept.borrow_mut();
        if kept.len() > 500 {
            kept.clear();
        }
        kept.insert(key.to_owned(), (Instant::now(), answer.clone()));
    });
    answer
}

thread_local! {
    static ROOTS: Kept = RefCell::default();
    static BASES: Kept = RefCell::default();
    static QUEUES: RefCell<HashMap<String, Rc<tokio::sync::Mutex<()>>>> = RefCell::default();
}

/// What a refused command said, its last lines, without the colours of a hook.
pub fn last_words(stdout: &str, stderr: &str) -> String {
    static COLOURS: LazyLock<Regex> = LazyLock::new(|| Regex::new("\u{1b}\\[[0-9;]*[A-Za-z]").expect("a valid pattern"));
    let said = format!("{stdout}\n{stderr}");
    let plain = COLOURS.replace_all(&said, "");
    let kept: Vec<&str> = plain.split('\n').map(str::trim_end).filter(|line| !line.is_empty()).collect();
    text::slice(&kept[kept.len().saturating_sub(OUTPUT_LINES)..].join("\n"), -4000, None)
}

fn said(ran: &Ran) -> String {
    last_words(&ran.stdout, &ran.stderr)
}

/// The root of the repository holding a folder, None out of any.
pub async fn root_of(folder: &Path) -> Option<String> {
    let work = async {
        let root = read(folder, &["rev-parse", "--show-toplevel"]).await?;
        // on Windows git writes C:/a/b, every other path here is C:\a\b
        Some(text::trim(&root)).filter(|root| !root.is_empty()).map(|root| resolve(root).to_string_lossy().into_owned())
    };
    remembered(&ROOTS, &folder.to_string_lossy(), work).await
}

/// A changed file of `git status --porcelain -z`.
pub struct Status {
    pub code: String,
    pub path: String,
}

/// A rename counts as its new file, and its old one as deleted.
pub fn parse_status(text: &str) -> Vec<Status> {
    let mut found = Vec::new();
    let mut parts = text.split('\0');
    while let Some(entry) = parts.next() {
        let (Some(code), Some(path)) = (entry.get(..2), entry.get(3..).filter(|path| !path.is_empty())) else { continue };
        found.push(Status { code: code.to_owned(), path: path.to_owned() });
        if (code.contains('R') || code.contains('C'))
            && let Some(from) = parts.next().filter(|from| !from.is_empty() && code.contains('R'))
        {
            found.push(Status { code: "D ".to_owned(), path: from.to_owned() });
        }
    }
    found
}

/// `git status` as the panel and the shell's own files read it.
pub async fn status_of(root: &str) -> Option<String> {
    read(Path::new(root), &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--ignore-submodules=all"]).await
}

fn status_word(code: &str) -> GitFileStatus {
    if ["DD", "AU", "UD", "UA", "DU", "AA", "UU"].contains(&code) {
        GitFileStatus::Conflict
    } else if code == "??" || code.contains('A') {
        GitFileStatus::Added
    } else if code.contains('D') {
        GitFileStatus::Deleted
    } else {
        GitFileStatus::Modified
    }
}

fn file(path: String, status: GitFileStatus, mine: bool) -> GitFile {
    GitFile { path, status, added: Num(0.0), removed: Num(0.0), patch: String::new(), binary: false, truncated: false, mine, by: None }
}

/// A file git does not know yet, as an addition of all its lines; `deleted` when it is gone meanwhile.
async fn new_file(root: &str, name: &str, mine: bool) -> GitFile {
    let target = full(root, name);
    let found = apart(move || untracked(target)).await;
    let status = if found.status == shared::types::FileStatus::Deleted { GitFileStatus::Deleted } else { GitFileStatus::Added };
    GitFile { added: found.added, removed: found.removed, patch: found.patch, binary: found.binary, truncated: found.truncated, ..file(name.to_owned(), status, mine) }
}

/// Keeps a list's patches within what one message should carry.
fn capped(mut files: Vec<GitFile>) -> Vec<GitFile> {
    let mut budget = TOTAL_LIMIT;
    for file in &mut files {
        let length = units(&file.patch);
        if length <= budget {
            budget -= length;
        } else {
            file.patch.clear();
            file.truncated = true;
        }
    }
    files
}

/// Counts, patches and letters of a diff, by path.
struct Diffs {
    numstat: String,
    patch: String,
    letters: String,
}

impl Diffs {
    async fn of(root: &str, revisions: &[&str], paths: &[&str]) -> Self {
        let folder = Path::new(root);
        let args = |what: &'static str| [&["diff"][..], revisions, &["--no-color", "--no-ext-diff", "--no-renames", what, "--"], paths].concat();
        let (numstat, patch, letters) = (args("--numstat"), args("-U3"), args("--name-status"));
        let (numstat, patch, letters) = tokio::join!(read(folder, &numstat), read(folder, &patch), read(folder, &letters));
        Self { numstat: numstat.unwrap_or_default(), patch: patch.unwrap_or_default(), letters: letters.unwrap_or_default() }
    }
}

/// Which branch a repository's work goes back to: the one said, else the remote's own default, else main or master.
pub async fn base_of(root: &str, said: Option<&str>) -> Option<String> {
    if let Some(said) = said {
        return Some(said.to_owned());
    }
    let work = async {
        let folder = Path::new(root);
        let remotes = remotes_of(root, "").await;
        for remote in [remotes.base.as_str(), "origin"] {
            let head = read(folder, &["symbolic-ref", "--short", "-q", &format!("refs/remotes/{remote}/HEAD")]).await.unwrap_or_default();
            let head = text::trim(&head);
            if !head.is_empty() {
                return Some(head.strip_prefix(&format!("{remote}/")).unwrap_or(head).to_owned());
            }
        }
        for name in ["main", "master", "develop"] {
            if base_ref(root, &remotes.base, name).await.is_some() {
                return Some(name.to_owned());
            }
        }
        None
    };
    remembered(&BASES, root, work).await
}

/// The ref a base is compared by: the remote's when there is one, since that is where a pull request goes.
async fn base_ref(root: &str, remote: &str, base: &str) -> Option<String> {
    for reference in [format!("refs/remotes/{remote}/{base}"), format!("refs/heads/{base}")] {
        if read(Path::new(root), &["rev-parse", "--verify", "--quiet", &reference]).await.is_some() {
            return Some(reference);
        }
    }
    None
}

async fn operation_of(root: &str) -> Option<GitOperation> {
    let folder = read(Path::new(root), &["rev-parse", "--absolute-git-dir"]).await?;
    let folder = PathBuf::from(text::trim(&folder));
    let has = |name: &str| folder.join(name).exists();
    if has("rebase-merge") || has("rebase-apply") {
        Some(GitOperation::Rebase)
    } else if has("MERGE_HEAD") {
        Some(GitOperation::Merge)
    } else if has("CHERRY_PICK_HEAD") {
        Some(GitOperation::CherryPick)
    } else if has("REVERT_HEAD") {
        Some(GitOperation::Revert)
    } else {
        None
    }
}

/// Whose the changed files are, by their full path.
#[derive(Clone, Copy)]
pub struct Whose<'a> {
    /// those the session wrote; None: all of the folder is its own (its worktree)
    pub mine: Option<&'a HashSet<String>>,
    /// who wrote the others
    pub others: Option<&'a HashMap<String, String>>,
}

/// All that the panel says of one repository.
pub async fn read_repo(root: &str, whose: Whose<'_>, said_base: Option<&str>) -> GitRepo {
    let folder = Path::new(root);
    let branch = Some(branch_of(root).await).filter(|branch| !branch.is_empty());
    let remotes = remotes_of(root, branch.as_deref().unwrap_or_default()).await;
    let (status, base, operation, remote, first) =
        tokio::join!(status_of(root), base_of(root, said_base), operation_of(root), project_of(root, &remotes), read(folder, &["rev-parse", "--verify", "--quiet", "HEAD"]),);
    let has_commits = first.is_some_and(|first| !text::trim(&first).is_empty());
    let owns = |name: &str| whose.mine.is_none_or(|mine| mine.contains(&full(root, name)));
    let mut entries = parse_status(status.as_deref().unwrap_or_default());
    let all = entries.len();
    entries.sort_by(|a, b| owns(&b.path).cmp(&owns(&a.path)).then_with(|| order::compare(&a.path, &b.path)));
    entries.truncate(FILE_LIMIT);
    let known: Vec<&str> = entries.iter().filter(|entry| entry.code != "??").map(|entry| entry.path.as_str()).collect();
    let head = if has_commits { "HEAD" } else { EMPTY_TREE };
    let diffs = if known.is_empty() { None } else { Some(Diffs::of(root, &[head], &known).await) };
    let counts = diffs.as_ref().map(|diffs| parse_numstat(&diffs.numstat)).unwrap_or_default();
    let patches = diffs.as_ref().map(|diffs| split_patch(&diffs.patch)).unwrap_or_default();
    let mut files = Vec::new();
    for entry in &entries {
        let mine = owns(&entry.path);
        let mut found = if entry.code == "??" {
            new_file(root, &entry.path, mine).await
        } else {
            let mut found = file(entry.path.clone(), status_word(&entry.code), mine);
            let counted = counts.get(entry.path.as_str());
            (found.added, found.removed) = counted.map_or((Num(0.0), Num(0.0)), |counted| (Num(counted.added), Num(counted.removed)));
            if counted.is_some_and(|counted| counted.binary) {
                found.binary = true;
            } else {
                (found.patch, found.truncated) = cut_patch(patches.get(entry.path.as_str()).copied().unwrap_or_default().to_owned());
            }
            found
        };
        if !mine {
            found.by = whose.others.and_then(|others| others.get(&full(root, &entry.path)).cloned());
        }
        files.push(found);
    }
    let from = match &base {
        Some(base) => base_ref(root, &remotes.base, base).await,
        None => None,
    };
    let remote_branch = branch.as_ref().map(|branch| format!("refs/remotes/{}/{branch}", remotes.push));
    let upstream = match &remote_branch {
        Some(reference) => read(folder, &["rev-parse", "--verify", "--quiet", reference]).await.map(|_| reference.clone()),
        None => None,
    };
    let on_base = branch.is_some() && branch == base;
    let since = if on_base { upstream.clone() } else { from.clone() };
    let range = since.as_ref().map(|since| format!("{since}..HEAD"));
    let (mut log, mut behind, mut unpushed) = (None, None, None);
    if has_commits {
        if let Some(range) = &range {
            let format = ["log", "--no-color", "--max-count", &COMMIT_LIMIT.to_string(), "--first-parent", "--format=%H%x1f%s%x1f%an%x1f%at", range];
            log = read(folder, &format).await;
        }
        let ahead = match (&from, &upstream, on_base) {
            (Some(from), _, false) => Some(from),
            (_, Some(_), true) => since.as_ref(),
            _ => None,
        };
        if let Some(ahead) = ahead {
            behind = read(folder, &["rev-list", "--count", &format!("HEAD..{ahead}")]).await;
        }
        let missing = upstream.as_ref().map(|upstream| format!("{upstream}..HEAD")).or_else(|| range.clone());
        if let Some(missing) = &missing {
            unpushed = read(folder, &["rev-list", missing]).await;
        }
    }
    let local: HashSet<&str> = lines(unpushed.as_deref()).into_iter().collect();
    let commits = lines(log.as_deref())
        .into_iter()
        .map(|line| {
            let mut parts = line.split('\u{1f}');
            let mut next = || parts.next().unwrap_or_default().to_owned();
            let (sha, subject, author, at) = (next(), next(), next(), next());
            let pushed = !local.contains(sha.as_str());
            GitCommit { sha, subject, author, at: Num(at.parse::<f64>().unwrap_or(0.0) * 1000.0), pushed }
        })
        .collect();
    let name = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    GitRepo {
        root: root.to_owned(),
        name,
        branch,
        base,
        on_base,
        behind: Num(count(behind.as_deref()) as f64),
        unpushed: Num(local.len() as f64),
        published: upstream.is_some(),
        remote,
        operation,
        files: capped(files),
        more: Num((all - entries.len()) as f64),
        commits,
        reviewed: None,
        flight: None,
        options: None,
    }
}

fn is_sha(sha: &str) -> bool {
    (7..=64).contains(&sha.len()) && sha.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The files of a range other than what is not committed: the whole branch (its uncommitted work too, the session's only
/// when `mine` is given), one commit, or since a commit.
pub async fn range_files(root: &str, range: &GitRange, base: Option<&str>, mine: Option<&HashSet<String>>) -> Vec<GitFile> {
    let folder = Path::new(root);
    let (revisions, start, live) = match range {
        GitRange::Commit { sha } => {
            if !is_sha(sha) {
                return Vec::new();
            }
            let parent = read(folder, &["rev-parse", "--verify", "--quiet", &format!("{sha}^")]).await;
            let parent = parent.map(|parent| text::trim(&parent).to_owned()).filter(|parent| !parent.is_empty()).unwrap_or_else(|| EMPTY_TREE.to_owned());
            (vec![parent, sha.clone()], String::new(), false)
        }
        GitRange::Since { sha } => {
            if !is_sha(sha) {
                return Vec::new();
            }
            (vec![sha.clone()], sha.clone(), true)
        }
        GitRange::Branch => {
            let reference = match base_of(root, base).await {
                Some(name) => base_ref(root, &remotes_of(root, "").await.base, &name).await,
                None => None,
            };
            let Some(reference) = reference else { return Vec::new() };
            let Some(start) = read(folder, &["merge-base", &reference, "HEAD"]).await.map(|start| text::trim(&start).to_owned()).filter(|start| !start.is_empty()) else {
                return Vec::new();
            };
            (vec![start.clone()], start, true)
        }
    };
    let revisions: Vec<&str> = revisions.iter().map(String::as_str).collect();
    let committed_of = ["diff", "--name-only", "--no-renames", "-z", &start, "HEAD", "--"];
    let (diffs, committed, others) =
        tokio::join!(Diffs::of(root, &revisions, &[]), async { if live && mine.is_some() { read(folder, &committed_of).await } else { None } }, async {
            if live { read(folder, &["ls-files", "-z", "--others", "--exclude-standard"]).await } else { None }
        },);
    let letters: HashMap<&str, &str> = lines(Some(&diffs.letters)).into_iter().filter_map(|line| line.split_once('\t').map(|(letter, name)| (name, letter))).collect();
    let patches = split_patch(&diffs.patch);
    let mut files: Vec<GitFile> = parse_numstat(&diffs.numstat)
        .into_iter()
        .map(|(name, counted)| {
            let status = match letters.get(name) {
                Some(&"A") => GitFileStatus::Added,
                Some(&"D") => GitFileStatus::Deleted,
                Some(&"U") => GitFileStatus::Conflict,
                _ => GitFileStatus::Modified,
            };
            let mut found = GitFile { added: Num(counted.added), removed: Num(counted.removed), ..file(name.to_owned(), status, true) };
            if counted.binary {
                found.binary = true;
            } else {
                (found.patch, found.truncated) = cut_patch(patches.get(name).copied().unwrap_or_default().to_owned());
            }
            found
        })
        .collect();
    if live {
        // what another session has not committed is not this one's work, whatever the range
        let theirs = |name: &str| mine.is_some_and(|mine| !mine.contains(&full(root, name)));
        if mine.is_some() {
            let committed: HashSet<String> = fields(committed.as_deref()).into_iter().collect();
            files.retain(|each| committed.contains(&each.path) || !theirs(&each.path));
        }
        for name in fields(others.as_deref()).into_iter().take(FILE_LIMIT) {
            if theirs(&name) {
                continue;
            }
            let found = new_file(root, &name, true).await;
            if found.status != GitFileStatus::Deleted {
                files.push(found);
            }
        }
    }
    files.sort_by(|a, b| order::compare(&a.path, &b.path));
    files.truncate(FILE_LIMIT);
    capped(files)
}

pub fn done() -> GitOutcome {
    GitOutcome { ok: true, undo: None, text: None, title: None, url: None, why: None, refused: None, conflict: None }
}

pub fn failed(why: impl Into<String>) -> GitOutcome {
    GitOutcome { ok: false, why: Some(why.into()), ..done() }
}

fn refused(step: RefusedStep, why: String) -> GitOutcome {
    GitOutcome { refused: Some(step), ..failed(why) }
}

/// A branch's name git takes.
async fn valid_branch(root: &str, name: &str) -> bool {
    !name.starts_with('-') && succeeds(root, &["check-ref-format", "--branch", name]).await
}

/// One write at a time in a repository.
pub async fn in_turn<T>(root: &str, work: impl Future<Output = T>) -> T {
    let queue = QUEUES.with(|queues| queues.borrow_mut().entry(root.to_owned()).or_default().clone());
    let turn = queue.lock().await;
    let answer = work.await;
    drop(turn);
    // the map and this one: nobody waits any more
    if Rc::strong_count(&queue) == 2 {
        QUEUES.with(|queues| queues.borrow_mut().remove(root));
    }
    answer
}

async fn open_conflicts(root: &str) -> Vec<String> {
    fields(read(Path::new(root), &["diff", "--name-only", "-z", "--diff-filter=U"]).await.as_deref())
}

/// Commits the files given and nothing else, whatever else is staged; the hooks run, and a refusal keeps everything as
/// it was.
pub async fn commit_files(root: &str, message: &str, files: &[String], branch: Option<&str>) -> GitOutcome {
    let (folder, message) = (Path::new(root), text::trim(message));
    if message.is_empty() {
        return failed(words().no_message);
    }
    let operation = operation_of(root).await;
    if files.is_empty() && operation.is_none() {
        return failed(words().no_files);
    }
    if operation.is_some() {
        let open = open_conflicts(root).await;
        if !open.is_empty() {
            return GitOutcome { conflict: Some(open.clone()), ..failed((words().still_conflicts)(open.len())) };
        }
    }
    if let Some(branch) = branch.filter(|branch| !branch.is_empty()) {
        if !valid_branch(root, branch).await {
            return failed((words().bad_branch)(branch));
        }
        let made = write(folder, &["switch", "-c", branch]).await;
        if made.code != 0 {
            return failed(said(&made));
        }
    }
    // `git add` stops on a deletion an earlier try already staged; `update-index` takes it again. Files still there stay
    // with `git add`, which refuses an ignored one. Neither is run on an empty list: `add -A` would then take everything.
    let (there, gone): (Vec<&String>, Vec<&String>) = files.iter().partition(|file| folder.join(file).symlink_metadata().is_ok());
    let add: &[&str] = &["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"];
    let remove: &[&str] = &["update-index", "--remove", "-z", "--stdin"];
    for (listed, command) in [(there, add), (gone, remove)] {
        if listed.is_empty() {
            continue;
        }
        let input: String = listed.iter().map(|file| format!("{file}\0")).collect();
        let added = run(folder, command, With { input: Some(&input), writes: true, ..With::default() }).await;
        if added.code != 0 {
            return failed(said(&added));
        }
    }
    // a merge under way is committed whole: git refuses a part of one
    let mut args = vec!["commit", "--quiet", "--file=-"];
    if operation.is_none() {
        args.extend(["--only", "--"]);
        args.extend(files.iter().map(String::as_str));
    }
    let input = format!("{message}\n");
    let committed = run(folder, &args, With { input: Some(&input), limit: Some(HOOKS_TIMEOUT), writes: true }).await;
    if committed.code != 0 {
        let why = said(&committed);
        return refused(RefusedStep::Commit, if why.is_empty() { words().failed.to_owned() } else { why });
    }
    done()
}

/// Pushes the branch to its remote under its own name, or `to`; never forced: a branch that moved on the remote is said, not
/// overwritten.
pub async fn push_branch(root: &str, to: Option<&str>) -> GitOutcome {
    let branch = branch_of(root).await;
    if branch.is_empty() {
        return failed(words().detached);
    }
    let elsewhere = push_target(Path::new(root), &branch).await;
    let target = to.or(elsewhere.as_deref()).unwrap_or(&branch);
    if !valid_branch(root, target).await {
        return failed((words().bad_branch)(target));
    }
    let reference = format!("HEAD:refs/heads/{target}");
    let mut args = vec!["push", "--quiet"];
    if target == branch {
        args.push("--set-upstream");
    }
    let remotes = remotes_of(root, &branch).await;
    if remotes.push.starts_with('-') {
        return failed(words().failed);
    }
    args.extend([remotes.push.as_str(), &reference]);
    let pushed = run(Path::new(root), &args, With { limit: Some(HOOKS_TIMEOUT), writes: true, ..With::default() }).await;
    if pushed.code == 0 {
        return done();
    }
    let why = said(&pushed);
    let moved = ["[rejected]", "non-fast-forward", "fetch first"].iter().any(|mark| why.contains(mark));
    let denied = !moved && ["Permission to", "denied", "error: 403", "not allowed to push"].iter().any(|mark| why.contains(mark));
    let why = match remotes.other().filter(|_| denied) {
        Some(other) => format!("{why}\n\n{}", (words().push_elsewhere)(&remotes.push, other)),
        None => why,
    };
    refused(RefusedStep::Push, if moved { (words().moved_on_remote)(target) } else { why })
}

/// The commits of a branch as a remote has them now; whether it could.
pub async fn fetch_branch(root: &str, remote: &str, branch: &str) -> bool {
    let reference = format!("+refs/heads/{branch}:refs/remotes/{remote}/{branch}");
    let args = ["fetch", "--quiet", "--no-tags", "--end-of-options", remote, &reference];
    run(Path::new(root), &args, With { limit: Some(NETWORK_TIMEOUT), writes: true, ..With::default() }).await.code == 0
}

/// Takes the base's new commits in, by a merge; on a conflict the merge is called off and the files are given.
pub async fn update_branch(root: &str, base: &str) -> GitOutcome {
    take_in(root, &remotes_of(root, "").await.base, base).await
}

/// Takes in what someone else pushed on the branch itself.
pub async fn catch_up(root: &str, branch: &str) -> GitOutcome {
    take_in(root, &remotes_of(root, branch).await.push, branch).await
}

async fn take_in(root: &str, remote: &str, base: &str) -> GitOutcome {
    let folder = Path::new(root);
    fetch_branch(root, remote, base).await;
    let Some(from) = base_ref(root, remote, base).await else { return failed((words().no_base)(base)) };
    // one already under way is the user's: git refuses to merge then, and it is never called off here
    let under_way = operation_of(root).await.is_some();
    let merged = run(folder, &["merge", "--no-edit", "--quiet", &from], With { limit: Some(HOOKS_TIMEOUT), writes: true, ..With::default() }).await;
    if merged.code == 0 {
        return done();
    }
    let open = open_conflicts(root).await;
    if !under_way && !open.is_empty() {
        write(folder, &["merge", "--abort"]).await;
        return GitOutcome { conflict: Some(open.clone()), ..failed((words().conflicts)(base, open.len())) };
    }
    let why = said(&merged);
    failed(if why.is_empty() { words().failed.to_owned() } else { why })
}

struct Undone {
    id: String,
    file: PathBuf,
    content: Option<Vec<u8>>,
}

/// What was put back to its last commit, kept in memory for a while so that a wrong click is undone.
#[derive(Default)]
pub struct Undo {
    kept: RefCell<Vec<Undone>>,
}

/// A path inside the repository, never a link nor a way through one out of it.
fn inside(root: &str, name: &str) -> Option<PathBuf> {
    let root = Path::new(root);
    let file = resolve(&root.join(name).to_string_lossy());
    let within = file.strip_prefix(root).ok()?;
    let first = within.components().next()?.as_os_str().to_string_lossy().into_owned();
    if Path::new(name).has_root() || first.eq_ignore_ascii_case(".git") {
        return None;
    }
    if fs::symlink_metadata(&file).is_ok_and(|info| info.is_symlink()) {
        return None;
    }
    let folder = file.ancestors().skip(1).find(|folder| folder.exists())?;
    (fs::canonicalize(folder).ok()?.starts_with(fs::canonicalize(root).ok()?)).then_some(file)
}

impl Undo {
    pub async fn discard(&self, root: &str, name: &str) -> GitOutcome {
        let folder = Path::new(root);
        let Some(file) = inside(root, name) else { return failed(words().outside) };
        let info = fs::metadata(&file).ok();
        if info.as_ref().is_some_and(|info| !info.is_file() || info.len() > UNDO_BYTES) {
            return failed(words().too_big);
        }
        let content = match info.map(|_| fs::read(&file)).transpose() {
            Ok(content) => content,
            Err(error) => return failed(error.to_string()),
        };
        let known = succeeds(root, &["cat-file", "-e", &format!("HEAD:{name}")]).await;
        let back = if known {
            write(folder, &["restore", "--source=HEAD", "--staged", "--worktree", "--", name]).await
        } else {
            write(folder, &["rm", "--cached", "--quiet", "--ignore-unmatch", "--", name]).await
        };
        if back.code != 0 {
            return failed(said(&back));
        }
        if !known
            && let Err(error) = fs::remove_file(&file)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return failed(error.to_string());
        }
        let id = random_id();
        let mut kept = self.kept.borrow_mut();
        kept.push(Undone { id: id.clone(), file, content });
        let over = kept.len().saturating_sub(UNDO_LIMIT);
        kept.drain(..over);
        GitOutcome { undo: Some(id), ..done() }
    }

    pub async fn restore(&self, root: &str, undo: &str) -> GitOutcome {
        let found = self.kept.borrow().iter().find(|each| each.id == undo).map(|each| (each.file.clone(), each.content.clone()));
        let Some((file, content)) = found.filter(|(file, _)| file.starts_with(root)) else { return failed(words().undo_gone) };
        // what became a link since is not written through
        let name = file.strip_prefix(root).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        if inside(root, &name).is_none() {
            return failed(words().outside);
        }
        let written = match content {
            Some(content) => file.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&file, content)),
            None => fs::remove_file(&file).or_else(|error| if error.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(error) }),
        };
        if let Err(error) = written {
            return failed(error.to_string());
        }
        self.kept.borrow_mut().retain(|each| each.id != undo);
        done()
    }
}

/// Takes a fix's commits off the branch, back to where it started, keeping them under refs/atrium: `--keep` refuses
/// rather than lose a change not committed.
pub async fn drop_commits(root: &str, to: &str) -> GitOutcome {
    if !is_sha(to) || !succeeds(root, &["merge-base", "--is-ancestor", to, "HEAD"]).await {
        return failed(words().failed);
    }
    let folder = Path::new(root);
    write(folder, &["update-ref", &format!("refs/atrium/undone/{}", crate::base::now_ms()), "HEAD"]).await;
    let back = write(folder, &["reset", "--keep", "--quiet", to]).await;
    if back.code == 0 { done() } else { failed(said(&back)) }
}

async fn one_line(root: &str, args: &[&str]) -> String {
    read(Path::new(root), args).await.map(|line| text::trim(&line).to_owned()).unwrap_or_default()
}

pub async fn head_of(root: &str) -> String {
    one_line(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).await
}

pub async fn branch_of(root: &str) -> String {
    one_line(root, &["symbolic-ref", "--short", "-q", "HEAD"]).await
}

pub async fn commits_since(root: &str, sha: &str) -> Vec<String> {
    if !is_sha(sha) {
        return Vec::new();
    }
    let log = read(Path::new(root), &["log", "--no-color", "--first-parent", "--max-count=30", "--format=%s", &format!("{sha}..HEAD")]).await;
    lines(log.as_deref()).into_iter().rev().map(str::to_owned).collect()
}

/// The files a message is written from, their diff cut to what a small model reads at once.
pub fn diff_text(files: &[GitFile]) -> String {
    let each: Vec<String> = files.iter().map(|file| format!("{} {}\n{}", file.status.as_str(), file.path, file.patch)).collect();
    text::slice(&each.join("\n"), 0, Some(14_000))
}
