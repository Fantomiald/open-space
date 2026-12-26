use serde_json::{Value, json};
use shared::types::{OfficeEvent, RemoteState};

use super::*;
use crate::i18n::st;

/// stops and closes a run once it has spent its cost cap, and says why
#[tokio::test(start_paused = true)]
async fn stops_a_run_past_its_cost_cap() {
    local(async {
        let context = Context::new();
        run(&context);
        context.session.limit(1.0, 0.0);
        context.send("go");
        context.process(0).emit(answer("claude-opus-5-5", 100_000, 10_000));
        assert!(context.process(0).alive.get(), "under the cap: it goes on");
        context.process(0).emit(answer("claude-opus-5-5", 0, 50_000));
        wait(20).await;
        assert!(!context.process(0).alive.get());
        assert_eq!(context.state(), "closed");
        let said = (st().sessions.capped.cost)(1.0);
        assert!(context.events().iter().any(|ev| matches!(ev, OfficeEvent::State { reason: Some(reason), .. } if *reason == said)), "the thread says it hit its cap");
        assert!(context.session.spent_so_far() >= 1.0);
    })
    .await;
}

/// a run closed by its cap stops its workers, a session sent to rest keeps them
#[tokio::test(start_paused = true)]
async fn stops_the_workers_of_a_capped_run() {
    local(async {
        let context = Context::new();
        run(&context);
        context.session.limit(1.0, 0.0);
        context.send("go");
        context.process(0).emit(answer("claude-opus-5-5", 100_000, 60_000));
        wait(20).await;
        assert_eq!(context.deps.stopped_workers.get(), 1);
        let resting = Context::open(&context.deps);
        resting.send("go", Vec::new(), Vec::new(), false).unwrap();
        resting.rest().await;
        assert_eq!(context.deps.stopped_workers.get(), 1);
    })
    .await;
}

/// is zero on a model of this computer, whatever price its name matches
#[tokio::test(start_paused = true)]
async fn spends_nothing_on_a_model_of_this_computer() {
    local(async {
        let context = Context::new();
        context.deps.costless.set(true);
        run(&context);
        context.session.limit(1.0, 0.0);
        context.send("go");
        context.process(0).emit(answer("claude-opus-5-5", 5_000_000, 1_000_000));
        wait(20).await;
        assert!(context.process(0).alive.get(), "no cost cap is reached when nothing is paid");
        assert_eq!(*context.deps.spends.borrow(), [(0.0, None)]);
    })
    .await;
}

/// what a session on an agent spends counts toward its cost cap, whatever its Claude account
#[tokio::test(start_paused = true)]
async fn counts_what_an_agent_spends_toward_the_cap() {
    local(async {
        let context = Context::new();
        on_codex(&context);
        context.session.limit(1.0, 0.0);
        context.send("go");
        context.process(0).emit(init("s1"));
        context.process(0).emit(json!({ "type": "agent_usage", "used": 5000, "size": 200_000, "cost_usd": 2, "model": "gpt-x" }));
        wait(20).await;
        assert_eq!(context.state(), "closed");
        assert_eq!(context.info().agent_cost_usd.map(|cost| cost.0), Some(2.0), "what the agent said it spent, for its context gauge");
    })
    .await;
}

fn shell_events(context: &Context) -> Vec<OfficeEvent> {
    context.events().into_iter().filter(|ev| matches!(ev, OfficeEvent::Shell { .. } | OfficeEvent::ShellDone { .. })).collect()
}

fn started(context: &Context) -> String {
    shell_events(context).iter().find_map(|ev| if let OfficeEvent::Shell { id, .. } = ev { Some(id.clone()) } else { None }).expect("the command started")
}

fn done(context: &Context) -> Value {
    serde_json::to_value(shell_events(context).iter().find(|ev| matches!(ev, OfficeEvent::ShellDone { .. })).expect("the command ended")).unwrap()
}

/// runs a "!" command in the session folder without Claude, shows it, and tells Claude with the next plain message
#[tokio::test(start_paused = true)]
async fn runs_a_command_without_claude() {
    local(async {
        let context = Context::new();
        context.session.shell("ls").await.unwrap();
        assert_eq!(shell_events(&context).len(), 2);
        assert_eq!(done(&context)["output"], json!("ran ls in project-a"));
        assert_eq!(context.processes(), 0, "no Claude for it");
        context.send("/compact");
        context.session.send_now().unwrap();
        context.process(0).feed("simple-turn");
        context.send("what do you see?");
        assert_eq!(
            context.process(0).sent(),
            ["/compact", "<bash-input>ls</bash-input>\n<bash-stdout>ran ls in project-a</bash-stdout><bash-stderr></bash-stderr>\n\nwhat do you see?"]
        );
    })
    .await;
}

