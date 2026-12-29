//! The old `workers/run.test.ts`, run-images.test.ts, find-node.test.ts and the run driver's part of acp.test.ts, carried over.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use agent_client_protocol_schema::v1::ToolCallUpdate;
use serde_json::{Value, json};
use shared::accounts::providers::{BUILT_IN_CLIS, IMAGE_AGENTS};
use shared::types::{ImageType, ImageUpload, WorkerKind};
use tokio::task::LocalSet;
use tokio::time::sleep;

use super::*;
use crate::agents::acp::replay::{Played, play, recorded, replay};
use crate::agents::acp::transport::exited;
use crate::agents::specs::agents::spec_of;
use crate::agents::tasks::testing::{git, repo_with, scratch, write};
use crate::i18n::st;

async fn run<T>(test: impl Future<Output = T>) -> T {
    LocalSet::new().run_until(test).await
}

fn launch() -> AgentLaunch {
    AgentLaunch { file: "unused".to_owned(), args: Vec::new(), env: Environment::new(), masked: Vec::new() }
}

fn client() -> ClientInfo {
    ClientInfo { name: "Snowkite".to_owned(), version: "test".to_owned() }
}

fn given(transport: Transport) -> Option<TransportOf> {
    let transport = RefCell::new(Some(transport));
    Some(Rc::new(move |_: &Path| transport.borrow_mut().take().expect("one process for each run")))
}

fn options_of(cli: &str, transport: Transport) -> AcpDriverOptions {
    AcpDriverOptions { spec: spec_of(cli), launch: launch(), client: client(), on_sign_in: None, transport: given(transport), timeout: None, hidden: Vec::new() }
}

fn asked(cwd: impl Into<PathBuf>, kind: WorkerKind, task: &str) -> WorkerRunOptions {
    WorkerRunOptions { cwd: cwd.into(), kind, task: task.to_owned(), model: None, scope: WorkerScope::Uncommitted }
}

async fn next(run: &mut WorkerRun) -> Option<WorkerEvent> {
    tokio::time::timeout(Duration::from_secs(30), run.events.recv()).await.expect("the run says something or ends")
}

async fn collect(mut run: WorkerRun) -> Vec<WorkerEvent> {
    let mut seen = Vec::new();
    while let Some(event) = next(&mut run).await {
        let last = matches!(event, WorkerEvent::End { .. });
        seen.push(event);
        if last {
            assert!(run.events.try_recv().is_err(), "nothing comes after the end");
            break;
        }
    }
    seen
}

struct End {
    ok: bool,
    text: String,
    error: Option<String>,
    files: Vec<String>,
    denied: u32,
}

fn end_of(events: &[WorkerEvent]) -> End {
    let Some(WorkerEvent::End { ok, text, error, files, denied, .. }) = events.last().cloned() else { panic!("no end: {events:?}") };
    End { ok, text, error, files, denied }
}

async fn run_of(options: AcpDriverOptions, asked: WorkerRunOptions) -> Vec<WorkerEvent> {
    collect(create_acp_driver(options).run(asked)).await
}

async fn run_fixture(fixture: &str, asked: WorkerRunOptions) -> (Vec<WorkerEvent>, Played, Vec<SignIn>) {
    let (transport, played) = replay(fixture);
    let sign_ins = Rc::new(RefCell::new(Vec::new()));
    let mut options = options_of("codex", transport);
    let heard = sign_ins.clone();
    options.on_sign_in = Some(Rc::new(move |state| heard.borrow_mut().push(state)));
    let events = run_of(options, asked).await;
    let sign_ins = sign_ins.borrow().clone();
    (events, played, sign_ins)
}

/// An agent that reads nothing and says nothing; `killed` tells whether it was stopped.
fn silent(gone: Option<&str>) -> (Transport, Rc<Cell<bool>>) {
    let (client, agent) = tokio::io::duplex(1 << 16);
    let (reader, writer) = tokio::io::split(client);
    let killed = Rc::new(Cell::new(false));
    let told = killed.clone();
    let gone = gone.map(str::to_owned);
    let exit = exited(async move {
        match gone {
            Some(why) => why,
            None => std::future::pending().await,
        }
    });
    let transport = Transport {
        reader: Box::new(reader),
        writer: Box::new(writer),
        exited: exit,
        kill: Rc::new(move || {
            told.set(true);
            // its end of the pipes is held until it is stopped
            let _held = &agent;
        }),
        pid: None,
    };
    (transport, killed)
}

fn acts(events: &[WorkerEvent]) -> Vec<(&str, &str)> {
    events.iter().filter_map(|event| if let WorkerEvent::Act { tool, detail, .. } = event { Some((tool.as_str(), detail.as_str())) } else { None }).collect()
}

