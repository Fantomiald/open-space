//! Slack bots, their app standing in for the real one.

use shared::types::MessengerKind;

use super::*;
use crate::messengers::{
    bots::talk::fake::{Rig, local, session, until},
    fake_app::{App, added, reply, waiting},
    outside::Reply,
};

const TOKEN: &str = "made-up-bot-key";
const APP_TOKEN: &str = "xapp-1-A0APP-made-up";
const CHAT: &str = "D0CHAT";
const POST: &str = "/chat.postMessage";

/// Each message sent has a time of its own.
fn slack() -> Rc<App> {
    let count = std::cell::Cell::new(100);
    App::new(move |call| {
        let said = match call.url.rsplit('/').next().unwrap() {
            "auth.test" => json!({ "ok": true, "user": "snow", "team_id": "T1" }),
            "apps.connections.open" => json!({ "ok": true, "url": "wss://wss-primary.slack.com/link/?ticket=1" }),
            "files.getUploadURLExternal" => json!({ "ok": true, "upload_url": "https://files.slack.com/upload/v1/one", "file_id": "F1" }),
            "files.info" => json!({ "ok": true, "file": { "shares": { "private": { CHAT: [{ "ts": "77.7" }] } } } }),
            "chat.postMessage" => {
                count.set(count.get() + 1);
                json!({ "ok": true, "channel": CHAT, "ts": format!("{}.1", count.get()) })
            }
            _ => json!({ "ok": true }),
        };
        reply(200, said)
    })
}

fn envelope(app: &App, id: &str, kind: &str, payload: Value) {
    app.tell(json!({ "envelope_id": id, "type": kind, "payload": payload }));
}

fn write(app: &App, id: &str, text: &str, extra: Value) {
    let mut event = json!({ "type": "message", "channel_type": "im", "channel": CHAT, "user": "U1", "text": text, "ts": format!("{id}.0") });
    for (name, value) in extra.as_object().into_iter().flatten() {
        event[name] = value.clone();
    }
    envelope(app, &format!("e{id}"), "events_api", json!({ "event_id": format!("Ev{id}"), "event": event }));
}

async fn linked(app: &Rc<App>) -> Rig {
    let rig = added(app, MessengerKind::Slack, TOKEN, Some(APP_TOKEN));
    app.hears(1).await;
    app.tell(json!({ "type": "hello" }));
    write(app, "1", &rig.code(), json!({}));
    until(|| rig.linked()).await;
    app.sends("POST", POST, 1).await;
    app.calls.borrow_mut().clear();
    app.said();
    rig
}

