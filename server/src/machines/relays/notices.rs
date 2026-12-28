//! Which sessions of a machine start to wait for the user, read from what its standing link
//! hears (mod.rs): a permission or a question, an end of turn, an error. A local session says so itself; a machine's is
//! read from its snapshots, so that what was told stays told when the link drops and comes back.

use std::collections::{HashMap, HashSet};

use crate::sessions::activity::cut;
use shared::types::{AttentionKind, OfficeEvent, OwnMessage, SessionInfo, SessionState};

use crate::base::now_ms;

/// the notifications one machine may raise in a minute: the rest only show in the list
const MAX_PER_MINUTE: usize = 20;

/// What was last seen of a session: the requests that waited, the turns ended, whether it had failed.
struct Seen {
    asked: HashSet<String>,
    turns: f64,
    state: SessionState,
    stopped: bool,
}

/// no NUL, which a desktop notification cannot take, and never more than a notification shows
fn plain(text: &str, max: usize) -> String {
    cut(&text.replace('\0', ""), max)
}

/// A session of a machine as its notifications name it: the machine first in the title, its words bounded.
pub(super) fn as_notified(mut session: SessionInfo, machine: &str) -> SessionInfo {
    let own = session.title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&session.name);
    session.title = Some(cut(&format!("{machine} · {own}").replace(char::is_control, " "), 100));
    session.last_message = plain(&session.last_message, 2000);
    session.error = session.error.map(|error| if error.is_empty() { error } else { plain(&error, 500) });
    for prompt in &mut session.permissions {
        prompt.detail = plain(&prompt.detail, 2000);
        for question in prompt.questions.iter_mut().flatten() {
            question.question = plain(&question.question, 500);
        }
    }
    session
}

/// Why a session seen as `before` now waits for the user, if it just started to.
fn started(before: &Seen, session: &SessionInfo) -> Option<AttentionKind> {
    if let Some(asked) = session.permissions.iter().rev().find(|prompt| !before.asked.contains(&prompt.request_id)) {
        return Some(if asked.questions.is_some() || asked.secrets.is_some() { AttentionKind::Question } else { AttentionKind::Permission });
    }
    if session.state == SessionState::Error {
        return (before.state != SessionState::Error).then_some(AttentionKind::Error);
    }
    // a turn that goes on by itself (a queued message, a usage limit) or that the user stopped needs no telling
    let ended = matches!(session.state, SessionState::Wait | SessionState::Done) && session.turns.0 > before.turns;
    let goes_on = session.queued.as_ref().is_some_and(|queued| !queued.is_empty()) || session.paused_until.is_some_and(|until| until.0 != 0.0);
    (ended && !before.stopped && !goes_on).then_some(AttentionKind::Finished)
}

fn see(sessions: &mut HashMap<String, Seen>, session: &SessionInfo, before: Option<&Seen>) -> Option<(AttentionKind, SessionInfo)> {
    let none = Seen { asked: HashSet::new(), turns: 0.0, state: SessionState::Starting, stopped: false };
    let before = before.unwrap_or(&none);
    // the count of turns can be told before the session is at rest: it counts once it is
    let busy = matches!(session.state, SessionState::Starting | SessionState::Work | SessionState::Perm);
    let counted = !busy && session.turns.0 > before.turns;
    let seen = Seen {
        asked: session.permissions.iter().map(|prompt| prompt.request_id.clone()).collect(),
        turns: if busy { before.turns } else { session.turns.0 },
        state: session.state.clone(),
        stopped: before.stopped && !counted,
    };
    let kind = started(before, session);
    sessions.insert(session.id.clone(), seen);
    kind.map(|kind| (kind, session.clone()))
}

#[derive(Default)]
pub(super) struct MachineNotices {
    /// by machine, then by session; a machine not in it has said nothing yet since this computer started
    seen: HashMap<String, HashMap<String, Seen>>,
    /// when each machine last raised one, over the last minute
    told: HashMap<String, Vec<i64>>,
}

impl MachineNotices {
    /// What the standing link of `machine` hears: the sessions to tell the user of, and why.
    pub(super) fn hear(&mut self, machine: &str, message: &OwnMessage) -> Vec<(AttentionKind, SessionInfo)> {
        let mut told = self.started_to_wait(machine, message);
        if !told.is_empty() {
            let now = now_ms();
            let recent = self.told.entry(machine.to_owned()).or_default();
            recent.retain(|at| now - at < 60_000);
            told.truncate(MAX_PER_MINUTE.saturating_sub(recent.len()));
            recent.extend(told.iter().map(|_| now));
        }
        told
    }

    fn started_to_wait(&mut self, machine: &str, message: &OwnMessage) -> Vec<(AttentionKind, SessionInfo)> {
        if let OwnMessage::Machine(snapshot) = message {
            let before = self.seen.remove(machine);
            let now = self.seen.entry(machine.to_owned()).or_default();
            let mut told = Vec::new();
            for session in &snapshot.sessions {
                match &before {
                    Some(before) => told.extend(see(now, session, before.get(&session.id))),
                    // at the first snapshot, what ended or failed before is old news; what still asks is not
                    None => {
                        let old = Seen { asked: HashSet::new(), turns: session.turns.0, state: session.state.clone(), stopped: false };
                        told.extend(see(now, session, Some(&old)));
                    }
                }
            }
            return told;
        }
        let Some(sessions) = self.seen.get_mut(machine) else { return Vec::new() };
        match message {
            OwnMessage::Session { session } => {
                let before = sessions.remove(&session.id);
                return see(sessions, session, before.as_ref()).into_iter().collect();
            }
            OwnMessage::Forgotten { session_id } => {
                sessions.remove(session_id);
            }
            OwnMessage::Ev { session_id, ev: OfficeEvent::End { stopped, .. }, .. } => {
                if let Some(seen) = sessions.get_mut(session_id) {
                    seen.stopped = *stopped == Some(true);
                }
            }
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn forget(&mut self, machine: &str) {
        self.told.remove(machine);
        self.seen.remove(machine);
    }
}
