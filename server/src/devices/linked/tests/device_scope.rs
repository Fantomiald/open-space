//! The old `device-scope.test.ts`

use crate::devices::rules::{DEFAULT_DEVICE_PERMISSIONS, DEVICE_PERMISSIONS, no_devices, parse_device_permissions};
use serde_json::{Value, json};
use shared::types::{DeviceKind, DevicePermission, DevicePermissions, SessionInfo, SessionOptions};

use super::*;
use crate::devices::linked::device_scope::{device_may, device_may_switch, device_scope, device_session, for_device};

fn may(message: &ClientMessage, permissions: &DevicePermissions) -> bool {
    device_may(message, permissions, None)
}

fn may_json(message: Value, permissions: &DevicePermissions) -> bool {
    may(&sent(message), permissions)
}

/// What the device gets, as JSON; `Null` for nothing.
fn shown(message: &Value, permissions: &DevicePermissions) -> Value {
    for_device(&said(message.clone()), permissions).map_or(Value::Null, |shown| serde_json::to_value(shown).unwrap())
}

fn allowed() -> Vec<ClientMessage> {
    [
        json!({ "t": "log", "sessionId": "s1", "after": 0 }),
        json!({ "t": "answer", "sessionId": "s1", "requestId": "r1", "decision": "allow" }),
        json!({ "t": "reply", "sessionId": "s1", "requestId": "r1", "answers": { "Which one?": "Blue" } }),
        json!({ "t": "send", "sessionId": "s1", "text": "go on" }),
        json!({ "t": "interrupt", "sessionId": "s1" }),
        json!({ "t": "create", "options": { "cwd": "/work/app", "permissionMode": "acceptEdits" } }),
        json!({ "t": "create", "options": { "cwd": "/work/app", "trust": "restricted" } }),
        json!({ "t": "create", "options": { "cwd": "/work/app", "resumeId": "c1" } }),
        json!({ "t": "create", "options": { "cwd": "/work/app", "provider": "claude" } }),
        json!({ "t": "conversations", "cwd": "/work/app" }),
        json!({ "t": "presence", "active": true }),
        json!({ "t": "close", "sessionId": "s1" }),
        json!({ "t": "forget", "sessionId": "s1", "branch": "keep" }),
        json!({ "t": "duplicate", "sessionId": "s1" }),
        json!({ "t": "rename", "sessionId": "s1", "name": "Ada" }),
        json!({ "t": "tags", "sessionId": "s1", "tags": ["web"] }),
        json!({ "t": "tune", "sessionId": "s1", "permissionMode": "plan" }),
        json!({ "t": "stopTask", "sessionId": "s1", "taskId": "t1" }),
        json!({ "t": "rest", "sessionId": "s1" }),
        json!({ "t": "wake", "sessionId": "s1" }),
        json!({ "t": "unread", "sessionId": "s1" }),
        json!({ "t": "fork", "sessionId": "s1", "before": null }),
        json!({ "t": "git", "sessionId": "s1" }),
        json!({ "t": "gitFiles", "sessionId": "s1", "root": "/w", "range": { "kind": "branch" } }),
        json!({ "t": "pr", "sessionId": "s1", "url": "https://github.com/acme/app/pull/1" }),
        json!({ "t": "prFiles", "sessionId": "s1", "url": "https://github.com/acme/app/pull/1" }),
        json!({ "t": "dismissPending", "sessionId": "s1", "id": "p1" }),
        json!({ "t": "changes", "sessionId": "s1" }),
        json!({ "t": "branches", "cwd": "/work/app" }),
        json!({ "t": "costs" }),
        json!({ "t": "modSeen", "id": "ventes" }),
        json!({ "t": "pushSubscribe", "subscription": { "endpoint": "https://fcm.googleapis.com/fcm/send/abc", "keys": { "p256dh": "p", "auth": "a" } } }),
        json!({ "t": "pushUnsubscribe" }),
    ]
    .map(sent)
    .into()
}

/// Never a device's, whatever the desktop switched on.
fn refused() -> Vec<ClientMessage> {
    let mut refused: Vec<ClientMessage> = [
        json!({ "t": "create", "options": { "cwd": "/work/app", "trust": "folder" } }),
        json!({ "t": "create", "options": { "cwd": "/work/app", "provider": "opencode", "permissionMode": "auto" } }),
        json!({ "t": "saveKey", "name": "TOKEN", "value": "x", "scope": { "kind": "all" } }),
        json!({ "t": "secrets", "sessionId": "s1", "entries": [{ "name": "TOKEN", "value": "x" }] }),
        json!({ "t": "externalMcp", "enabled": true }),
        json!({ "t": "deviceOffer", "via": "tailscale", "kind": "mobile" }),
        json!({ "t": "accessRetry" }),
        json!({ "t": "deviceDecide", "requestId": "r", "allow": true }),
        json!({ "t": "deviceRevokeAll" }),
        json!({ "t": "writeFile", "sessionId": "s1", "path": "a.ts", "text": "", "version": "0123456789abcdef" }),
        json!({ "t": "fileAction", "sessionId": "s1", "action": { "kind": "delete", "path": "a.ts" } }),
        json!({ "t": "revealFile", "sessionId": "s1", "path": "a.ts" }),
        json!({ "t": "shell", "sessionId": "s1", "command": "ls" }),
        json!({ "t": "openTerminal" }),
        // what writes a command, or brings an older one back
        json!({ "t": "restoreTrigger", "id": "abcdef1234", "at": 1 }),
        json!({ "t": "remoteControl", "sessionId": "s1", "enabled": true }),
        // the user’s MCP servers: read, added, removed and signed in to from the computer
        json!({ "t": "tools" }),
        json!({ "t": "addTool", "tool": "linear" }),
        json!({ "t": "addServer", "name": "mine", "url": "https://mcp.example.com" }),
        json!({ "t": "removeServer", "name": "linear" }),
        json!({ "t": "connection", "id": "0123456789abcdef", "do": "login" }),
        json!({ "t": "nameConnection", "id": "0123456789abcdef", "label": "Work" }),
        json!({ "t": "serverLogin", "name": "linear", "account": "" }),
        json!({ "t": "serverLoginCancel", "name": "linear", "account": "" }),
        json!({ "t": "serverLogout", "name": "linear", "account": "" }),
        // a simulator is watched, never touched
        json!({ "t": "simulator", "sessionId": "s1", "action": { "kind": "home" } }),
        json!({ "t": "simulatorInput", "sessionId": "s1", "input": { "kind": "key", "key": "Tab" } }),
        json!({ "t": "simulatorApp", "sessionId": "s1", "action": { "kind": "launch" } }),
        json!({ "t": "simulatorSettings", "sessionId": "s1", "action": { "kind": "erase" } }),
    ]
    .map(sent)
    .into();
    refused.extend(["onboard", "saveTrigger", "saveTeam"].map(bare));
    refused
}

