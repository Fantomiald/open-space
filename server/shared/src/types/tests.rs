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
    "conversations",
    "seen",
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
    "verdicts",
    "choices",
    "replies",
    "beside",
    "permissions",
    "simulators",
    "simulatorApps",
    "links",
    "projects",
    "hiddenServers",
    "toolUses",
    "toolLogos",
    "projectScripts",
    "accounts",
    "args",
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
                    // tables of tables: agent, then option; runner, then tool
                    "providerOptions" | "toolUses" => 2,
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
    // the channel to the app has no TypeScript side; shared/config.ts has its Rust type in the server alone
    for file in ["keys/app_port.rs", "base/config.rs"] {
        all.push_str(&fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../common/src").join(file)).unwrap());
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
            if !PAGE_ONLY.contains(&name.as_str()) && !Regex::new(&format!(r"\b(?:struct|enum|type) {name}\b")).unwrap().is_match(&rust).unwrap() {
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

/// Types of shared/ that no message carries: the page's own reading of what it gets.
const PAGE_ONLY: &[&str] = &[
    "PointKind",
    "PrPoint",
    "PrBoard",
    "PrStage",
    "PictureQuality",
    "SimulatorButton",
    "Permission",
    "City",
    "Answer",
    "ToolCategory",
    "CatalogTool",
    "ToolRunner",
    "NamedTool",
    "ToolSummary",
    "TemplateCategory",
    "AutomationTemplate",
    "Installed",
    "PipelineCategory",
    "PipelineWords",
    "PipelineTemplate",
    "PipelineTemplateStep",
];

/// Unions of literals that are no word of their own in Rust: each names variants of a tagged enum, or part of a `String`.
const NOT_WORDS: &[&[&str]] = &[
    // ComputerAsked: kinds of a tagged enum, a button and a way that stay `String`s
    &["open", "look"],
    &["left", "right", "middle"],
    &["up", "down", "left", "right"],
    // CatalogMod picks these fields of ModManifest
    &["icon", "width", "height", "refresh", "connection"],
    // variants of ClientMessage, SimulatorAction and SimulatorAppAction
    &["serverLogin", "serverLoginCancel", "serverLogout"],
    &["stop", "home", "back", "devices", "check", "elements", "film", "cut", "dropVideo"],
    &["start", "copy"],
    &["look", "launch", "reload", "stop", "installed", "pick", "clearLog", "readLog"],
    &["open", "close", "uninstall"],
    // AppFailure: an AppStep beside these, a `String`
    &["build", "modules", "packages", "tool"],
    // ToolSummary, of the page alone
    &["local", "off", "busy", "checking", "signedOut", "failed", "on"],
    // PrPoint and PrStage, of the page alone
    &["conflict", "check", "thread"],
    &["merged", "closed", "pushing", "fixing", "ready", "decide", "broken", "comments", "draft", "checking", "waiting", "mergeable"],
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
    &["models", "commands", "folderCommands", "roots", "quota", "claude", "preferences", "workerStatus", "workerDetails", "needsNode", "browserAvailable", "browsers"],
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
            if PAGE_ONLY.contains(&name) {
                continue;
            }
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
                "agentAccountKey",
                "addCommand",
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
        // a pull request's address is public
        let url = if matches!(line["t"].as_str(), Some("pr" | "prFiles")) { &Value::Null } else { &line["url"] };
        let held = [&line["env"], url, &line["externalMcp"]];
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
        json!({ "kind": "conflict", "files": ["a.ts"] }),
        json!({ "kind": "red", "code": 1, "output": "1 failed" }),
        json!({ "kind": "noStart", "code": 127, "output": "not found" }),
        json!({ "kind": "timedOut", "minutes": 20, "output": "" }),
        json!({ "kind": "noCheck" }),
    ] {
        same::<MergeProblem>(problem);
    }
    for merge in [
        json!({ "step": "asked", "retried": false }),
        json!({ "step": "failed", "problem": { "kind": "behind" }, "queued": true }),
        json!({ "step": "queued", "stage": "waiting", "at": 1 }),
        json!({ "step": "queued", "stage": "fixing", "at": 1, "returns": 2, "why": "red" }),
    ] {
        same::<MergeState>(merge);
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
    same::<ModManifest>(json!({ "name": "Sales", "description": "", "icon": "chart", "logo": "github", "width": 380, "height": 320, "draft": false, "refresh": 0,
            "env": [{ "name": "K", "label": "", "url": "https://x.y", "example": "e", "plain": true }], "trigger": null, "pipeline": "p", "refreshTrigger": null,
            "catalog": { "id": "jira", "version": 1 }, "connection": "jira" }));
    same::<ModMaking>(json!({ "request": "r", "at": 1, "written": false }));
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

// what arrived on main after the server was rewritten: written from the TypeScript of main's shared/*.ts

#[test]
fn what_main_added_to_the_thread_reads_and_writes_back() {
    let output = json!({ "lines": ["1 failed"], "total": 40, "end": ["done"], "tests": { "passed": 2, "failed": 1 } });
    for event in [
        json!({ "k": "files", "who": "chef", "files": [], "result": { "title": "T", "labels": ["After"], "checks": [{ "command": "npm test", "label": "Tests", "status": "passed", "output": output, "fixed": true }] } }),
        json!({ "k": "checkpoint", "n": 1, "turn": 2, "files": 3, "undo": 1 }),
        json!({ "k": "cut", "why": "rewind", "from": 3, "to": 9, "exchanges": 1, "files": 2 }),
        json!({ "k": "cut", "why": "version", "from": 3, "to": 9 }),
        json!({ "k": "uncut", "of": 12 }),
        json!({ "k": "forked", "from": "s1", "name": "Ana" }),
    ] {
        same::<OfficeEvent>(event);
    }
}

#[test]
fn what_main_added_to_a_session_and_an_account_reads_and_writes_back() {
    let place = json!({ "conversationId": "c", "forkOf": "p", "forkAt": "m", "resumable": true });
    let mut session = serde_json::to_value(samples("server.jsonl").into_iter().find(|line| line["t"] == "session").unwrap()).unwrap()["session"].take();
    for (key, value) in json!({
        "forkAt": "m-1", "signedOut": true, "unread": true, "checkpointFrom": 2, "leftConversations": ["c0"], "filesMovedOn": true,
        "rewound": { "cut": 7, "place": place, "checkpoint": 2 },
        "versions": { "shown": 1, "list": [{ "from": 1, "to": 4, "model": "opus", "place": { "resumable": false }, "cut": 9, "checkpoint": 1 }] },
    })
    .as_object()
    .unwrap()
    {
        session[key] = value.clone();
    }
    same::<SessionInfo>(session);
    same::<ClaudeAccount>(json!({ "loggedIn": true, "signedInUntil": "2027-01-13T23:24:08.695Z" }));
    same::<AccountInfo>(json!({ "loggedIn": true, "expired": true, "id": "", "name": "Main", "quota": null }));
}

#[test]
fn what_main_added_to_the_settings_reads_and_writes_back() {
    same::<PartialPreferences>(json!({
        "gitSuggest": false, "gitStyle": "conventional", "gitRule": "r", "gitPullRule": "p", "gitReview": false, "gitMerge": "squash",
        "sessionLayout": "tabs", "tabsBySection": false, "quietTabs": 7, "restoreTabs": false, "nextAfterAnswer": true,
        "keepCheckpoints": false, "resumeWork": false, "shareMemory": true, "modSort": "name", "railHidden": ["tools"], "hiddenServers": { "": ["linear"] },
        "toolUses": { "agent:codex": { "linear": "off" } }, "toolLogos": { "mine": "data:image/png;base64,AA==" },
        "shortcuts": { "nextWaiting": "Mod+j", "lastTab": "" },
        "wallpaper": "halo", "wallpapers": [{ "id": "0123456789abcdef.png", "name": "Sea" }], "wallpaperVersion": "dark", "panelOpacity": 60,
    }));
}

#[test]
fn what_main_added_to_a_pipeline_and_its_keys_reads_and_writes_back() {
    same::<TeamPost>(json!({
        "id": 1, "at": 2, "kind": "say", "from": "lead",
        "files": [], "result": { "title": "T", "labels": [], "checks": [] }, "generated": { "by": "codex", "prompt": "a cat" },
        "page": { "title": "P", "url": "https://claude.ai/x", "stored": null, "bundle": null }, "images": ["a.png"],
        "uploads": [], "cut": true,
    }));
    same::<StoredKey>(json!({ "id": "a1", "name": "TOKEN", "scope": "tool", "owner": "linear", "usedIn": [], "triggers": ["t1"], "unreadable": true }));
    same::<KeyLink>(json!({ "name": "TOKEN", "scope": "project", "project": "/repo", "problem": "otherProject" }));
    same::<VaultScope>(json!({ "kind": "tool", "id": "linear" }));
}

#[test]
fn every_new_message_of_a_server_reads_and_writes_back() {
    let file = json!({ "path": "a.ts", "status": "conflict", "added": 1, "removed": 0, "patch": "@@", "binary": true, "truncated": true, "mine": true, "by": "Ana" });
    let point = json!({ "id": "p1", "path": "a.ts", "line": null, "text": "look", "root": "/w" });
    let options = json!({ "review": true, "checks": true, "comments": false, "conflicts": true, "merge": false });
    let flight = json!({ "options": options, "step": "review", "attempts": 1, "costUsd": 0.5, "stopped": "budget", "problem": "x" });
    let repo = json!({
        "root": "/w", "name": "web", "branch": null, "base": "main", "onBase": false, "behind": 0, "unpushed": 1, "published": true,
        "remote": { "host": "github.com", "repo": "acme/web" }, "operation": "cherry-pick", "files": [file], "more": 0,
        "commits": [{ "sha": "abc", "subject": "s", "author": "Ana", "at": 1, "pushed": false }], "reviewed": "fixed", "flight": flight, "options": options,
    });
    let detail = json!({
        "url": "u", "number": 7, "host": "github.com", "repo": "acme/web", "title": "T", "body": "", "state": "open", "author": "a", "viewer": "v",
        "mine": true, "canWrite": true, "base": "main", "head": "fix", "headSha": "abc", "conflicts": false, "moved": true, "computing": false, "held": false,
        "needsReview": true, "checks": [{ "name": "tests", "state": "skipped", "url": "u", "job": "1", "run": "2", "redOnBase": true }],
        "threads": [{ "id": "T1", "path": "", "line": 3, "side": "old", "resolved": false, "outdated": true, "trusted": true, "url": "u",
            "comments": [{ "id": 1, "author": "a", "bot": true, "body": "b", "at": 2 }] }],
        "reviewers": [{ "login": "l", "state": "changes_requested" }], "methods": ["squash", "merge", "rebase"], "added": 1, "removed": 2, "files": 3,
        "root": null, "readAt": 4,
    });
    let pilot = json!({
        "mode": "auto", "options": options, "attempts": 0, "costUsd": 0, "stopped": "moved", "problem": "p",
        "verdicts": { "T1": { "verdict": "ask", "title": "t", "reason": "r", "reply": "y", "options": ["a"], "heard": 1 } }, "choices": { "T1": "a" }, "busy": "triage",
        "fix": { "status": "ready", "items": ["T1"], "from": "abc", "at": 1, "replies": { "T1": "done" }, "commits": ["def"], "files": 1, "auto": true },
        "points": [point], "heads": ["abc"], "method": "rebase", "toldReady": "abc",
    });
    let element = json!({ "type": "Button", "role": "button", "label": "Go", "value": "", "named": true, "enabled": true, "x": 0.1, "y": 0.2, "width": 0.3, "height": 0.4 });
    let simulator = json!({
        "udid": "avd:Pixel", "name": "Pixel", "version": "Android 16", "platform": "android", "family": "iphone", "phase": "failed", "step": "boot", "since": 1, "owned": true,
        "failure": { "reason": "timeout", "detail": "d" }, "orientation": "landscape_left", "fold": "book", "size": { "width": 1, "height": 2 },
        "pointer": { "x": 0.5, "y": 0.5, "touches": 1 }, "act": "screenshot", "film": { "phase": "ending", "since": 1 }, "video": { "id": "v", "ms": 1, "size": 2 },
    });
    let app = json!({
        "apps": [{ "id": ".:a", "name": "a", "kind": "react-native" }], "chosen": null, "configuration": "Release", "bundleId": null, "relaunch": true, "outdated": false,
        "phase": "launching", "step": "pods", "file": "", "since": 1, "built": 2, "usual": { "ms": 1, "built": 2, "whole": true }, "took": 0, "failure": "modules",
        "errors": [{ "file": "a.swift", "line": 1, "message": "m", "code": "c" }], "output": "", "metro": "theirs", "beside": { "U": "crashed" }, "warned": 0, "failed": 0,
    });
    let server = json!({ "name": "linear", "kind": "remote", "tool": null, "logo": "linear", "keyed": true, "accounts": { "": { "status": null, "busy": "login", "problem": "noSignIn" } } });
    let connection = json!({ "id": "0123456789abcdef", "label": "", "status": "signedOut", "problem": "keyNeeded", "place": "p", "waiting": { "link": null } });
    let catalog = json!({
        "id": "kanban", "version": 1, "name": { "fr": "T", "en": "B" }, "description": { "fr": "", "en": "" }, "icon": "board", "width": 1, "height": 2, "refresh": 0,
        "connection": null, "env": [{ "name": "TOKEN", "label": { "fr": "", "en": "" }, "url": "https://x", "example": "e", "plain": true }],
    });
    for message in [
        json!({ "t": "machineCut", "id": "m1" }),
        json!({ "t": "tools", "state": { "servers": [server], "connected": [{ "name": "linear", "tool": "linear", "logo": "linear", "connections": [connection] }], "working": ["x"] } }),
        json!({ "t": "git", "sessionId": "s", "state": { "repos": [repo], "outside": ["/tmp/a"], "points": [point], "reviewing": false, "fixing": true } }),
        json!({ "t": "gitStale", "sessionId": "s" }),
        json!({ "t": "gitFiles", "sessionId": "s", "root": "/w", "range": { "kind": "commit", "sha": "abc" }, "files": [file] }),
        json!({ "t": "gitDone", "id": "a", "outcome": { "ok": true, "undo": "u", "text": "t", "title": "T", "url": "u" } }),
        json!({ "t": "gitDone", "id": "a", "outcome": { "ok": false, "why": "w", "refused": "push", "conflict": ["a.ts"] } }),
        json!({ "t": "pr", "sessionId": "s", "url": "u", "detail": detail, "pilot": pilot, "error": "e" }),
        json!({ "t": "prFiles", "sessionId": "s", "url": "u", "files": [], "error": "e" }),
        json!({ "t": "modAnswer", "call": "c", "answer": { "ok": true, "value": [1] } }),
        json!({ "t": "modAnswer", "call": "c", "answer": { "ok": false, "reason": "disconnected", "message": "m", "fields": [{}] } }),
        json!({ "t": "rewindPreview", "sessionId": "s", "before": 1, "exchanges": 2, "files": null, "why": "w" }),
        json!({ "t": "toast", "kind": "error", "text": "x", "back": [{ "sessionId": "s", "text": "go" }] }),
        json!({ "t": "simulator", "sessionId": "s", "simulator": simulator }),
        json!({ "t": "simulator", "sessionId": "s", "simulator": null }),
        json!({ "t": "simulatorDevices", "devices": [{ "udid": "u", "name": "n", "version": "v", "family": "ipad", "broken": "img", "booted": true, "sessionId": null, "last": false }] }),
        json!({ "t": "simulatorElements", "sessionId": "s", "udid": "u", "elements": [element] }),
        json!({ "t": "simulatorElements", "sessionId": "s", "udid": "u", "elements": null }),
        json!({ "t": "simulatorSupport", "support": "intel" }),
        json!({ "t": "androidSupport", "support": "noEmulator" }),
        json!({ "t": "simulatorApp", "sessionId": "s", "app": app }),
        json!({ "t": "simulatorSettings", "sessionId": "s", "settings": { "appearance": null, "contrast": true, "textSize": "accessibility-large", "sizes": ["small"], "place": null, "bundleId": "b", "permissions": { "photos": "granted" } } }),
        json!({ "t": "simulatorLog", "sessionId": "s", "entries": [{ "n": 1, "at": 2, "level": "warn", "text": "t" }], "cleared": false }),
        json!({ "t": "installedApps", "sessionId": "s", "apps": [{ "bundleId": "b", "name": "n", "version": "1", "own": true, "running": false }] }),
        json!({ "t": "iosFolders", "folders": ["/w"] }),
        json!({ "t": "computerApps", "apps": [{ "bundleId": "b", "name": "n" }] }),
    ] {
        same::<ServerMessage>(message);
    }
    let mut hello = samples("server.jsonl").into_iter().find(|line| line["t"] == "hello").unwrap();
    for (key, value) in json!({ "simulators": { "s": simulator }, "simulatorApps": { "s": app }, "simulatorSupport": "ready", "androidSupport": "noSdk", "iosFolders": [], "modCatalog": [catalog] }).as_object().unwrap() {
        hello[key] = value.clone();
    }
    same::<ServerMessage>(hello);
    let mut triggers = samples("server.jsonl").into_iter().find(|line| line["t"] == "triggers").unwrap();
    triggers["state"]["links"] = json!({ "t1": [{ "name": "TOKEN", "scope": "all" }] });
    triggers["state"]["projects"] = json!({ "t1": "/repo" });
    same::<ServerMessage>(triggers);
}
