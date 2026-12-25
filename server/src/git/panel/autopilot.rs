//! The autopilot before a pull request exists: commits what the session wrote, has it reviewed, pushes and opens it, then
//! hands it to its pilot.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use futures_util::future::LocalBoxFuture;
use serde::Serialize;
use shared::types::{
    FlightStep, GitAction, GitFileStatus, GitFlight, GitOutcome, GitRepo, GitState, Num, PilotOption, PilotOptions, PilotStop, PullRequestLink, PullRequestState,
    RefusedStep, SessionInfo, SuggestFor,
};
use tokio::task::spawn_local;
use unicode_normalization::UnicodeNormalization;

use crate::base::json::{self, Value, as_number, as_string};
use crate::base::stored_file::write_whole;
use crate::base::{self, text};
use crate::git::words::words;
use crate::sessions::session::TurnEnd;

#[cfg(test)]
#[path = "autopilot_tests.rs"]
mod tests;

pub const DEFAULT_PILOT_OPTIONS: PilotOptions = PilotOptions { review: true, checks: true, comments: true, conflicts: true, merge: false };
/// Where the automatic mode stops for one pull request and tells the user.
pub const PILOT_ATTEMPTS: f64 = 3.0;
pub const PILOT_BUDGET_USD: f64 = 2.0;
/// the end of a hook's output handed to the session
const OUTPUT: i64 = 4_000;

/// The pilots of the pull requests, once they run.
pub trait PullRequestPilots {
    /// it drives this pull request by itself
    fn is_auto(&self, session_id: &str, url: &str) -> bool;
    /// a fix of its own is under way, or it stopped
    fn held(&self, session_id: &str, url: &str) -> bool;
    fn engage<'a>(&'a self, session_id: &'a str, url: &'a str, options: PilotOptions) -> LocalBoxFuture<'a, Result<(), String>>;
    fn halt(&self, session_id: &str, url: &str, problem: &str);
}

pub trait AutopilotDeps {
    fn file(&self) -> PathBuf;
    fn state<'a>(&'a self, session_id: &'a str) -> LocalBoxFuture<'a, GitState>;
    fn act<'a>(&'a self, session_id: &'a str, action: GitAction) -> LocalBoxFuture<'a, GitOutcome>;
    fn session(&self, session_id: &str) -> Option<SessionInfo>;
    fn busy(&self, session_id: &str) -> bool;
    fn spent(&self, session_id: &str) -> f64;
    /// the agent that reviews for a session, another one than its own when there is one
    fn reviewer(&self, session: &SessionInfo) -> Option<String>;
    fn reviews(&self) -> bool;
    fn pilots(&self) -> Option<Rc<dyn PullRequestPilots>>;
    fn notify(&self, session_id: &str, text: &str);
    fn stale(&self, session_id: &str);
    fn log(&self, message: &str);
}

/// `held`: a turn the user cut short; nothing leaves until another one ends well.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Flight {
    #[serde(flatten)]
    shown: GitFlight,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    held: bool,
    /// what the session had spent when it was handed something, until that turn ends
    #[serde(skip_serializing_if = "Option::is_none")]
    spent_at: Option<f64>,
}

fn new_flight(options: PilotOptions) -> Flight {
    Flight { shown: GitFlight { options, step: None, attempts: Num(0.0), cost_usd: Num(0.0), stopped: None, problem: None }, held: false, spent_at: None }
}

fn read_flight(raw: &Value) -> Option<Flight> {
    if !raw.is_object() {
        return None;
    }
    let flag = |name: &str, or: bool| raw["options"][name].as_bool().unwrap_or(or);
    let default = DEFAULT_PILOT_OPTIONS;
    let options = PilotOptions {
        review: flag("review", default.review),
        checks: flag("checks", default.checks),
        comments: flag("comments", default.comments),
        conflicts: flag("conflicts", default.conflicts),
        merge: flag("merge", default.merge),
    };
    let mut flight = new_flight(options);
    flight.shown.attempts = Num(as_number(&raw["attempts"], 0.0));
    flight.shown.cost_usd = Num(as_number(&raw["costUsd"], 0.0));
    flight.shown.stopped = match raw["stopped"].as_str() {
        Some("attempts") => Some(PilotStop::Attempts),
        Some("budget") => Some(PilotStop::Budget),
        Some("moved") => Some(PilotStop::Moved),
        Some("empty") => Some(PilotStop::Empty),
        Some("failed") => Some(PilotStop::Failed),
        _ => None,
    };
    flight.shown.problem = Some(as_string(&raw["problem"], "").to_owned()).filter(|problem| !problem.is_empty());
    // a turn it had asked for was still under way when the server stopped: cut short, as by the user
    flight.spent_at = raw["spentAt"].as_f64();
    flight.held = raw["held"] == true || flight.spent_at.is_some();
    Some(flight)
}

