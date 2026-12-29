//! Limits and change of agent: the pause of a usage limit, the handover to another provider, and what an agent takes of
//! a session's settings.

#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::time::Duration;

use serde_json::json;
use shared::accounts::agents::{effort_option, speed_option, switch_of};
use shared::lists::cuts::visible_events;
use shared::types::{Handoff, LimitOrigin, Num, OrEmpty, PendingSwitch, PermissionMode, Provider, QueuedMessage, Record, SessionState, SwitchReason, TuneChange, WorkerCli};

use super::{After, Session, StopReason};
use crate::agents::specs::handoff::{HandoffOptions, handoff_text};
use crate::agents::specs::labels::agent_label;
use crate::agents::specs::limit_question::random_id;
use crate::base::json::{Json, Value};
use crate::claude::process::ProcessHandle;
use crate::claude::stream::normalizer::LimitHit;
use crate::claude::stream::schedules::pending_schedules;
use crate::i18n::st;

/// How long a session stopped by a limit whose reset is unknown is paused at most.
const UNKNOWN_RESET_PAUSE_MS: f64 = 5.0 * 60.0 * 60_000.0;
/// The pause when the reset given is already past while the limit still holds.
const PAST_RESET_PAUSE_MS: f64 = 15.0 * 60_000.0;
/// An agent stopped by a rate limit that names no reset: tried again after this (times the tries so far), so many times,
/// then paused this long.
const AGENT_RETRY_MS: u64 = 30_000;
const AGENT_RETRIES: u32 = 3;
const AGENT_UNKNOWN_PAUSE_MS: f64 = 60.0 * 60_000.0;
/// How long a process is given to end once its stdin is closed.
const GRACE_STOP: Duration = Duration::from_millis(2000);

/// What a switch of provider asked did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switched {
    Now,
    /// it waits for the turn's end
    AfterTurn,
    /// untrusted folder, closed, or already on it with nothing waiting
    Refused,
}

/// The states a switch of provider waiting for its moment can happen in: between turns, the process gone or not.
pub(crate) fn switchable(state: &SessionState) -> bool {
    matches!(state, SessionState::Wait | SessionState::Error | SessionState::Done)
}

fn request(value: Value) -> Json {
    match value {
        Value::Object(request) => request,
        _ => Json::new(),
    }
}

impl Session {
    /// When it resumes on its own (epoch ms), while the usage limit pauses it.
    pub fn paused_until(&self) -> Option<f64> {
        self.get().info.paused_until.map(|until| until.0)
    }

    /// The usage limit stopped its turn: paused until `until`. A limit hit again during the pause (a cron of its own)
    /// moves the pause later, never earlier, and keeps the wake-ups counted the first time.
    pub fn pause(&self, until: f64) {
        if !self.paused() {
            let crons = pending_schedules(&self.get().schedules, self.now());
            self.set().info.paused_crons = (crons > 0).then_some(Num(crons as f64));
            self.stop_cap_clock();
        }
        {
            let mut inner = self.set();
            let until = Num(inner.info.paused_until.map_or(until, |paused| paused.0.max(until)));
            inner.info.paused_until = Some(until);
            if let Some(provider) = inner.info.provider.clone() {
                inner.info.agent_limits.get_or_insert_default().insert(provider, until);
            }
        }
        self.publish();
        self.deps.on_pause_changed();
    }

