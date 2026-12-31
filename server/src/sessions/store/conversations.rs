//! The Claude Code conversations already on disk for a folder, to reopen one with --resume.
//! Claude Code keeps each one as
//! ~/.claude/projects/<the folder, every character but letters and digits turned into "-">/<session id>.jsonl.
//! That format is Claude Code's own and undocumented: only a few fields are read, from the start of a file (its title and
//! first message) and from its end (the last exchanges), and anything unexpected is skipped. The sessions of Claude
//! Desktop (and of `claude --worktree`) run in <folder>/.claude/worktrees/<name>, so theirs are kept under that
//! worktree's key: they are listed with the folder's, and copied to its key when one is reopened here.
//!
//! What may read much (a list, a search, a copy) is async and runs apart from the server's thread; the rest reads the two
//! ends of one file.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

use fancy_regex::Regex;
use shared::lists::search::{fold_query, matches_all, snippet_of};
use shared::lists::session_names::is_numbered_name;
use shared::types::{Conversation, ConversationCounts, Num, SessionCache, TextMatch};
use unicode_normalization::UnicodeNormalization;

use crate::base::claude_folders::project_key;
use crate::base::json::{self, Value, as_array, as_number, as_string};
use crate::base::text;
use crate::claude::transcripts::{TAIL_BYTES, read_slice, records};
use crate::files::guard::paths::real_path;
use crate::git::worktrees::project_of;
use crate::usage::record::{CacheTrail, follow_record};

pub use crate::base::claude_folders::{is_conversation_id, project_folder};
pub use crate::claude::transcripts::agent_launch;

/// Enough of a file's start to find its title and first message, and of its end to find the last exchanges.
const HEAD_BYTES: u64 = 192 * 1024;
const LIST_LIMIT: usize = 40;
const TEXT_MAX: i64 = 2000;
const SEARCH_BYTES: u64 = 1024 * 1024 * 1024;
const PIECE_BYTES: u64 = 16 * 1024 * 1024;
/// How wide the line shown around a match is.
const SNIPPET_WIDTH: usize = 140;

/// The real folder of the memory Claude Code keeps for `cwd`, when the config folder `config` only links to it: it takes a
/// memory reached through a link for a protected file, and asks at every write even in auto mode (checked with 2.1.358).
/// None for a memory that is not there, so that a key Claude Code makes otherwise never moves one, or when a settings file
/// already names its folder.
pub fn linked_memory(config: &Path, cwd: &Path) -> Option<PathBuf> {
    let projects = config.join("projects");
    if !projects.is_symlink() {
        return None;
    }
    let project = project_of(cwd);
    let names_its_own = |file: PathBuf| {
        let settings = fs::read(file).ok().and_then(|bytes| json::parse(&String::from_utf8_lossy(&bytes)));
        settings.is_some_and(|settings| settings.get("autoMemoryDirectory").is_some())
    };
    let folders = [config.to_owned(), cwd.join(".claude"), project.join(".claude")];
    if folders.iter().any(|folder| ["settings.json", "settings.local.json"].iter().any(|name| names_its_own(folder.join(name)))) {
        return None;
    }
    let memory = project_memory(&real_path(&projects).ok()?, cwd);
    memory.is_dir().then_some(memory)
}

/// The folder of the memory Claude Code keeps for `cwd` among its `projects`: a worktree's is that of its repository.
pub fn project_memory(projects: &Path, cwd: &Path) -> PathBuf {
    let key = project_key(&project_of(cwd).to_string_lossy().nfc().collect::<String>());
    projects.join(key).join("memory")
}

/// The entries of a folder by name, as node lists them; none when it cannot be read.
fn entries(folder: &Path) -> Vec<fs::DirEntry> {
    let mut entries: Vec<_> = fs::read_dir(folder).map(|entries| entries.flatten().collect()).unwrap_or_default();
    entries.sort_by_key(fs::DirEntry::file_name);
    entries
}

