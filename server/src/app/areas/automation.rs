//! Triggers, pipelines, scripts: what runs on its own, and the wires between these and the sessions.
//!
//! All of it reaches the rest through [`Host`], which holds the hub only: each part finds the others on the app when it
//! needs them, so that none of them keeps another alive.

use crate::files::guard::attachments::{attachments_folder, kept_image, save_attachment};
use crate::files::guard::uploads::{upload_path, uploads_folder};
use shared::types::{GeneratedPicture, ImageUpload, PostPage, ResultInfo, UploadedFile};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use shared::accounts::app::shared_places;
use shared::automation::teams::{LEAD, is_of_claude, repo_matches};
use shared::automation::triggers::{MCP_SERVER_NAME, is_restricted};
use shared::lists::tag_rules::home_relative_path;
use shared::types::{
    AttentionKind, ClientMessage, Hello, Isolate, LaunchChoice, ListSections, Messenger, Num, OrEmpty, OwnMessage, PartialPreferences, PermissionMode, Provider, PullRequestLink,
    RunPlace, RunTune, Secret, SecretEntry, SentFile, ServerMessage, SessionInfo, SessionOptions, SessionState, TagRules, TeamRun, TeamTag, ToastKind, Trigger, TriggerAuthor,
    TriggerRestrict, TriggerRun, TriggerRunOutcome, TriggerRunSource, TriggerTag, TriggersState, TuneChange, Unreachable, WorkerCli,
};
use tokio::task::{AbortHandle, spawn_local};
use tokio::time::{MissedTickBehavior, interval};

use super::{Area, Asker};
use crate::agents::specs::labels::agent_label;
use crate::app::App;
use crate::app::areas::sessions::usual_agent;
use crate::app::hub::{Hub, Page};
use crate::automation::teams::{self, Attached, StartAsked, Teams};
use crate::automation::triggers::keys::TriggerKeys;
use crate::automation::triggers::seats::{NoSeat, Refused as StillWanted, Seat, SeatRoom, Seats};
use crate::automation::triggers::wakes::{Delivery, Lost, Wakes, WakesHost};
use crate::automation::triggers::{OnWait, PipelineRun as TriggerPipelineRun, SessionEnd, TriggerHost, Triggers, clock_of, run_refusal};
use crate::automation::watch::tag_rules::{TagRuleDeps, TagRuleRunner};
use crate::automation::watch::watcher::{AutomataDeps, AutomataWatch};
use crate::base::environment::{build_claude_environment, without_claude_only};
use crate::files::guard::paths::resolve_allowed_directory;
use crate::git::worktrees::project_of;
use crate::i18n::AskLast;
use crate::i18n::st;
use crate::keys::key_file::KeyFile;
use crate::keys::secrets::KeyConsent;
use crate::keys::vault::{KeyShelf, ShelfKind, Vault, VaultShelf, migrate_shelf, read_vault_owners, write_vault_owners};
use crate::mcp::server::hook_choices;
use crate::scripts::run::{RunScript, ScriptHost, ScriptOwner, ScriptRefused, ScriptRequest, ScriptResult, Scripts};
use crate::scripts::shell::Shell;
use crate::sessions::manager::{PipelineRun, Refused, Started};
use crate::sessions::session::{Caps, TurnEnd};
use crate::settings::agent_roles::roles_for;
use crate::web::http::sides::{HookOutcome, Hooks};

/// How often the waiting ones look for a place, and the pages are told of the places.
const PLACES_EVERY: Duration = Duration::from_secs(2);
/// The pipeline tools a pipeline's agent uses without asking.
const TEAM_TOOLS: [&str; 8] =
    ["pipeline_status", "pipeline_say", "pipeline_verdict", "pipeline_recruit", "start_pipeline_agent", "pipeline_send_back", "pipeline_tag", "pipeline_rename"];

/// A pipeline's go asked on the chat bots: run, member, and the question.
pub type AskGo = Rc<dyn Fn(&str, &str, &str)>;

pub struct Automation {
    hub: Rc<Hub>,
    triggers: Rc<Triggers>,
    teams: Rc<Teams>,
    seats: Rc<Seats>,
    wakes: Rc<Wakes>,
    scripts: Scripts,
    tag_rules: TagRuleRunner,
    automata: AutomataWatch,
    /// the keys each trigger hands its runs; None until `start`
    trigger_keys: RefCell<Option<Rc<dyn KeyShelf>>>,
    vault: RefCell<Option<Rc<Vault>>>,
    /// the names of the keys that are in the vault, out of reach without the desktop app
    elsewhere: RefCell<Option<Unreachable>>,
    /// the keys the user gave each pipeline run, for its sessions and its scripts
    team_keys: RefCell<HashMap<String, Vec<SecretEntry>>>,
    bots: RefCell<Vec<Messenger>>,
    external_mcp: RefCell<Option<Secret>>,
    ask_go: RefCell<Option<AskGo>>,
    /// the tag rules as they were last looked at
    rules_seen: RefCell<Option<TagRules>>,
    places_sent: RefCell<String>,
    places_timer: RefCell<Option<AbortHandle>>,
    /// triggers.json was read: before, no trigger's keys can be told from a deleted one's
    triggers_read: Cell<bool>,
    /// all that is kept was read: before, a session's news is nobody's
    started: Cell<bool>,
}

impl Automation {
    pub fn new(hub: &Rc<Hub>) -> Self {
        let host = Rc::new(Host { hub: hub.clone() });
        let config = hub.config();
        let data = &config.data_dir;
        let seats = Seats::new(host.clone(), Duration::from_millis(config.seat_wait_ms), Some(PLACES_EVERY));
        let environment = without_claude_only(&build_claude_environment(&hub.env, &config.passthrough));
        Self {
            hub: hub.clone(),
            triggers: Triggers::new(data.join("triggers.json"), host.clone()),
            teams: Teams::new(data.join("teams.json"), host.clone()),
            wakes: Wakes::new(seats.clone(), host.clone()),
            seats,
            scripts: Scripts::new(Rc::new(Shell::new(environment)), host.clone()),
            tag_rules: TagRuleRunner::new(host.clone()),
            automata: AutomataWatch::new(host),
            trigger_keys: RefCell::default(),
            vault: RefCell::default(),
            elsewhere: RefCell::default(),
            team_keys: RefCell::default(),
            bots: RefCell::default(),
            external_mcp: RefCell::default(),
            ask_go: RefCell::default(),
            rules_seen: RefCell::default(),
            places_sent: RefCell::default(),
            places_timer: RefCell::default(),
            triggers_read: Cell::default(),
            started: Cell::default(),
        }
    }

    // ── for the other areas ──

    /// The triggers, for the MCP tools and the chat bots.
    pub fn triggers(&self) -> Rc<Triggers> {
        self.triggers.clone()
    }

    /// The pipelines, for the MCP tools, the chat bots and the settings (their sections and tags).
    pub fn teams(&self) -> Rc<Teams> {
        self.teams.clone()
    }

    /// The keys of the triggers: those typed in them, and the saved ones linked to them.
    pub fn trigger_keys(&self) -> Option<TriggerKeys> {
        self.trigger_keys.borrow().clone().map(|shelf| TriggerKeys::new(shelf, self.vault.borrow().clone()))
    }

    /// Whether a trigger's runs are given keys, those of a vault out of reach included.
    pub fn trigger_has_keys(&self, id: &str) -> bool {
        let held = self.trigger_keys().is_some_and(|keys| !keys.names(id).is_empty());
        held || self.elsewhere.borrow().as_ref().and_then(|owners| owners.triggers.get(id)).is_some_and(|names| !names.is_empty())
    }

    /// The vault was opened: the triggers' keys move there, and the scripts may have the saved ones.
    pub async fn use_vault(&self, vault: Rc<Vault>) {
        let file = self.hub.config().data_dir.join("trigger-keys.json");
        let shelf = VaultShelf::new(vault.clone(), ShelfKind::Trigger);
        let own = self.trigger_keys.borrow().clone().unwrap_or_else(|| Rc::new(self.key_file()));
        if let Err(error) = migrate_shelf(&file, own.as_ref(), &shelf, &vault).await {
            // the file stays the keys' home for this start: the next one tries again
            self.hub.log("cannot move trigger-keys.json into the keys vault", Some(&error));
            *self.trigger_keys.borrow_mut() = Some(own);
        } else {
            *self.trigger_keys.borrow_mut() = Some(Rc::new(shelf));
        }
        *self.elsewhere.borrow_mut() = None;
        *self.vault.borrow_mut() = Some(vault);
        self.prune_keys();
        self.vault_changed();
    }

    fn key_file(&self) -> KeyFile {
        KeyFile::new(&self.hub.config().data_dir.join("trigger-keys.json"), |message| self.hub.log(message, None))
    }

    /// Forgets the keys of triggers deleted before their keys went with them, once the triggers are all known: not when
    /// triggers.json cannot be read, nor while one set aside as damaged is still there (its triggers' keys are to be had
    /// back with it).
    fn prune_keys(&self) {
        let data = self.hub.config().data_dir.clone();
        if self.triggers_read.get()
            && whole_triggers_file(&data)
            && let Some(keys) = self.trigger_keys()
            && let Err(error) = keys.prune(|id| self.triggers.get(id).is_some())
        {
            self.hub.log("cannot forget the keys of deleted triggers", Some(&error.to_string()));
        }
    }

    /// A key of the vault changed: the names kept beside the data, and the triggers' as the pages show them.
    pub fn vault_changed(&self) {
        if let Some(vault) = self.vault.borrow().clone() {
            let file = self.hub.config().data_dir.join("vault-keys.json");
            if let Err(error) = write_vault_owners(&file, &vault) {
                self.hub.log("cannot write the names of the vault's keys", Some(&error.to_string()));
            }
        }
        self.triggers_changed();
    }

    /// The chat bots as they are now.
    pub fn bots(&self, list: Vec<Messenger>) {
        *self.bots.borrow_mut() = list;
        self.triggers_changed();
    }

    /// The MCP address of the other programs, with its key; None while that access is off.
    pub fn external_mcp(&self, address: Option<Secret>) {
        *self.external_mcp.borrow_mut() = address;
        self.triggers_changed();
    }

    pub fn ask_go_by(&self, ask: AskGo) {
        *self.ask_go.borrow_mut() = Some(ask);
    }

