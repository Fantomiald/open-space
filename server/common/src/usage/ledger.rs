//! What Claude Code spent on this computer, read from its own transcripts (<home>/.claude/projects/**/*.jsonl, the
//! sub-agents' under <session>/subagents/) and cached in OFFICE_DIR/usage-cache.json. The files only grow, so each is
//! read once from where the last scan stopped; a file that shrank or was replaced is read again from its start.
//! The page prices the tokens: this only counts them, by hour, model and project, with the prompt cache rebuilds of each
//! main conversation, followed answer after answer.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::hash::Hash;
use std::io::{self, BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, Shared};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Serialize;
use shared::accounts::cache::parse_cache;
use shared::accounts::usage::{HOUR_MS, RECENT_HOURS, USAGE_DAYS, add_tokens, day_of};
use shared::types::{ActiveHour, CacheRequest, ConversationSpan, CostReport, ModelDay, ModelHour, Num, ProjectDay, RebuildDay, SessionCache, Tokens};

use super::record::{CacheTrail, answer_usage, follow_record, parse_time};
use crate::base::json::{self, Value, as_array, as_json, as_number, as_string};
use crate::base::stored_file::{read_stored_json, write_whole};

/// Bump when the cache's format changes: an older cache is then dropped and rebuilt.
const CACHE_VERSION: u8 = 2;
const FRESH_MS: i64 = 60_000;
/// How many (message id | request id) keys a file remembers: enough to recognize a message cut by the end of the last read.
const RECENT_KEYS: usize = 50;
const HOUR: i64 = HOUR_MS as i64;

pub struct UsageOptions {
    pub home: PathBuf,
    pub cache_file: PathBuf,
    pub log: Box<dyn Fn(&str)>,
    /// epoch ms
    pub now: Box<dyn Fn() -> i64>,
    /// where the computer is: its days and hours
    pub zone: TimeZone,
}

/// A `Map` of JavaScript: given back in the order its keys came, which the report keeps.
#[derive(Clone)]
struct Ordered<K, V> {
    at: HashMap<K, usize>,
    rows: Vec<(K, V)>,
}

impl<K, V> Default for Ordered<K, V> {
    fn default() -> Self {
        Self { at: HashMap::new(), rows: Vec::new() }
    }
}

impl<K: Hash + Eq + Clone, V> Ordered<K, V> {
    fn get(&self, key: &K) -> Option<&V> {
        self.at.get(key).map(|&at| &self.rows[at].1)
    }

    /// The value under `key`, a new key taking `make`'s at the end.
    fn entry(&mut self, key: K, make: impl FnOnce() -> V) -> &mut V {
        let at = *self.at.entry(key).or_insert_with_key(|key| {
            self.rows.push((key.clone(), make()));
            self.rows.len() - 1
        });
        &mut self.rows[at].1
    }

    fn retain(&mut self, mut keep: impl FnMut(&K, &V) -> bool) {
        let before = self.rows.len();
        self.rows.retain(|(key, value)| keep(key, value));
        if self.rows.len() != before {
            self.at = self.rows.iter().enumerate().map(|(at, (key, _))| (key.clone(), at)).collect();
        }
    }

    fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.rows.iter().map(|(key, value)| (key, value))
    }

    fn into_values(self) -> Vec<V> {
        self.rows.into_iter().map(|(_, value)| value).collect()
    }

    fn len(&self) -> usize {
        self.rows.len()
    }

    fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// The tokens of one hour for one model, as [input, output, cacheWrite5m, cacheWrite1h, cacheRead], and its answers.
#[derive(Clone, Default)]
struct Bucket {
    tokens: [f64; 5],
    turns: f64,
}

/// The prompt cache rebuilds of one hour for one model: how many, and what they cost above reading (dollars).
#[derive(Clone, Default)]
struct Rebuild {
    count: f64,
    usd: f64,
}

/// What one transcript file adds up to.
#[derive(Clone, Default)]
struct Totals {
    size: f64,
    mtime_ms: f64,
    ino: f64,
    /// how far it was read (after its last complete line)
    offset: u64,
    session_id: String,
    project: String,
    /// keyed by hour (ms), model, fast
    buckets: Ordered<(i64, String, bool), Bucket>,
    /// the minutes (epoch minutes) in which something was written
    minutes: Ordered<i64, ()>,
    recent: Vec<String>,
    /// keyed by hour (ms), model
    rebuilds: Ordered<(i64, String), Rebuild>,
    /// where its main conversation's cache stands; none for a sub-agent's file
    trail: Option<CacheTrail>,
}

/// The bytes `"name":"` opens, up to the next quote, without decoding the whole line (lines can be megabytes).
fn string_field<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    let from = line.find(marker)? + marker.len();
    line[from..].split_once('"').map(|(value, _)| value)
}

fn add_rebuild(totals: &mut Totals, request: Option<CacheRequest>, time: i64) {
    let Some(request) = request.filter(|request| request.rebuild.is_some()) else {
        return;
    };
    let bucket = totals.rebuilds.entry((time.div_euclid(HOUR) * HOUR, request.model), Rebuild::default);
    bucket.count += 1.0;
    bucket.usd += request.rebuild_usd.map_or(0.0, |usd| usd.0);
}

