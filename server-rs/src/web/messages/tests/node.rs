//! The same verdict and the same message as node gives, for every client sample of contract/samples/ and thousands of
//! damaged copies of them: a field removed, of another type, too long. It goes away with server/, whose rules it reads.

use std::collections::HashSet;
use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

use super::{HOME, parse, read, stringify};

const SCRIPT: &str = r"
const { parseClientMessage } = await import('./server/messages.ts');
const chunks = [];
for await (const chunk of process.stdin) chunks.push(chunk);
process.stdout.write(JSON.stringify(JSON.parse(Buffer.concat(chunks).toString()).map(parseClientMessage)));
";

fn node(cases: &[Value]) -> Vec<Value> {
    let mut running = Command::new("node")
        .args(["--input-type=module", "-e", SCRIPT])
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
        // os.homedir(), for the folders of the settings
        .env("HOME", HOME)
        .env("USERPROFILE", HOME)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("node is installed");
    // a node that stopped at once says why below
    let fed = running.stdin.take().unwrap().write_all(stringify(&cases).as_bytes());
    let ran = running.wait_with_output().unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    fed.unwrap();
    // a cut through an emoji is written as half of it, which `parse` reads as this server writes it
    let Some(Value::Array(said)) = parse(&String::from_utf8(ran.stdout).unwrap()) else { panic!("node gave no list") };
    said
}

/// A tag rule sent without an id is given a random one, by each server its own: named alike before the comparison.
fn drawn_ids_named(mut message: Value, case: &Value) -> Value {
    for list in ["/preferences/tagRules/rules", "/preferences/tagRules/status/rows"] {
        let Some(rules) = message.pointer_mut(list).and_then(Value::as_array_mut) else { continue };
        let sent = stringify(case);
        for id in rules.iter_mut().filter_map(|rule| rule.get_mut("id")) {
            if !id.as_str().is_some_and(|id| sent.contains(id)) {
                *id = "drawn".into();
            }
        }
    }
    message
}

/// What a field is replaced with, whatever it holds.
fn others() -> Vec<Value> {
    let texts = [
        "",
        " ",
        "x",
        "0",
        "../x",
        "-x",
        "/x",
        "x/",
        "a b",
        "a..b",
        "a.lock",
        "a@{b",
        "a\\b",
        "a\u{0}",
        "a\nb",
        "\u{85}x\u{85}",
        "\u{feff}x ",
        "__proto__",
        "main",
        "claude",
        "codex",
        "all",
        "keep",
        "é",
        "A1",
        "a1-b2",
        "abcdefgh",
        "ABCDEFGH",
        "0123456789abcdef",
        "🙂",
    ];
    let mut others = vec![json!(null), json!(true), json!(false), json!(0), json!(-1), json!(1), json!(1.5), json!(-0.0), json!(99), json!(100), json!(501), json!(1e21)];
    others.extend([json!([]), json!([null]), json!(["x"]), json!([1]), json!([""]), json!({}), json!({ "a": "b" }), json!({ "__proto__": "x" }), json!({ "x": null })]);
    others.extend(texts.map(Value::from));
    others
}

/// The same field, longer: on both sides of every limit of a few thousand, counted as JavaScript counts.
fn longer(value: &Value) -> Vec<Value> {
    match value {
        Value::String(text) => {
            let letter = text.chars().next().unwrap_or('a');
            let mut out: Vec<Value> =
                [21, 25, 40, 41, 64, 65, 80, 81, 100, 101, 120, 121, 200, 201, 400, 401, 500, 501, 1000, 1001, 1024, 1025, 4000, 4001, 4096, 4097, 10_000, 10_001]
                    .map(|length| Value::from(letter.to_string().repeat(length)))
                    .into();
            // what is there, repeated, and two units of UTF-16 to a character
            out.extend([2, 8, 64].map(|times| Value::from(text.repeat(times))));
            out.extend([20, 21, 50, 101, 2001].map(|length| Value::from("🙂".repeat(length))));
            // a cut through an emoji
            out.extend([23, 39, 19_999].map(|length| Value::from(format!("{}🙂{}", "a".repeat(length), "a".repeat(5)))));
            out
        }
        Value::Array(list) if !list.is_empty() => [2, 5, 9, 11, 31, 51, 201, 1001].map(|length| Value::Array(list.iter().cycle().take(length).cloned().collect())).into(),
        Value::Object(map) => {
            let filled = map.values().next().cloned().unwrap_or(json!("x"));
            [5, 17, 65].map(|length| Value::Object((0..length).map(|at| (format!("k{at}"), filled.clone())).collect())).into()
        }
        _ => Vec::new(),
    }
}

/// Every place of a value, as a JSON pointer.
fn places(value: &Value, at: &str, found: &mut Vec<String>) {
    let inside: Vec<(String, &Value)> = match value {
        Value::Object(map) => map.iter().map(|(key, value)| (key.replace('~', "~0").replace('/', "~1"), value)).collect(),
        // the items of a list are read alike
        Value::Array(list) => list.iter().take(2).enumerate().map(|(index, value)| (index.to_string(), value)).collect(),
        _ => Vec::new(),
    };
    for (key, value) in inside {
        let place = format!("{at}/{key}");
        places(value, &place, found);
        found.push(place);
    }
}

/// `sample` without what is at `place`.
fn without(sample: &Value, place: &str) -> Value {
    let (parent, key) = place.rsplit_once('/').unwrap();
    let mut out = sample.clone();
    match out.pointer_mut(parent).unwrap() {
        Value::Object(map) => {
            map.shift_remove(&key.replace("~1", "/").replace("~0", "~"));
        }
        Value::Array(list) => {
            list.remove(key.parse().unwrap());
        }
        _ => unreachable!("a place is inside an object or a list"),
    }
    out
}

