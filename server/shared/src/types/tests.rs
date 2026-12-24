//! The types against what they are copied from: the sample of every message (contract/samples/) and the TypeScript of shared/.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use fancy_regex::{Captures, Regex};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::*;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn group<'t>(found: &Captures<'t, str>, at: usize) -> &'t str {
    found.get(at).unwrap().as_str()
}

/// Reads `json` as a `T` and writes it back: equal by value, and nothing of it fell back on an unknown kind or word.
fn same<T: DeserializeOwned + Serialize + std::fmt::Debug>(json: Value) -> T {
    let read: T = serde_json::from_value(json.clone()).unwrap_or_else(|error| panic!("{error}\n{json}"));
    assert_eq!(serde_json::to_value(&read).unwrap(), json);
    let shown = format!("{read:?}");
    assert!(!shown.contains("Other("), "not recognised in {json}\n{shown}");
    read
}

fn samples(file: &str) -> Vec<Value> {
    let text = fs::read_to_string(Path::new(ROOT).join("contract/samples").join(file)).unwrap();
    text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

#[test]
fn every_message_of_a_page_reads_and_writes_back() {
    let lines = samples("client.jsonl");
    assert!(lines.len() > 100);
    for line in lines {
        same::<ClientMessage>(line);
    }
}

#[test]
fn every_message_of_a_server_reads_and_writes_back() {
    let lines = samples("server.jsonl");
    assert!(lines.len() > 100);
    for line in lines {
        same::<ServerMessage>(line);
    }
}

/// Fields that are tables by name: a field added there is an entry, not an unknown field.
const TABLES: &[&str] = &[
    "agentLimits",
    "agents",
    "answers",
    "env",
    "folderCommands",
    "history",
    "keys",
    "options",
    "placed",
    "providerConversations",
    "providerModels",
    "providerOptions",
    "providerSeen",
    "browsers",
    "computers",
    "roles",
    "scopes",
    "shortcuts",
    "styleOverrides",
    "trashedMods",
    "triggers",
    "mods",
    "unreachable",
    "workerDetails",
    "workerStatus",
    "workers",
    "details",
    "value",
    "forges",
    "access",
    "more",
    "askedBy",
];

/// Every object inside `value`, one at a time, given one more field. `tables`: how many levels from here are tables.
fn with_extra(value: &Value, tables: usize) -> Vec<Value> {
    let mut all = Vec::new();
    match value {
        Value::Object(fields) => {
            if tables == 0 {
                let mut own = fields.clone();
                own.insert("aFieldOfTheFuture".into(), json!({ "any": [1] }));
                all.push(Value::Object(own));
            }
            for (key, inner) in fields {
                let below = match key.as_str() {
                    // a table of tables: agent, then option
                    "providerOptions" => 2,
                    key if TABLES.contains(&key) && inner.is_object() => 1,
                    _ => tables.saturating_sub(1),
                };
                for changed in with_extra(inner, below) {
                    let mut own = fields.clone();
                    own.insert(key.clone(), changed);
                    all.push(Value::Object(own));
                }
            }
        }
        Value::Array(items) => {
            for (index, inner) in items.iter().enumerate() {
                for changed in with_extra(inner, tables) {
                    let mut own = items.clone();
                    own[index] = changed;
                    all.push(Value::Array(own));
                }
            }
        }
        _ => {}
    }
    all
}

/// Where two values first part, for a failure one can read.
fn difference(expected: &Value, got: &Value) -> String {
    match (expected, got) {
        (Value::Object(a), Value::Object(b)) => {
            let keys: BTreeSet<_> = a.keys().chain(b.keys()).collect();
            let key = keys.into_iter().find(|key| a.get(*key) != b.get(*key));
            key.map_or_else(String::new, |key| format!("{key}.{}", difference(a.get(key).unwrap_or(&Value::Null), b.get(key).unwrap_or(&Value::Null))))
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            let at = (0..a.len()).find(|at| a[*at] != b[*at]);
            at.map_or_else(String::new, |at| format!("{at}.{}", difference(&a[at], &b[at])))
        }
        _ => format!(" expected {expected}, written {got}"),
    }
}

fn ignores_extra<T: DeserializeOwned + Serialize + std::fmt::Debug>(line: &Value) {
    for changed in with_extra(line, 0) {
        let read: T = serde_json::from_value(changed.clone()).unwrap_or_else(|error| panic!("{error}\n{changed}"));
        let written = serde_json::to_value(&read).unwrap();
        assert!(&written == line, "{}", difference(line, &written));
    }
}

#[test]
fn an_unknown_field_is_ignored() {
    samples("client.jsonl").iter().for_each(ignores_extra::<ClientMessage>);
    samples("server.jsonl").iter().for_each(ignores_extra::<ServerMessage>);
}

/// The .ts files of shared/ without their tests and their comments.
fn typescript() -> Vec<(String, String)> {
    let comments = Regex::new(r"(?s)/\*.*?\*/|(?m)(?<=^|\s)//[^\n]*").unwrap();
    let mut files: Vec<_> = fs::read_dir(Path::new(ROOT).join("shared"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_str().is_some_and(|name| name.ends_with(".ts") && !name.ends_with(".test.ts")))
        .collect();
    files.sort();
    files.iter().map(|path| (path.file_name().unwrap().to_string_lossy().into_owned(), comments.replace_all(&fs::read_to_string(path).unwrap(), "").into_owned())).collect()
}

/// The Rust sources of this folder, the tests aside.
fn rust() -> String {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/types");
    let mut all = String::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if !path.ends_with("tests.rs") {
            all.push_str(&fs::read_to_string(path).unwrap());
        }
    }
    // shared/app-port.ts and shared/config.ts: their Rust types are the server's alone
    for file in ["keys/app_port.rs", "base/config.rs"] {
        all.push_str(&fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../src").join(file)).unwrap());
    }
    all
}

#[test]
fn every_exported_type_of_shared_has_a_rust_type() {
    let exported = Regex::new(r"(?m)^export (?:declare )?(?:interface|type) ([A-Za-z0-9_]+)").unwrap();
    let rust = rust();
    let mut missing = Vec::new();
    let mut seen = 0;
    for (file, text) in typescript() {
        for found in exported.captures_iter(text.as_str()) {
            let name = group(&found.unwrap(), 1).to_string();
            seen += 1;
            if !Regex::new(&format!(r"\b(?:struct|enum|type) {name}\b")).unwrap().is_match(&rust).unwrap() {
                missing.push(format!("{file}: {name}"));
            }
        }
    }
    assert!(seen > 250, "the TypeScript was not read: {seen} types");
    assert!(missing.is_empty(), "no Rust type for:\n{}", missing.join("\n"));
}

/// The text of each type and interface declared in `text`, exported or not.
fn declarations(text: &str) -> Vec<String> {
    let starts = Regex::new(r"(?m)^(?:export )?(?:declare )?(?:interface|type) [A-Za-z]").unwrap();
    starts
        .find_iter(text)
        .map(|found| {
            let start = found.unwrap().start();
            let interface = text[start..].lines().next().unwrap().contains("interface ");
            let mut depth = 0;
            let mut end = text.len();
            for (at, c) in text[start..].char_indices() {
                match c {
                    '{' | '(' | '[' => depth += 1,
                    '}' | ')' | ']' => {
                        depth -= 1;
                        if interface && depth == 0 && c == '}' {
                            end = start + at + 1;
                            break;
                        }
                    }
                    ';' if depth == 0 => {
                        end = start + at;
                        break;
                    }
                    _ => {}
                }
            }
            text[start..end].to_string()
        })
        .collect()
}

/// Unions of literals that are no word of their own in Rust: each names variants of a tagged enum, or part of a `String`.
const NOT_WORDS: &[&[&str]] = &[
    &["newFile", "newFolder"],
    &["back", "forward", "reload", "stop"],
    &["tab", "closeTab"],
    &["session", "messenger"],
    &["external", "page", "restore"],
    // LimitChoice: an agent's id or an account's beside these
    &["claude", "wait", "stay"],
    // ImageAgentChoice: a built-in agent beside these
    &["auto", "off"],
    // the fields MachineHello picks from hello
    &["models", "commands", "folderCommands", "roots", "quota", "claude", "preferences", "workerStatus", "workerDetails", "browserAvailable", "browsers"],
    // a preset of api-accounts.ts, not exported
    &["apiKey", "token", "bedrock"],
];

#[test]
fn every_word_of_a_union_of_shared_is_known() {
    let union = Regex::new(r"'[^'\n]*'(?:\s*\|\s*'[^'\n]*')+").unwrap();
    let listed = Regex::new(r"(?s)const [A-Z_]+ = \[([^\]]*)\] as const;\s*(?:/\*.*?\*/\s*)?export type ([A-Za-z]+) = \(typeof [A-Z_]+\)\[number\]").unwrap();
    let quoted = Regex::new(r"'([^'\n]*)'").unwrap();
    let words_of = |text: &str| -> BTreeSet<String> { quoted.captures_iter(text).map(|found| group(&found.unwrap(), 1).to_string()).filter(|word| !word.is_empty()).collect() };

    // the bodies of `words!` hold no brace, a tagged enum's do
    let enums = Regex::new(r"\benum ([A-Za-z0-9]+) \{([^{}]*)\}").unwrap();
    let variant = Regex::new(r#"= "([^"]*)""#).unwrap();
    let rust = rust();
    let known: Vec<(String, BTreeSet<String>)> = enums
        .captures_iter(rust.as_str())
        .map(|found| {
            let found = found.unwrap();
            (group(&found, 1).to_string(), variant.captures_iter(group(&found, 2)).map(|word| group(&word.unwrap(), 1).to_string()).collect())
        })
        .filter(|(_, words): &(String, BTreeSet<String>)| !words.is_empty())
        .collect();

    let mut missing = Vec::new();
    let mut named = 0;
    for (file, text) in typescript() {
        for found in listed.captures_iter(text.as_str()) {
            let found = found.unwrap();
            let (name, words) = (group(&found, 2), words_of(group(&found, 1)));
            named += 1;
            // a list that spreads another holds more words than it shows
            let spread = group(&found, 1).contains("...");
            if !known.iter().any(|(own, has)| own == name && (*has == words || spread && has.is_superset(&words))) {
                missing.push(format!("{file}: {name} {words:?}"));
            }
        }
        for declaration in declarations(&text) {
            for found in union.find_iter(&declaration) {
                let words = words_of(found.unwrap().as_str());
                let excused = NOT_WORDS.iter().any(|list| list.iter().map(|word| word.to_string()).collect::<BTreeSet<_>>() == words);
                if words.len() > 1 && !excused && !known.iter().any(|(_, has)| *has == words) {
                    missing.push(format!("{file}: {words:?} in {}", declaration.lines().next().unwrap()));
                }
            }
        }
    }
    assert!(named > 30 && known.len() > 60, "not read: {named} lists, {} enums", known.len());
    assert!(missing.is_empty(), "no Rust enum with these words:\n{}", missing.join("\n"));
}

#[test]
fn an_unknown_word_is_kept_and_written_back() {
    let state: SessionState = serde_json::from_value(json!("dreaming")).unwrap();
    assert_eq!(state, SessionState::Other("dreaming".into()));
    assert_eq!(serde_json::to_value(&state).unwrap(), json!("dreaming"));
    assert_eq!(SessionState::from("work"), SessionState::Work);
}

#[test]
fn an_event_of_another_version_is_kept_whole() {
    // a kind unknown here, a line from before a field existed, and one with no kind at all
    for event in [json!({ "k": "teleport", "who": "chef", "to": 3 }), json!({ "k": "act", "who": "chef" }), json!({ "text": "?" })] {
        let logged: LoggedEvent = serde_json::from_value(json!({ "seq": 1, "at": 2, "ev": event })).unwrap();
        assert!(matches!(logged.ev, OfficeEvent::Other(_)), "{:?}", logged.ev);
        assert_eq!(serde_json::to_value(&logged).unwrap()["ev"], event);
    }
    assert!(serde_json::from_value::<OfficeEvent>(json!("start")).is_err());
}

#[test]
fn a_server_message_of_another_version_is_kept_and_a_page_message_is_refused() {
    let line = json!({ "t": "hologram", "machine": "m1", "key": "made-up-key" });
    let message: ServerMessage = serde_json::from_value(line.clone()).unwrap();
    assert!(matches!(message.message, OwnMessage::Other(_)));
    assert_eq!(serde_json::to_value(&message).unwrap(), line);
    assert!(!format!("{message:?}").contains("made-up-key"));
    assert!(serde_json::from_value::<ClientMessage>(line).is_err());
    assert!(serde_json::from_value::<ClientMessage>(json!({ "t": "send" })).is_err());
}

#[test]
fn a_key_is_never_shown() {
    let shown: Vec<String> = samples("client.jsonl")
        .into_iter()
        .filter(|line| {
            [
                "secrets",
                "saveKey",
                "replaceKey",
                "addApiAccount",
                "updateApiAccount",
                "teamSecrets",
                "triggerKeys",
                "saveMessenger",
                "pushSubscribe",
                "apnsRegister",
                "apnsActivity",
                "configureMod",
                "machineLink",
            ]
            .contains(&line["t"].as_str().unwrap())
        })
        .map(|line| format!("{:?}", serde_json::from_value::<ClientMessage>(line).unwrap()))
        .collect();
    assert!(shown.len() > 12);
    for text in shown {
        for secret in ["made-up", "00000000:", "BPF8vf", "UCRxlid5", "fcm.googleapis", "abababab", "cdcdcdcd"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
    for line in samples("server.jsonl") {
        let message: ServerMessage = serde_json::from_value(line.clone()).unwrap();
        let text = format!("{message:?}");
        let held = [&line["env"], &line["url"], &line["externalMcp"]];
        let tokens = line["state"]["triggers"].as_array().into_iter().flatten().map(|trigger| &trigger["token"]);
        for secret in held.into_iter().chain(tokens).chain([&line["state"]["externalMcp"], &line["state"]["pairing"]["url"]]) {
            let values: Vec<&str> = match secret {
                Value::String(value) => vec![value],
                Value::Object(values) => values.values().filter_map(Value::as_str).collect(),
                _ => vec![],
            };
            for value in values.into_iter().filter(|value| value.len() > 6) {
                assert!(!text.contains(value), "{value} in {text}");
            }
        }
    }
}

#[test]
fn a_whole_number_is_written_without_a_point() {
    let write = |n: f64| serde_json::to_string(&Num(n)).unwrap();
    assert_eq!([write(1_800_000_000_000.0), write(-3.0), write(-0.0), write(0.5)], ["1800000000000", "-3", "0", "0.5"]);
    assert_eq!(write(f64::NAN), "null");
    let at: Num = serde_json::from_str("1800000000000.25").unwrap();
    assert_eq!(at, Num(1_800_000_000_000.25));
}

#[test]
fn a_table_keeps_the_order_it_was_written_in() {
    let mut table: Record<String> = serde_json::from_str(r#"{"b":"1","a":"2","b":"3"}"#).unwrap();
    assert_eq!(serde_json::to_string(&table).unwrap(), r#"{"b":"3","a":"2"}"#);
    table.insert("c".into(), "4".into());
    assert_eq!(table.remove("b"), Some("3".into()));
    table.insert("a".into(), "5".into());
    assert_eq!(table.iter().collect::<Vec<_>>(), [("a", &"5".to_string()), ("c", &"4".to_string())]);
    assert_eq!((table.get("c"), table.get("b"), table.len()), (Some(&"4".to_string()), None, 2));
}

#[test]
fn an_absent_field_a_null_one_and_a_value_stay_apart() {
    for absence in [None, Some(Value::Null), Some(json!({ "from": 1, "to": 2 }))] {
        let mut hello = samples("server.jsonl").into_iter().find(|line| line["t"] == "hello" && line.get("absence").is_none()).unwrap();
        if let Some(absence) = absence {
            hello["absence"] = absence;
        }
        same::<ServerMessage>(hello);
    }
    same::<ClientMessage>(json!({ "t": "apnsActivity", "token": null }));
    same::<ClientMessage>(json!({ "t": "tune", "sessionId": "s", "effort": "" }));
    same::<ClientMessage>(json!({ "t": "tune", "sessionId": "s" }));
}

/// The shapes no sample of a message holds: saved files, what goes to a phone, and the other members of a union.
#[test]
fn the_shapes_no_message_shows_read_and_write_back() {
    same::<AccessState>(json!({ "state": "off" }));
    same::<AccessState>(json!({ "state": "waiting", "reason": "httpsOff", "detail": "no" }));
    same::<AccessState>(json!({ "state": "ready", "address": "https://box.example.ts.net" }));
    same::<ServeOutcome>(json!({ "name": "box", "ok": true }));
    same::<ServeOutcome>(json!({ "name": "box", "error": "refused" }));
    same::<TailscaleFacts>(json!({ "checked": true, "installed": true, "name": null, "serve": null, "taken": false, "enabled": true }));
    same::<AccessWatch>(json!({ "known": null, "since": 5 }));
    same::<AccessWatch>(json!({ "known": "down", "since": 5 }));
    for scope in [
        json!({ "kind": "project", "path": "/p" }),
        json!({ "kind": "all" }),
        json!({ "kind": "trigger", "id": "t" }),
        json!({ "kind": "mod", "id": "m" }),
        json!({ "kind": "account", "id": "a" }),
    ] {
        same::<VaultScope>(scope);
    }
    for author in ["external", "page", "restore"] {
        same::<TriggerAuthor>(json!({ "kind": author }));
    }
    same::<TriggerAuthor>(json!({ "kind": "session", "name": "Alpha" }));
    same::<TriggerAuthor>(json!({ "kind": "messenger", "name": "Bot" }));
    for problem in [
        json!({ "kind": "dirty", "count": 1 }),
        json!({ "kind": "behind" }),
        json!({ "kind": "overlap", "count": 2 }),
        json!({ "kind": "elsewhere", "folder": "/w" }),
        json!({ "kind": "git", "text": "no" }),
        json!({ "kind": "stopped" }),
    ] {
        same::<MergeProblem>(problem);
    }
    for update in [
        json!({ "state": "checking" }),
        json!({ "state": "upToDate" }),
        json!({ "state": "failed", "text": "no" }),
        json!({ "state": "downloading", "version": "1", "percent": 3 }),
        json!({ "state": "ready", "version": "1" }),
    ] {
        same::<AppUpdate>(update);
    }
    for update in [
        json!({ "state": "checking" }),
        json!({ "state": "upToDate", "version": "1" }),
        json!({ "state": "updated", "from": "1", "version": "2" }),
        json!({ "state": "failed", "text": "no" }),
    ] {
        same::<ClaudeUpdate>(update);
    }
    same::<Glance>(
        json!({ "waiting": 1, "asking": 1, "working": 0, "lines": [{ "id": "s", "name": "Alpha", "line": "Bash", "tone": "permission", "time": "2 min" }], "focus": { "name": "Alpha", "what": "Bash", "detail": "ls", "tone": "work" }, "at": 1 }),
    );
    same::<PushPayload>(json!({ "title": "t", "body": "b", "sessionId": "s", "kind": "permission", "requestId": "r", "labels": { "allow": "a", "deny": "d", "denied": "n" } }));
    same::<ModManifest>(
        json!({ "name": "Sales", "description": "", "icon": "chart", "width": 380, "height": 320, "draft": false, "refresh": 0, "env": [{ "name": "K", "label": "" }], "trigger": null, "pipeline": "p", "refreshTrigger": null }),
    );
    same::<AgentTurn>(json!({ "at": 1, "provider": "codex", "model": "m", "project": "/p", "tokens": 1, "costUsd": 0.5 }));
    same::<AgentRow>(json!({ "provider": "codex", "model": "m", "turns": 2 }));
    same::<CatalogAgent>(json!({ "id": "a", "name": "A", "command": "a --acp", "site": "https://example.com", "install": { "unix": "x" }, "logo": true }));
    same::<ProviderInfo>(json!({ "name": "Codex", "signIn": "codex login", "install": { "unix": "x", "windows": "y" } }));
    same::<ScriptOutcome>(json!({ "code": null, "ms": 3, "output": "", "timedOut": true, "stopped": true }));
    same::<RuleSubject>(
        json!({ "name": "Alpha", "title": "t", "firstMessage": "f", "repo": { "root": "/r", "main": "/m", "branch": "b" }, "worktree": { "branch": "b" }, "pullRequests": [{ "state": "open", "review": "none", "base": "main", "head": "h" }], "state": "work", "resting": false, "manual": { "tags": true, "section": true, "added": ["a"], "removed": ["b"] } }),
    );
    same::<AskedTile>(json!({ "mod": "sales" }));
    same::<Mention>(json!({ "start": 0, "end": 4, "name": "Ana" }));
    same::<KeyNames>(json!({ "mod": "Ctrl", "alt": "Alt", "shift": "Shift", "mac": false }));
    same::<LaunchChoice>(json!({ "name": "Kim", "model": "opus", "effort": "", "account": "main" }));
    same::<RunTune>(json!({ "model": "opus", "effort": "low", "provider": "claude" }));
    same::<CustomCommandResult>(json!({ "ok": true, "command": { "env": { "A": "1" }, "program": "p", "args": [] } }));
    same::<CustomCommandResult>(json!({ "ok": false, "error": "unclosed" }));
    same::<RuleOutcome>(json!({ "tags": [], "section": "Done" }));
    same::<SeenFolder>(json!({ "folder": "/w", "count": 1, "repos": [{ "main": "/w/a", "count": 1, "copies": 0 }] }));
    same::<TailscaleSeen>(json!({ "checked": false, "installed": false, "name": "box", "serve": { "name": "box", "ok": true } }));
}
