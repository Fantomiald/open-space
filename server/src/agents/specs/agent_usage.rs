//! server/agent-usage.ts: OFFICE_DIR/agent-usage.json, the turns Atrium saw end on a session run on another agent than
//! Claude Code, by hour (shared/agent-usage.ts), kept 90 days. Only sessions run through Atrium are here, by design.

use std::path::PathBuf;

use serde_json::{Value, json};
use shared::accounts::usage::{add_agent_turn, keep_recent};
use shared::types::{AgentBucket, AgentTurn, Num};

use crate::base::json::{self, as_array};
use crate::base::stored_file::{read_stored_json, write_whole};

const VERSION: f64 = 1.0;

/// The buckets of a file's text; a damaged or foreign file gives none, a damaged entry is left out.
pub fn parse_agent_buckets(text: &str) -> Vec<AgentBucket> {
    let raw = json::parse(text).unwrap_or_default();
    if raw["version"].as_f64() != Some(VERSION) {
        return Vec::new();
    }
    let bucket = |entry: &Value| {
        let word = |name: &str| entry[name].as_str().unwrap_or_default().to_owned();
        let number = |name: &str| entry[name].as_f64().unwrap_or(0.0);
        let (provider, hour, turns) = (word("provider"), number("hour"), number("turns"));
        if provider.is_empty() || hour == 0.0 || turns < 1.0 {
            return None;
        }
        let told = |name| Some(number(name)).filter(|value| *value > 0.0).map(Num);
        Some(AgentBucket { hour: Num(hour), provider, model: word("model"), project: word("project"), turns: Num(turns), tokens: told("tokens"), cost_usd: told("costUsd") })
    };
    as_array(&raw["buckets"]).iter().filter_map(bucket).collect()
}

pub struct AgentUsage {
    buckets: Vec<AgentBucket>,
    file: PathBuf,
    log: Box<dyn Fn(&str)>,
    /// epoch ms
    now: Box<dyn Fn() -> i64>,
}

impl AgentUsage {
    pub fn new(file: PathBuf, log: Box<dyn Fn(&str)>, now: Box<dyn Fn() -> i64>) -> Self {
        // none yet, or unreadable and moved aside: start empty
        let written = read_stored_json(&file, Value::is_object, |message| log(message)).map(|raw| parse_agent_buckets(&json::stringify(&raw))).unwrap_or_default();
        let buckets = keep_recent(&written, now() as f64);
        Self { buckets, file, log, now }
    }

    /// The buckets of the last 90 days.
    pub fn all(&self) -> Vec<AgentBucket> {
        keep_recent(&self.buckets, (self.now)() as f64)
    }

    pub fn record(&mut self, turn: &AgentTurn) {
        self.buckets = add_agent_turn(&self.all(), turn);
        let saved = json!({ "version": VERSION, "buckets": self.buckets });
        if let Err(error) = write_whole(&self.file, &json::stringify(&saved)) {
            (self.log)(&format!("agent usage not saved: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use shared::accounts::usage::HOUR_MS;

    use std::fs;
    use std::path::Path;

    use super::*;

    const HOUR: i64 = HOUR_MS as i64;
    /// Date.UTC(2026, 11, 10, 12)
    const NOW: i64 = 1_796_904_000_000;

    fn usage(file: &Path, now: i64) -> AgentUsage {
        AgentUsage::new(file.to_path_buf(), Box::new(|_| {}), Box::new(move || now))
    }

    fn turn(at: i64, provider: &str, model: &str, project: &str, cost: Option<f64>) -> AgentTurn {
        AgentTurn { at: Num(at as f64), provider: provider.into(), model: model.into(), project: project.into(), tokens: None, cost_usd: cost.map(Num) }
    }

    fn bucket(provider: &str, model: &str, project: &str, turns: f64, cost: Option<f64>) -> AgentBucket {
        let hour = Num((NOW / HOUR * HOUR) as f64);
        AgentBucket { hour, provider: provider.into(), model: model.into(), project: project.into(), turns: Num(turns), tokens: None, cost_usd: cost.map(Num) }
    }

    /// keeps what it recorded across a restart, in a file only its owner reads
    #[test]
    fn keeps_what_it_recorded_across_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("agent-usage.json");
        let mut first = usage(&file, NOW);
        first.record(&turn(NOW, "codex", "m1", "/work/app", Some(0.5)));
        first.record(&turn(NOW, "codex", "m1", "/work/app", None));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(usage(&file, NOW).all(), [bucket("codex", "m1", "/work/app", 2.0, Some(0.5))]);
        let hour = NOW / HOUR * HOUR;
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            format!(r#"{{"version":1,"buckets":[{{"hour":{hour},"provider":"codex","model":"m1","project":"/work/app","turns":2,"costUsd":0.5}}]}}"#)
        );
    }

    /// drops what is older than 90 days at load and when recording
    #[test]
    fn drops_what_is_older_than_90_days() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("agent-usage.json");
        let then = NOW - 120 * 24 * HOUR;
        usage(&file, then).record(&turn(then, "codex", "", "", None));
        let mut later = usage(&file, NOW);
        assert_eq!(later.all(), []);
        later.record(&turn(NOW, "gemini", "", "", None));
        let saved: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved["buckets"].as_array().unwrap().len(), 1);
    }

    /// starts empty from a missing or damaged file, and skips a damaged entry
    #[test]
    fn starts_empty_from_a_missing_or_damaged_file() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(usage(&folder.path().join("none.json"), NOW).all(), []);
        let damaged = folder.path().join("bad.json");
        fs::write(&damaged, "{ not json").unwrap();
        assert_eq!(usage(&damaged, NOW).all(), []);
        let text = json!({ "version": 1, "buckets": [{ "hour": NOW, "provider": "codex", "turns": 1 }, { "hour": "x" }, 7] }).to_string();
        assert_eq!(parse_agent_buckets(&text), [AgentBucket { hour: Num(NOW as f64), ..bucket("codex", "", "", 1.0, None) }]);
        assert_eq!(parse_agent_buckets(r#"{"version":9,"buckets":[]}"#), []);
    }

    #[test]
    fn says_when_it_cannot_save() {
        let folder = tempfile::tempdir().unwrap();
        let blocked = folder.path().join("a-file");
        let said = Rc::new(RefCell::new(Vec::new()));
        let hear = said.clone();
        let mut usage = AgentUsage::new(blocked.join("agent-usage.json"), Box::new(move |message| hear.borrow_mut().push(message.to_owned())), Box::new(|| NOW));
        fs::write(&blocked, "").unwrap();
        usage.record(&turn(NOW, "codex", "", "", None));
        assert_eq!(usage.all().len(), 1);
        assert!(said.borrow()[0].starts_with("agent usage not saved: "), "{said:?}");
    }
}
