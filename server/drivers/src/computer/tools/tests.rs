//! Carried over from main's `computer-mcp.test.ts`. Nothing here touches the Mac: fake-computer.mjs stands in for the
//! driver and for the watcher, on the computer's own node.

use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use serde_json::{Value, json};
use shared::types::{ComputerAnswer, ComputerApp, ComputerCommand, ComputerHidden, ComputerMissing, ComputerState, ComputerSupport, Secret, SessionInfo};
use tokio::task::{LocalSet, spawn_local};
use tokio::time::sleep;

use crate::base::environment::{self, Environment};
use crate::base::secrets::{computer_key, session_mcp_key};
use crate::i18n::st;

use super::super::driver::{Button, Direction, Driver, DriverError, DriverReason, Permission, Size};
use super::super::rules::gate::Refusal;
use super::super::rules::watch::ComputerWatch;
use super::super::sessions::{
    AgreedApps, AppSearch, Blocked, ClickAt, ComputerDriver, ComputerOutcome, ComputerRequest, ComputerServer, Computers, ComputersDeps, Control, Limits, MacDriver, Picture,
    WaitingFor, Watcher,
};
use super::*;

const FAKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/fake-computer.mjs");

fn text_edit() -> ComputerApp {
    ComputerApp { bundle_id: "com.apple.TextEdit".into(), name: "TextEdit".into() }
}

fn png() -> Rc<Picture> {
    Rc::new(Picture { data: Bytes::from_static(b"picture"), kind: "image/png".into(), size: Size { width: 400.0, height: 300.0 } })
}

fn done(confirmed: bool, picture: Option<Rc<Picture>>, hidden: Option<ComputerHidden>, unread: bool) -> ComputerOutcome {
    ComputerOutcome::Ok { app: Some(text_edit()), confirmed, picture, controls: Vec::new(), hidden, unread }
}

fn fine() -> ComputerOutcome {
    let control = |element, role: &str, label: &str, value: &str| Control { element, role: role.into(), label: label.into(), value: value.into() };
    let controls = vec![control(0, "Button", "Save\nas", ""), control(1, "TextField", "Name", "Ada")];
    ComputerOutcome::Ok { app: Some(text_edit()), confirmed: true, picture: Some(png()), controls, hidden: None, unread: false }
}

/// Computers as the tools see it: what it was asked, and how it ends every call.
struct Caller {
    asked: RefCell<Vec<ComputerRequest>>,
    outcome: ComputerOutcome,
    plan_mode: bool,
}

impl Caller {
    fn new(outcome: ComputerOutcome, plan_mode: bool) -> Self {
        Self { asked: RefCell::default(), outcome, plan_mode }
    }
}

impl ComputerCaller for Caller {
    fn act(&self, request: ComputerRequest) -> LocalBoxFuture<'static, ComputerOutcome> {
        self.asked.borrow_mut().push(request);
        ready(self.outcome.clone()).boxed_local()
    }

    fn plan_mode(&self) -> bool {
        self.plan_mode
    }
}

async fn post(body: &str) -> (u16, Value) {
    let reply = handle_computer(&Caller::new(fine(), false), body, "1.2.3").await;
    (reply.status, reply.json.unwrap_or_default())
}

async fn rpc_to(caller: &dyn ComputerCaller, method: &str, params: Value) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
    handle_computer(caller, &body, "1.2.3").await.json.expect("an answer")
}

async fn rpc(method: &str, params: Value) -> Value {
    rpc_to(&Caller::new(fine(), false), method, params).await
}

/// A tool call, what reached Computers and what came back.
struct Called {
    asked: Vec<ComputerRequest>,
    content: Vec<Value>,
    is_error: bool,
    said: String,
}

async fn call_as(caller: Caller, name: &str, args: Value) -> Called {
    let json = rpc_to(&caller, "tools/call", json!({ "name": name, "arguments": args })).await;
    let content = json["result"]["content"].as_array().expect("a content").clone();
    let said = content.iter().map(|each| each["text"].as_str().unwrap_or_default()).collect::<Vec<_>>().join("\n");
    Called { asked: caller.asked.into_inner(), content, is_error: json["result"]["isError"] == true, said }
}

