//! The old `machine-messages.test.ts`.

use std::fs;

use serde_json::{Map, Value, json};
use shared::types::{ClientMessage, OfficeEvent, OwnMessage, SessionInfo};

use super::session;
use crate::base::{fixture, json as js};
use crate::claude::stream::normalizer::{Host, Normalizer, Output};
use crate::devices::linked::computer_scope::computer_scope;
use crate::machines::link::{from_machine, to_machine};

const M: &str = "m1234567";
const HOME: &str = "/home/lina";

fn hash() -> String {
    format!("{}.png", "a".repeat(64))
}

fn prefixed(id: &str) -> String {
    format!("{M}_{id}")
}

/// What reaches this computer of a message, as the page would get it.
fn through(message: &Value) -> Option<Value> {
    let found = from_machine(M, message, HOME)?;
    // a shape that does not fit the type it stands for would go on as a message of another version, which phones never get
    assert!(!matches!(found.message, OwnMessage::Other(_)), "{message} was not read as its type");
    Some(js::parse(&js::stringify(&found)).unwrap())
}

/// `{ ...value, ...more }`
fn with(value: &Value, more: Value) -> Value {
    let mut out: Map<String, Value> = value.as_object().unwrap().clone();
    out.extend(more.as_object().unwrap().clone());
    Value::Object(out)
}

/// The events left of a log holding these.
fn events(list: &[Value]) -> Vec<Value> {
    let logged: Vec<Value> = list.iter().enumerate().map(|(at, ev)| json!({ "seq": at + 1, "at": 1, "ev": ev })).collect();
    let found = through(&json!({ "t": "log", "sessionId": "s1", "events": logged, "truncated": false })).unwrap();
    found["events"].as_array().unwrap().iter().map(|each| each["ev"].clone()).collect()
}

/// every field a session may carry
fn full() -> Value {
    let text = r#"{
        "ref": "asked-1", "forkOf": "c0", "forkAt": "m1", "checkpointFrom": 2, "filesMovedOn": true, "leftConversations": ["c9"],
        "rewound": { "cut": 4, "place": { "conversationId": "c2", "forkOf": "c0", "forkAt": "m1", "resumable": true }, "checkpoint": 1 },
        "versions": { "shown": 1, "list": [{ "from": 1, "to": 2, "model": "m", "place": { "resumable": false }, "cut": 3, "checkpoint": 2 }] },
        "signedOut": true, "unread": true, "claudeVersion": "2.1.0", "compacting": "auto", "quietFrom": 3, "effort": "high", "ultracode": true, "fastMode": true,
        "fastModeBlocked": "cooldown", "introducedAs": "Lina", "tags": ["Pro"], "suggestedTag": "PDF", "title": "Fix", "titleDraft": true, "named": true, "untrusted": true,
        "pending": [{ "id": "p", "text": "a key", "since": 1 }], "dismissedPending": ["q"], "git": { "dirty": 1, "unpushed": 2, "noUpstream": false, "branch": "main" },
        "ticket": { "key": "PROJ-3", "title": "t", "url": "https://a.b/PROJ-3" }, "pullRequests": [{ "forge": "github", "host": "github.com", "repo": "a/b", "number": 1, "url": "https://github.com/a/b/pull/1", "title": "t", "state": "open",
            "base": "main", "head": "x", "checks": "success", "review": "none", "headSha": "abc", "changesAt": "now", "conflicts": true, "watched": true, "checkedAt": 1 }],
        "repo": { "root": "/r", "main": "/r", "branch": "main" }, "firstMessage": "hi", "manual": { "tags": true, "section": true, "added": ["a"], "removed": ["b"] },
        "autoTag": "a", "resting": true,
        "queued": [{ "id": "q1", "text": "next", "images": 1, "files": 1, "handoff": "claude", "relay": { "from": "codex", "since": null }, "quiet": true, "sender": { "id": "s2", "name": "Margot" }, "held": true }],
        "busySince": 2, "remoteSession": "r",
        "permissions": [{ "requestId": "r1", "who": "chef", "tool": "Bash", "detail": "ls", "canAlways": true, "always": ["ls"],
            "questions": [{ "question": "Which?", "header": "h", "options": [{ "label": "a", "description": "b" }], "multiSelect": false, "hint": "x" }],
            "secrets": ["TOKEN"], "declinable": true,
            "diff": { "path": "a", "created": false, "added": 1, "removed": 0, "hunks": [{ "oldStart": 1, "newStart": 1, "lines": ["+a"] }], "truncated": true },
            "reason": "why", "cause": "rule" }],
        "secrets": ["TOKEN"], "inheritedSecrets": ["TOKEN"], "project": "/r", "spawned": true, "fromRun": true, "strictModes": true, "restWhenDone": true,
        "subagents": [{ "id": "a1", "name": "n", "type": "t", "task": "do" }], "workers": [{ "id": "w1", "name": "n", "worker": "codex", "kind": "review", "since": 1 }],
        "background": [{ "id": "b1", "description": "d", "kind": "shell" }],
        "scheduled": 1, "pausedUntil": 2, "pausedCrons": 1, "lastWords": "bye", "result": { "text": "ok", "turn": 1 }, "error": "e", "turnFailed": true, "seenSeq": 1,
        "conversationId": "c1", "context": { "used": 1, "max": 2 }, "agentCostUsd": 0.5,
        "cache": { "requests": [{ "at": 1, "model": "m", "fast": true, "read": 1, "write": 1, "uncached": 1, "output": 1, "ttl": "5m", "rebuild": "idle", "rebuildUsd": 0.1 }],
            "totals": { "requests": 1, "read": 1, "write": 1, "uncached": 1, "output": 1, "rebuilds": 1, "rebuildUsd": 0.1 } },
        "remote": { "url": "", "state": "connecting" },
        "chrome": { "url": "https://example.com", "title": "t", "at": 1, "picture": { "name": "HASH", "url": "https://example.com", "at": 1 } },
        "suggestion": "go", "accountsBrowser": "shared", "account": "work", "provider": "codex", "providerConversations": { "codex": "c" },
        "providerSeen": { "claude": 1, "codex": 2 }, "providerFork": "codex", "providerModels": { "codex": "m" }, "providerOptions": { "codex": { "effort": "high" } },
        "agentOptions": [{ "id": "effort", "name": "Effort", "category": "thought_level", "current": "high",
            "values": [{ "id": "low", "name": "Low", "description": "d" }, { "id": "high", "name": "High" }] }],
        "commands": [{ "name": "x", "description": "d", "argumentHint": "a", "aliases": ["y"] }],
        "limitOrigin": { "agent": "claude", "backAt": 1 }, "agentLimits": { "codex": 1 }, "pendingHandoff": { "from": "claude", "since": null },
        "pendingSwitch": { "to": "codex", "reason": "limit" }, "accountChosen": true,
        "worktree": { "branch": "b", "base": "main", "root": "/r/w", "mainRoot": "/r", "home": "/r", "status": { "ahead": 1, "behind": 0, "files": 1, "dirty": 0, "head": "abc" },
            "canPr": true, "canCheck": true, "borrowed": true, "merge": { "step": "failed", "problem": { "kind": "git", "text": "no" }, "thenOff": true } },
        "checkout": "/r", "toldPlace": "/r", "toldSharedBrowser": true, "toldChrome": true, "toldSecrets": true, "toldWorkers": true, "toldMods": true, "agent": "x", "runEnd": "succeeded",
        "role": "dev", "allowedTools": ["Read"], "alwaysAllowed": ["Bash(ls)"], "steers": true, "restrict": { "plugins": ["a@b"], "mcpServers": ["c"], "claudeMd": ["d"], "skills": ["e"], "autoMemoryOff": true, "tools": ["Workflow"] }
    }"#;
    session("s1", js::parse(&text.replace("HASH", &hash())).unwrap())
}

