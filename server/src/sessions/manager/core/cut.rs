//! The sessions a stop or a crash of Snowkite cut while they worked: resumed at the next start, or told to the user.

use std::collections::HashMap;
use std::rc::Rc;

use shared::types::SessionState;

use crate::sessions::manager::SessionManager;
use crate::sessions::session::Session;
use crate::sessions::store::log::SessionLog;
use crate::sessions::store::state::last_turn;

/// How many times in a row a session is resumed without a turn of its own ending well.
const MAX_RESUMES: u32 = 3;
/// A session cut longer ago than that waits for the user: what it was at may have changed since.
const RESUMED_WITHIN_MS: f64 = 24.0 * 60.0 * 60_000.0;

#[derive(Default)]
pub(crate) struct Cut {
    /// those the last clean stop cut
    pub stopped: Vec<String>,
    pub resumes: HashMap<String, u32>,
    resuming: Vec<String>,
    left: Vec<String>,
}

impl SessionManager {
    /// A session just read back: if it was at work, it waits to be resumed, or for the user.
    pub(super) fn after_a_stop(&self, session: &Rc<Session>, log: &SessionLog) {
        let events = log.in_memory();
        let turn = last_turn(&events);
        session.trust_log(turn.state.as_ref());
        let id = session.id();
        let crashed = session.mark_interrupted(turn.began);
        if !crashed && !self.state.borrow().cut.stopped.contains(&id) {
            return;
        }
        if session.state() != SessionState::Error {
            return;
        }
        let last = events.last().map_or(0.0, |logged| logged.at.0);
        let tries = self.state.borrow().cut.resumes.get(&id).copied().unwrap_or(0);
        let recent = self.deps.now() - last < RESUMED_WITHIN_MS;
        let capped = self.run_of(&id).and_then(|run| self.run_refusal(&run)).is_some();
        let resumed = turn.goes_on && tries < MAX_RESUMES && recent && !capped && self.deps.resumes_work(crashed) && session.wait_to_resume();
        let cut = &mut self.state.borrow_mut().cut;
        if resumed { cut.resuming.push(id) } else { cut.left.push(id) }
    }

    /// Once the server listens, for the tools the sessions are given: those that wait to be resumed go on.
    pub fn resume_cut(&self) {
        let resuming = {
            let mut state = self.state.borrow_mut();
            let resuming = std::mem::take(&mut state.cut.resuming);
            for id in &resuming {
                *state.cut.resumes.entry(id.clone()).or_default() += 1;
            }
            resuming
        };
        // counted on disk first: a session that brings the server down is not resumed for ever
        if !resuming.is_empty() {
            self.save_now();
        }
        for id in resuming {
            if let Some(session) = self.get(&id)
                && !session.resume_cut()
            {
                self.state.borrow_mut().cut.left.push(id);
            }
        }
        let left = std::mem::take(&mut self.state.borrow_mut().cut.left);
        let left: Vec<_> = left.iter().filter_map(|id| self.get(id)).map(|session| session.snapshot()).collect();
        if !left.is_empty() {
            self.deps.on_cut(&left);
        }
    }

    pub(super) fn note_cut(&self) {
        let stopped = self.all().iter().filter(|session| session.cut_by_a_stop()).map(|session| session.id()).collect();
        self.state.borrow_mut().cut.stopped = stopped;
    }
}
