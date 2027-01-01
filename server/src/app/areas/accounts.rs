//! Accounts and agents.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::FutureExt;
use shared::accounts::api::{counts_at_end, is_free_api, runs_claude};
use shared::accounts::claude_settings::changed_settings;
use shared::accounts::machines::machine_of;
use shared::accounts::providers::{account_base, account_kind, account_relay, added_agent, base_of, is_built_in, new_session_provider};
use shared::lists::list_sections::{keep_open_sessions, rename_tag_sections};
use shared::lists::tag_rules::renamed_rules;
use shared::lists::tags::{fold_tag, renamed_saved_tags};
use shared::types::{
    AccountInfo, AccountKind, AgentProgram, ClaudeAccount, ClaudeUpdate, ClientMessage, LoginStep, MachineKnown, MachineState, Num, OfficeEvent, OwnMessage, PartialPreferences,
    Record, Secret, SecretEntry, ToastKind, WorkerCli, WorkerDetails, WorkerLimit, WorkerModel, WorkerOption, WorkerSignIn,
};

use super::{Area, Asker};
use crate::agents::acp::agent::{ClientInfo, SignIn};
use crate::agents::acp::types::WorkerDriver;
use crate::agents::session::added::{find_added_agent, find_catalog, find_program};
use crate::agents::session::{AcpDeps, start as start_acp};
use crate::agents::specs::agent_accounts::{account_folder, remove_account_folder, way_of};
use crate::agents::specs::agents::{AgentLaunch, LaunchTools, spec_of};
use crate::agents::specs::codex_info::{codex_home, read_codex_details};
use crate::agents::specs::labels::set_added_agents;
use crate::agents::specs::quota::limits_of_antigravity;
use crate::agents::specs::worker_models::{ModelMemory, OptionMemory};
use crate::agents::tasks::ask::{ask_agent, light_model};
use crate::agents::tasks::registry::{HostInfo, SavedImage, WorkerHost, Workers, WorkersDeps};
use crate::agents::tasks::run::{AcpDriverOptions, codex_acp_script, create_acp_driver, find_agents, find_cli, find_node, find_node_at_least, sign_in_state};
use crate::agents::tasks::updates::{agent_file, agent_program, antigravity_usage, update_agent as run_update_agent};
use crate::agents::tasks::worker_details::compose_worker_details;
use crate::app::App;
use crate::app::hub::{Hub, Page};
use crate::base::environment::{Environment, build_claude_environment, without_claude_only};
use crate::base::now_ms;
use crate::claude::asides::Writer;
use crate::claude::process::{ClaudeBinary, find_claude, read_account, read_claude_defaults, read_version, run_auth, run_update};
use crate::devices::linked::computer_scope::To;
use crate::devices::push::notifier::notify_text;
use crate::files::guard::attachments::{attachments_folder, save_attachment};
use crate::files::guard::hidden::key_paths;
use crate::files::guard::paths::resolve_allowed_directory;
use crate::files::guard::wallpapers::{drop_wallpapers, wallpapers_folder};
use crate::git::changes::forges::{Forges, ForgesDeps, run_cli};
use crate::i18n::set_server_language;
use crate::i18n::st;
use crate::keys::key_file::KeyFile;
use crate::keys::vault::{ACCOUNT_KEY, KeyShelf, ShelfKind, Vault, VaultShelf, migrate_shelf, write_vault_owners};
use crate::sessions::manager::{AcpFactory, ClaudeAccounts, SessionManager, SessionWorkers};
use crate::settings::accounts::Accounts as AccountStore;
use crate::settings::agent_roles::roles_for;
use crate::tools::catalog::{forget_hidden, forget_uses};
use shared::accounts::agents::{agent_catalog, parse_custom_command};
use tokio::sync::oneshot;
use tokio::task::spawn_local;
use tokio::time::{Instant, sleep};

/// how often the installed Claude Code is read again, its updater working in the background, and Codex's usage
const CLAUDE_CHECK: Duration = Duration::from_secs(10 * 60);
/// how often Antigravity is asked for its usage, besides after each of its turns
const ANTIGRAVITY_USAGE_EVERY: Duration = Duration::from_secs(10 * 60);
const WORKER_DETAILS_EVERY: Duration = Duration::from_secs(60);
/// how long after one a page connecting asks again
const CONNECTION_CHECK: Duration = Duration::from_secs(30);
/// the browser's Playwright server quits on an older Node, which Codex still takes
const BROWSER_NODE_MIN: u32 = 20;
/// how often the accounts are read again while the sign-in of one is refused
const REFUSED_CHECK: Duration = Duration::from_secs(30);
const WORKER_CHECK: Duration = Duration::from_secs(5 * 60);

/// What a connection has read again: one at a time, and not again before `every` passed since the last one ended.
struct Check {
    every: Duration,
    running: Cell<bool>,
    done_at: Cell<Option<Instant>>,
}

impl Check {
    fn new(every: Duration) -> Self {
        Self { every, running: Cell::new(false), done_at: Cell::new(None) }
    }

    async fn run(&self, task: impl Future<Output = ()>) {
        if self.running.get() || self.done_at.get().is_some_and(|at| at.elapsed() < self.every) {
            return;
        }
        self.running.set(true);
        task.await;
        self.running.set(false);
        self.done_at.set(Some(Instant::now()));
    }
}

struct Checks {
    version: Check,
    account: Check,
    accounts: Check,
    defaults: Check,
    workers: Check,
}

/// Runs `task` every `period` for as long as the server runs.
fn every<F: Future<Output = ()>>(hub: &Rc<Hub>, period: Duration, task: impl Fn(Rc<App>) -> F + 'static) {
    let hub = Rc::downgrade(hub);
    spawn_local(async move {
        loop {
            sleep(period).await;
            let Some(app) = hub.upgrade().filter(|hub| !hub.stopping()).and_then(|hub| hub.app()) else { return };
            task(app).await;
        }
    });
}

fn signed_out() -> ClaudeAccount {
    ClaudeAccount { logged_in: false, email: None, org: None, org_id: None, plan: None, via: None, busy: None, failed: None, signed_in_until: None }
}

#[derive(Clone)]
struct Launch {
    file: String,
    args: Vec<String>,
    env: Environment,
    masked: Vec<Secret>,
}

impl Launch {
    fn agent_launch(&self) -> AgentLaunch {
        AgentLaunch { file: self.file.clone(), args: self.args.clone(), env: self.env.clone(), masked: self.masked.clone() }
    }
}

impl From<AgentLaunch> for Launch {
    fn from(launch: AgentLaunch) -> Self {
        Self { file: launch.file, args: launch.args, env: launch.env, masked: launch.masked }
    }
}

#[derive(Default)]
struct WorkerState {
    /// in the order they were found in, which is the one they are offered in
    launches: Record<Launch>,
    drivers: HashMap<String, Rc<dyn WorkerDriver>>,
    status: Record<WorkerSignIn>,
    details: Record<WorkerDetails>,
    catalog_found: Vec<String>,
    codex: Record<WorkerDetails>,
    models: Record<Vec<WorkerModel>>,
    limits: Record<Vec<WorkerLimit>>,
    options: Record<Vec<WorkerOption>>,
    added_commands: HashMap<String, String>,
}

fn log(hub: &Rc<Hub>) -> Box<dyn Fn(&str)> {
    let hub = hub.clone();
    Box::new(move |message| hub.log(message, None))
}

fn shelf_values(shelf: &Rc<dyn KeyShelf>) -> Vec<String> {
    let owners: Vec<String> = shelf.all().iter().map(|(owner, _)| owner.to_owned()).collect();
    owners.iter().flat_map(|owner| shelf.entries(owner)).map(|entry| entry.value.expose().to_owned()).collect()
}

struct Center {
    hub: Rc<Hub>,
    store: RefCell<AccountStore>,
    states: RefCell<HashMap<String, ClaudeAccount>>,
    /// None until it was read
    main: RefCell<Option<ClaudeAccount>>,
    /// the sign-ins and sign-outs that run, by account ("" the main one), each with what stops it
    signings: RefCell<HashMap<String, oneshot::Sender<()>>>,
    account_keys: Rc<RefCell<Rc<dyn KeyShelf>>>,
    mod_keys: RefCell<Rc<dyn KeyShelf>>,
    trigger_keys: RefCell<Rc<dyn KeyShelf>>,
    tool_keys: RefCell<Rc<dyn KeyShelf>>,
    vault: RefCell<Option<Rc<Vault>>>,
    vault_at: Option<(PathBuf, shared::types::KeysStorage)>,
    worker: RefCell<WorkerState>,
    model_memory: RefCell<ModelMemory>,
    option_memory: RefCell<OptionMemory>,
    workers: RefCell<Option<Weak<Workers>>>,
    /// what the last lookup of Node gave; None until one was made
    node: RefCell<Option<Option<PathBuf>>>,
    /// the same, of [`BROWSER_NODE_MIN`] or newer
    browser_node: RefCell<Option<Option<PathBuf>>>,
    /// Codex is here with its adapter, and no Node to run it
    codex_lacks_node: Cell<bool>,
}

impl Center {
    fn account_key(&self, id: &str) -> Secret {
        self.account_keys.borrow().entries(id).into_iter().find(|entry| entry.name == ACCOUNT_KEY).map(|entry| entry.value).unwrap_or_else(|| Secret::from(String::new()))
    }

    fn env(&self, id: &str) -> Result<Environment, String> {
        let mut env = build_claude_environment(&self.hub.env, &self.hub.config().passthrough);
        let own = self.store.borrow().env(id).map_err(|error| error.to_string())?;
        env.extend(own.iter().map(|(name, value)| (name.to_owned(), value.expose().to_owned())));
        Ok(env)
    }

    /// Whether `claude auth` runs for this account.
    fn signing(&self, id: &str) -> bool {
        self.signings.borrow().contains_key(id)
    }

    /// Who an account is signed in as, "" being the main one.
    fn state_of(&self, id: &str) -> ClaudeAccount {
        let state = if id.is_empty() { self.main.borrow().clone() } else { self.states.borrow().get(id).cloned() };
        state.unwrap_or_else(signed_out)
    }

    fn found_email(&self, id: &str) -> Option<String> {
        let state = self.state_of(id);
        state.logged_in.then_some(state.email).flatten().filter(|email| !email.is_empty())
    }

    fn moved(&self, id: &str) -> Option<(String, String)> {
        let now = self.found_email(id)?;
        let was = self.store.borrow().pinned_email(id)?.to_owned();
        (now.to_lowercase() != was.to_lowercase()).then_some((was, now))
    }

    fn pin_first_email(&self, id: &str) {
        let Some(email) = self.found_email(id) else { return };
        let unpinned = self.store.borrow().pinned_email(id).is_none();
        if unpinned && let Err(error) = self.store.borrow_mut().pin(id, &email) {
            self.hub.log("cannot pin the account email", Some(&error.to_string()));
        }
    }

    /// The accounts whose sign-in Claude refused (`claude auth status` still says signed in).
    fn refused(&self) -> HashSet<String> {
        self.hub.app().map(|app| app.sessions.manager.signed_out_accounts()).unwrap_or_default()
    }

    fn list(&self) -> Vec<AccountInfo> {
        let manager = self.hub.app().map(|app| app.sessions.manager.clone());
        let refused = self.refused();
        let quota = |id: &str| manager.as_ref().and_then(|manager| manager.quota_of(id));
        let store = self.store.borrow();
        let main = self.state_of("");
        let mut list = vec![AccountInfo {
            account: main,
            id: String::new(),
            name: store.main_name().to_owned(),
            quota: quota(""),
            api: None,
            spent: None,
            uncounted: None,
            pinned_email: store.pinned_email("").map(str::to_owned),
            color: store.color_of(""),
            expired: refused.contains(""),
        }];
        for each in store.list() {
            if let Some(api) = &each.api {
                list.push(AccountInfo {
                    account: ClaudeAccount { logged_in: !self.account_key(&each.id).expose().is_empty(), ..signed_out() },
                    id: each.id.clone(),
                    name: each.name.clone(),
                    quota: None,
                    api: Some(api.clone()),
                    spent: Some(Num(store.spent_of(&each.id, now_ms() as f64))),
                    uncounted: Some(store.uncounted_of(&each.id, now_ms() as f64)),
                    pinned_email: None,
                    color: None,
                    expired: false,
                });
            } else {
                list.push(AccountInfo {
                    account: self.states.borrow().get(&each.id).cloned().unwrap_or_else(signed_out),
                    id: each.id.clone(),
                    name: each.name.clone(),
                    quota: quota(&each.id),
                    api: None,
                    spent: None,
                    uncounted: None,
                    pinned_email: store.pinned_email(&each.id).map(str::to_owned),
                    color: store.color_of(&each.id),
                    expired: refused.contains(&each.id),
                });
            }
        }
        list
    }

    fn broadcast(&self) {
        self.hub.broadcast(OwnMessage::Accounts { accounts: self.list() });
    }

    fn key_shelf(&self, kind: ShelfKind) -> Rc<dyn KeyShelf> {
        match kind {
            ShelfKind::Account => self.account_keys.borrow().clone(),
            ShelfKind::Mod => self.mod_keys.borrow().clone(),
            ShelfKind::Trigger => self.trigger_keys.borrow().clone(),
            ShelfKind::Tool => self.tool_keys.borrow().clone(),
        }
    }

    fn set_key_shelf(&self, kind: ShelfKind, shelf: Rc<dyn KeyShelf>) {
        match kind {
            ShelfKind::Account => *self.account_keys.borrow_mut() = shelf,
            ShelfKind::Mod => *self.mod_keys.borrow_mut() = shelf,
            ShelfKind::Trigger => *self.trigger_keys.borrow_mut() = shelf,
            ShelfKind::Tool => *self.tool_keys.borrow_mut() = shelf,
        }
    }

    fn client(&self) -> ClientInfo {
        ClientInfo { name: "Snowkite".to_owned(), version: self.hub.version.clone() }
    }

    fn key_files(&self) -> Vec<String> {
        let mut files = key_paths(&self.hub.config().data_dir);
        if let Some(app) = self.hub.app() {
            files.extend(app.mcp.hidden_files());
        }
        files.extend(self.vault_at.as_ref().map(|(file, _)| file.to_string_lossy().into_owned()));
        files
    }

    fn worker_env(&self) -> Environment {
        without_claude_only(&build_claude_environment(&self.hub.env, &self.hub.config().passthrough))
    }

    fn agent_on(&self, cli: &str) -> bool {
        let settings = self.hub.settings.borrow();
        let preferences = &settings.preferences;
        if is_built_in(cli) {
            return match cli {
                "codex" => preferences.codex_worker,
                "gemini" => preferences.gemini_worker,
                "kimi" => preferences.kimi_worker,
                "opencode" => preferences.opencode_worker,
                _ => false,
            };
        }
        added_agent(preferences.agents.as_deref().unwrap_or_default(), cli).is_some_and(|agent| agent.on)
    }

