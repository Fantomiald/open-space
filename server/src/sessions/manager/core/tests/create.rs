//! Creating, resuming, duplicating, and the folders that run code of their own.

use serde_json::json;
use shared::types::{ImageUpload, OfficeEvent, OwnMessage};

use super::*;
use crate::files::guard::attachments::{attachments_folder, is_attachment_name, save_attachment, sweep_attachments};
use crate::files::guard::uploads::{save_upload, sweep_uploads, uploads_folder};
use crate::i18n::st;
use crate::sessions::manager::Refused;
use crate::sessions::store::conversations::project_folder;

const HOOKS: &str = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo hi"}]}]}}"#;

fn said(refused: Refused) -> String {
    match refused {
        Refused::Said(message) => message,
        Refused::TrustNeeded { .. } => st().sessions.trust_needed.to_owned(),
    }
}

/// A conversation of Claude Code's on disk, for the folder.
fn conversation(world: &World, id: &str, lines: &[Value]) {
    let file = project_folder(&world.a(), &world.path("home")).join(format!("{id}.jsonl"));
    let text = lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

/// creates a waiting session with a first name, inside an allowed folder
#[tokio::test(start_paused = true)]
async fn creates_a_waiting_session() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let session = server.create(json!({ "cwd": world.a(), "model": "haiku" })).await;
        assert_eq!(session.state.as_str(), "wait");
        assert_eq!(session.cwd, world.a());
        assert_eq!(session.model, "haiku");
        assert!(!session.name.is_empty());
        assert_eq!(session.id.len(), 36);
        assert!(session.id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-'));
        server.manager.shutdown().await;
    })
    .await;
}

/// gives distinct names to concurrent sessions and honours an explicit name
#[tokio::test(start_paused = true)]
async fn gives_distinct_names() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let mut names = Vec::new();
        for _ in 0..6 {
            names.push(server.create(json!({ "cwd": world.a() })).await.name);
        }
        assert_eq!(distinct(names), 6);
        assert_eq!(server.create(json!({ "cwd": world.text("root"), "name": "  Max  " })).await.name, "Max");
        server.manager.shutdown().await;
    })
    .await;
}

/// refuses folders outside the roots, relative paths and missing folders
#[tokio::test(start_paused = true)]
async fn refuses_folders_outside_the_roots() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        for cwd in [world.text("home"), "project-a".to_owned(), world.text("root/ghost")] {
            let refused = server.manager.create(asked(json!({ "cwd": cwd })), Started::default()).await.expect_err("outside");
            assert_eq!(said(refused), st().sessions.outside_roots, "{cwd}");
        }
        assert!(server.manager.list().is_empty());
        server.manager.shutdown().await;
    })
    .await;
}

/// sends the first message when given one and launches with the session options
#[tokio::test(start_paused = true)]
async fn sends_the_first_message() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let session = server.create(json!({ "cwd": world.a(), "text": "/kit:new", "model": "haiku" })).await;
        assert_eq!(server.processes(), 1);
        let process = server.process(0);
        let launch = &process.launch;
        assert_eq!((launch.cwd.as_str(), launch.session_id.as_str(), launch.resume, launch.model.as_str()), (world.a().as_str(), session.id.as_str(), false, "haiku"));
        assert_eq!((launch.permission_mode.as_str(), launch.name.as_str()), ("auto", session.name.as_str()));
        assert!(launch.add_dirs[0].ends_with("uploads"), "the uploaded files are readable");
        assert!(launch.add_dirs[1].ends_with("mods"), "and the mods can be written, by the session that makes one");
        assert!(launch.env.is_empty() && launch.workers.is_empty() && launch.open_space_mcp.is_none() && launch.mcp_config.is_none());
        assert_eq!(process.sent(), ["/kit:new"]);
        assert_eq!(session.state.as_str(), "starting");
        server.manager.shutdown().await;
    })
    .await;
}

