//! A session's event log: JSONL on disk (the source of truth, replayable), recent events in
//! memory. A line is written as it is appended, so the lines are in order and none waits in this process.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use shared::types::{LoggedEvent, Num, OfficeEvent};
use tokio::io::BufReader;

use crate::agents::specs::handoff::relayed;
use crate::base::json::{self, Value, as_number};
use crate::base::lines::Lines;

/// Events kept in memory per session; older ones stay on disk only.
pub const MEMORY_LIMIT: usize = 5000;
pub const EARLIER_PAGE: usize = 1500;

/// Where the thread of a switched off session waits, under its conversation's id, to come back if it is resumed.
pub fn switched_off_folder(logs: &Path) -> PathBuf {
    logs.join("off")
}

/// What a released log keeps in memory: what people said, and what a handoff to another provider reads.
fn kept(event: &OfficeEvent) -> bool {
    match event {
        OfficeEvent::Say { .. } | OfficeEvent::Report { .. } | OfficeEvent::End { .. } | OfficeEvent::Peer { .. } | OfficeEvent::Cut { .. } | OfficeEvent::Uncut { .. } => true,
        // one said by an older version, which lacks a field
        OfficeEvent::Other(unread) => matches!(unread.0.get("k").and_then(Value::as_str), Some("start" | "say" | "report" | "end" | "peer" | "cut" | "uncut")),
        _ => relayed(event),
    }
}

/// The file opened to append to, its last line ended: the one a crash (or a full disk) cut has no end, and the next line
/// glued to it would be lost with it.
fn open_to_append(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    if file.metadata()?.len() > 0 {
        let mut last = [0];
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
        if last != *b"\n" {
            file.write_all(b"\n")?;
        }
    }
    Ok(file)
}

/// Events after a seq. `truncated` when older ones were dropped from memory (they remain in the file).
#[derive(Debug, Clone, PartialEq)]
pub struct Since {
    pub events: Vec<LoggedEvent>,
    pub truncated: bool,
}

#[derive(Default)]
struct State {
    events: VecDeque<LoggedEvent>,
    seq: f64,
    file: Option<File>,
    released_at: Option<f64>,
    written_seq: f64,
    dropped: f64,
}

struct Log {
    path: PathBuf,
    on_error: Box<dyn Fn(&io::Error)>,
    state: RefCell<State>,
    /// held while a released log reads its file back
    restoring: tokio::sync::Mutex<()>,
    used_at: Cell<f64>,
}

/// A handle: its clones are the same log, so that a read is awaited without holding what keeps the log.
#[derive(Clone)]
pub struct SessionLog(Rc<Log>);

impl SessionLog {
    /// `on_error` is called from inside `append`, `load` and `read`: it must borrow nothing their caller may hold.
    pub fn new(path: PathBuf, on_error: impl Fn(&io::Error) + 'static) -> Self {
        Self(Rc::new(Log { path, on_error: Box::new(on_error), state: RefCell::default(), restoring: Default::default(), used_at: Cell::default() }))
    }

    pub fn last_seq(&self) -> f64 {
        self.0.state.borrow().seq
    }

    pub fn used_at(&self) -> f64 {
        self.0.used_at.get()
    }

    pub fn in_memory(&self) -> Vec<LoggedEvent> {
        self.0.state.borrow().events.iter().cloned().collect()
    }

    /// The last event that went out of memory for good (past MEMORY_LIMIT, or never loaded): a handoff no longer has it. 0: none.
    pub fn dropped_up_to(&self) -> f64 {
        self.0.state.borrow().dropped
    }

    /// Reads the file written by an earlier run. Lines cut by a crash are skipped.
    pub async fn load(&self) {
        let (events, seq, _) = self.read_file(f64::INFINITY, MEMORY_LIMIT).await;
        let mut state = self.0.state.borrow_mut();
        state.dropped = events.front().map_or(seq + 1.0, |first| first.seq.0) - 1.0;
        state.events = events;
        state.seq = seq;
        state.written_seq = seq;
    }

