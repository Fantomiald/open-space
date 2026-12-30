//! What a session changed, pull requests.
//!
//! This file: the files a session (or one of its sub-agents) wrote with Edit, Write, MultiEdit or
//! NotebookEdit, found in Claude Code's transcripts (an agent's session: in the server's own log), and what git says of
//! each against the last commit. Like Claude Code's /diff, a file whose changes were committed shows nothing any more. A
//! file changed by a shell command (sed, a generator) is not seen here: only the editing tools leave its path (the Git
//! panel finds it: git/panel/shell_writes.rs).

pub mod detail;
pub mod forges;
pub mod gitlab;
pub mod pilot;
pub mod pull_requests;
pub mod run;
pub mod shell_runs;
pub mod starts;
#[cfg(test)]
mod tests;
pub mod work;

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use shared::types::{FileChange, FileStatus, LoggedEvent, Num, OfficeEvent, SessionChanges};

use self::shell_runs::{OpenRuns, ShellRun, read_shell_runs};
use crate::base::claude_folders::project_folder;
use crate::base::config;
use crate::base::json::{self, as_array, as_string};

const EDITING_TOOLS: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];
const FILE_LIMIT: usize = 200;
/// The limits of a patch count UTF-16 units, as the page does.
pub(crate) const PATCH_LIMIT: usize = 80 * 1024;
const TOTAL_LIMIT: usize = 800 * 1024;
const UNTRACKED_LIMIT: u64 = 4 * 1024 * 1024;
/// Git's empty tree: what a repository without any commit is compared with.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const SCANNED_LIMIT: usize = 5000;
const LINE_LIMIT: usize = 64 * 1024 * 1024;
const GIT_TIMEOUT: Duration = Duration::from_secs(15);
const GIT_MOST_OUTPUT: u64 = 16 * 1024 * 1024;

/// Puts a file at the end of the list, once: the last written is the last.
fn remember(files: &mut Vec<String>, file: String) {
    files.retain(|each| *each != file);
    files.push(file);
}

/// The files written by the editing tools in a transcript (JSON lines), the last written last.
pub fn edited_files(transcript: &str) -> Vec<String> {
    let mut files = Vec::new();
    for line in transcript.split('\n') {
        if !line.contains("\"tool_use\"") {
            continue;
        }
        let Some(record) = json::parse(line) else { continue };
        for block in as_array(&record["message"]["content"]) {
            if block["type"] != "tool_use" || !EDITING_TOOLS.contains(&as_string(&block["name"], "")) {
                continue;
            }
            let of = |key: &str| as_string(&block["input"][key], "");
            let file = Some(of("file_path")).filter(|file| !file.is_empty()).unwrap_or_else(|| of("notebook_path"));
            // node's isAbsolute: on Windows a path from the root of the drive counts too
            if Path::new(file).has_root() {
                remember(&mut files, file.to_owned());
            }
        }
    }
    files
}

/// The files an agent's session wrote, from the server's own log of it (Claude Code's transcripts do not hold its work):
/// the `act` of its editing tools carry the path, and so does the diff of an edit. A relative path is the folder's.
pub fn logged_files(events: &[LoggedEvent], cwd: &str) -> Vec<String> {
    let mut files = Vec::new();
    for event in events {
        let file = match &event.ev {
            OfficeEvent::Act { tool, detail, .. } if EDITING_TOOLS.contains(&tool.as_str()) => detail,
            OfficeEvent::Diff { diff, .. } => &diff.path,
            _ => continue,
        };
        if !file.is_empty() {
            remember(&mut files, config::resolve(&Path::new(cwd).join(file).to_string_lossy()).to_string_lossy().into_owned());
        }
    }
    files
}

/// What was found in a transcript, up to the end of its last whole line.
#[derive(Clone, Default)]
struct Scanned {
    size: u64,
    offset: u64,
    files: Vec<String>,
    open: OpenRuns,
    runs: Vec<ShellRun>,
}