/// A field added to a session does not compile here until it is given in `full` and decided in the filter.
#[test]
fn the_full_session_has_every_field_a_machine_may_send() {
    #[rustfmt::skip]
    let SessionInfo {
        // the filter says `machine` itself; team, trigger, hidden and spawnedBy name things this computer does not have
        machine: _, team: _, trigger: _, hidden: _, spawned_by: _,
        id: _, name: _, cwd: _, model: _, active_model: _, permission_mode: _, state: _, state_since: _, created_at: _, turns: _, permissions: _, subagents: _,
        command: _, last_message: _, resumable: _, last_seq: _, title_draft, named, spawned, from_run, strict_modes, rest_when_done, turn_failed, account_chosen,
        told_shared_browser, told_chrome, told_secrets, told_workers, told_mods, signed_out, unread, files_moved_on, steers,
        fork_at, checkpoint_from, left_conversations, rewound, versions,
        r#ref, fork_of, claude_version, compacting, quiet_from, effort, ultracode, fast_mode, fast_mode_blocked, introduced_as, tags, suggested_tag, title, untrusted,
        pending, dismissed_pending, git, pull_requests, ticket, repo, first_message, manual, auto_tag, resting, queued, busy_since, remote_session, secrets, inherited_secrets,
        project, workers, background, scheduled, paused_until, paused_crons, last_words, result, error, seen_seq, conversation_id, context, agent_cost_usd, cache,
        remote, chrome, suggestion, accounts_browser, account, provider, provider_conversations, provider_seen, provider_fork, provider_models, provider_options, agent_options,
        commands, limit_origin, agent_limits, pending_handoff, pending_switch, worktree, checkout, told_place, agent, run_end, role, allowed_tools, always_allowed, restrict,
    } = serde_json::from_value(full()).unwrap();
    macro_rules! given {
        ($($field:ident),*) => { $(assert!($field.is_some(), stringify!($field));)* };
    }
    given!(r#ref, fork_of, claude_version, compacting, quiet_from, effort, ultracode, fast_mode, fast_mode_blocked, introduced_as, tags, suggested_tag, title, untrusted);
    given!(pending, dismissed_pending, git, pull_requests, ticket, repo, first_message, manual, auto_tag, resting, queued, busy_since, remote_session, secrets, inherited_secrets);
    given!(project, workers, background, scheduled, paused_until, paused_crons, last_words, result, error, seen_seq, conversation_id, context, agent_cost_usd, cache);
    given!(remote, chrome, suggestion, accounts_browser, account, provider, provider_conversations, provider_seen, provider_fork, provider_models, provider_options, agent_options);
    given!(fork_at, checkpoint_from, left_conversations, rewound, versions);
    given!(commands, limit_origin, agent_limits, pending_handoff, pending_switch, worktree, checkout, told_place, agent, run_end, role, allowed_tools, always_allowed, restrict);
    assert!(title_draft && named && spawned && from_run && strict_modes && rest_when_done && turn_failed && account_chosen);
    assert!(told_shared_browser && told_chrome && told_secrets && told_workers && told_mods && signed_out && unread && files_moved_on && steers);
}

/// carries a session whole, under an id of the machine
#[test]
fn carries_a_session_whole_under_an_id_of_the_machine() {
    let expected = with(&full(), json!({ "id": prefixed("s1"), "machine": M }));
    assert_eq!(through(&json!({ "t": "session", "session": full() })), Some(json!({ "t": "session", "session": expected })));
}

/// says whose it is itself, and drops what names things the laptop does not have
#[test]
fn says_whose_it_is_and_drops_what_the_laptop_does_not_have() {
    let sent = with(
        &full(),
        json!({
            "machine": "other000", "team": { "runId": "r", "teamId": "t", "name": "n", "member": "m" }, "trigger": { "id": "t", "name": "n" }, "hidden": true,
            "spawnedBy": "a-laptop-session", "unheardOf": 1
        }),
    );
    let found = through(&json!({ "t": "session", "session": sent })).unwrap();
    assert_eq!(found["session"], with(&full(), json!({ "id": prefixed("s1"), "machine": M })));
}

/// only ever names its own sessions, terminals, browsers and limit questions
#[test]
fn only_ever_names_its_own() {
    let found = through(&json!({ "t": "session", "session": session("a-laptop-session", json!({})) })).unwrap();
    assert_eq!(found["session"]["id"], prefixed("a-laptop-session").as_str());
    let cases = [
        (json!({ "t": "forgotten", "sessionId": "s1" }), json!({ "t": "forgotten", "sessionId": prefixed("s1") })),
        (
            json!({ "t": "terminalOpened", "requestId": "req", "terminalId": "t1" }),
            json!({ "t": "terminalOpened", "requestId": "req", "terminalId": prefixed("t1"), "machine": M }),
        ),
        (json!({ "t": "terminalOpened", "requestId": "req", "error": "no" }), json!({ "t": "terminalOpened", "requestId": "req", "error": "no", "machine": M })),
        (
            json!({ "t": "terminalOutput", "terminalId": "t1", "data": "x", "replay": true }),
            json!({ "t": "terminalOutput", "terminalId": prefixed("t1"), "data": "x", "replay": true }),
        ),
        (
            json!({ "t": "devServers", "servers": [{ "sessionId": "s1", "port": 5173, "name": "dev", "taskId": "b1", "pid": 12 }] }),
            json!({ "t": "devServers", "servers": [{ "sessionId": prefixed("s1"), "port": 5173, "name": "dev", "taskId": "b1" }], "machine": M }),
        ),
        (
            json!({ "t": "projectCommands", "sessionId": "s1", "commands": [{ "name": "dev", "command": "npm run dev" }] }),
            json!({ "t": "projectCommands", "sessionId": prefixed("s1"), "commands": [{ "name": "dev", "command": "npm run dev" }] }),
        ),
        (json!({ "t": "browser", "sessionId": "s1", "lane": 0, "browser": null }), json!({ "t": "browser", "sessionId": prefixed("s1"), "lane": 0, "browser": null })),
    ];
    for (sent, expected) in cases {
        assert_eq!(through(&sent), Some(expected));
    }
    let tabs = through(&json!({ "t": "terminalTabs", "available": true, "tabs": [{ "id": "t1", "sessionId": "s1", "title": "sh", "exitCode": 0, "shell": "posix" }] })).unwrap();
    assert_eq!(tabs["tabs"], json!([{ "id": prefixed("t1"), "sessionId": prefixed("s1"), "title": "sh", "exitCode": 0, "shell": "posix" }]));
    let question = json!({ "id": "q1", "account": "", "direction": "away", "resetsAt": null, "sessions": ["s1"], "answer": "wait", "agent": "codex" });
    let expected = with(&question, json!({ "id": prefixed("q1"), "sessions": [prefixed("s1")] }));
    assert_eq!(through(&json!({ "t": "limitQuestions", "questions": [question] })), Some(json!({ "t": "limitQuestions", "questions": [expected], "machine": M })));
}

/// is nothing for a type not listed, or for what is not a message
#[test]
fn is_nothing_for_a_type_not_listed() {
    for message in [
        json!({ "t": "devices", "state": {} }),
        json!({ "t": "keys", "state": {} }),
        json!({ "t": "accounts", "accounts": [] }),
        json!({ "t": "preferences" }),
        json!({ "t": "mods", "mods": [] }),
        json!({ "t": "took", "mid": "x" }),
        json!({ "t": "machine", "id": M, "sessions": [] }),
        json!({ "t": "constructor" }),
        json!({ "t": "__proto__" }),
        json!({ "t": "toString" }),
        json!({ "t": 7 }),
        json!({}),
        json!([]),
        json!("hello"),
        json!(null),
        json!(4),
    ] {
        assert_eq!(through(&message), None, "{message}");
    }
}

/// drops a message of the wrong shape, never throws
#[test]
fn drops_a_message_of_the_wrong_shape() {
    let broken = |more: Value| json!({ "t": "session", "session": with(&full(), more) });
    let mut nameless = full();
    nameless.as_object_mut().unwrap().remove("id");
    for message in [
        json!({ "t": "session" }),
        json!({ "t": "session", "session": nameless }),
        broken(json!({ "id": "a/b" })),
        broken(json!({ "id": "x".repeat(92) })),
        broken(json!({ "name": { "toString": null } })),
        broken(json!({ "state": "asleep" })),
        broken(json!({ "subagents": "none" })),
        json!({ "t": "ev", "sessionId": "s1", "seq": "one", "at": 1, "ev": { "k": "cleared" } }),
        json!({ "t": "ev", "sessionId": "s1", "seq": 1, "at": 1, "ev": { "k": "say", "who": "chef", "text": {} } }),
        json!({ "t": "ev", "sessionId": "s1", "seq": 1, "at": 1, "ev": { "k": "constructor" } }),
        json!({ "t": "toast", "kind": "error", "text": ["a"] }),
        json!({ "t": "browser", "sessionId": "s1", "lane": -1, "browser": null }),
    ] {
        assert_eq!(through(&message), None, "{message}");
    }
}

fn preferences_of(preferences: Value) -> Value {
    let message = json!({ "t": "preferences", "preferences": preferences, "roots": [], "onboarded": true, "claudeDefaults": { "current": {}, "outputStyles": [] } });
    through(&message).unwrap()["preferences"].clone()
}

/// offers the agents added there, which come without their command, and never keeps one
#[test]
fn offers_the_agents_added_there_without_their_command() {
    let goose = json!({ "id": "acp-goose", "name": "Goose", "on": true, "model": "" });
    let other = with(&goose, json!({ "id": "acp-other", "command": "rm -rf /" }));
    let found = preferences_of(json!({ "agents": [goose, other, with(&goose, json!({ "id": "not an id" })), "junk"] }));
    assert_eq!(found["agents"], json!([with(&goose, json!({ "command": "" })), with(&other, json!({ "command": "" }))]));
}

/// tells what an agent there can be set to, and drops what is not one of its options
#[test]
fn tells_what_an_agent_there_can_be_set_to() {
    let effort = json!({ "id": "effort", "name": "Effort", "current": "low", "values": [{ "id": "low", "name": "Low" }, { "id": "high", "name": "High" }] });
    let details = |options: Value| {
        let message = json!({ "t": "workerStatus", "workers": { "codex": "ready" }, "details": { "codex": { "models": [], "limits": [], "options": options } } });
        through(&message).unwrap()["details"]["codex"].get("options").cloned()
    };
    assert_eq!(details(json!([effort, { "id": "broken" }, "none", with(&effort, json!({ "id": "speed", "values": "all" }))])), Some(json!([effort])));
    assert_eq!(details(json!("all")), None);
    let sent = session("s1", json!({ "providerOptions": { "codex": { "effort": "high", "odd": 4 } } }));
    let kept = through(&json!({ "t": "session", "session": sent })).unwrap();
    assert_eq!(kept["session"]["providerOptions"], json!({ "codex": { "effort": "high" } }));
}

/// keeps the good of a list and drops the bad, and of a session’s optional fields
#[test]
fn keeps_the_good_of_a_list_and_drops_the_bad() {
    let sent = [json!({ "k": "cleared" }), json!({ "k": "unheardOf" }), json!({ "k": "note", "text": 4 }), json!(null), json!({ "k": "error", "message": "m" })];
    assert_eq!(events(&sent), [json!({ "k": "cleared" }), json!({ "k": "error", "message": "m" })]);
    let sent = session("s1", json!({ "effort": "huge", "pullRequests": [{ "url": "javascript:alert(1)" }], "tags": "x", "unknown": true }));
    let kept = through(&json!({ "t": "session", "session": sent })).unwrap();
    assert_eq!(kept["session"], session(&prefixed("s1"), json!({ "pullRequests": [], "machine": M })));
}

/// keeps where a session stands in the queue of merges, word by word, and nothing else of it
#[test]
fn keeps_where_a_session_stands_in_the_queue() {
    let sent = |merge: &Value| {
        let worktree = json!({ "branch": "b", "base": "main", "root": "/r/w", "mainRoot": "/r", "home": "/r", "merge": merge });
        through(&json!({ "t": "session", "session": session("s1", json!({ "worktree": worktree })) })).unwrap()["session"]["worktree"]["merge"].clone()
    };
    let failed = |problem: Value| json!({ "step": "failed", "problem": problem, "queued": true });
    let mut kept: Vec<Value> = ["waiting", "preparing", "rebasing", "checking", "landing"].map(|stage| json!({ "step": "queued", "stage": stage, "at": 1 })).into();
    kept.extend(["conflict", "red"].map(|why| json!({ "step": "queued", "stage": "fixing", "at": 1, "returns": 2, "why": why })));
    kept.extend([
        failed(json!({ "kind": "conflict", "files": ["a.ts"] })),
        failed(json!({ "kind": "red", "code": 1, "output": "1 failed" })),
        failed(json!({ "kind": "noStart", "code": 127, "output": "not found" })),
        failed(json!({ "kind": "timedOut", "minutes": 20, "output": "" })),
        failed(json!({ "kind": "noCheck" })),
    ]);
    for merge in kept {
        assert_eq!(sent(&with(&merge, json!({ "odd": 1 }))), merge);
    }
    for odd in [
        json!({ "step": "queued", "stage": "asleep", "at": 1 }),
        json!({ "step": "queued", "stage": "waiting" }),
        failed(json!({ "kind": "conflict", "files": "a.ts" })),
        failed(json!({ "kind": "red", "output": "no code" })),
    ] {
        assert_eq!(sent(&odd), Value::Null, "{odd}");
    }
    let odd = json!({ "step": "queued", "stage": "fixing", "at": 1, "returns": "two", "why": "tired" });
    assert_eq!(sent(&odd), json!({ "step": "queued", "stage": "fixing", "at": 1 }));
}

/// leads nowhere but to web addresses and to names of kept files
#[test]
fn leads_nowhere_but_to_web_addresses_and_kept_files() {
    let artifact = json!({ "k": "artifact", "who": "chef", "title": "t", "url": "https://claude.ai/x", "stored": hash() });
    assert_eq!(events(&[with(&artifact, json!({ "bundle": "abc/index.html" })), with(&artifact, json!({ "url": "javascript:alert(1)" }))]), std::slice::from_ref(&artifact));
    assert_eq!(events(&[with(&artifact, json!({ "stored": "../../secret" }))]), [with(&artifact, json!({ "stored": null }))]);
    assert_eq!(events(&[json!({ "k": "start", "text": "x", "images": [hash(), "../secret"] })]), [json!({ "k": "start", "text": "x", "images": [hash()] })]);
}

/// never offers a key the machine’s vault holds
#[test]
fn never_offers_a_key_of_the_machine_s_vault() {
    let ask = json!({ "k": "ask", "who": "chef", "requestId": "r", "tool": "secrets", "detail": "why", "canAlways": false, "secrets": ["A"] });
    assert_eq!(events(&[with(&ask, json!({ "keys": { "stored": [{ "name": "A" }], "canSave": true } }))]), [ask]);
}

fn scope() -> Value {
    serde_json::to_value(computer_scope()).unwrap()
}

/// tells its sessions and what it is at each connection, without the rest of the hello
#[test]
fn tells_its_sessions_and_what_it_is_at_each_connection() {
    let preferences = with(&preferences_of(json!({})), json!({ "model": "opus" }));
    let browser = json!({ "tabs": [{ "id": "T", "url": "u", "title": "t" }], "active": "T", "format": "desktop", "size": { "width": 1, "height": 2 }, "pointer": { "x": 0, "y": 0, "clicks": 1 }, "typing": false, "password": true, "typingChecks": 3 });
    let hello = json!({
        "t": "hello", "claude": { "found": true, "version": "2", "path": "/usr/bin/claude" }, "roots": ["/home/x"], "sessions": [session("s1", json!({})), { "id": "broken" }],
        "commands": [{ "name": "a" }], "folderCommands": { "/home/x": [{ "name": "b" }] },
        "models": [{ "value": "default", "label": "Default", "efforts": ["low"], "fast": true, "description": "d" }],
        "quota": { "fiveHour": 1, "resetsAt": null, "windows": [{ "name": "five_hour", "utilization": 1, "resetsAt": null }], "seenAt": 1 },
        "preferences": preferences, "workerStatus": { "codex": "ready" }, "needsNode": ["browser"],
        "workerDetails": { "codex": { "models": [{ "id": "a", "name": "A" }], "limits": [{ "percent": 1, "windowMinutes": 2, "resetsAt": 3 }], "plan": "p" } },
        "browserAvailable": true, "browsers": { "s1.1": browser }, "device": { "id": "d", "name": "laptop", "scope": scope() }, "version": "2.6.2", "boot": "b",
        "capabilities": ["protocol-1"], "crew": [{ "name": "x" }], "build": "z", "onboarded": true
    });
    let shown = preferences_of(preferences.clone());
    let expected = json!({
        "t": "machine", "id": M, "sessions": [session(&prefixed("s1"), json!({ "machine": M }))],
        "hello": {
            "claude": { "found": true, "version": "2" }, "roots": hello["roots"], "commands": hello["commands"], "folderCommands": hello["folderCommands"],
            "models": hello["models"], "quota": hello["quota"], "preferences": shown, "workerStatus": hello["workerStatus"], "needsNode": ["browser"], "workerDetails": hello["workerDetails"],
            "browserAvailable": true, "browsers": { prefixed("s1.1"): browser }, "device": { "scope": scope() }
        }
    });
    assert_eq!(through(&hello), Some(expected));
    assert_eq!(through(&hello).unwrap()["hello"]["preferences"]["model"], "opus");
}

/// is not lost for one odd part of its hello
#[test]
fn is_not_lost_for_one_odd_part_of_its_hello() {
    let hello = json!({
        "t": "hello", "sessions": [session("s1", json!({}))], "claude": "here", "roots": 4, "commands": [], "folderCommands": { "/a": "none", "/b": [{ "name": "b" }] },
        "models": [], "quota": { "fiveHour": "full" }, "preferences": null, "workerStatus": { "codex": "ready", "kimi": "asleep" }, "browserAvailable": "yes",
        "browsers": { "s1.first": {}, "s1": { "tabs": [], "active": null, "format": "watch", "size": null, "pointer": null, "typing": false } }, "device": { "scope": scope() }
    });
    let found = through(&hello).unwrap();
    assert_eq!(found["sessions"].as_array().unwrap().len(), 1);
    let mut rest = found["hello"].as_object().unwrap().clone();
    assert!(rest.remove("preferences").is_some());
    assert_eq!(
        Value::Object(rest),
        json!({
            "claude": { "found": false }, "roots": [], "commands": [], "folderCommands": { "/b": [{ "name": "b" }] }, "models": [], "quota": null,
            "workerStatus": { "codex": "ready" }, "browserAvailable": false, "browsers": {}, "device": { "scope": scope() }
        })
    );
}

// the real server sends a linked computer the card of the keys it holds
/// keeps a waiting key request of a session, without the machine’s keys card
#[test]
fn keeps_a_waiting_key_request_without_the_keys_card() {
    let prompt = json!({ "requestId": "r", "who": "chef", "tool": "os-secret", "detail": "why", "canAlways": false, "secrets": ["A"] });
    let sent = session("s1", json!({ "state": "perm", "permissions": [with(&prompt, json!({ "keys": { "stored": [] } }))] }));
    let found = through(&json!({ "t": "session", "session": sent })).unwrap();
    assert_eq!(found["session"]["permissions"], json!([prompt]));
}

/// keeps a long real log whole
#[test]
fn keeps_a_long_real_log_whole() {
    let diff = json!({ "path": "a", "created": false, "added": 40, "removed": 0, "hunks": [{ "oldStart": 1, "newStart": 1, "lines": vec!["+a"; 40] }] });
    let all = vec![json!({ "k": "diff", "who": "chef", "id": "a", "diff": diff }); 5000];
    assert_eq!(events(&all), all);
}

fn many() -> Vec<String> {
    (0..30_000).map(|index| format!("/a/{index}")).collect()
}

/// reads so much of a list and no more, whatever its kind
#[test]
fn reads_so_much_of_a_list_and_no_more() {
    let found = through(&json!({ "t": "directories", "directories": many() })).unwrap();
    assert_eq!(found["directories"].as_array().unwrap().len(), 10_000);
    let commands: Vec<Value> = many().iter().map(|name| json!({ "name": name })).collect();
    assert_eq!(through(&json!({ "t": "commands", "commands": commands })).unwrap()["commands"].as_array().unwrap().len(), 10_000);
    let by_folder: Map<String, Value> = many().into_iter().map(|folder| (folder, json!([]))).collect();
    let hello = json!({ "t": "hello", "sessions": [], "models": [], "commands": [], "folderCommands": by_folder, "browsers": {}, "device": { "scope": scope() } });
    assert_eq!(through(&hello).unwrap()["hello"]["folderCommands"].as_object().unwrap().len(), 10_000);
}

/// reads so much of all the lists of one message together, however they are nested
#[test]
fn reads_so_much_of_all_the_lists_of_one_message_together() {
    let items = vec![json!({ "text": "t", "status": "pending" }); 10_000];
    let read = events(&vec![json!({ "k": "plan", "items": items }); 100]);
    let total: usize = read.iter().map(|each| each["items"].as_array().map_or(0, Vec::len)).sum();
    assert!(total <= 500_000, "{total} items read");
    // the next message starts afresh
    assert_eq!(events(&[json!({ "k": "plan", "items": items })])[0]["k"], "plan");
}

/// reads of a machine’s settings only what its user could have set by hand
#[test]
fn reads_of_a_machine_s_settings_only_what_is_set_by_hand() {
    let roots: Vec<String> = (0..100_000).map(|index| format!("/a/{index}")).collect();
    let tags: Vec<Value> = (0..100_000).map(|index| json!({ "name": format!("t{index}"), "hint": "" })).collect();
    let started = std::time::Instant::now();
    let found = preferences_of(json!({ "model": "opus", "roots": roots, "savedTags": tags }));
    assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    assert_eq!(found["model"], "opus");
}

/// keeps the answers about a folder, a file or a panel, saying which machine a folder is on
#[test]
fn keeps_the_answers_about_a_folder_a_file_or_a_panel() {
    let by_folder = [
        json!({ "t": "directories", "directories": ["/a"] }),
        json!({ "t": "folderInfo", "cwd": "/a", "repo": null }),
        json!({ "t": "folderInfo", "cwd": "/a", "repo": { "root": "/a", "sub": "", "branch": "main", "branches": ["main"], "dirty": 0, "merged": 0 } }),
        json!({ "t": "trustNeeded", "cwd": "/a", "code": { "hooks": ["h"], "mcpServers": [], "settings": [], "instructions": true } }),
        json!({ "t": "folderCommands", "cwd": "/a", "commands": [] }),
        json!({ "t": "commands", "commands": [{ "name": "a" }] }),
        json!({ "t": "conversations", "cwd": "/a", "query": "q", "conversations": [{ "id": "c", "title": "t", "preview": "p", "updatedAt": 1, "name": "n", "tags": ["a"], "archived": true, "match": { "text": "t", "start": 0, "length": 1 } }] }),
        json!({ "t": "branches", "cwd": "/a", "root": "/a", "branches": [{ "branch": "b", "folder": null, "base": "main", "name": "n", "conversation": "c", "at": 1, "head": "h", "ahead": 0, "dirty": 0, "merged": true, "claude": false, "inUse": true }], "failed": ["x"] }),
        json!({ "t": "paths", "id": 1, "query": "q", "paths": [{ "path": "a", "folder": false }] }),
        json!({ "t": "models", "models": [] }),
        json!({ "t": "quota", "quota": { "fiveHour": null, "resetsAt": null, "windows": [] } }),
        json!({ "t": "workerStatus", "workers": { "codex": "signedOut" }, "catalogFound": ["x"] }),
        json!({ "t": "toast", "kind": "info", "text": "x" }),
        json!({ "t": "claude", "claude": { "found": false } }),
    ];
    for message in by_folder {
        assert_eq!(through(&message), Some(with(&message, json!({ "machine": M }))), "{message}");
    }
    let by_session = [
        json!({ "t": "aside", "sessionId": "s1", "aside": { "question": "q", "answer": "a", "state": "answered", "earlier": [{ "question": "q", "answer": "a" }] } }),
        json!({ "t": "aside", "sessionId": "s1", "aside": null }),
        json!({ "t": "partial", "sessionId": "s1", "who": "chef", "text": "x" }),
        json!({ "t": "changes", "sessionId": "s1", "changes": { "files": [{ "path": "a", "status": "added", "added": 1, "removed": 0, "patch": "", "binary": true, "truncated": true }], "added": 1, "removed": 0, "touched": 1 } }),
        json!({ "t": "folder", "sessionId": "s1", "folder": "", "entries": [{ "name": "a", "folder": true }] }),
        json!({ "t": "folder", "sessionId": "s1", "folder": "x", "entries": null }),
        json!({ "t": "file", "sessionId": "s1", "file": { "path": "a", "text": null, "unreadable": "binary", "version": "v", "size": 1 }, "outcome": "read" }),
        json!({ "t": "inspection", "sessionId": "s1", "inspection": { "view": "mcp", "servers": [{ "name": "n", "state": "failed", "source": "user", "transport": "stdio", "tools": 0, "error": "e" }] } }),
        json!({ "t": "inspection", "sessionId": "s1", "inspection": { "view": "context", "usage": { "model": "m", "used": 1, "max": 2, "categories": [{ "name": "n", "tokens": 1, "kind": "used" }], "memoryFiles": [{ "path": "p", "kind": "k", "tokens": 1 }], "autoCompactAt": null } } }),
        json!({ "t": "inspection", "sessionId": "s1", "inspection": { "view": "usage", "report": { "plan": "max", "limits": [{ "kind": "weeklyModel", "model": "m", "percent": 1, "resetsAt": null }], "session": { "costUsd": 1, "durationMs": 1, "apiMs": 1, "linesAdded": 1, "linesRemoved": 1 }, "week": { "requests": 1, "sessions": 1, "skills": [{ "name": "s", "percent": 1 }], "agents": [], "mcpServers": [] } } } }),
    ];
    for message in by_session {
        assert_eq!(through(&message), Some(with(&message, json!({ "sessionId": prefixed("s1") }))), "{message}");
    }
}

/// a host that has nothing of any kind
struct Bare;
impl Host for Bare {}

/// keeps every event of the recorded runs as it was
#[test]
fn keeps_every_event_of_the_recorded_runs() {
    let mut seen = 0;
    for entry in fs::read_dir(fixture("")).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if !name.ends_with(".jsonl") || name.starts_with("acp-") {
            continue;
        }
        let mut normalizer = Normalizer::new(None, Default::default());
        for line in fs::read_to_string(fixture(&name)).unwrap().lines().filter(|line| !line.is_empty()) {
            for output in normalizer.handle(&Bare, &js::parse(line).unwrap()).out {
                let Output::Event(event) = output else { continue };
                assert!(!matches!(event, OfficeEvent::Other(_)), "{name}");
                let written = js::parse(&js::stringify(&event)).unwrap();
                assert_eq!(events(std::slice::from_ref(&written)), std::slice::from_ref(&written), "{name}: {}", written["k"]);
                seen += 1;
            }
        }
    }
    assert!(seen > 100, "{seen} events");
}