/// resumes a session that only had a number under what it was about
#[tokio::test(start_paused = true)]
async fn resumes_a_numbered_session_under_what_it_was_about() {
    local(async {
        let world = World::new();
        let id = "6d7a1f00-0000-4000-8000-000000000002";
        conversation(&world, id, &[json!({ "type": "custom-title", "customTitle": "Session 1" }), json!({ "type": "user", "message": { "content": "Corrige le bug du login" } })]);
        let server = world.server();
        server.init().await;
        server.create(json!({ "cwd": world.a(), "resumeId": id })).await;
        assert_eq!(server.find(id).title.as_deref(), Some("Corrige le bug du login"));
        let notes = server.notes(id);
        assert!(notes.iter().any(|text| text.contains("Corrige le bug du login")), "{notes:?}");
        assert!(notes.iter().all(|text| !text.contains("Session 1")), "{notes:?}");
        server.manager.shutdown().await;
    })
    .await;
}

/// gives a resumed conversation a new name when its former one was taken since
#[tokio::test(start_paused = true)]
async fn gives_a_resumed_conversation_a_new_name() {
    local(async {
        let world = World::new();
        let id = "6d7a1f00-0000-4000-8000-000000000001";
        conversation(&world, id, &[json!({ "type": "custom-title", "customTitle": "Zard" }), json!({ "type": "user", "message": { "content": "Salut" } })]);
        let server = world.server();
        server.init().await;
        server.create(json!({ "cwd": world.a(), "name": "Zard", "text": "hi" })).await;
        server.create(json!({ "cwd": world.a(), "resumeId": id })).await;
        assert_ne!(server.find(id).name, "Zard");
        let refused = server.manager.create(asked(json!({ "cwd": world.a(), "resumeId": id })), Started::default()).await.expect_err("open already");
        assert_eq!(said(refused), st().sessions.already_open);
        server.manager.shutdown().await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn brings_a_switched_off_session_back_with_its_thread() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "name": "Zard", "text": "Fais la story" })).await.id;
        server.manager.forget(&id, None).await.unwrap();
        assert!(world.path(&format!("data/logs/off/{id}.jsonl")).exists());
        conversation(&world, &id, &[json!({ "type": "custom-title", "customTitle": "Zard" }), json!({ "type": "user", "message": { "content": "Fais la story" } })]);
        server.create(json!({ "cwd": world.a(), "resumeId": id, "text": "Et en anglais ?" })).await;
        assert_eq!(server.find(&id).name, "Zard");
        assert_eq!(server.process(1).sent().last().unwrap(), "Et en anglais ?");
        let events = server.manager.log_since(&id, 0.0).events;
        assert!(events.iter().any(|logged| matches!(&logged.ev, OfficeEvent::Start { text, .. } if text == "Fais la story")), "its whole thread");
        assert!(!world.path(&format!("data/logs/off/{id}.jsonl")).exists());
        server.manager.shutdown().await;
    })
    .await;
}

/// asks first, then runs without the folder's settings, or trusts it for good
#[tokio::test(start_paused = true)]
async fn asks_first_for_a_folder_that_runs_code() {
    local(async {
        let world = World::new();
        world.write("root/project-b/.claude/settings.json", HOOKS);
        let folder = world.text("root/project-b");
        let server = world.server();
        server.init().await;
        let refused = server.manager.create(asked(json!({ "cwd": folder, "text": "hi" })), Started::default()).await.expect_err("asked first");
        assert!(matches!(&refused, Refused::TrustNeeded { cwd, code } if *cwd == folder && !code.hooks.is_empty()), "{refused:?}");
        assert!(server.manager.list().is_empty());
        let restricted = server.create(json!({ "cwd": folder, "text": "hi", "trust": "restricted" })).await;
        assert_eq!(restricted.untrusted, Some(true));
        assert!(server.last_process().launch.untrusted);
        server.create(json!({ "cwd": folder, "text": "hi", "trust": "folder" })).await;
        let again = server.create(json!({ "cwd": folder, "text": "hi" })).await;
        assert_eq!(again.untrusted, None, "trusted from now on");
        assert!(!server.last_process().launch.untrusted);
        server.manager.shutdown().await;
    })
    .await;
}

