//! The tests of the old `sessions.test.ts` on the usage limit across the sessions and on the Claude accounts, on a list
//! given scripted processes and fake deps.
//!
//! An agent's own process is started by the part of the list on browsers and agents: these tests do not count on one,
//! so a paused agent session is made by `pause`, and what an agent said by `agent_said`.

mod accounts;
mod questions;
mod usage;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Value, json};
use shared::types::{LimitQuestion, OfficeEvent, OwnMessage, ServerMessage, SessionInfo, SessionOptions};
use tempfile::TempDir;

use crate::base::config::{Config, load_config};
use crate::base::environment::Environment;
use crate::claude::process::{ProcessFactory, ProcessHandle, ProcessHandlers};
use crate::sessions::manager::{AcpFactory, ClaudeAccounts, ManagerDeps, SessionManager, Started};
use crate::sessions::session::core::tests::{Fake, FakeProcess};
pub(super) use crate::sessions::session::core::tests::{init, local, result, wait};

/// The reset recorded in the rate-limit-hit fixture, in ms.
pub(super) const RESET: f64 = 1_794_002_400_000.0;
pub(super) const NOW: f64 = 1_790_000_000_000.0;
pub(super) const HOUR: f64 = 3_600_000.0;

type Processes = Rc<RefCell<Vec<Rc<FakeProcess>>>>;

/// The accounts beside the main one ("").
#[derive(Default)]
pub(super) struct Accounts {
    pub ids: Vec<&'static str>,
    pub signed_out: Vec<&'static str>,
    /// paid per use, on a key
    pub paid: Vec<&'static str>,
    /// their models are not Claude's
    pub other_models: Vec<&'static str>,
    pub free: Vec<&'static str>,
    pub moved: Vec<&'static str>,
    pub over: Cell<bool>,
    pub spent: RefCell<Vec<(String, f64)>>,
}

impl ClaudeAccounts for Accounts {
    fn env(&self, id: &str) -> Result<Environment, String> {
        let folder = (!id.is_empty()).then(|| ("CLAUDE_CONFIG_DIR".to_owned(), format!("/accounts/{id}")));
        Ok(folder.into_iter().collect())
    }
    fn has(&self, id: &str) -> bool {
        id.is_empty() || self.ids.contains(&id)
    }
    fn name_of(&self, id: &str) -> String {
        if id.is_empty() { "main".to_owned() } else { id.to_owned() }
    }
    fn ids(&self) -> Vec<String> {
        self.ids.iter().map(|&id| id.to_owned()).collect()
    }
    fn signed_in(&self, id: &str) -> bool {
        !self.signed_out.contains(&id)
    }
    fn on_key(&self, id: &str) -> bool {
        self.paid.contains(&id)
    }
    fn runs_claude(&self, id: &str) -> bool {
        !self.other_models.contains(&id)
    }
    fn over_budget(&self, _id: &str) -> bool {
        self.over.get()
    }
    fn free(&self, id: &str) -> bool {
        self.free.contains(&id)
    }
    fn moved(&self, id: &str) -> Option<(String, String)> {
        self.moved.contains(&id).then(|| ("me@example.com".to_owned(), "work@example.com".to_owned()))
    }
    fn spend(&self, id: &str, dollars: f64, _uncounted: Option<&str>) {
        self.spent.borrow_mut().push((id.to_owned(), dollars));
    }
}

/// What the settings say, and what the server saw.
pub(super) struct Deps {
    config: RefCell<Rc<Config>>,
    home: PathBuf,
    pub clock: Cell<f64>,
    pub processes: Processes,
    pub messages: RefCell<Vec<ServerMessage>>,
    pub claude: Cell<bool>,
    pub accounts: RefCell<Option<Rc<dyn ClaudeAccounts>>>,
    pub account_fallback: Cell<bool>,
    pub default_account: RefCell<String>,
    pub provider_fallback: Cell<bool>,
    pub order: RefCell<Option<Vec<String>>>,
    pub default_provider: RefCell<Option<String>>,
    /// the agents signed in; none at all: no session runs on an agent
    pub ready: RefCell<Vec<String>>,
    /// the processes asked of an agent
    pub agents: Processes,
    /// the limit questions told to the phones
    pub told: RefCell<Vec<LimitQuestion>>,
}

