//! Going back in a session: rewind, fork, retry, the versions of an answer, and the checkpoints behind them.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::json;
use shared::lists::cuts::visible_events;
use shared::types::{LoggedEvent, OfficeEvent, OwnMessage};

use super::{Server, World, init, result, wait};
use crate::i18n::st;
use crate::sessions::checkpoints::TRACKED_TOTAL_LIMIT;
use crate::sessions::checkpoints::tests::sh;
use crate::sessions::store::conversations::project_folder;

/// Waits for what a task of its own does (a checkpoint runs git).
async fn until(mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(30), "what was waited for never came");
        wait(10).await;
    }
}

/// A session on a repository of its own, whose app.ts says "start", and Claude Code's transcripts written as it goes.
struct Talk {
    world: World,
    server: Server,
    folder: PathBuf,
    id: String,
}

impl Talk {
    async fn new(keep: bool) -> Self {
        let world = World::new();
        let folder = world.path("root/project-a");
        sh(&folder, &["init", "-q", "-b", "main"]);
        sh(&folder, &["config", "core.autocrlf", "false"]);
        fs::write(folder.join("app.ts"), "start\n").unwrap();
        sh(&folder, &["add", "."]);
        sh(&folder, &["commit", "-q", "-m", "init"]);
        let server = world.server();
        server.deps.keep_checkpoints.set(keep);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a() })).await.id;
        fs::create_dir_all(project_folder(&world.a(), &world.path("home"))).unwrap();
        Self { world, server, folder, id }
    }

    async fn three_turns() -> Self {
        let talk = Self::new(true).await;
        for (ask, answer) in [("one", "A1"), ("two", "A2"), ("three", "A3")] {
            talk.said(&talk.id, ask, answer, &format!("after {ask}\n")).await;
        }
        talk
    }

    fn app(&self) -> String {
        fs::read_to_string(self.folder.join("app.ts")).unwrap()
    }

    fn checkpoints(&self, id: &str, after_turn: bool) -> usize {
        let kept = |ev: &OfficeEvent| matches!(ev, OfficeEvent::Checkpoint { turn, undo: None, .. } if (turn.0 > 0.0) == after_turn);
        self.server.events(id).iter().filter(|ev| kept(ev)).count()
    }

    fn turns(&self, id: &str) -> f64 {
        self.server.find(id).turns.0
    }

    /// Sends `text`; a session's first message also has the state of the files before it kept.
    async fn started(&self, id: &str, text: &str) {
        self.server.send(id, text);
        if self.turns(id) == 0.0 && self.server.deps.keep_checkpoints.get() {
            until(|| self.checkpoints(id, false) > 0).await;
        }
    }

    /// The turn of the last process ends on `answer`, app.ts written as `app`.
    async fn answered(&self, id: &str, answer: &str, app: &str) {
        let process = self.server.last_process();
        let conversation = process.launch.session_id.clone();
        let (done, kept) = (self.turns(id), self.checkpoints(id, true));
        let file = project_folder(&self.world.a(), &self.world.path("home")).join(format!("{conversation}.jsonl"));
        let ask = json!({ "type": "user", "uuid": format!("ask-{answer}"), "message": { "role": "user", "content": process.last_sent() } });
        let said = json!({ "type": "assistant", "uuid": format!("uuid-{answer}"), "message": { "role": "assistant", "content": [{ "type": "text", "text": answer }] } });
        let before = fs::read_to_string(&file).unwrap_or_default();
        fs::write(&file, format!("{before}{ask}\n{said}\n")).unwrap();
        process.emit(init(&conversation));
        process.emit(json!({ "type": "assistant", "message": { "role": "assistant", "content": [{ "type": "text", "text": answer }] } }));
        fs::write(self.folder.join("app.ts"), app).unwrap();
        process.emit(result(answer));
        until(|| self.turns(id) > done).await;
        if self.server.deps.keep_checkpoints.get() {
            until(|| self.checkpoints(id, true) > kept).await;
        }
    }

    async fn said(&self, id: &str, ask: &str, answer: &str, app: &str) {
        self.started(id, ask).await;
        self.answered(id, answer, app).await;
    }

    async fn log(&self, id: &str) -> Vec<LoggedEvent> {
        self.server.manager.read_log(id, 0.0).await.events
    }

    /// What the thread shows was said.
    async fn thread(&self, id: &str) -> Vec<String> {
        said_in(&visible_events(&self.log(id).await))
    }

    /// The event number of the message the user sent as `text`.
    async fn seq_of(&self, id: &str, text: &str) -> f64 {
        self.log(id).await.iter().rev().find(|logged| matches!(&logged.ev, OfficeEvent::Start { text: sent, .. } if sent == text)).expect("the message").seq.0
    }
}