/// The keys of the folder's worktrees in .claude/worktrees (Claude Desktop's sessions, `claude --worktree`'s).
fn worktree_folders(cwd: &str, home: &Path) -> Vec<PathBuf> {
    let worktrees = Path::new(cwd).join(".claude").join("worktrees");
    let prefix = format!("{}-", project_key(&worktrees.to_string_lossy()));
    entries(&home.join(".claude").join("projects"))
        .into_iter()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()) && entry.file_name().to_string_lossy().starts_with(&prefix))
        .map(|entry| entry.path())
        .collect()
}

/// The key of the folder's worktree holding a conversation the folder's own key does not (one of Claude Desktop's).
pub fn worktree_transcript(cwd: &str, id: &str, home: &Path) -> Option<PathBuf> {
    let name = format!("{id}.jsonl");
    if !is_conversation_id(id) || project_folder(cwd, home).join(&name).exists() {
        return None;
    }
    worktree_folders(cwd, home).into_iter().find(|folder| folder.join(&name).exists())
}

/// A conversation's transcript: under the folder's key, else under one of its worktrees'.
fn transcript_of(cwd: &str, id: &str, home: &Path) -> PathBuf {
    worktree_transcript(cwd, id, home).unwrap_or_else(|| project_folder(cwd, home)).join(format!("{id}.jsonl"))
}

fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        // ponytail: Claude Code makes no link there; one to a file is copied as the file, another is left out
        } else if entry.path().is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Copies a conversation found under one of the folder's worktrees (a Claude Desktop session) to the folder's own key,
/// where `claude --resume` run from the folder looks for it, with its sub-agents. A copy: the session it came from keeps
/// its own. False when the folder already has it, or nothing was found.
pub async fn import_conversation(cwd: &str, id: &str, home: &Path) -> io::Result<bool> {
    let (cwd, id, home) = (cwd.to_owned(), id.to_owned(), home.to_owned());
    apart(move || {
        let Some(from) = worktree_transcript(&cwd, &id, &home) else { return Ok(false) };
        let to = project_folder(&cwd, &home);
        fs::create_dir_all(&to)?;
        let name = format!("{id}.jsonl");
        fs::copy(from.join(&name), to.join(&name))?;
        if from.join(&id).exists() {
            copy_folder(&from.join(&id), &to.join(&id))?;
        }
        Ok(true)
    })
    .await
}

async fn apart<T: Send + 'static>(read: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(read).await.expect("reading conversations does not panic")
}

/// The text parts of a message's content, one a line.
fn text_parts(content: &Value) -> String {
    as_array(content).iter().filter(|part| part["type"] == "text").map(|part| as_string(&part["text"], "")).collect::<Vec<_>>().join("\n")
}

/// What the user typed in a record, None for anything else (tool results, commands, notes Claude Code adds).
fn user_text(record: &Value, max: Option<i64>) -> Option<String> {
    if let Some(said) = codex_text(record, "user_message") {
        return Some(cut(said, max));
    }
    if record["type"] != "user" || record["isMeta"] == true || !record["message"].is_object() {
        return None;
    }
    let content = &record["message"]["content"];
    let said = content.as_str().map_or_else(|| text_parts(content), str::to_owned);
    let clean = text::trim(&said);
    (!clean.is_empty() && !clean.starts_with('<')).then(|| cut(clean, max))
}

fn assistant_text(record: &Value, max: Option<i64>) -> Option<String> {
    if let Some(said) = codex_text(record, "agent_message") {
        return Some(cut(said, max));
    }
    if record["type"] != "assistant" || !record["message"].is_object() {
        return None;
    }
    let said = text_parts(&record["message"]["content"]);
    let clean = text::trim(&said);
    (!clean.is_empty()).then(|| cut(clean, max))
}

fn codex_text<'a>(record: &'a Value, kind: &str) -> Option<&'a str> {
    let payload = Some(&record["payload"]).filter(|payload| record["type"] == "event_msg" && payload["type"] == kind)?;
    Some(text::trim(as_string(&payload["message"], ""))).filter(|said| !said.is_empty())
}

fn cut(said: &str, max: Option<i64>) -> String {
    max.map_or_else(|| said.to_owned(), |max| text::slice(said, 0, Some(max)))
}