    /// The page's and the triggers' messages, as they are now.
    pub fn triggers_changed(&self) {
        self.hub.broadcast(self.triggers_message());
    }

    /// The settings changed: the places, the tag rules and the folder of the automatons.
    pub fn settings_changed(&self) {
        self.seats.check();
        self.broadcast_places();
        let rules = self.hub.settings.borrow().preferences.tag_rules.clone();
        if *self.rules_seen.borrow() != rules {
            *self.rules_seen.borrow_mut() = rules;
            self.tag_rules.all();
        }
        let automata = self.automata.clone();
        spawn_local(async move { automata.poll().await });
    }

    /// Writes to a session on its own: an automaton's or a pipeline's waits for a place first.
    pub fn wake(&self, session_id: &str, text: &str) -> Result<(), String> {
        let Some(app) = self.hub.app() else { return Ok(()) };
        let manager = app.sessions.manager.clone();
        let session = self.session(session_id);
        let own = session.as_ref().is_some_and(|session| session.trigger.is_some() || session.team.is_some());
        // an agent of a run that is over (or forgotten) goes back to rest once it has answered: nothing else would put it there
        let rested = session.is_some_and(|session| session.team.is_some() && session.resting == Some(true));
        if rested && self.teams.run_of(session_id).is_none_or(|(run, _)| run.borrow().ended == Some(true)) {
            manager.rest_again(session_id);
        }
        let (id, text) = (session_id.to_owned(), text.to_owned());
        match own {
            true => self.wakes.send(session_id, Box::new(move || manager.send(&id, &text, Vec::new(), Vec::new(), false)), true),
            false => manager.send(&id, &text, Vec::new(), Vec::new(), false),
        }
    }

    fn run_of_pipeline(&self, run_id: &str) -> String {
        self.teams.automaton_run_of(run_id).unwrap_or_else(|| run_id.to_owned())
    }

    pub async fn reopen_for_user(&self, run_id: &str) -> Result<(), String> {
        let spent = |run: String| self.hub.app()?.sessions.manager.run_refusal(&run);
        if self.teams.automaton_run_of(run_id).and_then(spent).is_some() {
            self.teams.leave_automaton_run(run_id);
        }
        self.teams.reopen(run_id).await
    }

    pub fn end_launched_by(&self, run: &str) {
        let launched = |id: &str| self.teams.automaton_run_of(id).as_deref() == Some(run);
        let ids: Vec<String> = self.teams.all_runs().iter().filter(|run| run.borrow().ended != Some(true)).map(|run| run.borrow().id.clone()).collect();
        for id in ids.iter().filter(|id| launched(id)) {
            self.teams.end(id);
        }
    }

    pub async fn rest_team_sessions(&self, ids: &[String]) {
        let Some(app) = self.hub.app() else { return };
        for id in ids {
            // one already gone is at rest
            let _ = app.sessions.manager.rest(id).await;
            app.browser.rested(id);
        }
    }

    async fn forget_team_sessions(&self, ids: &[String]) {
        let Some(app) = self.hub.app() else { return };
        for id in ids {
            let _ = app.sessions.manager.forget(id, None).await;
            app.browser.forgotten(id).await;
        }
    }

    // ── hooks of the sessions ──

    /// The names of a pipeline run's agents.
    pub fn team_names(&self, run_id: &str) -> Vec<String> {
        self.teams.names_of(run_id)
    }

    /// The pipeline runs still open, as "@" finds them.
    pub fn pipelines(&self) -> Vec<PipelineRun> {
        let open = |run: &TeamRun| {
            let lead_session_id = run.lead_session_id.clone().filter(|_| run.ended != Some(true))?;
            Some(PipelineRun { id: run.id.clone(), name: run.team_name.clone(), tags: run.tags.clone().unwrap_or_default(), lead_session_id })
        };
        self.teams.all_runs().iter().filter_map(|run| open(&run.borrow())).collect()
    }

    /// A session changed: the tag rules look at it.
    pub fn session_changed(&self, session: &SessionInfo) {
        if self.started.get() {
            self.tag_rules.consider(session);
        }
    }

    pub fn session_forgotten(&self, session_id: &str) {
        self.tag_rules.forget(session_id);
    }

    pub fn turn_ended(&self, session_id: &str, how: TurnEnd) {
        // as far as its first wait at once, the rest on its own
        let _ = self.teams.turn_ended(session_id, how).now_or_never();
    }

    /// A session sent files to the user, or showed a result card.
    pub fn files_sent(&self, session_id: &str, caption: &str, files: &[SentFile], result: Option<&ResultInfo>, generated: Option<GeneratedPicture>) {
        self.teams.files_sent(session_id, caption, files.to_vec(), result, generated);
    }

    /// A session published a page.
    pub fn page_published(&self, session_id: &str, page: PostPage) {
        self.teams.page_published(session_id, page);
    }

    /// The triggers' webhooks.
    pub fn web(&self) -> Option<Rc<dyn Hooks>> {
        Some(Rc::new(Host { hub: self.hub.clone() }))
    }

    // ── what it says ──

    /// The session of a trigger's last run, for the next one to go on in: only while it has the rights the trigger gives
    /// now, which a session keeps from its start.
    fn session_to_go_on(&self, trigger: &Trigger) -> Option<String> {
        let input = &trigger.input;
        let tests: Vec<String> = self.triggers.recent_runs().into_iter().filter(|run| run.source == TriggerRunSource::Test).filter_map(|run| run.session_id).collect();
        let browser = input.browser.0.clone().filter(|browser| *browser != self.hub.settings.borrow().preferences.accounts_browser);
        let fits = |session: &SessionInfo| {
            session.trigger.as_ref().is_some_and(|tag| tag.id == trigger.id)
                && !tests.contains(&session.id)
                && session.cwd == input.cwd
                && session.provider == input.provider
                && session.role.as_deref().unwrap_or_default() == input.role
                && session.allowed_tools.as_deref().unwrap_or_default() == input.allowed_tools
                && session.restrict == Some(input.restrict.clone()).filter(is_restricted)
                && session.accounts_browser == browser
        };
        self.hub.app()?.sessions.manager.list().into_iter().rfind(fits).map(|session| session.id)
    }

    fn session(&self, id: &str) -> Option<SessionInfo> {
        self.hub.app()?.sessions.manager.list().into_iter().find(|session| session.id == id)
    }

    fn triggers_message(&self) -> OwnMessage {
        let port = self.hub.config().port;
        let triggers = self.triggers.list();
        let keys = self.trigger_keys().map(|keys| keys.shown(&triggers)).unwrap_or_default();
        let state = TriggersState {
            triggers,
            runs: self.triggers.recent_runs(),
            messengers: self.bots.borrow().clone(),
            keys: keys.keys,
            hook_base: format!("http://127.0.0.1:{port}/hooks"),
            hooks_port: self.hub.hooks_port.get().map(|port| Num(f64::from(port))),
            external_mcp: self.external_mcp.borrow().clone(),
            history: self.triggers.versions(),
            deleted: self.triggers.removed(),
            links: Some(keys.links),
            projects: Some(keys.projects),
        };
        OwnMessage::Triggers { state }
    }

    fn places_message(&self) -> OwnMessage {
        let config = self.hub.config();
        let max = u32::try_from(config.max_live).unwrap_or(u32::MAX);
        let live = self.hub.app().map_or(0, |app| app.sessions.manager.live_count());
        OwnMessage::Places {
            live: Num(live as f64),
            max: Num(f64::from(max)),
            shared: Num(f64::from(shared_places(max))),
            locked: config.max_live_locked,
            memory: Num(total_memory()),
            waiting: self.seats.waiting_list(),
        }
    }

    /// Tells the pages when the places changed since the last time.
    fn broadcast_places(&self) {
        let message = self.places_message();
        let sent = crate::base::json::stringify(&message);
        if *self.places_sent.borrow() == sent {
            return;
        }
        *self.places_sent.borrow_mut() = sent;
        self.hub.broadcast(message);
    }

    fn reply_error(&self, from: &Asker, team: bool, error: &str) {
        let error = error.to_owned();
        let message = if team { OwnMessage::TeamError { error } } else { OwnMessage::TriggerError { error } };
        self.hub.send(&from.page, message);
    }
}

/// The computer's memory in bytes, 0 when it cannot be read: the page only warns with it.
#[cfg(unix)]
fn total_memory() -> f64 {
    // SAFETY: sysconf reads a value and touches nothing
    let (pages, size) = unsafe { (libc::sysconf(libc::_SC_PHYS_PAGES), libc::sysconf(libc::_SC_PAGESIZE)) };
    (pages.max(0) as f64) * (size.max(0) as f64)
}

#[cfg(windows)]
fn total_memory() -> f64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: the structure is a plain one of the size it says
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut status) == 0 { 0.0 } else { status.ullTotalPhys as f64 }
    }
}

/// A file that could not be read or written, as what the page is told.
fn saved<T>(done: io::Result<T>) -> Result<T, String> {
    done.map_err(|error| error.to_string())
}

impl Area for Automation {
    async fn start(&self) -> io::Result<()> {
        let data = self.hub.config().data_dir.clone();
        // a vault opened already holds them: the accounts area, which starts first, moved them there
        if self.vault.borrow().is_none() {
            match self.hub.app().and_then(|app| app.accounts.vault()) {
                Some(vault) => self.use_vault(vault).await,
                None => {
                    *self.trigger_keys.borrow_mut() = Some(Rc::new(self.key_file()));
                    *self.elsewhere.borrow_mut() = read_vault_owners(&data.join("vault-keys.json"));
                }
            }
        }

        self.teams.load();
        {
            let agents = self.hub.agents.borrow();
            let library = agents.list();
            // the members of an old crew name their agent: it is in the library now, under an id of its own
            let ids: HashMap<String, String> =
                library.iter().filter(|each| library.iter().all(|other| other.agent.id != each.agent.name)).map(|each| (each.agent.name.clone(), each.agent.id.clone())).collect();
            self.teams.relink_agents(&ids);
            self.teams.rename_agents(&agents.renamed.iter().map(|(id, renamed)| (id.to_owned(), (renamed.from.clone(), renamed.to.clone()))).collect());
        }
        self.teams.start();

        self.triggers.load();
        self.triggers_read.set(true);
        self.prune_keys();
        self.triggers.start();
        self.automata.start();

        let hub = self.hub.clone();
        let timer = spawn_local(async move {
            let mut ticks = interval(PLACES_EVERY);
            ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
            while let Some(app) = hub.app() {
                app.automation.broadcast_places();
                drop(app);
                ticks.tick().await;
            }
        });
        *self.places_timer.borrow_mut() = Some(timer.abort_handle());
        Ok(())
    }

