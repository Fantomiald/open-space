//! What main let agents do since the first carry-over, the tests of `mcp.test.ts` for it: result cards, messages between
//! sessions, going back, the other computers, the Mac's apps, the tools to connect, and the mods' services.

use std::rc::Rc;

use serde_json::{Value, json};
use shared::types::{ModService, PermissionMode};

use super::*;
use crate::mcp::server::MacApps;
use crate::mcp::server::fake::a_mod;
use crate::sessions::store::shared_memory::SharedNotes;

/// The calling session `s1`, one it started, another agent's, a freer one and a pipeline's agent.
fn people(over: Value) -> (Rc<FakeApi>, McpServer) {
    let mut own = json!({ "id": "s1", "name": "Ada", "state": "work", "permissionMode": "acceptEdits" });
    for (key, value) in over.as_object().expect("fields") {
        own[key] = value.clone();
    }
    among(vec![
        own,
        json!({ "id": "child", "name": "Bob", "permissionMode": "auto", "spawnedBy": "s1" }),
        json!({ "id": "peer", "name": "Cy", "permissionMode": "manual", "provider": "codex" }),
        json!({ "id": "free", "name": "Di", "permissionMode": "auto" }),
        json!({ "id": "zoe", "name": "Zoé", "permissionMode": "manual", "team": { "runId": "r", "teamId": "t", "name": "P", "member": "m1" } }),
    ])
}

#[tokio::test]
async fn shows_a_card_and_tells_which_checks_were_not_seen_to_pass() {
    let (api, server) = made();
    let items = json!([{ "path": "/work/app/before.png", "label": "Before" }, { "path": "/work/app/after.png", "label": "After" }]);
    assert_eq!(ok(&server, &s1(), "show_result", json!({ "title": "Export", "items": items, "checks": ["npm test"] })).await, "shown");
    assert_eq!(done(&api), ["result s1 Export Before|After"]);
    let told = ok(&server, &s1(), "show_result", json!({ "title": "Export", "items": items, "checks": ["npm test | tail"] })).await;
    assert!(told.contains("npm test | tail (unseen)"), "{told}");
    api.done.borrow_mut().clear();
    for wrong in [
        json!({ "items": items }),
        json!({ "title": "Export" }),
        json!({ "title": "Export", "items": [{ "path": "/work/app/server.ts", "label": "Code" }] }),
        json!({ "title": "Export", "items": vec![items[0].clone(); 9] }),
        json!({ "title": "Other", "items": items }),
        json!({ "title": "Export", "items": [{ "path": "/work/app/gone.png", "label": "Gone" }] }),
    ] {
        refused(&server, &s1(), "show_result", wrong).await;
    }
    assert_eq!(done(&api), Vec::<String>::new());
}

#[tokio::test]
async fn has_a_session_write_to_another_in_its_own_name_never_to_a_freer_one() {
    let (api, server) = people(json!({}));
    ok(&server, &s1(), "send_message", json!({ "sessionId": "peer", "text": "Ready?" })).await;
    let sent = &done(&api)[0];
    assert!(sent.starts_with("send peer ") && sent.contains("Ada") && sent.contains("s1") && sent.ends_with("Ready?"), "{sent}");
    ok(&server, &s1(), "send_message", json!({ "sessionId": "child", "text": "Go" })).await;
    for session in ["free", "zoe", "s1", "nope"] {
        refused(&server, &s1(), "send_message", json!({ "sessionId": session, "text": "Go" })).await;
    }
    assert_eq!(done(&api).len(), 2);
}

#[tokio::test]
async fn keeps_what_runs_without_the_user_to_the_sessions_it_started() {
    for over in [
        json!({ "trigger": { "id": "abcdef1234", "name": "Night" } }),
        json!({ "fromRun": true }),
        json!({ "team": { "runId": "r2", "teamId": "t", "name": "P", "member": "lead" } }),
    ] {
        let mut over = over;
        over["permissionMode"] = json!("auto");
        let (api, server) = people(over);
        refused(&server, &s1(), "send_message", json!({ "sessionId": "peer", "text": "Go" })).await;
        refused(&server, &s1(), "fork_session", json!({ "prompt": "Go" })).await;
        refused(&server, &s1(), "list_machines", json!({})).await;
        refused(&server, &s1(), "start_on_machine", json!({ "machine": "Mini", "cwd": "/srv/app", "prompt": "Go" })).await;
        refused(&server, &s1(), "connect_tool", json!({ "tool": "notion" })).await;
        assert_eq!(done(&api), Vec::<String>::new());
        ok(&server, &s1(), "send_message", json!({ "sessionId": "child", "text": "Go" })).await;
    }
}