/// What each permission opens, as Settings > Devices promises it.
fn opens(permission: &DevicePermission) -> Vec<ClientMessage> {
    let messages = match permission {
        DevicePermission::Notes => vec![
            json!({ "t": "notes" }),
            json!({ "t": "readNote", "name": "a.md" }),
            json!({ "t": "writeNote", "name": "a.md", "text": "", "version": null }),
            json!({ "t": "deleteNote", "name": "a.md" }),
            json!({ "t": "renameNote", "name": "a.md", "newName": "b.md" }),
            json!({ "t": "searchNotes", "query": "x" }),
        ],
        DevicePermission::Files => vec![
            json!({ "t": "listFolder", "sessionId": "s1", "folder": "" }),
            json!({ "t": "readFile", "sessionId": "s1", "path": "a.ts" }),
            json!({ "t": "inspect", "sessionId": "s1", "view": "mcp" }),
            json!({ "t": "findPaths", "id": 0, "query": "src", "sessionId": "s1" }),
        ],
        DevicePermission::Branches => vec![
            json!({ "t": "branch", "sessionId": "s1", "action": "merge" }),
            json!({ "t": "branch", "sessionId": "s1", "action": "queue" }),
            json!({ "t": "branch", "sessionId": "s1", "action": "leaveQueue" }),
            json!({ "t": "cleanBranches", "cwd": "/work/app", "branches": [] }),
            json!({ "t": "forget", "sessionId": "s1", "branch": "discard" }),
            json!({ "t": "gitAct", "sessionId": "s1", "id": "a1", "action": { "kind": "review" } }),
            json!({ "t": "prAct", "sessionId": "s1", "url": "https://github.com/acme/app/pull/1", "id": "a1", "action": { "kind": "triage" } }),
            // going back in a session brings its files back too, like throwing a branch away
            json!({ "t": "previewRewind", "sessionId": "s1", "before": 2 }),
            json!({ "t": "rewind", "sessionId": "s1", "before": 2, "files": true }),
            json!({ "t": "undoRewind", "sessionId": "s1" }),
            json!({ "t": "retry", "sessionId": "s1" }),
            json!({ "t": "showVersion", "sessionId": "s1", "version": 0 }),
        ],
        DevicePermission::Triggers => vec![json!({ "t": "runTrigger", "id": "abcdef1234" }), json!({ "t": "cancelTriggerRun", "id": "abcdef1234" })],
        DevicePermission::Preferences => vec![json!({ "t": "preferences", "preferences": { "timestamps": true, "turnDuration": false } })],
        DevicePermission::Full | DevicePermission::Other(_) => vec![],
    };
    messages.into_iter().map(sent).collect()
}

/// Every permission but full access.
fn scoped() -> impl Iterator<Item = DevicePermission> {
    DEVICE_PERMISSIONS.into_iter().filter(|permission| *permission != DevicePermission::Full)
}

fn is_on(permissions: &DevicePermissions, permission: &DevicePermission) -> bool {
    serde_json::to_value(permissions).unwrap()[permission.as_str()] == true
}

/// Every combination of the permissions, without full access.
fn combinations() -> Vec<DevicePermissions> {
    (0..1 << scoped().count())
        .map(|bits: u32| {
            let on = scoped().enumerate().map(|(index, permission)| (permission.as_str().to_owned(), Value::Bool(bits & (1 << index) != 0)));
            let mut all = serde_json::to_value(NONE).unwrap();
            all.as_object_mut().unwrap().extend(on);
            serde_json::from_value(all).unwrap()
        })
        .collect()
}

/// A device's `preferences` message as the server reads it off the socket.
fn preferences_message(preferences: Value) -> ClientMessage {
    sent(json!({ "t": "preferences", "preferences": preferences }))
}

fn kind_of(message: &ClientMessage) -> String {
    serde_json::to_value(message).unwrap()["t"].as_str().unwrap().to_owned()
}

/// follows, answers, writes to, starts, resumes and manages sessions, with no permission on
#[test]
fn follows_and_manages_sessions_with_no_permission() {
    for message in allowed() {
        assert!(may(&message, &NONE), "{message:?}");
    }
}

