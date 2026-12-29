//! What is kept across restarts: sessions.json, the logs, and what is closed for good.

use serde_json::json;
use shared::types::{ImageUpload, OwnMessage};

use super::*;
use crate::i18n::st;
use crate::sessions::store::conversations::project_folder;

fn queued(server: &Server, id: &str) -> Vec<(String, Option<f64>)> {
    server.find(id).queued.unwrap_or_default().into_iter().map(|message| (message.text, message.images.map(|images| images.0))).collect()
}

fn file_of(world: &World, name: &str) -> String {
    std::fs::read_to_string(world.path(name)).unwrap()
}

fn stored(world: &World, id: &str) -> Value {
    let saved: Value = serde_json::from_str(&file_of(world, "data/sessions.json")).unwrap();
    saved["sessions"].as_array().unwrap().iter().find(|session| session["id"] == id).expect("it is saved").clone()
}

/// keeps an external agent's quiet report quiet in the queue, across a restart
#[tokio::test(start_paused = true)]
async fn keeps_a_quiet_report_quiet() {
    local(async {
        let world = World::new();
        let first = world.server();
        first.init().await;
        let id = first.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        first.manager.send(&id, "Rapport de Codex (image): fait", Vec::new(), Vec::new(), true).unwrap();
        let quiet = |server: &Server| server.find(&id).queued.and_then(|queued| queued.first().map(|message| message.quiet));
        assert_eq!(quiet(&first), Some(true), "queued while the turn runs");
        first.manager.shutdown().await;
        let second = world.server();
        second.init().await;
        assert_eq!(quiet(&second), Some(true));
        second.manager.shutdown().await;
    })
    .await;
}

/// never names a session after an external agent's quiet report
#[tokio::test(start_paused = true)]
async fn never_names_a_session_after_a_quiet_report() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "/logo" })).await.id;
        server.process(0).feed("simple-turn");
        server.manager.send(&id, "Rapport de Codex (image): un phare rouge", Vec::new(), Vec::new(), true).unwrap();
        assert_eq!(server.find(&id).title, None);
        server.manager.shutdown().await;
    })
    .await;
}

/// keeps the single tag a session was saved with by an older version
#[tokio::test(start_paused = true)]
async fn keeps_the_single_tag_of_an_older_version() {
    local(async {
        let world = World::new();
        world.stored(json!([{ "id": "old-1", "name": "Iris", "cwd": world.a(), "state": "wait", "tag": "urgent" }]));
        let server = world.server();
        server.init().await;
        assert_eq!(server.find("old-1").tags, Some(vec!["urgent".to_owned()]));
        server.manager.shutdown().await;
    })
    .await;
}

/// a restart keeps the pictures of the queued messages; those no longer there are told, a message left with nothing is dropped
#[tokio::test(start_paused = true)]
async fn a_restart_keeps_the_queued_attachments_still_there() {
    local(async {
        let world = World::new();
        let first = world.server();
        first.init().await;
        let id = first.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        let image = ImageUpload { media_type: shared::types::ImageType::from("image/png"), data: "YSBwaWN0dXJl".to_owned() };
        first.manager.send(&id, "", vec![image.clone()], Vec::new(), false).unwrap();
        first.manager.send(&id, "regarde ça", vec![image], Vec::new(), false).unwrap();
        assert_eq!(queued(&first, &id), [(String::new(), Some(1.0)), ("regarde ça".to_owned(), Some(1.0))]);
        first.manager.shutdown().await;
        let second = world.server();
        second.init().await;
        assert_eq!(queued(&second, &id), [(String::new(), Some(1.0)), ("regarde ça".to_owned(), Some(1.0))]);
        second.manager.shutdown().await;
        std::fs::remove_dir_all(world.path("data/attachments")).unwrap();
        let third = world.server();
        third.init().await;
        assert_eq!(queued(&third, &id), [("regarde ça".to_owned(), None)]);
        assert!(third.notes(&id).contains(&(st().sessions.queued_attachments_lost)(2.0)), "{:?}", third.notes(&id));
        third.manager.shutdown().await;
    })
    .await;
}