/// Adds one transcript line to a file's totals. A line that is not what we look for, or broken, adds nothing.
fn add_line(totals: &mut Totals, line: &str, earliest: i64) {
    let Some(time) = string_field(line, "\"timestamp\":\"").and_then(parse_time).filter(|&time| time >= earliest) else {
        return;
    };
    totals.minutes.entry(time.div_euclid(60_000), || ());
    if totals.project.is_empty() {
        totals.project = string_field(line, "\"cwd\":\"").unwrap_or_default().to_owned();
    }
    if totals.session_id.is_empty() {
        totals.session_id = string_field(line, "\"sessionId\":\"").unwrap_or_default().to_owned();
    }
    if !line.contains("\"usage\"") && !line.contains("\"compact_boundary\"") {
        // only its time matters to the cache: the next request was sent after it
        if let Some(trail) = &mut totals.trail
            && !line.contains("\"isSidechain\":true")
        {
            trail.last_at = time as f64;
        }
        return;
    }
    let Some(record) = json::parse(line) else {
        return;
    };
    if let Some(trail) = &mut totals.trail {
        let added = follow_record(trail, &record);
        add_rebuild(totals, added, time);
    }
    if record["type"] != "assistant" {
        return;
    }
    let message = &record["message"];
    let usage = &message["usage"];
    let model = as_string(&message["model"], "");
    if model.is_empty() || model == "<synthetic>" || as_json(usage).is_empty() {
        return;
    }
    let key = format!("{}|{}", as_string(&message["id"], ""), as_string(&record["requestId"], ""));
    if key != "|" {
        if totals.recent.contains(&key) {
            return;
        }
        totals.recent.push(key);
        totals.recent.drain(..totals.recent.len().saturating_sub(RECENT_KEYS));
    }
    let (tokens, fast) = answer_usage(usage);
    let bucket = totals.buckets.entry((time.div_euclid(HOUR) * HOUR, model.to_owned(), fast), Bucket::default);
    for (sum, more) in bucket.tokens.iter_mut().zip([tokens.input, tokens.output, tokens.cache_write_5m, tokens.cache_write_1h, tokens.cache_read]) {
        *sum += more.0;
    }
    bucket.turns += 1.0;
}

/// Reads the complete lines of `file` from `totals.offset` on, and moves the offset after each. What follows the last one
/// is a line still being written: left for the next scan.
fn read_from(file: &Path, totals: &mut Totals, earliest: i64) -> io::Result<()> {
    let mut reader = BufReader::with_capacity(1 << 18, File::open(file)?);
    reader.seek(SeekFrom::Start(totals.offset))?;
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = reader.read_until(b'\n', &mut line)?;
        let Some(text) = line.strip_suffix(b"\n") else {
            return Ok(());
        };
        if !text.is_empty() {
            add_line(totals, &String::from_utf8_lossy(text), earliest);
        }
        totals.offset += read as u64;
    }
}

/// Every `.jsonl` file under `folder`, whatever the depth, in the order node lists them; an unreadable folder is skipped.
fn transcript_files(folder: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    #[cfg_attr(windows, allow(unused_mut))]
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    // as libuv sorts them; on Windows it takes them as the disk gives them
    #[cfg(unix)]
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        // a link is neither a folder nor a file here: not followed
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => transcript_files(&entry.path(), found),
            Ok(kind) if kind.is_file() && entry.file_name().to_string_lossy().ends_with(".jsonl") => found.push(entry.path()),
            _ => {}
        }
    }
}

/// What tells a file changed, with the numbers node reads, so that a cache it wrote still matches.
struct Stat {
    size: f64,
    mtime_ms: f64,
    ino: f64,
}

/// `sec * 1e3 + nsec / 1e6`, node's `mtimeMs`.
fn milliseconds(seconds: i64, nanoseconds: i64) -> f64 {
    seconds as f64 * 1e3 + nanoseconds as f64 / 1e6
}

#[cfg(unix)]
fn stat(file: &Path) -> io::Result<Stat> {
    use std::os::unix::fs::MetadataExt;
    let info = fs::metadata(file)?;
    Ok(Stat { size: info.len() as f64, mtime_ms: milliseconds(info.mtime(), info.mtime_nsec()), ino: info.ino() as f64 })
}

#[cfg(windows)]
fn stat(file: &Path) -> io::Result<Stat> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};

    // no access asked: the file's facts only, whoever holds it
    let file = fs::OpenOptions::new().access_mode(0).open(file)?;
    let info = file.metadata()?;
    let mut facts = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open for as long as `file` lives, and `facts` is a place for what the call writes
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut facts) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // 100 ns since 1601
    let since_1970 = info.last_write_time() as i64 - 116_444_736_000_000_000;
    let mtime_ms = milliseconds(since_1970.div_euclid(10_000_000), since_1970.rem_euclid(10_000_000) * 100);
    let index = (u64::from(facts.nFileIndexHigh) << 32) | u64::from(facts.nFileIndexLow);
    Ok(Stat { size: info.len() as f64, mtime_ms, ino: index as f64 })
}

/// A sub-agent's transcript (<session>/subagents/agent-<id>.jsonl) has a cache of its own, not the conversation's.
fn is_subagent_file(file: &Path) -> bool {
    file.parent().and_then(Path::file_name).is_some_and(|name| name == "subagents")
}

/// A scan under way; None if it crashed.
type Scan = Shared<LocalBoxFuture<'static, Option<CostReport>>>;

#[derive(Default)]
struct State {
    files: Ordered<String, Totals>,
    running: Option<Scan>,
    scanned_at: i64,
    built: Option<CostReport>,
    changed: bool,
}

/// Clears the scan under way when it ends, a crash included: the next call scans again.
struct Ended(Rc<UsageLedger>);

impl Drop for Ended {
    fn drop(&mut self) {
        self.0.state.borrow_mut().running = None;
    }
}

pub struct UsageLedger {
    options: UsageOptions,
    state: RefCell<State>,
}

impl UsageLedger {
    pub fn new(options: UsageOptions) -> Rc<Self> {
        let files = load(&options.cache_file);
        Rc::new(Self { options, state: RefCell::new(State { files, ..State::default() }) })
    }

    fn now(&self) -> i64 {
        (self.options.now)()
    }

    /// The last report built, flagged as scanning while a scan runs; None before the first one (no cache either).
    pub fn current(&self) -> Option<CostReport> {
        let mut state = self.state.borrow_mut();
        if state.built.is_none() && !state.files.is_empty() {
            state.built = Some(self.build(&state.files));
        }
        let scanning = state.running.is_some();
        state.built.clone().map(|built| CostReport { scanning, ..built })
    }

    /// True when `report(fresh)` will have to read the transcripts first.
    pub fn needs_scan(&self, fresh: bool) -> bool {
        let state = self.state.borrow();
        state.running.is_some() || fresh || self.now() - state.scanned_at >= FRESH_MS
    }

