//! The process of a session: released when idle, relaunched, closed, gone; and the caps of a trigger's run.

use std::rc::Rc;
use std::time::Duration;

use shared::types::{Handoff, OfficeEvent, RunEnd, SessionState};

use crate::agents::specs::limit_question::random_id;
use crate::claude::process::{ExitInfo, ProcessHandle};
use crate::claude::stream::schedules::{Schedules, scheduled_until};
use crate::i18n::st;
use crate::sessions::session::{AccountSwitch, After, Author, Caps, Hold, Session, StopReason, StopRequest, TurnEnd};
use crate::sessions::store::state::{ExitReason, MachineInput};

/// How long a process is given to end once its stdin is closed.
const GRACE_STOP: Duration = Duration::from_millis(2000);

impl Session {
    /// Asks the process to go, and says why. What follows happens once it has gone (`on_exit`).
    pub(crate) fn stop_process(&self, reason: StopReason, note: &str, after: Option<After>, grace: Duration) -> Option<impl Future<Output = ()> + use<>> {
        let process = self.live()?;
        self.set().stop_request = Some(StopRequest { reason, note: note.to_owned(), after });
        Some(process.stop(grace))
    }

    /// Sub-agents and commands still at work in the background would die with the process, and Remote Control with it.
    fn keeps_process(&self) -> bool {
        let inner = self.get();
        !inner.info.subagents.is_empty() || inner.info.background.is_some() || inner.remote.is_some()
    }

    /// The work that would be lost with the process. Remote Control is not: it is asked for again on the next one.
    fn held_by(&self) -> Option<Hold> {
        let now = self.now();
        let inner = self.get();
        if !inner.info.subagents.is_empty() {
            Some(Hold::Subagents)
        } else if inner.info.background.is_some() {
            Some(Hold::Background)
        } else {
            (scheduled_until(&inner.schedules, now) != 0.0).then_some(Hold::Wakeup)
        }
    }

    /// The account switch its live Claude process has not followed yet.
    pub(crate) fn pending_account(&self) -> Option<AccountSwitch> {
        if !self.alive() || self.get().info.provider.is_some() {
            return None;
        }
        self.deps.account_switch()
    }

    /// What an account switch waits for. None: the next message starts on the account the session is on now.
    pub fn account_waits(&self) -> Option<Hold> {
        self.pending_account().filter(|switch| !switch.old_at_limit).and_then(|_| self.held_by())
    }

    /// Before the queue leaves: a process still on the former account is replaced (true: the queue stays, the new one
    /// sends it). It is kept while work of its own would be lost, unless that account is at its limit, and the thread says
    /// once what the switch waits for.
    pub(crate) fn leave_former_account(&self) -> bool {
        if self.get().context != SessionState::Wait {
            return false;
        }
        let Some(switch) = self.pending_account() else { return false };
        let held = self.held_by();
        if let Some(held) = held.filter(|_| !switch.old_at_limit) {
            if !std::mem::replace(&mut self.set().switch_wait_said, true) {
                let words = &st().sessions;
                let what = match held {
                    Hold::Subagents => words.held_by_subagents,
                    Hold::Background => words.held_by_background,
                    Hold::Wakeup => words.held_by_wakeup,
                };
                self.note((words.account_waits)(&switch.name, what));
            }
            return false;
        }
        // the stop's own note is not shown for a session that waits: what is lost is said apart
        if held.is_some() {
            self.note(st().sessions.work_stopped);
        }
        let note = (st().sessions.stopped.account)(&switch.name);
        self.restart(&note, Session::send_queued_or_say);
        true
    }

    /// Stops the process to go on at once on a new one: `then`, and Remote Control again if it was on.
    pub(crate) fn restart(&self, note: &str, then: impl FnOnce(&Session) + 'static) {
        let remote = self.get().remote.is_some();
        self.clear_idle_timer();
        let after: After = Box::new(move |session| {
            then(&session);
            if remote {
                tokio::task::spawn_local(async move {
                    if let Err(error) = session.set_remote(true).await {
                        session.record(OfficeEvent::Error { message: error });
                    }
                });
            }
        });
        drop(self.stop_process(StopReason::Idle, note, Some(after), GRACE_STOP));
    }

    pub(crate) fn clear_idle_timer(&self) {
        self.set().idle_timer = None;
    }

