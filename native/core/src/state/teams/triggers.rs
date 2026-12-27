//! What the Automates screen shows of a trigger (`src/state/triggers.ts`). The clock and the time zone are given.

use std::cmp::Ordering;

use jiff::tz::TimeZone;
use serde_json::json;

use crate::protocol::{RunEnd, RunOutcome, Script, Session, SessionState, TriggerInput, TriggerKind, TriggerRun, TriggerScript};
use crate::rules::cron::{next_cron_run, parse_cron};
use crate::rules::scripts::DEFAULT_SCRIPT_MINUTES;
use crate::rules::triggers::changed_fields;

/// When a cron trigger starts next: `Some(None)` when its schedule never comes, `None` when it is not a valid cron
/// (or a webhook).
pub fn next_start(kind: &TriggerKind, cron: &str, now: f64, zone: &TimeZone) -> Option<Option<f64>> {
    let cron = parse_cron(cron).filter(|_| *kind == TriggerKind::Cron)?;
    Some(next_cron_run(&cron, now, zone))
}

/// What became of a run: one that started a session is at work, waits for a go, or is over. `Nothing`: its script
/// found nothing to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Queued,
    Seat,
    Script,
    Cancelled,
    Skipped,
    Failed,
    Missed,
    Working,
    Asking,
    Done,
    Nothing,
    Succeeded,
    Errored,
    Limited,
    Capped,
    Unfinished,
}

pub fn run_status(run: &TriggerRun, session: Option<&Session>) -> RunStatus {
    match run.outcome {
        RunOutcome::Skipped if run.times.unwrap_or(0) > 0 => RunStatus::Nothing,
        RunOutcome::Queued => RunStatus::Queued,
        RunOutcome::Seat => RunStatus::Seat,
        RunOutcome::Script => RunStatus::Script,
        RunOutcome::Cancelled => RunStatus::Cancelled,
        RunOutcome::Failed => RunStatus::Failed,
        RunOutcome::Missed => RunStatus::Missed,
        RunOutcome::Started => match session {
            Some(session) if session.state == SessionState::Perm => RunStatus::Asking,
            Some(session) if session.working() => RunStatus::Working,
            _ => match session.and_then(|session| session.run_end.as_ref()).or(run.end.as_ref()) {
                Some(RunEnd::Succeeded) => RunStatus::Succeeded,
                Some(RunEnd::Errored) => RunStatus::Errored,
                Some(RunEnd::Limited) => RunStatus::Limited,
                Some(RunEnd::Capped) => RunStatus::Capped,
                Some(RunEnd::Unfinished) => RunStatus::Unfinished,
                _ => RunStatus::Done,
            },
        },
        // one this window does not know says nothing of the run
        RunOutcome::Skipped | RunOutcome::Other(_) => RunStatus::Skipped,
    }
}

/// The button a run's row ends with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunAction {
    CancelQueued,
    Stop,
    Open,
    Output,
}

/// `cancels`: whether this device may cancel a run.
pub fn run_action(run: &TriggerRun, session: Option<&Session>, cancels: bool) -> Option<RunAction> {
    match run.outcome {
        RunOutcome::Queued if cancels => Some(RunAction::CancelQueued),
        RunOutcome::Script if cancels => Some(RunAction::Stop),
        _ if session.is_some() => Some(RunAction::Open),
        _ => run.script.as_ref().map(|_| RunAction::Output),
    }
}

/// The last `max` firings of one trigger, newest first.
pub fn runs_of<'a>(runs: &'a [TriggerRun], trigger: &str, max: usize) -> Vec<&'a TriggerRun> {
    runs.iter().filter(|run| run.trigger_id == trigger).take(max).collect()
}

/// The choice of what a trigger starts that stands for a script run alone; the others are "" (a session) and pipeline
/// ids.
pub const SCRIPT_ONLY: &str = ":script";

fn new_script() -> TriggerScript {
    TriggerScript { script: Script { minutes: DEFAULT_SCRIPT_MINUTES, ..Script::default() }, ..TriggerScript::default() }
}

fn first_set(folders: [&str; 3]) -> String {
    folders.into_iter().find(|folder| !folder.is_empty()).unwrap_or_default().to_owned()
}

/// The trigger once the user picked what it starts. `folder`: the one to propose where none is set. A script run alone
/// runs in the trigger's folder; picked away from, it stays as the condition of the run, so no command is lost.
pub fn starts_changed(input: &TriggerInput, choice: &str, folder: &str) -> TriggerInput {
    let mut next = input.script.clone().unwrap_or_else(new_script);
    let mut changed = input.clone();
    if choice == SCRIPT_ONLY {
        changed.team = String::new();
        changed.cwd = first_set([&input.cwd, &next.cwd, folder]);
        (next.cwd, next.only, next.give) = (String::new(), true, false);
        changed.script = Some(next);
        return changed;
    }
    next.only = false;
    choice.clone_into(&mut changed.team);
    if choice.is_empty() {
        changed.cwd = first_set([&input.cwd, folder, ""]);
    } else {
        // a pipeline's trigger has no folder to give its condition
        next.cwd = first_set([&next.cwd, &input.cwd, folder]);
    }
    changed.script = input.script.as_ref().map(|_| next);
    changed
}

/// The script of a trigger whose condition is turned on (a new, empty one) or off.
pub fn with_condition(input: &TriggerInput, on: bool, folder: &str) -> Option<TriggerScript> {
    on.then(|| TriggerScript { cwd: if input.team.is_empty() { String::new() } else { first_set([&input.cwd, folder, ""]) }, ..new_script() })
}

