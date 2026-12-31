//! A turn's end: the queue leaves, or the session waits.

use shared::types::{AttentionKind, Num, OfficeEvent, RunEnd, SessionState};

use crate::base::text;
use crate::claude::stream::normalizer::TurnResult;
use crate::sessions::session::{Session, TurnEnd};
use crate::sessions::store::state::MachineInput;

/// How long a finished run stays after its last turn before closing.
const FINISH_DELAY_MS: u64 = 5000;
/// How long a run that never said it is done stays.
const RUN_LEFT_MS: u64 = 60 * 60_000;

impl Session {
    pub(crate) fn on_result(&self, result: &TurnResult) {
        let blank = text::trim(&result.text).is_empty();
        let compaction = self.get().auto_compaction;
        if let Some(compaction) = compaction {
            self.set().empty_result = None;
            // a process woken up for it closes an empty turn first: the compaction's own turn comes after
            if !compaction.compacted && result.ok && blank {
                let timer = self.timer(self.deps.grace_ms(), |session| {
                    session.set().empty_result = None;
                    session.end_auto_compaction();
                });
                self.set().empty_result = Some(timer);
            } else {
                self.end_auto_compaction();
            }
            return;
        }
        // Claude Code sometimes closes an empty turn of a few ms before the real one (waking a session up, after a
        // background sub-agent's hand-back): nothing happened, so nothing is told. If nothing follows, the session waits.
        let cleared = std::mem::take(&mut self.set().cleared);
        if cleared && blank {
            self.end_turn(false, TurnEnd::Done);
            return;
        }
        let nothing = {
            let inner = self.get();
            result.ok && !inner.turn_output && blank && !inner.interrupted && inner.requests.is_empty()
        };
        if nothing {
            let timer = self.timer(self.deps.grace_ms(), |session| {
                session.set().empty_result = None;
                session.end_turn(false, TurnEnd::Done);
            });
            self.set().empty_result = Some(timer);
            return;
        }
        {
            let mut inner = self.set();
            inner.info.turns = Num(inner.info.turns.0 + 1.0);
        }
        self.cancel_requests();
        let stopped = self.get().interrupted;
        self.record(OfficeEvent::End { ok: result.ok, text: text::slice(&result.text, 0, Some(20_000)), ms: Num(result.ms), stopped: stopped.then_some(true) });
        let turns = self.get().info.turns.0;
        self.deps.on_checkpoint(turns);
        if result.ok && !stopped && !blank && std::mem::take(&mut self.set().titled_by_answer) {
            self.ask_title(&result.text);
        }
        {
            let mut inner = self.set();
            inner.info.turn_failed = !result.ok && !stopped;
            inner.interrupted = false;
        }
        // whether the account's sign-in still works, which only a turn tells; None: it says nothing of it
        let refusable = self.get().info.provider.is_none() && !self.deps.on_key();
        let sign_in = match (result.signed_out, result.ok && result.answered) {
            (true, _) => Some(false),
            (false, true) => Some(true),
            (false, false) => None,
        }
        .filter(|_| refusable);
        if let Some(works) = sign_in {
            self.set().info.signed_out = !works;
        }
        let how = if stopped {
            TurnEnd::Interrupted
        } else if result.ok {
            TurnEnd::Done
        } else {
            TurnEnd::Failed
        };
        self.end_turn(!stopped, how);
        if let Some(works) = sign_in {
            self.deps.on_sign_in(works);
        }
    }

