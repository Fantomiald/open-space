use std::collections::HashMap;

use serde_json::{Value, json};
use shared::automation::automata::{automaton_person_id, is_automata_folder, role_label, run_of_person};
use shared::types::{AutomatonAgent, ClientMessage, LoggedEvent, OfficeEvent, RunStatus};

use super::automata::{RunThread, agents_at_work, automata_state, parse_run, prompt_of, records_of, task_notification, with_liveness};
use crate::base::config::resolve;
use crate::base::fixture;
use crate::settings::preferences::{default_preferences, parse_preferences};

/// The Agent call of the fixture, and the sub-agent it launched (fixtures/automaton-run*.jsonl, claude -p 2.1.304).
const AGENT_CALL: &str = "toolu_01PRib7S5wNZnufYJN7xyvu3";

pub(super) const SESSION: &str = "11111111-2222-4333-8444-555555555555";

pub(super) fn run(fields: Value) -> Value {
    let mut run = json!({
        "id": "r1", "role": "coder", "task": "t1", "sessionId": SESSION, "cwd": "/tmp/x",
        "startedAt": "2026-11-08T10:00:00Z", "endedAt": null, "status": "running", "pid": 42,
    });
    for (key, value) in fields.as_object().unwrap() {
        run[key] = value.clone();
    }
    run
}

pub(super) fn transcript(name: &str) -> Vec<Value> {
    records_of(&std::fs::read_to_string(fixture(name)).unwrap())
}

fn kind(event: &LoggedEvent) -> String {
    serde_json::to_value(&event.ev).unwrap()["k"].as_str().unwrap().to_owned()
}

fn said(event: &LoggedEvent) -> Value {
    serde_json::to_value(&event.ev).unwrap()
}

/// reads a run, tolerant of what is missing, and refuses what is not one
#[test]
fn reads_a_run_tolerant_of_what_is_missing() {
    let parsed = parse_run(&run(json!({})), "r1").unwrap();
    assert_eq!(parsed.status, RunStatus::Running);
    assert_eq!(parsed.started_at.0, 1_794_132_000_000.0);
    assert_eq!(parsed.ended_at, None);
    assert_eq!(parsed.pid.map(|pid| pid.0), Some(42.0));
    assert_eq!(
        serde_json::to_value(parse_run(&json!({ "status": "done" }), "bare").unwrap()).unwrap(),
        json!({ "id": "bare", "sessionId": "", "cwd": "", "status": "done", "pid": null, "startedAt": 0, "endedAt": null, "role": "", "task": "" })
    );
    assert_eq!(parse_run(&json!({ "status": "weird" }), "r2"), None);
    assert_eq!(parse_run(&json!([]), "r2"), None);
    assert_eq!(parse_run(&run(json!({})), "../escape"), None);
    // an id that would leave the folder is not taken, and fields of another program's own are left out
    assert_eq!(parse_run(&run(json!({ "id": "../x" })), "r1").unwrap().id, "r1");
    assert!(serde_json::to_value(parse_run(&run(json!({ "ceiling": 5 })), "r1").unwrap()).unwrap().get("ceiling").is_none());
    assert_eq!(parse_run(&run(json!({ "sessionId": "not-a-uuid" })), "r1").unwrap().session_id, "");
}

#[test]
fn reads_the_dates_and_cuts_as_javascript_does() {
    let at = |value: Value| parse_run(&run(json!({ "startedAt": value })), "r1").unwrap().started_at.0;
    assert_eq!(at(json!("2026-11-08T10:00:00.123+01:00")), 1_794_128_400_123.0);
    assert_eq!(at(json!("2026-11-08")), 1_794_096_000_000.0, "a date alone is UTC's");
    assert_eq!(at(json!("2026-11-08T10:00:00")), at(json!("2026-11-08 10:00:00")), "without an offset, this computer's time");
    assert!(at(json!("2026-11-08T10:00:00")) > 0.0);
    assert_eq!(at(json!(1234)), 1234.0);
    for odd in [json!(-5), json!("soon"), json!(null), json!(true)] {
        assert_eq!(at(odd), 0.0);
    }
    let parsed =
        parse_run(&run(json!({ "role": format!("  {}  ", "r".repeat(100)), "task": "😀".repeat(150), "sessionId": SESSION.replace('1', "A"), "pid": 1.5 })), "r1").unwrap();
    assert_eq!(parsed.role.len(), 80);
    assert_eq!(parsed.task, "😀".repeat(100), "200 units of UTF-16");
    assert_eq!(parsed.session_id, SESSION.replace('1', "a"));
    assert_eq!(parsed.pid, None);
}

/// calls a run interrupted when it says running but its process is gone
#[test]
fn calls_a_run_interrupted_when_its_process_is_gone() {
    let parsed = parse_run(&run(json!({})), "r1").unwrap();
    assert_eq!(with_liveness(parsed.clone(), |_| true).status, RunStatus::Running);
    assert_eq!(with_liveness(parsed.clone(), |_| false).status, RunStatus::Interrupted);
    let done = parse_run(&run(json!({ "status": "done" })), "r1").unwrap();
    assert_eq!(with_liveness(done, |_| false).status, RunStatus::Done);
    // a run that says no process keeps what it says
    let unknown = parse_run(&run(json!({ "pid": null })), "r1").unwrap();
    assert_eq!(with_liveness(unknown, |_| false).status, RunStatus::Running);
}

