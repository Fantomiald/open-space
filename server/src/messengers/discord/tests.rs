//! Discord bots, their app standing in for the real one.

use shared::types::MessengerKind;

use super::*;
use crate::messengers::{
    bots::talk::fake::{Rig, local, session, until},
    fake_app::{App, added, reply, waiting},
    outside::Reply,
};

const TOKEN: &str = "made-up-token-of-a-bot";
const CHAT: &str = "900000000000000001";
const MESSAGES: &str = "/channels/900000000000000001/messages";

/// Each message sent has an id of its own.
fn discord() -> Rc<App> {
    let count = std::cell::Cell::new(100);
    App::new(move |call| {
        if call.url.ends_with("/gateway/bot") {
            return reply(200, json!({ "url": "wss://gateway.discord.gg" }));
        }
        if call.url.ends_with("/callback") || call.url.ends_with("/typing") {
            return Reply { status: 204, ..Reply::default() };
        }
        count.set(count.get() + 1);
        reply(200, json!({ "id": count.get().to_string(), "channel_id": CHAT }))
    })
}

fn ready(app: &App) {
    app.tell(json!({ "op": 10, "d": { "heartbeat_interval": 41_250 } }));
    let data = json!({
        "session_id": "sess", "resume_gateway_url": "wss://gateway-us-east1-b.discord.gg",
        "user": { "id": "777", "username": "snow" }, "application": { "id": "555" },
    });
    app.tell(json!({ "op": 0, "t": "READY", "s": 1, "d": data }));
}

fn with(mut value: Value, extra: Value) -> Value {
    for (name, each) in extra.as_object().into_iter().flatten() {
        value[name] = each.clone();
    }
    value
}

fn write(app: &App, id: &str, content: &str, extra: Value) {
    let message = json!({ "id": id, "channel_id": CHAT, "content": content, "author": { "id": "1", "username": "sam" }, "attachments": [], "flags": 0 });
    app.tell(json!({ "op": 0, "t": "MESSAGE_CREATE", "s": 2, "d": with(message, extra) }));
}

fn interact(app: &App, kind: u64, data: Value, extra: Value) {
    let interaction = json!({ "id": "i1", "token": "itoken", "application_id": "555", "type": kind, "channel_id": CHAT, "data": data });
    app.tell(json!({ "op": 0, "t": "INTERACTION_CREATE", "s": 3, "d": with(interaction, extra) }));
}

async fn linked(app: &Rc<App>) -> Rig {
    let rig = added(app, MessengerKind::Discord, TOKEN, None);
    app.hears(1).await;
    ready(app);
    write(app, "1", &rig.code(), json!({}));
    until(|| rig.linked()).await;
    app.sends("POST", MESSAGES, 1).await;
    app.calls.borrow_mut().clear();
    app.said();
    rig
}

