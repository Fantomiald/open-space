//! The tools that follow and tidy the sessions.

use serde_json::{Value, json};

use super::*;
use crate::mcp::server::tools_for;

fn names(caller: &Caller) -> Vec<String> {
    tools_for(caller, &[], false, &[], Default::default()).iter().map(|tool| tool["name"].as_str().unwrap().to_owned()).collect()
}

fn resting(id: &str, spawned_by: Option<&str>) -> Value {
    let mut session = json!({ "id": id, "name": id, "state": "wait" });
    if let Some(parent) = spawned_by {
        session["spawnedBy"] = json!(parent);
    }
    session
}

/// lets the external program alone follow the sessions and answer them, never a request for keys
#[tokio::test]
async fn follows_and_answers_from_outside() {
    let (api, server) = made();
    for never in ["answer_permission", "stop_session"] {
        assert!(!names(&s1()).contains(&never.to_owned()));
    }
    refused(&server, &s1(), "answer_permission", json!({ "sessionId": "s5", "requestId": "r1", "decision": "allow" })).await;

    let listed = answer(&server, &EXTERNAL, "list_sessions", json!({})).await;
    let kinds: Vec<&str> = listed[0]["waitsFor"].as_array().unwrap().iter().map(|each| each["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["permission", "question", "keys"]);
    assert_eq!(listed[0]["lastWords"], "Plan ready.");
    assert_eq!(listed[0]["trigger"], "Jira");
    assert_eq!(listed[0]["address"], "Jira 3");
    assert_eq!(listed[0]["since"], "1970-01-01T00:00:00.000Z");
    assert_eq!(listed[0]["waitsFor"][2], json!({ "requestId": "r3", "kind": "keys", "note": said().keys_in_page }));

    let wait = |request: &str, extra: Value| {
        let mut args = json!({ "sessionId": "s5", "requestId": request });
        args.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        args
    };
    refused(&server, &EXTERNAL, "answer_permission", wait("r1", json!({ "decision": "always" }))).await;
    refused(&server, &EXTERNAL, "answer_permission", wait("nope", json!({ "decision": "allow" }))).await;
    refused(&server, &EXTERNAL, "answer_permission", wait("r2", json!({ "answers": { "Which?": 3 } }))).await;
    ok(&server, &EXTERNAL, "answer_permission", wait("r1", json!({ "decision": "allow" }))).await;
    ok(&server, &EXTERNAL, "answer_permission", wait("r2", json!({ "answers": { "Which?": "A" } }))).await;
    refused(&server, &EXTERNAL, "answer_permission", wait("r3", json!({ "decision": "allow" }))).await;
    ok(&server, &EXTERNAL, "send_message", json!({ "sessionId": "s5", "text": "Go" })).await;
    refused(&server, &EXTERNAL, "send_message", json!({ "sessionId": "s5", "text": "  " })).await;
    let stopped = ok(&server, &EXTERNAL, "stop_session", json!({ "sessionId": "s5" })).await;
    assert!(stopped.contains("keeps its place") && stopped.contains("rest_session"), "{stopped}");
    assert_eq!(refused(&server, &EXTERNAL, "stop_session", json!({ "sessionId": "nope" })).await, (said().no_session)("nope"));
    ok(&server, &EXTERNAL, "rest_session", json!({ "sessionId": "s5" })).await;
    refused(&server, &EXTERNAL, "rest_session", json!({ "sessionId": "nope" })).await;
    assert_eq!(done(&api), ["answer s5 r1 allow", r#"reply s5 r2 {"Which?":"A"}"#, "send s5 Go", "stop s5", "rest s5"]);
}

/// lists a session under the title the user sees, and still finds it by its number
#[tokio::test]
async fn lists_a_session_under_its_title() {
    let (_, server) = among(vec![json!({ "id": "s7", "name": "Session 10", "title": "Checkout bug", "state": "wait" })]);
    for asked in ["Checkout bug", "session 10", "s7"] {
        let found = answer(&server, &EXTERNAL, "list_sessions", json!({ "ids": [asked] })).await;
        assert_eq!(found[0]["name"], "Checkout bug", "{asked}");
    }
    for part in ["checkout", "session 1"] {
        let found = answer(&server, &EXTERNAL, "list_sessions", json!({ "name": part })).await;
        assert_eq!(found[0]["id"], "s7", "{part}");
    }
    let unsorted = answer(&server, &EXTERNAL, "list_section", json!({ "section": "" })).await;
    assert_eq!(unsorted["entries"][0]["name"], "Checkout bug");
}

/// gives rest_session to those who follow the sessions; a session rests any that is not at work, a run only its own
#[tokio::test]
async fn rests_a_session_that_is_not_at_work() {
    for caller in [EXTERNAL, bot(), s1()] {
        assert!(names(&caller).contains(&"rest_session".to_owned()));
    }
    let mut run = resting("run", None);
    run["trigger"] = json!({ "id": "abcdef1234", "name": "Jira" });
    let mut busy = resting("busy", None);
    busy["state"] = json!("work");
    let (api, server) = among(vec![resting("s1", None), resting("child", Some("s1")), resting("stranger", Some("s7")), run, busy]);
    ok(&server, &s1(), "rest_session", json!({ "sessionId": "child" })).await;
    ok(&server, &s1(), "rest_session", json!({ "sessionId": "stranger" })).await;
    assert_eq!(refused(&server, &s1(), "rest_session", json!({ "sessionId": "busy" })).await, said().rest_busy);
    assert_eq!(refused(&server, &session_of("run"), "rest_session", json!({ "sessionId": "stranger" })).await, said().not_your_session);
    refused(&server, &s1(), "rest_session", json!({ "sessionId": "s1" })).await;
    assert_eq!(refused(&server, &s1(), "rest_session", json!({ "sessionId": "nope" })).await, (said().no_session)("nope"));
    ok(&server, &EXTERNAL, "rest_session", json!({ "sessionId": "stranger" })).await;
    assert_eq!(done(&api), ["rest child", "rest stranger", "rest stranger"]);
}

/// lets a messenger's agent follow, write to and stop the sessions, send files, but never answer them; a session send files too
#[tokio::test]
async fn a_chat_follows_and_sends_files() {
    let (api, server) = made();
    let given = names(&bot());
    for name in ["list_sessions", "send_message", "stop_session", "set_remote", "send_file", "create_session"] {
        assert!(given.contains(&name.to_owned()), "{name}");
    }
    assert!(!given.contains(&"answer_permission".to_owned()));
    refused(&server, &bot(), "answer_permission", json!({ "sessionId": "s5", "requestId": "r1", "decision": "allow" })).await;
    refused(&server, &bot(), "create_trigger", json!({ "name": "Push", "prompt": "Go", "kind": "cron", "allowedTools": ["Edit"] })).await;
    ok(&server, &bot(), "set_remote", json!({ "sessionId": "s5", "enabled": true })).await;
    ok(&server, &bot(), "send_file", json!({ "path": "/work/app/shot.png" })).await;
    ok(&server, &s1(), "send_file", json!({ "path": "/work/app/report.pdf" })).await;
    ok(&server, &s1(), "send_file", json!({ "path": "/work/app/a.png", "bot": "@work_team_bot" })).await;
    let unknown = refused(&server, &s1(), "send_file", json!({ "path": "/work/app/a.png", "bot": "Perso" })).await;
    assert!(unknown.contains("Work"), "{unknown}");
    assert_eq!(done(&api), ["remote s5 true", "file bot00001 /work/app/shot.png", "file bot00001 /work/app/report.pdf", "file bot00001 /work/app/a.png"]);
    api.captions.borrow_mut().clear();
    ok(&server, &s1(), "send_file", json!({ "path": "/work/app/a.png", "caption": "x".repeat(1500) })).await;
    assert_eq!(*api.captions.borrow(), ["x".repeat(1500)], "a long caption is not cut");
}

/// reads set_remote's enabled as a boolean, "true" and "false" included, and refuses anything else
#[tokio::test]
async fn reads_enabled_as_a_boolean() {
    let (api, server) = made();
    for (enabled, shown) in [(json!("true"), "on"), (json!("False"), "off"), (json!(false), "off")] {
        assert_eq!(ok(&server, &bot(), "set_remote", json!({ "sessionId": "s5", "enabled": enabled })).await, shown);
    }
    refused(&server, &bot(), "set_remote", json!({ "sessionId": "s5", "enabled": "yes" })).await;
    refused(&server, &bot(), "set_remote", json!({ "sessionId": "s5" })).await;
    assert_eq!(done(&api), ["remote s5 true", "remote s5 false", "remote s5 false"]);
}

/// tells who sent a message, so that a bot follows the answer
#[tokio::test]
async fn tells_who_sent_a_message() {
    let (api, server) = made();
    ok(&server, &bot(), "send_message", json!({ "sessionId": "s5", "text": "go on" })).await;
    assert_eq!(*api.senders.borrow(), [bot()]);
}

/// signs what a session writes to another with its name, apart from the words
#[tokio::test]
async fn signs_a_message_from_a_session() {
    let (api, server) = made();
    *api.sessions.borrow_mut() = vec![fake::session(resting("s1", None)), fake::session(resting("s5", None))];
    ok(&server, &s1(), "send_message", json!({ "sessionId": "s5", "text": "ready?" })).await;
    assert_eq!(done(&api), ["send s5 from s1 (s1) ready?"]);
}

/// passes a bot's words through its relay, and no one else's
#[tokio::test]
async fn relays_a_bots_words_only() {
    let (api, server) = made();
    api.relays.set(true);
    ok(&server, &bot(), "send_message", json!({ "sessionId": "s5", "text": "go push" })).await;
    ok(&server, &EXTERNAL, "send_message", json!({ "sessionId": "s5", "text": "go push" })).await;
    assert_eq!(done(&api), ["send s5 go push [relayed]", "send s5 go push"]);
}

/// renames another session or a pipeline run
#[tokio::test]
async fn renames_a_session_or_a_run() {
    let (api, server) = made();
    ok(&server, &s1(), "rename_session", json!({ "name": "PROJ-1", "sessionId": "s5" })).await;
    ok(&server, &EXTERNAL, "rename_session", json!({ "name": "PROJ-2", "sessionId": "s5" })).await;
    ok(&server, &s1(), "rename_session", json!({ "name": "PROJ-3", "runId": "run1" })).await;
    refused(&server, &s1(), "rename_session", json!({ "name": "PROJ-4", "sessionId": "nope" })).await;
    refused(&server, &s1(), "rename_session", json!({ "name": "PROJ-4", "runId": "nope" })).await;
    refused(&server, &EXTERNAL, "rename_session", json!({ "name": "PROJ-4" })).await;
    assert_eq!(done(&api), ["rename s5 PROJ-1", "rename s5 PROJ-2", "rename run run1 PROJ-3"]);
}

/// lets a session rename itself, and a trigger's run say it is done
#[tokio::test]
async fn renames_itself_and_finishes_a_run() {
    let (api, server) = made();
    assert!(names(&s1()).contains(&"finish_run".to_owned()) && !names(&EXTERNAL).contains(&"finish_run".to_owned()));
    ok(&server, &session_of("s5"), "rename_session", json!({ "name": " PROJ-1549 " })).await;
    refused(&server, &session_of("s5"), "rename_session", json!({ "name": " " })).await;
    assert_eq!(refused(&server, &s1(), "finish_run", json!({})).await, said().not_arun);
    ok(&server, &session_of("s5"), "finish_run", json!({})).await;
    assert_eq!(done(&api), ["rename s5 PROJ-1549", "finish s5 false"]);
}

/// lets a session tag itself, added to the tags it has, and take a tag off
#[tokio::test]
async fn tags_itself() {
    let (api, server) = made();
    let run = session_of("s5");
    refused(&server, &EXTERNAL, "tag_session", json!({ "tag": "paroles" })).await;
    assert_eq!(answer(&server, &run, "tag_session", json!({ "tag": " paroles " })).await, json!({ "tags": ["paroles"] }));
    refused(&server, &run, "tag_session", json!({ "tag": " " })).await;
    refused(&server, &run, "tag_session", json!({})).await;
    refused(&server, &run, "tag_session", json!({ "tag": "Paroles" })).await;
    assert_eq!(answer(&server, &run, "tag_session", json!({ "tag": "mode, karaoké" })).await, json!({ "tags": ["paroles", "mode karaoké"] }));
    refused(&server, &run, "tag_session", json!({ "tag": "pdf", "remove": true })).await;
    assert_eq!(answer(&server, &run, "tag_session", json!({ "tag": "Paroles", "remove": true })).await, json!({ "tags": ["mode karaoké"] }));
    assert_eq!(done(&api), ["tags s5 paroles", "tags s5 paroles|mode karaoké", "tags s5 mode karaoké"]);
}

/// lists short for a session and a chat, whole by id, and as before for the external program
#[tokio::test]
async fn lists_sessions_short_or_whole() {
    let (_, server) = made();
    let blocks = async |caller: &Caller, args: Value| -> Vec<String> {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "list_sessions", "arguments": args } });
        let result = server.handle(caller, &body.to_string()).await.json.unwrap()["result"].clone();
        result["content"].as_array().unwrap().iter().map(|block| block["text"].as_str().unwrap().to_owned()).collect()
    };
    let row = json!({ "id": "s5", "name": "Hugo", "address": "Jira 3", "state": "perm", "cwd": "/work/app", "waitsFor": ["permission", "question", "keys"] });
    let today = blocks(&EXTERNAL, json!({})).await;
    assert_eq!(today.len(), 1);
    let whole = parsed(&today[0]);
    assert_eq!(today[0], crate::base::json::stringify_pretty(&whole));
    let keys: Vec<&String> = whole[0].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["id", "name", "address", "cwd", "state", "since", "trigger", "remote", "account", "waitsFor", "lastWords"]);
    for caller in [s1(), bot()] {
        let short = blocks(&caller, json!({})).await;
        assert_eq!(parsed(&short[0]), json!([row]));
        assert!(short[1].starts_with("1 of 1 shown. Left out: ") && short[1].contains("ids: [\"<id or name>\"] gives those whole"), "{}", short[1]);
        assert_eq!(parsed(&blocks(&caller, json!({ "ids": ["s5"] })).await[0]), whole);
    }
    assert_eq!(parsed(&blocks(&EXTERNAL, json!({ "full": false })).await[0]), json!([row]));
    assert_eq!(parsed(&ok(&server, &s1(), "list_sessions", json!({ "state": "work" })).await), json!([]));
    assert_eq!(parsed(&ok(&server, &s1(), "list_sessions", json!({ "state": "perm" })).await).as_array().unwrap().len(), 1);
}