/// tells the runs at work oldest first, the ended ones newest first
#[test]
fn tells_the_runs_in_order() {
    let parsed = |fields: Value| parse_run(&run(fields.clone()), fields["id"].as_str().unwrap()).unwrap();
    let a = parsed(json!({ "id": "a", "startedAt": 1000 }));
    let b = parsed(json!({ "id": "b", "startedAt": 500 }));
    let c = parsed(json!({ "id": "c", "status": "done", "endedAt": 3000 }));
    let d = parsed(json!({ "id": "d", "status": "failed", "endedAt": 4000 }));
    let state = automata_state(vec![a, c, b, d], Vec::new());
    let ids = |runs: &[shared::types::AutomatonRun]| runs.iter().map(|run| run.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&state.running), ["b", "a"]);
    assert_eq!(ids(&state.recent), ["d", "c"]);
    let ended = (0..40).map(|at| parsed(json!({ "id": format!("e{at}"), "status": "done", "endedAt": at + 1 }))).collect();
    assert_eq!(automata_state(ended, Vec::new()).recent.len(), 30);
}

/// names an automaton apart from the sessions, and its role for people
#[test]
fn names_an_automaton_apart_from_the_sessions() {
    assert_eq!(run_of_person(&automaton_person_id("r-1")), Some("r-1"));
    assert_eq!(run_of_person("some-session"), None);
    assert_eq!(role_label("code-reviewer"), "Code reviewer");
    assert!(is_automata_folder(""));
    assert!(is_automata_folder("~/agents"));
    assert!(!is_automata_folder("ops"));
}

/// keeps the setting off by default and reads one set before
#[test]
fn keeps_the_setting_off_by_default() {
    assert_eq!(default_preferences("/home/me").automata_folder, "");
    let folder = |raw: Value| parse_preferences(&raw, "/home/me").automata_folder;
    // a settings file from before has none: the defaults fill it
    assert_eq!(folder(json!({ "notifications": true })), None);
    assert_eq!(folder(json!({ "automataFolder": "~/agents" })), Some(resolve("/home/me/agents").to_string_lossy().into_owned()));
    assert_eq!(folder(json!({ "automataFolder": "relative" })), None);
    // what the page asks for a run's thread; refusing a run id that leaves the folder is the reading of the messages' (no
    // thread is found for one here either: see the watch's test)
    let asked: ClientMessage = serde_json::from_value(json!({ "t": "automatonLog", "runId": "r-1" })).unwrap();
    assert!(matches!(asked, ClientMessage::AutomatonLog { run_id } if run_id == "r-1"));
}

/// reads a real headless transcript, its background sub-agent under the call that launched it
#[test]
fn reads_a_real_headless_transcript() {
    let mut thread = RunThread::new("/tmp/automata-fixture");
    for record in transcript("automaton-run.jsonl") {
        thread.add(&record, None);
    }
    for record in transcript("automaton-run-subagent.jsonl") {
        thread.add(&record, Some(AGENT_CALL));
    }
    let kinds: Vec<String> = thread.events().iter().map(kind).collect();
    let first = said(&thread.events()[0]);
    assert_eq!(first["k"], "start");
    assert!(first["text"].as_str().unwrap().starts_with("Read notes.txt"));
    assert_eq!(thread.events()[0].at.0, 1_794_152_944_670.0);
    assert!(kinds.iter().any(|kind| kind == "hire"));
    let hire = thread.events().iter().map(said).find(|ev| ev["k"] == "hire").unwrap();
    assert_eq!(hire["id"], AGENT_CALL);
    assert_eq!(hire["type"], "general-purpose");
    // named after its type: for an orchestrator, the role it plays
    assert_eq!(hire["name"], "General purpose");
    // the task-notification ends it with its report
    let report = thread.events().iter().map(said).find(|ev| ev["k"] == "report").unwrap();
    assert_eq!(report, json!({ "k": "report", "who": AGENT_CALL, "text": "2" }));
    assert!(thread.events().iter().any(|event| matches!(event.ev, OfficeEvent::Leave { ok: true, .. })));
    // what the sub-agent did and said is its own
    let any = |test: &dyn Fn(&Value) -> bool| thread.events().iter().map(said).any(|ev| test(&ev));
    assert!(any(&|ev| ev["k"] == "act" && ev["who"] == AGENT_CALL && ev["tool"] == "Read"));
    assert!(any(&|ev| ev["k"] == "say" && ev["who"] == AGENT_CALL && ev["text"] == "2"));
    assert!(any(&|ev| ev["k"] == "say" && ev["who"] == "chef" && ev["text"].as_str().unwrap().contains("2 words")));
    // its prompt is not taken for the orchestrator's
    assert_eq!(kinds.iter().filter(|kind| *kind == "start").count(), 1);
    let count = thread.events().len();
    assert_eq!(thread.take().len(), count);
    assert!(thread.take().is_empty());
}

