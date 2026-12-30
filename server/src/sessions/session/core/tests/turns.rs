use serde_json::{Value, json};
use shared::types::{AttentionKind, ImageType, ImageUpload, OfficeEvent, SessionSender, SessionState};

use super::*;
use crate::files::guard::attachments::is_attachment_name;
use crate::files::guard::uploads::save_upload;
use crate::i18n::st;

fn picture() -> ImageUpload {
    use base64::Engine;
    ImageUpload { media_type: ImageType::Png, data: base64::engine::general_purpose::STANDARD.encode("a picture") }
}

/// goes starting, work, wait; records events with increasing seq; stores commands, model and quota
#[tokio::test(start_paused = true)]
async fn goes_starting_work_wait() {
    local(async {
        let context = Context::sent("ping");
        context.process(0).feed("simple-turn");
        assert_eq!(context.states(), ["starting", "work", "wait"]);
        let info = context.info();
        assert_eq!(info.turns.0, 1.0);
        assert_eq!(info.last_message, "pong");
        assert_eq!(info.last_words.as_deref(), Some("pong"));
        assert_eq!(info.active_model, "claude-haiku-5-5");
        assert!(info.resumable);
        let seqs = context.seqs();
        assert_eq!(seqs, (1..=seqs.len()).map(|seq| seq as f64).collect::<Vec<_>>());
        assert_eq!(*context.deps.commands.borrow(), ["kit:new", "kit:status", "superpowers:brainstorming", "compact"]);
        assert_eq!(context.deps.quota.borrow().as_ref().and_then(|quota| quota.five_hour).map(|num| num.0), Some(0.02));
    })
    .await;
}

/// sends the files the user uploaded as their paths, like a file dropped in the terminal
#[tokio::test(start_paused = true)]
async fn sends_uploaded_files_as_their_paths() {
    local(async {
        let context = Context::new();
        let folder = context.deps.dir.path().join("uploads");
        let id = save_upload(&folder, "notes.zip", b"PK").expect("the upload is kept");
        context.session.send("look at this", Vec::new(), vec![id.clone(), "ffffffffffffffff/gone.zip".to_owned()], false).unwrap();
        let file = folder.join(&id);
        assert_eq!(context.process(0).sent(), [format!("look at this\n\nFichier joint: {}", file.display())]);
        let files = context.events().into_iter().find_map(|ev| if let OfficeEvent::Start { files, .. } = ev { files } else { None }).unwrap();
        assert_eq!(files.iter().map(|file| (file.id.as_str(), file.name.as_str(), file.size.0)).collect::<Vec<_>>(), [(id.as_str(), "notes.zip", 2.0)]);
        assert!(context.events().iter().any(|ev| matches!(ev, OfficeEvent::Note { .. })), "a file gone since is said");
    })
    .await;
}

fn tool_use(id: &str, name: &str, input: Value) -> Value {
    json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": id, "name": name, "input": input }] } })
}

fn send_user_file(process: &FakeProcess, call: &str, file: &str, display: Option<&str>, caption: &str) {
    let mut input = json!({ "files": [file] });
    if let Some(display) = display {
        input["display"] = json!(display);
    }
    process.emit(tool_use(call, "SendUserFile", input));
    process.emit(json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": call, "content": "sent" }] },
        "tool_use_result": { "caption": caption, "attachments": [{ "path": file, "size": 20, "isImage": false, "pathValidated": true }] } }));
}