/// stops a "!" command the user stops, and says it was them
#[tokio::test(start_paused = true)]
async fn stops_a_command_the_user_stops() {
    local(async {
        let context = Context::new();
        let session = context.session.clone();
        let running = tokio::task::spawn_local(async move { session.shell("wait").await });
        wait(1).await;
        context.session.stop_shell(&started(&context));
        running.await.unwrap().unwrap();
        assert_eq!((done(&context)["code"].clone(), done(&context)["byUser"].clone()), (Value::Null, json!(true)));
    })
    .await;
}

/// A command still running when the session closes is stopped, and written down before the session says it is closed.
#[tokio::test(start_paused = true)]
async fn ends_a_running_command_before_it_closes() {
    local(async {
        let context = Context::new();
        let session = context.session.clone();
        let running = tokio::task::spawn_local(async move { session.shell("wait").await });
        wait(1).await;
        context.session.clone().close(None).await;
        let events = context.events();
        let ended = events.iter().position(|ev| matches!(ev, OfficeEvent::ShellDone { .. })).expect("written down");
        let closed = events.iter().position(|ev| matches!(ev, OfficeEvent::State { .. })).expect("closed");
        assert!(ended < closed);
        running.await.unwrap().unwrap();
    })
    .await;
}

/// stops a background command when asked, and only one the session told of
#[tokio::test(start_paused = true)]
async fn stops_a_background_command_when_asked() {
    local(async {
        let context = Context::sent("sleep in the background");
        let process = context.process(0);
        process.feed_part("bash-stop-task", 0, Some(11));
        context.session.stop_task("not-a-task").await.unwrap();
        assert!(controls(&process).is_empty(), "an id the session never told of goes nowhere");
        context.session.stop_task("bgj07aynt").await.unwrap();
        assert_eq!(controls(&process), [json!({ "subtype": "stop_task", "task_id": "bgj07aynt" })]);
        process.feed_part("bash-stop-task", 11, Some(14));
        assert_eq!(context.info().background, None);
    })
    .await;
}

/// does not wake a released session up to stop a command that died with its process
#[tokio::test(start_paused = true)]
async fn does_not_wake_a_session_to_stop_a_dead_command() {
    local(async {
        let context = Context::sent("sleep in the background");
        context.process(0).feed_part("bash-stop-task", 0, Some(11));
        context.process(0).exit(Some(0), None, "");
        context.session.stop_task("bgj07aynt").await.unwrap();
        assert_eq!(context.processes(), 1, "no new process");
        assert!(controls(&context.process(0)).is_empty());
    })
    .await;
}

fn remote_calls(process: &FakeProcess) -> Vec<Value> {
    asked(process, "remote_control").iter().map(|request| request["enabled"].clone()).collect()
}

/// keeps the process of a session under Remote Control, started without a message, and lets it go once turned off
#[tokio::test(start_paused = true)]
async fn keeps_the_process_under_remote_control() {
    local(async {
        let context = Context::new();
        context.deps.idle_ms.set(30);
        context.session.set_tags(&["Création vidéos".to_owned()], false);
        context.session.set_remote(true).await.unwrap();
        assert_eq!(context.processes(), 1);
        let process = context.process(0);
        assert_eq!(asked(&process, "remote_control")[0]["name"], json!("Création vidéos - Ada"), "titled by what it is about, then who");
        assert!(process.sent().is_empty(), "no message is needed to reach it from the phone");
        let remote = context.info().remote.unwrap();
        assert_eq!((remote.url.as_str(), remote.state), ("https://claude.ai/code/session_test", RemoteState::Connecting));
        process.emit(json!({ "type": "system", "subtype": "bridge_state", "state": "connected" }));
        assert_eq!(context.info().remote.unwrap().state, RemoteState::Connected);
        process.feed("simple-turn");
        wait(150).await;
        assert!(process.alive.get(), "not released while idle");
        context.session.set_remote(false).await.unwrap();
        assert_eq!(remote_calls(&process), [json!(true), json!(false)]);
        assert_eq!(context.info().remote, None);
        wait(150).await;
        assert!(!process.alive.get());
    })
    .await;
}