/// never touches the trust, the keys, the MCP access, the devices, the terminal nor a file’s writing, even with every permission on
#[test]
fn never_touches_what_is_the_desktops() {
    for message in refused() {
        assert!(!may(&message, &ALL), "{message:?}");
    }
}

/// answers Claude’s limit with an agent or by waiting, but never moves sessions onto a paid API-key account
#[test]
fn never_moves_sessions_onto_a_paid_account() {
    let answer = |choice: &str| json!({ "t": "limitAnswer", "questionId": "q1", "choice": choice });
    assert!(may_json(answer("codex"), &NONE));
    assert!(may_json(answer("wait"), &NONE));
    assert!(may_json(json!({ "t": "switchProvider", "sessionId": "s1", "to": "gemini" }), &NONE));
    assert!(!may_json(answer("account:router"), &ALL));
    assert!(may_json(answer("account:router"), &DevicePermissions { full: true, ..ALL }));
}

/// starts a session on another agent than Claude only with full access
#[test]
fn starts_on_another_agent_only_with_full_access() {
    let on_agent = json!({ "t": "create", "options": { "cwd": "/work/app", "provider": "codex", "permissionMode": "manual" } });
    assert!(!may_json(on_agent.clone(), &ALL));
    assert!(may_json(on_agent, &DevicePermissions { full: true, ..ALL }));
}

/// starts its sessions on Claude whatever the default agent, never on an API-key account
#[test]
fn starts_its_sessions_on_claude() {
    let options = |more: Value| -> SessionOptions {
        let mut options = json!({ "cwd": "/work/app", "permissionMode": "manual" });
        options.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        serde_json::from_value(options).unwrap()
    };
    let started =
        |more: Value, claude_found: bool| device_session(options(more), |account| account == "router", claude_found).map(|options| serde_json::to_value(options).unwrap());
    let on_claude = json!({ "cwd": "/work/app", "permissionMode": "manual", "provider": "claude" });
    assert_eq!(started(json!({}), true), Some(on_claude));
    assert_eq!(started(json!({ "account": "perso" }), true).unwrap()["provider"], "claude");
    assert_eq!(started(json!({ "account": "router" }), true), None);
    // without Claude Code, the agent of the settings
    assert_eq!(started(json!({ "provider": "claude" }), false), Some(json!({ "cwd": "/work/app", "permissionMode": "manual" })));
    assert_eq!(started(json!({ "account": "router" }), false), None);
}

/// A session as the server holds it, `changes` over it.
fn session(changes: Value) -> SessionInfo {
    let mut session = server_sample("session", json!({}))["session"].take();
    let fields = session.as_object_mut().unwrap();
    fields.remove("provider");
    fields.remove("pausedUntil");
    fields.extend(changes.as_object().unwrap().clone());
    serde_json::from_value(session).unwrap()
}

/// moves a session onto another agent only while Claude’s limit holds it, and back to Claude at any time
#[test]
fn moves_a_session_only_while_its_limit_holds_it() {
    let (on_claude, on_codex, held) = (session(json!({})), session(json!({ "provider": "codex" })), session(json!({ "pausedUntil": 1 })));
    assert!(!device_may_switch("codex", Some(&on_claude)));
    assert!(!device_may_switch("gemini", Some(&on_codex)));
    assert!(device_may_switch("codex", Some(&held)));
    assert!(device_may_switch("claude", Some(&on_codex)));
    assert!(device_may_switch("codex", Some(&on_codex)), "a pending switch called off");
    assert!(!device_may_switch("claude", None), "a session gone");
}

/// is refused a message type nobody listed for it
#[test]
fn is_refused_a_type_nobody_listed() {
    // the server does not even read one
    assert!(serde_json::from_value::<ClientMessage>(json!({ "t": "machineAdd", "name": "nas" })).is_err());
}

/// sends what a permission opens exactly while it is on, and its scope says so, for every combination
#[test]
fn sends_what_a_permission_opens_while_it_is_on() {
    for permissions in combinations() {
        let scope = device_scope(&permissions);
        for permission in scoped() {
            for message in opens(&permission) {
                assert_eq!(may(&message, &permissions), is_on(&permissions, &permission), "{message:?} under {permissions:?}");
                let kind = kind_of(&message);
                if kind != "forget" && kind != "preferences" {
                    assert_eq!(scope.messages.contains(&kind), is_on(&permissions, &permission), "{kind} in the scope under {permissions:?}");
                }
            }
        }
        for message in allowed() {
            assert!(scope.messages.contains(&kind_of(&message)), "{message:?} always in the scope");
        }
        for message in refused() {
            let kind = kind_of(&message);
            assert!(!scope.messages.contains(&kind) || kind == "create", "{kind} never in the scope");
        }
        assert_eq!(scope.messages.iter().filter(|kind| *kind == "preferences").count(), usize::from(permissions.preferences || permissions.notes));
    }
}

/// changes how the threads read and look once the desktop allows it
#[test]
fn changes_how_the_threads_look_once_allowed() {
    let message =
        preferences_message(json!({ "timeFormat": "24h", "timestamps": true, "turnDuration": false, "detailedActions": true, "windowStyle": "dracula", "threadFont": "mono" }));
    assert!(may(&message, &DevicePermissions { preferences: true, ..NONE }));
    assert!(!may(&message, &NONE));
}