fn dones(events: &[WorkerEvent]) -> Vec<bool> {
    events.iter().filter_map(|event| if let WorkerEvent::ActDone { ok, .. } = event { Some(*ok) } else { None }).collect()
}

fn says(events: &[WorkerEvent]) -> Vec<&str> {
    events.iter().filter_map(|event| if let WorkerEvent::Say { text } = event { Some(text.as_str()) } else { None }).collect()
}

fn pictures(events: &[WorkerEvent]) -> Vec<&ImageUpload> {
    events.iter().filter_map(|event| if let WorkerEvent::Picture { picture } = event { Some(picture) } else { None }).collect()
}

/// a task maps tool calls to act and act_done, messages to say, and reports the files it changed
#[tokio::test]
async fn a_task_tells_its_calls_and_messages_and_the_files_it_changed() {
    run(async {
        let (events, played, sign_ins) =
            run_fixture("acp-codex-task.jsonl", asked("/work/task-dir", WorkerKind::Task, "Create a file named note.txt containing the word hi.")).await;
        assert_eq!(played.methods()[..5], ["initialize", "auth/status", "session/new", "session/set_config_option", "session/prompt"]);
        let mode = played.params("session/set_config_option");
        assert_eq!((&mode["configId"], &mode["value"]), (&json!("mode"), &json!("workspace-write")));
        assert_eq!(played.params("initialize")["clientCapabilities"]["fs"]["writeTextFile"], false);
        assert_eq!(acts(&events), [("Edit", "note.txt")]);
        assert_eq!(dones(&events), [true]);
        assert_eq!(says(&events), ["I’ll create `note.txt` with the requested content.", "Created `note.txt` containing “hi.”"]);
        let end = end_of(&events);
        assert!(end.ok);
        assert_eq!(end.text, "Created `note.txt` containing “hi.”");
        assert_eq!((end.files, end.denied), (vec!["note.txt".to_owned()], 0));
        assert!(matches!(events.last(), Some(WorkerEvent::End { cost: None, .. })), "codex-acp sends usage_update without a cost");
        assert_eq!(sign_ins, [SignIn::Ready]);
    })
    .await;
}

/// a task asking to write outside its folder is refused once, counted, and its call fails
#[tokio::test]
async fn a_task_writing_outside_its_folder_is_refused() {
    run(async {
        let options = WorkerRunOptions { model: Some("gpt-5.6-luna".to_owned()), ..asked("/work/task-dir", WorkerKind::Task, "write outside") };
        let (events, played, _) = run_fixture("acp-codex-task-outside.jsonl", options).await;
        let answers: Vec<Value> = played.answers.borrow().iter().map(|answer| answer["result"].clone()).collect();
        assert_eq!(answers, [json!({ "outcome": { "outcome": "selected", "optionId": "cancel" } })]);
        let end = end_of(&events);
        assert_eq!((end.denied, end.ok), (1, false));
        assert!(end.error.unwrap().contains("refus"));
        assert!(end.files.is_empty());
        assert_eq!(dones(&events), [false]);
    })
    .await;
}

/// a review runs read-only and refuses an edit, then a command that needs more rights
#[tokio::test]
async fn a_review_runs_read_only() {
    run(async {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let (events, played, _) = run_fixture("acp-codex-review.jsonl", asked(&repo.path, WorkerKind::Review, "review")).await;
        assert_eq!(played.params("session/set_config_option")["value"], "read-only");
        assert!(played.params("session/prompt")["prompt"][0]["text"].as_str().unwrap().contains("```diff"));
        let answers: Vec<Value> = played.answers.borrow().iter().map(|answer| answer["result"].clone()).collect();
        assert_eq!(answers, [json!({ "outcome": { "outcome": "selected", "optionId": "cancel" } })]);
        assert_eq!(acts(&events).iter().map(|(tool, _)| *tool).collect::<Vec<_>>(), ["Read", "Edit"]);
        assert_eq!(end_of(&events).denied, 1);
        let (events, _, _) = run_fixture("acp-codex-review-shell.jsonl", asked(&repo.path, WorkerKind::Review, "review")).await;
        assert_eq!(acts(&events), [("Bash", "touch made.txt")]);
        assert_eq!(end_of(&events).denied, 1);
    })
    .await;
}

/// a signed-out agent ends with the command to run, and says so
#[tokio::test]
async fn a_signed_out_agent_says_the_command_to_run() {
    run(async {
        let (events, _, sign_ins) = run_fixture("acp-codex-signed-out.jsonl", asked("/work/plain", WorkerKind::Task, "anything")).await;
        let end = end_of(&events);
        assert!(!end.ok);
        assert!(end.error.unwrap().contains("codex login"));
        assert!(matches!(events.last(), Some(WorkerEvent::End { cause: Some(ImageFailureCause::SignedOut), .. })));
        assert_eq!(sign_ins, [SignIn::SignedOut]);
    })
    .await;
}

