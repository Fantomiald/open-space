//! The tests of the old `sessions.test.ts` on browsers, commands, search, side questions, tags, git and the other agents,
//! on a list given scripted processes and fake deps.

mod agents;
mod asks;
mod browsers;
mod reading;
mod tags;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::types::{AccountsBrowser, AgentTurn, GitPending, ImageUpload, OwnMessage, SavedTag, ServerMessage, SessionInfo};
use tempfile::TempDir;

use crate::agents::session::AgentSessionLaunch;
use crate::base::config::{Config, load_config};
use crate::base::environment::Environment;
use crate::base::json::Json;
use crate::claude::asides::{AsideRunner, ResultWriter, Tagger};
use crate::claude::process::{CatalogProbe, ElicitationAnswer, PermissionAnswer, ProcessFactory, ProcessHandle, ProcessHandlers};
use crate::keys::secrets::SecretStore;
use crate::sessions::manager::{AcpFactory, BrowserLaunch, ManagerDeps, SessionManager, Started};
pub(super) use crate::sessions::session::core::tests::{Fake, FakeProcess, init, local, result, wait};

type Browsers = Rc<dyn Fn(&str, AccountsBrowser) -> BrowserLaunch>;
type GitReader = Rc<dyn Fn(PathBuf) -> LocalBoxFuture<'static, Option<GitPending>>>;

/// What the scripted Claude Code says besides what `FakeProcess` answers.
#[derive(Default)]
pub(super) struct Script {
    /// the title it gives a first message
    pub title: RefCell<String>,
    pub refuses_rename: Cell<bool>,
}

struct Scripted {
    fake: Fake,
    script: Rc<Script>,
}

impl ProcessHandle for Scripted {
    fn alive(&self) -> bool {
        self.fake.alive()
    }
    fn send(&self, text: &str, images: &[ImageUpload]) -> bool {
        self.fake.send(text, images)
    }
    fn answer_permission(&self, request_id: &str, answer: PermissionAnswer) {
        self.fake.answer_permission(request_id, answer);
    }
    fn answer_elicitation(&self, request_id: &str, answer: ElicitationAnswer) {
        self.fake.answer_elicitation(request_id, answer);
    }
    fn refuse_control(&self, request_id: &str) {
        self.fake.refuse_control(request_id);
    }
    fn interrupt(&self) {
        self.fake.interrupt();
    }
    fn control(&self, request: Json) -> LocalBoxFuture<'static, Result<Json, String>> {
        let subtype = request.get("subtype").and_then(Value::as_str).unwrap_or_default().to_owned();
        let answer = self.fake.control(request);
        if subtype == "generate_session_title" {
            let Value::Object(titled) = json!({ "title": *self.script.title.borrow() }) else { unreachable!() };
            return Box::pin(async move { Ok(titled) });
        }
        if subtype == "rename_session" && self.script.refuses_rename.get() {
            return Box::pin(async { Err("refused".to_owned()) });
        }
        answer
    }
    fn stop(&self, grace: Duration) -> LocalBoxFuture<'static, ()> {
        self.fake.stop(grace)
    }
}

/// The processes of the other agent, each with what it was launched with.
pub(super) type Agents = Rc<RefCell<Vec<(AgentSessionLaunch, Rc<FakeProcess>)>>>;

pub(super) struct Deps {
    pub config: Rc<Config>,
    pub home: PathBuf,
    pub processes: Rc<RefCell<Vec<Rc<FakeProcess>>>>,
    pub messages: RefCell<Vec<ServerMessage>>,
    pub logged: RefCell<Vec<String>>,
    /// Claude Code is installed
    pub claude: Cell<bool>,
    /// other agents may run
    pub agents_on: Cell<bool>,
    pub agents: Agents,
    pub ready: RefCell<Vec<String>>,
    pub found: RefCell<Vec<String>>,
    pub off: RefCell<Vec<String>>,
    pub open_space: RefCell<Option<String>>,
    pub browsers: RefCell<Option<Browsers>>,
    /// the sessions with the Mac apps on, and their --mcp-config
    pub computer: RefCell<(HashSet<String>, Option<String>)>,
    pub accounts_browser: RefCell<AccountsBrowser>,
    pub remote_by_default: Cell<bool>,
    pub auto_tag: Cell<bool>,
    pub tagger: RefCell<Option<Tagger>>,
    pub writers_asked: RefCell<Vec<String>>,
    pub tag_choices: RefCell<Vec<SavedTag>>,
    pub tag_fallback: RefCell<String>,
    pub result_writer: RefCell<Option<ResultWriter>>,
    pub ask_aside: RefCell<Option<AsideRunner>>,
    pub probe: RefCell<Option<CatalogProbe>>,
    pub git: RefCell<Option<GitReader>>,
    pub secrets: RefCell<Option<Rc<SecretStore>>>,
    pub turns: RefCell<Vec<AgentTurn>>,
    pub share_memory: Cell<bool>,
    pub script: Rc<Script>,
}

