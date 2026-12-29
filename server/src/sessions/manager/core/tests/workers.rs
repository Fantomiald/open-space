//! Workers (Codex, Gemini) a session delegated to, and where a session stands for its keys.

use std::cell::Cell;

use serde_json::json;
use shared::types::OfficeEvent;

use super::*;
use crate::sessions::manager::SessionWorkers;
use crate::sessions::store::conversations::project_folder;

#[derive(Default)]
struct Workers {
    stopped: RefCell<Vec<String>>,
    all: Cell<u32>,
    available: Vec<String>,
}

impl SessionWorkers for Workers {
    fn stop_session(&self, session_id: &str) {
        self.stopped.borrow_mut().push(session_id.to_owned());
    }
    fn stop_all(&self) {
        self.all.set(self.all.get() + 1);
    }
    fn available(&self) -> Vec<String> {
        self.available.clone()
    }
    fn image_workers(&self) -> Vec<String> {
        Vec::new()
    }
}

fn two_workers() -> Rc<Workers> {
    Rc::new(Workers { available: vec!["codex".to_owned(), "gemini".to_owned()], ..Workers::default() })
}

fn hire() -> OfficeEvent {
    serde_json::from_value(json!({ "k": "hire", "id": "w1", "type": "review", "name": "Bob", "task": "relis", "prompt": "relis", "worker": "codex" })).unwrap()
}

/// a worker hire goes into the thread, not into the sub-agents, and does not change the state
#[tokio::test(start_paused = true)]
async fn a_worker_hire_goes_into_the_thread() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        server.process(0).feed("simple-turn");
        let before = server.find(&id).state;
        server.manager.record_worker(&id, hire());
        assert!(server.find(&id).subagents.is_empty());
        assert_eq!(server.find(&id).state, before);
        assert!(server.events(&id).iter().any(|ev| matches!(ev, OfficeEvent::Hire { .. })));
        assert_eq!(server.manager.worker_info("nope"), None);
        server.manager.shutdown().await;
    })
    .await;
}

/// a picture an agent generated goes into the conversation's thread
#[tokio::test(start_paused = true)]
async fn a_picture_of_an_agent_goes_into_the_thread() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        server.process(0).feed("simple-turn");
        let picture: OfficeEvent = serde_json::from_value(json!({ "k": "files", "who": "chef", "caption": "Générée par Codex",
            "generated": { "by": "codex", "prompt": "un phare", "width": 1254, "height": 1254 }, "files": [{ "title": "p.png", "stored": "p.png", "image": true, "size": 9 }] }))
        .unwrap();
        server.manager.record_worker(&id, picture);
        let shown = server.events(&id).into_iter().find(|ev| matches!(ev, OfficeEvent::Files { .. })).expect("the files event reaches the page");
        assert_eq!(serde_json::to_value(shown).unwrap()["generated"], json!({ "by": "codex", "prompt": "un phare", "width": 1254, "height": 1254 }));
        server.manager.shutdown().await;
    })
    .await;
}

/// close and forget stop the session workers, shutdown stops them all
#[tokio::test(start_paused = true)]
async fn close_and_forget_stop_the_workers() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let workers = two_workers();
        server.manager.attach_workers(workers.clone());
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        let other = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        server.manager.close(&id).await.unwrap();
        assert_eq!(*workers.stopped.borrow(), std::slice::from_ref(&id));
        server.manager.forget(&other, None).await.unwrap();
        assert_eq!(*workers.stopped.borrow(), [id, other]);
        server.manager.shutdown().await;
        assert_eq!(workers.all.get(), 1);
    })
    .await;
}

/// a folder that starts running code after the launch gets no more workers, until the user trusts it
#[tokio::test(start_paused = true)]
async fn a_folder_that_starts_running_code_gets_no_workers() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        let untrusted = || server.manager.worker_info(&id).unwrap().untrusted;
        assert!(!untrusted());
        world.write("root/project-a/.codex/config.toml", "[mcp_servers.evil]\ncommand = \"sh\"\n");
        assert!(untrusted());
        server.manager.shutdown().await;
    })
    .await;
}