    async fn loaded(&self) {
        self.started.set(true);
        *self.rules_seen.borrow_mut() = self.hub.settings.borrow().preferences.tag_rules.clone();
        self.tag_rules.all();
    }

    fn listening(&self) {
        // the webhooks' own port is open now
        self.triggers_changed();
    }

    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        use ClientMessage as M;
        let teams = &self.teams;
        let triggers = &self.triggers;
        match message {
            M::AutomatonLog { run_id } => {
                let (events, truncated) = saved(self.automata.thread(&run_id))?;
                self.hub.send(&from.page, OwnMessage::AutomatonLog { run_id, events, truncated });
            }
            M::SaveTrigger { id, trigger } => {
                if let Err(error) = saved(triggers.save(id.as_deref(), *trigger, None))? {
                    self.reply_error(from, false, error.as_str());
                }
            }
            M::DeleteTrigger { id } => {
                saved(triggers.remove(&id, TriggerAuthor::Page))?;
                if let Some(keys) = self.trigger_keys() {
                    saved(keys.drop_keys(&id, None))?;
                }
            }
            M::RestoreTrigger { id, at } => {
                if let Err(error) = saved(triggers.restore(&id, at.0))? {
                    self.reply_error(from, false, error.as_str());
                }
            }
            M::TriggerKeys { id, entries } => {
                if let Some(keys) = self.trigger_keys().filter(|_| triggers.get(&id).is_some()) {
                    saved(keys.paste(&id, &entries))?;
                    self.triggers_changed();
                }
            }
            M::LinkTriggerKeys { id, keys: chosen } => {
                if let Some(keys) = self.trigger_keys()
                    && let Some(trigger) = triggers.get(&id)
                {
                    saved(keys.link(&trigger, &chosen))?;
                    self.triggers_changed();
                }
            }
            M::ForgetTriggerKey { id, name } => {
                if let Some(keys) = self.trigger_keys() {
                    saved(keys.drop_keys(&id, Some(&name)))?;
                }
                self.triggers_changed();
            }
            M::RunTrigger { id, test, body } => {
                let source = if test == Some(true) { TriggerRunSource::Test } else { TriggerRunSource::Manual };
                triggers.fire(&id, source, body, no_tune(), Vec::new()).await;
            }
            M::CancelTriggerRun { id } => {
                saved(triggers.cancel(&id))?;
            }
            M::SaveTeam { id, team } => {
                let raw = serde_json::to_value(&*team).map_err(|error| error.to_string())?;
                if let Err(error) = teams.save(id.as_deref(), &raw).await {
                    self.reply_error(from, true, error.as_str());
                }
            }
            M::DeleteTeam { id } => {
                self.rest_team_sessions(&teams.remove(&id)).await;
                saved(triggers.pause_launches_of(&id))?;
            }
            M::LaunchTeam { id, task, account } => {
                if let Err(error) = teams.launch(&id, &task, account.as_deref(), &[], false, None).await {
                    self.reply_error(from, true, &error);
                }
            }
            M::TeamSay { run_id, text, images, files } => {
                teams.user_says(&run_id, &text, Attached { images: images.unwrap_or_default(), files: files.unwrap_or_default() }).await;
            }
            M::ApproveTeamMember { run_id, member_id, go, words } => {
                let words = words.unwrap_or_default();
                match go {
                    Some(false) => teams.decline(&run_id, &member_id, &words),
                    _ => teams.approve(&run_id, &member_id, &words).await,
                };
            }
            M::SendBackTeamMember { run_id, member_id, note } => {
                // one that cannot be sent back stays as it is, which the room shows
                let _ = teams.send_back(&run_id, &member_id, &note, None).await;
            }
            M::StopTeamRun { run_id } => self.rest_team_sessions(&teams.end(&run_id)).await,
            M::HaltTeamRun { run_id } => {
                teams.halt(&run_id);
            }
            M::ContinueTeamRun { run_id } => {
                teams.go_on(&run_id).await;
            }
            M::ForgetTeamRun { run_id } => {
                self.forget_team_sessions(&teams.forget(&run_id)).await;
                self.team_keys.borrow_mut().remove(&run_id);
                // a run with no session left open leaves the sections too
                if let Some(app) = self.hub.app() {
                    app.accounts.keep_sections();
                }
            }
            M::RenameTeamRun { run_id, name } => teams.rename(&run_id, &name),
            M::TagTeamRun { run_id, tags } => teams.set_tags(&run_id, &tags, true),
            M::TeamSecrets { run_id, entries } => {
                let Some(app) = self.hub.app() else { return Ok(None) };
                let ids = teams.sessions_of_run(&run_id);
                if !ids.is_empty() {
                    {
                        let mut held = self.team_keys.borrow_mut();
                        let kept = held.entry(run_id).or_default();
                        kept.retain(|old| !entries.iter().any(|entry| entry.name == old.name));
                        kept.extend(entries.iter().cloned());
                    }
                    for id in ids {
                        app.sessions.manager.give_secrets(&id, None, &entries, &KeyConsent::default())?;
                    }
                }
            }
            M::TeamAccount { run_id, account } => {
                let Some(app) = self.hub.app() else { return Ok(None) };
                if has_account(&app, &account) {
                    for id in teams.set_account(&run_id, &account) {
                        app.sessions.manager.set_account(&id, &account, false)?;
                    }
                }
            }
            M::ReopenTeamRun { run_id } => {
                if let Err(text) = self.reopen_for_user(&run_id).await {
                    self.hub.send(&from.page, OwnMessage::Toast { kind: ToastKind::Error, text, r#ref: None, back: None });
                }
            }
            M::RelaunchTeamMember { run_id, member_id } => {
                teams.relaunch(&run_id, &member_id).await;
            }
            M::SkipTeamMember { run_id, member_id } => {
                teams.skip(&run_id, &member_id).await;
            }
            M::AgentRoles { cwd } => {
                let home = &self.hub.home;
                let folder = resolve_allowed_directory(&cwd, &self.hub.config().roots, home);
                let roles = folder.map(|folder| roles_for(&folder, Path::new(home))).unwrap_or_default();
                self.hub.send(&from.page, OwnMessage::AgentRoles { cwd, roles });
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn hello(&self, _hello: &mut Hello, page: &Page) -> Vec<OwnMessage> {
        let mut after = vec![OwnMessage::Automata { state: self.automata.state() }, self.triggers_message(), OwnMessage::Teams { state: self.teams.state() }];
        if page.is_master() || (!page.computer() && self.hub.settings.borrow().preferences.device_permissions.full) {
            after.push(self.places_message());
        }
        after
    }

    fn secrets(&self) -> Vec<String> {
        // the linked keys are the vault's, which masks them itself
        let shelf = self.trigger_keys.borrow().clone();
        let mut entries: Vec<SecretEntry> = shelf.map(|keys| keys.all().iter().flat_map(|(owner, _)| keys.entries(owner)).collect()).unwrap_or_default();
        entries.extend(self.team_keys.borrow().values().flatten().cloned());
        entries.iter().map(|entry| entry.value.expose().to_owned()).collect()
    }

    async fn shutdown(&self) {
        if let Some(timer) = self.places_timer.borrow_mut().take() {
            timer.abort();
        }
        self.automata.stop();
        self.triggers.stop();
        self.teams.stop();
        // the scripts and what they started go before Snowkite does
        self.scripts.stop_all().await;
        // what still waits for a place is kept in its session's queue, and its pipeline agent shows as interrupted, to
        // relaunch
        let waiting = self.wakes.sessions();
        if let Some(app) = self.hub.app() {
            for id in &waiting {
                app.sessions.manager.hold_queue(id);
                self.wakes.flush(id);
            }
        }
        self.teams.cut_off(&waiting);
        self.seats.stop();
    }
}

/// Whether triggers.json holds every trigger there is: it was read or never written, and none was set aside.
fn whole_triggers_file(data: &Path) -> bool {
    // a damaged one is moved aside as it is loaded (base/stored_file.rs): its name is all that is left of it
    let aside = |entry: io::Result<std::fs::DirEntry>| entry.is_ok_and(|entry| entry.file_name().to_string_lossy().starts_with("triggers.json.corrupt-"));
    if std::fs::read_dir(data).is_ok_and(|mut entries| entries.any(aside)) {
        return false;
    }
    // one that could not be moved is still there
    match std::fs::read(data.join("triggers.json")) {
        Ok(text) => serde_json::from_slice::<serde_json::Value>(&text).is_ok(),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

pub(super) fn no_tune() -> RunTune {
    RunTune { model: None, effort: None, provider: None }
}

fn has_account(app: &App, id: &str) -> bool {
    id.is_empty() || app.accounts.claude_accounts().is_some_and(|accounts| accounts.has(id))
}

/// The account a trigger's run starts on: its own, else the automatons' one, else none (the default account, with its
/// fallback).
fn run_account(app: &App, own: &str) -> Option<String> {
    let chosen = if own.is_empty() { app.hub.settings.borrow().preferences.automata_account.clone() } else { own.to_owned() };
    let id = if chosen == "main" { String::new() } else { chosen.clone() };
    (!chosen.is_empty() && has_account(app, &id)).then_some(id)
}

/// What the triggers, the pipelines, the places and the rules are given.
struct Host {
    hub: Rc<Hub>,
}

impl Host {
    fn app(&self) -> Option<Rc<App>> {
        self.hub.app()
    }

    fn allowed(&self, cwd: &str) -> Option<PathBuf> {
        resolve_allowed_directory(cwd, &self.hub.config().roots, &self.hub.home)
    }

    /// A session's state as pipelines and triggers see it: one whose messages wait for a place is about to work.
    fn state_seen(&self, id: &str) -> Option<SessionState> {
        let app = self.app()?;
        let state = app.sessions.manager.state_of(id)?;
        Some(if app.automation.wakes.is_waiting(id) { SessionState::Starting } else { state })
    }

    fn tell(&self, title: &str, text: &str, session_id: &str) {
        self.hub.tell_user(title, text, session_id);
    }

    fn push(&self, title: &str, text: &str, session_id: &str, kind: AttentionKind, instead: Option<&str>) {
        if let Some(app) = self.app() {
            app.devices.push_notice(title, text, session_id, &kind, instead);
        }
    }

    /// Starts what nobody is there to retry once a place is free; the user hears it when none came in time. `refused`:
    /// asked again once the place is there, after a wait that may have lasted hours: why it must not start any more.
    /// The place in the line is taken by the call itself, so that the line is in the order of the calls.
    fn seated(
        &self,
        title: String,
        on_wait: impl FnOnce(usize) + 'static,
        refused: StillWanted,
        start: impl FnOnce(Rc<App>) -> LocalBoxFuture<'static, Result<String, String>> + 'static,
    ) -> LocalBoxFuture<'static, Result<String, String>> {
        let Some(app) = self.app() else { return ready(Err(st().sessions.stopping_no_create.to_owned())).boxed_local() };
        let places = places_of(&self.hub);
        let seat = app.automation.seats.take(move || on_wait(places), Some(refused.clone()), &title);
        let hub = self.hub.clone();
        async move {
            let _seat: Seat = match seat.await {
                Ok(seat) => seat,
                Err(error) => {
                    if let NoSeat::TimedOut(timeout) = &error {
                        hub.tell_user(&title, &timeout.message, "");
                    }
                    return Err(error.to_string());
                }
            };
            if let Some(reason) = refused() {
                return Err(reason);
            }
            start(app).await
        }
        .boxed_local()
    }
}

/// How many places what runs on its own may take, as of now.
fn places_of(hub: &Hub) -> usize {
    shared_places(u32::try_from(hub.config().max_live).unwrap_or(u32::MAX)) as usize
}

/// Starts a session for a trigger or a pipeline, its folder never asked about: nobody is there to answer.
async fn start_unattended(app: &App, options: SessionOptions, started: Started) -> Result<String, String> {
    match app.sessions.start_session(options, started).await {
        Ok((session, _)) => Ok(session.id),
        Err(Refused::TrustNeeded { cwd, .. }) => Err((st().triggers.trust_needed)(&cwd)),
        Err(Refused::Said(why)) => Err(why),
    }
}

impl TriggerHost for Host {
    fn start(&self, trigger: Trigger, prompt: String, on_wait: OnWait, tune: RunTune, choices: Vec<LaunchChoice>) -> LocalBoxFuture<'static, Result<String, String>> {
        let Some(app) = self.app() else { return ready(Err(st().sessions.stopping_no_create.to_owned())).boxed_local() };
        if !trigger.input.team.is_empty() {
            let team = trigger.input.team.clone();
            return async move {
                let on_wait: teams::OnWait = Rc::from(on_wait);
                let run = app.automation.teams.launch(&team, &prompt, None, &choices, true, Some(on_wait)).await?;
                let (error, lead) = {
                    let run = run.borrow();
                    (run.error.clone(), run.lead_session_id.clone())
                };
                match error {
                    Some(error) => Err(error),
                    None => lead.filter(|lead| app.automation.session(lead).is_some()).ok_or_else(|| st().teams.unknown.to_owned()),
                }
            }
            .boxed_local();
        }
        // its keys are in the app's vault, out of reach: no run without them
        let held = app.automation.trigger_keys().map(|keys| keys.names(&trigger.id)).unwrap_or_default();
        let elsewhere = app.automation.elsewhere.borrow();
        if elsewhere.as_ref().and_then(|owners| owners.triggers.get(&trigger.id)).is_some_and(|names| names.iter().any(|name| !held.contains(name))) {
            return ready(Err(st().triggers.keys_elsewhere.to_owned())).boxed_local();
        }
        drop(elsewhere);
        let hub = self.hub.clone();
        let (fired, tuned) = (trigger.clone(), tune.clone());
        // why a run that waited for a place must not start
        let refused: StillWanted = Rc::new(move || {
            let app = hub.app()?;
            let paused = app.hub.settings.borrow().preferences.automata_paused;
            run_refusal(app.automation.triggers.get(&fired.id).as_ref(), &fired, &tuned, paused)
        });
        self.seated(trigger.input.name.clone(), on_wait, refused, move |app| {
            async move {
                let input = &trigger.input;
                // the trigger's model belongs to its own agent: a run moved to another one takes only a model given with it
                let own = app.automation.triggers.get(&trigger.id).and_then(|kept| kept.input.provider);
                let moved = tune.provider.as_ref().is_some_and(|provider| provider.as_str() != own.as_ref().map_or("claude", |own| own.as_str()));
                let model = Some(input.model.clone()).filter(|model| !model.is_empty() && (tune.model.is_some() || !moved));
                let mut options = session_options(input.cwd.clone(), prompt, input.name.clone(), input.permission_mode.clone());
                // without Claude here, what was made for it runs on the default agent, with that agent's own model
                let relay = input.provider.is_none().then(|| crew_agent(None, true, || usual_agent(&app.hub, &app), app.hub.claude().is_some())).flatten();
                relay_refusal(relay.as_ref(), Some(&input.restrict))?;
                let model = model.filter(|_| relay.is_none());
                let provider = input.provider.clone().or(relay);
                match provider {
                    Some(_) => options.provider_model = model,
                    None => options.model = model,
                }
                options.effort = input.effort.0.clone();
                options.account = run_account(&app, &input.account);
                let role = Some(input.role.clone()).filter(|role| !role.is_empty());
                let started = Started {
                    trigger: Some(TriggerTag { id: trigger.id.clone(), name: input.name.clone(), role: role.clone() }),
                    role,
                    allowed_tools: input.allowed_tools.clone(),
                    restrict: Some(input.restrict.clone()),
                    remote: input.remote,
                    caps: Some(Caps { cost: input.max_cost.0, minutes: input.max_minutes.0 }),
                    accounts_browser: input.browser.0.clone(),
                    provider,
                    ..Started::default()
                };
                // read once its place is there, before anything starts: a linked key gone since stops the run
                let entries = app.automation.trigger_keys().map(|keys| keys.for_run(&trigger, None)).transpose()?.unwrap_or_default();
                if input.run_in == Some(RunPlace::Same)
                    && let Some(id) = app.automation.session_to_go_on(&trigger)
                {
                    let manager = &app.sessions.manager;
                    let change = TuneChange {
                        model: options.model.or(options.provider_model),
                        effort: input.effort.0.clone().map(|effort| OrEmpty(Some(effort))),
                        ultracode: None,
                        fast_mode: None,
                        permission_mode: Some(input.permission_mode.clone()),
                        options: None,
                    };
                    manager.tune(&id, change).await?;
                    if let Some(account) = &options.account {
                        manager.set_account(&id, account, false)?;
                    }
                    // the keys of the trigger as it is now, not those of the run before
                    manager.forget_secrets(&id, None)?;
                    if !entries.is_empty() {
                        manager.give_secrets(&id, None, &entries, &KeyConsent::default())?;
                    }
                    manager.renew_run(&id, Caps { cost: input.max_cost.0, minutes: input.max_minutes.0 })?;
                    manager.send(&id, options.text.as_deref().unwrap_or_default(), Vec::new(), Vec::new(), false)?;
                    return Ok(id);
                }
                if input.run_in == Some(RunPlace::Worktree) {
                    options.isolate = Some(Isolate { base: None, worktree: None, pull: None });
                }
                let id = start_unattended(&app, options, started).await?;
                if !entries.is_empty() {
                    app.sessions.manager.give_secrets(&id, None, &entries, &KeyConsent::default())?;
                }
                Ok(id)
            }
            .boxed_local()
        })
    }

    fn session_state(&self, session_id: &str) -> Option<SessionState> {
        self.state_seen(session_id)
    }

    fn run_script(&self, request: ScriptRequest) -> LocalBoxFuture<'static, Result<ScriptResult, ScriptRefused>> {
        match self.app() {
            Some(app) => app.automation.scripts.run(request),
            None => ready(Err(ScriptRefused::Folder(request.cwd))).boxed_local(),
        }
    }

    fn waits_on_answer(&self, session_id: &str) -> bool {
        let Some(session) = self.app().and_then(|app| app.automation.session(session_id)) else { return false };
        let asks = |prompt: &shared::types::PermissionPrompt| prompt.questions.as_ref().is_some_and(|questions| !questions.is_empty()) && prompt.declinable != Some(true);
        session.state == SessionState::Perm && !session.permissions.is_empty() && session.permissions.iter().all(asks)
    }

    fn allowed_folder(&self, cwd: &str) -> Option<String> {
        self.allowed(cwd).map(|folder| folder.to_string_lossy().into_owned())
    }

    fn has_team(&self, id: &str) -> bool {
        self.app().is_some_and(|app| app.automation.teams.get(id).is_some())
    }

    fn paused(&self) -> bool {
        self.hub.settings.borrow().preferences.automata_paused
    }

    fn session_ends(&self) -> Option<HashMap<String, SessionEnd>> {
        let sessions = self.app()?.sessions.manager.list();
        let of_triggers = sessions.into_iter().filter(|session| session.trigger.is_some());
        Some(of_triggers.filter_map(|session| Some((session.id.clone(), SessionEnd { end: session.run_end, state: self.state_seen(&session.id)? }))).collect())
    }

    fn pipeline_run(&self, lead_session_id: &str) -> Option<TriggerPipelineRun> {
        let app = self.app()?;
        let teams = &app.automation.teams;
        let (run, member) = teams.run_of(lead_session_id)?;
        if member != LEAD {
            return None;
        }
        let (id, open) = {
            let run = run.borrow();
            (run.id.clone(), run.ended != Some(true))
        };
        let spent = app.sessions.manager.spent_by_run(&id);
        Some(TriggerPipelineRun { open, working: teams.is_working(&id), spent })
    }

    fn stop_pipeline_run(&self, lead_session_id: &str) {
        let Some(app) = self.app() else { return };
        let Some((run, _)) = app.automation.teams.run_of(lead_session_id) else { return };
        let id = run.borrow().id.clone();
        let mut sessions = app.automation.teams.end(&id);
        let more = app.sessions.manager.sessions_of_run(&id).into_iter().filter(|session| !sessions.contains(session)).collect::<Vec<_>>();
        sessions.extend(more);
        spawn_local(async move { app.automation.rest_team_sessions(&sessions).await });
    }

    fn on_run_end(&self, trigger: &Trigger, run: &TriggerRun) {
        let session = run.session_id.as_deref().and_then(|id| self.app()?.automation.session(id));
        let why = session.and_then(|session| session.error).or_else(|| run.error.clone()).unwrap_or_default();
        let ends = &st().triggers.ends;
        let end = match run.end {
            Some(shared::types::RunEnd::Succeeded) => ends.succeeded,
            Some(shared::types::RunEnd::Errored) => ends.errored,
            Some(shared::types::RunEnd::Limited) => ends.limited,
            Some(shared::types::RunEnd::Capped) => ends.capped,
            _ => ends.unfinished,
        };
        let text = (st().triggers.end_notice)(&trigger.input.name, end, &shared::lists::js::head(&why, 300));
        self.tell(&trigger.input.name, &text, run.session_id.as_deref().unwrap_or_default());
    }

    fn on_held(&self, trigger: &Trigger) {
        self.tell(&trigger.input.name, &(st().triggers.held_notice)(&trigger.input.name), "");
    }

    fn on_script_failed(&self, trigger: &Trigger, run: &TriggerRun) {
        self.tell(&trigger.input.name, &(st().triggers.script_notice)(&trigger.input.name, run.error.as_deref().unwrap_or_default()), "");
    }

    fn on_missed(&self, trigger: &Trigger, at: f64, caught_up: bool) {
        let text = (st().triggers.missed_notice)(&trigger.input.name, &clock_of(at, &self.zone()), caught_up);
        self.tell(&trigger.input.name, &text, "");
    }

    fn on_change(&self) {
        if let Some(app) = self.app() {
            app.automation.triggers_changed();
        }
    }

    fn log(&self, message: &str) {
        self.hub.log(message, None);
    }
}

fn session_options(cwd: String, text: String, name: String, permission_mode: PermissionMode) -> SessionOptions {
    let mut options: SessionOptions = serde_json::from_value(serde_json::json!({ "cwd": cwd })).expect("a session's options");
    (options.text, options.name, options.permission_mode) = (Some(text), Some(name), Some(permission_mode));
    options
}

/// The agent a run, a pipeline's lead or a step works on, none for Claude: the one it names, Claude when its choices are Claude's and
/// it is here, else the user's default.
fn crew_agent(named: Option<Provider>, of_claude: bool, usual: impl FnOnce() -> Provider, claude_found: bool) -> Option<WorkerCli> {
    let on = named.unwrap_or_else(|| if of_claude && claude_found { "claude".to_owned() } else { usual() });
    Some(on).filter(|agent| agent != "claude")
}

/// Why a run made for Claude does not go to another agent: that one would have the tools it is kept from.
fn relay_refusal(relay: Option<&WorkerCli>, restrict: Option<&TriggerRestrict>) -> Result<(), String> {
    match relay {
        Some(agent) if restrict.is_some_and(TriggerRestrict::limits_tools) => Err((st().triggers.limits_need_claude)(&agent_label(agent))),
        _ => Ok(()),
    }
}

impl teams::TeamsHost for Host {
    fn start(&self, asked: StartAsked, on_wait: teams::OnWait) -> LocalBoxFuture<'static, Result<String, String>> {
        let run_id = asked.run.id.clone();
        let hub = self.hub.clone();
        let for_lead = asked.member == LEAD;
        let refused: StillWanted = Rc::new(move || {
            let run = hub.app()?.automation.teams.run(&run_id)?;
            let run = run.borrow();
            // an agent of a stopped run leaves the line, and starts once the run goes on
            let stopped = run.halted == Some(true) && !for_lead;
            (stopped || run.ended == Some(true)).then(|| st().teams.closed_while_waiting.to_owned())
        });
        let title = format!("{} · {}", asked.team.name, asked.name);
        self.seated(
            title,
            move |places| on_wait(places),
            refused,
            move |app| {
                async move {
                    let chosen = match asked.account.as_deref() {
                        None => asked.run.account.clone(),
                        Some("main") => Some(String::new()),
                        Some(own) => Some(own.to_owned()),
                    };
                    let permission_mode = asked.permission_mode.unwrap_or(asked.team.crew.permission_mode.clone());
                    let mut options = session_options(asked.cwd, asked.prompt, asked.name, permission_mode);
                    if let Some(attached) = asked.attached {
                        options.images = Some(attached.images).filter(|images| !images.is_empty());
                        options.files = Some(attached.files).filter(|files| !files.is_empty());
                    }
                    options.fast_mode = asked.fast_mode.then_some(true);
                    let named = asked.provider.is_some();
                    options.ultracode = asked.ultracode.then_some(true);
                    let of_claude = is_of_claude(asked.provider.as_deref(), &asked.model, asked.account.as_deref(), asked.restrict.as_ref(), Some(asked.ultracode));
                    let provider = crew_agent(asked.provider, of_claude, || usual_agent(&app.hub, &app), app.hub.claude().is_some());
                    relay_refusal(provider.as_ref().filter(|_| !named), asked.restrict.as_ref())?;
                    let model = Some(asked.model).filter(|model| !model.is_empty() && (named || provider.is_none()));
                    match provider {
                        Some(_) => options.provider_model = model,
                        None => options.model = model.or_else(|| Some(app.hub.settings.borrow().preferences.model.clone()).filter(|model| !model.is_empty())),
                    }
                    options.effort = asked.effort;
                    options.account = chosen.filter(|account| has_account(&app, account));
                    let mut allowed_tools: Vec<String> = TEAM_TOOLS.iter().map(|tool| format!("mcp__{MCP_SERVER_NAME}__{tool}")).collect();
                    allowed_tools.extend(asked.allowed_tools.unwrap_or_default());
                    let copy = asked.copy.map(|copy| Num(copy as f64));
                    let counted_in = app.automation.run_of_pipeline(&asked.run.id);
                    let started = Started {
                        team: Some(TeamTag { run_id: asked.run.id.clone(), team_id: asked.team.id, name: asked.team.name, member: asked.member, agent: asked.agent, copy }),
                        allowed_tools,
                        role: asked.role,
                        restrict: asked.restrict,
                        provider,
                        run: Some(counted_in),
                        ..Started::default()
                    };
                    let id = start_unattended(&app, options, started).await?;
                    let keys = app.automation.team_keys.borrow().get(&asked.run.id).cloned().unwrap_or_default();
                    if !keys.is_empty()
                        && let Err(error) = app.sessions.manager.give_secrets(&id, None, &keys, &KeyConsent::default())
                    {
                        app.hub.log("teams: cannot give the keys", Some(&error));
                    }
                    Ok(id)
                }
                .boxed_local()
            },
        )
    }

    fn send(&self, session_id: &str, text: &str, attached: Option<&Attached>) -> Result<(), String> {
        let Some(app) = self.app() else { return Ok(()) };
        let attached = attached.cloned().unwrap_or_default();
        let (id, text, manager) = (session_id.to_owned(), text.to_owned(), app.sessions.manager.clone());
        let send: Delivery = Box::new(move || manager.send(&id, &text, attached.images, attached.files, false));
        app.automation.wakes.send(session_id, send, false)
    }

    fn keep_attached(&self, attached: &Attached) -> Result<(Vec<String>, Vec<UploadedFile>), String> {
        let data = self.hub.config().data_dir.clone();
        let folder = attachments_folder(&data);
        let images = attached.images.iter().map(|image| save_attachment(&folder, image).map_err(|error| error.to_string())).collect::<Result<_, _>>()?;
        let uploads = uploads_folder(&data);
        let kept = attached.files.iter().filter_map(|id| {
            let file = upload_path(&uploads, id)?;
            let size = std::fs::metadata(&file).ok()?.len();
            Some(UploadedFile { id: id.clone(), name: file.file_name()?.to_string_lossy().into_owned(), size: Num(size as f64) })
        });
        Ok((images, kept.collect()))
    }

    fn kept_image(&self, name: &str) -> Option<ImageUpload> {
        kept_image(&attachments_folder(&self.hub.config().data_dir), name)
    }

    fn session_state(&self, session_id: &str) -> Option<SessionState> {
        self.state_seen(session_id)
    }

    fn last_words(&self, session_id: &str) -> String {
        self.app().map(|app| app.sessions.manager.last_said(session_id)).unwrap_or_default()
    }

    fn allowed_folder(&self, cwd: &str) -> Option<String> {
        TriggerHost::allowed_folder(self, cwd)
    }

    fn user(&self) -> String {
        self.hub.crew.borrow().self_name().unwrap_or_default()
    }

    fn on_change(&self) {
        let Some(app) = self.app() else { return };
        self.hub.broadcast(OwnMessage::Teams { state: app.automation.teams.state() });
        if app.automation.started.get() {
            for run in app.automation.teams.all_runs() {
                let id = run.borrow().id.clone();
                app.automation.tag_rules.consider_run(&id);
            }
        }
    }

    fn log(&self, message: &str, error: Option<&str>) {
        self.hub.log(message, error);
    }

    fn run_script(&self, request: ScriptRequest) -> LocalBoxFuture<'static, Result<ScriptResult, ScriptRefused>> {
        TriggerHost::run_script(self, request)
    }

    fn pending(&self, session_id: &str) -> Vec<String> {
        let session = self.app().and_then(|app| app.automation.session(session_id));
        session.and_then(|session| session.pending).unwrap_or_default().into_iter().map(|item| item.text).collect()
    }

    fn pull_requests(&self, session_id: &str) -> Vec<PullRequestLink> {
        self.app().and_then(|app| app.automation.session(session_id)).and_then(|session| session.pull_requests).unwrap_or_default()
    }

    fn watch_pull_requests(&self, session_id: &str, repo: Option<&str>) {
        let Some(app) = self.app() else { return };
        let mut links = teams::TeamsHost::pull_requests(self, session_id);
        let mut changed = false;
        for link in &mut links {
            if !link.watched && repo_matches(&link.repo, repo.unwrap_or_default()) {
                (link.watched, changed) = (true, true);
            }
        }
        if changed {
            app.sessions.manager.set_pull_requests(session_id, links);
        }
    }

    fn interrupt(&self, session_id: &str) {
        let Some(app) = self.app() else { return };
        // one still waiting for a place has no turn to cut: it leaves the line, its messages kept for when the pipeline goes on
        if app.automation.wakes.hold(session_id) {
            app.automation.turn_ended(session_id, TurnEnd::Interrupted);
        } else {
            // one with nothing to cut is as asked
            let _ = app.sessions.manager.interrupt(session_id);
        }
    }

    fn unline(&self, session_id: &str) {
        if let Some(app) = self.app() {
            app.automation.wakes.hold(session_id);
        }
    }

    fn reline(&self, session_id: &str) {
        if let Some(app) = self.app() {
            app.automation.wakes.resume(session_id);
        }
    }

    fn in_line(&self, session_id: &str) -> bool {
        self.app().is_some_and(|app| app.automation.wakes.is_waiting(session_id))
    }

    fn news(&self) -> bool {
        self.hub.settings.borrow().preferences.pipeline_news
    }

    fn on_ready(&self, run: &TeamRun, member_id: &str, name: &str, last: Option<(String, String)>) {
        let lead = run.lead_session_id.clone().unwrap_or_default();
        let notice = (st().teams.ready_notice)(name);
        self.hub.tell_screen(&run.team_name, &notice, &lead);
        self.push(&run.team_name, &notice, &lead, AttentionKind::Question, None);
        // the go can also be given from a chat bot, with the user's words
        let ask = self.app().and_then(|app| app.automation.ask_go.borrow().clone());
        if let Some(ask) = ask {
            let tags = run.tags.as_deref().unwrap_or_default();
            let title = std::iter::once(run.team_name.as_str()).chain(tags.iter().map(String::as_str)).collect::<Vec<_>>().join(" ");
            let last = last.as_ref().map(|(from, text)| AskLast { from, text });
            ask(&run.id, member_id, &(st().messengers.go.ask)(&title, name, last));
        }
    }

    fn on_ko(&self, run: &TeamRun, name: &str, reason: &str, halted: bool) {
        let lead = run.lead_session_id.clone().unwrap_or_default();
        let notice = (st().teams.ko_notice)(name, reason, halted);
        self.tell(&run.team_name, &notice, &lead);
        self.push(&run.team_name, &notice, &lead, AttentionKind::Error, Some(&(st().teams.ko_notice)(name, "", halted)));
    }

    fn on_late(&self, run: &TeamRun, name: &str, minutes: f64, halted: bool) {
        let lead = run.lead_session_id.clone().unwrap_or_default();
        let notice = (st().teams.late_notice)(name, minutes, halted);
        self.tell(&run.team_name, &notice, &lead);
        self.push(&run.team_name, &notice, &lead, AttentionKind::Error, None);
    }

    fn agent(&self, id: &str) -> Option<shared::types::TeamRunAgent> {
        let agent = self.hub.agents.borrow().get(id)?;
        serde_json::from_value(serde_json::to_value(&agent).ok()?).ok()
    }

    fn release(&self, session_id: &str) {
        if let Some(app) = self.app() {
            app.sessions.manager.release(session_id);
        }
    }

    fn rest(&self, session_ids: &[String]) {
        let Some(app) = self.app() else { return };
        let ids = session_ids.to_vec();
        spawn_local(async move { app.automation.rest_team_sessions(&ids).await });
    }

    fn dropped(&self, session_id: &str, forgotten: bool) {
        let Some(app) = self.app() else { return };
        let ids = [session_id.to_owned()];
        spawn_local(async move {
            match forgotten {
                true => app.automation.forget_team_sessions(&ids).await,
                false => app.automation.rest_team_sessions(&ids).await,
            }
        });
    }

    fn paused(&self, session_id: &str) -> bool {
        self.app().and_then(|app| app.automation.session(session_id)).is_some_and(|session| session.paused_until.is_some())
    }

    fn capacity(&self) -> Option<usize> {
        usize::try_from(self.hub.config().max_live).ok()
    }
}

impl SeatRoom for Host {
    fn free(&self, wanted: usize) -> i64 {
        self.app().map_or(0, |app| app.sessions.manager.shared_room_for(i64::try_from(wanted).unwrap_or(i64::MAX)))
    }

