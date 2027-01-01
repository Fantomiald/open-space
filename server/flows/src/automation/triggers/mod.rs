//! Triggers, their clock and their places.

use crate::base::{random, random_hex};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::Value;
use shared::automation::cron::{ClockMinute, cron_matches, minute_of, next_cron_run, parse_cron, repeated_run, skipped_run_due, wall_minute_of};
use shared::automation::scripts::condition_of;
use shared::automation::triggers::{DEFAULT_HOOK_RUNS, KEPT_DELETED, KEPT_RUNS, KEPT_VERSIONS, MAX_HOOK_BODY, MAX_QUEUED, MAX_TRIGGERS, changed_fields, is_bad_end, tuned_trigger};
use shared::lists::js;
use shared::types::{
    DeletedTrigger, LaunchChoice, Num, PermissionMode, Record, RunEnd, RunPlace, RunTune, ScriptCondition, ScriptOutcome, Secret, SessionState, Trigger, TriggerAuthor,
    TriggerError, TriggerInput, TriggerKind, TriggerRun, TriggerRunOutcome, TriggerRunSource, TriggerScript, TriggerVersion, TriggerWithoutToken,
};
use tokio::sync::{Notify, watch};
use tokio::task::{JoinHandle, spawn_local};
use tokio::time::{Instant, MissedTickBehavior, interval_at};

use self::stored::{KeptDeleted, Saved, Waited, parse_stored};
use crate::base::secrets::secrets_match;
use crate::base::stored_file::{read_stored_json, write_whole};
use crate::base::{json, now_ms, text};
use crate::i18n::st;
use crate::scripts::run::{ScriptOwner, ScriptRefused, ScriptRequest, ScriptResult};

pub mod keys;
pub mod seats;
mod stored;
pub mod wakes;

/// Called when a run's session waits for a place among the live ones, with their number.
pub type OnWait = Box<dyn Fn(usize)>;

/// What became of a session, as `session_ends` tells it.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionEnd {
    pub end: Option<RunEnd>,
    pub state: SessionState,
}

/// The pipeline run a trigger's run launched: still open or not, at work or not, whether it only waits for the user's go,
/// and what its sessions spent so far.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PipelineRun {
    pub open: bool,
    pub working: bool,
    pub only_waits_for_go: bool,
    pub spent: f64,
}

/// What the triggers are given.
pub trait TriggerHost {
    fn now(&self) -> f64 {
        now_ms() as f64
    }
    fn zone(&self) -> TimeZone {
        TimeZone::system()
    }
    fn start(&self, trigger: Trigger, prompt: String, on_wait: OnWait, tune: RunTune, choices: Vec<LaunchChoice>) -> LocalBoxFuture<'static, Result<String, String>>;
    fn session_state(&self, session_id: &str) -> Option<SessionState>;
    fn run_script(&self, request: ScriptRequest) -> LocalBoxFuture<'static, Result<ScriptResult, ScriptRefused>>;
    fn waits_on_answer(&self, _session_id: &str) -> bool {
        false
    }
    fn allowed_folder(&self, cwd: &str) -> Option<String>;
    fn has_team(&self, _id: &str) -> bool {
        false
    }
    fn paused(&self) -> bool {
        false
    }
    fn session_ends(&self) -> Option<HashMap<String, SessionEnd>> {
        None
    }
    fn pipeline_run(&self, _lead_session_id: &str) -> Option<PipelineRun> {
        None
    }
    fn stop_pipeline_run(&self, _lead_session_id: &str) {}
    fn on_run_end(&self, _trigger: &Trigger, _run: &TriggerRun) {}
    fn on_script_failed(&self, _trigger: &Trigger, _run: &TriggerRun) {}
    fn on_missed(&self, _trigger: &Trigger, _at: f64, _caught_up: bool) {}
    fn on_held(&self, _trigger: &Trigger) {}
    fn on_change(&self) {}
    fn log(&self, message: &str);
}

const CHECK: Duration = Duration::from_secs(20);
const ASLEEP_MS: f64 = 60_000.0;
const CLOCK_SAVE_MS: f64 = 5.0 * 60_000.0;
const MISSED_LOOKUPS: usize = 5000;
/// how often the queues look for a run that ended
const DRAIN: Duration = Duration::from_secs(2);
/// Runs of one trigger that may wait for the user's answer to their question without holding it.
const ANSWER_WAITS: usize = 1;
/// The end of a script's output a failed run's reason keeps: with its first line, within what a reload keeps of it.
const ERROR_OUTPUT: i64 = 200;

/// The id of a trigger or of a run.
pub fn new_id() -> String {
    random_hex(8)
}

/// What a webhook's address ends with.
pub fn new_token() -> Secret {
    Secret::from(URL_SAFE_NO_PAD.encode(random::<32>()))
}

/// A run that is not over yet.
fn is_pending(outcome: &TriggerRunOutcome) -> bool {
    matches!(outcome, TriggerRunOutcome::Queued | TriggerRunOutcome::Seat | TriggerRunOutcome::Script)
}

fn data_block(tag: &str, about: fn(&str) -> String, body: &str) -> String {
    format!("\n\n{}\n<{tag}>\n{body}\n</{tag}>", about(tag))
}

/// The first message of a run: the trigger's prompt, then what a webhook sent, as data in a block of its own whose fence
/// carries a random word (the sender cannot close it early), never as instructions.
pub fn run_prompt(prompt: &str, payload: Option<&str>) -> String {
    let Some(payload) = payload else { return prompt.to_owned() };
    let body = js::head(payload, MAX_HOOK_BODY);
    // what is not JSON is sent as text
    let body = json::parse(&body).map_or(body, |value| json::stringify_pretty(&value));
    format!("{prompt}{}", data_block(&format!("webhook-data-{}", random_hex(6)), st().prompt.webhook_data, &body))
}

/// A run's first message with what its condition wrote, as data too; nothing added when it wrote nothing.
fn with_output(prompt: String, output: &str) -> String {
    if text::trim(output).is_empty() {
        return prompt;
    }
    prompt + &data_block(&format!("script-output-{}", random_hex(6)), st().prompt.script_output, output)
}

/// Why a script failed: its time limit or its exit code, then the end of what it wrote.
fn script_error(script: &TriggerScript, outcome: &ScriptOutcome) -> String {
    let end = text::slice(outcome.output.trim_end_matches(js::is_space), -ERROR_OUTPUT, None);
    if !outcome.timed_out {
        return (st().triggers.script_failed)(outcome.code.map(|code| code.0), &end);
    }
    let late = (st().triggers.script_timed_out)(script.script.minutes.0);
    if end.is_empty() { late } else { format!("{late}\n{end}") }
}

