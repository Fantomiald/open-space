//! Commands, search, changes, conversations started elsewhere, what Claude Desktop keeps and what git says.

use std::cell::RefCell;
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};
use shared::types::{GitPending, ModelChoice, Num, SlashCommand};
use tokio::sync::oneshot;

use super::*;
use crate::claude::process::{Catalog, CatalogProbe};
use crate::sessions::store::conversations::project_folder;

fn names(commands: &[SlashCommand]) -> Vec<&str> {
    commands.iter().map(|command| command.name.as_str()).collect()
}

/// A probe that answers from the folder it is asked about, and remembers them.
fn probe(server: &Server, a: String) -> Rc<RefCell<Vec<String>>> {
    let probed: Rc<RefCell<Vec<String>>> = Rc::default();
    let seen = probed.clone();
    let probe: CatalogProbe = Rc::new(move |cwd, _| {
        seen.borrow_mut().push(cwd.clone());
        let commands = if cwd == a { json!([{ "name": "pr", "description": "Open a pull request" }, { "name": "compact" }]) } else { json!([{ "name": "compact" }]) };
        let models: Vec<ModelChoice> = serde_json::from_value(json!([{ "value": "default", "label": "Default", "efforts": ["low", "high"] }])).unwrap();
        Box::pin(async move { Ok(Catalog { commands: serde_json::from_value(commands).unwrap(), models }) })
    });
    *server.deps.probe.borrow_mut() = Some(probe);
    probed
}

/// probes the commands of each session folder and the models, before any message
#[tokio::test(start_paused = true)]
async fn probes_the_commands_of_each_folder() {
    local(async {
        let world = World::new();
        let server = world.server();
        let probed = probe(&server, world.a());
        server.init().await;
        server.create(json!({ "cwd": world.a() })).await;
        wait(20).await;
        assert_eq!(server.processes(), 0, "no session process for it");
        let folders = server.manager.folder_commands();
        assert_eq!(folders.iter().find(|(folder, _)| *folder == world.a()).map(|(_, commands)| names(commands)), Some(vec!["pr", "compact"]));
        assert_eq!(names(&server.manager.commands()), ["compact"], "the commands of no folder come from the home folder");
        assert_eq!(server.manager.models().iter().map(|model| model.value.clone()).collect::<Vec<_>>(), ["default"]);
        assert!(server.messages().iter().any(|message| matches!(message, OwnMessage::FolderCommands { cwd, .. } if *cwd == world.a())));
        assert!(probed.borrow().contains(&world.a()));
        server.manager.shutdown().await;
    })
    .await;
}

fn described() -> SlashCommand {
    SlashCommand { name: "pr".into(), description: Some("é".repeat(300)), argument_hint: None, aliases: None }
}

/// Without a probe the commands are those a session's process lists, with the descriptions it adds, cut to their length.
#[tokio::test(start_paused = true)]
async fn lists_the_commands_of_a_session_without_a_probe() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        let mut line = init(&id);
        line["slash_commands"] = json!(["pr", "compact"]);
        server.process(0).emit(line);
        assert_eq!(names(&server.manager.commands()), ["pr", "compact"]);
        server.manager.set_command_details(vec![described()]);
        assert_eq!(server.manager.commands()[0].description.as_deref().map(|words| words.chars().count()), Some(200));
        let told = server.messages().iter().filter(|message| matches!(message, OwnMessage::Commands { .. })).count();
        server.manager.set_command_details(vec![described()]);
        assert_eq!(server.messages().iter().filter(|message| matches!(message, OwnMessage::Commands { .. })).count(), told, "nothing new, nothing told");
        server.manager.shutdown().await;
    })
    .await;
}