/// gives a tab to a sub-agent found only by its own transcript, once
#[test]
fn gives_a_tab_to_a_sub_agent_found_by_its_transcript() {
    let mut thread = RunThread::new("/tmp/automata-fixture");
    thread.subagent(AGENT_CALL, "code-reviewer", "Review the diff");
    for record in transcript("automaton-run-subagent.jsonl") {
        thread.add(&record, Some(AGENT_CALL));
    }
    thread.subagent(AGENT_CALL, "code-reviewer", "Review the diff");
    let hires: Vec<Value> = thread.events().iter().map(said).filter(|ev| ev["k"] == "hire").collect();
    assert_eq!(hires, [json!({ "k": "hire", "id": AGENT_CALL, "type": "code-reviewer", "name": "Code reviewer", "task": "Review the diff", "prompt": "" })]);
    assert!(thread.events().iter().map(said).any(|ev| ev["k"] == "say" && ev["who"] == AGENT_CALL));
}

/// knows which sub-agents are at work: from their launch until they are back
#[test]
fn knows_which_sub_agents_are_at_work() {
    let mut thread = RunThread::new("/tmp/automata-fixture");
    let records = transcript("automaton-run.jsonl");
    let launched = records.iter().position(|record| record.to_string().contains(AGENT_CALL)).unwrap();
    for record in &records[..=launched] {
        thread.add(record, None);
    }
    let working: Vec<(String, String)> = thread.working().into_iter().map(|agent| (agent.id, agent.role)).collect();
    assert_eq!(working, [(AGENT_CALL.to_owned(), "general-purpose".to_owned())]);
    for record in &records[launched + 1..] {
        thread.add(record, None);
    }
    assert!(thread.working().is_empty());
    // told by run, only for the runs at work that have some
    let at = |id: &str| parse_run(&json!({ "id": id, "sessionId": "s", "status": "running" }), id).unwrap();
    let agent = |id: &str, role: &str, task: &str| AutomatonAgent { id: id.to_owned(), role: role.to_owned(), task: task.to_owned() };
    let agents =
        HashMap::from([("r1".to_owned(), vec![agent("c1", "test-writer", "Write the tests")]), ("r2".to_owned(), Vec::new()), ("gone".to_owned(), vec![agent("c2", "x", "")])]);
    assert_eq!(serde_json::to_value(agents_at_work(&[at("r1"), at("r2")], &agents)).unwrap(), json!({ "r1": [{ "id": "c1", "role": "test-writer", "task": "Write the tests" }] }));
}

/// keeps only the last events
#[test]
fn keeps_only_the_last_events() {
    let mut thread = RunThread::keeping("/tmp", 3);
    for i in 0..5 {
        thread.add(&json!({ "type": "user", "message": { "content": format!("prompt {i}") } }), None);
    }
    assert_eq!(thread.events().len(), 3);
    assert!(thread.truncated());
    assert_eq!(said(&thread.events()[0])["text"], "prompt 2");
    assert_eq!(thread.take().len(), 3, "nor more kept to send");
}

/// reads a task-notification
#[test]
fn reads_a_task_notification() {
    assert_eq!(task_notification("hello"), None);
    assert_eq!(task_notification("<task-notification>\n<status>failed</status>\n</task-notification>"), None, "of no call");
    assert_eq!(
        task_notification("<task-notification>\n<tool-use-id>toolu_1</tool-use-id>\n<status>failed</status>\n<summary>Agent \"x\" failed</summary>\n</task-notification>"),
        Some(json!({
            "type": "system", "subtype": "task_notification", "tool_use_id": "toolu_1", "status": "failed", "summary": "Agent \"x\" failed",
            "usage": { "total_tokens": 0, "tool_uses": 0, "duration_ms": 0 },
        }))
    );
}

#[test]
fn takes_only_what_was_typed_for_a_prompt_and_reads_past_broken_lines() {
    let user = |content: Value, more: Value| {
        let mut record = json!({ "type": "user", "message": { "content": content } });
        for (key, value) in more.as_object().unwrap() {
            record[key] = value.clone();
        }
        prompt_of(&record)
    };
    assert_eq!(user(json!("  Do it  "), json!({})), Some("Do it".to_owned()));
    assert_eq!(user(json!([{ "type": "text", "text": "one" }, { "type": "image" }, { "type": "text", "text": "two" }]), json!({})), Some("one\ntwo".to_owned()));
    assert_eq!(user(json!("<command-name>/x</command-name>"), json!({})), None);
    assert_eq!(user(json!("Do it"), json!({ "isMeta": true })), None);
    assert_eq!(user(json!("Do it"), json!({ "isSidechain": true })), None);
    assert_eq!(user(json!("é".repeat(20_001)), json!({})), Some("é".repeat(20_000)));
    assert_eq!(records_of("{\"a\":1}\n\n{ not json\n[1]\n\"x\"\n{\"b\":2}"), [json!({ "a": 1 }), json!({ "b": 2 })]);
}
