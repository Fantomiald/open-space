use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::saved::{SavedState, StoredState, parse_stored_session, read_state, write_state};

/// 2026-12-23, in ms.
const NOW: f64 = 1_798_000_000_000.0;
const WORK: &str = if cfg!(windows) { "C:\\work" } else { "/work" };

fn read_at(file: &Path) -> (StoredState, Vec<String>) {
    let mut told = Vec::new();
    let state = read_state(file, NOW, |message| told.push(message.to_owned()));
    (state, told)
}

fn write(file: &Path, state: &StoredState) {
    let StoredState { sessions, commands, quota, quotas, limit_questions, stopped, resumes, runs } = state;
    let saved = SavedState { sessions: sessions.clone(), commands, quota: quota.as_ref(), quotas, limit_questions, stopped, resumes, runs: runs.clone() };
    write_state(file, saved).unwrap();
}

fn written(file: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

/// `value` as a session of the file, then as it would be written again.
fn saved_again(value: Value) -> Value {
    serde_json::to_value(parse_stored_session(&value).expect("a session")).unwrap()
}

/// A session with nothing but what it cannot do without, then `more`.
fn session(more: Value) -> Value {
    let mut session = json!({ "id": "s1", "cwd": WORK, "state": "wait" });
    session.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    session
}

/// What a saved session that says nothing is read as.
fn bare() -> Value {
    json!({
        "id": "s1", "cwd": WORK, "state": "wait", "name": "s1", "model": "", "activeModel": "", "permissionMode": "manual",
        "stateSince": 0, "createdAt": 0, "turns": 0, "permissions": [], "subagents": [], "command": "", "lastMessage": "",
        "resumable": false, "lastSeq": 0,
    })
}

/// Every field a saved session keeps (`$cwd`: a folder of this system).
const FULL: &str = r#"{
        "id": "11111111-1111-4111-8111-111111111111", "cwd": "$cwd", "state": "work", "name": "Session 1", "model": "claude-haiku-5-5",
        "activeModel": "claude-haiku-5-5", "effort": "low", "ultracode": true, "fastMode": true, "permissionMode": "plan",
        "introducedAs": "Alpha", "title": "Tidy the invoice page", "titleDraft": true, "named": true, "forkOf": "s0", "quietFrom": 0,
        "conversationId": "c-1", "context": { "used": 1200, "max": 200000 },
        "cache": { "requests": [{ "at": 5, "model": "claude-haiku-5-5", "read": 900, "write": 200, "uncached": 100, "output": 50 }],
            "totals": { "requests": 1, "read": 900, "write": 200, "uncached": 100, "output": 50, "rebuilds": 0, "rebuildUsd": 0 } },
        "tags": ["billing"], "seenSeq": 2, "suggestedTag": "work",
        "pending": [{ "id": "p1", "text": "Choose the colour", "since": 5 }], "dismissedPending": ["Push"],
        "pullRequests": [{ "forge": "github", "host": "github.com", "repo": "me/app", "number": 3, "url": "https://github.com/me/app/pull/3",
            "title": "Fix", "state": "open", "base": "main", "head": "fix", "checks": "success", "review": "none", "headSha": "abc",
            "changesAt": "2026-12-01T00:00:00Z", "watched": true, "checkedAt": 7 }],
        "repo": { "root": "$cwd", "main": "$cwd", "branch": "main" }, "firstMessage": "Tidy", "resting": true, "remoteSession": "cse_a1",
        "manual": { "tags": true, "section": true, "added": ["a"], "removed": ["b"] },
        "untrusted": true, "project": "$cwd", "spawned": true, "spawnedBy": "s0", "fromRun": true, "strictModes": true,
        "restWhenDone": true, "hidden": true,
        "queued": [{ "id": "q1", "text": "go", "images": 1, "files": 2, "handoff": "codex", "relay": { "from": "claude", "since": null }, "quiet": true }],
        "pausedUntil": 9.5, "pausedCrons": 2,
        "worktree": { "branch": "b", "base": "main", "root": "$cwd", "mainRoot": "$cwd", "home": "$cwd",
            "status": { "ahead": 1, "behind": 0, "files": 2, "dirty": 0, "head": "abc" }, "canPr": true, "borrowed": true,
            "merge": { "step": "failed", "problem": { "kind": "dirty", "count": 2 }, "thenOff": true } },
        "toldPlace": "here", "toldSharedBrowser": true, "toldChrome": true, "accountsBrowser": "shared", "account": "side",
        "provider": "codex", "commands": [{ "name": "init", "description": "d", "argumentHint": "h" }],
        "providerConversations": { "codex": "c" }, "providerSeen": { "claude": 0, "codex": 4 }, "providerModels": { "codex": "gpt-6" },
        "providerOptions": { "codex": { "effort": "high" } },
        "agentOptions": [{ "id": "effort", "name": "Effort", "current": "high", "values": [{ "id": "high", "name": "High" }, { "id": "low", "name": "Low" }] }],
        "limitOrigin": { "agent": "claude", "backAt": 11 }, "agentLimits": { "codex": 12 },
        "pendingHandoff": { "from": "codex", "since": 3 }, "pendingSwitch": { "to": "claude", "reason": "limit" },
        "accountChosen": true, "toldSecrets": true, "toldWorkers": true, "toldMods": true,
        "forkAt": "u-1", "unread": true, "signedOut": true, "checkpointFrom": 2, "filesMovedOn": true, "leftConversations": ["c-0"],
        "rewound": { "cut": 4, "place": { "conversationId": "c-0", "resumable": true }, "checkpoint": 2 },
        "versions": { "shown": 1, "list": [{ "from": 1, "to": 3, "model": "", "place": { "resumable": false, "forkOf": "c-0", "forkAt": "u-0" }, "cut": 5, "checkpoint": 1 },
            { "from": 6, "to": 0, "model": "sonnet", "place": { "resumable": true } }] },
        "trigger": { "id": "trig0001", "name": "Morning", "role": "dev" },
        "team": { "runId": "run00001", "teamId": "team0001", "name": "Build", "member": "m1", "agent": "scout", "copy": 2 },
        "runEnd": "succeeded", "role": "dev", "allowedTools": ["Read", "Bash(npm test *)"],
        "restrict": { "plugins": [], "mcpServers": [], "claudeMd": [], "skills": [], "autoMemoryOff": true },
        "stateSince": 1, "createdAt": 2, "turns": 3, "command": "c", "lastMessage": "m", "lastWords": "w",
        "result": { "text": "done", "turn": 3 }, "error": "e", "resumable": true
}"#;