/// restores names and logs after a restart
#[tokio::test(start_paused = true)]
async fn restores_names_and_logs() {
    local(async {
        let world = World::new();
        let first = world.server();
        first.init().await;
        let session = first.create(json!({ "cwd": world.a(), "text": "hi" })).await;
        first.process(0).feed("simple-turn");
        first.manager.shutdown().await;
        let second = world.server();
        second.init().await;
        assert_eq!(second.find(&session.id).name, session.name);
        assert_eq!(second.find(&session.id).turns.0, 1.0);
        assert!(second.manager.log_since(&session.id, 0.0).events.len() >= 5);
        second.manager.shutdown().await;
    })
    .await;
}

/// marks a session found in a running state in error (its process died with the server)
#[tokio::test(start_paused = true)]
async fn marks_a_running_session_in_error() {
    local(async {
        let world = World::new();
        let first = world.server();
        first.init().await;
        let id = first.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        first.process(0).feed_part("simple-turn", 0, Some(3));
        wait(6_000).await;
        // the debounced save wrote the "work" state; no shutdown() is a crash
        assert_eq!(stored(&world, &id)["state"], "work");
        let second = world.server();
        second.init().await;
        assert_eq!(second.find(&id).state.as_str(), "error");
        assert!(second.find(&id).resumable);
        let events = second.manager.read_log(&id, 0.0).await.events;
        assert!(matches!(events.last().unwrap().ev, shared::types::OfficeEvent::State { .. }));
        second.manager.shutdown().await;
        first.manager.shutdown().await;
    })
    .await;
}

/// serves the log after a sequence number and keeps numbering across restarts
#[tokio::test(start_paused = true)]
async fn serves_the_log_after_a_number() {
    local(async {
        let world = World::new();
        let first = world.server();
        first.init().await;
        let id = first.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        first.process(0).feed("simple-turn");
        let seqs = |server: &Server, after: f64| server.manager.log_since(&id, after).events.iter().map(|event| event.seq.0).collect::<Vec<_>>();
        let all = seqs(&first, 0.0);
        assert!(all.len() > 3);
        assert_eq!(all, (1..=all.len()).map(|seq| seq as f64).collect::<Vec<_>>());
        assert_eq!(seqs(&first, 3.0), all[3..]);
        assert!(!first.manager.log_since(&id, 3.0).truncated);
        first.manager.shutdown().await;
        let second = world.server();
        second.init().await;
        second.send(&id, "again");
        assert!(*seqs(&second, 0.0).last().unwrap() > all.len() as f64);
        second.manager.shutdown().await;
    })
    .await;
}

/// keeps a session’s provider, its agents’ conversations and what each has seen, and drops invalid ones
#[tokio::test(start_paused = true)]
async fn keeps_a_sessions_provider() {
    local(async {
        let world = World::new();
        let base = |id: &str, name: &str, rest: Value| {
            let mut session = json!({ "id": id, "name": name, "cwd": world.a(), "state": "wait", "model": "", "turns": 1, "resumable": true });
            session.as_object_mut().unwrap().extend(rest.as_object().unwrap().clone());
            session
        };
        let kept = base(
            "acp-1",
            "Iris",
            json!({ "provider": "codex", "providerConversations": { "codex": "01a27f99-418d-71d1", "gemini": "3b580ac2-86b4" },
            "providerSeen": { "claude": 4, "codex": 9 }, "providerModels": { "codex": "gpt-6.3-astra" }, "limitHandoff": true, "claudeBackAt": 1_800_000_000_000_u64 }),
        );
        let invalid = base(
            "acp-2",
            "Jade",
            json!({ "provider": "claude", "providerConversations": { "codex": 42, "other": "x" }, "providerSeen": { "claude": -1, "codex": "nine" },
            "providerModels": { "gemini": "--yolo" }, "limitHandoff": "yes", "claudeBackAt": -5 }),
        );
        world.stored(json!([kept, invalid]));
        let server = world.server();
        server.init().await;
        let told = |id: &str| {
            let session = serde_json::to_value(server.find(id)).unwrap();
            ["provider", "providerConversations", "providerSeen", "providerModels", "limitOrigin"].map(|key| session[key].clone())
        };
        assert_eq!(
            told("acp-1"),
            [
                json!("codex"),
                json!({ "codex": "01a27f99-418d-71d1", "gemini": "3b580ac2-86b4" }),
                json!({ "claude": 4, "codex": 9 }),
                json!({ "codex": "gpt-6.3-astra" }),
                json!({ "agent": "claude", "backAt": 1_800_000_000_000_u64 })
            ]
        );
        assert_eq!(told("acp-2"), [Value::Null, Value::Null, Value::Null, Value::Null, Value::Null]);
        server.manager.shutdown().await;
        assert_eq!(stored(&world, "acp-1")["provider"], "codex");
    })
    .await;
}

