//! A Telegram and a server as the tests of the bots answer them: nothing leaves the computer.

use std::{
    cell::{Cell, RefCell},
    collections::{HashSet, VecDeque},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use futures_util::future::LocalBoxFuture;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use shared::{
    automation::triggers::default_trigger,
    types::{LimitChoice, LimitQuestion, LoggedEvent, MessengerInput, PermissionDecision, SecretEntry, SessionInfo, Trigger, TriggerInput, TriggerRun},
};
use tokio::{sync::Notify, task::LocalSet, time::Instant};

use crate::{
    base::{json, text},
    claude::stream::diffs::WholeRequest,
    messengers::{
        bots::{Apps, BotsHost, Messengers},
        chat::ChatError,
        outside::{self, Outside, Socket},
        telegram::{Request, Response, Telegram, Wire, voice::VoiceError},
    },
};

pub const TOKEN: &str = "123456:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// Runs a test on a `LocalSet`, as the server does.
pub async fn local(test: impl Future<Output = ()>) {
    LocalSet::new().run_until(test).await;
}

pub async fn until(mut check: impl FnMut() -> bool) {
    // long enough for the pauses between messages, which pass at once when the clock is paused
    for _ in 0..4000 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(check(), "never happened");
}

/// Words of no two alike, so that a lost or doubled one shows.
pub fn long(length: usize, word: &str) -> String {
    let words: Vec<String> = (0..length / 4).map(|index| format!("{word}{index}")).collect();
    text::slice(&words.join(" "), 0, Some(length as i64))
}

/// The messages without their numbers, put together.
pub fn joined(messages: &[String]) -> String {
    messages.iter().map(|message| numbered(message).map_or(message.as_str(), |(_, rest)| rest)).collect()
}

/// "2/3" and what follows, for a numbered message.
fn numbered(message: &str) -> Option<(&str, &str)> {
    let (number, rest) = message.split_once('\n')?;
    number.split_once('/').filter(|(at, of)| at.parse::<u32>().is_ok() && of.parse::<u32>().is_ok()).map(|_| (number, rest))
}

pub fn numbers(messages: &[String]) -> Vec<String> {
    messages.iter().map(|message| message.split('\n').next().unwrap_or_default().to_owned()).collect()
}

/// One call to Telegram, as the tests read it.
#[derive(Clone, Debug)]
pub struct Call {
    pub method: String,
    pub body: Value,
    pub id: i64,
    pub at: Instant,
    pub refused: bool,
}

/// Whether a message of this text is refused.
type Refuse = fn(&str) -> bool;

/// A Telegram that queues the updates given and records every call; the methods put in `failing` and the messages
/// `refuse` picks are refused.
#[derive(Default)]
pub struct Fake {
    pub calls: RefCell<Vec<Call>>,
    updates: RefCell<VecDeque<Value>>,
    pub failing: RefCell<Vec<&'static str>>,
    pub refuse: Cell<Option<Refuse>>,
    /// the code getUpdates fails with
    pub down: Cell<Option<i64>>,
    /// getUpdates answers something that is no list
    pub garbled: Cell<bool>,
    /// the chat that blocked its bot: its messages are refused with a 403
    pub blocked: Cell<Option<i64>>,
    pub polls: Cell<usize>,
    update_id: Cell<i64>,
    message_id: Cell<i64>,
}

fn answered(body: Value) -> Result<Response, String> {
    Ok(Response { status: 200, body: body.to_string().into_bytes() })
}

/// A part of a form: its name, its file's name, its content.
type Part = (String, Option<String>, String);

fn parts(content_type: &str, body: &[u8]) -> Vec<Part> {
    let boundary = content_type.split_once("boundary=").map(|(_, boundary)| format!("--{boundary}")).expect("a boundary");
    let body = String::from_utf8_lossy(body);
    body.split(&boundary)
        .filter_map(|part| {
            let (head, content) = part.split_once("\r\n\r\n")?;
            let named = |key: &str| head.split_once(&format!("{key}=\"")).and_then(|(_, rest)| rest.split_once('"')).map(|(name, _)| name.to_owned());
            Some((named(" name")?, named("filename"), content.strip_suffix("\r\n").unwrap_or(content).replace("\r\n", "\n")))
        })
        .collect()
}

impl Fake {
    fn next_id(&self) -> i64 {
        self.message_id.set(self.message_id.get().max(100) + 1);
        self.message_id.get()
    }

    fn record(&self, method: &str, body: Value) -> Result<Response, String> {
        let text = body["text"].as_str().unwrap_or_default();
        let refused = self.failing.borrow().contains(&method) || self.refuse.get().is_some_and(|refuse| refuse(text));
        let id = self.next_id();
        let chat = body["chat_id"].as_i64().unwrap_or(42);
        let blocked = self.blocked.get() == Some(chat) && method == "sendMessage";
        self.calls.borrow_mut().push(Call { method: method.to_owned(), body, id, at: Instant::now(), refused: refused || blocked });
        if blocked {
            return answered(json!({ "ok": false, "error_code": 403, "description": "Forbidden: bot was blocked by the user" }));
        }
        if refused {
            return answered(json!({ "ok": false, "error_code": 400, "description": "Bad Request: refused" }));
        }
        answered(json!({ "ok": true, "result": { "message_id": id, "chat": { "id": chat } } }))
    }

    pub fn push(&self, mut update: Value) {
        self.update_id.set(self.update_id.get() + 1);
        update["update_id"] = json!(self.update_id.get());
        self.updates.borrow_mut().push_back(update);
    }

    /// A message from the linked chat (42), with what `extra` adds or changes.
    pub fn message(&self, text: &str, extra: Value) {
        let mut message = json!({ "message_id": self.next_id(), "chat": { "id": 42, "type": "private" }, "text": text });
        for (name, value) in extra.as_object().into_iter().flatten() {
            message[name] = value.clone();
        }
        self.push(json!({ "message": message }));
    }

    pub fn reply(&self, text: &str, to: i64) {
        self.message(text, json!({ "reply_to_message": { "message_id": to } }));
    }

    pub fn press(&self, data: &str, message_id: i64) {
        self.push(json!({ "callback_query": { "id": "cb", "data": data, "message": { "message_id": message_id, "chat": { "id": 42 } } } }));
    }

    pub fn sent(&self, method: &str) -> Vec<Call> {
        self.calls.borrow().iter().filter(|call| call.method == method).cloned().collect()
    }

    pub fn texts(&self) -> Vec<String> {
        self.sent("sendMessage").iter().map(|call| call.body["text"].as_str().unwrap_or_default().to_owned()).collect()
    }

    pub fn said(&self, part: &str) -> bool {
        self.texts().iter().any(|text| text.contains(part))
    }

    /// The messages Telegram got: not those it refused.
    pub fn got(&self) -> Vec<Call> {
        self.sent("sendMessage").into_iter().filter(|call| !call.refused).collect()
    }
}

/// The data of the button at `row`, `column` under a message.
pub fn button(call: &Call, row: usize, column: usize) -> String {
    call.body["reply_markup"]["inline_keyboard"][row][column]["callback_data"].as_str().expect("a button").to_owned()
}

/// Those of the messages Telegram got with buttons under them.
pub fn buttoned(fake: &Fake) -> Vec<Call> {
    fake.got().into_iter().filter(|call| !call.body["reply_markup"].is_null()).collect()
}

impl Wire for Fake {
    fn fetch(&self, request: Request) -> LocalBoxFuture<'_, Result<Response, String>> {
        Box::pin(async move {
            let path = request.path.expose();
            if path.starts_with("/file/") {
                return Ok(Response { status: 200, body: b"bytes".to_vec() });
            }
            let method = path.rsplit('/').next().unwrap_or_default();
            let content_type = request.content_type.unwrap_or_default();
            if content_type.starts_with("multipart/") {
                let mut body = json!({});
                let mut file = None;
                for (name, filename, content) in parts(&content_type, &request.body) {
                    match filename {
                        Some(filename) => file = Some((filename, content)),
                        None if name == "chat_id" => body["chat_id"] = json!(content.parse::<i64>().unwrap_or_default()),
                        None => body[name] = json!(content),
                    }
                }
                let (name, content) = file.expect("a file");
                body["name"] = json!(name);
                if name.ends_with(".txt") {
                    body["content"] = json!(content);
                    return self.record("sendText", body);
                }
                return self.record("sendFile", body);
            }
            let body = json::parse(std::str::from_utf8(&request.body).unwrap_or_default()).unwrap_or_default();
            match method {
                "getUpdates" => {
                    self.polls.set(self.polls.get() + 1);
                    tokio::time::sleep(Duration::from_millis(2)).await;
                    if self.garbled.get() {
                        return answered(json!({ "ok": true }));
                    }
                    if let Some(code) = self.down.get() {
                        return answered(json!({ "ok": false, "error_code": code, "description": "down" }));
                    }
                    let updates: Vec<Value> = self.updates.borrow_mut().drain(..).collect();
                    answered(json!({ "ok": true, "result": updates }))
                }
                "getMe" => {
                    self.record("getMe", body)?;
                    answered(json!({ "ok": true, "result": { "username": "office_bot" } }))
                }
                "getFile" => answered(json!({ "ok": true, "result": { "file_path": "files/one", "file_size": 5 } })),
                method => self.record(method, body),
            }
        })
    }
}