fn full() -> Value {
    serde_json::from_str(&FULL.replace("$cwd", &WORK.replace('\\', "\\\\"))).unwrap()
}

#[test]
fn loses_no_field_of_a_saved_session() {
    let mut expected = full();
    // what is computed again, and written all the same
    expected.as_object_mut().unwrap().extend(json!({ "permissions": [], "subagents": [], "lastSeq": 0 }).as_object().unwrap().clone());
    let again = saved_again(full());
    assert_eq!(again, expected);
    assert_eq!(saved_again(again), expected, "and again from what was written");
}

#[test]
fn reads_a_session_that_says_nothing() {
    assert_eq!(saved_again(session(json!({}))), bare());
    for refused in [
        json!(null),
        json!([]),
        json!({ "cwd": WORK, "state": "wait" }),
        session(json!({ "id": "not an id" })),
        session(json!({ "cwd": "" })),
        session(json!({ "state": "asleep" })),
    ] {
        assert!(parse_stored_session(&refused).is_none(), "{refused}");
    }
}

#[test]
fn reads_the_shapes_of_older_versions() {
    let older = session(
        json!({ "tag": "legacy", "turns": 1, "restricted": true, "lastSeq": 2, "permissions": [1], "subagents": [{ "id": "a" }], "limitHandoff": true, "claudeBackAt": 8, "aFieldOfTheFuture": 1 }),
    );
    let mut expected = bare();
    expected
        .as_object_mut()
        .unwrap()
        .extend(json!({ "tags": ["legacy"], "turns": 1, "named": true, "limitOrigin": { "agent": "claude", "backAt": 8 } }).as_object().unwrap().clone());
    assert_eq!(saved_again(older), expected);
    // a name kept as a subject by mistake
    let stray = saved_again(session(json!({ "name": "Session 3", "title": " The export ", "titleDraft": true })));
    assert_eq!((&stray["title"], &stray["titleDraft"]), (&json!("The export"), &json!(true)));
    let stray = saved_again(session(json!({ "name": "Alpha", "title": "Alpha", "titleDraft": true })));
    assert_eq!((stray.get("title"), stray.get("titleDraft")), (None, None));
    // a merge asked when the server stopped is told as stopped
    let asked = json!({ "branch": "b", "base": "main", "root": WORK, "mainRoot": WORK, "home": WORK, "merge": { "step": "asked", "retried": true } });
    assert_eq!(saved_again(session(json!({ "worktree": asked })))["worktree"]["merge"], json!({ "step": "failed", "problem": { "kind": "stopped" } }));
}