fn said_in(events: &[LoggedEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|logged| match &logged.ev {
            OfficeEvent::Start { text, .. } | OfficeEvent::Say { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// goes back before a message with its files, undoes it, and never touches git
#[tokio::test(flavor = "current_thread")]
async fn goes_back_before_a_message_with_its_files_and_undoes_it() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        let (manager, id) = (&talk.server.manager, talk.id.as_str());
        let before = talk.seq_of(id, "two").await;
        let preview = manager.preview_rewind(id, before).await.unwrap();
        assert_eq!((preview.exchanges, preview.files, preview.why), (2, Some(vec!["app.ts".to_owned()]), None));
        assert_eq!(talk.app(), "after three\n", "a preview changes nothing");
        manager.rewind(id, before, true).await.unwrap();
        assert_eq!(talk.thread(id).await, ["one", "A1"]);
        assert_eq!(talk.app(), "after one\n");
        let info = talk.server.find(id);
        assert_eq!((info.fork_of.as_deref(), info.fork_at.as_deref(), info.resumable), (Some(id), Some("uuid-A1"), false));
        manager.undo_rewind(id).await.unwrap();
        assert_eq!(talk.thread(id).await, ["one", "A1", "two", "A2", "three", "A3"]);
        assert_eq!(talk.app(), "after three\n");
        talk.server.send(id, "four");
        let launch = talk.server.last_process();
        assert_eq!((launch.launch.session_id.as_str(), launch.launch.resume, launch.launch.fork_of.clone()), (id, true, None));
        assert_eq!(sh(&talk.folder, &["log", "--oneline"]).lines().count(), 1);
        manager.shutdown().await;
    })
    .await;
}

/// goes on from there in a conversation of its own, and can go back again in that one
#[tokio::test(flavor = "current_thread")]
async fn goes_on_from_there_and_can_go_back_again() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        let (manager, id) = (&talk.server.manager, talk.id.as_str());
        manager.rewind(id, talk.seq_of(id, "two").await, true).await.unwrap();
        talk.started(id, "other").await;
        let launch = talk.server.last_process().launch.clone();
        assert_eq!((launch.fork_of.as_deref(), launch.fork_at.as_deref(), launch.resume), (Some(id), Some("uuid-A1"), false));
        assert_eq!(talk.server.find(id).left_conversations, Some(vec![id.to_owned()]));
        let listed = manager.conversations(&talk.world.a(), None, false, Default::default()).await.unwrap();
        assert_eq!(listed, [], "what it left is not one more conversation to resume");
        assert_ne!(launch.session_id, id);
        assert_eq!(talk.server.find(id).rewound, None, "a message sent: nothing to undo any more");
        talk.answered(id, "B2", "after other\n").await;
        assert_eq!(manager.undo_rewind(id).await, Err(st().rewind.gone.to_owned()));
        talk.said(id, "more", "B3", "after more\n").await;
        manager.rewind(id, talk.seq_of(id, "more").await, true).await.unwrap();
        let info = talk.server.find(id);
        assert_eq!((info.fork_of, info.fork_at.as_deref()), (Some(launch.session_id.clone()), Some("uuid-B2")));
        assert_eq!(talk.thread(id).await, ["one", "A1", "other", "B2"]);
        assert_eq!(talk.app(), "after other\n");
        manager.shutdown().await;
    })
    .await;
}