/// A run's first message, once its session has a name: that name first, as the identity only gives the trigger's.
pub fn run_first_message(name: &str, text: &str) -> String {
    format!("{}\n\n{text}", (st().prompt.run_name)(name))
}

/// Whether a session of a previous run is still busy (`state`: its state, or None when it is gone).
pub fn still_busy(state: Option<&SessionState>) -> bool {
    matches!(state, Some(SessionState::Starting | SessionState::Work | SessionState::Perm))
}

/// `dd/mm hh:mm`, local.
pub fn clock_of(at: f64, zone: &TimeZone) -> String {
    let Ok(time) = Timestamp::from_millisecond(at as i64) else { return String::new() };
    let time = zone.to_datetime(time);
    format!("{:02}/{:02} {:02}:{:02}", time.day(), time.month(), time.hour(), time.minute())
}

/// The last time the expression came between `from` and the minute of `to`, which the clock fires itself.
pub fn last_missed(expression: &str, from: f64, to: f64, zone: &TimeZone) -> Option<f64> {
    let cron = parse_cron(expression)?;
    let before = minute_of(to) * 60_000.0;
    let runs = std::iter::successors(next_cron_run(&cron, from, zone), |&at| next_cron_run(&cron, at, zone));
    runs.take_while(|&at| at < before).take(MISSED_LOOKUPS).last()
}

fn tuned(trigger: &Trigger, tune: &RunTune) -> Trigger {
    Trigger { input: tuned_trigger(&trigger.input, tune), ..trigger.clone() }
}

/// Why a run that waited for a place must not start: its trigger gone, the automatons paused, or what it may do changed
/// since it fired (it would run with rights the user took back), read on the trigger as it is now with the run's own
/// choices over it (`tune`: a run_trigger's agent is the run's, not a change). A test run keeps its own mode and no rules.
pub fn run_refusal(current: Option<&Trigger>, fired: &Trigger, tune: &RunTune, paused: bool) -> Option<String> {
    let Some(current) = current else { return Some(st().triggers.unknown.to_owned()) };
    if paused {
        return Some(st().triggers.paused.to_owned());
    }
    let (now, then) = (tuned_trigger(&current.input, tune), &fired.input);
    let test = then.permission_mode == PermissionMode::Plan && then.allowed_tools.is_empty();
    let same = now.cwd == then.cwd
        && now.team == then.team
        && now.account == then.account
        && now.browser == then.browser
        && now.remote == then.remote
        && now.restrict == then.restrict
        && now.provider == then.provider
        && now.script == then.script
        && (test || now.run_in == then.run_in)
        && (test || (now.permission_mode == then.permission_mode && now.allowed_tools == then.allowed_tools));
    (!same).then(|| st().triggers.changed_while_waiting.to_owned())
}

/// One run, shared by the list and by what carries it out.
type Run = Rc<RefCell<TriggerRun>>;

/// What one firing carries, kept with it while a webhook call waits its turn.
struct Call {
    run: Run,
    payload: Option<String>,
    tune: RunTune,
    choices: Vec<LaunchChoice>,
    seat: Rc<Notify>,
}

struct Delivery {
    trigger_id: String,
    name: String,
    at: f64,
    run: Run,
}

const DELIVERY_KEPT_MS: f64 = 24.0 * 3_600_000.0;
const KEPT_DELIVERIES: usize = 1000;

#[derive(Default)]
struct State {
    deliveries: VecDeque<Delivery>,
    triggers: Vec<Trigger>,
    /// newest first
    runs: Vec<Run>,
    history: Record<Vec<TriggerVersion>>,
    deleted: Vec<KeptDeleted>,
    /// what each pipeline run spent waiting for the user's go, by run
    waited: Record<Waited>,
    /// the minute each cron trigger last fired in, and that minute on the local clock
    fired_in: HashMap<String, ClockMinute>,
    /// sessions being started, by trigger
    firing: HashMap<String, usize>,
    /// the scripts at work, by their run: what stops each
    scripts: Vec<(Run, watch::Sender<bool>)>,
    /// the webhook calls waiting their turn, by trigger, oldest first
    queues: Vec<(String, VecDeque<Call>)>,
    checked_at: f64,
    clock_saved_at: f64,
}

impl State {
    fn get(&self, id: &str) -> Option<&Trigger> {
        self.triggers.iter().find(|trigger| trigger.id == id)
    }

    fn keeps(&self, run: &Run) -> bool {
        self.runs.iter().any(|each| Rc::ptr_eq(each, run))
    }

    fn queue(&mut self, id: &str) -> Option<&mut VecDeque<Call>> {
        self.queues.iter_mut().find(|(each, _)| each == id).map(|(_, queue)| queue)
    }

    /// Runs `run`'s trigger had before it, newest first.
    fn others<'a>(&'a self, run: &'a Run) -> impl Iterator<Item = &'a Run> {
        let id = run.borrow().trigger_id.clone();
        self.runs.iter().filter(move |each| !Rc::ptr_eq(each, run) && each.borrow().trigger_id == id)
    }

    fn drop_run(&mut self, run: &Run) {
        self.runs.retain(|each| !Rc::ptr_eq(each, run));
    }

    fn stopper_of(&mut self, run: &Run) -> Option<watch::Sender<bool>> {
        let at = self.scripts.iter().position(|(each, _)| Rc::ptr_eq(each, run))?;
        Some(self.scripts.remove(at).1)
    }

    fn keep_version(&mut self, id: &str, version: TriggerVersion) {
        let mut versions = vec![version];
        versions.extend(self.history.get(id).cloned().unwrap_or_default());
        versions.truncate(KEPT_VERSIONS);
        self.history.insert(id.to_owned(), versions);
    }

    /// A one-off trigger turns itself off as its run starts (saved with the run): it never comes back on its own.
    fn turn_off_if_once(&mut self, id: &str) {
        if let Some(trigger) = self.triggers.iter_mut().find(|trigger| trigger.id == id && trigger.input.once) {
            trigger.input.enabled = false;
        }
    }
}

/// The triggers, kept in OFFICE_DIR/triggers.json (0600, written atomically), fired by the clock (cron, checked every
/// 20 s, once per minute that matches), by a webhook, by the page or by an agent. A firing starts an ordinary session
/// through `TriggerHost::start`. A webhook trigger runs up to its `atOnce` sessions at once (3 when it says none), one per
/// call; a trigger whose runs go on in the same session has one at a time; the calls beyond wait in a queue, kept in memory, and start as runs end or the number is raised (starting, at
/// work, or waiting for a permission counts as working); a lower number stops nobody. A cron trigger runs one at a time:
/// a clock or agent firing while a run of it works is skipped, the next minute will come; the user's own (`manual`)
/// always starts, beside the run still at work, which then holds the clock until both are done. A pipeline's run works
/// while somebody in the pipeline run it launched does, and that run is ended past the trigger's caps. A minute missed
/// while the server was stopped is not caught up, nor is a call still queued when it stopped.
///
/// A trigger with a script runs it first: the run is answered at once, as 'script', and counts as at work. A condition
/// then starts the session or pipeline on 0, skips the run on NOTHING_TO_DO and fails it otherwise; a script run alone
/// starts no agent, its result is the run's.
// No borrow of the state is held while the host is asked anything: what it does may read the triggers again.
pub struct Triggers {
    file: PathBuf,
    host: Rc<dyn TriggerHost>,
    state: RefCell<State>,
    timers: RefCell<Vec<JoinHandle<()>>>,
}

