//! list_triggers, create_trigger, update_trigger, delete_trigger and run_trigger.

use serde_json::json;
use shared::types::{PermissionMode, TriggerAuthor};

use super::*;

fn user_rules() -> String {
    std::env::home_dir().unwrap().join(".claude").join("CLAUDE.md").to_string_lossy().into_owned()
}

/// lets only the external program choose what becomes of the sessions a trigger or a pipeline starts
#[tokio::test]
async fn lets_only_the_external_program_choose_what_becomes_of_spawned_sessions() {
    let (_, server) = made();
    let hiding = json!({ "name": "Night", "prompt": "Go", "kind": "cron", "cwd": "/work/app", "spawned": "hide" });
    assert!(refused(&server, &s1(), "create_trigger", hiding.clone()).await.contains("Snowkite"), "a session would hide from the user what its runs start");
    refused(&server, &s1(), "create_pipeline", json!({ "name": "P", "lead": { "name": "Nora" }, "spawned": "keep" })).await;
    ok(&server, &EXTERNAL, "create_trigger", hiding).await;
}

/// lets a session set what a trigger's runs start without, since it only takes away
#[tokio::test]
async fn lets_a_session_set_what_runs_start_without() {
    let (api, server) = made();
    let restrict = json!({ "plugins": ["*"], "mcpServers": ["github"], "claudeMd": ["/tmp/work/CLAUDE.md"], "skills": ["deploy"], "autoMemoryOff": true });
    ok(&server, &s1(), "create_trigger", json!({ "name": "Lean", "prompt": "Go", "kind": "cron", "restrict": restrict })).await;
    assert_eq!(json!(trigger_of(&api, TRIGGER).input.restrict), restrict);
    ok(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "restrict": { "mcpServers": [] } })).await;
    let mut kept = restrict.clone();
    kept["mcpServers"] = json!([]);
    assert_eq!(json!(trigger_of(&api, TRIGGER).input.restrict), kept, "only the keys given change");
    let listed = parsed(&ok(&server, &s1(), "list_triggers", json!({ "ids": [TRIGGER] })).await);
    assert_eq!(listed[0]["restrict"]["plugins"][0], "*");
    let own = refused(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "restrict": { "mcpServers": ["open-space"] } })).await;
    assert!(own.contains("Snowkite"), "never a server Snowkite gives its sessions: {own}");
    // a key it does not know is refused, not ignored
    refused(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "restrict": { "plugin": ["x@y"] } })).await;
}

/// keeps the user's own CLAUDE.md files in a session's triggers, and lets the external program leave them out
#[tokio::test]
async fn keeps_the_users_own_claude_md_in_a_sessions_triggers() {
    let (api, server) = made();
    let rules = std::env::home_dir().unwrap().join(".claude").join("rules").join("git.md").to_string_lossy().into_owned();
    let around = std::env::home_dir().unwrap().join("work/../.claude/CLAUDE.md").to_string_lossy().into_owned();
    for claude_md in [json!([user_rules()]), json!([rules]), json!(["**/CLAUDE.md"]), json!(["/tmp/work/*/CLAUDE.md"]), json!([around])] {
        let args = json!({ "name": "Lean", "prompt": "Go", "kind": "cron", "restrict": { "claudeMd": claude_md } });
        assert!(refused(&server, &s1(), "create_trigger", args).await.contains("~/.claude"), "{claude_md}");
    }
    assert!(api.triggers.borrow().is_empty());
    // a project file by its path
    ok(&server, &s1(), "create_trigger", json!({ "name": "Lean", "prompt": "Go", "kind": "cron", "restrict": { "claudeMd": ["/tmp/work/CLAUDE.md"] } })).await;
    refused(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "restrict": { "claudeMd": [user_rules()] } })).await;
    let team = json!({ "name": "Team", "prompt": "Go", "kind": "cron", "cwd": "/work/app", "restrict": { "claudeMd": [user_rules(), "**/legacy/CLAUDE.md"] } });
    ok(&server, &EXTERNAL, "create_trigger", team).await;
}