/// leaves the files when asked to, and tells the session they moved on
#[tokio::test(flavor = "current_thread")]
async fn leaves_the_files_when_asked_and_tells_the_session() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        let id = talk.id.as_str();
        talk.server.manager.rewind(id, talk.seq_of(id, "three").await, false).await.unwrap();
        assert_eq!(talk.app(), "after three\n");
        talk.server.send(id, "go on");
        assert!(talk.server.last_process().last_sent().contains(st().prompt.files_moved_on));
        talk.server.manager.shutdown().await;
    })
    .await;
}

/// goes back before the first message: a new conversation, the files as they were
#[tokio::test(flavor = "current_thread")]
async fn goes_back_before_the_first_message() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        let id = talk.id.as_str();
        talk.server.manager.rewind(id, talk.seq_of(id, "one").await, true).await.unwrap();
        assert_eq!(talk.thread(id).await, Vec::<String>::new());
        assert_eq!(talk.app(), "start\n");
        talk.server.send(id, "again");
        let process = talk.server.last_process();
        assert_eq!((process.launch.fork_of.clone(), process.launch.resume), (None, false));
        assert_ne!(process.launch.session_id, id);
        talk.server.manager.shutdown().await;
    })
    .await;
}

/// refuses while it works, and before a summary or a cleared conversation
#[tokio::test(flavor = "current_thread")]
async fn refuses_while_it_works_and_before_a_cleared_conversation() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        let (manager, id) = (&talk.server.manager, talk.id.as_str());
        let before = talk.seq_of(id, "two").await;
        talk.server.send(id, "four");
        let name = talk.server.find(id).name;
        assert_eq!(manager.rewind(id, before, true).await, Err((st().checkpoints.working)(&name)));
        let process = talk.server.last_process();
        process.emit(init("11111111-2222-4333-8444-555555555555"));
        process.emit(result("ok"));
        until(|| talk.turns(id) == 4.0).await;
        assert_eq!(manager.rewind(id, before, false).await, Err(st().rewind.compacted.to_owned()));
        manager.shutdown().await;
    })
    .await;
}

/// keeps the files when another session worked in the repository since, not when it only waits there
#[tokio::test(flavor = "current_thread")]
async fn keeps_the_files_when_another_session_worked_there_since() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        let (manager, id) = (&talk.server.manager, talk.id.as_str());
        fs::create_dir(talk.folder.join("web")).unwrap();
        let other = talk.server.create(json!({ "cwd": talk.folder.join("web") })).await;
        let before = talk.seq_of(id, "three").await;
        assert_eq!(manager.preview_rewind(id, before).await.unwrap().files, Some(vec!["app.ts".to_owned()]));
        wait(5).await;
        talk.server.send(&other.id, "hi");
        talk.server.last_process().feed("simple-turn");
        until(|| talk.turns(&other.id) == 1.0).await;
        let why = (st().checkpoints.shared)(&[talk.server.find(&other.id).name]);
        let preview = manager.preview_rewind(id, before).await.unwrap();
        assert_eq!((preview.files, preview.why), (None, Some(why.clone())));
        assert_eq!(manager.rewind(id, before, true).await, Err(why));
        assert_eq!(talk.app(), "after three\n");
        assert_eq!(talk.thread(id).await.len(), 6, "refused: the thread stays whole");
        manager.rewind(id, before, false).await.unwrap();
        assert_eq!(talk.thread(id).await, ["one", "A1", "two", "A2"]);
        manager.shutdown().await;
    })
    .await;
}

