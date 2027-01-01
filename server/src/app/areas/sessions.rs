//! Sessions.

use shared::types::{GeneratedPicture, GitRemote, PostPage, ResultInfo};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use shared::lists::app_preferences::wants_news;
use shared::lists::list_sections::section_tags;
use shared::lists::session_names::display_name;
use shared::lists::tags::is_saved_tag;
use shared::types::{
    AccountsBrowser, AddedAgent, AgentTurn, AttentionKind, Background, ClaudeSettings, ClientMessage, Hello, LimitQuestion, Num, OwnMessage, Provider, Relay, ResultCheck,
    SavedTag, SendWhen, SentFile, ServerMessage, SessionInfo, SessionOptions, SpawnedPolicy, ToastKind, WorkerCli,
};
use tokio::task::spawn_local;
use tokio::time::sleep;

use super::{Area, Asker};
use crate::app::App;
use crate::app::hub::{Hub, Page};
use crate::automation::triggers::run_first_message;
use crate::base::config::Config;
use crate::base::environment::{Environment, build_claude_environment};
use crate::base::launched::Before;
use crate::base::text;
use crate::claude::asides::{AsideRunner, ResultWriter, Tagger, Titler, Writer, create_result_writer, create_tagger, create_titler};
use crate::claude::process::{CatalogProbe, ProcessFactory, Ways};
use crate::claude::stream::normalizer::SentPath;
use crate::claude::stream::result_card::{ResultRefusal, ResultRequest};
use crate::devices::linked::device_scope::{device_may_switch, device_session};
use crate::files::guard::attachments::{SHOWN_EXTENSIONS, attachments_folder};
use crate::files::guard::hidden::{hidden_paths, is_hidden_path};
use crate::files::guard::paths::resolve_inside;
use crate::files::guard::uploads::uploads_folder;
use crate::git::changes::pull_requests::Asked;
use crate::git::changes::starts::StartItems;
use crate::git::worktrees::starts::PullStart;
use crate::i18n::st;
use crate::keys::secrets::{KeyConsent, SecretStore};
use crate::scripts::shell::{Shell, ShellRunner};
use crate::sessions::activity::USE_MAC_APPS_TOOL;
use crate::sessions::manager::WorktreeChoices;
use crate::sessions::manager::{AcpFactory, BrowserLaunch, ClaudeAccounts, ManagerDeps, PipelineRun, Refused, RewindPreview, SessionManager, Started};
use crate::sessions::session::TurnEnd;
use crate::tools::catalog::NamedTool;
use shared::types::PermissionDecision;

const COMPACT_EVERY: Duration = Duration::from_secs(60);
/// Why a result card is not shown.
#[derive(Debug, PartialEq)]
pub enum NotShown {
    Gone(String),
    Refused(ResultRefusal),
    /// the files of its items the session may not send
    Missing(Vec<String>),
}

/// What a page describing a pipeline, an automation or a dashboard lets the session that makes it in the background use without
/// asking.
fn background_tools(made: &Background) -> &'static [&'static str] {
    match made {
        Background::Pipeline => &["list_pipelines", "update_pipeline", "create_pipeline", "list_agents", "create_agent"],
        Background::Automation => &["list_triggers", "create_trigger", "list_pipelines"],
        Background::Dashboard => &["list_mods", "install_mod", "create_mod", "list_dashboards", "save_dashboard"],
        Background::Other(_) => &[],
    }
}

/// What works when nobody says which: the user's own choice, else an agent that is ready.
pub fn usual_agent(hub: &Hub, app: &App) -> Provider {
    let settings = hub.settings.borrow();
    let preferences = &settings.preferences;
    shared::accounts::providers::new_session_provider(
        preferences.default_provider.as_deref(),
        preferences.agents.as_deref().unwrap_or_default(),
        &preferences.provider_fallback_order,
        &app.accounts.agents_ready(),
        hub.claude().is_some(),
    )
}

/// What writes of a session, its title, its tag, its headline or the words of its commits: its own agent, Haiku when it is
/// Claude. Never another one: what was said to one is not sent to the next.
pub fn writer(hub: &Hub, app: &App, agent: &str) -> Option<Writer> {
    if agent == "claude" { hub.claude().map(|claude| claude.writer.clone()) } else { app.accounts.writer(agent) }
}

pub struct Sessions {
    hub: Rc<Hub>,
    pub manager: Rc<SessionManager>,
    /// by page: the search of past conversations it waits for, called off once nobody does
    searches: RefCell<HashMap<u64, Arc<AtomicBool>>>,
}