type Heard = Result<String, VoiceError>;
/// What the agent was asked: the model, the words, the conversation to resume.
type Asked = (String, String, Option<String>);
/// Keys replied: the session, the request, each name and value.
type Given = (String, String, Vec<(String, String)>);
type Answer = Rc<dyn Fn(&str) -> String>;

/// The server as a test has it: what the bots ask of it is kept in `done`.
pub struct Host {
    pub sessions: RefCell<Vec<SessionInfo>>,
    pub events: RefCell<Vec<LoggedEvent>>,
    pub triggers: RefCell<Vec<Trigger>>,
    pub folders: RefCell<Vec<String>>,
    pub done: RefCell<Vec<String>>,
    pub logged: RefCell<Vec<String>>,
    pub asked: RefCell<Vec<Asked>>,
    /// what its agent says, "ok" when not set
    pub answer: RefCell<Option<Answer>>,
    pub given: RefCell<Vec<Given>>,
    pub refuse_keys: Cell<bool>,
    pub fire: RefCell<Option<TriggerRun>>,
    pub now: Cell<f64>,
    pub heard: RefCell<Heard>,
    pub changes: Cell<usize>,
    /// what a session said last
    pub words: RefCell<String>,
    pub quiet: RefCell<HashSet<String>>,
    pub user: RefCell<String>,
    pub whole: RefCell<Option<WholeRequest>>,
    pub limits: RefCell<Vec<LimitQuestion>>,
    /// while set, the agent answers and a voice message is heard only once told to
    pub hold: RefCell<Option<Rc<Notify>>>,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            sessions: RefCell::default(),
            events: RefCell::default(),
            triggers: RefCell::default(),
            folders: RefCell::new(vec!["/work/pilou".to_owned()]),
            done: RefCell::default(),
            logged: RefCell::default(),
            asked: RefCell::default(),
            answer: RefCell::default(),
            given: RefCell::default(),
            refuse_keys: Cell::new(false),
            fire: RefCell::default(),
            // 2026-12-02T07:05:00Z
            now: Cell::new(1_796_195_100_000.0),
            heard: RefCell::new(Ok(String::new())),
            changes: Cell::new(0),
            words: RefCell::new("All good.".to_owned()),
            quiet: RefCell::default(),
            user: RefCell::default(),
            whole: RefCell::default(),
            limits: RefCell::default(),
            hold: RefCell::default(),
        }
    }
}

