use std::collections::HashMap;
use std::rc::{Rc, Weak};

use shared::types::SessionInfo;

use crate::i18n::st;
use crate::sessions::manager::SessionManager;
use crate::sessions::session::{Caps, Session};
use crate::sessions::store::saved::SavedRun;

const KEPT_RUNS: usize = 200;

#[derive(Default)]
pub(crate) struct SharedCaps {
    runs: HashMap<String, RunCaps>,
    run_of: HashMap<String, String>,
}

struct RunCaps {
    caps: Caps,
    at: f64,
    spent: f64,
    sessions: Vec<String>,
    first: Weak<Session>,
    deadline: f64,
    over: bool,
}

impl RunCaps {
    fn past_cost(&self) -> bool {
        self.caps.cost > 0.0 && self.spent >= self.caps.cost
    }

    fn time_left(&self, now: f64) -> f64 {
        self.first.upgrade().map_or(self.deadline - now, |first| first.cap_time_left())
    }

    fn refusal(&self, now: f64) -> Option<String> {
        let capped = &st().sessions.capped;
        if self.past_cost() {
            return Some((capped.cost)(self.caps.cost));
        }
        (self.over || (self.caps.minutes > 0.0 && self.time_left(now) <= 0.0)).then(|| (capped.time)(self.caps.minutes))
    }
}

impl SessionManager {
    pub fn run_of(&self, id: &str) -> Option<String> {
        self.state.borrow().shared_caps.run_of.get(id).cloned()
    }

    pub fn spent_by_run(&self, run: &str) -> f64 {
        self.state.borrow().shared_caps.runs.get(run).map_or(0.0, |run| run.spent)
    }

    pub fn sessions_of_run(&self, run: &str) -> Vec<String> {
        self.state.borrow().shared_caps.runs.get(run).map_or_else(Vec::new, |run| run.sessions.clone())
    }

    pub fn run_refusal(&self, run: &str) -> Option<String> {
        let now = self.deps.now();
        self.state.borrow().shared_caps.runs.get(run).and_then(|run| run.refusal(now))
    }

    pub(crate) fn count_in_run(&self, session: &Rc<Session>, run: &str, caps: Option<Caps>) {
        let id = session.get().info.id.clone();
        let shared = {
            let mut state = self.state.borrow_mut();
            state.shared_caps.run_of.insert(id.clone(), run.to_owned());
            let runs = &mut state.shared_caps.runs;
            let known = runs.contains_key(run);
            let kept = runs.entry(run.to_owned()).or_insert_with(|| RunCaps {
                caps: caps.unwrap_or_default(),
                at: self.deps.now(),
                spent: 0.0,
                sessions: Vec::new(),
                first: Rc::downgrade(session),
                deadline: 0.0,
                over: false,
            });
            kept.sessions.push(id);
            known.then(|| (kept.caps, kept.time_left(self.deps.now())))
        };
        match (shared, caps) {
            (Some((caps, left)), _) => session.limit_for(caps, left),
            (None, Some(caps)) => session.limit(caps.cost, caps.minutes),
            (None, None) => {}
        }
    }

    /// A new run in the session of the last one: its caps start afresh.
    pub fn renew_run(&self, id: &str, caps: Caps) -> Result<(), String> {
        let session = self.session(id)?;
        let before = self.state.borrow_mut().shared_caps.runs.remove(id);
        session.lift_caps();
        self.count_in_run(&session, id, Some(caps));
        if let Some(run) = self.state.borrow_mut().shared_caps.runs.get_mut(id) {
            run.sessions.extend(before.into_iter().flat_map(|before| before.sessions).filter(|other| other != id));
        }
        Ok(())
    }

