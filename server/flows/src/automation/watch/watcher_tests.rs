use std::cell::RefCell;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Value, json};
use shared::types::{AutomataFolder, AutomataState, LoggedEvent, OwnMessage, RunStatus, ServerMessage};
use tokio::task::LocalSet;

use super::automata_tests::{SESSION, run, transcript};
use super::watcher::{AutomataDeps, AutomataWatch, process_alive};
use crate::base::claude_folders::project_folder;

#[derive(Default)]
struct Fake {
    folder: RefCell<String>,
    home: PathBuf,
    sent: RefCell<Vec<ServerMessage>>,
    logged: RefCell<Vec<String>>,
}

impl AutomataDeps for Fake {
    fn folder(&self) -> String {
        self.folder.borrow().clone()
    }
    fn home(&self) -> PathBuf {
        self.home.clone()
    }
    fn broadcast(&self, message: ServerMessage) {
        self.sent.borrow_mut().push(message);
    }
    fn log(&self, message: &str, error: &str) {
        self.logged.borrow_mut().push(format!("{message}: {error}"));
    }
    fn alive(&self, pid: u32) -> bool {
        pid == 1234
    }
}

impl Fake {
    fn states(&self) -> Vec<AutomataState> {
        self.sent.borrow().iter().filter_map(|sent| if let OwnMessage::Automata { state } = &sent.message { Some(state.clone()) } else { None }).collect()
    }
    fn events(&self) -> Vec<LoggedEvent> {
        self.sent.borrow().iter().filter_map(|sent| if let OwnMessage::AutomatonEvents { events, .. } = &sent.message { Some(events.clone()) } else { None }).flatten().collect()
    }
}

fn kind(event: &LoggedEvent) -> Value {
    serde_json::to_value(&event.ev).unwrap()["k"].clone()
}

struct Ops {
    base: tempfile::TempDir,
    folder: PathBuf,
    cwd: PathBuf,
    transcript: PathBuf,
    deps: Rc<Fake>,
    lines: Vec<String>,
}

impl Ops {
    fn run_file(&self, fields: Value) -> String {
        let mut with = json!({ "cwd": self.cwd.to_string_lossy(), "pid": 1234 });
        for (key, value) in fields.as_object().unwrap() {
            with[key] = value.clone();
        }
        run(with).to_string()
    }

    fn append(&self, text: &str) {
        fs::OpenOptions::new().append(true).open(&self.transcript).unwrap().write_all(text.as_bytes()).unwrap();
    }
}

fn ops() -> Ops {
    let base = tempfile::tempdir().unwrap();
    let root = base.path().canonicalize().unwrap();
    let (home, folder, cwd) = (root.join("home"), root.join("ops"), root.join("project"));
    for made in [folder.join("state/runs"), folder.join("runs"), folder.join(".claude/agents"), cwd.clone()] {
        fs::create_dir_all(made).unwrap();
    }
    let conversations = project_folder(&cwd.to_string_lossy(), &home);
    fs::create_dir_all(conversations.join(SESSION).join("subagents")).unwrap();
    let transcript_file = conversations.join(format!("{SESSION}.jsonl"));
    let lines: Vec<String> = transcript("automaton-run.jsonl").iter().map(Value::to_string).collect();
    fs::write(&transcript_file, format!("{}\n", lines[..2].join("\n"))).unwrap();
    let deps = Rc::new(Fake { folder: RefCell::new(folder.to_string_lossy().into_owned()), home, ..Fake::default() });
    let ops = Ops { base, folder, cwd, transcript: transcript_file, deps, lines };
    // runs/ at the root, or state/runs/: both are read
    fs::write(ops.folder.join("runs/r1.json"), ops.run_file(json!({}))).unwrap();
    fs::write(ops.folder.join("state/runs/old.json"), ops.run_file(json!({ "id": "old", "pid": 999_999 }))).unwrap();
    fs::write(ops.folder.join("state/runs/broken.json"), "{ not json").unwrap();
    fs::write(ops.folder.join(".claude/agents/coder.md"), "---\nname: coder\ndescription: Writes the code.\n---\n").unwrap();
    ops
}

