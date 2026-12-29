use serde_json::json;
use shared::types::{AttentionKind, ImageType, ImageUpload, OfficeEvent, RunEnd};

use super::*;

fn run(context: &Context) {
    context.session.set().info.trigger = Some(serde_json::from_value(json!({ "id": "abcdef1234", "name": "Nightly" })).unwrap());
}

fn run_end(context: &Context) -> Option<RunEnd> {
    context.info().run_end
}

/// turns a crash into an error with the stderr tail, and restarts with --resume once the conversation exists
#[tokio::test(start_paused = true)]
async fn turns_a_crash_into_an_error() {
    local(async {
        let context = Context::sent("hi");
        context.process(0).feed_part("simple-turn", 0, Some(3));
        context.process(0).exit(Some(2), None, "line one\nAPI error: overloaded\n");
        assert_eq!(context.state(), "error");
        assert!(context.info().error.unwrap().contains("overloaded"));
        context.send("again");
        assert_eq!(context.processes(), 2);
        assert!(context.process(1).launch.resume);
        assert_eq!(context.state(), "starting");
        assert!(context.info().error.is_none());
    })
    .await;
}

/// keeps using --session-id when the first process died before init (nothing to resume)
#[tokio::test(start_paused = true)]
async fn keeps_using_session_id_when_it_died_before_init() {
    local(async {
        let context = Context::sent("hi");
        context.process(0).exit(Some(1), None, "cannot start");
        context.send("retry");
        assert!(!context.process(1).launch.resume);
    })
    .await;
}

/// close() stops the process at once and marks the session closed; the next message resumes it
#[tokio::test(start_paused = true)]
async fn close_stops_the_process_at_once() {
    local(async {
        let context = Context::sent("hi");
        context.process(0).feed("simple-turn");
        context.session.clone().close(None).await;
        assert_eq!(*context.process(0).stop_calls.borrow(), [0]);
        assert_eq!(context.state(), "closed");
        context.send("back");
        assert!(context.process(1).launch.resume);
    })
    .await;
}

/// a turn that ends while the process is closing leaves the queue for the next message
#[tokio::test(start_paused = true)]
async fn keeps_the_queue_of_a_closing_session() {
    local(async {
        let context = Context::sent("one");
        context.send("two");
        let process = context.process(0);
        process.lingers.set(true);
        tokio::task::spawn_local(context.session.clone().close(None));
        wait(1).await;
        process.emit(result("cut short"));
        process.exit(Some(0), None, "");
        assert_eq!(process.sent(), ["one"], "nothing is written to a process on its way out");
        assert_eq!(context.queued(), ["two"]);
        assert_eq!(context.state(), "closed");
    })
    .await;
}

/// closing a session without a process just marks it closed
#[tokio::test(start_paused = true)]
async fn closing_without_a_process_marks_it_closed() {
    local(async {
        let context = Context::new();
        context.session.clone().close(None).await;
        assert_eq!(context.state(), "closed");
    })
    .await;
}

/// releases the process after the idle delay but stays waiting; the next message respawns it
#[tokio::test(start_paused = true)]
async fn releases_the_process_after_the_idle_delay() {
    local(async {
        let context = Context::new();
        context.deps.idle_ms.set(30);
        context.send("hi");
        context.process(0).feed("simple-turn");
        wait(150).await;
        assert!(!context.process(0).alive.get());
        assert_eq!(context.state(), "wait");
        context.send("more");
        assert_eq!(context.processes(), 2);
        assert!(context.process(1).launch.resume);
    })
    .await;
}

/// keeps a waiting session at work and its process alive while a command runs in the background, then lets it go
#[tokio::test(start_paused = true)]
async fn keeps_the_process_while_a_command_runs() {
    local(async {
        let context = Context::new();
        context.deps.idle_ms.set(30);
        context.send("render the videos");
        context.process(0).feed_part("bash-background", 0, Some(11));
        assert_eq!(context.state(), "wait");
        let background = context.info().background.unwrap();
        assert_eq!(
            background.iter().map(|task| (task.id.as_str(), task.description.as_str())).collect::<Vec<_>>(),
            [("brd1kvdrn", "Run a 12-second background sleep then echo finished")]
        );
        wait(150).await;
        assert!(context.process(0).alive.get(), "its end has to wake the session up");
        context.process(0).feed_part("bash-background", 11, None);
        assert!(context.info().background.is_none());
        wait(150).await;
        assert!(!context.process(0).alive.get(), "released once idle");
    })
    .await;
}