/// A branch's name from what a commit says: "Export des factures" gives "export-des-factures".
pub fn branch_from(message: &str) -> String {
    let plain: String = message.split('\n').next().unwrap_or_default().nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect();
    // a ticket key at the start keeps its capitals
    let letters = plain.bytes().take_while(u8::is_ascii_alphanumeric).count();
    let digits = plain[letters..].strip_prefix('-').map_or(0, |rest| rest.bytes().take_while(u8::is_ascii_digit).count());
    let keyed = plain.starts_with(|c: char| c.is_ascii_alphabetic()) && letters > 1 && digits > 0;
    let (ticket, rest) = plain.split_at(if keyed { letters + 1 + digits } else { 0 });
    let spaced: String = rest.to_lowercase().chars().map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() { c } else { ' ' }).collect();
    let rest = spaced.split_whitespace().take(6).collect::<Vec<_>>().join("-");
    let whole = [ticket, &rest].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-");
    let cut = whole[..whole.len().min(60)].trim_end_matches('-');
    if cut.is_empty() { "work".to_owned() } else { cut.to_owned() }
}

fn base36(mut number: u64) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit((number % 36) as u32, 36).unwrap_or('0'));
        number /= 36;
        if number == 0 {
            return digits.into_iter().rev().collect();
        }
    }
}

fn key_of(session_id: &str, root: &str) -> String {
    format!("{session_id} {root}")
}

fn link_of<'a>(session: &'a SessionInfo, repo: &GitRepo) -> Option<&'a PullRequestLink> {
    let (branch, remote) = (repo.branch.as_ref()?, repo.remote.as_ref()?);
    session.pull_requests.as_deref()?.iter().rev().find(|link| {
        matches!(link.state, PullRequestState::Open | PullRequestState::Draft) && link.head.as_ref() == Some(branch) && link.host == remote.host && link.repo.eq_ignore_ascii_case(&remote.repo)
    })
}

fn own_files(repo: &GitRepo) -> Vec<String> {
    repo.files.iter().filter(|file| file.mine && file.status != GitFileStatus::Conflict).map(|file| file.path.clone()).collect()
}

fn conflicts(repo: &GitRepo) -> usize {
    repo.files.iter().filter(|file| file.status == GitFileStatus::Conflict).count()
}

pub struct Autopilot {
    deps: Rc<dyn AutopilotDeps>,
    /// by "session root"
    flights: RefCell<BTreeMap<String, Flight>>,
    options: RefCell<BTreeMap<String, PilotOptions>>,
    running: RefCell<HashSet<String>>,
}

/// A repository being acted on, until dropped.
struct Running<'a>(&'a Autopilot, String);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.running.borrow_mut().remove(&self.1);
    }
}

impl Autopilot {
    pub fn new(deps: Rc<dyn AutopilotDeps>) -> Self {
        Self { deps, flights: RefCell::default(), options: RefCell::default(), running: RefCell::default() }
    }

    /// The flights kept, those of the sessions still there.
    pub fn load(&self, sessions: &HashSet<String>) {
        let Some(raw) = std::fs::read_to_string(self.deps.file()).ok().and_then(|text| json::parse(&text)) else { return };
        let Some(entries) = raw.as_object() else { return };
        for (key, value) in entries {
            let session = key.split(' ').next().unwrap_or_default();
            if let Some(flight) = read_flight(value).filter(|_| sessions.contains(session)) {
                self.flights.borrow_mut().insert(key.clone(), flight);
            }
        }
    }

    fn save(&self) {
        let text = serde_json::to_string_pretty(&*self.flights.borrow());
        let written = text.map_err(std::io::Error::from).and_then(|text| write_whole(&self.deps.file(), &format!("{text}\n")));
        if let Err(error) = written {
            self.deps.log(&format!("cannot keep the autopilots: {error}"));
        }
    }

    fn flight(&self, session_id: &str, root: &str) -> Option<Flight> {
        self.flights.borrow().get(&key_of(session_id, root)).cloned()
    }

    pub fn of(&self, session_id: &str, root: &str) -> Option<GitFlight> {
        self.flight(session_id, root).map(|flight| flight.shown)
    }