/// never changes the settings a phone does not show
#[test]
fn never_changes_what_a_phone_does_not_show() {
    for preferences in [
        json!({ "copyOnSelect": true }),
        json!({ "aquarium": false }),
        json!({ "reduceMotion": true }),
        json!({ "autoPip": false }),
        json!({ "wallpaper": "halo" }),
        json!({ "wallpapers": [] }),
        json!({ "panelOpacity": 0 }),
    ] {
        assert!(!may(&preferences_message(preferences.clone()), &ALL), "{preferences}");
    }
}

/// never adds, changes nor removes an agent of the user’s, with any permission on, full access included
#[test]
fn never_changes_the_users_agents() {
    let goose = json!({ "id": "acp-goose", "name": "Goose", "command": "goose acp", "on": true, "model": "" });
    for preferences in [json!({ "agents": [goose] }), json!({ "agents": [], "threadFont": "mono" })] {
        for permissions in [ALL, FULL] {
            assert!(!may(&preferences_message(preferences.clone()), &permissions), "{preferences}");
        }
    }
}

/// never changes where worktrees go, what runs in them nor the lid, full access included; it sets how the thread reads
#[test]
fn never_changes_the_scripts_the_folder_nor_the_lid() {
    let check = json!({ "projectScripts": { "/code/app": { "setup": "", "archive": "", "check": "npm test", "checkMinutes": 5 } } });
    for preferences in [json!({ "projectScripts": {} }), check, json!({ "worktreesFolder": "/tmp/w" }), json!({ "lidAwake": true })] {
        for permissions in [ALL, FULL] {
            assert!(!may(&preferences_message(preferences.clone()), &permissions), "{preferences}");
        }
    }
    assert!(may(&preferences_message(json!({ "threadSize": "large", "threadWidth": "narrow" })), &ALL));
}

/// never gets the projects’ scripts, unless it has full access
#[test]
fn never_gets_the_projects_scripts() {
    let mut preferences = preferences_sample();
    preferences["projectScripts"] = json!({ "/code/app": { "setup": "TOKEN=sk-live-2 make", "archive": "", "check": "TOKEN=sk-live-2 make check" } });
    let message = server_sample("preferences", json!({ "preferences": preferences }));
    for permissions in [NONE, ALL] {
        assert_eq!(shown(&message, &permissions)["preferences"]["projectScripts"], json!({}));
    }
}

/// never changes the phone’s access nor the devices’ permissions, even with every permission on
#[test]
fn never_changes_the_access_nor_the_permissions() {
    assert!(!may(&preferences_message(json!({ "devicePermissions": ALL })), &ALL));
    assert!(!may(&preferences_message(json!({ "phoneAccess": true })), &ALL));
}

/// never changes what sessions run with, nor the folders, the network or the alerts
#[test]
fn never_changes_what_sessions_run_with() {
    let forbidden = [
        json!({ "permissionMode": "acceptEdits" }),
        json!({ "roots": ["/"] }),
        json!({ "defaultFolder": "/" }),
        json!({ "model": "opus" }),
        json!({ "claude": { "enableWorkflows": true } }),
        json!({ "hooksAddress": "https://hooks.example.com" }),
        json!({ "automataFolder": "/tmp/a" }),
        json!({ "journalFolder": "/tmp/j" }),
        json!({ "agentNote": "x" }),
        json!({ "shareMemory": true }),
        json!({ "notifications": false }),
        json!({ "remoteByDefault": true }),
        json!({ "accountsBrowser": "chrome" }),
        json!({ "keptSites": ["example.org"] }),
        json!({ "language": "en" }),
        json!({ "pushDetail": "full" }),
    ];
    for preferences in forbidden {
        assert!(!may(&preferences_message(preferences.clone()), &ALL), "{preferences}");
    }
}

/// is refused whole when one setting carried is not its to change
#[test]
fn is_refused_whole_for_one_setting() {
    assert!(!may(&preferences_message(json!({ "timestamps": true, "phoneAccess": true })), &ALL));
}

/// stars a note with the notes alone, and nothing else of the settings
#[test]
fn stars_a_note_with_the_notes_alone() {
    let notes_only = DevicePermissions { notes: true, ..NONE };
    assert!(may(&preferences_message(json!({ "favoriteNotes": ["a.md"] })), &notes_only));
    assert!(!may(&preferences_message(json!({ "windowStyle": "classic" })), &notes_only));
    assert_eq!(device_scope(&notes_only).preferences, ["favoriteNotes"]);
}

/// applies to the next message and to the scope the device is sent
#[test]
fn applies_a_change_of_the_permissions_at_once() {
    let mut permissions = DevicePermissions { files: true, ..NONE };
    let read = json!({ "t": "readFile", "sessionId": "s1", "path": "a.ts" });
    assert!(may_json(read.clone(), &permissions));
    permissions.files = false;
    assert!(!may_json(read, &permissions));
    assert!(!device_scope(&permissions).messages.iter().any(|kind| kind == "readFile"));
    assert_eq!(shown(&json!({ "t": "folder", "sessionId": "s1", "folder": "", "entries": [] }), &permissions), Value::Null);
}

/// gets neither the devices, the keys, nor a mod’s variables
#[test]
fn gets_neither_devices_keys_nor_variables() {
    assert_eq!(shown(&json!({ "t": "devices", "state": no_devices() }), &ALL), Value::Null);
    assert_eq!(shown(&server_sample("keys", json!({})), &ALL), Value::Null);
    assert_eq!(shown(&json!({ "t": "modEnv", "id": "ventes", "env": { "KEY": "v" } }), &ALL), Value::Null);
}