impl ManagerDeps for Deps {
    fn config(&self) -> Rc<Config> {
        self.config.borrow().clone()
    }
    fn spawn_process(&self) -> Option<ProcessFactory> {
        let processes = self.processes.clone();
        self.claude.get().then(|| {
            Rc::new(move |launch, handlers: ProcessHandlers| {
                let process = FakeProcess::new(launch, handlers);
                processes.borrow_mut().push(process.clone());
                Rc::new(Fake(process)) as Rc<dyn ProcessHandle>
            }) as ProcessFactory
        })
    }
    fn spawn_acp_process(&self) -> Option<AcpFactory> {
        let agents = self.agents.clone();
        Some(Rc::new(move |launch: crate::agents::session::AgentSessionLaunch, handlers| {
            let process = FakeProcess::new(launch.session, handlers);
            agents.borrow_mut().push(process.clone());
            Ok(Rc::new(Fake(process)) as Rc<dyn ProcessHandle>)
        }))
    }
    fn broadcast(&self, message: ServerMessage) {
        self.messages.borrow_mut().push(message);
    }
    fn home(&self) -> PathBuf {
        self.home.clone()
    }
    fn now(&self) -> f64 {
        self.clock.get()
    }
    fn grace_ms(&self) -> u64 {
        40
    }
    fn accounts(&self) -> Option<Rc<dyn ClaudeAccounts>> {
        self.accounts.borrow().clone()
    }
    fn account_fallback(&self) -> bool {
        self.account_fallback.get()
    }
    fn default_account(&self) -> String {
        self.default_account.borrow().clone()
    }
    fn provider_fallback(&self) -> bool {
        self.provider_fallback.get()
    }
    fn provider_fallback_order(&self) -> Option<Vec<String>> {
        self.order.borrow().clone()
    }
    fn default_provider(&self) -> Option<String> {
        self.default_provider.borrow().clone()
    }
    fn agents_ready(&self) -> Vec<String> {
        self.ready.borrow().clone()
    }
    fn on_limit_question(&self, question: LimitQuestion, _title: &str, _body: &str) {
        self.told.borrow_mut().push(question);
    }
}

/// The folders of a test, kept from one start of the server to the next.
pub(super) struct World {
    /// removed with the world
    #[allow(dead_code)]
    dir: TempDir,
    base: PathBuf,
}

impl World {
    pub fn new() -> Self {
        let dir = TempDir::new().expect("a temporary folder");
        let base = std::fs::canonicalize(dir.path()).expect("the folder is there");
        for folder in ["root/project-a", "home", "data"] {
            std::fs::create_dir_all(base.join(folder)).expect("a folder");
        }
        Self { dir, base }
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.base.join(relative)
    }

    pub fn a(&self) -> String {
        self.path("root/project-a").to_string_lossy().into_owned()
    }

    /// sessions.json as an earlier run left it.
    pub fn stored(&self, more: Value) {
        let mut saved = json!({ "version": 1, "commands": [], "sessions": [] });
        saved.as_object_mut().expect("an object").extend(more.as_object().cloned().unwrap_or_default());
        std::fs::write(self.path("data/sessions.json"), saved.to_string()).expect("the list is written");
    }

    /// A server started on this world's data folder at `now`, its settings as `set` leaves them.
    pub async fn server(&self, now: f64, set: impl FnOnce(&Deps)) -> Server {
        self.server_with(8, now, set).await
    }

    pub async fn server_with(&self, max_live: u64, now: f64, set: impl FnOnce(&Deps)) -> Server {
        let text = |relative: &str| self.path(relative).to_string_lossy().into_owned();
        let env = Environment::from([("OFFICE_DIR".to_owned(), text("data")), ("OFFICE_ROOTS".to_owned(), text("root"))]);
        let mut config = load_config(&env, &text("home"), |folder| folder.exists());
        (config.max_live, config.idle_ms) = (max_live, 60_000);
        let deps = Rc::new(Deps {
            config: RefCell::new(Rc::new(config)),
            home: self.path("home"),
            clock: Cell::new(now),
            processes: Processes::default(),
            messages: RefCell::default(),
            claude: Cell::new(true),
            accounts: RefCell::default(),
            account_fallback: Cell::new(false),
            default_account: RefCell::default(),
            provider_fallback: Cell::new(false),
            order: RefCell::default(),
            default_provider: RefCell::default(),
            ready: RefCell::default(),
            agents: Processes::default(),
            told: RefCell::default(),
        });
        set(&deps);
        let manager = SessionManager::new(deps.clone());
        manager.init().await.expect("the list is read");
        Server { manager, deps }
    }
}