impl Host {
    fn did(&self, what: String) {
        self.done.borrow_mut().push(what);
    }

    /// `answer`, once what holds it lets it go.
    fn later<T: 'static>(&self, answer: T) -> LocalBoxFuture<'static, T> {
        let hold = self.hold.borrow().clone();
        Box::pin(async move {
            if let Some(hold) = hold {
                hold.notified().await;
            }
            answer
        })
    }
}

/// A session of the folder /work/pilou with what `extra` says.
pub fn session(id: &str, name: &str, extra: Value) -> SessionInfo {
    let mut session = json!({
        "id": id, "name": name, "cwd": "/work/pilou", "model": "", "activeModel": "", "permissionMode": "manual", "state": "work",
        "stateSince": 0, "createdAt": 0, "turns": 0, "permissions": [], "subagents": [], "command": "", "lastMessage": "",
        "resumable": true, "lastSeq": 0,
    });
    for (name, value) in extra.as_object().into_iter().flatten() {
        session[name] = value.clone();
    }
    serde_json::from_value(session).expect("a session")
}

pub fn trigger(id: &str, name: &str) -> Trigger {
    let input = TriggerInput { name: name.to_owned(), ..default_trigger() };
    Trigger { input, id: id.to_owned(), token: "made-up".to_owned().into(), created_at: 0.0.into() }
}