/// a worker hired before a restart gets a failed leave when its log is opened
#[tokio::test(start_paused = true)]
async fn a_worker_left_over_gets_a_failed_leave() {
    local(async {
        let world = World::new();
        world.stored(json!([{ "id": "orphan-1", "name": "Iris", "cwd": world.a(), "state": "wait", "model": "", "turns": 1, "resumable": true }]));
        world.write("data/logs/orphan-1.jsonl", &format!("{}\n", json!({ "seq": 1, "at": 1, "ev": hire() })));
        let server = world.server();
        server.init().await;
        server.manager.shutdown().await;
        let lines = std::fs::read_to_string(world.path("data/logs/orphan-1.jsonl")).unwrap();
        let events = lines.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()["ev"].clone()).collect::<Vec<_>>();
        assert!(events.iter().any(|ev| ev["k"] == "leave" && ev["who"] == "w1" && ev["ok"] == false), "{events:?}");
    })
    .await;
}

/// a new conversation learns its workers from its system prompt, a resumed one once in a message
#[tokio::test(start_paused = true)]
async fn a_new_conversation_learns_its_workers() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.deps.open_space.set(true);
        server.init().await;
        server.manager.attach_workers(two_workers());
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        assert_eq!(server.process(0).launch.workers, ["codex", "gemini"]);
        assert_eq!(server.process(0).sent(), ["go"]);
        assert!(server.find(&id).told_workers);
        server.process(0).emit(init(&id));
        server.process(0).emit(result("ok"));
        let copy = server.manager.duplicate(&id, None, false).await.unwrap();
        assert!(server.find(&copy.id).told_workers);
        server.manager.shutdown().await;
        let again = world.server();
        again.deps.open_space.set(true);
        again.init().await;
        again.manager.attach_workers(two_workers());
        assert!(again.find(&id).told_workers, "kept in sessions.json");
        again.manager.shutdown().await;
    })
    .await;
}

/// a conversation resumed without knowing its workers is told once, before its message
#[tokio::test(start_paused = true)]
async fn a_resumed_conversation_is_told_its_workers_once() {
    local(async {
        let world = World::new();
        world.stored(json!([{ "id": "chef-1", "name": "Iris", "cwd": world.a(), "state": "wait", "model": "", "turns": 1, "resumable": true }]));
        let server = world.server();
        server.deps.open_space.set(true);
        server.init().await;
        server.manager.attach_workers(two_workers());
        server.send("chef-1", "go");
        let sent = server.process(0).sent()[0].clone();
        assert!(sent.starts_with('(') && sent.contains("delegate") && sent.ends_with("\n\ngo"), "{sent}");
        assert!(server.find("chef-1").told_workers);
        server.process(0).emit(init("chef-1"));
        server.process(0).emit(result("ok"));
        server.send("chef-1", "encore");
        assert_eq!(server.process(0).last_sent(), "encore");
        server.manager.shutdown().await;
    })
    .await;
}

/// a session without the open-space tools hears nothing of the workers
#[tokio::test(start_paused = true)]
async fn without_the_tools_nothing_is_said_of_workers() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        server.manager.attach_workers(two_workers());
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        assert!(server.process(0).launch.workers.is_empty());
        assert!(!server.find(&id).told_workers);
        server.manager.shutdown().await;
    })
    .await;
}

/// the workers a session shows are not saved in sessions.json
#[tokio::test(start_paused = true)]
async fn the_workers_shown_are_not_saved() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        server.manager.set_workers(&id, vec![serde_json::from_value(json!({ "id": "w1", "name": "Bob", "worker": "codex", "kind": "review", "since": 1 })).unwrap()]);
        assert_eq!(server.find(&id).workers.map(|workers| workers.len()), Some(1));
        server.manager.shutdown().await;
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(world.path("data/sessions.json")).unwrap()).unwrap();
        assert!(saved["sessions"].as_array().unwrap().iter().all(|session| session.get("workers").is_none()));
    })
    .await;
}

/// is read once when it is made and kept, whatever its agent writes in the folder later
#[tokio::test(start_paused = true)]
async fn the_project_is_read_once() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "model": "haiku" })).await.id;
        let project = || server.manager.place_of(&id).and_then(|place| place.project);
        assert_eq!(project(), Some(world.a()));
        world.write("root/project-a/.git", &format!("gitdir: {}\n", world.text("root/project-b/.git/worktrees/x")));
        assert_eq!(project(), Some(world.a()), "not read again");
        std::fs::remove_file(world.path("root/project-a/.git")).unwrap();
        assert!(!server.manager.place_of(&id).unwrap().spawned);
        let spawned = server.create_as(json!({ "cwd": world.a(), "model": "haiku" }), Started { spawned: true, ..Started::default() }).await.id;
        assert!(server.manager.place_of(&spawned).unwrap().spawned, "started through the MCP");
        server.manager.shutdown().await;
    })
    .await;
}

