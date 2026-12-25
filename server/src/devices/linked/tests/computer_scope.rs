//! The old `computer-scope.test.ts`

use std::borrow::Cow;
use std::rc::Rc;

use serde_json::{Value, json};
use shared::accounts::devices::DEFAULT_DEVICE_PERMISSIONS;
use shared::types::{DevicePermissions, ServerMessage};

use super::*;
use crate::devices::linked::computer_scope::{Caller, To, computer_may, computer_scope, fan_out, for_computer};

/// Every message a page may send, decided for a linked computer.
fn sends() -> Vec<(&'static str, bool)> {
    let allowed = "log presence seen create directories folderInfo conversations send answer reply secrets interrupt unqueue sendNow resumeNow limitAnswer \
        switchProvider aside asideClose stopTask stopWorker dismissPending dismissSuggestedTag pullRequest forgetSecrets rename tags tune rest wake close forget duplicate changes branch branches \
        cleanBranches listFolder readFile writeFile fileAction findPaths shell stopShell terminalOpen terminalAttach terminalDetach terminalInput \
        terminalResize terminalClose browser browserInput inspect unlinkMe";
    // the machine's own screen, its devices, keys, accounts, settings, automations, mods, notes, logs, updates, search and costs
    let refused = "pushSubscribe pushUnsubscribe apnsRegister apnsUnregister apnsActivity preferences onboard suggestRoots forges checkSetup \
        testNotification renameTag accountsBrowser getLogs stopLogs clearLogs updateClaude updateAgent claudeLogin addAccount \
        renameAccount accountLogin confirmAccount accountColor addApiAccount updateApiAccount removeAccount sessionAccount claudeLogout restartOutdated \
        restartApp checkApp revealFile openIn remoteControl openTerminal mcpAction saveAgent removeAgent resetAgent notes readNote writeNote renameNote \
        deleteNote searchNotes createMod deleteMod modSeen configureMod modEnv modStoreGet modStoreSet automatonLog saveTrigger deleteTrigger \
        restoreTrigger triggerKeys forgetTriggerKey runTrigger cancelTriggerRun saveTeam deleteTeam launchTeam approveTeamMember sendBackTeamMember \
        stopTeamRun haltTeamRun continueTeamRun teamAccount forgetTeamRun renameTeamRun tagTeamRun teamSecrets reopenTeamRun relaunchTeamMember teamSay \
        saveKey replaceKey deleteKey saveMessenger deleteMessenger testMessenger relinkMessenger agentRoles externalMcp search costs deviceOffer \
        accessRetry deviceOfferCancel deviceDecide deviceRename deviceRevoke deviceRevokeAll machineLink machineLinkCancel machineRename machineRemove \
        machineRetry computer computerAnswer computerStop";
    let decided = |list: &'static str, may: bool| list.split_whitespace().map(move |kind| (kind, may));
    decided(allowed, true).chain(decided(refused, false)).collect()
}