/// A probe that fails is logged and can be asked again.
#[tokio::test(start_paused = true)]
async fn asks_a_folder_again_after_a_probe_that_failed() {
    local(async {
        let world = World::new();
        let server = world.server();
        let asked: Rc<RefCell<u32>> = Rc::default();
        let count = asked.clone();
        *server.deps.probe.borrow_mut() = Some(Rc::new(move |_, _| {
            *count.borrow_mut() += 1;
            Box::pin(async { Err("claude went away".to_owned()) })
        }));
        server.manager.probe_folder(&world.a(), false);
        server.manager.probe_folder(&world.a(), false);
        wait(1).await;
        assert_eq!(*asked.borrow(), 1, "one at a time per folder");
        server.manager.probe_folder(&world.a(), false);
        wait(1).await;
        assert_eq!(*asked.borrow(), 2);
        assert!(server.deps.logged.borrow().iter().any(|line| line.contains("claude went away")));
        server.manager.shutdown().await;
    })
    .await;
}

fn conversation(world: &World, id: &str, lines: &[Value]) {
    let file = project_folder(&world.a(), &world.path("home")).join(format!("{id}.jsonl"));
    let text = lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

async fn listed(server: &Server, folder: &str, query: Option<&str>) -> Vec<shared::types::Conversation> {
    server.manager.conversations(folder, query, false, Arc::new(AtomicBool::new(false))).await.expect("the folder is allowed")
}

/// goes on with it under its own id, shows its last exchanges, and lists only the conversations not open yet
#[tokio::test(start_paused = true)]
async fn goes_on_with_a_conversation_under_its_own_id() {
    local(async {
        let world = World::new();
        let id = "0552561c-ed98-44d9-97f9-e8b3abc2bf14";
        conversation(
            &world,
            id,
            &[
                json!({ "type": "user", "message": { "content": "Où on en est ?" } }),
                json!({ "type": "ai-title", "aiTitle": "Suivi du projet" }),
                json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "On en est au paywall." }] } }),
            ],
        );
        let server = world.server();
        server.init().await;
        assert_eq!(listed(&server, &world.a(), None).await.iter().map(|each| each.title.clone()).collect::<Vec<_>>(), ["Suivi du projet"]);
        let session = server.create(json!({ "cwd": world.a(), "resumeId": id, "text": "On continue" })).await;
        assert_eq!(session.id, id);
        assert!(server.process(0).launch.resume);
        assert!(listed(&server, &world.a(), None).await.is_empty());
        let again = server.try_create(json!({ "cwd": world.a(), "resumeId": id }), Started::default()).await.unwrap_err();
        assert!(again.contains("déjà ouverte"), "{again}");
        assert!(server.manager.conversations(&world.text("home"), None, false, Arc::default()).await.is_err(), "outside the roots");
        server.manager.shutdown().await;
    })
    .await;
}

/// brings a switched off session back with its whole thread and its name, while it is free
#[tokio::test(start_paused = true)]
async fn brings_a_switched_off_session_back() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "name": "Zard", "text": "Fais la story" })).await.id;
        server.manager.set_tags(&id, &["PROJ-1576".to_owned()], false).unwrap();
        server.manager.forget(&id, None).await.unwrap();
        assert!(world.path(&format!("data/logs/off/{id}.jsonl")).exists());
        conversation(&world, &id, &[json!({ "type": "custom-title", "customTitle": "Zard" }), json!({ "type": "user", "message": { "content": "Fais la story" } })]);
        assert_eq!(listed(&server, &world.a(), None).await[0].name.as_deref(), Some("Zard"));
        let found = listed(&server, &world.a(), Some("proj-1576")).await;
        assert_eq!(
            found.iter().map(|each| (each.id.clone(), each.tags.clone())).collect::<Vec<_>>(),
            [(id.clone(), Some(vec!["PROJ-1576".to_owned()]))],
            "found by the tag its session had"
        );
        server.create(json!({ "cwd": world.a(), "resumeId": id, "text": "Et en anglais ?" })).await;
        assert_eq!(server.find(&id).name, "Zard");
        assert_eq!(server.find(&id).tags, Some(vec!["PROJ-1576".to_owned()]));
        assert_eq!(server.process(1).last_sent(), "Et en anglais ?");
        assert!(server.manager.log_since(&id, 0.0).events.iter().any(|logged| matches!(&logged.ev, shared::types::OfficeEvent::Start { text, .. } if text == "Fais la story")));
        assert!(!world.path(&format!("data/logs/off/{id}.jsonl")).exists());
        server.manager.shutdown().await;
    })
    .await;
}