/// keeps the process of a session waiting for its /loop to wake it up
#[tokio::test(start_paused = true)]
async fn keeps_the_process_of_a_loop() {
    local(async {
        let context = Context::new();
        context.deps.idle_ms.set(30);
        context.send("/loop check the deploy");
        let process = context.process(0);
        let input = json!({ "delaySeconds": 1200, "prompt": "/loop check the deploy", "reason": "r" });
        process.emit(
            json!({ "type": "assistant", "parent_tool_use_id": null, "message": { "content": [{ "type": "tool_use", "id": "w1", "name": "ScheduleWakeup", "input": input }] } }),
        );
        process.emit(json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "w1", "content": "ok" }] } }));
        process.feed("simple-turn");
        assert_eq!(context.state(), "wait");
        assert_eq!(context.info().scheduled.map(|num| num.0), Some(1.0));
        wait(150).await;
        assert!(process.alive.get(), "the wake-up lives in the process");
    })
    .await;
}

/// never releases a session that is working
#[tokio::test(start_paused = true)]
async fn never_releases_a_working_session() {
    local(async {
        let context = Context::new();
        context.deps.idle_ms.set(30);
        context.send("hi");
        wait(120).await;
        assert!(context.process(0).alive.get());
    })
    .await;
}

/// interrupt() reaches the process only while a turn is running
#[tokio::test(start_paused = true)]
async fn interrupt_reaches_a_running_turn_only() {
    local(async {
        let context = Context::new();
        context.session.interrupt();
        assert_eq!(context.processes(), 0);
        context.send("work");
        context.session.interrupt(); // still starting: nothing to interrupt yet
        assert_eq!(context.process(0).interrupts.get(), 0);
        context.process(0).feed_part("simple-turn", 0, Some(3));
        context.session.interrupt();
        assert_eq!(context.process(0).interrupts.get(), 1);
    })
    .await;
}

/// a session stopping with the server is in error while it works, and keeps waiting when it waited
#[tokio::test(start_paused = true)]
async fn shutdown_stops_the_process() {
    local(async {
        let working = Context::sent("long task");
        let waiting = Context::sent("quick");
        waiting.process(0).feed("simple-turn");
        working.session.shutdown().await;
        waiting.session.shutdown().await;
        assert_eq!((working.state().as_str(), waiting.state().as_str()), ("error", "wait"));
        assert_eq!(working.info().error.as_deref(), Some(crate::i18n::st().sessions.stopped.server_stopped));
        assert_eq!((working.process(0).stop_calls.borrow().clone(), waiting.process(0).stop_calls.borrow().clone()), (vec![0], vec![500]));
    })
    .await;
}

/// a session found in a running state is in error (its process died with the server), and asks for the user
#[tokio::test(start_paused = true)]
async fn marks_a_running_session_in_error_at_startup() {
    local(async {
        let context = Context::sent("hi");
        context.process(0).feed_part("simple-turn", 0, Some(3));
        let mut saved = context.info();
        saved.permissions.clear();
        let session = Session::new(saved, Rc::new(context.deps.clone()));
        assert!(session.mark_interrupted(true));
        assert_eq!(session.snapshot().state.as_str(), "error");
        assert_eq!(context.deps.attention.borrow().clone(), [AttentionKind::Error]);
        assert!(session.snapshot().resumable);
        assert!(matches!(context.events().last(), Some(OfficeEvent::State { .. })));
    })
    .await;
}