/// What main added that `contract/samples` does not hold yet, each with its verdict.
fn added() -> Vec<(Value, bool)> {
    let allowed = [
        json!({ "t": "unread", "sessionId": "s1" }),
        json!({ "t": "fork", "sessionId": "s1", "before": 2 }),
        json!({ "t": "previewRewind", "sessionId": "s1", "before": 2 }),
        json!({ "t": "rewind", "sessionId": "s1", "before": 2, "files": true }),
        json!({ "t": "undoRewind", "sessionId": "s1" }),
        json!({ "t": "retry", "sessionId": "s1" }),
        json!({ "t": "showVersion", "sessionId": "s1", "version": 0 }),
        json!({ "t": "git", "sessionId": "s1" }),
        json!({ "t": "gitFiles", "sessionId": "s1", "root": "/w", "range": { "kind": "branch" } }),
        json!({ "t": "gitAct", "sessionId": "s1", "id": "a1", "action": { "kind": "review" } }),
        json!({ "t": "pr", "sessionId": "s1", "url": "https://github.com/acme/app/pull/1" }),
        json!({ "t": "prFiles", "sessionId": "s1", "url": "https://github.com/acme/app/pull/1" }),
        json!({ "t": "prAct", "sessionId": "s1", "url": "https://github.com/acme/app/pull/1", "id": "a1", "action": { "kind": "triage" } }),
    ];
    // the apps of this Mac, its Tools page and their accounts, its mods, its triggers’ keys and its simulators
    let refused = [
        json!({ "t": "computerForget", "bundleId": "com.apple.Notes" }),
        json!({ "t": "tools" }),
        json!({ "t": "addTool", "tool": "linear" }),
        json!({ "t": "addServer", "name": "mine", "url": "https://mcp.example.com" }),
        json!({ "t": "removeServer", "name": "linear" }),
        json!({ "t": "connection", "id": "0123456789abcdef", "do": "login" }),
        json!({ "t": "nameConnection", "id": "0123456789abcdef", "label": "Work" }),
        json!({ "t": "serverLogin", "name": "linear", "account": "" }),
        json!({ "t": "serverLoginCancel", "name": "linear", "account": "" }),
        json!({ "t": "serverLogout", "name": "linear", "account": "" }),
        json!({ "t": "installMod", "entry": "kanban" }),
        json!({ "t": "updateMod", "id": "jira" }),
        json!({ "t": "connectMod", "id": "github", "connection": "gh" }),
        json!({ "t": "disconnectMod", "id": "jira" }),
        json!({ "t": "modCall", "id": "jira", "call": "a-1", "operation": "issues", "args": {} }),
        json!({ "t": "linkTriggerKeys", "id": "abcdef1234", "keys": ["a1-b2"] }),
        json!({ "t": "simulator", "sessionId": "s1", "action": { "kind": "home" } }),
        json!({ "t": "simulatorInput", "sessionId": "s1", "input": { "kind": "key", "key": "Tab" } }),
        json!({ "t": "simulatorApp", "sessionId": "s1", "action": { "kind": "launch" } }),
        json!({ "t": "simulatorSettings", "sessionId": "s1", "action": { "kind": "read" } }),
    ];
    allowed.into_iter().map(|message| (message, true)).chain(refused.into_iter().map(|message| (message, false))).collect()
}

/// takes of what main added going back in a session and its Git and pull request panels, nothing of this computer's own
#[test]
fn takes_of_what_main_added_its_sessions_only() {
    for (message, allowed) in added() {
        assert_eq!(may(message.clone()), allowed, "{message}");
        // nor for a session of a machine of this one
        let mut elsewhere = message;
        if elsewhere.get("sessionId").is_some() {
            elsewhere["sessionId"] = json!(SESSION);
            assert!(!may(elsewhere.clone()), "{elsewhere}");
        }
    }
}

fn may(message: Value) -> bool {
    computer_may(&sent(message))
}

/// is decided for every message type, and everything not listed is refused
#[test]
fn decides_every_message_type() {
    for (kind, allowed) in sends() {
        assert_eq!(computer_may(&bare(kind)), allowed, "{kind}");
    }
    let decided: std::collections::BTreeSet<&str> = sends().iter().map(|(kind, _)| *kind).collect();
    let known: std::collections::BTreeSet<String> = samples("client.jsonl").iter().map(|line| line["t"].as_str().unwrap().to_owned()).collect();
    assert_eq!(decided.into_iter().map(str::to_owned).collect::<std::collections::BTreeSet<_>>(), known, "a type of the samples without a decision");
    // a type nobody listed is not even read
    assert!(serde_json::from_value::<ClientMessage>(json!({ "t": "machineAdd" })).is_err());
}

/// says so in its scope: those messages, no setting, never full access
#[test]
fn says_so_in_its_scope() {
    let scope = computer_scope();
    let mut told = scope.messages.clone();
    told.sort();
    let mut allowed: Vec<String> = sends().into_iter().filter(|(_, may)| *may).map(|(kind, _)| kind.to_owned()).collect();
    allowed.extend(added().into_iter().filter(|(_, may)| *may).map(|(message, _)| message["t"].as_str().unwrap().to_owned()));
    allowed.sort_unstable();
    assert_eq!(told, allowed);
    assert!(scope.preferences.is_empty());
    assert!(!scope.full);
}

/// starts a session in a folder it trusts itself, never on an account nor as a pipeline
#[test]
fn starts_a_session_never_on_an_account_nor_as_a_pipeline() {
    let create = |more: Value| {
        let mut options = json!({ "cwd": "/work/app" });
        options.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        may(json!({ "t": "create", "options": options }))
    };
    assert!(create(json!({ "trust": "folder" })));
    assert!(create(json!({ "provider": "codex" })));
    assert!(!create(json!({ "account": "router" })));
    assert!(!create(json!({ "background": "pipeline" })));
}