    fn agent_model(&self, cli: &str) -> String {
        let settings = self.hub.settings.borrow();
        let preferences = &settings.preferences;
        if is_built_in(cli) {
            return match cli {
                "codex" => preferences.codex_model.clone(),
                "gemini" => preferences.gemini_model.clone(),
                "kimi" => preferences.kimi_model.clone(),
                "opencode" => preferences.opencode_model.clone(),
                _ => String::new(),
            };
        }
        added_agent(preferences.agents.as_deref().unwrap_or_default(), cli).map(|agent| agent.model.clone()).unwrap_or_default()
    }

    fn composed_details(&self) -> Record<WorkerDetails> {
        let worker = self.worker.borrow();
        let mut details = compose_worker_details(&worker.codex, &worker.models, &worker.limits, &worker.options);
        for agent in self.hub.settings.borrow().preferences.agents.iter().flatten() {
            let folder = account_folder(&self.hub.config().data_dir, &agent.id);
            let Some(line) = way_of(&agent.id).and_then(|way| way.login_line(&folder, cfg!(windows))) else { continue };
            let mut own = details.remove(&agent.id).unwrap_or_else(|| WorkerDetails { models: Vec::new(), limits: Vec::new(), plan: None, options: None, sign_in: None });
            own.sign_in = Some(line);
            details.insert(agent.id.clone(), own);
        }
        details
    }

    fn tell_workers(&self) {
        let worker = self.worker.borrow();
        let needs_node = Some(self.needs_node());
        self.hub.broadcast(OwnMessage::WorkerStatus {
            workers: worker.status.clone(),
            details: Some(worker.details.clone()),
            catalog_found: Some(worker.catalog_found.clone()),
            needs_node,
        });
    }

    fn set_worker_status(&self, cli: &str, status: WorkerSignIn) {
        if self.worker.borrow().status.get(cli) == Some(&status) {
            return;
        }
        self.worker.borrow_mut().status.insert(cli.to_owned(), status);
        self.tell_workers();
    }

    fn tell_worker_details(&self) {
        let details = self.composed_details();
        if self.worker.borrow().details == details {
            return;
        }
        self.worker.borrow_mut().details = details;
        self.tell_workers();
    }

    fn make_driver(self: &Rc<Self>, cli: &str, launch: &Launch) -> Rc<dyn WorkerDriver> {
        let weak = Rc::downgrade(self);
        let provider = cli.to_owned();
        let on_sign_in = Rc::new(move |state: SignIn| {
            if let Some(center) = weak.upgrade() {
                let status = match state {
                    SignIn::Ready => WorkerSignIn::Ready,
                    SignIn::SignedOut => WorkerSignIn::SignedOut,
                };
                center.set_worker_status(&provider, status);
            }
        });
        Rc::new(create_acp_driver(AcpDriverOptions {
            spec: spec_of(cli),
            launch: launch.agent_launch(),
            client: self.client(),
            on_sign_in: Some(on_sign_in),
            transport: None,
            timeout: None,
            hidden: self.key_files(),
        }))
    }

    fn put_launch(self: &Rc<Self>, cli: &str, launch: AgentLaunch) {
        let launch = Launch::from(launch);
        let driver = self.make_driver(cli, &launch);
        let mut worker = self.worker.borrow_mut();
        worker.launches.insert(cli.to_owned(), launch);
        worker.drivers.insert(cli.to_owned(), driver);
        worker.status.insert(cli.to_owned(), WorkerSignIn::Ready);
    }

    fn forget_agent(&self, cli: &str) {
        {
            let mut worker = self.worker.borrow_mut();
            worker.launches.remove(cli);
            worker.drivers.remove(cli);
            worker.status.remove(cli);
            worker.models.remove(cli);
            worker.options.remove(cli);
        }
        self.model_memory.borrow_mut().forget(cli);
        self.option_memory.borrow_mut().forget(cli);
    }

    async fn node(&self) -> Option<String> {
        let (env, home) = (self.worker_env(), Path::new(&self.hub.home));
        let (found, for_browser) = tokio::join!(find_node(&env, home, &[]), find_node_at_least(&env, home, &[], BROWSER_NODE_MIN));
        *self.node.borrow_mut() = Some(found.clone());
        *self.browser_node.borrow_mut() = Some(for_browser);
        found.map(|node| node.to_string_lossy().into_owned())
    }

    /// The added agents run by `npx` or `node` that are not there, on a computer known to have no Node.
    fn added_lacking_node(&self) -> Vec<String> {
        if !matches!(*self.node.borrow(), Some(None)) {
            return Vec::new();
        }
        let env = self.worker_env();
        let missing = |line: &str| {
            parse_custom_command(line).command.is_some_and(|command| {
                let stem = Path::new(&command.program).file_stem();
                stem.is_some_and(|stem| stem == "npx" || stem == "node") && find_program(&command.program, &env).is_none()
            })
        };
        let added = self.hub.settings.borrow().preferences.agents.clone().unwrap_or_default();
        added.into_iter().filter(|agent| agent.command.as_ref().is_some_and(|command| missing(command.expose()))).map(|agent| agent.id).collect()
    }

    /// Whether this agent cannot run for want of Node.
    fn lacks_node(&self, provider: &str) -> bool {
        (base_of(provider) == "codex" && self.codex_lacks_node.get()) || self.added_lacking_node().iter().any(|id| id == provider)
    }

    /// Who cannot run here for want of Node: agents by id, and 'browser'.
    fn needs_node(&self) -> Vec<String> {
        let codex = self.codex_lacks_node.get().then(|| "codex".to_owned());
        let browser = self.hub.app().is_some_and(|app| app.browser.lacks_node()).then(|| "browser".to_owned());
        codex.into_iter().chain(self.added_lacking_node()).chain(browser).collect()
    }

    fn codex_script(&self) -> Option<String> {
        let program = std::env::current_exe().ok();
        let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        shipped_codex_script(program.as_deref().and_then(Path::parent), &sources).map(|script| script.to_string_lossy().into_owned())
    }

    async fn check_workers_sign_in(&self, only: Option<&[String]>) {
        let launches: Vec<(String, Launch)> = self
            .worker
            .borrow()
            .launches
            .iter()
            .filter(|(cli, _)| only.is_none_or(|only| only.iter().any(|each| each == cli)))
            .map(|(cli, launch)| (cli.to_owned(), launch.clone()))
            .collect();
        for (cli, launch) in launches {
            let kept = way_of(&cli).and_then(|way| way.signed_in(&account_folder(&self.hub.config().data_dir, &cli)));
            let state = match kept {
                Some(true) => Some(SignIn::Ready),
                Some(false) => Some(SignIn::SignedOut),
                None => sign_in_state(&launch.agent_launch(), &self.client(), None).await,
            };
            if let Some(state) = state {
                let status = match state {
                    SignIn::Ready => WorkerSignIn::Ready,
                    SignIn::SignedOut => WorkerSignIn::SignedOut,
                };
                self.set_worker_status(&cli, status);
            }
        }
    }

    async fn refresh_added_agents(self: &Rc<Self>, again: bool) {
        let added = self.hub.settings.borrow().preferences.agents.clone().unwrap_or_default();
        set_added_agents(added.clone());
        let (gone, changed) = {
            let worker = self.worker.borrow();
            let command = |agent: &shared::types::AddedAgent| agent.command.as_ref().map(|command| command.expose().to_owned()).unwrap_or_default();
            let gone = worker.added_commands.keys().filter(|cli| !added.iter().any(|agent| agent.id == **cli)).cloned().collect::<Vec<_>>();
            let changed = added
                .iter()
                .filter(|agent| worker.added_commands.get(&agent.id) != Some(&command(agent)) || (again && !worker.launches.get(&agent.id).is_some()))
                .cloned()
                .collect::<Vec<_>>();
            (gone, changed)
        };
        for cli in gone {
            self.forget_agent(&cli);
            self.worker.borrow_mut().added_commands.remove(&cli);
        }
        for agent in &changed {
            let command = agent.command.as_ref().map(|command| command.expose().to_owned()).unwrap_or_default();
            self.worker.borrow_mut().added_commands.insert(agent.id.clone(), command);
        }
        let node = self.node().await;
        let env = self.worker_env();
        let mut found = Vec::new();
        for agent in changed {
            let command = agent.command.as_ref().map(|command| command.expose().to_owned()).unwrap_or_default();
            if self.worker.borrow().added_commands.get(&agent.id) != Some(&command) {
                continue;
            }
            if account_base(&agent.id).is_some() {
                match self.account_launch(&agent.id, &env, node.as_deref()) {
                    Ok(launch) => {
                        self.put_launch(&agent.id, launch);
                        found.push(agent.id);
                    }
                    Err(status) => {
                        self.forget_agent(&agent.id);
                        if let Some(status) = status {
                            self.worker.borrow_mut().status.insert(agent.id, status);
                        }
                    }
                }
            } else if let Some(launch) = find_added_agent(&command, &env, node.as_deref()) {
                self.put_launch(&agent.id, launch);
                found.push(agent.id);
            } else {
                self.forget_agent(&agent.id);
            }
        }
        self.tell_worker_details();
        self.tell_workers();
        // an agent can be slow to answer: nothing waits for it
        let center = self.clone();
        spawn_local(async move { center.check_workers_sign_in(Some(&found)).await });
    }

    /// The agents installed on this computer.
    async fn find_built_ins(self: &Rc<Self>) {
        let node = self.node().await;
        let script = self.codex_script();
        let env = self.worker_env();
        let found = find_agents(LaunchTools { node: node.as_deref(), codex_script: script.as_deref() }, &env).await;
        let lacks = node.is_none() && script.is_some() && find_cli(spec_of("codex").binary, &env, true).await.is_some();
        self.codex_lacks_node.set(lacks);
        for (cli, launch) in found {
            if !self.worker.borrow().launches.get(&cli).is_some() {
                self.put_launch(&cli, launch);
            }
        }
        self.worker.borrow_mut().catalog_found = find_catalog(&env);
        self.tell_workers();
    }

    async fn refresh_agents(self: &Rc<Self>) {
        self.find_built_ins().await;
        self.refresh_added_agents(true).await;
        self.check_workers_sign_in(None).await;
        self.read_worker_details().await;
        self.tell_workers();
    }

    fn load_memories(&self) {
        let found = self.found_clis();
        let models = self.model_memory.borrow_mut().load(&found);
        let options = self.option_memory.borrow_mut().load(&found);
        {
            let mut worker = self.worker.borrow_mut();
            worker.models = models;
            worker.options = options;
        }
        self.tell_worker_details();
    }

    async fn read_worker_details(&self) {
        let homes: Vec<(String, PathBuf)> =
            self.worker.borrow().launches.iter().filter(|(cli, _)| base_of(cli) == "codex").map(|(cli, launch)| (cli.to_owned(), codex_home(&launch.env))).collect();
        let mut read = Record::default();
        for (cli, home) in homes {
            read.insert(cli, read_codex_details(home).await);
        }
        self.worker.borrow_mut().codex = read;
        self.tell_worker_details();
    }

    /// Antigravity says its windows through its own command, for its sign-in alone: an account on a key has none.
    async fn read_antigravity_usage(&self) {
        if !self.agent_on("gemini") || self.worker.borrow().status.get("gemini") != Some(&WorkerSignIn::Ready) {
            return;
        }
        let Some(launch) = self.worker.borrow().launches.get("gemini").cloned() else { return };
        let limits = antigravity_usage(Path::new(&launch.file), &launch.env).await.map(|printed| limits_of_antigravity(&printed)).unwrap_or_default();
        if limits.is_empty() || self.worker.borrow().launches.get("gemini").is_none() {
            return;
        }
        self.worker.borrow_mut().limits.insert("gemini".to_owned(), limits);
        self.tell_worker_details();
    }

    /// The usage of an agent moved: read again where it is not said over ACP.
    async fn read_usage_of(&self, cli: &str) {
        if base_of(cli) == "codex" {
            self.read_worker_details().await;
        } else if cli == "gemini" {
            self.read_antigravity_usage().await;
        }
    }

    /// The key of an account changed, or it was removed: how it is started is worked out again.
    async fn account_again(self: &Rc<Self>, cli: &str) {
        self.forget_agent(cli);
        self.worker.borrow_mut().added_commands.remove(cli);
        self.refresh_added_agents(false).await;
    }

    /// Another account of an agent: the agent's own program, on the folder or with the key of the account. Err: why there is
    /// nothing to run yet (none: the agent itself is not here).
    fn account_launch(&self, cli: &str, env: &Environment, node: Option<&str>) -> Result<AgentLaunch, Option<WorkerSignIn>> {
        let (base, way) = account_base(cli).zip(way_of(cli)).ok_or(None)?;
        let own = self.worker.borrow().launches.get(&base).map(Launch::agent_launch);
        let command = || agent_catalog().iter().find(|agent| format!("acp-{}", agent.id) == base).map(|agent| agent.command.clone());
        let mut launch = own.or_else(|| find_added_agent(&command()?, env, node)).ok_or(None)?;
        let value = if account_kind(&base) == Some(AccountKind::Key) {
            let key = self.account_key(cli);
            // without it the agent would go on with the main account, under the name of this one
            if key.expose().is_empty() {
                return Err(Some(WorkerSignIn::SignedOut));
            }
            launch.masked.push(key.clone());
            key.expose().to_owned()
        } else {
            let folder = account_folder(&self.hub.config().data_dir, cli);
            if let Err(error) = way.prepare(&folder, &way.main_folder(&launch.env)) {
                self.hub.log("cannot make the folder of an agent account ready", Some(&error.to_string()));
                return Err(None);
            }
            folder.to_string_lossy().into_owned()
        };
        launch.env = way.env(&launch.env, &value);
        Ok(launch)
    }

    fn found_clis(&self) -> Vec<WorkerCli> {
        self.worker.borrow().launches.iter().map(|(cli, _)| cli.to_owned()).collect()
    }

    fn ready_clis(&self) -> Vec<WorkerCli> {
        let worker = self.worker.borrow();
        worker.launches.iter().filter(|(cli, _)| worker.status.get(cli) == Some(&WorkerSignIn::Ready) && self.agent_on(cli)).map(|(cli, _)| cli.to_owned()).collect()
    }

    fn drivers(&self) -> Vec<Rc<dyn WorkerDriver>> {
        self.worker.borrow().drivers.iter().filter(|(cli, _)| self.agent_on(cli)).map(|(_, driver)| driver.clone()).collect()
    }

    fn attach_workers(self: &Rc<Self>) {
        if self.workers.borrow().is_some() {
            return;
        }
        let workers = Rc::new(Workers::new(self.clone()));
        if let Some(app) = self.hub.app() {
            app.sessions.manager.attach_workers(workers.clone());
        }
        *self.workers.borrow_mut() = Some(Rc::downgrade(&workers));
    }

    fn workers(&self) -> Option<Rc<Workers>> {
        self.workers.borrow().as_ref().and_then(Weak::upgrade)
    }

    fn self_rc(&self) -> Option<Rc<Self>> {
        self.hub.app().map(|app| app.accounts.center.clone())
    }
}

impl ClaudeAccounts for Center {
    fn env(&self, id: &str) -> Result<Environment, String> {
        self.env(id)
    }

    fn has(&self, id: &str) -> bool {
        self.store.borrow().has(id)
    }