/// a restart finds the pictures and files of the queued messages again, and they leave with them
#[tokio::test(start_paused = true)]
async fn a_restart_keeps_the_queued_attachments() {
    local(async {
        use base64::Engine;
        let context = Context::sent("hi");
        let folder = context.deps.dir.path().join("uploads").join("dddddddddddddddd");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("prices.csv"), "a;b\n").unwrap();
        let file = "dddddddddddddddd/prices.csv".to_owned();
        let image = ImageUpload { media_type: ImageType::Png, data: base64::engine::general_purpose::STANDARD.encode("a picture") };
        context.session.send("", vec![image.clone()], Vec::new(), false).unwrap();
        context.session.send("look at the prices", Vec::new(), vec![file.clone()], false).unwrap();
        let saved = crate::sessions::store::saved::parse_stored_session(&serde_json::to_value(context.info()).unwrap()).unwrap();
        let session = Session::new(saved, Rc::new(context.deps.clone()));
        session.mark_interrupted(true);
        session.restore_attachments();
        let queued = session.snapshot().queued.unwrap();
        assert_eq!(queued.iter().map(|message| (message.images, message.files)).collect::<Vec<_>>(), [(Some(Num(1.0)), None), (None, Some(Num(1.0)))]);
        assert_eq!(session.get().queued_images[&queued[0].id], [image]);
        assert_eq!(session.get().queued_files[&queued[1].id], [file]);
    })
    .await;
}

/// a restart that does not find the pictures of the queued messages: the thread says so, a message left with nothing is dropped
#[tokio::test(start_paused = true)]
async fn a_restart_loses_the_queued_attachments() {
    local(async {
        use base64::Engine;
        let context = Context::sent("hi");
        let image = ImageUpload { media_type: ImageType::Png, data: base64::engine::general_purpose::STANDARD.encode("a picture") };
        context.session.send("", vec![image.clone()], Vec::new(), false).unwrap();
        context.session.send("regarde ça", vec![image], Vec::new(), false).unwrap();
        let saved = context.info();
        assert_eq!(saved.queued.as_ref().map(Vec::len), Some(2));
        std::fs::remove_dir_all(context.deps.dir.path().join("attachments")).unwrap();
        let session = Session::new(saved, Rc::new(context.deps.clone()));
        session.restore_attachments();
        let queued = session.snapshot().queued.unwrap();
        assert_eq!(queued.iter().map(|message| (message.text.as_str(), message.images)).collect::<Vec<_>>(), [("regarde ça", None)]);
        let notes: Vec<_> = context.events().into_iter().filter_map(|ev| if let OfficeEvent::Note { text } = ev { Some(text) } else { None }).collect();
        assert!(notes.contains(&(crate::i18n::st().sessions.queued_attachments_lost)(2.0)), "{notes:?}");
    })
    .await;
}

/// puts a session to rest, releasing its process, and calls it back with a message
#[tokio::test(start_paused = true)]
async fn puts_a_session_to_rest() {
    local(async {
        let context = Context::sent("hi");
        context.process(0).feed("simple-turn");
        context.session.clone().rest().await;
        assert!(!context.process(0).alive.get());
        assert_eq!(context.info().resting, Some(true));
        context.send("back to work");
        assert!(context.info().resting.is_none());
        assert_eq!(context.process(1).sent(), ["back to work"]);
    })
    .await;
}

/// a message that cannot start a process (too many at work) leaves a resting session as it was
#[tokio::test(start_paused = true)]
async fn a_message_refused_leaves_a_resting_session() {
    local(async {
        let context = Context::sent("hi");
        context.process(0).feed("simple-turn");
        context.session.clone().rest().await;
        context.deps.max_live.set(0);
        let error = context.session.send("/compact", Vec::new(), Vec::new(), false).unwrap_err();
        assert!(error.contains("Trop de sessions au travail"), "{error}");
        assert_eq!(context.info().resting, Some(true));
        assert!(context.info().compacting.is_none());
        assert_eq!(context.queued(), ["/compact"], "what was typed is not lost");
    })
    .await;
}