/// gives a session only keys typed for it: no saved key of this computer, none kept in its vault
#[test]
fn gives_a_session_only_keys_typed_for_it() {
    let typed = json!({ "name": "TOKEN", "value": "made-up" });
    let secrets = |over: &Value| {
        let mut message = json!({ "t": "secrets", "sessionId": "s1", "entries": [typed] });
        message.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
        may(message)
    };
    let scoped = |scope: &str| json!({ "name": "TOKEN", "value": "made-up", "scope": scope });
    for fine in [json!({}), json!({ "requestId": "r1" }), json!({ "entries": [scoped("session")] }), json!({ "stored": [] })] {
        assert!(secrets(&fine), "{fine}");
    }
    for refused in [
        json!({ "stored": ["TOKEN"] }),
        json!({ "entries": [], "stored": ["TOKEN"] }),
        json!({ "always": true }),
        json!({ "entries": [scoped("project")] }),
        json!({ "entries": [typed, scoped("all")] }),
        json!({ "entries": [scoped("elsewhere")] }),
    ] {
        assert!(!secrets(&refused), "{refused}");
    }
}

/// answers Claude’s limit, but never with another account
#[test]
fn answers_the_limit_never_with_an_account() {
    assert!(may(json!({ "t": "limitAnswer", "questionId": "q1", "choice": "codex" })));
    assert!(!may(json!({ "t": "limitAnswer", "questionId": "q1", "choice": "account:router" })));
}

/// Every message the server sends, decided for a linked computer: as is, without what it may not have, or never.
fn sees() -> Vec<(&'static str, &'static str)> {
    let send = "session forgotten ev aside partial log commands folderCommands models directories folderInfo trustNeeded quota branches changes paths \
        conversations workerStatus limitQuestions toast browser folder file inspection took terminalTabs terminalOpened terminalOutput";
    let redact = "hello claude preferences";
    let deny = "absence deviceScope push rootSuggestions setup forges terminals crew agents claudeUpdate agentUpdate claudeAccount accounts appUpdate notes note \
        noteMatches automata automatonLog automatonEvents triggers teams teamError keys triggerError agentRoles searchResults costs mods modCreated \
        modEnv modStore logs logEntry devices machines machine places computer computerApps";
    [(send, "send"), (redact, "redact"), (deny, "deny")].into_iter().flat_map(|(list, decision)| list.split_whitespace().map(move |kind| (kind, decision))).collect()
}

/// What a linked computer gets, as JSON; `Null` for nothing.
fn shown(message: &Value) -> Value {
    for_computer(&said(message.clone())).map_or(Value::Null, |shown| serde_json::to_value(shown).unwrap())
}

/// is decided for every message type, and nothing not listed reaches it
#[test]
fn decides_what_reaches_it_for_every_type() {
    let known: std::collections::BTreeSet<String> = samples("server.jsonl").iter().map(|line| line["t"].as_str().unwrap().to_owned()).collect();
    let decided: std::collections::BTreeSet<String> = sees().iter().map(|(kind, _)| (*kind).to_owned()).collect();
    assert_eq!(decided, known, "a type of the samples without a decision");
    for (kind, decision) in sees() {
        let message = said(server_sample(kind, json!({})));
        match (decision, for_computer(&message)) {
            ("send", Some(Cow::Borrowed(_))) | ("redact", Some(Cow::Owned(_))) | ("deny", None) => {}
            (_, got) => panic!("{kind}: {decision}, got {got:?}"),
        }
    }
    assert_eq!(shown(&json!({ "t": "machineSecrets", "token": "x" })), Value::Null);
}

/// gets the panels and the rewind of its sessions, and nothing of what main added for this computer alone
#[test]
fn hears_of_what_main_added_its_sessions_only() {
    let told = [
        json!({ "t": "rewindPreview", "sessionId": "s1", "before": 1, "exchanges": 2, "files": null }),
        json!({ "t": "gitStale", "sessionId": "s1" }),
        json!({ "t": "gitFiles", "sessionId": "s1", "root": "/w", "range": { "kind": "branch" }, "files": [] }),
        json!({ "t": "gitDone", "id": "a", "outcome": { "ok": true } }),
        json!({ "t": "prFiles", "sessionId": "s1", "url": "u", "files": [] }),
    ];
    for message in told {
        assert_eq!(shown(&message), message);
    }
    for message in [
        json!({ "t": "machineCut", "id": "abcdefgh" }),
        json!({ "t": "tools", "state": { "servers": [], "connected": [], "working": [] } }),
        json!({ "t": "modAnswer", "call": "c", "answer": { "ok": true, "value": 1 } }),
        json!({ "t": "computerApps", "apps": [{ "bundleId": "b", "name": "n" }] }),
        json!({ "t": "simulator", "sessionId": "s1", "simulator": null }),
        json!({ "t": "simulatorDevices", "devices": [] }),
        json!({ "t": "simulatorElements", "sessionId": "s1", "udid": "u", "elements": null }),
        json!({ "t": "simulatorSupport", "support": "intel" }),
        json!({ "t": "androidSupport", "support": "noEmulator" }),
        json!({ "t": "simulatorLog", "sessionId": "s1", "entries": [], "cleared": true }),
        json!({ "t": "installedApps", "sessionId": "s1", "apps": [] }),
        json!({ "t": "iosFolders", "folders": ["/w"] }),
    ] {
        assert_eq!(shown(&message), Value::Null, "{message}");
    }
}

