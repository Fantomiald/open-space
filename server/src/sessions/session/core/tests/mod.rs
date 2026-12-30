//! The tests of the old `sessions.test.ts` that drive one session, on a session given a scripted process and fake deps.

mod life;
mod notes;
mod requests;
mod steer;
mod turns;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::{LocalBoxFuture, ready};
use serde_json::{Value, json};
use shared::types::{AttentionKind, CodeRepo, ImageUpload, Num, OfficeEvent, OwnMessage, Quota, ServerMessage, SessionInfo, SlashCommand};
use tempfile::TempDir;
use tokio::sync::oneshot;
use tokio::task::{LocalSet, spawn_local};

use crate::base::fixture;
use crate::base::json::{self, Json};
use crate::claude::asides::Titler;
use crate::claude::process::{ElicitationAnswer, ExitInfo, LaunchOptions, PermissionAnswer, ProcessHandle, ProcessHandlers};
use crate::claude::stream::normalizer::AgentLaunch;
use crate::files::guard::attachments::{copy_attachment, kept_image, save_attachment};
use crate::files::guard::uploads::upload_path;
use crate::scripts::shell::{ShellOptions, ShellResult, ShellRunner, Stops};
use crate::sessions::session::{Session, SessionDeps, TurnEnd, new_session_info};
use crate::sessions::store::log::SessionLog;

type OnMessage = Box<dyn FnMut(Json)>;
type OnExit = Box<dyn FnOnce(ExitInfo)>;

type Answer = Result<Json, String>;

/// How the scripted Claude Code answers control requests: as it does, unless a test says otherwise.
#[derive(Default)]
pub(in crate::sessions::session) struct Answers {
    /// answers by subtype, in place of the usual ones
    pub replies: RefCell<HashMap<String, Value>>,
    pub refused: RefCell<HashSet<String>>,
    /// the subtypes left without an answer until `release`
    pub held: RefCell<HashSet<String>>,
    waiting: RefCell<Vec<(oneshot::Sender<Answer>, Answer)>>,
}

impl Answers {
    pub fn refuse(&self, subtype: &str) {
        self.refused.borrow_mut().insert(subtype.to_owned());
    }

    pub fn reply(&self, subtype: &str, answer: Value) {
        self.replies.borrow_mut().insert(subtype.to_owned(), answer);
    }

    pub fn hold(&self, subtype: &str) {
        self.held.borrow_mut().insert(subtype.to_owned());
    }

    /// Sends the answers held back.
    pub fn release(&self) {
        for (answer, what) in self.waiting.borrow_mut().drain(..) {
            let _ = answer.send(what);
        }
    }

    /// Fails the requests held back, as a process gone does.
    pub fn fail(&self) {
        self.waiting.borrow_mut().clear();
    }

    fn to(&self, request: &Json) -> LocalBoxFuture<'static, Answer> {
        let subtype = request.get("subtype").and_then(Value::as_str).unwrap_or_default().to_owned();
        let usual = match subtype.as_str() {
            "remote_control" if request.get("enabled") == Some(&Value::Bool(true)) => {
                json!({ "session_url": "https://claude.ai/code/session_test", "bridge_session_id": "cse_test" })
            }
            "mcp_status" => {
                json!({ "mcpServers": [{ "name": "docs", "status": "connected", "config": { "type": "stdio" }, "source": "project", "tools": [{ "name": "search" }] }] })
            }
            "mcp_authenticate" => json!({ "authUrl": "https://auth.example.com/sign-in", "requiresUserAction": true, "callbackExpected": true }),
            _ => json!({}),
        };
        let answer = self.replies.borrow().get(&subtype).cloned().unwrap_or(usual);
        // "reattach" refuses only the asking that goes back to an earlier session of claude.ai
        let refused = self.refused.borrow();
        let answer = if refused.contains(&subtype) || (refused.contains("reattach") && request.contains_key("reattach_session_id")) {
            Err("refused".to_owned())
        } else {
            let Value::Object(answer) = answer else { panic!("an answer is an object") };
            Ok(answer)
        };
        if self.held.borrow().contains(&subtype) {
            let (sender, receiver) = oneshot::channel();
            self.waiting.borrow_mut().push((sender, answer));
            return Box::pin(async move { receiver.await.unwrap_or_else(|_| Err("gone".to_owned())) });
        }
        Box::pin(ready(answer))
    }
}

