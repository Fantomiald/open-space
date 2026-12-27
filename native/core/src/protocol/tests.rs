//! The contract with `shared/protocol.ts`: every message it names is here or ignored for a reason, the messages a
//! server really says are read whole, what is written is what the page writes, and no key is ever printed.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::{ClientMessage, Message, SessionState, parse};

/// `shared/protocol.ts`, the server's side of the wire.
fn protocol_ts() -> &'static str {
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/protocol.ts"))
}

/// What this window never says nor hears, and why.
const IGNORED: &[(&str, &str)] = &[
    ("push", "told to a linked phone only, which keeps the page"),
    ("pushSubscribe", "sent by a browser on a phone, which keeps the page"),
    ("pushUnsubscribe", "sent by a browser on a phone, which keeps the page"),
    ("apnsRegister", "sent by the phone app only"),
    ("apnsUnregister", "sent by the phone app only"),
    ("apnsActivity", "sent by the phone app only"),
];

/// One message a server says, per line: recorded from a throwaway server with made up data.
const RECORDED: &str = include_str!("samples/recorded.jsonl");
/// Those a throwaway server does not come to say (they need an account, a phone, another computer, Chrome...).
const OTHERS: &str = include_str!("samples/others.jsonl");
/// What the window says, as the page writes it; the server takes every line whole (server/src/web/messages/tests.rs).
const SAID: &str = include_str!("samples/client.jsonl");

/// The source without its comments.
fn code(source: &str) -> String {
    let mut out = String::new();
    let mut rest = source.chars().peekable();
    let mut quote = None;
    while let Some(c) = rest.next() {
        match quote {
            Some(open) => {
                if c == '\\' {
                    out.push(c);
                    out.extend(rest.next());
                    continue;
                }
                if c == open {
                    quote = None;
                }
                out.push(c);
            }
            None if c == '/' && rest.peek() == Some(&'/') => while rest.next_if(|c| *c != '\n').is_some() {},
            None if c == '/' && rest.peek() == Some(&'*') => {
                rest.next();
                let mut last = ' ';
                for c in rest.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            None => {
                if matches!(c, '\'' | '"' | '`') {
                    quote = Some(c);
                }
                out.push(c);
            }
        }
    }
    out
}

/// What `type <name> =` or `interface <name>` declares in `sources`.
fn declared<'a>(sources: &'a [String], name: &str) -> Option<&'a str> {
    for source in sources {
        for start in [format!("type {name} ="), format!("interface {name} ")] {
            let Some(at) = source.find(&start) else { continue };
            let body = &source[at + start.len()..];
            // up to the next declaration at the start of a line
            let end = ["\nexport ", "\ntype ", "\ninterface ", "\nconst "].iter().filter_map(|next| body.find(next)).min().unwrap_or(body.len());
            return Some(body[..end].trim().trim_end_matches(';'));
        }
    }
    None
}