impl BotsHost for Host {
    fn sessions(&self) -> Vec<SessionInfo> {
        self.sessions.borrow().clone()
    }
    fn events(&self, _session_id: &str, after: f64) -> Vec<LoggedEvent> {
        self.events.borrow().iter().filter(|event| event.seq.0 > after).cloned().collect()
    }
    fn last_words(&self, _session_id: &str) -> String {
        self.words.borrow().clone()
    }
    fn quiet(&self, session_id: &str) -> bool {
        self.quiet.borrow().contains(session_id)
    }
    fn user(&self) -> String {
        self.user.borrow().clone()
    }
    fn whole_request(&self, _session_id: &str, _request_id: &str) -> Option<WholeRequest> {
        self.whole.borrow().clone()
    }
    fn limit_questions(&self) -> Vec<LimitQuestion> {
        self.limits.borrow().clone()
    }
    fn limit_words(&self, question: &LimitQuestion) -> Option<(String, String)> {
        Some(("Claude reached its limit".to_owned(), format!("{} sessions stopped. Go on with Codex?", question.sessions.len())))
    }
    fn limit_options(&self, _question: &LimitQuestion) -> Vec<(String, LimitChoice)> {
        vec![("Codex".to_owned(), "codex".to_owned()), ("Wait".to_owned(), "wait".to_owned())]
    }
    fn limit_answer(&self, question_id: &str, choice: &str) -> bool {
        self.did(format!("limit {question_id} {choice}"));
        true
    }
    fn triggers(&self) -> Vec<Trigger> {
        self.triggers.borrow().clone()
    }
    fn run(&self, run_id: &str) -> Option<TriggerRun> {
        self.fire.borrow().clone().filter(|run| run.id == run_id)
    }
    fn answer(&self, session_id: &str, request_id: &str, decision: PermissionDecision) -> Result<(), String> {
        self.did(format!("answer {session_id} {request_id} {}", decision.as_str()));
        Ok(())
    }
    fn reply(&self, session_id: &str, request_id: &str, answers: &Value) -> Result<(), String> {
        self.did(format!("reply {session_id} {request_id} {answers}"));
        Ok(())
    }
    fn send(&self, session_id: &str, text: &str, files: Vec<String>) -> Result<(), String> {
        if text == "refuse me" {
            return Err("the session is closed".to_owned());
        }
        self.did(format!("send {session_id} {text} {}", files.join(",")));
        Ok(())
    }
    fn interrupt(&self, session_id: &str) {
        self.did(format!("stop {session_id}"));
    }
    fn remote(&self, session_id: &str, enabled: bool) {
        self.did(format!("remote {session_id} {enabled}"));
    }
    fn fire(&self, trigger_id: &str, payload: Option<String>) -> LocalBoxFuture<'static, TriggerRun> {
        self.did(format!("fire {trigger_id} {}", payload.unwrap_or_default()));
        let run = self.fire.borrow().clone().expect("a run for this test");
        Box::pin(std::future::ready(run))
    }
    fn start_session(&self, cwd: String, prompt: String) -> LocalBoxFuture<'static, Result<SessionInfo, String>> {
        self.did(format!("start {cwd} {prompt}"));
        let started = if prompt == "fail" { Err("too many sessions".to_owned()) } else { Ok(session("new", "Ana", json!({}))) };
        Box::pin(std::future::ready(started))
    }
    fn folders(&self) -> Vec<String> {
        self.folders.borrow().clone()
    }
    fn save_upload(&self, name: &str, bytes: &[u8]) -> Result<String, String> {
        self.did(format!("upload {name} {}", bytes.len()));
        Ok(format!("0123456789abcdef/{name}"))
    }
    fn attachment(&self, stored: &str) -> Option<PathBuf> {
        Some(PathBuf::from("/uploads").join(stored))
    }
    fn agent(&self, _bot_id: String, model: String, text: String, conversation: Option<String>) -> LocalBoxFuture<'static, (String, Option<String>)> {
        self.asked.borrow_mut().push((model, text.clone(), conversation.clone()));
        let answer = self.answer.borrow().as_ref().map_or_else(|| "ok".to_owned(), |answer| answer(&text));
        let conversation = conversation.unwrap_or_else(|| format!("c{}", self.asked.borrow().len()));
        self.later((answer, Some(conversation)))
    }
    fn give_secrets(&self, session_id: &str, request_id: &str, entries: &[SecretEntry]) -> Result<Vec<String>, String> {
        let entries: Vec<(String, String)> = entries.iter().map(|entry| (entry.name.clone(), entry.value.expose().to_owned())).collect();
        self.given.borrow_mut().push((session_id.to_owned(), request_id.to_owned(), entries.clone()));
        if self.refuse_keys.get() {
            return Err("too long".to_owned());
        }
        // the box closes once a key is kept, as in Snowkite
        for session in self.sessions.borrow_mut().iter_mut().filter(|session| session.id == session_id) {
            session.permissions.clear();
        }
        Ok(entries.into_iter().map(|(name, _)| name).collect())
    }
    fn team_go(&self, run_id: String, member_id: String, go: bool, words: String) -> LocalBoxFuture<'static, Result<bool, String>> {
        self.did(format!("go {run_id} {member_id} {go} {words}"));
        Box::pin(std::future::ready(Ok(true)))
    }
    fn on_change(&self) {
        self.changes.set(self.changes.get() + 1);
    }
    fn log(&self, message: &str, error: Option<&str>) {
        self.logged.borrow_mut().push(error.map_or_else(|| message.to_owned(), |error| format!("{message} {error}")));
    }
    fn now(&self) -> f64 {
        self.now.get()
    }
    fn zone(&self) -> TimeZone {
        TimeZone::get("Asia/Bangkok").expect("a time zone")
    }
    fn transcribe(&self, _bytes: Vec<u8>, locale: String) -> LocalBoxFuture<'static, Heard> {
        let heard = self.heard.borrow().clone().map(|said| said.replace("{locale}", &locale));
        self.later(heard)
    }
}