/// keeps a result card and what its checks wrote, and nothing it was not told of
#[test]
fn keeps_a_result_card_and_what_its_checks_wrote() {
    let output = json!({ "lines": ["a"], "total": 90, "end": ["z"], "tests": { "passed": 2, "failed": 0 } });
    let checks = json!([{ "command": "npm test", "label": "Tests", "status": "passed", "output": output, "fixed": true }, { "command": "x", "status": "unseen" }]);
    let card = json!({ "k": "files", "who": "chef", "caption": "c", "files": [], "result": { "title": "c", "labels": [], "checks": checks } });
    let done = json!({ "k": "act_done", "who": "chef", "id": "i", "ok": true, "output": output });
    assert_eq!(events(&[card.clone(), done.clone()]), [card.clone(), done]);
    let spoiled = with(&card, json!({ "result": { "title": "c", "labels": [], "checks": [{ "command": "x", "status": "toString" }] } }));
    assert_eq!(events(&[spoiled]), [json!({ "k": "files", "who": "chef", "caption": "c", "files": [] })]);
}

/// keeps what going back in a session and forking it leave in its thread
#[test]
fn keeps_the_events_of_going_back_and_of_a_fork() {
    let all = [
        json!({ "k": "checkpoint", "n": 1, "turn": 2, "files": 3, "undo": 1 }),
        json!({ "k": "cut", "why": "rewind", "from": 1, "to": 4, "exchanges": 2, "files": 1 }),
        json!({ "k": "uncut", "of": 4 }),
        json!({ "k": "forked", "from": "c0", "name": "Lina" }),
    ];
    assert_eq!(events(&all), all);
    let preview = json!({ "t": "rewindPreview", "sessionId": "s1", "before": 1, "exchanges": 2, "files": ["a"], "why": "w" });
    assert_eq!(through(&preview), Some(with(&preview, json!({ "sessionId": prefixed("s1") }))));
}