/// a linked device’s copy of a session runs without the folder’s settings once that folder runs code nobody trusted
#[tokio::test(start_paused = true)]
async fn a_devices_copy_is_restricted() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        server.done(0, "Hello");
        world.write("root/project-a/.claude/settings.json", HOOKS);
        let copy = server.manager.duplicate(&id, None, true).await.unwrap();
        assert_eq!(copy.untrusted, Some(true));
        server.send(&copy.id, "go on");
        assert!(server.last_process().launch.untrusted);
        server.manager.shutdown().await;
    })
    .await;
}

/// a linked device cannot copy a session whose folder left the allowed roots
#[tokio::test(start_paused = true)]
async fn a_device_cannot_copy_out_of_the_roots() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        server.done(0, "Hello");
        let mut config = world.config(8);
        config.roots = vec![world.path("elsewhere")];
        *server.deps.config.borrow_mut() = Rc::new(config);
        let refused = server.manager.duplicate(&id, None, true).await.expect_err("outside now");
        assert_eq!(refused, st().sessions.outside_roots);
        assert_eq!(server.manager.list().len(), 1);
        server.manager.shutdown().await;
    })
    .await;
}

/// duplicates a session: same folder and settings, its conversation forked at the first message, the original left alone
#[tokio::test(start_paused = true)]
async fn duplicates_a_session() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "hi", "model": "haiku", "effort": "high" })).await.id;
        server.process(0).emit(init(&id));
        server.process(0).emit(result("Hello"));
        let copy = server.manager.duplicate(&id, Some("Bob"), false).await.unwrap();
        assert_ne!(copy.id, id);
        assert_eq!(copy.name, "Bob");
        assert_eq!(
            (copy.cwd.as_str(), copy.model.as_str(), copy.effort.clone(), copy.fork_of.as_deref()),
            (world.a().as_str(), "haiku", server.find(&id).effort, Some(id.as_str()))
        );
        assert_eq!(server.processes(), 1, "it waits for a message");
        server.send(&copy.id, "try another way");
        let process = server.process(1);
        assert_eq!(process.launch.fork_of.as_deref(), Some(id.as_str()));
        assert_eq!(process.launch.session_id, copy.id);
        assert!(process.sent()[0].contains("Bob"), "told its new name");
        assert!(process.controls.borrow().iter().all(|request| request["subtype"] != "generate_session_title"), "a name chosen: no title replaces it");
        process.emit(init(&copy.id));
        assert_eq!(server.find(&copy.id).fork_of, None, "a fork once: its own conversation from now on");
        server.manager.shutdown().await;
    })
    .await;
}

/// tells back on a session the id a page gave its request, never on a copy of it
#[tokio::test(start_paused = true)]
async fn tells_back_the_id_of_the_request() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let session = server.create(json!({ "cwd": world.a(), "text": "hi", "ref": "asked-1" })).await;
        assert_eq!(session.r#ref.as_deref(), Some("asked-1"));
        assert_eq!(server.find(&session.id).r#ref.as_deref(), Some("asked-1"));
        server.done(0, "Hello");
        assert_eq!(server.manager.duplicate(&session.id, None, false).await.unwrap().r#ref, None);
        server.manager.shutdown().await;
    })
    .await;
}