/// keeps a copy of what Claude sends and publishes: a page previewed unless sent as an attachment, an SVG as a picture
#[tokio::test]
async fn keeps_a_copy_of_what_claude_sends() {
    local(async {
        let context = Context::sent("show me");
        let folder = context.deps.dir.path().join("sent");
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["report.html", "notes.html", "flow.svg"] {
            std::fs::write(folder.join(name), format!("<!-- {name} -->")).unwrap();
        }
        let process = context.process(0);
        let path = |name: &str| folder.join(name).to_string_lossy().into_owned();
        send_user_file(&process, "f1", &path("report.html"), None, "");
        send_user_file(&process, "f2", &path("notes.html"), Some("attach"), "");
        send_user_file(&process, "f3", &path("flow.svg"), None, "");
        let url = "https://claude.ai/code/artifact/45d6ab09-7dfe-4be7-b936-67421f2ca900";
        process.emit(tool_use("a1", "Artifact", json!({ "file_path": path("report.html") })));
        process.emit(json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "a1", "content": "Published" }] },
            "tool_use_result": { "url": url, "path": path("report.html"), "title": "Report" } }));
        while !context.events().iter().any(|ev| matches!(ev, OfficeEvent::Artifact { .. })) {
            wait(5).await;
        }
        let sent: Vec<_> = context.events().into_iter().filter_map(|ev| if let OfficeEvent::Files { files, .. } = ev { Some(files) } else { None }).flatten().collect();
        assert_eq!(
            sent.iter().map(|file| (file.title.as_str(), file.image, file.page)).collect::<Vec<_>>(),
            [("report.html", false, true), ("notes.html", false, false), ("flow.svg", true, false)]
        );
        assert!(sent.iter().all(|file| file.stored.as_deref().is_some_and(is_attachment_name)));
        let artifact =
            context.events().into_iter().find_map(|ev| if let OfficeEvent::Artifact { url, title, stored, .. } = ev { Some((url, title, stored)) } else { None }).unwrap();
        assert_eq!(artifact, (url.to_owned(), "Report".to_owned(), sent[0].stored.clone()), "the same page, stored once");
    })
    .await;
}

/// keeps the whole caption of the files Claude sends
#[tokio::test]
async fn keeps_the_whole_caption() {
    local(async {
        let context = Context::sent("show me");
        let file = context.deps.dir.path().join("project-a/captioned.txt");
        std::fs::write(&file, "x").unwrap();
        let caption = format!("{} end", "c".repeat(3000));
        send_user_file(&context.process(0), "f1", &file.to_string_lossy(), None, &caption);
        let captions = || context.events().into_iter().filter_map(|ev| if let OfficeEvent::Files { caption, .. } = ev { Some(caption) } else { None }).collect::<Vec<_>>();
        while captions().is_empty() {
            wait(5).await;
        }
        assert_eq!(captions(), [Some(caption.clone())]);
    })
    .await;
}

/// goes on with the new conversation Claude Code starts on /clear, says so, and resumes it after a release
#[tokio::test(start_paused = true)]
async fn goes_on_with_the_new_conversation_after_clear() {
    local(async {
        let context = Context::new();
        context.deps.idle_ms.set(30);
        context.send("hi");
        let process = context.process(0);
        process.emit(init("s1"));
        process.emit(json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "Hello" }], "usage": { "input_tokens": 10, "output_tokens": 5 } } }));
        process
            .emit(json!({ "type": "result", "subtype": "success", "is_error": false, "result": "Hello", "duration_ms": 900, "modelUsage": { "m": { "contextWindow": 200000 } } }));
        let fill = context.info().context.unwrap();
        assert_eq!((fill.used.0, fill.max.0), (15.0, 200000.0));
        context.send("/clear");
        process.emit(init("new-conversation"));
        process.emit(result(""));
        assert_eq!(context.info().conversation_id.as_deref(), Some("new-conversation"));
        assert!(context.info().context.is_none(), "an empty context again");
        assert!(context.events().iter().any(|ev| matches!(ev, OfficeEvent::Cleared)));
        assert_eq!(context.state(), "wait", "the clearing turn ends at once");
        wait(150).await;
        context.send("again");
        let launch = &context.process(1).launch;
        assert_eq!((launch.session_id.as_str(), launch.resume), ("new-conversation", true));
    })
    .await;
}

fn ends(context: &Context) -> usize {
    context.events().iter().filter(|ev| matches!(ev, OfficeEvent::End { .. })).count()
}

/// does not end a turn on an empty result of Claude Code: the real one follows, or the session waits quietly
#[tokio::test(start_paused = true)]
async fn does_not_end_a_turn_on_an_empty_result() {
    local(async {
        let context = Context::sent("hi");
        let process = context.process(0);
        process.emit(init("s1"));
        process.emit(result(""));
        assert_eq!(context.state(), "work", "still at it");
        process.emit(init("s1"));
        process.emit(text_message("Hello"));
        process.emit(result("Hello"));
        assert_eq!(ends(&context), 1);
        assert_eq!(context.state(), "wait");
        context.send("again");
        process.emit(result(""));
        wait(80).await;
        assert_eq!(context.state(), "wait", "nothing followed: it waits");
        assert_eq!(ends(&context), 1, "and no empty turn is told");
        assert_eq!(*context.deps.attention.borrow(), [AttentionKind::Finished]);
    })
    .await;
}