/// gets the sessions’ news, the past conversations and the costs as they are
#[test]
fn gets_the_sessions_news_as_they_are() {
    for message in [json!({ "t": "forgotten", "sessionId": "s1" }), json!({ "t": "conversations", "cwd": "/work/app", "conversations": [] }), server_sample("costs", json!({}))] {
        assert_eq!(shown(&message, &NONE), message);
    }
}

/// gets the notes and the files only while their permission is on
#[test]
fn gets_the_notes_and_files_while_permitted() {
    let notes = json!({ "t": "notes", "folder": "/j", "files": [] });
    let file = server_sample("file", json!({}));
    assert_eq!(shown(&notes, &DevicePermissions { notes: true, ..NONE }), notes);
    assert_eq!(shown(&notes, &NONE), Value::Null);
    assert_eq!(shown(&file, &DevicePermissions { files: true, ..NONE }), file);
    assert_eq!(shown(&file, &NONE), Value::Null);
}

/// is greeted without the builds of the apps nor what simctl printed, which name paths of the computer, unless full access
#[test]
fn is_greeted_without_the_builds_of_the_apps_nor_what_a_simulator_printed() {
    let failed = json!({ "udid": "U", "name": "iPhone", "version": "iOS 27.3", "family": "iphone", "phase": "failed", "step": "boot", "since": 0, "size": null, "orientation": "portrait", "owned": true, "failure": { "reason": "boot", "detail": "/Users/ada/x" }, "act": null, "video": null });
    let app = json!({ "apps": [], "chosen": null, "configuration": "Debug", "bundleId": null, "relaunch": false, "outdated": false, "phase": "failed", "step": null, "file": "", "since": 0, "took": 0, "failure": "build", "errors": [], "output": "/Users/ada/work/App.swift", "metro": null, "beside": {}, "warned": 0, "failed": 0 });
    let hello = server_sample("hello", json!({ "simulators": { "s1": &failed }, "simulatorApps": { "s1": app }, "iosFolders": ["/w"] }));
    let shown_without = shown(&hello, &NONE);
    assert_eq!(shown_without["simulatorApps"], Value::Null);
    assert_eq!(shown_without["simulators"]["s1"]["failure"], json!({ "reason": "boot", "detail": "" }));
    // as its sessions' folders, which it is told of
    assert_eq!(shown_without["iosFolders"], json!(["/w"]));
    assert_eq!(shown(&hello, &ALL), shown_without);
    let with_full = shown(&hello, &FULL);
    assert_eq!(with_full["simulatorApps"], hello["simulatorApps"]);
    assert_eq!(with_full["simulators"]["s1"]["failure"], failed["failure"]);
}

/// watches a session’s simulator without what simctl printed, and gets nothing of its apps, builds and settings
#[test]
fn watches_a_simulator_and_nothing_of_its_apps() {
    let failed = json!({ "udid": "U", "name": "iPhone", "version": "iOS 27.3", "family": "iphone", "phase": "failed", "step": "boot", "since": 0, "size": null, "orientation": "portrait", "owned": true, "failure": { "reason": "boot", "detail": "/Users/ada/x" }, "act": null, "video": null });
    let message = json!({ "t": "simulator", "sessionId": "s1", "simulator": failed });
    assert_eq!(shown(&message, &ALL)["simulator"]["failure"], json!({ "reason": "boot", "detail": "" }));
    assert_eq!(shown(&message, &FULL)["simulator"]["failure"], failed["failure"]);
    let gone = json!({ "t": "simulator", "sessionId": "s1", "simulator": null });
    assert_eq!(shown(&gone, &NONE), gone);
    for support in
        [json!({ "t": "simulatorSupport", "support": "intel" }), json!({ "t": "androidSupport", "support": "noEmulator" }), json!({ "t": "iosFolders", "folders": ["/w"] })]
    {
        assert_eq!(shown(&support, &NONE), support);
    }
    for denied in [
        json!({ "t": "simulatorDevices", "devices": [] }),
        json!({ "t": "simulatorElements", "sessionId": "s1", "udid": "u", "elements": null }),
        json!({ "t": "simulatorLog", "sessionId": "s1", "entries": [], "cleared": true }),
        json!({ "t": "installedApps", "sessionId": "s1", "apps": [] }),
        json!({ "t": "simulatorSettings", "sessionId": "s1", "settings": { "appearance": null, "contrast": null, "textSize": null, "sizes": [], "place": null, "bundleId": null, "permissions": null } }),
        json!({ "t": "tools", "state": { "servers": [], "connected": [], "working": [] } }),
        json!({ "t": "modAnswer", "call": "c", "answer": { "ok": true, "value": 1 } }),
        json!({ "t": "computerApps", "apps": [] }),
    ] {
        assert_eq!(shown(&denied, &ALL), Value::Null, "{denied}");
    }
}

/// is told of a session’s Git and pull request panels, what going back would do only with the branches
#[test]
fn is_told_of_the_panels_and_of_a_rewind_with_the_branches() {
    for message in [
        json!({ "t": "gitStale", "sessionId": "s1" }),
        json!({ "t": "gitFiles", "sessionId": "s1", "root": "/w", "range": { "kind": "branch" }, "files": [] }),
        json!({ "t": "gitDone", "id": "a", "outcome": { "ok": true } }),
        json!({ "t": "prFiles", "sessionId": "s1", "url": "u", "files": [] }),
        // its own page’s link to a machine dropped
        json!({ "t": "machineCut", "id": "abcdefgh" }),
    ] {
        assert_eq!(shown(&message, &NONE), message);
    }
    let preview = json!({ "t": "rewindPreview", "sessionId": "s1", "before": 1, "exchanges": 2, "files": null });
    assert_eq!(shown(&preview, &NONE), Value::Null);
    assert_eq!(shown(&preview, &DevicePermissions { branches: true, ..NONE }), preview);
}