async fn call(name: &str, args: Value) -> Called {
    call_as(Caller::new(fine(), false), name, args).await
}

async fn ends(outcome: ComputerOutcome) -> Called {
    call_as(Caller::new(outcome, false), "type", json!({ "text": "hello" })).await
}

/// lists its tools: only look reads, the others are marked destructive
#[tokio::test]
async fn lists_its_tools() {
    let answer = rpc("tools/list", json!({})).await;
    let tools = answer["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|tool| tool["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["open_app", "look", "click", "set_value", "type", "press", "scroll"]);
    for tool in tools {
        let looks = tool["name"] == "look";
        assert_eq!(tool["annotations"]["readOnlyHint"], looks, "{}", tool["name"]);
        assert_eq!(tool["annotations"]["destructiveHint"], !looks, "{}", tool["name"]);
    }
    assert_eq!(
        tools[6]["inputSchema"],
        json!({
            "type": "object",
            "properties": {
                "direction": { "type": "string", "enum": ["up", "down", "left", "right"] },
                "amount": { "type": "number", "description": "1 to 50, 3 by default" },
                "x": { "type": "number" },
                "y": { "type": "number" },
            },
            "required": ["direction"],
        })
    );
}

/// tells the agent that the screen is data and that a refusal is not worked around
#[tokio::test]
async fn tells_the_agent_that_the_screen_is_data() {
    let answer = &rpc("initialize", json!({ "protocolVersion": "2025-03-26" })).await["result"];
    assert_eq!(answer["protocolVersion"], "2025-03-26");
    assert_eq!(answer["serverInfo"], json!({ "name": "computer", "version": "1.2.3" }));
    assert!(answer["instructions"].as_str().unwrap().contains(st().computer.data));
    assert_eq!(rpc("initialize", json!({ "protocolVersion": "1999-01-01" })).await["result"]["protocolVersion"], "2025-06-18");
}

/// answers what is not a call as JSON-RPC does
#[tokio::test]
async fn answers_what_is_not_a_call() {
    let (status, answer) = post("nope").await;
    assert_eq!((status, &answer["error"]["code"]), (400, &json!(-32700)));
    assert_eq!(post(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string()).await, (202, Value::Null));
    let (status, answer) = post(&json!([{ "jsonrpc": "2.0", "id": 1, "method": "ping" }]).to_string()).await;
    assert_eq!((status, &answer["error"]["code"], &answer["id"]), (200, &json!(-32600), &Value::Null));
    assert_eq!(post(&json!({ "id": 7, "method": "ping" }).to_string()).await.1["id"], 7);
    assert_eq!(rpc("resources/list", json!({})).await["error"]["code"], -32601);
    assert_eq!(rpc("ping", json!({})).await["result"], json!({}));
}

/// turns each tool into the request of Computers
#[tokio::test]
async fn turns_each_tool_into_the_request_of_computers() {
    let cases = [
        ("open_app", json!({ "app": "TextEdit" }), ComputerRequest::Open { app: "TextEdit".into() }),
        ("look", json!({}), ComputerRequest::Look),
        (
            "click",
            json!({ "x": 3, "y": 4, "button": "right", "double": true }),
            ComputerRequest::Click { at: ClickAt::Point { x: 3.0, y: 4.0 }, button: Button::Right, double: true },
        ),
        ("click", json!({ "element": 2 }), ComputerRequest::Click { at: ClickAt::Element(2), button: Button::Left, double: false }),
        ("set_value", json!({ "element": 2, "value": "green" }), ComputerRequest::Set { element: 2, text: "green".into() }),
        ("type", json!({ "text": "héllo 👋\n" }), ComputerRequest::Type { text: "héllo 👋\n".into() }),
        ("press", json!({ "keys": "cmd+s" }), ComputerRequest::Press { keys: vec!["cmd+s".into()] }),
        (
            "scroll",
            json!({ "direction": "down", "amount": 5, "x": 1, "y": 2 }),
            ComputerRequest::Scroll { direction: Direction::Down, amount: Some(5.0), x: Some(1.0), y: Some(2.0) },
        ),
        ("scroll", json!({ "direction": "up" }), ComputerRequest::Scroll { direction: Direction::Up, amount: None, x: None, y: None }),
    ];
    for (name, args, request) in cases {
        assert_eq!(call(name, args).await.asked, [request], "{name}");
    }
}