fn scanned() -> MutexGuard<'static, HashMap<PathBuf, Scanned>> {
    static SCANNED: LazyLock<Mutex<HashMap<PathBuf, Scanned>>> = LazyLock::new(Mutex::default);
    SCANNED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a transcript says was written and run, reading only what it added since the last look.
fn scan(file: &Path, home: &str) -> io::Result<Scanned> {
    let size = fs::metadata(file)?.len();
    let known = scanned().get(file).cloned();
    if let Some(known) = &known
        && known.size == size
    {
        return Ok(known.clone());
    }
    let mut entry = known.filter(|known| known.offset <= size).unwrap_or_default();
    let mut transcript = File::open(file)?;
    transcript.seek(SeekFrom::Start(entry.offset))?;
    let mut reader = BufReader::with_capacity(64 * 1024, transcript.take(size - entry.offset));
    let found = |line: &[u8], entry: &mut Scanned| {
        let line = String::from_utf8_lossy(line);
        edited_files(&line).into_iter().for_each(|file| remember(&mut entry.files, file));
        read_shell_runs(&line, home, &mut entry.open, &mut entry.runs);
    };
    let (mut line, mut skipping, mut read) = (Vec::new(), false, entry.offset);
    loop {
        let piece = reader.fill_buf()?;
        if piece.is_empty() {
            break;
        }
        let end = piece.iter().position(|&byte| byte == b'\n');
        let length = end.map_or(piece.len(), |end| end + 1);
        if !skipping {
            line.extend_from_slice(&piece[..end.unwrap_or(length)]);
        }
        read += length as u64;
        reader.consume(length);
        if end.is_some() {
            found(&line, &mut entry);
            line.clear();
            skipping = false;
            entry.offset = read;
        } else if line.len() > LINE_LIMIT {
            line = Vec::new();
            skipping = true;
        }
    }
    entry.size = entry.offset;
    let mut cache = scanned();
    // ponytail: past the limit all is forgotten and read again, the oldest alone if that ever happens often
    if cache.len() >= SCANNED_LIMIT {
        cache.clear();
    }
    cache.insert(file.to_owned(), entry.clone());
    drop(cache);
    // a last line not ended yet counts now and is read again next time
    found(&line, &mut entry);
    Ok(entry)
}

pub(crate) async fn apart<T: Send + 'static>(read: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(read).await.expect("reading a session's files does not panic")
}

/// The transcripts of a conversation: its own, then those of its sub-agents.
fn transcripts(cwd: &str, session_id: &str, home: &Path) -> Vec<PathBuf> {
    let folder = project_folder(cwd, home);
    let subagents = folder.join(session_id).join("subagents");
    let mut names: Vec<PathBuf> = fs::read_dir(subagents).map(|entries| entries.flatten().map(|entry| entry.path()).collect()).unwrap_or_default();
    names.retain(|path| path.file_name().is_some_and(|name| name.to_string_lossy().ends_with(".jsonl")));
    names.sort();
    [vec![folder.join(format!("{session_id}.jsonl"))], names].concat()
}

/// What each transcript of a conversation and of its sub-agents says, those that can be read.
async fn scanned_of(cwd: &str, session_id: &str, home: &Path) -> Vec<Scanned> {
    let mut found = Vec::new();
    for file in transcripts(cwd, session_id, home) {
        let home = home.to_string_lossy().into_owned();
        found.extend(apart(move || scan(&file, &home).ok()).await);
    }
    found
}

/// The files a session and its sub-agents wrote with their editing tools, the last written last; `logged` those of an
/// agent's log.
pub async fn written_files(cwd: &str, session_id: &str, home: &Path, logged: &[String]) -> Vec<String> {
    let written = scanned_of(cwd, session_id, home).await.into_iter().flat_map(|scanned| scanned.files);
    unique(written.chain(logged.iter().cloned()))
}