#[tokio::test]
async fn reads_any_conversation_and_forks_its_own_or_one_it_started_from_a_message() {
    let (api, server) = people(json!({}));
    let messages: Value = serde_json::from_str(&ok(&server, &s1(), "session_messages", json!({})).await).expect("JSON");
    let sizes: Vec<(i64, usize)> =
        messages.as_array().expect("a list").iter().map(|each| (each["seq"].as_i64().unwrap(), each["text"].as_str().unwrap().chars().count())).collect();
    assert_eq!(sizes, [(4, 9), (9, 301)]);
    assert!(ok(&server, &s1(), "fork_session", json!({ "before": 4, "prompt": "Other way" })).await.contains("s11"));
    ok(&server, &s1(), "fork_session", json!({ "sessionId": "child" })).await;
    assert_eq!(done(&api), ["fork s1 Some(4.0)", "send s11 Other way", "fork child None"]);
    ok(&server, &s1(), "session_messages", json!({ "sessionId": "peer" })).await;
    refused(&server, &session_of("zoe"), "session_messages", json!({ "sessionId": "peer" })).await;
    refused(&server, &s1(), "fork_session", json!({ "sessionId": "peer" })).await;
    refused(&server, &s1(), "fork_session", json!({ "before": "x" })).await;
    ok(&server, &EXTERNAL, "session_messages", json!({ "sessionId": "peer" })).await;
    refused(&server, &EXTERNAL, "session_messages", json!({})).await;
}

#[tokio::test]
async fn rewinds_and_retries_only_a_session_it_started_and_changes_nothing_in_plan_mode() {
    let (api, server) = people(json!({}));
    for args in [json!({ "before": 4, "preview": true }), json!({ "before": 4 }), json!({ "before": 4, "files": true }), json!({ "undo": true })] {
        let mut args = args;
        args["sessionId"] = json!("child");
        ok(&server, &s1(), "rewind_session", args).await;
    }
    ok(&server, &s1(), "retry_session", json!({ "sessionId": "child", "model": "opus" })).await;
    assert_eq!(done(&api), ["preview child 4", "rewind child 4 false", "rewind child 4 true", "undo child", "retry child opus"]);
    for session in ["s1", "peer", "nope"] {
        refused(&server, &s1(), "rewind_session", json!({ "sessionId": session, "before": 4 })).await;
        refused(&server, &s1(), "retry_session", json!({ "sessionId": session })).await;
    }
    refused(&server, &s1(), "rewind_session", json!({ "sessionId": "child" })).await;
    let (api, server) = people(json!({ "permissionMode": "plan" }));
    refused(&server, &s1(), "rewind_session", json!({ "sessionId": "child", "before": 4, "files": true })).await;
    refused(&server, &s1(), "retry_session", json!({ "sessionId": "child" })).await;
    refused(&server, &s1(), "fork_session", json!({})).await;
    assert_eq!(done(&api), Vec::<String>::new());
}

#[tokio::test]
async fn starts_a_session_on_another_computer_never_freer_than_itself() {
    let (api, server) = people(json!({}));
    assert!(ok(&server, &s1(), "list_machines", json!({})).await.contains("m1_a"));
    let asked = json!({ "machine": "mini", "cwd": "/srv/app", "prompt": "Go", "permissionMode": "auto" });
    let started: Value = serde_json::from_str(&ok(&server, &s1(), "start_on_machine", asked).await).expect("JSON");
    assert_eq!((&started["permissionMode"], started["notes"].as_array().map(Vec::len)), (&json!("acceptEdits"), Some(1)));
    let sent = &done(&api)[0];
    assert!(sent.starts_with("machine m1 ") && sent.contains("\"text\":\"Go\"") && sent.contains("\"permissionMode\":\"acceptEdits\""), "{sent}");
    refused(&server, &s1(), "start_on_machine", json!({ "machine": "other", "cwd": "/srv/app", "prompt": "Go" })).await;
    refused(&server, &s1(), "start_on_machine", json!({ "machine": "mini", "prompt": "Go" })).await;
    api.sessions.borrow_mut()[0].permission_mode = PermissionMode::Plan;
    let planned: Value = serde_json::from_str(&ok(&server, &s1(), "start_on_machine", json!({ "machine": "mini", "cwd": "/srv/app", "prompt": "Go" })).await).expect("JSON");
    assert_eq!(planned["permissionMode"], "plan");
}

