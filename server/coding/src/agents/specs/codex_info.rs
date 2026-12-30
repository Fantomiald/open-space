//! The models and the usage limits Codex wrote on this computer.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::Value;
use shared::types::{Num, WorkerDetails, WorkerLimit, WorkerModel};

use crate::base::environment::Environment;
use crate::base::json::{self, as_array};

const TAIL_BYTES: u64 = 256 * 1024;

/// `os.homedir()`.
pub(super) fn home_dir() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

pub fn codex_home(env: &Environment) -> PathBuf {
    env.get("CODEX_HOME").filter(|home| !home.is_empty()).map_or_else(|| home_dir().join(".codex"), PathBuf::from)
}

/// The models of Codex's cache that it lists, in its order.
pub fn parse_codex_models(text: &str) -> Vec<WorkerModel> {
    let Some(raw) = json::parse(text) else { return Vec::new() };
    let mut listed: Vec<_> = as_array(&raw["models"]).iter().filter(|model| model["visibility"] == "list").filter_map(|model| Some((model, model["slug"].as_str()?))).collect();
    listed.sort_by(|(a, _), (b, _)| a["priority"].as_f64().unwrap_or(0.0).total_cmp(&b["priority"].as_f64().unwrap_or(0.0)));
    listed.into_iter().map(|(model, slug)| WorkerModel { id: slug.to_owned(), name: model["display_name"].as_str().unwrap_or(slug).to_owned() }).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct CodexLimits {
    pub limits: Vec<WorkerLimit>,
    pub plan: Option<String>,
}

/// The last limits written in a session's log.
pub fn parse_codex_limits(text: &str) -> Option<CodexLimits> {
    text.split('\n').rev().filter(|line| line.contains("\"rate_limits\"")).find_map(|line| {
        let written = json::parse(line)?;
        let limits = &written["payload"]["rate_limits"];
        let found = [&limits["primary"], &limits["secondary"]].into_iter().filter_map(limit_of).collect();
        Some(CodexLimits { limits: found, plan: limits["plan_type"].as_str().map(str::to_owned) })
    })
}

/// A window that says its percentage, length and reset; one written `null` counts as 0, as `Number(null)` does.
fn limit_of(window: &Value) -> Option<WorkerLimit> {
    let number = |name: &str| window.get(name).and_then(|value| if value.is_null() { Some(0.0) } else { value.as_f64() });
    let (percent, minutes, resets) = (number("used_percent")?, number("window_minutes")?, number("resets_at")?);
    Some(WorkerLimit { percent: Num(percent.clamp(0.0, 100.0)), window_minutes: Num(minutes), resets_at: Num(resets * 1000.0) })
}

/// The last `.jsonl` by name, `depth` folders down: sessions/<year>/<month>/<day>/.
fn newest(folder: &Path, depth: u8) -> Option<PathBuf> {
    let entries = fs::read_dir(folder).ok()?;
    let mut names: Vec<_> = entries.flatten().map(|entry| entry.file_name()).filter(|name| !name.to_string_lossy().starts_with('.')).collect();
    names.sort();
    names.into_iter().rev().find_map(|name| if depth > 0 { newest(&folder.join(name), depth - 1) } else { name.to_string_lossy().ends_with(".jsonl").then(|| folder.join(name)) })
}

fn tail(file: &Path) -> std::io::Result<String> {
    let mut file = File::open(file)?;
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(TAIL_BYTES)))?;
    let mut bytes = Vec::new();
    file.take(TAIL_BYTES).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// What Codex's folder tells: its models and the limits of its newest session. Nothing there is nothing told.