/// tells the Git and pull request panels whole, their links to the web only
#[test]
fn tells_the_git_panel_whole_its_links_to_the_web_only() {
    let file = json!({ "path": "a.ts", "status": "modified", "added": 1, "removed": 0, "patch": "@@", "mine": true, "by": "Ada", "truncated": true });
    let repo = json!({
        "root": "/r", "name": "r", "branch": "x", "base": "main", "onBase": false, "behind": 1, "unpushed": 2, "published": true,
        "remote": { "host": "github.com", "repo": "a/b" }, "operation": "merge", "files": [file], "more": 0,
        "commits": [{ "sha": "abc1234", "subject": "s", "author": "a", "at": 1, "pushed": false }],
    });
    let url = "https://github.com/a/b/pull/1";
    let detail = json!({
        "url": url, "number": 1, "host": "github.com", "repo": "a/b", "title": "t", "body": "b", "state": "open", "author": "a", "viewer": "v", "mine": true, "canWrite": true,
        "base": "main", "head": "x", "headSha": "abc1234", "conflicts": false, "computing": false, "held": false, "needsReview": true,
        "checks": [{ "name": "ci", "state": "failure", "url": url, "job": "1", "run": "2", "redOnBase": true }],
        "threads": [{ "id": "T", "path": "a.ts", "line": 3, "side": "new", "resolved": false, "outdated": true, "trusted": true, "url": url,
            "comments": [{ "id": 1, "author": "n", "bot": true, "body": "x", "at": 1 }] }],
        "reviewers": [{ "login": "n", "state": "approved" }], "methods": ["squash"], "added": 1, "removed": 0, "files": 1, "root": "/r", "readAt": 1,
    });
    let pilot = json!({
        "mode": "manual", "options": { "review": true, "checks": true, "comments": true, "conflicts": true, "merge": false }, "attempts": 0, "costUsd": 0,
        "verdicts": { "T": { "verdict": "fix", "title": "x", "heard": 1 } }, "choices": { "T": "a" },
        "fix": { "status": "ready", "items": ["T"], "from": "abc", "at": 1, "replies": { "T": "ok" }, "commits": ["d"], "files": 1, "auto": true },
        "points": [{ "id": "p", "path": "", "line": null, "text": "t" }], "heads": ["abc"], "method": "squash",
    });
    let at = |more: Value| with(&json!({ "t": "pr", "sessionId": "s1", "url": url, "pilot": pilot }), more);
    let points = json!([{ "id": "p", "path": "a.ts", "line": 1, "text": "t", "root": "/r" }]);
    for message in [
        json!({ "t": "git", "sessionId": "s1", "state": { "repos": [repo], "outside": ["/x"], "points": points, "reviewing": false } }),
        json!({ "t": "gitStale", "sessionId": "s1" }),
        json!({ "t": "gitFiles", "sessionId": "s1", "root": "/r", "range": { "kind": "commit", "sha": "abc1234" }, "files": [file] }),
        at(json!({ "detail": detail })),
        at(json!({ "error": "no" })),
        json!({ "t": "prFiles", "sessionId": "s1", "url": url, "files": [file] }),
    ] {
        assert_eq!(through(&message), Some(with(&message, json!({ "sessionId": prefixed("s1") }))), "{message}");
    }
    for outcome in [json!({ "ok": true, "url": url }), json!({ "ok": false, "why": "no", "refused": "push", "conflict": ["a"] })] {
        let done = json!({ "t": "gitDone", "id": "g1", "outcome": outcome });
        assert_eq!(through(&done), Some(with(&done, json!({ "machine": M }))));
    }
    assert_eq!(through(&at(json!({ "url": "javascript:alert(1)" }))), None);
    let planted = with(&detail, json!({ "checks": [{ "name": "ci", "state": "failure", "url": "javascript:alert(1)" }] }));
    assert_eq!(through(&at(json!({ "detail": planted }))).unwrap()["detail"]["checks"], json!([{ "name": "ci", "state": "failure" }]));
    assert_eq!(sent(json!({ "t": "git", "sessionId": prefixed("s1") })), Some(json!({ "t": "git", "sessionId": "s1" })));
}

