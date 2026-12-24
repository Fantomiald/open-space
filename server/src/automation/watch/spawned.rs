//! server/spawned.ts: the sessions an automaton's run or a pipeline's agent starts with create_session (SpawnedPolicy):
//! who decides what becomes of them, whether one may rest now, and which one a session may put to rest itself.

use shared::automation::triggers::{DEFAULT_SPAWNED, UNSET_SPAWNED};
use shared::types::{SessionInfo, SessionState, SpawnedPolicy};

/// What becomes of a session that `caller` starts: its trigger's choice for a run, its pipeline's for an agent, kept as
/// any session otherwise (started by the user's own session, a bot or the external program).
pub fn spawned_policy(caller: Option<&SessionInfo>, trigger: &dyn Fn(&str) -> Option<SpawnedPolicy>, run: &dyn Fn(&str) -> Option<SpawnedPolicy>) -> SpawnedPolicy {
    let Some(caller) = caller else { return SpawnedPolicy::Keep };
    if let Some(own) = &caller.trigger {
        return trigger(&own.id).unwrap_or(DEFAULT_SPAWNED);
    }
    match &caller.team {
        Some(team) => run(&team.run_id).unwrap_or(UNSET_SPAWNED),
        None => SpawnedPolicy::Keep,
    }
}

/// Whether a session meant to rest once done may rest now: it waits for a message, with nothing asked of the user,
/// nothing queued or left pending (set_pending), and nothing its process still holds (sub-agents, background work, a
/// wake-up, Remote Control), nor a pause of the usage limit to resume from.
pub fn may_rest_when_done(info: &SessionInfo) -> bool {
    info.rest_when_done
        && info.state == SessionState::Wait
        && info.resting != Some(true)
        && info.permissions.is_empty()
        && info.queued.as_ref().is_none_or(Vec::is_empty)
        && info.subagents.is_empty()
        && info.background.as_ref().is_none_or(Vec::is_empty)
        && info.pending.as_ref().is_none_or(Vec::is_empty)
        && info.remote_session.as_ref().is_none_or(String::is_empty)
        && info.scheduled.is_none_or(|scheduled| scheduled.0 == 0.0)
        && info.paused_until.is_none()
}

/// Why a session may not put another to rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestRefusal {
    Unknown,
    NotYours,
}

/// Why `caller` may not put `target` to rest (rest_session from a session), or None: only a session it started itself.
pub fn rest_refusal(caller: &str, target: Option<&SessionInfo>) -> Option<RestRefusal> {
    let Some(target) = target else { return Some(RestRefusal::Unknown) };
    let own = target.spawned_by.as_deref() == Some(caller) && target.id != caller;
    (!own).then_some(RestRefusal::NotYours)
}
