//! The usage windows of ACP's quota notification.

use std::sync::LazyLock;

use fancy_regex::Regex;
use jiff::Timestamp;
use serde_json::Value;
use shared::types::{Num, WorkerLimit};

use crate::base::json::as_array;

/// "PT5H" -> 300, "P7D" -> 10080, "PT90M" -> 90; None for anything else (a month has no fixed length).
pub fn iso_minutes(duration: &Value) -> Option<f64> {
    static DURATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^P(?:([0-9]+)D)?(?:T(?:([0-9]+)H)?(?:([0-9]+)M)?)?$").expect("a fixed pattern"));
    let found = DURATION.captures(duration.as_str()?).ok().flatten()?;
    let part = |at| found.get(at).and_then(|digits| digits.as_str().parse::<f64>().ok()).unwrap_or(0.0);
    let minutes = part(1) * 1440.0 + part(2) * 60.0 + part(3);
    (minutes > 0.0).then_some(minutes)
}

/// The usage windows of ACP's quota notification (`quota/status_update`, answer of `quota/status`): the meters of the
/// agent's plan pool (the first pool that has windows) that say a percentage, a window length and a reset.
pub fn limits_of_quota(params: &Value) -> Vec<WorkerLimit> {
    let limit = |meter: &Value| {
        let percent = meter["usedPercent"].as_f64()?;
        let minutes = iso_minutes(&meter["window"])?;
        // ponytail: a date with its offset, as codex-acp writes it (toISOString); Date.parse also took one without
        let reset = meter["resetsAt"].as_str()?.parse::<Timestamp>().ok()?.as_millisecond();
        Some(WorkerLimit { percent: Num(percent.clamp(0.0, 100.0)), window_minutes: Num(minutes), resets_at: Num(reset as f64) })
    };
    let pool = |pool: &Value| as_array(&pool["meters"]).iter().filter_map(limit).collect::<Vec<_>>();
    as_array(&params["pools"]).iter().map(pool).find(|found| !found.is_empty()).unwrap_or_default()
}

/// How long a window named by its period lasts, in minutes; a month has no fixed length, thirty days stand for it.
fn period_minutes(period: &str) -> Option<f64> {
    let period = period.trim_start_matches("BILLING_PERIOD_TYPE_").to_ascii_lowercase();
    match period.as_str() {
        "five_hour" | "5h" | "five-hour" => Some(300.0),
        "daily" => Some(1440.0),
        "weekly" => Some(10_080.0),
        "monthly" => Some(43_200.0),
        _ => None,
    }
}

fn milliseconds(date: &Value) -> Option<f64> {
    Some(date.as_str()?.parse::<Timestamp>().ok()?.as_millisecond() as f64)
}

/// What Grok answers of its plan: `_x.ai/account/usage`, or `_x.ai/billing` before 2.0. Neither is documented: what is not
/// as seen says nothing.
pub fn limits_of_grok(answer: &Value) -> Vec<WorkerLimit> {
    let billing = &answer["config"];
    let (percent, period, reset) = if billing.is_object() {
        let period = &billing["currentPeriod"];
        (&billing["creditUsagePercent"], &period["type"], milliseconds(&period["end"]))
    } else {
        (&answer["usedPercent"], &answer["period"], answer["resetsAtMs"].as_f64())
    };
    let limit = || Some(WorkerLimit { percent: Num(percent.as_f64()?.clamp(0.0, 100.0)), window_minutes: Num(period_minutes(period.as_str()?)?), resets_at: Num(reset?) });
    limit().into_iter().collect()
}