/// The commands a session and its sub-agents ran, finished ones only.
pub async fn shell_runs(cwd: &str, session_id: &str, home: &Path) -> Vec<ShellRun> {
    scanned_of(cwd, session_id, home).await.into_iter().flat_map(|scanned| scanned.runs).collect()
}

/// What git printed; None when it failed, took too long or said too much.
async fn git(cwd: &Path, args: &[&str]) -> Option<String> {
    let args: Vec<String> = ["-c", "core.quotepath=off", "-c", "core.fsmonitor=false"].iter().chain(args).map(|&arg| arg.to_owned()).collect();
    let ran = run::run("git", &args, Some(cwd), &[("GIT_OPTIONAL_LOCKS", "0"), ("LC_ALL", "C")], GIT_TIMEOUT, GIT_MOST_OUTPUT).await;
    (ran.code == 0).then_some(ran.stdout)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Count {
    pub added: f64,
    pub removed: f64,
    pub binary: bool,
}

/// "12\t3\tpath" lines: added and removed lines per file ("-" for a binary file).
pub fn parse_numstat(text: &str) -> HashMap<&str, Count> {
    text.split('\n')
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let (added, removed, file) = (parts.next()?, parts.next()?, parts.next()?);
            let number = |text: &str| text.parse().unwrap_or(0.0);
            Some((file, Count { added: number(added), removed: number(removed), binary: added == "-" }))
        })
        .collect()
}

/// A unified diff of several files, cut into each file's part, by its path (the "b/" side, or "a/" for a deleted file).
pub fn split_patch(text: &str) -> HashMap<&str, &str> {
    let mut starts: Vec<usize> = text.match_indices("diff --git ").map(|(at, _)| at).filter(|&at| at == 0 || text.as_bytes()[at - 1] == b'\n').collect();
    starts.push(text.len());
    let mut parts = HashMap::new();
    for pair in starts.windows(2) {
        let part = &text[pair[0]..pair[1]];
        let named = |prefix: &str| part.split('\n').find_map(|line| line.strip_prefix(prefix)).filter(|name| !name.is_empty());
        if let Some(target) = named("+++ b/").or_else(|| named("--- a/")) {
            parts.insert(target, part.find("\n@@").map_or("", |hunks| &part[hunks + 1..]));
        }
    }
    parts
}

pub(crate) fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The patch, cut after its last whole line within the limit; true when it was cut.
pub(crate) fn cut_patch(mut patch: String) -> (String, bool) {
    if units(&patch) <= PATCH_LIMIT {
        return (patch, false);
    }
    let (mut before, mut end) = (0, 0);
    for (at, character) in patch.char_indices() {
        if before > PATCH_LIMIT {
            break;
        }
        if character == '\n' {
            end = at + 1;
        }
        before += character.len_utf16();
    }
    patch.truncate(end);
    (patch, true)
}

fn change(path: String, status: FileStatus) -> FileChange {
    FileChange { path, status, added: Num(0.0), removed: Num(0.0), patch: String::new(), binary: false, truncated: false }
}

/// A new file not yet known to git, as an addition of all its lines.
pub(crate) fn untracked(path: String) -> FileChange {
    let Ok(info) = fs::metadata(&path) else { return change(path, FileStatus::Deleted) };
    if info.len() > UNTRACKED_LIMIT {
        return FileChange { truncated: true, ..change(path, FileStatus::Added) };
    }
    let mut content = Vec::new();
    // only a file is opened: a pipe would never end
    if !info.is_file() || File::open(&path).and_then(|file| file.take(UNTRACKED_LIMIT).read_to_end(&mut content)).is_err() {
        return change(path, FileStatus::Deleted);
    }
    if content.contains(&0) {
        return FileChange { binary: true, ..change(path, FileStatus::Added) };
    }
    let newlines = content.iter().filter(|&&byte| byte == b'\n').count();
    let count = newlines + usize::from(content.last() != Some(&b'\n'));
    let head = String::from_utf8_lossy(&content[..content.len().min(PATCH_LIMIT)]);
    let lines: Vec<String> = head.strip_suffix('\n').unwrap_or(&head).split('\n').map(|line| format!("+{line}")).collect();
    let (patch, truncated) = cut_patch(format!("@@ -0,0 +1,{count} @@\n{}\n", lines.join("\n")));
    FileChange { added: Num(count as f64), patch, truncated, ..change(path, FileStatus::Added) }
}