/// asks nothing of Computers for arguments that are wrong
#[tokio::test]
async fn asks_nothing_of_computers_for_arguments_that_are_wrong() {
    let wrong = [
        ("open_app", json!({})),
        ("open_app", json!({ "app": "  " })),
        ("click", json!({ "x": 1 })),
        ("click", json!({ "x": "1", "y": 2 })),
        ("click", json!({ "x": 1, "y": 2, "button": "fourth" })),
        ("click", json!({ "x": 1, "y": 2, "double": "yes" })),
        // null is something given, not nothing
        ("click", json!({ "x": 1, "y": 2, "button": null })),
        ("scroll", json!({ "direction": "up", "x": null })),
        ("click", json!({ "element": -1 })),
        ("click", json!({ "element": 1.5 })),
        ("set_value", json!({ "element": 1 })),
        ("type", json!({})),
        ("press", json!({ "keys": ["cmd+s"] })),
        ("press", json!({ "keys": "" })),
        ("scroll", json!({ "direction": "sideways" })),
        ("scroll", json!({ "direction": "up", "x": 1 })),
        ("scroll", json!({ "direction": "up", "amount": 0 })),
        ("scroll", json!({ "direction": "up", "amount": 51 })),
        ("drag", json!({})),
    ];
    for (name, args) in wrong {
        let called = call(name, args.clone()).await;
        assert_eq!(called.asked, [], "{name} {args}");
        assert!(called.is_error, "{name} {args}");
    }
}

/// answers an action with what was done, the picture and the warning
#[tokio::test]
async fn answers_an_action_with_what_was_done_the_picture_and_the_warning() {
    let called = call("click", json!({ "x": 1, "y": 2 })).await;
    assert!(!called.is_error);
    assert!(called.said.contains(&(st().computer.done)("click", "TextEdit")));
    assert!(called.said.contains(&(st().computer.picture)(400.0, 300.0)));
    assert!(called.said.contains(st().computer.data));
    let rows = format!("{}\n[0] Button \"Save as\"\n[1] TextField \"Name\" = \"Ada\"", st().computer.elements);
    assert!(called.said.contains(&rows), "{}", called.said);
    assert_eq!(called.content.last(), Some(&json!({ "type": "image", "data": "cGljdHVyZQ==", "mimeType": "image/png" })));
}

/// says why there is no picture, and when an effect is not confirmed
#[tokio::test]
async fn says_why_there_is_no_picture() {
    let hidden = call_as(Caller::new(done(true, None, Some(ComputerHidden::Password), false), false), "look", json!({})).await;
    assert!(hidden.said.contains(st().computer.hidden));
    assert!(hidden.content.iter().all(|each| each["type"] == "text"));
    let none = call_as(Caller::new(done(false, None, None, false), false), "look", json!({})).await;
    assert!(none.said.contains(st().computer.no_picture));
    assert!(none.said.contains(st().computer.unconfirmed));
}

/// tells each way a call can end, errors marked as such but a wait
#[tokio::test]
async fn tells_each_way_a_call_can_end() {
    let words = st();
    let waiting = |on, app, typed| ComputerOutcome::Waiting { on, holder: Some("a".into()), app, typed };
    let blocked = |why| ComputerOutcome::Blocked { why, typed: 0 };
    let failed = |why: &str| ComputerOutcome::Failed { why: why.into(), typed: 0 };
    let cases = [
        (waiting(WaitingFor::Mouse, None, 0), words.computer.waiting.mouse.to_owned(), false),
        (waiting(WaitingFor::User, None, 0), words.computer.waiting.user.to_owned(), false),
        (waiting(WaitingFor::Card, Some(text_edit()), 4), (words.computer.typed)(4.0), false),
        (waiting(WaitingFor::Card, Some(text_edit()), 0), (words.computer.waiting.card)("TextEdit"), false),
        (ComputerOutcome::Refused { app: text_edit(), typed: 0 }, (words.computer.refused)("TextEdit"), true),
        (blocked(Blocked::Rules(Refusal::Password)), words.computer.blocked.password.to_owned(), true),
        (blocked(Blocked::NoElement), words.computer.blocked.no_element.to_owned(), true),
        (done(true, None, None, true), words.computer.unread.to_owned(), false),
        (failed("noReading"), words.computer.failed.no_reading.to_owned(), true),
        (failed("turnEnded"), words.computer.failed.turn_ended.to_owned(), true),
        (failed("idle"), words.computer.failed.idle.to_owned(), true),
        (failed("The click was refused."), (words.computer.failed.other)("The click was refused."), true),
        (ComputerOutcome::UnknownApp { close: vec!["TextEdit".into()] }, (words.computer.unknown_app)(&["TextEdit".into()]), true),
        (ComputerOutcome::Missing { missing: vec![ComputerMissing::Screen] }, (words.computer.missing)(&["screen".into()]), true),
        (ComputerOutcome::Off, words.computer.off.to_owned(), true),
        (ComputerOutcome::Stopped, words.computer.stopped.to_owned(), true),
    ];
    for (outcome, expected, is_error) in cases {
        let called = ends(outcome.clone()).await;
        assert!(called.said.contains(&expected), "{outcome:?}: {}", called.said);
        assert_eq!(called.is_error, is_error, "{outcome:?}");
    }
}