pub(super) struct Server {
    pub manager: Rc<SessionManager>,
    pub deps: Rc<Deps>,
}

impl Server {
    pub async fn create(&self, options: Value) -> String {
        self.create_as(options, Started::default()).await
    }

    pub async fn create_as(&self, options: Value, started: Started) -> String {
        let options: SessionOptions = serde_json::from_value(options).expect("session options");
        self.manager.create(options, started).await.expect("the session is made").id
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

    pub fn processes(&self) -> usize {
        self.deps.processes.borrow().len()
    }

    /// Everything Claude Code was sent, process after process.
    pub fn sent(&self) -> Vec<String> {
        self.deps.processes.borrow().iter().flat_map(|process| process.sent()).collect()
    }

    pub fn hit(&self, index: usize) {
        self.process(index).feed("rate-limit-hit");
    }

    /// The process of the agent this session runs on, when one was started.
    fn agent(&self, id: &str) -> Option<Rc<FakeProcess>> {
        let conversation = self.conversation(id);
        let its = |agent: &&Rc<FakeProcess>| agent.alive.get() && [id, &conversation].contains(&agent.launch.session_id.as_str());
        self.deps.agents.borrow().iter().rev().find(its).cloned()
    }

    /// The usage limit of its agent stops this session, for an hour.
    pub fn pause(&self, id: &str) {
        self.pause_until(id, self.deps.clock.get() + HOUR);
    }

    pub fn pause_until(&self, id: &str, until: f64) {
        let Some(agent) = self.agent(id) else { return self.manager.session(id).expect("the session is there").pause(until) };
        agent.emit(init(&self.conversation(id)));
        agent.emit(json!({ "type": "rate_limit_event", "rate_limit_info": { "status": "rejected", "resetsAt": until / 1000.0, "rateLimitType": "five_hour" } }));
        agent.emit(json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "result": "You have hit your usage limit.", "duration_ms": 5, "limit": true }));
    }

    fn conversation(&self, id: &str) -> String {
        self.find(id).conversation_id.unwrap_or_else(|| id.to_owned())
    }

    /// The agent this session runs on answered `text`.
    pub fn agent_said(&self, id: &str, text: &str) {
        if let Some(agent) = self.agent(id) {
            agent.emit(init(&self.conversation(id)));
            agent.emit(json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": text }] } }));
            agent.emit(result(text));
            return;
        }
        let provider = self.find(id).provider;
        let said = OfficeEvent::Say { who: "chef".to_owned(), text: text.to_owned(), provider, renamed: None, relay: None };
        self.manager.session(id).expect("the session is there").announce(said);
    }

    /// The limit questions of the last message that told them.
    pub fn questions(&self) -> Vec<LimitQuestion> {
        let messages = self.deps.messages.borrow();
        let last = messages.iter().rev().find_map(|message| if let OwnMessage::LimitQuestions { questions } = &message.message { Some(questions.clone()) } else { None });
        last.unwrap_or_default()
    }

    /// The only question asked.
    pub fn question(&self) -> LimitQuestion {
        let mut questions = self.questions();
        assert_eq!(questions.len(), 1, "one question");
        questions.remove(0)
    }

    pub fn answer(&self, question: &LimitQuestion, choice: &str) -> bool {
        self.manager.limit_answer(&question.id, choice, None)
    }

    pub fn choices(&self, question: &LimitQuestion, with_accounts: bool) -> Vec<String> {
        self.manager.limit_options(question, with_accounts).into_iter().map(|(_, choice)| choice).collect()
    }

    /// Lets everything due happen.
    pub async fn settle(&self) {
        wait(100).await;
    }

    pub async fn stop(self) {
        self.manager.shutdown().await;
    }

    /// Lets the real time of `ms` go by on the test's clock.
    pub async fn pass(&self, ms: f64) {
        tokio::time::sleep(Duration::from_millis(ms as u64)).await;
    }
}