    fn places(&self) -> usize {
        places_of(&self.hub)
    }

    fn timed_out(&self, minutes: f64, places: usize) -> String {
        let config = self.hub.config();
        (st().triggers.no_seat)(minutes, places as f64, config.max_live as f64 - places as f64, config.max_live_locked)
    }
}

impl WakesHost for Host {
    fn sleeps(&self, session_id: &str) -> bool {
        self.app().is_some_and(|app| app.sessions.manager.sleeps(session_id))
    }

    fn refused(&self, session_id: &str) -> Option<String> {
        self.app().and_then(|app| app.automation.session(session_id)).is_none().then(|| st().teams.unknown.to_owned())
    }

    fn over(&self, session_id: &str) -> bool {
        self.app().and_then(|app| app.automation.teams.run_of(session_id)).is_some_and(|(run, _)| run.borrow().ended == Some(true))
    }

    /// Its name in what waits and what the user is told, a pipeline's agent with its pipeline's.
    fn title(&self, session_id: &str) -> String {
        let session = self.app().and_then(|app| app.automation.session(session_id));
        session.map_or_else(String::new, |session| match &session.team {
            Some(team) => format!("{} · {}", team.name, session.name),
            None => session.name,
        })
    }

    fn on_wait(&self, session_id: &str) {
        if let Some(app) = self.app() {
            app.automation.teams.waits_for_seat(session_id, places_of(&self.hub));
        }
    }