    /// The turn is over: the queue leaves, or the session waits (`tell`: and the user hears it finished; `how`: how it
    /// ended).
    pub(crate) fn end_turn(&self, tell: bool, how: TurnEnd) {
        let paused = self.paused();
        let (carried, retry) = {
            let mut inner = self.set();
            inner.turn_output = false;
            if inner.info.trigger.is_some() {
                inner.info.run_end = Some(match how {
                    _ if paused => RunEnd::Limited,
                    TurnEnd::Failed => RunEnd::Errored,
                    TurnEnd::Done if inner.finishing => RunEnd::Succeeded,
                    _ => RunEnd::Unfinished,
                });
            }
            // a /compact that ended without compacting (nothing to compact, refused): it is not under way any more
            inner.info.compacting = None;
            (inner.carried.take(), std::mem::take(&mut inner.retry_shortly))
        };
        self.apply(MachineInput::TurnResult, None);
        self.settle_relay(how == TurnEnd::Done, carried, retry);
        let tokens = std::mem::take(&mut self.set().agent_tokens);
        if self.get().info.provider.is_some() {
            self.deps.on_agent_turn(Some(tokens).filter(|tokens| *tokens != 0.0));
        }
        if self.get().context != SessionState::Wait {
            return;
        }
        if self.has_steered() {
            let goes_on = how == TurnEnd::Done && !retry && !self.paused() && {
                let inner = self.get();
                !inner.info.signed_out && !inner.finishing && inner.release_after_turn.is_none() && inner.info.pending_switch.is_none()
            };
            if goes_on {
                self.apply(MachineInput::Send, None);
                return;
            }
            self.recall_steered();
        }
        let handed = self.get().last_ask.as_ref().is_some_and(|ask| ask.handoff.is_some());
        if retry && self.get().info.pending_switch.is_some() && !handed {
            self.requeue_last_ask();
        }
        if self.retry_switch(true) {
            self.deps.on_turn_end(&self.snapshot(), how);
            return;
        }
        let provider = self.get().info.provider.clone();
        if let Some(provider) = provider.filter(|_| retry) {
            self.retry_soon(&provider);
            self.arm_idle_timer();
            self.publish();
            self.deps.on_turn_end(&self.snapshot(), how);
            return;
        }
        // a turn that went through during the pause (a wake-up of its own): the limit has reset already
        if how == TurnEnd::Done && self.paused() {
            self.deps.on_turn_end(&self.snapshot(), how);
            self.resume_after_limit();
            return;
        }
        let sends = std::mem::take(&mut self.set().sends_after_stop);
        let broken = how == TurnEnd::Failed || (how == TurnEnd::Interrupted && !sends);
        if broken && !self.paused() && !self.get().info.signed_out {
            self.hold_queue();
        }
        let queued = self.has_leaving() && !self.paused() && !self.get().info.signed_out;
        // a mode the agent takes only at start, asked during the turn: released first, so the queue leaves in that mode
        let releases = self.get().release_after_turn;
        if let Some(note) = releases {
            let after = queued.then(|| Box::new(|session: std::rc::Rc<Session>| session.send_queued_or_say()) as crate::sessions::session::After);
            if self.release(note, after) {
                self.set().release_after_turn = None;
                if queued {
                    return;
                }
            }
        }
        // queued messages leave at once: the session works again, nothing to tell the user
        if queued {
            self.send_queued_or_say();
            return;
        }
        self.arm_idle_timer();
        // a turn the user stopped themselves needs no telling either, nor one the usage limit paused
        if tell && !self.paused() {
            self.deps.on_attention(AttentionKind::Finished, &self.snapshot());
        }
        // told even when paused: a merge asked of this turn has failed, a browser switch waits no longer
        self.deps.on_turn_end(&self.snapshot(), how);
        if self.paused() {
            return;
        }
        // a trigger's run leaves the room: soon once it said it is done (a moment for the messengers, looking every 2 s,
        // to tell it finished), else after an hour left alone; a turn since keeps it
        let close_in = {
            let inner = self.get();
            if inner.finishing { Some(FINISH_DELAY_MS) } else { inner.info.trigger.is_some().then_some(RUN_LEFT_MS) }
        };
        if let Some(delay) = close_in {
            self.close_left_run_in(delay);
        }
    }

    /// A trigger's run that said it is done (finish_run): it closes once its turn ends; `quiet`: and nothing in it is for
    /// the user.
    pub fn finish_after_turn(&self, quiet: bool) {
        let mut inner = self.set();
        inner.finishing = true;
        inner.quiet_finish = quiet;
    }

    /// Whether the turn that ends, or just ended, is one finish_run said had nothing for the user.
    pub fn finishes_quietly(&self) -> bool {
        self.get().quiet_finish
    }

    /// A trigger's run left alone since `turns` closes, with its workers; one that waits for a command, a sub-agent or a
    /// pull request it watches is not left alone, and is looked at again an hour later (its caps still hold).
    fn close_left_run(self: std::rc::Rc<Self>, turns: f64) {
        let waits = {
            let inner = self.get();
            let leaving = inner.info.queued.iter().flatten().any(|message| !message.held);
            if inner.info.turns.0 != turns || inner.context != SessionState::Wait || leaving {
                return;
            }
            let watching = inner.info.pull_requests.as_ref().is_some_and(|links| links.iter().any(|link| link.watched));
            !inner.finishing && (!inner.info.subagents.is_empty() || inner.info.background.is_some() || watching)
        };
        if waits {
            self.close_left_run_in(RUN_LEFT_MS);
            return;
        }
        self.deps.stop_workers();
        tokio::task::spawn_local(self.close(None));
    }

    fn close_left_run_in(&self, delay_ms: u64) {
        let turns = self.get().info.turns.0;
        self.after(delay_ms, move |session| session.close_left_run(turns));
    }
}