/// keeps waiting while a sub-agent works in the background, and sends the queue at once when asked to, even without a turn to stop
#[tokio::test(start_paused = true)]
async fn keeps_waiting_while_a_sub_agent_works() {
    local(async {
        let context = Context::sent("hi");
        let process = context.process(0);
        process.emit(tool_use("agent-1", "Agent", json!({ "description": "research", "prompt": "go", "run_in_background": true })));
        process.emit(result("Launched."));
        assert_eq!(context.state(), "wait");
        process.emit(json!({ "type": "assistant", "parent_tool_use_id": "agent-1", "message": { "content": [{ "type": "thinking", "thinking": "" }, { "type": "tool_use", "id": "t2", "name": "Read", "input": {} }] } }));
        assert_eq!(context.state(), "wait", "the sub-agent works, the session waits for the user");
        // looks busy (a turn the CLI never ends): "send now" interrupts, then sends the queue anyway
        process.emit(text_message("On it"));
        assert_eq!(context.state(), "work");
        context.send("urgent");
        context.session.send_now().unwrap();
        assert_eq!(process.interrupts.get(), 1);
        wait(80).await;
        assert_eq!(process.sent(), ["hi", "urgent"]);
        assert!(context.info().queued.is_none());
    })
    .await;
}

/// lists a workflow's agents as its sub-agents, and keeps waiting while the workflow starts more after the turn
#[tokio::test(start_paused = true)]
async fn lists_a_workflows_agents() {
    local(async {
        let context = Context::sent("run the workflow");
        let process = context.process(0);
        let row = |index: u32, state: &str| json!({ "type": "workflow_agent", "index": index, "label": format!("step {index}"), "state": state, "promptPreview": "go" });
        let progress =
            |rows: Vec<Value>| process.emit(json!({ "type": "system", "subtype": "task_progress", "tool_use_id": "wf-1", "summary": "Checks", "workflow_progress": rows }));
        process.emit(json!({ "type": "system", "subtype": "background_tasks_changed", "tasks": [{ "task_id": "w1", "task_type": "local_workflow", "description": "Checks" }] }));
        progress(vec![row(1, "start")]);
        process.emit(result("Launched."));
        assert_eq!(context.state(), "wait");
        progress(vec![row(1, "done"), row(2, "start")]);
        assert_eq!(context.state(), "wait", "its next agent starting is not the session at work");
        assert_eq!(context.info().subagents.iter().map(|subagent| subagent.id.clone()).collect::<Vec<_>>(), ["wf-1:2"]);
        process.emit(json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "wf-1", "status": "completed", "summary": "done" }));
        assert!(context.info().subagents.is_empty());
    })
    .await;
}

/// queues the messages sent during a turn, shows them, and sends them together when it ends
#[tokio::test(start_paused = true)]
async fn queues_the_messages_sent_during_a_turn() {
    local(async {
        let context = Context::sent("one");
        context.send("two");
        context.send("three");
        assert_eq!(context.process(0).sent(), ["one"]);
        assert_eq!(context.queued(), ["two", "three"]);
        context.process(0).feed("simple-turn");
        assert_eq!(context.process(0).sent(), ["one", "two\n\nthree"]);
        assert!(context.info().queued.is_none());
        assert_eq!(context.state(), "work");
    })
    .await;
}