    pub(crate) fn arm_idle_timer(&self) {
        self.clear_idle_timer();
        if !self.alive() || self.keeps_process() {
            return;
        }
        // a planned wake-up only comes while the process lives: it is kept until a while after the last one
        let now = self.now();
        let planned = scheduled_until(&self.get().schedules, now);
        let idle = self.deps.idle_ms();
        let delay = idle.max((planned - now + idle as f64).max(0.0) as u64);
        let timer = self.timer(delay, |session| {
            if session.get().context != SessionState::Wait || !session.alive() || session.keeps_process() {
                return;
            }
            drop(session.stop_process(StopReason::Idle, st().sessions.stopped.idle, None, GRACE_STOP));
        });
        self.set().idle_timer = Some(timer);
    }

    /// release() would let its process go.
    pub fn releasable(&self) -> bool {
        let planned = scheduled_until(&self.get().schedules, self.now());
        self.alive() && self.get().stop_request.is_none() && self.get().context == SessionState::Wait && !self.keeps_process() && planned == 0.0
    }

    /// Lets the process go while the session waits, so that its next message starts the Claude Code installed since. false:
    /// it is at work, keeps its process for its background work or Remote Control, or is already stopping (what follows
    /// that stop is kept). `after`: once it is gone.
    pub fn release(&self, note: &str, after: Option<After>) -> bool {
        if !self.releasable() {
            return false;
        }
        self.clear_idle_timer();
        drop(self.stop_process(StopReason::Idle, note, after, GRACE_STOP));
        true
    }

    /// Restarts its process right away with `message` as its next one (the conversation goes on with --resume), and Remote
    /// Control again if it was on. false: it is at work, busy in the background, or already stopping.
    pub fn relaunch(&self, message: String, note: &str) -> bool {
        {
            let inner = self.get();
            if inner.stop_request.is_some() || inner.context != SessionState::Wait || !inner.info.subagents.is_empty() || inner.info.background.is_some() {
                return false;
            }
        }
        if !self.alive() {
            return false;
        }
        self.restart(note, move |session| {
            if let Err(error) = session.send(&message, Vec::new(), Vec::new(), false) {
                session.record(OfficeEvent::Error { message: error });
            }
        });
        true
    }

    /// The session's process, started without a message when it has none (it then waits, and is released when idle like any
    /// other): what Claude Code is asked about directly needs one.
    pub(crate) fn live_process(&self) -> Result<Rc<dyn ProcessHandle>, String> {
        if let Some(process) = self.live() {
            return Ok(process);
        }
        if self.get().stop_request.is_some() {
            return Err(st().sessions.closing.to_owned());
        }
        if self.get().preparing {
            return Err(st().worktree.preparing_retry.to_owned());
        }
        self.set().info.error = None;
        self.start_process()?;
        self.apply(MachineInput::Attach, None);
        self.arm_idle_timer();
        self.live().ok_or_else(|| st().sessions.closing.to_owned())
    }

    /// Named by another session's message: its process starts, if it can, so that a message from that one reaches it.
    /// false: it could not (closing, or too many sessions alive), and nothing sent to it now would reach it.
    pub fn wake(&self) -> bool {
        self.live_process().is_ok()
    }

    /// Off to the break room: the process is released (the conversation can be resumed), and a message calls it back.
    pub async fn rest(self: Rc<Self>) {
        self.set().info.resting = Some(true);
        if self.alive() {
            self.clone().close(None).await;
        }
        self.publish();
    }

    /// Out of the break room, its process kept: a compaction of its own under way leaves it awake once done.
    pub fn call_back(&self) -> Result<(), String> {
        self.live_process()?;
        {
            let mut inner = self.set();
            inner.info.resting = None;
            if let Some(compaction) = inner.auto_compaction.as_mut() {
                compaction.resting = false;
                compaction.had_process = true;
            }
        }
        self.publish();
        Ok(())
    }

    /// It rests again after its next turn, unless the user writes to it.
    pub fn rest_again(&self) {
        self.set().info.rest_when_done = true;
        self.publish();
    }

    /// The user follows it now: shown in the list again, and it no longer rests on its own after a turn.
    pub fn take_over(&self) {
        {
            let mut inner = self.set();
            if !inner.info.rest_when_done && !inner.info.hidden {
                return;
            }
            inner.info.rest_when_done = false;
            inner.info.hidden = false;
        }
        self.publish();
    }

