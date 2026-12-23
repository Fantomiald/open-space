//! The tests of server/sessions.test.ts that drive one session, on a session given a scripted process and fake deps.

mod life;
mod notes;
mod requests;
mod turns;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::{LocalBoxFuture, ready};
use serde_json::{Value, json};
use shared::types::{AttentionKind, ImageUpload, Num, OfficeEvent, OwnMessage, Quota, ServerMessage, SessionInfo, SlashCommand};
use tempfile::TempDir;
use tokio::task::LocalSet;

use crate::base::fixture;
use crate::base::json::{self, Json};
use crate::claude::process::{ElicitationAnswer, ExitInfo, LaunchOptions, PermissionAnswer, ProcessHandle, ProcessHandlers};
use crate::claude::stream::normalizer::AgentLaunch;
use crate::files::guard::attachments::{copy_attachment, save_attachment};
use crate::files::guard::uploads::upload_path;
use crate::sessions::session::{Session, SessionDeps, TurnEnd, new_session_info};
use crate::sessions::store::log::SessionLog;

type OnMessage = Box<dyn FnMut(Json)>;
type OnExit = Box<dyn FnOnce(ExitInfo)>;

/// A scripted stand-in for the claude process: the tests feed it captured lines and watch what the session writes back.
pub(in crate::sessions::session) struct FakeProcess {
    pub alive: Cell<bool>,
    pub sent: RefCell<Vec<String>>,
    pub sent_images: RefCell<Vec<usize>>,
    pub answers: RefCell<Vec<Value>>,
    pub elicitations: RefCell<Vec<Value>>,
    pub interrupts: Cell<u32>,
    pub controls: RefCell<Vec<Value>>,
    pub stop_calls: RefCell<Vec<u128>>,
    /// asked to stop, it stays until the test makes it exit, as a real one does for a moment
    pub lingers: Cell<bool>,
    pub launch: LaunchOptions,
    on_message: RefCell<Option<OnMessage>>,
    on_exit: RefCell<Option<OnExit>>,
}

impl FakeProcess {
    pub fn emit(&self, message: Value) {
        let Value::Object(message) = message else { panic!("a line is an object") };
        let mut handler = self.on_message.borrow_mut().take().expect("no line is read while another is");
        handler(message);
        *self.on_message.borrow_mut() = Some(handler);
    }

    /// Feeds lines of a captured stream-json file, like the real process would print them.
    pub fn feed_part(&self, name: &str, from: usize, to: Option<usize>) {
        let lines = fixture_lines(name);
        for line in &lines[from..to.unwrap_or(lines.len())] {
            self.emit(json::parse(line).expect("a fixture line is JSON"));
        }
    }

    pub fn feed(&self, name: &str) {
        self.feed_part(name, 0, None);
    }

    pub fn exit(&self, code: Option<i32>, signal: Option<&str>, stderr: &str) {
        if !self.alive.replace(false) {
            return;
        }
        let handler = self.on_exit.borrow_mut().take().expect("it exits once");
        handler(ExitInfo { code, signal: signal.map(str::to_owned), stderr: stderr.to_owned() });
    }

    pub fn sent(&self) -> Vec<String> {
        self.sent.borrow().clone()
    }

    pub fn last_sent(&self) -> String {
        self.sent.borrow().last().cloned().unwrap_or_default()
    }
}

pub(in crate::sessions::session) struct Fake(Rc<FakeProcess>);

impl ProcessHandle for Fake {
    fn alive(&self) -> bool {
        self.0.alive.get()
    }
    fn send(&self, text: &str, images: &[ImageUpload]) -> bool {
        self.0.sent.borrow_mut().push(text.to_owned());
        self.0.sent_images.borrow_mut().push(images.len());
        true
    }
    fn answer_permission(&self, request_id: &str, answer: PermissionAnswer) {
        let answer = match answer {
            PermissionAnswer::Allow { input, updates } => json!({ "allow": true, "input": input, "updates": updates }),
            PermissionAnswer::Deny => json!({ "allow": false }),
        };
        self.0.answers.borrow_mut().push(json!({ "requestId": request_id, "answer": answer }));
    }
    fn answer_elicitation(&self, request_id: &str, answer: ElicitationAnswer) {
        let answer = match answer {
            ElicitationAnswer::Accept { content } => json!({ "action": "accept", "content": content }),
            ElicitationAnswer::Decline => json!({ "action": "decline" }),
        };
        self.0.elicitations.borrow_mut().push(json!({ "requestId": request_id, "answer": answer }));
    }
    fn refuse_control(&self, _request_id: &str) {}
    fn interrupt(&self) {
        self.0.interrupts.set(self.0.interrupts.get() + 1);
    }
    fn control(&self, request: Json) -> LocalBoxFuture<'static, Result<Json, String>> {
        self.0.controls.borrow_mut().push(Value::Object(request));
        Box::pin(ready(Ok(Json::new())))
    }
    fn stop(&self, grace: Duration) -> LocalBoxFuture<'static, ()> {
        self.0.stop_calls.borrow_mut().push(grace.as_millis());
        if !self.0.lingers.get() {
            self.0.exit(Some(0), None, "");
        }
        Box::pin(ready(()))
    }
}

