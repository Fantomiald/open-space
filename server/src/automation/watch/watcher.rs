//! server/automata-watch.ts: watches the external runs' folder (Preferences.automataFolder), read-only: every few seconds
//! the run files that changed are read again (automata.rs makes sense of them), and the end of the transcript of each run
//! at work is followed, its sub-agents' too. Nothing is ever written there, no process is started: a run's process is only
//! asked whether it still exists. Memory stays bounded: a transcript is read from its last TAIL_BYTES, then by pieces,
//! and only a run's last events are kept (RunThread).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use shared::automation::automata::{is_run_id, no_automata};
use shared::types::{AgentRole, AutomataFolder, AutomataState, AutomatonRun, LoggedEvent, OwnMessage, ServerMessage};
use tokio::task::{AbortHandle, spawn_blocking, spawn_local};
use tokio::time::{MissedTickBehavior, interval};

use super::automata::{RunThread, agents_at_work, automata_state, parse_run, records_of, with_liveness};
use crate::base::json;
use crate::files::guard::paths::resolve_directory;
use crate::sessions::store::conversations::{agent_launch, is_conversation_id, project_folder};
use crate::settings::agent_roles::read_roles;

const POLL: Duration = Duration::from_secs(2);
/// The largest run file read.
const MAX_FILE: u64 = 64 * 1024;
/// The most run files looked at (the last names first): a program's history may grow for ever.
const MAX_FILES: usize = 2000;
/// Where a transcript is first read from its end, then how much of what was added is read at a time.
const TAIL_BYTES: u64 = 512 * 1024;
const PIECE_BYTES: u64 = 1024 * 1024;
/// A line longer than this (a huge tool result) is skipped rather than kept waiting for its end.
const MAX_LINE: usize = 4 * 1024 * 1024;
const MAX_SUBAGENTS: usize = 20;
/// The threads of ended runs kept for the page, the last opened ones.
const KEPT_THREADS: usize = 8;

/// Whether a process id still exists: signal 0 checks without sending anything (EPERM: it exists, someone else's).
#[cfg(unix)]
pub fn process_alive(pid: u32) -> bool {
    let Some(pid) = libc::pid_t::try_from(pid).ok().filter(|pid| *pid > 0) else { return false };
    // SAFETY: kill with no signal takes two numbers and touches no memory
    let found = unsafe { libc::kill(pid, 0) } == 0;
    found || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Whether a process id still exists (one that may not be opened exists, someone else's).
#[cfg(windows)]
pub fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    if pid == 0 {
        return false;
    }
    // SAFETY: the handle is checked, waited on for no time and closed; nothing else is touched
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let running = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
        CloseHandle(process);
        running
    }
}

/// The end of a growing file, read piece by piece; a line cut at the end waits for the rest.
struct Tail {
    file: PathBuf,
    offset: Option<u64>,
    rest: Vec<u8>,
}

impl Tail {
    fn new(file: PathBuf) -> Self {
        Self { file, offset: None, rest: Vec::new() }
    }

