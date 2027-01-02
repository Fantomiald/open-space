//! The old `messages.test.ts`, and the tests of the other files of server/ that check what a page sends.

use serde_json::{Value, json};
use shared::accounts::secrets::MAX_SECRET_LENGTH;

use super::*;
use crate::base::json::{parse, stringify};

const HOME: &str = "/home/sam";

/// The message as the rest of the server gets it, `null` when it is dropped.
fn read(raw: Value) -> Value {
    parse_client_message(&raw, HOME).map_or(Value::Null, |message| parse(&stringify(&message)).unwrap())
}

#[track_caller]
fn gives(raw: Value, message: Value) {
    assert_eq!(read(raw.clone()), message, "{raw}");
}

#[track_caller]
fn kept(raw: Value) {
    gives(raw.clone(), raw);
}

#[track_caller]
fn refused(raw: Value) {
    gives(raw, Value::Null);
}

fn of(t: &str, mut fields: Value) -> Value {
    fields["t"] = t.into();
    fields
}

/// `{ ...base, ...changes }`.
fn with(base: &Value, changes: Value) -> Value {
    let mut out = base.clone();
    for (key, value) in changes.as_object().unwrap() {
        out[key] = value.clone();
    }
    out
}

fn without(base: &Value, key: &str) -> Value {
    let mut out = base.clone();
    out.as_object_mut().unwrap().remove(key);
    out
}