pub async fn read_codex_details(home: PathBuf) -> WorkerDetails {
    let read = tokio::task::spawn_blocking(move || {
        let models = parse_codex_models(&fs::read_to_string(home.join("models_cache.json")).unwrap_or_default());
        let session = newest(&home.join("sessions"), 3);
        let usage = session.and_then(|session| parse_codex_limits(&tail(&session).unwrap_or_default()));
        let (limits, plan) = usage.map_or_else(Default::default, |usage| (usage.limits, usage.plan));
        WorkerDetails { models, limits, plan: plan.filter(|plan| !plan.is_empty()), options: None, sign_in: None }
    });
    read.await.unwrap_or_else(|_| WorkerDetails { models: Vec::new(), limits: Vec::new(), plan: None, options: None, sign_in: None })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn models() -> String {
        json!({ "models": [
            { "slug": "gpt-reserve", "display_name": "GPT-Reserve", "visibility": "hide", "priority": 1 },
            { "slug": "gpt-5.6-mini", "display_name": "GPT-5.6-Mini", "visibility": "list", "priority": 5 },
            { "slug": "gpt-5.6-luna", "display_name": "GPT-5.6-Luna", "visibility": "list", "priority": 3 },
        ] })
        .to_string()
    }

    fn token_count(primary: Value, secondary: Value) -> String {
        json!({ "type": "event_msg", "payload": { "type": "token_count", "rate_limits": { "primary": primary, "secondary": secondary, "plan_type": "plus" } } }).to_string()
    }

    fn window(percent: f64, minutes: f64, resets: f64) -> Value {
        json!({ "used_percent": percent, "window_minutes": minutes, "resets_at": resets })
    }

    fn limit(percent: f64, minutes: f64, resets: f64) -> WorkerLimit {
        WorkerLimit { percent: Num(percent), window_minutes: Num(minutes), resets_at: Num(resets) }
    }

    /// codex models: only the listed ones, in their order
    #[test]
    fn codex_models_only_the_listed_ones_in_their_order() {
        let model = |id: &str, name: &str| WorkerModel { id: id.into(), name: name.into() };
        assert_eq!(parse_codex_models(&models()), [model("gpt-5.6-luna", "GPT-5.6-Luna"), model("gpt-5.6-mini", "GPT-5.6-Mini")]);
        assert_eq!(parse_codex_models("not json"), []);
        assert_eq!(parse_codex_models(r#"{"models":[{"slug":"a","visibility":"list"}]}"#), [model("a", "a")]);
    }

    /// codex limits: the last ones written, in percent with their reset in ms
    #[test]
    fn codex_limits_the_last_ones_written() {
        let text = [token_count(window(10.0, 300.0, 100.0), Value::Null), r#"{"type":"other"}"#.to_owned(), token_count(window(42.5, 300.0, 200.0), window(7.0, 10080.0, 300.0))]
            .join("\n");
        assert_eq!(parse_codex_limits(&text), Some(CodexLimits { limits: vec![limit(42.5, 300.0, 200_000.0), limit(7.0, 10080.0, 300_000.0)], plan: Some("plus".into()) }));
        assert_eq!(parse_codex_limits(r#"{"type":"other"}"#), None);
        // a limit Codex wrote as null counts as 0, one it left out drops the window
        let unknown = token_count(json!({ "used_percent": 5, "window_minutes": null, "resets_at": null }), json!({ "used_percent": 5, "resets_at": 1 }));
        assert_eq!(parse_codex_limits(&unknown).unwrap().limits, [limit(5.0, 0.0, 0.0)]);
        // a line cut by the tail is passed over
        let cut = format!("{}\n{{\"rate_limits\"", token_count(window(120.0, 300.0, 1.0), Value::Null));
        assert_eq!(parse_codex_limits(&cut).unwrap().limits, [limit(100.0, 300.0, 1000.0)]);
    }

    /// codex details: from the cache and the newest session
    #[tokio::test]
    async fn codex_details_from_the_cache_and_the_newest_session() {
        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join("models_cache.json"), models()).unwrap();
        for (day, percent) in [("15", 90.0), ("16", 3.0)] {
            let folder = home.path().join("sessions").join("2026").join("12").join(day);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("rollout.jsonl"), format!("{}\n", token_count(window(percent, 43200.0, 1.0), Value::Null))).unwrap();
        }
        let details = read_codex_details(home.path().to_path_buf()).await;
        assert_eq!(details.models.len(), 2);
        assert_eq!(details.limits, [limit(3.0, 43200.0, 1000.0)]);
        assert_eq!(details.plan.as_deref(), Some("plus"));
        let missing = read_codex_details(home.path().join("missing")).await;
        assert_eq!(missing, WorkerDetails { models: Vec::new(), limits: Vec::new(), plan: None, options: None, sign_in: None });
    }

    #[tokio::test]
    async fn reads_only_the_end_of_a_long_session() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("sessions/2026/12/16");
        fs::create_dir_all(&folder).unwrap();
        let early = token_count(window(50.0, 300.0, 1.0), Value::Null);
        fs::write(folder.join("rollout.jsonl"), format!("{early}\n{}\n", "é".repeat(200 * 1024))).unwrap();
        assert!(read_codex_details(home.path().to_path_buf()).await.limits.is_empty());
    }

    #[test]
    fn finds_codexs_folder() {
        let named = Environment::from([("CODEX_HOME".to_owned(), "/c".to_owned())]);
        assert_eq!(codex_home(&named), PathBuf::from("/c"));
        let empty = Environment::from([("CODEX_HOME".to_owned(), String::new())]);
        assert_eq!(codex_home(&empty), home_dir().join(".codex"));
    }
}