struct Found {
    id: String,
    file: PathBuf,
    /// one of a worktree of the folder
    worktree: bool,
    updated_at: f64,
    cwd: Option<String>,
    codex: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Reach {
    pub cwd: String,
    pub everywhere: Option<Vec<PathBuf>>,
    pub codex: bool,
}

impl Reach {
    pub fn folder(cwd: &str) -> Self {
        Self { cwd: cwd.to_owned(), ..Self::default() }
    }

    fn takes(&self, cwd: &str) -> bool {
        self.everywhere.as_ref().map_or(cwd == self.cwd, |roots| roots.iter().any(|root| Path::new(cwd).starts_with(root)))
    }

    fn files(&self, exclude: &HashSet<String>, home: &Path) -> Vec<Found> {
        let mut found = if self.everywhere.is_some() { self.project_files(exclude, home) } else { conversation_files(&self.cwd, exclude, home) };
        if self.codex {
            found.extend(self.codex_files(exclude, home));
            found.sort_by(|a, b| b.updated_at.total_cmp(&a.updated_at));
        }
        found
    }

    fn project_files(&self, exclude: &HashSet<String>, home: &Path) -> Vec<Found> {
        let mut files = Vec::new();
        for project in entries(&home.join(".claude").join("projects")) {
            for entry in entries(&project.path()) {
                let name = entry.file_name();
                let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".jsonl")) else { continue };
                if !is_conversation_id(id) || exclude.contains(id) {
                    continue;
                }
                let Some(updated_at) = modified_at(&entry.path()) else { continue };
                files.push(Found { id: id.to_owned(), file: entry.path(), worktree: false, updated_at, cwd: None, codex: false });
            }
        }
        files.sort_by(|a, b| b.updated_at.total_cmp(&a.updated_at));
        let mut seen = HashSet::new();
        let placed = files.into_iter().take(FILES_LOOKED_AT).filter_map(|mut found| {
            let started = started_in(&found.file)?;
            let (cwd, worktree) = started.split_once(WORKTREES).map_or((started.as_str(), false), |(folder, _)| (folder, true));
            let key = found.file.parent()?.to_owned();
            let findable = if worktree { worktree_folders(cwd, home).contains(&key) } else { project_folder(cwd, home) == key };
            if !findable || !self.takes(cwd) || !seen.insert(found.id.clone()) {
                return None;
            }
            (found.cwd, found.worktree) = (Some(cwd.to_owned()), worktree);
            Some(found)
        });
        placed.take(LIST_LIMIT * 4).collect()
    }

    fn codex_files(&self, exclude: &HashSet<String>, home: &Path) -> Vec<Found> {
        let placed = codex_rollouts(home).into_iter().take(FILES_LOOKED_AT).filter_map(|file| {
            let id = rollout_id(&file).filter(|id| !exclude.contains(id))?;
            let meta = codex_meta(&file)?;
            let cwd = meta["cwd"].as_str().filter(|cwd| self.takes(cwd))?;
            let own = meta["originator"].as_str().is_some_and(|by| OWN_ORIGINATORS.contains(&by));
            let by_user = meta["source"].is_string();
            (by_user && !own).then(|| Some(Found { id, updated_at: modified_at(&file)?, worktree: false, cwd: Some(cwd.to_owned()), codex: true, file })).flatten()
        });
        placed.take(LIST_LIMIT * 4).collect()
    }
}

const FILES_LOOKED_AT: usize = 1000;
const WORKTREES: &str = "/.claude/worktrees/";
const OWN_ORIGINATORS: [&str; 4] = ["Snowkite", "Atrium", "Open Space", "open-space"];

fn modified_at(file: &Path) -> Option<f64> {
    let modified = fs::metadata(file).and_then(|meta| meta.modified()).ok()?;
    Some(modified.duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_secs() as f64 * 1000.0 + f64::from(since.subsec_nanos()) / 1e6))
}

fn started_in(file: &Path) -> Option<String> {
    let start = read_slice(file, false, HEAD_BYTES).ok()?;
    records(&start).find_map(|record| record["cwd"].as_str().map(str::to_owned))
}

fn codex_rollouts(home: &Path) -> Vec<PathBuf> {
    let mut folders = vec![home.join(".codex").join("sessions")];
    for _ in ["year", "month", "day"] {
        folders = folders.iter().flat_map(|folder| entries(folder).into_iter().rev().map(|entry| entry.path())).filter(|path| path.is_dir()).collect();
    }
    folders.iter().flat_map(|folder| entries(folder).into_iter().rev().map(|entry| entry.path())).collect()
}