    pub fn options_of(&self, session_id: &str, root: &str) -> PilotOptions {
        let chosen = || self.options.borrow().get(&key_of(session_id, root)).cloned();
        self.flight(session_id, root)
            .map(|flight| flight.shown.options)
            .or_else(chosen)
            .unwrap_or_else(|| PilotOptions { review: self.deps.reviews(), ..DEFAULT_PILOT_OPTIONS })
    }

    fn set(&self, session_id: &str, root: &str, change: impl FnOnce(&mut Flight)) {
        match self.flights.borrow_mut().get_mut(&key_of(session_id, root)) {
            Some(flight) => change(flight),
            None => return,
        }
        self.save();
        self.deps.stale(session_id);
    }

    fn end(&self, session_id: &str, root: &str) {
        if self.flights.borrow_mut().remove(&key_of(session_id, root)).is_some() {
            self.save();
            self.deps.stale(session_id);
        }
    }

    pub fn fly(self: &Rc<Self>, session_id: &str, root: &str, on: bool) {
        if !on {
            return self.end(session_id, root);
        }
        let flight = new_flight(self.options_of(session_id, root));
        self.flights.borrow_mut().insert(key_of(session_id, root), flight);
        self.save();
        self.deps.stale(session_id);
        let (this, session_id, root) = (self.clone(), session_id.to_owned(), root.to_owned());
        spawn_local(async move { this.drive(&session_id, &root).await });
    }

    pub fn choose(&self, session_id: &str, root: &str, option: PilotOption, on: bool) {
        let mut options = self.options_of(session_id, root);
        match option {
            PilotOption::Review => options.review = on,
            PilotOption::Checks => options.checks = on,
            PilotOption::Comments => options.comments = on,
            PilotOption::Conflicts => options.conflicts = on,
            PilotOption::Merge => options.merge = on,
            PilotOption::Other(_) => return,
        }
        self.options.borrow_mut().insert(key_of(session_id, root), options.clone());
        self.set(session_id, root, |flight| flight.shown.options = options);
    }

    pub fn forget(&self, session_id: &str) {
        let prefix = key_of(session_id, "");
        self.flights.borrow_mut().retain(|key, _| !key.starts_with(&prefix));
        self.options.borrow_mut().retain(|key, _| !key.starts_with(&prefix));
        self.save();
    }

    pub async fn turn_ended(&self, session_id: &str, how: TurnEnd) {
        let prefix = key_of(session_id, "");
        let roots: Vec<String> = self.flights.borrow().keys().filter_map(|key| key.strip_prefix(&prefix)).map(str::to_owned).collect();
        let well = how == TurnEnd::Done;
        for root in roots {
            let spent = self.deps.spent(session_id);
            self.set(session_id, &root, |flight| {
                let cost = flight.spent_at.take().map_or(0.0, |at| (spent - at).max(0.0));
                flight.shown.cost_usd = Num(flight.shown.cost_usd.0 + cost);
                flight.held = !well;
            });
            self.drive(session_id, &root).await;
        }
        if well {
            self.sweep(session_id).await;
        }
    }

    /// Every minute: what a restart or a session at work left waiting goes on.
    pub async fn poll(&self) {
        let keys: Vec<String> = self.flights.borrow().keys().cloned().collect();
        for key in keys {
            if let Some((session_id, root)) = key.split_once(' ') {
                self.drive(session_id, root).await;
            }
        }
    }