#[tokio::test]
async fn every_reason_to_block_has_its_words() {
    let rules = [Refusal::Stale, Refusal::CardWaiting, Refusal::NoApp, Refusal::SystemWindow, Refusal::PlanMode, Refusal::Password, Refusal::Shortcut, Refusal::Sequence];
    let why = rules.into_iter().map(Blocked::Rules).chain([Blocked::NoPicture, Blocked::StalePicture, Blocked::NoWindow, Blocked::Outside, Blocked::NoElement]);
    for why in why {
        assert_ne!(ends(ComputerOutcome::Blocked { why, typed: 0 }).await.said, "", "{why:?}");
    }
}

/// only looks in plan mode, asked at each call
#[tokio::test]
async fn only_looks_in_plan_mode() {
    let cases = [
        ("open_app", json!({ "app": "TextEdit" })),
        ("click", json!({ "x": 1, "y": 1 })),
        ("type", json!({ "text": "a" })),
        ("press", json!({ "keys": "a" })),
        ("scroll", json!({ "direction": "up" })),
    ];
    for (name, args) in cases {
        let called = call_as(Caller::new(fine(), true), name, args).await;
        assert_eq!(called.asked, [], "{name}");
        assert!(called.is_error, "{name}");
        assert!(called.said.contains(st().computer.blocked.plan_mode), "{name}");
    }
    assert_eq!(call_as(Caller::new(fine(), true), "look", json!({})).await.asked, [ComputerRequest::Look]);
}

struct Server;

impl ComputerServer for Server {
    fn plan_mode(&self, _: &str) -> bool {
        false
    }

    fn snowkite_in_browser(&self) -> bool {
        false
    }

    fn is_snowkite_page(&self, _: &str) -> bool {
        false
    }

    fn in_turn(&self, _: &str) -> bool {
        true
    }

    fn app_names<'a>(&'a self, _: &'a str) -> LocalBoxFuture<'a, Vec<(String, String)>> {
        ready(vec![("TextEdit".to_owned(), "TextEdit".to_owned())]).boxed_local()
    }

    fn app_icon<'a>(&'a self, _: &'a str) -> LocalBoxFuture<'a, Option<Vec<u8>>> {
        ready(None).boxed_local()
    }

    fn on_apps(&self, _: Vec<ComputerApp>) {}

    fn interrupt(&self, _: &str) -> LocalBoxFuture<'static, Result<(), String>> {
        ready(Ok(())).boxed_local()
    }

    fn on_state(&self, _: &str, _: Option<&ComputerState>) {}

    fn host(&self) -> String {
        "Snowkite".into()
    }

    fn find_app<'a>(&'a self, _: &'a str) -> LocalBoxFuture<'a, AppSearch> {
        ready(AppSearch::App(text_edit())).boxed_local()
    }
}

struct OnFake(Rc<Computers>);

impl ComputerCaller for OnFake {
    fn act(&self, request: ComputerRequest) -> LocalBoxFuture<'static, ComputerOutcome> {
        self.0.act("a", request).boxed_local()
    }

    fn plan_mode(&self) -> bool {
        false
    }
}