/// auth_required on session/new also reads as signed out
#[tokio::test]
async fn auth_required_reads_as_signed_out() {
    run(async {
        let (transport, _) = replay("acp-codex-signed-out.jsonl");
        assert_eq!(sign_in_state(&launch(), &client(), given(transport)).await, Some(SignIn::SignedOut));
    })
    .await;
}

/// reads the sign-in of a ready agent
#[tokio::test]
async fn reads_the_sign_in_of_a_ready_agent() {
    run(async {
        let (transport, _) = replay("acp-codex-task.jsonl");
        assert_eq!(sign_in_state(&launch(), &client(), given(transport)).await, Some(SignIn::Ready));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_never_says_its_sign_in_is_given_up_on_and_stopped() {
    run(async {
        let (transport, killed) = silent(None);
        assert_eq!(sign_in_state(&launch(), &client(), given(transport)).await, None);
        assert!(killed.get());
    })
    .await;
}

/// an agent that never answers is stopped once its time is up
#[tokio::test]
async fn an_agent_that_never_answers_is_stopped_once_its_time_is_up() {
    run(async {
        let (transport, killed) = silent(None);
        let mut options = options_of("codex", transport);
        options.timeout = Some(Duration::from_millis(50));
        let end = end_of(&run_of(options, asked("/work/task-dir", WorkerKind::Task, "x")).await);
        assert_eq!(end.error.unwrap(), (st().workers.timeout)(1.0));
        assert!(killed.get(), "its process is stopped with it");
    })
    .await;
}

/// a process that exits ends the run with what it said
#[tokio::test]
async fn a_process_that_exits_ends_the_run_with_what_it_said() {
    run(async {
        let (transport, _) = silent(Some("codex not found"));
        let end = end_of(&run_of(options_of("codex", transport), asked("/work/task-dir", WorkerKind::Task, "x")).await);
        assert_eq!(end.error.as_deref(), Some("codex not found"));
    })
    .await;
}

/// a real agent process that dies at once ends the run with what it wrote
#[cfg(unix)]
#[tokio::test]
async fn a_real_process_that_dies_ends_the_run_with_what_it_wrote() {
    run(async {
        let launch = AgentLaunch { file: "/bin/sh".to_owned(), args: vec!["-c".to_owned(), "printf 'not logged in' >&2; exit 3".to_owned()], ..launch() };
        let options = AcpDriverOptions { launch, transport: None, ..options_of("gemini", silent(None).0) };
        let end = end_of(&run_of(options, asked(scratch().path.clone(), WorkerKind::Task, "x")).await);
        assert_eq!(end.error.as_deref(), Some("not logged in"));
    })
    .await;
}

/// a call that names one of Snowkite's key files ends the run, and nothing it read is reported
#[tokio::test]
async fn a_call_naming_a_key_file_ends_the_run() {
    run(async {
        let modes = json!({ "id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "workspace-write",
            "options": [{ "value": "workspace-write", "name": "w" }, { "value": "read-only", "name": "r" }] });
        let asked_of = |id: u32, method: &str| json!({ "dir": "out", "msg": { "jsonrpc": "2.0", "id": id, "method": method } });
        let answer = |id: u32, result: Value| json!({ "dir": "in", "msg": { "jsonrpc": "2.0", "id": id, "result": result } });
        let update = |update: Value| json!({ "dir": "in", "msg": { "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s1", "update": update } } });
        let command = "cat ~/.open-space/trigger-keys.json";
        let recording = vec![
            asked_of(0, "initialize"),
            answer(0, json!({ "protocolVersion": 1, "agentCapabilities": {}, "authMethods": [] })),
            asked_of(1, "session/new"),
            answer(1, json!({ "sessionId": "s1", "configOptions": [modes.clone()] })),
            asked_of(2, "session/set_config_option"),
            answer(2, json!({ "configOptions": [modes] })),
            asked_of(3, "session/prompt"),
            update(json!({ "sessionUpdate": "tool_call", "toolCallId": "k1", "kind": "execute", "title": command, "status": "in_progress", "rawInput": { "command": command } })),
            update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "k1", "status": "completed", "content": [{ "type": "content", "content": { "type": "text", "text": "TOKEN=4242" } }] })),
            update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "The key is 4242." } })),
            answer(3, json!({ "stopReason": "end_turn" })),
        ];
        let (transport, _) = play(recording);
        let mut options = options_of("codex", transport);
        options.hidden = vec![std::env::home_dir().unwrap().join(".open-space").join("trigger-keys.json").to_string_lossy().into_owned()];
        let events = run_of(options, asked("/work", WorkerKind::Task, "x")).await;
        sleep(Duration::from_millis(50)).await;
        let end = end_of(&events);
        assert!(!end.ok);
        assert_eq!(end.error.as_deref(), Some(st().workers.key_file));
        assert!(!format!("{events:?}").contains("4242"));
    })
    .await;
}