    /// The report: the last one when its scan ended less than a minute ago (unless `fresh`), else after a new scan. Calls
    /// during a scan share it. The scan starts at once and ends whether or not it is awaited. To be called on the server's
    /// LocalSet.
    pub fn report(self: &Rc<Self>, fresh: bool) -> LocalBoxFuture<'static, Option<CostReport>> {
        let mut state = self.state.borrow_mut();
        if let Some(running) = &state.running {
            return running.clone().boxed_local();
        }
        if !fresh
            && self.now() - state.scanned_at < FRESH_MS
            && let Some(built) = &state.built
        {
            return std::future::ready(Some(CostReport { scanning: false, ..built.clone() })).boxed_local();
        }
        let ledger = Ended(self.clone());
        let task = tokio::task::spawn_local(async move { ledger.0.scan().await });
        let running = task.map(Result::ok).boxed_local().shared();
        state.running = Some(running.clone());
        running.boxed_local()
    }

    async fn scan(&self) -> CostReport {
        let now = self.now();
        let earliest = self.day_start(now, USAGE_DAYS as i64 + 1);
        let projects = self.options.home.join(".claude").join("projects");
        let walk = tokio::task::spawn_blocking(move || {
            let mut found = Vec::new();
            transcript_files(&projects, &mut found);
            found
        });
        let mut seen = HashSet::new();
        for file in walk.await.unwrap_or_default() {
            let key = file.to_string_lossy().into_owned();
            seen.insert(key.clone());
            let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if let Err(error) = self.scan_file(file, key, earliest).await {
                (self.options.log)(&format!("usage: {name} skipped: {error}"));
            }
            tokio::task::yield_now().await;
        }
        let (report, saved) = {
            let mut state = self.state.borrow_mut();
            prune(&mut state, earliest, &seen);
            state.scanned_at = self.now();
            let report = self.build(&state.files);
            state.built = Some(report.clone());
            (report, std::mem::take(&mut state.changed).then(|| saved(&state.files)))
        };
        if let Some(text) = saved {
            self.save(text).await;
        }
        report
    }

    async fn scan_file(&self, file: PathBuf, key: String, earliest: i64) -> io::Result<()> {
        let info = stat(&file)?;
        let mut totals = {
            let mut state = self.state.borrow_mut();
            let known = state.files.get(&key);
            if known.is_some_and(|known| known.size == info.size && known.mtime_ms == info.mtime_ms && known.ino == info.ino) {
                return Ok(());
            }
            // shrunk, replaced or touched back in time: what was counted from it is dropped and it is read again
            let grown = known.filter(|known| info.size >= known.offset as f64 && info.ino == known.ino && info.mtime_ms >= known.mtime_ms);
            let totals = grown.cloned().unwrap_or_default();
            state.changed = true;
            totals
        };
        if totals.trail.is_none() && !is_subagent_file(&file) {
            totals.trail = Some(CacheTrail::default());
        }
        totals.ino = info.ino;
        // off the server's thread: the first reading of the transcripts is long
        let (totals, read) = tokio::task::spawn_blocking(move || {
            let read = read_from(&file, &mut totals, earliest);
            if read.is_ok() {
                totals.size = info.size;
                totals.mtime_ms = info.mtime_ms;
                if totals.session_id.is_empty() {
                    totals.session_id = file.file_name().unwrap_or_default().to_string_lossy().trim_end_matches(".jsonl").to_owned();
                }
            }
            (totals, read)
        })
        .await?;
        // what was read before a failure is kept, with its offset: it is not counted twice
        *self.state.borrow_mut().files.entry(key, Totals::default) = totals;
        read
    }

    /// Local midnight, `days_before` days of 24 hours before `time`'s day.
    fn day_start(&self, time: i64, days_before: i64) -> i64 {
        Timestamp::from_millisecond(time - days_before * 24 * HOUR)
            .ok()
            .and_then(|time| time.to_zoned_datetime(self.options.zone.clone()).start_of_day().ok())
            .map_or(0, |start| start.timestamp().as_millisecond())
    }

    fn hour_of(&self, time: i64) -> i8 {
        Timestamp::from_millisecond(time).map_or(0, |time| time.to_zoned_datetime(self.options.zone.clone()).hour())
    }

    fn build(&self, files: &Ordered<String, Totals>) -> CostReport {
        let now = self.now();
        let zone = &self.options.zone;
        let first_time = self.day_start(now, USAGE_DAYS as i64 - 1);
        let first_day = day_of(first_time as f64, zone);
        // the current hour and the ones before it, as the buckets are cut (whole hours since the epoch)
        let first_hour = now.div_euclid(HOUR) * HOUR - (RECENT_HOURS as i64 - 1) * HOUR;
        let mut models: Ordered<(String, String, bool), ModelDay> = Ordered::default();
        let mut projects: Ordered<(String, String, String, bool), ProjectDay> = Ordered::default();
        let mut recent: Ordered<(i64, String, String, bool), ModelHour> = Ordered::default();
        let mut rebuilds: Ordered<(String, String, String), RebuildDay> = Ordered::default();
        let mut sessions: Ordered<String, (String, Ordered<i64, ()>)> = Ordered::default();
        for (_, totals) in files.iter() {
            let project = &totals.project;
            for ((hour, model, fast), bucket) in totals.buckets.iter() {
                let day = day_of(*hour as f64, zone);
                if day < first_day {
                    continue;
                }
                let [input, output, cache_write_5m, cache_write_1h, cache_read] = bucket.tokens.map(Num);
                let tokens = Tokens { input, output, cache_write_5m, cache_write_1h, cache_read };
                let (fast, turns, none) = (*fast, Num(bucket.turns), Tokens::default);
                let row = models.entry((day.clone(), model.clone(), fast), || ModelDay { day: day.clone(), model: model.clone(), fast, tokens: none(), turns: Num(0.0) });
                row.tokens = add_tokens(&row.tokens, &tokens);
                row.turns.0 += turns.0;
                let row = projects.entry((day.clone(), project.clone(), model.clone(), fast), || ProjectDay {
                    day: day.clone(),
                    project: project.clone(),
                    model: model.clone(),
                    fast,
                    tokens: none(),
                });
                row.tokens = add_tokens(&row.tokens, &tokens);
                if *hour >= first_hour {
                    let new = || ModelHour { hour: Num(*hour as f64), project: project.clone(), model: model.clone(), fast, tokens: none(), turns: Num(0.0) };
                    let row = recent.entry((*hour, project.clone(), model.clone(), fast), new);
                    row.tokens = add_tokens(&row.tokens, &tokens);
                    row.turns.0 += turns.0;
                }
            }
            for ((hour, model), bucket) in totals.rebuilds.iter() {
                let day = day_of(*hour as f64, zone);
                if day < first_day {
                    continue;
                }
                let new = || RebuildDay { day: day.clone(), project: project.clone(), model: model.clone(), count: Num(0.0), usd: Num(0.0) };
                let row = rebuilds.entry((day.clone(), project.clone(), model.clone()), new);
                row.count.0 += bucket.count;
                row.usd.0 += bucket.usd;
            }
            // a conversation's minutes are the union over its main file and its sub-agents' files
            let session = sessions.entry(totals.session_id.clone(), Default::default);
            if session.0.is_empty() {
                session.0.clone_from(project);
            }
            for (&minute, ()) in totals.minutes.iter() {
                if minute * 60_000 >= first_time {
                    session.1.entry(minute, || ());
                }
            }
        }
        let mut hours: Ordered<(String, i8), ActiveHour> = Ordered::default();
        let mut conversations = Vec::new();
        for (id, (project, minutes)) in sessions.iter() {
            if minutes.is_empty() {
                continue;
            }
            let mut days = Vec::new();
            let (mut start, mut end) = (i64::MAX, 0);
            for (&minute, ()) in minutes.iter() {
                let day = day_of((minute * 60_000) as f64, zone);
                let hour = self.hour_of(minute * 60_000);
                start = start.min(minute);
                end = end.max(minute);
                hours.entry((day.clone(), hour), || ActiveHour { day: day.clone(), hour: Num(f64::from(hour)), minutes: Num(0.0) }).minutes.0 += 1.0;
                days.push(day);
            }
            days.sort();
            days.dedup();
            let (start, end, minutes) = (Num((start * 60_000) as f64), Num((end * 60_000) as f64), Num(minutes.len() as f64));
            conversations.push(ConversationSpan { id: id.clone(), project: project.clone(), start, end, minutes, days });
        }
        conversations.sort_by(|a, b| b.end.0.total_cmp(&a.end.0));
        CostReport {
            generated_at: Num(now as f64),
            scanning: false,
            models: models.into_values(),
            projects: projects.into_values(),
            recent: Some(recent.into_values()),
            hours: hours.into_values(),
            conversations,
            rebuilds: Some(rebuilds.into_values()),
            agents: None,
        }
    }

    async fn save(&self, text: String) {
        let file = self.options.cache_file.clone();
        let written = tokio::task::spawn_blocking(move || write_whole(&file, &text)).await;
        if let Err(error) = written.map_err(io::Error::from).flatten() {
            (self.options.log)(&format!("usage: cache not saved: {error}"));
        }
    }
}