/// waits for the card, then acts on the screen
#[tokio::test]
async fn waits_for_the_card_then_acts_on_the_screen() {
    LocalSet::new()
        .run_until(async {
            let root = tempfile::tempdir().unwrap();
            let (fake, folder) = (root.path().join("fake"), root.path().join("computer"));
            fs::create_dir_all(&fake).unwrap();
            let mut env: Environment = environment::current();
            env.insert("OFFICE_COMPUTER_DRIVER".into(), FAKE.into());
            env.insert("OFFICE_COMPUTER_WATCH".into(), FAKE.into());
            env.insert("FAKE_COMPUTER".into(), fake.to_str().unwrap().into());
            let driver = MacDriver::new(&folder, env.clone());
            let computers = Computers::new(ComputersDeps {
                always: AgreedApps::new(root.path().join("apps.json"), |said| panic!("{said}")),
                driver: Rc::new(driver),
                watch: Box::new(move |on_reading| Box::new(ComputerWatch::new(on_reading, env)) as Box<dyn Watcher>),
                support: ComputerSupport::Yes,
                server: Rc::new(Server),
                limits: Limits::default(),
            });
            computers.turn_on("a").await;
            let done = || fs::read_to_string(fake.join("actions.jsonl")).unwrap_or_default();
            let caller = OnFake(computers.clone());
            let opening = spawn_local(async move { rpc_to(&caller, "tools/call", json!({ "name": "open_app", "arguments": { "app": "TextEdit" } })).await });
            let limit = Instant::now() + Duration::from_secs(20);
            let card = loop {
                if let Some(card) = computers.state("a").and_then(|state| state.card) {
                    break card;
                }
                assert!(Instant::now() < limit, "no card");
                sleep(Duration::from_millis(10)).await;
            };
            assert!(!done().contains("\"start\""));
            computers.answer("a", &card.id, ComputerAnswer::Allow);
            let answer = opening.await.unwrap();
            let content = answer["result"]["content"].as_array().unwrap();
            assert_eq!(answer["result"]["isError"], Value::Null, "{}", content[0]);
            assert!(done().contains("\"start\""));
            assert_eq!(content.last().unwrap()["type"], "image");
            computers.shutdown().await;
        })
        .await;
}

/// has a key of its own, apart from the other addresses
#[test]
fn has_a_key_of_its_own() {
    let secret = Secret::from("secret".to_owned());
    assert_ne!(computer_key(&secret, "a").expose(), computer_key(&secret, "b").expose());
    assert_ne!(computer_key(&secret, "a").expose(), session_mcp_key(&secret, "a").expose());
}

/// is added to the --mcp-config of the browsers, and found there
#[test]
fn is_added_to_the_mcp_config_of_the_browsers() {
    let computer = computer_mcp_config("http://127.0.0.1:1/computer/a/k");
    let browsers = json!({ "mcpServers": { "playwright": { "command": "x" } } }).to_string();
    let both: Value = serde_json::from_str(&with_computer_server(Some(&browsers), &computer)).unwrap();
    assert_eq!(both["mcpServers"].as_object().unwrap().keys().collect::<Vec<_>>(), ["playwright", "computer"]);
    let alone: Value = serde_json::from_str(&with_computer_server(None, &computer)).unwrap();
    assert_eq!(alone["mcpServers"]["computer"], json!({ "type": "http", "url": "http://127.0.0.1:1/computer/a/k" }));
    assert!(has_computer_server(Some(&with_computer_server(Some(&browsers), &computer))));
    assert!(!has_computer_server(Some(&browsers)));
    assert!(!has_computer_server(None));
    assert!(!has_computer_server(Some("not json")));
}

fn info(over: &Value) -> SessionInfo {
    let mut info = json!({
        "id": "a", "name": "", "cwd": "", "model": "", "activeModel": "", "permissionMode": "default", "state": "wait",
        "stateSince": 0, "createdAt": 0, "turns": 0, "permissions": [], "subagents": [], "command": "", "lastMessage": "",
        "resumable": false, "lastSeq": 0,
    });
    info.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
    serde_json::from_value(info).expect("a session")
}