/// is greeted without the catalog of mods, the simulators nor the folders of iOS apps
#[test]
fn gets_hello_without_the_catalog_of_mods_nor_the_simulators() {
    let catalog = json!({
        "id": "kanban", "version": 1, "name": { "fr": "T", "en": "Board" }, "description": { "fr": "", "en": "" }, "icon": "board", "width": 1, "height": 2,
        "refresh": 0, "connection": null, "env": [],
    });
    let mut sample = hello();
    for (key, value) in [
        ("modCatalog", json!([catalog])),
        ("simulatorSupport", json!("ready")),
        ("androidSupport", json!("noSdk")),
        ("iosFolders", json!(["/work/ios"])),
        ("simulators", json!({})),
        ("simulatorApps", json!({})),
    ] {
        sample[key] = value;
    }
    let shown = shown(&sample);
    assert_eq!(shown["modCatalog"], json!([]));
    for key in ["simulators", "simulatorApps", "simulatorSupport", "androidSupport", "iosFolders"] {
        assert!(shown.get(key).is_none(), "{key}: {shown}");
    }
}

/// The full sample of hello, with an agent whose command holds a key and Claude Code's path.
fn hello() -> Value {
    let mut hello = server_sample("hello", json!({ "claude": { "found": true, "version": "2.1.0", "path": "/Users/ada/.local/bin/claude" } }));
    hello["preferences"]["agents"] = json!([{ "id": "acp-goose", "name": "Goose", "command": "OPENAI_API_KEY=sk-live-1 goose acp", "on": true, "model": "" }]);
    hello
}

/// gets hello without the mods, the crew, the editors, the app’s update, Claude Code’s path nor the agents’ commands
#[test]
fn gets_hello_without_what_only_this_screen_shows() {
    let sample = hello();
    for there in ["mods", "crew", "editors"] {
        assert_ne!(sample[there], json!([]), "the sample has {there}");
    }
    let shown = shown(&sample);
    assert_eq!(shown["t"], "hello");
    let cleared = [("mods", json!([])), ("crew", json!([])), ("editors", json!([])), ("appUpdate", Value::Null), ("absence", Value::Null)];
    for (field, empty) in cleared {
        assert_eq!(shown[field], empty, "{field}");
    }
    assert_eq!(shown["claude"], json!({ "found": true, "version": "2.1.0" }));
    assert_eq!(shown["preferences"]["agents"], json!([{ "id": "acp-goose", "name": "Goose", "on": true, "model": "" }]));
    assert_eq!(shown["roots"], sample["roots"]);
}

/// gets the settings’ changes and Claude Code’s version redacted the same way
#[test]
fn gets_the_settings_and_the_version_redacted() {
    let mut preferences = preferences_sample();
    preferences["agents"] = hello()["preferences"]["agents"].take();
    assert!(!shown(&server_sample("preferences", json!({ "preferences": preferences }))).to_string().contains("sk-live-1"));
    assert_eq!(shown(&json!({ "t": "claude", "claude": hello()["claude"] })), json!({ "t": "claude", "claude": { "found": true, "version": "2.1.0" } }));
}

fn callers() -> [Caller; 3] {
    [Caller::Master, Caller::Device { device_id: "phone".to_owned(), computer: false }, Caller::Device { device_id: "laptop".to_owned(), computer: true }]
}

/// What the computer, a phone and a linked computer get, the same whoever is served first.
fn served(message: Value, permissions: &DevicePermissions, to: To) -> [Option<Rc<str>>; 3] {
    let message: ServerMessage = said(message);
    let callers = callers();
    let results: Vec<[Option<Rc<str>>; 3]> = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]]
        .map(|order| {
            let mut payload_for = fan_out(&message, "whole".into(), permissions.clone(), to);
            let mut got: [Option<Rc<str>>; 3] = Default::default();
            for at in order {
                got[at] = payload_for(&callers[at]);
            }
            got
        })
        .into();
    assert!(results.iter().all(|got| *got == results[0]), "{results:?}");
    results[0].clone()
}