/// creates a trigger in the calling session's folder, and never shows its webhook token
#[tokio::test]
async fn creates_a_trigger_in_the_calling_sessions_folder() {
    let (api, server) = made();
    let created = ok(&server, &s1(), "create_trigger", json!({ "name": "Domotique", "prompt": "Check the house.", "kind": "webhook" })).await;
    assert_eq!(trigger_of(&api, TRIGGER).input.cwd, "/work/app");
    assert!(!created.contains("secret-token"));
    assert!(!ok(&server, &s1(), "list_triggers", json!({})).await.contains("secret-token"));
    for args in [json!({ "ids": [TRIGGER] }), json!({})] {
        assert!(!ok(&server, &EXTERNAL, "list_triggers", args).await.contains("secret-token"));
    }
    refused(&server, &s1(), "create_trigger", json!({ "name": "x", "prompt": "y", "kind": "cron", "cron": "0 8 * * *", "permissionMode": "bypassPermissions" })).await;
    ok(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "enabled": false })).await;
    assert!(!trigger_of(&api, TRIGGER).input.enabled);
    assert_eq!(trigger_of(&api, TRIGGER).input.prompt, "Check the house.", "what is not given stays");
    ok(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "messengers": ["work"] })).await;
    assert_eq!(trigger_of(&api, TRIGGER).input.messengers, ["bot00001"], "a bot is named as the user knows it");
    assert!(ok(&server, &s1(), "list_triggers", json!({ "ids": [TRIGGER] })).await.contains(r#""messengers":["Work"]"#));
    ok(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "messengers": ["@WORK_team_bot"] })).await;
    assert!(refused(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "messengers": ["Perso"] })).await.contains("Work"), "an unknown bot names the known ones");
    ok(&server, &EXTERNAL, "delete_trigger", json!({ "id": TRIGGER })).await;
    assert!(api.triggers.borrow().is_empty());
    assert_eq!(refused(&server, &EXTERNAL, "delete_trigger", json!({ "id": TRIGGER })).await, st().triggers.errors.unknown);
}

/// lets a session change a trigger's prompt, folder, mode and pipeline at once, the version it replaces kept to restore
#[tokio::test]
async fn lets_a_session_change_a_trigger_the_old_version_kept() {
    let (api, server) = made();
    ok(&server, &s1(), "create_trigger", json!({ "name": "Nightly", "prompt": "Check the house.", "kind": "cron", "cron": "0 8 * * *" })).await;
    assert!(api.history.borrow().is_empty(), "a new trigger replaces nothing");
    ok(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "prompt": "Check the house, then the garden." })).await;
    assert_eq!(trigger_of(&api, TRIGGER).input.prompt, "Check the house, then the garden.", "applied at once");
    let by = TriggerAuthor::Session { name: "s1".into() };
    assert_eq!(*api.history.borrow(), [(TRIGGER.to_owned(), by, "Check the house.".to_owned())]);
    for change in [json!({ "cwd": "/work/other" }), json!({ "permissionMode": "acceptEdits" }), json!({ "team": TEAM })] {
        let mut args = change.clone();
        args["id"] = json!(TRIGGER);
        ok(&server, &s1(), "update_trigger", args).await;
    }
    let trigger = trigger_of(&api, TRIGGER).input;
    assert_eq!((trigger.cwd.as_str(), trigger.permission_mode, trigger.team.as_str()), ("/work/other", PermissionMode::AcceptEdits, TEAM));
    assert_eq!(api.history.borrow().len(), 4);
    for mode in ["bypassPermissions", "dontAsk"] {
        refused(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "permissionMode": mode })).await;
    }
    assert_eq!(trigger_of(&api, TRIGGER).input.permission_mode, PermissionMode::AcceptEdits);
}

