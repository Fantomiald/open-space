//! create_session, the accounts and the agents.

use std::rc::Rc;

use serde_json::{Value, json};

use super::*;
use crate::mcp::server::SessionAgent;
use crate::sessions::session::Hold;

fn agent(cli: &str, name: &str, refusal: Option<&str>, models: &[(&str, &str)], model: &str) -> SessionAgent {
    SessionAgent {
        cli: serde_json::from_value(json!(cli)).unwrap(),
        name: name.into(),
        refusal: refusal.map(str::to_owned),
        models: models.iter().map(|(id, name)| serde_json::from_value(json!({ "id": id, "name": name })).unwrap()).collect(),
        model: model.into(),
        efforts: None,
    }
}

fn with_agents(api: &FakeApi) {
    *api.session_agents.borrow_mut() = vec![
        agent("codex", "Codex", None, &[("gpt-6-astra", "6 Astra"), ("gpt-6.3-astra", "6.3 Astra")], "gpt-6-astra"),
        agent("gemini", "Gemini", Some("gemini is signed out."), &[], ""),
        agent("opencode", "OpenCode", None, &[], ""),
        agent("acp-goose", "Goose", None, &[], ""),
    ];
}

/// One calling session, `careful`, in the mode `manual` unless `extra` says otherwise; the settings' mode is auto.
fn spawning(extra: Value) -> (Rc<FakeApi>, McpServer) {
    let mut caller = json!({ "id": "careful", "name": "Max", "state": "work", "permissionMode": "manual" });
    caller.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    let (api, server) = among(vec![caller]);
    with_agents(&api);
    api.preferences.borrow_mut().permission_mode = "auto".into();
    (api, server)
}

fn careful() -> Caller {
    session_of("careful")
}

async fn start(server: &McpServer, caller: &Caller, args: Value) -> (String, bool) {
    let mut given = json!({ "prompt": "Go", "cwd": "/work/app" });
    given.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
    tool(server, caller, "create_session", given).await
}

async fn started(server: &McpServer, caller: &Caller, args: Value) -> Value {
    let (text, error) = start(server, caller, args).await;
    assert!(!error, "{text}");
    parsed(&text)
}

/// The notes of an answer, and whether one holds every word.
fn note(made: &Value, at: usize, words: &[&str]) {
    let note = made["notes"][at].as_str().unwrap_or_else(|| panic!("no note {at}: {made}"));
    assert!(words.iter().all(|word| note.contains(word)), "{note}");
}

fn modes(api: &FakeApi) -> Vec<Option<String>> {
    api.started.borrow().iter().map(|options| options.permission_mode.clone()).collect()
}

/// starts a session that closes when done from an automation's run, hidden if its trigger says so, and kept from another session
#[tokio::test]
async fn says_what_becomes_of_what_a_run_starts() {
    let (api, server) = among(vec![
        json!({ "id": "run1", "name": "Run", "state": "work", "trigger": { "id": "abcdef1234", "name": "Night" } }),
        json!({ "id": "agent1", "name": "Zoé", "state": "work", "team": { "runId": "teamrun1", "teamId": "t1", "name": "P", "member": "m1" } }),
        json!({ "id": "mine", "name": "Max", "state": "work" }),
    ]);
    api.triggers.borrow_mut().push(fake::trigger(json!({ "id": "abcdef1234", "name": "Night", "spawned": "hide" })));
    api.team_runs.borrow_mut().push(fake::run(json!({ "id": "teamrun1", "spawned": "keep" })));
    for (caller, prompt) in [(session_of("run1"), "Make the tasks"), (session_of("agent1"), "Look it up"), (session_of("mine"), "Side task"), (EXTERNAL, "From the bot")] {
        ok(&server, &caller, "create_session", json!({ "prompt": prompt, "cwd": "/work/app" })).await;
    }
    let spawned: Vec<(Option<String>, Option<String>)> =
        api.started.borrow().iter().map(|options| (options.spawned_by.clone(), options.afterwards.as_ref().map(|policy| policy.as_str().to_owned()))).collect();
    let by = |id: &str, after: &str| (Some(id.to_owned()), Some(after.to_owned()));
    assert_eq!(spawned, [by("run1", "hide"), by("agent1", "keep"), by("mine", "keep"), (None, None)]);
}