/// Forgets what is older than the report needs, and the files that are gone with nothing left in them.
fn prune(state: &mut State, earliest: i64, on_disk: &HashSet<String>) {
    let earliest_minute = earliest.div_euclid(60_000);
    let mut changed = false;
    for (_, totals) in &mut state.files.rows {
        let size = |totals: &Totals| totals.buckets.len() + totals.minutes.len() + totals.rebuilds.len();
        let before = size(totals);
        totals.buckets.retain(|(hour, ..), _| *hour >= earliest);
        totals.minutes.retain(|&minute, ()| minute >= earliest_minute);
        totals.rebuilds.retain(|(hour, _), _| *hour >= earliest);
        changed |= size(totals) != before;
    }
    let files = state.files.len();
    state.files.retain(|file, totals| on_disk.contains(file) || !totals.buckets.is_empty() || !totals.minutes.is_empty());
    state.changed |= changed || state.files.len() != files;
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedTrail<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    cache: Option<SessionCache>,
    last_at: Num,
    compacted: bool,
    answered: &'a [String],
}

/// hour, model, fast, input, output, cacheWrite5m, cacheWrite1h, cacheRead, turns
type SavedBucket<'a> = (i64, &'a str, u8, Num, Num, Num, Num, Num, Num);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedFile<'a> {
    size: Num,
    mtime_ms: f64,
    ino: f64,
    offset: u64,
    session_id: &'a str,
    project: &'a str,
    recent: &'a [String],
    minutes: Vec<i64>,
    buckets: Vec<SavedBucket<'a>>,
    rebuilds: Vec<(i64, &'a str, Num, Num)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trail: Option<SavedTrail<'a>>,
}

/// The cache file's text, as server/common/src/usage/ writes and reads it.
fn saved(files: &Ordered<String, Totals>) -> String {
    let mut saved = json::Json::new();
    for (file, totals) in files.iter() {
        let mut minutes: Vec<i64> = totals.minutes.iter().map(|(&minute, ())| minute).collect();
        minutes.sort_unstable();
        let buckets = totals.buckets.iter().map(|((hour, model, fast), bucket)| {
            let [input, output, write_5m, write_1h, read] = bucket.tokens.map(Num);
            (*hour, model.as_str(), u8::from(*fast), input, output, write_5m, write_1h, read, Num(bucket.turns))
        });
        // the last request is all the next one is compared with
        let trail = totals.trail.as_ref().map(|trail| {
            let cache = trail.cache.as_ref().map(|cache| SessionCache { requests: cache.requests.last().cloned().into_iter().collect(), totals: cache.totals.clone() });
            SavedTrail { cache, last_at: Num(trail.last_at), compacted: trail.compacted, answered: &trail.answered }
        });
        let entry = SavedFile {
            size: Num(totals.size),
            mtime_ms: totals.mtime_ms,
            ino: totals.ino,
            offset: totals.offset,
            session_id: &totals.session_id,
            project: &totals.project,
            recent: &totals.recent,
            minutes,
            buckets: buckets.collect(),
            rebuilds: totals.rebuilds.iter().map(|((hour, model), bucket)| (*hour, model.as_str(), Num(bucket.count), Num(bucket.usd))).collect(),
            trail,
        };
        saved.insert(file.clone(), serde_json::to_value(entry).expect("the totals of a file are JSON"));
    }
    #[derive(Serialize)]
    struct Cache {
        version: u8,
        files: json::Json,
    }
    json::stringify(&Cache { version: CACHE_VERSION, files: saved })
}