#[test]
fn reads_a_place_in_the_queue_of_merges_and_why_it_left_it() {
    let read = |merge: Value| {
        let worktree = json!({ "branch": "b", "base": "main", "root": WORK, "mainRoot": WORK, "home": WORK, "merge": merge });
        saved_again(session(json!({ "worktree": worktree })))["worktree"]["merge"].clone()
    };
    // a check cut by the stop waits again; the rest is kept: a rebase or a landing is looked at first, a fix goes to the back once over
    for (saved, read_as) in [("waiting", "waiting"), ("preparing", "preparing"), ("checking", "waiting"), ("fixing", "fixing"), ("rebasing", "rebasing"), ("landing", "landing")] {
        let merge = json!({ "step": "queued", "stage": saved, "at": 5, "returns": 1, "why": "red" });
        assert_eq!(read(merge), json!({ "step": "queued", "stage": read_as, "at": 5, "returns": 1, "why": "red" }), "{saved}");
    }
    for problem in [
        json!({ "kind": "conflict", "files": ["a.ts", "b.ts"] }),
        json!({ "kind": "red", "code": 1, "output": "boom" }),
        json!({ "kind": "noStart", "code": 127, "output": "not found" }),
        json!({ "kind": "timedOut", "minutes": 20, "output": "" }),
        json!({ "kind": "noCheck" }),
    ] {
        let failed = json!({ "step": "failed", "problem": problem, "queued": true });
        assert_eq!(read(failed.clone()), failed);
    }
}

#[test]
fn leaves_out_what_does_not_fit() {
    let invalid = session(json!({
        "effort": "huge", "ultracode": "yes", "fastMode": 1, "permissionMode": "bypassPermissions", "forkOf": "a b", "quietFrom": -1,
        "conversationId": "../x", "context": { "used": 1, "max": 0 }, "seenSeq": 1.5, "pending": [{ "id": "p 1", "text": "t", "since": 1 }, { "id": "p", "text": "t" }],
        "dismissedPending": [1, ""], "pullRequests": [{ "forge": "github", "host": "github.com", "repo": "me", "number": 1 }],
        "repo": { "root": "relative", "main": WORK }, "manual": { "added": ["a"] }, "remoteSession": "x", "project": "relative",
        "queued": [{ "text": "no id" }, { "id": "q" }], "pausedUntil": 0, "pausedCrons": 0.5,
        "worktree": { "branch": "b", "base": "main", "root": "relative", "mainRoot": WORK, "home": WORK }, "accountsBrowser": "safari",
        "account": "../x", "provider": "claude", "commands": [{ "name": "x" }], "providerConversations": { "codex": "a b", "claude": "c" },
        "providerSeen": { "codex": -1 }, "providerModels": { "codex": "--help" }, "agentLimits": { "codex": 0 },
        "pendingSwitch": { "to": "claude", "reason": "whim" }, "trigger": { "id": "x" }, "team": { "runId": "run00001", "teamId": "team0001", "member": "M 1" },
        "runEnd": "half", "role": "a b", "allowedTools": ["a(b"], "restrict": { "plugins": [], "mcpServers": [], "claudeMd": [], "skills": [], "autoMemoryOff": false },
        "lastWords": "", "result": { "text": "" }, "error": "",
    }));
    assert_eq!(saved_again(invalid), bare());
}

#[test]
fn cuts_the_long_texts_as_javascript_does() {
    let cut = saved_again(session(json!({ "title": "😀".repeat(100), "firstMessage": "a".repeat(400), "result": { "text": "r".repeat(500), "turn": 1 } })));
    let length = |key: &Value| key.as_str().unwrap().encode_utf16().count();
    assert_eq!((length(&cut["title"]), length(&cut["firstMessage"]), length(&cut["result"]["text"])), (120, 300, 400));
}