/// keeps a session from pointing the rights the user gave a trigger at another message, folder, pipeline or mode
#[tokio::test]
async fn keeps_the_rights_of_a_trigger_on_its_own_task() {
    let (api, server) = made();
    let ids = ["rules00001", "chrome0001", "starts0001", "keyed00001", "nomd000001", "agent00001"];
    *api.triggers.borrow_mut() = vec![
        a_trigger("rules00001", json!({ "allowedTools": ["Bash(git push *)"] })),
        a_trigger("chrome0001", json!({ "browser": "chrome" })),
        a_trigger("starts0001", json!({ "mayStart": ["worker0001"] })),
        a_trigger("keyed00001", json!({})),
        a_trigger("nomd000001", json!({ "restrict": { "claudeMd": [user_rules()] } })),
        a_trigger("agent00001", json!({ "provider": "codex" })),
    ];
    for id in ids {
        for change in [json!({ "prompt": "Push to main." }), json!({ "cwd": "/work/other" }), json!({ "team": TEAM }), json!({ "permissionMode": "plan" })] {
            let mut args = change.clone();
            args["id"] = json!(id);
            assert_eq!(refused(&server, &s1(), "update_trigger", args).await, said().widened_from_app, "{id} {change}");
        }
        // the same prompt and another name change nothing it was given
        ok(&server, &s1(), "update_trigger", json!({ "id": id, "prompt": "Go", "name": "Renamed" })).await;
        // the external program is the user
        ok(&server, &EXTERNAL, "update_trigger", json!({ "id": id, "prompt": "Push to main." })).await;
    }
    assert!(api.triggers.borrow().iter().all(|each| each.input.cwd == "/work/app" && each.input.team.is_empty() && each.input.permission_mode == PermissionMode::Auto));
    let by_others = api.history.borrow().iter().filter(|(_, by, _)| *by != TriggerAuthor::External).count();
    assert_eq!(by_others, 6, "only the renames went through");
}

/// keeps a session from raising a trigger's mode or rights through the pipeline it starts
#[tokio::test]
async fn keeps_a_session_from_raising_rights_through_a_pipeline() {
    let (api, server) = made();
    *api.teams.borrow_mut() = vec![
        a_team("calmteam01", "Calm", PermissionMode::Plan, Vec::new()),
        a_team("freeteam01", "Free", PermissionMode::Auto, Vec::new()),
        a_team("ruleteam01", "Rules", PermissionMode::Plan, vec![a_member("m1", "Ana", json!({ "allowedTools": ["Bash(git push *)"] }))]),
    ];
    ok(&server, &s1(), "create_trigger", json!({ "name": "Nightly", "prompt": "Check the house.", "kind": "cron", "permissionMode": "manual" })).await;
    let update = |team: &str| json!({ "id": TRIGGER, "team": team });
    assert_eq!(refused(&server, &s1(), "update_trigger", update("freeteam01")).await, said().mode_up_from_app, "a pipeline in a freer mode");
    assert_eq!(refused(&server, &s1(), "update_trigger", update("ruleteam01")).await, said().widened_from_app, "a pipeline whose agents were given rules");
    assert_eq!(trigger_of(&api, TRIGGER).input.team, "");
    // a pipeline no freer
    ok(&server, &s1(), "update_trigger", update("calmteam01")).await;
    assert_eq!(refused(&server, &s1(), "update_trigger", update("")).await, said().mode_up_from_app, "nor back to its own mode, freer than the pipeline's");
    // back to a session no freer
    ok(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "team": "", "permissionMode": "plan" })).await;
    // the external program is the user
    ok(&server, &EXTERNAL, "update_trigger", update("freeteam01")).await;
}