#[tokio::test]
async fn marks_unread_installs_a_mod_of_the_catalogue_and_sets_the_rail() {
    let (api, server) = people(json!({}));
    ok(&server, &s1(), "mark_unread", json!({})).await;
    assert!(ok(&server, &s1(), "install_mod", json!({})).await.contains("kanban"));
    ok(&server, &s1(), "install_mod", json!({ "entry": "kanban" })).await;
    refused(&server, &s1(), "install_mod", json!({ "entry": "nope" })).await;
    assert_eq!(done(&api), ["unread s1", "install kanban false"]);
    ok(&server, &s1(), "update_settings", json!({ "settings": { "railShortcuts": [{ "kind": "command", "id": "qa" }] } })).await;
    assert_eq!(api.preferences.borrow().rail_shortcuts.as_ref().map(Vec::len), Some(1));
    refused(&server, &s1(), "update_settings", json!({ "settings": { "railShortcuts": [{ "kind": "mod", "id": "x" }] } })).await;
    ok(&server, &s1(), "update_settings", json!({ "settings": { "railHidden": ["tools"] } })).await;
    refused(&server, &s1(), "update_settings", json!({ "settings": { "railHidden": ["sessions"] } })).await;
    refused(&server, &s1(), "update_settings", json!({ "settings": { "nextAfterAnswer": true } })).await;
}

#[tokio::test]
async fn asks_for_the_macs_apps_where_a_session_may_have_them_and_says_when_the_yes_did_not_come_from_the_mac() {
    let (api, server) = people(json!({}));
    refused(&server, &s1(), "use_mac_apps", json!({ "reason": "Notes" })).await;
    api.mac_offered.borrow_mut().extend(["s1".to_owned(), "peer".to_owned()]);
    assert_eq!(ok_or_refused(&server, "use_mac_apps").await, said().mac_not_confirmed);
    *api.mac_apps.borrow_mut() = MacApps::Missing(vec!["screen".to_owned()]);
    assert!(ok(&server, &s1(), "use_mac_apps", json!({ "reason": "Notes" })).await.contains("screen"));
    *api.mac_apps.borrow_mut() = MacApps::Same;
    assert_eq!(ok(&server, &s1(), "use_mac_apps", json!({})).await, said().mac_already_on);
    // another agent asks nobody: it never has it
    refused(&server, &session_of("peer"), "use_mac_apps", json!({})).await;
}

async fn ok_or_refused(server: &McpServer, name: &str) -> String {
    tool(server, &s1(), name, json!({ "reason": "Notes" })).await.0
}

#[tokio::test]
async fn opens_the_sign_in_of_a_tool_of_the_catalogue_and_only_of_those() {
    let (api, server) = people(json!({}));
    assert_eq!(ok(&server, &s1(), "connect_tool", json!({ "tool": "notion" })).await, (said().tool_opened)("Notion"));
    assert_eq!(ok(&server, &s1(), "connect_tool", json!({ "tool": "linear" })).await, (said().tool_already)("Linear"));
    for id in ["figma", "github", "https://evil.example"] {
        refused(&server, &s1(), "connect_tool", json!({ "tool": id })).await;
    }
    assert_eq!(done(&api), ["connect s1 notion", "connect s1 linear"]);
}

#[tokio::test]
async fn gives_a_review_and_the_points_of_a_pull_request() {
    let (api, server) = people(json!({}));
    ok(&server, &s1(), "pull_request_points", json!({ "url": "https://github.com/acme/app/pull/12", "points": [] })).await;
    refused(&server, &s1(), "pull_request_points", json!({ "points": [] })).await;
    refused(&server, &s1(), "pull_request_points", json!({ "url": "https://github.com/acme/app/pull/1", "points": [] })).await;
    ok(&server, &s1(), "review_points", json!({ "points": [] })).await;
    assert_eq!(done(&api), ["points s1 https://github.com/acme/app/pull/12", "points s1 https://github.com/acme/app/pull/1", "review s1 "]);
}