    /// From its next launch, without the folder's own settings: its new folder runs code the user never accepted. No agent
    /// runs there (it would load them): a session on one goes back to Claude as soon as it can.
    pub fn restrict(&self) {
        self.set().info.untrusted = Some(true);
        let agent = self.get().info.provider.clone();
        if let Some(agent) = agent {
            self.note((st().sessions.agent_untrusted_moved)(&crate::agents::specs::labels::agent_label(agent.as_str())));
            self.set().info.pending_switch = Some(shared::types::PendingSwitch { to: "claude".to_owned(), reason: shared::types::SwitchReason::User });
            if self.retry_switch(true) {
                return;
            }
        }
        self.publish();
    }

    /// Stops the process now (and Remote Control for good). A session without a process is simply marked closed. `note`:
    /// what the thread says, "stopped by the user" unless said.
    pub async fn close(self: Rc<Self>, note: Option<String>) {
        let note = note.unwrap_or_else(|| st().sessions.stopped.by_user.to_owned());
        // closed by the user (or its caps): it waits for the reset no more, what it queued goes with the next message
        self.lift_pause();
        self.set().retry_timer = None;
        // Remote Control may refuse to be turned off: the process goes anyway
        let (_, ()) = futures_util::future::join(self.set_remote(false), self.stop_shells()).await;
        self.clear_idle_timer();
        if let Some(stopping) = self.stop_process(StopReason::Closed, &note, None, Duration::ZERO) {
            stopping.await;
        } else if self.get().context != SessionState::Closed {
            self.apply(MachineInput::Exit(ExitReason::Closed), Some(note));
        }
    }

    /// The server is stopping: release the process. A waiting session stays waiting, a working one is in error (it can
    /// be resumed).
    pub async fn shutdown(&self) {
        self.clear_idle_timer();
        self.set().retry_timer = None;
        self.stop_shells().await;
        let stopping = if self.cut_by_a_stop() {
            self.stop_process(StopReason::Cut, st().sessions.stopped.server_stopped, None, Duration::ZERO)
        } else {
            self.stop_process(StopReason::Idle, st().sessions.stopped.released, None, Duration::from_millis(500))
        };
        if let Some(stopping) = stopping {
            stopping.await;
        }
    }

    /// Whether a stop of the server would cut a turn of its own.
    pub fn cut_by_a_stop(&self) -> bool {
        self.alive() && self.get().context != SessionState::Wait && self.get().auto_compaction.is_none()
    }

    /// The thread knows better than the saved list, a few seconds late, whether it was at work.
    pub fn trust_log(&self, state: Option<&SessionState>) {
        let busy = |state: &SessionState| matches!(state, SessionState::Starting | SessionState::Work | SessionState::Perm);
        if let Some(state) = state.filter(|state| busy(state) != busy(&self.get().info.state)) {
            let mut inner = self.set();
            inner.info.state = state.clone();
            inner.context = state.clone();
            if *state == SessionState::Error && inner.info.error.is_none() {
                inner.info.error = Some(st().sessions.stopped.server_stopped.to_owned());
            }
        }
    }

    /// Called at startup: one found in a running state lost its process with the previous server, and is in error. false:
    /// it was not running. `began`: its turn had begun; else, with no message waiting, nothing of the user's was cut.
    pub fn mark_interrupted(&self, began: bool) -> bool {
        let running = matches!(self.get().info.state, SessionState::Starting | SessionState::Work | SessionState::Perm);
        if !running {
            return false;
        }
        if !began && self.get().info.queued.is_none() {
            self.apply(MachineInput::Exit(ExitReason::Idle), None);
            return true;
        }
        let why = st().sessions.stopped.server_stopped.to_owned();
        {
            let mut inner = self.set();
            inner.info.error = Some(why.clone());
            if inner.info.trigger.is_some() {
                inner.info.run_end = Some(RunEnd::Unfinished);
            }
        }
        self.apply(MachineInput::Exit(ExitReason::Failed), Some(why));
        true
    }

    /// Cut by a stop, it is to go on by itself: it shows as starting until `resume_cut`, and what is sent waits. false:
    /// there is no conversation to go on with, or the usage limit pauses it.
    pub fn wait_to_resume(&self) -> bool {
        {
            let mut inner = self.set();
            if inner.info.provider.is_none() && !inner.info.resumable || inner.info.paused_until.is_some() {
                return false;
            }
            inner.preparing = true;
            inner.info.error = None;
            // not in the thread: stopped again before it resumes, it reads as cut, not as starting
            inner.context = SessionState::Starting;
            inner.info.state = SessionState::Starting;
        }
        true
    }