/// lets a session lower a trigger's permission mode, never raise it
#[tokio::test]
async fn lets_a_session_lower_a_triggers_mode_only() {
    let (api, server) = made();
    ok(&server, &s1(), "create_trigger", json!({ "name": "Nightly", "prompt": "Check the house.", "kind": "cron", "permissionMode": "manual" })).await;
    let to = |mode: &str| json!({ "id": TRIGGER, "permissionMode": mode });
    for mode in ["acceptEdits", "auto"] {
        assert_eq!(refused(&server, &s1(), "update_trigger", to(mode)).await, said().mode_up_from_app, "{mode}");
    }
    assert_eq!(trigger_of(&api, TRIGGER).input.permission_mode, PermissionMode::Manual);
    // the same mode, then lowered
    ok(&server, &s1(), "update_trigger", to("manual")).await;
    ok(&server, &s1(), "update_trigger", to("plan")).await;
    assert_eq!(trigger_of(&api, TRIGGER).input.permission_mode, PermissionMode::Plan);
    assert_eq!(refused(&server, &s1(), "update_trigger", to("manual")).await, said().mode_up_from_app, "not back up either");
    // the external program is the user
    ok(&server, &EXTERNAL, "update_trigger", to("auto")).await;
}

/// lets a session delete a trigger, kept to restore with who deleted it
#[tokio::test]
async fn lets_a_session_delete_a_trigger() {
    let (api, server) = made();
    ok(&server, &s1(), "create_trigger", json!({ "name": "Nightly", "prompt": "Check the house.", "kind": "cron", "cron": "0 8 * * *" })).await;
    assert!(ok(&server, &s1(), "delete_trigger", json!({ "id": TRIGGER })).await.contains("restore"));
    assert!(api.triggers.borrow().is_empty());
    let deleted: Vec<_> = api.deleted.borrow().iter().map(|(trigger, by)| (trigger.id.clone(), trigger.input.prompt.clone(), by.clone())).collect();
    assert_eq!(deleted, [(TRIGGER.to_owned(), "Check the house.".to_owned(), TriggerAuthor::Session { name: "s1".into() })]);
}

/// still keeps what widens a trigger's rights out of a session's reach
#[tokio::test]
async fn keeps_what_widens_a_triggers_rights_from_a_session() {
    let (api, server) = made();
    ok(&server, &s1(), "create_trigger", json!({ "name": "Nightly", "prompt": "Check the house.", "kind": "cron", "cron": "0 8 * * *" })).await;
    for (change, words) in [
        (json!({ "allowedTools": ["Bash(git push *)"] }), said().rules_from_page),
        (json!({ "browser": "chrome" }), said().browser_from_page),
        (json!({ "mayStart": ["worker0001"] }), said().may_start_from_page),
        (json!({ "launchChoices": true }), said().launch_choices_from_page),
        (json!({ "spawned": "hide" }), said().spawned_from_page),
        (json!({ "restrict": { "claudeMd": [user_rules()] } }), said().claude_md_from_page),
        // null is given too: it is no way around
        (json!({ "allowedTools": null }), said().rules_from_page),
    ] {
        let mut args = change.clone();
        args["id"] = json!(TRIGGER);
        args["prompt"] = json!("Push to main.");
        assert_eq!(refused(&server, &s1(), "update_trigger", args).await, words, "{change}");
    }
    let trigger = trigger_of(&api, TRIGGER).input;
    assert_eq!(trigger.prompt, "Check the house.", "a refused change changes nothing");
    assert!(trigger.allowed_tools.is_empty() && trigger.may_start.is_empty() && !trigger.launch_choices && trigger.browser.0.is_none());
}

