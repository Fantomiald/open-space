//! The usage windows of the agents besides Claude (agent-usage.ts).

use std::collections::{BTreeMap, HashSet};

use super::agents::agent_name;
use crate::protocol::{Preferences, WorkerCli, WorkerDetails, WorkerLimit};
use crate::rules::js;
use crate::rules::providers::is_built_in;
use crate::words::t;

const FIVE_HOURS: f64 = 300.0;
const WEEK: f64 = 10_080.0;
const DAY: f64 = 1440.0;

/// A window of Claude's by the key the server names it with, else that key with spaces (`quotaWindowName`).
pub fn quota_window_name(name: &str) -> String {
    t().common.quota.windows.get(name).map_or_else(|| name.replace('_', " "), str::to_owned)
}

/// A window named from its length: the words Claude's windows use when it matches (5 hours, 7 days), else its hours or days.
pub fn limit_window_name(minutes: f64) -> String {
    let words = &t().common.quota;
    if minutes == FIVE_HOURS {
        quota_window_name("five_hour")
    } else if minutes == WEEK {
        quota_window_name("seven_day")
    } else if minutes % DAY == 0.0 {
        (words.days)(minutes / DAY)
    } else if minutes >= 60.0 {
        (words.hours)(js::round(minutes / 60.0))
    } else {
        (words.minutes)(minutes)
    }
}

/// The same, short, for a ring's label: "5 h", "7 d".
pub fn limit_window_short(minutes: f64) -> String {
    let words = &t().focus;
    if minutes == FIVE_HOURS {
        words.quota_short.five_hour.to_owned()
    } else if minutes == WEEK {
        words.quota_short.seven_day.to_owned()
    } else if minutes % DAY == 0.0 {
        (words.quota_short_days)(minutes / DAY)
    } else if minutes >= 60.0 {
        (words.quota_short_hours)(js::round(minutes / 60.0))
    } else {
        (words.quota_short_minutes)(minutes)
    }
}

/// The windows as they are now: one whose reset has passed is empty until fresh numbers come.
pub fn live_limits(limits: &[WorkerLimit], now: f64) -> Vec<WorkerLimit> {
    limits.iter().map(|limit| if limit.resets_at <= now { WorkerLimit { percent: 0.0, ..limit.clone() } } else { limit.clone() }).collect()
}

/// The agents that have usage windows to show, the built-in ones first.
pub fn agents_with_limits(details: &BTreeMap<String, WorkerDetails>) -> Vec<WorkerCli> {
    let mut found: Vec<WorkerCli> = details.iter().filter(|(_, details)| !details.limits.is_empty()).map(|(cli, _)| cli.clone()).collect();
    found.sort_by_key(|cli| !is_built_in(cli));
    found
}

/// The agents that get a ring in the header: with windows, and either a session runs on them or they are the default agent.
pub fn agents_in_use<'a>(details: &BTreeMap<String, WorkerDetails>, sessions: impl IntoIterator<Item = Option<&'a str>>, default: Option<&'a str>) -> Vec<WorkerCli> {
    let used: HashSet<&str> = sessions.into_iter().chain([default]).flatten().collect();
    agents_with_limits(details).into_iter().filter(|cli| used.contains(cli.as_str())).collect()
}

/// The window a ring shows for an agent: the shortest, the one that runs out first.
pub fn shortest_limit(limits: &[WorkerLimit]) -> Option<&WorkerLimit> {
    limits.iter().reduce(|least, limit| if limit.window_minutes < least.window_minutes { limit } else { least })
}

pub fn agent_title(cli: &str, details: Option<&WorkerDetails>, preferences: &Preferences) -> String {
    (t().common.quota.agent)(&agent_name(cli, preferences), details.and_then(|details| details.plan.as_deref()))
}
