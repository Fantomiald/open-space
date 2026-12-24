//! server/workers/quota.ts: the usage windows of ACP's quota notification.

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