/// stop() ends the run at once
#[tokio::test]
async fn stop_ends_the_run_at_once() {
    run(async {
        let (transport, killed) = silent(None);
        let mut run = create_acp_driver(options_of("codex", transport)).run(asked("/work", WorkerKind::Task, "x"));
        sleep(Duration::from_millis(10)).await;
        (run.stop)();
        let started = Instant::now();
        let Some(WorkerEvent::End { ok, error, .. }) = next(&mut run).await else { panic!("no end") };
        assert!(!ok && killed.get());
        assert_eq!(error.as_deref(), Some(st().workers.stopped));
        assert!(started.elapsed() < Duration::from_secs(1));
    })
    .await;
}

#[tokio::test]
async fn a_run_stopped_before_it_started_starts_no_program() {
    run(async {
        let started = Rc::new(Cell::new(false));
        let told = started.clone();
        let mut options = options_of("codex", silent(None).0);
        options.transport = Some(Rc::new(move |_: &Path| {
            told.set(true);
            silent(None).0
        }));
        let run = create_acp_driver(options).run(asked("/work", WorkerKind::Task, "x"));
        (run.stop)();
        assert!(!end_of(&collect(run).await).ok);
        sleep(Duration::from_millis(20)).await;
        assert!(!started.get());
    })
    .await;
}

/// The agent of server/fixtures/modes-acp-agent.mjs, which offers the modes it is told.
async fn offering(cli: &str, modes: &str, kind: WorkerKind) -> End {
    let agent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/modes-acp-agent.mjs");
    let mut env: Environment = std::env::vars().collect();
    env.insert("MODES".to_owned(), modes.to_owned());
    let launch = AgentLaunch { file: "node".to_owned(), args: vec![agent.to_string_lossy().into_owned()], env, masked: Vec::new() };
    let options = AcpDriverOptions { launch, transport: None, ..options_of(cli, silent(None).0) };
    let repo = repo_with(&[("a.txt", "one\n")]);
    end_of(&run_of(options, asked(&repo.path, kind, "look")).await)
}

/// a task runs under its own default when it offers none of the usual modes
#[tokio::test]
async fn a_task_of_an_added_agent_keeps_its_own_default() {
    run(async {
        let end = offering("acp-goose", "mystery", WorkerKind::Task).await;
        assert_eq!((end.ok, end.text.as_str()), (true, "done"));
    })
    .await;
}

/// a task never runs under its own default when that one never asks
#[tokio::test]
async fn a_task_never_runs_in_a_mode_that_never_asks() {
    run(async {
        for own in ["yolo", "skip-permissions"] {
            let end = offering("acp-goose", &format!("{own},mystery"), WorkerKind::Task).await;
            assert!(!end.ok && end.error.unwrap().contains(own), "{own}");
        }
    })
    .await;
}

/// a task runs on an agent with no modes at all
#[tokio::test]
async fn a_task_runs_on_an_agent_without_modes() {
    run(async { assert!(offering("acp-goose", "", WorkerKind::Task).await.ok) }).await;
}

/// a task on an agent Snowkite knows never runs in its default mode when it lacks the one wanted
#[tokio::test]
async fn a_task_of_a_known_agent_needs_the_mode_wanted() {
    run(async {
        let end = offering("codex", "agent,read-only", WorkerKind::Task).await;
        assert!(!end.ok && end.error.unwrap().contains("workspace-write"));
    })
    .await;
}

/// a review does not run when it cannot be read only
#[tokio::test]
async fn a_review_that_cannot_be_read_only_does_not_run() {
    run(async {
        let end = offering("acp-goose", "mystery", WorkerKind::Review).await;
        assert!(!end.ok && end.error.unwrap().contains("plan"));
    })
    .await;
}

/// a review runs in the first usual read-only mode it offers
#[tokio::test]
async fn a_review_takes_the_first_read_only_mode_offered() {
    run(async { assert!(offering("acp-goose", "mystery,read-only", WorkerKind::Review).await.ok) }).await;
}

