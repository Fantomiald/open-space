use std::collections::HashMap;
use std::rc::{Rc, Weak};

use crate::i18n::st;
use crate::sessions::manager::SessionManager;
use crate::sessions::session::{Caps, Session};

#[derive(Default)]
pub(crate) struct SharedCaps {
    runs: HashMap<String, RunCaps>,
    run_of: HashMap<String, String>,
}

struct RunCaps {
    caps: Caps,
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