/// lets a session list the others, without the hidden ones that ask nothing
#[tokio::test]
async fn hides_the_hidden_that_ask_nothing() {
    let (_, server) = among(vec![
        json!({ "id": "a", "name": "Ada", "state": "wait" }),
        json!({ "id": "b", "name": "Bob", "state": "wait", "hidden": true }),
        json!({ "id": "c", "name": "Cy", "state": "perm", "hidden": true }),
        json!({ "id": "d", "name": "Di", "state": "closed" }),
    ]);
    let ids = async |caller: &Caller| -> Vec<String> {
        parsed(&ok(&server, caller, "list_sessions", json!({})).await).as_array().unwrap().iter().map(|each| each["id"].as_str().unwrap().to_owned()).collect()
    };
    let shown = answer(&server, &EXTERNAL, "list_sessions", json!({})).await;
    assert_eq!(shown.as_array().unwrap().iter().map(|each| each["id"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(ids(&s1()).await, ["a", "c"]);
    for asked in ["b", "Bob"] {
        assert_eq!(refused(&server, &s1(), "list_sessions", json!({ "ids": [asked] })).await, format!("Not found: {asked}. Call list_sessions without ids to see them all."));
    }
}

/// tags any session, tunes and duplicates those a session started, and any from outside
#[tokio::test]
async fn tags_any_and_tunes_and_duplicates_its_own() {
    let (api, server) = among(vec![
        json!({ "id": "s1", "name": "Ada", "permissionMode": "auto" }),
        json!({ "id": "child", "name": "Bob", "spawnedBy": "s1", "permissionMode": "acceptEdits" }),
        json!({ "id": "stranger", "name": "Cy", "spawnedBy": "s7", "permissionMode": "manual" }),
    ]);
    let call = async |caller: Caller, name: &str, args: Value| tool(&server, &caller, name, args).await;
    assert_eq!(answer(&server, &s1(), "tag_session", json!({ "sessionId": "child", "tag": "qa" })).await, json!({ "tags": ["qa"] }));
    assert_eq!(answer(&server, &s1(), "tag_session", json!({ "sessionId": "stranger", "tag": "design" })).await, json!({ "tags": ["design"] }));
    assert!(!call(EXTERNAL, "tag_session", json!({ "sessionId": "stranger", "tag": "qa" })).await.1);
    assert!(!call(s1(), "tag_session", json!({ "sessionId": "child", "dismissSuggested": true })).await.1);
    assert!(!call(s1(), "tag_session", json!({ "sessionId": "stranger", "dismissSuggested": true })).await.1);
    assert!(call(EXTERNAL, "tag_session", json!({ "sessionId": "nope", "tag": "qa" })).await.1);
    ok(&server, &s1(), "tune_session", json!({ "sessionId": "child", "model": "opus", "effort": "high", "permissionMode": "plan" })).await;
    assert_eq!(refused(&server, &s1(), "tune_session", json!({ "sessionId": "child", "permissionMode": "auto" })).await, said().session_mode_up);
    refused(&server, &s1(), "tune_session", json!({ "sessionId": "stranger", "model": "opus" })).await;
    refused(&server, &s1(), "tune_session", json!({ "sessionId": "child", "effort": "huge" })).await;
    refused(&server, &s1(), "tune_session", json!({ "sessionId": "child", "permissionMode": "bypassPermissions" })).await;
    assert_eq!(refused(&server, &s1(), "tune_session", json!({ "sessionId": "child" })).await, said().no_tune);
    ok(&server, &EXTERNAL, "tune_session", json!({ "sessionId": "stranger", "permissionMode": "auto" })).await;
    assert_eq!(answer(&server, &s1(), "duplicate_session", json!({ "sessionId": "child" })).await, json!({ "id": "s10", "name": "Copy" }));
    refused(&server, &s1(), "duplicate_session", json!({ "sessionId": "stranger" })).await;
    ok(&server, &EXTERNAL, "duplicate_session", json!({ "sessionId": "stranger" })).await;
    assert!(!names(&bot()).iter().any(|name| ["tag_session", "tune_session", "duplicate_session", "rename_tag"].contains(&name.as_str())));
    assert_eq!(
        done(&api),
        [
            "tags child qa",
            "tags stranger design",
            "tags stranger design|qa",
            "dismiss child",
            "dismiss stranger",
            r#"tune child {"model":"opus","effort":"high","permissionMode":"plan"}"#,
            r#"tune stranger {"permissionMode":"auto"}"#,
            "duplicate child",
            "duplicate stranger",
        ]
    );
}

/// renames a tag everywhere
#[tokio::test]
async fn renames_a_tag() {
    let (api, server) = made();
    ok(&server, &s1(), "rename_tag", json!({ "from": "paroles", "to": "lyrics" })).await;
    ok(&server, &EXTERNAL, "rename_tag", json!({ "from": "a", "to": "A " })).await;
    refused(&server, &s1(), "rename_tag", json!({ "from": "lyrics", "to": " lyrics " })).await;
    refused(&server, &s1(), "rename_tag", json!({ "from": "lyrics" })).await;
    assert_eq!(done(&api), ["retag paroles lyrics", "retag a A"]);
}

/// lets a run finish quietly, with nothing for the user, only when it says so
#[tokio::test]
async fn finishes_quietly_only_when_asked() {
    let (api, server) = made();
    let run = session_of("s5");
    assert_eq!(ok(&server, &run, "finish_run", json!({ "quiet": true })).await, said().finishing_quietly);
    for args in [json!({ "quiet": false }), json!({ "quiet": "yes" }), json!({})] {
        assert_eq!(ok(&server, &run, "finish_run", args).await, said().finishing);
    }
    assert_eq!(done(&api), ["finish s5 true", "finish s5 false", "finish s5 false", "finish s5 false"]);
}

/// lets a session say what it leaves pending, and nobody else
#[tokio::test]
async fn says_what_it_leaves_pending() {
    let (api, server) = made();
    assert!(!names(&EXTERNAL).contains(&"set_pending".to_owned()));
    assert_eq!(ok(&server, &s1(), "set_pending", json!({ "items": ["Pas poussé", " "] })).await, "saved");
    ok(&server, &s1(), "set_pending", json!({ "items": [] })).await;
    // a call made before the tool's schema came: never read as clearing the list
    assert_eq!(refused(&server, &s1(), "set_pending", json!({})).await, said().no_items);
    refused(&server, &EXTERNAL, "set_pending", json!({ "items": ["x"] })).await;
    assert_eq!(done(&api), [r#"pending s1 ["Pas poussé"," "]"#, "pending s1 []"]);
    assert_eq!(ok(&server, &s1(), "set_pending", json!({ "items": vec!["a"; 9] })).await, "saved the first 8 lines");
    *api.removed_pending.borrow_mut() = vec!["PR à ouvrir".into(), "Clé".into()];
    assert_eq!(
        ok(&server, &s1(), "set_pending", json!({ "items": ["PR à ouvrir"] })).await,
        "saved; left out, the user removed them and does not want them again: PR à ouvrir | Clé"
    );
}