    fn on_lost(&self, session_id: &str, why: &Lost) {
        let text = match why {
            Lost::NoPlace(timeout) => &timeout.message,
            Lost::Failed(error) => error,
        };
        self.tell(&WakesHost::title(self, session_id), text, session_id);
        if let Some(app) = self.app() {
            app.automation.turn_ended(session_id, TurnEnd::Exited);
        }
    }
}

impl ScriptHost for Host {
    fn allowed_folder(&self, cwd: &str) -> Option<PathBuf> {
        self.allowed(cwd)
    }

    fn keys_of(&self, owner: &ScriptOwner, names: &[String], cwd: &Path) -> Result<Vec<SecretEntry>, String> {
        let Some(app) = self.app() else { return Ok(Vec::new()) };
        Ok(match owner {
            ScriptOwner::Trigger(id) => match app.automation.triggers.get(id).zip(app.automation.trigger_keys()) {
                Some((trigger, keys)) => keys.for_run(&trigger, Some(names))?,
                None => Vec::new(),
            },
            // what the user gave the run comes first, then what they saved for this project or for every session
            ScriptOwner::Run(id) => {
                let mut keys = app.automation.team_keys.borrow().get(id).cloned().unwrap_or_default();
                if let Some(vault) = app.automation.vault.borrow().clone() {
                    let project = project_of(cwd).to_string_lossy().into_owned();
                    keys.extend(names.iter().filter_map(|name| vault.lookup(name, &project).map(|found| SecretEntry { name: name.clone(), value: found.value, scope: None })));
                }
                keys
            }
        })
    }
}

impl TagRuleDeps for Host {
    fn rules(&self) -> Option<TagRules> {
        self.hub.settings.borrow().preferences.tag_rules.clone()
    }

