//! What the tests of the triggers share: the office they are given.

mod runs;
mod saved;
mod scripts;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::Value;
use shared::automation::triggers::default_trigger;
use shared::types::{LaunchChoice, Num, RunEnd, RunTune, ScriptOutcome, SessionState, Trigger, TriggerInput, TriggerKind, TriggerRun, TriggerRunOutcome, TriggerRunSource};
use tempfile::TempDir;
use tokio::sync::oneshot;
use tokio::task::{LocalSet, yield_now};

use super::seats::{NoSeat, SeatRoom, Seats};
use super::*;
#[cfg(unix)]
use crate::scripts::run::RunScript;
use crate::scripts::run::{ScriptRefused, ScriptRequest, ScriptResult};

/// What the clocks of these tests read: a time of 2026 in Paris, in milliseconds.
pub fn at(month: i8, day: i8, hour: i8, minute: i8, second: i8) -> f64 {
    let time = paris().to_timestamp(date(2026, month, day).at(hour, minute, second, 0)).expect("a time");
    time.as_millisecond() as f64
}

pub fn paris() -> TimeZone {
    TimeZone::get("Europe/Paris").expect("the tz database")
}

pub fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
    LocalSet::new().block_on(&runtime, test);
}

/// Lets every task that can run do so.
pub async fn settled() {
    for _ in 0..20 {
        yield_now().await;
    }
}

/// Waits for what a real process or a task brings.
pub async fn until(mut check: impl FnMut() -> bool) {
    for _ in 0..5000 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("still waiting");
}

#[derive(Default)]
pub enum ScriptMode {
    /// a script ends when the test says so, or as stopped when its signal does
    #[default]
    ByHand,
    Refused(ScriptRefused),
    #[cfg(unix)]
    Real(Rc<dyn RunScript>),
}

/// The live processes of the tests that fill them.
pub struct Live {
    pub count: Cell<usize>,
    pub told: RefCell<Vec<String>>,
    pub now: Cell<f64>,
}

pub const MAX_LIVE: usize = 12;

impl SeatRoom for Live {
    fn free(&self, _wanted: usize) -> i64 {
        MAX_LIVE as i64 - self.count.get() as i64
    }
    fn places(&self) -> usize {
        MAX_LIVE
    }
    fn timed_out(&self, minutes: f64, places: usize) -> String {
        format!("no place in {minutes} min ({places}/{places})")
    }
    fn now(&self) -> f64 {
        self.now.get()
    }
}

pub type Starting = LocalBoxFuture<'static, Result<String, String>>;
pub type Start = Box<dyn Fn(Trigger, OnWait, RunTune) -> Starting>;

#[derive(Default)]
pub struct Office {
    pub now: Cell<f64>,
    pub zone: RefCell<Option<TimeZone>>,
    pub started: RefCell<Vec<(Trigger, String, Vec<LaunchChoice>)>>,
    pub states: RefCell<HashMap<String, SessionState>>,
    pub answering: RefCell<HashSet<String>>,
    pub ends: RefCell<HashMap<String, SessionEnd>>,
    pub told: RefCell<Vec<TriggerRun>>,
    pub failures: RefCell<Vec<TriggerRun>>,
    pub missed: RefCell<Vec<(String, f64, bool)>>,
    pub held: RefCell<Vec<String>>,
    pub paused: Cell<bool>,
    pub no_folder: Cell<bool>,
    /// every session is gone as soon as it started
    pub forgets: Cell<bool>,
    pub pipelines: RefCell<HashMap<String, PipelineRun>>,
    pub stopped: RefCell<Vec<String>>,
    pub requests: RefCell<Vec<ScriptRequest>>,
    pub pending: RefCell<VecDeque<oneshot::Sender<ScriptResult>>>,
    pub script_mode: RefCell<ScriptMode>,
    pub logged: RefCell<Vec<String>>,
    pub changes: Cell<usize>,
    /// in place of the start below
    pub start: RefCell<Option<Start>>,
    count: Cell<usize>,
}