/// `path.relative(top, file)` with git's separators, the ones its answers use on Windows too.
fn relative(top: &str, file: &str) -> String {
    let (top, file) = (config::resolve(top), config::resolve(file));
    let same = |(a, b): &(Component, Component)| if cfg!(windows) { a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) } else { a == b };
    let shared = top.components().zip(file.components()).take_while(same).count();
    let up = std::iter::repeat_n("..".into(), top.components().count() - shared);
    let down = file.components().skip(shared).map(|part| part.as_os_str().to_string_lossy());
    up.chain(down).collect::<Vec<std::borrow::Cow<str>>>().join("/")
}

/// What git says of some files of one repository against its last commit (or `since`); files without changes are left
/// out. None when git failed.
async fn in_repository(top: &str, files: &[String], since: Option<&str>) -> Option<Vec<FileChange>> {
    let folder = Path::new(top);
    let base = match since {
        Some(since) => since,
        None if git(folder, &["rev-parse", "--verify", "--quiet", "HEAD"]).await.is_some() => "HEAD",
        None => EMPTY_TREE,
    };
    let relative: Vec<String> = files.iter().map(|file| relative(top, file)).collect();
    let paths: Vec<&str> = std::iter::once("--").chain(relative.iter().map(String::as_str)).collect();
    let diff = |what| [&["diff", base, "--no-color", "--no-ext-diff", "--no-renames", what][..], &paths].concat();
    let (numstat_of, statuses_of, patch_of) = (diff("--numstat"), diff("--name-status"), diff("-U3"));
    let others_of = [&["ls-files", "--others", "--exclude-standard"][..], &paths].concat();
    let (numstat, statuses, patch, others) = tokio::join!(git(folder, &numstat_of), git(folder, &statuses_of), git(folder, &patch_of), git(folder, &others_of));
    let (numstat, statuses, patch, others) = (numstat?, statuses?, patch?, others?);
    let counts = parse_numstat(&numstat);
    let letters: HashMap<&str, &str> = statuses.split('\n').filter_map(|line| line.split_once('\t').map(|(letter, file)| (file, letter))).collect();
    let patches = split_patch(&patch);
    let new_files: HashSet<&str> = others.split('\n').filter(|line| !line.is_empty()).collect();
    let mut changes = Vec::new();
    for (name, file) in relative.iter().zip(files) {
        if new_files.contains(name.as_str()) {
            let file = file.clone();
            changes.push(apart(move || untracked(file)).await);
            continue;
        }
        let Some(count) = counts.get(name.as_str()) else { continue };
        let status = match letters.get(name.as_str()) {
            Some(&"A") => FileStatus::Added,
            Some(&"D") => FileStatus::Deleted,
            _ => FileStatus::Modified,
        };
        let (patch, truncated) = if count.binary { (String::new(), false) } else { cut_patch(patches.get(name.as_str()).copied().unwrap_or_default().to_owned()) };
        changes.push(FileChange { added: Num(count.added), removed: Num(count.removed), patch, binary: count.binary, truncated, ..change(file.clone(), status) });
    }
    Some(changes)
}

struct BranchWork {
    top: String,
    start: String,
    files: Vec<String>,
}