    /// The whole lines added since the last read (the first time, those of its last TAIL_BYTES); nothing when there is no
    /// file.
    fn read(&mut self) -> io::Result<String> {
        let Ok(mut file) = File::open(&self.file) else { return Ok(String::new()) };
        let size = file.metadata()?.len();
        let mut skip_first = false;
        // first read, or the file shrank (rewritten): from its end
        let offset = match self.offset.filter(|offset| *offset <= size) {
            Some(offset) => offset,
            None => {
                let from = size.saturating_sub(TAIL_BYTES);
                self.rest.clear();
                skip_first = from > 0;
                from
            }
        };
        self.offset = Some(offset);
        if size == offset {
            return Ok(String::new());
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut piece = Vec::new();
        let read = file.take(PIECE_BYTES.min(size - offset)).read_to_end(&mut piece)?;
        self.offset = Some(offset + read as u64);
        // only now: a read that failed keeps the line it was waiting for
        let mut bytes = std::mem::take(&mut self.rest);
        bytes.append(&mut piece);
        if skip_first && let Some(end) = bytes.iter().position(|byte| *byte == b'\n') {
            bytes.drain(..=end);
        }
        let cut = bytes.iter().rposition(|byte| *byte == b'\n');
        self.rest = bytes.split_off(cut.map_or(0, |cut| cut + 1));
        if self.rest.len() > MAX_LINE {
            self.rest = Vec::new();
        }
        bytes.pop();
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

struct Sub {
    tail: Tail,
    parent: String,
    kind: String,
    description: String,
}

/// A run's transcript and its sub-agents', turned into its thread as they grow.
struct Follower {
    thread: RunThread,
    main: Tail,
    subs: HashMap<String, Sub>,
    cwd: String,
    session_id: String,
    home: PathBuf,
}

impl Follower {
    fn new(run: &AutomatonRun, home: PathBuf) -> Self {
        let main = Tail::new(project_folder(&run.cwd, &home).join(format!("{}.jsonl", run.session_id)));
        Self { thread: RunThread::new(&run.cwd), main, subs: HashMap::new(), cwd: run.cwd.clone(), session_id: run.session_id.clone(), home }
    }

    fn step(&mut self) -> io::Result<()> {
        for record in records_of(&self.main.read()?) {
            self.thread.add(&record, None);
        }
        let folder = project_folder(&self.cwd, &self.home).join(&self.session_id).join("subagents");
        // none yet
        let mut agents: Vec<String> =
            fs::read_dir(&folder).map(|entries| entries.flatten().filter_map(|entry| agent_of(entry.file_name().to_str()?).map(str::to_owned)).collect()).unwrap_or_default();
        agents.sort();
        for agent in agents {
            if !self.subs.contains_key(&agent) {
                if self.subs.len() >= MAX_SUBAGENTS {
                    continue;
                }
                let Some(launch) = agent_launch(&self.cwd, &self.session_id, &agent, &self.home) else { continue };
                let tail = Tail::new(folder.join(format!("agent-{agent}.jsonl")));
                self.subs.insert(agent.clone(), Sub { tail, parent: launch.call, kind: launch.r#type, description: launch.description.unwrap_or_default() });
            }
            let Some(sub) = self.subs.get_mut(&agent) else { continue };
            let records = records_of(&sub.tail.read()?);
            // once it has written something: its Agent call, read just before in the run's transcript, names it first
            if !records.is_empty() {
                self.thread.subagent(&sub.parent, &sub.kind, &sub.description);
            }
            for record in records {
                self.thread.add(&record, Some(&sub.parent));
            }
        }
        Ok(())
    }
}

/// The agent of a sub-agent's transcript, "agent-<id>.jsonl".
fn agent_of(name: &str) -> Option<&str> {
    let agent = name.strip_prefix("agent-")?.strip_suffix(".jsonl")?;
    (!agent.is_empty() && agent.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')).then_some(agent)
}

/// Whether a run's transcript can be looked for: a conversation id and a full folder, as Claude Code keys them.
fn has_transcript(run: &AutomatonRun) -> bool {
    is_conversation_id(&run.session_id) && Path::new(&run.cwd).has_root()
}

/// A run file as last read, known by its size and change time.
struct Cached {
    modified: Option<SystemTime>,
    size: u64,
    run: Option<AutomatonRun>,
}

type Files = HashMap<PathBuf, Cached>;

/// The run files of a folder, each read again only when its size or change time moved.
fn read_runs(folder: &Path, known: &mut Files, seen: &mut HashSet<PathBuf>, runs: &mut Vec<AutomatonRun>) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    let mut names: Vec<String> =
        entries.flatten().filter_map(|entry| entry.file_name().into_string().ok()).filter(|name| name.strip_suffix(".json").is_some_and(is_run_id)).collect();
    names.sort_by(|a, b| b.cmp(a));
    for name in names.into_iter().take(MAX_FILES) {
        let file = folder.join(&name);
        seen.insert(file.clone());
        // gone meanwhile
        let Ok(info) = fs::metadata(&file) else { continue };
        if !info.is_file() {
            continue;
        }
        let (modified, size) = (info.modified().ok(), info.len());
        if !known.get(&file).is_some_and(|cached| cached.modified == modified && cached.size == size) {
            // a file written while being read is read again at the next look (its size or time moves)
            let run = (size <= MAX_FILE)
                .then(|| fs::read(&file).ok())
                .flatten()
                .and_then(|bytes| parse_run(&json::parse(&String::from_utf8_lossy(&bytes))?, name.strip_suffix(".json")?));
            known.insert(file.clone(), Cached { modified, size, run });
        }
        runs.extend(known[&file].run.clone());
    }
}

/// What the folder of the settings holds: its runs, one by id, and its roles. None when it is not there.
fn scan(setting: &str, home: &Path, known: &mut Files) -> Option<(Vec<AutomatonRun>, Vec<AgentRole>)> {
    let root = resolve_directory(setting, &home.to_string_lossy())?;
    let (mut seen, mut read) = (HashSet::new(), Vec::new());
    // runs/ at the root, or state/runs/ (the layout of the first program that used it)
    read_runs(&root.join("runs"), known, &mut seen, &mut read);
    read_runs(&root.join("state").join("runs"), known, &mut seen, &mut read);
    known.retain(|file, _| seen.contains(file));
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut runs: Vec<AutomatonRun> = Vec::new();
    for run in read {
        match at.get(&run.id) {
            Some(&at) => runs[at] = run,
            None => {
                at.insert(run.id.clone(), runs.len());
                runs.push(run);
            }
        }
    }
    Some((runs, read_roles(&root.join(".claude").join("agents"))))
}

pub trait AutomataDeps {
    /// the folder of the settings, "" when the feature is off
    fn folder(&self) -> String;
    fn home(&self) -> PathBuf;
    fn broadcast(&self, message: ServerMessage);
    fn log(&self, message: &str, error: &str);
    fn alive(&self, pid: u32) -> bool {
        process_alive(pid)
    }
}

struct Inner {
    deps: Rc<dyn AutomataDeps>,
    state: RefCell<AutomataState>,
    files: RefCell<Files>,
    /// the runs at work whose transcripts are followed, by run id
    following: RefCell<HashMap<String, Follower>>,
    /// the threads of ended runs the page asked for, the last ones
    kept: RefCell<VecDeque<(String, Follower)>>,
    polling: Cell<bool>,
    timer: RefCell<Option<AbortHandle>>,
}

/// Lets the next look happen, however this one ends.
struct Polling<'a>(&'a Cell<bool>);

impl Drop for Polling<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

#[derive(Clone)]
pub struct AutomataWatch(Rc<Inner>);

impl AutomataWatch {
    pub fn new(deps: Rc<dyn AutomataDeps>) -> Self {
        Self(Rc::new(Inner {
            deps,
            state: RefCell::new(no_automata()),
            files: RefCell::default(),
            following: RefCell::default(),
            kept: RefCell::default(),
            polling: Cell::new(false),
            timer: RefCell::default(),
        }))
    }

    /// Looks now, then every few seconds (within a LocalSet).
    pub fn start(&self) {
        self.stop();
        let watch = self.clone();
        let timer = spawn_local(async move {
            let mut ticks = interval(POLL);
            ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                ticks.tick().await;
                // apart from the timer: stopping it cuts no look short
                let watch = watch.clone();
                spawn_local(async move { watch.poll().await });
            }
        });
        *self.0.timer.borrow_mut() = Some(timer.abort_handle());
    }

    pub fn stop(&self) {
        if let Some(timer) = self.0.timer.borrow_mut().take() {
            timer.abort();
        }
    }

    pub fn state(&self) -> AutomataState {
        self.0.state.borrow().clone()
    }

    /// Reads what changed, tells the pages, and follows the transcripts of the runs at work.
    pub async fn poll(&self) {
        if self.0.polling.replace(true) {
            return;
        }
        let _polling = Polling(&self.0.polling);
        let mut next = self.read().await;
        if let Err(error) = self.follow(&next.running) {
            self.0.deps.log("automatons", &error.to_string());
            return;
        }
        // the sub-agents at work, as their run's transcript tells them so far
        let working = self.0.following.borrow().iter().map(|(id, follower)| (id.clone(), follower.thread.working())).collect();
        next.agents = agents_at_work(&next.running, &working);
        if next != *self.0.state.borrow() {
            *self.0.state.borrow_mut() = next.clone();
            self.send(OwnMessage::Automata { state: next });
        }
    }

    fn send(&self, message: OwnMessage) {
        self.0.deps.broadcast(ServerMessage { message, machine: None });
    }

    async fn read(&self) -> AutomataState {
        let setting = self.0.deps.folder();
        if setting.is_empty() {
            self.0.files.borrow_mut().clear();
            return no_automata();
        }
        let home = self.0.deps.home();
        // a long history is many files: read apart from the server's thread
        let mut files = self.0.files.take();
        let (found, files) = spawn_blocking(move || (scan(&setting, &home, &mut files), files)).await.expect("reading run files does not panic");
        *self.0.files.borrow_mut() = files;
        let Some((runs, roles)) = found else { return AutomataState { folder: AutomataFolder::Missing, ..no_automata() } };
        let alive = |pid| self.0.deps.alive(pid);
        automata_state(runs.into_iter().map(|run| with_liveness(run, alive)).collect(), roles)
    }

    fn follow(&self, running: &[AutomatonRun]) -> io::Result<()> {
        // an ended run: what its transcript got last is read once more, then its thread is kept for the page
        let ended: Vec<String> = self.0.following.borrow().keys().filter(|id| !running.iter().any(|run| run.id == **id)).cloned().collect();
        for id in ended {
            let Some(mut follower) = self.0.following.borrow_mut().remove(&id) else { continue };
            let events = match follower.step() {
                Ok(()) => follower.thread.take(),
                // followed still, to be read at the next look
                Err(error) => {
                    self.0.following.borrow_mut().insert(id, follower);
                    return Err(error);
                }
            };
            self.keep(id.clone(), follower);
            self.tell(id, events);
        }
        for run in running.iter().filter(|run| has_transcript(run)) {
            let events = {
                let mut following = self.0.following.borrow_mut();
                let follower = following.entry(run.id.clone()).or_insert_with(|| Follower::new(run, self.0.deps.home()));
                follower.step()?;
                follower.thread.take()
            };
            self.tell(run.id.clone(), events);
        }
        Ok(())
    }

    fn tell(&self, run_id: String, events: Vec<LoggedEvent>) {
        if !events.is_empty() {
            self.send(OwnMessage::AutomatonEvents { run_id, events });
        }
    }

    fn keep(&self, id: String, follower: Follower) {
        let mut kept = self.0.kept.borrow_mut();
        kept.retain(|(known, _)| *known != id);
        kept.push_back((id, follower));
        if kept.len() > KEPT_THREADS {
            kept.pop_front();
        }
    }

    /// A run's thread so far, for the page: followed, kept, or read once from the end of its transcript. With it, whether
    /// older events were dropped.
    pub fn thread(&self, run_id: &str) -> io::Result<(Vec<LoggedEvent>, bool)> {
        let told = |follower: &Follower| (follower.thread.events().to_vec(), follower.thread.truncated());
        if let Some(follower) = self.0.following.borrow().get(run_id) {
            return Ok(told(follower));
        }
        if let Some((_, follower)) = self.0.kept.borrow().iter().find(|(id, _)| id == run_id) {
            return Ok(told(follower));
        }
        let state = self.0.state.borrow();
        let Some(run) = state.running.iter().chain(&state.recent).find(|run| run.id == run_id).filter(|run| has_transcript(run)) else {
            return Ok((Vec::new(), false));
        };
        let mut follower = Follower::new(run, self.0.deps.home());
        follower.step()?;
        follower.thread.take();
        let read = told(&follower);
        self.keep(run_id.to_owned(), follower);
        Ok(read)
    }
}