/// Runs a "!" command: its output says what was asked and where, and "wait" goes on until it is stopped.
struct FakeShell;

impl ShellRunner for FakeShell {
    fn run(&self, command: &str, cwd: &Path, mut stops: Stops, _options: Option<ShellOptions>) -> LocalBoxFuture<'static, ShellResult> {
        let folder = cwd.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let stdout = format!("ran {command} in {folder}");
        let result = ShellResult { code: Some(i32::from(command.starts_with("false"))), stdout: stdout.clone(), output: stdout, ms: 5, ..ShellResult::default() };
        if command != "wait" {
            return Box::pin(ready(result));
        }
        let (ended, end) = oneshot::channel();
        spawn_local(async move {
            let _ = stops[0].wait_for(|stop| *stop).await;
            let _ = ended.send(ShellResult { code: None, stopped: true, ..result });
        });
        Box::pin(async move { end.await.expect("the command ends") })
    }
}

/// A scripted stand-in for the claude process: the tests feed it captured lines and watch what the session writes back.
pub(crate) struct FakeProcess {
    pub alive: Cell<bool>,
    pub sent: RefCell<Vec<String>>,
    pub sent_images: RefCell<Vec<usize>>,
    pub steered: RefCell<Vec<(String, String)>>,
    pub unsteered: RefCell<Vec<String>>,
    pub answers: RefCell<Vec<Value>>,
    pub elicitations: RefCell<Vec<Value>>,
    pub interrupts: Cell<u32>,
    pub controls: RefCell<Vec<Value>>,
    pub stop_calls: RefCell<Vec<u128>>,
    /// asked to stop, it stays until the test makes it exit, as a real one does for a moment
    pub lingers: Cell<bool>,
    pub launch: LaunchOptions,
    answers_controls: Rc<Answers>,
    on_message: RefCell<Option<OnMessage>>,
    on_exit: RefCell<Option<OnExit>>,
}

impl FakeProcess {
    pub fn new(launch: LaunchOptions, handlers: ProcessHandlers) -> Rc<Self> {
        Self::answering(launch, handlers, Rc::default())
    }