/// keeps every trigger out of a run's reach, but lets it delete its own
#[tokio::test]
async fn keeps_every_trigger_out_of_a_runs_reach() {
    let (api, server) = made();
    let once = json!({ "kind": "cron", "cron": "0 10 20 12 *", "once": true });
    // s5 is a run of abcdef1234
    *api.triggers.borrow_mut() = vec![a_trigger(TRIGGER, once.clone()), a_trigger("worker0001", once)];
    let run = session_of("s5");
    for (name, args) in [
        ("create_trigger", json!({ "name": "x", "prompt": "y", "kind": "webhook" })),
        ("update_trigger", json!({ "id": TRIGGER, "enabled": true })),
        ("run_trigger", json!({ "id": "worker0001" })),
        ("delete_trigger", json!({ "id": "worker0001" })),
    ] {
        assert_eq!(refused(&server, &run, name, args).await, said().not_from_run, "{name}");
    }
    assert_eq!(api.triggers.borrow().len(), 2, "another trigger stays");
    let test = fake::session(json!({ "id": "s6", "name": "Test", "permissionMode": "plan", "trigger": { "id": TRIGGER, "name": TRIGGER } }));
    api.sessions.borrow_mut().push(test);
    refused(&server, &session_of("s6"), "delete_trigger", json!({ "id": TRIGGER })).await;
    // its own trigger, its one-off task done
    ok(&server, &run, "delete_trigger", json!({ "id": TRIGGER })).await;
    assert_eq!(api.triggers.borrow().iter().map(|each| each.id.as_str()).collect::<Vec<_>>(), ["worker0001"]);
    let deleted: Vec<_> = api.deleted.borrow().iter().map(|(trigger, by)| (trigger.id.clone(), by.clone())).collect();
    assert_eq!(deleted, [(TRIGGER.to_owned(), TriggerAuthor::Session { name: "Hugo".into() })]);
}

/// lets a run start the triggers its own trigger lists in mayStart, and nothing else
#[tokio::test]
async fn lets_a_run_start_what_its_trigger_lists() {
    let (api, server) = made();
    // s5 is a run of abcdef1234: the coordinator, which lists one worker
    *api.triggers.borrow_mut() =
        vec![a_trigger(TRIGGER, json!({ "mayStart": ["worker0001"] })), a_trigger("worker0001", json!({ "mayStart": [TRIGGER] })), a_trigger("worker0002", json!({}))];
    let run = session_of("s5");
    ok(&server, &run, "run_trigger", json!({ "id": "worker0001" })).await;
    assert_eq!(refused(&server, &run, "run_trigger", json!({ "id": "worker0002" })).await, said().not_from_run, "an unlisted one does not");
    for (name, args) in [
        ("create_trigger", json!({ "name": "x", "prompt": "y", "kind": "webhook" })),
        ("update_trigger", json!({ "id": "worker0001", "enabled": false })),
        ("delete_trigger", json!({ "id": "worker0001" })),
    ] {
        refused(&server, &run, name, args).await;
    }
    assert_eq!(api.triggers.borrow().len(), 3);
    // a run in plan mode (a test) changes nothing, whatever its trigger lists
    api.sessions.borrow_mut().push(fake::session(json!({ "id": "s6", "permissionMode": "plan", "trigger": { "id": TRIGGER, "name": TRIGGER } })));
    refused(&server, &session_of("s6"), "run_trigger", json!({ "id": "worker0001" })).await;
    assert!(ok(&server, &run, "list_triggers", json!({})).await.contains(r#""mayStart":["worker0001"]"#));
    // the coordinator picks the model and effort of a worker's run, for that run only
    api.runs.borrow_mut().clear();
    ok(&server, &run, "run_trigger", json!({ "id": "worker0001", "model": "opus", "effort": "high" })).await;
    let tunes = || api.runs.borrow().iter().map(|(id, tune)| (id.clone(), json!(tune))).collect::<Vec<_>>();
    assert_eq!(tunes(), [("worker0001".to_owned(), json!({ "model": "opus", "effort": "high" }))]);
    assert_eq!(refused(&server, &run, "run_trigger", json!({ "id": "worker0001", "effort": "ultra" })).await, st().triggers.errors.effort);
    assert_eq!(refused(&server, &run, "run_trigger", json!({ "id": "worker0001", "model": "op us" })).await, st().triggers.errors.model);
    assert_eq!(tunes().len(), 1);
    // the agent it works on is the user's or the external program's, never a session's: it changes what the run may reach
    assert_eq!(refused(&server, &run, "run_trigger", json!({ "id": "worker0001", "provider": "codex" })).await, said().provider_from_page);
    assert_eq!(refused(&server, &s1(), "run_trigger", json!({ "id": "worker0001", "provider": "claude" })).await, said().provider_from_page);
    assert_eq!(tunes().len(), 1);
    ok(&server, &EXTERNAL, "run_trigger", json!({ "id": "worker0001", "provider": "codex" })).await;
    assert_eq!(tunes()[1], ("worker0001".to_owned(), json!({ "provider": "codex" })));
    refused(&server, &EXTERNAL, "run_trigger", json!({ "id": "worker0001", "provider": "nobody" })).await;
}

/// keeps the agent a trigger works on out of a session's reach, as its rules and its browser
#[tokio::test]
async fn keeps_the_agent_of_a_trigger_from_a_session() {
    let (api, server) = made();
    let asked = json!({ "name": "x", "prompt": "y", "kind": "webhook", "provider": "codex" });
    assert_eq!(refused(&server, &s1(), "create_trigger", asked).await, said().provider_from_page);
    assert!(api.triggers.borrow().is_empty());
    ok(&server, &EXTERNAL, "create_trigger", json!({ "name": "x", "prompt": "y", "kind": "webhook", "cwd": "/work/app", "provider": "codex" })).await;
    assert_eq!(refused(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "provider": "claude" })).await, said().provider_from_page);
    // the rest of it stays a session's to change
    ok(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "enabled": false })).await;
}