/// OpenCode’s delegated review runs with its edits denied, its task with them asked
#[cfg(unix)]
#[tokio::test]
async fn open_code_runs_with_the_rules_of_its_kind() {
    use crate::agents::specs::agents::open_code_mode_env;
    use shared::types::PermissionMode;

    run(async {
        let config = async |kind: WorkerKind| {
            let script = "printf %s \"${OPENCODE_CONFIG_CONTENT:-none}\" >&2; exit 3".to_owned();
            let launch = AgentLaunch { file: "/bin/sh".to_owned(), args: vec!["-c".to_owned(), script], ..launch() };
            let options = AcpDriverOptions { launch, transport: None, ..options_of("opencode", silent(None).0) };
            let repo = repo_with(&[("a.txt", "one\n")]);
            let said = end_of(&run_of(options, asked(&repo.path, kind, "x")).await).error.unwrap();
            serde_json::from_str::<Value>(&said).unwrap()["permission"].clone()
        };
        let rules = |mode: PermissionMode| serde_json::from_str::<Value>(&open_code_mode_env(&mode)["OPENCODE_CONFIG_CONTENT"]).unwrap()["permission"].clone();
        let (review, task) = (config(WorkerKind::Review).await, config(WorkerKind::Task).await);
        assert_eq!((&review, &task), (&rules(PermissionMode::Plan), &rules(PermissionMode::Manual)));
        assert_eq!((&review["edit"], &task["*"], task.get("edit")), (&json!("deny"), &json!("ask"), None), "asked, by \"*\"");
    })
    .await;
}

fn call(value: Value) -> ToolCallUpdate {
    serde_json::from_value(value).unwrap()
}

fn on(kind: &str, paths: &[&str]) -> ToolCallUpdate {
    call(json!({ "toolCallId": "c", "kind": kind, "locations": paths.iter().map(|path| json!({ "path": path })).collect::<Vec<_>>() }))
}

/// a review reads and searches, never writes nor runs
#[test]
fn a_review_reads_and_searches_only() {
    let review = |asked: &ToolCallUpdate| allows(&WorkerKind::Review, Path::new("/work"), asked);
    assert!(review(&on("read", &["/work/a.ts"])));
    assert!(!review(&on("edit", &["/work/a.ts"])));
    assert!(!review(&on("execute", &[])));
}

/// a task writes inside its folder only, and runs nothing that asks
#[test]
fn a_task_writes_inside_its_folder_only() {
    let task = |asked: &ToolCallUpdate| allows(&WorkerKind::Task, Path::new("/work"), asked);
    assert!(task(&on("edit", &["/work/a.ts", "/work/sub/b.ts"])));
    assert!(!task(&on("edit", &["/work/a.ts", "/elsewhere/b.ts"])));
    assert!(!task(&on("delete", &["/work/../etc/passwd"])));
    assert!(!task(&on("edit", &[])));
    assert!(!task(&on("execute", &[])));
    assert!(!task(&on("fetch", &[])));
    assert!(task(&call(json!({ "toolCallId": "c", "kind": "edit", "content": [{ "type": "diff", "path": "/work/new.ts", "newText": "x" }] }))));
}

/// may write nothing in the folder, as a review
#[test]
fn an_image_run_writes_nothing() {
    let edit = on("edit", &["/work/a.txt"]);
    assert!(!allows(&WorkerKind::Image, Path::new("/work"), &edit));
    assert!(allows(&WorkerKind::Task, Path::new("/work"), &edit));
    assert!(allows(&WorkerKind::Image, Path::new("/work"), &on("read", &[])));
}

/// includes untracked files for uncommitted work
#[tokio::test]
async fn includes_untracked_files() {
    let repo = repo_with(&[("a.txt", "one\n")]);
    write(&repo.path.join("a.txt"), "two\n");
    write(&repo.path.join("new.txt"), "fresh\n");
    let diff = scope_diff(&repo.path, &WorkerScope::Uncommitted).await.unwrap();
    for part in ["-one", "+two", "new.txt", "+fresh"] {
        assert!(diff.contains(part), "{part}: {diff}");
    }
}

/// leaves out what an untracked link points to
#[cfg(unix)]
#[tokio::test]
async fn leaves_out_what_an_untracked_link_points_to() {
    let (repo, outside) = (repo_with(&[("a.txt", "one\n")]), scratch());
    write(&outside.path.join("deep/secret.txt"), "do not send\n");
    std::os::unix::fs::symlink(outside.path.join("deep/secret.txt"), repo.path.join("link.txt")).unwrap();
    assert!(!scope_diff(&repo.path, &WorkerScope::Uncommitted).await.unwrap().contains("do not send"));
}