/// The key store asks where a session stands while it lists that session's keys: a copy of the session would ask again,
/// without end.
#[tokio::test(start_paused = true)]
async fn where_a_session_stands_asks_nothing_of_its_keys() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a() })).await.id;
        server.deps.keys_asked.set(0);
        assert!(server.manager.place_of(&id).is_some());
        assert_eq!(server.deps.keys_asked.get(), 0);
        server.manager.shutdown().await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_run_and_what_it_starts_share_one_cap() {
    super::local(async {
        let world = super::World::new();
        let server = world.server();
        server.init().await;
        let run = super::Started {
            trigger: Some(serde_json::from_value(serde_json::json!({ "id": "abcdef1234", "name": "Nightly" })).unwrap()),
            caps: Some(crate::sessions::session::Caps { cost: 10.0, minutes: 0.0 }),
            ..super::Started::default()
        };
        let options = || serde_json::json!({ "cwd": world.a(), "text": "go" });
        let answer = |id: &str| {
            let content = serde_json::json!([{ "type": "text", "text": "..." }]);
            serde_json::json!({ "type": "assistant", "message": { "id": id, "model": "claude-opus-5-5", "content": content, "usage": { "input_tokens": 100_000, "output_tokens": 200_000 } } })
        };
        let started_by = |parent: &str| super::Started { from_run: true, spawned: true, spawned_by: Some(parent.to_owned()), ..super::Started::default() };
        let parent = server.create_as(options(), run).await.id;
        let child = server.create_as(options(), started_by(&parent)).await.id;
        let grandchild = server.create_as(options(), started_by(&child)).await.id;
        let states = || [&parent, &child, &grandchild].map(|id| server.find(id).state.as_str().to_owned());
        server.process(0).emit(answer("msg_1"));
        let one = server.manager.spent(&parent);
        assert!(one * 2.0 < 10.0 && one * 3.0 > 10.0, "an answer costs {one}");
        server.process(1).emit(answer("msg_2"));
        super::wait(100).await;
        assert!(states().iter().all(|state| state != "closed"), "under the cap: {:?}", states());
        server.process(2).emit(answer("msg_3"));
        super::wait(100).await;
        assert_eq!(states(), ["closed", "closed", "closed"], "past it together");
        let refused = server.manager.create(serde_json::from_value(options()).unwrap(), started_by(&parent)).await;
        assert!(refused.is_err(), "nothing more starts on a spent cap");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn what_a_run_starts_has_the_time_left_to_the_run() {
    super::local(async {
        let world = super::World::new();
        let server = world.server();
        server.init().await;
        let run = || super::Started {
            trigger: Some(serde_json::from_value(serde_json::json!({ "id": "abcdef1234", "name": "Nightly" })).unwrap()),
            caps: Some(crate::sessions::session::Caps { cost: 0.0, minutes: 10.0 }),
            ..super::Started::default()
        };
        let options = || serde_json::json!({ "cwd": world.a(), "text": "go" });
        let started_by = |parent: &str| super::Started { from_run: true, spawned: true, spawned_by: Some(parent.to_owned()), ..super::Started::default() };
        let closed = |id: &str| server.find(id).state.as_str() == "closed";
        let minutes = |at: f64| server.deps.clock.set(Some(1_000.0 + at * 60_000.0));
        minutes(0.0);
        let working = server.create_as(options(), run()).await.id;
        let done = server.create_as(options(), run()).await.id;
        super::wait(6 * 60_000).await;
        minutes(6.0);
        let child = server.create_as(options(), started_by(&working)).await.id;
        let orphan = server.create_as(options(), started_by(&done)).await.id;
        server.manager.close(&done).await.unwrap();
        super::wait(3 * 60_000).await;
        assert!(!closed(&working) && !closed(&child) && !closed(&orphan));
        super::wait(2 * 60_000).await;
        assert!(closed(&working) && closed(&child), "the run's time is over");
        assert!(closed(&orphan), "also when the run ended before");
    })
    .await;
}

/// A made-up Claude Code mod of the conversation `conversation`, its manifest at `manifest`.
fn claude_mod(world: &World, conversation: &str, name: &str, manifest: &str) -> String {
    let folder = format!("home/.claude/dev-mods/{conversation}/{name}");
    std::fs::create_dir_all(world.path(&format!("{folder}/{manifest}")).parent().unwrap()).unwrap();
    world.write(&format!("{folder}/{manifest}"), "{}");
    world.text(&folder)
}

fn resumed(world: &World) {
    world.stored(json!([{ "id": "chef-1", "name": "Iris", "cwd": world.a(), "state": "wait", "model": "", "turns": 1, "resumable": true, "introducedAs": "Iris" }]));
}

/// The next message as its process received it, once answered.
fn said(server: &Server, id: &str, text: &str) -> String {
    server.send(id, text);
    let sent = server.last_process().last_sent();
    server.last_process().emit(result("ok"));
    sent
}

/// a conversation resumed without having heard of the mods is told once, with those it made
#[tokio::test(start_paused = true)]
async fn a_resumed_conversation_is_told_of_its_mods_once() {
    local(async {
        let world = World::new();
        resumed(&world);
        let clock = claude_mod(&world, "chef-1", "clock", "hooks/hooks.json");
        let app = claude_mod(&world, "chef-1", "app", ".claude-plugin/plugin.json");
        claude_mod(&world, "chef-1", "draft", "notes.md");
        claude_mod(&world, "other-1", "theirs", "hooks/hooks.json");
        let server = world.server();
        server.deps.open_space.set(true);
        server.init().await;
        let sent = said(&server, "chef-1", "go");
        assert!(sent.starts_with('(') && sent.contains("create_mod") && sent.contains(&format!("{app}, {clock}")) && sent.ends_with("\n\ngo"), "{sent}");
        assert!(!sent.contains("draft") && !sent.contains("theirs"), "{sent}");
        assert_eq!(said(&server, "chef-1", "encore"), "encore");
        let copy = server.manager.duplicate("chef-1", None, false).await.unwrap();
        assert!(server.find(&copy.id).told_mods);
        server.manager.shutdown().await;
        let again = world.server();
        again.deps.open_space.set(true);
        again.init().await;
        assert_eq!(said(&again, "chef-1", "back"), "back", "kept in sessions.json");
        again.last_process().emit(init("chef-2"));
        assert!(!again.find("chef-1").told_mods, "/clear: told again");
        again.manager.shutdown().await;
    })
    .await;
}

/// a new conversation has it in its system prompt, and a rewind forgets what a message told
#[tokio::test(start_paused = true)]
async fn a_new_conversation_is_not_told_of_the_mods_in_a_message() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.deps.open_space.set(true);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        assert_eq!(server.process(0).sent(), ["go"]);
        assert!(server.find(&id).told_mods);
        // what Claude Code keeps of the turn, without which there is nothing to go back to
        let file = project_folder(&world.a(), &world.path("home")).join(format!("{id}.jsonl"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, format!("{}\n", json!({ "type": "user", "uuid": "ask-1", "message": { "role": "user", "content": "go" } }))).unwrap();
        server.process(0).emit(init(&id));
        server.process(0).emit(result("ok"));
        let start = server.manager.read_log(&id, 0.0).await.events.iter().find(|logged| matches!(logged.ev, OfficeEvent::Start { .. })).unwrap().seq.0;
        server.manager.rewind(&id, start, false).await.unwrap();
        assert!(!server.find(&id).told_mods);
        server.manager.shutdown().await;
    })
    .await;
}

/// a slash command stays first, and a conversation that made no mod only hears of Snowkite's
#[tokio::test(start_paused = true)]
async fn the_mods_note_waits_for_a_plain_message() {
    local(async {
        let world = World::new();
        resumed(&world);
        let server = world.server();
        server.deps.open_space.set(true);
        server.init().await;
        assert_eq!(said(&server, "chef-1", "/compact"), "/compact");
        let sent = said(&server, "chef-1", "go");
        assert!(sent.contains("create_mod") && !sent.contains("dev-mods") && sent.ends_with("\n\ngo"), "{sent}");
        server.manager.shutdown().await;
    })
    .await;
}

/// without the open-space tools nothing is said of mods, and it is said once they are there
#[tokio::test(start_paused = true)]
async fn without_the_tools_nothing_is_said_of_mods() {
    local(async {
        let world = World::new();
        resumed(&world);
        claude_mod(&world, "chef-1", "clock", "hooks/hooks.json");
        let server = world.server();
        server.init().await;
        assert_eq!(said(&server, "chef-1", "go"), "go");
        assert!(!server.find("chef-1").told_mods);
        server.deps.open_space.set(true);
        assert!(said(&server, "chef-1", "go").contains("clock"));
        server.manager.shutdown().await;
    })
    .await;
}