    /// The same, its control requests answered as the test says.
    pub(in crate::sessions::session) fn answering(launch: LaunchOptions, handlers: ProcessHandlers, answers_controls: Rc<Answers>) -> Rc<Self> {
        Rc::new(Self {
            alive: Cell::new(true),
            sent: RefCell::default(),
            sent_images: RefCell::default(),
            steered: RefCell::default(),
            unsteered: RefCell::default(),
            answers: RefCell::default(),
            elicitations: RefCell::default(),
            interrupts: Cell::new(0),
            controls: RefCell::default(),
            stop_calls: RefCell::default(),
            lingers: Cell::new(false),
            launch,
            answers_controls,
            on_message: RefCell::new(Some(handlers.on_message)),
            on_exit: RefCell::new(Some(handlers.on_exit)),
        })
    }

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

pub(crate) struct Fake(pub(crate) Rc<FakeProcess>);

impl ProcessHandle for Fake {
    fn alive(&self) -> bool {
        self.0.alive.get()
    }
    fn send(&self, text: &str, images: &[ImageUpload]) -> bool {
        self.0.sent.borrow_mut().push(text.to_owned());
        self.0.sent_images.borrow_mut().push(images.len());
        true
    }
    fn steer(&self, id: &str, text: &str, _images: &[ImageUpload]) -> bool {
        self.0.steered.borrow_mut().push((id.to_owned(), text.to_owned()));
        true
    }
    fn unsteer(&self, id: &str) {
        self.0.unsteered.borrow_mut().push(id.to_owned());
    }
    fn answer_permission(&self, request_id: &str, answer: PermissionAnswer) {
        let answer = match answer {
            PermissionAnswer::Allow { input, updates } => json!({ "allow": true, "input": input, "updates": updates }),
            PermissionAnswer::Deny { reason: None } => json!({ "allow": false }),
            PermissionAnswer::Deny { reason: Some(reason) } => json!({ "allow": false, "reason": reason }),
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
        let answer = self.0.answers_controls.to(&request);
        self.0.controls.borrow_mut().push(Value::Object(request));
        answer
    }
    fn stop(&self, grace: Duration) -> LocalBoxFuture<'static, ()> {
        self.0.stop_calls.borrow_mut().push(grace.as_millis());
        if !self.0.lingers.get() {
            self.0.exit(Some(0), None, "");
        }
        Box::pin(ready(()))
    }
}

pub(crate) fn fixture_lines(name: &str) -> Vec<String> {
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
    pub claude: Rc<Answers>,
    pub titler: RefCell<Option<Titler>>,
    pub repo: RefCell<Option<CodeRepo>>,
    pub costless: Cell<bool>,
    pub spends: RefCell<Vec<(f64, Option<String>)>>,
    pub stopped_workers: Cell<u32>,
    pub failed_compactions: Cell<u32>,
}

impl SessionDeps for Rc<Deps> {
    fn spawn_process(&self, launch: LaunchOptions, handlers: ProcessHandlers) -> Result<Rc<dyn ProcessHandle>, String> {
        let process = FakeProcess::answering(launch, handlers, self.claude.clone());
        self.processes.borrow_mut().push(process.clone());
        Ok(Rc::new(Fake(process)))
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
    fn kept_image(&self, name: &str) -> Option<ImageUpload> {
        kept_image(&self.dir.path().join("attachments"), name)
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
    fn titler(&self) -> Option<Titler> {
        self.titler.borrow().clone()
    }
    fn code_repo(&self, _file: &str) -> Option<CodeRepo> {
        self.repo.borrow().clone()
    }
    fn run_shell(&self) -> Option<Rc<dyn ShellRunner>> {
        Some(Rc::new(FakeShell))
    }
    fn costless(&self) -> bool {
        self.costless.get()
    }
    fn on_spend(&self, dollars: f64, uncounted: Option<&str>) {
        self.spends.borrow_mut().push((dollars, uncounted.map(str::to_owned)));
    }
    fn stop_workers(&self) {
        self.stopped_workers.set(self.stopped_workers.get() + 1);
    }
    fn on_auto_compact_failed(&self) {
        self.failed_compactions.set(self.failed_compactions.get() + 1);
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
            claude: Rc::default(),
            titler: RefCell::default(),
            repo: RefCell::default(),
            costless: Cell::new(false),
            spends: RefCell::default(),
            stopped_workers: Cell::new(0),
            failed_compactions: Cell::new(0),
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
pub(crate) async fn local<T>(test: impl Future<Output = T>) -> T {
    LocalSet::new().run_until(test).await
}

/// Lets `ms` go by, and every task that was due run.
pub(crate) async fn wait(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

/// The words of a result line.
pub(crate) fn result(text: &str) -> Value {
    json!({ "type": "result", "subtype": "success", "is_error": false, "result": text, "duration_ms": 900 })
}

pub(crate) fn init(conversation: &str) -> Value {
    json!({ "type": "system", "subtype": "init", "model": "m", "slash_commands": [], "session_id": conversation })
}

pub(crate) fn text_message(text: &str) -> Value {
    json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": text }] } })
}

pub(crate) fn can_use_tool(request_id: &str, tool: &str, input: Value) -> Value {
    json!({ "type": "control_request", "request_id": request_id, "request": { "subtype": "can_use_tool", "tool_name": tool, "input": input, "tool_use_id": "t1" } })
}
