//! Words and tones for session states (src/state/labels.ts). One place, so that a screen restyles the tones without
//! touching the logic. The words follow the language chosen ([`crate::words`]); the clock and the time zone are given.

use jiff::civil::Date;
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};

use super::queue::{AttentionKind, is_paused, is_working};
use super::status::Status;
use crate::help::format::{self, Locale, TimeWords};
use crate::protocol::SessionState::{self, Closed, Done, Error, Perm, Starting, Wait, Work};
use crate::protocol::{BackgroundKind, BackgroundTask, Compacting, ContextFill, PermissionMode, Session};
use crate::words::{self, t};

/// Drives the colour of dots, badges and cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// a permission or a question waits
    Ask,
    /// a finished turn to read
    Done,
    Work,
    Error,
    Idle,
}

/// `kind` is the session's attention kind: a finished turn only stands out until the user has seen it.
pub fn tone_of(session: &Session, kind: Option<AttentionKind>) -> Tone {
    match session.state {
        Perm => Tone::Ask,
        Wait if is_paused(session) => Tone::Idle,
        Wait if is_working(session) => Tone::Work,
        Wait if session.turn_failed => Tone::Error,
        Wait if kind == Some(AttentionKind::Finished) => Tone::Done,
        Work | Starting => Tone::Work,
        Error => Tone::Error,
        Wait | Closed | Done | SessionState::Other(_) => Tone::Idle,
    }
}

/// What a session left running on its own, which stops with its process ("1 shell en fond"); empty when nothing.
pub fn background_work(session: &Session) -> Vec<String> {
    let words = &t().session.status;
    let subagents = (!session.subagents.is_empty()).then(|| (words.subagents)(session.subagents.len() as f64));
    let background = session.background.as_deref().map(background_label);
    let scheduled = session.scheduled.filter(|&count| count > 0).map(|count| (words.scheduled)(count as f64));
    [subagents, background, scheduled].into_iter().flatten().collect()
}

/// What runs in the background, worded as Claude Code's footer does: shells, monitors, or tasks when the kinds mix.
pub fn background_label(tasks: &[BackgroundTask]) -> String {
    let words = &t().session.background;
    let all = |kind: BackgroundKind| !tasks.is_empty() && tasks.iter().all(|task| task.kind.as_ref() == Some(&kind));
    let word = if all(BackgroundKind::Shell) {
        words.shells
    } else if all(BackgroundKind::Monitor) {
        words.monitors
    } else {
        words.tasks
    };
    word(tasks.len() as f64)
}

/// The words around a time, in the language shown (`t.common` of the page), for [`format`].
pub struct Words;

impl TimeWords for Words {
    fn seconds(&self, count: u64) -> String {
        (t().common.duration.seconds)(count as f64)
    }
    fn minutes(&self, count: u64) -> String {
        (t().common.duration.minutes)(count as f64)
    }
    fn hours(&self, hours: u64, minutes: &str) -> String {
        (t().common.duration.hours)(hours as f64, minutes)
    }
    fn days(&self, count: u64) -> String {
        (t().common.duration.days)(count as f64)
    }
    fn just_now(&self) -> String {
        t().common.just_now.to_owned()
    }
    fn ago(&self, duration: &str) -> String {
        (t().common.ago)(duration)
    }
    fn since(&self, duration: &str) -> String {
        (t().common.since)(duration)
    }
    fn today(&self) -> String {
        t().common.reset.today.to_owned()
    }
    fn tomorrow(&self) -> String {
        t().common.reset.tomorrow.to_owned()
    }
    fn on_date(&self, day: u8, month: &str) -> String {
        (t().common.reset.on_date)(f64::from(day), month)
    }
    fn at(&self, day: &str, time: &str) -> String {
        (t().common.reset.at)(day, time)
    }
}

/// The locale of the language shown.
pub fn locale() -> Locale {
    if words::language() == "fr" { Locale::Fr } else { Locale::En }
}

fn zoned(at: i64, zone: &TimeZone) -> ZonedDateTime {
    Timestamp::from_millisecond(at).unwrap_or_default().to_zoned_datetime(zone.clone())
}

/// The day a time in milliseconds falls on.
pub(super) fn date_of(at: i64, zone: &TimeZone) -> Date {
    zoned(at, zone).date()
}

/// Until when the usage limit pauses a session: the time alone today, with its day otherwise. Both in milliseconds.
pub fn pause_time(until: i64, now: i64, zone: &TimeZone) -> String {
    if date_of(until, zone) == date_of(now, zone) {
        let then = zoned(until, zone);
        return format!("{:02}:{:02}", then.hour(), then.minute());
    }
    format::reset_label(&Words, locale(), zone, until, now)
}