/// wakes it without a message, ready again
#[tokio::test(start_paused = true)]
async fn wakes_it_without_a_message() {
    local(async {
        let context = Context::sent("hi");
        context.process(0).feed("simple-turn");
        context.session.clone().rest().await;
        context.session.call_back().unwrap();
        assert!(context.info().resting.is_none());
        assert_eq!(context.state(), "wait");
        assert!(context.process(1).sent().is_empty());
    })
    .await;
}

/// succeeded once it called finish_run, unfinished without it, and nothing for a session of the user
#[tokio::test(start_paused = true)]
async fn how_a_run_ended() {
    local(async {
        let finished = Context::new();
        run(&finished);
        finished.send("go");
        finished.session.finish_after_turn(false);
        finished.process(0).feed("simple-turn");
        assert_eq!(run_end(&finished), Some(RunEnd::Succeeded));
        let left = Context::new();
        run(&left);
        left.send("go");
        left.process(0).feed("simple-turn");
        assert_eq!(run_end(&left), Some(RunEnd::Unfinished));
        left.send("and now finish");
        assert_eq!(run_end(&left), None, "at work again: not ended");
        let plain = Context::sent("go");
        plain.process(0).feed("simple-turn");
        assert_eq!(run_end(&plain), None);
    })
    .await;
}

const HOUR: u64 = 60 * 60_000;

/// closes a run left alone for an hour, but not while its command is still at work
#[tokio::test(start_paused = true)]
async fn closes_a_run_left_alone() {
    local(async {
        let context = Context::new();
        run(&context);
        context.send("go");
        let background = |tasks: serde_json::Value| context.process(0).emit(json!({ "type": "system", "subtype": "background_tasks_changed", "tasks": tasks }));
        background(json!([{ "task_id": "b1", "task_type": "local_bash", "description": "Collect" }]));
        context.process(0).feed("simple-turn");
        wait(2 * HOUR + 1000).await;
        assert_eq!(context.state(), "wait", "its command still runs");
        background(json!([]));
        wait(HOUR + 10_000).await;
        assert_eq!(context.state(), "closed");
    })
    .await;
}

/// takes finish_run for the turn it was called in only: a turn after it is unfinished, and stays open
#[tokio::test(start_paused = true)]
async fn takes_finish_run_for_its_turn_only() {
    local(async {
        let context = Context::new();
        run(&context);
        context.send("go");
        context.session.finish_after_turn(false);
        context.process(0).feed("simple-turn");
        assert_eq!(run_end(&context), Some(RunEnd::Succeeded));
        context.send("a delegate reported back");
        context.process(0).feed("simple-turn");
        assert_eq!(run_end(&context), Some(RunEnd::Unfinished), "it did not say it is done again");
        wait(5_200).await;
        assert_eq!(context.state(), "wait", "not closed 5 s later");
    })
    .await;
}

/// keeps a run open past the hour while it watches a pull request, and closes it once none is watched
#[tokio::test(start_paused = true)]
async fn keeps_a_run_that_watches_a_pull_request() {
    local(async {
        let context = Context::new();
        run(&context);
        context.send("go");
        let link = |state: &str, watched: bool| {
            json!([{ "forge": "github", "host": "github.com", "repo": "acme/app", "number": 12, "url": "https://github.com/acme/app/pull/12",
                "title": "Fix", "state": state, "checks": "pending", "review": "none", "watched": watched, "checkedAt": 1 }])
        };
        context.session.set().info.pull_requests = Some(serde_json::from_value(link("open", true)).unwrap());
        context.process(0).feed("simple-turn");
        wait(2 * HOUR + 1000).await;
        assert_eq!(context.state(), "wait", "it waits for its checks or a review");
        context.session.set().info.pull_requests = Some(serde_json::from_value(link("merged", false)).unwrap());
        wait(HOUR + 1000).await;
        assert_eq!(context.state(), "closed");
    })
    .await;
}