/// goes back in the conversation alone when no state of the files is kept
#[tokio::test(flavor = "current_thread")]
async fn goes_back_in_the_conversation_alone_without_a_checkpoint() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::new(false).await;
        let (manager, id) = (&talk.server.manager, talk.id.as_str());
        talk.said(id, "one", "A1", "x\n").await;
        talk.said(id, "two", "A2", "y\n").await;
        let before = talk.seq_of(id, "two").await;
        let preview = manager.preview_rewind(id, before).await.unwrap();
        assert_eq!((preview.exchanges, preview.files, preview.why), (1, None, Some(st().rewind.no_files.to_owned())));
        assert_eq!(manager.rewind(id, before, true).await, Err(st().rewind.no_files.to_owned()));
        manager.rewind(id, before, false).await.unwrap();
        assert_eq!(talk.thread(id).await, ["one", "A1"]);
        manager.shutdown().await;
    })
    .await;
}

/// a message there is no going back to is answered with the reason, not left without an answer
#[tokio::test(flavor = "current_thread")]
async fn says_why_there_is_no_going_back_to_a_message() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::new(false).await;
        let (manager, id) = (&talk.server.manager, talk.id.as_str());
        talk.said(id, "one", "A1", "x\n").await;
        let preview = manager.preview_rewind(id, 9999.0).await.unwrap();
        assert_eq!((preview.exchanges, preview.files, preview.why), (0, None, Some(st().rewind.gone.to_owned())));
        manager.shutdown().await;
    })
    .await;
}

/// asks again with another model, and goes from one answer to the other with their files
#[tokio::test(flavor = "current_thread")]
async fn asks_again_and_goes_from_one_answer_to_the_other() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        let (manager, id) = (&talk.server.manager, talk.id.as_str());
        manager.retry(id, Some("sonnet")).await.unwrap();
        let process = talk.server.last_process();
        let launch = process.launch.clone();
        assert_eq!((launch.model.as_str(), launch.fork_of.as_deref(), launch.fork_at.as_deref()), ("sonnet", Some(id), Some("uuid-A2")));
        assert!(process.sent()[0].ends_with("three"));
        assert_eq!(talk.app(), "after two\n", "asked again on the files it started from");
        talk.answered(id, "B3", "other three\n").await;
        assert_eq!(talk.thread(id).await, ["one", "A1", "two", "A2", "three", "B3"]);
        let versions = |talk: &Talk| talk.server.find(id).versions.map(|versions| (versions.shown.0, versions.list.len()));
        assert_eq!(versions(&talk), Some((1.0, 2)));
        manager.show_version(id, 0).await.unwrap();
        assert_eq!(talk.thread(id).await[4..], ["three", "A3"]);
        let info = talk.server.find(id);
        assert_eq!((talk.app().as_str(), info.model.as_str(), info.conversation_id), ("after three\n", "", None));
        manager.show_version(id, 1).await.unwrap();
        assert_eq!(talk.thread(id).await[4..], ["three", "B3"]);
        let info = talk.server.find(id);
        assert_eq!((talk.app().as_str(), info.model.as_str(), info.conversation_id), ("other three\n", "sonnet", Some(launch.session_id.clone())));
        talk.server.send(id, "four");
        assert_eq!(talk.server.find(id).versions, None, "the conversation goes on from the one shown");
        let next = talk.server.last_process();
        assert_eq!((next.launch.session_id.clone(), next.launch.resume), (launch.session_id, true));
        manager.shutdown().await;
    })
    .await;
}