/// is told what takes the places only with full access
#[test]
fn is_told_the_places_only_with_full_access() {
    let places = json!({ "t": "places", "live": 3, "max": 12, "shared": 10, "locked": false, "memory": 1, "waiting": [{ "title": "nightly", "since": 0 }] });
    assert_eq!(shown(&places, &ALL), Value::Null);
    assert_eq!(shown(&places, &FULL), places);
}

/// gets nothing of a message type nobody decided for it
#[test]
fn gets_nothing_of_a_type_nobody_decided() {
    assert_eq!(shown(&json!({ "t": "machineSecrets", "token": "x" }), &ALL), Value::Null);
}

/// is told the Claude account failed, not the command line that failed
#[test]
fn is_told_the_account_failed_without_the_command() {
    let failed = r"Command failed: C:\x\claude.exe auth login";
    let told = shown(&json!({ "t": "claudeAccount", "account": { "loggedIn": false, "failed": failed } }), &ALL);
    assert_eq!(told, json!({ "t": "claudeAccount", "account": { "loggedIn": false, "failed": "\u{0}computer" } }));
}

const CLAUDE_PATH: &str = "/Users/ada/.local/bin/claude";

fn claude() -> Value {
    json!({ "found": true, "version": "2.1.0", "path": CLAUDE_PATH })
}

/// gets Claude Code’s version, never where it is installed on the computer
#[test]
fn never_gets_where_claude_code_is() {
    let messages = [
        json!({ "t": "claude", "claude": claude() }),
        server_sample("hello", json!({ "claude": claude() })),
        json!({ "t": "claudeUpdate", "update": { "state": "failed", "text": format!("{CLAUDE_PATH}: permission denied") } }),
    ];
    for message in messages {
        let told = shown(&message, &ALL);
        assert!(!told.to_string().contains(CLAUDE_PATH), "{}", message["t"]);
        if !told["claude"].is_null() {
            assert_eq!(told["claude"], json!({ "found": true, "version": "2.1.0" }));
        }
    }
}

fn with_agent() -> Value {
    let mut preferences = preferences_sample();
    preferences["agents"] = json!([{ "id": "acp-goose", "name": "Goose", "command": "OPENAI_API_KEY=sk-live-1 goose acp", "on": true, "model": "" }]);
    preferences["timeFormat"] = json!("24h");
    preferences
}

/// never gets the added agents’ commands, whose NAME=value words may be keys, unless it has full access
#[test]
fn never_gets_the_agents_commands() {
    // a hello without machines: their addresses are no phone's, full access or not
    let mut hello = server_sample("hello", json!({ "preferences": with_agent() }));
    hello.as_object_mut().unwrap().remove("machines");
    for message in [server_sample("preferences", json!({ "preferences": with_agent() })), hello] {
        for permissions in [NONE, ALL] {
            let told = shown(&message, &permissions);
            assert!(!told.to_string().contains("sk-live-1"), "{}", message["t"]);
            // its name is no secret
            assert_eq!(told["preferences"]["agents"], json!([{ "id": "acp-goose", "name": "Goose", "on": true, "model": "" }]));
            assert_eq!(told["preferences"]["timeFormat"], "24h");
        }
        assert!(matches!(for_device(&said(message), &FULL), Some(std::borrow::Cow::Borrowed(_))), "full access gets it as the computer does");
    }
}

fn triggers(change: impl FnOnce(&mut Value)) -> Value {
    let mut message = server_sample("triggers", json!({}));
    change(&mut message["state"]);
    message
}

/// gets the triggers without the MCP key nor the webhooks’ tokens
#[test]
fn gets_the_triggers_without_their_keys() {
    let message = triggers(|state| {
        state["triggers"][0]["token"] = json!("secret-token");
        state["triggers"][0]["name"] = json!("Jira");
        state["externalMcp"] = json!("http://127.0.0.1:4848/mcp/external/key");
    });
    let told = shown(&message, &ALL);
    assert_eq!(told["state"]["externalMcp"], Value::Null);
    assert_eq!(told["state"]["triggers"][0]["token"], "");
    assert_eq!(told["state"]["triggers"][0]["name"], "Jira");
    assert_eq!((&told["state"]["history"], &told["state"]["deleted"]), (&json!({}), &json!([])));
}

/// gets the names of the keys pasted in a trigger, never which saved keys are linked to it
#[test]
fn never_learns_the_saved_keys_linked_to_a_trigger() {
    let message = triggers(|state| {
        state["links"] = json!({ "abcdef1234": [{ "name": "DEPLOY_TOKEN", "scope": "project", "project": "/Users/me/app" }] });
        state["projects"] = json!({ "abcdef1234": "/Users/me/app" });
    });
    let told = shown(&message, &ALL);
    assert_eq!((&told["state"]["links"], &told["state"]["projects"]), (&json!({}), &json!({})));
}

fn script() -> Value {
    json!({ "command": "deploy --token", "minutes": 5, "keys": ["DEPLOY_TOKEN"] })
}