/// never tells that id on a session refused for want of a place: the page would take it as started and drop what was typed
#[tokio::test(start_paused = true)]
async fn never_tells_the_id_of_a_refused_request() {
    local(async {
        let world = World::new();
        let server = world.server_with(1);
        server.init().await;
        server.create(json!({ "cwd": world.a(), "text": "busy" })).await;
        let refused = server.manager.create(asked(json!({ "cwd": world.a(), "text": "one more", "ref": "asked-2" })), Started::default()).await.expect_err("no place");
        assert_eq!(said(refused), (st().sessions.too_many)(1.0));
        assert!(server.deps.messages.borrow().iter().all(|message| !matches!(&message.message, OwnMessage::Session { session } if session.r#ref.is_some())));
        assert_eq!(server.manager.list().len(), 1);
        server.manager.shutdown().await;
    })
    .await;
}

/// sends the files the user uploaded as their paths, like a file dropped in the terminal
#[tokio::test(start_paused = true)]
async fn sends_uploaded_files_as_their_paths() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let upload = save_upload(&world.path("data/uploads"), "notes.zip", b"PK").unwrap();
        let session = server.create(json!({ "cwd": world.a(), "text": "look at this", "files": [upload, "ffffffffffffffff/gone.zip"] })).await;
        let file = world.path("data/uploads").join(&upload).to_string_lossy().into_owned();
        assert_eq!(server.process(0).sent(), [format!("look at this\n\n{}", (st().prompt.attached)(&[file]))]);
        let files = server.events(&session.id).into_iter().find_map(|ev| if let OfficeEvent::Start { files, .. } = ev { files } else { None }).unwrap();
        let shown: Vec<_> = files.iter().map(|file| (file.id.clone(), file.name.clone(), file.size.0)).collect();
        assert_eq!(shown, [(upload, "notes.zip".to_owned(), 2.0)], "a file gone since is left out");
        server.manager.shutdown().await;
    })
    .await;
}

/// keeps a copy of what Claude sends and publishes: a page previewed unless sent as an attachment, an SVG as a picture
#[tokio::test(start_paused = true)]
async fn keeps_a_copy_of_what_claude_sends() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "show me" })).await.id;
        let process = server.process(0);
        for name in ["report.html", "notes.html", "flow.svg"] {
            world.write(&format!("sent/{name}"), &format!("<!-- {name} -->"));
        }
        let send = |call: &str, name: &str, display: Option<&str>| {
            let file = world.text(&format!("sent/{name}"));
            let mut input = json!({ "files": [file] });
            if let Some(display) = display {
                input["display"] = json!(display);
            }
            process.emit(json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": call, "name": "SendUserFile", "input": input }] } }));
            process.emit(json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": call, "content": "sent" }] },
                "tool_use_result": { "caption": "", "attachments": [{ "path": file, "size": 20, "isImage": false, "pathValidated": true }] } }));
        };
        send("f1", "report.html", None);
        send("f2", "notes.html", Some("attach"));
        send("f3", "flow.svg", None);
        let url = "https://claude.ai/code/artifact/45d6ab09-7dfe-4be7-b936-67421f2ca900";
        let page = world.text("sent/report.html");
        process.emit(json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "a1", "name": "Artifact", "input": { "file_path": page } }] } }));
        process.emit(json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "a1", "content": "Published" }] },
            "tool_use_result": { "url": url, "path": page, "title": "Report" } }));
        let artifact = || server.events(&id).into_iter().find_map(|ev| if let OfficeEvent::Artifact { url, title, stored, .. } = ev { Some((url, title, stored)) } else { None });
        for _ in 0..500 {
            if artifact().is_some() {
                break;
            }
            wait(10).await;
        }
        let sent: Vec<_> = server.events(&id).into_iter().filter_map(|ev| if let OfficeEvent::Files { files, .. } = ev { Some(files) } else { None }).flatten().collect();
        let shown: Vec<_> = sent.iter().map(|file| (file.title.as_str(), file.image, file.page)).collect();
        assert_eq!(shown, [("report.html", false, true), ("notes.html", false, false), ("flow.svg", true, false)]);
        assert!(sent.iter().all(|file| file.stored.as_deref().is_some_and(is_attachment_name)));
        let (published, title, stored) = artifact().expect("the artifact is told");
        assert_eq!((published.as_str(), title.as_str()), (url, "Report"));
        assert_eq!(stored, sent[0].stored, "the same page, stored once");
        server.manager.shutdown().await;
    })
    .await;
}