    fn name_of(&self, id: &str) -> String {
        let name = if id.is_empty() {
            self.store.borrow().main_name().to_owned()
        } else {
            self.store.borrow().list().iter().find(|account| account.id == id).map(|account| account.name.clone()).unwrap_or_default()
        };
        if !name.is_empty() { name } else { self.found_email(id).unwrap_or_else(|| "main".to_owned()) }
    }

    fn ids(&self) -> Vec<String> {
        self.store.borrow().list().iter().map(|account| account.id.clone()).collect()
    }

    fn signed_in(&self, id: &str) -> bool {
        self.state_of(id).logged_in && self.moved(id).is_none() && !self.refused().contains(id)
    }

    fn on_key(&self, id: &str) -> bool {
        self.store.borrow().api_of(id).is_some()
    }

    fn runs_claude(&self, id: &str) -> bool {
        runs_claude(self.store.borrow().api_of(id))
    }

    fn over_budget(&self, id: &str) -> bool {
        self.store.borrow().over_budget(id, now_ms() as f64)
    }

    fn free(&self, id: &str) -> bool {
        self.store.borrow().api_of(id).is_some_and(|api| is_free_api(Some(&api.provider)))
    }

    fn moved(&self, id: &str) -> Option<(String, String)> {
        self.moved(id)
    }

    fn spend(&self, id: &str, dollars: f64, uncounted: Option<&str>) {
        let result = self.store.borrow_mut().spend(id, dollars, now_ms() as f64, uncounted);
        match result {
            Ok(()) => self.broadcast(),
            Err(error) => self.hub.log("cannot save the account spending", Some(&error.to_string())),
        }
    }

    fn settles(&self, id: &str) -> bool {
        self.store.borrow().api_of(id).is_some_and(|api| counts_at_end(Some(&api.provider)))
    }
}

impl AcpDeps for Center {
    fn launch(&self, provider: &str) -> Option<AgentLaunch> {
        self.worker.borrow().launches.get(provider).map(Launch::agent_launch)
    }

    fn client(&self) -> ClientInfo {
        Center::client(self)
    }

    fn key_files(&self) -> Option<Vec<String>> {
        Some(Center::key_files(self))
    }

    fn lacks_node(&self, provider: &str) -> bool {
        Center::lacks_node(self, provider)
    }

    fn models(&self, provider: &str, models: Vec<WorkerModel>) {
        self.worker.borrow_mut().models.insert(provider.to_owned(), models.clone());
        self.model_memory.borrow_mut().set(provider, &models);
        self.tell_worker_details();
    }

    fn options(&self, provider: &str, options: Vec<WorkerOption>) {
        self.worker.borrow_mut().options.insert(provider.to_owned(), options.clone());
        self.option_memory.borrow_mut().set(provider, &options);
        self.tell_worker_details();
    }

    fn limits(&self, provider: &str, limits: Vec<WorkerLimit>) {
        self.worker.borrow_mut().limits.insert(provider.to_owned(), limits);
        self.tell_worker_details();
    }
}

struct SessionHost {
    manager: Rc<SessionManager>,
    hub: Rc<Hub>,
    id: String,
}

impl WorkerHost for SessionHost {
    fn info(&self) -> Option<HostInfo> {
        let seat = self.manager.worker_info(&self.id)?;
        Some(HostInfo { cwd: PathBuf::from(seat.cwd), untrusted: seat.untrusted, workers: seat.workers, names: seat.names })
    }

    fn record(&self, event: OfficeEvent) {
        self.manager.record_worker(&self.id, event);
    }

    fn set_workers(&self, workers: Vec<shared::types::WorkerInfo>) {
        self.manager.set_workers(&self.id, workers);
    }

    fn send(&self, text: &str, quiet: bool) {
        if let Err(error) = self.manager.send(&self.id, text, Vec::new(), Vec::new(), quiet) {
            self.hub.log("cannot send a worker report", Some(&error));
        }
    }
}

impl WorkersDeps for Center {
    fn host(&self, session_id: &str) -> Option<Rc<dyn WorkerHost>> {
        let app = self.hub.app()?;
        Some(Rc::new(SessionHost { manager: app.sessions.manager.clone(), hub: self.hub.clone(), id: session_id.to_owned() }))
    }

    fn drivers(&self) -> Vec<Rc<dyn WorkerDriver>> {
        Center::drivers(self)
    }

    fn lacks_node(&self, cli: &str) -> bool {
        Center::lacks_node(self, cli)
    }

    fn model(&self, cli: &str) -> String {
        self.agent_model(cli)
    }

    fn on_finished(&self, cli: &str) {
        if let Some(center) = self.self_rc() {
            let cli = cli.to_owned();
            spawn_local(async move { center.read_usage_of(&cli).await });
        }
    }

    fn save_image(&self, image: &shared::types::ImageUpload) -> Option<SavedImage> {
        let folder = attachments_folder(&self.hub.config().data_dir);
        let name = save_attachment(&folder, image).ok()?;
        let size = STANDARD.decode(&image.data).ok()?.len() as u64;
        let path = folder.join(&name);
        Some(SavedImage { name, path: path.to_string_lossy().into_owned(), size })
    }

    fn image_order(&self, available: Vec<WorkerCli>) -> Vec<WorkerCli> {
        let settings = self.hub.settings.borrow();
        let preferences = &settings.preferences;
        shared::accounts::providers::image_order(Some(&preferences.image_agent), Some(preferences.image_relay), &preferences.provider_fallback_order, &available)
    }
}

impl SessionWorkers for Workers {
    fn stop_session(&self, session_id: &str) {
        Workers::stop_session(self, session_id);
    }

    fn stop_all(&self) {
        Workers::stop_all(self);
    }

    fn available(&self) -> Vec<WorkerCli> {
        Workers::available(self)
    }

    fn image_workers(&self) -> Vec<WorkerCli> {
        Workers::image_workers(self)
    }
}

struct ForgeDeps(Weak<Center>);

impl ForgesDeps for ForgeDeps {
    fn enabled(&self, forge: &shared::types::Forge) -> bool {
        self.0.upgrade().is_some_and(|center| {
            let settings = center.hub.settings.borrow();
            settings.preferences.forges.as_ref().and_then(|forges| forges.get(forge.as_str())).copied().unwrap_or(false)
        })
    }
}

pub struct Accounts {
    hub: Rc<Hub>,
    center: Rc<Center>,
    forges: Rc<Forges>,
    updating: Cell<bool>,
    updating_agents: RefCell<HashSet<WorkerCli>>,
    checks: Checks,
    /// what the sign-in of each refused account said of its end when it was first looked at again
    refused_until: RefCell<HashMap<String, Option<String>>>,
}

impl Accounts {
    pub fn new(hub: &Rc<Hub>) -> Self {
        let config = hub.config();
        let account_keys: Rc<RefCell<Rc<dyn KeyShelf>>> = Rc::new(RefCell::new(Rc::new(KeyFile::new(&config.data_dir.join("account-keys.json"), log(hub)))));
        let key_of = {
            let keys = account_keys.clone();
            Box::new(move |id: &str| {
                keys.borrow().entries(id).into_iter().find(|entry| entry.name == ACCOUNT_KEY).map(|entry| entry.value).unwrap_or_else(|| Secret::from(String::new()))
            }) as Box<dyn Fn(&str) -> Secret>
        };
        let store = AccountStore::new(config.data_dir.clone(), hub.env.clone(), hub.home.clone(), key_of);
        let vault_at = crate::keys::app_port::vault_place(hub.app_port.is_some(), &hub.env);
        let center = Rc::new(Center {
            hub: hub.clone(),
            store: RefCell::new(store),
            states: RefCell::default(),
            main: RefCell::default(),
            signings: RefCell::default(),
            account_keys,
            mod_keys: RefCell::new(Rc::new(KeyFile::new(&config.data_dir.join("mods-env.json"), log(hub)))),
            trigger_keys: RefCell::new(Rc::new(KeyFile::new(&config.data_dir.join("trigger-keys.json"), log(hub)))),
            tool_keys: RefCell::new(Rc::new(KeyFile::new(&config.data_dir.join("tool-keys.json"), log(hub)))),
            vault: RefCell::default(),
            vault_at,
            worker: RefCell::default(),
            model_memory: RefCell::new(ModelMemory::new(config.data_dir.join("worker-models.json"))),
            option_memory: RefCell::new(OptionMemory::new(config.data_dir.join("worker-options.json"))),
            workers: RefCell::default(),
            node: RefCell::default(),
            browser_node: RefCell::default(),
            codex_lacks_node: Cell::new(false),
        });
        let forges = Rc::new(Forges::new(Rc::new(ForgeDeps(Rc::downgrade(&center)))));
        let checks = Checks {
            version: Check::new(CONNECTION_CHECK),
            account: Check::new(CONNECTION_CHECK),
            accounts: Check::new(CONNECTION_CHECK),
            defaults: Check::new(CONNECTION_CHECK),
            workers: Check::new(WORKER_CHECK),
        };
        Self { hub: hub.clone(), center, forges, updating: Cell::new(false), updating_agents: RefCell::default(), checks, refused_until: RefCell::default() }
    }

    pub fn agents_changed(&self) {
        let agents = self.hub.agents.borrow().list();
        self.hub.broadcast(OwnMessage::Agents { agents });
    }

    async fn detect_forges(&self) {
        let forges = self.forges.detect().await;
        self.hub.broadcast(OwnMessage::Forges { forges });
    }

    async fn check_claude_version(&self) -> Option<String> {
        let claude = self.hub.claude()?;
        let version = read_version(&claude.binary.path).await?;
        if version == claude.binary.version {
            return Some(version);
        }
        self.hub.set_claude(ClaudeBinary { path: claude.binary.path.clone(), version: version.clone() });
        self.hub.broadcast(OwnMessage::Claude { claude: self.hub.claude_info() });
        Some(version)
    }

    async fn refresh_claude(&self) {
        if self.hub.claude().is_some() {
            self.check_claude_version().await;
        } else if let Some(found) = find_claude(&self.hub.env).await {
            self.hub.set_claude(found);
            self.hub.broadcast(OwnMessage::Claude { claude: self.hub.claude_info() });
        }
    }

    async fn update_claude(&self) {
        if self.updating.get() {
            return;
        }
        let Some(claude) = self.hub.claude() else { return };
        self.updating.set(true);
        self.hub.broadcast(OwnMessage::ClaudeUpdate { update: ClaudeUpdate::Checking });
        let from = claude.binary.version.clone();
        let env = build_claude_environment(&self.hub.env, &self.hub.config().passthrough);
        let update = match run_update(&claude.binary.path, &env).await {
            Ok(_) => {
                let version = self.check_claude_version().await.unwrap_or_else(|| from.clone());
                if version == from { ClaudeUpdate::UpToDate { version } } else { ClaudeUpdate::Updated { from, version } }
            }
            Err(error) => ClaudeUpdate::Failed { text: error },
        };
        self.hub.broadcast(OwnMessage::ClaudeUpdate { update });
        self.updating.set(false);
    }

    /// The programs of the agents found: their version, and whether Snowkite knows how to update them.
    async fn agent_programs(&self) -> Record<AgentProgram> {
        let env = self.center.worker_env();
        let added = self.hub.settings.borrow().preferences.agents.clone().unwrap_or_default();
        let each = self.agents_found().into_iter().map(async |cli| {
            let file = agent_file(&cli, &added, &env).await?;
            let program = agent_program(&file, &env).await;
            Some((cli, program))
        });
        futures_util::future::join_all(each).await.into_iter().flatten().collect()
    }

    /// Runs an agent's own update command, one at a time per agent.
    async fn update_agent(&self, cli: WorkerCli) {
        if self.updating_agents.borrow().contains(&cli) {
            return;
        }
        let env = self.center.worker_env();
        let added = self.hub.settings.borrow().preferences.agents.clone().unwrap_or_default();
        let Some(file) = agent_file(&cli, &added, &env).await else { return };
        let before = agent_program(&file, &env).await;
        // asked twice while its program was looked at
        if !before.updates || !self.updating_agents.borrow_mut().insert(cli.clone()) {
            return;
        }
        self.hub.broadcast(OwnMessage::AgentUpdate { cli: cli.clone(), update: ClaudeUpdate::Checking });
        let from = before.version.unwrap_or_default();
        let update = match run_update_agent(&file, &env).await {
            Ok(()) => {
                let now = agent_file(&cli, &added, &env).await.unwrap_or(file);
                let version = agent_program(&now, &env).await.version.unwrap_or_else(|| from.clone());
                if version == from { ClaudeUpdate::UpToDate { version } } else { ClaudeUpdate::Updated { from, version } }
            }
            Err(error) => ClaudeUpdate::Failed { text: error },
        };
        self.hub.broadcast(OwnMessage::AgentUpdate { cli: cli.clone(), update });
        self.updating_agents.borrow_mut().remove(&cli);
    }

    pub fn preferences_changed(&self) {
        self.hub.apply_settings();
        let language = self.hub.settings.borrow().preferences.language.as_ref().map_or("fr", |language| language.as_str()).to_owned();
        set_server_language(&language);
        self.hub.broadcast(self.preferences_message());
        self.agents_changed();
        if let Some(app) = self.hub.app() {
            app.automation.settings_changed();
            app.devices.preferences_changed();
        }
    }

    /// Renames a tag everywhere: the sessions, the pipeline runs, Your tags and the sections filed by tag.
    pub async fn rename_tag(&self, old: &str, to: &str) -> Result<(), String> {
        if let Some(app) = self.hub.app() {
            app.sessions.manager.rename_tag(old, to)?;
            app.automation.teams().rename_tag(old, to);
        }
        let changes = {
            let settings = self.hub.settings.borrow();
            let preferences = &settings.preferences;
            PartialPreferences {
                saved_tags: Some(renamed_saved_tags(&preferences.saved_tags, old, to)),
                list_sections: preferences.list_sections.as_ref().filter(|_| preferences.sections_by_tag).map(|sections| rename_tag_sections(sections, old, to)),
                tag_rules: preferences.tag_rules.as_ref().map(|rules| renamed_rules(rules, false, &|name| (fold_tag(name) == fold_tag(old)).then(|| to.to_owned()))),
                ..PartialPreferences::default()
            }
        };
        self.apply_preferences(changes).await
    }

    fn preferences_message(&self) -> OwnMessage {
        let settings = self.hub.settings.borrow();
        OwnMessage::Preferences {
            preferences: Box::new(settings.preferences.clone()),
            roots: self.hub.config().roots.iter().map(|root| root.to_string_lossy().into_owned()).collect(),
            onboarded: settings.onboarded,
            claude_defaults: self.hub.claude_defaults.borrow().clone(),
        }
    }

    /// The roots that are not folders here. One saved already is none of them: a disk can be unplugged.
    fn wrong_roots(&self, roots: Option<&[String]>) -> Vec<String> {
        let settings = self.hub.settings.borrow();
        roots.into_iter().flatten().filter(|root| !settings.preferences.roots.contains(root) && !Path::new(root).is_dir()).cloned().collect()
    }