fn damaged(samples: &[Value]) -> Vec<Value> {
    let others = others();
    let mut seen = HashSet::new();
    let mut cases = Vec::new();
    for sample in samples {
        let mut found = Vec::new();
        places(sample, "", &mut found);
        // a field nobody sends, then each place once per kind of message
        for extra in ["machine", "sessionId", "cwd", "extra"] {
            if sample.get(extra).is_none() && seen.insert((sample["t"].clone(), extra.to_owned())) {
                cases.extend(others.iter().map(|other| {
                    let mut case = sample.clone();
                    case[extra] = other.clone();
                    case
                }));
            }
        }
        for place in found {
            if !seen.insert((sample["t"].clone(), place.clone())) {
                continue;
            }
            cases.push(without(sample, &place));
            let held = sample.pointer(&place).unwrap();
            for other in others.iter().cloned().chain(longer(held)) {
                let mut case = sample.clone();
                *case.pointer_mut(&place).unwrap() = other;
                cases.push(case);
            }
        }
    }
    cases
}

/// The settings are read key by key, and `onboard` by the same function: the copies to damage carry one key each, so that
/// thousands of them stay small.
fn one_setting_at_a_time(samples: &[Value]) -> Vec<Value> {
    samples
        .iter()
        .flat_map(|sample| match (sample["t"].as_str(), sample["preferences"].as_object()) {
            (Some("preferences"), Some(settings)) => settings.iter().map(|(key, value)| json!({ "t": "preferences", "preferences": { key: value } })).collect(),
            (Some("onboard"), _) => vec![json!({ "t": "onboard", "preferences": {} })],
            _ => vec![sample.clone()],
        })
        .collect()
}

/// The limits too large to try on every field.
fn large() -> Vec<Value> {
    let mut cases = Vec::new();
    let text = |length: usize| "a".repeat(length);
    for over in [0, 1] {
        cases.push(json!({ "t": "send", "sessionId": "s1", "text": text(500_000 + over) }));
        cases.push(json!({ "t": "send", "sessionId": "s1", "text": "🙂".repeat(250_000 + over) }));
        cases.push(json!({ "t": "writeFile", "sessionId": "s1", "path": "a", "version": "0123456789abcdef", "text": text(2_000_000 + over) }));
        cases.push(json!({ "t": "writeNote", "name": "a.md", "version": null, "text": text(1_000_000 + over) }));
        cases.push(json!({ "t": "terminalInput", "terminalId": "t1", "data": text(65_536 + over) }));
        cases.push(json!({ "t": "runTrigger", "id": "trigger01", "body": text(65_536 + over) }));
        cases.push(json!({ "t": "launchTeam", "id": "team0001", "task": text(20_000 + over) }));
        cases.push(json!({ "t": "saveKey", "name": "A", "scope": { "kind": "all" }, "value": text(20_000 + over) }));
        cases.push(json!({ "t": "modStoreSet", "id": "tickets", "name": "a", "value": text(256 * 1024 - 2 + over) }));
        cases.push(json!({ "t": "send", "sessionId": "s1", "text": "", "images": [{ "mediaType": "image/png", "data": text(6_990_506 + over) }] }));
        cases.push(json!({ "t": "reply", "sessionId": "s1", "requestId": "r1", "answers": { text(500_000 + over): "a" } }));
    }
    cases
}

#[test]
fn gives_the_verdicts_node_gives() {
    let samples: Vec<Value> = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../contract/samples/client.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let damaged = damaged(&one_setting_at_a_time(&samples));
    assert!(damaged.len() > 2000, "{} damaged copies", damaged.len());
    let cases: Vec<Value> = samples.iter().cloned().chain(damaged).chain(large()).collect();
    let said = node(&cases);
    assert_eq!(said.len(), cases.len());
    let wrong: Vec<String> = cases
        .iter()
        .zip(&said)
        .filter_map(|(case, node)| {
            let (here, node) = (drawn_ids_named(read(case.clone()), case), drawn_ids_named(node.clone(), case));
            let short = |value: &Value| stringify(value).chars().take(400).collect::<String>();
            (here != node).then(|| format!("{}\n  node {}\n  here {}", short(case), short(&node), short(&here)))
        })
        .collect();
    assert!(wrong.is_empty(), "{} of {} differ:\n{}", wrong.len(), cases.len(), wrong.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
    // the page's own messages are all taken
    assert!(said[..samples.len()].iter().all(|message| !message.is_null()));
}

/// Whether `said` holds everything `sample` does: the parser may add what a line left out, never drop or change.
#[cfg(not(windows))]
fn holds(said: &Value, sample: &Value) -> bool {
    match (said, sample) {
        (Value::Object(said), Value::Object(sample)) => sample.iter().all(|(key, value)| said.get(key).is_some_and(|said| holds(said, value))),
        // as Node's partialDeepStrictEqual: the line's items, in their order, among those of the message
        (Value::Array(said), Value::Array(sample)) => {
            let mut said = said.iter();
            sample.iter().all(|sample| said.any(|said| holds(said, sample)))
        }
        _ => said == sample,
    }
}

/// every client sample passes parseClientMessage and keeps all it says
// the folders in the lines are POSIX ones: on Windows the parser rewrites them
#[cfg(not(windows))]
#[test]
fn keeps_all_a_client_sample_says() {
    for line in include_str!("../../../../../contract/samples/client.jsonl").lines() {
        let sample: Value = serde_json::from_str(line).unwrap();
        let said = read(sample.clone());
        assert!(holds(&said, &sample), "{}\n  here {}", line.chars().take(200).collect::<String>(), stringify(&said));
    }
}