/// keeps the whole caption of the files Claude sends
#[tokio::test(start_paused = true)]
async fn keeps_the_whole_caption() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "show me" })).await.id;
        let process = server.process(0);
        world.write("root/project-a/captioned.txt", "x");
        let file = world.text("root/project-a/captioned.txt");
        let caption = format!("{} end", "c".repeat(3000));
        process.emit(json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "f1", "name": "SendUserFile", "input": { "files": [file] } }] } }));
        process.emit(json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "f1", "content": "sent" }] },
            "tool_use_result": { "caption": caption, "attachments": [{ "path": file, "size": 1, "isImage": false, "pathValidated": true }] } }));
        let captions = || server.events(&id).into_iter().filter_map(|ev| if let OfficeEvent::Files { caption, .. } = ev { Some(caption) } else { None }).collect::<Vec<_>>();
        for _ in 0..500 {
            if !captions().is_empty() {
                break;
            }
            wait(10).await;
        }
        assert_eq!(captions(), [Some(caption)]);
        server.manager.shutdown().await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn sends_a_picture_of_the_first_message() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let image = ImageUpload { media_type: shared::types::ImageType::from("image/png"), data: "YSBwaWN0dXJl".to_owned() };
        server.create(json!({ "cwd": world.a(), "text": "regarde", "images": [image] })).await;
        assert_eq!(*server.process(0).sent_images.borrow(), [1]);
        server.manager.shutdown().await;
    })
    .await;
}

/// an agent that is not ready, or an explicit Claude, starts the session on Claude
#[tokio::test(start_paused = true)]
async fn an_agent_not_ready_starts_on_claude() {
    local(async {
        let world = World::new();
        let server = world.server();
        *server.deps.agents.borrow_mut() = Some(vec!["opencode".to_owned()]);
        server.init().await;
        let first = server.create(json!({ "cwd": world.a(), "text": "one", "provider": "kimi" })).await;
        let second = server.create(json!({ "cwd": world.a(), "text": "two", "provider": "claude" })).await;
        assert_eq!(server.find(&first.id).provider, None);
        assert_eq!(server.find(&second.id).provider, None);
        assert_eq!(server.processes(), 2);
        server.manager.shutdown().await;
    })
    .await;
}

/// a session asked on an agent that is not ready starts on Claude
#[tokio::test(start_paused = true)]
async fn a_session_asked_on_an_agent_not_ready() {
    local(async {
        let world = World::new();
        let server = world.server();
        *server.deps.agents.borrow_mut() = Some(Vec::new());
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go", "provider": "gemini" })).await.id;
        assert_eq!(server.find(&id).provider, None);
        assert_eq!(server.processes(), 1);
        server.manager.shutdown().await;
    })
    .await;
}

/// an agent asked for in a folder that was never approved starts the session on Claude, and the thread says so
#[tokio::test(start_paused = true)]
async fn an_agent_in_a_folder_never_approved() {
    local(async {
        let world = World::new();
        world.write("root/project-b/.claude/settings.json", HOOKS);
        let server = world.server();
        *server.deps.agents.borrow_mut() = Some(vec!["codex".to_owned()]);
        server.init().await;
        let id = server.create(json!({ "cwd": world.text("root/project-b"), "text": "hi", "trust": "restricted", "provider": "codex" })).await.id;
        assert_eq!(server.find(&id).provider, None);
        assert_eq!(server.processes(), 1);
        assert!(server.notes(&id).contains(&(st().sessions.agent_untrusted_start)("Codex")));
        server.manager.shutdown().await;
    })
    .await;
}

/// a run named on an agent is refused when it is not there, never started on Claude instead
#[tokio::test(start_paused = true)]
async fn a_run_on_an_agent_not_installed_is_refused() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let started = Started { provider: Some("codex".to_owned()), ..Started::default() };
        let refused = server.manager.create(asked(json!({ "cwd": world.a(), "text": "go" })), started).await.expect_err("not there");
        assert_eq!(said(refused), (st().sessions.provider_missing)("Codex"));
        assert_eq!((server.manager.list().len(), server.processes()), (0, 0));
        server.deps.no_node.borrow_mut().push("codex".to_owned());
        let started = Started { provider: Some("codex".to_owned()), ..Started::default() };
        let refused = server.manager.create(asked(json!({ "cwd": world.a(), "text": "go" })), started).await.expect_err("no Node");
        assert_eq!(said(refused), (st().sessions.provider_needs_node)("Codex"));
        server.manager.shutdown().await;
    })
    .await;
}