/// forks from a message: the thread up to there, the original and the files left alone
#[tokio::test(flavor = "current_thread")]
async fn forks_from_a_message() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        let (manager, id) = (&talk.server.manager, talk.id.as_str());
        let copy = manager.fork(id, Some(talk.seq_of(id, "two").await), false).await.unwrap();
        let events = talk.log(&copy.id).await;
        assert_eq!(said_in(&events), ["one", "A1"]);
        let source = talk.server.find(id);
        let title = source.title.unwrap_or(source.name);
        assert_eq!(events.last().map(|logged| logged.ev.clone()), Some(OfficeEvent::Forked { from: id.to_owned(), name: title }));
        assert!(copy.title.as_deref().is_some_and(|title| title.ends_with(" 2")), "{:?}", copy.title);
        assert_eq!(talk.app(), "after three\n");
        assert_eq!(talk.thread(id).await.len(), 6);
        talk.server.send(&copy.id, "elsewhere");
        let process = talk.server.last_process();
        assert_eq!((process.launch.fork_of.as_deref(), process.launch.fork_at.as_deref(), process.launch.session_id.as_str()), (Some(id), Some("uuid-A1"), copy.id.as_str()));
        assert!(process.sent()[0].contains(st().prompt.files_moved_on));
        manager.shutdown().await;
    })
    .await;
}

/// forks a session that went back: what is said in the copy shows
#[tokio::test(flavor = "current_thread")]
async fn forks_a_session_that_went_back() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        let (manager, id) = (&talk.server.manager, talk.id.as_str());
        manager.rewind(id, talk.seq_of(id, "two").await, true).await.unwrap();
        talk.said(id, "other", "B2", "after other\n").await;
        let copy = manager.fork(id, None, false).await.unwrap();
        for text in ["x", "y", "z"] {
            talk.said(&copy.id, text, &format!("C-{text}"), &format!("{text}\n")).await;
        }
        assert_eq!(talk.thread(&copy.id).await, ["one", "A1", "other", "B2", "x", "C-x", "y", "C-y", "z", "C-z"]);
        manager.rewind(&copy.id, talk.seq_of(&copy.id, "x").await, true).await.unwrap();
        assert_eq!(talk.app(), "after other\n", "its files as they were when it started");
        manager.shutdown().await;
    })
    .await;
}

/// keeps what can be undone over a restart of the server
#[tokio::test(flavor = "current_thread")]
async fn keeps_what_can_be_undone_over_a_restart() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        let id = talk.id.as_str();
        talk.server.manager.rewind(id, talk.seq_of(id, "two").await, true).await.unwrap();
        talk.server.manager.shutdown().await;
        let again = talk.world.server();
        again.init().await;
        assert_eq!(again.find(id).rewound.map(|rewound| rewound.place.resumable), Some(true));
        again.manager.undo_rewind(id).await.unwrap();
        let events = again.manager.read_log(id, 0.0).await.events;
        assert_eq!(visible_events(&events).iter().filter(|logged| matches!(logged.ev, OfficeEvent::Start { .. })).count(), 3);
        assert_eq!(talk.app(), "after three\n");
        again.manager.shutdown().await;
    })
    .await;
}

/// keeps no state of the files while the settings turn it off, and says once when they are too big
#[tokio::test(flavor = "current_thread")]
async fn keeps_no_state_while_off_and_says_once_when_too_big() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::new(false).await;
        let id = talk.id.as_str();
        talk.said(id, "hi", "A1", "x\n").await;
        wait(300).await;
        assert_eq!(talk.checkpoints(id, true) + talk.checkpoints(id, false), 0);
        talk.server.deps.keep_checkpoints.set(true);
        fs::write(talk.folder.join("app.ts"), "x".repeat(TRACKED_TOTAL_LIMIT as usize + 1)).unwrap();
        let too_big = (st().checkpoints.too_big_to_keep)((TRACKED_TOTAL_LIMIT / 1024 / 1024) as f64);
        let notes = || talk.server.notes(id).iter().filter(|note| **note == too_big).count();
        talk.server.send(id, "again");
        talk.server.last_process().feed("simple-turn");
        until(|| notes() == 1).await;
        talk.server.send(id, "and again");
        talk.server.last_process().feed("simple-turn");
        wait(600).await;
        assert_eq!(notes(), 1);
        talk.server.manager.shutdown().await;
    })
    .await;
}