/// never tells of the apps of that Mac, nor turns them on there
#[test]
fn never_tells_of_the_apps_of_that_mac() {
    for message in [
        json!({ "t": "computer", "sessionId": "s1", "computer": null }),
        json!({ "t": "computerApps", "apps": [] }),
        json!({ "t": "tools", "state": { "servers": [], "connected": [], "working": [] } }),
    ] {
        assert_eq!(through(&message), None, "{message}");
    }
    for message in
        [json!({ "t": "computer", "sessionId": prefixed("s1"), "action": "on" }), json!({ "t": "computerAnswer", "sessionId": prefixed("s1"), "cardId": "c", "answer": "allow" })]
    {
        assert_eq!(sent(message.clone()), None, "{message}");
    }
}

/// keeps each other kind of event whole
#[test]
fn keeps_each_other_kind_of_event_whole() {
    let all = [
        json!({ "k": "start", "text": "t", "images": [hash()], "files": [{ "id": format!("{}/x", "a".repeat(16)), "name": "x", "size": 1 }], "handoff": true, "quiet": true, "sender": { "id": "s2", "name": "Margot" } }),
        json!({ "k": "init", "model": "m" }),
        json!({ "k": "think", "who": "chef" }),
        json!({ "k": "say", "who": "chef", "text": "t", "provider": "codex", "renamed": "r", "relay": { "to": "codex", "failure": { "by": "codex", "cause": "limit", "reason": "r" } } }),
        json!({ "k": "plan", "items": [{ "text": "t", "status": "pending" }] }),
        json!({ "k": "hire", "id": "a", "type": "t", "name": "n", "task": "x", "prompt": "p", "workflow": "w", "worker": "codex" }),
        json!({ "k": "report", "who": "a", "text": "t", "provider": "codex" }),
        json!({ "k": "leave", "who": "a", "ok": true, "tokens": 1, "tools": 1, "ms": 1, "failure": { "by": "codex", "cause": "error", "reason": "r" } }),
        json!({ "k": "ask_done", "requestId": "r", "allow": false, "cancelled": true }),
        json!({ "k": "end", "ok": true, "text": "t", "ms": 1, "stopped": true }),
        json!({ "k": "peer", "from": "f", "text": "t", "subagent": "a" }),
        json!({ "k": "shell", "id": "i", "command": "c" }),
        json!({ "k": "shell_done", "id": "i", "code": null, "output": "o", "ms": 1, "byUser": true }),
        json!({ "k": "files", "who": "chef", "caption": "c", "files": [{ "title": "t", "stored": hash(), "image": true, "page": true, "video": true, "size": 1 }], "generated": { "by": "codex", "prompt": "p", "width": 1, "height": 1, "run": "r" } }),
        json!({ "k": "compact", "auto": true, "before": 2, "after": 1, "idle": true }),
        json!({ "k": "cleared" }),
        json!({ "k": "note", "text": "t" }),
        json!({ "k": "branch", "what": "merged", "branch": "b", "base": "main", "behind": 1 }),
        json!({ "k": "state", "state": "work", "reason": "r" }),
    ];
    assert_eq!(events(&all), all);
}

