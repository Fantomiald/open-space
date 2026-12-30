//! The tests of the old `sessions.test.ts` that open, save and close sessions, on a list given scripted processes and fake deps.

mod back;
mod create;
mod cut;
mod mentions;
mod places;
mod saved;
mod workers;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use shared::types::{OfficeEvent, OwnMessage, ServerMessage, SessionInfo, SessionOptions};
use tempfile::TempDir;

use crate::agents::session::AgentSessionLaunch;
use crate::base::config::{Config, load_config};
use crate::base::environment::Environment;
use crate::claude::process::{LaunchOptions, ProcessFactory, ProcessHandle, ProcessHandlers};
use crate::files::guard::paths::real_path;
use crate::keys::secrets::SecretStore;
use crate::sessions::manager::{AcpFactory, ManagerDeps, PipelineRun, SessionManager, Started};
use crate::sessions::session::core::tests::{Fake, FakeProcess};
pub(super) use crate::sessions::session::core::tests::{init, local, result, wait};
use crate::tools::catalog::NamedTool;

pub(super) type Processes = Rc<RefCell<Vec<Rc<FakeProcess>>>>;

pub(super) struct Deps {
    pub config: RefCell<Rc<Config>>,
    pub home: PathBuf,
    pub clock: Cell<Option<f64>>,
    pub processes: Processes,
    pub messages: RefCell<Vec<ServerMessage>>,
    pub logged: RefCell<Vec<String>>,
    /// the sessions have the open-space tools
    pub open_space: Cell<bool>,
    pub team_names: RefCell<Vec<String>>,
    pub pipelines: RefCell<Vec<PipelineRun>>,
    pub rested: RefCell<Vec<String>>,
    /// other agents may run, and these are ready
    pub agents: RefCell<Option<Vec<String>>>,
    /// the agents that cannot run for want of Node
    pub no_node: RefCell<Vec<String>>,
    /// the sessions on an agent start one, scripted like Claude Code's
    pub starts_agents: Cell<bool>,
    /// how often the key store was asked for
    pub keys_asked: Cell<u32>,
    /// the tools of the Tools page a session has: their names, and the runners asked about
    pub tools: RefCell<Vec<String>>,
    pub runners: RefCell<Vec<String>>,
    pub keep_checkpoints: Cell<bool>,
    /// what was cut goes on by itself
    pub resumes: Cell<bool>,
    pub cut: RefCell<Vec<String>>,
}

impl ManagerDeps for Deps {
    fn config(&self) -> Rc<Config> {
        self.config.borrow().clone()
    }
    fn spawn_process(&self) -> Option<ProcessFactory> {
        let processes = self.processes.clone();
        Some(Rc::new(move |launch, handlers: ProcessHandlers| {
            let process = FakeProcess::new(launch, handlers);
            processes.borrow_mut().push(process.clone());
            Rc::new(Fake(process)) as Rc<dyn ProcessHandle>
        }))
    }
    fn broadcast(&self, message: ServerMessage) {
        self.messages.borrow_mut().push(message);
    }
    fn home(&self) -> PathBuf {
        self.home.clone()
    }
    fn log(&self, message: &str) {
        self.logged.borrow_mut().push(message.to_owned());
    }
    fn now(&self) -> f64 {
        self.clock.get().unwrap_or_else(|| crate::base::now_ms() as f64)
    }
    fn grace_ms(&self) -> u64 {
        40
    }
    fn open_space_mcp(&self, _session_id: &str, _untrusted: bool) -> Option<String> {
        self.open_space.get().then(|| r#"{"mcpServers":{}}"#.to_owned())
    }
    fn tool_servers(&self, session_id: &str, runner: &str, off: &[String]) -> Option<String> {
        self.runners.borrow_mut().push(runner.to_owned());
        let kept: Vec<String> = self.tools.borrow().iter().filter(|name| !off.contains(name)).cloned().collect();
        (!kept.is_empty()).then(|| format!("{session_id}: {}", kept.join(",")))
    }
    fn hidden_servers(&self, _account: &str) -> Vec<String> {
        self.tools.borrow().iter().map(|name| format!("own-{name}")).collect()
    }
    fn named_tools(&self, _runner: &str, _claude: bool) -> Vec<NamedTool> {
        self.tools.borrow().iter().map(|name| NamedTool { name: name.clone(), tool: None, server: Some(name.clone()), logo: None }).collect()
    }
    fn team_names(&self, _run_id: &str) -> Vec<String> {
        self.team_names.borrow().clone()
    }
    fn pipelines(&self) -> Vec<PipelineRun> {
        self.pipelines.borrow().clone()
    }
    fn on_rested_alone(&self, session_id: &str) {
        self.rested.borrow_mut().push(session_id.to_owned());
    }
    fn secrets(&self) -> Option<Rc<SecretStore>> {
        self.keys_asked.set(self.keys_asked.get() + 1);
        None
    }
    fn keep_checkpoints(&self) -> bool {
        self.keep_checkpoints.get()
    }
    fn resumes_work(&self, _crashed: bool) -> bool {
        self.resumes.get()
    }
    fn on_cut(&self, sessions: &[SessionInfo]) {
        self.cut.borrow_mut().extend(sessions.iter().map(|session| session.id.clone()));
    }
    fn spawn_acp_process(&self) -> Option<AcpFactory> {
        if self.starts_agents.get() {
            let processes = self.processes.clone();
            return Some(Rc::new(move |asked: AgentSessionLaunch, handlers: ProcessHandlers| {
                let process = FakeProcess::new(LaunchOptions { acp: Some(asked.acp), ..asked.session }, handlers);
                processes.borrow_mut().push(process.clone());
                Ok(Rc::new(Fake(process)) as Rc<dyn ProcessHandle>)
            }));
        }
        self.agents.borrow().is_some().then(|| Rc::new(|_, _| Err("no agent is started by these tests".to_owned())) as AcpFactory)
    }
    fn lacks_node(&self, provider: &str) -> bool {
        self.no_node.borrow().iter().any(|each| each == provider)
    }
    fn agents_ready(&self) -> Vec<String> {
        self.agents.borrow().clone().unwrap_or_default()
    }
}

/// The folders of a test: `root` (the sessions' allowed folder) with project-a and project-b, the data folder, a home.
pub(super) struct World {
    /// removed with the world
    #[allow(dead_code)]
    pub dir: TempDir,
    pub base: PathBuf,
}

impl World {
    pub fn new() -> Self {
        let dir = TempDir::new().expect("a temporary folder");
        let base = real_path(dir.path()).expect("the folder is there");
        for project in ["root/project-a", "root/project-b", "home"] {
            std::fs::create_dir_all(base.join(project)).expect("a folder");
        }
        Self { dir, base }
    }