/// keeps none for a folder outside git
#[tokio::test(flavor = "current_thread")]
async fn keeps_none_for_a_folder_outside_git() {
    crate::sessions::session::core::tests::local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        server.process(0).feed("simple-turn");
        until(|| server.find(&id).turns.0 == 1.0).await;
        wait(200).await;
        assert!(!server.events(&id).iter().any(|ev| matches!(ev, OfficeEvent::Checkpoint { .. })));
        server.manager.shutdown().await;
    })
    .await;
}

/// forgetting a session takes its checkpoints away
#[tokio::test(flavor = "current_thread")]
async fn forgetting_a_session_drops_its_checkpoints() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        talk.server.manager.forget(&talk.id, None).await.unwrap();
        until(|| sh(&talk.folder, &["for-each-ref", "refs/atrium/"]).is_empty()).await;
        talk.server.manager.shutdown().await;
    })
    .await;
}

/// a server stopped while a checkpoint is taken loses neither the thread nor the earlier ones
#[tokio::test(flavor = "current_thread")]
async fn a_server_stopped_while_a_checkpoint_is_taken_loses_nothing() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        let id = talk.id.as_str();
        talk.server.send(id, "four");
        // the turn ends and the server stops at once, its checkpoint under way
        let process = talk.server.last_process();
        process.emit(init(&process.launch.session_id));
        process.emit(result("A4"));
        talk.server.manager.shutdown().await;
        let again = talk.world.server();
        again.init().await;
        again.manager.rewind(id, talk.seq_of(id, "two").await, true).await.unwrap();
        assert_eq!(talk.app(), "after one\n");
        again.manager.shutdown().await;
    })
    .await;
}

/// marks a session unread until it is seen again
#[tokio::test(flavor = "current_thread")]
async fn marks_a_session_unread_until_it_is_seen() {
    crate::sessions::session::core::tests::local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        server.done(0, "ok");
        server.manager.mark_seen(&id, 1000.0);
        let seen = server.find(&id).seen_seq;
        server.manager.mark_unread(&id);
        assert!(server.find(&id).unread);
        server.manager.mark_seen(&id, 1.0);
        let info = server.find(&id);
        assert_eq!((info.unread, info.seen_seq), (false, seen), "seen again, never back");
        server.manager.mark_unread(&id);
        server.send(&id, "more");
        assert!(!server.find(&id).unread, "a message sent is read");
        server.manager.shutdown().await;
    })
    .await;
}

/// the last words of a session are its own agent's, not those of a sub-agent still talking
#[tokio::test(flavor = "current_thread")]
async fn the_last_words_are_its_own_agents() {
    crate::sessions::session::core::tests::local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        server.process(0).feed("simple-turn");
        let own = server.manager.last_said(&id);
        assert!(!own.is_empty());
        let other: OfficeEvent = serde_json::from_value(json!({ "k": "say", "who": "w1", "text": "still reading the files" })).unwrap();
        server.manager.session(&id).unwrap().announce(other);
        assert_eq!(server.manager.last_said(&id), own);
        server.manager.shutdown().await;
    })
    .await;
}

/// goOnRelaunched starts the session again with what it is told, now or once its turn is over
#[tokio::test(flavor = "current_thread")]
async fn goes_on_relaunched_now_or_once_its_turn_is_over() {
    crate::sessions::session::core::tests::local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        server.manager.go_on_relaunched(&id, "Notion is connected");
        assert_eq!(server.process(0).stop_calls.borrow().len(), 0, "at work: not yet");
        server.done(0, "ok");
        until(|| server.processes() == 2).await;
        assert!(server.process(1).last_sent().contains("Notion is connected"));
        server.done(1, "ok");
        wait(50).await;
        assert_eq!(server.process(1).stop_calls.borrow().len(), 0, "once only");
        server.manager.go_on_relaunched(&id, "Linear is connected");
        until(|| server.processes() == 3).await;
        assert!(server.process(2).last_sent().contains("Linear is connected"));
        server.manager.shutdown().await;
    })
    .await;
}