    /// The limit has reset (or the user would not wait): Claude is told to go on, with the queue after it. A session
    /// closed meanwhile is only unpaused, and a switch the limit asked that still waits is called off: there is no limit
    /// left to leave.
    pub fn resume_after_limit(&self) {
        if !self.paused() {
            return;
        }
        let alive = self.alive();
        let crons = {
            let mut inner = self.set();
            if inner.info.pending_switch.as_ref().is_some_and(|pending| pending.reason == SwitchReason::Limit) {
                inner.info.pending_switch = None;
            }
            if let Some(provider) = inner.info.provider.clone() {
                inner.info.agent_limits.get_or_insert_default().remove(&provider);
            }
            inner.info.paused_crons
        };
        // a process alive all along still has its wake-ups: only those of a process gone need making again
        let lost = if alive { 0.0 } else { crons.map_or(0.0, |crons| crons.0) };
        self.lift_pause();
        if self.get().context == SessionState::Closed {
            self.publish();
            return;
        }
        let id = random_id();
        self.queue_resume(&id, lost);
        if self.retry_switch(true) {
            return;
        }
        if self.busy() || self.get().preparing {
            self.publish();
            return;
        }
        // no process could start (too many alive): paused again, it tries once more a minute later
        if let Err(error) = self.send_queued() {
            {
                let mut inner = self.set();
                inner.info.queued =
                    inner.info.queued.take().map(|queued| queued.into_iter().filter(|message| message.id != id).collect::<Vec<_>>()).filter(|queued| !queued.is_empty());
            }
            self.note(error);
            self.pause(self.now());
            self.set().info.paused_crons = crons;
        }
    }

    /// Claude is told to go on, before the queue. A /clear sent meanwhile starts a new conversation: there is nothing to
    /// go on with.
    fn queue_resume(&self, id: &str, lost_crons: f64) {
        let mut inner = self.set();
        let queued = inner.info.queued.get_or_insert_default();
        if !queued.first().is_some_and(|first| first.text.starts_with("/clear")) {
            let text = (st().limit.resume)(lost_crons);
            queued.insert(
                0,
                QueuedMessage {
                    id: id.to_owned(),
                    text,
                    images: None,
                    files: None,
                    handoff: None,
                    relay: None,
                    quiet: false,
                    kept_images: Vec::new(),
                    kept_files: Vec::new(),
                    sender: None,
                },
            );
        }
    }

    /// The usage limit paused it and another account takes over (its account was changed first): its process stops, and
    /// it goes on now on a new one, the conversation kept. false: it cannot stop now (sub-agents, work in the background).
    pub fn resume_elsewhere(&self, note: &str) -> bool {
        self.resume_on_new_process(note, false)
    }

    /// [`resume_elsewhere`](Self::resume_elsewhere) for the user's own move: sub-agents and background work do not hold it,
    /// and the thread says they were stopped. false: a turn is under way.
    pub(crate) fn resume_moved(&self, note: &str) -> bool {
        self.resume_on_new_process(note, true)
    }

    fn resume_on_new_process(&self, note: &str, force: bool) -> bool {
        if !self.paused() || self.get().context == SessionState::Closed {
            return false;
        }
        if !self.alive() {
            self.note(note);
            self.resume_after_limit();
            return true;
        }
        let works = {
            let inner = self.get();
            if inner.context != SessionState::Wait {
                return false;
            }
            !inner.info.subagents.is_empty() || inner.info.background.is_some()
        };
        if works && !force {
            return false;
        }
        if works {
            self.note(st().sessions.work_stopped);
        }
        self.clear_idle_timer();
        let after: After = Box::new(|session| session.resume_after_limit());
        drop(self.stop_process(StopReason::Idle, note, Some(after), GRACE_STOP));
        true
    }

    /// The session goes on with another provider (Claude or an agent), its thread kept: between two turns only, so a
    /// switch asked during one waits for its end (SessionInfo.pending_switch). Asking for the provider it is on calls off
    /// a switch still waiting.
    pub fn switch_provider(&self, to: &str, reason: SwitchReason, by_hand: bool) -> Switched {
        if by_hand {
            self.set().info.strict_modes = false;
        }
        if self.get().info.untrusted == Some(true) || self.get().context == SessionState::Closed {
            return Switched::Refused;
        }
        if to == self.provider_id() {
            if self.set().info.pending_switch.take().is_none() {
                return Switched::Refused;
            }
            self.publish();
            return Switched::Now;
        }
        if self.busy() || !self.can_hand_over() {
            self.set().info.pending_switch = Some(PendingSwitch { to: to.to_owned(), reason });
            self.publish();
            return Switched::AfterTurn;
        }
        self.hand_over(to.to_owned(), reason, true);
        Switched::Now
    }