fn others() -> [Value; 7] {
    [
        json!({ "trigger": { "id": "t", "name": "T" } }),
        json!({ "team": { "runId": "r", "teamId": "t", "name": "T", "member": "m" } }),
        json!({ "spawned": true }),
        json!({ "spawnedBy": "b" }),
        json!({ "fromRun": true }),
        json!({ "untrusted": true }),
        json!({ "provider": "codex" }),
    ]
}

/// Computers as the switch sees it: what it was told to do.
#[derive(Default)]
struct Noted(RefCell<Vec<String>>);

impl Noted {
    fn note(&self, call: impl Into<String>) -> LocalBoxFuture<'static, ()> {
        self.0.borrow_mut().push(call.into());
        ready(()).boxed_local()
    }

    fn calls(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}

impl ComputerSwitches for Noted {
    fn turn_on(&self, session_id: &str) -> LocalBoxFuture<'static, ()> {
        self.note(format!("turnOn {session_id}"))
    }

    fn turn_off(&self, session_id: &str) {
        drop(self.note(format!("turnOff {session_id}")));
    }

    fn rest(&self, session_id: &str) {
        drop(self.note(format!("rest {session_id}")));
    }

    fn install(&self) -> LocalBoxFuture<'static, ()> {
        self.note("install")
    }

    fn check(&self) -> LocalBoxFuture<'static, ()> {
        self.note("check")
    }

    fn ask(&self, permission: Permission) -> LocalBoxFuture<'static, ()> {
        self.note(format!("ask {}", of(permission)))
    }

    fn open_pane(&self, permission: Permission) -> LocalBoxFuture<'static, ()> {
        self.note(format!("openPane {}", of(permission)))
    }
}

fn of(permission: Permission) -> &'static str {
    if permission == Permission::Screen { "screen" } else { "accessibility" }
}

fn switches() -> (Rc<Noted>, Switch) {
    let noted = Rc::new(Noted::default());
    (noted.clone(), Switch::new(noted))
}

/// is for a session of the user, on Claude, in a trusted folder
#[test]
fn is_for_a_session_of_the_user() {
    assert!(may_use_computer(&info(&json!({}))));
    for over in others() {
        assert!(!may_use_computer(&info(&over)), "{over}");
    }
}

/// refuses to turn any other session on
#[tokio::test]
async fn refuses_to_turn_any_other_session_on() {
    let (noted, switch) = switches();
    let refused = |support, over: &Value, action| switch.command(support, &info(over), action).map(drop);
    for over in others() {
        assert_eq!(refused(ComputerSupport::Yes, &over, ComputerCommand::On), Err(st().computer.not_here), "{over}");
    }
    assert_eq!(refused(ComputerSupport::OldMac, &json!({}), ComputerCommand::On), Err(st().computer.unsupported));
    assert_eq!(refused(ComputerSupport::NotMac, &json!({}), ComputerCommand::Install), Err(st().computer.unsupported));
    assert_eq!(noted.calls().into_iter().filter(|call| !call.starts_with("turnOff")).count(), 0);
}

/// does what each message of the page asks
#[tokio::test]
async fn does_what_each_message_of_the_page_asks() {
    let (noted, switch) = switches();
    // a pause is no more: the word of an older page asks for nothing
    for action in ["on", "resume", "install", "check", "askScreen", "askAccessibility", "openScreen", "openAccessibility", "off"] {
        switch.command(ComputerSupport::Yes, &info(&json!({})), ComputerCommand::from(action)).unwrap().await;
    }
    assert_eq!(noted.calls(), ["turnOn a", "install", "check", "ask screen", "ask accessibility", "openPane screen", "openPane accessibility", "turnOff a"]);
}

/// follows the session: off when it rests or closes, once, and when it may no longer have it
#[test]
fn follows_the_session() {
    let (noted, switch) = switches();
    switch.follow(&info(&json!({})));
    assert_eq!(noted.calls(), Vec::<String>::new());
    switch.follow(&info(&json!({ "resting": true, "state": "closed" })));
    switch.follow(&info(&json!({ "resting": true, "state": "closed" })));
    assert_eq!(noted.calls(), ["rest a"]);
    switch.follow(&info(&json!({})));
    switch.follow(&info(&json!({ "state": "closed" })));
    assert_eq!(noted.calls(), ["rest a", "rest a"]);
    switch.follow(&info(&json!({ "provider": "codex" })));
    assert_eq!(noted.calls().last().unwrap(), "turnOff a");
}