#[test]
fn writes_what_the_old_server_writes_for_its_data_folder() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("sessions.json");
    // sessions.json of the made-up data folder of the contract tests, its blanks filled
    let module = include_str!("../../../../contract/office-data.ts");
    let template = module.split("'sessions.json': `").nth(1).unwrap().split('`').next().unwrap();
    let mut text = template.replace("{{work}}", if cfg!(windows) { "C:\\\\work" } else { "/work" });
    while let Some(at) = text.find("\"{{") {
        let end = at + text[at..].find("}}\"").unwrap() + 3;
        text.replace_range(at..end, "1800000000000");
    }
    fs::write(&file, text).unwrap();
    let (state, told) = read_at(&file);
    assert_eq!((state.sessions.len(), told.len()), (3, 0));
    write(&file, &state);
    let saved = written(&file);
    assert_eq!(saved["version"], 1);
    assert_eq!(saved["commands"], json!([{ "name": "compact", "description": "Summarize the conversation" }]));
    assert_eq!((&saved["quota"], &saved["quotas"]), (&json!(null), &json!({})));
    assert_eq!(saved["limitQuestions"][0]["sessions"], json!(["33333333-3333-4333-8333-333333333333"]));
    let [alpha, beta, gamma] = saved["sessions"].as_array().unwrap().as_slice() else { panic!("three sessions") };
    assert_eq!(alpha.get("aFieldOfTheFuture"), None);
    assert_eq!(
        (&alpha["result"], &alpha["pending"][0]["id"], &alpha["cache"]["totals"]["read"]),
        (&json!({ "text": "The totals line up.", "turn": 3 }), &json!("p1"), &json!(900))
    );
    assert_eq!((&beta["tags"], &beta["permissionMode"], &beta["named"], beta.get("restricted")), (&json!(["legacy"]), &json!("manual"), &json!(true), None));
    assert_eq!((&gamma["team"]["member"], &gamma["trigger"]["name"], &gamma["account"]), (&json!("m1"), &json!("Morning check"), &json!("side")));
    let (again, _) = read_at(&file);
    assert_eq!(again.sessions, state.sessions);
}

#[test]
fn keeps_the_usage_until_it_resets() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("sessions.json");
    let quota =
        |resets: u64| json!({ "fiveHour": 0.5, "resetsAt": resets, "windows": [{ "name": "five_hour", "utilization": 0.5, "resetsAt": resets }, { "name": "bad" }], "seenAt": 4 });
    let weekly = |resets: u64| json!({ "fiveHour": null, "resetsAt": null, "windows": [{ "name": "seven_day", "utilization": 0.1, "resetsAt": resets }] });
    // in seconds or in milliseconds
    let (later, passed) = (NOW as u64 / 1000 + 60, NOW as u64 - 1);
    fs::write(&file, json!({ "quota": quota(later), "quotas": { "side": weekly(later), "gone": quota(passed), "over": weekly(passed), "Bad Id": quota(later), "": quota(later), "odd": { "windows": [] } } }).to_string()).unwrap();
    let (state, _) = read_at(&file);
    write(&file, &state);
    let saved = written(&file);
    let mut kept = quota(later);
    kept["windows"].as_array_mut().unwrap().pop();
    assert_eq!(saved["quota"], kept);
    assert_eq!(saved["quotas"], json!({ "side": weekly(later) }));
}

#[test]
fn moves_aside_a_list_it_cannot_read() {
    for unreadable in ["{\"sessions\": [", "[]", "null"] {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("sessions.json");
        fs::write(&file, unreadable).unwrap();
        let (state, told) = read_at(&file);
        assert!(state.sessions.is_empty() && !file.exists(), "{unreadable}");
        let kept = fs::read_dir(folder.path()).unwrap().next().unwrap().unwrap().path();
        assert!(kept.to_string_lossy().contains("sessions.json.corrupt-"));
        assert_eq!(fs::read_to_string(kept).unwrap(), unreadable);
        assert!(told[0].starts_with("sessions.json is unreadable, moved to "), "{told:?}");
    }
    let folder = tempfile::tempdir().unwrap();
    let (state, told) = read_at(&folder.path().join("sessions.json"));
    assert!(state.sessions.is_empty() && state.quota.is_none() && told.is_empty(), "no list yet is no trouble");
}

#[test]
fn writes_the_list_whole_without_the_workers() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("sessions.json");
    let mut info = parse_stored_session(&session(json!({}))).unwrap();
    info.workers = Some(Vec::new());
    write(&file, &StoredState { sessions: vec![info], limit_questions: json!([]), ..StoredState::default() });
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        text.starts_with("{\"version\":1,\"sessions\":[{") && !text.contains("workers") && text.ends_with("\"commands\":[],\"quota\":null,\"quotas\":{},\"limitQuestions\":[]}"),
        "{text}"
    );
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

/// what of going back cannot be read is left out
#[test]
fn leaves_out_a_way_back_that_cannot_be_read() {
    let broken = json!({
        "forkAt": "a b", "checkpointFrom": 0, "leftConversations": ["../x"], "rewound": { "place": {} },
        "versions": { "shown": 0, "list": [{ "from": 1, "to": 2, "model": "", "place": {} }] },
    });
    assert_eq!(saved_again(session(broken)), bare());
}