    /// Changes settings already checked, and tells every page. Folders refused are left out and said once the rest is saved.
    pub async fn apply_preferences(&self, mut changes: PartialPreferences) -> Result<(), String> {
        let default_before = self.default_account();
        let (claude_before, browser_before, forges_before) = {
            let settings = self.hub.settings.borrow();
            (settings.preferences.claude.clone(), settings.preferences.accounts_browser.clone(), settings.preferences.forges.clone())
        };
        if self.hub.config().max_live_locked {
            changes.max_live = None;
        }
        if self.hub.config().roots_locked {
            changes.roots = None;
        }
        let wrong = self.wrong_roots(changes.roots.as_deref());
        if !wrong.is_empty() {
            // with no folder left, those there were stay
            changes.roots = changes.roots.map(|roots| roots.into_iter().filter(|root| !wrong.contains(root)).collect()).filter(|roots: &Vec<String>| !roots.is_empty());
            changes.default_folder = changes.default_folder.filter(|folder| !wrong.contains(folder));
            if changes == PartialPreferences::default() {
                // a screen that shows the refused folder is told what is kept
                self.hub.broadcast(self.preferences_message());
                return Err((st().files.not_folder)(&wrong[0]));
            }
        }
        if changes.default_account.as_ref().is_some_and(|id| !self.center.store.borrow().has(id)) {
            changes.default_account = None;
        }
        // a forge left out of the change keeps its setting
        if let Some(change) = changes.forges.take() {
            let mut merged = self.hub.settings.borrow().preferences.forges.clone().unwrap_or_default();
            for (forge, enabled) in change.iter() {
                merged.insert(forge.to_owned(), *enabled);
            }
            changes.forges = Some(merged);
        }
        // the rules that file in a section renamed go on filing in it
        if let Some(next) = &changes.list_sections {
            let settings = self.hub.settings.borrow();
            let before = &settings.preferences;
            let sections = before.list_sections.as_ref().map(|before| before.sections.as_slice()).unwrap_or_default();
            let new_name = |name: &str| {
                let was = sections.iter().find(|section| fold_tag(&section.name) == fold_tag(name))?;
                next.sections.iter().find(|section| section.id == was.id && section.name != was.name).map(|section| section.name.clone())
            };
            if let Some(rules) = changes.tag_rules.as_ref().or(before.tag_rules.as_ref()) {
                let followed = renamed_rules(rules, true, &new_name);
                if followed != *rules {
                    changes.tag_rules = Some(followed);
                }
            }
        }
        // the lid's setting waits for the user's password; turning it off removes what it installed
        let lid_before = self.hub.settings.borrow().preferences.lid_awake;
        let lid_asked = changes.lid_awake == Some(true) && !lid_before;
        if lid_asked {
            changes.lid_awake = None;
        }
        let lid_dropped = changes.lid_awake == Some(false) && lid_before;
        let refresh = changes.agents.is_some();
        let scripts_changed = changes.project_scripts.is_some();
        let listed = changes.wallpapers.clone();
        let wallpapers_before = self.hub.settings.borrow().preferences.wallpapers.clone().unwrap_or_default();
        self.hub.settings.borrow_mut().update(changes, None).map_err(|error| error.to_string())?;
        if let Some(listed) = listed
            && let Err(error) = drop_wallpapers(&wallpapers_folder(&self.hub.config().data_dir), &wallpapers_before, &listed)
        {
            self.hub.log("cannot remove a wallpaper", Some(&error.to_string()));
        }
        if refresh {
            let center = self.center.clone();
            spawn_local(async move { center.refresh_added_agents(false).await });
        }
        self.preferences_changed();
        let Some(app) = self.hub.app() else { return left_out(&wrong) };
        app.power.tell();
        if lid_asked {
            app.power.allow_lid();
        }
        if lid_dropped {
            app.power.forget_lid();
        }
        if self.default_account() != default_before
            && let Some(quota) = app.sessions.manager.quota()
        {
            self.hub.broadcast(OwnMessage::Quota { quota });
        }
        let (claude_after, browser_after, forges_after) = {
            let settings = self.hub.settings.borrow();
            (settings.preferences.claude.clone(), settings.preferences.accounts_browser.clone(), settings.preferences.forges.clone())
        };
        app.sessions.manager.apply_settings(&changed_settings(&claude_before, &claude_after)).await;
        if scripts_changed {
            app.sessions.manager.scripts_changed();
        }
        if browser_after != browser_before {
            app.sessions.manager.accounts_browser_changed();
        }
        if forges_after != forges_before {
            self.detect_forges().await;
        }
        left_out(&wrong)
    }

    /// The sections of the list, without the sessions no longer open nor the runs forgotten.
    pub fn keep_sections(&self) {
        let Some(app) = self.hub.app() else { return };
        let data = app.hub.config().data_dir.clone();
        // a list of sessions set aside as damaged named sessions that are not open now: what is filed or pinned stays
        if crate::files::guard::was_set_aside(&data.join("sessions.json")) {
            return;
        }
        spawn_local(async move {
            let Some(current) = app.hub.settings.borrow().preferences.list_sections.clone() else { return };
            let mut open: HashSet<String> = app.sessions.manager.list().into_iter().map(|session| session.id).collect();
            let machines = app.machines.list();
            let filed = current.placed.iter().map(|(key, _)| key).chain(current.pinned.iter().flatten().map(String::as_str));
            open.extend(filed.filter(|id| on_a_machine(&machines, id)).map(str::to_owned));
            let mut runs: Record<Vec<String>> = if app.ready() {
                let runs = app.automation.teams().state().runs.into_iter();
                runs.map(|run| (run.id, run.lead_session_id.into_iter().chain(run.members.into_iter().filter_map(|member| member.session_id)).collect())).collect()
            } else {
                Record::default()
            };
            // before the pipelines are read, every run would look forgotten, and so would those a pipelines file set
            // aside as damaged named: what is filed under one stays
            if !app.ready() || crate::files::guard::was_set_aside(&data.join("teams.json")) {
                let filed = current.placed.iter().map(|(key, _)| key).chain(current.pinned.iter().flatten().map(String::as_str));
                for run in filed.filter_map(|key| key.strip_prefix("run:")) {
                    if runs.get(run).is_none() {
                        runs.insert(run.to_owned(), Vec::new());
                    }
                }
            }
            let kept = keep_open_sessions(&current, &open, &runs);
            if kept != current
                && let Err(error) = app.accounts.apply_preferences(PartialPreferences { list_sections: Some(kept), ..PartialPreferences::default() }).await
            {
                app.hub.log("cannot update the list sections", Some(&error));
            }
        });
    }

    fn broadcast(&self) {
        self.center.broadcast();
    }

    /// Who Claude Code is signed in as: told to the pages when it changed, and always after a sign-in or out (`after`: why
    /// it failed).
    async fn check_main(&self, after: Option<Option<String>>) {
        let found = match self.hub.claude() {
            Some(claude) => read_account(&claude.binary.path, &build_claude_environment(&self.hub.env, &self.hub.config().passthrough)).await,
            None => None,
        };
        let previous = self.center.main.borrow().clone();
        let next = found.or_else(|| previous.clone()).unwrap_or_else(signed_out);
        let changed = previous.as_ref() != Some(&next);
        *self.center.main.borrow_mut() = Some(next.clone());
        self.center.pin_first_email("");
        if changed || after.is_some() {
            self.hub.broadcast(OwnMessage::ClaudeAccount { account: ClaudeAccount { failed: after.flatten(), ..next } });
        }
        if changed {
            self.broadcast();
        }
    }

    /// Reads the added accounts again.
    async fn check_accounts(&self) {
        let Some(claude) = self.hub.claude() else { return };
        let ids: Vec<String> = self.center.store.borrow().list().iter().filter(|account| account.api.is_none()).map(|account| account.id.clone()).collect();
        let busy = |id: &str| self.center.states.borrow().get(id).is_some_and(|state| state.busy.is_some());
        futures_util::future::join_all(ids.iter().filter(|id| !busy(id)).map(async |id| {
            let env = match self.center.env(id) {
                Ok(env) => env,
                Err(error) => return self.hub.log("cannot read an account", Some(&error)),
            };
            let state = read_account(&claude.binary.path, &env).await.unwrap_or_else(signed_out);
            // a sign-in started meanwhile has the last word
            if !busy(id) {
                self.center.states.borrow_mut().insert(id.clone(), state);
                self.center.pin_first_email(id);
            }
        }))
        .await;
        self.broadcast();
    }

    async fn check_claude_defaults(&self) {
        let found = read_claude_defaults(Path::new(&self.hub.home)).await;
        if *self.hub.claude_defaults.borrow() != found {
            *self.hub.claude_defaults.borrow_mut() = found;
            self.hub.broadcast(self.preferences_message());
        }
    }

    /// A page connected: what may have changed outside Snowkite since is read again.
    async fn connected(&self) {
        let checks = &self.checks;
        futures_util::join!(
            checks.version.run(async {
                self.check_claude_version().await;
            }),
            async {
                if !self.center.signing("") {
                    checks.account.run(self.check_main(None)).await;
                }
            },
            checks.accounts.run(self.check_accounts()),
            checks.defaults.run(self.check_claude_defaults()),
            async {
                if !self.center.found_clis().is_empty() {
                    checks.workers.run(self.center.check_workers_sign_in(None)).await;
                }
            },
        );
    }

    async fn sign_account(&self, id: &str, action: LoginStep) {
        // a sign-in asked again starts over, a sign-out waits for what runs
        if self.center.store.borrow().api_of(id).is_some() || (action != LoginStep::Login && self.center.signing(id)) {
            return;
        }
        let Some(claude) = self.hub.claude() else { return };
        let busy = ClaudeAccount { busy: Some(action.clone()), failed: None, ..self.center.state_of(id) };
        self.center.states.borrow_mut().insert(id.to_owned(), busy);
        self.broadcast();
        let failed = match self.center.env(id) {
            Ok(env) => match self.run_signing(id, &claude.binary.path, &env, action.clone()).await {
                Some(ran) => ran.err(),
                None => return,
            },
            Err(error) => Some(error),
        };
        let state = match self.center.env(id) {
            Ok(env) => read_account(&claude.binary.path, &env).await,
            Err(_) => None,
        };
        let state = ClaudeAccount { failed, ..state.unwrap_or_else(signed_out) };
        let signed = action == LoginStep::Login && state.failed.is_none();
        self.center.states.borrow_mut().insert(id.to_owned(), state);
        self.center.pin_first_email(id);
        if signed {
            self.resume_signed_in(id);
        }
        self.broadcast();
    }

    /// `claude auth`, in place of the one of this account that runs: the page it opened may have been closed. None: another
    /// one took its place in turn.
    async fn run_signing(&self, id: &str, claude: &str, env: &Environment, action: LoginStep) -> Option<Result<(), String>> {
        let (stop, stopped) = oneshot::channel();
        // what stopped the one before is dropped here: it ends, and its `claude` with it
        self.center.signings.borrow_mut().insert(id.to_owned(), stop);
        let ran = tokio::select! {
            biased;
            _ = stopped => return None,
            ran = run_auth(claude, env, action) => ran,
        };
        self.center.signings.borrow_mut().remove(id);
        Some(ran.map(drop))
    }

    /// The sessions its refused sign-in had stopped go on, unless it is now signed in as someone else (confirmAccount).
    fn resume_signed_in(&self, id: &str) {
        if !self.center.state_of(id).logged_in || self.center.moved(id).is_some() {
            return;
        }
        // a sign-in refused from here on is a new one
        self.refused_until.borrow_mut().remove(id);
        if let Some(app) = self.hub.app() {
            app.sessions.manager.account_signed_in(id);
        }
    }

    /// While a sign-in is refused, the accounts are read again: another end to it is a new sign-in, made in a terminal.
    async fn recheck_refused(&self) {
        let refused = self.center.refused();
        self.refused_until.borrow_mut().retain(|id, _| refused.contains(id));
        if refused.is_empty() {
            return;
        }
        futures_util::join!(
            async {
                if !self.center.signing("") {
                    self.check_main(None).await;
                }
            },
            self.check_accounts(),
        );
        for id in self.center.refused() {
            let until = self.center.state_of(&id).signed_in_until;
            let first = self.refused_until.borrow().get(&id).cloned();
            match first {
                None => drop(self.refused_until.borrow_mut().insert(id, until)),
                Some(first) if until.is_some() && until != first => self.resume_signed_in(&id),
                Some(_) => {}
            }
        }
    }

    async fn sign_main(&self, action: LoginStep) {
        if action != LoginStep::Login && self.center.signing("") {
            return;
        }
        let Some(claude) = self.hub.claude() else { return };
        let busy = ClaudeAccount { busy: Some(action.clone()), ..self.center.state_of("") };
        self.hub.broadcast(OwnMessage::ClaudeAccount { account: busy });
        let env = build_claude_environment(&self.hub.env, &self.hub.config().passthrough);
        let Some(ran) = self.run_signing("", &claude.binary.path, &env, action.clone()).await else { return };
        let failed = ran.err();
        let signed = action == LoginStep::Login && failed.is_none();
        self.check_main(Some(failed)).await;
        if signed {
            self.resume_signed_in("");
        }
    }

    /// An account that is gone hid no server and chose no connection.
    async fn forget_tools_of(&self, id: &str) -> Result<(), String> {
        let (hidden, uses) = {
            let settings = self.hub.settings.borrow();
            let preferences = &settings.preferences;
            let hidden = preferences.hidden_servers.clone().map(|hidden| forget_hidden(hidden, None, Some(id)));
            (hidden, preferences.tool_uses.clone().map(|uses| forget_uses(uses, None, Some(id))))
        };
        if hidden.is_none() && uses.is_none() {
            return Ok(());
        }
        self.apply_preferences(PartialPreferences { hidden_servers: hidden, tool_uses: uses, ..PartialPreferences::default() }).await
    }

    /// Forgets another account of an agent, its key and its folder with it; its sessions go on on the agent's main account.
    async fn remove_agent_account(&self, cli: &str) -> Result<(), String> {
        let Some(base) = account_base(cli) else { return Ok(()) };
        // its main account, else what else is ready
        let to = {
            let ready: Vec<WorkerCli> = self.center.ready_clis().into_iter().filter(|each| each != cli).collect();
            let settings = self.hub.settings.borrow();
            let preferences = &settings.preferences;
            let added = preferences.agents.as_deref().unwrap_or_default();
            new_session_provider(Some(&base), added, &preferences.provider_fallback_order, &ready, self.hub.claude().is_some())
        };
        if let Some(app) = self.hub.app() {
            app.sessions.manager.agent_account_removed(cli, &to).await?;
        }
        let changes = {
            let settings = self.hub.settings.borrow();
            let preferences = &settings.preferences;
            PartialPreferences {
                agents: preferences.agents.as_ref().map(|agents| agents.iter().filter(|agent| agent.id != cli).cloned().collect()),
                default_provider: (preferences.default_provider.as_deref() == Some(cli)).then_some(to),
                ..PartialPreferences::default()
            }
        };
        self.apply_preferences(changes).await?;
        self.center.account_keys.borrow().drop_keys(cli, None).map_err(|error| error.to_string())?;
        self.center.account_again(cli).await;
        let (data_dir, cli) = (self.hub.config().data_dir.clone(), cli.to_owned());
        let removed = tokio::task::spawn_blocking(move || remove_account_folder(&data_dir, &cli)).await;
        removed.map_err(|error| error.to_string())?.map_err(|error| error.to_string())
    }