/// never starts a session above the calling session's mode, and says when it lowered it
#[tokio::test]
async fn never_starts_above_the_callers_mode() {
    let (api, server) = spawning(json!({}));
    let lowered = started(&server, &careful(), json!({ "permissionMode": "auto" })).await;
    assert_eq!(lowered["permissionMode"], "manual");
    note(&lowered, 0, &["manual", "auto"]);
    started(&server, &careful(), json!({})).await;
    assert_eq!(started(&server, &careful(), json!({ "permissionMode": "plan" })).await.get("notes"), None);
    let some = |mode: &str| Some(mode.to_owned());
    assert_eq!(modes(&api), [some("manual"), some("manual"), some("plan")]);
    started(&server, &EXTERNAL, json!({ "provider": "opencode", "permissionMode": "auto" })).await;
    let options = api.started.borrow()[3].clone();
    assert_eq!((options.permission_mode, options.provider.map(|cli| cli.to_string())), (some("auto"), some("opencode")));
}

/// starts a session on the agent another one names, by id or name, with its model
#[tokio::test]
async fn starts_on_the_agent_named() {
    let (api, server) = spawning(json!({ "permissionMode": "auto" }));
    let codex = started(&server, &careful(), json!({ "provider": "Codex", "model": "6.3 astra" })).await;
    assert_eq!(
        (&codex["provider"], &codex["model"], &codex["permissionMode"], codex.get("account"), codex.get("notes")),
        (&json!("codex"), &json!("gpt-6.3-astra"), &json!("auto"), None, None)
    );
    assert_eq!(started(&server, &careful(), json!({ "provider": "claude", "model": "opus" })).await["provider"], "claude");
    let asked: Vec<(Option<String>, Option<String>, Option<String>)> =
        api.started.borrow().iter().map(|options| (options.provider.as_ref().map(ToString::to_string), options.model.clone(), options.spawned_by.clone())).collect();
    let some = |words: &str| Some(words.to_owned());
    assert_eq!(asked, [(some("codex"), some("gpt-6.3-astra"), some("careful")), (None, some("opus"), some("careful"))]);
}

/// without an agent named, starts on the user's default, but what names something of Claude's stays on Claude while it is here
#[tokio::test]
async fn starts_on_the_default_agent() {
    let on = async |args: Value, caller: Value, claude: bool| {
        let (api, server) = spawning(caller);
        *api.usual_agent.borrow_mut() = Some("codex".to_owned());
        api.claude_gone.set(!claude);
        started(&server, &careful(), args).await["provider"].as_str().unwrap().to_owned()
    };
    assert_eq!(on(json!({}), json!({}), true).await, "codex");
    assert_eq!(on(json!({ "model": "gpt-6.3-astra" }), json!({}), true).await, "codex");
    assert_eq!(on(json!({ "model": "opus" }), json!({}), true).await, "claude");
    assert_eq!(on(json!({ "model": "opus" }), json!({}), false).await, "codex", "Claude is not here");
    let (api, server) = spawning(json!({}));
    *api.usual_agent.borrow_mut() = Some("codex".to_owned());
    api.claude_gone.set(true);
    let (text, error) = start(&server, &careful(), json!({ "resumeId": "abc" })).await;
    assert!(error && text.contains("resumeId"), "a conversation of Claude goes to no other agent: {text}");
    let run = json!({ "trigger": { "id": "abcdef1234", "name": "Night" } });
    assert_eq!(on(json!({}), run, true).await, "claude", "a run starts on its own agent");
}

/// starts nothing on an agent that is unknown, not ready, or asked to resume a Claude conversation, and says who is ready
#[tokio::test]
async fn starts_nothing_on_an_agent_that_cannot() {
    for from in [careful(), EXTERNAL] {
        let (api, server) = spawning(json!({}));
        for (args, why) in [
            (json!({ "provider": "cursor" }), vec!["cursor", "claude, codex"]),
            (json!({ "provider": "gemini" }), vec!["gemini is signed out", "claude, codex"]),
            (json!({ "provider": "codex", "resumeId": "abc" }), vec!["resumeId"]),
            (json!({ "provider": 7 }), vec!["7"]),
        ] {
            let (text, error) = start(&server, &from, args.clone()).await;
            assert!(error && why.iter().all(|word| text.contains(word)), "{args}: {text}");
        }
        assert!(api.started.borrow().is_empty());
    }
}