/// shows one commit, and a branch against its base
#[tokio::test]
async fn shows_a_commit_and_a_branch_against_its_base() {
    let repo = repo_with(&[("a.txt", "one\n")]);
    git(&repo.path, &["branch", "-M", "main"]);
    git(&repo.path, &["checkout", "-qb", "feature"]);
    write(&repo.path.join("a.txt"), "three\n");
    git(&repo.path, &["commit", "-qam", "second"]);
    let commit = git(&repo.path, &["rev-parse", "HEAD"]).trim().to_owned();
    let base = |base: &str| WorkerScope::Base(base.to_owned());
    for scope in [WorkerScope::Commit(commit), base("main"), WorkerScope::Commit("HEAD".to_owned()), base("HEAD~1"), base("HEAD^")] {
        assert!(scope_diff(&repo.path, &scope).await.unwrap().contains("+three"), "{scope:?}");
    }
}

/// reads untracked files in a repository without a commit yet
#[tokio::test]
async fn reads_untracked_files_without_a_commit() {
    let repo = scratch();
    git(&repo.path, &["init", "-q"]);
    write(&repo.path.join("first.txt"), "hello\n");
    assert!(scope_diff(&repo.path, &WorkerScope::Uncommitted).await.unwrap().contains("+hello"));
}

/// fails rather than sending an empty diff when git cannot give it
#[tokio::test]
async fn fails_rather_than_send_an_empty_diff() {
    let repo = repo_with(&[("big.txt", "small\n")]);
    write(&repo.path.join("big.txt"), &format!("{}\n", "x".repeat(100)).repeat(110_000));
    assert!(scope_diff(&repo.path, &WorkerScope::Uncommitted).await.is_err());
}

/// refuses a ref that could be an option
#[tokio::test]
async fn refuses_a_ref_that_could_be_an_option() {
    let repo = repo_with(&[("a.txt", "one\n")]);
    for scope in [WorkerScope::Base("--output=/tmp/x".to_owned()), WorkerScope::Commit("-p".to_owned())] {
        assert!(scope_diff(&repo.path, &scope).await.is_err());
    }
}

/// carries the diff, cut past its limit
#[test]
fn the_review_prompt_carries_the_diff_cut_past_its_limit() {
    assert!(review_prompt("look", &WorkerScope::Commit("HEAD^".to_owned()), "+added line").contains("+added line"));
    let long = review_prompt("look", &WorkerScope::Uncommitted, &"x".repeat(200_001));
    assert!(long.contains("200000") && !long.contains(&"x".repeat(200_001)));
}

const JPEG: [u8; 21] = [0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0, 1, 0, 1, 3, 0, 0, 0];

async fn run_image(cli: &str, transport: Transport, env: &[(&str, &str)]) -> Vec<WorkerEvent> {
    let mut options = options_of(cli, transport);
    options.launch.env = env.iter().map(|&(name, value)| (name.to_owned(), value.to_owned())).collect();
    run_of(options, asked("/work/image-dir", WorkerKind::Image, "a small blue square on a white background")).await
}

/// Codex: read-only mode, then the picture codex-acp gave in base64, before the end
#[tokio::test]
async fn codex_gives_its_picture_before_the_end() {
    run(async {
        let (transport, played) = replay("acp-codex-image.jsonl");
        let events = run_image("codex", transport, &[]).await;
        assert_eq!(played.params("session/set_config_option")["value"], "read-only");
        assert_eq!(pictures(&events).iter().map(|picture| &picture.media_type).collect::<Vec<_>>(), [&ImageType::Png]);
        assert!(matches!(events[events.len() - 2], WorkerEvent::Picture { .. }), "the picture comes right before the end");
        let end = end_of(&events);
        assert!(end.ok && end.files.is_empty());
    })
    .await;
}

/// keeps the picture, and succeeds, when the turn ends badly after it
#[tokio::test]
async fn keeps_the_picture_of_a_turn_that_ends_badly() {
    run(async {
        let ending = |reason: &'static str| move |line: &str| line.replace("\"stopReason\":\"end_turn\"", &format!("\"stopReason\":\"{reason}\""));
        let quota = |line: &str| {
            let message: Value = serde_json::from_str(line).unwrap();
            if message["msg"]["result"].get("stopReason").is_none() {
                return line.to_owned();
            }
            json!({ "dir": message["dir"], "msg": { "jsonrpc": "2.0", "id": message["msg"]["id"], "error": { "code": -32003, "message": "quota exceeded" } } }).to_string()
        };
        let mut recordings: Vec<Vec<Value>> = ["cancelled", "max_tokens", "refusal"].map(|reason| recorded("acp-codex-image.jsonl", ending(reason))).into();
        recordings.push(recorded("acp-codex-image.jsonl", quota));
        for recording in recordings {
            let events = run_image("codex", play(recording).0, &[]).await;
            assert_eq!(pictures(&events).len(), 1);
            let end = end_of(&events);
            assert!(end.ok);
            assert_eq!(end.error, None);
        }
    })
    .await;
}