/// reads sessions saved by older versions (restricted, permissions, lastSeq fields) without keeping those fields
#[tokio::test(start_paused = true)]
async fn reads_sessions_of_older_versions() {
    local(async {
        let world = World::new();
        world.stored(json!([{ "id": "old-1", "name": "Iris", "cwd": world.a(), "state": "wait", "model": "", "restricted": true,
            "permissions": [{ "requestId": "x" }], "lastSeq": 99, "turns": 2, "resumable": true }]));
        let server = world.server();
        server.init().await;
        let loaded = server.find("old-1");
        assert_eq!((loaded.name.as_str(), loaded.permission_mode.as_str(), loaded.permissions.len(), loaded.last_seq.0), ("Iris", "manual", 0, 0.0));
        server.manager.shutdown().await;
        assert!(stored(&world, "old-1").get("restricted").is_none());
    })
    .await;
}

/// reads from disk how full the context of a session saved without it is, with the window of a session on the same model
#[tokio::test(start_paused = true)]
async fn reads_the_context_from_disk() {
    local(async {
        let world = World::new();
        let [known, unknown, other] = ["0552561c-ed98-44d9-97f9-e8b3abc2bf14", "2f0c8d3e-5b1a-4c7e-9d2f-6a8b0c1e3f57", "c0e9b38f-6acd-4694-a6dd-7a19abdba4f6"];
        let session = |id: &str, model: &str, context: Value| json!({ "id": id, "name": &id[..4], "cwd": world.a(), "state": "wait", "model": "", "activeModel": model, "turns": 1, "resumable": true, "context": context });
        world.stored(json!([
            session(known, "claude-opus-5-5", json!({ "used": 10, "max": 1_000_000 })), session(unknown, "claude-opus-5-5", Value::Null), session(other, "claude-haiku-5-5", Value::Null),
        ]));
        for (id, model) in [(unknown, "claude-opus-5-5"), (other, "claude-haiku-5-5")] {
            let line = json!({ "type": "assistant", "message": { "model": model, "usage": { "input_tokens": 5, "cache_read_input_tokens": 70_000, "output_tokens": 20 } } });
            let file = project_folder(&world.a(), &world.path("home")).join(format!("{id}.jsonl"));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, line.to_string()).unwrap();
        }
        let server = world.server();
        server.init().await;
        let context = |id: &str| server.find(id).context.map(|context| (context.used.0, context.max.0));
        for _ in 0..500 {
            if context(unknown).is_some() {
                break;
            }
            wait(10).await;
        }
        assert_eq!(context(unknown), Some((70_025.0, 1_000_000.0)));
        assert_eq!(context(other), None, "no window known for that model");
        assert_eq!(context(known), Some((10.0, 1_000_000.0)));
        server.manager.shutdown().await;
    })
    .await;
}