impl Triggers {
    pub fn new(file: PathBuf, host: Rc<dyn TriggerHost>) -> Rc<Self> {
        Rc::new(Self { file, host, state: RefCell::default(), timers: RefCell::default() })
    }

    pub fn load(&self) {
        let Some(raw) = read_stored_json(&self.file, Value::is_object, |message| self.host.log(message)) else { return };
        let stored = parse_stored(&raw);
        let mut state = self.state.borrow_mut();
        state.triggers = stored.triggers;
        state.runs = stored.runs.into_iter().map(|run| Rc::new(RefCell::new(run))).collect();
        state.checked_at = stored.checked_at;
        state.history = stored.history;
        state.deleted = stored.deleted;
        state.waited = stored.waited;
    }

    /// Starts the clock and the look at the queues.
    pub fn start(self: &Rc<Self>) {
        let every = |period: Duration, act: fn(&Rc<Self>)| {
            let triggers = Rc::downgrade(self);
            let mut timer = interval_at(Instant::now() + period, period);
            timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
            spawn_local(async move {
                loop {
                    timer.tick().await;
                    let Some(triggers) = triggers.upgrade() else { break };
                    act(&triggers);
                }
            })
        };
        self.timers.replace(vec![every(CHECK, Self::tick), every(DRAIN, Self::drain)]);
    }

    pub fn stop(&self) {
        for timer in self.timers.take() {
            timer.abort();
        }
        for (_, stopper) in &self.state.borrow().scripts {
            stopper.send_replace(true);
        }
    }

    pub fn list(&self) -> Vec<Trigger> {
        self.state.borrow().triggers.clone()
    }

    pub fn recent_runs(&self) -> Vec<TriggerRun> {
        self.state.borrow().runs.iter().map(|run| run.borrow().clone()).collect()
    }

    pub fn get(&self, id: &str) -> Option<Trigger> {
        self.state.borrow().get(id).cloned()
    }

    pub fn versions(&self) -> Record<Vec<TriggerVersion>> {
        self.state.borrow().history.clone()
    }

    /// The triggers deleted lately, without their token.
    pub fn removed(&self) -> Vec<DeletedTrigger> {
        let without_token = |trigger: &Trigger| TriggerWithoutToken { input: trigger.input.clone(), id: trigger.id.clone(), created_at: trigger.created_at };
        self.state.borrow().deleted.iter().map(|entry| DeletedTrigger { at: entry.at, by: entry.by.clone(), trigger: without_token(&entry.trigger) }).collect()
    }

    /// Adds a trigger (`id` None) or changes one; its folder must lie in the allowed roots. Of the triggers its runs may
    /// start, only the other ones that exist are kept. A change made by `by` (anyone but the user in the page) keeps the
    /// version it replaces in the trigger's history, unless it only turns the trigger on or off. An error of the file is
    /// one of writing it: the change is made, and not saved.
    pub fn save(&self, id: Option<&str>, input: TriggerInput, by: Option<TriggerAuthor>) -> io::Result<Result<Trigger, TriggerError>> {
        let input = match self.checked(id, input) {
            Ok(input) => input,
            Err(error) => return Ok(Err(error)),
        };
        let now = Num(self.host.now());
        let trigger = {
            let mut state = self.state.borrow_mut();
            match id {
                None if state.triggers.len() >= MAX_TRIGGERS => return Ok(Err(TriggerError::TooMany)),
                None => {
                    let trigger = Trigger { input, id: new_id(), token: new_token(), created_at: now };
                    state.triggers.push(trigger.clone());
                    trigger
                }
                Some(id) => {
                    let Some(kept) = state.triggers.iter_mut().find(|trigger| trigger.id == id) else { return Ok(Err(TriggerError::Unknown)) };
                    let before = std::mem::replace(&mut kept.input, input);
                    let trigger = kept.clone();
                    if let Some(by) = by.filter(|_| !changed_fields(&before, &trigger.input).is_empty()) {
                        state.keep_version(id, TriggerVersion { at: now, by, input: before });
                    }
                    trigger
                }
            }
        };
        self.store(true)?;
        Ok(Ok(trigger))
    }

    /// Puts back a version from a trigger's history, or a deleted trigger (with its id and webhook token), checked as when
    /// saved.
    pub fn restore(&self, id: &str, at: f64) -> io::Result<Result<Trigger, TriggerError>> {
        if self.get(id).is_some() {
            let version = self.state.borrow().history.get(id).and_then(|versions| versions.iter().find(|each| each.at.0 == at).cloned());
            let Some(version) = version else { return Ok(Err(TriggerError::Unknown)) };
            let restored = self.save(Some(id), version.input.clone(), Some(TriggerAuthor::Restore))?;
            if restored.is_ok() {
                if let Some(versions) = self.state.borrow_mut().history.get_mut(id) {
                    versions.retain(|each| *each != version);
                }
                self.store(true)?;
            }
            return Ok(restored);
        }
        let (entry, full) = {
            let state = self.state.borrow();
            (state.deleted.iter().find(|each| each.trigger.id == id && each.at.0 == at).cloned(), state.triggers.len() >= MAX_TRIGGERS)
        };
        let Some(entry) = entry else { return Ok(Err(TriggerError::Unknown)) };
        if full {
            return Ok(Err(TriggerError::TooMany));
        }
        let trigger = match self.checked(Some(id), entry.trigger.input.clone()) {
            Ok(input) => Trigger { input, ..entry.trigger },
            Err(error) => return Ok(Err(error)),
        };
        {
            let mut state = self.state.borrow_mut();
            state.triggers.push(trigger.clone());
            state.deleted.retain(|each| !(each.trigger.id == id && each.at.0 == at));
        }
        self.store(true)?;
        Ok(Ok(trigger))
    }