/// The folders a trigger is likely to be made for: those of the sessions, then the allowed roots, each once.
/// `compare` sorts them as `localeCompare` does.
pub fn folder_choices(sessions: &[Session], roots: &[String], compare: impl Fn(&String, &String) -> Ordering) -> Vec<String> {
    let used = sessions.iter().filter(|session| session.worktree.is_none() && session.machine.is_none()).map(|session| &session.cwd);
    let mut folders: Vec<String> = used.chain(roots).cloned().collect();
    folders.sort_by(|a, b| compare(a, b).then_with(|| a.cmp(b)));
    folders.dedup();
    folders
}

const NAMED_FIELDS: [&str; 12] = ["name", "cwd", "prompt", "kind", "cron", "permissionMode", "team", "model", "effort", "role", "once", "script"];

/// What a version of a trigger's history differs in from the trigger as it is now: the fields the page names, then the
/// others together as "other".
pub fn version_changes(version: &TriggerInput, current: &TriggerInput) -> Vec<&'static str> {
    let changed = changed_fields(version, current);
    let mut named: Vec<&str> = NAMED_FIELDS.into_iter().filter(|field| changed.contains(field)).collect();
    if changed.len() > named.len() {
        named.push("other");
    }
    named
}

const MCP_SERVER_NAME: &str = "open-space";

/// What another program puts in its MCP configuration to reach Snowkite.
pub fn external_mcp_config(url: &str) -> String {
    format!("{:#}", json!({ "mcpServers": { MCP_SERVER_NAME: { "type": "http", "url": url } } }))
}

/// The same with Claude Code's own command.
pub fn claude_mcp_command(url: &str) -> String {
    format!("claude mcp add --transport http {MCP_SERVER_NAME} {url}")
}

/// A schedule as the page offers it, for those who do not write cron: every 1, 3 or 6 hours, or at a time on some
/// days of the week (0 Sunday to 6 Saturday); anything else stays a cron of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Schedule {
    Hours { every: u8, minute: u8 },
    Days { days: Vec<u8>, hour: u8, minute: u8 },
    Custom,
}

const EVERY_DAY: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];

/// A number of one or two digits, `most` at the most.
fn number(text: &str, most: u8) -> Option<u8> {
    let digits = (1..=2).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit());
    text.parse().ok().filter(|&number| digits && number <= most)
}

/// The days of a cron's day-of-week field ("*", "1-5", "1,3,5", 7 for Sunday too), none when it is something else.
fn days_of(field: &str) -> Option<Vec<u8>> {
    if field == "*" {
        return Some(EVERY_DAY.to_vec());
    }
    let day = |text: &str| number(text, 7).filter(|_| text.len() == 1);
    let mut days = Vec::new();
    for part in field.split(',') {
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        let (from, to) = (day(from)?, day(to)?);
        if to < from {
            return None;
        }
        days.extend((from..=to).map(|day| day % 7));
    }
    days.sort_unstable();
    days.dedup();
    Some(days)
}

/// The five fields of a cron expression.
fn fields(cron: &str) -> Option<[&str; 5]> {
    cron.split_whitespace().collect::<Vec<_>>().try_into().ok()
}

/// The schedule a cron expression is, in the page's terms.
pub fn schedule_of(cron: &str) -> Schedule {
    let read = || {
        let [minute, hour, "*", "*", week] = fields(cron)? else { return None };
        let minute = number(minute, 59)?;
        let every = match hour {
            "*" => Some(1),
            "*/3" => Some(3),
            "*/6" => Some(6),
            _ => None,
        };
        match every.filter(|_| week == "*") {
            Some(every) => Some(Schedule::Hours { every, minute }),
            None => Some(Schedule::Days { days: days_of(week)?, hour: number(hour, 23)?, minute }),
        }
    };
    read().unwrap_or(Schedule::Custom)
}

/// The days in runs of days that follow, the week starting on Monday.
pub fn day_groups(days: &[u8]) -> Vec<Vec<u8>> {
    let set: Vec<u8> = EVERY_DAY.into_iter().filter(|day| days.iter().any(|each| each % 7 == *day)).collect();
    if set.len() == 7 {
        return vec![EVERY_DAY.to_vec()];
    }
    let starts = [1, 2, 3, 4, 5, 6, 0].into_iter().filter(|start| set.contains(start) && !set.contains(&((start + 6) % 7)));
    let group = |start: u8| (0..7).map(|after| (start + after) % 7).take_while(|day| set.contains(day)).collect();
    starts.map(group).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monthly {
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

/// A cron that comes once a month.
pub fn monthly_of(cron: &str) -> Option<Monthly> {
    let [minute, hour, day, "*", "*"] = fields(cron)? else { return None };
    let day = number(day, 31).filter(|&day| day >= 1)?;
    Some(Monthly { day, hour: number(hour, 23)?, minute: number(minute, 59)? })
}

/// The cron expression of a schedule, its days written as ranges where they follow. A custom one has none of its own.
pub fn cron_of(schedule: &Schedule) -> Option<String> {
    match schedule {
        Schedule::Custom => None,
        Schedule::Hours { every: 1, minute } => Some(format!("{minute} * * * *")),
        Schedule::Hours { every, minute } => Some(format!("{minute} */{every} * * *")),
        Schedule::Days { days, hour, minute } => {
            let mut days = days.clone();
            days.sort_unstable();
            days.dedup();
            let ranges: Vec<String> = days
                .chunk_by(|a, b| a + 1 == *b)
                .map(|run| match run {
                    [first, .., last] if run.len() > 2 => format!("{first}-{last}"),
                    _ => run.iter().map(u8::to_string).collect::<Vec<_>>().join(","),
                })
                .collect();
            let week = if days.len() == 7 || days.is_empty() { "*".to_owned() } else { ranges.join(",") };
            Some(format!("{minute} {hour} * * {week}"))
        }
    }
}