pub(in crate::sessions::session) fn fixture_lines(name: &str) -> Vec<String> {
    let file = fixture(&format!("{name}.jsonl"));
    std::fs::read_to_string(file).expect("the fixture is there").lines().filter(|line| !line.is_empty()).map(str::to_owned).collect()
}

pub(in crate::sessions::session) struct Deps {
    pub dir: TempDir,
    pub log: SessionLog,
    pub processes: RefCell<Vec<Rc<FakeProcess>>>,
    pub messages: RefCell<Vec<ServerMessage>>,
    pub attention: RefCell<Vec<AttentionKind>>,
    pub turn_ends: RefCell<Vec<TurnEnd>>,
    pub commands: RefCell<Vec<String>>,
    pub quota: RefCell<Option<Quota>>,
    pub clock: Cell<Option<f64>>,
    pub idle_ms: Cell<u64>,
    pub max_live: Cell<usize>,
    pub run_permission_ms: Cell<u64>,
    pub shared_browser: Cell<bool>,
    pub prompt_suggestions: Cell<bool>,
    pub secrets: RefCell<Option<Vec<String>>>,
}

impl SessionDeps for Rc<Deps> {
    fn spawn_process(&self, launch: LaunchOptions, handlers: ProcessHandlers) -> Rc<dyn ProcessHandle> {
        let process = Rc::new(FakeProcess {
            alive: Cell::new(true),
            sent: RefCell::default(),
            sent_images: RefCell::default(),
            answers: RefCell::default(),
            elicitations: RefCell::default(),
            interrupts: Cell::new(0),
            controls: RefCell::default(),
            stop_calls: RefCell::default(),
            lingers: Cell::new(false),
            launch,
            on_message: RefCell::new(Some(handlers.on_message)),
            on_exit: RefCell::new(Some(handlers.on_exit)),
        });
        self.processes.borrow_mut().push(process.clone());
        Rc::new(Fake(process))
    }
    fn log(&self) -> SessionLog {
        self.log.clone()
    }
    fn broadcast(&self, message: ServerMessage) {
        self.messages.borrow_mut().push(message);
    }
    fn persist(&self) {}
    fn on_init_commands(&self, names: Vec<String>) {
        *self.commands.borrow_mut() = names;
    }
    fn on_command_details(&self, _commands: Vec<SlashCommand>) {}
    fn on_quota(&self, quota: Quota) {
        *self.quota.borrow_mut() = Some(quota);
    }
    fn allowed_directory(&self, cwd: &str) -> Option<String> {
        Path::new(cwd).is_dir().then(|| cwd.to_owned())
    }
    fn save_image(&self, image: &ImageUpload) -> Result<String, String> {
        save_attachment(&self.dir.path().join("attachments"), image).map_err(|error| error.to_string())
    }
    fn live_count(&self) -> usize {
        self.processes.borrow().iter().filter(|process| process.alive.get()).count()
    }
    fn max_live(&self) -> usize {
        self.max_live.get()
    }
    fn idle_ms(&self) -> u64 {
        self.idle_ms.get()
    }
    fn agent_launch(&self, _cwd: &str, _conversation: &str, _agent: &str) -> Option<AgentLaunch> {
        None
    }
    fn on_attention(&self, kind: AttentionKind, _session: &SessionInfo) {
        self.attention.borrow_mut().push(kind);
    }
    fn on_turn_end(&self, _session: &SessionInfo, how: TurnEnd) {
        self.turn_ends.borrow_mut().push(how);
    }
    fn now(&self) -> f64 {
        self.clock.get().unwrap_or_else(|| crate::base::now_ms() as f64)
    }
    fn grace_ms(&self) -> u64 {
        40
    }
    fn run_permission_ms(&self) -> u64 {
        self.run_permission_ms.get()
    }
    fn shared_browser(&self) -> bool {
        self.shared_browser.get()
    }
    fn prompt_suggestions(&self) -> bool {
        self.prompt_suggestions.get()
    }
    fn secret_names(&self) -> Option<Vec<String>> {
        self.secrets.borrow().clone()
    }
    fn upload_path(&self, id: &str) -> Option<PathBuf> {
        upload_path(&self.dir.path().join("uploads"), id)
    }
    fn copy_file(&self, path: String) -> LocalBoxFuture<'static, Option<String>> {
        let folder = self.dir.path().join("attachments");
        Box::pin(async move { copy_attachment(&folder, Path::new(&path)).await })
    }
}