#[tokio::test(start_paused = true)]
async fn a_private_chat_is_linked_by_its_code() {
    local(async {
        let app = slack();
        let rig = added(&app, MessengerKind::Slack, TOKEN, Some(APP_TOKEN));
        app.hears(1).await;
        assert!(rig.bots.list()[0].username.is_none(), "not said before the socket works");
        app.tell(json!({ "type": "hello" }));
        write(&app, "1", &rig.code(), json!({ "channel_type": "channel" }));
        write(&app, "2", &rig.code(), json!({ "bot_id": "B1" }));
        write(&app, "3", &rig.code(), json!({ "subtype": "message_changed" }));
        sleep(Duration::from_secs(1)).await;
        assert!(!rig.linked());
        // each heard at once, whatever it is
        assert_eq!(app.said(), [json!({ "envelope_id": "e1" }), json!({ "envelope_id": "e2" }), json!({ "envelope_id": "e3" })]);
        write(&app, "4", &rig.code(), json!({}));
        until(|| rig.linked()).await;
        let said = app.sends("POST", POST, 1).await.remove(0);
        assert!(said["text"].as_str().unwrap().contains("/snowkite help"), "the commands as they are typed there: {said}");
        let bot = rig.bots.list().remove(0);
        assert_eq!((bot.username.as_deref(), bot.chat.as_deref()), (Some("snow"), Some("https://slack.com/app_redirect?app=A0APP&team=T1")));
        // each key where it goes, and nowhere else
        for call in app.calls.borrow().iter() {
            let key = if call.url.ends_with("apps.connections.open") { APP_TOKEN } else { TOKEN };
            assert!(call.headers.contains(&("authorization", format!("Bearer {key}"))), "{}", call.url);
        }
        assert_eq!(rig.stored()[0]["appToken"], APP_TOKEN);
        assert_eq!(rig.bots.tokens().len(), 2, "both masked in the log");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn an_event_sent_again_is_taken_once_and_a_thread_goes_to_its_session() {
    local(async {
        let app = slack();
        let rig = linked(&app).await;
        rig.host.sessions.borrow_mut().push(waiting(json!({ "detail": "ls" })));
        rig.send_waits().await;
        app.sends("POST", POST, 1).await;
        for _ in 0..2 {
            write(&app, "5", "go &lt;on&gt; <https://x.net|x.net>", json!({ "thread_ts": rig.shown(0) }));
        }
        let said = app.sends("POST", POST, 2).await;
        sleep(Duration::from_secs(3)).await;
        assert_eq!(rig.done(), ["send s1 go <on> https://x.net "]);
        assert_eq!(said[1]["blocks"][0]["type"], "rich_text");
        assert!(said[1]["thread_ts"].as_str().unwrap_or_default() == rig.shown(0), "answered in the thread: {}", said[1]);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn its_command_runs_the_bot_s_and_only_in_its_chat() {
    local(async {
        let app = slack();
        let rig = linked(&app).await;
        rig.host.sessions.borrow_mut().push(session("s1", "Sova", json!({})));
        let command = |id: &str, channel: &str, text: &str| envelope(&app, id, "slash_commands", json!({ "command": "/snowkite", "channel_id": channel, "text": text }));
        command("c1", "C0OTHER", "stop sova");
        command("c2", CHAT, "stop sova");
        app.sends("POST", POST, 1).await;
        assert_eq!(rig.done(), ["stop s1"]);
        command("c3", CHAT, "");
        let help = app.sends("POST", POST, 2).await.remove(1);
        assert!(help["text"].as_str().unwrap().contains("/snowkite "), "{help}");
        // plain words go to the agent, and there is no message to put eyes on
        command("c4", CHAT, "how is sova doing?");
        app.sends("POST", POST, 3).await;
        assert_eq!(rig.host.asked.borrow().len(), 1);
        assert!(app.sent("POST", "/reactions.add").is_empty());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_message_being_answered_has_eyes_on_it() {
    local(async {
        let app = slack();
        let _rig = linked(&app).await;
        write(&app, "8", "how is it going?", json!({}));
        let gone = app.sends("POST", "/reactions.remove", 1).await;
        assert_eq!(app.sent("POST", "/reactions.add"), gone);
        assert_eq!((&gone[0]["channel"], &gone[0]["timestamp"], &gone[0]["name"]), (&json!(CHAT), &json!("8.0"), &json!("eyes")));
        let said = app.sends("POST", POST, 1).await.remove(0);
        assert!(said["thread_ts"].is_null(), "answered in the chat, not in a thread");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_button_and_a_form_answer_a_session() {
    local(async {
        let app = slack();
        let rig = linked(&app).await;
        let press = |id: &str, data: &Value, message: String| {
            let actions = json!([{ "value": data }]);
            let payload =
                json!({ "type": "block_actions", "trigger_id": "t1", "user": { "id": "U1" }, "channel": { "id": CHAT }, "message": { "ts": message }, "actions": actions });
            envelope(&app, id, "interactive", payload);
        };
        rig.host.sessions.borrow_mut().push(waiting(json!({ "detail": "rm x" })));
        rig.send_waits().await;
        let asked = app.sends("POST", POST, 1).await.remove(0);
        let buttons = &asked["blocks"][1]["elements"];
        assert_eq!([&buttons[0]["style"], &buttons[1]["style"]], [&json!("primary"), &json!("danger")]);
        press("p1", &buttons[1]["value"], rig.shown(0));
        let edited = app.sends("POST", "/chat.update", 1).await.remove(0);
        assert_eq!(rig.done(), ["answer s1 r1 deny"]);
        assert_eq!(edited["blocks"].as_array().unwrap().len(), 1, "no button left: {edited}");

        rig.host.sessions.borrow_mut()[0] = waiting(json!({ "requestId": "r2", "secrets": ["ONE_KEY"] }));
        rig.send_waits().await;
        let asked = app.sends("POST", POST, 2).await.remove(1);
        press("p2", &asked["blocks"][1]["elements"][0]["value"], rig.shown(0));
        let view = app.sends("POST", "/views.open", 1).await.remove(0)["view"].clone();
        assert_eq!(view["blocks"][0]["label"]["text"], "ONE_KEY");
        let filled = json!({ "private_metadata": view["private_metadata"], "state": { "values": { "0": { "value": { "value": "made-up-1" } } } } });
        envelope(&app, "p3", "interactive", json!({ "type": "view_submission", "user": { "id": "U1" }, "view": filled }));
        app.sends("POST", "/chat.update", 2).await;
        assert_eq!(rig.host.given.borrow()[0].2, [("ONE_KEY".to_owned(), "made-up-1".to_owned())]);
        assert!(!app.wrote("made-up-1"));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn files_go_and_come_through_slack_only() {
    let app = slack();
    let bot = Slack::new(app.clone());
    let account = Account { token: Secret::from(TOKEN.to_owned()), app_token: None };
    let sent = bot.send_text(&account, &Id::Text(CHAT.to_owned()), "a.txt", "whole").await.unwrap();
    assert_eq!(sent.id, Id::text("77.7"));
    let calls: Vec<String> = app.calls.borrow().iter().map(|call| call.url.rsplit('/').next().unwrap().to_owned()).collect();
    assert_eq!(calls, ["files.getUploadURLExternal", "one", "files.completeUploadExternal", "files.info"]);
    // the address given is a right by itself: no key goes there
    assert!(app.calls.borrow()[1].headers.iter().all(|(name, _)| *name != "authorization"));
    for elsewhere in ["https://evil.com/f", "http://files.slack.com/f", "https://files.slack.com.evil.com/f", "https://slack.com/f"] {
        assert!(bot.download(&account, elsewhere).await.is_err());
    }
    assert_eq!(app.calls.borrow().len(), 4, "the key went nowhere else");
    assert!(bot.download(&account, "https://files.slack.com/files-pri/T1-F2/a.png").await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn says_which_keys_are_refused_and_comes_back_after_a_cut() {
    local(async {
        let wrong = App::new(|_| reply(200, json!({ "ok": false, "error": "invalid_auth" })));
        let refused = added(&wrong, MessengerKind::Slack, TOKEN, Some(APP_TOKEN));
        until(|| refused.bots.list()[0].problem == Some(MessengerProblem::Token)).await;
        drop(refused);
        let app = slack();
        let rig = linked(&app).await;
        app.tell(json!({ "type": "disconnect", "reason": "refresh_requested" }));
        app.hears(2).await;
        app.tell(json!({ "type": "hello" }));
        write(&app, "9", "still there?", json!({}));
        until(|| rig.host.asked.borrow().len() == 1).await;
        assert!(rig.bots.list()[0].problem.is_none());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn waits_as_long_as_slack_asks() {
    let count = std::cell::Cell::new(0);
    let app = App::new(move |_| {
        count.set(count.get() + 1);
        if count.get() == 1 { Reply { status: 429, retry_after: Some(7.0), body: Vec::new() } } else { reply(200, json!({ "ok": true })) }
    });
    let start = tokio::time::Instant::now();
    Api(app).call(&Secret::from(TOKEN.to_owned()), "auth.test", &json!({})).await.unwrap();
    assert_eq!(start.elapsed().as_secs(), 7);
}