/// The bots of a folder of their own, with their fake Telegram and server.
pub struct Rig {
    pub fake: Rc<Fake>,
    pub host: Rc<Host>,
    pub bots: Rc<Messengers>,
    pub file: PathBuf,
    _folder: tempfile::TempDir,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.bots.stop();
    }
}

pub fn input(all_sessions: bool) -> MessengerInput {
    MessengerInput { kind: None, name: "Phone".to_owned(), token: Some(TOKEN.to_owned().into()), app_token: None, all_sessions, mark_relayed: None, model: String::new() }
}

pub fn open(file: PathBuf, fake: &Rc<Fake>, host: &Rc<Host>) -> Rc<Messengers> {
    Messengers::new(host.clone(), file, Apps::new(Telegram::new(fake.clone()), Rc::new(Nowhere)))
}

/// A network without Discord nor Slack.
struct Nowhere;

impl Outside for Nowhere {
    fn call(&self, _call: outside::Call) -> LocalBoxFuture<'_, Result<outside::Reply, ChatError>> {
        Box::pin(std::future::ready(Err(ChatError::new(0, "nowhere"))))
    }
    fn open(&self, _url: String) -> LocalBoxFuture<'_, Option<Socket>> {
        Box::pin(std::future::ready(None))
    }
}

pub fn rig() -> Rig {
    rig_on(None)
}

/// Bots that reach Discord and Slack through `outside`.
pub fn rig_out(outside: Rc<dyn Outside>) -> Rig {
    let mut rig = rig();
    rig.bots = Messengers::new(rig.host.clone(), rig.file.clone(), Apps::new(Telegram::new(rig.fake.clone()), outside));
    rig
}

/// `stored`: what messengers.json holds before the bots open it.
pub fn rig_on(stored: Option<&str>) -> Rig {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("messengers.json");
    if let Some(stored) = stored {
        std::fs::write(&file, stored).expect("written");
    }
    let fake = Rc::new(Fake::default());
    let host = Rc::new(Host::default());
    let bots = open(file.clone(), &fake, &host);
    Rig { fake, host, bots, file, _folder: folder }
}

impl Rig {
    /// The last message of a request shown.
    pub fn shown(&self, at: usize) -> String {
        let state = self.bots.state.borrow();
        let ids: Vec<String> = state.sent.values().filter_map(|shown| shown.borrow().message_id.as_ref().map(ToString::to_string)).collect();
        ids[at].clone()
    }

    pub fn id(&self) -> String {
        self.bots.list()[0].id.clone()
    }

    pub fn code(&self) -> String {
        self.bots.list()[0].link_code.as_ref().expect("a link code").expose().to_owned()
    }

    pub fn linked(&self) -> bool {
        self.bots.list().iter().all(|bot| bot.linked)
    }

    /// Adds a bot and links it to the chat 42, then forgets the calls made for it.
    pub async fn link(&self, all_sessions: bool) {
        assert!(self.bots.save(None, input(all_sessions)));
        self.fake.message(&format!("/start {}", self.code()), json!({}));
        until(|| !self.fake.sent("sendMessage").is_empty()).await;
        self.fake.calls.borrow_mut().clear();
    }

    /// What a tick does with what the sessions wait for.
    pub async fn send_waits(&self) {
        for session in self.host.sessions() {
            for wait in &session.permissions {
                let key = format!("{}|{}|{}", self.id(), session.id, wait.request_id);
                if !self.bots.state.borrow().sent.contains_key(&key)
                    && let Err(error) = self.bots.send_wait(&self.id(), &session, wait, &key).await
                {
                    self.host.log("test", Some(&error.description));
                }
            }
        }
    }

    pub fn done(&self) -> Vec<String> {
        self.host.done.borrow().clone()
    }

    pub fn stored(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(&self.file).expect("the file")).expect("JSON")
    }
}