/// A session in its own folder, and everything it told.
pub(in crate::sessions::session) struct Context {
    pub deps: Rc<Deps>,
    pub session: Rc<Session>,
}

impl Context {
    pub fn new() -> Self {
        let dir = TempDir::new().expect("a temporary folder");
        let folder = dir.path().join("project-a");
        std::fs::create_dir_all(&folder).expect("the project folder");
        let deps = Rc::new(Deps {
            log: SessionLog::new(dir.path().join("log.jsonl"), |error| panic!("{error}")),
            processes: RefCell::default(),
            messages: RefCell::default(),
            attention: RefCell::default(),
            turn_ends: RefCell::default(),
            commands: RefCell::default(),
            quota: RefCell::default(),
            clock: Cell::new(None),
            idle_ms: Cell::new(60_000),
            max_live: Cell::new(8),
            run_permission_ms: Cell::new(0),
            shared_browser: Cell::new(false),
            prompt_suggestions: Cell::new(false),
            secrets: RefCell::default(),
            dir,
        });
        let session = Self::open(&deps);
        Self { deps, session }
    }

    pub fn open(deps: &Rc<Deps>) -> Rc<Session> {
        let folder = deps.dir.path().join("project-a");
        let info = new_session_info("s1", "Ada", &folder.to_string_lossy(), "", "auto", deps.now());
        Session::new(info, Rc::new(deps.clone()))
    }

    /// A session whose first message has left.
    pub fn sent(text: &str) -> Self {
        let context = Self::new();
        context.send(text);
        context
    }

    pub fn send(&self, text: &str) {
        self.session.send(text, Vec::new(), Vec::new(), false).expect("the message is taken");
    }

    pub fn info(&self) -> SessionInfo {
        self.session.snapshot()
    }

    pub fn process(&self, index: usize) -> Rc<FakeProcess> {
        self.deps.processes.borrow()[index].clone()
    }

    pub fn processes(&self) -> usize {
        self.deps.processes.borrow().len()
    }

    pub fn events(&self) -> Vec<OfficeEvent> {
        self.deps.messages.borrow().iter().filter_map(|message| if let OwnMessage::Ev { ev, .. } = &message.message { Some(ev.clone()) } else { None }).collect()
    }

    pub fn states(&self) -> Vec<String> {
        self.events().iter().filter_map(|ev| if let OfficeEvent::State { state, .. } = ev { Some(state.as_str().to_owned()) } else { None }).collect()
    }

    pub fn seqs(&self) -> Vec<f64> {
        self.deps.messages.borrow().iter().filter_map(|message| if let OwnMessage::Ev { seq: Num(seq), .. } = &message.message { Some(*seq) } else { None }).collect()
    }

    pub fn state(&self) -> String {
        self.info().state.as_str().to_owned()
    }

    pub fn queued(&self) -> Vec<String> {
        self.info().queued.unwrap_or_default().into_iter().map(|message| message.text).collect()
    }
}

/// Runs a test on the server's one thread, with time moved by hand.
pub(in crate::sessions::session) async fn local<T>(test: impl Future<Output = T>) -> T {
    LocalSet::new().run_until(test).await
}

/// Lets `ms` go by, and every task that was due run.
pub(in crate::sessions::session) async fn wait(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

/// The words of a result line.
pub(in crate::sessions::session) fn result(text: &str) -> Value {
    json!({ "type": "result", "subtype": "success", "is_error": false, "result": text, "duration_ms": 900 })
}

pub(in crate::sessions::session) fn init(conversation: &str) -> Value {
    json!({ "type": "system", "subtype": "init", "model": "m", "slash_commands": [], "session_id": conversation })
}

pub(in crate::sessions::session) fn text_message(text: &str) -> Value {
    json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": text }] } })
}

pub(in crate::sessions::session) fn can_use_tool(request_id: &str, tool: &str, input: Value) -> Value {
    json!({ "type": "control_request", "request_id": request_id, "request": { "subtype": "can_use_tool", "tool_name": tool, "input": input, "tool_use_id": "t1" } })
}