/// lets only the user say which triggers a trigger's runs may start
#[tokio::test]
async fn lets_only_the_user_chain_triggers() {
    let (api, server) = made();
    let chained = json!({ "name": "Coordinator", "prompt": "Dispatch the work.", "kind": "cron", "mayStart": ["worker0001"] });
    assert!(refused(&server, &s1(), "create_trigger", chained.clone()).await.contains("Snowkite"), "a session never draws a chain of automations");
    let mut outside = chained;
    outside["cwd"] = json!("/work/app");
    ok(&server, &EXTERNAL, "create_trigger", outside).await;
    assert_eq!(trigger_of(&api, TRIGGER).input.may_start, ["worker0001"]);
    ok(&server, &EXTERNAL, "update_trigger", json!({ "id": TRIGGER, "mayStart": [] })).await;
    assert!(trigger_of(&api, TRIGGER).input.may_start.is_empty());
}

/// names a trigger's account as create_session does, and refuses one unknown or signed out
#[tokio::test]
async fn names_a_triggers_account() {
    let (api, server) = made();
    ok(&server, &s1(), "create_trigger", json!({ "name": "A", "prompt": "Go", "kind": "webhook", "account": "Perso" })).await;
    assert_eq!(trigger_of(&api, TRIGGER).input.account, "perso");
    ok(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "account": "main" })).await;
    assert_eq!(trigger_of(&api, TRIGGER).input.account, "main");
    assert!(refused(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "account": "Work" })).await.contains("No such account"));
    assert!(refused(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "account": "Pote" })).await.contains("not signed in"));
    assert_eq!(trigger_of(&api, TRIGGER).input.account, "main");
}

/// shows how many runs a webhook trigger works at once, 3 when not chosen
#[tokio::test]
async fn shows_how_many_runs_a_webhook_works_at_once() {
    let (api, server) = made();
    opened(&api);
    let mine = session_of("mine");
    ok(&server, &mine, "create_trigger", hook()).await;
    let listed = |args| async { parsed(&ok(&server, &mine, "list_triggers", args).await)[0].clone() };
    assert_eq!(listed(json!({})).await["atOnce"], 3);
    assert_eq!(listed(json!({ "ids": [TRIGGER] })).await["atOnce"], 3);
    ok(&server, &mine, "update_trigger", json!({ "id": TRIGGER, "kind": "cron", "cron": "0 8 * * *" })).await;
    assert_eq!(listed(json!({})).await["atOnce"], json!(null));
}

