//! The old `messengers.test.ts`, what of it is about links, commands, messages in, keys and the agent. What needs the news
//! or the buttons of a wait is carried with them.

use std::{rc::Rc, time::Duration};

use serde_json::{Value, json};
use shared::types::{FollowMode, MessengerProblem, PermissionPrompt};
use tokio::time::Instant;

use super::{agent, fake::*, match_by_name, mentions, question_keyboard, wait_message};
use crate::{
    base::text,
    i18n::st,
    messengers::telegram::{self, parse_command, voice::VoiceError},
};

fn jd(extra: Value) -> shared::types::SessionInfo {
    session("s1", "JD", extra)
}

// ── names, buttons, mentions ────────────────────────────────────────────────

/// matches what is typed on a phone to a name
#[test]
fn matches_what_is_typed_on_a_phone_to_a_name() {
    let triggers = ["Ticket Jira assigné".to_owned(), "Récap du matin".to_owned()];
    let found = |typed: &str| match_by_name(&triggers, String::clone, typed).map(|(item, rest)| (item.clone(), rest));
    assert_eq!(found("ticket jira assigne PROJ-12"), Some((triggers[0].clone(), "PROJ-12".to_owned())));
    assert_eq!(found("recap"), Some((triggers[1].clone(), String::new())));
    assert_eq!(found("nothing"), None);
    assert_eq!(parse_command("/run@office_bot ticket PROJ-1"), Some(("run".to_owned(), "ticket PROJ-1".to_owned())));
    assert_eq!(parse_command("hello"), None);
}

#[test]
fn takes_the_longest_name_and_no_first_word_that_two_start_with() {
    let names = ["JD".to_owned(), "JD Junior".to_owned()];
    let found = |typed: &str| match_by_name(&names, String::clone, typed).map(|(item, rest)| (item.clone(), rest));
    assert_eq!(found("jd junior go on"), Some((names[1].clone(), "go on".to_owned())));
    assert_eq!(found("jd go"), Some((names[0].clone(), "go".to_owned())));
    assert_eq!(found("j go"), None);
}

#[test]
fn finds_a_mention_of_the_user_and_nothing_inside_a_longer_name() {
    for said in ["@Sam the plan", "ok @sam.", "(@SAM)"] {
        assert!(mentions(said, "Sam"), "{said}");
    }
    for said in ["@Samuel", "me@sam.dev", "@Sam-2", "@@Sam", "Sam"] {
        assert!(!mentions(said, "Sam"), "{said}");
    }
    assert!(!mentions("@ x", " "));
}

#[test]
fn ticks_the_picked_options_and_adds_a_send_button_when_several_can_be() {
    let question = serde_json::from_value(
        json!({ "question": "Which?", "header": "", "multiSelect": true, "options": [{ "label": "Docs", "description": "" }, { "label": "Tests", "description": "" }] }),
    )
    .unwrap();
    let rows = question_keyboard("abc", &question, &["Docs".to_owned()], 1);
    let buttons: Vec<(String, String)> = rows.into_iter().flatten().map(|button| (button.text, button.callback_data)).collect();
    let expected = [("✓ Docs", "m:abc:0:1"), ("Tests", "m:abc:1:1"), (st().messengers.send, "v:abc::1")];
    assert_eq!(buttons, expected.map(|(text, data)| (text.to_owned(), data.to_owned())));
}

// ── links ───────────────────────────────────────────────────────────────────

/// links a chat by a long code only while it is fresh, and replaces it after a few wrong ones
#[tokio::test(start_paused = true)]
async fn links_a_chat_by_a_long_code_only_while_it_is_fresh() {
    local(async {
        let rig = rig();
        assert!(rig.bots.save(None, input(false)));
        let first = rig.code();
        assert!((32..=64).contains(&first.len()) && first.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte)), "{first}");
        let stranger = || json!({ "chat": { "id": 7, "type": "private" } });
        for _ in 0..5 {
            rig.fake.message("/start 123456", stranger());
        }
        until(|| rig.code() != first).await;
        let second = rig.code();
        rig.fake.message(&format!("/start {first}"), stranger());
        tokio::time::sleep(Duration::from_millis(20)).await;
        rig.host.now.set(rig.host.now.get() + 16.0 * 60.0 * 1000.0);
        rig.fake.message(&format!("/start {second}"), stranger());
        until(|| rig.code() != second).await;
        rig.fake.message(&format!("/start {}", rig.code()), json!({}));
        until(|| rig.linked()).await;
        until(|| !rig.fake.sent("sendMessage").is_empty()).await;
        let chats: Vec<Value> = rig.fake.sent("sendMessage").iter().map(|call| call.body["chat_id"].clone()).collect();
        assert_eq!(chats, [json!(42)], "only the chat with the fresh code was linked");
        assert_eq!(rig.stored()[0]["linkCode"], Value::Null);
    })
    .await;
}

/// refuses to link a group, a supergroup or a channel, and replaces the code its members could read
#[tokio::test(start_paused = true)]
async fn links_only_a_private_chat() {
    local(async {
        let rig = rig();
        assert!(rig.bots.save(None, input(false)));
        for (chat, kind) in [(-7, "group"), (-1007, "supergroup"), (-1008, "channel")] {
            let code = rig.code();
            let message = json!({ "message_id": 1, "chat": { "id": chat, "type": kind }, "text": format!("/start@office_bot {code}") });
            // what a channel posts comes under a name of its own
            rig.fake.push(if kind == "channel" { json!({ "channel_post": message }) } else { json!({ "message": message }) });
            until(|| rig.fake.sent("sendMessage").iter().any(|call| call.body["chat_id"] == chat)).await;
            assert_eq!(rig.fake.texts().pop().unwrap(), st().messengers.private_only, "{kind}");
            assert!(!rig.bots.list()[0].linked, "{kind}");
            assert_ne!(rig.code(), code, "{kind}: the others in it saw this one");
            assert_eq!(rig.stored()[0]["chatId"], Value::Null);
        }
        // a wrong code is refused the same way, and leaves the one shown
        let code = rig.code();
        rig.fake.message("/start nope", json!({ "chat": { "id": -7, "type": "group" } }));
        until(|| rig.fake.sent("sendMessage").len() == 4).await;
        assert_eq!(rig.code(), code);
        rig.fake.message(&format!("/start {code}"), json!({}));
        until(|| rig.linked()).await;
    })
    .await;
}

/// unlinks a group linked by an earlier version: nothing goes to it, and nothing it sends or taps is acted on
#[tokio::test(start_paused = true)]
async fn unlinks_a_group_linked_before() {
    local(async {
        let group = json!([{ "id": "abcdef0123456789", "kind": "telegram", "name": "Phone", "token": TOKEN, "chatId": -42, "allSessions": true, "model": "", "conversation": "of the group" }]);
        let rig = rig_on(Some(&group.to_string()));
        rig.bots.start();
        assert!(!rig.bots.list()[0].linked);
        assert!(rig.host.logged.borrow().iter().any(|line| line.contains("private")), "said in Settings > Logs");
        let wait = json!({ "requestId": "r1", "who": "JD", "tool": "Bash", "detail": "git push", "canAlways": true });
        *rig.host.sessions.borrow_mut() = vec![jd(json!({ "state": "perm", "permissions": [wait] }))];
        rig.bots.tick().await;
        rig.bots.ask_go("run", "member", "Go?").await;
        rig.bots.broadcast("news", None).await;
        assert!(rig.bots.notify(&rig.id(), Some("s1"), "hello").await.is_err());
        let chat = || json!({ "chat": { "id": -42, "type": "group" } });
        rig.fake.message("/stop JD", chat());
        rig.fake.message("do something", chat());
        rig.fake.push(json!({ "callback_query": { "id": "cb", "data": "p:any:allow", "message": { "message_id": 5, "chat": { "id": -42, "type": "group" } } } }));
        until(|| rig.fake.sent("answerCallbackQuery").len() == 1).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(rig.fake.sent("answerCallbackQuery")[0].body["text"], st().messengers.expired);
        assert!(rig.fake.sent("sendMessage").is_empty(), "{:?}", rig.fake.texts());
        assert!(rig.done().is_empty() && rig.host.asked.borrow().is_empty(), "{:?}", rig.done());
        assert_eq!((&rig.stored()[0]["chatId"], &rig.stored()[0]["conversation"]), (&Value::Null, &Value::Null));
        assert!(rig.bots.list()[0].link_code.is_some(), "the page shows a code that links a private chat");
    })
    .await;
}