/// falls back on the default model, never silently, and names what an agent does not take
#[tokio::test]
async fn falls_back_with_a_note() {
    let (api, server) = spawning(json!({ "permissionMode": "auto" }));
    let unknown = started(&server, &careful(), json!({ "provider": "codex", "model": "opus", "account": "perso", "effort": "high", "remote": true })).await;
    assert_eq!(unknown["model"], "gpt-6-astra", "its default");
    note(&unknown, 0, &["opus", "gpt-6-astra", "gpt-6.3-astra"]);
    note(&unknown, 1, &["account, effort, remote"]);
    let unchecked = started(&server, &careful(), json!({ "provider": "opencode", "model": "x/y" })).await;
    assert_eq!(unchecked["model"], "x/y");
    note(&unchecked, 0, &["x/y"]);
    let claude = started(&server, &careful(), json!({ "model": "gpt-6" })).await;
    assert_eq!(claude["model"], "default");
    note(&claude, 0, &["gpt-6"]);
    assert_eq!(started(&server, &careful(), json!({ "model": "claude-opus-5-6" })).await.get("notes"), None);
    let asked: Vec<(Option<String>, Option<String>)> = api.started.borrow().iter().map(|options| (options.model.clone(), options.account.clone())).collect();
    assert_eq!(asked, [(None, None), (Some("x/y".into()), None), (None, None), (Some("claude-opus-5-6".into()), None)]);
}

/// gives an agent no mode in which it would do more than its caller
#[tokio::test]
async fn gives_an_agent_no_more_than_its_caller() {
    let given = async |mode: &str, provider: &str| {
        let (_, server) = spawning(json!({ "permissionMode": mode }));
        started(&server, &careful(), json!({ "provider": provider, "permissionMode": "auto" })).await["permissionMode"].as_str().unwrap().to_owned()
    };
    for (provider, wanted) in
        [("codex", ["plan", "manual", "manual", "auto"]), ("opencode", ["plan", "manual", "acceptEdits", "auto"]), ("Goose", ["plan", "manual", "manual", "manual"])]
    {
        for (mode, expected) in ["plan", "manual", "acceptEdits", "auto"].into_iter().zip(wanted) {
            assert_eq!(given(mode, provider).await, expected, "{provider} from {mode}");
        }
    }
    let (_, server) = spawning(json!({ "permissionMode": "auto" }));
    let goose = started(&server, &careful(), json!({ "provider": "acp-goose" })).await;
    assert!(goose["notes"].as_array().unwrap().iter().any(|note| note.as_str().unwrap().contains("Goose")), "{goose}");
}

/// keeps the agent closed to a chat, a run, a pipeline's agent and every session they started, claude included
#[tokio::test]
async fn keeps_the_agents_closed_to_automation() {
    for extra in
        [json!({ "trigger": { "id": "abcdef1234", "name": "Night" } }), json!({ "team": { "runId": "r", "teamId": "t", "name": "P", "member": "m1" } }), json!({ "fromRun": true })]
    {
        let (api, server) = spawning(extra.clone());
        for provider in ["codex", "claude"] {
            assert_eq!(start(&server, &careful(), json!({ "provider": provider })).await.0, said().session_provider_from_page, "{extra}");
        }
        assert!(api.started.borrow().is_empty(), "{extra}");
        start(&server, &careful(), json!({})).await;
        assert!(api.started.borrow()[0].from_run, "{extra}: what it starts stays closed too");
        assert!(!ok(&server, &careful(), "list_accounts", json!({})).await.contains("codex"), "{extra}");
    }
    let (api, server) = spawning(json!({}));
    assert_eq!(start(&server, &bot(), json!({ "provider": "codex" })).await.0, said().session_provider_from_page);
    assert!(api.started.borrow().is_empty());
    start(&server, &careful(), json!({})).await;
    assert!(!api.started.borrow()[0].from_run);
}