/// Every file of a folder with its change time.
fn listing(folder: &Path) -> Vec<(PathBuf, std::time::SystemTime)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap().flatten() {
        found.push((entry.path(), entry.metadata().unwrap().modified().unwrap()));
        if entry.path().is_dir() {
            found.extend(listing(&entry.path()));
        }
    }
    found.sort();
    found
}

/// tells the runs, follows the transcript as it grows, and never writes there
#[tokio::test(start_paused = true)]
async fn tells_the_runs_and_follows_the_transcript() {
    let ops = ops();
    let before = listing(&ops.folder);
    let watch = AutomataWatch::new(ops.deps.clone());
    watch.poll().await;
    let state = ops.deps.states().remove(0);
    assert_eq!(state.folder, AutomataFolder::Ok);
    assert_eq!(state.running.iter().map(|run| run.id.as_str()).collect::<Vec<_>>(), ["r1"]);
    assert_eq!(state.recent.iter().map(|run| (run.id.as_str(), run.status.clone())).collect::<Vec<_>>(), [("old", RunStatus::Interrupted)]);
    assert_eq!(state.roles[0].description, "Writes the code.");
    assert_eq!(kind(&ops.deps.events()[0]), "start");

    // the transcript grows, a line arriving in two halves
    let rest = ops.lines[2..].join("\n");
    let mut half = 50;
    while !rest.is_char_boundary(half) {
        half += 1;
    }
    ops.append(&rest[..half]);
    watch.poll().await;
    ops.append(&format!("{}\n", &rest[half..]));
    watch.poll().await;
    let all = ops.deps.events();
    assert!(all.iter().any(|event| kind(event) == "hire"));
    assert!(watch.state().agents.is_empty(), "its sub-agent is back by the end of the transcript");
    assert_eq!(all.iter().map(|event| event.seq.0).collect::<Vec<_>>(), (1..=all.len()).map(|seq| seq as f64).collect::<Vec<_>>());

    // nothing new, nothing said
    let sent = ops.deps.sent.borrow().len();
    watch.poll().await;
    assert_eq!(ops.deps.sent.borrow().len(), sent);

    // the run ends: its thread stays for the page
    fs::write(ops.folder.join("runs/r1.json"), ops.run_file(json!({ "status": "done", "endedAt": "2026-11-08T11:00:00Z" }))).unwrap();
    let ending = listing(&ops.folder);
    watch.poll().await;
    assert!(watch.state().running.is_empty());
    assert_eq!(watch.thread("r1").unwrap().0.len(), all.len());
    assert!(watch.thread("nope").unwrap().0.is_empty());
    assert!(watch.thread("../r1").unwrap().0.is_empty());
    assert_eq!(listing(&ops.folder), ending);
    assert_ne!(before, ending);
    assert!(ops.deps.logged.borrow().is_empty());
}

/// is off without a folder, and says when the folder is missing
#[tokio::test(start_paused = true)]
async fn is_off_without_a_folder() {
    let ops = ops();
    let watch = AutomataWatch::new(ops.deps.clone());
    *ops.deps.folder.borrow_mut() = String::new();
    watch.poll().await;
    assert_eq!(watch.state().folder, AutomataFolder::Off);
    *ops.deps.folder.borrow_mut() = ops.base.path().join("nowhere").to_string_lossy().into_owned();
    watch.poll().await;
    assert_eq!(watch.state().folder, AutomataFolder::Missing);
}

#[tokio::test(start_paused = true)]
async fn follows_a_sub_agent_by_its_own_transcript_and_reads_an_ended_run_once_asked() {
    let ops = ops();
    let call = "toolu_01PRib7S5wNZnufYJN7xyvu3";
    let subagents = ops.transcript.with_extension("").join("subagents");
    let records: Vec<String> = transcript("automaton-run-subagent.jsonl").iter().map(Value::to_string).collect();
    fs::write(subagents.join("agent-a1.jsonl"), format!("{}\n", records.join("\n"))).unwrap();
    fs::write(subagents.join("agent-a1.meta.json"), json!({ "toolUseId": call, "agentType": "code-reviewer", "description": "Review" }).to_string()).unwrap();
    // one with no record of its launch is left out
    fs::write(subagents.join("agent-a2.jsonl"), format!("{}\n", records[0])).unwrap();
    let watch = AutomataWatch::new(ops.deps.clone());
    watch.poll().await;
    let working = &watch.state().agents;
    assert_eq!(working.get("r1").map(|agents| agents.iter().map(|agent| (agent.id.as_str(), agent.role.as_str())).collect::<Vec<_>>()), Some(vec![(call, "code-reviewer")]));

    // an ended run the watch never followed: read when the page asks, once
    fs::write(ops.folder.join("runs/r2.json"), ops.run_file(json!({ "id": "r2", "status": "done" }))).unwrap();
    watch.poll().await;
    let (events, truncated) = watch.thread("r2").unwrap();
    assert!(!truncated);
    assert_eq!(kind(&events[0]), "start");
    fs::remove_file(&ops.transcript).unwrap();
    assert_eq!(watch.thread("r2").unwrap().0, events);
}