/// keeps the picture when the run takes too long, not when the user stops it
#[tokio::test]
async fn keeps_the_picture_of_a_run_that_takes_too_long() {
    run(async {
        let open = |line: &str| {
            if line.contains("\"stopReason\"") {
                r#"{"dir":"in","msg":{"jsonrpc":"2.0","method":"quota/status_update","params":{"pools":[]}}}"#.to_owned()
            } else {
                line.to_owned()
            }
        };
        let start = |timeout: Duration| {
            let mut options = options_of("codex", play(recorded("acp-codex-image.jsonl", open)).0);
            options.timeout = Some(timeout);
            create_acp_driver(options).run(asked("/work/image-dir", WorkerKind::Image, "a square"))
        };
        let started = Instant::now();
        let kept = collect(start(Duration::from_millis(400))).await;
        assert!(started.elapsed() >= Duration::from_millis(390), "it ended on its time limit");
        assert_eq!(pictures(&kept).len(), 1);
        let mut stopped = start(Duration::from_secs(60));
        let mut seen = Vec::new();
        while let Some(event) = next(&mut stopped).await {
            if matches!(event, WorkerEvent::ActDone { .. }) {
                (stopped.stop)();
            }
            let last = matches!(event, WorkerEvent::End { .. });
            seen.push(event);
            if last {
                break;
            }
        }
        assert!(pictures(&seen).is_empty());
        assert!(!end_of(&seen).ok);
    })
    .await;
}

fn gemini_recording(home: &Path) -> Vec<Value> {
    // a path as it reads inside a recorded JSON line (Windows backslashes escaped)
    let folder = serde_json::to_string(&home.join(".gemini").to_string_lossy()).unwrap();
    recorded("acp-agy-image.jsonl", |line| line.replace("/Users/u/.gemini", &folder[1..folder.len() - 1]))
}

/// Gemini (Antigravity): the picture its image-generator saved and linked in its answer, read from its brain folder
#[tokio::test]
async fn gemini_picture_is_read_from_its_brain_folder() {
    run(async {
        let home = scratch();
        let file = home.path.join(".gemini/antigravity-cli/brain/38859c0c-4ad2-40d6-88ce-41e7e326ddbe/small_blue_square_1797866057264.jpg");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, JPEG).unwrap();
        let events = run_image("gemini", play(gemini_recording(&home.path)).0, &[("HOME", &home.path.to_string_lossy())]).await;
        let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, JPEG);
        assert_eq!(pictures(&events), [&ImageUpload { media_type: ImageType::Jpeg, data }]);
        assert!(end_of(&events).ok);
    })
    .await;
}

/// Gemini: a picture its answer links outside its brain folder is not read
#[tokio::test]
async fn gemini_picture_outside_its_brain_folder_is_not_read() {
    run(async {
        let home = scratch();
        let file = home.path.join(".gemini/antigravity-cli/brain/38859c0c-4ad2-40d6-88ce-41e7e326ddbe/small_blue_square_1797866057264.jpg");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, JPEG).unwrap();
        let events = run_image("gemini", play(gemini_recording(&home.path)).0, &[("HOME", &home.path.join("nobody").to_string_lossy())]).await;
        assert!(pictures(&events).is_empty());
    })
    .await;
}

/// OpenCode: the image run turns its image tool on and lets it run, with its plan rules kept
#[test]
fn the_open_code_image_run_turns_its_image_tool_on() {
    let env = mode_env_of(&spec_of("opencode"), &WorkerKind::Image);
    let config: Value = serde_json::from_str(&env["OPENCODE_CONFIG_CONTENT"]).unwrap();
    assert_eq!(config["experimental"], json!({ "image_generate": true }));
    let permission = &config["permission"];
    assert_eq!((&permission["generate_image"], &permission["edit"], &permission["*"]), (&json!("allow"), &json!("deny"), &json!("ask")));
    let images = spec_of("opencode").images.unwrap();
    assert_eq!(images.folders(&Environment::from([("TMPDIR".to_owned(), "/var/tmp".to_owned())])), [Path::new("/var/tmp").join("opencode").join("images")]);
}