    /// A switch that waited for a turn, sub-agents, background work or a process stopping: done once none is left. true:
    /// it happened. `send` false: the queue stays (its folder could not be made).
    pub(crate) fn retry_switch(&self, send: bool) -> bool {
        let Some(pending) = self.live_switch() else { return false };
        if !switchable(&self.get().context) || self.busy() || !self.can_hand_over() {
            return false;
        }
        self.hand_over(pending.to, pending.reason, send);
        true
    }

    /// The switch still waiting, unless it goes to an agent the user turned off since: then it is called off, and the
    /// thread says why.
    pub(crate) fn live_switch(&self) -> Option<PendingSwitch> {
        let pending = self.get().info.pending_switch.clone()?;
        if pending.to == "claude" || !self.deps.agent_off(&pending.to) {
            return Some(pending);
        }
        self.set().info.pending_switch = None;
        self.note((st().sessions.provider_off)(&agent_label(&pending.to)));
        self.publish();
        None
    }

    pub(crate) fn can_hand_over(&self) -> bool {
        let inner = self.get();
        inner.requests.is_empty() && inner.info.subagents.is_empty() && inner.info.background.is_none() && !inner.preparing && inner.stop_request.is_none()
    }

    /// `send` false: the queue does not leave with the switch. A handoff still queued for an earlier switch is dropped: the
    /// one made now tells the new provider all it missed. A switch by hand, or back to Claude with nothing paused or queued
    /// (its limit reset while the session rested), sends nothing: the thread goes with the next message.
    pub(crate) fn hand_over(&self, to: Provider, reason: SwitchReason, send: bool) {
        {
            let mut inner = self.set();
            inner.info.pending_switch = None;
            inner.retry_timer = None;
            inner.agent_retries = 0;
        }
        let from = self.provider_id();
        let since = self.seen_by(&to).map(Num);
        let log = self.deps.log();
        let options = HandoffOptions { since: since.map(|since| since.0), from: &from, lost: Some(log.dropped_up_to()), ..HandoffOptions::default() };
        let thread = handoff_text(&visible_events(&log.in_memory()), options);
        self.move_to(&from, &to, &reason);
        self.queue_handoff(Handoff { from: from.clone(), since }, to, reason, thread);
        if self.alive() {
            self.clear_idle_timer();
            let note = (st().sessions.provider_takes)(&agent_label(&self.provider_id()));
            let after: After = Box::new(move |session| session.handed_over(send));
            drop(self.stop_process(StopReason::Idle, &note, Some(after), GRACE_STOP));
            return;
        }
        self.handed_over(send);
    }

    /// The session is now the new provider's, and remembers the agent a limit made it leave.
    fn move_to(&self, from: &str, to: &str, reason: &SwitchReason) {
        let mut inner = self.set();
        inner.switched_from.get_or_insert_with(|| from.to_owned());
        let info = &mut inner.info;
        info.provider = (to != "claude").then(|| to.to_owned());
        info.commands = None;
        info.agent_options = None;
        if *reason == SwitchReason::User || info.limit_origin.as_ref().is_some_and(|origin| origin.agent == to) {
            info.limit_origin = None;
        } else {
            let back_at = info.paused_until;
            info.limit_origin.get_or_insert_with(|| LimitOrigin { agent: from.to_owned(), back_at });
        }
    }

    /// What the new provider missed: first in the queue to leave at once, or kept for the next message.
    fn queue_handoff(&self, relay: Handoff, to: Provider, reason: SwitchReason, thread: String) {
        let paused = self.paused();
        let mut inner = self.set();
        let info = &mut inner.info;
        let before = info.pending_handoff.as_ref().map(|handoff| handoff.from.clone());
        let mut queued = info.queued.take().unwrap_or_default();
        queued.retain(|message| message.handoff.is_none());
        let idle = to == "claude" && !paused && queued.is_empty();
        if reason == SwitchReason::User || idle {
            let from = before.filter(|before| *before != to).unwrap_or(relay.from);
            info.pending_handoff = (!thread.is_empty()).then_some(Handoff { from, since: relay.since });
        } else {
            info.pending_handoff = None;
            let message = |text, handoff, relay| QueuedMessage {
                id: random_id(),
                text,
                images: None,
                files: None,
                handoff,
                relay,
                quiet: false,
                kept_images: Vec::new(),
                kept_files: Vec::new(),
                sender: None,
            };
            if !thread.is_empty() {
                queued.insert(0, message(thread, Some(to), Some(relay)));
            } else if paused && !queued.first().is_some_and(|first| first.text.starts_with("/clear")) {
                queued.insert(0, message((st().limit.resume)(info.paused_crons.map_or(0.0, |crons| crons.0)), None, None));
            }
        }
        info.queued = (!queued.is_empty()).then_some(queued);
    }