    /// What a trigger says once its folder is resolved in the roots and its pipeline and the triggers it starts exist.
    fn checked(&self, id: Option<&str>, mut input: TriggerInput) -> Result<TriggerInput, TriggerError> {
        if !input.team.is_empty() && !self.host.has_team(&input.team) {
            return Err(TriggerError::Team);
        }
        input.cwd = if input.team.is_empty() { self.host.allowed_folder(&input.cwd).ok_or(TriggerError::Folder)? } else { String::new() };
        let others: Vec<String> = self.state.borrow().triggers.iter().filter(|trigger| Some(trigger.id.as_str()) != id).map(|trigger| trigger.id.clone()).collect();
        input.may_start.retain(|each| others.contains(each));
        if let Some(script) = &mut input.script {
            // its own folder, else the trigger's (left empty, so that it follows it); a pipeline's trigger has none to give
            let wanted = if script.cwd.is_empty() { &input.cwd } else { &script.cwd };
            let folder = Some(wanted).filter(|wanted| !wanted.is_empty()).and_then(|wanted| self.host.allowed_folder(wanted)).ok_or(TriggerError::Folder)?;
            if !script.cwd.is_empty() {
                script.cwd = folder;
            }
        }
        Ok(input)
    }

    pub fn pause_launches_of(&self, team_id: &str) -> io::Result<()> {
        let mut changed = false;
        for trigger in &mut self.state.borrow_mut().triggers {
            if trigger.input.team == team_id && trigger.input.enabled {
                trigger.input.enabled = false;
                changed = true;
            }
        }
        if changed { self.store(true) } else { Ok(()) }
    }

    /// Deletes a trigger, kept among the deleted ones (restorable) along with its history; the oldest of them go for good.
    pub fn remove(&self, id: &str, by: TriggerAuthor) -> io::Result<bool> {
        let now = Num(self.host.now());
        {
            let mut state = self.state.borrow_mut();
            let Some(at) = state.triggers.iter().position(|trigger| trigger.id == id) else { return Ok(false) };
            let gone = state.triggers.remove(at);
            state.deleted.retain(|entry| entry.trigger.id != id);
            state.deleted.insert(0, KeptDeleted { at: now, by, trigger: gone });
            state.deleted.truncate(KEPT_DELETED);
            let history: Record<_> = state
                .history
                .iter()
                .filter(|(known, _)| state.triggers.iter().chain(state.deleted.iter().map(|entry| &entry.trigger)).any(|trigger| trigger.id == *known))
                .map(|(known, versions)| (known.to_owned(), versions.clone()))
                .collect();
            state.history = history;
            // no run may start it any more
            for trigger in &mut state.triggers {
                trigger.input.may_start.retain(|each| each != id);
            }
            state.runs.retain(|run| run.borrow().trigger_id != id);
            state.queues.retain(|(each, _)| each != id);
            for (run, stopper) in &state.scripts {
                if run.borrow().trigger_id == id {
                    stopper.send_replace(true);
                }
            }
        }
        self.store(true)?;
        Ok(true)
    }

    /// Stops a run's script, or takes a waiting call out of its queue.
    pub fn cancel(&self, run_id: &str) -> io::Result<bool> {
        let cancelled = {
            let mut state = self.state.borrow_mut();
            let at_work = state.scripts.iter().find(|(run, _)| run.borrow().id == run_id).map(|(run, _)| run.clone());
            let run = match at_work {
                Some(run) => {
                    if let Some(stopper) = state.stopper_of(&run) {
                        stopper.send_replace(true);
                    }
                    Some(run)
                }
                None => state.queues.iter_mut().find_map(|(_, queue)| {
                    let at = queue.iter().position(|call| call.run.borrow().id == run_id)?;
                    queue.remove(at).map(|call| call.run)
                }),
            };
            run.inspect(|run| run.borrow_mut().outcome = TriggerRunOutcome::Cancelled).is_some()
        };
        if cancelled {
            self.store(true)?;
        }
        Ok(cancelled)
    }

    /// The trigger a webhook names, when its token matches (constant time) and it is a webhook trigger turned on.
    pub fn hook(&self, id: &str, token: &str) -> Option<Trigger> {
        let trigger = self.get(id)?;
        (trigger.input.kind == TriggerKind::Webhook && trigger.input.enabled && secrets_match(trigger.token.expose(), Some(token))).then_some(trigger)
    }

    /// Every cron trigger turned on whose expression matches this minute, once, as crontab does across a change of time: a
    /// local minute the clock repeats runs once (a job set for every hour runs in it again), and one it skips runs at once.
    pub fn tick(self: &Rc<Self>) {
        let (now, zone) = (self.host.now(), self.host.zone());
        let clock = ClockMinute { minute: minute_of(now), wall: wall_minute_of(now, &zone) };
        let (last, saved_at) = {
            let mut state = self.state.borrow_mut();
            (std::mem::replace(&mut state.checked_at, now), state.clock_saved_at)
        };
        let asleep = last != 0.0 && now - last > ASLEEP_MS;
        // what was missed is said before anything of this minute starts
        let catching_up = asleep.then(|| self.catch_up(last, now));
        if !asleep && now - saved_at > CLOCK_SAVE_MS {
            // said in the log
            let _ = self.store(false);
        }
        let due: Vec<String> = {
            let mut state = self.state.borrow_mut();
            let State { triggers, fired_in, .. } = &mut *state;
            let mut due = Vec::new();
            for trigger in triggers.iter().filter(|trigger| trigger.input.kind == TriggerKind::Cron && trigger.input.enabled) {
                let fired = fired_in.get(&trigger.id).copied();
                if fired.is_some_and(|fired| fired.minute == clock.minute) {
                    continue;
                }
                let Some(cron) = parse_cron(&trigger.input.cron) else { continue };
                if fired.is_some_and(|fired| repeated_run(&cron, fired, clock)) {
                    continue;
                }
                if !cron_matches(&cron, now, &zone) && !(last != 0.0 && !asleep && skipped_run_due(&cron, last, now, &zone)) {
                    continue;
                }
                fired_in.insert(trigger.id.clone(), clock);
                due.push(trigger.id.clone());
            }
            due
        };
        for id in due {
            // the run goes on by itself
            drop(self.fire(&id, TriggerRunSource::Cron, None, no_tune(), Vec::new()));
        }
        if let Some(catching_up) = catching_up {
            spawn_local(catching_up);
        }
    }

    fn new_run(&self, trigger_id: &str, source: TriggerRunSource) -> TriggerRun {
        TriggerRun {
            id: new_id(),
            trigger_id: trigger_id.to_owned(),
            at: Num(self.host.now()),
            source,
            outcome: TriggerRunOutcome::Queued,
            session_id: None,
            error: None,
            end: None,
            told: None,
            places: None,
            script: None,
            times: None,
        }
    }