fn rollout_id(file: &Path) -> Option<String> {
    let name = file.file_name()?.to_str()?.strip_prefix("rollout-")?.strip_suffix(".jsonl")?;
    let id = name.get(name.len().checked_sub(36)?..)?;
    is_conversation_id(id).then(|| id.to_owned())
}

fn codex_meta(file: &Path) -> Option<Value> {
    let start = read_slice(file, false, HEAD_BYTES).ok()?;
    let mut meta = records(&start).find(|record| record["type"] == "session_meta")?;
    Some(meta["payload"].take())
}

fn codex_file(id: &str, home: &Path) -> Option<PathBuf> {
    codex_rollouts(home).into_iter().find(|file| rollout_id(file).as_deref() == Some(id))
}

pub async fn codex_conversation(id: String, home: PathBuf, max: usize) -> Option<(String, String, Vec<Exchange>)> {
    apart(move || {
        let file = codex_file(&id, &home)?;
        let cwd = codex_meta(&file)?["cwd"].as_str()?.to_owned();
        let found = Found { id, updated_at: 0.0, worktree: false, cwd: Some(cwd.clone()), codex: true, file };
        let title = describe(&found).map(|conversation| conversation.title).unwrap_or_default();
        Some((cwd, title, exchanges_of(&found.file, max)))
    })
    .await
}

/// The folder's conversation files, and those of its worktrees, most recent first, without those already open here
/// (`exclude`). A conversation in both (one reopened here already) is the folder's.
fn conversation_files(cwd: &str, exclude: &HashSet<String>, home: &Path) -> Vec<Found> {
    let own = project_folder(cwd, home);
    let mut seen = exclude.clone();
    let mut found = Vec::new();
    for folder in std::iter::once(own.clone()).chain(worktree_folders(cwd, home)) {
        for entry in entries(&folder) {
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".jsonl")) else { continue };
            if !is_conversation_id(id) || seen.contains(id) {
                continue;
            }
            let Some(updated_at) = modified_at(&entry.path()) else { continue };
            seen.insert(id.to_owned());
            found.push(Found { id: id.to_owned(), file: entry.path(), worktree: folder != own, updated_at, cwd: None, codex: false });
        }
    }
    found.sort_by(|a, b| b.updated_at.total_cmp(&a.updated_at));
    found
}

/// A conversation's title and first message, from the start of its file; None for an empty or unreadable one. One of a
/// worktree (Claude Desktop's) has its session's title as custom title, not a name of Snowkite's.
fn describe(found: &Found) -> Option<Conversation> {
    let (mut ai_title, mut custom_title, mut preview) = (String::new(), String::new(), String::new());
    for record in records(&read_slice(&found.file, false, HEAD_BYTES).ok()?) {
        if record["type"] == "ai-title" {
            ai_title = as_string(&record["aiTitle"], "").to_owned();
        }
        if record["type"] == "custom-title" {
            custom_title = as_string(&record["customTitle"], "").to_owned();
        }
        if preview.is_empty() {
            preview = user_text(&record, Some(TEXT_MAX)).unwrap_or_default();
        }
    }
    if preview.is_empty() && ai_title.is_empty() && custom_title.is_empty() {
        return None;
    }
    let either = |first: String, second: String| if first.is_empty() { second } else { first };
    // a session of Snowkite has its name as custom title (claude --name) and, run with -p, no title of Claude's:
    // "Margot · what it was asked"
    let about = either(ai_title, text::slice(&preview, 0, Some(80)));
    let (title, name) = if found.worktree {
        (either(custom_title, about), String::new())
    } else {
        let name = if !about.is_empty() && is_numbered_name(&custom_title) { String::new() } else { custom_title };
        let title = if !name.is_empty() && !about.is_empty() { format!("{name} · {about}") } else { either(name.clone(), about) };
        (title, name)
    };
    Some(Conversation {
        id: found.id.clone(),
        title,
        preview: text::slice(&preview, 0, Some(200)),
        updated_at: Num(found.updated_at),
        name: (!name.is_empty()).then_some(name),
        tags: None,
        archived: None,
        r#match: None,
        cwd: found.cwd.clone(),
        provider: found.codex.then(|| "codex".to_owned()),
    })
}