/// a session switched off while its files come back stays switched off: nothing more is told of it
#[tokio::test(flavor = "current_thread")]
async fn a_session_switched_off_during_a_rewind_stays_gone() {
    crate::sessions::session::core::tests::local(async {
        let talk = Talk::three_turns().await;
        let (manager, id) = (talk.server.manager.clone(), talk.id.clone());
        let before = talk.seq_of(&id, "two").await;
        let (rewinding, asked) = (manager.clone(), id.clone());
        let rewind = tokio::task::spawn_local(async move { rewinding.rewind(&asked, before, true).await });
        wait(20).await;
        manager.forget(&id, None).await.unwrap();
        let told = talk.server.deps.messages.borrow().len();
        let _ = rewind.await.unwrap();
        wait(200).await;
        let ghosts = talk.server.deps.messages.borrow()[told..].iter().filter(|message| matches!(&message.message, OwnMessage::Session { session } if session.id == id)).count();
        assert_eq!(ghosts, 0);
        assert!(manager.list().is_empty());
        manager.shutdown().await;
    })
    .await;
}

/// A session on Codex that said A1 to "one" and A2 to "two", in its conversation codex-1.
async fn on_codex() -> (World, Server, String) {
    let world = World::new();
    let server = world.server();
    server.deps.keep_checkpoints.set(false);
    server.deps.starts_agents.set(true);
    *server.deps.agents.borrow_mut() = Some(vec!["codex".to_owned()]);
    server.init().await;
    let id = server.create(json!({ "cwd": world.a(), "provider": "codex", "providerModel": "gpt-6" })).await.id;
    for (ask, answer) in [("one", "A1"), ("two", "A2")] {
        server.send(&id, ask);
        agent_answers(&server, "codex-1", answer).await;
    }
    (world, server, id)
}

async fn agent_answers(server: &Server, conversation: &str, answer: &str) {
    let process = server.last_process();
    let keep = process.launch.acp.as_ref().expect("an agent").on_conversation.clone();
    keep(conversation.to_owned());
    process.emit(json!({ "type": "assistant", "message": { "role": "assistant", "content": [{ "type": "text", "text": answer }] } }));
    process.emit(result(answer));
    wait(5).await;
}

async fn asked_at(server: &Server, id: &str, text: &str) -> f64 {
    let events = server.manager.read_log(id, 0.0).await.events;
    events.iter().rev().find(|logged| matches!(&logged.ev, OfficeEvent::Start { text: sent, .. } if sent == text)).expect("the message").seq.0
}

async fn shown(server: &Server, id: &str) -> Vec<String> {
    said_in(&visible_events(&server.manager.read_log(id, 0.0).await.events))
}

fn codex_conversation(server: &Server, id: &str) -> Option<String> {
    server.find(id).provider_conversations.and_then(|kept| kept.get("codex").cloned())
}

/// goes back on an agent: a new conversation of its own, told the thread up to there, and the one it left when undone
#[tokio::test(flavor = "current_thread")]
async fn goes_back_on_an_agent_by_telling_it_the_thread() {
    crate::sessions::session::core::tests::local(async {
        let (_world, server, id) = on_codex().await;
        let before = asked_at(&server, &id, "two").await;
        server.manager.rewind(&id, before, false).await.unwrap();
        assert_eq!(shown(&server, &id).await, ["one", "A1"]);
        assert_eq!(codex_conversation(&server, &id), None);
        server.manager.undo_rewind(&id).await.unwrap();
        assert_eq!((shown(&server, &id).await.len(), codex_conversation(&server, &id).as_deref()), (4, Some("codex-1")));
        server.manager.rewind(&id, before, false).await.unwrap();
        server.send(&id, "other");
        let process = server.last_process();
        assert_eq!(process.launch.acp.as_ref().and_then(|acp| acp.conversation.clone()), None);
        let told = process.last_sent();
        assert!(told.contains("Codex : A1") && !told.contains("A2") && told.ends_with("other"), "{told}");
        agent_answers(&server, "codex-2", "B2").await;
        assert_eq!((server.find(&id).pending_handoff, codex_conversation(&server, &id).as_deref()), (None, Some("codex-2")));
        assert_eq!(shown(&server, &id).await, ["one", "A1", "other", "B2"]);
        server.manager.shutdown().await;
    })
    .await;
}