fn message(value: Value) -> ClientMessage {
    serde_json::from_value(value).unwrap()
}

fn sent(value: Value) -> Option<Value> {
    to_machine(M, &message(value)).map(|found| serde_json::to_value(found).unwrap())
}

/// takes the machine off every id
#[test]
fn takes_the_machine_off_every_id() {
    let own = prefixed("s1");
    let asked = json!({ "cwd": "/a", "provider": "codex", "providerOptions": { "effort": "high" } });
    for (given, expected) in [
        (json!({ "t": "send", "sessionId": own, "text": "hi" }), json!({ "t": "send", "sessionId": "s1", "text": "hi" })),
        (json!({ "t": "terminalInput", "terminalId": prefixed("t1"), "data": "x" }), json!({ "t": "terminalInput", "terminalId": "t1", "data": "x" })),
        (
            json!({ "t": "limitAnswer", "questionId": prefixed("q"), "choice": "wait", "sessions": [own] }),
            json!({ "t": "limitAnswer", "questionId": "q", "choice": "wait", "sessions": ["s1"] }),
        ),
        (json!({ "t": "create", "options": { "cwd": "/a" }, "machine": M }), json!({ "t": "create", "options": { "cwd": "/a" } })),
        (json!({ "t": "tune", "sessionId": own, "options": { "effort": "high" } }), json!({ "t": "tune", "sessionId": "s1", "options": { "effort": "high" } })),
        (json!({ "t": "create", "options": asked, "machine": M }), json!({ "t": "create", "options": asked })),
    ] {
        assert_eq!(sent(given), Some(expected));
    }
}