    /// Its agent is told to go on where it was, before what waits in the queue. false: it could not start, which the
    /// thread says.
    pub fn resume_cut(&self) -> bool {
        self.set().preparing = false;
        self.apply(MachineInput::Prepared, None);
        self.start_cap_clock();
        let words = &st().sessions;
        let Err(error) = self.deliver(words.go_on_after_cut, Vec::new(), Vec::new(), Some(words.goes_on_after_cut.to_owned()), None, Author::User) else {
            self.publish();
            return true;
        };
        self.set().info.error = Some(error.clone());
        self.record(OfficeEvent::Error { message: error.clone() });
        self.apply(MachineInput::Exit(ExitReason::Failed), Some(error));
        self.deps.on_turn_end(&self.snapshot(), TurnEnd::Exited);
        false
    }

    pub(crate) fn on_exit(self: Rc<Self>, generation: u64, exit: ExitInfo) {
        if self.get().generation != generation || self.get().process.is_none() {
            return;
        }
        let was_busy = matches!(self.get().context, SessionState::Starting | SessionState::Work | SessionState::Perm);
        let compacting = self.get().auto_compaction.is_some();
        let normalizer = {
            let mut inner = self.set();
            inner.idle_timer = None;
            inner.empty_result = None;
            inner.partial_timer = None;
            inner.partials.clear();
            inner.process = None;
            inner.release_after_turn = None;
            inner.remote = None;
            inner.info.claude_version = None;
            inner.info.compacting = None;
            inner.auto_compaction = None;
            inner.normalizer.take()
        };
        self.cancel_requests();
        self.recall_steered();
        // sub-agents that will not report
        let present = normalizer.map(|normalizer| normalizer.borrow().present().to_vec()).unwrap_or_default();
        for who in present {
            let zero = shared::types::Num(0.0);
            self.on_event(OfficeEvent::Leave { who, ok: false, tokens: zero, tools: zero, ms: zero, failure: None });
        }
        let requested = {
            let mut inner = self.set();
            inner.info.subagents.clear();
            inner.info.background = None;
            inner.schedules = Schedules::default();
            inner.info.scheduled = None;
            if let Some(carried) = inner.carried.take() {
                inner.info.pending_handoff.get_or_insert(carried);
            }
            inner.retry_shortly = false;
            inner.stop_request.take()
        };
        if let Some(requested) = requested {
            let reason = match requested.reason {
                StopReason::Closed => ExitReason::Closed,
                StopReason::Idle => ExitReason::Idle,
                StopReason::Cut => ExitReason::Failed,
            };
            let closed = requested.reason != StopReason::Idle;
            if requested.reason == StopReason::Cut {
                self.set().info.error = Some(requested.note.clone());
            }
            {
                let mut inner = self.set();
                if inner.info.trigger.is_some() && closed && (was_busy || inner.info.run_end.is_none()) {
                    inner.info.run_end = Some(if inner.capped { RunEnd::Capped } else { RunEnd::Unfinished });
                }
            }
            self.apply(MachineInput::Exit(reason), Some(requested.note));
            if closed {
                self.deps.on_turn_end(&self.snapshot(), TurnEnd::Exited);
            }
            if let Some(after) = requested.after {
                after(self.clone());
            }
            self.retry_switch(true);
            return;
        }
        if std::mem::take(&mut self.set().conversation_gone) {
            self.start_anew(was_busy && !compacting);
            return;
        }
        if exit.code == Some(0) && exit.signal.is_none() {
            self.apply(MachineInput::Exit(ExitReason::Clean), Some(st().sessions.stopped.ended.to_owned()));
        } else {
            let lines: Vec<&str> = exit.stderr.split('\n').map(crate::base::text::trim).filter(|line| !line.is_empty()).collect();
            let mut message = lines[lines.len().saturating_sub(3)..].join(" ");
            if message.is_empty() {
                message = match &exit.signal {
                    Some(signal) => (st().sessions.killed)(signal),
                    None => (st().sessions.exited)(exit.code.map(f64::from)),
                };
            }
            {
                let mut inner = self.set();
                inner.info.error = Some(message.clone());
                if inner.info.trigger.is_some() {
                    inner.info.run_end = Some(RunEnd::Errored);
                }
            }
            self.record(OfficeEvent::Error { message: message.clone() });
            self.apply(MachineInput::Exit(ExitReason::Failed), Some(message));
        }
        self.retry_switch(true);
        self.deps.on_turn_end(&self.snapshot(), TurnEnd::Exited);
    }