/// goes back before the first message of an agent: nothing to tell it
#[tokio::test(flavor = "current_thread")]
async fn goes_back_before_the_first_message_of_an_agent() {
    crate::sessions::session::core::tests::local(async {
        let (_world, server, id) = on_codex().await;
        server.manager.rewind(&id, asked_at(&server, &id, "one").await, false).await.unwrap();
        server.send(&id, "again");
        assert_eq!(server.last_process().last_sent().lines().last(), Some("again"));
        assert!(!server.last_process().last_sent().contains("A1"));
        server.manager.shutdown().await;
    })
    .await;
}

/// asks an agent again on another of its models, and goes from one answer to the other
#[tokio::test(flavor = "current_thread")]
async fn asks_an_agent_again_on_another_of_its_models() {
    crate::sessions::session::core::tests::local(async {
        let (_world, server, id) = on_codex().await;
        let model = |server: &Server| server.find(&id).provider_models.and_then(|models| models.get("codex").cloned());
        server.manager.retry(&id, Some("gpt-6-mini")).await.unwrap();
        assert_eq!((server.last_process().launch.model.as_str(), model(&server).as_deref()), ("gpt-6-mini", Some("gpt-6-mini")));
        assert_eq!(server.find(&id).model, "", "Claude's own is left alone");
        agent_answers(&server, "codex-2", "B2").await;
        server.manager.show_version(&id, 0).await.unwrap();
        assert_eq!((shown(&server, &id).await[3].as_str(), model(&server).as_deref(), codex_conversation(&server, &id).as_deref()), ("A2", Some("gpt-6"), Some("codex-1")));
        server.manager.show_version(&id, 1).await.unwrap();
        assert_eq!((shown(&server, &id).await[3].as_str(), codex_conversation(&server, &id).as_deref()), ("B2", Some("codex-2")));
        server.manager.shutdown().await;
    })
    .await;
}

/// a copy of an agent's session never writes in the conversation of the first, and one from a message is told the thread
#[tokio::test(flavor = "current_thread")]
async fn copies_an_agents_session_without_touching_its_conversation() {
    crate::sessions::session::core::tests::local(async {
        let (_world, server, id) = on_codex().await;
        let copy = server.manager.duplicate(&id, None, false).await.unwrap();
        assert_eq!((copy.provider.as_deref(), copy.provider_fork.as_deref()), (Some("codex"), Some("codex")));
        assert_eq!(copy.provider_models.and_then(|models| models.get("codex").cloned()).as_deref(), Some("gpt-6"));
        server.send(&copy.id, "three");
        let acp = server.last_process().launch.acp.clone().unwrap();
        assert_eq!((acp.conversation.as_deref(), acp.fork), (Some("codex-1"), true));
        assert_eq!(server.last_process().last_sent().lines().last(), Some("three"));
        assert!(acp.history.unwrap()().contains("Codex : A2"), "what an agent that makes no copy is told");
        agent_answers(&server, "codex-copy", "C3").await;
        assert_eq!((server.find(&copy.id).provider_fork, codex_conversation(&server, &copy.id).as_deref()), (None, Some("codex-copy")));
        assert_eq!(codex_conversation(&server, &id).as_deref(), Some("codex-1"));
        let forked = server.manager.fork(&id, Some(asked_at(&server, &id, "two").await), false).await.unwrap();
        assert_eq!((forked.provider_fork, forked.provider_conversations), (None, None));
        server.send(&forked.id, "elsewhere");
        let told = server.last_process().last_sent();
        assert!(told.contains("Codex : A1") && !told.contains("A2") && told.ends_with("elsewhere"), "{told}");
        server.manager.shutdown().await;
    })
    .await;
}