/// The windows `agy usage --json` prints (seen with 1.6.5), the fullest of each length: its groups of models have their own.
pub fn limits_of_antigravity(printed: &str) -> Vec<WorkerLimit> {
    let said = crate::base::json::parse(printed).unwrap_or_default();
    let mut limits: Vec<WorkerLimit> = Vec::new();
    for bucket in as_array(&said["command"]["data"]["groups"]).iter().flat_map(|group| as_array(&group["buckets"])) {
        let read = || {
            let left = bucket["remaining_fraction"].as_f64()?;
            let percent = ((1.0 - left) * 100.0).clamp(0.0, 100.0);
            Some(WorkerLimit { percent: Num(percent), window_minutes: Num(period_minutes(bucket["window"].as_str()?)?), resets_at: Num(milliseconds(&bucket["reset_time"])?) })
        };
        let Some(limit) = read() else { continue };
        match limits.iter_mut().find(|known| known.window_minutes == limit.window_minutes) {
            Some(known) if known.percent.0 < limit.percent.0 => *known = limit,
            Some(_) => {}
            None => limits.push(limit),
        }
    }
    limits.sort_by(|a, b| a.window_minutes.0.total_cmp(&b.window_minutes.0));
    limits
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn at(date: &str) -> f64 {
        date.parse::<Timestamp>().unwrap().as_millisecond() as f64
    }

    /// reads the percentage, length and reset of the plan pool the way codex-acp words them
    #[test]
    fn reads_the_plan_pool_as_codex_acp_words_it() {
        let limits = limits_of_quota(&json!({ "pools": [
            { "poolId": "codex", "meters": [
                { "meterId": "primary", "usedPercent": 37, "window": "PT5H", "resetsAt": "2026-12-18T15:00:00.000Z" },
                { "meterId": "secondary", "usedPercent": 120, "window": "P7D", "resetsAt": "2026-12-22T15:00:00.000Z" },
            ] },
            { "poolId": "credits", "meters": [{ "meterId": "balance", "unit": "credits", "remaining": 4 }] },
        ] }));
        let limit = |percent: f64, minutes: f64, date: &str| WorkerLimit { percent: Num(percent), window_minutes: Num(minutes), resets_at: Num(at(date)) };
        assert_eq!(limits, [limit(37.0, 300.0, "2026-12-18T15:00:00.000Z"), limit(100.0, 10080.0, "2026-12-22T15:00:00.000Z")]);
    }

    /// skips a pool with no window and anything malformed
    #[test]
    fn skips_what_has_no_window_or_is_malformed() {
        assert_eq!(limits_of_quota(&json!({ "pools": [{ "poolId": "credits", "meters": [{ "meterId": "spend_cap", "window": "P1M", "used": 1 }] }] })), []);
        assert_eq!(limits_of_quota(&Value::Null), []);
        assert_eq!(limits_of_quota(&json!({ "pools": "x" })), []);
        assert_eq!(
            limits_of_quota(
                &json!({ "pools": [7, { "meters": "x" }, { "meters": [{ "usedPercent": "3", "window": "PT5H", "resetsAt": "2026-12-18T15:00:00Z" }, { "usedPercent": 3, "window": "PT5H", "resetsAt": "soon" }] }] })
            ),
            []
        );
    }

    #[test]
    fn reads_what_grok_says_before_and_since_its_second_version() {
        let limit = |percent: f64, reset: f64| [WorkerLimit { percent: Num(percent), window_minutes: Num(10_080.0), resets_at: Num(reset) }];
        assert_eq!(
            limits_of_grok(&json!({ "kind": "planUsage", "plan": "Premium", "period": "weekly", "usedPercent": 71.5, "resetsAtMs": 1_796_866_885_564.0 })),
            limit(71.5, 1_796_866_885_564.0)
        );
        let billing = json!({ "config": { "creditUsagePercent": 12, "currentPeriod": { "type": "BILLING_PERIOD_TYPE_WEEKLY", "end": "2026-12-18T15:00:00Z" } } });
        assert_eq!(limits_of_grok(&billing), limit(12.0, at("2026-12-18T15:00:00Z")));
        for unknown in
            [json!({}), json!(null), json!({ "config": {} }), json!({ "usedPercent": 3, "period": "yearly", "resetsAtMs": 1 }), json!({ "usedPercent": 3, "period": "weekly" })]
        {
            assert_eq!(limits_of_grok(&unknown), []);
        }
    }

    #[test]
    fn reads_the_fullest_window_of_antigravity() {
        let bucket = |left: f64, window: &str| json!({ "id": "x", "name": "Limit", "window": window, "remaining_fraction": left, "reset_time": "2027-01-06T03:58:34Z" });
        let printed = json!({ "status": "SUCCESS", "command": { "name": "usage", "data": { "groups": [
            { "name": "A", "buckets": [bucket(1.0, "weekly"), bucket(0.75, "5h")] }, { "name": "B", "buckets": [bucket(0.5, "weekly"), bucket(0.1, "someday"), json!({ "window": "weekly" })] },
        ] } } });
        let limit = |percent: f64, minutes: f64| WorkerLimit { percent: Num(percent), window_minutes: Num(minutes), resets_at: Num(at("2027-01-06T03:58:34Z")) };
        assert_eq!(limits_of_antigravity(&printed.to_string()), [limit(25.0, 300.0), limit(50.0, 10_080.0)]);
        assert_eq!(limits_of_antigravity("Error: not signed in"), []);
        assert_eq!(limits_of_antigravity("{}"), []);
    }

    /// measures ISO durations in minutes
    #[test]
    fn measures_iso_durations_in_minutes() {
        for (duration, minutes) in
            [("PT5H", Some(300.0)), ("P7D", Some(10080.0)), ("PT90M", Some(90.0)), ("P1DT2H3M", Some(1563.0)), ("P1M", None), ("PT0M", None), ("P", None), ("PT5H\n", None)]
        {
            assert_eq!(iso_minutes(&json!(duration)), minutes, "{duration}");
        }
        assert_eq!(iso_minutes(&json!(5)), None);
    }
}