/// sends pictures with a message, keeps them in the attachments, and names them in the thread
#[tokio::test(start_paused = true)]
async fn sends_pictures_with_a_message() {
    local(async {
        let context = Context::new();
        context.session.send("regarde", vec![picture()], Vec::new(), false).unwrap();
        let process = context.process(0);
        assert_eq!((process.sent(), process.sent_images.borrow().clone()), (vec!["regarde".to_owned()], vec![1]));
        let images = context.events().into_iter().find_map(|ev| if let OfficeEvent::Start { images, .. } = ev { images } else { None }).unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(std::fs::read_to_string(context.deps.dir.path().join("attachments").join(&images[0])).unwrap(), "a picture");
        // during the turn: a picture alone waits in the queue (counted, not shown), then leaves with the next message
        context.session.send("", vec![picture(), picture()], Vec::new(), false).unwrap();
        context.send("et ça");
        assert_eq!(context.info().queued.unwrap()[0].images.map(|num| num.0), Some(2.0));
        process.feed("simple-turn");
        assert_eq!((process.last_sent(), process.sent_images.borrow().last().copied()), ("et ça".to_owned(), Some(2)));
    })
    .await;
}

/// sends a queued slash command on its own, and lets the user take a message back
#[tokio::test(start_paused = true)]
async fn sends_a_queued_slash_command_on_its_own() {
    local(async {
        let context = Context::sent("one");
        context.send("oops");
        context.send("/compact");
        context.send("after");
        context.session.unqueue(&context.info().queued.unwrap()[0].id);
        context.process(0).feed("simple-turn");
        assert_eq!(context.process(0).sent(), ["one", "/compact"]);
        assert_eq!(context.queued(), ["after"]);
    })
    .await;
}

/// tells when a turn ends, but not one the user stopped nor one followed at once by the queue
#[tokio::test(start_paused = true)]
async fn tells_when_a_turn_ends() {
    local(async {
        let context = Context::sent("one");
        let process = context.process(0);
        process.feed("simple-turn");
        assert_eq!(*context.deps.attention.borrow(), [AttentionKind::Finished]);
        context.send("two");
        context.send("/compact");
        process.feed_part("simple-turn", 1, None);
        assert_eq!(context.deps.attention.borrow().len(), 1, "the queued command left at once");
        context.session.interrupt();
        process.feed_part("simple-turn", 1, None);
        assert_eq!(context.deps.attention.borrow().len(), 1, "stopped by the user");
    })
    .await;
}

/// says since when a session works, through a permission on the way, and forgets it once the turn ends
#[tokio::test(start_paused = true)]
async fn says_since_when_a_session_works() {
    local(async {
        let context = Context::new();
        context.deps.clock.set(Some(1000.0));
        context.send("one");
        assert_eq!(context.info().busy_since.map(|num| num.0), Some(1000.0));
        context.deps.clock.set(Some(5000.0));
        let process = context.process(0);
        process.emit(init("s1"));
        process.emit(can_use_tool("r1", "Bash", json!({ "command": "ls" })));
        assert_eq!(context.state(), "perm");
        assert_eq!(context.info().busy_since.map(|num| num.0), Some(1000.0), "a permission does not start the clock again");
        process.feed_part("simple-turn", 1, None);
        assert_eq!(context.state(), "wait");
        assert!(context.info().busy_since.is_none());
    })
    .await;
}

/// queues a plain message sent during a turn, without stopping it
#[tokio::test(start_paused = true)]
async fn queues_a_plain_message_without_stopping_the_turn() {
    local(async {
        let context = Context::sent("one");
        context.process(0).emit(init("s1"));
        assert_eq!(context.state(), "work");
        context.send("quick question");
        assert_eq!(context.process(0).sent(), ["one"]);
        assert_eq!(context.queued(), ["quick question"]);
        assert_eq!(context.info().state, SessionState::Work, "the turn goes on");
        assert_eq!(context.process(0).interrupts.get(), 0);
    })
    .await;
}

/// sends the queue now by interrupting the turn
#[tokio::test(start_paused = true)]
async fn sends_the_queue_now() {
    local(async {
        let context = Context::sent("one");
        let process = context.process(0);
        process.feed_part("simple-turn", 0, Some(7));
        context.send("stop, do this instead");
        context.session.send_now().unwrap();
        assert_eq!(process.interrupts.get(), 1);
        process.feed_part("simple-turn", 7, None);
        assert_eq!(process.sent(), ["one", "stop, do this instead"]);
        assert!(context.info().queued.is_none());
    })
    .await;
}