/// The members of a union, cut at the `|` that no bracket holds.
fn members(body: &str) -> Vec<&str> {
    let (mut depth, mut from, mut found) = (0i32, 0, Vec::new());
    let bytes = body.as_bytes();
    for (at, byte) in bytes.iter().enumerate() {
        match byte {
            b'{' | b'(' | b'[' | b'<' => depth += 1,
            b'}' | b')' | b']' => depth -= 1,
            b'>' if at == 0 || bytes[at - 1] != b'=' => depth -= 1,
            b'|' if depth == 0 => {
                found.push(&body[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    found.push(&body[from..]);
    found.into_iter().map(str::trim).filter(|member| !member.is_empty()).collect()
}

/// The `t` of every message of the union `name`, the types it names followed.
fn names(sources: &[String], name: &str, found: &mut BTreeSet<String>) {
    let body = declared(sources, name).unwrap_or_else(|| panic!("{name} is not declared where this test looks"));
    for member in members(body) {
        if let Some((_, rest)) = member.split_once("t: '") {
            found.insert(rest.split('\'').next().unwrap().to_owned());
            continue;
        }
        let referred: Vec<&str> = member
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|word| word.starts_with(|c: char| c.is_ascii_uppercase()) && declared(sources, word).is_some())
            .collect();
        assert!(!referred.is_empty(), "no message is read in the member `{member}` of {name}");
        for one in referred {
            names(sources, one, found);
        }
    }
}

fn union(protocol: &str, name: &str) -> BTreeSet<String> {
    let sources = [code(protocol), code(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/machines.ts")))];
    let mut found = BTreeSet::new();
    names(&sources, name, &mut found);
    found
}

fn ignored(name: &str) -> bool {
    IGNORED.iter().any(|(ignored, _)| *ignored == name)
}

/// The messages of either union that are neither here nor ignored.
fn missing(protocol: &str) -> Vec<String> {
    let heard = union(protocol, "ServerMessage").into_iter().filter(|name| parse(&json!({ "t": name }).to_string()) == Some(Message::Unknown));
    let said = union(protocol, "ClientMessage")
        .into_iter()
        .filter(|name| serde_json::from_value::<ClientMessage>(json!({ "t": name })).is_err_and(|error| error.to_string().starts_with("unknown variant")));
    heard.chain(said).filter(|name| !ignored(name)).collect()
}

#[test]
fn every_message_of_the_two_unions_is_here_or_ignored_with_a_reason() {
    let protocol = protocol_ts();
    assert_eq!(missing(protocol), Vec::<String>::new());
    // the reading of the file finds them
    let (heard, said) = (union(protocol, "ServerMessage"), union(protocol, "ClientMessage"));
    assert!(heard.len() > 80 && said.len() > 180, "{} heard, {} said", heard.len(), said.len());
    for name in ["hello", "machine", "tune"] {
        assert!(heard.contains(name) || said.contains(name), "{name}");
    }
}

#[test]
fn a_message_added_to_the_protocol_is_named() {
    let protocol = protocol_ts();
    let heard = protocol.replacen("  | MachineSnapshot\n", "  | MachineSnapshot\n  | { t: 'madeUp'; word: string }\n", 1);
    assert_eq!(missing(&heard), ["madeUp"]);
    let said = protocol.replacen("  | { t: 'interrupt'; sessionId: string }\n", "  | { t: 'interrupt'; sessionId: string }\n  | { t: 'madeUpToo' }\n", 1);
    assert_eq!(missing(&said), ["madeUpToo"]);
}

/// The names the variants of `pub enum <name>` go by on the wire, as they are written in `source`.
fn variants(source: &str, name: &str) -> BTreeSet<String> {
    let body = source.split_once(&format!("pub enum {name} {{")).unwrap_or_else(|| panic!("no enum {name}")).1;
    let body = body.split_once("\n}").expect("its end").0;
    let lines = body.lines().filter_map(|line| line.strip_prefix("    ")).filter(|line| line.starts_with(|first: char| first.is_ascii_uppercase()));
    let names = lines.map(|line| line.chars().take_while(char::is_ascii_alphanumeric).collect::<String>());
    names.map(|name| name[..1].to_ascii_lowercase() + &name[1..]).collect()
}

/// The window's types and the server's are written each on its side: both name the same messages, those the window has no
/// use for aside, and the catch-all it keeps for what it does not know.
#[test]
fn the_window_and_the_server_name_the_same_messages() {
    let server = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../server/shared/src/types/messages.rs"));
    let pairs = [("ClientMessage", include_str!("client.rs"), "ClientMessage", "ClientMessage"), ("Message", include_str!("server.rs"), "Message", "OwnMessage")];
    for (direction, window, ours, theirs) in pairs {
        let mut theirs = variants(server, theirs);
        theirs.retain(|name| !ignored(name) && name != "other");
        let mut ours = variants(window, ours);
        ours.remove("unknown");
        assert!(theirs.len() > 80, "{direction}: {}", theirs.len());
        let only_window: Vec<_> = ours.difference(&theirs).collect();
        let only_server: Vec<_> = theirs.difference(&ours).collect();
        assert!(only_window.is_empty() && only_server.is_empty(), "{direction}: only the window names {only_window:?}, only the server {only_server:?}");
    }
}

fn lines(samples: &str) -> impl Iterator<Item = Value> {
    samples.lines().filter(|line| !line.is_empty()).map(|line| serde_json::from_str(line).expect("a line of JSON"))
}

/// What `said` holds that `read` lost or changed. A null may be left out, and 1 is 1.0.
fn lost(said: &Value, read: &Value, at: &str, found: &mut Vec<String>) {
    match (said, read) {
        (Value::Object(said), Value::Object(read)) => {
            for (key, value) in said {
                match read.get(key) {
                    Some(kept) => lost(value, kept, &format!("{at}.{key}"), found),
                    None if value.is_null() => {}
                    None => found.push(format!("{at}.{key} is lost")),
                }
            }
        }
        (Value::Array(said), Value::Array(read)) if said.len() == read.len() => {
            for (index, (said, read)) in said.iter().zip(read).enumerate() {
                lost(said, read, &format!("{at}[{index}]"), found);
            }
        }
        (Value::Number(said), Value::Number(read)) if said.as_f64() == read.as_f64() => {}
        _ if said == read => {}
        _ => found.push(format!("{at}: {said} is read {read}")),
    }
}

/// How many keys it holds, a null one included.
fn keys(value: &Value) -> usize {
    match value {
        Value::Object(map) => map.len() + map.values().map(keys).sum::<usize>(),
        Value::Array(items) => items.iter().map(keys).sum(),
        _ => 0,
    }
}

#[test]
fn every_message_of_a_server_is_read_whole() {
    let mut seen = BTreeSet::new();
    let mut wrong = Vec::new();
    for said in lines(RECORDED).chain(lines(OTHERS)) {
        let name = said["t"].as_str().expect("a t").to_owned();
        seen.insert(name.clone());
        let Some(read) = parse(&said.to_string()) else {
            wrong.push(format!("{name} is not read: {}", serde_json::from_value::<Message>(said).unwrap_err()));
            continue;
        };
        assert_ne!(read, Message::Unknown, "{name}");
        // the empty word is one the server says: no effort of its own, the browser of the setting
        let printed = format!("{read:?}").replace("Other(\"\")", "");
        if printed.contains("Other(") {
            wrong.push(format!("{name} has a word that is not known: {printed}"));
        }
        // a field misspelt is not refused: what is written back would lack it
        lost(&said, &serde_json::to_value(&read).expect("written"), &name, &mut wrong);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let unsampled: Vec<String> = union(protocol_ts(), "ServerMessage").into_iter().filter(|name| !ignored(name) && !seen.contains(name)).collect();
    assert_eq!(unsampled, Vec::<String>::new(), "a sample is wanted in protocol/samples");
}

#[test]
fn what_is_said_is_written_as_the_page_writes_it() {
    let mut seen = BTreeSet::new();
    for said in lines(SAID) {
        seen.insert(said["t"].as_str().expect("a t").to_owned());
        let message: ClientMessage = serde_json::from_value(said.clone()).unwrap_or_else(|error| panic!("{said}: {error}"));
        let written = serde_json::to_value(&message).expect("written");
        let mut wrong = Vec::new();
        // both ways: nothing of the page's is lost, and nothing it does not write is added
        lost(&said, &written, "", &mut wrong);
        lost(&written, &said, "", &mut wrong);
        assert!(wrong.is_empty() && keys(&said) == keys(&written), "{said}\n{written}\n{wrong:?}");
    }
    let unsampled: Vec<String> = union(protocol_ts(), "ClientMessage").into_iter().filter(|name| !ignored(name) && !seen.contains(name)).collect();
    assert_eq!(unsampled, Vec::<String>::new(), "a sample is wanted in protocol/samples/client.jsonl");
}

#[test]
fn a_hello_of_an_older_server_still_opens() {
    let Some(Message::Hello { sessions, mods, capabilities, .. }) = parse(r#"{"t":"hello","sessions":[{"id":"a","name":"A","state":"wait"}]}"#) else { panic!("not read") };
    assert_eq!((sessions[0].id.as_str(), sessions[0].title.as_deref(), mods.len(), capabilities.len()), ("a", None, 0, 0));
    assert_eq!(sessions[0].state, SessionState::Wait);
    assert!(matches!(parse(r#"{"t":"hello"}"#), Some(Message::Hello { .. })));
}

#[test]
fn a_hello_of_a_newer_server_still_opens() {
    let mut said = lines(RECORDED).find(|message| message["t"] == "hello").expect("a recorded hello");
    said["somethingNew"] = json!({ "a": 1 });
    said["capabilities"] = json!(["protocol-1", "teleport-9"]);
    said["preferences"]["windowStyle"] = json!("hologram");
    said["preferences"]["newSetting"] = json!(true);
    said["preferences"]["tagRules"] = json!({ "rules": [{ "id": "r", "on": true, "when": [{ "kind": "weather" }], "actions": [] }] });
    let session = &mut said["sessions"][0];
    session["state"] = json!("asleep");
    session["provider"] = json!("acp-new");
    session["somethingNew"] = json!([1]);
    session["permissions"] = json!([{ "requestId": "q", "who": "chef", "tool": "T", "detail": "", "canAlways": false, "somethingNew": 1 }]);
    let Some(Message::Hello { sessions, preferences, .. }) = parse(&said.to_string()) else { panic!("not read") };
    assert_eq!(sessions[0].state, SessionState::Other("asleep".into()));
    assert!(preferences.is_some());
}

/// A part whose shape changed costs that part, not the window.
#[test]
fn an_odd_part_of_a_hello_or_of_a_log_costs_only_itself() {
    let session = |id: &str, turns: Value| json!({ "id": id, "name": id, "state": "wait", "turns": turns });
    let said = json!({ "t": "hello", "sessions": [session("a", json!("many")), session("b", json!(2))], "preferences": { "idleCompact": "often" }, "quota": 3, "roots": ["/w"] });
    let Some(Message::Hello { sessions, preferences, quota, roots, .. }) = parse(&said.to_string()) else { panic!("not read") };
    assert_eq!(sessions.iter().map(|session| session.id.as_str()).collect::<Vec<_>>(), ["b"]);
    assert_eq!((preferences, quota, roots), (None, None, vec!["/w".to_owned()]));

    let event = |seq: u64, text: Value| json!({ "seq": seq, "ev": { "k": "say", "who": "chef", "text": text } });
    let said = json!({ "t": "log", "sessionId": "a", "events": [event(1, json!(["new"])), event(2, json!("kept"))] });
    let Some(Message::Log { events, .. }) = parse(&said.to_string()) else { panic!("not read") };
    assert_eq!(events.iter().map(|logged| logged.seq).collect::<Vec<_>>(), [2]);
}

#[test]
fn a_kind_not_known_is_kept_apart() {
    assert_eq!(parse(r#"{"t":"teleport","x":1}"#), Some(Message::Unknown));
    assert_eq!(parse("not json"), None);
    assert_eq!(parse(r#"{"t":"ev","sessionId":"a","seq":1,"ev":{"k":"teleport"}}"#), Some(Message::Ev { session_id: "a".into(), seq: 1, at: 0.0, ev: super::Event::Other }));
}

#[test]
fn no_key_is_printed() {
    const KEY: &str = "s3cr3t-s3cr3t";
    let said = [
        json!({ "t": "secrets", "sessionId": "a", "entries": [{ "name": "TOKEN", "value": KEY }] }),
        json!({ "t": "teamSecrets", "runId": "r", "entries": [{ "name": "TOKEN", "value": KEY }] }),
        json!({ "t": "triggerKeys", "id": "t", "entries": [{ "name": "TOKEN", "value": KEY }] }),
        json!({ "t": "saveKey", "name": "TOKEN", "value": KEY, "scope": { "kind": "all" } }),
        json!({ "t": "replaceKey", "id": "k", "value": KEY }),
        json!({ "t": "addApiAccount", "name": "A", "api": { "provider": "custom" }, "key": KEY }),
        json!({ "t": "updateApiAccount", "id": "a", "api": { "provider": "custom" }, "key": KEY }),
        json!({ "t": "saveMessenger", "messenger": { "name": "Bot", "token": KEY, "allSessions": false, "model": "" } }),
        json!({ "t": "configureMod", "id": "m", "settings": { "name": "M", "env": [{ "name": "TOKEN", "value": KEY }] } }),
        json!({ "t": "modStoreSet", "id": "m", "name": "n", "value": { "token": KEY } }),
        json!({ "t": "runTrigger", "id": "t", "body": KEY }),
        json!({ "t": "machineLink", "address": format!("https://box.example.ts.net/computer#{KEY}") }),
        json!({ "t": "terminalInput", "terminalId": "t", "data": KEY }),
        json!({ "t": "shell", "sessionId": "a", "command": format!("export TOKEN={KEY}") }),
        json!({ "t": "browserInput", "sessionId": "a", "lane": 0, "input": { "kind": "text", "text": KEY } }),
        json!({ "t": "browserInput", "sessionId": "a", "lane": 0, "input": { "kind": "key", "type": "keyDown", "key": KEY, "code": KEY, "modifiers": 0 } }),
        json!({ "t": "preferences", "preferences": { "agents": [{ "id": "custom", "name": "C", "command": format!("agent --token {KEY}"), "on": true, "model": "" }] } }),
        json!({ "t": "addServer", "name": "mine", "url": format!("https://mcp.example.com/mcp?key={KEY}") }),
        json!({ "t": "connectMod", "id": "m", "env": [{ "name": "TOKEN", "value": KEY }] }),
        json!({ "t": "modCall", "id": "m", "call": "c", "operation": "o", "args": { "token": KEY } }),
        json!({ "t": "simulatorInput", "sessionId": "a", "input": { "kind": "text", "text": KEY } }),
        json!({ "t": "simulatorSettings", "sessionId": "a", "action": { "kind": "open", "url": format!("app://x?key={KEY}") } }),
        json!({ "t": "simulatorSettings", "sessionId": "a", "action": { "kind": "notify", "bundleId": "a.b", "payload": KEY } }),
    ];
    for message in said {
        let read: ClientMessage = serde_json::from_value(message.clone()).unwrap_or_else(|error| panic!("{message}: {error}"));
        assert!(!format!("{read:?}").contains(KEY), "{read:?}");
        assert!(serde_json::to_string(&read).unwrap().contains(KEY), "the server still gets it: {message}");
    }
    let mods = json!([{ "id": "m", "name": "M", "url": format!("http://m.localhost:1/?key={KEY}") }]);
    let heard = [
        json!({ "t": "hello", "mods": mods }),
        json!({ "t": "mods", "mods": mods }),
        json!({ "t": "modEnv", "id": "m", "env": { "TOKEN": KEY } }),
        json!({ "t": "modStore", "id": "m", "name": "n", "value": { "token": KEY } }),
        json!({ "t": "terminalOutput", "terminalId": "t", "data": KEY }),
        json!({ "t": "triggers", "state": { "triggers": [{ "id": "t", "token": KEY }], "externalMcp": format!("http://127.0.0.1:1/mcp?key={KEY}") } }),
        json!({ "t": "devices", "state": { "pairing": { "url": format!("https://box.example.ts.net/link#id.{KEY}"), "request": { "id": "r", "code": KEY } } } }),
        json!({ "t": "machines", "machines": [], "linking": { "code": KEY } }),
        json!({ "t": "triggers", "state": { "messengers": [{ "id": "b", "linkCode": KEY }] } }),
        json!({ "t": "toast", "kind": "error", "text": "not sent", "back": [{ "sessionId": "a", "text": KEY }] }),
        json!({ "t": "tools", "state": { "connected": [{ "name": "x", "connections": [{ "id": "c", "waiting": { "link": format!("https://example.com/?state={KEY}") } }] }] } }),
        json!({ "t": "modAnswer", "call": "c", "answer": { "ok": true, "value": { "token": KEY } } }),
        json!({ "t": "simulatorLog", "sessionId": "a", "entries": [{ "n": 1, "text": KEY }] }),
        json!({ "t": "simulatorElements", "sessionId": "a", "udid": "u", "elements": [{ "value": KEY }] }),
        json!({ "t": "computer", "sessionId": "a", "computer": { "card": { "asked": { "kind": "type", "text": KEY } } } }),
    ];
    for message in heard {
        let read = parse(&message.to_string()).unwrap_or_else(|| panic!("{message}"));
        assert!(!format!("{read:?}").contains(KEY), "{read:?}");
    }
}

/// A session, settings and an account kept before main still read; what they lack is what main starts it with.
#[test]
fn what_was_saved_before_main_still_reads_with_mains_defaults() {
    let session: super::Session = serde_json::from_value(json!({ "id": "a", "name": "A", "state": "wait" })).expect("a session");
    assert!(!session.unread && !session.signed_out && session.versions.is_none() && session.rewound.is_none() && session.checkpoint_from.is_none());
    let account: super::AccountInfo = serde_json::from_value(json!({ "id": "", "name": "Main", "loggedIn": true })).expect("an account");
    assert!(!account.expired && !account.needs_sign_in() && account.claude.signed_in_until.is_none());
    assert!(super::AccountInfo { expired: true, ..account }.needs_sign_in());
    let saved: super::Preferences = serde_json::from_value(json!({ "autoTag": true, "shortcuts": { "search": "Mod+j" } })).expect("settings");
    assert_eq!((saved.session_layout, saved.keep_checkpoints), (None, None));

    // the defaults are those the server starts with
    let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../server/src/settings/preferences.rs"));
    let source = source.split_once("pub fn default_preferences(").expect("the server's defaults").1.split_once("\n}").expect("their end").0;
    let Value::Object(defaults) = serde_json::to_value(super::Preferences::added_by_main()).expect("written") else { panic!("an object") };
    assert_eq!(defaults.len(), 12);
    for (key, value) in defaults {
        // `gitSuggest: true` is `git_suggest: Some(true)` there
        let field: String = key.chars().flat_map(|c| if c.is_ascii_uppercase() { vec!['_', c.to_ascii_lowercase()] } else { vec![c] }).collect();
        let written = source.lines().map(str::trim).find_map(|line| line.strip_prefix(&format!("{field}: "))).unwrap_or_else(|| panic!("{field} has no default"));
        // the server's ways of writing that value: `OrEmpty(None)` is its empty word, `Num(0.0)` its number
        let as_said = match &value {
            Value::String(word) if word.is_empty() => vec!["String::new()".to_owned(), "OrEmpty(None)".to_owned()],
            Value::String(word) => vec![format!("::{}{}", word[..1].to_ascii_uppercase(), &word[1..])],
            other => vec![format!("({other})"), format!("Num({other}.0)")],
        };
        assert!(as_said.iter().any(|way| written.contains(way)), "{key}: {written} is not {value}");
    }
}