/// lists the agents after the accounts, ready or why not, with their models
#[tokio::test]
async fn lists_the_agents_after_the_accounts() {
    let (_, server) = spawning(json!({}));
    let listed = answer(&server, &careful(), "list_accounts", json!({})).await;
    let agents: Vec<&Value> = listed.as_array().unwrap().iter().filter(|each| each["kind"] == "agent").collect();
    assert_eq!(*agents[0], json!({ "kind": "agent", "id": "codex", "name": "Codex", "ready": true, "defaultModel": "gpt-6-astra", "models": ["gpt-6-astra", "gpt-6.3-astra"] }));
    assert_eq!(*agents[1], json!({ "kind": "agent", "id": "gemini", "name": "Gemini", "ready": false, "why": "gemini is signed out." }));
    assert_eq!(*agents[2], json!({ "kind": "agent", "id": "opencode", "name": "OpenCode", "ready": true, "defaultModel": null, "models": [] }));
    assert!(!ok(&server, &bot(), "list_accounts", json!({})).await.contains("codex"));
}

/// starts sessions, adds agents to the library, lists the crew and roles
#[tokio::test]
async fn starts_a_session_from_outside() {
    let (api, server) = made();
    ok(&server, &EXTERNAL, "create_session", json!({ "prompt": "Hello", "remote": true })).await;
    assert_eq!(api.started.borrow()[0], crate::mcp::server::StartOptions { prompt: "Hello".into(), remote: true, ..Default::default() });
}

/// files a new session in a section, tags it, and passes its effort, isolation and conversation
#[tokio::test]
async fn files_and_tags_a_new_session() {
    let (api, server) = made();
    ok(&server, &session_of("s5"), "move_to_section", json!({ "section": "À MEP", "create": true })).await;
    refused(&server, &EXTERNAL, "create_session", json!({ "prompt": "Go", "cwd": "/work/app", "section": "Nulle part" })).await;
    assert!(api.started.borrow().is_empty());
    assert_eq!(refused(&server, &EXTERNAL, "create_session", json!({ "prompt": "Go", "cwd": "/work/app", "effort": "huge" })).await, said().bad_effort);
    let args = json!({ "prompt": "Go", "cwd": "/work/app", "section": "a mep", "tags": ["qa", "pdf, x"], "effort": "high", "isolate": true, "resumeId": "11111111-2222-4333-8444-555555555555" });
    let made = answer(&server, &EXTERNAL, "create_session", args).await;
    assert_eq!((&made["tags"], &made["section"]), (&json!(["qa", "pdf x"]), &json!("À MEP")));
    let sections = api.preferences.borrow().list_sections.clone().unwrap();
    assert_eq!(sections.placed.get("s9"), Some(&sections.sections[0].id));
    assert_eq!(done(&api).iter().filter(|line| line.starts_with("tags")).collect::<Vec<_>>(), ["tags s9 qa|pdf x"]);
    let options = api.started.borrow()[0].clone();
    assert_eq!(
        (options.effort.map(|effort| effort.as_str().to_owned()), options.isolate, options.resume_id),
        (Some("high".into()), true, Some("11111111-2222-4333-8444-555555555555".into()))
    );
}

/// lists them, the default one and their usage
#[tokio::test]
async fn lists_the_accounts() {
    let (_, server) = made();
    let listed = answer(&server, &bot(), "list_accounts", json!({})).await;
    let rows: Vec<(&Value, &Value, &Value)> = listed.as_array().unwrap().iter().map(|each| (&each["id"], &each["default"], &each["signedIn"])).collect();
    assert_eq!(rows, [(&json!("main"), &json!(true), &json!(true)), (&json!("perso"), &json!(false), &json!(true)), (&json!("pote"), &json!(false), &json!(false))]);
    assert_eq!(listed[0]["fiveHourUsage"], "42 %");
    assert_eq!(listed[0]["weekUsage"], Value::Null);
    assert_eq!(listed[0]["email"], "julien@example.com");
}

/// gives the week of a plan without five hours (Max Ultra)
#[tokio::test]
async fn gives_the_week_without_five_hours() {
    let (api, server) = made();
    api.accounts.borrow_mut().list[0].quota =
        Some(serde_json::from_value(json!({ "fiveHour": null, "resetsAt": null, "windows": [{ "name": "seven_day", "utilization": 0.04, "resetsAt": null }] })).unwrap());
    let listed = answer(&server, &bot(), "list_accounts", json!({})).await;
    assert_eq!((&listed[0]["fiveHourUsage"], &listed[0]["weekUsage"]), (&Value::Null, &json!("4 %")));
}

