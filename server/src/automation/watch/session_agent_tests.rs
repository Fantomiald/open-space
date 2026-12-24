use serde_json::{Value, json};
use shared::types::{AccountInfo, PermissionMode, WorkerCli};

use super::session_agent::{ModelPick, SessionAgent, agent_model_pick, claude_model_pick, find_session_agent, from_automation, listed_models, mode_note, ready_agents};
use super::test_session;
use crate::i18n::st;

fn agent(cli: &str, name: &str, refusal: Option<&str>, models: &[(&str, &str)]) -> SessionAgent {
    let models = models.iter().map(|(id, name)| serde_json::from_value(json!({ "id": id, "name": name })).unwrap()).collect();
    SessionAgent { cli: WorkerCli::from(cli), name: name.to_owned(), refusal: refusal.map(str::to_owned), models, model: "own".to_owned(), efforts: None }
}

fn account(changes: Value) -> AccountInfo {
    let mut account = json!({ "id": "a", "name": "Work", "quota": null, "loggedIn": true });
    for (key, value) in changes.as_object().unwrap() {
        account[key] = value.clone();
    }
    serde_json::from_value(account).unwrap()
}

#[test]
fn finds_an_agent_by_its_id_or_name_and_says_who_is_ready() {
    let agents = [agent("codex", "Codex", None, &[]), agent("opencode", "OpenCode", Some("not signed in"), &[])];
    assert_eq!(ready_agents(&agents), ["claude", "codex"]);
    assert_eq!(find_session_agent(&agents, " Claude Code "), Ok(None));
    assert_eq!(find_session_agent(&agents, "CODEX").unwrap().unwrap().cli.as_str(), "codex");
    // one that cannot start is still found: its caller says why
    assert_eq!(find_session_agent(&agents, "opencode").unwrap().unwrap().cli.as_str(), "opencode");
    assert_eq!(find_session_agent(&agents, "cursor"), Err((st().triggers.mcp.unknown_agent)("cursor", &["claude".to_owned(), "codex".to_owned()])));
    // two agents of one name: the name picks neither
    let twins = [agent("custom:one", "Mine", None, &[]), agent("custom:two", "Mine", None, &[])];
    assert!(find_session_agent(&twins, "mine").is_err());
    assert!(find_session_agent(&twins, "custom:two").is_ok());
}

#[test]
fn keeps_a_model_the_agent_offers_and_says_when_it_does_not() {
    let codex = agent("codex", "Codex", None, &[("gpt-5", "GPT 5")]);
    assert_eq!(agent_model_pick(&codex, ""), ModelPick::default());
    assert_eq!(agent_model_pick(&codex, "gpt 5"), ModelPick { model: Some("gpt-5".to_owned()), note: None });
    let fallback = (st().triggers.mcp.agent_model_fallback)("Codex", "gpt-9", "own", &["gpt-5".to_owned()]);
    assert_eq!(agent_model_pick(&codex, "gpt-9"), ModelPick { model: None, note: Some(fallback) });
    // its list not known yet: kept as asked, unless it is no model's name
    let unknown = agent("codex", "Codex", None, &[]);
    let unchecked = (st().triggers.mcp.agent_model_unchecked)("Codex", "gpt-9");
    assert_eq!(agent_model_pick(&unknown, "gpt-9"), ModelPick { model: Some("gpt-9".to_owned()), note: Some(unchecked) });
    assert_eq!(agent_model_pick(&unknown, "not a model").model, None);
    let many: Vec<(String, String)> = (0..40).map(|at| (format!("m{at}"), format!("M{at}"))).collect();
    let pairs: Vec<(&str, &str)> = many.iter().map(|(id, name)| (id.as_str(), name.as_str())).collect();
    assert_eq!(listed_models(&agent("codex", "Codex", None, &pairs).models).len(), 30);
}

#[test]
fn takes_an_alias_a_listed_or_a_claude_model_else_the_default() {
    let known = ["claude-sonnet-4-5".to_owned()];
    let picked = |asked: &str, account: Option<&AccountInfo>| claude_model_pick(asked, &known, account);
    let kept = |model: &str| ModelPick { model: Some(model.to_owned()), note: None };
    assert_eq!(picked("", None), ModelPick::default());
    assert_eq!(picked("CLAUDE-SONNET-4-5", None), kept("claude-sonnet-4-5"));
    assert_eq!(picked("Opus[1m]", None), kept("Opus[1m]"));
    assert_eq!(picked("eu.anthropic.Claude-x", None), kept("eu.anthropic.Claude-x"));
    assert_eq!(picked("gpt-5", None), ModelPick { model: None, note: Some((st().triggers.mcp.claude_model_fallback)("gpt-5", &known)) });
    // an API account's service has its own names
    let api = account(json!({ "api": { "provider": "openrouter", "url": "", "region": "", "budget": 0, "models": { "opus": "big/One", "sonnet": "", "haiku": "" } } }));
    assert_eq!(picked("big/one", Some(&api)), kept("big/One"));
    let unchecked = (st().triggers.mcp.agent_model_unchecked)("Work", "other/two");
    assert_eq!(picked("other/two", Some(&api)), ModelPick { model: Some("other/two".to_owned()), note: Some(unchecked) });
}

#[test]
fn knows_what_comes_from_an_automaton_or_a_pipeline() {
    assert!(!from_automation(None));
    assert!(!from_automation(Some(&test_session(json!({})))));
    assert!(from_automation(Some(&test_session(json!({ "fromRun": true })))));
    assert!(from_automation(Some(&test_session(json!({ "trigger": { "id": "t", "name": "T" } })))));
    assert!(from_automation(Some(&test_session(json!({ "team": { "runId": "r", "teamId": "t", "name": "P", "member": "m" } })))));
}

#[test]
fn says_when_the_mode_given_is_not_the_one_asked() {
    assert_eq!(mode_note("", &PermissionMode::Manual), None);
    assert_eq!(mode_note("manual", &PermissionMode::Manual), None);
    assert_eq!(mode_note("auto", &PermissionMode::Manual), Some((st().triggers.mcp.mode_lowered)("auto", "manual")));
}