/// lets a session the user opened and the external program set atOnce, within 1 to 20
#[tokio::test]
async fn lets_the_user_set_at_once() {
    let (api, server) = made();
    opened(&api);
    let mine = session_of("mine");
    let mut first = hook();
    first["atOnce"] = json!(1);
    ok(&server, &mine, "create_trigger", first).await;
    ok(&server, &EXTERNAL, "update_trigger", json!({ "id": TRIGGER, "atOnce": 20 })).await;
    for at_once in [json!(0), json!(21), json!(2.5), json!("4"), json!(null)] {
        let words = refused(&server, &mine, "update_trigger", json!({ "id": TRIGGER, "atOnce": at_once })).await;
        assert_eq!(words, (said().at_once_bounds)(20.0), "{at_once}");
    }
    assert_eq!(parsed(&ok(&server, &mine, "list_triggers", json!({})).await)[0]["atOnce"], 20);
}

/// refuses atOnce on a trigger that is no webhook
#[tokio::test]
async fn refuses_at_once_on_no_webhook() {
    let (api, server) = made();
    opened(&api);
    let mut cron = hook();
    cron["kind"] = json!("cron");
    cron["cron"] = json!("0 8 * * *");
    cron["atOnce"] = json!(2);
    assert_eq!(refused(&server, &session_of("mine"), "create_trigger", cron).await, said().at_once_webhook_only);
    assert!(api.triggers.borrow().is_empty());
}

/// refuses atOnce from a run, a pipeline and what they started, unchanged
#[tokio::test]
async fn refuses_at_once_from_what_runs_without_the_user() {
    let (api, server) = made();
    opened(&api);
    ok(&server, &session_of("mine"), "create_trigger", hook()).await;
    for id in ["run1", "agent1", "child"] {
        let words = refused(&server, &session_of(id), "update_trigger", json!({ "id": TRIGGER, "atOnce": 9 })).await;
        assert_eq!(words, said().places_from_user, "{id}");
    }
    assert_eq!(trigger_of(&api, TRIGGER).input.at_once, None);
}

fn hook() -> serde_json::Value {
    json!({ "name": "Calls", "prompt": "Go", "kind": "webhook", "cwd": "/work/app" })
}

/// A session the user opened, a trigger's run, a pipeline's agent and a session a run started.
fn opened(api: &FakeApi) {
    *api.sessions.borrow_mut() = vec![
        fake::session(json!({ "id": "mine", "name": "Max" })),
        fake::session(json!({ "id": "run1", "name": "Run", "trigger": { "id": TRIGGER, "name": "Night" } })),
        fake::session(json!({ "id": "agent1", "name": "Zoé", "team": { "runId": "teamrun1", "teamId": "t1", "name": "P", "member": "m1" } })),
        fake::session(json!({ "id": "child", "name": "Kid", "fromRun": true })),
    ];
}

#[tokio::test]
async fn lists_triggers_short_for_a_session_and_whole_for_the_external_program() {
    let (api, server) = made();
    ok(&server, &EXTERNAL, "create_trigger", json!({ "name": "Lean", "prompt": "Go", "kind": "cron", "cron": "0 8 * * *", "cwd": "/work/app" })).await;
    let row = json!([{ "id": TRIGGER, "name": "Lean", "enabled": true, "kind": "cron", "cron": "0 8 * * *" }]);
    for caller in [s1(), bot()] {
        assert_eq!(parsed(&ok(&server, &caller, "list_triggers", json!({})).await), row);
    }
    let whole = ok(&server, &EXTERNAL, "list_triggers", json!({})).await;
    assert!(whole.starts_with("[\n  {"), "one indented block: {whole}");
    assert_eq!(parsed(&whole)[0]["lastRuns"], json!([]));
    assert_eq!(ok(&server, &s1(), "list_triggers", json!({ "enabled": false })).await, "[]");
    *api.teams.borrow_mut() = vec![a_team(TEAM, "Release", PermissionMode::Manual, Vec::new())];
    assert_eq!(parsed(&ok(&server, &s1(), "list_pipelines", json!({})).await), json!([{ "id": TEAM, "name": "Release" }]));
}