    /// Starts a run, or queues it when a webhook trigger already works at its limit (a cron trigger's is skipped instead,
    /// unless the user asked for it). `payload`: what a webhook sent. `tune`: the model and effort of this run only, over
    /// the trigger's (run_trigger). `choices`: the model, effort and account a webhook call picked for some agents of the
    /// trigger's pipeline, already checked. A test run is in plan mode: the session says what it would do and changes
    /// nothing. All that it decides is done by the call itself: the run goes on whether or not the answer is waited for.
    pub fn fire(self: &Rc<Self>, id: &str, source: TriggerRunSource, payload: Option<String>, tune: RunTune, choices: Vec<LaunchChoice>) -> LocalBoxFuture<'static, TriggerRun> {
        let run = Rc::new(RefCell::new(self.new_run(id, source)));
        self.admit(id, Call { run, payload, tune, choices, seat: Rc::default() })
    }

    pub fn deliver(self: &Rc<Self>, id: &str, payload: String, choices: Vec<LaunchChoice>, delivery: Option<String>) -> LocalBoxFuture<'static, TriggerRun> {
        let taken = delivery.as_ref().and_then(|delivery| self.taken(id, delivery));
        if let Some(run) = taken {
            return ready(run).boxed_local();
        }
        let run = Rc::new(RefCell::new(self.new_run(id, TriggerRunSource::Webhook)));
        if let Some(name) = delivery {
            let at = self.host.now();
            let mut state = self.state.borrow_mut();
            state.deliveries.push_back(Delivery { trigger_id: id.to_owned(), name, at, run: run.clone() });
            if state.deliveries.len() > KEPT_DELIVERIES {
                state.deliveries.pop_front();
            }
        }
        let seat = Rc::new(Notify::new());
        let mut started = self.admit(id, Call { run: run.clone(), payload: Some(payload), tune: no_tune(), choices, seat: seat.clone() });
        async move {
            tokio::select! {
                biased;
                now = &mut started => now,
                () = seat.notified() => run.borrow().clone(),
            }
        }
        .boxed_local()
    }

    fn taken(&self, id: &str, name: &str) -> Option<TriggerRun> {
        let mut state = self.state.borrow_mut();
        let now = self.host.now();
        state.deliveries.retain(|delivery| {
            let again = matches!(delivery.run.borrow().outcome, TriggerRunOutcome::Failed | TriggerRunOutcome::Skipped);
            now - delivery.at < DELIVERY_KEPT_MS && !again
        });
        let known = state.deliveries.iter().find(|delivery| delivery.trigger_id == id && delivery.name == name)?;
        Some(known.run.borrow().clone())
    }

    fn admit(self: &Rc<Self>, id: &str, call: Call) -> LocalBoxFuture<'static, TriggerRun> {
        let run = call.run.clone();
        let source = run.borrow().source.clone();
        let ended = |outcome: TriggerRunOutcome, why: &str| {
            let mut run = run.borrow_mut();
            (run.outcome, run.error) = (outcome, Some(why.to_owned()));
        };
        let failed = |why: &str| {
            ended(TriggerRunOutcome::Failed, why);
            ready(run.borrow().clone()).boxed_local()
        };
        let skipped = |why: &str| {
            ended(TriggerRunOutcome::Skipped, why);
            ready(self.record(&run)).boxed_local()
        };
        let Some(trigger) = self.get(id) else { return failed(st().triggers.unknown) };
        if self.host.paused() {
            return skipped(st().triggers.paused);
        }
        if source == TriggerRunSource::Agent && !trigger.input.enabled {
            return failed(st().triggers.disabled);
        }
        let queued = self.state.borrow_mut().queue(id).map_or(0, |queue| queue.len());
        if queued == 0 && self.room(&trigger) > 0 {
            return self.launch(trigger, call);
        }
        if trigger.input.kind != TriggerKind::Webhook {
            // the user's own run of a cron trigger is never turned away: it starts beside the one still at work, and counts
            // like it in room(), so the clock waits for both
            if source == TriggerRunSource::Manual && trigger.input.run_in != Some(RunPlace::Same) {
                return self.launch(trigger, call);
            }
            if !trigger.input.team.is_empty() && source != TriggerRunSource::Agent && !self.held_already(id) {
                self.host.on_held(&trigger);
            }
            return skipped(st().triggers.still_busy);
        }
        if queued >= MAX_QUEUED {
            return skipped(st().triggers.queue_full);
        }
        run.borrow_mut().outcome = TriggerRunOutcome::Queued;
        {
            let mut state = self.state.borrow_mut();
            if state.queue(id).is_none() {
                state.queues.push((id.to_owned(), VecDeque::new()));
            }
            if let Some(queue) = state.queue(id) {
                queue.push_back(call);
            }
        }
        ready(self.record(&run)).boxed_local()
    }

    /// Whether the trigger's latest run was already skipped for a run still at work.
    fn held_already(&self, id: &str) -> bool {
        let state = self.state.borrow();
        let latest = state.runs.iter().map(|run| run.borrow()).find(|run| run.trigger_id == id);
        latest.is_some_and(|run| run.outcome == TriggerRunOutcome::Skipped && run.error.as_deref() == Some(st().triggers.still_busy))
    }

    /// Starts the waiting calls that now have room, oldest first; a paused trigger keeps its own waiting.
    pub fn drain(self: &Rc<Self>) {
        self.watch_ends();
        if self.host.paused() {
            return;
        }
        let ids: Vec<String> = self.state.borrow().queues.iter().map(|(id, _)| id.clone()).collect();
        for id in ids {
            if let Some(trigger) = self.get(&id) {
                while self.get(&id).is_some_and(|now| now.input.enabled) && self.state.borrow_mut().queue(&id).is_some_and(|queue| !queue.is_empty()) && self.room(&trigger) > 0 {
                    let Some(next) = self.state.borrow_mut().queue(&id).and_then(VecDeque::pop_front) else { break };
                    drop(self.launch(trigger.clone(), next));
                }
            }
            let mut state = self.state.borrow_mut();
            let gone = state.get(&id).is_none();
            state.queues.retain(|(each, queue)| *each != id || !(gone || queue.is_empty()));
        }
    }

    /// Says what was missed between `from` and `to`, at once; the future then starts, one after the other, those that
    /// catch up.
    pub fn catch_up(self: &Rc<Self>, from: f64, to: f64) -> impl Future<Output = ()> + 'static {
        let (paused, zone) = (self.host.paused(), self.host.zone());
        let mut late = Vec::new();
        for trigger in self.list().into_iter().filter(|trigger| trigger.input.kind == TriggerKind::Cron && trigger.input.enabled) {
            let Some(at) = last_missed(&trigger.input.cron, from, to, &zone) else { continue };
            if self.state.borrow().runs.iter().map(|run| run.borrow()).any(|run| run.trigger_id == trigger.id && run.at.0 >= at) {
                continue;
            }
            let mut run = self.new_run(&trigger.id, TriggerRunSource::Cron);
            (run.at, run.outcome, run.error) = (Num(at), TriggerRunOutcome::Missed, Some((st().triggers.missed)(&clock_of(at, &zone))));
            self.record(&Rc::new(RefCell::new(run)));
            let caught_up = trigger.input.catch_up && !paused;
            self.host.on_missed(&trigger, at, caught_up);
            if caught_up {
                late.push(trigger.id);
            }
        }
        let triggers = self.clone();
        async move {
            for id in late {
                triggers.fire(&id, TriggerRunSource::CatchUp, None, no_tune(), Vec::new()).await;
            }
        }
    }

    /// Takes the real ends of the runs' sessions, and tells once of a run that went wrong.
    pub fn watch_ends(&self) {
        let Some(ends) = self.host.session_ends() else { return };
        let mut changed = self.cap_pipeline_runs();
        let runs = self.state.borrow().runs.clone();
        let mut seen = HashSet::new();
        for run in runs {
            // a session several runs went on in ends for the last of them
            if run.borrow().session_id.as_ref().is_some_and(|id| !seen.insert(id.clone())) {
                continue;
            }
            let now = {
                let mut run = run.borrow_mut();
                let session = run.session_id.as_ref().filter(|_| run.outcome == TriggerRunOutcome::Started).and_then(|id| ends.get(id));
                let Some(session) = session else { continue };
                if session.end.is_some() && session.end != run.end {
                    run.end.clone_from(&session.end);
                    changed = true;
                }
                let Some(end) = run.end.clone() else { continue };
                if run.told == Some(true) || run.source == TriggerRunSource::Test || !is_bad_end(&end) || still_busy(Some(&session.state)) {
                    continue;
                }
                if end == RunEnd::Unfinished && !matches!(session.state, SessionState::Closed | SessionState::Error) {
                    continue;
                }
                run.told = Some(true);
                changed = true;
                run.clone()
            };
            if let Some(trigger) = self.get(&now.trigger_id) {
                self.host.on_run_end(&trigger, &now);
            }
        }
        if changed {
            // said in the log
            let _ = self.store(true);
        }
    }

    /// A pipeline run a trigger launched is stopped past the trigger's caps: its time since the run fired, less what it spent
    /// waiting for the user's go, and the cost of all its sessions together. The run ends "capped", and the user is told.
    fn cap_pipeline_runs(&self) -> bool {
        let mut changed = false;
        let runs = self.state.borrow().runs.clone();
        for run in runs {
            let (id, trigger_id, lead, at) = {
                let run = run.borrow();
                let Some(lead) = run.session_id.clone().filter(|_| run.outcome == TriggerRunOutcome::Started && run.end.is_none()) else { continue };
                (run.id.clone(), run.trigger_id.clone(), lead, run.at.0)
            };
            let capped = |trigger: &Trigger| !trigger.input.team.is_empty() && (trigger.input.max_minutes.0 > 0.0 || trigger.input.max_cost.0 > 0.0);
            let Some(trigger) = self.get(&trigger_id).filter(capped) else { continue };
            let Some(pipeline) = self.host.pipeline_run(&lead).filter(|pipeline| pipeline.open) else { continue };
            let (minutes, cost) = (trigger.input.max_minutes.0, trigger.input.max_cost.0);
            let (waited, turned) = self.waited(&id, pipeline.only_waits_for_go);
            changed |= turned;
            let late = minutes > 0.0 && self.host.now() - at - waited >= minutes * 60_000.0;
            if !late && !(cost > 0.0 && pipeline.spent >= cost) {
                continue;
            }
            self.host.stop_pipeline_run(&lead);
            let now = {
                let mut run = run.borrow_mut();
                (run.end, run.told) = (Some(RunEnd::Capped), Some(true));
                run.clone()
            };
            changed = true;
            self.host.on_run_end(&trigger, &now);
        }
        changed
    }

    /// How long a pipeline run has waited for the user's go so far, and whether such a wait just began or ended.
    fn waited(&self, run_id: &str, waits: bool) -> (f64, bool) {
        let now = self.host.now();
        let mut state = self.state.borrow_mut();
        let before = state.waited.get(run_id).copied().unwrap_or_default();
        let total = before.total.0 + before.since.map_or(0.0, |since| (now - since.0).max(0.0));
        let turned = waits != before.since.is_some();
        if turned {
            state.waited.insert(run_id.to_owned(), Waited { total: Num(total), since: waits.then_some(Num(now)) });
        }
        (total, turned)
    }

    /// Whether the run still works: its session busy, or for a pipeline, somebody in the pipeline run it launched.
    fn working(&self, trigger: &Trigger, session_id: &str) -> bool {
        if trigger.input.team.is_empty() {
            still_busy(self.host.session_state(session_id).as_ref())
        } else {
            self.host.pipeline_run(session_id).is_some_and(|pipeline| pipeline.working)
        }
    }

    /// How many more runs of this trigger may start now.
    fn room(&self, trigger: &Trigger) -> i64 {
        let (mut sessions, firing) = {
            let state = self.state.borrow();
            let started = |run: &Run| {
                let run = run.borrow();
                run.session_id.clone().filter(|_| run.trigger_id == trigger.id && run.outcome == TriggerRunOutcome::Started)
            };
            (state.runs.iter().filter_map(started).collect::<Vec<_>>(), state.firing.get(&trigger.id).copied().unwrap_or(0))
        };
        let one_session = trigger.input.run_in == Some(RunPlace::Same) && trigger.input.team.is_empty();
        sessions.sort_unstable();
        sessions.dedup();
        let busy: Vec<&String> = sessions.iter().filter(|session| self.working(trigger, session)).collect();
        // a run that only waits for the user's answer lets the next one start (it may work again beside it once answered);
        // one such run at a time, so unanswered questions never pile up runs
        if one_session {
            return 1 - (busy.len() + firing) as i64;
        }
        let answering = busy.iter().filter(|session| self.host.waits_on_answer(session)).count();
        let working = busy.len() - answering.min(ANSWER_WAITS);
        let limit = match trigger.input.kind {
            TriggerKind::Webhook => trigger.input.at_once.map_or(i64::from(DEFAULT_HOOK_RUNS), |at_once| at_once.0 as i64),
            _ => 1,
        };
        limit - (working + firing) as i64
    }

    /// Starts the session of a run (counted at once, so the room is right before it is up); a queued run is updated in
    /// place. A trigger's script runs first: the run is answered at once, and what follows the script goes on by itself.
    fn launch(self: &Rc<Self>, saved: Trigger, call: Call) -> LocalBoxFuture<'static, TriggerRun> {
        let mut trigger = tuned(&saved, &call.tune);
        let run = call.run.clone();
        // a test changes nothing: plan mode, and none of the rules that let it act without asking
        let test = run.borrow().source == TriggerRunSource::Test;
        if test {
            trigger.input.permission_mode = PermissionMode::Plan;
            trigger.input.allowed_tools.clear();
            trigger.input.run_in = None;
        }
        *self.state.borrow_mut().firing.entry(trigger.id.clone()).or_default() += 1;
        // a test runs no script: a condition is left out, and a script run alone has nothing else to try
        if let Some(script) = trigger.input.script.clone().filter(|_| !test) {
            run.borrow_mut().outcome = TriggerRunOutcome::Script;
            {
                let mut state = self.state.borrow_mut();
                // nothing is dropped yet: the run may well find nothing and take the place of the last one that did
                if !state.keeps(&run) {
                    state.runs.insert(0, run.clone());
                }
            }
            self.follow(trigger, script, saved.input.enabled, call);
            // said in the log
            let _ = self.store(true);
            let now = run.borrow().clone();
            return ready(now).boxed_local();
        }
        if !test {
            self.state.borrow_mut().turn_off_if_once(&trigger.id);
        }
        let prompt = run_prompt(&trigger.input.prompt, call.payload.as_deref());
        let id = trigger.id.clone();
        let opening = self.open(trigger, prompt, call);
        let triggers = self.clone();
        let task = spawn_local(async move {
            opening.await;
            triggers.release(&id);
            let kept = triggers.state.borrow().keeps(&run);
            if kept {
                // said in the log
                let _ = triggers.store(true);
                run.borrow().clone()
            } else {
                triggers.record(&run)
            }
        });
        async move { task.await.expect("a run's task ends with its run") }.boxed_local()
    }

    fn release(&self, id: &str) {
        if let Some(firing) = self.state.borrow_mut().firing.get_mut(id) {
            *firing = firing.saturating_sub(1);
        }
    }

    /// The session or pipeline of a run, asked for at once; why it did not start is kept on the run.
    fn open(self: &Rc<Self>, trigger: Trigger, prompt: String, call: Call) -> impl Future<Output = ()> + 'static {
        let Call { run, tune, choices, seat, .. } = call;
        let test = run.borrow().source == TriggerRunSource::Test;
        let name = trigger.input.name.clone();
        let starting = if test && !trigger.input.team.is_empty() {
            ready(Err(st().triggers.no_test.to_owned())).boxed_local()
        } else if test && trigger.input.script.as_ref().is_some_and(|script| script.only) {
            ready(Err(st().triggers.script_no_test.to_owned())).boxed_local()
        } else {
            let (triggers, waiting) = (Rc::downgrade(self), run.clone());
            let on_wait: OnWait = Box::new(move |places| {
                if let Some(triggers) = triggers.upgrade() {
                    triggers.waits_for_seat(&waiting, places);
                }
                seat.notify_one();
            });
            self.host.start(trigger, prompt, on_wait, tune, choices)
        };
        let triggers = self.clone();
        async move {
            let started = starting.await;
            if let Err(error) = &started {
                triggers.host.log(&format!("trigger {name}: {error}"));
            }
            let mut run = run.borrow_mut();
            match started {
                Ok(session_id) => (run.outcome, run.session_id) = (TriggerRunOutcome::Started, Some(session_id)),
                Err(error) => (run.outcome, run.error) = (TriggerRunOutcome::Failed, Some(js::head(&error, 300))),
            }
            run.places = None;
        }
    }

    /// Runs a run's script, then what it says: the result of a script run alone, or the start of a condition that says go.
    fn follow(self: &Rc<Self>, trigger: Trigger, script: TriggerScript, was_enabled: bool, call: Call) {
        let run = call.run.clone();
        let (stopper, stop) = watch::channel(false);
        {
            let mut state = self.state.borrow_mut();
            state.scripts.push((run.clone(), stopper.clone()));
            if script.only {
                state.turn_off_if_once(&trigger.id);
            }
        }
        let running = self.host.run_script(ScriptRequest {
            script: script.script.clone(),
            cwd: if script.cwd.is_empty() { trigger.input.cwd.clone() } else { script.cwd.clone() },
            input: Some(call.payload.clone().unwrap_or_default()),
            stop: Some(stop),
            owner: ScriptOwner::Trigger(trigger.id.clone()),
        });
        let triggers = self.clone();
        spawn_local(async move {
            let result = running.await;
            triggers.state.borrow_mut().stopper_of(&run);
            // cancelled, deleted or stopped with the server: whoever did it says so
            let stopped = *stopper.borrow();
            if !stopped {
                match result {
                    Ok(result) if result.outcome.stopped => run.borrow_mut().outcome = TriggerRunOutcome::Cancelled,
                    Ok(result) if script.only => triggers.conclude(&trigger, &script, &run, result.outcome),
                    Ok(result) => triggers.decide(&trigger, &script, was_enabled, result, call).await,
                    Err(refused) => {
                        triggers.host.log(&format!("trigger {}: {refused}", trigger.input.name));
                        let reason = match refused {
                            ScriptRefused::Key(name) => (st().scripts.missing_key)(&name),
                            ScriptRefused::Folder(_) => st().scripts.folder.to_owned(),
                            ScriptRefused::Linked(why) => js::head(&why, 300),
                        };
                        triggers.script_failed(&trigger, &run, reason);
                    }
                }
            }
            triggers.release(&trigger.id);
            let runs = triggers.state.borrow().runs.clone();
            let runs = triggers.kept_runs(runs);
            triggers.state.borrow_mut().runs = runs;
            // said in the log
            let _ = triggers.store(true);
        });
    }

    /// What a condition's script says. On go, the trigger is looked at again: it may have been deleted, paused, turned off
    /// or changed while the script ran.
    async fn decide(self: &Rc<Self>, trigger: &Trigger, script: &TriggerScript, was_enabled: bool, result: ScriptResult, call: Call) {
        let run = &call.run;
        match condition_of(&result.outcome) {
            ScriptCondition::Nothing => return self.found_nothing(run),
            ScriptCondition::Go => {}
            _ => return self.script_failed(trigger, run, script_error(script, &result.outcome)),
        }
        let current = self.get(&trigger.id);
        let turned_off = was_enabled && !current.as_ref().is_some_and(|current| current.input.enabled);
        let refusal = run_refusal(current.as_ref(), trigger, &call.tune, self.host.paused()).or_else(|| turned_off.then(|| st().triggers.disabled.to_owned()));
        if let Some(refusal) = refusal {
            let mut run = run.borrow_mut();
            (run.outcome, run.error) = (TriggerRunOutcome::Failed, Some(refusal));
            return;
        }
        self.state.borrow_mut().turn_off_if_once(&trigger.id);
        let prompt = run_prompt(&trigger.input.prompt, call.payload.as_deref());
        let prompt = if script.give { with_output(prompt, &result.stdout) } else { prompt };
        self.open(trigger.clone(), prompt, call).await;
    }

    /// The end of a script run alone: its result is the run's, and a failed one is told like a session's.
    fn conclude(&self, trigger: &Trigger, script: &TriggerScript, run: &Run, outcome: ScriptOutcome) {
        run.borrow_mut().script = Some(ScriptOutcome { stopped: false, ..outcome.clone() });
        let says = condition_of(&outcome);
        if says == ScriptCondition::Nothing {
            return self.found_nothing(run);
        }
        let now = {
            let mut run = run.borrow_mut();
            let go = says == ScriptCondition::Go;
            (run.outcome, run.end) = (TriggerRunOutcome::Started, Some(if go { RunEnd::Succeeded } else { RunEnd::Errored }));
            if go {
                return;
            }
            (run.error, run.told) = (Some(script_error(script, &outcome)), Some(true));
            run.clone()
        };
        self.host.on_run_end(&self.get(&trigger.id).unwrap_or_else(|| trigger.clone()), &now);
    }

    /// The user is told of the first failure only, not at each firing: `told` stays on those in a row. Runs that say
    /// nothing of the script (stopped, skipped before it ran, a test) do not break the row.
    fn script_failed(&self, trigger: &Trigger, run: &Run, error: String) {
        let told = {
            let state = self.state.borrow();
            let last = state.others(run).map(|each| each.borrow()).find(|each| {
                each.source != TriggerRunSource::Test
                    && !is_pending(&each.outcome)
                    && each.outcome != TriggerRunOutcome::Cancelled
                    && !(each.outcome == TriggerRunOutcome::Skipped && each.times.is_none())
            });
            last.is_some_and(|last| last.outcome == TriggerRunOutcome::Failed && last.told == Some(true))
        };
        let now = {
            let mut run = run.borrow_mut();
            (run.outcome, run.error, run.told) = (TriggerRunOutcome::Failed, Some(error), Some(true));
            run.clone()
        };
        if !told {
            self.host.on_script_failed(&self.get(&trigger.id).unwrap_or_else(|| trigger.clone()), &now);
        }
    }

    /// A run that found nothing to do. When the trigger's last one found nothing either, it takes its place: a clock that
    /// looks every minute never pushes the other triggers' runs out of those kept.
    fn found_nothing(&self, run: &Run) {
        let last = self.state.borrow().others(run).find(|each| !is_pending(&each.borrow().outcome)).cloned();
        let mut times = 0.0;
        if let Some(last) = last
            && let Some(before) = last.borrow().times
        {
            times = before.0;
            self.state.borrow_mut().drop_run(&last);
        }
        let mut run = run.borrow_mut();
        (run.outcome, run.error, run.times) = (TriggerRunOutcome::Skipped, Some(st().triggers.script_nothing.to_owned()), Some(Num(times + 1.0)));
    }

    /// A run whose session waits for a place among the live ones: shown as such until it starts or gives up.
    fn waits_for_seat(&self, run: &Run, places: usize) {
        {
            let mut run = run.borrow_mut();
            (run.outcome, run.places) = (TriggerRunOutcome::Seat, Some(Num(places as f64)));
        }
        let kept = self.state.borrow().keeps(run);
        if kept {
            // said in the log
            let _ = self.store(true);
        } else {
            self.record(run);
        }
    }

    /// Adds a run, the newest first; past KEPT_RUNS the oldest go, except a run still under way, which room() and
    /// watch_ends() look at until its session ends. A skip just like the trigger's previous run (same source, same reason)
    /// takes its place: a long run does not fill the list with them.
    fn record(&self, run: &Run) -> TriggerRun {
        let now = run.borrow().clone();
        let mut runs = self.state.borrow().runs.clone();
        if now.outcome == TriggerRunOutcome::Skipped
            && let Some(at) = runs.iter().position(|each| each.borrow().trigger_id == now.trigger_id)
        {
            let previous = runs[at].borrow();
            let repeated = previous.outcome == TriggerRunOutcome::Skipped && previous.source == now.source && previous.error == now.error;
            drop(previous);
            if repeated {
                runs.remove(at);
            }
        }
        runs.insert(0, run.clone());
        let runs = self.kept_runs(runs);
        self.state.borrow_mut().runs = runs;
        // said in the log
        let _ = self.store(true);
        now
    }

    fn kept_runs(&self, runs: Vec<Run>) -> Vec<Run> {
        let mut seen = HashSet::new();
        let latest = |run: &Run, seen: &mut HashSet<String>| run.borrow().session_id.as_ref().is_none_or(|id| seen.insert(id.clone()));
        let kept = runs.into_iter().enumerate().filter(|(index, run)| {
            let latest = latest(run, &mut seen);
            *index < KEPT_RUNS || (latest && self.under_way(&run.borrow()))
        });
        kept.map(|(_, run)| run).collect()
    }

    /// A run waiting for its turn or a place, whose script runs, or whose session is still open and its end not told yet.
    fn under_way(&self, run: &TriggerRun) -> bool {
        if is_pending(&run.outcome) {
            return true;
        }
        let Some(session_id) = run.session_id.as_deref().filter(|_| run.outcome == TriggerRunOutcome::Started && run.told != Some(true)) else { return false };
        self.host.session_state(session_id).is_some_and(|state| state != SessionState::Closed) || self.host.pipeline_run(session_id).is_some_and(|pipeline| pipeline.open)
    }

    /// Writes the file, `changed`: something the clients show is new. A failure is logged, and returned.
    fn store(&self, changed: bool) -> io::Result<()> {
        if changed {
            self.host.on_change();
        }
        let now = self.host.now();
        let text = {
            let mut state = self.state.borrow_mut();
            state.clock_saved_at = now;
            let runs: Vec<TriggerRun> = state.runs.iter().map(|run| run.borrow().clone()).collect();
            let goes_on = |id: &str| runs.iter().any(|run| run.id == id && run.end.is_none());
            state.waited = state.waited.iter().filter(|(id, _)| goes_on(id)).map(|(id, waited)| (id.to_owned(), *waited)).collect();
            json::stringify_pretty(&Saved {
                triggers: &state.triggers,
                runs,
                checked_at: Num(state.checked_at),
                history: &state.history,
                deleted: &state.deleted,
                waited: &state.waited,
            })
        };
        write_whole(&self.file, &text).inspect_err(|error| self.host.log(&format!("cannot save the triggers: {error}")))
    }
}

fn no_tune() -> RunTune {
    RunTune { model: None, effort: None, provider: None }
}

#[cfg(test)]
mod tests;