/// refuses an id of another machine, or of this computer
#[test]
fn refuses_an_id_of_another_machine_or_of_this_computer() {
    for given in [
        json!({ "t": "send", "sessionId": "s1", "text": "x" }),
        json!({ "t": "send", "sessionId": "other000_s1", "text": "x" }),
        json!({ "t": "terminalClose", "terminalId": "t1" }),
        json!({ "t": "limitAnswer", "questionId": prefixed("q"), "choice": "wait", "sessions": [prefixed("s1"), "s2"] }),
        json!({ "t": "limitAnswer", "questionId": "q", "choice": "wait" }),
        json!({ "t": "directories", "machine": "other000" }),
    ] {
        assert_eq!(sent(given.clone()), None, "{given}");
    }
}

/// sends nothing a linked computer may not do, a saved key of this computer least of all
#[test]
fn sends_nothing_a_linked_computer_may_not_do() {
    let own = prefixed("s1");
    for given in [
        json!({ "t": "secrets", "sessionId": own, "entries": [], "stored": ["TOKEN"] }),
        json!({ "t": "secrets", "sessionId": own, "entries": [{ "name": "A", "value": "v", "scope": "project" }] }),
        json!({ "t": "preferences", "preferences": {} }),
        json!({ "t": "sessionAccount", "sessionId": own, "account": "" }),
        json!({ "t": "create", "options": { "cwd": "/a", "account": "work" } }),
    ] {
        assert_eq!(sent(given.clone()), None, "{given}");
    }
}

/// keeps the id the page gave its request, and none that is not one
#[test]
fn keeps_the_id_the_page_gave_its_request() {
    let toast = |reference: Value| through(&json!({ "t": "toast", "kind": "error", "text": "x", "ref": reference })).unwrap();
    assert_eq!(toast(json!("asked-1"))["ref"], "asked-1");
    assert_eq!(toast(json!(["a"])).get("ref"), None);
}