impl Sessions {
    /// The show_result tool: each file must be one the session may send (of an allowed folder, its own, what the user sent or
    /// a temporary one), never one Snowkite keeps to itself.
    pub async fn show_result(&self, session_id: &str, request: ResultRequest) -> Result<Vec<ResultCheck>, NotShown> {
        let session = self.manager.session(session_id).map_err(NotShown::Gone)?;
        let config = self.hub.config();
        let mut allowed = config.roots.clone();
        allowed.extend([
            PathBuf::from(session.snapshot().cwd),
            attachments_folder(&config.data_dir),
            uploads_folder(&config.data_dir),
            std::env::temp_dir(),
            PathBuf::from("/tmp"),
        ]);
        let mut hidden = hidden_paths(&config.data_dir);
        hidden.extend(self.hub.app().map(|app| app.mcp.hidden_files()).unwrap_or_default());
        let (mut files, mut missing) = (Vec::new(), Vec::new());
        for item in &request.items {
            let found = Path::new(&item.path).is_absolute().then(|| allowed.iter().find_map(|root| resolve_inside(root, &item.path))).flatten();
            let told = found.filter(|found| !is_hidden_path(found, &hidden)).and_then(|found| Some((found.metadata().ok().filter(std::fs::Metadata::is_file)?.len(), found)));
            match told {
                Some((size, found)) => {
                    let extension = found.extension().map(|extension| extension.to_string_lossy().to_lowercase().replace("jpeg", "jpg")).unwrap_or_default();
                    let image = SHOWN_EXTENSIONS.contains(&extension.as_str());
                    files.push(SentPath { path: found.to_string_lossy().into_owned(), size: size as f64, image });
                }
                None => missing.push(item.path.clone()),
            }
        }
        if !missing.is_empty() {
            return Err(NotShown::Missing(missing));
        }
        session.show_result(request, files).await.map_err(NotShown::Refused)
    }

    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone(), manager: SessionManager::new(Rc::new(Deps { hub: hub.clone() })), searches: RefCell::default() }
    }

    /// Opens a session as a page, a trigger, a pipeline or another session asks. With it, the name that was asked for when
    /// it was taken: a second run of the same trigger gets a number, "Chiffres 2".
    pub async fn start_session(&self, mut options: SessionOptions, started: Started) -> Result<(SessionInfo, Option<String>), Refused> {
        let asked = options.name.as_deref().map(text::trim).filter(|name| !name.is_empty()).map(str::to_owned);
        let name = asked.as_deref().map(|asked| self.manager.free_name(asked, ""));
        // a trigger's run: its identity gives the trigger's name (one system prompt for all its runs), its first message
        // its own
        if let (Some(_), Some(name), Some(text)) = (&started.trigger, &name, options.text.as_deref().filter(|text| !text.is_empty())) {
            options.text = Some(run_first_message(name, text));
        }
        options.name = name.clone();
        let session = self.manager.create(options, started).await?;
        let taken = asked.filter(|asked| name.as_ref() != Some(asked));
        Ok((session, taken))
    }

    /// A page asks for a new session.
    async fn create(&self, options: SessionOptions, from: &Asker) -> Result<(), String> {
        let Some(app) = self.hub.app() else { return Ok(()) };
        let background = options.background.clone();
        let mut options = match from.from_phone() {
            true => {
                let accounts = app.accounts.claude_accounts();
                device_session(options, |account| accounts.as_ref().is_some_and(|accounts| accounts.on_key(account)), self.hub.claude().is_some())
                    .ok_or_else(|| st().devices.forbidden.to_owned())?
            }
            false => options,
        };
        if options.provider.is_none() {
            options.provider = Some(usual_agent(&self.hub, &app));
        }
        // an agent of the library gives its name to a session that has none
        let agent = options.agent.take().and_then(|id| self.hub.agents.borrow().get(&id));
        if let Some(agent) = agent {
            options.name = options.name.filter(|name| !name.is_empty()).or(Some(agent.agent.name));
            options.agent = Some(agent.agent.id);
        }
        let started = match background {
            Some(made) => Started {
                afterwards: Some(SpawnedPolicy::Hide),
                allowed_tools: match from.from_device {
                    true => Vec::new(),
                    false => background_tools(&made).iter().map(|tool| format!("mcp__{}__{tool}", shared::automation::triggers::MCP_SERVER_NAME)).collect(),
                },
                ..Started::default()
            },
            None => Started::default(),
        };
        match self.start_session(options, started).await {
            Ok((session, Some(taken))) => {
                let text = (st().server.name_taken)(&taken, &session.name);
                self.hub.send(&from.page, OwnMessage::Toast { kind: ToastKind::Info, text, r#ref: None, back: None });
                Ok(())
            }
            Ok(_) => Ok(()),
            // the page asks the user, then asks again with their answer (SessionOptions.trust)
            Err(Refused::TrustNeeded { cwd, code }) => {
                self.hub.send(&from.page, OwnMessage::TrustNeeded { cwd, code });
                Ok(())
            }
            Err(Refused::Said(why)) => Err(why),
        }
    }

    /// The past conversations of a folder. A page asking again, or leaving, calls off the search under way.
    async fn conversations(&self, cwd: String, query: Option<String>, everywhere: bool, page: &Page) {
        let called_off = Arc::new(AtomicBool::new(false));
        if let Some(before) = self.searches.borrow_mut().insert(page.id, called_off.clone()) {
            before.store(true, Ordering::Relaxed);
        }
        let found = self.manager.conversations(&cwd, query.as_deref(), everywhere, called_off.clone()).await;
        if called_off.load(Ordering::Relaxed) {
            return;
        }
        self.searches.borrow_mut().remove(&page.id);
        // the list comes even when it cannot be read: who asked waits for it
        let conversations = found.unwrap_or_else(|text| {
            self.hub.send(page, OwnMessage::Toast { kind: ToastKind::Error, text, r#ref: None, back: None });
            Vec::new()
        });
        self.hub.send(page, OwnMessage::Conversations { cwd, query: query.filter(|query| !query.is_empty()), everywhere, conversations });
    }
}

impl Area for Sessions {
    async fn start(&self) -> io::Result<()> {
        self.manager.init().await?;
        // the conversations left alone long enough are compacted, one at a time (Preferences.idleCompact)
        let (manager, hub) = (Rc::downgrade(&self.manager), self.hub.clone());
        spawn_local(async move {
            loop {
                sleep(COMPACT_EVERY).await;
                let Some(manager) = manager.upgrade().filter(|_| !hub.stopping()) else { return };
                let minutes = hub.settings.borrow().preferences.idle_compact.0;
                manager.compact_idle(minutes);
            }
        });
        Ok(())
    }

    fn listening(&self) {
        self.manager.resume_cut();
    }

    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        use ClientMessage as M;
        let manager = &self.manager;
        let reply = |message| self.hub.send(&from.page, message);
        match message {
            M::Create { options, .. } => self.create(*options, from).await?,
            M::Send { session_id, text, images, files, when } => {
                manager.take_over(&session_id);
                let (images, files) = (images.unwrap_or_default(), files.unwrap_or_default());
                match when {
                    Some(SendWhen::Steer) => manager.steer(&session_id, &text, images, files)?,
                    Some(SendWhen::Cut) => manager.cut_in(&session_id, &text, images, files)?,
                    _ => manager.send_typed(&session_id, &text, images, files)?,
                }
            }
            M::Answer { session_id, request_id, decision, reason } => {
                // the yes to the Mac's apps counts only when clicked at this computer
                let at_the_mac = from.page.is_master() && decision == PermissionDecision::Allow;
                let asks_mac_apps = at_the_mac
                    && manager
                        .list()
                        .iter()
                        .any(|session| session.id == session_id && session.permissions.iter().any(|each| each.request_id == request_id && each.tool == USE_MAC_APPS_TOOL));
                if asks_mac_apps && let Some(app) = self.hub.app() {
                    app.computer.agreed_here(&session_id);
                }
                manager.answer_because(&session_id, &request_id, &decision, reason)?;
            }
            M::Reply { session_id, request_id, answers } => {
                let answers = serde_json::to_value(&answers).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
                manager.reply(&session_id, &request_id, &answers)?;
            }
            M::Secrets { session_id, request_id, entries, stored, always } => {
                let consent = KeyConsent { stored: stored.unwrap_or_default(), always };
                manager.give_secrets(&session_id, request_id.as_deref(), &entries, &consent)?;
            }
            M::ForgetSecrets { session_id, names } => manager.forget_secrets(&session_id, names.as_deref())?,
            M::Interrupt { session_id } => manager.interrupt(&session_id)?,
            M::ForgetAllowed { session_id, rule } => manager.forget_allowed(&session_id, &rule)?,
            M::Unqueue { session_id, queue_id } => manager.unqueue(&session_id, &queue_id)?,
            M::SendNow { session_id } => manager.send_now(&session_id)?,
            M::ResumeNow { session_id } => manager.resume_now(&session_id)?,
            M::LimitAnswer { question_id, choice, sessions } => {
                manager.limit_answer(&question_id, &choice, sessions.as_deref());
            }
            M::SwitchProvider { session_id, to } => {
                let session = || manager.list().into_iter().find(|session| session.id == session_id);
                if from.from_phone() && !device_may_switch(to.as_str(), session().as_ref()) {
                    return Err(st().devices.forbidden.to_owned());
                }
                manager.switch_by_hand(&session_id, to.as_str())?;
            }
            M::SessionAccount { session_id, account } => {
                manager.set_account(&session_id, &account, false)?;
            }
            M::Aside { session_id, question, follow } => manager.aside(&session_id, &question, follow == Some(true))?,
            M::AsideClose { session_id } => manager.close_aside(&session_id),
            M::Conversations { cwd, query, everywhere, .. } => self.conversations(cwd, query, everywhere, &from.page).await,
            M::Close { session_id } => manager.close(&session_id).await?,
            M::Rest { session_id } => {
                manager.rest(&session_id).await?;
                if let Some(app) = self.hub.app() {
                    app.computer.rested(&session_id);
                    app.browser.rested(&session_id);
                }
            }
            M::Wake { session_id } => manager.call_back(&session_id)?,
            M::Forget { session_id, branch } => {
                manager.forget(&session_id, branch).await?;
                if let Some(app) = self.hub.app() {
                    app.browser.forgotten(&session_id).await;
                    app.branches.forgotten(&session_id);
                }
            }
            M::Tune { session_id, change } => manager.tune(&session_id, change).await?,
            M::Rename { session_id, name } => manager.rename(&session_id, &name)?,
            M::Tags { session_id, tags } => manager.set_tags(&session_id, &tags, true)?,
            M::Memory { project } => reply(manager.memory(project.as_deref())),
            M::MemoryNote { project, name } => reply(manager.memory_note(&project, &name).unwrap_or_else(|| manager.memory(Some(&project)))),
            M::SaveMemoryNote { project, name, text } => {
                manager.correct_memory(&project, &name, &text)?;
                reply(manager.memory(Some(&project)));
            }
            M::DeleteMemoryNote { project, name } => {
                manager.delete_memory(&project, &name)?;
                reply(manager.memory(Some(&project)));
            }
            M::Seen { session_id, seq } => manager.mark_seen(&session_id, seq.0),
            M::DismissPending { session_id, id } => manager.dismiss_pending(&session_id, &id)?,
            M::DismissSuggestedTag { session_id } => manager.dismiss_suggested_tag(&session_id)?,
            M::AccountsBrowser { session_id, browser } => manager.set_accounts_browser(&session_id, browser)?,
            M::Unread { session_id } => manager.mark_unread(&session_id),
            M::Fork { session_id, before } => {
                manager.fork(&session_id, before.map(|before| before.0), from.from_device).await?;
            }
            M::PreviewRewind { session_id, before } => {
                let RewindPreview { exchanges, files, why } = manager.preview_rewind(&session_id, before.0).await?;
                reply(OwnMessage::RewindPreview { session_id, before, exchanges: Num(exchanges as f64), files, why });
            }
            M::Rewind { session_id, before, files } => manager.rewind(&session_id, before.0, files).await?,
            M::UndoRewind { session_id } => manager.undo_rewind(&session_id).await?,
            M::Retry { session_id, model } => manager.retry(&session_id, model.as_deref()).await?,
            M::ShowVersion { session_id, version } => manager.show_version(&session_id, version.0 as usize).await?,
            // a device's copy goes through the roots and the trust again, as a new session would
            M::Duplicate { session_id } => {
                manager.duplicate(&session_id, None, from.from_device).await?;
            }
            M::Log { session_id, before: Some(before), .. } => {
                let since = manager.read_earlier(&session_id, before.0).await;
                reply(OwnMessage::Log { session_id, events: since.events, truncated: since.truncated, before: Some(before) });
            }
            M::Log { session_id, after, before: None } => {
                let since = manager.read_log(&session_id, after.0).await;
                reply(OwnMessage::Log { session_id, events: since.events, truncated: since.truncated, before: None });
            }
            M::Directories { .. } => {
                let directories = manager.directories().await;
                reply(OwnMessage::Directories { directories });
            }
            M::Search { id, query } => reply(OwnMessage::SearchResults { id, hits: manager.search(&query), query }),
            M::Changes { session_id } => {
                let changes = manager.changes(&session_id).await?;
                reply(OwnMessage::Changes { session_id, changes });
            }
            M::Shell { session_id, command } => manager.shell(&session_id, &command).await?,
            M::StopShell { session_id, shell_id } => manager.stop_shell(&session_id, &shell_id)?,
            M::StopTask { session_id, task_id } => manager.stop_task(&session_id, &task_id).await?,
            M::RemoteControl { session_id, enabled } => manager.remote_control(&session_id, enabled).await?,
            M::Inspect { session_id, view } => {
                let inspection = manager.inspect(&session_id, view).await?;
                reply(OwnMessage::Inspection { session_id, inspection });
            }
            M::McpAction { session_id, server, action } => {
                let done = manager.mcp_action(&session_id, &server, action).await;
                if let Ok(Some(sign_in)) = &done {
                    crate::terminal::desktop::open_web_page(sign_in);
                }
                // the list again, the action done or refused (its error then shows as a toast)
                let inspection = manager.inspect(&session_id, shared::types::InspectView::Mcp).await;
                if let Ok(inspection) = inspection {
                    reply(OwnMessage::Inspection { session_id, inspection });
                }
                done?;
            }
            M::RestartOutdated => {
                if let Some(claude) = self.hub.claude() {
                    manager.release_outdated(&claude.binary.version);
                }
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn hello(&self, hello: &mut Hello, _page: &Page) -> Vec<OwnMessage> {
        hello.sessions = self.manager.list();
        hello.commands = self.manager.commands();
        hello.folder_commands = self.manager.folder_commands().into_iter().collect();
        hello.models = self.manager.models();
        hello.quota = self.manager.quota();
        hello.limit_questions = Some(self.manager.open_limit_questions());
        Vec::new()
    }

    fn closed(&self, page: &Page) {
        if let Some(search) = self.searches.borrow_mut().remove(&page.id) {
            search.store(true, Ordering::Relaxed);
        }
    }

    async fn shutdown(&self) {
        self.manager.shutdown().await;
    }
}

/// What the list of sessions is given: the settings from the hub, the rest from the area it is about.
struct Deps {
    hub: Rc<Hub>,
}

impl Deps {
    fn app(&self) -> Option<Rc<App>> {
        self.hub.app()
    }

    fn claude_environment(&self) -> Environment {
        build_claude_environment(&self.hub.env, &self.hub.config().passthrough)
    }

    fn writer(&self, agent: &str) -> Option<Writer> {
        let app = self.app()?;
        writer(&self.hub, &app, agent)
    }
}

impl ManagerDeps for Deps {
    fn config(&self) -> Rc<Config> {
        self.hub.config()
    }

    fn spawn_process(&self) -> Option<ProcessFactory> {
        self.hub.claude().map(|claude| claude.spawn.clone())
    }

    fn broadcast(&self, message: ServerMessage) {
        let Some(app) = self.app() else { return };
        match &message.message {
            OwnMessage::Session { session } => {
                app.automation.session_changed(session);
                app.computer.session_changed(session);
                app.simulator.session_changed(session);
            }
            // what was its own goes with it, whatever forgot it (a merge, a failed first message)
            OwnMessage::Forgotten { session_id } => {
                app.computer.session_forgotten(session_id);
                app.simulator.session_forgotten(session_id);
                app.automation.session_forgotten(session_id);
                app.terminal.close_session(session_id);
                app.accounts.session_forgotten(session_id);
            }
            _ => {}
        }
        self.hub.broadcast(message.message);
    }

    fn home(&self) -> PathBuf {
        PathBuf::from(&self.hub.home)
    }

    fn log(&self, message: &str) {
        self.hub.log(message, None);
    }

    fn run_permission_ms(&self) -> u64 {
        (self.hub.settings.borrow().preferences.run_permission_minutes.0 * 60_000.0) as u64
    }

    fn team_names(&self, run_id: &str) -> Vec<String> {
        self.app().map(|app| app.automation.team_names(run_id)).unwrap_or_default()
    }

    fn pipelines(&self) -> Vec<PipelineRun> {
        self.app().map(|app| app.automation.pipelines()).unwrap_or_default()
    }

    fn on_attention(&self, kind: AttentionKind, session: &SessionInfo) {
        self.hub.tell_attention(kind, session);
    }

    fn on_files(&self, session_id: &str, caption: &str, files: &[SentFile], result: Option<&ResultInfo>, generated: Option<&GeneratedPicture>) {
        if let Some(app) = self.app() {
            app.automation.files_sent(session_id, caption, files, result, generated.cloned());
        }
    }

    fn on_page(&self, session_id: &str, page: PostPage) {
        if let Some(app) = self.app() {
            app.automation.page_published(session_id, page);
        }
    }

    fn on_subagent_left(&self, session_id: &str, kind: &str) {
        if let Some(app) = self.app() {
            app.browser.subagent_left(session_id, kind);
        }
    }

    fn on_run_capped(&self, run: &str) {
        if let Some(app) = self.app() {
            app.automation.end_launched_by(run);
        }
    }

    fn resumes_work(&self, crashed: bool) -> bool {
        let safe = match self.hub.before.get() {
            Before::Crashed => true,
            Before::Clean => !crashed,
            Before::StillRunning => false,
        };
        safe && self.hub.settings.borrow().preferences.resume_work != Some(false)
    }

    fn on_cut(&self, sessions: &[SessionInfo]) {
        if let [session] = sessions {
            return self.hub.tell_attention(AttentionKind::Error, session);
        }
        let (asks, done, errors) = {
            let preferences = &self.hub.settings.borrow().preferences;
            (preferences.notify_asks, preferences.notify_done, preferences.notify_errors)
        };
        if wants_news(AttentionKind::Error, asks, done, errors) {
            let names: Vec<String> = sessions.iter().map(|session| display_name(&session.name, session.title.as_deref()).to_owned()).collect();
            self.hub.tell_user(st().sessions.cut_title, &(st().sessions.cut_many)(&names), "");
        }
    }

    fn on_turn_end(&self, session_id: &str, how: TurnEnd) {
        if let Some(app) = self.app() {
            app.automation.turn_ended(session_id, how);
            app.computer.turn_ended(session_id);
            app.simulator.turn_ended(session_id);
            app.accounts.turn_ended(session_id);
            app.branches.turn_ended(session_id, how);
        }
    }

    fn keep_checkpoints(&self) -> bool {
        self.hub.settings.borrow().preferences.keep_checkpoints != Some(false)
    }

    fn on_sign_in_changed(&self) {
        // the accounts are told again, their list saying which sign-in was refused
        if let Some(app) = self.app() {
            app.accounts.quota_changed();
        }
    }

    fn agent_turn(&self, turn: AgentTurn) {
        if let Some(app) = self.app() {
            app.usage.agent_turn(turn);
        }
    }

    fn on_rested_alone(&self, session_id: &str) {
        if let Some(app) = self.app() {
            app.browser.rested(session_id);
        }
    }

    fn may_fetch(&self, remote: Option<&GitRemote>) -> bool {
        let Some((app, remote)) = self.app().zip(remote) else { return false };
        let forges = app.accounts.forges();
        forges.target_of(&remote.host).is_some_and(|target| forges.is_on(&target.forge))
    }

    fn start_items(&self, main_root: PathBuf) -> LocalBoxFuture<'static, Result<StartItems, String>> {
        let forges = self.app().map(|app| app.accounts.forges());
        Box::pin(async move {
            match forges {
                Some(forges) => forges.start_items(&main_root).await,
                None => Ok(Default::default()),
            }
        })
    }

    fn pull_start(&self, main_root: PathBuf, number: f64) -> LocalBoxFuture<'static, Result<PullStart, String>> {
        let forges = self.app().map(|app| app.accounts.forges());
        Box::pin(async move { forges.ok_or_else(|| st().sessions.stopping_no_create.to_owned())?.pull_start(&main_root, number).await })
    }

    fn link_pull(&self, session_id: &str, url: &str) {
        let Some(pull_requests) = self.app().and_then(|app| app.mcp.pull_requests()) else { return };
        let (hub, session_id, url) = (self.hub.clone(), session_id.to_owned(), url.to_owned());
        spawn_local(async move {
            if let Err(why) = pull_requests.link(&session_id, Asked::Url(url), false).await {
                hub.log(&format!("cannot link the pull request {session_id} works on: {why}"), None);
            }
        });
    }

    fn before_worktree_removal(&self, session_id: &str) {
        if let Some(app) = self.app() {
            app.terminal.close_session(session_id);
        }
    }

    fn identity(&self) -> (String, String) {
        (self.hub.crew.borrow().self_name().unwrap_or_default(), self.hub.settings.borrow().preferences.agent_note.clone())
    }

    fn agent_ways(&self, id: &str) -> Option<Ways> {
        self.hub.agents.borrow().get(id).map(|agent| Ways { prompt: agent.agent.prompt, skills: agent.agent.skills })
    }

    fn claude_settings(&self) -> Option<ClaudeSettings> {
        Some(self.hub.settings.borrow().preferences.claude.clone())
    }

    fn hidden(&self) -> Vec<String> {
        let mut hidden = hidden_paths(&self.hub.config().data_dir);
        hidden.extend(self.app().map(|app| app.mcp.hidden_files()).unwrap_or_default());
        hidden
    }

    fn prompt_suggestions(&self) -> bool {
        self.hub.settings.borrow().preferences.prompt_suggestions
    }

    fn ask_aside(&self) -> Option<AsideRunner> {
        self.hub.claude().map(|claude| claude.aside.clone())
    }

    fn tagger(&self, agent: &str) -> Option<Tagger> {
        self.writer(agent).map(create_tagger)
    }

    fn result_writer(&self, agent: &str) -> Option<ResultWriter> {
        self.writer(agent).map(create_result_writer)
    }

    fn titler(&self, agent: &str) -> Option<Titler> {
        self.writer(agent).map(create_titler)
    }

    fn auto_tag(&self) -> bool {
        self.hub.settings.borrow().preferences.auto_tag
    }

    fn tag_rule(&self) -> String {
        self.hub.settings.borrow().preferences.auto_tag_rule.clone()
    }

    fn tag_choices(&self) -> Vec<SavedTag> {
        let settings = self.hub.settings.borrow();
        let preferences = &settings.preferences;
        let mut choices = preferences.saved_tags.clone();
        if let Some(sections) = preferences.list_sections.as_ref().filter(|_| preferences.sections_by_tag) {
            let of_sections = section_tags(sections).into_iter().filter(|name| !is_saved_tag(&preferences.saved_tags, name));
            choices.extend(of_sections.map(|name| SavedTag { name, hint: String::new(), hue: None }));
        }
        choices
    }

    fn tag_fallback(&self) -> String {
        let settings = self.hub.settings.borrow();
        match settings.preferences.saved_tags.is_empty() {
            true => "set".to_owned(),
            false => settings.preferences.auto_tag_fallback.as_str().to_owned(),
        }
    }

    fn remote_by_default(&self) -> bool {
        self.hub.settings.borrow().preferences.remote_by_default
    }

    fn usual_mode(&self) -> shared::types::PermissionMode {
        self.hub.settings.borrow().preferences.permission_mode.clone()
    }

    fn worktree_choices(&self) -> WorktreeChoices {
        let preferences = &self.hub.settings.borrow().preferences;
        WorktreeChoices {
            prefix: preferences.branch_prefix.clone(),
            folder: preferences.worktrees_folder.clone(),
            clean_days: preferences.clean_worktrees_days.0,
            clean_caches: preferences.clean_caches,
            scripts: preferences.project_scripts.clone(),
        }
    }

    #[cfg(unix)]
    fn agents_folder(&self) -> Option<PathBuf> {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: getuid takes nothing and cannot fail
        let user = unsafe { libc::getuid() };
        let folder = std::fs::canonicalize("/tmp").ok()?.join(format!("claude-{user}"));
        // anyone may write in /tmp: only a folder of the user's own is theirs to clean
        std::fs::symlink_metadata(&folder).is_ok_and(|found| found.is_dir() && found.uid() == user).then_some(folder)
    }

    fn relays_off(&self) -> Vec<Relay> {
        self.hub.settings.borrow().preferences.relays_off.clone().unwrap_or_default()
    }

    fn run_shell(&self) -> Option<Rc<dyn ShellRunner>> {
        Some(Rc::new(Shell::new(self.claude_environment())))
    }

    fn probe_catalog(&self) -> Option<CatalogProbe> {
        self.hub.claude().map(|claude| claude.probe.clone())
    }

    fn browser_mcp(&self, session_id: &str, untrusted: bool, accounts: AccountsBrowser) -> BrowserLaunch {
        self.app().map(|app| app.browser.launch(session_id, untrusted, accounts)).unwrap_or_default()
    }

    fn computer_mcp(&self, session_id: &str) -> Option<String> {
        self.app()?.computer.mcp_config(session_id)
    }

    fn open_user_chrome(&self) {
        if let Some(app) = self.app() {
            app.browser.open_user_chrome();
        }
    }

    fn accounts_browser(&self) -> AccountsBrowser {
        self.hub.settings.borrow().preferences.accounts_browser.clone()
    }

    fn accounts(&self) -> Option<Rc<dyn ClaudeAccounts>> {
        self.app()?.accounts.claude_accounts()
    }

    fn account_fallback(&self) -> bool {
        self.hub.settings.borrow().preferences.account_fallback
    }

    fn default_account(&self) -> String {
        self.app().map(|app| app.accounts.default_account()).unwrap_or_default()
    }

    fn on_account_quota(&self) {
        if let Some(app) = self.app() {
            app.accounts.quota_changed();
        }
    }

    fn open_space_mcp(&self, session_id: &str, untrusted: bool) -> Option<String> {
        self.app()?.mcp.open_space_config(session_id, untrusted)
    }

    fn tool_servers(&self, session_id: &str, runner: &str, off: &[String]) -> Option<String> {
        self.app()?.tools.tool_servers(session_id, runner, off)
    }

    fn hidden_servers(&self, account: &str) -> Vec<String> {
        self.app().map(|app| app.tools.hidden_servers(account)).unwrap_or_default()
    }

    fn named_tools(&self, runner: &str, claude: bool) -> Vec<NamedTool> {
        self.app().map(|app| app.tools.named_tools(runner, claude)).unwrap_or_default()
    }

    fn spawn_acp_process(&self) -> Option<AcpFactory> {
        self.app()?.accounts.spawn_agent()
    }

    fn provider_model(&self, provider: &str) -> String {
        self.app().map(|app| app.accounts.agent_model(provider)).unwrap_or_default()
    }

    fn provider_fallback(&self) -> bool {
        self.hub.settings.borrow().preferences.provider_fallback
    }

    fn provider_fallback_order(&self) -> Option<Vec<Relay>> {
        let settings = self.hub.settings.borrow();
        let preferences = &settings.preferences;
        Some(shared::accounts::providers::saved_relays(preferences.agents.as_deref().unwrap_or_default(), &preferences.provider_fallback_order))
    }

    fn default_provider(&self) -> Option<String> {
        self.hub.settings.borrow().preferences.default_provider.as_deref().map(str::to_owned)
    }

    fn agents_ready(&self) -> Vec<WorkerCli> {
        self.app().map(|app| app.accounts.agents_ready()).unwrap_or_default()
    }

    fn lacks_node(&self, provider: &str) -> bool {
        self.app().is_some_and(|app| app.accounts.lacks_node(provider))
    }

    fn agents_found(&self) -> Vec<WorkerCli> {
        self.app().map(|app| app.accounts.agents_found()).unwrap_or_default()
    }

    fn agent_off(&self, provider: &str) -> bool {
        self.app().is_some_and(|app| app.accounts.agent_off(provider))
    }

    fn added_agents(&self) -> Vec<AddedAgent> {
        self.hub.settings.borrow().preferences.agents.clone().unwrap_or_default()
    }

    fn on_limit_question(&self, question: LimitQuestion, title: &str, body: &str) {
        if let Some(app) = self.app() {
            app.devices.push_limit_question(question, title, body);
        }
    }

    fn secrets(&self) -> Option<Rc<SecretStore>> {
        self.app()?.mcp.secret_store()
    }

    fn share_memory(&self) -> bool {
        self.hub.settings.borrow().preferences.share_memory == Some(true)
    }

    fn secret_env(&self, session_id: &str) -> Environment {
        self.app().map(|app| app.mcp.secret_env(session_id)).unwrap_or_default()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;

    use serde_json::json;
    use shared::types::{CheckStatus, OfficeEvent, ToolOutput};

    use super::NotShown;
    use crate::app::areas::terminal::tests::on_a_session;
    use crate::claude::stream::result_card::{ResultRefusal, read_result};
    use crate::web::security::Principal;

    fn ran(app: &crate::app::App, id: &str, command: &str) {
        let session = app.sessions.manager.session("kept").unwrap();
        session.on_event(OfficeEvent::Act { who: "chef".into(), id: id.into(), tool: "Bash".into(), detail: command.into() });
        let output: ToolOutput = serde_json::from_value(json!({ "lines": ["ok"], "total": 1 })).unwrap();
        session.on_event(OfficeEvent::ActDone { who: "chef".into(), id: id.into(), ok: true, output: Some(output), quiet: false });
    }

    async fn show(app: &crate::app::App, card: serde_json::Value) -> Result<Vec<CheckStatus>, NotShown> {
        let shown = app.sessions.show_result("kept", read_result(&card).unwrap()).await;
        shown.map(|checks| checks.into_iter().map(|check| check.status).collect())
    }

    #[tokio::test]
    async fn a_result_card_shows_what_the_session_s_own_commands_gave_one_subject_a_turn() {
        on_a_session(|app, _| async move {
            ran(&app, "1", "cd app && npm test");
            let card = |title: &str, check: &str| json!({ "title": title, "checks": [{ "command": check, "label": "Tests" }] });
            assert_eq!(show(&app, card("API", "npm run build")).await, Err(NotShown::Refused(ResultRefusal::NoProof)), "nothing was seen to run");
            assert_eq!(show(&app, card("API", "npm test")).await, Ok(vec![CheckStatus::Passed]));
            assert_eq!(show(&app, card("api", "npm test")).await, Ok(vec![CheckStatus::Passed]), "the same subject replaces the card");
            assert_eq!(show(&app, card("Screen", "npm test")).await, Err(NotShown::Refused(ResultRefusal::OneCard)));
            let log = app.sessions.manager.read_log("kept", 0.0).await.events;
            let shown = serde_json::to_value(&log.last().unwrap().ev).unwrap();
            assert_eq!(
                (&shown["k"], &shown["caption"], &shown["result"]["checks"][0]["status"], &shown["result"]["checks"][0]["label"]),
                (&json!("files"), &json!("api"), &json!("passed"), &json!("Tests"))
            );
            // a new turn takes a new subject
            app.sessions.manager.session("kept").unwrap().on_event(serde_json::from_value(json!({ "k": "start", "who": "chef", "text": "go" })).unwrap());
            assert_eq!(show(&app, card("Screen", "npm test")).await, Ok(vec![CheckStatus::Passed]));
        })
        .await;
    }

    /// the page and the window wait for the list, so an error alone would leave them waiting
    #[tokio::test]
    async fn conversations_that_cannot_be_read_still_answer_with_a_list() {
        on_a_session(|app, _| async move {
            let (page, mut screen) = crate::app::tests::page(&app, Principal::Master, false).await;
            app.sessions.conversations("/not/there".to_owned(), None, false, &page).await;
            assert_eq!(screen.next().await["t"], "toast");
            let list = screen.next().await;
            assert_eq!((&list["t"], &list["cwd"], &list["conversations"]), (&json!("conversations"), &json!("/not/there"), &json!([])));
        })
        .await;
    }

    #[tokio::test]
    async fn a_result_card_takes_only_files_the_session_may_send() {
        on_a_session(|app, _| async move {
            // the temporary folder is one a session may send from
            let pictures = tempfile::tempdir().unwrap();
            let shot = pictures.path().join("after.png");
            std::fs::write(&shot, "png").unwrap();
            let folder = pictures.path().join("folder.png");
            std::fs::create_dir(&folder).unwrap();
            let outside = Path::new(env!("CARGO_MANIFEST_DIR")).join("../public/icon-192.png");
            let kept_by_snowkite = app.hub.config().data_dir.join("private.png");
            std::fs::write(&kept_by_snowkite, "png").unwrap();
            let card = |paths: &[&Path]| json!({ "title": "Page", "items": paths.iter().map(|path| json!({ "path": path, "label": "After" })).collect::<Vec<_>>() });
            for wrong in [outside.as_path(), Path::new("after.png"), &folder, &pictures.path().join("missing.png"), &kept_by_snowkite] {
                let refused = show(&app, card(&[&shot, wrong])).await;
                assert_eq!(refused, Err(NotShown::Missing(vec![wrong.to_string_lossy().into_owned()])), "{wrong:?}");
            }
            assert_eq!(show(&app, card(&[&shot])).await, Ok(vec![]));
            let twice = json!({ "title": "page", "items": [{ "path": shot, "label": "A" }, { "path": shot, "label": "B" }] });
            assert_eq!(show(&app, twice).await, Err(NotShown::Refused(ResultRefusal::SameImage)));
        })
        .await;
    }
}