fn days_ago(path: &std::path::Path, days: u64) {
    let at = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
    crate::files::guard::uploads::set_modified(path, at).unwrap();
}

/// the 30 days of a thread start when its session is switched off, however long it was quiet
#[tokio::test]
async fn an_old_session_switched_off_keeps_its_thread() {
    local(async {
        let world = World::new();
        let first = world.server();
        first.init().await;
        let id = first.create(json!({ "cwd": world.a(), "name": "Zard", "text": "Fais la story" })).await.id;
        first.done(0, "Voila");
        first.manager.shutdown().await;
        days_ago(&world.path(&format!("data/logs/{id}.jsonl")), 31);
        let server = world.server();
        server.init().await;
        let conversation = server.manager.session(&id).unwrap().conversation_id();
        let gone = world.path("data/logs/off/gone.jsonl");
        world.write("data/logs/off/gone.jsonl", "{}\n");
        days_ago(&gone, 31);
        server.manager.forget(&id, None).await.unwrap();
        for _ in 0..300 {
            if !gone.exists() {
                break;
            }
            super::wait(10).await;
        }
        assert!(!gone.exists(), "the old threads were swept");
        assert!(world.path(&format!("data/logs/off/{conversation}.jsonl")).exists());
        server.manager.shutdown().await;
    })
    .await;
}

/// a sweep that read the logs before a message was sent does not take what the message carries
#[tokio::test]
async fn what_is_sent_during_a_sweep_is_kept() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "name": "Zard", "text": "un" })).await.id;
        server.process(0).emit(init("c0"));
        let data = world.path("data");
        let (uploads, pictures) = (uploads_folder(&data), attachments_folder(&data));
        let file = save_upload(&uploads, "prices.csv", b"a;b\n").unwrap();
        let image: ImageUpload = serde_json::from_value(json!({ "mediaType": "image/png", "data": "iVBORw0KGgo=" })).unwrap();
        let picture = pictures.join(save_attachment(&pictures, &image).unwrap());
        days_ago(uploads.join(&file).parent().unwrap(), 2);
        days_ago(&picture, 2);
        server.manager.send(&id, "regarde", vec![image], vec![file.clone()], false).unwrap();
        let (read_before, now) = (HashSet::new(), crate::base::now_ms());
        sweep_uploads(&uploads, &read_before, now).await.unwrap();
        sweep_attachments(&pictures, &read_before, now, &read_before).await.unwrap();
        assert_eq!((uploads.join(&file).exists(), picture.exists()), (true, true));
        server.manager.shutdown().await;
    })
    .await;
}

/// the file of a message still waiting is not swept, even past its grace
#[tokio::test]
async fn a_file_of_a_waiting_message_is_kept() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "name": "Zard", "text": "un" })).await.id;
        let other = server.create(json!({ "cwd": world.a(), "name": "Tom", "text": "deux" })).await.id;
        server.process(0).emit(init("c0"));
        while server.manager.state.borrow().sweeping {
            super::wait(10).await;
        }
        let (waiting, unused) = ("data/uploads/dddddddddddddddd", "data/uploads/eeeeeeeeeeeeeeee");
        for folder in [waiting, unused] {
            world.write(&format!("{folder}/prices.csv"), "a;b\n");
        }
        server.manager.send(&id, "regarde", Vec::new(), vec!["dddddddddddddddd/prices.csv".to_owned()], false).unwrap();
        for folder in [waiting, unused] {
            days_ago(&world.path(folder), 2);
        }
        server.manager.forget(&other, None).await.unwrap();
        for _ in 0..300 {
            if !world.path(unused).exists() {
                break;
            }
            super::wait(10).await;
        }
        assert!(!world.path(unused).exists(), "the uploads were swept");
        assert!(world.path(waiting).join("prices.csv").exists());
        server.manager.shutdown().await;
    })
    .await;
}