impl TriggerHost for Office {
    fn now(&self) -> f64 {
        self.now.get()
    }
    fn zone(&self) -> TimeZone {
        self.zone.borrow().clone().unwrap_or_else(paris)
    }
    fn start(&self, trigger: Trigger, prompt: String, on_wait: OnWait, tune: RunTune, choices: Vec<LaunchChoice>) -> Starting {
        if let Some(start) = &*self.start.borrow() {
            return start(trigger, on_wait, tune);
        }
        if trigger.input.cwd.contains("untrusted") {
            return ready(Err("not trusted".to_owned())).boxed_local();
        }
        self.count.set(self.count.get() + 1);
        let id = format!("session-{}", self.count.get());
        self.states.borrow_mut().insert(id.clone(), SessionState::Work);
        if !trigger.input.team.is_empty() {
            self.pipelines.borrow_mut().insert(id.clone(), PipelineRun { open: true, working: true, only_waits_for_go: false, spent: 0.0 });
        }
        self.started.borrow_mut().push((trigger, prompt, choices));
        ready(Ok(id)).boxed_local()
    }
    fn session_state(&self, session_id: &str) -> Option<SessionState> {
        self.states.borrow().get(session_id).cloned().filter(|_| !self.forgets.get())
    }
    fn run_script(&self, request: ScriptRequest) -> LocalBoxFuture<'static, Result<ScriptResult, ScriptRefused>> {
        match &*self.script_mode.borrow() {
            ScriptMode::Refused(refused) => ready(Err(refused.clone())).boxed_local(),
            #[cfg(unix)]
            ScriptMode::Real(scripts) => scripts.run(request),
            ScriptMode::ByHand => {
                let (end, ended) = oneshot::channel();
                let stop = request.stop.clone();
                self.requests.borrow_mut().push(request);
                self.pending.borrow_mut().push_back(end);
                async move {
                    let stopped = async {
                        match stop {
                            Some(mut stop) => stop.wait_for(|stop| *stop).await.map(|_| ()).ok(),
                            None => None,
                        }
                    };
                    tokio::select! {
                        Some(()) = stopped => Ok(result(None, "", true)),
                        Ok(value) = ended => Ok(value),
                        else => std::future::pending().await,
                    }
                }
                .boxed_local()
            }
        }
    }
    fn waits_on_answer(&self, session_id: &str) -> bool {
        self.answering.borrow().contains(session_id)
    }
    fn allowed_folder(&self, cwd: &str) -> Option<String> {
        let allowed = cwd.starts_with("/work/") || cwd.starts_with(std::env::temp_dir().to_str().expect("a path"));
        (allowed && !self.no_folder.get()).then(|| cwd.to_owned())
    }
    fn has_team(&self, id: &str) -> bool {
        id == "pipeline1"
    }
    fn paused(&self) -> bool {
        self.paused.get()
    }
    fn session_ends(&self) -> Option<HashMap<String, SessionEnd>> {
        Some(self.ends.borrow().clone())
    }
    fn pipeline_run(&self, lead: &str) -> Option<PipelineRun> {
        self.pipelines.borrow().get(lead).copied()
    }
    fn stop_pipeline_run(&self, lead: &str) {
        self.stopped.borrow_mut().push(lead.to_owned());
        if let Some(pipeline) = self.pipelines.borrow_mut().get_mut(lead) {
            (pipeline.open, pipeline.working) = (false, false);
        }
    }
    fn on_run_end(&self, _trigger: &Trigger, run: &TriggerRun) {
        self.told.borrow_mut().push(run.clone());
    }
    fn on_script_failed(&self, _trigger: &Trigger, run: &TriggerRun) {
        self.failures.borrow_mut().push(run.clone());
    }
    fn on_missed(&self, trigger: &Trigger, at: f64, caught_up: bool) {
        self.missed.borrow_mut().push((trigger.input.name.clone(), at, caught_up));
    }
    fn on_held(&self, trigger: &Trigger) {
        self.held.borrow_mut().push(trigger.input.name.clone());
    }
    fn on_change(&self) {
        self.changes.set(self.changes.get() + 1);
    }
    fn log(&self, message: &str) {
        self.logged.borrow_mut().push(message.to_owned());
    }
}