/// keeps the name of a session through a restart, whatever its next message says
#[tokio::test(start_paused = true)]
async fn keeps_the_name_through_a_restart() {
    local(async {
        let world = World::new();
        let session = |id: &str, rest: Value| {
            let mut session = json!({ "id": id, "cwd": world.a(), "state": "wait", "model": "", "turns": 3, "resumable": true });
            session.as_object_mut().unwrap().extend(rest.as_object().unwrap().clone());
            session
        };
        world.stored(json!([
            session("chosen", json!({ "name": "Release notes", "named": true })),
            session("untitled", json!({ "name": "Session 4" })),
            session("strayed", json!({ "name": "Dead code", "title": "Merci", "titleDraft": true })),
            session("titled", json!({ "name": "Session 5", "title": "Fix the login form" })),
        ]));
        let server = world.server();
        server.init().await;
        let ids = ["chosen", "untitled", "strayed", "titled"];
        for id in ids {
            server.send(id, "merci");
        }
        let shown = ids.map(|id| server.find(id)).map(|session| session.title.unwrap_or(session.name));
        assert_eq!(shown, ["Release notes", "Session 4", "Dead code", "Fix the login form"]);
        server.manager.shutdown().await;
    })
    .await;
}

/// moves an unreadable sessions.json aside instead of overwriting it
#[tokio::test(start_paused = true)]
async fn moves_an_unreadable_file_aside() {
    local(async {
        let world = World::new();
        world.write("data/sessions.json", "{not json");
        let server = world.server();
        server.init().await;
        assert!(server.manager.list().is_empty());
        let names: Vec<_> = std::fs::read_dir(world.path("data")).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(names.iter().any(|name| name.starts_with("sessions.json.corrupt-")), "{names:?}");
        assert!(!server.deps.logged.borrow().is_empty());
        server.manager.shutdown().await;
    })
    .await;
}

/// forget() closes a live session first, then removes it and sets its log aside
#[tokio::test(start_paused = true)]
async fn forget_closes_then_removes() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        server.process(0).feed("simple-turn");
        let conversation = server.find(&id).conversation_id.unwrap_or_else(|| id.clone());
        server.manager.forget(&id, None).await.unwrap();
        assert!(!server.process(0).alive.get());
        assert!(server.manager.list().is_empty());
        assert!(server.deps.messages.borrow().iter().any(|message| matches!(&message.message, OwnMessage::Forgotten { session_id } if *session_id == id)));
        let gone = server.manager.send(&id, "x", Vec::new(), Vec::new(), false).expect_err("gone");
        assert_eq!(gone, st().sessions.not_found);
        assert!(world.path(&format!("data/logs/off/{conversation}.jsonl")).exists(), "kept aside under its conversation");
        assert!(!world.path(&format!("data/logs/{id}.jsonl")).exists());
        server.manager.shutdown().await;
    })
    .await;
}

/// A session on a branch of its own, as saved.
fn isolated(world: &World) -> Value {
    json!({ "id": "branch-1", "name": "Iris", "cwd": world.a(), "state": "wait", "resumable": true,
        "worktree": { "branch": "work", "base": "main", "root": world.a(), "mainRoot": world.a(), "home": world.a() } })
}