    /// With the separators of the system, as the server writes it.
    pub fn path(&self, relative: &str) -> PathBuf {
        self.base.join(relative).components().collect()
    }

    pub fn text(&self, relative: &str) -> String {
        self.path(relative).to_string_lossy().into_owned()
    }

    pub fn a(&self) -> String {
        self.text("root/project-a")
    }

    pub fn write(&self, relative: &str, text: &str) {
        let file = self.path(relative);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("its folder");
        std::fs::write(file, text).expect("the file is written");
    }

    /// sessions.json as an earlier run left it.
    pub fn stored(&self, sessions: Value) {
        self.write("data/sessions.json", &json!({ "version": 1, "commands": [], "sessions": sessions }).to_string());
    }

    pub fn config(&self, max_live: u64) -> Config {
        let data = self.text("data");
        let root = self.text("root");
        let env = Environment::from([("OFFICE_DIR".to_owned(), data), ("OFFICE_ROOTS".to_owned(), root)]);
        let mut config = load_config(&env, &self.text("home"), |folder| folder.exists());
        config.max_live = max_live;
        config.idle_ms = 60_000;
        config
    }

    /// A server started on this world's data folder.
    pub fn server(&self) -> Server {
        self.server_with(8)
    }

    pub fn server_with(&self, max_live: u64) -> Server {
        let deps = Rc::new(Deps {
            config: RefCell::new(Rc::new(self.config(max_live))),
            home: self.path("home"),
            clock: Cell::new(None),
            processes: Processes::default(),
            messages: RefCell::default(),
            logged: RefCell::default(),
            open_space: Cell::new(false),
            team_names: RefCell::default(),
            pipelines: RefCell::default(),
            rested: RefCell::default(),
            agents: RefCell::default(),
            no_node: RefCell::default(),
            starts_agents: Cell::new(false),
            keys_asked: Cell::new(0),
            tools: RefCell::default(),
            runners: RefCell::default(),
            keep_checkpoints: Cell::new(true),
            resumes: Cell::new(false),
            cut: RefCell::default(),
        });
        Server { manager: SessionManager::new(deps.clone()), deps }
    }
}

pub(super) struct Server {
    pub manager: Rc<SessionManager>,
    pub deps: Rc<Deps>,
}

impl Server {
    pub async fn init(&self) {
        self.manager.init().await.expect("the list is read");
    }

    pub async fn create(&self, options: Value) -> SessionInfo {
        self.create_as(options, Started::default()).await
    }

    pub async fn create_as(&self, options: Value, started: Started) -> SessionInfo {
        self.manager.create(asked(options), started).await.expect("the session is made")
    }

    pub fn send(&self, id: &str, text: &str) {
        self.manager.send(id, text, Vec::new(), Vec::new(), false).expect("the message is taken");
    }

    pub fn find(&self, id: &str) -> SessionInfo {
        self.manager.list().into_iter().find(|session| session.id == id).expect("the session is there")
    }

    pub fn process(&self, index: usize) -> Rc<FakeProcess> {
        self.deps.processes.borrow()[index].clone()
    }

    pub fn last_process(&self) -> Rc<FakeProcess> {
        self.deps.processes.borrow().last().expect("a process").clone()
    }

    /// The process a message starting with these words went to.
    pub fn told(&self, words: &str) -> Rc<FakeProcess> {
        self.deps.processes.borrow().iter().find(|process| process.sent().iter().any(|text| text.starts_with(words))).expect("a process was told").clone()
    }

    pub fn processes(&self) -> usize {
        self.deps.processes.borrow().len()
    }

    pub fn alive(&self) -> Vec<bool> {
        self.deps.processes.borrow().iter().map(|process| process.alive.get()).collect()
    }

    pub fn events(&self, id: &str) -> Vec<OfficeEvent> {
        self.deps
            .messages
            .borrow()
            .iter()
            .filter_map(|message| match &message.message {
                OwnMessage::Ev { session_id, ev, .. } if session_id == id => Some(ev.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn notes(&self, id: &str) -> Vec<String> {
        self.events(id).into_iter().filter_map(|ev| if let OfficeEvent::Note { text } = ev { Some(text) } else { None }).collect()
    }

    /// The turn of this process ends well, on a conversation of its own.
    pub fn done(&self, index: usize, text: &str) {
        self.process(index).emit(init(&format!("c{index}")));
        self.process(index).emit(result(text));
    }
}

pub(super) fn asked(options: Value) -> SessionOptions {
    serde_json::from_value(options).expect("session options")
}

pub(super) fn distinct(names: impl IntoIterator<Item = String>) -> usize {
    names.into_iter().collect::<HashSet<_>>().len()
}