impl ManagerDeps for Deps {
    fn share_memory(&self) -> bool {
        self.share_memory.get()
    }
    fn config(&self) -> Rc<Config> {
        self.config.clone()
    }
    fn spawn_process(&self) -> Option<ProcessFactory> {
        let (processes, script) = (self.processes.clone(), self.script.clone());
        self.claude.get().then(|| {
            Rc::new(move |launch, handlers: ProcessHandlers| {
                let process = FakeProcess::new(launch, handlers);
                processes.borrow_mut().push(process.clone());
                Rc::new(Scripted { fake: Fake(process), script: script.clone() }) as Rc<dyn ProcessHandle>
            }) as ProcessFactory
        })
    }
    fn spawn_acp_process(&self) -> Option<AcpFactory> {
        let agents = self.agents.clone();
        self.agents_on.get().then(|| {
            Rc::new(move |launch: AgentSessionLaunch, handlers: ProcessHandlers| {
                let process = FakeProcess::new(launch.session.clone(), handlers);
                agents.borrow_mut().push((launch, process.clone()));
                Ok(Rc::new(Fake(process)) as Rc<dyn ProcessHandle>)
            }) as AcpFactory
        })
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
    fn grace_ms(&self) -> u64 {
        40
    }
    fn agents_ready(&self) -> Vec<String> {
        self.ready.borrow().clone()
    }
    fn agents_found(&self) -> Vec<String> {
        self.found.borrow().clone()
    }
    fn agent_off(&self, provider: &str) -> bool {
        self.off.borrow().iter().any(|off| off == provider)
    }
    fn open_space_mcp(&self, _session_id: &str, _untrusted: bool) -> Option<String> {
        self.open_space.borrow().clone()
    }
    fn browser_mcp(&self, session_id: &str, _untrusted: bool, accounts: AccountsBrowser) -> BrowserLaunch {
        let browsers = self.browsers.borrow().clone();
        browsers.map(|browsers| browsers(session_id, accounts)).unwrap_or_default()
    }
    fn computer_mcp(&self, session_id: &str) -> Option<String> {
        let computer = self.computer.borrow();
        computer.0.contains(session_id).then(|| computer.1.clone()).flatten()
    }
    fn accounts_browser(&self) -> AccountsBrowser {
        self.accounts_browser.borrow().clone()
    }
    fn remote_by_default(&self) -> bool {
        self.remote_by_default.get()
    }
    fn auto_tag(&self) -> bool {
        self.auto_tag.get()
    }
    fn tagger(&self, agent: &str) -> Option<Tagger> {
        self.writers_asked.borrow_mut().push(agent.to_owned());
        self.tagger.borrow().clone()
    }
    fn tag_choices(&self) -> Vec<SavedTag> {
        self.tag_choices.borrow().clone()
    }
    fn tag_fallback(&self) -> String {
        self.tag_fallback.borrow().clone()
    }
    fn result_writer(&self, agent: &str) -> Option<ResultWriter> {
        self.writers_asked.borrow_mut().push(agent.to_owned());
        self.result_writer.borrow().clone()
    }
    fn ask_aside(&self) -> Option<AsideRunner> {
        self.ask_aside.borrow().clone()
    }
    fn probe_catalog(&self) -> Option<CatalogProbe> {
        self.probe.borrow().clone()
    }
    fn read_git(&self, cwd: PathBuf) -> LocalBoxFuture<'static, Option<GitPending>> {
        match self.git.borrow().clone() {
            Some(reader) => reader(cwd),
            None => Box::pin(async move { crate::git::worktrees::pending_git::read_git_pending(&cwd).await }),
        }
    }
    fn secrets(&self) -> Option<Rc<SecretStore>> {
        self.secrets.borrow().clone()
    }
    fn secret_env(&self, session_id: &str) -> Environment {
        match self.secrets.borrow().as_ref() {
            Some(_) => Environment::from([("OPEN_SPACE_SECRETS".to_owned(), format!("http://x/secrets/{session_id}/k"))]),
            None => Environment::new(),
        }
    }
    fn agent_turn(&self, turn: AgentTurn) {
        self.turns.borrow_mut().push(turn);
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
        let base = std::fs::canonicalize(dir.path()).expect("the folder is there");
        for project in ["root/project-a", "root/project-b", "home"] {
            std::fs::create_dir_all(base.join(project)).expect("a folder");
        }
        Self { dir, base }
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.base.join(relative)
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

    pub fn server(&self) -> Server {
        self.server_with(8)
    }

    /// A server started on this world's data folder, with room for `max_live` processes.
    pub fn server_with(&self, max_live: u64) -> Server {
        let env = Environment::from([("OFFICE_DIR".to_owned(), self.text("data")), ("OFFICE_ROOTS".to_owned(), self.text("root"))]);
        let mut config = load_config(&env, &self.text("home"), |folder| folder.exists());
        config.max_live = max_live;
        config.idle_ms = 60_000;
        let deps = Rc::new(Deps {
            config: Rc::new(config),
            home: self.path("home"),
            processes: Rc::default(),
            messages: RefCell::default(),
            logged: RefCell::default(),
            claude: Cell::new(true),
            agents_on: Cell::new(false),
            agents: Agents::default(),
            ready: RefCell::default(),
            found: RefCell::default(),
            off: RefCell::default(),
            open_space: RefCell::default(),
            browsers: RefCell::default(),
            computer: RefCell::default(),
            accounts_browser: RefCell::new(AccountsBrowser::Shared),
            remote_by_default: Cell::new(false),
            auto_tag: Cell::new(false),
            tagger: RefCell::default(),
            writers_asked: RefCell::default(),
            tag_choices: RefCell::default(),
            tag_fallback: RefCell::new("set".to_owned()),
            result_writer: RefCell::default(),
            ask_aside: RefCell::default(),
            probe: RefCell::default(),
            git: RefCell::default(),
            secrets: RefCell::default(),
            turns: RefCell::default(),
            share_memory: Cell::default(),
            script: Rc::default(),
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

    /// Other agents may run, and these are ready.
    pub fn agents(&self, ready: &[&str]) {
        self.deps.agents_on.set(true);
        *self.deps.ready.borrow_mut() = ready.iter().map(|each| (*each).to_owned()).collect();
    }

    pub async fn create(&self, options: Value) -> SessionInfo {
        self.create_as(options, Started::default()).await
    }

    pub async fn create_as(&self, options: Value, started: Started) -> SessionInfo {
        self.try_create(options, started).await.expect("the session is made")
    }

    pub async fn try_create(&self, options: Value, started: Started) -> Result<SessionInfo, String> {
        let options = serde_json::from_value(options).expect("session options");
        self.manager.create(options, started).await.map_err(|refused| match refused {
            crate::sessions::manager::Refused::Said(message) => message,
            other => format!("{other:?}"),
        })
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

    pub fn processes(&self) -> usize {
        self.deps.processes.borrow().len()
    }

    pub fn agent(&self, index: usize) -> Rc<FakeProcess> {
        self.deps.agents.borrow()[index].1.clone()
    }

    pub fn agent_launch(&self, index: usize) -> AgentSessionLaunch {
        self.deps.agents.borrow()[index].0.clone()
    }

    /// The process a message starting with these words went to.
    pub fn told(&self, words: &str) -> Rc<FakeProcess> {
        self.deps.processes.borrow().iter().find(|process| process.sent().iter().any(|text| text.starts_with(words))).expect("a process was told").clone()
    }

    /// A turn of `conversation` ends well.
    pub fn turn(&self, index: usize, conversation: &str) {
        self.process(index).emit(init(conversation));
        self.process(index).emit(result("ok"));
    }

    pub fn messages(&self) -> Vec<OwnMessage> {
        self.deps.messages.borrow().iter().map(|message| message.message.clone()).collect()
    }
}