    fn start_on(&self, key: String) -> Option<Running<'_>> {
        self.running.borrow_mut().insert(key.clone()).then(|| Running(self, key))
    }

    pub async fn drive(&self, session_id: &str, root: &str) {
        let Some(_running) = self.start_on(key_of(session_id, root)) else { return };
        while self.step(session_id, root).await {}
    }

    /// Stops the flight and tells the user; false: nothing else to do.
    fn stop(&self, session_id: &str, root: &str, why: PilotStop, problem: Option<String>) -> bool {
        if self.flight(session_id, root).is_none() {
            return false;
        }
        let stops = &words().stops;
        let said = problem.clone().unwrap_or_else(|| {
            match why {
                PilotStop::Attempts => stops.attempts,
                PilotStop::Budget => stops.budget,
                PilotStop::Moved => stops.moved,
                PilotStop::Empty => stops.empty,
                _ => stops.failed,
            }
            .to_owned()
        });
        self.set(session_id, root, |flight| {
            (flight.shown.stopped, flight.shown.step) = (Some(why), None);
            if problem.is_some() {
                flight.shown.problem = problem;
            }
        });
        let branch = std::path::Path::new(root).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        self.deps.notify(session_id, &(words().told_flight)(&branch, &said));
        false
    }

    /// Hands something to the session, unless the tries or the money are spent; the end of its turn goes on.
    async fn hand(&self, session_id: &str, root: &str, step: FlightStep, action: GitAction) -> bool {
        let Some(flight) = self.flight(session_id, root) else { return false };
        let review = step == FlightStep::Review;
        if !review && flight.shown.attempts.0 >= PILOT_ATTEMPTS {
            return self.stop(session_id, root, PilotStop::Attempts, None);
        }
        if flight.shown.cost_usd.0 >= PILOT_BUDGET_USD {
            return self.stop(session_id, root, PilotStop::Budget, None);
        }
        let spent = self.deps.spent(session_id);
        self.set(session_id, root, |flight| {
            flight.shown.step = Some(step);
            if !review {
                flight.shown.attempts = Num(flight.shown.attempts.0 + 1.0);
            }
            flight.spent_at = Some(spent);
        });
        let outcome = self.deps.act(session_id, action).await;
        if outcome.ok { false } else { self.stop(session_id, root, PilotStop::Failed, outcome.why) }
    }

    /// Nothing may leave: called off, stopped, cut short, or the session or an agent of its own is at work.
    fn waits(&self, session_id: &str, root: &str) -> bool {
        let at_work = || self.deps.busy(session_id) || self.deps.session(session_id).is_some_and(|session| session.workers.is_some_and(|workers| !workers.is_empty()));
        self.flight(session_id, root).is_none_or(|flight| flight.shown.stopped.is_some() || flight.held) || at_work()
    }

    /// Does the next thing; true when there may be another one to do at once.
    async fn step(&self, session_id: &str, root: &str) -> bool {
        let Some(session) = self.deps.session(session_id) else { return false };
        if self.waits(session_id, root) {
            return false;
        }
        let state = self.deps.state(session_id).await;
        let Some(repo) = state.repos.iter().find(|repo| repo.root == root) else { return false };
        if self.waits(session_id, root) || state.reviewing || state.fixing {
            return false;
        }
        if conflicts(repo) > 0 {
            return self.stop(session_id, root, PilotStop::Failed, Some((words().still_conflicts)(conflicts(repo))));
        }
        let files = own_files(repo);
        if !files.is_empty() || repo.operation.is_some() {
            if repo.branch.is_none() {
                return self.stop(session_id, root, PilotStop::Failed, Some(words().detached.to_owned()));
            }
            self.set(session_id, root, |flight| flight.shown.step = Some(FlightStep::Commit));
            let Some(outcome) = self.commit(session_id, &session, repo, files, || self.waits(session_id, root)).await else { return false };
            if outcome.ok {
                return true;
            }
            let why = outcome.why.unwrap_or_default();
            if outcome.refused == Some(RefusedStep::Commit) {
                let output = text::slice(&why, -OUTPUT, None);
                return self.hand(session_id, root, FlightStep::Repair, GitAction::Repair { root: root.to_owned(), output }).await;
            }
            return self.stop(session_id, root, PilotStop::Failed, Some(why));
        }
        if repo.on_base || repo.branch.is_none() || repo.commits.is_empty() {
            if self.flight(session_id, root).is_some_and(|flight| flight.shown.step.is_some()) {
                self.set(session_id, root, |flight| flight.shown.step = None);
            }
            return false;
        }
        if repo.unpushed.0 > 0.0 {
            let pushed = self.deps.act(session_id, GitAction::Push { root: root.to_owned() }).await;
            return pushed.ok || self.stop(session_id, root, PilotStop::Failed, pushed.why);
        }
        if let Some(link) = link_of(&session, repo) {
            self.land(session_id, root, &link.url).await;
            return false;
        }
        let Some(flight) = self.flight(session_id, root) else { return false };
        if flight.shown.options.review && repo.reviewed.is_none() {
            if !state.points.is_empty() {
                return self.hand(session_id, root, FlightStep::Fix, GitAction::FixPoints { root: root.to_owned() }).await;
            }
            if flight.shown.step == Some(FlightStep::Review) {
                return self.stop(session_id, root, PilotStop::Empty, None);
            }
            let by = self.deps.reviewer(&session);
            return self.hand(session_id, root, FlightStep::Review, GitAction::Review { by }).await;
        }
        self.set(session_id, root, |flight| flight.shown.step = Some(FlightStep::Open));
        let suggest = GitAction::Suggest { root: root.to_owned(), files: Vec::new(), r#for: SuggestFor::PullRequest };
        let said = self.deps.act(session_id, suggest).await;
        if self.waits(session_id, root) {
            return false;
        }
        let title = said.title.filter(|title| said.ok && !title.is_empty()).unwrap_or_else(|| repo.commits.last().map(|commit| commit.subject.clone()).unwrap_or_default());
        let body = said.text.filter(|_| said.ok).unwrap_or_default();
        let open = GitAction::Open { root: root.to_owned(), title: text::slice(&title, 0, Some(256)), body, draft: false };
        let opened = self.deps.act(session_id, open).await;
        match opened.url.filter(|_| opened.ok) {
            Some(url) => self.land(session_id, root, &url).await,
            None => return self.stop(session_id, root, PilotStop::Failed, opened.why),
        }
        false
    }

    async fn land(&self, session_id: &str, root: &str, url: &str) {
        let options = self.options_of(session_id, root);
        let wanted = self.flight(session_id, root).is_some();
        self.end(session_id, root);
        if wanted
            && let Some(pilots) = self.deps.pilots()
            && let Err(error) = pilots.engage(session_id, url, options).await
        {
            self.deps.log(&format!("pull request {url}: {error}"));
        }
    }

    /// Commits and pushes with a message of its own; None when it was called off meanwhile.
    async fn commit(&self, session_id: &str, session: &SessionInfo, repo: &GitRepo, files: Vec<String>, called_off: impl Fn() -> bool) -> Option<GitOutcome> {
        let root = repo.root.clone();
        let said = if files.is_empty() {
            None
        } else {
            let suggest = GitAction::Suggest { root: root.clone(), files: files.clone(), r#for: SuggestFor::Commit };
            Some(self.deps.act(session_id, suggest).await)
        };
        if called_off() {
            return None;
        }
        let names = files.iter().take(3).map(|file| file.rsplit('/').next().unwrap_or_default()).collect::<Vec<_>>().join(", ");
        let message = said
            .filter(|said| said.ok)
            .and_then(|said| said.text)
            .into_iter()
            .chain(session.title.clone())
            .chain([names])
            .find(|message| !message.is_empty())
            .unwrap_or_else(|| (words().merged)(repo.base.as_deref().unwrap_or_default()));
        let send = |branch: Option<String>| GitAction::Commit { root: root.clone(), message: message.clone(), files: files.clone(), push: true, branch };
        if !repo.on_base {
            return Some(self.deps.act(session_id, send(None)).await);
        }
        let branch = branch_from(&message);
        let first = self.deps.act(session_id, send(Some(branch.clone()))).await;
        if first.ok || first.refused.is_some() {
            return Some(first);
        }
        let stamp = base36(u64::try_from(base::now_ms()).unwrap_or_default());
        let other = format!("{branch}-{}", &stamp[stamp.len().saturating_sub(4)..]);
        Some(self.deps.act(session_id, send(Some(other))).await)
    }

    /// On a pull request its pilot drives, what the session wrote since goes to it too.
    pub async fn sweep(&self, session_id: &str) {
        let (Some(session), Some(pilots)) = (self.deps.session(session_id), self.deps.pilots()) else { return };
        let links = session.pull_requests.clone().unwrap_or_default();
        let auto: Vec<String> = links.into_iter().map(|link| link.url).filter(|url| pilots.is_auto(session_id, url)).collect();
        if auto.is_empty() {
            return;
        }
        let free = |url: &str| pilots.is_auto(session_id, url) && !pilots.held(session_id, url) && !self.deps.busy(session_id);
        for repo in self.deps.state(session_id).await.repos {
            let files = own_files(&repo);
            let Some(link) = link_of(&session, &repo) else { continue };
            if !auto.contains(&link.url) || repo.on_base || !free(&link.url) || (files.is_empty() && repo.unpushed.0 == 0.0) || conflicts(&repo) > 0 {
                continue;
            }
            let Some(_running) = self.start_on(key_of(session_id, &repo.root)) else { continue };
            let outcome = if files.is_empty() {
                Some(self.deps.act(session_id, GitAction::Push { root: repo.root.clone() }).await)
            } else {
                self.commit(session_id, &session, &repo, files, || !free(&link.url)).await
            };
            match outcome {
                Some(outcome) if outcome.ok => self.deps.stale(session_id),
                Some(outcome) => pilots.halt(session_id, &link.url, &text::slice(&outcome.why.unwrap_or_default(), 0, Some(600))),
                None => {}
            }
        }
    }
}
