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
    refused(json!({ "t": "create", "options": { "cwd": "/a", "background": true } }));
}

/// takes a mod made in the background, as true only
#[test]
fn takes_a_background_mod() {
    kept(json!({ "t": "createMod", "text": "x", "background": true }));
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
        json!({ "icon": "rocket" }),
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
    for action in ["on", "off", "resume", "install", "check", "askScreen", "askAccessibility", "openScreen", "openAccessibility"] {
        kept(json!({ "t": "computer", "sessionId": "s1", "action": action }));
    }
    kept(json!({ "t": "computerStop", "sessionId": "s1" }));
    for answer in ["allow", "refuse"] {
        kept(json!({ "t": "computerAnswer", "sessionId": "s1", "cardId": "c-1", "answer": answer }));
    }
}

/// drop an unknown action or answer, and an id that is not one
#[test]
fn drops_an_unknown_action_of_the_mac_apps() {
    for message in [
        json!({ "t": "computer", "sessionId": "s1", "action": "click" }),
        json!({ "t": "computer", "sessionId": "s1" }),
        json!({ "t": "computer", "sessionId": 1, "action": "on" }),
        json!({ "t": "computerAnswer", "sessionId": "s1", "cardId": "c-1", "answer": "always" }),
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
}

/// takes the stop, continue and launch account messages from the page
#[test]
fn takes_stop_continue_and_launch_account() {
    kept(json!({ "t": "haltTeamRun", "runId": RUN }));
    kept(json!({ "t": "continueTeamRun", "runId": RUN }));
    kept(json!({ "t": "launchTeam", "id": RUN, "task": "x", "account": "main" }));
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