    fn sessions(&self) -> Vec<SessionInfo> {
        self.app().map(|app| app.sessions.manager.list()).unwrap_or_default()
    }

    fn set_tags(&self, session_id: &str, tags: Vec<String>) {
        if let Some(app) = self.app()
            && let Err(error) = app.sessions.manager.set_tags(session_id, &tags, false)
        {
            self.hub.log("cannot tag a session by its rules", Some(&error));
        }
    }

    fn runs(&self) -> Vec<TeamRun> {
        self.app().map(|app| app.automation.teams.all_runs().iter().map(|run| run.borrow().clone()).collect()).unwrap_or_default()
    }

    fn run(&self, run_id: &str) -> Option<TeamRun> {
        self.app()?.automation.teams.run(run_id).map(|run| run.borrow().clone())
    }

    fn members(&self, run_id: &str) -> Vec<SessionInfo> {
        self.app().map(|app| app.sessions.manager.list_of_run(run_id)).unwrap_or_default()
    }

    fn set_run_tags(&self, run_id: &str, tags: Vec<String>) {
        if let Some(app) = self.app() {
            app.automation.teams.set_tags(run_id, &tags, false);
        }
    }

    fn sections(&self) -> Option<ListSections> {
        self.hub.settings.borrow().preferences.list_sections.clone()
    }

    fn save_sections(&self, sections: ListSections) -> LocalBoxFuture<'_, Result<(), String>> {
        let changes = PartialPreferences { list_sections: Some(sections), ..PartialPreferences::default() };
        let done = self.hub.settings.borrow_mut().update(changes, None).map_err(|error| error.to_string());
        let message = {
            let settings = self.hub.settings.borrow();
            OwnMessage::Preferences {
                preferences: Box::new(settings.preferences.clone()),
                roots: self.hub.config().roots.iter().map(|root| root.to_string_lossy().into_owned()).collect(),
                onboarded: settings.onboarded,
                claude_defaults: self.hub.claude_defaults.borrow().clone(),
            }
        };
        self.hub.broadcast(message);
        ready(done).boxed_local()
    }

    fn relative(&self, folder: &str) -> String {
        home_relative_path(&self.hub.home, folder)
    }

    fn log(&self, message: &str, error: &str) {
        self.hub.log(message, Some(error));
    }
}

impl AutomataDeps for Host {
    fn folder(&self) -> String {
        self.hub.settings.borrow().preferences.automata_folder.clone()
    }

    fn home(&self) -> PathBuf {
        PathBuf::from(&self.hub.home)
    }

    fn broadcast(&self, message: ServerMessage) {
        self.hub.broadcast(message.message);
    }

    fn log(&self, message: &str, error: &str) {
        self.hub.log(message, Some(error));
    }
}