/// takes a phone’s push subscription to a known push service only, its keys checked
#[test]
fn takes_a_push_subscription() {
    let keys = json!({ "p256dh": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4", "auth": "BTBZMqHH6r4Tts7J_aSIgg" });
    let endpoint = "https://web.push.apple.com/QHx";
    let subscribe = |subscription: Value| json!({ "t": "pushSubscribe", "subscription": subscription });
    gives(subscribe(json!({ "endpoint": endpoint, "keys": keys, "expirationTime": null })), subscribe(json!({ "endpoint": endpoint, "keys": keys })));
    refused(subscribe(json!({ "endpoint": "https://192.168.1.10/push", "keys": keys })));
    refused(subscribe(json!({ "endpoint": endpoint, "keys": { "p256dh": keys["p256dh"] } })));
    refused(subscribe(json!({ "endpoint": endpoint, "keys": with(&keys, json!({ "auth": "x".repeat(5000) })) })));
}

/// reads that a tab of this computer was just touched, as true only
#[test]
fn reads_a_touched_tab() {
    kept(json!({ "t": "presence", "active": true, "input": true }));
    gives(json!({ "t": "presence", "active": true, "input": "yes" }), json!({ "t": "presence", "active": true }));
}

/// takes the browser of the accounts a session uses, a known one only
#[test]
fn takes_the_browser_of_the_accounts() {
    kept(json!({ "t": "accountsBrowser", "sessionId": "s1", "browser": "chrome" }));
    refused(json!({ "t": "accountsBrowser", "sessionId": "s1", "browser": "firefox" }));
    refused(json!({ "t": "accountsBrowser", "browser": "chrome" }));
}

/// reads openTerminal with or without a session, and nothing else
#[test]
fn reads_open_terminal() {
    kept(json!({ "t": "openTerminal" }));
    kept(json!({ "t": "openTerminal", "sessionId": "s1" }));
    // no path from the client
    gives(json!({ "t": "openTerminal", "sessionId": "s1", "folder": "/etc" }), json!({ "t": "openTerminal", "sessionId": "s1" }));
    refused(json!({ "t": "openTerminal", "sessionId": "../x" }));
    refused(json!({ "t": "openTerminal", "sessionId": 5 }));
}

/// reads a request to stop a background task of a session
#[test]
fn reads_stop_task_and_worker() {
    kept(json!({ "t": "stopTask", "sessionId": "s1", "taskId": "bgj07aynt" }));
    refused(json!({ "t": "stopTask", "sessionId": "s1" }));
    refused(json!({ "t": "stopTask", "sessionId": "s1", "taskId": 7 }));
    refused(json!({ "t": "stopTask", "taskId": "bgj07aynt" }));
    kept(json!({ "t": "stopWorker", "sessionId": "s1", "workerId": "w1" }));
    refused(json!({ "t": "stopWorker", "sessionId": "s1" }));
}

/// reads a change of model or effort, and refuses an unknown effort
#[test]
fn reads_a_change_of_model_or_effort() {
    let tune = |change: Value| with(&json!({ "t": "tune", "sessionId": "s1" }), change);
    kept(tune(json!({ "model": "sonnet" })));
    kept(tune(json!({ "model": "", "effort": "" })));
    kept(tune(json!({ "effort": "xhigh" })));
    refused(tune(json!({ "effort": "turbo" })));
    kept(tune(json!({ "ultracode": true })));
    refused(tune(json!({ "ultracode": "yes" })));
    kept(tune(json!({ "fastMode": true })));
    refused(tune(json!({ "fastMode": "on" })));
    kept(tune(json!({ "permissionMode": "plan" })));
    refused(tune(json!({ "permissionMode": "bypassPermissions" })));
    refused(tune(json!({ "model": "--settings x" })));
    refused(tune(json!({})));
}

/// accepts every well-formed message
#[test]
fn accepts_every_well_formed_message() {
    let create = |options: Value| json!({ "t": "create", "options": options });
    kept(create(json!({ "cwd": "/a/b", "ref": "3f1b9c0e-12ab" })));
    for reference in [json!(""), json!("a b"), json!("x".repeat(65)), json!(3)] {
        refused(create(json!({ "cwd": "/a/b", "ref": reference })));
    }
    kept(create(json!({ "cwd": "/a/b", "provider": "codex" })));
    refused(create(json!({ "cwd": "/a/b", "provider": "openai" })));
    kept(create(json!({ "cwd": "/a/b", "provider": "claude" })));
    kept(create(json!({ "cwd": "/a/b", "model": "haiku", "permissionMode": "plan", "name": "Zoé", "text": "/kit:new" })));
    kept(create(json!({ "cwd": "/a", "effort": "max", "ultracode": true })));
    refused(create(json!({ "cwd": "/a", "effort": "turbo" })));
    refused(create(json!({ "cwd": "/a", "ultracode": 1 })));
    kept(create(json!({ "cwd": "/a", "fastMode": true })));
    refused(create(json!({ "cwd": "/a", "fastMode": 1 })));
    kept(json!({ "t": "reply", "sessionId": "s1", "requestId": "r-1", "answers": { "Which one?": "A, B" } }));
    kept(json!({ "t": "send", "sessionId": "abc-123", "text": "hello" }));
    kept(json!({ "t": "answer", "sessionId": "s1", "requestId": "r-1", "decision": "always" }));
    kept(json!({ "t": "interrupt", "sessionId": "s1" }));
    gives(json!({ "t": "log", "sessionId": "s1", "after": 12.9 }), json!({ "t": "log", "sessionId": "s1", "after": 12 }));
    kept(json!({ "t": "directories" }));
    gives(json!({ "t": "updateClaude", "extra": 1 }), json!({ "t": "updateClaude" }));
    gives(json!({ "t": "updateAgent", "cli": "codex", "extra": 1 }), json!({ "t": "updateAgent", "cli": "codex" }));
    refused(json!({ "t": "updateAgent", "cli": "../codex" }));
    gives(json!({ "t": "claudeLogin", "email": "x" }), json!({ "t": "claudeLogin" }));
    kept(json!({ "t": "claudeLogout" }));
    kept(json!({ "t": "restartOutdated" }));
    kept(json!({ "t": "restartApp" }));
}

/// accepts pictures with a message or a new session, and drops the message when one is not right
#[test]
fn accepts_pictures() {
    let image = json!({ "mediaType": "image/png", "data": "iVBORw0KGgo=" });
    let send = |text: &str, images: Value| json!({ "t": "send", "sessionId": "s1", "text": text, "images": images });
    kept(send("", json!([image])));
    kept(json!({ "t": "create", "options": { "cwd": "/a", "images": [image] } }));
    refused(send("a", json!([with(&image, json!({ "mediaType": "image/svg+xml" }))]))); // no SVG
    refused(send("a", json!([with(&image, json!({ "data": "not base64!" }))])));
    refused(send("a", Value::Array(vec![image.clone(); 9]))); // too many
    gives(send("a", json!([])), json!({ "t": "send", "sessionId": "s1", "text": "a" }));
}

/// drops anything that is not an object with a known type
#[test]
fn drops_what_has_no_known_type() {
    for raw in [json!(null), json!("send"), json!(42), json!([]), json!({}), json!({ "t": 1 }), json!({ "t": "nope" }), json!({ "t": "send" })] {
        refused(raw);
    }
}

/// takes a long pasted text (a log, a document)
#[test]
fn takes_a_long_pasted_text() {
    kept(json!({ "t": "send", "sessionId": "s1", "text": "x".repeat(100_000) }));
}

/// refuses malformed fields
#[test]
fn refuses_malformed_fields() {
    refused(json!({ "t": "send", "sessionId": "../../x", "text": "a" }));
    refused(json!({ "t": "send", "sessionId": "s1", "text": 5 }));
    refused(json!({ "t": "send", "sessionId": "s1", "text": "x".repeat(500_001) }));
    refused(json!({ "t": "answer", "sessionId": "s1", "requestId": "r", "decision": "maybe" }));
    refused(json!({ "t": "rename", "sessionId": "s1", "name": "x".repeat(MAX_NAME + 1) }));
    refused(json!({ "t": "create", "options": {} }));
    refused(json!({ "t": "create", "options": { "cwd": "/a", "permissionMode": "bypassPermissions" } }));
    for answers in [json!({}), json!({ "q": 3 }), json!({ "a": "1", "b": "2", "c": "3", "d": "4", "e": "5" })] {
        refused(json!({ "t": "reply", "sessionId": "s1", "requestId": "r", "answers": answers }));
    }
}

/// takes a session made in the background for a pipeline only
#[test]
fn takes_a_background_session() {
    kept(json!({ "t": "create", "options": { "cwd": "/a", "background": "pipeline" } }));
    kept(json!({ "t": "create", "options": { "cwd": "/a", "background": "automation" } }));
    kept(json!({ "t": "create", "options": { "cwd": "/a", "background": "dashboard" } }));
    refused(json!({ "t": "create", "options": { "cwd": "/a", "background": true } }));
}

/// takes a mod made in the background, as true only
#[test]
fn takes_a_background_mod() {
    kept(json!({ "t": "createMod", "text": "x", "background": true }));
    kept(json!({ "t": "createMod", "text": "x", "banner": true }));
    kept(json!({ "t": "changeMod", "id": "sales", "text": "bigger" }));
    refused(json!({ "t": "changeMod", "id": "../sales", "text": "bigger" }));
    refused(json!({ "t": "changeMod", "id": "sales", "text": " " }));
    gives(json!({ "t": "createMod", "text": "x", "background": "yes" }), json!({ "t": "createMod", "text": "x" }));
}

/// refuses model values that could be mistaken for a flag
#[test]
fn refuses_a_model_that_looks_like_a_flag() {
    let create = |model: &str| json!({ "t": "create", "options": { "cwd": "/a", "model": model } });
    refused(create("--dangerously-skip-permissions"));
    refused(create("a b"));
    for model in ["claude-haiku-5-5", "opus[1m]", ""] {
        kept(create(model));
    }
}

/// floors a negative or missing log cursor to 0
#[test]
fn floors_the_log_cursor() {
    let from_the_start = json!({ "t": "log", "sessionId": "s1", "after": 0 });
    gives(json!({ "t": "log", "sessionId": "s1", "after": -5 }), from_the_start.clone());
    gives(json!({ "t": "log", "sessionId": "s1" }), from_the_start);
}

/// reads a side question, trimmed, and refuses an empty one
#[test]
fn reads_a_side_question() {
    gives(json!({ "t": "aside", "sessionId": "s1", "question": "  où en es-tu ? " }), json!({ "t": "aside", "sessionId": "s1", "question": "où en es-tu ?" }));
    refused(json!({ "t": "aside", "sessionId": "s1", "question": "   " }));
    kept(json!({ "t": "asideClose", "sessionId": "s1" }));
}

/// accepts a search with a bounded query and a costs request, and drops the malformed ones
#[test]
fn accepts_a_search_and_costs() {
    kept(json!({ "t": "search", "id": 3, "query": "pack zen" }));
    refused(json!({ "t": "search", "id": -1, "query": "x" }));
    refused(json!({ "t": "search", "id": 1.5, "query": "x" }));
    refused(json!({ "t": "search", "id": 1 }));
    refused(json!({ "t": "search", "id": 1, "query": "x".repeat(201) }));
    kept(json!({ "t": "costs" }));
    kept(json!({ "t": "costs", "fresh": true }));
    gives(json!({ "t": "costs", "fresh": "yes" }), json!({ "t": "costs" }));
}

/// takes a search of the paths "@" offers, in a session’s folder or a folder, and drops the malformed ones
#[test]
fn takes_a_search_of_paths() {
    kept(json!({ "t": "findPaths", "id": 4, "query": "src/comp", "sessionId": "s1" }));
    kept(json!({ "t": "findPaths", "id": 0, "query": "", "cwd": "~/work/demo" }));
    let find = |fields: Value| of("findPaths", fields);
    refused(find(json!({ "id": 1, "query": "x" }))); // a session or a folder
    refused(find(json!({ "id": 1, "query": "x", "sessionId": "s1", "cwd": "/a" }))); // not both
    refused(find(json!({ "id": 1, "query": "x", "sessionId": "../s1" })));
    refused(find(json!({ "id": 1, "query": "x", "cwd": "" })));
    refused(find(json!({ "id": -1, "query": "x", "sessionId": "s1" })));
    refused(find(json!({ "id": 2.5, "query": "x", "sessionId": "s1" })));
    refused(find(json!({ "id": 1, "sessionId": "s1" })));
    refused(find(json!({ "id": 1, "query": "x".repeat(1025), "sessionId": "s1" })));
    kept(json!({ "t": "findPaths", "id": 4, "query": "a", "sessionId": "s1", "filesOnly": true }));
    kept(json!({ "t": "searchText", "id": 4, "query": "total(", "sessionId": "s1" }));
    refused(json!({ "t": "searchText", "id": 4, "query": "x".repeat(201), "sessionId": "s1" }));
    refused(json!({ "t": "searchText", "id": 4, "query": "x" }));
}

#[test]
fn takes_a_file_to_open_in_an_editor() {
    kept(json!({ "t": "openIn", "sessionId": "s1", "target": "zed" }));
    kept(json!({ "t": "openIn", "sessionId": "s1", "target": "zed", "file": { "path": "src/a.ts" } }));
    kept(json!({ "t": "openIn", "sessionId": "s1", "target": "vscode", "file": { "root": "/work/app", "path": "src/a.ts", "line": 12 } }));
    for file in [json!({}), json!({ "path": "../a" }), json!({ "path": "a", "line": 0 }), json!({ "path": "a", "line": 1.5 }), json!("a")] {
        refused(json!({ "t": "openIn", "sessionId": "s1", "target": "zed", "file": file }));
    }
}

/// takes the worktree messages with a sane branch name, and drops the others
#[test]
fn takes_the_worktree_messages() {
    let id = "abc-1";
    let isolate = |isolate: Value| json!({ "t": "create", "options": { "cwd": "/p", "isolate": isolate } });
    kept(isolate(json!({})));
    kept(isolate(json!({ "base": "release/2.0" })));
    refused(isolate(json!({ "base": "--force" })));
    refused(isolate(json!({ "base": "a..b" })));
    // a branch with accents is a branch; a space or a control character is not
    kept(isolate(json!({ "base": "fonctionnalité" })));
    refused(isolate(json!({ "base": "a b" })));
    refused(isolate(json!({ "base": "a\nb" })));
    kept(json!({ "t": "forget", "sessionId": id, "branch": "keep" }));
    refused(json!({ "t": "forget", "sessionId": id, "branch": "burn" }));
    kept(json!({ "t": "branch", "sessionId": id, "action": "merge" }));
    kept(json!({ "t": "branch", "sessionId": id, "action": "queue" }));
    kept(json!({ "t": "branch", "sessionId": id, "action": "leaveQueue" }));
    refused(json!({ "t": "branch", "sessionId": id, "action": "push" }));
    kept(json!({ "t": "folderInfo", "cwd": "/p" }));
    let head = "a".repeat(40);
    let clean = |branches: Value| json!({ "t": "cleanBranches", "cwd": "/p", "branches": branches });
    kept(clean(json!([{ "branch": "os/lina", "folder": null, "head": head, "dirty": 0 }, { "branch": "", "folder": "/p/.claude/worktrees/x", "head": head, "dirty": 2 }])));
    refused(clean(json!([{ "branch": "", "folder": null, "head": head, "dirty": 0 }])));
    refused(clean(json!([{ "branch": "-D", "folder": null, "head": head, "dirty": 0 }])));
    // what the page saw of it must come with it
    refused(clean(json!([{ "branch": "os/lina", "folder": null }])));
    refused(clean(json!([{ "branch": "os/lina", "folder": null, "head": "HEAD", "dirty": 0 }])));
}

/// takes a mod’s settings with a known icon and pace, a trigger id or null, and distinct variables, and drops the others
#[test]
fn takes_a_mods_settings() {
    let settings = json!({ "name": " Tickets ", "description": "", "icon": "list", "refresh": 300, "refreshTrigger": null, "env": [{ "name": "TOKEN", "value": "" }] });
    let configure = |settings: Value| json!({ "t": "configureMod", "id": "tickets", "settings": settings });
    gives(configure(settings.clone()), configure(with(&settings, json!({ "name": "Tickets" }))));
    for wrong in [
        json!({ "name": "  " }),
        json!({ "icon": "unicorn" }),
        json!({ "refresh": 42 }),
        json!({ "refreshTrigger": "../x" }),
        json!({ "env": [{ "name": "bad name", "value": "x" }] }),
        json!({ "env": [{ "name": "A", "value": "1" }, { "name": "A", "value": "2" }] }),
    ] {
        refused(configure(with(&settings, wrong)));
    }
    refused(configure(without(&settings, "refreshTrigger")));
    assert_eq!(read(configure(with(&settings, json!({ "refreshTrigger": "916f9cd5fbc90b8c" }))))["t"], "configureMod");
    refused(json!({ "t": "configureMod", "id": "../x", "settings": settings }));
    kept(json!({ "t": "modEnv", "id": "tickets" }));
}

/// keep the size a pty takes, and drop one that is no number
#[test]
fn keeps_the_size_a_pty_takes() {
    gives(
        json!({ "t": "terminalOpen", "sessionId": "s1", "requestId": "r-1", "cols": 100.4, "rows": 30 }),
        json!({ "t": "terminalOpen", "sessionId": "s1", "requestId": "r-1", "cols": 100, "rows": 30 }),
    );
    // a hidden panel measures nothing
    gives(json!({ "t": "terminalResize", "terminalId": "t-1", "cols": 0, "rows": 9999 }), json!({ "t": "terminalResize", "terminalId": "t-1", "cols": 2, "rows": 300 }));
    refused(json!({ "t": "terminalResize", "terminalId": "t-1", "cols": "80", "rows": 24 }));
    refused(json!({ "t": "terminalResize", "terminalId": "t-1", "cols": null, "rows": 24 }));
    let run = |run: Value| json!({ "t": "terminalOpen", "sessionId": "s1", "requestId": "r-1", "cols": 100, "rows": 30, "run": run });
    kept(run(json!({ "name": "dev", "command": "npm run dev" })));
    for odd in [json!("npm run dev"), json!({ "name": "dev" }), json!({ "name": "", "command": "x" }), json!({ "name": "dev", "command": "x".repeat(8001) })] {
        refused(run(odd));
    }
    let point = |x: Value| json!({ "t": "pointElement", "sessionId": "s1", "lane": 0, "x": x, "y": 0.5, "pick": true });
    kept(point(json!(0.25)));
    for odd in [json!(-0.1), json!(1.5), json!("0.5"), Value::Null] {
        refused(point(odd));
    }
    kept(json!({ "t": "projectCommands", "sessionId": "s1" }));
    kept(json!({ "t": "stopServer", "sessionId": "s1", "port": 5173 }));
    for port in [json!(0), json!(65_536), json!("5173"), json!(51.5), Value::Null] {
        refused(json!({ "t": "stopServer", "sessionId": "s1", "port": port }));
    }
    refused(json!({ "t": "terminalOpen", "cols": 80, "rows": 24, "requestId": "r-1" }));
    refused(json!({ "t": "terminalOpen", "sessionId": "s1", "cols": 80, "rows": 24 })); // the page waits for an answer it can match
    refused(json!({ "t": "terminalOpen", "sessionId": "s1", "requestId": "x".repeat(101), "cols": 80, "rows": 24 }));
}

/// take keys up to the paste limit and no more
#[test]
fn takes_keys_up_to_the_paste_limit() {
    let input = |data: Value| json!({ "t": "terminalInput", "terminalId": "t-1", "data": data });
    kept(input(json!("ls\r")));
    kept(input(json!("x".repeat(65_536))));
    refused(input(json!("x".repeat(65_537))));
    refused(input(json!(12)));
}

/// name a tab by an identifier only
#[test]
fn names_a_tab_by_an_identifier() {
    kept(json!({ "t": "terminalAttach", "terminalId": "t-1" }));
    refused(json!({ "t": "terminalClose", "terminalId": "../x" }));
    refused(json!({ "t": "terminalDetach" }));
}

/// says which kind of device it is for, and nothing else is taken
#[test]
fn says_which_kind_of_device_an_offer_is_for() {
    for kind in ["mobile", "computer"] {
        kept(json!({ "t": "deviceOffer", "via": "tailscale", "kind": kind }));
    }
    refused(json!({ "t": "deviceOffer", "via": "tailscale" }));
    refused(json!({ "t": "deviceOffer", "via": "tailscale", "kind": "server" }));
}

/// is a message of its own, and carries nothing else
#[test]
fn unlinks_the_computer_that_asks() {
    gives(json!({ "t": "unlinkMe", "id": "another" }), json!({ "t": "unlinkMe" }));
}

fn about_a_folder() -> [Value; 7] {
    [
        json!({ "t": "create", "options": { "cwd": "/w" } }),
        json!({ "t": "directories" }),
        json!({ "t": "conversations", "cwd": "/w" }),
        json!({ "t": "folderInfo", "cwd": "/w" }),
        json!({ "t": "branches", "cwd": "/w" }),
        json!({ "t": "cleanBranches", "cwd": "/w", "branches": [] }),
        json!({ "t": "findPaths", "id": 1, "query": "a", "cwd": "/w" }),
    ]
}

const MACHINE: &str = "abcdefgh";

/// is kept on what is about a folder
#[test]
fn keeps_the_machine_of_a_folder() {
    for message in about_a_folder() {
        kept(with(&message, json!({ "machine": MACHINE })));
    }
}

/// drops the whole message when it is not one: it would run here
#[test]
fn drops_a_message_with_a_wrong_machine() {
    for message in about_a_folder() {
        for bad in [json!(""), json!("ABCDEFGH"), json!("abc"), json!(7), json!(null)] {
            refused(with(&message, json!({ "machine": bad })));
        }
    }
    refused(json!({ "t": "findPaths", "id": 1, "query": "a", "sessionId": "s1", "machine": MACHINE })); // a session says its machine itself
}

/// is linked, renamed, tried again and removed by its own messages
#[test]
fn takes_the_messages_of_the_machines() {
    for message in [
        json!({ "t": "machineLink", "address": "https://box.example.ts.net/computer#a.b" }),
        json!({ "t": "machineLinkCancel" }),
        json!({ "t": "machineRename", "id": MACHINE, "name": "Office" }),
        json!({ "t": "machineRemove", "id": MACHINE }),
        json!({ "t": "machineRetry", "id": MACHINE }),
    ] {
        kept(message);
    }
    refused(json!({ "t": "machineLink" }));
    refused(json!({ "t": "machineLink", "address": "x".repeat(501) }));
    refused(json!({ "t": "machineRename", "id": MACHINE, "name": "  " }));
    refused(json!({ "t": "machineRemove", "id": "../x" }));
    refused(json!({ "t": "machineRetry" }));
}

/// take each thing the page asks for a session
#[test]
fn takes_what_the_page_asks_of_the_mac_apps() {
    for action in ["on", "off", "install", "check", "askScreen", "askAccessibility", "openScreen", "openAccessibility"] {
        kept(json!({ "t": "computer", "sessionId": "s1", "action": action }));
    }
    kept(json!({ "t": "computerStop", "sessionId": "s1" }));
    kept(json!({ "t": "computerForget", "bundleId": "com.apple.Notes" }));
    for answer in ["allow", "refuse", "always"] {
        kept(json!({ "t": "computerAnswer", "sessionId": "s1", "cardId": "c-1", "answer": answer }));
    }
}

/// drop an unknown action or answer, and an id that is not one
#[test]
fn drops_an_unknown_action_of_the_mac_apps() {
    for message in [
        json!({ "t": "computer", "sessionId": "s1", "action": "click" }),
        // the pause is gone: there is nothing to resume
        json!({ "t": "computer", "sessionId": "s1", "action": "resume" }),
        json!({ "t": "computer", "sessionId": "s1" }),
        json!({ "t": "computer", "sessionId": 1, "action": "on" }),
        json!({ "t": "computerAnswer", "sessionId": "s1", "cardId": "c-1", "answer": "forever" }),
        json!({ "t": "computerForget" }),
        json!({ "t": "computerForget", "bundleId": "" }),
        json!({ "t": "computerAnswer", "sessionId": "s1", "cardId": 7, "answer": "allow" }),
        json!({ "t": "computerAnswer", "sessionId": "s1", "answer": "allow" }),
        json!({ "t": "computerAnswer", "cardId": "c-1", "answer": "allow" }),
        json!({ "t": "computerStop", "sessionId": { "id": "s1" } }),
        json!({ "t": "computerStop" }),
    ] {
        refused(message);
    }
}

// the old `accounts.test.ts`

/// checks the colour the page sends
#[test]
fn checks_the_colour_the_page_sends() {
    kept(json!({ "t": "accountColor", "id": "", "color": "pink" }));
    refused(json!({ "t": "accountColor", "id": "", "color": "red" }));
    refused(json!({ "t": "accountColor", "id": "../x", "color": "pink" }));
}

/// checks what the page sends
#[test]
fn checks_the_accounts_the_page_sends() {
    gives(json!({ "t": "addAccount", "name": " Taf " }), json!({ "t": "addAccount", "name": "Taf" }));
    refused(json!({ "t": "addAccount", "name": "" }));
    kept(json!({ "t": "removeAccount", "id": "taf" }));
    kept(json!({ "t": "addServer", "name": "mine", "url": "https://mcp.example.com/mcp", "key": "made-up", "header": "X-Api-Key" }));
    refused(json!({ "t": "addServer", "name": "mine", "url": "https://mcp.example.com/mcp", "key": "made-up", "header": "X: y" }));
    kept(json!({ "t": "addCommand", "name": "mine", "command": "KEY=made-up npx -y notes" }));
    for line in ["", "npx a | sh", "KEY=x", "npx \"a"] {
        refused(json!({ "t": "addCommand", "name": "mine", "command": line }));
    }
    kept(json!({ "t": "importServer", "from": "codex", "name": "notes" }));
    refused(json!({ "t": "importServer", "from": "/etc", "name": "notes" }));
    kept(json!({ "t": "removeAgentAccount", "cli": "acp-codex--2" }));
    for other in ["codex", "acp-goose", "acp-codex--../x", "acp-opencode--2", ""] {
        refused(json!({ "t": "removeAgentAccount", "cli": other }));
        refused(json!({ "t": "agentAccountKey", "cli": other, "key": "made-up" }));
    }
    refused(json!({ "t": "agentAccountKey", "cli": "acp-gemini--2", "key": " " }));
    refused(json!({ "t": "removeAccount", "id": "../x" }));
    refused(json!({ "t": "accountLogin", "id": "" }));
    gives(json!({ "t": "renameAccount", "id": "", "name": " Perso " }), json!({ "t": "renameAccount", "id": "", "name": "Perso" }));
    kept(json!({ "t": "renameAccount", "id": "", "name": "" }));
    refused(json!({ "t": "renameAccount", "id": "taf", "name": " " }));
    refused(json!({ "t": "renameAccount", "id": "../x", "name": "X" }));
    kept(json!({ "t": "sessionAccount", "sessionId": "0f8fad5b-d9cb-469f-a165-70867728950e", "account": "" }));
    refused(json!({ "t": "create", "options": { "cwd": "/x", "account": "Bad Id" } }));
    let added = read(json!({ "t": "addApiAccount", "name": " DeepSeek ", "api": { "provider": "deepseek", "budget": 20 }, "key": " sk-1 " }));
    assert_eq!(
        (&added["name"], &added["key"], &added["api"]["budget"], &added["api"]["url"]),
        (&json!("DeepSeek"), &json!("sk-1"), &json!(20), &json!("https://api.deepseek.com/anthropic"))
    );
    refused(json!({ "t": "addApiAccount", "name": "X", "api": { "provider": "deepseek" }, "key": "" }));
    refused(json!({ "t": "addApiAccount", "name": "X", "api": { "provider": "nope" }, "key": "k" }));
    // a local model is added without a key
    let local = read(json!({ "t": "addApiAccount", "name": "Ollama", "api": { "provider": "ollama", "models": { "opus": "qwen3-coder" } } }));
    assert_eq!((&local["key"], &local["api"]["url"]), (&json!("ollama"), &json!("http://localhost:11434")));
    // a remote endpoint still needs its key
    refused(json!({ "t": "addApiAccount", "name": "X", "api": { "provider": "custom", "url": "https://llm.example.org" } }));
    let updated = read(json!({ "t": "updateApiAccount", "id": "deepseek", "api": { "provider": "deepseek" } }));
    assert_eq!((&updated["t"], updated.get("key")), (&json!("updateApiAccount"), None));
}

// the old `agents.test.ts`

/// takes the agents messages from the page
#[test]
fn takes_the_agents_messages() {
    let agent = json!({ "id": "abc123", "name": "Zed", "role": "", "prompt": "", "model": "", "effort": "", "skills": [] });
    assert_eq!(read(json!({ "t": "saveAgent", "agent": agent }))["agent"]["id"], "abc123");
    refused(json!({ "t": "saveAgent", "agent": with(&agent, json!({ "id": "../x" })) }));
    kept(json!({ "t": "resetAgent", "id": "designer" }));
    kept(json!({ "t": "removeAgent", "id": "abc123" }));
}

// the old `browser.test.ts`

/// keeps clicks inside the picture and known actions only
#[test]
fn keeps_clicks_inside_the_picture() {
    let input = |input: Value| json!({ "t": "browserInput", "sessionId": "s1", "input": input });
    let click = json!({ "kind": "mouse", "type": "mousePressed", "x": 0.5, "y": 0.25, "button": "left", "clicks": 1, "modifiers": 8 });
    gives(input(click.clone()), with(&input(click), json!({ "lane": 0 })));
    refused(input(json!({ "kind": "mouse", "type": "mousePressed", "x": 2, "y": 0, "button": "left" })));
    refused(input(json!({ "kind": "mouse", "type": "drag", "x": 0, "y": 0, "button": "left" })));
    let navigate = json!({ "t": "browser", "sessionId": "s1", "action": { "kind": "navigate", "url": "localhost:3000" } });
    gives(navigate.clone(), with(&navigate, json!({ "lane": 0 })));
    refused(json!({ "t": "browser", "sessionId": "s1", "action": { "kind": "eval" } }));
    kept(json!({ "t": "browser", "sessionId": "s1", "lane": 3, "action": { "kind": "reload" } }));
}

// the old `files.test.ts`

/// takes only paths from the session’s folder
#[test]
fn takes_only_paths_of_the_sessions_folder() {
    kept(json!({ "t": "listFolder", "sessionId": "s1", "folder": "" }));
    kept(json!({ "t": "readFile", "sessionId": "s1", "path": "src/a.ts" }));
    for bad in ["../a", "src/../../a", "/etc/passwd", "a\\b", ""] {
        refused(json!({ "t": "readFile", "sessionId": "s1", "path": bad }));
    }
    refused(json!({ "t": "fileAction", "sessionId": "s1", "action": { "kind": "rename", "path": "a", "name": "../b" } }));
    refused(json!({ "t": "writeFile", "sessionId": "s1", "path": "a", "text": "x", "version": "nope" }));
}

// the old `journal.test.ts`

/// takes only plain names and a version or null from the page
#[test]
fn takes_only_plain_note_names() {
    kept(json!({ "t": "writeNote", "name": "a.md", "text": "x", "version": null }));
    kept(json!({ "t": "readNote", "name": "atlas.md" }));
    refused(json!({ "t": "readNote", "name": "../etc/passwd.md" }));
    refused(json!({ "t": "readNote", "name": "a/b.md" }));
    refused(json!({ "t": "writeNote", "name": "a.md", "text": "x" })); // a version is required (null for a new note)
    refused(json!({ "t": "writeNote", "name": "a.md", "text": "x", "version": "nope" }));
}

/// takes renames, deletes and searches of plain names only
#[test]
fn takes_renames_deletes_and_searches_of_notes() {
    kept(json!({ "t": "renameNote", "name": "a.md", "newName": "b.md" }));
    refused(json!({ "t": "renameNote", "name": "a.md", "newName": "../b.md" }));
    refused(json!({ "t": "renameNote", "name": "a.md", "newName": "a.md" }));
    kept(json!({ "t": "deleteNote", "name": "a.md" }));
    refused(json!({ "t": "deleteNote", "name": "/etc/a.md" }));
    kept(json!({ "t": "searchNotes", "query": "widget" }));
    refused(json!({ "t": "searchNotes", "query": "x".repeat(201) }));
}

// the old `key-file.test.ts`

/// takes valid keys from the page only
#[test]
fn takes_valid_trigger_keys() {
    kept(json!({ "t": "triggerKeys", "id": "abc12345", "entries": [{ "name": "TOKEN", "value": "v" }] }));
    refused(json!({ "t": "triggerKeys", "id": "abc12345", "entries": [{ "name": "bad name", "value": "v" }] }));
    refused(json!({ "t": "triggerKeys", "id": "abc12345", "entries": [] }));
    kept(json!({ "t": "forgetTriggerKey", "id": "abc12345", "name": "TOKEN" }));
}

// the old `secrets.test.ts`

/// accepts keys from the page, with valid names only
#[test]
fn accepts_keys_with_valid_names() {
    kept(json!({ "t": "secrets", "sessionId": "s1", "requestId": "secrets-1", "entries": [{ "name": "TOKEN", "value": " padded " }] }));
    refused(json!({ "t": "secrets", "sessionId": "s1", "entries": [{ "name": "1BAD", "value": "x" }] }));
    refused(json!({ "t": "secrets", "sessionId": "s1", "entries": [] }));
    kept(json!({ "t": "forgetSecrets", "sessionId": "s1" }));
    refused(json!({ "t": "forgetSecrets", "sessionId": "s1", "names": ["a b"] }));
}

// the old `teams.test.ts`

const RUN: &str = "abcdef1234567890";

/// takes the team messages from the page
#[test]
fn takes_the_team_messages() {
    kept(json!({ "t": "approveTeamMember", "runId": RUN, "memberId": "m2" }));
    gives(
        json!({ "t": "approveTeamMember", "runId": RUN, "memberId": "m2", "go": false, "words": " not yet " }),
        json!({ "t": "approveTeamMember", "runId": RUN, "memberId": "m2", "go": false, "words": "not yet" }),
    );
    kept(json!({ "t": "sendBackTeamMember", "runId": RUN, "memberId": "m2", "note": "fix the euros" }));
    refused(json!({ "t": "sendBackTeamMember", "runId": RUN, "memberId": "../", "note": "" }));
    refused(json!({ "t": "launchTeam", "id": "../x", "task": "a" }));
}

/// takes the reopen and relaunch messages from the page
#[test]
fn takes_reopen_and_relaunch() {
    kept(json!({ "t": "reopenTeamRun", "runId": RUN }));
    kept(json!({ "t": "relaunchTeamMember", "runId": RUN, "memberId": "m2" }));
    refused(json!({ "t": "relaunchTeamMember", "runId": RUN, "memberId": "../" }));
    kept(json!({ "t": "skipTeamMember", "runId": RUN, "memberId": "r2" }));
    refused(json!({ "t": "skipTeamMember", "runId": RUN, "memberId": "../" }));
}

/// takes the stop, continue and launch account messages from the page
#[test]
fn takes_stop_continue_and_launch_account() {
    kept(json!({ "t": "haltTeamRun", "runId": RUN }));
    kept(json!({ "t": "continueTeamRun", "runId": RUN }));
    kept(json!({ "t": "launchTeam", "id": RUN, "task": "x", "account": "main" }));
    // the default account, picked for this launch or saved on the pipeline
    kept(json!({ "t": "launchTeam", "id": RUN, "task": "x", "account": "" }));
    let team = json!({ "name": "Ship", "cwd": "/w", "account": "", "lead": { "name": "Nora", "effort": "" }, "members": [] });
    assert_eq!(read(json!({ "t": "saveTeam", "team": team }))["team"]["account"], "");
    gives(json!({ "t": "launchTeam", "id": RUN, "task": "x", "account": "../" }), json!({ "t": "launchTeam", "id": RUN, "task": "x" }));
}

// the old `vault.test.ts`

/// takes a scope per key, keys of the vault handed over, and the settings’ changes, nothing else
#[test]
fn takes_a_scope_per_key() {
    gives(
        json!({ "t": "secrets", "sessionId": "s1", "requestId": "secrets-1", "entries": [{ "name": "A", "value": "v", "scope": "project" }, { "name": "B", "value": "w", "scope": "session" }], "stored": ["C"], "always": true }),
        json!({ "t": "secrets", "sessionId": "s1", "requestId": "secrets-1", "entries": [{ "name": "A", "value": "v", "scope": "project" }, { "name": "B", "value": "w" }], "stored": ["C"], "always": true }),
    );
    kept(json!({ "t": "secrets", "sessionId": "s1", "requestId": "secrets-1", "entries": [], "stored": ["C"] }));
    refused(json!({ "t": "secrets", "sessionId": "s1", "entries": [{ "name": "A", "value": "v", "scope": "trigger" }] }));
    refused(json!({ "t": "secrets", "sessionId": "s1", "entries": [], "stored": [] }));
    kept(json!({ "t": "saveKey", "name": "A", "value": "v", "scope": { "kind": "project", "path": "/repo/app" } }));
    refused(json!({ "t": "saveKey", "name": "A", "value": "v", "scope": { "kind": "mod", "id": "x" } })); // a mod's variables are set in its settings
    kept(json!({ "t": "replaceKey", "id": "a1-b2", "value": "v" }));
    refused(json!({ "t": "deleteKey", "id": "../x" }));
    refused(json!({ "t": "replaceKey", "id": "a1", "value": "x".repeat(MAX_SECRET_LENGTH + 1) }));
}

// what the TypeScript does without a test of its own

/// The budget of an account is `Number(value)` there: a list of one reads as what it holds.
#[test]
fn reads_a_budget_as_javascript_does() {
    let add = |budget: Value| read(json!({ "t": "addApiAccount", "name": "API", "key": "k", "api": { "provider": "deepseek", "budget": budget } }))["api"]["budget"].clone();
    for (sent, read) in [(json!([null]), json!(0)), (json!([""]), json!(0)), (json!([12]), json!(12)), (json!(["7"]), json!(7)), (json!([[3]]), json!(3))] {
        assert_eq!(add(sent.clone()), read, "{sent}");
    }
    for refused in [json!([true]), json!([1, 2]), json!([{}])] {
        assert_eq!(add(refused.clone()), Value::Null, "{refused}");
    }
}

/// Nothing of a refused or a taken message says a key: `Debug` of what is read hides them.
#[test]
fn hides_what_it_read_of_a_key() {
    for raw in [
        json!({ "t": "saveKey", "name": "A", "value": "sk-hidden", "scope": { "kind": "all" } }),
        json!({ "t": "secrets", "sessionId": "s1", "entries": [{ "name": "A", "value": "sk-hidden" }] }),
        json!({ "t": "machineLink", "address": "https://box.example.ts.net/computer#sk-hidden" }),
        json!({ "t": "connectMod", "id": "jira", "env": [{ "name": "TOKEN", "value": "sk-hidden" }] }),
        json!({ "t": "addServer", "name": "mine", "url": "https://mcp.example.com/mcp?key=sk-hidden" }),
        json!({ "t": "saveMessenger", "messenger": { "token": format!("123456:sk-hidden{}", "a".repeat(30)) } }),
    ] {
        let message = parse_client_message(&raw, HOME).expect("taken");
        assert!(!format!("{message:?}").contains("sk-hidden"), "{message:?}");
    }
}

/// A request for a session is named in its refusal, so that the page stops waiting for that one.
#[test]
fn names_the_request_it_refuses() {
    let told = |raw: Value| parse(&stringify(&refusal(&parse_client_message(&raw, HOME).unwrap(), "No room left"))).unwrap();
    assert_eq!(told(json!({ "t": "create", "options": { "cwd": "/a", "ref": "r1" } })), json!({ "t": "toast", "kind": "error", "text": "No room left", "ref": "r1" }));
    for raw in [json!({ "t": "create", "options": { "cwd": "/a" } }), json!({ "t": "interrupt", "sessionId": "s1" })] {
        assert_eq!(told(raw), json!({ "t": "toast", "kind": "error", "text": "No room left" }));
    }
}

// what arrived on main after the server was rewritten (server/messages.test.ts, git-messages.test.ts)

/// reads that a page runs in a web browser, as true only
#[test]
fn reads_a_page_in_a_browser() {
    kept(json!({ "t": "presence", "active": false, "inBrowser": true }));
    gives(json!({ "t": "presence", "active": false, "inBrowser": 1 }), json!({ "t": "presence", "active": false }));
    kept(json!({ "t": "unread", "sessionId": "s1" }));
}

/// reads going back before a message, by its number only
#[test]
fn reads_going_back_before_a_message() {
    gives(json!({ "t": "rewind", "sessionId": "s1", "before": 3, "files": true, "ref": "x" }), json!({ "t": "rewind", "sessionId": "s1", "before": 3, "files": true }));
    for before in [json!(0), json!(1.5), json!("2"), json!(null), json!(9_007_199_254_740_993_u64)] {
        refused(json!({ "t": "rewind", "sessionId": "s1", "before": before, "files": true }));
    }
    refused(json!({ "t": "rewind", "sessionId": "s1", "before": 3 }));
    kept(json!({ "t": "previewRewind", "sessionId": "s1", "before": 2 }));
    kept(json!({ "t": "undoRewind", "sessionId": "s1" }));
    kept(json!({ "t": "fork", "sessionId": "s1", "before": null }));
    refused(json!({ "t": "fork", "sessionId": "s1" }));
    kept(json!({ "t": "retry", "sessionId": "s1" }));
    kept(json!({ "t": "retry", "sessionId": "s1", "model": "" }));
    kept(json!({ "t": "retry", "sessionId": "s1", "model": "opus" }));
    refused(json!({ "t": "retry", "sessionId": "s1", "model": "--evil" }));
    kept(json!({ "t": "showVersion", "sessionId": "s1", "version": 0 }));
    refused(json!({ "t": "showVersion", "sessionId": "s1", "version": -1 }));
}

/// takes a mod of the catalogue, its connection and the calls of its page
#[test]
fn takes_a_mod_of_the_catalogue() {
    kept(json!({ "t": "installMod", "entry": "kanban" }));
    refused(json!({ "t": "installMod", "entry": "../kanban" }));
    kept(json!({ "t": "installMod", "entry": "sentry", "another": true }));
    kept(json!({ "t": "updateMod", "id": "kanban" }));
    refused(json!({ "t": "updateMod", "id": 42 }));
    gives(
        json!({ "t": "connectMod", "id": "jira", "env": [{ "name": "TOKEN", "value": "x", "more": 1 }] }),
        json!({ "t": "connectMod", "id": "jira", "env": [{ "name": "TOKEN", "value": "x" }] }),
    );
    refused(json!({ "t": "connectMod", "id": "jira", "env": [{ "name": "TOKEN", "value": "x" }, { "name": "TOKEN", "value": "y" }] }));
    refused(json!({ "t": "connectMod", "id": "jira" }));
    gives(
        json!({ "t": "connectMod", "id": "sentry", "connection": "0123456789abcdef", "env": [] }),
        json!({ "t": "connectMod", "id": "sentry", "connection": "0123456789abcdef" }),
    );
    kept(json!({ "t": "connectMod", "id": "github", "connection": "gh" }));
    refused(json!({ "t": "connectMod", "id": "sentry", "connection": "../x" }));
    kept(json!({ "t": "disconnectMod", "id": "jira" }));
    kept(json!({ "t": "modCall", "id": "jira", "call": "a-1", "operation": "issues", "args": { "mine": true } }));
    refused(json!({ "t": "modCall", "id": "jira", "call": "a-1", "operation": "../x", "args": {} }));
    refused(json!({ "t": "modCall", "id": "jira", "call": "a-1", "operation": "issues", "args": [] }));
    refused(json!({ "t": "modCall", "id": "jira", "call": "a-1", "operation": "issues", "args": { "text": "x".repeat(200_000) } }));
}

/// takes a mod’s logo: a shipped one, a small PNG, or none
#[test]
fn takes_a_mods_logo() {
    let settings = json!({ "name": "Tickets", "description": "", "icon": "rocket", "refresh": 300, "refreshTrigger": null, "env": [] });
    let configure = |settings: Value| json!({ "t": "configureMod", "id": "tickets", "settings": settings });
    kept(configure(settings.clone()));
    for logo in [json!(null), json!("github"), json!("data:image/png;base64,iVBORw0KGgo=")] {
        kept(configure(with(&settings, json!({ "logo": logo }))));
    }
    for logo in [json!("unicorn"), json!("logo.png"), json!("data:image/svg+xml;base64,PHN2Zz4="), json!(4), json!(format!("data:image/png;base64,{}", "A".repeat(60_000)))] {
        refused(configure(with(&settings, json!({ "logo": logo }))));
    }
}

/// tells a device beside the session’s own, in the simulator’s messages only
#[test]
fn tells_a_device_beside_the_sessions_own() {
    let action = json!({ "kind": "home" });
    kept(json!({ "t": "simulator", "sessionId": "s1.2", "action": action, "all": true }));
    gives(
        json!({ "t": "simulatorInput", "sessionId": "s1.1", "input": { "kind": "key", "key": "Tab" }, "all": "yes" }),
        json!({ "t": "simulatorInput", "sessionId": "s1.1", "input": { "kind": "key", "key": "Tab" } }),
    );
    for session in ["s1.3", "s1.0", "s1.1.1", ".1", "s1."] {
        refused(json!({ "t": "simulator", "sessionId": session, "action": action }));
    }
    refused(json!({ "t": "changes", "sessionId": "s1.1" }));
}

/// keeps what is known of the simulator’s settings, and refuses what a command could take for something else
#[test]
fn takes_the_settings_of_the_simulator() {
    let message = |action: Value| json!({ "t": "simulatorSettings", "sessionId": "s1", "action": action });
    let (payload, bundle) = (r#"{"aps":{"alert":"a"}}"#, "com.exemple.randos");
    for action in [
        json!({ "kind": "read" }),
        json!({ "kind": "read", "bundleId": bundle }),
        json!({ "kind": "appearance", "value": "dark" }),
        json!({ "kind": "contrast", "on": true }),
        json!({ "kind": "textSize", "value": "large" }),
        json!({ "kind": "place", "place": "City Run" }),
        json!({ "kind": "place", "place": null }),
        json!({ "kind": "permission", "bundleId": bundle, "permission": "photos", "answer": "ask" }),
        json!({ "kind": "askAgain", "bundleId": bundle }),
        json!({ "kind": "notify", "bundleId": bundle, "payload": payload }),
        json!({ "kind": "open", "url": "randos://1" }),
        json!({ "kind": "media", "uploads": ["a/b.png"] }),
        json!({ "kind": "erase" }),
    ] {
        gives(message(with(&action, json!({ "extra": 1 }))), message(action.clone()));
    }
    gives(message(json!({ "kind": "place", "place": " 45.18 , 5.72 " })), message(json!({ "kind": "place", "place": "45.18,5.72" })));
    for action in [
        json!({ "kind": "appearance", "value": "blue" }),
        json!({ "kind": "read", "bundleId": "-x" }),
        json!({ "kind": "place", "place": "--x,1" }),
        json!({ "kind": "place", "place": "95,1" }),
        json!({ "kind": "permission", "bundleId": "-all", "permission": "photos", "answer": "ask" }),
        json!({ "kind": "permission", "bundleId": bundle, "permission": "all", "answer": "granted" }),
        json!({ "kind": "notify", "bundleId": bundle, "payload": "{}" }),
        json!({ "kind": "notify", "bundleId": bundle, "payload": "x" }),
        json!({ "kind": "notify", "bundleId": bundle, "payload": format!(r#"{{"aps":{{"alert":"{}"}}}}"#, "a".repeat(4100)) }),
        json!({ "kind": "open", "url": "file:///etc" }),
        json!({ "kind": "open", "url": "JavaScript:alert(1)" }),
        json!({ "kind": "open", "url": "-h" }),
        json!({ "kind": "media", "uploads": [] }),
    ] {
        refused(message(action));
    }
}

/// keeps what is known of the simulator’s app, and refuses what could read as an option or a path
#[test]
fn takes_the_app_of_the_simulator() {
    let message = |action: Value| json!({ "t": "simulatorApp", "sessionId": "s1", "action": action });
    let upload = "11111111-2222-3333-4444-555555555555";
    for action in [
        json!({ "kind": "launch" }),
        json!({ "kind": "choose", "app": ".:Randos", "configuration": "Release", "relaunch": true }),
        json!({ "kind": "open", "bundleId": "com.exemple.randos" }),
        json!({ "kind": "install", "upload": upload }),
    ] {
        gives(message(with(&action, json!({ "extra": 1 }))), message(action.clone()));
    }
    for action in [
        json!({ "kind": "exec" }),
        json!({ "kind": "open", "bundleId": "--console" }),
        json!({ "kind": "uninstall", "bundleId": "a b" }),
        json!({ "kind": "install", "upload": "../x" }),
        json!({ "kind": "choose", "configuration": "Debug; ls" }),
        json!({ "kind": "choose", "relaunch": "yes" }),
        json!(null),
    ] {
        refused(message(action));
    }
}

/// takes a device by its udid only, touches on the screen, known keys and bounded text
#[test]
fn takes_the_simulators_messages() {
    let udid = "AAAAAAAA-0000-0000-0000-000000000001";
    let action = |action: Value| json!({ "t": "simulator", "sessionId": "s1", "action": action });
    let input = |input: Value| json!({ "t": "simulatorInput", "sessionId": "s1", "input": input });
    kept(action(json!({ "kind": "start", "udid": udid })));
    kept(action(json!({ "kind": "copy", "udid": "avd:Pixel_9", "beside": true })));
    for wrong in [json!("booted"), json!("--set"), json!(format!("{udid} x")), json!("avd:-x"), json!(""), json!(3)] {
        refused(action(json!({ "kind": "start", "udid": wrong })));
    }
    gives(action(json!({ "kind": "home", "udid": udid })), action(json!({ "kind": "home" })));
    kept(action(json!({ "kind": "volumeUp" })));
    refused(action(json!({ "kind": "erase" })));
    gives(action(json!({ "kind": "fold", "to": "book", "udid": udid })), action(json!({ "kind": "fold", "to": "book" })));
    refused(action(json!({ "kind": "fold", "to": "45" })));
    kept(input(json!({ "kind": "touch", "type": "begin", "x": 0.5, "y": 1 })));
    kept(input(json!({ "kind": "pinch", "type": "end", "x": 0, "y": 0 })));
    gives(input(json!({ "kind": "wheel", "x": 0, "y": 0, "dx": 9, "dy": "a" })), input(json!({ "kind": "wheel", "x": 0, "y": 0, "dx": 1, "dy": 0 })));
    kept(input(json!({ "kind": "shortcut", "letter": "a" })));
    kept(input(json!({ "kind": "text", "text": "hi" })));
    for wrong in [
        json!({ "kind": "touch", "type": "begin", "x": 2, "y": 0 }),
        json!({ "kind": "touch", "type": "press", "x": 0, "y": 0 }),
        json!({ "kind": "key", "key": "F1" }),
        json!({ "kind": "shortcut", "letter": "Q!" }),
        json!({ "kind": "text", "text": "" }),
        json!({ "kind": "text", "text": "x".repeat(10_001) }),
    ] {
        refused(input(wrong));
    }
}

/// takes a tool of the catalogue, or a server by a plain name and an http(s) address
#[test]
fn takes_a_tool_or_a_server() {
    kept(json!({ "t": "tools" }));
    kept(json!({ "t": "tools", "again": true, "list": true }));
    gives(json!({ "t": "addTool", "tool": "linear", "url": "https://evil.example" }), json!({ "t": "addTool", "tool": "linear" }));
    kept(json!({ "t": "addTool", "tool": "figma", "account": "work" }));
    refused(json!({ "t": "addTool", "tool": "figma", "account": "../x" }));
    for tool in [json!("github"), json!("nope"), json!("__proto__"), json!(3)] {
        refused(json!({ "t": "addTool", "tool": tool }));
    }
    gives(
        json!({ "t": "addServer", "name": "mine", "url": "https://mcp.example.com/mcp", "headers": { "a": "b" } }),
        json!({ "t": "addServer", "name": "mine", "url": "https://mcp.example.com/mcp" }),
    );
    for url in ["--scope", "https://me:key@x.com", "https://me@x.com", "file:///etc/passwd", "https://x.com/#t", "https://x.com/a b", ""] {
        refused(json!({ "t": "addServer", "name": "mine", "url": url }));
    }
}

/// never touches Snowkite’s own servers nor the browsers’
#[test]
fn never_touches_snowkites_own_servers() {
    for name in ["open-space", "playwright", "shared-browser", "claude-in-chrome", "tester-browser-1", "a b", ""] {
        refused(json!({ "t": "addServer", "name": name, "url": "https://x.com" }));
        refused(json!({ "t": "removeServer", "name": name }));
        refused(json!({ "t": "serverLogin", "name": name, "account": "" }));
    }
}

/// names an account and a connection by their ids
#[test]
fn names_an_account_and_a_connection_by_their_ids() {
    for t in ["serverLogin", "serverLoginCancel", "serverLogout"] {
        kept(json!({ "t": t, "name": "linear", "account": "" }));
        refused(json!({ "t": t, "name": "linear", "account": "../x" }));
        refused(json!({ "t": t, "name": "linear" }));
    }
    kept(json!({ "t": "removeServer", "name": "linear" }));
    kept(json!({ "t": "connection", "id": "0123456789abcdef", "do": "login" }));
    refused(json!({ "t": "connection", "id": "0123456789abcdef", "do": "erase" }));
    refused(json!({ "t": "connection", "id": "../x", "do": "login" }));
    gives(
        json!({ "t": "nameConnection", "id": "0123456789abcdef", "label": "  Work \n  laptop " }),
        json!({ "t": "nameConnection", "id": "0123456789abcdef", "label": "Work laptop" }),
    );
}

/// keeps the servers hidden from an account, whatever else is sent
#[test]
fn keeps_the_servers_hidden_from_an_account() {
    let preferences = |preferences: Value| json!({ "t": "preferences", "preferences": preferences });
    let uses = json!({ "work": { "linear": "off", "atlassian": "0123456789abcdef", "x y": "off", "notion": "../x" }, "agent:codex": { "linear": "off" }, "agent:--x": { "linear": "off" }, "../x": { "linear": "off" } });
    gives(
        preferences(json!({ "toolUses": uses })),
        preferences(json!({ "toolUses": { "work": { "linear": "off", "atlassian": "0123456789abcdef" }, "agent:codex": { "linear": "off" } } })),
    );
    let hidden = json!({ "work": ["linear", "linear", "--x y", 4], "../x": ["linear"], "home": "linear" });
    gives(preferences(json!({ "hiddenServers": hidden })), preferences(json!({ "hiddenServers": { "work": ["linear"] } })));
}

/// takes a message to a pipeline that only carries pictures or files
#[test]
fn takes_a_pipeline_message_without_words() {
    let file = "0123456789abcdef/notes.txt";
    kept(json!({ "t": "teamSay", "runId": RUN, "text": "", "files": [file] }));
    refused(json!({ "t": "teamSay", "runId": RUN, "text": "  " }));
}

/// takes the saved keys linked to a trigger, by their ids
#[test]
fn takes_the_keys_linked_to_a_trigger() {
    kept(json!({ "t": "linkTriggerKeys", "id": "abcdef1234", "keys": ["a1-b2"] }));
    for keys in [json!([]), json!(["../x"]), json!("a1")] {
        refused(json!({ "t": "linkTriggerKeys", "id": "abcdef1234", "keys": keys }));
    }
}

/// reads what the Git panel asks: a path stays in its repository and out of its .git
#[test]
fn reads_what_the_git_panel_asks() {
    let root = if cfg!(windows) { "C:\\work\\web" } else { "/work/web" };
    let sha = "a".repeat(40);
    let act = |action: Value| json!({ "t": "gitAct", "sessionId": "s1", "id": "a1", "action": action });
    kept(json!({ "t": "git", "sessionId": "s1" }));
    kept(json!({ "t": "gitFiles", "sessionId": "s1", "root": root, "range": { "kind": "since", "sha": sha } }));
    gives(
        json!({ "t": "gitFiles", "sessionId": "s1", "root": root, "range": { "kind": "branch", "x": 1 } }),
        json!({ "t": "gitFiles", "sessionId": "s1", "root": root, "range": { "kind": "branch" } }),
    );
    refused(json!({ "t": "gitFiles", "sessionId": "s1", "root": root, "range": { "kind": "since", "sha": "HEAD" } }));
    refused(json!({ "t": "gitFiles", "sessionId": "s1", "root": "web", "range": { "kind": "branch" } }));
    gives(
        act(json!({ "kind": "commit", "root": root, "message": "x", "files": ["a"], "push": 1 })),
        act(json!({ "kind": "commit", "root": root, "message": "x", "files": ["a"], "push": false })),
    );
    for file in ["src/a.ts", "é [x].txt", "-odd"] {
        kept(act(json!({ "kind": "discard", "root": root, "path": file })));
    }
    for file in ["", "/etc/passwd", "../a", "a/../b", ".git/x", ".GIT/x", "a//b", "a\0b"] {
        refused(act(json!({ "kind": "discard", "root": root, "path": file })));
    }
    for action in [
        json!({ "kind": "seen", "point": "p1" }),
        json!({ "kind": "review" }),
        json!({ "kind": "review", "by": "codex" }),
        json!({ "kind": "commit", "root": root, "message": "x", "files": ["a"], "push": true, "branch": "fix/x" }),
        json!({ "kind": "push", "root": root }),
        json!({ "kind": "update", "root": root, "own": true }),
        json!({ "kind": "restore", "root": root, "undo": "u1" }),
        json!({ "kind": "suggest", "root": root, "files": ["a"], "for": "pullRequest" }),
        json!({ "kind": "open", "root": root, "title": "T", "body": "", "draft": true }),
        json!({ "kind": "settle", "root": root, "files": ["a"] }),
        json!({ "kind": "repair", "root": root, "output": "" }),
        json!({ "kind": "fixPoints", "root": root }),
        json!({ "kind": "passReview", "root": root }),
        json!({ "kind": "fly", "root": root, "on": true }),
        json!({ "kind": "flyOption", "root": root, "option": "review", "on": false }),
    ] {
        kept(act(action));
    }
    for action in [
        json!({ "kind": "commit", "root": root, "message": " ", "files": ["a"] }),
        json!({ "kind": "commit", "root": root, "message": "x", "files": ["../a"] }),
        json!({ "kind": "commit", "root": root, "message": "x", "files": ["a"], "branch": "-f" }),
        json!({ "kind": "push", "root": "web" }),
        json!({ "kind": "push", "root": format!("{root}/../etc") }),
        json!({ "kind": "reset", "root": root }),
        json!({ "kind": "review", "by": "a b" }),
        json!({ "kind": "fly", "root": root }),
        json!({ "kind": "flyOption", "root": root, "option": "all", "on": true }),
        json!({ "kind": "fixPoints", "root": "web" }),
        json!(null),
    ] {
        refused(act(action));
    }
}

/// reads what a pull request is asked: a merge names its commit, a review its event, its lines and its files
#[test]
fn reads_what_a_pull_request_is_asked() {
    let sha = "a".repeat(40);
    let url = "https://github.com/acme/app/pull/12";
    let act = |action: Value| json!({ "t": "prAct", "sessionId": "s1", "url": url, "id": "a1", "action": action });
    kept(json!({ "t": "pr", "sessionId": "s1", "url": url }));
    kept(json!({ "t": "pr", "sessionId": "s1", "url": url, "known": true }));
    kept(json!({ "t": "prFiles", "sessionId": "s1", "url": url }));
    refused(json!({ "t": "pr", "sessionId": "s1", "url": "x".repeat(2001) }));
    for action in [
        json!({ "kind": "triage" }),
        json!({ "kind": "mode", "mode": "auto" }),
        json!({ "kind": "option", "option": "merge", "on": true }),
        json!({ "kind": "fix", "items": ["check:tests"] }),
        json!({ "kind": "choose", "item": "conflict", "choice": "ours" }),
        json!({ "kind": "cancelFix" }),
        json!({ "kind": "push", "replies": { "T1": "done" } }),
        json!({ "kind": "reply", "thread": "T1", "text": "", "resolve": true }),
        json!({ "kind": "rerun", "check": "tests" }),
        json!({ "kind": "method", "method": "rebase" }),
        json!({ "kind": "merge", "method": "squash", "headSha": sha }),
        json!({ "kind": "merge", "method": "squash", "headSha": sha, "title": "Export (#7)", "body": "" }),
        json!({ "kind": "ready" }),
        json!({ "kind": "reopen" }),
        json!({ "kind": "askReview", "login": "octo" }),
        json!({ "kind": "review" }),
        json!({ "kind": "submitReview", "event": "APPROVE", "body": "", "points": [], "headSha": sha }),
        json!({ "kind": "submitReview", "event": "COMMENT", "body": "b", "points": [{ "path": "", "line": null, "text": "x" }, { "path": "a.ts", "line": 3, "text": "y" }], "headSha": sha }),
    ] {
        kept(act(action));
    }
    for action in [
        json!({ "kind": "merge", "method": "squash", "headSha": sha, "title": " " }),
        json!({ "kind": "merge", "method": "squash" }),
        json!({ "kind": "merge", "method": "force", "headSha": sha }),
        json!({ "kind": "fix", "items": [] }),
        json!({ "kind": "askReview", "login": "--x" }),
        json!({ "kind": "option", "option": "all", "on": true }),
        json!({ "kind": "submitReview", "event": "APPROVE", "body": "", "points": [{ "path": "../a", "line": 1, "text": "x" }], "headSha": sha }),
        json!({ "kind": "reply", "thread": "T", "text": "" }),
    ] {
        refused(act(action));
    }
}

/// says what was typed for a session, as its field takes it back
#[test]
fn says_what_was_typed() {
    let typed = |raw: Value| typed_in(&parse_client_message(&raw, HOME).unwrap()).map(|typed| (typed.session_id, typed.text));
    let of = |text: &str| Some(("s1".to_owned(), text.to_owned()));
    assert_eq!(typed(json!({ "t": "send", "sessionId": "s1", "text": "go" })), of("go"));
    assert_eq!(typed(json!({ "t": "aside", "sessionId": "s1", "question": "why" })), of("/btw why"));
    assert_eq!(typed(json!({ "t": "shell", "sessionId": "s1", "command": "ls" })), of("!ls"));
    assert_eq!(typed(json!({ "t": "send", "sessionId": "s1", "text": "" })), None);
    assert_eq!(typed(json!({ "t": "interrupt", "sessionId": "s1" })), None);
}

/// What `said` holds that `read` lacks or changed.
fn lost(said: &Value, read: &Value, at: &str, found: &mut Vec<String>) {
    match (said, read) {
        (Value::Object(said), Value::Object(read)) => said.iter().for_each(|(key, value)| lost(value, read.get(key).unwrap_or(&Value::Null), &format!("{at}.{key}"), found)),
        (Value::Array(said), Value::Array(read)) if said.len() == read.len() => {
            said.iter().zip(read).enumerate().for_each(|(index, (said, read))| lost(said, read, &format!("{at}.{index}"), found))
        }
        _ if said != read => found.push(at.to_owned()),
        _ => {}
    }
}

/// A repository's root is written as this system writes paths, the server takes no other: the samples write theirs as
/// Unix does, which is no full path on Windows.
fn roots_of_this_system(value: &mut Value) {
    match value {
        Value::Object(fields) => fields.iter_mut().for_each(|(key, value)| match value.as_str() {
            Some(root) if key == "root" => *value = json!(std::path::absolute(root).expect("a path")),
            _ => roots_of_this_system(value),
        }),
        Value::Array(each) => each.iter_mut().for_each(roots_of_this_system),
        _ => {}
    }
}

/// What the native window says (its samples, which its Rust types read and write back as they are): no message is refused
/// and none of its fields dropped.
#[test]
fn every_message_the_native_window_says_is_taken_whole() {
    let samples = include_str!("../../../../native/core/src/protocol/samples/client.jsonl");
    let mut wrong = vec![];
    for line in samples.lines().filter(|line| !line.is_empty()) {
        let mut said = parse(line).expect("a line of JSON");
        roots_of_this_system(&mut said);
        match read(said.clone()) {
            Value::Null => wrong.push(format!("refused: {line}")),
            read => lost(&said, &read, said["t"].as_str().unwrap_or_default(), &mut wrong),
        }
    }
    assert!(samples.lines().count() > 200);
    assert_eq!(wrong, Vec::<String>::new());
}
