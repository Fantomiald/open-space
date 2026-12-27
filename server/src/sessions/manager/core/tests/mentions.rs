//! Sessions named by "@", the break room, and what the user has seen.

use serde_json::json;
use shared::types::{OwnMessage, TeamTag};

use super::*;
use crate::i18n::st;

fn team(member: &str) -> TeamTag {
    serde_json::from_value(json!({ "runId": "run0000001", "teamId": "team000001", "name": "Ticket PROJ-1371", "member": member })).unwrap()
}

fn as_member(member: &str) -> Started {
    Started { team: Some(team(member)), ..Started::default() }
}

/// introduces a session named by "@" to Claude, and wakes it up from the break room to be reached
#[tokio::test(start_paused = true)]
async fn introduces_a_session_named_and_wakes_it() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let pl = server.create(json!({ "cwd": world.a(), "name": "PL", "text": "hi" })).await;
        server.process(0).feed("simple-turn");
        server.manager.rest(&pl.id).await.unwrap();
        assert!(!server.process(0).alive.get());
        server.create(json!({ "cwd": world.a(), "name": "Iris", "text": "va demander à @pl comment elle a fait" })).await;
        let asking = server.told("va demander");
        let sent = &asking.sent()[0];
        assert!(sent.starts_with("va demander à @pl comment elle a fait\n\n@PL: "), "{sent}");
        assert!(sent.contains("« PL »") && sent.contains("to: \"PL\""), "{sent}");
        assert_eq!(server.alive().iter().filter(|alive| **alive).count(), 2, "PL started again, waiting for the message");
        server.manager.shutdown().await;
    })
    .await;
}

/// at the limit, waking the session named never lets the process of the one naming it go
#[tokio::test(start_paused = true)]
async fn waking_never_takes_the_process_of_the_one_naming() {
    local(async {
        let world = World::new();
        let server = world.server_with(2);
        server.deps.clock.set(Some(1_000.0));
        server.init().await;
        let pl = server.create(json!({ "cwd": world.a(), "name": "PL", "text": "hi" })).await;
        server.process(0).feed("simple-turn");
        server.manager.rest(&pl.id).await.unwrap();
        let iris = server.create(json!({ "cwd": world.a(), "name": "Iris", "text": "hi" })).await;
        server.process(1).feed("simple-turn");
        server.deps.clock.set(Some(2_000.0));
        server.create(json!({ "cwd": world.a(), "name": "Bob", "text": "hi" })).await;
        server.process(2).feed("simple-turn");
        server.deps.clock.set(Some(3_000.0));
        server.send(&iris.id, "demande à @PL");
        assert!(server.process(1).alive.get(), "Iris keeps the process its message went to");
        assert!(server.process(1).last_sent().starts_with("demande à @PL\n\n@PL: "));
        assert_eq!(server.find(&iris.id).state.as_str(), "work");
        assert!(!server.process(2).alive.get(), "the other session waiting lets its process go instead");
        assert!(server.last_process().alive.get(), "PL woke up");
        server.manager.shutdown().await;
    })
    .await;
}

/// tells Claude a session named cannot be reached when no process is free to wake it
#[tokio::test(start_paused = true)]
async fn tells_a_session_named_cannot_be_reached() {
    local(async {
        let world = World::new();
        let server = world.server_with(2);
        server.init().await;
        let pl = server.create(json!({ "cwd": world.a(), "name": "PL", "text": "hi" })).await;
        server.process(0).feed("simple-turn");
        server.manager.rest(&pl.id).await.unwrap();
        let iris = server.create(json!({ "cwd": world.a(), "name": "Iris", "text": "hi" })).await;
        server.process(1).feed("simple-turn");
        server.create(json!({ "cwd": world.a(), "name": "Bob", "text": "busy" })).await;
        server.send(&iris.id, "demande à @PL");
        assert_eq!(server.processes(), 3, "PL stays asleep");
        assert_eq!(server.process(1).last_sent(), format!("demande à @PL\n\n{}", (st().prompt.mention_asleep)("PL", "PL")));
        server.manager.shutdown().await;
    })
    .await;
}