    async fn migrate(&self, kind: ShelfKind, file: &str) {
        let Some(vault) = self.center.vault.borrow().clone() else { return };
        let current = self.center.key_shelf(kind);
        let shelf: Rc<dyn KeyShelf> = Rc::new(VaultShelf::new(vault.clone(), kind));
        let path = self.hub.config().data_dir.join(file);
        match migrate_shelf(&path, current.as_ref(), shelf.as_ref(), &vault).await {
            Ok(()) => self.center.set_key_shelf(kind, shelf),
            Err(error) => self.hub.log(&format!("cannot move {file} into the keys vault"), Some(&error)),
        }
    }

    /// A key added, replaced or removed: the names kept beside the data, the sessions handed it, the mods.
    fn watch_vault(&self) {
        let Some(vault) = self.vault() else { return };
        let owners = self.hub.config().data_dir.join("vault-keys.json");
        let write = {
            let hub = Rc::downgrade(&self.hub);
            let vault = Rc::downgrade(&vault);
            move || {
                if let (Some(hub), Some(vault)) = (hub.upgrade(), vault.upgrade())
                    && let Err(error) = write_vault_owners(&owners, &vault)
                {
                    hub.log("cannot write the names of the vault's keys", Some(&error.to_string()));
                }
            }
        };
        write();
        let hub = Rc::downgrade(&self.hub);
        vault.watch(Box::new(move || {
            write();
            let Some(app) = hub.upgrade().and_then(|hub| hub.app()) else { return };
            app.mcp.vault_changed();
            app.mods.keys_changed();
        }));
        let (hub, told) = (Rc::downgrade(&self.hub), RefCell::new(HashSet::new()));
        vault.watch_refusals(Box::new(move |name| {
            let Some(hub) = hub.upgrade().filter(|_| told.borrow_mut().insert(name.to_owned())) else { return };
            hub.broadcast_to(OwnMessage::Toast { kind: ToastKind::Error, text: (st().devices.key_not_kept)(name), r#ref: None, back: None }, To::Master);
        }));
    }

    /// The shared vault, once the accounts area has started.
    pub fn vault(&self) -> Option<Rc<Vault>> {
        self.center.vault.borrow().clone()
    }

    /// The accounts as Settings > Accounts lists them, the main one first.
    pub fn list(&self) -> Vec<AccountInfo> {
        self.center.list()
    }

    /// What each other agent last said of its models and options.
    pub fn worker_details(&self) -> Record<WorkerDetails> {
        self.center.worker.borrow().details.clone()
    }

    /// Asks an agent short questions, on the smallest of its models it lists, else the user's.
    pub fn writer(&self, cli: &str) -> Option<Writer> {
        let center = self.center.clone();
        let launch = center.worker.borrow().launches.get(cli).filter(|_| center.agent_on(cli))?.clone();
        let cli = cli.to_owned();
        Some(Rc::new(move |system, message| {
            let listed = center.worker.borrow().details.get(&cli).and_then(|details| light_model(&details.models).map(str::to_owned));
            let model = listed.or_else(|| Some(center.agent_model(&cli)).filter(|model| !model.is_empty()));
            ask_agent(spec_of(&cli), launch.agent_launch(), center.client(), model, format!("{system}\n\n{message}"), None).boxed_local()
        }))
    }

    /// The forges' CLIs, as they were last read.
    pub fn forges(&self) -> Rc<Forges> {
        self.forges.clone()
    }

    /// The keys of one kind of owner, in the vault or their file.
    pub fn key_shelf(&self, kind: ShelfKind) -> Rc<dyn KeyShelf> {
        self.center.key_shelf(kind)
    }

    /// The external vault file, also hidden from file explorer paths.
    pub fn vault_file(&self) -> Option<PathBuf> {
        self.center.vault_at.as_ref().map(|(file, _)| file.clone())
    }

    /// The other Claude accounts; None: only the main one.
    pub fn claude_accounts(&self) -> Option<Rc<dyn ClaudeAccounts>> {
        Some(self.center.clone())
    }

    /// The account new sessions run on ("": the main one).
    pub fn default_account(&self) -> String {
        let settings = self.hub.settings.borrow();
        let chosen = &settings.preferences.default_account;
        if self.center.store.borrow().has(chosen) { chosen.clone() } else { String::new() }
    }

    /// The last usage of an account changed.
    pub fn quota_changed(&self) {
        self.broadcast();
    }

    /// Starts a session on another agent than Claude Code; None: no session may.
    pub fn spawn_agent(&self) -> Option<AcpFactory> {
        let center = self.center.clone();
        Some(Rc::new(move |launch, handlers| start_acp(center.clone(), launch, handlers)))
    }

    /// An agent found and signed in, as a look for the programs would leave it.
    #[cfg(all(test, unix))]
    pub(crate) fn put_agent(&self, cli: &str, file: &str) {
        self.center.put_launch(cli, AgentLaunch { file: file.to_owned(), args: Vec::new(), env: Environment::new(), masked: Vec::new() });
    }

    /// The other agents found and signed in.
    pub fn agents_ready(&self) -> Vec<WorkerCli> {
        self.center.ready_clis()
    }

    /// The Node the last lookup gave the browser; None until one was made.
    pub fn browser_node_found(&self) -> Option<Option<PathBuf>> {
        self.center.browser_node.borrow().clone()
    }

    pub fn lacks_node(&self, provider: &str) -> bool {
        self.center.lacks_node(provider)
    }

    #[cfg(all(test, unix))]
    pub(crate) async fn look_for_node(&self) {
        self.center.node().await;
    }

    /// The other agents found, signed in or not.
    pub fn agents_found(&self) -> Vec<WorkerCli> {
        self.center.found_clis()
    }

    /// The model of an agent when a session chose none ("": the agent's own).
    pub fn agent_model(&self, provider: &str) -> String {
        self.center.agent_model(provider)
    }

    /// Turned off by the user: never started nor switched to.
    pub fn agent_off(&self, provider: &str) -> bool {
        !self.center.agent_on(provider)
    }

    /// The delegated workers, once the sessions are loaded.
    pub fn workers(&self) -> Option<Rc<Workers>> {
        self.center.workers()
    }

    /// A turn of this session ended: the usage of its agent moved.
    pub fn turn_ended(&self, session_id: &str) {
        let ran = self.hub.app().and_then(|app| app.sessions.manager.list().into_iter().find(|session| session.id == session_id)?.provider);
        if let Some(cli) = ran {
            let center = self.center.clone();
            spawn_local(async move { center.read_usage_of(&cli).await });
        }
    }

    /// A session is gone: it leaves the sections of the list.
    pub fn session_forgotten(&self, _session_id: &str) {
        self.keep_sections();
    }
}

impl Area for Accounts {
    async fn start(&self) -> io::Result<()> {
        self.center.store.borrow_mut().load();
        if let (Some((file, storage)), Some(app_port)) = (&self.center.vault_at, &self.hub.app_port) {
            let vault = Vault::open(file, app_port.clone(), storage.clone(), Box::new(now_ms), log(&self.hub)).await;
            *self.center.vault.borrow_mut() = Some(vault);
        }
        self.migrate(ShelfKind::Account, "account-keys.json").await;
        self.migrate(ShelfKind::Mod, "mods-env.json").await;
        self.migrate(ShelfKind::Trigger, "trigger-keys.json").await;
        self.migrate(ShelfKind::Tool, "tool-keys.json").await;
        self.watch_vault();
        // a forge's CLI can be slow to answer: nothing waits for it
        if let Some(app) = self.hub.app() {
            spawn_local(async move { app.accounts.detect_forges().await });
        }
        Ok(())
    }

    async fn loaded(&self) {
        self.center.find_built_ins().await;
        self.center.refresh_added_agents(false).await;
        self.center.load_memories();
        self.center.read_worker_details().await;
        self.center.attach_workers();
        // its own program answers from the network: nothing waits for it
        let center = self.center.clone();
        spawn_local(async move { center.read_antigravity_usage().await });
    }

    fn listening(&self) {
        every(&self.hub, CLAUDE_CHECK, async |app: Rc<App>| {
            app.accounts.check_claude_version().await;
        });
        every(&self.hub, WORKER_DETAILS_EVERY, async |app: Rc<App>| app.accounts.center.read_worker_details().await);
        every(&self.hub, ANTIGRAVITY_USAGE_EVERY, async |app: Rc<App>| app.accounts.center.read_antigravity_usage().await);
        every(&self.hub, REFUSED_CHECK, async |app: Rc<App>| app.accounts.recheck_refused().await);
        // what was closed while the server was not there
        self.keep_sections();
    }

    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        use ClientMessage as M;
        match message {
            M::Preferences { preferences } => {
                let placed = || self.hub.settings.borrow().preferences.list_sections.clone().map(|sections| sections.placed).unwrap_or_default();
                let before = placed();
                let after = preferences.list_sections.as_ref().map(|sections| sections.placed.clone());
                let applied = self.apply_preferences(*preferences).await;
                // what the user just filed, the tag rules leave there
                if let (Some(after), Some(app)) = (after, self.hub.app()) {
                    let moved = before.iter().chain(after.iter()).map(|(id, _)| id).filter(|id| before.get(id) != after.get(id));
                    moved.for_each(|id| match id.strip_prefix("run:") {
                        Some(run) => app.automation.teams().section_by_hand(run),
                        None => app.sessions.manager.section_by_hand(id),
                    });
                }
                applied?;
            }
            M::RenameTag { from: old, to } => self.rename_tag(&old, &to).await?,
            M::Onboard { preferences } => {
                let mut changes: PartialPreferences =
                    serde_json::to_value(*preferences).ok().and_then(|raw| serde_json::from_value(raw).ok()).ok_or_else(|| "invalid onboarding settings".to_owned())?;
                // who did it once already is only asked these again
                if self.hub.settings.borrow().returning {
                    changes = PartialPreferences {
                        roots: changes.roots,
                        default_folder: changes.default_folder,
                        model: changes.model,
                        permission_mode: changes.permission_mode,
                        isolate: changes.isolate,
                        language: changes.language,
                        default_provider: changes.default_provider,
                        codex_model: changes.codex_model,
                        gemini_model: changes.gemini_model,
                        kimi_model: changes.kimi_model,
                        opencode_model: changes.opencode_model,
                        agents: changes.agents,
                        ..PartialPreferences::default()
                    };
                }
                if self.hub.config().roots_locked {
                    changes.roots = None;
                }
                if let Some(wrong) = self.wrong_roots(changes.roots.as_deref()).first() {
                    return Err((st().files.not_folder)(wrong));
                }
                self.hub.settings.borrow_mut().update(changes, Some(true)).map_err(|error| error.to_string())?;
                let crew = self.hub.crew.borrow().list();
                self.hub.broadcast(OwnMessage::Crew { crew });
                self.preferences_changed();
            }
            M::AddAccount { name } => {
                if self.hub.claude().is_some() {
                    let added = self.center.store.borrow_mut().add(&name, None).map_err(|error| error.to_string())?;
                    self.sign_account(&added.id, LoginStep::Login).await;
                }
            }
            M::RenameAccount { id, name } => {
                if self.center.store.borrow().has(&id) {
                    self.center.store.borrow_mut().rename(&id, &name).map_err(|error| error.to_string())?;
                    self.broadcast();
                }
            }
            M::AccountColor { id, color } => {
                self.center.store.borrow_mut().set_color(&id, color).map_err(|error| error.to_string())?;
                self.broadcast();
            }
            M::AddApiAccount { name, api, key } => {
                let added = self.center.store.borrow_mut().add(&name, Some(api)).map_err(|error| error.to_string())?;
                let entry = SecretEntry { name: ACCOUNT_KEY.to_owned(), value: key, scope: None };
                self.center.account_keys.borrow().set(&added.id, &[entry]).map_err(|error| error.to_string())?;
                self.broadcast();
            }
            M::UpdateApiAccount { id, api, key } => {
                if self.center.store.borrow().api_of(&id).is_some() {
                    self.center.store.borrow_mut().set_api(&id, api).map_err(|error| error.to_string())?;
                    if let Some(key) = key {
                        let entry = SecretEntry { name: ACCOUNT_KEY.to_owned(), value: key, scope: None };
                        self.center.account_keys.borrow().set(&id, &[entry]).map_err(|error| error.to_string())?;
                    }
                    self.broadcast();
                }
            }
            M::AccountLogin { id } => {
                if self.center.store.borrow().has(&id) {
                    self.sign_account(&id, LoginStep::Login).await;
                }
            }
            M::ConfirmAccount { id } => {
                if let Some(email) = self.center.found_email(&id).filter(|_| self.center.store.borrow().has(&id)) {
                    self.center.store.borrow_mut().pin(&id, &email).map_err(|error| error.to_string())?;
                    self.resume_signed_in(&id);
                    self.broadcast();
                }
            }
            M::RemoveAccount { id } => {
                if !id.is_empty() && self.center.store.borrow().has(&id) {
                    self.sign_account(&id, LoginStep::Logout).await;
                    self.center.account_keys.borrow().drop_keys(&id, None).map_err(|error| error.to_string())?;
                    self.center.store.borrow_mut().remove(&id).map_err(|error| error.to_string())?;
                    self.center.states.borrow_mut().remove(&id);
                    if let Some(app) = self.hub.app() {
                        app.sessions.manager.account_removed(&id);
                    }
                    self.forget_tools_of(&id).await?;
                    let (default, mut order) = {
                        let settings = self.hub.settings.borrow();
                        (settings.preferences.default_account.clone(), settings.preferences.provider_fallback_order.clone())
                    };
                    if default == id {
                        self.apply_preferences(PartialPreferences { default_account: Some(String::new()), ..PartialPreferences::default() }).await?;
                    }
                    let relay = account_relay(&id);
                    let off = self.hub.settings.borrow().preferences.relays_off.clone().unwrap_or_default();
                    if off.contains(&relay) {
                        let off = off.into_iter().filter(|each| *each != relay).collect();
                        self.apply_preferences(PartialPreferences { relays_off: Some(off), ..PartialPreferences::default() }).await?;
                    }
                    if order.contains(&relay) {
                        order.retain(|each| *each != relay);
                        self.apply_preferences(PartialPreferences { provider_fallback_order: Some(order), ..PartialPreferences::default() }).await?;
                    }
                    self.broadcast();
                }
            }
            M::AgentAccountKey { cli, key } => {
                let entry = SecretEntry { name: ACCOUNT_KEY.to_owned(), value: key, scope: None };
                self.center.account_keys.borrow().set(&cli, &[entry]).map_err(|error| error.to_string())?;
                self.center.account_again(&cli).await;
            }
            M::RemoveAgentAccount { cli } => self.remove_agent_account(&cli).await?,
            M::Forges => self.detect_forges().await,
            M::CheckSetup => {
                futures_util::join!(
                    async {
                        self.refresh_claude().await;
                        self.check_main(None).await;
                    },
                    self.center.refresh_agents(),
                    self.detect_forges(),
                );
                let git = run_cli("git", &["--version".to_owned()], None).await;
                let version =
                    if git.code == 0 { git.stdout.trim().strip_prefix("git version ").unwrap_or(git.stdout.trim()).split_whitespace().next().map(str::to_owned) } else { None };
                let agents = self.agent_programs().await;
                self.hub.send(&from.page, OwnMessage::Setup { git: version, agents: Some(agents) });
            }
            M::TestNotification => {
                // to the system whatever the page and the setting: this is what makes it ask to allow them
                let words = &crate::i18n::st().notifier;
                let log = log(&self.hub);
                notify_text(self.hub.app_port.as_deref(), &self.hub.env, words.test_title, words.test_body, "", move |message| log(message));
            }
            M::UpdateClaude => self.update_claude().await,
            M::UpdateAgent { cli } => self.update_agent(cli).await,
            M::SaveAgent { agent } => {
                if self.hub.agents.borrow_mut().save(agent).map_err(|error| error.to_string())? {
                    self.agents_changed();
                }
            }
            M::RemoveAgent { id } => {
                self.hub.agents.borrow_mut().remove(&id).map_err(|error| error.to_string())?;
                self.agents_changed();
            }
            M::ResetAgent { id } => {
                self.hub.agents.borrow_mut().reset(&id).map_err(|error| error.to_string())?;
                self.agents_changed();
            }
            M::AgentRoles { cwd } => {
                // a folder no session may start in has none, the server's own among them
                let folder = resolve_allowed_directory(&cwd, &self.hub.config().roots, &self.hub.home);
                let roles = folder.map_or_else(Vec::new, |folder| roles_for(&folder, Path::new(&self.hub.home)));
                self.hub.send(&from.page, OwnMessage::AgentRoles { cwd, roles });
            }
            M::StopWorker { session_id, worker_id } => {
                if let Some(workers) = self.center.workers() {
                    workers.stop(&session_id, &worker_id);
                }
            }
            M::ClaudeLogin => self.sign_main(LoginStep::Login).await,
            M::ClaudeLogout => self.sign_main(LoginStep::Logout).await,
            M::RestartApp => {
                if matches!(&*self.hub.app_update.borrow(), Some(shared::types::AppUpdate::Ready { .. }))
                    && let Some(app_port) = &self.hub.app_port
                {
                    app_port.post(crate::keys::app_port::AppMessage::Restart);
                }
            }
            M::CheckApp => {
                if !matches!(&*self.hub.app_update.borrow(), Some(shared::types::AppUpdate::Downloading { .. } | shared::types::AppUpdate::Ready { .. }))
                    && let Some(app_port) = &self.hub.app_port
                {
                    app_port.post(crate::keys::app_port::AppMessage::Check);
                }
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn hello(&self, hello: &mut shared::types::Hello, _page: &Page) -> Vec<OwnMessage> {
        {
            let worker = self.center.worker.borrow();
            hello.worker_status = Some(worker.status.clone());
            hello.worker_details = Some(worker.details.clone());
            hello.catalog_found = Some(worker.catalog_found.clone());
        }
        hello.needs_node = Some(self.center.needs_node()).filter(|needs| !needs.is_empty());
        let mut messages = Vec::new();
        if let Some(account) = self.center.main.borrow().clone() {
            messages.push(OwnMessage::ClaudeAccount { account });
        }
        messages.push(OwnMessage::Accounts { accounts: self.center.list() });
        messages.push(OwnMessage::Forges { forges: self.forges.status() });
        // read once the page was told what is known
        if let Some(app) = self.hub.app() {
            spawn_local(async move { app.accounts.connected().await });
        }
        messages
    }

    fn secrets(&self) -> Vec<String> {
        let mut secrets = shelf_values(&self.center.key_shelf(ShelfKind::Account));
        secrets.extend(shelf_values(&self.center.key_shelf(ShelfKind::Mod)));
        secrets.extend(shelf_values(&self.center.key_shelf(ShelfKind::Trigger)));
        secrets.extend(shelf_values(&self.center.key_shelf(ShelfKind::Tool)));
        if let Some(vault) = self.vault() {
            secrets.extend(vault.values().iter().map(|value| value.expose().to_owned()));
        }
        secrets
    }
}

/// The adapter of Codex this program was shipped with, beside it; run from the sources, the one installed there.
fn shipped_codex_script(beside: Option<&Path>, sources: &Path) -> Option<PathBuf> {
    beside.and_then(codex_acp_script).or_else(|| codex_acp_script(sources))
}

/// The folders refused, said once everything else is saved.
fn left_out(wrong: &[String]) -> Result<(), String> {
    if wrong.is_empty() { Ok(()) } else { Err((st().files.folders_left_out)(&wrong.join(", "))) }
}

/// Whether a linked computer may still have this session: it alone says which are gone, so one that is away keeps all.
fn on_a_machine(machines: &[MachineKnown], id: &str) -> bool {
    let machine = machine_of(id).and_then(|of| machines.iter().find(|machine| machine.info.id == of));
    machine.is_some_and(|machine| machine.info.state != MachineState::Online || machine.sessions.iter().any(|session| session.id == id))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::StreamExt;
    use serde_json::Value;
    use shared::types::{Agent, OrEmpty, VaultScope};
    use tokio::io::{DuplexStream, duplex};
    use tokio::task::LocalSet;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::protocol::Role;

    use super::*;
    use crate::app::App;
    use crate::keys::app_port::AppPort;
    use crate::web::http::socket;
    use crate::web::security::Principal;

    async fn asker(app: &Rc<App>) -> (Asker, WebSocketStream<DuplexStream>) {
        let (near, far) = duplex(1 << 20);
        let (client, _) = socket::open(WebSocketStream::from_raw_socket(socket::Metered::new(near), Role::Server, None).await);
        let page = app.hub.join(client, &Principal::Master, false, "127.0.0.1".to_owned());
        (Asker { page, from_device: false }, WebSocketStream::from_raw_socket(far, Role::Client, None).await)
    }

    async fn next(screen: &mut WebSocketStream<DuplexStream>) -> Value {
        let answer = tokio::time::timeout(Duration::from_secs(5), screen.next()).await.expect("an answer").expect("connected").unwrap();
        let Message::Text(text) = answer else { panic!("not a text answer") };
        serde_json::from_str(&text).unwrap()
    }

    /// keeps a linked computer's session while the computer is away or still lists it
    #[test]
    fn keeps_what_a_linked_computer_may_still_have() {
        let machine = |id: &str, state: &str, sessions: &[&str]| -> MachineKnown {
            let sessions: Vec<Value> = sessions
                .iter()
                .map(|id| {
                    serde_json::json!({ "id": id, "name": "Lina", "cwd": "/w", "model": "", "activeModel": "", "permissionMode": "auto", "state": "wait", "stateSince": 1,
                        "createdAt": 1, "turns": 0, "permissions": [], "subagents": [], "command": "", "lastMessage": "", "resumable": true, "lastSeq": 0 })
                })
                .collect();
            serde_json::from_value(serde_json::json!({ "id": id, "name": "Box", "state": state, "sessions": sessions })).unwrap()
        };
        let machines = [machine("box00001", "online", &["box00001_open"]), machine("box00002", "offline", &[]), machine("box00003", "older", &[])];
        let kept = ["box00001_open", "box00001_closed", "box00002_any", "box00003_any", "gone0001_any", "local", "run:r1"].map(|id| on_a_machine(&machines, id));
        assert_eq!(kept, [true, false, true, true, false, false, false]);
    }

    /// An API account is paid per use whether or not its key can be read now: a phone without full access stays refused.
    #[tokio::test]
    async fn an_api_account_whose_key_cannot_be_read_is_still_one_on_a_key() {
        let folder = tempfile::tempdir().unwrap();
        let app = crate::app::tests::app(folder.path());
        let api = serde_json::from_value(serde_json::json!({ "provider": "custom", "url": "https://llm.invalid", "region": "", "models": { "opus": "big", "sonnet": "medium", "haiku": "small" }, "budget": 20 })).unwrap();
        let added = app.accounts.center.store.borrow_mut().add("API", Some(api)).unwrap();
        let accounts = app.accounts.claude_accounts().unwrap();
        assert!(accounts.on_key(&added.id));
        assert!(!accounts.on_key(""), "the main one signs in");
    }

    /// library agent messages change the saved library
    #[tokio::test]
    async fn library_agent_messages_change_the_library() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let (from, _screen) = asker(&app).await;
                let agent = Agent {
                    id: "own".to_owned(),
                    name: "Own".to_owned(),
                    role: "Reviewer".to_owned(),
                    prompt: "Review the change.".to_owned(),
                    model: String::new(),
                    effort: OrEmpty(None),
                    skills: Vec::new(),
                };
                let left = app.accounts.handle(ClientMessage::SaveAgent { agent }, &from).await.unwrap();
                assert!(left.is_none(), "saveAgent was not taken");
                assert!(app.hub.agents.borrow().get("own").is_some(), "the agent was not saved");
                let left = app.accounts.handle(ClientMessage::RemoveAgent { id: "own".to_owned() }, &from).await.unwrap();
                assert!(left.is_none(), "removeAgent was not taken");
                assert!(app.hub.agents.borrow().get("own").is_none(), "the agent is still there");
            })
            .await;
    }

    /// agent roles come from the allowed folder and are sent to the page
    #[tokio::test]
    async fn agent_roles_are_sent_to_the_page() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let work = folder.path().join("work");
                std::fs::create_dir_all(work.join(".claude/agents")).unwrap();
                std::fs::write(work.join(".claude/agents/reviewer.md"), "---\ndescription: Reviews code\n---\nReview.\n").unwrap();
                app.hub.settings.borrow_mut().preferences.roots = vec![work.to_string_lossy().into_owned()];
                app.hub.apply_settings();
                let (from, mut screen) = asker(&app).await;
                let left = app.accounts.handle(ClientMessage::AgentRoles { cwd: work.to_string_lossy().into_owned() }, &from).await.unwrap();
                assert!(left.is_none(), "agentRoles was not taken");
                let answer = next(&mut screen).await;
                assert_eq!(answer["t"], "agentRoles");
                assert_eq!(answer["roles"][0]["name"], "reviewer", "{answer}");
            })
            .await;
    }

    /// a folder a session may not run in has no roles, with no error, the server's own folders among them
    #[tokio::test]
    async fn a_folder_that_is_not_allowed_has_no_roles() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let own = folder.path().join("mods");
                std::fs::create_dir_all(own.join(".claude/agents")).unwrap();
                std::fs::write(own.join(".claude/agents/reviewer.md"), "---\ndescription: Reviews code\n---\nReview.\n").unwrap();
                let env = Environment::from([("OFFICE_DIR".to_owned(), folder.path().to_string_lossy().into_owned())]);
                let app = crate::app::tests::app_from(folder.path(), env, None, vec![own.clone()]);
                let (from, mut screen) = asker(&app).await;
                let gone = folder.path().join("gone");
                for cwd in [own.to_string_lossy().into_owned(), gone.to_string_lossy().into_owned(), "x".to_owned()] {
                    app.accounts.handle(ClientMessage::AgentRoles { cwd: cwd.clone() }, &from).await.expect("no error");
                    let answer = next(&mut screen).await;
                    assert_eq!(answer, serde_json::json!({ "t": "agentRoles", "cwd": cwd, "roles": [] }));
                }
            })
            .await;
    }

    /// forge status is read again and told to every page
    #[tokio::test]
    async fn forge_status_is_refreshed() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let (from, mut screen) = asker(&app).await;
                let left = app.accounts.handle(ClientMessage::Forges, &from).await.unwrap();
                assert!(left.is_none(), "forges was not taken");
                assert_eq!(next(&mut screen).await["t"], "forges");
            })
            .await;
    }

    /// an update reads the new installed version and tells the page
    #[cfg(unix)]
    #[tokio::test]
    async fn claude_update_reads_the_new_version() {
        use std::os::unix::fs::PermissionsExt;

        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let script = folder.path().join("claude");
                std::fs::write(
                    &script,
                    "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo '2.0.0 (Claude Code)'; exit 0; fi\nif [ \"$1\" = \"update\" ]; then exit 0; fi\nexit 1\n",
                )
                .unwrap();
                std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
                app.hub.set_claude(crate::claude::process::ClaudeBinary { path: script.to_string_lossy().into_owned(), version: "1.0.0".to_owned() });
                let (from, mut screen) = asker(&app).await;
                let left = app.accounts.handle(ClientMessage::UpdateClaude, &from).await.unwrap();
                assert!(left.is_none(), "updateClaude was not taken");
                assert_eq!(next(&mut screen).await["update"]["state"], "checking");
                assert_eq!(next(&mut screen).await["claude"]["version"], "2.0.0");
                let answer = next(&mut screen).await;
                assert_eq!(answer["update"]["state"], "updated", "{answer}");
                assert_eq!(answer["update"]["from"], "1.0.0", "{answer}");
                assert_eq!(answer["update"]["version"], "2.0.0", "{answer}");
            })
            .await;
    }

    /// A stand-in `claude` in `folder`: at the version its file `version` holds, signed in as `account.json` says.
    #[cfg(unix)]
    fn claude(app: &Rc<App>, folder: &Path, account: &str, status: &str) {
        use std::os::unix::fs::PermissionsExt;
        let script = folder.join("claude");
        std::fs::write(folder.join("version"), "1.0.0").unwrap();
        std::fs::write(folder.join("account.json"), account).unwrap();
        let written = folder.join("claude.sh");
        std::fs::write(
            &written,
            format!("#!/bin/sh\nhere=$(dirname \"$0\")\ncase \"$1 $2\" in\n\"--version \") echo \"$(cat \"$here/version\") (Claude Code)\";;\n\"auth status\") {status};;\n\"auth \"*) ;;\n*) exec cat >/dev/null;;\nesac\n"),
        )
        .unwrap();
        std::fs::set_permissions(&written, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(std::process::Command::new("cp").arg("-p").args([&written, &script]).status().unwrap().success());
        app.hub.set_claude(ClaudeBinary { path: script.to_string_lossy().into_owned(), version: "1.0.0".to_owned() });
    }

    #[cfg(unix)]
    const SIGNED_IN: &str = r#"{"loggedIn":true,"email":"sam@example.com","authMethod":"claude.ai"}"#;
    #[cfg(unix)]
    const ANSWERS: &str = "cat \"$here/account.json\"";

    /// The next message of one kind.
    async fn until(screen: &mut WebSocketStream<DuplexStream>, kind: &str) -> Value {
        loop {
            let answer = tokio::time::timeout(Duration::from_secs(5), screen.next()).await.expect("an answer").expect("connected").unwrap();
            // a ping of the connection among them, once the clock was moved
            let Message::Text(text) = answer else { continue };
            let message: Value = serde_json::from_str(&text).unwrap();
            if message["t"] == kind {
                return message;
            }
        }
    }

    /// An app with one open session in an allowed folder.
    #[cfg(unix)]
    async fn with_session(folder: &Path) -> (Rc<App>, String) {
        let app = crate::app::tests::app(folder);
        claude(&app, folder, SIGNED_IN, ANSWERS);
        let work = folder.join("work");
        std::fs::create_dir_all(&work).unwrap();
        app.hub.settings.borrow_mut().preferences.roots = vec![work.to_string_lossy().into_owned()];
        app.hub.apply_settings();
        let options = serde_json::from_value(serde_json::json!({ "cwd": work.to_string_lossy() })).unwrap();
        let (session, _) = app.sessions.start_session(options, Default::default()).await.expect("a session");
        (app, session.id)
    }

    fn changes(preferences: Value) -> ClientMessage {
        ClientMessage::Preferences { preferences: Box::new(serde_json::from_value(preferences).unwrap()) }
    }

    /// a sign-in made in a terminal shows when a page connects
    #[cfg(unix)]
    #[tokio::test]
    async fn a_connection_reads_the_account_again() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                claude(&app, folder.path(), SIGNED_IN, ANSWERS);
                let (from, mut screen) = asker(&app).await;
                app.greet(&from.page);
                assert_eq!(until(&mut screen, "claudeAccount").await["account"]["email"], "sam@example.com");
            })
            .await;
    }

    /// a sign-in Claude refused shows as expired and is given to no run, until the user signs in again
    #[cfg(unix)]
    #[tokio::test]
    async fn a_refused_sign_in_is_expired_until_signed_in_again() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                claude(&app, folder.path(), SIGNED_IN, ANSWERS);
                let (from, _screen) = asker(&app).await;
                let runs = app.accounts.claude_accounts().unwrap();
                let shown = || (app.accounts.list()[0].expired, runs.signed_in(""));
                app.accounts.check_main(None).await;
                assert_eq!(shown(), (false, true));
                app.sessions.manager.sign_in_refused("");
                assert_eq!(shown(), (true, false), "claude auth status still says signed in");
                app.accounts.handle(ClientMessage::ClaudeLogin, &from).await.unwrap();
                assert_eq!(shown(), (false, true));
            })
            .await;
    }

    /// a sign-in made in a terminal is seen by the check that runs while one is refused
    #[cfg(unix)]
    #[tokio::test]
    async fn a_sign_in_made_elsewhere_takes_the_sessions_up() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let until_then = |day: u8| format!(r#"{{"loggedIn":true,"email":"sam@example.com","authMethod":"claude.ai","loginExpiresAt":"2027-01-{day}T00:00:00.000Z"}}"#);
                claude(&app, folder.path(), &until_then(10), ANSWERS);
                app.accounts.check_main(None).await;
                app.sessions.manager.sign_in_refused("");
                for _ in 0..2 {
                    app.accounts.recheck_refused().await;
                    assert!(app.accounts.list()[0].expired, "the same sign-in as the one refused");
                }
                std::fs::write(folder.path().join("account.json"), until_then(20)).unwrap();
                app.accounts.recheck_refused().await;
                assert!(!app.accounts.list()[0].expired);
                app.sessions.manager.sign_in_refused("");
                for _ in 0..2 {
                    app.accounts.recheck_refused().await;
                    assert!(app.accounts.list()[0].expired, "refused again, it waits for a newer sign-in");
                }
            })
            .await;
    }

    /// A program of the test: a script that can be run.
    #[cfg(unix)]
    fn program(file: &std::path::Path, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, script).unwrap();
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// another account of Codex runs its program on a folder of its own, says how to sign in, and leaves nothing once removed
    #[cfg(unix)]
    #[tokio::test]
    async fn another_account_of_an_agent_has_a_folder_of_its_own_and_goes_with_it() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let (bin, main) = (folder.path().join("bin"), folder.path().join("codex-main"));
                program(&bin.join("codex"), "#!/bin/sh\necho 1.0.0\n");
                program(&bin.join("agy"), "#!/bin/sh\necho 1.0.0\n");
                std::fs::create_dir_all(&main).unwrap();
                std::fs::write(main.join("config.toml"), "kept").unwrap();
                let said = |path: &std::path::Path| path.to_string_lossy().into_owned();
                let set = [
                    ("OFFICE_DIR", said(folder.path())),
                    ("PATH", format!("{}:/usr/bin:/bin", said(&bin))),
                    ("CODEX_HOME", said(&main)),
                    ("OFFICE_ENV_PASSTHROUGH", "CODEX_HOME".to_owned()),
                    ("OFFICE_CHROME", "/usr/bin/false".to_owned()),
                ];
                let app = crate::app::tests::app_from(folder.path(), set.into_iter().map(|(name, value)| (name.to_owned(), value)).collect(), None, Vec::new());
                let center = app.accounts.center.clone();
                let added = serde_json::json!([
                    { "id": "acp-codex--2", "name": "Work", "on": true, "model": "" }, { "id": "acp-gemini--2", "name": "Paid", "on": true, "model": "" }
                ]);
                app.hub.settings.borrow_mut().preferences.agents = serde_json::from_value(added).unwrap();
                let codex = spec_of("codex").launch(&said(&bin.join("codex")), LaunchTools { node: Some("/bin/node"), codex_script: Some("/codex-acp.mjs") }, &center.worker_env());
                center.put_launch("codex", codex.unwrap());
                let gemini = spec_of("gemini").launch(&said(&bin.join("agy")), LaunchTools::default(), &center.worker_env());
                center.put_launch("gemini", gemini.unwrap());
                center.refresh_added_agents(false).await;
                let own = folder.path().join("agent-accounts/acp-codex--2");
                let launch = |cli: &str| AcpDeps::launch(&*center, cli);
                let work = launch("acp-codex--2").expect("it can be started");
                assert_eq!((work.env.get("CODEX_HOME"), work.args.as_slice()), (Some(&said(&own)), &["/codex-acp.mjs".to_owned()][..]));
                assert_eq!(launch("codex").unwrap().env.get("CODEX_HOME"), Some(&said(&main)), "the main account stays on its own");
                assert!(center.composed_details().get("acp-codex--2").and_then(|details| details.sign_in.clone()).is_some_and(|line| line.ends_with("' codex login")));
                assert!(launch("acp-gemini--2").is_none(), "never the main account under its name");
                let (from, _screen) = asker(&app).await;
                app.accounts.handle(ClientMessage::AgentAccountKey { cli: "acp-gemini--2".into(), key: Secret::from("made-up".to_owned()) }, &from).await.unwrap();
                assert_eq!(launch("acp-gemini--2").unwrap().env.get("GEMINI_API_KEY").map(String::as_str), Some("made-up"));
                std::fs::write(own.join("auth.json"), "made-up").unwrap();
                for cli in ["acp-codex--2", "acp-gemini--2"] {
                    app.accounts.handle(ClientMessage::RemoveAgentAccount { cli: cli.into() }, &from).await.unwrap();
                    assert!(launch(cli).is_none());
                }
                assert!(!own.exists() && app.hub.settings.borrow().preferences.agents.as_ref().is_some_and(Vec::is_empty));
                assert!(center.account_key("acp-gemini--2").expose().is_empty());
                assert_eq!(std::fs::read_to_string(main.join("config.toml")).unwrap(), "kept");
            })
            .await;
    }

    /// Codex installed and no Node: it is named, as is an added agent run by a Node that is not there, and the browser
    #[cfg(unix)]
    #[tokio::test]
    async fn without_node_those_who_need_it_are_named_and_a_recent_one_clears_them() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let bin = folder.path().join("bin");
                program(&bin.join("codex"), "#!/bin/sh\necho 1.0.0\n");
                let env =
                    [("OFFICE_DIR", folder.path().to_string_lossy().into_owned()), ("PATH", bin.to_string_lossy().into_owned()), ("OFFICE_CHROME", "/usr/bin/false".to_owned())];
                let app = crate::app::tests::app_from(folder.path(), env.into_iter().map(|(name, value)| (name.to_owned(), value)).collect(), None, Vec::new());
                let added = serde_json::json!([{ "id": "own", "name": "Own", "command": "/nowhere/bin/npx some-agent", "on": true, "model": "" }]);
                app.hub.settings.borrow_mut().preferences.agents = serde_json::from_value(added).unwrap();
                let (from, mut screen) = asker(&app).await;
                app.accounts.center.tell_workers();
                assert_eq!(until(&mut screen, "workerStatus").await["needsNode"], serde_json::json!([]), "not looked yet, and an empty list is said");
                app.accounts.center.find_built_ins().await;
                assert_eq!(app.accounts.center.needs_node(), ["codex", "own", "browser"]);
                assert!(app.accounts.lacks_node("codex") && app.accounts.lacks_node("own") && !app.accounts.lacks_node("gemini"));
                let mut hello = app.hello_of_the_server();
                app.accounts.hello(&mut hello, &from.page);
                assert_eq!(hello.needs_node.as_deref().map(<[String]>::len), Some(3));
                let node = folder.path().join(".nvm/versions/node/v22.1.0/bin");
                program(&node.join("node"), "#!/bin/sh\necho v22.1.0\n");
                program(&node.join("npx"), "#!/bin/sh\n");
                app.accounts.center.find_built_ins().await;
                assert_eq!(app.accounts.center.needs_node(), Vec::<String>::new());
                let mut hello = app.hello_of_the_server();
                app.accounts.hello(&mut hello, &from.page);
                assert_eq!(hello.needs_node, None);
            })
            .await;
    }

    /// Node 18 starts Codex, but the browser's Playwright server quits on it
    #[cfg(unix)]
    #[tokio::test]
    async fn with_node_18_only_the_browser_is_named_and_codex_is_not() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let bin = folder.path().join("bin");
                program(&bin.join("codex"), "#!/bin/sh\necho 1.0.0\n");
                program(&bin.join("node"), "#!/bin/sh\necho v18.20.8\n");
                program(&bin.join("npx"), "#!/bin/sh\n");
                let env =
                    [("OFFICE_DIR", folder.path().to_string_lossy().into_owned()), ("PATH", bin.to_string_lossy().into_owned()), ("OFFICE_CHROME", "/usr/bin/false".to_owned())];
                let app = crate::app::tests::app_from(folder.path(), env.into_iter().map(|(name, value)| (name.to_owned(), value)).collect(), None, Vec::new());
                app.accounts.center.find_built_ins().await;
                assert_eq!(app.accounts.center.needs_node(), ["browser"]);
            })
            .await;
    }

    /// checking the setup tells the main account
    #[cfg(unix)]
    #[tokio::test]
    async fn check_setup_tells_the_main_account() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                claude(&app, folder.path(), r#"{"loggedIn":false}"#, ANSWERS);
                let (from, mut screen) = asker(&app).await;
                app.accounts.handle(ClientMessage::CheckSetup, &from).await.unwrap();
                assert_eq!(until(&mut screen, "claudeAccount").await["account"]["loggedIn"], false);
            })
            .await;
    }

    /// the Claude Code installed is read again every ten minutes
    #[cfg(unix)]
    #[tokio::test]
    async fn the_claude_version_is_read_again_by_itself() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                claude(&app, folder.path(), SIGNED_IN, ANSWERS);
                let (_from, mut screen) = asker(&app).await;
                app.accounts.listening();
                tokio::task::yield_now().await;
                std::fs::write(folder.path().join("version"), "2.0.0").unwrap();
                tokio::time::pause();
                tokio::time::advance(Duration::from_secs(10 * 60)).await;
                tokio::time::resume();
                assert_eq!(until(&mut screen, "claude").await["claude"]["version"], "2.0.0");
            })
            .await;
    }

    /// the server starts whether or not a program it asks ever answers
    #[cfg(unix)]
    #[tokio::test]
    async fn the_start_waits_for_no_account() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                claude(&app, folder.path(), SIGNED_IN, "exec sleep 20");
                tokio::time::timeout(Duration::from_secs(3), app.accounts.start()).await.expect("the start waits for claude").unwrap();
            })
            .await;
    }

    /// an added agent that never answers does not hold the start
    #[cfg(unix)]
    #[tokio::test]
    async fn the_start_waits_for_no_agent() {
        use std::os::unix::fs::PermissionsExt;
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let script = folder.path().join("agent");
                std::fs::write(&script, "#!/bin/sh\nexec sleep 20\n").unwrap();
                std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
                let added = serde_json::json!([{ "id": "slow", "name": "Slow", "command": script.to_string_lossy(), "on": true, "model": "" }]);
                app.hub.settings.borrow_mut().preferences.agents = serde_json::from_value(added).unwrap();
                tokio::time::timeout(Duration::from_secs(3), app.accounts.loaded()).await.expect("the start waits for the agent");
                assert_eq!(app.accounts.agents_found(), ["slow"]);
            })
            .await;
    }

    /// a session filed in a section by hand is left there by the rules
    #[cfg(unix)]
    #[tokio::test]
    async fn a_session_filed_by_hand_is_remembered() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let (app, id) = with_session(folder.path()).await;
                let (from, _screen) = asker(&app).await;
                let placed = serde_json::json!({ id.clone(): "mine" });
                app.accounts.handle(changes(serde_json::json!({ "listSections": { "sections": [{ "id": "mine", "name": "Mine" }], "placed": placed } })), &from).await.unwrap();
                let session = app.sessions.manager.list().into_iter().find(|session| session.id == id).unwrap();
                assert!(session.manual.is_some_and(|manual| manual.section), "the rules may still move it");
            })
            .await;
    }

    /// a renamed tag changes on the sessions, the saved tags and the sections named after it
    #[cfg(unix)]
    #[tokio::test]
    async fn a_tag_is_renamed_everywhere() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let (app, id) = with_session(folder.path()).await;
                let (from, _screen) = asker(&app).await;
                app.sessions.manager.set_tags(&id, &["old".to_owned()], true).unwrap();
                let saved = serde_json::json!({
                    "savedTags": [{ "name": "old", "hint": "" }],
                    "sectionsByTag": true,
                    "listSections": { "sections": [{ "id": "s", "name": "old" }], "placed": {} },
                });
                app.accounts.handle(changes(saved), &from).await.unwrap();
                let left = app.accounts.handle(ClientMessage::RenameTag { from: "old".to_owned(), to: "new".to_owned() }, &from).await.unwrap();
                assert!(left.is_none(), "renameTag was not taken");
                let session = app.sessions.manager.list().into_iter().find(|session| session.id == id).unwrap();
                assert_eq!(session.tags, Some(vec!["new".to_owned()]));
                let preferences = app.hub.settings.borrow().preferences.clone();
                assert_eq!(preferences.saved_tags[0].name, "new");
                assert_eq!(preferences.list_sections.unwrap().sections[0].name, "new");
            })
            .await;
    }

    /// the folder chosen for the worktrees is one the sessions may run in, until another is chosen
    #[tokio::test]
    async fn the_worktrees_folder_is_a_root_of_its_own() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let chosen = folder.path().join("trees");
                let own = app.hub.config().own_roots.len();
                let change = |folder: String| PartialPreferences { worktrees_folder: Some(folder), ..PartialPreferences::default() };
                app.accounts.apply_preferences(change(chosen.to_string_lossy().into_owned())).await.unwrap();
                let roots = app.hub.config().own_roots.clone();
                assert_eq!(roots.last(), Some(&crate::files::guard::paths::real_path(&chosen).unwrap()));
                app.accounts.apply_preferences(change(String::new())).await.unwrap();
                assert_eq!(app.hub.config().own_roots.len(), own);
            })
            .await;
    }

    /// a folder chosen has to be there, one saved before may have been unplugged since
    #[tokio::test]
    async fn a_folder_that_is_not_there_is_not_taken_for_a_root() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let (from, mut screen) = asker(&app).await;
                let path = |name: &str| folder.path().join(name).to_string_lossy().into_owned();
                let onboard = |roots: Vec<String>| {
                    let mut preferences = app.hub.settings.borrow().preferences.clone();
                    preferences.roots = roots;
                    ClientMessage::Onboard { preferences: Box::new(preferences) }
                };
                let saved = || std::fs::read_to_string(app.hub.config().data_dir.join("settings.json")).ok();
                std::fs::write(path("file"), "").unwrap();
                let before = (saved(), app.hub.settings.borrow().preferences.roots.clone());
                for wrong in [path("missing"), path("file")] {
                    let why = app.accounts.handle(onboard(vec![wrong.clone()]), &from).await.expect_err("refused");
                    assert!(why.contains(&wrong), "{why}");
                    let why = app.accounts.handle(changes(serde_json::json!({ "roots": [wrong.clone()] })), &from).await.expect_err("refused");
                    assert!(why.contains(&wrong), "{why}");
                }
                assert_eq!((saved(), app.hub.settings.borrow().preferences.roots.clone()), before);
                assert!(!app.hub.settings.borrow().onboarded);
                // a screen that shows the refused folder is told what is kept
                app.accounts.handle(changes(serde_json::json!({ "roots": [path("missing")] })), &from).await.expect_err("refused");
                let told = loop {
                    let message = next(&mut screen).await;
                    if message["t"] == "preferences" {
                        break message;
                    }
                };
                assert_eq!(told["preferences"]["roots"], serde_json::json!(before.1));
                // saved while it was there, then gone
                std::fs::create_dir(path("unplugged")).unwrap();
                std::fs::create_dir(path("new")).unwrap();
                app.accounts.handle(onboard(vec![path("unplugged")]), &from).await.unwrap();
                std::fs::remove_dir(path("unplugged")).unwrap();
                app.accounts.handle(changes(serde_json::json!({ "roots": [path("unplugged"), path("new")] })), &from).await.unwrap();
                assert_eq!(app.hub.settings.borrow().preferences.roots, [path("unplugged"), path("new")]);
            })
            .await;
    }

    /// what is saved in the same moment as a folder refused is kept, and so are the folders that are there
    #[cfg(unix)]
    #[tokio::test]
    async fn a_refused_folder_takes_nothing_else_with_it() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let (app, id) = with_session(folder.path()).await;
                let (from, mut screen) = asker(&app).await;
                let path = |name: &str| std::fs::canonicalize(folder.path()).unwrap().join(name).to_string_lossy().into_owned();
                std::fs::create_dir(path("good")).unwrap();
                let (good, gone, never) = (path("good"), path("gone"), path("never"));
                let before = app.hub.settings.borrow().preferences.clone();
                let change = serde_json::json!({
                    "roots": [gone, good, never], "defaultFolder": gone, "agentNote": "kept",
                    "listSections": { "sections": [{ "id": "mine", "name": "Mine" }], "placed": { id.clone(): "mine" } },
                });
                let why = app.accounts.handle(changes(change), &from).await.expect_err("refused");
                assert!(why.contains(&gone) && why.contains(&never) && !why.contains(&good), "{why}");
                let now = app.hub.settings.borrow().preferences.clone();
                assert_eq!((now.agent_note.as_str(), &now.roots), ("kept", &vec![good.clone()]));
                assert_eq!(now.default_folder, before.default_folder);
                assert_eq!(until(&mut screen, "preferences").await["preferences"]["roots"], serde_json::json!([good]));
                let session = app.sessions.manager.list().into_iter().find(|session| session.id == id).unwrap();
                assert!(session.manual.is_some_and(|manual| manual.section), "what was filed by hand was forgotten");
                // no folder left: those there were stay
                app.accounts.handle(changes(serde_json::json!({ "roots": [gone], "agentNote": "again" })), &from).await.expect_err("refused");
                let now = app.hub.settings.borrow().preferences.clone();
                assert_eq!((now.agent_note.as_str(), now.roots), ("again", vec![good]));
            })
            .await;
    }

    /// onboarding again changes what it asks and nothing else
    #[tokio::test]
    async fn a_second_onboarding_keeps_the_rest() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let (from, mut screen) = asker(&app).await;
                app.hub.settings.borrow_mut().returning = true;
                app.hub.settings.borrow_mut().preferences.favorite_notes = vec!["plan.md".to_owned()];
                let mut preferences = app.hub.settings.borrow().preferences.clone();
                preferences.favorite_notes.clear();
                preferences.default_folder = "/work/app".to_owned();
                app.accounts.handle(ClientMessage::Onboard { preferences: Box::new(preferences) }, &from).await.unwrap();
                assert_eq!(app.hub.settings.borrow().preferences.favorite_notes, ["plan.md"]);
                assert_eq!(app.hub.settings.borrow().preferences.default_folder, "/work/app");
                assert!(until(&mut screen, "crew").await["crew"].is_array());
            })
            .await;
    }

    /// an account removed leaves the order sessions fall back on
    #[cfg(unix)]
    #[tokio::test]
    async fn a_removed_account_leaves_the_fallback_order() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                claude(&app, folder.path(), SIGNED_IN, ANSWERS);
                let (from, _screen) = asker(&app).await;
                let id = app.accounts.center.store.borrow_mut().add("Work", None).unwrap().id;
                app.hub.settings.borrow_mut().preferences.provider_fallback_order = vec![shared::accounts::providers::account_relay(&id)];
                app.hub.settings.borrow_mut().preferences.hidden_servers = Some([(id.clone(), vec!["linear".to_owned()])].into_iter().collect());
                app.hub.settings.borrow_mut().preferences.tool_uses = Some([(id.clone(), [("linear".to_owned(), "off".to_owned())].into_iter().collect())].into_iter().collect());
                app.accounts.handle(ClientMessage::RemoveAccount { id }, &from).await.unwrap();
                assert!(app.hub.settings.borrow().preferences.provider_fallback_order.is_empty());
                assert_eq!(app.hub.settings.borrow().preferences.hidden_servers.as_ref().map(|hidden| hidden.is_empty()), Some(true));
                assert_eq!(app.hub.settings.borrow().preferences.tool_uses.as_ref().map(|uses| uses.is_empty()), Some(true));
            })
            .await;
    }

    /// what a tool's sign-in holds never reaches a log
    #[tokio::test]
    async fn knows_the_tokens_of_the_tools_as_secrets() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let entry = shared::types::SecretEntry { name: "ACCESS_TOKEN".to_owned(), value: Secret::from("tok-123456".to_owned()), scope: None };
                app.accounts.key_shelf(ShelfKind::Tool).set("0123456789abcdef", &[entry]).unwrap();
                assert!(app.accounts.secrets().contains(&"tok-123456".to_owned()));
            })
            .await;
    }

    /// "Open the page again" starts the sign-in over, for the main account as for an added one: the page of the one before
    /// may have been closed
    #[cfg(unix)]
    #[tokio::test]
    async fn a_sign_in_asked_again_starts_over() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                claude(&app, folder.path(), SIGNED_IN, ANSWERS);
                // the first one of each round waits for a browser that never comes back; it says it opened last, as it is
                // stopped from then on
                let script = folder.path().join("claude");
                let waits = "\"auth login\") [ -e \"$here/once\" ]; again=$?; touch \"$here/once\"; echo $$ >> \"$here/opened\"; [ $again = 0 ] || exec sleep 30;;\n\"auth \"*) ;;";
                std::fs::write(&script, std::fs::read_to_string(&script).unwrap().replace("\"auth \"*) ;;", waits)).unwrap();
                let (from, _screen) = asker(&app).await;
                let from = Rc::new(from);
                let added = app.accounts.center.store.borrow_mut().add("Work", None).unwrap().id;
                let opened = || std::fs::read_to_string(folder.path().join("opened")).unwrap_or_default().lines().map(str::to_owned).collect::<Vec<_>>();
                for message in [ClientMessage::ClaudeLogin, ClientMessage::AccountLogin { id: added.clone() }] {
                    let _ = std::fs::remove_file(folder.path().join("once"));
                    let before = opened().len();
                    let first = tokio::task::spawn_local({
                        let (app, from, message) = (app.clone(), from.clone(), message.clone());
                        async move { app.accounts.handle(message, &from).await }
                    });
                    while opened().len() == before {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                    let again = async { tokio::join!(app.accounts.handle(message, &from), first) };
                    let (second, first) = tokio::time::timeout(Duration::from_secs(10), again).await.expect("the sign-in starts over");
                    second.unwrap();
                    first.unwrap().unwrap();
                    assert_eq!(opened().len(), before + 2);
                    // the one before is gone
                    let pid: i32 = opened()[before].parse().unwrap();
                    for _ in 0..200 {
                        // SAFETY: signal 0 only asks whether there is such a process
                        if unsafe { libc::kill(pid, 0) } != 0 {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                    // SAFETY: as above
                    assert_ne!(unsafe { libc::kill(pid, 0) }, 0, "the first sign-in still runs");
                }
                assert_eq!(app.accounts.center.state_of("").busy, None);
                assert_eq!(app.accounts.center.state_of(&added).busy, None);
            })
            .await;
    }

    /// "Allow notifications" sends one to the system, which is what makes it ask: a page in front shows no toast in its
    /// place, and the setting that is not yet on does not keep it
    #[tokio::test]
    async fn a_test_notification_reaches_the_system() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let env = Environment::from([("OFFICE_DIR".to_owned(), folder.path().to_string_lossy().into_owned())]);
                let (written, writer) = std::io::pipe().unwrap();
                let app = crate::app::tests::app_from(folder.path(), env, Some(AppPort::new(std::io::empty(), writer).0), Vec::new());
                assert!(!app.hub.settings.borrow().notifications());
                let (from, _screen) = asker(&app).await;
                app.accounts.handle(ClientMessage::TestNotification, &from).await.unwrap();
                let read =
                    tokio::task::spawn_blocking(move || std::io::BufRead::lines(std::io::BufReader::new(written)).map_while(Result::ok).find(|line| line.contains("\"notify\"")));
                let line = tokio::time::timeout(Duration::from_secs(5), read).await.expect("a notification").unwrap().unwrap();
                assert!(line.contains(crate::i18n::st().notifier.test_title), "{line}");
            })
            .await;
    }

    /// the agents stay in the order they were found in: the autopilot's reviewer is the first of them that is ready
    #[tokio::test]
    async fn the_agents_keep_the_order_they_were_found_in() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let names: Vec<String> = (1..=12).map(|at| format!("agent-{at}")).collect();
                for name in &names {
                    let launch = AgentLaunch { file: "nothing".to_owned(), args: Vec::new(), env: Environment::new(), masked: Vec::new() };
                    app.accounts.center.put_launch(name, launch);
                }
                assert_eq!(app.accounts.center.found_clis(), names);
            })
            .await;
    }

    /// an account that cannot be prepared says why, and is not left signing in for good
    #[cfg(unix)]
    #[tokio::test]
    async fn an_account_that_cannot_be_prepared_is_not_left_busy() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                claude(&app, folder.path(), SIGNED_IN, ANSWERS);
                let (from, _screen) = asker(&app).await;
                let added = app.accounts.center.store.borrow_mut().add("Work", None).unwrap();
                let own = app.accounts.center.env(&added.id).unwrap()["CLAUDE_CONFIG_DIR"].clone();
                std::fs::remove_dir_all(&own).unwrap();
                std::fs::write(&own, "in the way").unwrap();
                app.accounts.handle(ClientMessage::AccountLogin { id: added.id.clone() }, &from).await.unwrap();
                let account = app.accounts.center.states.borrow()[&added.id].clone();
                assert_eq!(account.busy, None);
                assert!(account.failed.is_some(), "nothing says why");
            })
            .await;
    }

    /// a session that is gone leaves the sections; a pipeline run stays where it was filed
    #[tokio::test]
    async fn a_forgotten_session_leaves_the_sections() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let sections = serde_json::json!({ "sections": [{ "id": "s", "name": "Mine" }], "placed": { "gone": "s", "run:r1": "s" } });
                app.hub.settings.borrow_mut().preferences.list_sections = serde_json::from_value(sections).unwrap();
                app.accounts.session_forgotten("gone");
                tokio::task::yield_now().await;
                let placed = app.hub.settings.borrow().preferences.list_sections.clone().unwrap().placed;
                assert_eq!(placed.iter().map(|(key, _)| key.to_owned()).collect::<Vec<String>>(), ["run:r1"]);
            })
            .await;
    }

    /// a key added to the vault is named beside the data, and the pages hear of the mods again
    #[tokio::test]
    async fn a_key_of_the_vault_is_named_and_told() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let home = folder.path().to_string_lossy().into_owned();
                let vault = folder.path().join("outside/vault.json").to_string_lossy().into_owned();
                let env = Environment::from([
                    ("OFFICE_DIR".to_owned(), home.clone()),
                    ("OPEN_SPACE_VAULT".to_owned(), vault),
                    ("OPEN_SPACE_VAULT_STORAGE".to_owned(), "keychain".to_owned()),
                ]);
                let app = crate::app::tests::app_from(folder.path(), env, Some(AppPort::new(std::io::empty(), std::io::sink()).0), Vec::new());
                app.accounts.start().await.unwrap();
                app.mods.start().await.unwrap();
                let owners = folder.path().join("vault-keys.json");
                assert!(owners.exists(), "the names are not written at the start");
                let (_from, mut screen) = asker(&app).await;
                app.accounts.vault().unwrap().set("API_KEY", VaultScope::Mod { id: "hello".to_owned() }, &Secret::from("made-up".to_owned()));
                assert!(until(&mut screen, "mods").await["mods"].is_array());
                assert!(std::fs::read_to_string(&owners).unwrap().contains("API_KEY"), "the key is not named");
                app.mods.shutdown().await;
            })
            .await;
    }

    #[test]
    fn takes_the_adapter_shipped_beside_the_program_before_the_one_of_the_sources() {
        let (beside, sources) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let installed = sources.path().join("node_modules/@agentclientprotocol/codex-acp/dist/index.js");
        std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
        std::fs::write(&installed, "").unwrap();
        // the program run from the sources has nothing beside it
        assert_eq!(super::shipped_codex_script(Some(beside.path()), sources.path()), Some(installed));
        // a shipped program may run where the folder it was built in exists too
        let shipped = beside.path().join("codex-acp.mjs");
        std::fs::write(&shipped, "").unwrap();
        assert_eq!(super::shipped_codex_script(Some(beside.path()), sources.path()), Some(shipped));
    }

    /// what connections ask for is read once at a time, and not again right after
    #[tokio::test(start_paused = true)]
    async fn a_check_is_not_run_again_at_once() {
        let check = Check::new(CONNECTION_CHECK);
        let runs = Cell::new(0);
        let count = async || runs.set(runs.get() + 1);
        check.run(count()).await;
        check.run(count()).await;
        assert_eq!(runs.get(), 1);
        tokio::time::advance(CONNECTION_CHECK).await;
        check.run(count()).await;
        assert_eq!(runs.get(), 2);
    }
}