    /// What follows a handover once the former provider's process is gone.
    fn handed_over(&self, send: bool) {
        self.lift_pause();
        if self.retry_switch(send) {
            return;
        }
        if send && switchable(&self.get().context) && !self.busy() {
            self.send_queued_or_say();
        }
        self.publish();
    }

    /// The limit of the agent it left has reset: the time to offer going back is past.
    pub fn origin_back(&self) {
        if let Some(origin) = self.set().info.limit_origin.as_mut() {
            origin.back_at = None;
        }
        self.publish();
    }

    /// The user would rather stay where it is: no more offer to go back.
    pub fn stay_on_provider(&self) {
        self.set().info.limit_origin = None;
        self.publish();
    }

    pub(crate) fn on_provider_conversation(&self, provider: &WorkerCli, id: String) {
        self.set().info.provider_conversations.get_or_insert_default().insert(provider.clone(), id);
        self.publish();
    }

    /// The turn stopped on a usage limit. An agent's that names no reset may be a short rate limit (a 429): its message is
    /// sent again shortly, a few times, before it is paused; and it never waits for Claude's own reset.
    pub(crate) fn on_limit_hit(&self, hit: LimitHit) {
        let agent = self.get().info.provider.is_some();
        {
            let mut inner = self.set();
            if agent && hit.resets_at.is_none() && inner.last_ask.is_some() && inner.agent_retries < AGENT_RETRIES {
                inner.agent_retries += 1;
                inner.retry_shortly = true;
                return;
            }
        }
        let now = self.now();
        let until = hit.resets_at.unwrap_or_else(|| if agent { now + AGENT_UNKNOWN_PAUSE_MS } else { self.deps.known_reset().unwrap_or(now + UNKNOWN_RESET_PAUSE_MS) });
        self.pause(if until > now { until } else { now + PAST_RESET_PAUSE_MS });
    }

    /// The message a short rate limit stopped goes first in the queue, and the queue leaves a little later (or with the
    /// next message).
    pub(crate) fn retry_soon(&self, provider: &WorkerCli) {
        if !self.requeue_last_ask() {
            return;
        }
        let delay = AGENT_RETRY_MS * u64::from(self.get().agent_retries);
        self.note((st().sessions.agent_busy)(&agent_label(provider), (delay as f64 / 1000.0).round()));
        let timer = self.timer(delay, |session| {
            session.set().retry_timer = None;
            let waits = {
                let inner = session.get();
                !switchable(&inner.context) || inner.preparing || inner.stop_request.is_some()
            };
            if !waits && !session.busy() && !session.paused() {
                session.send_queued_or_say();
            }
        });
        self.set().retry_timer = Some(timer);
    }

    /// The message of the turn that just failed goes first in the queue again. false: there is none.
    pub(crate) fn requeue_last_ask(&self) -> bool {
        let kept_images = match &self.get().last_ask {
            Some(ask) => self.keep_images(&ask.images),
            None => return false,
        };
        let mut inner = self.set();
        let Some(ask) = &inner.last_ask else { return false };
        let count = |number: usize| (number > 0).then_some(Num(number as f64));
        let (images, files) = (ask.images.clone(), ask.files.clone());
        let message = QueuedMessage {
            id: random_id(),
            text: ask.text.clone(),
            images: count(images.len()),
            files: count(files.len()),
            handoff: ask.handoff.clone(),
            relay: ask.relay.clone(),
            kept_images,
            kept_files: files.clone(),
            quiet: ask.author.quiet(),
            sender: ask.author.sender().cloned(),
        };
        if !images.is_empty() {
            inner.queued_images.insert(message.id.clone(), images);
        }
        if !files.is_empty() {
            inner.queued_files.insert(message.id.clone(), files);
        }
        inner.info.queued.get_or_insert_default().insert(0, message);
        true
    }