/// turned on while closed, is not taken for a session that just closed
#[tokio::test]
async fn turned_on_while_closed_is_not_taken_for_one_that_just_closed() {
    let (noted, switch) = switches();
    switch.command(ComputerSupport::Yes, &info(&json!({ "state": "closed" })), ComputerCommand::On).unwrap().await;
    noted.0.borrow_mut().clear();
    switch.follow(&info(&json!({ "state": "closed" })));
    assert_eq!(noted.calls(), Vec::<String>::new());
}

/// is supported from macOS 15 (Darwin 24)
#[test]
fn is_supported_from_macos_15() {
    assert_eq!(computer_support("macos", "24.0.0"), ComputerSupport::Yes);
    assert_eq!(computer_support("macos", "27.2.0"), ComputerSupport::Yes);
    assert_eq!(computer_support("macos", "23.6.0"), ComputerSupport::OldMac);
    assert_eq!(computer_support("linux", "6.8.0"), ComputerSupport::NotMac);
    assert_eq!(computer_support("windows", "10.0.26100"), ComputerSupport::NotMac);
}

/// names the program macOS gives the permissions to
#[test]
fn names_the_program_macos_gives_the_permissions_to() {
    let host = |in_app, terminal: &str| computer_host(in_app, &Environment::from([("TERM_PROGRAM".to_owned(), terminal.to_owned())]));
    assert_eq!(host(true, "Apple_Terminal"), "Snowkite");
    assert_eq!(host(false, "Apple_Terminal"), "Terminal");
    assert_eq!(host(false, "iTerm.app"), "iTerm");
    assert_eq!(host(false, "ghostty"), "ghostty");
    assert_eq!(host(false, ""), st().computer.terminal);
    assert_eq!(computer_host(false, &Environment::new()), st().computer.terminal);
}

/// A driver whose every step fails for its own reason.
struct Failing(Cell<DriverReason>);

impl Failing {
    fn fail<T: 'static>(&self, reason: DriverReason) -> LocalBoxFuture<'_, Result<T, DriverError>> {
        self.0.set(reason);
        ready(Err(DriverError::new(reason, "in English"))).boxed_local()
    }
}

impl ComputerDriver for Failing {
    fn installed(&self) -> LocalBoxFuture<'_, bool> {
        ready(true).boxed_local()
    }

    fn install(&self) -> LocalBoxFuture<'_, Result<(), DriverError>> {
        self.fail(DriverReason::Network)
    }

    fn start(&self) -> LocalBoxFuture<'_, Result<Rc<dyn Driver>, DriverError>> {
        self.fail(DriverReason::Timeout)
    }

    fn ask(&self, _: Permission) -> LocalBoxFuture<'_, Result<(), DriverError>> {
        self.fail(DriverReason::Refused)
    }

    fn open_pane(&self, _: Permission) -> LocalBoxFuture<'_, Result<(), DriverError>> {
        self.fail(DriverReason::Checksum)
    }
}

/// says in the user’s language why the driver could not be installed or started
#[tokio::test]
async fn says_in_the_users_language_why_the_driver_failed() {
    let logged = Rc::new(Cell::new(0));
    let count = logged.clone();
    let driver = translated_driver(Rc::new(Failing(Cell::new(DriverReason::Stopped))), move |_, error| {
        assert_eq!(error.message, "in English");
        count.set(count.get() + 1);
    });
    let words = &st().computer.driver;
    assert_eq!(driver.install().await, Err(DriverError::new(DriverReason::Network, words.network)));
    assert_eq!(driver.start().await.err(), Some(DriverError::new(DriverReason::Timeout, words.timeout)));
    assert_eq!(driver.open_pane(Permission::Screen).await, Err(DriverError::new(DriverReason::Checksum, words.checksum)));
    // the driver's own words say more than a sentence of ours would
    assert_eq!(driver.ask(Permission::Screen).await, Err(DriverError::new(DriverReason::Refused, "in English")));
    assert!(driver.installed().await);
    assert_eq!(logged.get(), 3);
}