/// lists a conversation whose Desktop session is archived as archived, and only that one
/// Its source branch is read too, and a called off search is listed as one.
#[tokio::test(start_paused = true)]
async fn marks_what_claude_desktop_archived() {
    local(async {
        let world = World::new();
        let id = "0552561c-ed98-44d9-97f9-e8b3abc2bf15";
        conversation(&world, id, &[json!({ "type": "user", "message": { "content": "zebra" } })]);
        let other = "0552561c-ed98-44d9-97f9-e8b3abc2bf16";
        conversation(&world, other, &[json!({ "type": "user", "message": { "content": "gnu" } })]);
        let records = crate::sessions::manager::tools::desktop::desktop_data_folder(&world.path("home")).join("claude-code-sessions/acc/org");
        std::fs::create_dir_all(&records).unwrap();
        std::fs::write(records.join("local_1.json"), json!({ "cliSessionId": id, "isArchived": true, "sourceBranch": "develop" }).to_string()).unwrap();
        std::fs::write(records.join("local_2.json"), "not json").unwrap();
        let server = world.server();
        server.init().await;
        let found = listed(&server, &world.a(), None).await;
        let archived = |id: &str| found.iter().find(|each| each.id == id).expect("listed").archived;
        assert_eq!((archived(id), archived(other)), (Some(true), None));
        assert_eq!(server.manager.desktop_source_branch(id).await, "develop");
        assert_eq!(server.manager.desktop_source_branch("another").await, "");
        assert!(server.manager.conversations(&world.a(), Some("zebra"), false, Arc::new(AtomicBool::new(true))).await.is_err());
        server.manager.shutdown().await;
    })
    .await;
}

/// Searches every thread for the words typed, newest first.
#[tokio::test(start_paused = true)]
async fn searches_every_thread() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "Le café est prêt" })).await.id;
        let hits = server.manager.search("CAFE");
        assert_eq!(hits.iter().map(|hit| hit.session_id.clone()).collect::<Vec<_>>(), [id]);
        assert!(server.manager.search("thé vert").is_empty());
        server.manager.shutdown().await;
    })
    .await;
}

/// Lists the project folders, and what a session changed in them.
#[tokio::test(start_paused = true)]
async fn lists_folders_and_the_changes_of_a_session() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let folders = server.manager.directories().await;
        assert!(folders.contains(&world.a()), "{folders:?}");
        let id = server.create(json!({ "cwd": world.a() })).await.id;
        let changes = server.manager.changes(&id).await.unwrap();
        assert!(changes.files.is_empty());
        assert!(server.manager.changes("gone").await.is_err());
        server.manager.shutdown().await;
    })
    .await;
}

fn git(folder: &std::path::Path, args: &[&str]) {
    let status = Command::new("git").args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(folder).output().expect("git runs");
    assert!(status.status.success(), "git {args:?}");
}

/// Waits for what another thread does (git), without a fixed sleep: the paused clock only moves when nothing runs.
async fn until(mut done: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !done() {
        assert!(std::time::Instant::now() < deadline, "condition not met in time");
        tokio::task::spawn_blocking(|| std::thread::sleep(std::time::Duration::from_millis(5))).await.unwrap();
    }
}