/// What a script ended with: its code, what it wrote, and whether it was stopped.
pub fn result(code: Option<i32>, output: &str, stopped: bool) -> ScriptResult {
    let outcome = ScriptOutcome { code: code.map(|code| Num(f64::from(code))), ms: Num(12.0), output: output.to_owned(), timed_out: false, stopped };
    ScriptResult { outcome, stdout: String::new() }
}

pub struct Setup {
    pub triggers: Rc<Triggers>,
    pub office: Rc<Office>,
    pub file: PathBuf,
    _folder: Option<TempDir>,
}

pub fn no_tune() -> RunTune {
    RunTune { model: None, effort: None, provider: None }
}

pub fn setup_at(now: f64) -> Setup {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("triggers.json");
    Setup { _folder: Some(folder), ..on(file, now) }
}

/// Another run of the server on the same file.
pub fn on(file: PathBuf, now: f64) -> Setup {
    let office = Rc::new(Office { now: Cell::new(now), ..Office::default() });
    Setup { triggers: Triggers::new(file.clone(), office.clone()), office, file, _folder: None }
}

pub fn setup() -> Setup {
    setup_at(at(11, 9, 8, 0, 5))
}

pub fn input() -> TriggerInput {
    TriggerInput { name: "Recap".into(), cwd: "/work/app".into(), prompt: "Sum up yesterday.".into(), ..default_trigger() }
}

pub fn named(name: &str) -> TriggerInput {
    TriggerInput { name: name.into(), ..input() }
}

pub fn hooked() -> TriggerInput {
    TriggerInput { kind: TriggerKind::Webhook, ..input() }
}

pub fn scheduled(cron: &str) -> TriggerInput {
    TriggerInput { cron: cron.into(), ..input() }
}

/// `input()` as JSON with these fields over it.
pub fn raw(fields: Value) -> Value {
    let mut raw = serde_json::to_value(input()).expect("JSON");
    for (key, value) in fields.as_object().expect("fields") {
        raw[key] = value.clone();
    }
    raw
}

impl Setup {
    pub fn add(&self, input: TriggerInput) -> Trigger {
        self.triggers.save(None, input, None).expect("saved").expect("accepted")
    }
    pub fn change(&self, id: &str, input: TriggerInput) -> Trigger {
        self.triggers.save(Some(id), input, None).expect("saved").expect("accepted")
    }
    pub async fn fire(&self, id: &str, source: TriggerRunSource) -> TriggerRun {
        self.triggers.fire(id, source, None, no_tune(), Vec::new()).await
    }
    pub async fn outcome(&self, id: &str, source: TriggerRunSource) -> TriggerRunOutcome {
        self.fire(id, source).await.outcome
    }
    pub async fn call(&self, id: &str, body: &str) -> TriggerRun {
        self.triggers.fire(id, TriggerRunSource::Webhook, Some(body.into()), no_tune(), Vec::new()).await
    }
    pub fn set_state(&self, session_id: &str, state: SessionState) {
        self.office.states.borrow_mut().insert(session_id.into(), state);
    }
    pub fn end_of(&self, session_id: &str, end: Option<RunEnd>, state: SessionState) {
        self.office.ends.borrow_mut().insert(session_id.into(), SessionEnd { end, state });
    }
    pub fn started(&self) -> usize {
        self.office.started.borrow().len()
    }
    pub fn run_of(&self, id: &str) -> Option<TriggerRun> {
        self.triggers.recent_runs().into_iter().find(|run| run.id == id)
    }
}