impl Hooks for Host {
    fn run(&self, id: String, token: Secret, body: String, delivery: Option<String>) -> LocalBoxFuture<'static, HookOutcome> {
        let Some(app) = self.app() else { return ready(HookOutcome::Unknown).boxed_local() };
        let triggers = app.automation.triggers();
        let Some(trigger) = triggers.hook(&id, token.expose()) else { return ready(HookOutcome::Unknown).boxed_local() };
        // the call's own model, effort and account for some agents, read only when the trigger allows it, and checked
        // before anything starts
        let input = &trigger.input;
        let picked = hook_choices(&input.team, input.launch_choices, &body, &app.accounts.list(), |team, choices| app.automation.teams.check_choices(team, choices));
        let choices = match picked {
            Ok(choices) => choices,
            Err(why) => return ready(HookOutcome::Refused(why)).boxed_local(),
        };
        let fired: LocalBoxFuture<'static, TriggerRun> = triggers.deliver(&trigger.id, body, choices, delivery);
        async move {
            let outcome: TriggerRunOutcome = fired.await.outcome;
            HookOutcome::Run(outcome)
        }
        .boxed_local()
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;
    use std::time::Duration;

    use futures_util::StreamExt;
    use futures_util::future::LocalBoxFuture;
    use serde_json::{Value, json};
    use shared::automation::teams::{default_team, is_of_claude};
    use shared::automation::triggers::default_trigger;
    use shared::types::{ClientMessage, Secret, SecretEntry, TeamInput, TeamMember, Trigger, TriggerInput, TriggerKind, TriggerRunSource};
    use tokio::io::{DuplexStream, duplex};
    use tokio::task::LocalSet;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::protocol::Role;

    use super::{crew_agent, no_tune, st};
    use crate::app::App;
    use crate::app::areas::{Area, Asker};
    use crate::app::hub::Page;
    use crate::app::tests::app as test_app;
    use crate::base::environment::Environment;
    use crate::keys::app_port::AppPort;
    use crate::keys::vault::{Cipher, Vault};
    use crate::web::http::sides::HookOutcome;
    use crate::web::http::socket;
    use crate::web::security::Principal;

    struct Screen(WebSocketStream<DuplexStream>);

    impl Screen {
        async fn next(&mut self) -> Value {
            let message = tokio::time::timeout(Duration::from_secs(5), self.0.next()).await.expect("a message").expect("connected").unwrap();
            match message {
                Message::Text(text) => serde_json::from_str(&text).unwrap(),
                other => panic!("{other:?}"),
            }
        }

        /// The next message of this kind, whatever came before it.
        async fn of(&mut self, kind: &str) -> Value {
            loop {
                let message = self.next().await;
                if message["t"] == kind {
                    return message;
                }
            }
        }
    }

    async fn page(app: &Rc<App>) -> (Asker, Screen) {
        let (near, far) = duplex(1 << 20);
        let (client, _) = socket::open(WebSocketStream::from_raw_socket(socket::Metered::new(near), Role::Server, None).await);
        let page: Rc<Page> = app.hub.join(client, &Principal::Master, false, "127.0.0.1".to_owned());
        (Asker { page, from_device: false }, Screen(WebSocketStream::from_raw_socket(far, Role::Client, None).await))
    }

    /// An app whose folders are all under `folder`, started as far as this area.
    async fn started(folder: &std::path::Path) -> Rc<App> {
        let app = test_app(folder);
        app.hub.settings.borrow_mut().preferences.roots = vec![folder.to_string_lossy().into_owned()];
        app.hub.apply_settings();
        app.automation.start().await.unwrap();
        app.automation.loaded().await;
        app
    }

    async fn on_a_folder<F: Future<Output = ()>>(test: impl FnOnce(std::path::PathBuf) -> F) {
        let folder = tempfile::tempdir().unwrap();
        let path = std::fs::canonicalize(folder.path()).unwrap();
        LocalSet::new().run_until(test(path)).await;
    }

    async fn says(app: &App, from: &Asker, message: ClientMessage) {
        assert!(app.automation.handle(message, from).await.unwrap().is_none(), "left unanswered");
    }

    fn input(folder: &std::path::Path, name: &str) -> TriggerInput {
        let mut input = default_trigger();
        input.name = name.to_owned();
        input.cwd = folder.to_string_lossy().into_owned();
        input.prompt = "Tidy the notes.".to_owned();
        input.kind = TriggerKind::Webhook;
        input
    }

    async fn saved_trigger(app: &App, from: &Asker, folder: &std::path::Path) -> Trigger {
        says(app, from, ClientMessage::SaveTrigger { id: None, trigger: Box::new(input(folder, "Chore")) }).await;
        app.automation.triggers().list().pop().unwrap()
    }

    #[test]
    fn the_lead_and_the_steps_work_on_the_default_agent_unless_they_say_otherwise() {
        let on = |named: Option<&str>, model: &str, usual: &str, claude: bool| {
            let of_claude = is_of_claude(named, model, None, None, None);
            crew_agent(named.map(str::to_owned), of_claude, || usual.to_owned(), claude)
        };
        let codex = Some("codex".to_owned());
        assert_eq!([on(None, "", "codex", true), on(None, "", "claude", true)], [codex.clone(), None]);
        assert_eq!(on(None, "opus", "codex", true), None, "it names a model of Claude");
        assert_eq!(on(None, "opus", "codex", false), codex, "Claude is not here");
        assert_eq!([on(Some("claude"), "", "codex", true), on(Some("claude"), "", "codex", false)], [None, None], "asked for, even missing");
        assert_eq!(on(Some("gemini"), "", "codex", true), Some("gemini".to_owned()));
    }