/// turns Remote Control back on after a restart of the server, on the same session of claude.ai, and ends it for good when closed
#[tokio::test(start_paused = true)]
async fn reattaches_remote_control_after_a_restart() {
    local(async {
        let first = Context::new();
        first.session.set_remote(true).await.unwrap();
        assert_eq!(asked(&first.process(0), "remote_control")[0]["keep_session_on_exit"], json!(true));
        assert_eq!(first.info().remote_session.as_deref(), Some("cse_test"));
        let second = restarted(first).await;
        assert_eq!(second.info().remote_session.as_deref(), Some("cse_test"));
        second.session.set_remote(true).await.unwrap();
        assert_eq!(asked(&second.process(1), "remote_control")[0]["reattach_session_id"], json!("cse_test"), "the same conversation on the phone");
        assert_eq!(second.info().remote.unwrap().url, "https://claude.ai/code/session_test");
        second.session.clone().close(None).await;
        assert_eq!(remote_calls(&second.process(1)), [json!(true), json!(false)], "closed: Remote Control ends too");
        assert_eq!(second.info().remote_session, None);
    })
    .await;
}

/// A session of claude.ai ended meanwhile cannot be reattached to: a new one then.
#[tokio::test(start_paused = true)]
async fn starts_a_new_remote_session_when_the_old_one_is_gone() {
    local(async {
        let context = Context::new();
        context.session.set().info.remote_session = Some("cse_gone".to_owned());
        context.deps.claude.refuse("reattach");
        context.session.set_remote(true).await.unwrap();
        let asked = asked(&context.process(0), "remote_control");
        assert_eq!((asked.len(), asked[1].get("reattach_session_id")), (2, None));
        assert_eq!(context.info().remote_session.as_deref(), Some("cse_test"));
    })
    .await;
}

/// Refused, the session says why, is as it was, and its process is let go once idle.
#[tokio::test(start_paused = true)]
async fn says_why_remote_control_could_not_be_turned_on() {
    local(async {
        let context = Context::new();
        context.deps.idle_ms.set(30);
        context.deps.claude.refuse("remote_control");
        assert_eq!(context.session.set_remote(true).await, Err((st().sessions.remote_failed)("refused")));
        assert_eq!((context.info().remote, context.info().remote_session), (None, None));
        wait(150).await;
        assert!(!context.process(0).alive.get());
    })
    .await;
}

/// Turned off while still connecting, the late answer neither shows it again nor keeps a session to come back to.
#[tokio::test(start_paused = true)]
async fn stays_off_when_turned_off_while_connecting() {
    local(async {
        let context = Context::new();
        context.deps.claude.hold("remote_control");
        let session = context.session.clone();
        let on = tokio::task::spawn_local(async move { session.set_remote(true).await });
        wait(1).await;
        let session = context.session.clone();
        let off = tokio::task::spawn_local(async move { session.set_remote(false).await });
        wait(1).await;
        context.deps.claude.release();
        on.await.unwrap().unwrap();
        off.await.unwrap().unwrap();
        assert_eq!((context.info().remote, context.info().remote_session), (None, None));
    })
    .await;
}

/// Stopped before the answer (the server quits, Claude Code dies): the session of claude.ai is kept, to come back to.
#[tokio::test(start_paused = true)]
async fn keeps_the_remote_session_when_stopped_while_connecting() {
    local(async {
        let context = Context::new();
        context.session.set().info.remote_session = Some("cse_earlier".to_owned());
        context.deps.claude.hold("remote_control");
        let session = context.session.clone();
        let on = tokio::task::spawn_local(async move { session.set_remote(true).await });
        wait(1).await;
        context.session.shutdown().await;
        context.deps.claude.fail();
        assert!(on.await.unwrap().is_err());
        assert_eq!((context.info().remote, context.info().remote_session.as_deref()), (None, Some("cse_earlier")));
    })
    .await;
}

/// A Claude Code that does not answer does not hold up closing.
#[tokio::test(start_paused = true)]
async fn does_not_hang_on_a_claude_code_that_does_not_answer() {
    local(async {
        let context = Context::new();
        context.session.set_remote(true).await.unwrap();
        context.deps.claude.hold("remote_control");
        context.session.clone().close(None).await;
        assert_eq!(context.state(), "closed");
    })
    .await;
}

/// A session with a long conversation, sent to rest.
async fn rested() -> Context {
    let context = Context::sent("hi");
    let first = context.process(0);
    first.emit(init("s1"));
    first.emit(json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "Long answer" }], "usage": { "input_tokens": 120_000, "output_tokens": 500 } } }));
    first
        .emit(json!({ "type": "result", "subtype": "success", "is_error": false, "result": "Long answer", "duration_ms": 9, "modelUsage": { "m": { "contextWindow": 200_000 } } }));
    context.session.clone().rest().await;
    context
}

fn boundary() -> Value {
    json!({ "type": "system", "subtype": "compact_boundary", "compact_metadata": { "trigger": "manual", "pre_tokens": 120_000, "post_tokens": 9_000 } })
}

