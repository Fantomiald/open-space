//! The compaction Snowkite asks for on its own, and what the session spends.

use shared::accounts::usage::is_claude_model;
use shared::types::{Compacting, Num, SessionState};

use super::GRACE_STOP;
use crate::i18n::st;
use crate::sessions::session::{AutoCompaction, Session, StopReason};
use crate::sessions::store::state::MachineInput;

impl Session {
    /// Compacts the conversation of a session left alone, at its desk or in the break room, without telling the user anything
    /// new: no message of theirs in the thread, no "read what X did", no sound. A resting one goes back to rest after.
    /// false: it is not idle; an error when no process can start (too many alive).
    pub fn auto_compact(&self, command: &str) -> Result<bool, String> {
        {
            let inner = self.get();
            let info = &inner.info;
            let resting = info.resting == Some(true) && matches!(inner.context, SessionState::Closed | SessionState::Done);
            let idle = inner.context == SessionState::Wait || resting;
            let taken = inner.preparing || inner.stop_request.is_some() || inner.auto_compaction.is_some();
            let waited_on = info.queued.is_some() || !info.subagents.is_empty() || info.background.is_some();
            if !idle || info.provider.is_some() || !info.resumable || taken || waited_on {
                return Ok(false);
            }
        }
        if self.busy() {
            return Ok(false);
        }
        let had_process = self.alive();
        if !had_process {
            self.start_process()?;
        }
        {
            let last = self.deps.log().last_seq();
            let mut inner = self.set();
            let resting = inner.info.resting == Some(true);
            inner.auto_compaction = Some(AutoCompaction { resting, had_process, compacted: false });
            inner.info.quiet_from.get_or_insert(Num(last));
            inner.info.compacting = Some(Compacting::Auto);
        }
        self.clear_idle_timer();
        self.apply(if had_process { MachineInput::Send } else { MachineInput::Spawn }, None);
        self.prompted();
        let process = self.get().process.clone();
        if let Some(process) = process {
            process.send(command, &[]);
        }
        Ok(true)
    }

    pub fn auto_compacting(&self) -> bool {
        self.get().auto_compaction.is_some()
    }

    /// The compaction Snowkite asked for is over: the session goes back to how it was, or takes what was sent meanwhile.
    pub(crate) fn end_auto_compaction(&self) {
        let before = self.set().auto_compaction.take();
        {
            let mut inner = self.set();
            inner.info.compacting = None;
            inner.turn_output = false;
        }
        if before.is_some_and(|before| !before.compacted) {
            self.deps.on_auto_compact_failed();
        }
        self.apply(MachineInput::TurnResult, None);
        let Some(before) = before.filter(|_| self.get().context == SessionState::Wait) else { return };
        if self.get().info.queued.is_some() && !self.paused() {
            self.send_queued_or_say();
            return;
        }
        let note = st().sessions.stopped.compacted;
        if before.resting && self.alive() {
            self.set().info.resting = Some(true);
            drop(self.stop_process(StopReason::Closed, note, None, GRACE_STOP));
        } else if !before.had_process && self.alive() {
            drop(self.stop_process(StopReason::Idle, note, None, GRACE_STOP));
        } else {
            self.arm_idle_timer();
        }
        self.publish();
    }

    /// What an answer cost, at list prices: it counts toward the run's cap.
    pub(crate) fn on_spend(&self, dollars: f64, model: &str, uncounted: bool) {
        let free = self.deps.costless();
        let dollars = if free { 0.0 } else { dollars };
        let (spent, cap) = {
            let mut inner = self.set();
            inner.spent += dollars;
            if inner.info.provider.is_some() && dollars > 0.0 {
                let before = inner.info.agent_cost_usd.map_or(0.0, |cost| cost.0);
                inner.info.agent_cost_usd = Some(Num(before + dollars));
            }
            if free || (!model.is_empty() && model != "<synthetic>" && !is_claude_model(model)) {
                inner.other_provider = true;
            }
            (inner.spent, inner.caps.cost)
        };
        self.deps.on_spend(dollars, (uncounted && !free).then_some(model));
        if cap != 0.0
            && self.deps.past_cap().unwrap_or(spent >= cap)
            && let Some(session) = self.this.upgrade()
        {
            session.stop_capped((st().sessions.capped.cost)(cap));
        }
    }

    /// What the session spent so far at list prices, since its process started in this Snowkite (a pipeline run's cost cap).
    pub fn spent_so_far(&self) -> f64 {
        self.get().spent
    }
}