    /// Its conversation is gone: it goes on in a new one, told the thread Snowkite kept with the message that was sent
    /// (`busy`), or with the next one.
    fn start_anew(&self, busy: bool) {
        let ask = {
            let mut inner = self.set();
            let info = &mut inner.info;
            info.conversation_id = Some(random_id());
            info.resumable = false;
            (info.fork_of, info.fork_at, info.context, info.cache) = (None, None, None, None);
            if let Some(seen) = info.provider_seen.as_mut() {
                seen.remove("claude");
            }
            info.pending_handoff = Some(Handoff { from: "claude".to_owned(), since: None });
            inner.tally = None;
            let after = inner.asked_after;
            let ask = inner.last_ask.take().filter(|_| busy);
            inner.again_after = ask.is_some().then_some(after);
            ask
        };
        let words = &st().sessions;
        self.note(if ask.is_some() || !busy { words.conversation_gone } else { words.conversation_gone_alone });
        self.apply(MachineInput::Exit(ExitReason::Idle), None);
        let Some(ask) = ask else { return };
        if let Err(error) = self.deliver(&ask.text, ask.images, ask.files, None, None, ask.author) {
            self.set().info.error = Some(error.clone());
            self.record(OfficeEvent::Error { message: error.clone() });
            self.apply(MachineInput::Exit(ExitReason::Failed), Some(error));
            self.deps.on_turn_end(&self.snapshot(), TurnEnd::Exited);
        }
    }

    /// The pause of the usage limit is over, resumed or not: a trigger's run takes up its time cap where it was.
    pub(crate) fn lift_pause(&self) {
        if !self.paused() {
            return;
        }
        {
            let mut inner = self.set();
            inner.info.paused_until = None;
            inner.info.paused_crons = None;
        }
        self.start_cap_clock();
        self.deps.on_pause_changed();
    }

    /// A trigger's run caps (0: none): past either, it is stopped and closed (its conversation stays in Resume).
    pub fn limit(&self, cost: f64, minutes: f64) {
        self.limit_for(Caps { cost, minutes }, minutes * 60_000.0);
    }

    pub fn limit_for(&self, caps: Caps, left: f64) {
        {
            let mut inner = self.set();
            inner.caps = caps;
            inner.cap_left = left;
        }
        if !self.paused() {
            self.start_cap_clock();
        }
    }

    /// A pause of the usage limit is not time worked: the time cap stops with it and goes on after.
    pub(crate) fn start_cap_clock(&self) {
        let (minutes, left) = {
            let inner = self.get();
            if inner.caps.minutes == 0.0 || inner.cap_timer.is_some() {
                return;
            }
            (inner.caps.minutes, inner.cap_left)
        };
        let deadline = self.now() + left;
        let timer = self.timer(left.max(0.0) as u64, move |session| session.stop_capped((st().sessions.capped.time)(minutes)));
        let mut inner = self.set();
        inner.cap_deadline = deadline;
        inner.cap_timer = Some(timer);
    }

    /// The caps of the run before are over, reached or not.
    pub fn lift_caps(&self) {
        let mut inner = self.set();
        inner.cap_timer = None;
        inner.capped = false;
    }

    /// The caps of a run found again after a restart.
    pub fn restore_caps(&self, caps: Caps, left: f64) {
        {
            let mut inner = self.set();
            inner.caps = caps;
            inner.cap_left = left;
        }
        if self.get().context == SessionState::Wait && !self.paused() {
            self.start_cap_clock();
        }
    }

    pub fn cap_time_left(&self) -> f64 {
        let inner = self.get();
        if inner.cap_timer.is_some() { inner.cap_deadline - self.now() } else { inner.cap_left }
    }

    pub(crate) fn stop_cap_clock(&self) {
        let now = self.now();
        let mut inner = self.set();
        if inner.cap_timer.take().is_none() {
            return;
        }
        inner.cap_left = (inner.cap_deadline - now).max(0.0);
    }

    /// A run that cannot start its work: nobody is there to see it wait.
    pub(crate) fn fail_run(&self, why: &str) {
        if self.get().info.trigger.is_none() {
            return;
        }
        {
            let mut inner = self.set();
            inner.info.error = Some(why.to_owned());
            inner.info.run_end = Some(RunEnd::Errored);
        }
        self.publish();
    }

    /// Past a cap: closed, with its workers, and the thread says which.
    pub(crate) fn stop_capped(self: Rc<Self>, note: String) {
        {
            let mut inner = self.set();
            if inner.capped || inner.context == SessionState::Closed {
                return;
            }
            inner.capped = true;
            inner.info.run_end = Some(RunEnd::Capped);
        }
        self.deps.stop_workers();
        self.deps.on_capped(&note);
        tokio::task::spawn_local(self.close(Some(note)));
    }
}