#[tokio::test]
async fn reads_and_acts_through_a_mod_its_service_once_connected_and_what_its_page_saved() {
    let (api, server) = made();
    *api.mods.borrow_mut() = vec![a_mod(json!({}))];
    let listed = |text: String| -> Value { serde_json::from_str(&text).expect("JSON") };
    let names = |actions: &Value| actions.as_array().expect("actions").iter().map(|each| each["action"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let read = listed(ok(&server, &s1(), "read_mod", json!({ "id": "couts" })).await);
    assert_eq!((names(&read["read_mod"]), names(&read["act_on_mod"]), &read["saved"]), (vec!["saved".to_owned()], vec!["save".to_owned()], &json!(["tasks"])));
    assert!(ok(&server, &s1(), "read_mod", json!({ "id": "couts", "action": "saved", "args": { "name": "tasks" } })).await.contains("Call"));
    ok(&server, &s1(), "act_on_mod", json!({ "id": "couts", "action": "save", "args": { "name": "tasks", "value": [] } })).await;
    for args in [json!({ "name": "../x", "value": 1 }), json!({ "name": "tasks" }), json!({ "name": "tasks", "value": "x".repeat(300_000) })] {
        refused(&server, &s1(), "act_on_mod", json!({ "id": "couts", "action": "save", "args": args })).await;
    }
    let connected = |service: ModService, uses: Option<&str>| {
        let mut mods = api.mods.borrow_mut();
        (mods[0].manifest.connection, mods[0].connected, mods[0].uses) = (Some(service), true, uses.map(str::to_owned));
    };
    // a key only its page uses
    connected(ModService::Linear, None);
    refused(&server, &s1(), "act_on_mod", json!({ "id": "couts", "action": "move", "args": { "key": "A-1" } })).await;
    connected(ModService::Jira, Some("aaaaaaaaaaaaaaaa"));
    assert!(names(&listed(ok(&server, &s1(), "read_mod", json!({ "id": "couts" })).await)["act_on_mod"]).contains(&"set".to_owned()));
    ok(&server, &s1(), "act_on_mod", json!({ "id": "couts", "action": "set", "args": { "key": "A-1", "field": "Deliverable URL", "value": "https://x.y" } })).await;
    let told = refused(&server, &s1(), "act_on_mod", json!({ "id": "couts", "action": "move", "args": { "key": "A-1", "move": "Review" } })).await;
    assert!(told.contains("is required") && told.contains("customfield_1"), "{told}");
    assert!(ok(&server, &s1(), "read_mod", json!({ "id": "couts", "action": "me" })).await.contains("me-1"));
    refused(&server, &s1(), "read_mod", json!({ "id": "couts", "action": "set" })).await;
    refused(&server, &s1(), "read_mod", json!({ "id": "nope" })).await;
    api.sessions.borrow_mut().push(fake::session(json!({ "id": "s1", "name": "Ada", "permissionMode": "plan" })));
    refused(&server, &s1(), "act_on_mod", json!({ "id": "couts", "action": "save", "args": { "name": "tasks", "value": [] } })).await;
    assert_eq!(
        done(&api),
        [
            "save couts tasks []",
            "call couts set {\"key\":\"A-1\",\"field\":\"Deliverable URL\",\"value\":\"https://x.y\"} acts",
            "call couts move {\"key\":\"A-1\",\"move\":\"Review\"} acts",
            "call couts me {}",
        ]
    );
    refused(&server, &bot(), "read_mod", json!({ "id": "couts" })).await;
}

#[tokio::test]
async fn reads_and_takes_notes_only_where_they_are_shared() {
    let (api, server) = people(json!({}));
    assert_eq!(refused(&server, &s1(), "read_memory", json!({})).await, (said().unknown_tool)("read_memory"));
    let folder = tempfile::TempDir::new().unwrap();
    std::fs::write(folder.path().join("MEMORY.md"), "- [Stop](stop.md)").unwrap();
    std::fs::write(folder.path().join("stop.md"), "By its PID, never pkill.").unwrap();
    *api.shared_notes.borrow_mut() = Some(SharedNotes { folder: folder.path().to_owned(), before: folder.path().join("before") });
    assert_eq!(ok(&server, &s1(), "read_memory", json!({})).await, "- [Stop](stop.md)");
    assert_eq!(ok(&server, &s1(), "read_memory", json!({ "name": "stop" })).await, "By its PID, never pkill.");
    assert_eq!(ok(&server, &s1(), "read_memory", json!({ "query": "pkill" })).await, "- [stop](stop.md)\n  By its PID, never pkill.");
    assert_eq!(ok(&server, &s1(), "read_memory", json!({ "query": "unicorn" })).await, (said().no_note_found)("unicorn"));
    assert_eq!(refused(&server, &s1(), "read_memory", json!({ "name": "../stop" })).await, (said().no_note)("../stop"));
    refused(&server, &session_of("child"), "read_memory", json!({})).await;
    let note = json!({ "name": "release-day", "title": "Release day", "description": "Never on a Friday", "content": "Thursday, since the outage." });
    assert_eq!(ok(&server, &s1(), "save_memory", note.clone()).await, (said().note_saved)("release-day"));
    assert!(ok(&server, &s1(), "read_memory", json!({})).await.ends_with("- [Release day](release-day.md): Never on a Friday"));
    assert!(ok(&server, &s1(), "read_memory", json!({ "name": "release-day" })).await.contains("Thursday, since the outage."));
    assert_eq!(refused(&server, &s1(), "save_memory", note.clone()).await, (said().note_exists)("release-day"));
    assert_eq!(refused(&server, &s1(), "save_memory", json!({ "name": "../x" })).await, said().note_name);
    refused(&server, &session_of("child"), "save_memory", note.clone()).await;
    api.sessions.borrow_mut().iter_mut().for_each(|session| session.permission_mode = "plan".into());
    assert_eq!(refused(&server, &s1(), "save_memory", note).await, said().planning);
}
