//! The "your turn" queue: which sessions wait for the user, in which order, and why (src/state/queue.ts). A finished
//! turn (or an error) only waits for the user until they have seen it: `Seen` holds, for each session, the last event
//! shown to them ([`crate::state::store::Store::seen`]).

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::protocol::SessionState::{Closed, Done, Error, Perm, Starting, Wait, Work};
use crate::protocol::{LimitQuestion, Preferences, Quota, Session, WorkerSignIn};
use crate::rules::providers::{self, Provider};

pub use crate::rules::session_names::display_name;

/// Last event sequence number the user has seen, by session id.
pub type Seen = BTreeMap<String, u64>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AttentionKind {
    Permission,
    Question,
    Finished,
    Error,
}

impl AttentionKind {
    /// Permissions and questions first (the session is blocked), then finished turns, then errors.
    pub fn rank(self) -> u8 {
        match self {
            Self::Permission | Self::Question => 0,
            Self::Finished => 1,
            Self::Error => 2,
        }
    }
}

/// The usage limit stopped it: it resumes on its own, nothing for the user to read meanwhile.
pub fn is_paused(session: &Session) -> bool {
    session.state == Wait && session.paused_until.is_some()
}

/// At work: its turn running, or between turns while sub-agents or commands it sent off in the background still work,
/// or the limit pauses it.
pub fn is_working(session: &Session) -> bool {
    matches!(session.state, Work | Starting) || (session.state == Wait && (!session.subagents.is_empty() || session.background.is_some() || is_paused(session)))
}

/// The reason a session needs the user. A question is an AskUserQuestion call waiting for its answers, or keys asked by
/// os-secret.
pub fn attention_kind(session: &Session, seen: &Seen) -> Option<AttentionKind> {
    let asked = session.permissions.first();
    if session.state == Perm || asked.is_some() {
        let question = asked.is_some_and(|asked| asked.questions.is_some() || asked.secrets.is_some());
        return Some(if question { AttentionKind::Question } else { AttentionKind::Permission });
    }
    // what came after `quiet_from` was Snowkite compacting the conversation on its own: nothing new to read
    let unseen = session.unread || session.quiet_from.unwrap_or(session.last_seq) > seen.get(&session.id).copied().unwrap_or(0);
    match session.state {
        Error if unseen => Some(AttentionKind::Error),
        Wait if session.turns > 0 && !is_paused(session) && unseen => Some(if session.turn_failed { AttentionKind::Error } else { AttentionKind::Finished }),
        _ => None,
    }
}

/// Whether marking it as unread would make it wait for the user again.
pub fn can_mark_unread(session: &Session, seen: &Seen) -> bool {
    if is_working(session) || attention_kind(session, seen).is_some() {
        return false;
    }
    let marked = Session { unread: true, ..session.clone() };
    attention_kind(&marked, seen).is_some_and(|kind| concerns_user(&AttentionItem { session: &marked, kind }))
}

#[derive(Debug, Clone, Copy)]
pub struct AttentionItem<'a> {
    pub session: &'a Session,
    pub kind: AttentionKind,
}

/// The one waiting the longest comes first in each group.
pub fn attention_queue<'a>(sessions: impl IntoIterator<Item = &'a Session>, seen: &Seen) -> Vec<AttentionItem<'a>> {
    let mut queue: Vec<_> = sessions.into_iter().filter_map(|session| attention_kind(session, seen).map(|kind| AttentionItem { session, kind })).collect();
    queue.sort_by(|a, b| a.kind.rank().cmp(&b.kind.rank()).then_with(|| a.session.state_since.total_cmp(&b.session.state_since)));
    queue
}

/// Since when, as the latest come first: the start of its turn while it works, its last change of state otherwise.
pub fn since(session: &Session) -> f64 {
    if is_working(session) { session.busy_since.unwrap_or(session.state_since) } else { session.state_since }
}

/// The latest first.
pub fn by_latest(a: &Session, b: &Session) -> Ordering {
    since(b).total_cmp(&since(a))
}

/// Sessions that are not in the queue: running, ready (new, or finished and seen), or stopped (seen errors included).
#[derive(Debug, Default)]
pub struct SessionGroups<'a> {
    pub working: Vec<&'a Session>,
    pub idle: Vec<&'a Session>,
    pub stopped: Vec<&'a Session>,
}

pub fn other_sessions<'a>(sessions: impl IntoIterator<Item = &'a Session>, seen: &Seen) -> SessionGroups<'a> {
    let mut rest: Vec<&Session> = sessions.into_iter().filter(|session| attention_kind(session, seen).is_none()).collect();
    rest.sort_by(|a, b| b.state_since.total_cmp(&a.state_since));
    let mut groups = SessionGroups::default();
    for session in rest {
        if is_working(session) {
            groups.working.push(session);
        } else if session.state == Wait {
            groups.idle.push(session);
        } else if matches!(session.state, Closed | Done | Error) {
            groups.stopped.push(session);
        }
    }
    groups
}

/// Whether it calls the user: an agent of a pipeline ending its turn does not, its lead does.
pub fn concerns_user(item: &AttentionItem) -> bool {
    !(item.kind == AttentionKind::Finished && item.session.team.as_ref().is_some_and(|team| team.member != "lead"))
}