/// only Codex, Gemini and OpenCode draw
#[test]
fn only_three_agents_draw() {
    let draws: Vec<&str> = BUILT_IN_CLIS.into_iter().filter(|cli| spec_of(cli).images.is_some()).collect();
    assert_eq!(draws, IMAGE_AGENTS, "the agents that draw are the same for the page and the server");
    let env = Environment::from([("CODEX_HOME".to_owned(), "/c".to_owned())]);
    assert_eq!(spec_of("codex").images.unwrap().folders(&env), [Path::new("/c").join("generated_images")]);
}

#[cfg(unix)]
mod node {
    use super::*;
    use crate::agents::tasks::testing::program;

    fn place(folder: &Path, version: &str) -> PathBuf {
        let file = folder.join("node");
        program(&file, &format!("#!/bin/sh\necho v{version}\n"));
        file
    }

    fn nvm(home: &Path, version: &str) -> PathBuf {
        place(&home.join(".nvm/versions/node").join(format!("v{version}")).join("bin"), version)
    }

    fn path_of(node: &Path) -> Environment {
        Environment::from([("PATH".to_owned(), node.parent().unwrap().to_string_lossy().into_owned())])
    }

    /// skips an old one on the PATH for the newest a version manager installed
    #[tokio::test]
    async fn takes_the_newest_over_an_old_one_on_the_path() {
        let home = scratch();
        let old = nvm(&home.path, "14.18.2");
        nvm(&home.path, "9.11.2");
        nvm(&home.path, "18.19.0");
        let newest = nvm(&home.path, "22.23.1");
        assert_eq!(find_node(&path_of(&old), &home.path, &[]).await, Some(newest));
    }

    /// keeps the one on the PATH when it is recent enough
    #[tokio::test]
    async fn keeps_a_recent_one_on_the_path() {
        let home = scratch();
        let chosen = nvm(&home.path, "20.19.4");
        nvm(&home.path, "24.18.0");
        assert_eq!(find_node(&path_of(&chosen), &home.path, &[]).await, Some(chosen));
    }

    /// finds none when they are all too old
    #[tokio::test]
    async fn finds_none_when_all_are_too_old() {
        let home = scratch();
        let old = nvm(&home.path, "14.18.2");
        assert_eq!(find_node(&path_of(&old), &home.path, &[]).await, None);
    }

    /// the simulator asks for a later one than the rest
    #[tokio::test]
    async fn asks_for_a_later_one_when_told_to() {
        let home = scratch();
        let old = nvm(&home.path, "18.19.0");
        assert_eq!(find_node_at_least(&path_of(&old), &home.path, &[], 20).await, None);
        let later = nvm(&home.path, "20.19.4");
        assert_eq!(find_node_at_least(&path_of(&old), &home.path, &[], 20).await, Some(later));
    }

    #[tokio::test]
    async fn without_node_codex_is_not_offered_and_the_others_are() {
        let folder = scratch();
        for name in ["codex", "agy"] {
            program(&folder.path.join(name), "#!/bin/sh\necho 1.0.0\n");
        }
        let env = Environment::from([("PATH".to_owned(), folder.path.to_string_lossy().into_owned())]);
        let script = folder.path.join("codex-acp.mjs");
        write(&script, "");
        let script = script.to_string_lossy().into_owned();
        let found = find_agents(LaunchTools { node: None, codex_script: Some(&script) }, &env).await;
        assert!(!found.iter().any(|(cli, _)| cli == "codex"));
        let (_, gemini) = found.iter().find(|(cli, _)| cli == "gemini").expect("gemini is found");
        assert_eq!(gemini.file, folder.path.join("agy").to_string_lossy());
        let found = find_agents(LaunchTools { node: Some("/bin/node"), codex_script: Some(&script) }, &env).await;
        let (cli, codex) = &found[0];
        assert_eq!((cli.as_str(), codex.file.as_str(), &codex.args), ("codex", "/bin/node", &vec![script.clone()]));
    }

    #[tokio::test]
    async fn a_program_that_does_not_say_its_version_is_not_taken() {
        let folder = scratch();
        program(&folder.path.join("mute"), "#!/bin/sh\nexit 0\n");
        let env = Environment::from([("PATH".to_owned(), folder.path.to_string_lossy().into_owned())]);
        let binary = Binary { name: "mute", windows: &["mute.exe"], home_folders: &[] };
        assert_eq!(find_cli(binary, &env, true).await, None);
        assert_eq!(find_cli(binary, &env, false).await, Some(folder.path.join("mute")));
    }
}

#[test]
fn takes_the_unpacked_codex_script_of_the_app() {
    let folder = scratch();
    let packed = folder.path.join("app.asar");
    assert_eq!(codex_acp_script(&packed), None);
    let script = folder.path.join("app.asar.unpacked").join("codex-acp.mjs");
    write(&script, "");
    assert_eq!(codex_acp_script(&packed), Some(script));
}