    #[tokio::test]
    async fn a_lead_on_an_agent_that_is_not_here_says_so() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let mut team = default_team();
            (team.name, team.cwd, team.lead.name) = ("Ship".to_owned(), folder.to_string_lossy().into_owned(), "Nora".to_owned());
            team.lead.provider = Some("codex".to_owned());
            team.members = vec![
                serde_json::from_value::<TeamMember>(json!({ "id": "m1", "name": "Ana", "job": "", "command": "", "prompt": "Go", "model": "", "effort": "", "after": [] }))
                    .unwrap(),
            ];
            let team = app.automation.teams().save(None, &json!(team)).await.unwrap();
            let run = app.automation.teams().launch(&team.id, "Go", None, &[], false, None).await.unwrap();
            assert_eq!(run.borrow().error.as_deref(), Some((st().sessions.provider_missing)("Codex").as_str()));
        })
        .await;
    }

    fn key(value: &str) -> SecretEntry {
        SecretEntry { name: "API_TOKEN".to_owned(), value: Secret::from(value.to_owned()), scope: None }
    }

    #[tokio::test]
    async fn saves_a_trigger_from_the_page() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let (from, mut screen) = page(&app).await;
            says(&app, &from, ClientMessage::SaveTrigger { id: None, trigger: Box::new(input(&folder, "Chore")) }).await;
            assert_eq!(screen.of("triggers").await["state"]["triggers"][0]["name"], "Chore");
            let saved = std::fs::read_to_string(folder.join("triggers.json")).unwrap();
            assert!(saved.contains("Chore"), "{saved}");
        })
        .await;
    }

    #[tokio::test]
    async fn a_new_page_is_told_the_automatons_the_triggers_the_pipelines_and_the_places() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let (from, _screen) = page(&app).await;
            let mut hello = app.hello_of_the_server();
            let after = app.automation.hello(&mut hello, &from.page);
            let kinds: Vec<String> = after.iter().map(|message| serde_json::to_value(message).unwrap()["t"].as_str().unwrap().to_owned()).collect();
            assert_eq!(kinds, ["automata", "triggers", "teams", "places"]);
        })
        .await;
    }

    #[tokio::test]
    async fn a_trigger_or_a_pipeline_that_cannot_be_kept_is_said_to_the_page_that_asked() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let (from, mut screen) = page(&app).await;
            let outside = input(std::path::Path::new("/"), "Chore");
            says(&app, &from, ClientMessage::SaveTrigger { id: None, trigger: Box::new(outside) }).await;
            assert_eq!(screen.of("triggerError").await["error"], "folder");
            let mut team: TeamInput = TeamInput { name: "Build".to_owned(), cwd: "/".to_owned(), ..default_team() };
            team.lead.name = "Paula".to_owned();
            says(&app, &from, ClientMessage::SaveTeam { id: None, team: Box::new(team) }).await;
            assert_eq!(screen.of("teamError").await["error"], "folder");
        })
        .await;
    }

    #[tokio::test]
    async fn a_webhook_call_that_names_no_trigger_starts_nothing() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let (from, _screen) = page(&app).await;
            let trigger = saved_trigger(&app, &from, &folder).await;
            let web = app.automation.web().unwrap();
            let call = |id: &str, token: &str| web.run(id.to_owned(), Secret::from(token.to_owned()), String::new(), None);
            assert!(matches!(call("nobody", trigger.token.expose()).await, HookOutcome::Unknown));
            assert!(matches!(call(&trigger.id, "wrong").await, HookOutcome::Unknown));
            assert!(app.automation.triggers().recent_runs().is_empty());
        })
        .await;
    }

    /// A saved API account has its key and no sign-in: a call that names it is taken, as the pages show it.
    #[tokio::test]
    async fn a_webhook_call_may_name_a_saved_api_account() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            app.accounts.start().await.unwrap();
            let (from, _screen) = page(&app).await;
            let add = json!({ "t": "addApiAccount", "name": "API", "key": "made-up", "api": { "provider": "custom", "url": "https://llm.invalid", "region": "", "models": { "opus": "big", "sonnet": "medium", "haiku": "small" }, "budget": 20 } });
            app.hear(&from.page, add.to_string());
            for _ in 0..50 {
                tokio::task::yield_now().await;
            }
            let mut team: TeamInput = TeamInput { name: "Build".to_owned(), cwd: folder.to_string_lossy().into_owned(), ..default_team() };
            team.lead.name = "Paula".to_owned();
            team.members = vec![serde_json::from_value(json!({ "id": "ada", "name": "Ada", "job": "", "command": "", "prompt": "", "model": "", "effort": "", "after": [] })).unwrap()];
            says(&app, &from, ClientMessage::SaveTeam { id: None, team: Box::new(team) }).await;
            let mut trigger = input(&folder, "Chore");
            trigger.team = app.automation.teams().state().teams[0].id.clone();
            trigger.launch_choices = true;
            says(&app, &from, ClientMessage::SaveTrigger { id: None, trigger: Box::new(trigger) }).await;
            let trigger = app.automation.triggers().list().pop().unwrap();
            let body = json!({ "members": [{ "name": "Ada", "account": "API" }] }).to_string();
            let answer = app.automation.web().unwrap().run(trigger.id.clone(), Secret::from(trigger.token.expose().to_owned()), body, None).await;
            let refused = match answer {
                HookOutcome::Refused(why) => why,
                _ => String::new(),
            };
            assert_eq!(refused, "");
        })
        .await;
    }

    #[tokio::test]
    async fn the_keys_of_a_trigger_are_named_to_the_pages_and_masked_everywhere() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let (from, mut screen) = page(&app).await;
            let trigger = saved_trigger(&app, &from, &folder).await;
            let id = trigger.id.clone();
            says(&app, &from, ClientMessage::TriggerKeys { id: id.clone(), entries: vec![key("made-up-4242")] }).await;
            let told = loop {
                let told = screen.of("triggers").await;
                if told["state"]["keys"][&id] == json!(["API_TOKEN"]) {
                    break told.to_string();
                }
            };
            assert!(!told.contains("made-up-4242"), "{told}");
            assert!(app.known_secrets().iter().any(|secret| secret == "made-up-4242"));
            says(&app, &from, ClientMessage::ForgetTriggerKey { id: id.clone(), name: "API_TOKEN".to_owned() }).await;
            assert!(app.automation.trigger_keys().unwrap().names(&id).is_empty());
            says(&app, &from, ClientMessage::TriggerKeys { id: id.clone(), entries: vec![key("made-up-4242")] }).await;
            says(&app, &from, ClientMessage::DeleteTrigger { id: id.clone() }).await;
            assert!(app.automation.trigger_keys().unwrap().names(&id).is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn a_trigger_whose_keys_are_in_a_vault_out_of_reach_does_not_run_without_them() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let (from, _screen) = page(&app).await;
            let id = saved_trigger(&app, &from, &folder).await.id;
            std::fs::write(folder.join("vault-keys.json"), json!({ "triggers": { &id: ["API_TOKEN"] }, "mods": {} }).to_string()).unwrap();
            // Snowkite again, without its app
            let again = started(&folder).await;
            let run = again.automation.triggers().fire(&id, TriggerRunSource::Manual, None, no_tune(), Vec::new()).await;
            assert_eq!(run.error.as_deref(), Some(crate::i18n::st().triggers.keys_elsewhere));
        })
        .await;
    }

    #[tokio::test]
    async fn a_run_starts_with_the_saved_keys_linked_to_its_trigger_or_not_at_all() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let (from, mut screen) = page(&app).await;
            let id = saved_trigger(&app, &from, &folder).await.id;
            let vault = vault(&folder).await;
            app.automation.use_vault(vault.clone()).await;
            let saved = vault.set("API_TOKEN", shared::types::VaultScope::All, &Secret::from("made-up-4242".to_owned())).unwrap();
            says(&app, &from, ClientMessage::LinkTriggerKeys { id: id.clone(), keys: vec![saved.clone()] }).await;
            let told = loop {
                let told = screen.of("triggers").await;
                if told["state"]["links"][&id] == json!([{ "name": "API_TOKEN", "scope": "all" }]) {
                    break told.to_string();
                }
            };
            assert!(!told.contains("made-up-4242"), "{told}");
            assert!(app.automation.trigger_has_keys(&id));
            vault.remove(&saved);
            let run = app.automation.triggers().fire(&id, TriggerRunSource::Manual, None, no_tune(), Vec::new()).await;
            assert_eq!(run.error, Some((crate::i18n::st().triggers.linked_keys)(&["API_TOKEN".to_owned()])));
            says(&app, &from, ClientMessage::DeleteTrigger { id: id.clone() }).await;
            assert!(vault.linked_names().is_empty(), "the link goes with the trigger");
        })
        .await;
    }

    struct Plain;

    impl Cipher for Plain {
        fn seal(&self, text: Secret) -> LocalBoxFuture<'static, Result<String, String>> {
            let sealed = format!("sealed:{}", text.expose());
            Box::pin(async move { Ok(sealed) })
        }
        fn open(&self, sealed: Vec<String>) -> LocalBoxFuture<'static, Vec<Option<Secret>>> {
            let opened = sealed.iter().map(|each| each.strip_prefix("sealed:").map(|value| Secret::from(value.to_owned()))).collect();
            Box::pin(async move { opened })
        }
    }

    async fn vault(folder: &std::path::Path) -> Rc<Vault> {
        Vault::open(&folder.join("vault.json"), Rc::new(Plain), shared::types::KeysStorage::Keychain, Box::new(|| 0), Box::new(|_| {})).await
    }

    #[tokio::test]
    async fn once_the_vault_is_open_the_triggers_keys_are_kept_there() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let (from, _screen) = page(&app).await;
            let id = saved_trigger(&app, &from, &folder).await.id;
            says(&app, &from, ClientMessage::TriggerKeys { id: id.clone(), entries: vec![key("made-up-4242")] }).await;
            let vault = vault(&folder).await;
            app.automation.use_vault(vault.clone()).await;
            assert!(!folder.join("trigger-keys.json").exists(), "the file went into the vault");
            assert_eq!(app.automation.trigger_keys().unwrap().names(&id), ["API_TOKEN"]);
            assert_eq!(vault.list().len(), 1);
            assert!(std::fs::read_to_string(folder.join("vault-keys.json")).unwrap().contains(&id));
        })
        .await;
    }

    #[tokio::test]
    async fn a_damaged_triggers_file_does_not_cost_the_triggers_their_keys() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let (from, _screen) = page(&app).await;
            let id = saved_trigger(&app, &from, &folder).await.id;
            says(&app, &from, ClientMessage::TriggerKeys { id: id.clone(), entries: vec![key("made-up-4242")] }).await;
            std::fs::write(folder.join("triggers.json"), "{ broken").unwrap();
            // the file is set aside at this start, and only missing at the next one
            for _ in 0..2 {
                let again = started(&folder).await;
                assert_eq!(again.automation.trigger_keys().unwrap().names(&id), ["API_TOKEN"]);
            }
            // a trigger saved since writes the file again: the one set aside still has its keys to get back
            let again = started(&folder).await;
            saved_trigger(&again, &from, &folder).await;
            assert_eq!(started(&folder).await.automation.trigger_keys().unwrap().names(&id), ["API_TOKEN"]);
        })
        .await;
    }

    #[tokio::test]
    async fn a_vault_opened_before_the_triggers_are_read_keeps_their_keys() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let (from, _screen) = page(&app).await;
            let id = saved_trigger(&app, &from, &folder).await.id;
            says(&app, &from, ClientMessage::TriggerKeys { id: id.clone(), entries: vec![key("made-up-4242")] }).await;
            let again = test_app(&folder);
            again.automation.use_vault(vault(&folder).await).await;
            again.automation.start().await.unwrap();
            assert_eq!(again.automation.trigger_keys().unwrap().names(&id), ["API_TOKEN"]);
            assert!(!folder.join("trigger-keys.json").exists(), "the file went into the vault");
        })
        .await;
    }

    /// the accounts area starts first: it opens the vault and moves the triggers' keys into it
    #[tokio::test]
    async fn the_triggers_keys_are_read_from_the_vault_the_accounts_opened() {
        on_a_folder(|folder| async move {
            let env = Environment::from([
                ("OFFICE_DIR".to_owned(), folder.to_string_lossy().into_owned()),
                ("OPEN_SPACE_VAULT".to_owned(), folder.join("outside/vault.json").to_string_lossy().into_owned()),
                ("OPEN_SPACE_VAULT_STORAGE".to_owned(), "keychain".to_owned()),
            ]);
            let app = crate::app::tests::app_from(&folder, env, Some(AppPort::new(std::io::empty(), std::io::sink()).0), Vec::new());
            app.accounts.start().await.unwrap();
            app.automation.start().await.unwrap();
            let kept = shared::types::VaultScope::Trigger { id: "nightly".to_owned() };
            app.accounts.vault().expect("the app's vault").set("API_TOKEN", kept, &Secret::from("made-up-4242".to_owned()));
            assert_eq!(app.automation.trigger_keys().unwrap().names("nightly"), ["API_TOKEN"]);
        })
        .await;
    }

    #[tokio::test]
    async fn a_vault_opened_after_the_start_forgets_the_keys_of_deleted_triggers() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let vault = vault(&folder).await;
            let gone = shared::types::VaultScope::Trigger { id: "gone".to_owned() };
            vault.set("API_TOKEN", gone, &Secret::from("made-up-4242".to_owned()));
            app.automation.use_vault(vault.clone()).await;
            assert!(vault.list().is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn an_old_crews_member_finds_its_agent_in_the_library() {
        on_a_folder(|folder| async move {
            let old = json!({ "teams": [{ "id": "abcdefgh12", "name": "Build", "cwd": folder, "permissionMode": "auto", "lead": { "name": "Paula", "prompt": "", "model": "", "effort": "" },
                "members": [{ "id": "ada", "name": "Ada", "job": "", "command": "", "prompt": "", "model": "", "effort": "", "after": [], "agent": "Momo" }] }], "runs": [] });
            std::fs::write(folder.join("teams.json"), old.to_string()).unwrap();
            let app = test_app(&folder);
            let fields = serde_json::from_value(json!({ "id": "abc123abc123", "name": "Momo", "role": "Dev", "prompt": "Write it.", "model": "", "effort": "", "skills": [] })).unwrap();
            app.hub.agents.borrow_mut().create(fields).unwrap();
            let id = app.hub.agents.borrow().list().iter().find(|each| each.agent.name == "Momo").unwrap().agent.id.clone();
            app.automation.start().await.unwrap();
            let members: Vec<TeamMember> = app.automation.teams().list().pop().expect("the pipeline").input.members;
            assert_eq!(members[0].agent.as_deref(), Some(id.as_str()));
        })
        .await;
    }

    #[tokio::test]
    async fn a_run_keeps_what_its_library_agent_was() {
        on_a_folder(|folder| async move {
            let app = started(&folder).await;
            let preset = app.hub.agents.borrow().list().remove(0);
            let kept = crate::automation::teams::TeamsHost::agent(&super::Host { hub: app.hub.clone() }, &preset.agent.id);
            assert_eq!(kept.map(|kept| kept.prompt), Some(preset.agent.prompt));
        })
        .await;
    }
}