/// errored when Claude Code ends the turn on an error or its process dies
#[tokio::test(start_paused = true)]
async fn errored_on_an_error_or_a_death() {
    local(async {
        let context = Context::new();
        run(&context);
        context.send("go");
        context.process(0).emit(json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "result": "API Error: 500", "duration_ms": 5 }));
        assert_eq!(run_end(&context), Some(RunEnd::Errored));
        let crashed = Context::new();
        run(&crashed);
        crashed.send("go");
        crashed.process(0).exit(Some(1), None, "boom");
        assert_eq!(crashed.state(), "error");
        assert_eq!(run_end(&crashed), Some(RunEnd::Errored));
    })
    .await;
}

/// keeps the quiet of finish_run for the turn it ends, until the next message
#[tokio::test(start_paused = true)]
async fn keeps_the_quiet_of_finish_run() {
    local(async {
        let context = Context::new();
        run(&context);
        context.send("go");
        context.session.finish_after_turn(true);
        context.process(0).feed("simple-turn");
        assert_eq!(context.state(), "wait");
        assert!(context.session.finishes_quietly(), "its end has nothing for the user");
        context.send("one more thing");
        assert!(!context.session.finishes_quietly(), "a new message: what it ends with may be for the user again");
        context.session.finish_after_turn(false);
        assert!(!context.session.finishes_quietly(), "finish_run without quiet");
    })
    .await;
}

/// a trigger's run past its time cap is closed, and says why
#[tokio::test(start_paused = true)]
async fn a_run_past_its_time_cap_is_closed() {
    local(async {
        let context = Context::new();
        run(&context);
        context.send("go");
        context.session.limit(0.0, 1.0);
        wait(61_000).await;
        assert_eq!(context.state(), "closed");
        assert_eq!(run_end(&context), Some(RunEnd::Capped));
        assert!(!context.process(0).alive.get());
        assert!(!context.deps.attention.borrow().contains(&AttentionKind::Finished));
    })
    .await;
}

/// Claude Code deleted the conversation: the session goes on in a new one, told the thread, and the message is not shown twice
#[tokio::test(start_paused = true)]
async fn starts_anew_when_the_conversation_is_gone() {
    local(async {
        let context = Context::sent("the first question");
        context.process(0).emit(init("s1"));
        context.process(0).emit(text_message("the first answer"));
        context.process(0).emit(result("the first answer"));
        context.session.release("released", None);
        context.send("go on");
        let process = context.process(1);
        assert!(process.launch.resume);
        process.emit(json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "errors": ["No conversation found with session ID: s1"], "startup_failure_reason": "resume_target_not_found" }));
        process.exit(Some(1), None, "No conversation found with session ID: s1");
        let again = context.process(2);
        assert!(!again.launch.resume && again.launch.session_id != "s1");
        let sent = again.last_sent();
        assert!(sent.contains("the first answer") && sent.ends_with("go on"), "{sent}");
        assert_eq!(sent.matches("go on").count(), 1, "{sent}");
        let shown = context.events().iter().filter(|ev| matches!(ev, OfficeEvent::Start { text, .. } if text == "go on")).count();
        assert_eq!((shown, context.info().turns.0, context.info().error), (1, 1.0, None));
        again.emit(init(&again.launch.session_id));
        again.emit(text_message("gone on"));
        again.emit(result("gone on"));
        assert_eq!(context.state(), "wait");
        context.send("next");
        assert_eq!(again.last_sent(), "next", "the thread is told once");
    })
    .await;
}

/// the conversation is found gone without a message of the user's: the next one goes to a new conversation, with the thread
#[tokio::test(start_paused = true)]
async fn starts_anew_at_the_next_message_when_nothing_was_asked() {
    local(async {
        let context = Context::sent("the first question");
        context.process(0).emit(init("s1"));
        context.process(0).emit(text_message("the first answer"));
        context.process(0).emit(result("the first answer"));
        context.session.release("released", None);
        assert!(context.session.wake());
        context.process(1).emit(json!({ "type": "result", "is_error": true, "errors": ["No conversation found with session ID: s1"] }));
        context.process(1).exit(Some(1), None, "");
        assert_eq!((context.processes(), context.state().as_str()), (2, "wait"));
        context.send("go on");
        assert!(context.process(2).last_sent().contains("the first answer"));
    })
    .await;
}