/// starts a session on the account named by its name or email, and only a signed-in one
#[tokio::test]
async fn starts_on_the_account_named() {
    let (api, server) = made();
    let on = async |account: &str| tool(&server, &EXTERNAL, "create_session", json!({ "prompt": "Hi", "cwd": "/work/app", "account": account })).await;
    assert_eq!(parsed(&on("perso").await.0)["account"], "perso");
    on("JULIEN@example.com").await;
    ok(&server, &EXTERNAL, "create_session", json!({ "prompt": "Hi", "cwd": "/work/app" })).await;
    let accounts: Vec<Option<String>> = api.started.borrow().iter().map(|options| options.account.clone()).collect();
    assert_eq!(accounts, [Some("perso".into()), Some(String::new()), None]);
    let (text, error) = on("Pote").await;
    assert!(error && text.contains("not signed in"), "{text}");
    let (text, _) = on("Boulot").await;
    assert!(text.contains("No such account") && text.contains("Perso (perso@example.com)"), "{text}");
    assert_eq!(api.started.borrow().len(), 3);
}

/// moves a session to another account, its own from a session
#[tokio::test]
async fn moves_a_session_to_another_account() {
    let (api, server) = made();
    ok(&server, &bot(), "switch_account", json!({ "sessionId": "s5", "account": "Perso" })).await;
    refused(&server, &bot(), "switch_account", json!({ "sessionId": "nope", "account": "Perso" })).await;
    ok(&server, &session_of("s5"), "switch_account", json!({ "account": "main" })).await;
    assert_eq!(done(&api), ["account s5 perso", "account s5 "]);
}

/// says what a switch waits for
#[tokio::test]
async fn says_what_a_switch_waits_for() {
    let (api, server) = made();
    let args = json!({ "sessionId": "s5", "account": "Perso" });
    let text = ok(&server, &bot(), "switch_account", args.clone()).await;
    assert!(text.ends_with("the next message starts on it"), "{text}");
    *api.account_waits.borrow_mut() = Some(Hold::Background);
    let text = ok(&server, &bot(), "switch_account", args).await;
    assert!(text.contains("waits for its background work"), "{text}");
}

/// lets a session switch only itself or a session it started
#[tokio::test]
async fn switches_only_its_own_sessions() {
    let (api, server) = among(vec![json!({ "id": "s1" }), json!({ "id": "child", "spawnedBy": "s1" }), json!({ "id": "stranger" })]);
    assert_eq!(refused(&server, &s1(), "switch_account", json!({ "sessionId": "stranger", "account": "Perso" })).await, said().not_yours);
    ok(&server, &s1(), "switch_account", json!({ "sessionId": "child", "account": "Perso" })).await;
    ok(&server, &s1(), "switch_account", json!({ "account": "Perso" })).await;
    ok(&server, &bot(), "switch_account", json!({ "sessionId": "stranger", "account": "Perso" })).await;
    assert_eq!(done(&api), ["account child perso", "account s1 perso", "account stranger perso"]);
}

/// refuses a run's new session once the shared places are taken, not one of a session the user opened
#[tokio::test]
async fn keeps_the_last_places_for_the_user() {
    let (api, server) = among(vec![
        json!({ "id": "mine", "permissionMode": "auto" }),
        json!({ "id": "run1", "trigger": { "id": "abcdef1234", "name": "Night" } }),
        json!({ "id": "agent1", "team": { "runId": "teamrun1", "teamId": "t1", "name": "P", "member": "m1" } }),
        json!({ "id": "child", "fromRun": true }),
    ]);
    api.place_free.set(false);
    let args = json!({ "prompt": "Go", "cwd": "/work/app" });
    for id in ["run1", "agent1", "child"] {
        assert_eq!(refused(&server, &session_of(id), "create_session", args.clone()).await, (said().no_place_for_run)(2.0), "{id}");
    }
    assert!(api.started.borrow().is_empty());
    for caller in [session_of("mine"), EXTERNAL] {
        ok(&server, &caller, "create_session", args.clone()).await;
    }
    api.place_free.set(true);
    ok(&server, &session_of("run1"), "create_session", args).await;
    assert_eq!(api.started.borrow().len(), 3);
}