    /// A turn is over. The handoff it carried is dropped once it succeeded; a failed one leaves it for the next message,
    /// unless that very message is sent again (`resent`). What the provider has seen moves on only when no handoff is left
    /// for it: it got the thread, and answered (a turn that failed after it got its message has seen that message).
    pub(crate) fn settle_relay(&self, succeeded: bool, carried: Option<Handoff>, resent: bool) {
        let last_seq = self.deps.log().last_seq();
        let provider = self.provider_id();
        let mut inner = self.set();
        let again = resent && inner.last_ask.as_ref().is_some_and(|ask| ask.relay.is_some());
        if succeeded {
            inner.agent_retries = 0;
            if carried.is_some() {
                inner.info.pending_handoff = None;
            }
        } else if let Some(carried) = carried.filter(|_| !again) {
            inner.info.pending_handoff.get_or_insert(carried);
        }
        if inner.info.pending_handoff.is_none() && !again {
            inner.info.provider_seen.get_or_insert_default().insert(provider, Num(last_seq));
        }
    }

    /// On an agent, an effort and fast mode are its own options of those kinds, when it said it has them and takes that
    /// value; ultracode, and what it does not offer, stay Claude Code's.
    pub fn agent_change(&self, provider: &str, change: TuneChange) -> Result<TuneChange, String> {
        let TuneChange { model, effort, ultracode, fast_mode, permission_mode, options } = change.clone();
        if effort.is_none() && fast_mode.is_none() && ultracode.is_none() {
            return Ok(change);
        }
        let refused = || (st().sessions.claude_only)(&agent_label(provider));
        let offered = self.get().info.agent_options.clone().unwrap_or_default();
        let mut mapped = Record::default();
        if let Some(OrEmpty(effort)) = effort {
            let level = effort_option(&offered).ok_or_else(refused)?;
            let effort = effort.filter(|effort| level.values.iter().any(|value| value.id == effort.as_str())).ok_or_else(refused)?;
            mapped.insert(level.id.clone(), effort.as_str().to_owned());
        }
        if let Some(fast_mode) = fast_mode {
            let speed = speed_option(&offered).ok_or_else(refused)?;
            let fast = switch_of(speed).ok_or_else(refused)?;
            mapped.insert(speed.id.clone(), if fast_mode { fast.on } else { fast.off });
        }
        if ultracode.is_some() {
            return Err(refused());
        }
        for (id, value) in options.iter().flat_map(Record::iter) {
            mapped.insert(id.to_owned(), value.clone());
        }
        Ok(TuneChange { model, effort: None, ultracode: None, fast_mode: None, permission_mode, options: Some(mapped) })
    }

    /// A session on another agent takes a model and a mode at once; a mode it can only take when it starts (its variables
    /// change) releases the process, now or at the end of its turn, so the next message starts it in that mode.
    pub async fn tune_agent(
        &self,
        process: Option<Rc<dyn ProcessHandle>>,
        model: Option<String>,
        permission_mode: Option<PermissionMode>,
        options: Option<Record<String>>,
    ) -> Result<(), String> {
        let Some(process) = process else { return Ok(()) };
        let launched = self.get().generation;
        if let Some(model) = model {
            let model = if model.is_empty() { "default".to_owned() } else { model };
            let answer = process.control(request(json!({ "subtype": "set_model", "model": model }))).await?;
            self.set().info.active_model = answer.get("model").and_then(Value::as_str).unwrap_or_default().to_owned();
            self.publish();
        }
        if let Some(options) = options {
            process.control(request(json!({ "subtype": "set_options", "options": options }))).await?;
        }
        let Some(mode) = permission_mode else { return Ok(()) };
        let refused = process.control(request(json!({ "subtype": "set_permission_mode", "mode": mode }))).await.is_err();
        // one that went meanwhile needs nothing: the next launch is in that mode already
        let same = self.alive() && self.get().generation == launched;
        if refused && same && !self.release(st().sessions.stopped.agent_mode, None) {
            self.set().release_after_turn = true;
        }
        Ok(())
    }
}