#[tokio::test(start_paused = true)]
async fn reads_from_the_end_of_a_long_transcript_and_goes_past_a_huge_line() {
    let ops = ops();
    let prompt = |text: &str| format!("{}\n", json!({ "type": "user", "message": { "content": text } }));
    let filler = prompt(&"x".repeat(1000)).repeat(700);
    fs::write(&ops.transcript, format!("{}{filler}{}", prompt("first"), prompt("last"))).unwrap();
    let watch = AutomataWatch::new(ops.deps.clone());
    watch.poll().await;
    let texts = || ops.deps.events().iter().map(|event| serde_json::to_value(&event.ev).unwrap()["text"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert!(!texts().contains(&"first".to_owned()));
    assert_eq!(texts().last().map(String::as_str), Some("last"));

    // a line of 6 MB comes by pieces and is skipped, what follows is read
    ops.append(&format!("{}{}", prompt(&"y".repeat(6 * 1024 * 1024)), prompt("after")));
    for _ in 0..8 {
        watch.poll().await;
    }
    assert_eq!(texts().last().map(String::as_str), Some("after"));
    assert!(!texts().iter().any(|text| text.starts_with('y')));

    // the file rewritten, shorter: read again from its end
    fs::write(&ops.transcript, prompt("anew")).unwrap();
    watch.poll().await;
    assert_eq!(texts().last().map(String::as_str), Some("anew"));
}

#[tokio::test(start_paused = true)]
async fn looks_every_two_seconds_until_stopped_and_a_look_cut_short_does_not_stop_the_next() {
    let ops = ops();
    LocalSet::new()
        .run_until(async {
            let watch = AutomataWatch::new(ops.deps.clone());
            // a look dropped half way
            tokio::select! {
                biased;
                () = watch.poll() => panic!("the look ended before it was dropped"),
                () = std::future::ready(()) => {}
            }
            watch.start();
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(watch.state().running.len(), 1);
            fs::write(ops.folder.join("runs/r2.json"), ops.run_file(json!({ "id": "r2" }))).unwrap();
            tokio::time::sleep(Duration::from_secs(2)).await;
            assert_eq!(watch.state().running.len(), 2);
            watch.stop();
            fs::remove_file(ops.folder.join("runs/r2.json")).unwrap();
            tokio::time::sleep(Duration::from_secs(10)).await;
            assert_eq!(watch.state().running.len(), 2);
        })
        .await;
}

#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn says_what_it_could_not_read_and_looks_again() {
    let ops = ops();
    // a folder where the transcript should be: opened, then not readable
    fs::remove_file(&ops.transcript).unwrap();
    fs::create_dir(&ops.transcript).unwrap();
    // some file systems give an empty folder no size, and nothing would be read
    fs::write(ops.transcript.join("held"), "").unwrap();
    let watch = AutomataWatch::new(ops.deps.clone());
    watch.poll().await;
    assert!(ops.deps.logged.borrow()[0].starts_with("automatons: "));
    assert!(ops.deps.states().is_empty());
    fs::remove_dir_all(&ops.transcript).unwrap();
    watch.poll().await;
    assert_eq!(ops.deps.states().len(), 1);
}

#[test]
fn knows_whether_a_process_is_there() {
    assert!(process_alive(std::process::id()));
    let mut child = std::process::Command::new(if cfg!(windows) { "cmd" } else { "true" }).args(if cfg!(windows) { vec!["/c", "exit"] } else { vec![] }).spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    drop(child);
    assert!(!process_alive(pid));
    assert!(!process_alive(0));
    assert!(!process_alive(u32::MAX));
}