/// Where a session's branch left its base (`base`, the branch it merges into) and the files it changed since, committed
/// or not: an isolated session's work is all of its branch.
async fn branch_work(cwd: &str, base: &str) -> Option<BranchWork> {
    let top = git(Path::new(cwd), &["rev-parse", "--show-toplevel"]).await?.trim().to_owned();
    let folder = Path::new(&top);
    let start = git(folder, &["merge-base", base, "HEAD"]).await?.trim().to_owned();
    let changed = ["diff", "--name-only", "--no-renames", &start];
    let (committed, others) = tokio::join!(git(folder, &changed), git(folder, &["ls-files", "--others", "--exclude-standard"]));
    let (committed, others) = (committed?, others?);
    let files = committed
        .split('\n')
        .chain(others.split('\n'))
        .filter(|file| !file.is_empty())
        .map(|file| config::resolve(&folder.join(file).to_string_lossy()).to_string_lossy().into_owned())
        .collect();
    Some(BranchWork { top, start, files })
}

/// Each once, where it was first.
fn unique(files: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    files.into_iter().filter(|file| seen.insert(file.clone())).collect()
}

/// The session whose changes are asked for.
pub struct SessionFiles<'a> {
    pub cwd: &'a str,
    pub session_id: &'a str,
    pub home: &'a Path,
    /// the session works on a branch of its own, which is compared from where it left this one, commits included
    pub base: Option<&'a str>,
    /// the files an agent wrote (`logged_files`), which no transcript of Claude Code holds
    pub logged: &'a [String],
}

/// The changes of a session's files. `allowed`: whether a folder may be read (inside the roots); a file outside them is
/// left out, one outside any git repository is listed without its diff.
pub async fn session_changes(asked: &SessionFiles<'_>, allowed: impl Fn(&Path) -> bool) -> SessionChanges {
    let edited = written_files(asked.cwd, asked.session_id, asked.home, asked.logged).await;
    let branch = match asked.base {
        Some(base) => branch_work(asked.cwd, base).await,
        None => None,
    };
    let branch_files = branch.iter().flat_map(|branch| branch.files.iter().cloned());
    let mut files = unique(branch_files.chain(edited.iter().cloned()));
    files.drain(..files.len().saturating_sub(FILE_LIMIT));

    let mut repositories: Vec<(String, Vec<String>)> = Vec::new();
    let mut outside = Vec::new();
    let mut tops: HashMap<&Path, Option<String>> = HashMap::new();
    for file in &files {
        let directory = Path::new(file).parent().unwrap_or(Path::new(file));
        if !allowed(directory) {
            continue;
        }
        if !tops.contains_key(directory) {
            let top = git(directory, &["rev-parse", "--show-toplevel"]).await.map(|top| top.trim().to_owned());
            tops.insert(directory, top);
        }
        match tops[directory].as_ref().filter(|top| !top.is_empty()) {
            Some(top) => match repositories.iter_mut().find(|(each, _)| each == top) {
                Some((_, list)) => list.push(file.clone()),
                None => repositories.push((top.clone(), vec![file.clone()])),
            },
            None => outside.push(change(file.clone(), FileStatus::Outside)),
        }
    }
    let found = futures_util::future::join_all(repositories.iter().map(|(top, list)| {
        let since = branch.as_ref().filter(|branch| branch.top == *top).map(|branch| branch.start.as_str());
        in_repository(top, list, since)
    }))
    .await;

    // the order the files were last written in, and no more patch text than a message should carry
    let order: HashMap<&str, usize> = files.iter().enumerate().map(|(at, file)| (file.as_str(), at)).collect();
    let mut changes: Vec<FileChange> = found.into_iter().flatten().flatten().chain(outside).collect();
    changes.sort_by_key(|change| Reverse(order.get(change.path.as_str()).copied().unwrap_or(0)));
    let mut budget = TOTAL_LIMIT;
    for change in &mut changes {
        let length = units(&change.patch);
        if length <= budget {
            budget -= length;
            continue;
        }
        change.patch.clear();
        change.truncated = true;
    }
    let (added, removed) = changes.iter().fold((0.0, 0.0), |(added, removed), change| (added + change.added.0, removed + change.removed.0));
    SessionChanges { added: Num(added), removed: Num(removed), touched: Num(edited.len() as f64), files: changes }
}