/// remembers the last slash command and lists the sub-agents at work
#[tokio::test(start_paused = true)]
async fn remembers_the_last_slash_command() {
    local(async {
        let context = Context::sent("/kit:design une maquette");
        context.send("plus sombre");
        assert_eq!(context.info().command, "kit:design");
        let process = context.process(0);
        process.emit(tool_use("t1", "Agent", json!({ "subagent_type": "Explore", "description": "Look", "prompt": "Go" })));
        assert_eq!(context.info().subagents.iter().map(|each| (each.id.clone(), each.r#type.clone())).collect::<Vec<_>>(), [("t1".to_owned(), "Explore".to_owned())]);
        process.emit(
            json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": "done" }] }, "tool_use_result": { "status": "completed" } }),
        );
        assert!(context.info().subagents.is_empty());
    })
    .await;
}

/// tells the agent who writes, while the thread shows the words alone under the name of the session
#[tokio::test(start_paused = true)]
async fn shows_another_sessions_words_alone() {
    local(async {
        let sender = SessionSender { id: "s2".to_owned(), name: "Margot".to_owned() };
        let context = Context::new();
        context.session.send_from(sender.clone(), "/compact").unwrap();
        let signed = (st().prompt.from_session)("Margot", "s2");
        assert_eq!(context.process(0).sent(), [format!("{signed}/compact")]);
        assert!(context.info().compacting.is_none(), "another session runs no command here");
        let start = context.events().into_iter().find(|ev| matches!(ev, OfficeEvent::Start { .. }));
        assert_eq!(
            start,
            Some(OfficeEvent::Start { text: "/compact".to_owned(), images: None, files: None, handoff: false, quiet: false, sender: Some(sender.clone()), steered: false })
        );
        context.send("mine");
        context.session.send_from(sender, "ready?").unwrap();
        context.process(0).feed("simple-turn");
        assert_eq!(context.process(0).sent()[1..], ["mine"], "never joined to the user's words");
        assert_eq!(context.queued(), ["ready?"]);
    })
    .await;
}

fn failed(text: &str) -> Value {
    json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "result": text, "duration_ms": 900 })
}

/// after a failed turn the queue stays, a report still reaches Claude, and the user's next message takes the queue along
#[tokio::test(start_paused = true)]
async fn keeps_the_queue_after_a_failed_turn() {
    local(async {
        let context = Context::sent("one");
        let process = context.process(0);
        process.emit(init("s1"));
        process.emit(text_message("working"));
        context.send("two");
        context.send("/three");
        process.emit(failed("API Error: 529 overloaded"));
        assert_eq!((process.sent(), context.queued()), (vec!["one".to_owned()], vec!["two".to_owned(), "/three".to_owned()]));
        assert!(context.info().queued.unwrap().iter().all(|message| message.held));
        assert_eq!(context.deps.attention.borrow().len(), 1);
        context.session.send("a report", Vec::new(), Vec::new(), true).unwrap();
        assert_eq!((process.last_sent().as_str(), context.queued().len()), ("a report", 2));
        process.emit(text_message("read"));
        process.emit(result("read"));
        assert_eq!(context.queued().len(), 2, "a turn that ends well does not send them either");
        context.session.send_typed("four", Vec::new(), Vec::new()).unwrap();
        assert_eq!((process.last_sent().as_str(), context.queued()), ("two", vec!["/three".to_owned(), "four".to_owned()]));
        process.emit(text_message("done"));
        process.emit(result("done"));
        assert_eq!(process.last_sent(), "/three");
    })
    .await;
}

/// a turn the user stops leaves the queue, which leaves when they send it; "send now" stops the turn to send it
#[tokio::test(start_paused = true)]
async fn keeps_the_queue_after_a_stop() {
    local(async {
        let context = Context::sent("one");
        let process = context.process(0);
        process.emit(init("s1"));
        process.emit(text_message("working"));
        context.send("two");
        context.session.interrupt();
        process.emit(failed(""));
        assert_eq!((process.sent(), context.queued(), context.state().as_str()), (vec!["one".to_owned()], vec!["two".to_owned()], "wait"));
        context.session.send_now().unwrap();
        assert_eq!((process.last_sent().as_str(), context.queued().len()), ("two", 0));
        process.emit(text_message("working"));
        context.send("three");
        context.session.send_now().unwrap();
        process.emit(failed(""));
        assert_eq!((process.last_sent().as_str(), context.queued().len()), ("three", 0));
    })
    .await;
}
