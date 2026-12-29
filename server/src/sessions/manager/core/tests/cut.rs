//! What a stop or a crash cuts: resumed at the next start, or told to the user.

use serde_json::json;
use shared::types::OfficeEvent;

use super::*;
use crate::i18n::st;
use crate::sessions::session::Caps;
use crate::sessions::session::core::tests::text_message;

struct Cut {
    world: World,
    first: Server,
    id: String,
}

/// A server gone while a session works on "a long work".
async fn cut(clean: bool) -> Cut {
    cut_as(clean, Started::default()).await
}

async fn cut_as(clean: bool, started: Started) -> Cut {
    let world = World::new();
    let first = world.server();
    first.init().await;
    let id = first.create_as(json!({ "cwd": world.a(), "text": "a long work" }), started).await.id;
    first.process(0).emit(init(&id));
    first.process(0).emit(text_message("working"));
    if clean {
        first.manager.shutdown().await;
    } else {
        wait(6_000).await;
    }
    Cut { world, first, id }
}

async fn restarted(cut: &Cut, resumes: bool) -> Server {
    let server = cut.world.server();
    server.deps.resumes.set(resumes);
    server.init().await;
    server
}

#[tokio::test(start_paused = true)]
async fn goes_on_with_what_a_stop_or_a_crash_cut() {
    local(async {
        for clean in [true, false] {
            let cut = cut(clean).await;
            let second = restarted(&cut, true).await;
            assert_eq!((second.find(&cut.id).state.as_str(), second.processes()), ("starting", 0), "its pipeline sees it at work");
            second.send(&cut.id, "one more thing");
            second.manager.resume_cut();
            assert_eq!(second.process(0).sent(), [st().sessions.go_on_after_cut]);
            assert!(second.process(0).launch.resume);
            assert!(second.deps.cut.borrow().is_empty());
            assert!(second.events(&cut.id).iter().any(|ev| matches!(ev, OfficeEvent::Start { text, .. } if text == st().sessions.goes_on_after_cut)));
            second.process(0).emit(init(&cut.id));
            second.process(0).emit(text_message("done"));
            second.process(0).emit(result("done"));
            assert_eq!(second.process(0).last_sent(), "one more thing");
            second.manager.shutdown().await;
            cut.first.manager.shutdown().await;
        }
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn tells_what_was_cut_when_it_does_not_go_on() {
    local(async {
        for clean in [true, false] {
            let cut = cut(clean).await;
            let second = restarted(&cut, false).await;
            second.manager.resume_cut();
            let info = second.find(&cut.id);
            assert_eq!((info.state.as_str(), info.error.as_deref()), ("error", Some(st().sessions.stopped.server_stopped)));
            assert_eq!((second.processes(), second.deps.cut.borrow().clone()), (0, vec![cut.id.clone()]));
            second.manager.shutdown().await;
            // told once, and not resumed later on
            let third = restarted(&cut, true).await;
            third.manager.resume_cut();
            assert_eq!((third.processes(), third.deps.cut.borrow().len()), (0, 0));
            third.manager.shutdown().await;
            cut.first.manager.shutdown().await;
        }
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn leaves_a_session_that_was_not_at_work() {
    local(async {
        let world = World::new();
        let first = world.server();
        first.init().await;
        let id = first.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        first.process(0).emit(init(&id));
        first.process(0).emit(text_message("hello"));
        wait(6_000).await;
        // its turn ends just before the crash, which the saved list does not know yet
        first.process(0).emit(result("hello"));
        let second = world.server();
        second.deps.resumes.set(true);
        second.init().await;
        second.manager.resume_cut();
        assert_eq!((second.find(&id).state.as_str(), second.processes(), second.deps.cut.borrow().len()), ("wait", 0, 0));
        second.manager.shutdown().await;
        first.manager.shutdown().await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn sees_a_turn_begun_just_before_the_crash() {
    local(async {
        let world = World::new();
        let first = world.server();
        first.init().await;
        let id = first.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        first.process(0).emit(init(&id));
        first.process(0).emit(text_message("hello"));
        first.process(0).emit(result("hello"));
        wait(6_000).await;
        first.send(&id, "now the work");
        let second = world.server();
        second.deps.resumes.set(true);
        second.init().await;
        second.manager.resume_cut();
        assert_eq!(second.process(0).sent(), [st().sessions.go_on_after_cut]);
        second.manager.shutdown().await;
        first.manager.shutdown().await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_crash_before_it_goes_on_leaves_it_to_the_user() {
    local(async {
        let cut = cut(false).await;
        let second = restarted(&cut, true).await;
        wait(6_000).await;
        let third = restarted(&cut, true).await;
        let info = third.find(&cut.id);
        assert_eq!((info.state.as_str(), info.error.as_deref()), ("error", Some(st().sessions.stopped.server_stopped)));
        for server in [&third, &second, &cut.first] {
            server.manager.shutdown().await;
        }
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn stops_going_on_after_three_crashes_in_a_row() {
    local(async {
        let cut = cut(false).await;
        let mut servers = Vec::new();
        for crash in 0..4 {
            let next = restarted(&cut, true).await;
            next.manager.resume_cut();
            assert_eq!(next.processes(), usize::from(crash < 3), "crash {crash}");
            servers.push(next);
        }
        assert_eq!(*servers[3].deps.cut.borrow(), [cut.id.as_str()]);
        for server in servers {
            server.manager.shutdown().await;
        }
        cut.first.manager.shutdown().await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_run_goes_on_with_what_is_left_of_its_caps() {
    local(async {
        let started = Started { caps: Some(Caps { cost: 10.0, minutes: 30.0 }), ..Started::default() };
        let cut = cut_as(false, started).await;
        cut.first.manager.spent_in_run(&cut.id, 7.0);
        cut.first.deps.clock.set(Some(crate::base::now_ms() as f64 + 10.0 * 60_000.0));
        cut.first.manager.save_now();
        let second = restarted(&cut, true).await;
        second.manager.resume_cut();
        assert_eq!((second.manager.run_of(&cut.id), second.manager.spent_by_run(&cut.id)), (Some(cut.id.clone()), 7.0));
        let left = second.manager.session(&cut.id).unwrap().cap_time_left() / 60_000.0;
        assert!((19.0..=20.0).contains(&left), "{left} minutes left");
        second.manager.shutdown().await;
        cut.first.manager.shutdown().await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_run_past_its_cap_does_not_go_on() {
    local(async {
        let cut = cut_as(false, Started { caps: Some(Caps { cost: 5.0, minutes: 0.0 }), ..Started::default() }).await;
        cut.first.manager.spent_in_run(&cut.id, 7.0);
        cut.first.manager.save_now();
        let second = restarted(&cut, true).await;
        second.manager.resume_cut();
        assert_eq!((second.processes(), second.deps.cut.borrow().len()), (0, 1));
        second.manager.shutdown().await;
        cut.first.manager.shutdown().await;
    })
    .await;
}