fn strings(value: &Value) -> Vec<String> {
    as_array(value).iter().filter_map(Value::as_str).map(str::to_owned).collect()
}

/// What a cache file holds; nothing when it is missing, unreadable or of another version: everything is read again.
fn load(cache_file: &Path) -> Ordered<String, Totals> {
    let mut files = Ordered::default();
    // one that does not read is moved aside: the totals of conversations since deleted are nowhere else
    let Some(raw) = read_stored_json(cache_file, Value::is_object, |message| eprintln!("Snowkite: {message}")) else {
        return files;
    };
    if raw["version"].as_f64() != Some(f64::from(CACHE_VERSION)) {
        return files;
    }
    for (file, entry) in as_json(&raw["files"]) {
        let number = |name: &str| as_number(&entry[name], 0.0);
        let mut totals = Totals {
            size: number("size"),
            mtime_ms: number("mtimeMs"),
            ino: number("ino"),
            offset: number("offset") as u64,
            session_id: as_string(&entry["sessionId"], "").to_owned(),
            project: as_string(&entry["project"], "").to_owned(),
            recent: strings(&entry["recent"]),
            ..Totals::default()
        };
        // one past any date is left out: it is multiplied into a time
        for minute in as_array(&entry["minutes"]).iter().filter_map(Value::as_f64).filter(|minute| (0.0..1e11).contains(minute)) {
            totals.minutes.entry(minute as i64, || ());
        }
        for row in as_array(&entry["buckets"]) {
            let row = as_array(row);
            let [hour, model, fast, input, output, write_5m, write_1h, read, turns] = row else {
                continue;
            };
            let count = |value: &Value| as_number(value, 0.0);
            let bucket = totals.buckets.entry((count(hour) as i64, as_string(model, "").to_owned(), count(fast) == 1.0), Bucket::default);
            *bucket = Bucket { tokens: [input, output, write_5m, write_1h, read].map(count), turns: count(turns) };
        }
        for row in as_array(&entry["rebuilds"]) {
            let [hour, Value::String(model), count, usd] = as_array(row) else {
                continue;
            };
            let valid = |value: &Value| value.as_f64().filter(|value| *value >= 0.0);
            let (Some(hour), Some(count), Some(usd)) = (valid(hour), valid(count), valid(usd)) else {
                continue;
            };
            *totals.rebuilds.entry((hour as i64, model.clone()), Rebuild::default) = Rebuild { count, usd };
        }
        if let Some(trail) = entry["trail"].as_object() {
            let of = |name: &str| trail.get(name).unwrap_or(&Value::Null);
            totals.trail =
                Some(CacheTrail { cache: parse_cache(of("cache")), last_at: as_number(of("lastAt"), 0.0), compacted: *of("compacted") == true, answered: strings(of("answered")) });
        }
        *files.entry(file.clone(), Totals::default) = totals;
    }
    files
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::fs;
    use std::io::Write;
    use std::path::Path;

    use jiff::civil::date;
    use serde_json::{Value, json};
    use shared::accounts::usage::{cost_of, day_of};
    use shared::types::{Num, Tokens};
    use tokio::task::LocalSet;

    use super::*;

    const HOUR: i64 = 3_600_000;

    /// half an hour off the whole hours, as the buckets are cut
    fn zone() -> TimeZone {
        TimeZone::get("Asia/Kolkata").expect("a time zone")
    }

    fn time(month: i8, day: i8, hour: i8, minute: i8, second: i8) -> i64 {
        zone().to_timestamp(date(2026, month, day).at(hour, minute, second, 0)).unwrap().as_millisecond()
    }

    fn now() -> i64 {
        time(10, 20, 15, 0, 0)
    }

    fn iso(ms: i64) -> String {
        jiff::Timestamp::from_millisecond(ms).unwrap().to_string()
    }

    fn at(hour: i8, minute: i8) -> String {
        iso(time(10, 20, hour, minute, 5))
    }

    /// One assistant line of a transcript, as Claude Code writes it.
    struct Answer<'a> {
        id: &'a str,
        time: String,
        model: &'a str,
        input: u64,
        output: u64,
        written: u64,
        split: Option<[u64; 2]>,
        fast: bool,
    }

    fn answer(id: &str, time: String) -> Answer<'_> {
        Answer { id, time, model: "claude-opus-5-5", input: 1, output: 1, written: 0, split: None, fast: false }
    }

    impl Answer<'_> {
        fn line(&self) -> String {
            let mut usage = json!({ "input_tokens": self.input, "cache_creation_input_tokens": self.written, "cache_read_input_tokens": 0, "output_tokens": self.output });
            if let Some([hour, five]) = self.split {
                usage["cache_creation"] = json!({ "ephemeral_1h_input_tokens": hour, "ephemeral_5m_input_tokens": five });
            }
            if self.fast {
                usage["speed"] = json!("fast");
            }
            let line = json!({ "type": "assistant", "timestamp": self.time, "sessionId": "s1", "cwd": "/work/app", "requestId": format!("req_{}", self.id), "message": { "id": self.id, "model": self.model, "usage": usage } });
            format!("{line}\n")
        }
    }

    fn user_line(time: String) -> String {
        format!("{}\n", json!({ "type": "user", "timestamp": time, "sessionId": "s1", "cwd": "/work/app", "message": { "content": "hi" } }))
    }

    struct Setup {
        home: tempfile::TempDir,
        main: PathBuf,
        sub: PathBuf,
        cache: PathBuf,
        now: Rc<Cell<i64>>,
        told: Rc<RefCell<Vec<String>>>,
    }

    impl Setup {
        fn new() -> Self {
            let home = tempfile::tempdir().unwrap();
            let folder = home.path().join(".claude").join("projects").join("-work-app");
            fs::create_dir_all(folder.join("s1").join("subagents")).unwrap();
            Self {
                main: folder.join("s1.jsonl"),
                sub: folder.join("s1").join("subagents").join("agent-a.jsonl"),
                cache: home.path().join("cache.json"),
                home,
                now: Rc::new(Cell::new(now())),
                told: Rc::default(),
            }
        }

        fn ledger(&self) -> Rc<UsageLedger> {
            let (now, told) = (self.now.clone(), self.told.clone());
            UsageLedger::new(UsageOptions {
                home: self.home.path().to_owned(),
                cache_file: self.cache.clone(),
                log: Box::new(move |message: &str| told.borrow_mut().push(message.to_owned())),
                now: Box::new(move || now.get()),
                zone: zone(),
            })
        }

        fn saved(&self) -> Value {
            serde_json::from_str(&fs::read_to_string(&self.cache).unwrap()).unwrap()
        }
    }

    fn append(file: &Path, text: &str) {
        fs::OpenOptions::new().append(true).open(file).unwrap().write_all(text.as_bytes()).unwrap();
    }

    async fn report(ledger: &Rc<UsageLedger>, fresh: bool) -> CostReport {
        ledger.report(fresh).await.expect("a report")
    }

    fn sum(report: &CostReport) -> [f64; 5] {
        report.models.iter().fold([0.0; 5], |total, row| {
            let t = &row.tokens;
            [total[0] + t.input.0, total[1] + t.output.0, total[2] + t.cache_write_5m.0, total[3] + t.cache_write_1h.0, total[4] + t.cache_read.0]
        })
    }

    /// The server's way of running: one thread, and tasks started on it.
    async fn local(test: impl Future<Output = ()>) {
        LocalSet::new().run_until(test).await;
    }

    /// counts a message once, splits cache writes, flags fast, skips synthetic
    #[tokio::test]
    async fn counts_a_message_once() {
        local(async {
            let files = Setup::new();
            let first = Answer { input: 10, output: 5, written: 300, split: Some([200, 100]), ..answer("m1", at(9, 1)) }.line();
            let lines = user_line(at(9, 0))
                + &first.repeat(3)
                + &Answer { input: 2, written: 50, ..answer("m2", at(9, 2)) }.line()
                + &Answer { fast: true, input: 1000, ..answer("m3", at(10, 0)) }.line()
                + &Answer { model: "<synthetic>", input: 99, ..answer("m4", at(10, 0)) }.line()
                + "not json \"usage\"\n";
            fs::write(&files.main, lines).unwrap();
            let report = report(&files.ledger(), false).await;
            assert_eq!(sum(&report), [1012.0, 7.0, 150.0, 200.0, 0.0]);
            let fast: Vec<_> = report.models.iter().filter(|row| row.fast).collect();
            assert_eq!(fast.len(), 1);
            assert_eq!(fast[0].tokens.input.0, 1000.0);
            assert_eq!(report.models.iter().map(|row| row.turns.0).sum::<f64>(), 3.0);
            assert_eq!(report.projects[0].project, "/work/app");
            assert_eq!(cost_of("claude-opus-5-5", &Tokens { cache_write_1h: Num(1_000_000.0), ..Tokens::default() }, false, None), 8.0);
        })
        .await;
    }

    /// adds a sub-agent file to its conversation without counting a minute twice
    #[tokio::test]
    async fn adds_a_sub_agent_file_to_its_conversation() {
        local(async {
            let files = Setup::new();
            fs::write(&files.main, user_line(at(9, 0)) + &Answer { input: 5, ..answer("m1", at(9, 1)) }.line()).unwrap();
            fs::write(&files.sub, user_line(at(9, 1)) + &Answer { input: 7, ..answer("a1", at(9, 2)) }.line()).unwrap();
            let report = report(&files.ledger(), false).await;
            assert_eq!(sum(&report)[0], 12.0);
            assert_eq!(report.conversations.len(), 1);
            let conversation = &report.conversations[0];
            assert_eq!(conversation.id, "s1");
            assert_eq!(conversation.minutes.0, 3.0, "9:00, 9:01 (in both files), 9:02");
            assert_eq!(conversation.days, [day_of(now() as f64, &zone())]);
            assert_eq!((conversation.start.0, conversation.end.0), (time(10, 20, 9, 0, 0) as f64, time(10, 20, 9, 2, 0) as f64));
            assert_eq!(serde_json::to_value(&report.hours).unwrap(), json!([{ "day": "2026-10-20", "hour": 9, "minutes": 3 }]));
        })
        .await;
    }

    /// reads only what was appended, and again from the start when a file shrinks
    #[tokio::test]
    async fn reads_only_what_was_appended() {
        local(async {
            let files = Setup::new();
            let m1 = Answer { input: 5, ..answer("m1", at(9, 0)) }.line();
            fs::write(&files.main, &m1).unwrap();
            let ledger = files.ledger();
            assert_eq!(sum(&report(&ledger, true).await)[0], 5.0);
            append(&files.main, &(m1 + &Answer { input: 6, ..answer("m2", at(9, 1)) }.line()));
            assert_eq!(sum(&report(&ledger, true).await)[0], 11.0, "m1 repeated across the reads is not counted again");
            fs::write(&files.main, Answer { input: 3, ..answer("m9", at(11, 0)) }.line()).unwrap();
            assert_eq!(sum(&report(&ledger, true).await)[0], 3.0, "a shorter file replaces what it had");
        })
        .await;
    }

    /// keeps the report for a minute unless asked for a fresh one
    #[tokio::test]
    async fn keeps_the_report_for_a_minute() {
        local(async {
            let files = Setup::new();
            fs::write(&files.main, Answer { input: 5, ..answer("m1", at(9, 0)) }.line()).unwrap();
            let ledger = files.ledger();
            assert!(ledger.needs_scan(false), "nothing read yet");
            report(&ledger, false).await;
            append(&files.main, &Answer { input: 6, ..answer("m2", at(9, 1)) }.line());
            assert!(!ledger.needs_scan(false) && ledger.needs_scan(true));
            assert_eq!(sum(&report(&ledger, false).await)[0], 5.0);
            assert_eq!(sum(&report(&ledger, true).await)[0], 11.0);
            append(&files.main, &Answer { input: 1, ..answer("m3", at(9, 2)) }.line());
            files.now.set(now() + 59_999);
            assert_eq!(sum(&report(&ledger, false).await)[0], 11.0);
            files.now.set(now() + 60_000);
            assert!(ledger.needs_scan(false));
            assert_eq!(sum(&report(&ledger, false).await)[0], 12.0);
        })
        .await;
    }

    /// reloads its cache: a new ledger reads only the growth
    #[tokio::test]
    async fn reloads_its_cache() {
        local(async {
            let files = Setup::new();
            fs::write(&files.main, Answer { input: 5, ..answer("m1", at(9, 0)) }.line()).unwrap();
            let first = report(&files.ledger(), false).await;
            let second = files.ledger();
            let current = second.current().expect("from the cache");
            assert_eq!(current.models, first.models);
            assert!(!current.scanning);
            // same size and date: not read again, so a change that keeps them (a rewrite of the same length) goes unseen
            assert_eq!(report(&second, false).await.models, first.models);
            append(&files.main, &Answer { input: 6, ..answer("m2", at(9, 1)) }.line());
            assert_eq!(sum(&report(&second, true).await)[0], 11.0);
        })
        .await;
    }

    /// writes its cache only when a scan changed something, and reads a long line split over many chunks
    #[tokio::test]
    async fn writes_its_cache_only_when_something_changed() {
        local(async {
            let files = Setup::new();
            let long =
                format!("{}\n", json!({ "type": "user", "timestamp": at(9, 0), "sessionId": "s1", "cwd": "/work/app", "message": { "content": "x".repeat(9 * 1024 * 1024) } }));
            fs::write(&files.main, long + &Answer { input: 5, ..answer("m1", at(9, 1)) }.line()).unwrap();
            let ledger = files.ledger();
            assert_eq!(sum(&report(&ledger, true).await)[0], 5.0);
            fs::write(&files.cache, "kept").unwrap();
            report(&ledger, true).await;
            assert_eq!(fs::read_to_string(&files.cache).unwrap(), "kept", "nothing new: not written again");
            append(&files.main, &Answer { input: 6, ..answer("m2", at(9, 2)) }.line());
            assert_eq!(sum(&report(&ledger, true).await)[0], 11.0);
            assert_ne!(fs::read_to_string(&files.cache).unwrap(), "kept");
        })
        .await;
    }

    /// keeps the last 24 hours hour by hour, with their project
    #[tokio::test]
    async fn keeps_the_last_24_hours_hour_by_hour() {
        local(async {
            let files = Setup::new();
            // counted from the hour now is in, as the buckets are cut: whole hours since the epoch
            let current = now() / HOUR * HOUR;
            let after = |hours: i64, minutes: i64| iso(current + hours * HOUR + minutes * 60_000 + 5_000);
            let lines = [("m1", after(-24, 30), 50), ("m2", after(-23, 30), 7), ("m3", after(-1, 10), 3), ("m4", after(-1, 50), 4), ("m5", after(0, 0), 2)]
                .map(|(id, time, input)| Answer { input, ..answer(id, time) }.line());
            fs::write(&files.main, lines.concat()).unwrap();
            let report = report(&files.ledger(), false).await;
            let mut hours: Vec<_> = report.recent.unwrap().iter().map(|row| ((row.hour.0 as i64 - current) / HOUR, row.tokens.input.0, row.turns.0, row.project.clone())).collect();
            hours.sort_by_key(|row| row.0);
            let expected = [(-23, 7.0, 1.0), (-1, 7.0, 2.0), (0, 2.0, 1.0)].map(|(hour, input, turns)| (hour, input, turns, "/work/app".to_owned()));
            assert_eq!(hours, expected, "the hour that started 24 hours ago is left out");
        })
        .await;
    }

    /// leaves out what is older than 90 days
    #[tokio::test]
    async fn leaves_out_what_is_older_than_90_days() {
        local(async {
            let files = Setup::new();
            // 95 and 89 days before October 20
            let (old, edge) = (iso(time(7, 17, 9, 0, 5)), iso(time(7, 23, 9, 0, 5)));
            let lines = user_line(old.clone()) + &Answer { input: 50, ..answer("m1", old) }.line() + &Answer { input: 7, ..answer("m2", edge) }.line();
            fs::write(&files.main, lines).unwrap();
            let report = report(&files.ledger(), false).await;
            assert_eq!(sum(&report)[0], 7.0);
            assert_eq!(report.conversations[0].minutes.0, 1.0);
        })
        .await;
    }

    /// An answer that writes `tokens` to the cache for an hour.
    fn writing(id: &str, time: String, tokens: u64) -> String {
        Answer { written: tokens, split: Some([tokens, 0]), ..answer(id, time) }.line()
    }

    /// counts the cache rebuilds of the main conversation, from one read to the next, sub-agents left out
    #[tokio::test]
    async fn counts_the_cache_rebuilds_of_the_main_conversation() {
        local(async {
            let files = Setup::new();
            // an hour-long cache written at 9:00, then a message at 11:00 that writes it all again
            fs::write(&files.main, user_line(at(9, 0)) + &writing("m1", at(9, 1), 50_000)).unwrap();
            let sub = user_line(at(9, 0)) + &writing("a1", at(9, 1), 50_000) + &user_line(at(11, 0)) + &writing("a2", at(11, 1), 51_000);
            fs::write(&files.sub, sub).unwrap();
            assert_eq!(report(&files.ledger(), false).await.rebuilds, Some(vec![]));
            append(&files.main, &(user_line(at(11, 0)) + &writing("m2", at(11, 1), 51_000)));
            let rebuilds = report(&files.ledger(), true).await.rebuilds.unwrap();
            let told: Vec<_> = rebuilds.iter().map(|row| (row.day.as_str(), row.project.as_str(), row.model.as_str(), row.count.0)).collect();
            assert_eq!(told, [("2026-10-20", "/work/app", "claude-opus-5-5", 1.0)]);
            // the 50 000 tokens m1 cached, written again at $8 instead of read at $0.20 per million
            assert!((rebuilds[0].usd.0 - 50_000.0 * 7.8 / 1_000_000.0).abs() < 1e-9);
        })
        .await;
    }

    /// drops the persisted rebuild rows that are not valid
    #[tokio::test]
    async fn drops_the_persisted_rebuild_rows_that_are_not_valid() {
        local(async {
            let files = Setup::new();
            fs::write(&files.main, user_line(at(9, 0)) + &writing("m1", at(9, 1), 50_000)).unwrap();
            report(&files.ledger(), true).await;
            let mut saved = files.saved();
            let hour = time(10, 20, 9, 0, 0);
            saved["files"][files.main.to_str().unwrap()]["rebuilds"] =
                json!([[hour, "claude-opus-5-5", 1, 0.5], [hour, "claude-opus-5-5", -1, 0.5], [hour, 7, 1, 0.5], [hour, "x", 1, null], [hour, "y", "a", 1]]);
            fs::write(&files.cache, saved.to_string()).unwrap();
            let rebuilds = report(&files.ledger(), false).await.rebuilds.unwrap();
            let told: Vec<_> = rebuilds.iter().map(|row| (row.model.as_str(), row.count.0)).collect();
            assert_eq!(told, [("claude-opus-5-5", 1.0)]);
        })
        .await;
    }

    #[tokio::test]
    async fn writes_the_cache_as_the_old_server_reads_it() {
        local(async {
            let files = Setup::new();
            fs::write(&files.main, user_line(at(9, 0)) + &writing("m1", at(9, 1), 50_000)).unwrap();
            report(&files.ledger(), false).await;
            let saved = files.saved();
            assert_eq!(saved["version"], 2);
            let mut entry = saved["files"][files.main.to_str().unwrap()].clone();
            let info = fs::metadata(&files.main).unwrap();
            assert_eq!(entry["size"], info.len());
            assert_eq!(entry["offset"], info.len());
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                assert_eq!(entry["ino"], info.ino());
                assert_eq!(entry["mtimeMs"].as_f64().unwrap(), info.mtime() as f64 * 1e3 + info.mtime_nsec() as f64 / 1e6);
                assert_eq!(fs::metadata(&files.cache).unwrap().mode() & 0o777, 0o600);
            }
            for name in ["size", "offset", "ino", "mtimeMs"] {
                entry.as_object_mut().unwrap().shift_remove(name);
            }
            let (hour, minute) = (time(10, 20, 9, 0, 0) / HOUR * HOUR, time(10, 20, 9, 0, 0) / 60_000);
            let request = json!({ "at": time(10, 20, 9, 0, 5), "model": "claude-opus-5-5", "read": 0, "write": 50_000, "uncached": 1, "output": 1, "ttl": "1h" });
            let totals = json!({ "requests": 1, "read": 0, "write": 50_000, "uncached": 1, "output": 1, "rebuilds": 0, "rebuildUsd": 0 });
            assert_eq!(
                entry,
                json!({
                    "sessionId": "s1", "project": "/work/app", "recent": ["m1|req_m1"], "minutes": [minute, minute + 1],
                    "buckets": [[hour, "claude-opus-5-5", 0, 1, 1, 0, 50_000, 0, 1]], "rebuilds": [],
                    "trail": { "lastAt": time(10, 20, 9, 1, 5), "compacted": false, "answered": ["m1"], "cache": { "requests": [request], "totals": totals } },
                })
            );
        })
        .await;
    }

    #[tokio::test]
    async fn shares_one_scan_between_the_calls_and_runs_it_unawaited() {
        local(async {
            let files = Setup::new();
            fs::write(&files.main, Answer { input: 5, ..answer("m1", at(9, 0)) }.line()).unwrap();
            let ledger = files.ledger();
            assert_eq!(ledger.current(), None, "nothing known yet");
            // the server reads once at its start without waiting for it
            drop(ledger.report(false));
            assert!(ledger.needs_scan(false), "a scan is running");
            let (one, two) = (ledger.report(true), ledger.report(true));
            files.now.set(now() + 1);
            let (one, two) = (one.await.unwrap(), two.await.unwrap());
            assert_eq!(one, two);
            assert_eq!(sum(&one)[0], 5.0);
            assert!(!ledger.needs_scan(false));
            // unawaited, it still ends
            files.now.set(now() + 100_000);
            drop(ledger.report(false));
            for _ in 0..1000 {
                if !ledger.needs_scan(false) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
            }
            assert!(!ledger.needs_scan(false), "the scan ended by itself");
        })
        .await;
    }

    #[tokio::test]
    async fn goes_on_from_a_cache_that_holds_anything() {
        local(async {
            let files = Setup::new();
            fs::write(&files.main, Answer { input: 5, ..answer("m1", at(9, 0)) }.line()).unwrap();
            let wild = json!({ "version": 2, "files": {
                "/gone.jsonl": { "size": -1, "offset": 1e300, "sessionId": 7, "minutes": [1e300, -1e300, "x"], "buckets": [[1e300, "m", 0, 1, 1, 1, 1, 1, 1], [-1e300, "m", 0, 1, 1, 1, 1, 1, 1], [1], "x"], "rebuilds": [[1e300, "m", 1, 1], [0]], "trail": { "cache": 4, "lastAt": "x", "answered": [1] } },
                (files.main.to_str().unwrap()): { "offset": 1e300, "recent": 4, "buckets": {}, "trail": [] },
            } });
            fs::write(&files.cache, wild.to_string()).unwrap();
            let ledger = files.ledger();
            ledger.current();
            assert_eq!(sum(&report(&ledger, false).await)[0], 5.0);
            assert_eq!(files.told.borrow().len(), 0);
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn skips_a_file_it_cannot_read_and_says_when_the_cache_is_not_saved() {
        use std::os::unix::fs::PermissionsExt;
        local(async {
            let files = Setup::new();
            fs::write(&files.main, Answer { input: 5, ..answer("m1", at(9, 0)) }.line()).unwrap();
            let locked = files.main.with_file_name("locked.jsonl");
            fs::write(&locked, Answer { input: 100, ..answer("m2", at(9, 0)) }.line()).unwrap();
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
            let ledger = files.ledger();
            fs::create_dir_all(files.cache.join("in the way")).unwrap();
            assert_eq!(sum(&report(&ledger, false).await)[0], 5.0);
            {
                let told = files.told.borrow();
                assert!(told[0].starts_with("usage: locked.jsonl skipped: "), "{told:?}");
                assert!(told[1].starts_with("usage: cache not saved: "), "{told:?}");
            }
            // read on the next scan, once it can be
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o600)).unwrap();
            assert_eq!(sum(&report(&ledger, true).await)[0], 105.0);
        })
        .await;
    }
}