/// A team's and a run's members with a script, and what a phone must not read.
fn teams() -> Value {
    let lead = json!({ "name": "Nora", "prompt": "secret brief", "model": "", "effort": "" });
    let member = json!({ "id": "m1", "name": "Pico", "job": "", "command": "", "prompt": "secret part", "model": "", "effort": "", "after": [], "script": script() });
    let agent = json!({ "role": "Dev", "prompt": "secret way", "skills": [], "model": "", "effort": "" });
    let team = json!({ "id": "abcdefgh12", "createdAt": 1, "name": "Ship", "note": "", "cwd": "/Users/me/app", "permissionMode": "auto", "lead": lead, "members": [member] });
    let crew = json!({ "cwd": "/Users/me/app", "permissionMode": "auto", "language": "en", "lead": lead, "members": [member], "agents": { "a1": agent } });
    let run = json!({ "id": "run00001", "teamId": "abcdefgh12", "teamName": "Ship", "at": 1, "task": "go", "members": [], "crew": crew });
    json!({ "t": "teams", "state": { "teams": [team], "runs": [run] } })
}

/// gets the scripts without their commands nor their key names, in pipelines, in the runs' crews and in triggers
#[test]
fn gets_the_scripts_without_their_commands() {
    let mut trigger_script = script();
    trigger_script["cwd"] = json!("/work/app");
    trigger_script["only"] = json!(true);
    let of_triggers = triggers(|state| state["triggers"][0]["script"] = trigger_script);
    for message in [teams(), of_triggers] {
        for permissions in [NONE, ALL] {
            let told = shown(&message, &permissions).to_string();
            assert!(!told.contains("deploy --token") && !told.contains("DEPLOY_TOKEN"), "{told}");
            // still a script, with nothing in it
            assert!(told.contains(r#""command":"","minutes":5,"keys":[]"#), "{told}");
        }
        assert_eq!(shown(&message, &FULL), message);
    }
}

/// gets the messengers without their link codes: linking a chat to a bot is the computer’s decision
#[test]
fn gets_the_messengers_without_their_link_codes() {
    let message = triggers(|state| {
        state["messengers"][0]["linkCode"] = json!("123456");
        state["messengers"][0]["name"] = json!("Ops");
    });
    let told = shown(&message, &ALL);
    assert_eq!(told["state"]["messengers"][0]["linkCode"], Value::Null);
    assert_eq!(told["state"]["messengers"][0]["name"], "Ops");
}

/// is off by default, and read as off from a settings file without it
#[test]
fn has_full_access_off_by_default() {
    let full = |raw: Value| parse_device_permissions(&raw).map(|permissions| permissions.full);
    assert_eq!(DEFAULT_DEVICE_PERMISSIONS, DevicePermissions { notes: true, ..NONE });
    assert_eq!(full(json!({ "notes": true })), Some(false));
    assert_eq!(full(json!({ "full": "yes" })), Some(false));
    assert_eq!(full(json!({ "full": true })), Some(true));
}

/// sends everything a browser of this computer sends but the onboarding, with no other permission on
#[test]
fn sends_everything_but_the_onboarding_with_full_access() {
    let opened = DEVICE_PERMISSIONS.iter().flat_map(opens);
    for message in allowed().into_iter().chain(refused().into_iter().filter(|message| kind_of(message) != "onboard")).chain(opened) {
        assert!(may(&message, &FULL), "{message:?}");
    }
    assert!(may(&preferences_message(json!({ "theme": "office", "roots": ["/"], "phoneAccess": false })), &FULL));
    assert!(may_json(json!({ "t": "restartApp" }), &FULL));
}

/// never changes the devices’ permissions, which stay the computer’s
#[test]
fn never_changes_the_permissions_with_full_access() {
    assert!(!may(&preferences_message(json!({ "devicePermissions": NONE })), &FULL));
    assert!(!may(&preferences_message(json!({ "language": "fr", "devicePermissions": FULL })), &FULL));
    // the onboarding writes them all
    assert!(!may(&bare("onboard"), &FULL));
}

/// gets every message as it is, the devices, the keys and the triggers’ tokens included
#[test]
fn gets_every_message_as_it_is_with_full_access() {
    let messages = [
        json!({ "t": "devices", "state": no_devices() }),
        server_sample("keys", json!({})),
        json!({ "t": "modEnv", "id": "ventes", "env": { "KEY": "v" } }),
        triggers(|_| {}),
        json!({ "t": "claude", "claude": claude() }),
    ];
    for message in messages {
        assert!(matches!(for_device(&said(message.clone()), &FULL), Some(std::borrow::Cow::Borrowed(_))), "{}", message["t"]);
    }
}

/// is told so in its scope, which lists the messages of no permission it lacks
#[test]
fn is_told_of_full_access_in_its_scope() {
    assert!(device_scope(&FULL).full);
    assert!(!device_scope(&ALL).full);
}

/// lets a device follow and drive a mission's group, without its folders and prompts
#[test]
fn lets_a_device_drive_a_missions_group() {
    for message in [
        json!({ "t": "teamSay", "runId": "abcdefgh34", "text": "go" }),
        json!({ "t": "approveTeamMember", "runId": "abcdefgh34", "memberId": "m1" }),
        json!({ "t": "stopTeamRun", "runId": "abcdefgh34" }),
        json!({ "t": "reopenTeamRun", "runId": "abcdefgh34" }),
        json!({ "t": "relaunchTeamMember", "runId": "abcdefgh34", "memberId": "m1" }),
        json!({ "t": "skipTeamMember", "runId": "abcdefgh34", "memberId": "m1" }),
    ] {
        assert!(may_json(message.clone(), &NONE), "{}", message["t"]);
    }
    assert!(!may_json(json!({ "t": "launchTeam", "id": "abcdefgh12", "task": "" }), &NONE));
    let told = shown(&teams(), &NONE).to_string();
    for secret in ["/Users/me", "secret brief", "secret part", "secret way"] {
        assert!(!told.contains(secret), "{secret}");
    }
    assert!(told.contains("Pico"));
    assert_eq!(shown(&teams(), &FULL), teams());
}

fn machine() -> Value {
    json!({ "id": "abcdefgh", "name": "box", "address": "https://box.example.ts.net", "state": "online" })
}

fn default_and_full() -> [DevicePermissions; 2] {
    [DEFAULT_DEVICE_PERMISSIONS, DevicePermissions { full: true, ..DEFAULT_DEVICE_PERMISSIONS }]
}

/// never links nor manages one, full access or not
#[test]
fn never_links_nor_manages_a_machine() {
    for permissions in default_and_full() {
        for message in [
            json!({ "t": "machineLink", "address": "x" }),
            json!({ "t": "machineLinkCancel" }),
            json!({ "t": "machineRename", "id": "abcdefgh", "name": "x" }),
            json!({ "t": "machineRemove", "id": "abcdefgh" }),
            json!({ "t": "machineRetry", "id": "abcdefgh" }),
        ] {
            assert!(!may_json(message.clone(), &permissions), "{}", message["t"]);
        }
    }
}

/// hears of them without their address, full access or not
#[test]
fn hears_of_machines_without_their_address() {
    let mut known = machine();
    known["sessions"] = json!([]);
    for permissions in default_and_full() {
        assert_eq!(
            shown(&json!({ "t": "machines", "machines": [machine()], "linking": { "code": "123456" } }), &permissions),
            json!({ "t": "machines", "machines": [{ "id": "abcdefgh", "name": "box", "state": "online" }], "linking": null })
        );
        let told = shown(&server_sample("hello", json!({ "machines": [known.clone()] })), &permissions).to_string();
        assert!(told.contains("box") && !told.contains("box.example"), "{told}");
    }
}

/// keeps which machine a message is about, once redacted
#[test]
fn keeps_which_machine_a_message_is_about() {
    let message = json!({ "t": "claude", "claude": { "found": true, "path": "/bin/claude" }, "machine": "abcdefgh" });
    assert_eq!(shown(&message, &DEFAULT_DEVICE_PERMISSIONS), json!({ "t": "claude", "claude": { "found": true }, "machine": "abcdefgh" }));
}

fn offered(kind: &str) -> Value {
    let mut state = serde_json::to_value(no_devices()).unwrap();
    state["pairing"] = json!({ "via": "tailscale", "kind": kind, "url": "https://laptop.example.ts.net/computer#id.code", "expiresAt": 1, "request": { "id": "r", "name": "box", "code": "123456" } });
    json!({ "t": "devices", "state": state })
}

/// never offers to link one nor answers one that asks, full access or not
#[test]
fn never_links_another_computer() {
    for permissions in default_and_full() {
        assert!(!may_json(json!({ "t": "deviceOffer", "via": "tailscale", "kind": "computer" }), &permissions));
        for allow in [true, false] {
            assert!(!device_may(&sent(json!({ "t": "deviceDecide", "requestId": "r", "allow": allow })), &permissions, Some(&DeviceKind::Computer)));
        }
    }
}

/// A kind of another version is no phone's to offer either.
#[test]
fn offers_nothing_but_a_phone() {
    for permissions in default_and_full() {
        assert!(!may_json(json!({ "t": "deviceOffer", "via": "tailscale", "kind": "server" }), &permissions));
    }
}

/// still adds a phone with full access
#[test]
fn still_adds_a_phone_with_full_access() {
    let full = default_and_full()[1].clone();
    assert!(may_json(json!({ "t": "deviceOffer", "via": "tailscale", "kind": "mobile" }), &full));
    assert!(device_may(&sent(json!({ "t": "deviceDecide", "requestId": "r", "allow": true })), &full, Some(&DeviceKind::Mobile)));
}

/// hears nothing of one being linked: neither its address nor who asks
#[test]
fn hears_nothing_of_a_computer_being_linked() {
    let [default, full] = default_and_full();
    assert_eq!(shown(&offered("computer"), &default), Value::Null);
    assert_eq!(shown(&offered("computer"), &full), json!({ "t": "devices", "state": no_devices() }));
    assert_eq!(shown(&offered("mobile"), &full), offered("mobile"));
}

/// can always be stopped, and is turned on or agreed to at the computer only, full access included
#[test]
fn turns_the_mac_apps_on_at_the_computer_only() {
    for permissions in [NONE, ALL, FULL] {
        assert!(may_json(json!({ "t": "computerStop", "sessionId": "s1" }), &permissions));
        for message in [
            json!({ "t": "computer", "sessionId": "s1", "action": "on" }),
            json!({ "t": "computer", "sessionId": "s1", "action": "resume" }),
            json!({ "t": "computerForget", "bundleId": "com.apple.Notes" }),
            json!({ "t": "computerAnswer", "sessionId": "s1", "cardId": "c1", "answer": "allow" }),
        ] {
            assert!(!may_json(message.clone(), &permissions), "{message}");
        }
    }
}

/// shows where it stands
#[test]
fn shows_where_the_mac_apps_stand() {
    let message = json!({ "t": "computer", "sessionId": "s1", "computer": null });
    assert_eq!(shown(&message, &NONE), message);
}