pub fn pause_label(until: i64, now: i64, zone: &TimeZone) -> String {
    (t().session.status.paused_until)(&pause_time(until, now, zone))
}

/// The models offered for a session: the alias Claude Code takes, and its name ('' : Claude Code's default).
pub fn models() -> [(&'static str, &'static str); 5] {
    [("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku"), ("fable", "Fable"), ("", t().session.models.default)]
}

/// A permission mode in a word or two (`short`, for a chip), or in a sentence.
pub fn mode_label(mode: PermissionMode, short: bool) -> &'static str {
    let modes = &t().session.modes;
    let found = if short { modes.short.get(mode.as_str()) } else { modes.long.get(mode.as_str()) };
    found.unwrap_or_default()
}

pub fn state_label(session: &Session, kind: Option<AttentionKind>) -> &str {
    state_words(session, kind).unwrap_or_else(|| session.state.as_str())
}

/// The same from the dictionary alone: none for a state this window does not know.
pub(super) fn state_words(session: &Session, kind: Option<AttentionKind>) -> Option<&'static str> {
    let words = &t().session.states;
    if session.state == Wait && session.turn_failed && !is_working(session) {
        return Some(words.failed);
    }
    if let Some(kind) = kind {
        return Some(match kind {
            AttentionKind::Permission => words.attention.permission,
            AttentionKind::Question => words.attention.question,
            AttentionKind::Finished => words.attention.finished,
            AttentionKind::Error => words.attention.error,
        });
    }
    match session.compacting {
        Some(Compacting::Auto) => return Some(words.compacting.auto),
        Some(Compacting::Manual) => return Some(words.compacting.manual),
        Some(Compacting::Other(_)) | None => {}
    }
    if is_paused(session) {
        return Some(words.paused);
    }
    Some(match session.state {
        Starting => words.starting,
        Work => words.work,
        Wait if is_working(session) => words.work,
        Wait => words.wait,
        Closed => words.closed,
        Done => words.done,
        Error => words.error,
        Perm => words.attention.permission,
        SessionState::Other(_) => return None,
    })
}

/// A state in the words of the session list, for what speaks for several sessions at once.
pub fn status_label(status: Status) -> &'static str {
    let words = &t().session.states;
    match status {
        Status::Permission => words.attention.permission,
        Status::Question => words.attention.question,
        Status::Finished => words.attention.finished,
        Status::Error => words.attention.error,
        Status::Working => words.work,
        Status::Compacting => words.compacting.manual,
        Status::Paused => words.paused,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextLevel {
    Calm,
    Rising,
    High,
}

/// How full a session's context is, as its meter shows it: calm, filling (half the window, or 200k tokens in a very
/// large one: answers get less sharp in a long context, and every message reads it all again, which eats the usage
/// limits), nearly full (three quarters). None before the first answer told it.
pub fn context_level(context: Option<&ContextFill>) -> Option<ContextLevel> {
    let context = context.filter(|context| context.max > 0)?;
    let share = context.used as f64 / context.max as f64;
    Some(if share >= 0.75 {
        ContextLevel::High
    } else if share >= 0.5 || context.used >= 200_000 {
        ContextLevel::Rising
    } else {
        ContextLevel::Calm
    })
}

/// True while it runs a turn (every session can still receive a message that makes it work: a stopped one is resumed).
pub fn is_running(session: &Session) -> bool {
    matches!(session.state, Starting | Work | Perm)
}

/// The tools of Snowkite's own server the user is asked about, by the names Claude Code gives them (shared/triggers.ts).
const SWITCH_BROWSER_TOOL: &str = "mcp__open-space__switch_browser";
const KEEP_SIGNED_IN_TOOL: &str = "mcp__open-space__keep_signed_in";
const WITH_APPROVAL_TOOL: &str = "mcp__open-space__with_approval";
const USE_MAC_APPS_TOOL: &str = "mcp__open-space__use_mac_apps";
const CONNECT_TOOL_TOOL: &str = "mcp__open-space__connect_tool";

/// A permission's title: the tool's name, in words for Snowkite's own.
pub fn permission_title(tool: &str) -> &str {
    let words = &t().composer.permission;
    match tool {
        SWITCH_BROWSER_TOOL => words.switch_browser,
        KEEP_SIGNED_IN_TOOL => words.keep_signed_in,
        WITH_APPROVAL_TOOL => words.with_approval,
        USE_MAC_APPS_TOOL => words.use_mac_apps,
        CONNECT_TOOL_TOOL => words.connect_tool,
        _ => tool,
    }
}