    /// What sessions.json keeps of the runs, the latest ones: their caps go on after a restart.
    pub(crate) fn saved_runs(&self) -> Vec<SavedRun> {
        let now = self.deps.now();
        let state = self.state.borrow();
        let mut runs: Vec<&String> = state.shared_caps.runs.keys().collect();
        runs.sort_by(|a, b| state.shared_caps.runs[*b].at.total_cmp(&state.shared_caps.runs[*a].at));
        runs.truncate(KEPT_RUNS);
        let saved = |id: &String| {
            let run = &state.shared_caps.runs[id];
            let Caps { cost: max_cost, minutes: max_minutes } = run.caps;
            SavedRun { id: id.clone(), at: run.at, max_cost, max_minutes, spent: run.spent, left_ms: run.time_left(now), over: run.over, sessions: run.sessions.clone() }
        };
        runs.into_iter().map(saved).collect()
    }

    /// Before the sessions are read back: each finds its run (`restore_run_of`).
    pub(crate) fn restore_runs(&self, runs: Vec<SavedRun>, sessions: &[SessionInfo]) {
        let now = self.deps.now();
        let mut state = self.state.borrow_mut();
        let shared = &mut state.shared_caps;
        for mut run in runs {
            run.sessions.retain(|id| sessions.iter().any(|session| session.id == *id));
            shared.run_of.extend(run.sessions.iter().map(|id| (id.clone(), run.id.clone())));
            let caps = Caps { cost: run.max_cost, minutes: run.max_minutes };
            let kept = RunCaps { caps, at: run.at, spent: run.spent, sessions: run.sessions, first: Weak::new(), deadline: now + run.left_ms, over: run.over };
            shared.runs.insert(run.id, kept);
        }
    }

    pub(crate) fn restore_run_of(&self, session: &Rc<Session>) {
        let now = self.deps.now();
        let id = session.id();
        let kept = {
            let mut state = self.state.borrow_mut();
            let shared = &mut state.shared_caps;
            let Some(run) = shared.run_of.get(&id).cloned() else { return };
            let Some(kept) = shared.runs.get_mut(&run).filter(|kept| !kept.over) else { return };
            let left = kept.time_left(now);
            if run == id {
                kept.first = Rc::downgrade(session);
            }
            (kept.caps, left)
        };
        session.restore_caps(kept.0, kept.1);
    }

    pub(crate) fn count_copy(&self, source: &str, copy: &Rc<Session>) {
        let Some(run) = self.run_of(source).filter(|run| self.run_refusal(run).is_none()) else { return };
        self.count_in_run(copy, &run, None);
    }

    pub(crate) fn spent_in_run(&self, id: &str, dollars: f64) {
        let mut state = self.state.borrow_mut();
        let shared = &mut state.shared_caps;
        if let Some(run) = shared.run_of.get(id).and_then(|run| shared.runs.get_mut(run)) {
            run.spent += dollars;
        }
    }

    pub(crate) fn past_run_cost(&self, id: &str) -> Option<bool> {
        let state = self.state.borrow();
        let run = state.shared_caps.runs.get(state.shared_caps.run_of.get(id)?)?;
        Some(!run.over && run.past_cost())
    }

    pub(crate) fn on_capped(&self, id: &str, note: &str) {
        let Some(run) = self.run_of(id) else { return };
        let others = {
            let mut state = self.state.borrow_mut();
            let Some(kept) = state.shared_caps.runs.get_mut(&run) else { return };
            if kept.over || !(kept.past_cost() || run == id) {
                return;
            }
            kept.over = true;
            kept.sessions.clone()
        };
        self.deps.on_run_capped(&run);
        for session in others.iter().filter(|other| *other != id).filter_map(|other| self.get(other)) {
            session.stop_capped(note.to_owned());
        }
    }

    pub(crate) fn leave_run(&self, session: &Rc<Session>) {
        let id = session.get().info.id.clone();
        let deadline = self.deps.now() + session.cap_time_left();
        let mut state = self.state.borrow_mut();
        let shared = &mut state.shared_caps;
        let Some(kept) = shared.run_of.remove(&id).and_then(|run| shared.runs.get_mut(&run)) else { return };
        kept.sessions.retain(|each| *each != id);
        if kept.first.upgrade().is_some_and(|first| Rc::ptr_eq(&first, session)) {
            (kept.first, kept.deadline) = (Weak::new(), deadline);
        }
    }
}