/// replaces a link code from a file of before, which says nothing of its age
#[tokio::test(start_paused = true)]
async fn replaces_a_link_code_from_a_file_of_before() {
    local(async {
        let rig = rig_on(Some(&json!([{ "id": "abcdef0123456789", "kind": "telegram", "name": "Phone", "token": TOKEN, "chatId": null, "username": null, "linkCode": "123456", "allSessions": false, "model": "", "conversation": null }]).to_string()));
        rig.bots.tick().await;
        assert_ne!(rig.code(), "123456");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn keeps_the_fields_of_the_file_it_does_not_know_and_the_bot_whose_other_fields_are_odd() {
    local(async {
        let rig = rig_on(Some(
            &json!([
                { "id": "abcdef0123456789", "kind": "telegram", "name": null, "token": TOKEN, "chatId": 42, "allSessions": "yes", "model": "", "later": { "kept": [1] } },
                { "id": "no", "token": "x" },
                7,
            ])
            .to_string(),
        ));
        let bots = rig.bots.list();
        assert_eq!((bots.len(), bots[0].linked, bots[0].all_sessions), (1, true, false));
        rig.bots.set_model(&rig.id(), "opus");
        let stored = rig.stored();
        assert_eq!(stored[0]["later"], json!({ "kept": [1] }));
        assert_eq!((&stored[0]["model"], &stored[0]["chatId"], stored[0].get("markRelayed")), (&json!("opus"), &json!(42), None));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&rig.file).unwrap().permissions().mode() & 0o777, 0o600);
        }
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn adds_at_most_ten_bots_links_again_on_a_new_token_and_forgets_a_removed_one() {
    local(async {
        let rig = rig();
        assert!(!rig.bots.save(None, shared::types::MessengerInput { token: None, ..input(false) }), "a token to add one");
        assert!(!rig.bots.save(Some("unknown0"), input(false)));
        rig.link(false).await;
        let id = rig.id();
        assert!(rig.bots.save(Some(&id), input(false)), "the same token");
        assert!(rig.linked());
        let other = shared::types::MessengerInput { token: Some(format!("654321:{}", "b".repeat(35)).into()), ..input(false) };
        assert!(rig.bots.save(Some(&id), other));
        assert!(!rig.linked(), "another bot: its chat is linked again");
        for _ in 0..9 {
            assert!(rig.bots.save(None, input(false)));
        }
        assert!(!rig.bots.save(None, input(false)));
        assert_eq!(rig.bots.tokens().len(), 10);
        rig.bots.remove(&id);
        assert!(!rig.bots.has(&id));
        assert_eq!(rig.stored().as_array().unwrap().len(), 9);
    })
    .await;
}

/// links the chat and takes the new model of a bot changed without a new token
#[tokio::test(start_paused = true)]
async fn links_the_chat_and_takes_the_new_model_of_a_bot_changed() {
    local(async {
        let rig = rig();
        assert!(rig.bots.save(None, input(false)));
        let (id, code) = (rig.id(), rig.code());
        assert!(rig.bots.save(Some(&id), shared::types::MessengerInput { name: "Pocket".to_owned(), token: None, model: "opus".to_owned(), ..input(false) }));
        rig.fake.message(&format!("/start {code}"), json!({}));
        until(|| rig.linked()).await;
        rig.fake.message("il en est où JD ?", json!({}));
        until(|| rig.host.asked.borrow().len() == 1).await;
        assert_eq!(rig.host.asked.borrow()[0].0, "opus");
        assert_eq!(rig.bots.list()[0].name, "Pocket");
        assert_eq!(rig.bots.list()[0].username.as_deref(), Some("office_bot"));
        assert!(rig.fake.sent("setMyCommands").iter().any(|call| call.body.to_string().contains("\"unfollow\"")));
    })
    .await;
}

/// moves an unreadable messengers.json aside rather than writing over it
#[tokio::test(start_paused = true)]
async fn moves_an_unreadable_file_aside_rather_than_writing_over_it() {
    local(async {
        let rig = rig_on(Some(r#"[{"id": "abcdef0123456789", "token": "12"#));
        assert!(rig.bots.list().is_empty());
        let folder = rig.file.parent().unwrap();
        let names = || std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
        let aside: Vec<String> = names().into_iter().filter(|name| name.starts_with("messengers.json.corrupt-")).collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(std::fs::read_to_string(folder.join(&aside[0])).unwrap(), r#"[{"id": "abcdef0123456789", "token": "12"#);
        assert!(rig.host.logged.borrow().iter().any(|message| message.contains(&aside[0])));
        assert!(rig.bots.save(None, input(false)));
        assert_eq!(rig.stored().as_array().unwrap().len(), 1);
        assert!(!names().iter().any(|name| name.ends_with(".tmp")), "written through a temporary file, renamed");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn says_why_telegram_cannot_be_reached_until_it_answers_again() {
    local(async {
        let rig = rig();
        for (code, problem) in [(401, MessengerProblem::Token), (409, MessengerProblem::Elsewhere), (502, MessengerProblem::Network)] {
            rig.fake.down.set(Some(code));
            assert!(rig.bots.save(None, input(false)));
            let last = || rig.bots.list().pop().unwrap();
            until(|| last().problem == Some(problem.clone())).await;
            rig.fake.down.set(None);
            tokio::time::sleep(Duration::from_secs(61)).await;
            assert_eq!(last().problem, None);
        }
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn waits_before_reading_again_after_an_answer_that_is_no_list() {
    local(async {
        let rig = rig();
        rig.fake.garbled.set(true);
        assert!(rig.bots.save(None, input(false)));
        until(|| rig.bots.list()[0].problem == Some(MessengerProblem::Network)).await;
        let asked = rig.fake.polls.get();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(rig.fake.polls.get(), asked, "not hammered");
    })
    .await;
}

// ── plain words ─────────────────────────────────────────────────────────────

/// answers with the new model from the next message on, its conversation kept, even when changed on the first one
#[tokio::test(start_paused = true)]
async fn answers_with_the_new_model_from_the_next_message_on() {
    local(async {
        let rig = rig();
        rig.link(false).await;
        let (bots, id) = (Rc::downgrade(&rig.bots), rig.id());
        *rig.host.answer.borrow_mut() = Some(Rc::new(move |text: &str| {
            // its set_model, called during its turn
            if text.ends_with("passe sur opus") {
                bots.upgrade().unwrap().set_model(&id, "opus");
            }
            "ok".to_owned()
        }));
        let answers = || rig.fake.texts().iter().filter(|text| *text == "ok").count();
        rig.fake.message("passe sur opus", json!({}));
        until(|| answers() == 1).await;
        rig.fake.message("il en est où JD ?", json!({}));
        until(|| answers() == 2).await;
        let asked: Vec<(String, Option<String>)> = rig.host.asked.borrow().iter().map(|(model, _, conversation)| (model.clone(), conversation.clone())).collect();
        assert_eq!(asked, [(String::new(), None), ("opus".to_owned(), Some("c1".to_owned()))]);
        assert_eq!(rig.bots.list()[0].model, "opus");
        assert_eq!((&rig.stored()[0]["model"], &rig.stored()[0]["conversation"]), (&json!("opus"), &json!("c1")), "both kept on disk");
    })
    .await;
}

/// reach a session unchanged when they are the user's own, marked as relayed otherwise when the bot asks for it
#[tokio::test(start_paused = true)]
async fn relays_the_users_own_words_unchanged_and_marks_the_others() {
    local(async {
        let rig = rig();
        let marked = shared::types::MessengerInput { mark_relayed: Some(true), ..input(false) };
        assert!(rig.bots.save(None, marked));
        let id = rig.id();
        assert!(rig.bots.relay(&id, "go push").contains("[Relay"), "nothing heard yet");
        rig.fake.message(&format!("/start {}", rig.code()), json!({}));
        until(|| rig.linked()).await;
        rig.fake.message("Parfait, go push PROJ-12", json!({}));
        until(|| rig.host.asked.borrow().len() == 1).await;
        assert_eq!(rig.bots.relay(&id, "go  push PROJ-12"), "go  push PROJ-12");
        assert!(rig.bots.relay(&id, "ok. go push PROJ-12").starts_with("ok. go push PROJ-12\n\n[Relay"));
        assert!(rig.bots.save(Some(&id), input(false)));
        assert_eq!(rig.bots.relay(&id, "ok. go push PROJ-12"), "ok. go push PROJ-12", "off by default, as it was");
    })
    .await;
}

/// gives its agent the local time, the open sessions, the project folders and the message replied to
#[tokio::test(start_paused = true)]
async fn gives_its_agent_the_time_the_sessions_the_folders_and_the_quote() {
    local(async {
        let rig = rig();
        *rig.host.folders.borrow_mut() = vec!["/work/pilou".to_owned(), "/work/sova".to_owned()];
        *rig.host.sessions.borrow_mut() = vec![jd(json!({ "remoteSession": "cse_1" })), session("s2", "Old", json!({ "state": "closed" }))];
        rig.link(false).await;
        rig.fake.message("relance-la", json!({ "reply_to_message": { "message_id": 7, "text": "Sova a fini <script>" } }));
        until(|| rig.host.asked.borrow().len() == 1).await;
        let asked = rig.host.asked.borrow()[0].1.clone();
        assert!(asked.starts_with("<context>"), "{asked}");
        assert!(asked.contains("14:05 (Asia/Bangkok)"), "local time, never UTC: {asked}");
        assert!(asked.contains("- JD · /work/pilou · au travail · RC") && !asked.contains("Old"), "{asked}");
        assert!(asked.contains("- /work/sova"));
        assert!(asked.contains("Sova a fini  script"), "the quote cannot close the block");
        assert!(asked.ends_with("</context>\n\nrelance-la"), "{asked}");
        assert_eq!(rig.fake.sent("sendChatAction")[0].body, json!({ "chat_id": 42, "action": "typing" }));
    })
    .await;
}

/// starts a new conversation after two hours without a message
#[tokio::test(start_paused = true)]
async fn starts_a_new_conversation_after_two_hours_without_a_message() {
    local(async {
        let rig = rig();
        rig.link(false).await;
        for (after, words) in [(0.0, "un"), (60.0, "deux"), (2.0 * 60.0 + 0.001, "trois")] {
            rig.host.now.set(rig.host.now.get() + after * 60_000.0);
            let before = rig.host.asked.borrow().len();
            rig.fake.message(words, json!({}));
            until(|| rig.host.asked.borrow().len() > before).await;
        }
        let conversations: Vec<Option<String>> = rig.host.asked.borrow().iter().map(|asked| asked.2.clone()).collect();
        assert_eq!(conversations, [None, Some("c1".to_owned()), None]);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn says_nothing_more_of_a_turn_whose_bot_was_removed_meanwhile() {
    local(async {
        let rig = rig();
        rig.link(false).await;
        let (bots, id) = (Rc::downgrade(&rig.bots), rig.id());
        *rig.host.answer.borrow_mut() = Some(Rc::new(move |_: &str| {
            bots.upgrade().unwrap().remove(&id);
            "too late".to_owned()
        }));
        rig.fake.message("un", json!({}));
        until(|| rig.host.asked.borrow().len() == 1).await;
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert!(!rig.fake.said("too late"));
        assert!(rig.stored().as_array().unwrap().is_empty());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn keeps_a_file_sent_to_the_bot_for_the_session_or_the_agent_it_is_for() {
    local(async {
        let rig = rig();
        *rig.host.sessions.borrow_mut() = vec![jd(json!({}))];
        rig.link(false).await;
        rig.bots.notify(&rig.id(), Some("s1"), "Where is it?").await.unwrap();
        let note = rig.fake.sent("sendMessage")[0].id;
        rig.fake.message("", json!({ "text": null, "caption": "here", "document": { "file_id": "f1", "file_name": "spec.pdf" }, "reply_to_message": { "message_id": note } }));
        until(|| rig.done().len() == 2).await;
        assert_eq!(rig.done(), ["upload spec.pdf 5", "send s1 here 0123456789abcdef/spec.pdf"]);
        rig.fake.message("", json!({ "text": null, "photo": [{ "file_id": "f2" }] }));
        until(|| rig.host.asked.borrow().len() == 1).await;
        assert!(rig.host.asked.borrow()[0].1.contains("0123456789abcdef/photo-"), "{:?}", rig.host.asked.borrow()[0]);
    })
    .await;
}

// ── replies and notifications ───────────────────────────────────────────────

/// writes a plain text for the external program, and a reply to it reaches no session
#[tokio::test(start_paused = true)]
async fn writes_a_plain_text_whose_reply_reaches_no_session() {
    local(async {
        let rig = rig();
        *rig.host.sessions.borrow_mut() = vec![jd(json!({}))];
        rig.link(false).await;
        rig.bots.notify(&rig.id(), None, "Deploy finished").await.unwrap();
        let note = rig.fake.sent("sendMessage")[0].clone();
        assert_eq!(note.body["text"], "Deploy finished");
        rig.fake.reply("thanks", note.id);
        until(|| rig.host.asked.borrow().len() == 1).await;
        assert!(rig.done().is_empty(), "no session got the reply");
        assert!(rig.host.asked.borrow()[0].1.contains("thanks"), "it went to the bot's own agent");
        assert_eq!(rig.bots.notify(&rig.id(), Some("gone"), "x").await, Err(st().messengers.session_gone.to_owned()));
        assert_eq!(rig.bots.notify("unknown0", None, "x").await, Err(st().messengers.not_linked.to_owned()));
    })
    .await;
}

/// writes what a session notifies, and sends the reply back to that session
#[tokio::test(start_paused = true)]
async fn writes_what_a_session_notifies_and_sends_the_reply_back() {
    local(async {
        let rig = rig();
        *rig.host.sessions.borrow_mut() = vec![jd(json!({}))];
        rig.link(false).await;
        rig.bots.notify(&rig.id(), Some("s1"), "Quelle branche ?").await.unwrap();
        let note = rig.fake.sent("sendMessage")[0].clone();
        assert_eq!(note.body["text"], "JD : Quelle branche ?");
        rig.fake.reply("main", note.id);
        until(|| rig.done().contains(&"send s1 main ".to_owned())).await;
        until(|| rig.fake.said(&(st().messengers.passed)("JD"))).await;
        rig.fake.failing.borrow_mut().push("sendMessage");
        assert_eq!(rig.bots.notify(&rig.id(), Some("s1"), "encore").await, Err(st().messengers.not_sent.to_owned()));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn says_why_a_reply_did_not_reach_its_session() {
    local(async {
        let rig = rig();
        *rig.host.sessions.borrow_mut() = vec![jd(json!({}))];
        rig.link(false).await;
        rig.bots.notify(&rig.id(), Some("s1"), "?").await.unwrap();
        let note = rig.fake.sent("sendMessage")[0].id;
        rig.fake.reply("refuse me", note);
        until(|| rig.fake.said("the session is closed")).await;
        assert!(!rig.fake.said(&(st().messengers.passed)("JD")));
        rig.host.sessions.borrow_mut().clear();
        rig.fake.reply("main", note);
        until(|| rig.fake.said(st().messengers.session_gone)).await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn tells_every_linked_chat_but_the_one_that_follows_the_failed_session() {
    local(async {
        let rig = rig();
        *rig.host.sessions.borrow_mut() = vec![jd(json!({ "state": "error" }))];
        rig.link(false).await;
        rig.bots.broadcast("Pipeline KO", Some("s1")).await;
        assert_eq!(rig.fake.texts(), ["Pipeline KO"]);
        rig.fake.reply("why?", rig.fake.sent("sendMessage")[0].id);
        until(|| rig.done() == ["send s1 why? "]).await;
        rig.bots.set_follow(&rig.id(), "s1", FollowMode::Follow);
        rig.fake.calls.borrow_mut().clear();
        rig.bots.broadcast("Pipeline KO", Some("s1")).await;
        assert!(rig.fake.texts().is_empty(), "told its error already");
    })
    .await;
}

/// logs a message Telegram refused
#[tokio::test(start_paused = true)]
async fn logs_a_message_telegram_refused() {
    local(async {
        let rig = rig();
        rig.link(false).await;
        rig.fake.failing.borrow_mut().push("sendMessage");
        rig.bots.test(&rig.id()).await;
        assert!(rig.host.logged.borrow().iter().any(|message| message.starts_with("messengers: cannot send")));
        assert!(!rig.host.logged.borrow().iter().any(|message| message.contains(TOKEN)));
    })
    .await;
}

// ── commands ────────────────────────────────────────────────────────────────

/// Sends a command, then gives what the bot answered.
async fn said(rig: &Rig, command: &str) -> String {
    let before = rig.fake.sent("sendMessage").len();
    rig.fake.message(command, json!({}));
    until(|| rig.fake.sent("sendMessage").len() > before).await;
    rig.fake.texts().pop().unwrap_or_default()
}

#[tokio::test(start_paused = true)]
async fn lists_stops_follows_and_starts_sessions_by_command() {
    local(async {
        let rig = rig();
        let words = &st().messengers;
        *rig.host.sessions.borrow_mut() =
            vec![jd(json!({ "trigger": { "id": "t1", "name": "Manager" }, "remoteSession": "cse_1" })), session("s2", "Old", json!({ "state": "closed" }))];
        rig.link(false).await;
        assert_eq!(said(&rig, "/sessions").await, "JD · au travail · pilou · Manager · RC");
        assert_eq!(said(&rig, "/stop jd").await, (words.stopped)("JD"));
        assert_eq!(said(&rig, "/remote jd").await, (words.remote_on)("JD"));
        assert_eq!(said(&rig, "/follow jd").await, (words.following)("JD"));
        assert_eq!(said(&rig, "/mute jd").await, (words.muted)("JD"));
        assert_eq!(said(&rig, "/unfollow jd").await, (words.unfollowed)("JD"));
        assert_eq!(said(&rig, "/stop nobody").await, (words.which_session)(&["JD".to_owned()]));
        assert_eq!(rig.done(), ["stop s1", "remote s1 true"]);
        assert_eq!(said(&rig, "/new pilou do it").await, (words.session_started)("Ana", "pilou"));
        assert_eq!(said(&rig, "/new pilou fail").await, "too many sessions");
        assert_eq!(said(&rig, "/new pilou").await, (words.which_folder)(&["pilou".to_owned()]));
        for help in ["/help", "/start", "/nope"] {
            assert_eq!(said(&rig, help).await, words.help);
        }
        rig.host.sessions.borrow_mut().clear();
        assert_eq!(said(&rig, "/sessions").await, words.no_sessions);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn runs_a_trigger_by_command_and_says_what_became_of_it() {
    local(async {
        let rig = rig();
        let words = &st().messengers;
        *rig.host.triggers.borrow_mut() = vec![trigger("t1", "Ticket Jira")];
        rig.link(false).await;
        for (outcome, error, expected) in [
            ("started", None, (words.run_started)("Ticket Jira")),
            ("script", None, (words.run_started)("Ticket Jira")),
            ("queued", None, (words.run_queued)("Ticket Jira")),
            ("failed", Some("no folder"), (words.run_failed)("Ticket Jira", "no folder")),
            ("skipped", None, (words.run_failed)("Ticket Jira", "skipped")),
        ] {
            *rig.host.fire.borrow_mut() =
                Some(serde_json::from_value(json!({ "id": outcome, "triggerId": "t1", "at": 0, "source": "manual", "outcome": outcome, "error": error })).unwrap());
            assert_eq!(said(&rig, "/run ticket jira PROJ-12").await, expected);
        }
        assert_eq!(rig.done()[0], "fire t1 PROJ-12");
        assert_eq!(said(&rig, "/run nothing").await, (words.which_trigger)(&["Ticket Jira".to_owned()]));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn forgets_the_conversation_on_reset() {
    local(async {
        let rig = rig();
        rig.link(false).await;
        rig.fake.message("un", json!({}));
        until(|| rig.fake.said("ok")).await;
        assert_eq!(rig.stored()[0]["conversation"], "c1");
        assert_eq!(said(&rig, "/reset").await, st().messengers.reset);
        assert_eq!(rig.stored()[0]["conversation"], Value::Null);
    })
    .await;
}

// ── keys given by replying to the bot ───────────────────────────────────────

const WHY: &str = "to deploy the preview";
const VALUE: &str = "made-up-value-7f3a";

fn ask(names: &[&str]) -> PermissionPrompt {
    permission(json!({ "requestId": "k1", "who": "chef", "tool": "os-secret", "detail": WHY, "canAlways": false, "secrets": names }))
}

fn permission(extra: Value) -> PermissionPrompt {
    let mut wait = json!({ "requestId": "r1", "who": "JD", "tool": "Bash", "detail": "the start only…", "canAlways": true });
    for (name, value) in extra.as_object().into_iter().flatten() {
        wait[name] = value.clone();
    }
    serde_json::from_value(wait).expect("a permission")
}

/// says what the Mac's apps and a tool's sign-in ask for in words, not by the tool's name
#[test]
fn says_in_words_what_the_tools_that_reach_the_computer_ask() {
    for (tool, words) in [("mcp__open-space__use_mac_apps", st().messengers.use_mac_apps), ("mcp__open-space__connect_tool", st().messengers.connect_tool)] {
        let text = wait_message(&jd(json!({})), &permission(json!({ "tool": tool })), "a", None, 0).text;
        assert!(text.contains(words) && !text.contains(tool), "{text}");
    }
}

/// A linked bot with the request of a session that waits for the keys `names` in its chat.
async fn key_wait(names: &[&str]) -> (Rig, i64) {
    let rig = rig();
    *rig.host.sessions.borrow_mut() = vec![jd(json!({ "state": "perm", "permissions": [ask(names)] }))];
    rig.link(true).await;
    rig.send_waits().await;
    let request = rig.fake.sent("sendMessage").pop().expect("the wait is sent");
    assert!(request.body["text"].as_str().unwrap().contains(WHY));
    (rig, request.id)
}

/// Replies to the request (message 900 unless `extra` says), then waits for the bot to answer.
async fn reply(rig: &Rig, request: i64, text: &str, extra: Value) {
    let answers = || rig.fake.sent("sendMessage").len() + rig.fake.sent("editMessageText").len();
    let before = answers();
    let mut message = json!({ "message_id": 900, "reply_to_message": { "message_id": request } });
    for (name, value) in extra.as_object().into_iter().flatten() {
        message[name] = value.clone();
    }
    rig.fake.message(text, message);
    until(|| answers() > before).await;
}

/// Whether `value` reached a call to Telegram (the bot's messages included).
fn leaked(rig: &Rig, value: &str) -> bool {
    rig.fake.calls.borrow().iter().any(|call| call.body.to_string().contains(value))
}

/// Whether nothing but Telegram and the key store saw the reply: no session, agent, upload nor log.
fn kept_to_the_keys(rig: &Rig) -> bool {
    rig.done().is_empty() && rig.host.asked.borrow().is_empty() && rig.host.logged.borrow().is_empty()
}

fn deleted(rig: &Rig) -> Vec<Value> {
    rig.fake.sent("deleteMessage").iter().map(|call| call.body.clone()).collect()
}

/// names the keys asked and what they are for, without buttons
#[test]
fn names_the_keys_asked_and_what_they_are_for() {
    let session = jd(json!({}));
    let one = wait_message(&session, &ask(&["GEMINI_API_KEY"]), "a", None, 0);
    assert!(one.text.contains("GEMINI_API_KEY") && one.text.contains(WHY), "{}", one.text);
    assert!(one.buttons.is_empty());
    let two = wait_message(&session, &ask(&["GEMINI_API_KEY", "STRIPE_KEY"]), "b", None, 0);
    assert!(two.text.find("GEMINI_API_KEY") < two.text.find("STRIPE_KEY") && two.text.contains(WHY), "{}", two.text);
    assert_ne!(two.text.replace("GEMINI_API_KEY, STRIPE_KEY", ""), one.text.replace("GEMINI_API_KEY", ""), "several keys: one value per line");
    let saved = permission(json!({ "secrets": [], "keys": { "stored": [{ "name": "OLD_KEY", "scope": "all" }] } }));
    assert_eq!(wait_message(&session, &saved, "c", None, 0).text, (st().messengers.keys_in_page)("JD", &["OLD_KEY".to_owned()]));
}

/// gives a value replied to the request to the session's keys, deletes it from the chat, and tells no one else
#[tokio::test(start_paused = true)]
async fn gives_a_value_replied_to_the_keys_and_tells_no_one_else() {
    local(async {
        let (rig, request) = key_wait(&["GEMINI_API_KEY"]).await;
        assert!(rig.fake.sent("sendMessage")[0].body["reply_markup"].is_null());
        reply(&rig, request, &format!("  {VALUE}  "), json!({})).await;
        assert_eq!(*rig.host.given.borrow(), [("s1".to_owned(), "k1".to_owned(), vec![("GEMINI_API_KEY".to_owned(), VALUE.to_owned())])]);
        until(|| deleted(&rig) == [json!({ "chat_id": 42, "message_id": 900 })]).await;
        assert!(kept_to_the_keys(&rig), "neither the session, nor the agent, nor the log");
        assert!(!leaked(&rig, VALUE));
        let settled = rig.fake.sent("editMessageText");
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].body["message_id"], request);
        assert!(settled[0].body["text"].as_str().unwrap().ends_with(&(st().messengers.keys_given)(&["GEMINI_API_KEY".to_owned()], &[], "Telegram")));
        rig.bots.tick().await;
        assert_eq!(rig.fake.sent("editMessageText").len(), 1, "settled once");
    })
    .await;
}

/// takes several keys one per line, in the order asked
#[tokio::test(start_paused = true)]
async fn takes_several_keys_one_per_line_in_the_order_asked() {
    local(async {
        let (rig, request) = key_wait(&["GEMINI_API_KEY", "STRIPE_KEY"]).await;
        reply(&rig, request, "made-up-gemini\n\n  made-up-stripe \n", json!({})).await;
        let entries = [("GEMINI_API_KEY", "made-up-gemini"), ("STRIPE_KEY", "made-up-stripe")].map(|(name, value)| (name.to_owned(), value.to_owned()));
        assert_eq!(rig.host.given.borrow()[0].2, entries);
        assert!(kept_to_the_keys(&rig));
        assert!(!leaked(&rig, "made-up-gemini") && !leaked(&rig, "made-up-stripe"));
    })
    .await;
}

/// keeps nothing when the lines are not as many as the keys, and still deletes the message
#[tokio::test(start_paused = true)]
async fn keeps_nothing_when_the_lines_are_not_as_many_as_the_keys() {
    local(async {
        let (rig, request) = key_wait(&["GEMINI_API_KEY", "STRIPE_KEY"]).await;
        reply(&rig, request, VALUE, json!({})).await;
        assert!(rig.host.given.borrow().is_empty());
        until(|| deleted(&rig).len() == 1).await;
        let told = rig.fake.sent("sendMessage").pop().unwrap();
        assert_eq!(told.body["text"], (st().messengers.key_count)(2.0));
        // an answer to the user's message would quote the value
        assert_eq!(told.body["reply_parameters"], json!({ "message_id": request, "allow_sending_without_reply": true }));
        assert!(kept_to_the_keys(&rig));
        assert!(!leaked(&rig, VALUE));
    })
    .await;
}

/// deletes a reply that comes once the key is no longer awaited, and passes it to no one
#[tokio::test(start_paused = true)]
async fn deletes_a_reply_once_the_key_is_no_longer_awaited() {
    local(async {
        let (rig, request) = key_wait(&["GEMINI_API_KEY"]).await;
        // given in Snowkite, before the bot looked again
        rig.host.sessions.borrow_mut()[0].permissions.clear();
        reply(&rig, request, VALUE, json!({})).await;
        // and once the bot has settled its message
        rig.bots.tick().await;
        reply(&rig, request, "made-up-later", json!({ "message_id": 901 })).await;
        assert!(rig.host.given.borrow().is_empty());
        until(|| deleted(&rig).len() == 2).await;
        assert_eq!(deleted(&rig).iter().map(|body| body["message_id"].clone()).collect::<Vec<_>>(), [900, 901]);
        assert_eq!(rig.fake.texts()[rig.fake.texts().len() - 2..], [st().messengers.key_gone, st().messengers.key_gone]);
        assert!(kept_to_the_keys(&rig), "not routed to the session");
        assert!(!leaked(&rig, VALUE) && !leaked(&rig, "made-up-later"));
    })
    .await;
}

/// deletes a reply to a request sent before Snowkite restarted, and passes it to no one
#[tokio::test(start_paused = true)]
async fn deletes_a_reply_to_a_request_sent_before_a_restart() {
    local(async {
        let (rig, request) = key_wait(&["GEMINI_API_KEY"]).await;
        rig.bots.stop();
        // the session that waited is gone with the restart
        rig.host.sessions.borrow_mut()[0].permissions.clear();
        let restarted = open(rig.file.clone(), &rig.fake, &rig.host);
        restarted.start();
        reply(&rig, request, VALUE, json!({})).await;
        assert!(rig.host.given.borrow().is_empty());
        until(|| deleted(&rig).len() == 1).await;
        assert_eq!(rig.fake.texts().pop().unwrap(), st().messengers.key_gone);
        assert!(kept_to_the_keys(&rig), "not passed to the agent");
        assert!(!leaked(&rig, VALUE));
        restarted.stop();
    })
    .await;
}

/// asks the user to delete the reply when Telegram does not let the bot
#[tokio::test(start_paused = true)]
async fn asks_the_user_to_delete_the_reply_when_the_bot_cannot() {
    local(async {
        let (rig, request) = key_wait(&["GEMINI_API_KEY"]).await;
        rig.fake.failing.borrow_mut().push("deleteMessage");
        reply(&rig, request, VALUE, json!({})).await;
        until(|| rig.fake.said(st().messengers.key_not_deleted)).await;
        assert_eq!(rig.host.given.borrow().len(), 1, "the key is kept all the same");
        assert!(!leaked(&rig, VALUE));
    })
    .await;
}

/// keeps a command replied to the request a command
#[tokio::test(start_paused = true)]
async fn keeps_a_command_replied_to_the_request_a_command() {
    local(async {
        let (rig, request) = key_wait(&["GEMINI_API_KEY"]).await;
        reply(&rig, request, "/sessions", json!({})).await;
        assert!(rig.host.given.borrow().is_empty());
        assert!(deleted(&rig).is_empty());
        assert!(rig.fake.texts().pop().unwrap().starts_with("JD · "));
    })
    .await;
}

/// says a key was refused without repeating it, and that a file is no key
#[tokio::test(start_paused = true)]
async fn says_a_key_was_refused_without_repeating_it() {
    local(async {
        let (rig, request) = key_wait(&["GEMINI_API_KEY"]).await;
        rig.host.refuse_keys.set(true);
        reply(&rig, request, VALUE, json!({})).await;
        assert_eq!(rig.host.given.borrow().len(), 1);
        assert_eq!(rig.fake.texts().pop().unwrap(), st().messengers.key_refused);
        reply(&rig, request, "", json!({ "message_id": 901, "text": null, "photo": [{ "file_id": "f1" }] })).await;
        assert_eq!(rig.fake.texts().pop().unwrap(), st().messengers.key_as_text);
        assert_eq!(rig.host.given.borrow().len(), 1);
        until(|| deleted(&rig).len() == 2).await;
        assert!(kept_to_the_keys(&rig), "the file is not kept either");
        assert!(!leaked(&rig, VALUE));
    })
    .await;
}

/// takes a reply to the first message of a long request for keys as keys, and deletes it: ${name}
#[tokio::test(start_paused = true)]
async fn takes_a_reply_to_the_first_message_of_a_long_request_for_keys() {
    local(async {
        for (refused, early) in [(false, false), (true, false), (false, true)] {
            let rig = rig();
            let wait = permission(json!({ "tool": "os-secret", "detail": long(9000, "w"), "canAlways": false, "secrets": ["API_KEY"] }));
            *rig.host.sessions.borrow_mut() = vec![jd(json!({ "state": "perm", "permissions": [wait] }))];
            rig.link(true).await;
            if refused {
                rig.fake.refuse.set(Some(|text| text.starts_with("2/3")));
            }
            let sending = tokio::task::spawn_local({
                let (bots, id, session) = (rig.bots.clone(), rig.id(), rig.host.sessions.borrow()[0].clone());
                async move { bots.send_wait(&id, &session, &session.permissions[0], &format!("{id}|s1|r1")).await }
            });
            if early {
                until(|| rig.fake.texts().len() == 1).await;
            } else {
                until(|| sending.is_finished()).await;
            }
            rig.fake.message("made-up-value", json!({ "message_id": 900, "reply_to_message": { "message_id": rig.fake.got()[0].id } }));
            until(|| deleted(&rig).len() == 1 && rig.fake.sent("editMessageText").len() == 1).await;
            sending.await.unwrap().unwrap();
            assert!(buttoned(&rig.fake).is_empty());
            assert_eq!(deleted(&rig)[0], json!({ "chat_id": 42, "message_id": 900 }));
            assert_eq!(rig.fake.sent("editMessageText")[0].body["message_id"], rig.fake.got().last().unwrap().id, "said on the last message");
            assert_eq!(rig.host.given.borrow()[0].2, [("API_KEY".to_owned(), "made-up-value".to_owned())]);
            assert!(rig.done().is_empty() && rig.host.asked.borrow().is_empty(), "passed to no one");
        }
    })
    .await;
}

// ── requests, whole or not at all ───────────────────────────────────────────

/// A linked bot whose session waits for `wait`, its request not sent yet.
async fn waiting(wait: PermissionPrompt) -> Rig {
    let rig = rig();
    *rig.host.sessions.borrow_mut() = vec![jd(json!({ "state": "perm", "permissions": [wait] }))];
    rig.link(true).await;
    rig
}

fn head() -> String {
    format!("{}\n", (st().messengers.permission)("JD", "Bash", ""))
}

fn title() -> String {
    (st().messengers.permission)("JD", "Bash", "")
}

/// A permission whose message is `length` characters.
fn command(length: usize) -> PermissionPrompt {
    permission(json!({ "detail": long(length - text::len(&head()), "w") }))
}

/// sends a request of 4,096 characters as one message, Allow, Deny and Always under it
#[tokio::test(start_paused = true)]
async fn sends_a_request_of_4096_characters_as_one_message() {
    local(async {
        let wait = command(4096);
        let detail = wait.detail.clone();
        let rig = waiting(wait).await;
        rig.send_waits().await;
        assert_eq!(rig.fake.texts(), [format!("{}{detail}", head())]);
        let buttons: Vec<Value> = rig.fake.got()[0].body["reply_markup"]["inline_keyboard"][0].as_array().unwrap().iter().map(|button| button["text"].clone()).collect();
        assert_eq!(buttons, [st().messengers.allow, st().messengers.deny, st().messengers.always]);
    })
    .await;
}

/// sends a request ${name} in numbered messages, buttons under the last only, nothing lost
#[tokio::test(start_paused = true)]
async fn sends_a_long_request_in_numbered_messages() {
    local(async {
        for wait in [command(4097), command(20_000), permission(json!({ "detail": "👨‍👩‍👧‍👦".repeat(900) }))] {
            let detail = wait.detail.clone();
            let rig = waiting(wait).await;
            rig.send_waits().await;
            let texts = rig.fake.texts();
            assert_eq!(joined(&texts), format!("{}{detail}", head()));
            assert!(texts.iter().all(|each| text::len(each) <= telegram::MAX_TEXT && !each.contains('\u{fffd}')));
            assert_eq!(numbers(&texts), (1..=texts.len()).map(|at| format!("{at}/{}", texts.len())).collect::<Vec<_>>());
            assert_eq!(buttoned(&rig.fake).iter().map(|call| call.id).collect::<Vec<_>>(), [rig.fake.got().last().unwrap().id]);
        }
    })
    .await;
}

/// shows the detail of a request the server has no whole text for
#[tokio::test(start_paused = true)]
async fn shows_the_detail_when_there_is_no_whole_text() {
    local(async {
        let rig = waiting(permission(json!({}))).await;
        rig.send_waits().await;
        assert_eq!(rig.fake.texts(), [format!("{}the start only…", head())]);
    })
    .await;
}

/// sends a request again when its first message is refused, saying nothing of it
#[tokio::test(start_paused = true)]
async fn sends_a_request_again_when_its_first_message_is_refused() {
    local(async {
        let rig = waiting(command(9000)).await;
        rig.fake.refuse.set(Some(|text| text.starts_with("1/3")));
        rig.send_waits().await;
        assert_eq!(rig.fake.texts().len(), 1);
        rig.fake.refuse.set(None);
        rig.fake.calls.borrow_mut().clear();
        rig.send_waits().await;
        assert_eq!(numbers(&rig.fake.texts()), ["1/3", "2/3", "3/3"]);
    })
    .await;
}

/// takes a huge request to its file without cutting it all first
#[tokio::test(start_paused = true)]
async fn takes_a_huge_request_to_its_file_without_cutting_it() {
    local(async {
        // cutting all of this takes seconds, in which the server answers nothing
        let huge = "[".repeat(60_000);
        let rig = waiting(permission(json!({ "detail": huge }))).await;
        let started = std::time::Instant::now();
        rig.send_waits().await;
        rig.bots.notify(&rig.id(), Some("s1"), &huge).await.unwrap();
        // room for a debug build on a busy computer
        assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
        let methods: Vec<String> = rig.fake.calls.borrow().iter().map(|call| call.method.clone()).collect();
        assert_eq!(methods, ["sendText", "sendMessage", "sendMessage", "sendText"]);
        assert_eq!(rig.fake.calls.borrow()[0].body["name"], "request.txt");
        assert_eq!(rig.fake.calls.borrow()[1].body["text"], format!("{}\n\n{}", title(), st().messengers.in_file_above));
        assert_eq!(rig.fake.calls.borrow()[3].body["content"], format!("JD : {huge}"));
    })
    .await;
}

/// offers no Allow when the file is refused
#[tokio::test(start_paused = true)]
async fn offers_no_allow_when_the_file_is_refused() {
    local(async {
        let rig = waiting(command(40_000)).await;
        rig.fake.failing.borrow_mut().push("sendText");
        rig.send_waits().await;
        rig.send_waits().await;
        let methods: Vec<String> = rig.fake.calls.borrow().iter().map(|call| call.method.clone()).collect();
        assert_eq!(methods, ["sendText", "sendMessage"]);
        assert_eq!(rig.fake.texts(), [format!("{}\n\n{}", title(), st().messengers.not_whole)]);
        assert!(buttoned(&rig.fake).is_empty());
    })
    .await;
}

/// passes a reply to any of its messages to the session
#[tokio::test(start_paused = true)]
async fn passes_a_reply_to_any_of_its_messages_to_the_session() {
    local(async {
        let rig = waiting(command(9000)).await;
        rig.send_waits().await;
        rig.fake.reply("why all this?", rig.fake.got()[0].id);
        until(|| rig.done() == ["send s1 why all this? "]).await;
    })
    .await;
}

// ── a pipeline member's go ──────────────────────────────────────────────────

/// asks with Go and No buttons, keeps the words replied to it, and gives them with the answer once
#[tokio::test(start_paused = true)]
async fn asks_a_go_and_gives_the_words_replied_with_the_answer_once() {
    local(async {
        let rig = rig();
        rig.link(true).await;
        rig.bots.ask_go("run1", "m4", "App: Lina waits for your go to start.").await;
        let ask = rig.fake.sent("sendMessage")[0].clone();
        assert_eq!(ask.body["reply_markup"]["inline_keyboard"][0].as_array().unwrap().len(), 2);
        rig.fake.reply("ok, the mockups only", ask.id);
        until(|| rig.fake.said(st().messengers.go.noted)).await;
        rig.fake.press(&button(&ask, 0, 0), ask.id);
        until(|| rig.fake.sent("editMessageText").len() == 1).await;
        assert_eq!(rig.done(), ["go run1 m4 true ok, the mockups only"]);
        // a second press, Go or No, is too late
        rig.fake.press(&button(&ask, 0, 1), ask.id);
        until(|| rig.fake.sent("answerCallbackQuery").len() == 2).await;
        assert_eq!(rig.fake.sent("answerCallbackQuery")[1].body["text"], st().messengers.expired);
        assert_eq!(rig.done().len(), 1);
    })
    .await;
}

/// gives the previous step's words whole when it asks for a go
#[test]
fn gives_the_previous_steps_words_whole_when_it_asks_for_a_go() {
    let said = long(2000, "w");
    assert!((st().messengers.go.ask)("App", "Lina", Some(crate::i18n::AskLast { from: "Sam", text: &said })).ends_with(&said));
}

/// asks a go after long words of the step before in messages, Go and No under the last, and keeps the words replied to any
#[tokio::test(start_paused = true)]
async fn asks_a_go_after_long_words_in_messages() {
    local(async {
        let rig = rig();
        rig.link(true).await;
        let before = long(6000, "w");
        let ask = (st().messengers.go.ask)("App", "Lina", Some(crate::i18n::AskLast { from: "Sam", text: &before }));
        // a message's words are trimmed
        let words = long(3000, "r").trim().to_owned();
        rig.bots.ask_go("run1", "m4", &ask).await;
        assert_eq!(joined(&rig.fake.texts()), format!("{ask}\n\n{}", st().messengers.go.or_reply));
        assert_eq!(rig.fake.texts().len(), 2);
        let [first, last] = <[Call; 2]>::try_from(rig.fake.got()).unwrap();
        assert_eq!(buttoned(&rig.fake).iter().map(|call| call.id).collect::<Vec<_>>(), [last.id]);
        rig.fake.reply(&words, first.id);
        until(|| rig.fake.said(st().messengers.go.noted)).await;
        rig.fake.press(&button(&last, 0, 0), last.id);
        until(|| rig.done() == [format!("go run1 m4 true {words}")]).await;
        // no room left on the last message: what was decided comes under it
        until(|| rig.fake.texts().last() == Some(&(st().messengers.go.given)(&words, "Telegram"))).await;
        assert_eq!(rig.fake.sent("editMessageReplyMarkup")[0].body["message_id"], last.id);
    })
    .await;
}

/// offers no Go when a message of the ask is refused
#[tokio::test(start_paused = true)]
async fn offers_no_go_when_a_message_of_the_ask_is_refused() {
    local(async {
        let rig = rig();
        rig.link(true).await;
        let before = long(6000, "w");
        let ask = (st().messengers.go.ask)("App", "Lina", Some(crate::i18n::AskLast { from: "Sam", text: &before }));
        rig.fake.refuse.set(Some(|text| text.starts_with("2/2")));
        rig.bots.ask_go("run1", "m4", &ask).await;
        assert_eq!(rig.fake.texts().last().unwrap(), &format!("{}\n\n{}", ask.split('\n').next().unwrap(), st().messengers.not_whole));
        assert!(buttoned(&rig.fake).is_empty());
        let dead = rig.fake.sent("sendMessage").into_iter().find(|call| !call.body["reply_markup"].is_null()).unwrap();
        rig.fake.press(&button(&dead, 0, 0), dead.id);
        until(|| rig.fake.sent("answerCallbackQuery").len() == 1).await;
        assert_eq!(rig.fake.sent("answerCallbackQuery")[0].body["text"], st().messengers.expired);
        assert!(rig.done().is_empty());
    })
    .await;
}

// ── long messages, sent whole and in turn ───────────────────────────────────

/// A linked bot following the session `s1`, its sends so far forgotten.
async fn following() -> Rig {
    let rig = rig();
    *rig.host.sessions.borrow_mut() = vec![jd(json!({}))];
    rig.link(true).await;
    rig
}

/// sends what a session notifies whole, and past 8 messages as a file
#[tokio::test(start_paused = true)]
async fn sends_what_a_session_notifies_whole_and_past_8_messages_as_a_file() {
    local(async {
        let rig = following().await;
        rig.bots.notify(&rig.id(), Some("s1"), &long(25_000, "w")).await.unwrap();
        assert_eq!(rig.fake.texts().len(), 7);
        assert_eq!(joined(&rig.fake.texts()), format!("JD : {}", long(25_000, "w")));

        rig.fake.calls.borrow_mut().clear();
        rig.bots.notify(&rig.id(), Some("s1"), &long(40_000, "w")).await.unwrap();
        let calls = rig.fake.calls.borrow().clone();
        assert_eq!(calls.iter().map(|call| call.method.as_str()).collect::<Vec<_>>(), ["sendMessage", "sendText"]);
        assert!(rig.fake.texts()[0].starts_with("JD : w0 w1 "), "no number on the first message");
        assert!(rig.fake.texts()[0].ends_with(st().messengers.continued_in_file));
        assert_eq!((&calls[1].body["name"], &calls[1].body["content"]), (&json!("message.txt"), &json!(format!("JD : {}", long(40_000, "w")))));
        rig.fake.reply("from the file", calls[1].id);
        rig.fake.reply("from the start", calls[0].id);
        until(|| rig.done().len() == 2).await;
    })
    .await;
}

/// leaves a pause between two messages to a chat
#[tokio::test(start_paused = true)]
async fn leaves_a_pause_between_two_messages() {
    local(async {
        let rig = following().await;
        let (id, words) = (rig.id(), long(9000, "w"));
        let (first, second) = tokio::join!(rig.bots.notify(&id, None, &words), rig.bots.notify(&id, None, "short"));
        first.and(second).unwrap();
        let starts: Vec<Instant> = rig.fake.sent("sendMessage").iter().map(|call| call.at).collect();
        assert_eq!(starts.len(), 4);
        assert!(starts.windows(2).all(|pair| pair[1] - pair[0] >= Duration::from_millis(1000)), "{starts:?}");
    })
    .await;
}

/// sends the next message after a piece Telegram refused
#[tokio::test(start_paused = true)]
async fn sends_the_next_message_after_a_refused_piece() {
    local(async {
        let rig = following().await;
        rig.fake.refuse.set(Some(|text| text.starts_with("2/3")));
        let (id, words) = (rig.id(), long(9000, "w"));
        let (first, second) = tokio::join!(rig.bots.notify(&id, None, &words), rig.bots.notify(&id, None, "next"));
        assert_eq!((first, second), (Ok(()), Ok(())));
        assert_eq!(numbers(&rig.fake.texts()), ["1/3", "2/3", "next"]);
    })
    .await;
}

/// ends a series, without an error, when ${name}
#[tokio::test(start_paused = true)]
async fn ends_a_series_without_an_error() {
    local(async {
        for end in ["removed", "relinked", "stopped"] {
            let rig = following().await;
            let (bots, id) = (rig.bots.clone(), rig.id());
            let sending = tokio::task::spawn_local(async move { bots.notify(&id, None, &long(25_000, "w")).await });
            until(|| !rig.fake.texts().is_empty()).await;
            match end {
                "removed" => rig.bots.remove(&rig.id()),
                "relinked" => rig.bots.relink(&rig.id()),
                _ => rig.bots.stop(),
            }
            assert_eq!(sending.await.unwrap(), Ok(()), "{end}");
            assert!(rig.fake.texts().len() < 7, "{end}: {} sent", rig.fake.texts().len());
            assert!(rig.host.logged.borrow().is_empty());
        }
    })
    .await;
}

/// keeps the address of a link that falls on a cut
#[tokio::test(start_paused = true)]
async fn keeps_the_address_of_a_link_that_falls_on_a_cut() {
    local(async {
        let rig = following().await;
        let words = format!("{} [the pull request](https://github.com/acme/app/pull/12) {}", long(3780, "w"), long(2000, "w"));
        rig.bots.notify(&rig.id(), None, &words).await.unwrap();
        let entities: Vec<Value> = rig.fake.sent("sendMessage").iter().flat_map(|call| call.body["entities"].as_array().cloned().unwrap_or_default()).collect();
        assert_eq!(entities.iter().map(|entity| entity["url"].clone()).collect::<Vec<_>>(), ["https://github.com/acme/app/pull/12"]);
        assert!(rig.fake.texts()[1].contains("the pull request"));
    })
    .await;
}

#[tokio::test]
async fn sends_a_file_of_the_agent_after_its_long_caption() {
    local(async {
        let rig = following().await;
        let shot = rig.file.with_file_name("shot.png");
        std::fs::write(&shot, "png").unwrap();
        let caption = long(1500, "w");
        rig.bots.send_file(&rig.id(), &shot, &caption).await.unwrap();
        let calls = rig.fake.calls.borrow().clone();
        assert_eq!(calls.iter().map(|call| call.method.as_str()).collect::<Vec<_>>(), ["sendMessage", "sendFile"]);
        assert_eq!((&calls[0].body["text"], calls[1].body.get("caption")), (&json!(caption), None));
        assert!(rig.bots.send_file("unknown0", &shot, "").await.is_err());
        rig.fake.failing.borrow_mut().push("sendFile");
        assert!(rig.bots.send_file(&rig.id(), &shot, "x").await.is_err(), "its agent is told");
    })
    .await;
}

// ── voice messages ──────────────────────────────────────────────────────────

fn voice(rig: &Rig, extra: Value) {
    let mut message = json!({ "text": null, "voice": { "file_id": "v1" } });
    for (name, value) in extra.as_object().into_iter().flatten() {
        message[name] = value.clone();
    }
    rig.fake.message("", message);
}

/// hears a voice message, says what it heard, and treats it as words
#[tokio::test(start_paused = true)]
async fn hears_a_voice_message_and_treats_it_as_words() {
    local(async {
        let rig = rig();
        *rig.host.heard.borrow_mut() = Ok("bonjour ({locale})".to_owned());
        rig.link(false).await;
        voice(&rig, json!({}));
        until(|| rig.host.asked.borrow().len() == 1).await;
        assert!(rig.fake.texts().contains(&"🎤 bonjour (fr-FR)".to_owned()));
        assert!(rig.host.asked.borrow()[0].1.ends_with("bonjour (fr-FR)"), "not a file");
        assert!(rig.done().is_empty());
    })
    .await;
}

/// passes a voice reply to the session of the message replied to, as text
#[tokio::test(start_paused = true)]
async fn passes_a_voice_reply_to_the_session_as_text() {
    local(async {
        let rig = rig();
        *rig.host.heard.borrow_mut() = Ok("mets main".to_owned());
        *rig.host.sessions.borrow_mut() = vec![jd(json!({}))];
        rig.link(false).await;
        rig.bots.notify(&rig.id(), Some("s1"), "Quelle branche ?").await.unwrap();
        voice(&rig, json!({ "reply_to_message": { "message_id": rig.fake.sent("sendMessage")[0].id } }));
        until(|| rig.done() == ["send s1 mets main "]).await;
    })
    .await;
}

/// says how to get voice messages when yap or ffmpeg is missing
#[tokio::test(start_paused = true)]
async fn says_how_to_get_voice_messages_when_a_tool_is_missing() {
    local(async {
        let rig = rig();
        *rig.host.heard.borrow_mut() = Err(VoiceError::Unavailable(vec!["yap"]));
        rig.link(false).await;
        let how = (st().messengers.voice_unavailable)(&["yap".to_owned()]);
        assert!(how.contains("brew install yap"));
        voice(&rig, json!({}));
        until(|| rig.fake.texts().contains(&how)).await;
        *rig.host.heard.borrow_mut() = Ok(String::new());
        voice(&rig, json!({}));
        until(|| rig.fake.said(st().messengers.voice_empty)).await;
        *rig.host.heard.borrow_mut() = Err(VoiceError::Failed("ffmpeg: no".to_owned()));
        voice(&rig, json!({}));
        until(|| rig.fake.said(st().messengers.voice_failed)).await;
        assert!(rig.host.asked.borrow().is_empty());
    })
    .await;
}

// ── the agent ───────────────────────────────────────────────────────────────

fn args(hidden: &[&str]) -> Vec<String> {
    let hidden: Vec<String> = hidden.iter().map(|path| (*path).to_owned()).collect();
    agent::build_agent_args("http://127.0.0.1:1/mcp/messenger/b/k", "", "c", false, &hidden, "Telegram", "hi")
}

fn after<'a>(args: &'a [String], flag: &str) -> &'a str {
    &args[args.iter().position(|each| each == flag).expect("the flag") + 1]
}

/// checks a bot from the page, and gives its agent only Snowkite's tools
#[test]
fn checks_a_bot_from_the_page_and_gives_its_agent_only_snowkites_tools() {
    use shared::accounts::messengers::parse_messenger_input;
    assert!(parse_messenger_input(&json!({ "name": "Phone", "token": "nope", "allSessions": false, "model": "" }), true).is_err());
    assert!(parse_messenger_input(&json!({ "name": "Phone", "allSessions": false, "model": "" }), true).is_err(), "a token to add one");
    assert!(parse_messenger_input(&json!({ "name": "Phone", "allSessions": false, "model": "" }), false).is_ok());
    let args = args(&["/data/secret"]);
    assert_eq!(after(&args, "--allowedTools"), "mcp__open-space");
    assert_eq!(after(&args, "--model"), "haiku");
    assert!(args.contains(&"--strict-mcp-config".to_owned()));
    assert!(after(&args, "--disallowedTools").contains("Read(//data/secret)"));
}

/// runs its agent on its own short prompt, without the built-in tools
#[test]
fn runs_its_agent_on_its_own_short_prompt_without_the_built_in_tools() {
    let args = args(&[]);
    assert!(!args.contains(&"--append-system-prompt".to_owned()) && !args.contains(&"--tools".to_owned()));
    assert_eq!(after(&args, "--system-prompt"), st().messengers.agent_prompt);
    assert!(text::len(st().messengers.agent_prompt) < 3000);
    let denied: Vec<&str> = after(&args, "--disallowedTools").split(',').collect();
    assert!(["Bash", "Read", "Write", "WebSearch", "Task"].iter().all(|name| denied.contains(name)));
    assert_eq!(args[args.len() - 2..], ["--", "hi"]);
}

#[test]
fn reads_the_answer_of_claude_or_nothing_when_it_failed() {
    assert_eq!(agent::read_agent_output(r#"{"result":" done \n","is_error":false}"#), Some("done".to_owned()));
    for failed in ["", "not JSON", "[]", r#"{"result":"x","is_error":true}"#] {
        assert_eq!(agent::read_agent_output(failed), None, "{failed}");
    }
}

#[cfg(unix)]
mod claude {
    //! The agent over a script standing for `claude`.
    use std::{os::unix::fs::PermissionsExt, path::Path, rc::Rc};

    use super::*;

    fn agent_on(folder: &Path, script: &str) -> Rc<agent::MessengerAgent> {
        let claude = folder.join("claude");
        std::fs::write(&claude, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        let environment = [("PATH".to_owned(), "/bin:/usr/bin".to_owned())].into();
        agent::MessengerAgent::new(claude.to_str().unwrap().to_owned(), environment, folder.join("agent"), |_| "http://127.0.0.1:1/mcp".to_owned(), Vec::new(), "failed".to_owned())
    }

    #[tokio::test]
    async fn resumes_its_conversation_and_starts_another_when_that_one_is_gone() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            // --resume fails for the conversation "gone", everything else answers with the arguments that tell them apart
            let agent =
                agent_on(folder.path(), r#"case "$*" in *"--resume gone"*) exit 1;; *"--resume "*) echo '{"result":"resumed"}';; *) pwd >&2; echo '{"result":"new"}';; esac"#);
            assert_eq!(agent.ask(("b1", "Telegram"), "", "hi", Some("kept".to_owned())).await, ("resumed".to_owned(), Some("kept".to_owned())));
            let (answer, conversation) = agent.ask(("b1", "Telegram"), "", "hi", Some("gone".to_owned())).await;
            assert_eq!(answer, "new");
            let conversation = conversation.unwrap();
            assert_eq!((conversation.len(), conversation.split('-').map(str::len).collect::<Vec<_>>()), (36, vec![8, 4, 4, 4, 12]));
            assert_eq!(std::fs::metadata(folder.path().join("agent")).unwrap().permissions().mode() & 0o777, 0o700);
            let failing = agent_on(folder.path(), "echo 'not signed in' >&2; exit 1");
            assert_eq!(failing.ask(("b1", "Telegram"), "", "hi", Some("kept".to_owned())).await, ("failed".to_owned(), Some("kept".to_owned())));
        })
        .await;
    }

    #[tokio::test]
    async fn does_not_ask_again_what_ran_past_its_time() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let runs = folder.path().join("runs");
            let agent = agent_on(folder.path(), &format!("echo run >> {}; exec sleep 600", runs.display()));
            let (answer, ()) = tokio::join!(agent.ask(("b1", "Telegram"), "", "hi", Some("kept".to_owned())), async {
                while !runs.exists() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                tokio::time::pause();
            });
            assert_eq!(answer, ("failed".to_owned(), Some("kept".to_owned())));
            assert_eq!(std::fs::read_to_string(&runs).unwrap().lines().count(), 1, "it may have passed the words on already");
        })
        .await;
    }

    /// stops the claude -p still answering
    #[tokio::test]
    async fn stops_the_claude_still_answering() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let started = folder.path().join("started");
            // exec, with no program started between the file and the sleep: one forked as the stop arrives can miss its signal
            let agent = agent_on(folder.path(), &format!(": > {}; exec sleep 60", started.display()));
            let answer = tokio::task::spawn_local({
                let agent = agent.clone();
                async move { agent.ask(("b1", "Telegram"), "", "hello", None).await }
            });
            while !started.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            agent.stop();
            // far short of the answer it would give, with room for a loaded computer
            let answer = tokio::time::timeout(Duration::from_secs(20), answer).await.expect("still running").unwrap();
            assert_eq!(answer, ("failed".to_owned(), None));
        })
        .await;
    }
}