/// compacts a long conversation left alone, quietly, and sends a resting one back to rest
#[tokio::test(start_paused = true)]
async fn compacts_quietly_and_goes_back_to_rest() {
    local(async {
        let context = rested().await;
        let ends = || context.events().iter().filter(|ev| matches!(ev, OfficeEvent::End { .. })).count();
        let before = ends();
        assert_eq!(context.session.auto_compact("/compact keep the decisions"), Ok(true));
        let second = context.process(1);
        assert!(second.launch.resume, "the conversation goes on");
        assert_eq!(second.sent(), ["/compact keep the decisions"]);
        assert_eq!(serde_json::to_value(context.info().compacting).unwrap(), json!("auto"));
        assert_eq!(context.info().resting, Some(true), "still in the break room");
        assert!(context.session.auto_compacting());
        assert_eq!(context.session.auto_compact("/compact again"), Ok(false));
        second.emit(json!({ "type": "system", "subtype": "status", "status": "compacting" }));
        second.emit(boundary());
        second.emit(result(""));
        assert!(context.events().iter().any(|ev| matches!(ev, OfficeEvent::Compact { idle: true, .. })));
        assert_eq!(ends(), before, "no turn to read");
        assert_eq!(*second.stop_calls.borrow(), [2000], "back to rest");
        let after = context.info();
        assert_eq!((after.resting, after.compacting, context.session.auto_compacting()), (Some(true), None, false));
        assert!(after.quiet_from.unwrap().0 < after.last_seq.0, "what it wrote is nothing new");
        assert_eq!(*context.deps.attention.borrow(), [shared::types::AttentionKind::Finished], "only the real turn was told");
        assert_eq!(context.deps.failed_compactions.get(), 0);
    })
    .await;
}

/// keeps a failed idle compaction out of the thread and does not try again until a turn ends well
#[tokio::test(start_paused = true)]
async fn keeps_a_failed_compaction_out_of_the_thread() {
    local(async {
        let context = rested().await;
        let says = || context.events().iter().filter(|ev| matches!(ev, OfficeEvent::Say { .. } | OfficeEvent::End { .. })).count();
        let before = says();
        context.session.auto_compact("/compact").unwrap();
        let second = context.process(1);
        // woken up, Claude Code closes an empty turn, then the compaction's own one fails
        second.emit(result(""));
        assert!(context.session.auto_compacting(), "the empty turn is not the compaction");
        let limit = "Error during compaction: You've hit your session limit";
        second.emit(text_message(limit));
        second.emit(result(limit));
        assert_eq!(says(), before, "nothing in the thread");
        assert_eq!((context.info().compacting, context.info().resting), (None, Some(true)));
        assert_eq!(context.deps.failed_compactions.get(), 1, "the server is told, and does not try again");
    })
    .await;
}

/// a resting session called back while it compacts on its own stays awake once it is done
#[tokio::test(start_paused = true)]
async fn stays_awake_when_called_back_while_compacting() {
    local(async {
        let context = rested().await;
        context.session.auto_compact("/compact").unwrap();
        let second = context.process(1);
        context.session.call_back().unwrap();
        second.emit(boundary());
        second.emit(result(""));
        assert!(second.stop_calls.borrow().is_empty(), "called back: its process stays");
        assert_eq!((context.info().resting, context.state().as_str()), (None, "wait"));
    })
    .await;
}

/// a session on an agent is never compacted while idle
/// is skipped by the idle compaction
#[tokio::test(start_paused = true)]
async fn never_compacts_a_session_on_an_agent() {
    local(async {
        let context = Context::new();
        on_codex(&context);
        context.send("go");
        context.process(0).emit(result("ok"));
        context.session.set().info.resumable = true;
        assert_eq!(context.session.auto_compact("/compact"), Ok(false));
        assert!(!context.process(0).sent().iter().any(|text| text.starts_with("/compact")));
    })
    .await;
}

/// What is sent while it compacts waits, and leaves once the compaction is done.
#[tokio::test(start_paused = true)]
async fn takes_what_was_sent_while_it_compacted() {
    local(async {
        let context = rested().await;
        assert_eq!(context.session.auto_compact("/compact"), Ok(true));
        context.send("back");
        assert_eq!(context.queued(), ["back"], "it waits for the compaction to end");
        let second = context.process(1);
        second.emit(boundary());
        second.emit(result(""));
        assert!(second.last_sent().ends_with("back"));
        assert!(second.stop_calls.borrow().is_empty());
        assert_eq!(context.info().resting, None);
    })
    .await;
}