/// reads what git says its folder holds after a turn, and forgets it once all is committed
#[tokio::test]
async fn reads_what_git_says_after_a_turn() {
    local(async {
        let world = World::new();
        let folder = world.path("root/project-git");
        std::fs::create_dir_all(&folder).unwrap();
        git(&folder, &["init", "-q", "-b", "main"]);
        std::fs::write(folder.join("notes.md"), "draft\n").unwrap();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": folder.to_string_lossy(), "text": "hi" })).await.id;
        server.turn(0, &id);
        until(|| server.find(&id).git.is_some()).await;
        let expected = GitPending { dirty: Num(1.0), unpushed: Num(0.0), no_upstream: false, branch: "main".into() };
        assert_eq!(server.find(&id).git, Some(expected));
        git(&folder, &["add", "."]);
        git(&folder, &["commit", "-q", "-m", "notes"]);
        git(&folder, &["branch", "-q", "keep"]);
        server.send(&id, "again");
        server.turn(0, &id);
        until(|| server.find(&id).git.is_none()).await;
        server.manager.shutdown().await;
    })
    .await;
}

/// keeps what the latest read of git says when an older one ends after it
#[tokio::test(start_paused = true)]
async fn keeps_the_latest_read_of_git() {
    local(async {
        let world = World::new();
        let server = world.server();
        let reads: Rc<RefCell<Vec<oneshot::Sender<Option<GitPending>>>>> = Rc::default();
        let waiting = reads.clone();
        *server.deps.git.borrow_mut() = Some(Rc::new(move |_| {
            let (answer, answered) = oneshot::channel();
            waiting.borrow_mut().push(answer);
            Box::pin(async move { answered.await.unwrap_or_default() })
        }));
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        server.turn(0, &id);
        wait(1).await;
        server.send(&id, "again");
        server.turn(0, &id);
        wait(1).await;
        let mut reads = reads.borrow_mut().drain(..).collect::<Vec<_>>();
        assert_eq!(reads.len(), 2);
        reads.pop().unwrap().send(None).unwrap();
        reads.pop().unwrap().send(Some(GitPending { dirty: Num(1.0), unpushed: Num(0.0), no_upstream: false, branch: "main".into() })).unwrap();
        wait(1).await;
        assert_eq!(server.find(&id).git, None);
        server.manager.shutdown().await;
    })
    .await;
}

/// reads at the start the folders open then: a session made before the read runs is not one of them
#[tokio::test(start_paused = true)]
async fn reads_at_the_start_only_the_folders_open_then() {
    local(async {
        let world = World::new();
        let server = world.server();
        let read: Rc<RefCell<u32>> = Rc::default();
        let count = read.clone();
        *server.deps.git.borrow_mut() = Some(Rc::new(move |_| {
            *count.borrow_mut() += 1;
            Box::pin(async { None })
        }));
        server.init().await;
        let start = server.manager.refresh_open_git();
        server.create(json!({ "cwd": world.a(), "text": "hi" })).await;
        start.await;
        assert_eq!(*read.borrow(), 0);
        server.manager.shutdown().await;
    })
    .await;
}

/// never reads git in a folder that was not trusted
#[tokio::test(start_paused = true)]
async fn never_reads_git_in_an_untrusted_folder() {
    local(async {
        let world = World::new();
        world.write("root/project-hooks/.claude/settings.json", r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo hi"}]}]}}"#);
        let server = world.server();
        let read: Rc<RefCell<Vec<std::path::PathBuf>>> = Rc::default();
        let seen = read.clone();
        *server.deps.git.borrow_mut() = Some(Rc::new(move |cwd| {
            seen.borrow_mut().push(cwd);
            Box::pin(async { None })
        }));
        server.init().await;
        let id = server.create(json!({ "cwd": world.text("root/project-hooks"), "text": "hi", "trust": "restricted" })).await.id;
        server.turn(0, &id);
        wait(100).await;
        server.manager.refresh_open_git().await;
        assert!(read.borrow().is_empty());
        server.manager.shutdown().await;
    })
    .await;
}