/// Sessions that just started needing the user (for notifications), errors and those marked as unread left out.
pub fn newly_waiting<'a>(before: &[Session], after: impl IntoIterator<Item = &'a Session>, seen: &Seen) -> Vec<AttentionItem<'a>> {
    let before: HashMap<&str, &Session> = before.iter().map(|session| (session.id.as_str(), session)).collect();
    let mut waiting = attention_queue(after, seen);
    waiting.retain(|item| {
        let marked = item.kind == AttentionKind::Finished && item.session.unread;
        !marked && item.kind != AttentionKind::Error && before.get(item.session.id.as_str()).is_none_or(|previous| attention_kind(previous, seen) != Some(item.kind))
    });
    waiting
}

pub fn tab_title(count: usize, base: &str) -> String {
    if count > 0 { format!("({count}) {base}") } else { base.to_owned() }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionsSignal {
    Ask,
    Error,
    Finished,
    Working,
}

pub fn sessions_signal(queue: &[AttentionItem], working: bool) -> Option<SessionsSignal> {
    let has = |wanted: AttentionKind| queue.iter().any(|item| item.kind == wanted);
    if has(AttentionKind::Question) || has(AttentionKind::Permission) {
        Some(SessionsSignal::Ask)
    } else if has(AttentionKind::Error) {
        Some(SessionsSignal::Error)
    } else if has(AttentionKind::Finished) {
        Some(SessionsSignal::Finished)
    } else {
        working.then_some(SessionsSignal::Working)
    }
}

#[derive(Debug)]
pub struct LimitQuestionLine<'a> {
    pub question: &'a LimitQuestion,
    pub sessions: Vec<&'a Session>,
}

/// The open questions of the usage limits, each one line of "your turn" with the sessions it still holds.
pub fn limit_question_lines<'a>(questions: &'a [LimitQuestion], sessions: &'a [Session]) -> Vec<LimitQuestionLine<'a>> {
    questions
        .iter()
        .filter(|question| question.answer.as_deref().is_none_or(str::is_empty))
        .filter_map(|question| {
            let asked: HashSet<&str> = question.sessions.iter().map(String::as_str).collect();
            let held: Vec<&Session> = sessions.iter().filter(|session| asked.contains(session.id.as_str())).collect();
            (!held.is_empty()).then_some(LimitQuestionLine { question, sessions: held })
        })
        .collect()
}

/// Whether sessions may use an agent; an added one no longer in the settings is off (`agentOn`, shared/protocol.ts).
pub fn agent_on(cli: &str, preferences: &Preferences) -> bool {
    match cli {
        "codex" => preferences.codex_worker != Some(false),
        "gemini" => preferences.gemini_worker != Some(false),
        "kimi" => preferences.kimi_worker != Some(false),
        "opencode" => preferences.opencode_worker != Some(false),
        _ => providers::added_agent(preferences.agents.as_deref().unwrap_or_default(), cli).is_some_and(|agent| agent.on),
    }
}

pub struct Relays<'a> {
    pub preferences: &'a Preferences,
    /// the agents signed in
    pub status: &'a BTreeMap<String, WorkerSignIn>,
    pub limited: &'a [String],
    /// Claude can take the session back
    pub claude: bool,
    pub from: &'a str,
}

/// Who can take over from an agent at its limit, first one first: on, signed in, and not at a limit of its own.
pub fn relays_at_limit(relays: &Relays) -> Vec<Provider> {
    let preferences = relays.preferences;
    let agents = preferences.agents.as_deref().unwrap_or_default();
    let order = providers::provider_order(agents, preferences.provider_fallback_order.as_deref().unwrap_or_default());
    let mut order = providers::relay_order(&order, preferences.default_provider.as_deref().unwrap_or("claude"));
    let free =
        |each: &Provider| relays.status.get(each) == Some(&WorkerSignIn::Ready) && agent_on(each, preferences) && !relays.limited.contains(each) && !relay_off(each, preferences);
    order.retain(|each| each != relays.from && if each == "claude" { relays.claude } else { free(each) });
    order
}

/// Whether the user switched it off: it never takes over, and is not offered at a limit.
pub fn relay_off(relay: &str, preferences: &Preferences) -> bool {
    preferences.relays_off.as_ref().is_some_and(|off| off.iter().any(|each| each == relay))
}

/// Whether Claude could take a session back now: installed, past the reset the session left it for, and its account not
/// full. `now` in milliseconds.
pub fn claude_can_resume(found: bool, quota: Option<&Quota>, back_at: Option<f64>, now: i64) -> bool {
    if !found || back_at.is_some_and(|at| at > now as f64) {
        return false;
    }
    let Some(quota) = quota else { return true };
    let full = |utilization: f64, resets_at: Option<f64>| utilization >= 1.0 && !crate::help::format::has_reset(resets_at.map(|at| at as i64), now);
    !quota.five_hour.is_some_and(|used| full(used, quota.resets_at)) && !quota.windows.iter().any(|window| full(window.utilization, window.resets_at))
}