    /// The last events of the file, its highest seq, and whether it could be read to the end.
    async fn read_file(&self, before: f64, most: usize) -> (VecDeque<LoggedEvent>, f64, bool) {
        let mut events = VecDeque::new();
        let mut seq: f64 = 0.0;
        let read = async {
            let mut lines = Lines::new(BufReader::with_capacity(1 << 20, tokio::fs::File::open(&self.0.path).await?));
            while let Some(line) = lines.next().await? {
                let Some(mut parsed) = json::parse(&line) else { continue };
                if !parsed["ev"].is_object() {
                    continue;
                }
                let at = as_number(&parsed["seq"], seq + 1.0);
                if at >= before {
                    break;
                }
                let time = as_number(&parsed["at"], 0.0);
                // an object always reads: one of an unknown kind or shape is kept whole
                let Ok(ev) = serde_json::from_value(parsed["ev"].take()) else { continue };
                events.push_back(LoggedEvent { seq: Num(at), at: Num(time), ev });
                seq = seq.max(at);
                if events.len() > most {
                    events.pop_front();
                }
            }
            io::Result::Ok(())
        };
        let failed = match read.await {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                (self.0.on_error)(&error);
                true
            }
            _ => false,
        };
        (events, seq, failed)
    }

    /// Lets go of what can be read again from the file.
    pub fn release(&self) {
        if self.0.restoring.try_lock().is_err() {
            return;
        }
        let mut state = self.0.state.borrow_mut();
        let written = state.written_seq;
        state.events.retain(|event| event.seq.0 > written || kept(&event.ev));
        state.released_at = Some(written);
    }

    pub async fn read(&self, after: f64, now: f64) -> Since {
        self.0.used_at.set(now);
        let released = self.0.state.borrow().released_at;
        if released.is_some_and(|until| after < until) {
            self.restore().await;
        }
        self.since(after)
    }

    pub async fn earlier(&self, before: f64) -> Since {
        let (events, ..) = self.read_file(before, EARLIER_PAGE).await;
        let truncated = events.front().is_some_and(|first| first.seq.0 > 1.0);
        Since { events: events.into(), truncated }
    }

    async fn restore(&self) {
        let _turn = self.0.restoring.lock().await;
        // another read may have brought it back while this one waited
        let Some(until) = self.0.state.borrow().released_at else { return };
        let (mut events, _, failed) = self.read_file(f64::INFINITY, MEMORY_LIMIT).await;
        if failed {
            return;
        }
        let mut state = self.0.state.borrow_mut();
        events.retain(|event| event.seq.0 <= until);
        events.extend(state.events.drain(..).filter(|event| event.seq.0 > until));
        events.drain(..events.len().saturating_sub(MEMORY_LIMIT));
        state.dropped = state.dropped.max(events.front().map_or(1.0, |first| first.seq.0) - 1.0);
        state.events = events;
        state.released_at = None;
    }

    pub fn append(&self, at: f64, ev: OfficeEvent) -> LoggedEvent {
        self.0.used_at.set(at);
        let (logged, failed) = {
            let mut state = self.0.state.borrow_mut();
            state.seq += 1.0;
            let logged = LoggedEvent { seq: Num(state.seq), at: Num(at), ev };
            state.events.push_back(logged.clone());
            if state.events.len() > MEMORY_LIMIT
                && let Some(gone) = state.events.pop_front()
            {
                state.dropped = state.dropped.max(gone.seq.0);
            }
            let line = format!("{}\n", json::stringify(&logged));
            let failed = self.write(&mut state.file, &line).err();
            match failed {
                None => state.written_seq = state.written_seq.max(logged.seq.0),
                // the next append opens the file again
                Some(_) => state.file = None,
            }
            (logged, failed)
        };
        if let Some(error) = failed {
            (self.0.on_error)(&error);
        }
        logged
    }

    fn write(&self, file: &mut Option<File>, line: &str) -> io::Result<()> {
        let file = match file {
            Some(file) => file,
            None => file.insert(open_to_append(&self.0.path)?),
        };
        file.write_all(line.as_bytes())
    }

    /// Events with seq > `after`.
    pub fn since(&self, after: f64) -> Since {
        let state = self.0.state.borrow();
        let first = state.released_at.map_or_else(|| state.events.front().map_or(state.seq + 1.0, |first| first.seq.0), |until| until + 1.0);
        Since { events: state.events.iter().filter(|event| event.seq.0 > after).cloned().collect(), truncated: after + 1.0 < first }
    }

    /// Lets the file go: all that was appended is in it already.
    pub fn close(&self) {
        self.0.state.borrow_mut().file = None;
    }
}