fn all(master: &str, phone: Option<&str>, laptop: Option<&str>) -> [Option<Rc<str>>; 3] {
    [Some(master.into()), phone.map(Into::into), laptop.map(Into::into)]
}

fn full() -> DevicePermissions {
    DevicePermissions { full: true, ..DEFAULT_DEVICE_PERMISSIONS }
}

/// never hands one kind what was worked out for another
#[test]
fn never_hands_one_kind_what_was_worked_out_for_another() {
    let keys = server_sample("keys", json!({}));
    assert_eq!(served(keys.clone(), &DEFAULT_DEVICE_PERMISSIONS, To::All), all("whole", None, None));
    assert_eq!(served(keys, &full(), To::All), all("whole", Some("whole"), None));
    let forgotten = json!({ "t": "forgotten", "sessionId": "s1" });
    assert_eq!(served(forgotten, &DEFAULT_DEVICE_PERMISSIONS, To::All), all("whole", Some("whole"), Some("whole")));
}

/// keeps what is for this computer’s browsers from a linked computer, a phone’s full access on or off
#[test]
fn keeps_what_is_for_this_computer_from_a_linked_computer() {
    let toast = json!({ "t": "toast", "kind": "info", "text": "x" });
    assert_eq!(served(toast.clone(), &DEFAULT_DEVICE_PERMISSIONS, To::Master), all("whole", None, None));
    assert_eq!(served(toast, &full(), To::Master), all("whole", Some("whole"), None));
}

/// sends a redacted message redacted
#[test]
fn sends_a_redacted_message_redacted() {
    let redacted = r#"{"t":"claude","claude":{"found":true,"version":"2.1.0"}}"#;
    let message = json!({ "t": "claude", "claude": { "found": true, "version": "2.1.0", "path": "/x/claude" } });
    assert_eq!(served(message, &DEFAULT_DEVICE_PERMISSIONS, To::All), all("whole", Some(redacted), Some(redacted)));
}

const SESSION: &str = "abcdefgh_s1";

/// reaches none: no id with a machine’s prefix, no machine field
#[test]
fn reaches_no_machine_of_this_computer() {
    for message in [
        json!({ "t": "send", "sessionId": SESSION, "text": "hi" }),
        json!({ "t": "log", "sessionId": SESSION, "after": 0 }),
        json!({ "t": "terminalAttach", "terminalId": SESSION }),
        json!({ "t": "limitAnswer", "questionId": SESSION, "choice": "wait" }),
        json!({ "t": "limitAnswer", "questionId": "q", "choice": "wait", "sessions": ["s1", SESSION] }),
        json!({ "t": "directories", "machine": "abcdefgh" }),
        json!({ "t": "create", "options": { "cwd": "/w" }, "machine": "abcdefgh" }),
        json!({ "t": "folderInfo", "cwd": "/w", "machine": "abcdefgh" }),
    ] {
        assert!(!may(message.clone()), "{message}");
    }
}

/// neither links nor manages one, nor hears of one
#[test]
fn neither_links_nor_hears_of_a_machine() {
    for message in [
        json!({ "t": "machineLink", "address": "x" }),
        json!({ "t": "machineLinkCancel" }),
        json!({ "t": "machineRename", "id": "abcdefgh", "name": "x" }),
        json!({ "t": "machineRemove", "id": "abcdefgh" }),
        json!({ "t": "machineRetry", "id": "abcdefgh" }),
    ] {
        assert!(!may(message.clone()), "{message}");
    }
    assert_eq!(shown(&json!({ "t": "machines", "machines": [], "linking": null })), Value::Null);
    assert_eq!(shown(&server_sample("machine", json!({}))), Value::Null);
    let machine = json!({ "id": "abcdefgh", "name": "boxname", "address": "https://box.example.ts.net", "state": "online", "sessions": [] });
    assert!(!shown(&server_sample("hello", json!({ "machines": [machine] }))).to_string().contains("boxname"));
}

/// hears nothing of the Mac apps: where they stand, nor whether this computer has them
#[test]
fn hears_nothing_of_the_mac_apps() {
    let state = json!({ "on": true, "phase": "ready", "app": { "id": "com.example.draw", "name": "Drawer" }, "card": null, "holder": null, "hidden": null, "missing": [], "host": "Atrium" });
    let shown = shown(&server_sample("hello", json!({ "computers": { "s1": state }, "computerSupport": "yes" }))).to_string();
    assert!(!shown.contains("Drawer") && !shown.contains("computerSupport"), "{shown}");
}