/// a launch is handed the tools of its account and starts without Claude Code's own they stand in for, but never in a folder not trusted
#[tokio::test(start_paused = true)]
async fn hands_a_launch_the_tools_connected() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.deps.tools.borrow_mut().push("linear".to_owned());
        server.init().await;
        let trusted = server.create(json!({ "cwd": world.a(), "name": "PL", "text": "hi" })).await;
        let launch = server.process(0).launch.clone();
        assert_eq!(launch.tools_mcp.as_deref(), Some(format!("{}: linear", trusted.id).as_str()));
        assert_eq!(launch.hidden_servers, ["own-linear"]);
        assert_eq!(*server.deps.runners.borrow(), [""]);
        world.write("root/project-b/.claude/settings.json", r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"true"}]}]}}"#);
        server.create(json!({ "cwd": world.text("root/project-b"), "name": "Bob", "text": "hi", "trust": "restricted" })).await;
        assert_eq!(server.process(1).launch.tools_mcp, None, "a restricted folder reaches no tool");
        server.manager.shutdown().await;
    })
    .await;
}

/// says how to reach a tool named by "@", and takes its name from a session only tagged so
#[tokio::test(start_paused = true)]
async fn introduces_a_tool_named_by_its_name() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.deps.tools.borrow_mut().push("Linear".to_owned());
        server.init().await;
        server.create(json!({ "cwd": world.a(), "name": "Iris", "text": "regarde @Linear" })).await;
        assert_eq!(server.process(0).last_sent(), format!("regarde @Linear\n\n{}", (st().prompt.mention_tool)("Linear", "Linear", true)));
        server.create(json!({ "cwd": world.a(), "name": "linear", "text": "hi" })).await;
        server.create(json!({ "cwd": world.a(), "name": "Bob", "text": "demande à @Linear" })).await;
        let sent = server.told("demande à").sent()[0].clone();
        assert!(!sent.contains("mcp__Linear__") && sent.contains("« linear »"), "the session called so keeps its name: {sent}");
        server.manager.shutdown().await;
    })
    .await;
}

/// never introduces the agent of another pipeline to one that names its own teammate
#[tokio::test(start_paused = true)]
async fn never_introduces_a_teammate_of_another_pipeline() {
    local(async {
        let world = World::new();
        let server = world.server();
        *server.deps.team_names.borrow_mut() = vec!["Lead".to_owned(), "QA".to_owned()];
        server.init().await;
        server.create(json!({ "cwd": world.a(), "name": "QA", "text": "hi" })).await;
        server.create_as(json!({ "cwd": world.a(), "name": "Dev", "text": "@QA à toi" }), as_member("m1")).await;
        assert_eq!(server.told("@QA").sent()[0], "@QA à toi");
        server.manager.shutdown().await;
    })
    .await;
}

/// sends a pipeline named by "@" to its lead, rather than to each of its agents tagged the same
#[tokio::test(start_paused = true)]
async fn sends_a_pipeline_named_to_its_lead() {
    local(async {
        let world = World::new();
        world.stored(json!([{ "id": "dev-1", "name": "Dev", "cwd": world.a(), "state": "wait", "tags": ["PROJ-1371"],
            "team": { "runId": "run0000001", "teamId": "team000001", "name": "Ticket PROJ-1371", "member": "m1" } }]));
        let server = world.server();
        server.init().await;
        let lead = server.create_as(json!({ "cwd": world.a(), "name": "Lead", "text": "hi" }), as_member("lead")).await.id;
        *server.deps.pipelines.borrow_mut() =
            vec![PipelineRun { id: "run0000001".to_owned(), name: "Ticket PROJ-1371".to_owned(), tags: vec!["PROJ-1371".to_owned()], lead_session_id: lead }];
        server.create(json!({ "cwd": world.a(), "name": "Iris", "text": "demande à @PROJ-1371 où il en est" })).await;
        let sent = server.told("demande").sent()[0].clone();
        assert!(sent.contains("\n\n@PROJ-1371: ") && sent.contains("« Lead »") && sent.contains("to: \"Lead\""), "{sent}");
        assert!(!sent.contains("« Dev »"), "{sent}");
        server.manager.shutdown().await;
    })
    .await;
}

