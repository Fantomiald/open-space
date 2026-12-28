//! The sessions at a glance, for the native app's Live Activity and widget once it is closed
//! (glance_sender.rs). Pure functions. It goes through Apple in clear, like the app's notifications: it says no more than
//! they do, at the detail level of the settings (Preferences.pushDetail).

use std::sync::LazyLock;

use fancy_regex::Regex;
use jiff::{Timestamp, tz::TimeZone};
use shared::lists::{
    js::{SPACES, trim},
    plain_formats::without_formats,
    session_names::display_name,
};
use shared::types::{FocusTone, Glance, GlanceFocus, GlanceLine, GlanceTone, Num, PushDetail, SessionInfo, SessionState};

use super::web::shown_detail;
use crate::{i18n::st, sessions::activity::cut};

const MAX_LINES: usize = 4;
const NAME: usize = 60;
const LINE: usize = 80;

fn one_line(text: &str) -> String {
    cut(trim(text).split('\n').next().unwrap_or_default(), LINE)
}

/// The first line of an agent's message, without its Markdown marks.
fn first_words(text: &str) -> String {
    // `^` as JavaScript reads it with its `m` flag: at the start, or after any of its ends of line
    static MARKS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"\*\*|`+|(?<![^\r\n\u{{2028}}\u{{2029}}])[{SPACES}]*(?:#{{1,6}}|[-*])[{SPACES}]+")).expect("a pattern of this code"));
    one_line(&MARKS.replace_all(&without_formats(text), ""))
}

fn paused(session: &SessionInfo) -> bool {
    session.state == SessionState::Wait && session.paused_until.is_some()
}

fn unread(session: &SessionInfo) -> bool {
    session.unread || session.quiet_from.unwrap_or(session.last_seq).0 > session.seen_seq.map_or(0.0, |seen| seen.0)
}

fn broke(session: &SessionInfo) -> bool {
    (session.state == SessionState::Error || (session.state == SessionState::Wait && session.turn_failed)) && unread(session)
}

fn asks(session: &SessionInfo) -> bool {
    !session.permissions.is_empty()
}

fn works(session: &SessionInfo) -> bool {
    let left_running = !session.subagents.is_empty() || session.background.as_ref().is_some_and(|tasks| !tasks.is_empty());
    matches!(session.state, SessionState::Work | SessionState::Starting) || (session.state == SessionState::Wait && !paused(session) && left_running)
}

fn working_since(session: &SessionInfo) -> f64 {
    session.busy_since.unwrap_or(session.state_since).0
}

fn name_of(session: &SessionInfo) -> String {
    cut(display_name(&session.name, session.title.as_deref()), NAME)
}

fn duration(ms: f64) -> String {
    let minutes = (ms / 60_000.0).floor().max(0.0) as u64;
    if minutes < 60 { format!("{minutes} min") } else { format!("{} h {:02}", minutes / 60, minutes % 60) }
}

fn clock(at: f64, zone: &TimeZone) -> String {
    let date = Timestamp::from_millisecond(at as i64).unwrap_or_default().to_zoned_datetime(zone.clone());
    format!("{:02}:{:02}", date.hour(), date.minute())
}

/// What a session asks, in two parts: the kind or the tool, and at full detail the question or the command.
fn asked(session: &SessionInfo, detail: &PushDetail) -> (String, String) {
    let full = *detail == PushDetail::Full;
    let Some(prompt) = session.permissions.first() else { return Default::default() };
    match prompt.questions.as_ref().and_then(|questions| questions.first()).filter(|question| !question.question.is_empty()) {
        Some(question) => ("Question".to_owned(), if full { one_line(&question.question) } else { String::new() }),
        None if !full => (st().push.permission.to_owned(), String::new()),
        None => (prompt.tool.clone(), one_line(shown_detail(prompt))),
    }
}

fn line_of(session: &SessionInfo, detail: &PushDetail, now: i64, zone: &TimeZone) -> GlanceLine {
    let full = *detail == PushDetail::Full;
    let (line, tone, time) = if asks(session) {
        let (what, text) = asked(session, detail);
        (if text.is_empty() { what } else { text }, GlanceTone::Permission, clock(session.state_since.0, zone))
    } else if broke(session) {
        let error = if full { one_line(session.error.as_deref().unwrap_or_default()) } else { String::new() };
        (error, GlanceTone::Error, clock(session.state_since.0, zone))
    } else {
        let said = if full { first_words(&session.last_message) } else { String::new() };
        (said, GlanceTone::Work, duration(now as f64 - working_since(session)))
    };
    GlanceLine { id: session.id.clone(), name: name_of(session), line, tone, time }
}

/// Nothing of the sessions: only that one waits, or that some work.
fn discreet_focus(asking: usize, working: usize) -> Option<GlanceFocus> {
    let focus = |what: &str, tone| GlanceFocus { name: "Snowkite".to_owned(), what: what.to_owned(), detail: String::new(), tone };
    if asking > 0 {
        return Some(focus(st().push.discreet, FocusTone::Permission));
    }
    (working > 0).then(|| focus("", FocusTone::Work))
}

/// The sessions at a glance: those that need the user first, the oldest request first, then those at work, the longest
/// first.
pub fn glance_of(all: &[SessionInfo], detail: &PushDetail, now: i64, zone: &TimeZone) -> Glance {
    let open: Vec<&SessionInfo> = all.iter().filter(|session| session.state != SessionState::Closed && !session.hidden).collect();
    let those = |keep: &dyn Fn(&SessionInfo) -> bool| open.iter().copied().filter(|session| keep(session)).collect::<Vec<_>>();
    let mut asking = those(&asks);
    asking.sort_by(|a, b| a.state_since.0.total_cmp(&b.state_since.0));
    let mut broken = those(&|session| !asks(session) && broke(session));
    broken.sort_by(|a, b| b.state_since.0.total_cmp(&a.state_since.0));
    let mut working = those(&|session| !asks(session) && !broke(session) && works(session));
    working.sort_by(|a, b| working_since(a).total_cmp(&working_since(b)));
    let count = |count: usize| Num(count as f64);
    let glance =
        |lines, focus| Glance { waiting: count(asking.len() + broken.len()), asking: count(asking.len()), working: count(working.len()), lines, focus, at: Num(now as f64) };
    if *detail == PushDetail::Discreet {
        return glance(Vec::new(), discreet_focus(asking.len(), working.len()));
    }
    let lines = asking.iter().chain(&broken).chain(&working).take(MAX_LINES).map(|session| line_of(session, detail, now, zone)).collect();
    let focus = if let Some(first) = asking.first() {
        let (what, text) = asked(first, detail);
        Some(GlanceFocus { name: name_of(first), what, detail: text, tone: FocusTone::Permission })
    } else {
        working.first().map(|busiest| GlanceFocus { name: name_of(busiest), what: String::new(), detail: line_of(busiest, detail, now, zone).line, tone: FocusTone::Work })
    };
    glance(lines, focus)
}

/// What the Live Activity shows of it, without the time: the same text means nothing to send.
pub fn activity_key(glance: &Glance) -> String {
    serde_json::to_string(&(glance.waiting, glance.working, &glance.focus)).expect("a glance is JSON")
}

/// What the widget is worth waking the phone for: who waits and who works, not what they say nor for how long.
pub fn widget_key(glance: &Glance) -> String {
    let lines: Vec<_> = glance.lines.iter().map(|line| (&line.id, &line.name, &line.tone)).collect();
    serde_json::to_string(&(glance.waiting, glance.working, lines)).expect("a glance is JSON")
}