#[tokio::test(start_paused = true)]
async fn a_session_whose_branch_cannot_be_put_away_stays() {
    local(async {
        let world = World::new();
        world.stored(json!([isolated(&world)]));
        let server = world.server();
        server.init().await;
        server.manager.forget("branch-1", None).await.expect_err("nothing is lost without a word");
        assert_eq!(server.manager.list().len(), 1);
        server.send("branch-1", "still there");
        assert!(server.process(0).last_sent().ends_with("still there"), "{:?}", server.process(0).sent());
        server.manager.shutdown().await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_stop_while_the_list_is_read_leaves_the_file_whole() {
    local(async {
        let world = World::new();
        let session = |id: usize| json!({ "id": format!("s-{id}"), "name": format!("Session {id}"), "cwd": world.a(), "state": "wait" });
        world.stored(json!((0..50).map(session).collect::<Vec<_>>()));
        let before = file_of(&world, "data/sessions.json");
        let server = world.server();
        let manager = server.manager.clone();
        let reading = tokio::task::spawn_local(async move { manager.init().await });
        while server.manager.list().is_empty() {
            tokio::task::yield_now().await;
        }
        assert!(server.manager.list().len() < 50, "the stop comes in the middle");
        server.manager.shutdown().await;
        assert_eq!(file_of(&world, "data/sessions.json"), before);
        reading.await.unwrap().unwrap();
        assert_eq!(file_of(&world, "data/sessions.json"), before, "nor after it");
        assert_eq!(server.processes(), 0, "nothing starts once stopped");
    })
    .await;
}

/// follows its agent’s answers from the message sent, keeps them across a restart, and sees the cache expired after
#[tokio::test(start_paused = true)]
async fn follows_the_prompt_cache() {
    local(async {
        let world = World::new();
        let start = 1_795_165_200_000.0; // 2026-11-20T09:00:00Z
        let first = world.server();
        first.deps.clock.set(Some(start));
        first.init().await;
        let id = first.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        first.deps.clock.set(Some(start + 3_000.0));
        first.process(0).feed("simple-turn");
        let cache = serde_json::to_value(first.find(&id).cache.expect("a cache")).unwrap();
        let requests: Vec<_> = cache["requests"].as_array().unwrap().iter().map(|request| (request["at"].as_f64(), request["write"].as_u64(), request["ttl"].clone())).collect();
        assert_eq!(requests, [(Some(start), Some(22_543), json!("1h"))]);
        first.manager.shutdown().await;
        let second = world.server();
        second.deps.clock.set(Some(start + 3_000.0));
        second.init().await;
        assert_eq!(serde_json::to_value(second.find(&id).cache).unwrap()["totals"]["requests"], 1, "kept in sessions.json");
        second.deps.clock.set(Some(start + 3_000.0 + 2.0 * 3_600_000.0));
        second.send(&id, "back");
        second.process(0).feed("simple-turn");
        assert_eq!(serde_json::to_value(second.find(&id).cache).unwrap()["requests"][1]["rebuild"], "idle", "two hours later, the hour-long cache is gone");
        second.manager.shutdown().await;
    })
    .await;
}

/// keeps an agent's conversation and a switch waiting through a restart, whatever characters its id has
#[tokio::test(start_paused = true)]
async fn keeps_an_agents_conversation_and_its_waiting_switch() {
    local(async {
        let world = World::new();
        world.stored(json!([{ "id": "agent-2", "name": "Iris", "cwd": world.a(), "state": "closed", "model": "", "turns": 1, "resumable": false,
            "provider": "opencode", "providerConversations": { "opencode": "ses.2026:abc/1" }, "pendingSwitch": { "to": "claude", "reason": "user" } }]));
        let server = world.server();
        server.init().await;
        let kept = stored_fields(&server, "agent-2");
        assert_eq!(kept, (Some("ses.2026:abc/1".to_owned()), Some("claude".to_owned()), Some("opencode".to_owned())));
        server.send("agent-2", "hello again");
        wait(1).await;
        assert_eq!(server.processes(), 1, "the switch waiting is done before its next message leaves");
        assert_eq!(server.find("agent-2").provider, None);
        server.manager.shutdown().await;
    })
    .await;
}

/// Its conversation on OpenCode, the agent it waits to move to, the agent it is on.
fn stored_fields(server: &Server, id: &str) -> (Option<String>, Option<String>, Option<String>) {
    let session = server.find(id);
    let conversation = session.provider_conversations.as_ref().and_then(|of| of.get("opencode").cloned());
    (conversation, session.pending_switch.map(|pending| pending.to), session.provider)
}