/// The folder's conversations, most recent first, without those already open here (`exclude`) and without empty ones.
pub async fn list_conversations(reach: Reach, exclude: HashSet<String>, home: PathBuf) -> Vec<Conversation> {
    apart(move || reach.files(&exclude, &home).iter().take(LIST_LIMIT).filter_map(describe).collect()).await
}

/// The conversations of this computer, wherever they were started: how many each agent has, and the latest whose folder is
/// still there.
pub async fn known_conversations(home: PathBuf, max: usize) -> (ConversationCounts, Vec<Conversation>) {
    apart(move || {
        let is_one = |entry: &fs::DirEntry| entry.file_name().to_str().and_then(|name| name.strip_suffix(".jsonl")).is_some_and(is_conversation_id);
        let projects = entries(&home.join(".claude").join("projects"));
        let claude: usize = projects.iter().map(|project| entries(&project.path()).iter().filter(|entry| is_one(entry)).count()).sum();
        let codex = codex_rollouts(&home).len();
        let everywhere = Reach { cwd: String::new(), everywhere: Some(vec![home.clone()]), codex: true };
        let there = |conversation: &Conversation| conversation.cwd.as_deref().is_some_and(|cwd| Path::new(cwd).is_dir());
        let recent = everywhere.files(&HashSet::new(), &home).iter().filter_map(describe).filter(there).take(max).collect();
        (ConversationCounts { claude: Num(claude as f64), codex: Num(codex as f64) }, recent)
    })
    .await
}

const ACCENTED: [(char, &str); 7] = [('a', "àâäáãå"), ('c', "ç"), ('e', "éèêë"), ('i', "îïíì"), ('n', "ñ"), ('o', "ôöóòõ"), ('u', "ùûüú")];

/// A regular expression for each word of the query, to find the lines worth reading as JSON: any case, and a plain letter
/// also matches its accented forms ("deploiement" finds "Déploiement"). It can match a little more than the words: what
/// it finds is checked again.
fn line_patterns(query: &str) -> Vec<Regex> {
    fold_query(query)
        .split_whitespace()
        .map(|word| {
            let mut pattern = String::from("(?i)");
            for c in word.chars() {
                match ACCENTED.iter().find(|(plain, _)| *plain == c) {
                    Some((plain, forms)) => {
                        pattern.extend(['[', *plain]);
                        pattern.push_str(forms);
                        pattern.push(']');
                    }
                    None => pattern.push_str(&fancy_regex::escape(c.encode_utf8(&mut [0; 4]))),
                }
            }
            Regex::new(&pattern).expect("escaped letters make a pattern")
        })
        .collect()
}

/// How far a search may go: the bytes it may read, and the flag that calls it off.
#[derive(Debug, Clone)]
pub struct SearchLimits {
    pub bytes: u64,
    pub called_off: Arc<AtomicBool>,
}

impl Default for SearchLimits {
    fn default() -> Self {
        Self { bytes: SEARCH_BYTES, called_off: Arc::default() }
    }
}

/// The search was called off before its end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalledOff;

/// The last message (the user's or Claude's) of a file that holds every word of `query`, read in pieces: a file can be
/// hundreds of megabytes, and a piece without the first word is passed over without being split. Only the last match is
/// kept: a common word matches most of a file.
fn last_matching_message(file: &Path, patterns: &[Regex], query: &str, limits: &mut SearchLimits) -> io::Result<String> {
    let holds = |pattern: &Regex, text: &str| pattern.is_match(text).unwrap_or(false);
    let mut found = String::new();
    let mut check = |bytes: &[u8]| {
        let whole = String::from_utf8_lossy(bytes);
        if !holds(&patterns[0], &whole) {
            return;
        }
        for line in whole.split('\n').filter(|line| patterns.iter().all(|pattern| holds(pattern, line))) {
            for record in records(line) {
                if let Some(said) = user_text(&record, None).or_else(|| assistant_text(&record, None))
                    && matches_all(&said, query)
                {
                    found = said;
                }
            }
        }
    };
    let mut file = File::open(file)?;
    // the start of a line whose end is still to come, then the next piece
    let mut held = Vec::new();
    loop {
        let start = held.len();
        let read = (&mut file).take(PIECE_BYTES).read_to_end(&mut held)?;
        if read == 0 {
            break;
        }
        if limits.called_off.load(Ordering::Relaxed) || limits.bytes == 0 {
            return Ok(found);
        }
        limits.bytes = limits.bytes.saturating_sub(read as u64);
        if let Some(at) = held[start..].iter().rposition(|byte| *byte == b'\n') {
            check(&held[..=start + at]);
            held.drain(..=start + at);
        }
    }
    check(&held);
    Ok(found)
}