/// puts a session to rest, releasing its process, and calls it back with a message
#[tokio::test(start_paused = true)]
async fn rests_and_calls_back_with_a_message() {
    local(async {
        let world = World::new();
        let first = world.server();
        first.init().await;
        let id = first.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        first.process(0).feed("simple-turn");
        first.manager.rest(&id).await.unwrap();
        assert!(!first.process(0).alive.get());
        assert_eq!(first.find(&id).resting, Some(true));
        first.manager.shutdown().await;
        let second = world.server();
        second.init().await;
        assert_eq!(second.find(&id).resting, Some(true), "still resting after a restart");
        second.send(&id, "back to work");
        assert_eq!(second.find(&id).resting, None);
        assert_eq!(second.process(0).sent(), ["back to work"]);
        second.manager.shutdown().await;
    })
    .await;
}

/// a message that cannot start a process (too many at work) leaves a resting session as it was
#[tokio::test(start_paused = true)]
async fn a_refused_message_leaves_a_resting_session() {
    local(async {
        let world = World::new();
        let server = world.server_with(1);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        server.process(0).feed("simple-turn");
        server.manager.rest(&id).await.unwrap();
        server.create(json!({ "cwd": world.a(), "text": "busy" })).await;
        let refused = server.manager.send(&id, "/compact", Vec::new(), Vec::new(), false).expect_err("no place");
        assert_eq!(refused, (st().sessions.too_many)(1.0));
        assert_eq!(server.find(&id).resting, Some(true));
        assert_eq!(server.find(&id).compacting, None);
        server.manager.shutdown().await;
    })
    .await;
}

/// wakes it without a message, ready again
#[tokio::test(start_paused = true)]
async fn calls_back_without_a_message() {
    local(async {
        let world = World::new();
        let server = world.server();
        let id = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        server.process(0).feed("simple-turn");
        server.manager.rest(&id).await.unwrap();
        server.manager.call_back(&id).unwrap();
        assert_eq!(server.find(&id).resting, None);
        assert_eq!(server.find(&id).state.as_str(), "wait");
        assert!(server.process(1).sent().is_empty());
        server.manager.shutdown().await;
    })
    .await;
}

/// keeps the furthest event seen, never past the last one nor back, across a restart, and tells every page
#[tokio::test(start_paused = true)]
async fn keeps_the_furthest_event_seen() {
    local(async {
        let world = World::new();
        let first = world.server();
        first.init().await;
        let id = first.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        first.process(0).feed("simple-turn");
        let last = first.find(&id).last_seq.0;
        assert!(last > 2.0);
        assert_eq!(first.find(&id).seen_seq, None);
        first.manager.mark_seen(&id, 2.0);
        assert_eq!(first.find(&id).seen_seq.map(|seen| seen.0), Some(2.0));
        let told = first.deps.messages.borrow().iter().rev().find_map(|message| match &message.message {
            OwnMessage::Session { session } if session.id == id => Some(session.seen_seq.map(|seen| seen.0)),
            _ => None,
        });
        assert_eq!(told, Some(Some(2.0)), "every page is told");
        first.manager.mark_seen(&id, 1.0);
        assert_eq!(first.find(&id).seen_seq.map(|seen| seen.0), Some(2.0), "never back: another screen saw further");
        first.manager.mark_seen(&id, last + 50.0);
        assert_eq!(first.find(&id).seen_seq.map(|seen| seen.0), Some(last), "never past what exists");
        first.manager.shutdown().await;
        let second = world.server();
        second.init().await;
        assert_eq!(second.find(&id).seen_seq.map(|seen| seen.0), Some(last));
        second.manager.shutdown().await;
    })
    .await;
}

/// calls a session by the first words shown as its title, its address set apart
#[tokio::test(start_paused = true)]
async fn calls_a_session_by_its_title_with_its_address_apart() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let named = server.create(json!({ "cwd": world.a(), "text": "fais le tour des boutons" })).await;
        let title = named.title.clone().expect("a title from its first words");
        assert_ne!(title, named.name);
        server.create(json!({ "cwd": world.a(), "name": "Iris", "text": format!("demande à @{title}") })).await;
        let told = server.told("demande").sent()[0].clone();
        assert!(told.contains(&format!("la session « {title} » de Snowkite")), "{told}");
        assert!(told.contains(&format!("to: \"{}\". Ce n’est que son adresse", named.name)), "{told}");
        server.manager.shutdown().await;
    })
    .await;
}