#[tokio::test(start_paused = true)]
async fn a_private_chat_is_linked_by_its_code() {
    local(async {
        let app = discord();
        let rig = added(&app, MessengerKind::Discord, TOKEN, None);
        app.hears(1).await;
        assert_eq!(*app.opened.borrow(), ["wss://gateway.discord.gg/?v=10&encoding=json"]);
        ready(&app);
        until(|| rig.bots.list()[0].username.is_some()).await;
        let bot = rig.bots.list().remove(0);
        assert_eq!((bot.kind, bot.username.as_deref(), bot.chat.as_deref()), (MessengerKind::Discord, Some("snow"), Some("https://discord.com/users/777")));
        assert!(bot.install.unwrap().contains("client_id=555"));
        let identify = &app.said()[0];
        assert_eq!((&identify["op"], &identify["d"]["intents"], &identify["d"]["token"]), (&json!(2), &json!(1 << 12), &json!(TOKEN)));
        // a server, another bot, words that are no code: nothing
        write(&app, "1", &rig.code(), json!({ "guild_id": "9" }));
        write(&app, "2", &rig.code(), json!({ "author": { "id": "2", "bot": true } }));
        write(&app, "3", "hello", json!({}));
        sleep(Duration::from_secs(5)).await;
        assert!(!rig.linked() && !app.wrote("Phone"));
        write(&app, "4", &format!(" {} ", rig.code()), json!({}));
        until(|| rig.linked()).await;
        let said = app.sends("POST", MESSAGES, 1).await;
        assert!(said[0]["content"].as_str().unwrap().contains("Phone"));
        assert_eq!(said[0]["allowed_mentions"], json!({ "parse": [] }));
        // kept as Discord gives it: over what a JSON number holds
        assert_eq!((&rig.stored()[0]["kind"], &rig.stored()[0]["chatId"]), (&json!("discord"), &json!(CHAT)));
        // its commands, in its private chat only
        let commands = app.sent("PUT", "/applications/555/commands").remove(0);
        assert_eq!((commands.as_array().unwrap().len(), &commands[0]["contexts"]), (COMMANDS.len(), &json!([1])));
        assert_eq!(commands[1]["options"][0]["required"], true);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_permission_is_answered_by_its_button_and_only_from_its_chat() {
    local(async {
        let app = discord();
        let rig = linked(&app).await;
        rig.host.sessions.borrow_mut().push(waiting(json!({ "detail": "rm **x**" })));
        rig.send_waits().await;
        let asked = app.sends("POST", MESSAGES, 1).await.remove(0);
        assert!(asked["content"].as_str().unwrap().ends_with("```\nrm **x**\n```"), "{asked}");
        let buttons = &asked["components"][0]["components"];
        assert_eq!([&buttons[0]["style"], &buttons[1]["style"]], [&json!(3), &json!(4)]);
        let allow = &buttons[0]["custom_id"];
        let shown = rig.shown(0);
        for (channel, message) in [("900000000000000009", shown.as_str()), (CHAT, "1")] {
            interact(&app, 3, json!({ "custom_id": allow }), json!({ "channel_id": channel, "message": { "id": message } }));
        }
        sleep(Duration::from_secs(1)).await;
        assert!(rig.done().is_empty(), "{:?}", rig.done());
        interact(&app, 3, json!({ "custom_id": allow }), json!({ "message": { "id": shown } }));
        let edited = app.sends("PATCH", &format!("{MESSAGES}/{shown}"), 1).await.remove(0);
        assert_eq!(rig.done(), ["answer s1 r1 allow"]);
        assert_eq!(edited["components"], json!([]));
        assert!(edited["content"].as_str().unwrap().contains("Discord"), "{edited}");
        // each press of the linked chat is heard at once, those of another not at all
        assert_eq!(app.sent("POST", "/callback"), vec![json!({ "type": 6 }); 2]);
    })
    .await;
}

/// a bot cannot delete what the user writes in Discord: keys go through a form, and never through a message
#[tokio::test(start_paused = true)]
async fn keys_are_given_in_a_form_and_a_reply_with_them_is_not_read() {
    local(async {
        let app = discord();
        let rig = linked(&app).await;
        rig.host.sessions.borrow_mut().push(waiting(json!({ "secrets": ["ONE_KEY", "OTHER_KEY"] })));
        rig.send_waits().await;
        let asked = app.sends("POST", MESSAGES, 1).await.remove(0);
        let open = &asked["components"][0]["components"][0]["custom_id"];
        let shown = rig.shown(0);
        write(&app, "50", "made-up-1\nmade-up-2", json!({ "message_reference": { "message_id": shown } }));
        app.sends("POST", MESSAGES, 2).await;
        assert!(rig.host.given.borrow().is_empty() && rig.host.asked.borrow().is_empty() && rig.done().is_empty());

        interact(&app, 3, json!({ "custom_id": open }), json!({ "message": { "id": shown } }));
        let form = app.sends("POST", "/i1/itoken/callback", 1).await.remove(0);
        assert_eq!((&form["type"], &form["data"]["custom_id"]), (&json!(9), open));
        assert_eq!(form["data"]["components"][1]["label"], "OTHER_KEY");
        let field = |at: &str, value: &str| json!({ "type": 18, "component": { "type": 4, "custom_id": at, "value": value } });
        interact(&app, 5, json!({ "custom_id": open, "components": [field("1", "made-up-2"), field("0", "made-up-1")] }), json!({}));
        app.sends("PATCH", &format!("{MESSAGES}/{shown}"), 1).await;
        let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        assert_eq!(rig.host.given.borrow()[0].2, [pair("ONE_KEY", "made-up-1"), pair("OTHER_KEY", "made-up-2")]);
        assert!(!app.wrote("made-up-1") && !rig.host.logged.borrow().iter().any(|line| line.contains("made-up")));
        // the form sent again once the keys are given
        interact(&app, 5, json!({ "custom_id": open, "components": [] }), json!({}));
        let said = app.sends("POST", "/webhooks/555/itoken", 1).await.remove(0);
        assert_eq!((&said["flags"], rig.host.given.borrow().len()), (&json!(64), 1));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn the_answer_of_a_command_takes_the_place_of_its_wait() {
    local(async {
        let app = discord();
        let rig = linked(&app).await;
        rig.host.sessions.borrow_mut().push(session("s1", "Sova", json!({})));
        interact(&app, 2, json!({ "name": "stop", "options": [{ "name": "text", "value": "sova" }] }), json!({}));
        app.sends("PATCH", "/webhooks/555/itoken/messages/@original", 1).await;
        assert_eq!(rig.done(), ["stop s1"]);
        assert_eq!(app.sent("POST", "/callback"), [json!({ "type": 5 })]);
        assert!(app.sent("POST", MESSAGES).is_empty());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_reply_goes_to_its_session_with_every_file_of_discord() {
    local(async {
        let app = discord();
        let rig = linked(&app).await;
        rig.host.sessions.borrow_mut().push(waiting(json!({ "detail": "ls" })));
        rig.send_waits().await;
        app.sends("POST", MESSAGES, 1).await;
        let files = json!([{ "filename": "a.png", "url": "https://cdn.discordapp.com/a.png?ex=1" }, { "filename": "b.txt", "url": "https://evil.com/b.txt" }]);
        write(&app, "60", "look", json!({ "message_reference": { "message_id": rig.shown(0) }, "attachments": files }));
        until(|| rig.done().len() == 2).await;
        assert_eq!(rig.done()[1], "send s1 look 0123456789abcdef/a.png");
        assert!(!app.wrote("evil.com"), "an address that is not Discord's is not called");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_cut_connection_is_resumed_and_a_lost_session_begun_again() {
    local(async {
        let app = discord();
        let rig = linked(&app).await;
        app.close(4000);
        app.hears(2).await;
        assert_eq!(app.opened.borrow()[1], "wss://gateway-us-east1-b.discord.gg/?v=10&encoding=json");
        app.tell(json!({ "op": 10, "d": { "heartbeat_interval": 41_250 } }));
        sleep(Duration::from_millis(10)).await;
        assert_eq!(app.said()[0], json!({ "op": 6, "d": { "token": TOKEN, "session_id": "sess", "seq": 2 } }));
        app.tell(json!({ "op": 0, "t": "RESUMED", "s": 3, "d": {} }));
        sleep(Duration::from_secs(90)).await;
        let beats = app.said();
        assert!((2..=3).contains(&beats.len()) && beats[1..].iter().all(|beat| *beat == json!({ "op": 1, "d": 3 })), "{beats:?}");
        app.tell(json!({ "op": 9, "d": false }));
        app.hears(3).await;
        app.tell(json!({ "op": 10, "d": { "heartbeat_interval": 41_250 } }));
        sleep(Duration::from_millis(10)).await;
        assert_eq!(app.said()[0]["op"], 2);
        assert!(rig.linked());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn says_why_it_cannot_be_reached() {
    local(async {
        let app = discord();
        let rig = added(&app, MessengerKind::Discord, TOKEN, None);
        let problem = || rig.bots.list()[0].problem.clone();
        app.hears(1).await;
        app.close(4004);
        until(|| problem() == Some(MessengerProblem::Token)).await;
        // not hammered with a token it refused
        sleep(Duration::from_secs(50)).await;
        assert_eq!(app.opened.borrow().len(), 1);
        app.down.set(true);
        sleep(Duration::from_secs(30)).await;
        assert_eq!(problem(), Some(MessengerProblem::Network));
        app.down.set(false);
        sleep(Duration::from_secs(120)).await;
        ready(&app);
        until(|| problem().is_none()).await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_gateway_elsewhere_is_never_opened() {
    local(async {
        let app = App::new(|_| reply(200, json!({ "url": "wss://discord.gg.evil.com" })));
        let rig = added(&app, MessengerKind::Discord, TOKEN, None);
        until(|| rig.bots.list()[0].problem == Some(MessengerProblem::Network)).await;
        assert!(app.opened.borrow().is_empty());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn waits_as_long_as_discord_asks() {
    let count = std::cell::Cell::new(0);
    let app = App::new(move |_| {
        count.set(count.get() + 1);
        if count.get() < 3 { reply(429, json!({ "message": "slow down", "retry_after": 1.5 })) } else { reply(200, json!({ "id": "1", "channel_id": CHAT })) }
    });
    let start = Instant::now();
    let account = Account { token: Secret::from(TOKEN.to_owned()), app_token: None };
    let sent = Discord::new(app.clone()).send_text(&account, &Id::Text(CHAT.to_owned()), "a.txt", "whole").await.unwrap();
    assert_eq!((sent.id, start.elapsed().as_millis()), (Id::text("1"), 3000));
    assert!(app.wrote("name=\"files[0]\"; filename=\"a.txt\"") && app.wrote("whole"));
}

#[test]
fn a_piece_always_fits_whatever_is_escaped_in_it() {
    let discord = Discord::new(App::new(|_| reply(200, json!({}))));
    for (text, raw) in [("*".repeat(7000), true), ("word ".repeat(1400), false), (format!("{}\n{}", "_".repeat(900), "```".repeat(900)), true)] {
        let parts = discord.pieces(&text, raw);
        assert!(parts.len() > 1 && parts.iter().all(|part| fits(Body::raw(part, raw))), "{}", parts.len());
        assert_eq!(parts.iter().map(|part| part.split_once('\n').unwrap().1).collect::<String>(), text);
    }
}

#[test]
fn many_buttons_go_in_rows_of_five() {
    let button = |at: usize| vec![Button { text: at.to_string(), callback_data: format!("q:x:{at}:0") }];
    let rows = rows(&(0..12).map(button).collect::<Vec<_>>());
    assert_eq!(rows.as_array().unwrap().iter().map(|row| row["components"].as_array().unwrap().len()).collect::<Vec<_>>(), [5, 5, 2]);
}