/// The folder's conversations with a message (the user's or Claude's) that holds every word of `query`, most recent
/// first, each with its latest such message; before them, those whose `tags` (kept when their session left) hold them all.
pub async fn search_conversations(
    reach: Reach,
    query: String,
    exclude: HashSet<String>,
    home: PathBuf,
    tags: HashMap<String, Vec<String>>,
    mut limits: SearchLimits,
) -> Result<Vec<Conversation>, CalledOff> {
    apart(move || {
        let patterns = line_patterns(&query);
        if patterns.is_empty() {
            return Ok(Vec::new());
        }
        let (mut tagged, mut conversations) = (Vec::new(), Vec::new());
        for found in reach.files(&exclude, &home) {
            if limits.called_off.load(Ordering::Relaxed) || tagged.len() + conversations.len() >= LIST_LIMIT {
                break;
            }
            if matches_all(&tags.get(&found.id).map(|tags| tags.join(" ")).unwrap_or_default(), &query) {
                tagged.extend(describe(&found));
                continue;
            }
            if limits.bytes == 0 {
                continue;
            }
            let Ok(said) = last_matching_message(&found.file, &patterns, &query, &mut limits) else { continue };
            let Some(snippet) = (!said.is_empty()).then(|| snippet_of(&said, &query, SNIPPET_WIDTH)).flatten() else { continue };
            if let Some(mut conversation) = describe(&found) {
                conversation.r#match = Some(TextMatch { text: snippet.text, start: Num(snippet.start as f64), length: Num(snippet.length as f64) });
                conversations.push(conversation);
            }
        }
        if limits.called_off.load(Ordering::Relaxed) {
            return Err(CalledOff);
        }
        tagged.append(&mut conversations);
        Ok(tagged)
    })
    .await
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Who {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Exchange {
    pub who: Who,
    pub text: String,
}

/// The last exchanges of a conversation (what the user said, what Claude answered), oldest first.
pub fn last_exchanges(cwd: &str, id: &str, max: usize, home: &Path) -> Vec<Exchange> {
    if !is_conversation_id(id) {
        return Vec::new();
    }
    exchanges_of(&transcript_of(cwd, id, home), max)
}

fn exchanges_of(file: &Path, max: usize) -> Vec<Exchange> {
    let slice = read_slice(file, true, TAIL_BYTES).unwrap_or_default();
    let mut exchanges: Vec<Exchange> = records(&slice)
        .filter_map(|record| {
            if let Some(text) = user_text(&record, Some(TEXT_MAX)) {
                return Some(Exchange { who: Who::User, text });
            }
            assistant_text(&record, Some(TEXT_MAX)).map(|text| Exchange { who: Who::Assistant, text })
        })
        .collect();
    exchanges.drain(..exchanges.len().saturating_sub(max));
    exchanges
}

/// What was sent to Claude in a record, notes of Snowkite and all; None for anything else (tool results, interruptions).
fn prompt_text(record: &Value) -> Option<String> {
    if record["type"] != "user" || record["isMeta"] == true || !record["message"].is_object() {
        return None;
    }
    let content = &record["message"]["content"];
    if let Some(said) = content.as_str() {
        return Some(said.to_owned());
    }
    if as_array(content).iter().any(|part| part["type"] == "tool_result") {
        return None;
    }
    Some(text_parts(content)).filter(|said| !said.starts_with("[Request interrupted"))
}

/// The message a conversation is resumed at to go back before `asks[index]`, the messages its thread shows in order
/// (matched from the last one: Snowkite adds notes around their text): the answer before it, `Some(None)` when nothing came
/// before, None when that message is not found. `until`: the conversation is read up to that message only.
pub async fn message_before(cwd: String, id: String, asks: Vec<String>, index: usize, until: Option<String>, home: PathBuf) -> Option<Option<String>> {
    if !is_conversation_id(&id) {
        return None;
    }
    apart(move || {
        let mut lines = io::BufReader::new(File::open(transcript_of(&cwd, &id, &home)).ok()?);
        // (what was asked, the answer before it)
        let mut prompts: Vec<(String, Option<String>)> = Vec::new();
        let mut answer: Option<String> = None;
        let mut line = Vec::new();
        while io::BufRead::read_until(&mut lines, b'\n', &mut line).ok()? > 0 {
            let record = json::parse(&String::from_utf8_lossy(&line));
            line.clear();
            let Some(record) = record.filter(|record| record.is_object() && record["isSidechain"] != true) else { continue };
            if let Some(said) = prompt_text(&record) {
                prompts.push((said, answer.clone()));
            }
            let uuid = record["uuid"].as_str().filter(|uuid| !uuid.is_empty());
            if record["type"] == "assistant"
                && let Some(uuid) = uuid
            {
                answer = Some(uuid.to_owned());
            }
            if uuid.is_some() && uuid == until.as_deref() {
                break;
            }
        }
        let mut last = prompts.len();
        for ask in (index..asks.len()).rev() {
            let wanted = text::trim(&asks[ask]);
            match prompts[..last].iter().rposition(|(said, _)| said.contains(wanted)) {
                Some(found) => last = found,
                None if ask == index => return None,
                None => {}
            }
        }
        prompts.get(last).map(|(_, before)| before.clone())
    })
    .await
}

/// The name a session of Snowkite last gave the conversation (its custom title, claude --name).
pub fn last_name(cwd: &str, id: &str, home: &Path) -> Option<String> {
    if !is_conversation_id(id) {
        return None;
    }
    let file = transcript_of(cwd, id, home);
    for from_end in [true, false] {
        let slice = read_slice(&file, from_end, if from_end { TAIL_BYTES } else { HEAD_BYTES }).ok()?;
        let title = records(&slice)
            .filter(|record| record["type"] == "custom-title")
            .filter_map(|record| record["customTitle"].as_str().filter(|title| !title.is_empty()).map(str::to_owned))
            .last();
        if title.is_some() {
            return title;
        }
    }
    None
}

/// How full a conversation's context was, and the model that answered, to find the window's size elsewhere.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextUsed {
    pub used: f64,
    pub model: String,
}

/// What the end of a conversation on disk says of its context and of its prompt cache.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LastUse {
    pub context: Option<ContextUsed>,
    pub cache: Option<SessionCache>,
}

/// The context: the last answer's usage (all it read, cached or not, and what it wrote), or what a compaction after it
/// left. The cache: from the answers at the end of the file (its totals count only those).
pub fn last_use(cwd: &str, id: &str, home: &Path) -> LastUse {
    if !is_conversation_id(id) {
        return LastUse::default();
    }
    let Ok(slice) = read_slice(&transcript_of(cwd, id, home), true, TAIL_BYTES) else { return LastUse::default() };
    let mut context: Option<ContextUsed> = None;
    let mut trail = CacheTrail::default();
    for record in records(&slice) {
        follow_record(&mut trail, &record);
        if record["isSidechain"] == true {
            continue;
        }
        let usage = &record["message"]["usage"];
        if record["type"] == "assistant" && usage.is_object() {
            let used = ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"].iter().map(|key| as_number(&usage[*key], 0.0)).sum::<f64>();
            if used > 0.0 {
                context = Some(ContextUsed { used, model: as_string(&record["message"]["model"], "").to_owned() });
            }
        }
        let after = as_number(&record["compactMetadata"]["postTokens"], 0.0);
        if record["type"] == "system"
            && record["subtype"] == "compact_boundary"
            && after > 0.0
            && let Some(context) = &mut context
        {
            context.used = after;
        }
    }
    LastUse { context, cache: trail.cache }
}
