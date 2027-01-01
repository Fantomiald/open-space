//! What the MCP tools reach of Snowkite.

use std::path::Path;
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use serde_json::Value;
use shared::accounts::app::shared_places;
use shared::accounts::browser::kept_sites_of;
use shared::accounts::providers::agent_clis;
use shared::automation::scripts::same_script;
use shared::automation::teams::{keeps_scripts, parse_team_input};
use shared::automation::triggers::{changed_fields, default_trigger, is_role_name, parse_trigger_input};
use shared::types::{
    AccountsBrowser, Agent, AgentRole, Dashboard, FollowMode, LaunchChoice, LibraryAgent, ListSections, ModInfo, ModSettings, OwnMessage, PartialPreferences, PermissionDecision,
    PermissionMode, Preferences, PullRequestLink, RunTune, SessionInfo, SessionOptions, SessionSender, Team, TeamError, TeamRun, Trigger, TriggerAuthor, TriggerError, TriggerRun,
    TriggerRunSource, TuneChange, WorkerCli, WorkerInfo,
};
use shared::types::{CatalogMod, MachineKnown, ModAnswer, ResultCheck};

use crate::agents::specs::labels::agent_label;
use crate::app::App;
use crate::app::areas::sessions::{NotShown, usual_agent};
use crate::app::hub::Hub;
use crate::automation::teams::{Lot, SendBackError, VerdictError};
use crate::base::json::Json;
use crate::claude::stream::result_card::ResultRequest;
use crate::files::guard::attachments::attachments_folder;
use crate::files::guard::hidden::{hidden_paths, is_hidden_path};
use crate::files::guard::paths::{real_path, resolve_allowed_directory, resolve_inside};
use crate::files::guard::uploads::uploads_folder;
use crate::files::guard::wallpapers::{MAX_WALLPAPER_BYTES, save_wallpaper, wallpapers_folder};
use crate::git::changes::pull_requests::Asked;
use crate::i18n::{TriggerAuthor as Author, st};
use crate::mcp::server::{
    Accounts, ApiFuture, Bot, BrowserSwitch, Caller, CardRefused, CreatedMod, DelegateRequest, Delegated, LostTags, MacApps, OpenSpaceApi, Places, PullRequestAsked,
    SendBackRefusal, SessionAgent, SimulatorApi, StartOptions, TeamGone, TeamSaid, VerdictRefusal, mcp_settings, names_claude,
};
use crate::mods::ModKind;
use crate::sessions::manager::RewindPreview;
use crate::sessions::manager::{Refused, SessionManager, Started};
use crate::sessions::session::Hold;
use crate::sessions::store::shared_memory::SharedNotes;
use crate::settings::agent_roles::roles_for;
use crate::settings::preferences::parse_preferences;
use crate::tools::catalog::TOOLS;

pub(super) struct Api {
    pub hub: Rc<Hub>,
}

fn gone() -> String {
    st().server.stopping_retry.to_owned()
}

/// A new trigger works on the agent the user works with: left out, it would be on Claude, which may not even be here. One
/// that names something of Claude's stays on it while it can, and one kept from tools goes nowhere else.
pub(super) fn on_usual_agent(raw: &mut Json, agent: &str, claude_found: bool) -> Result<(), String> {
    let pipeline = raw.get("team").and_then(Value::as_str).is_some_and(|team| !team.is_empty());
    if agent == "claude" || pipeline || raw.contains_key("provider") || (names_claude(raw) && claude_found) {
        return Ok(());
    }
    let keeps_from = |key: &str| raw.get("restrict").and_then(|restrict| restrict.get(key)).and_then(Value::as_array).is_some_and(|names| !names.is_empty());
    if keeps_from("tools") || keeps_from("mcpServers") {
        return Err((st().triggers.limits_need_claude)(&agent_label(agent)));
    }
    for only_claude in ["model", "effort", "account", "restrict"] {
        raw.shift_remove(only_claude);
    }
    raw.insert("provider".to_owned(), agent.into());
    raw.insert("remote".to_owned(), false.into());
    Ok(())
}

fn done<'a, T: 'a>(answer: Result<T, String>) -> ApiFuture<'a, T> {
    ready(answer).boxed_local()
}

impl Api {
    /// The app: the tools are only reached through the server, which holds it.
    fn app(&self) -> Rc<App> {
        self.hub.app().expect("a tool is called while the server runs")
    }

    fn manager(&self) -> Rc<SessionManager> {
        self.app().sessions.manager.clone()
    }

    fn mods_kept(&self) -> Result<Rc<crate::mods::Mods>, String> {
        self.app().mods.mods()
    }

    /// Changes these settings, checked already, and tells every page.
    fn apply(&self, changes: PartialPreferences) -> LocalBoxFuture<'static, Result<(), String>> {
        let app = self.app();
        async move { app.accounts.apply_preferences(changes).await }.boxed_local()
    }

    /// The user is told what an agent did to their automatons.
    fn tell(&self, name: &str, notice: fn(&str, &str) -> String, by: &TriggerAuthor) {
        let (kind, who) = match by {
            TriggerAuthor::Session { name } => ("session", name.as_str()),
            TriggerAuthor::Messenger { name } => ("messenger", name.as_str()),
            TriggerAuthor::External => ("external", ""),
            TriggerAuthor::Page => ("page", ""),
            TriggerAuthor::Restore => ("restore", ""),
        };
        let author = (st().triggers.author)(Author { kind, name: who });
        self.hub.tell_user(name, &notice(name, &author), "");
    }

    fn save_trigger_now(&self, id: Option<&str>, mut raw: Json, by: &TriggerAuthor) -> Result<Result<Trigger, TriggerError>, String> {
        let triggers = self.app().automation.triggers();
        let base = id.and_then(|id| triggers.get(id));
        if id.is_some() && base.is_none() {
            return Ok(Err(TriggerError::Unknown));
        }
        let before = base.as_ref().map_or_else(default_trigger, |base| base.input.clone());
        if base.is_none() && !matches!(by, TriggerAuthor::Page | TriggerAuthor::Restore) {
            on_usual_agent(&mut raw, &usual_agent(&self.hub, &self.app()), self.hub.claude().is_some())?;
        }
        let input = match parse_trigger_input(&Value::Object(raw), &before) {
            Ok(input) => input,
            Err(error) => return Ok(Err(error)),
        };
        // the second lock on a command, whatever the tools let through: only the scripts there were are saved
        if !same_script(input.script.as_ref(), base.as_ref().and_then(|base| base.input.script.as_ref())) {
            return Ok(Err(TriggerError::Script));
        }
        // an agent never sets bypassPermissions or dontAsk: parse_trigger_input only knows the modes Snowkite offers
        let saved = triggers.save(id, input, Some(by.clone())).map_err(|error| error.to_string())?;
        if let Ok(trigger) = &saved {
            match &base {
                Some(base) if !changed_fields(&base.input, &trigger.input).is_empty() => self.tell(&base.input.name, st().triggers.changed_notice, by),
                Some(_) => {}
                None => self.tell(&trigger.input.name, st().triggers.created_notice, by),
            }
        }
        Ok(saved)
    }

    fn delete_trigger_now(&self, id: &str, by: TriggerAuthor) -> Result<bool, String> {
        let app = self.app();
        let triggers = app.automation.triggers();
        let Some(gone) = triggers.get(id) else { return Ok(false) };
        triggers.remove(id, by.clone()).map_err(|error| error.to_string())?;
        if let Some(keys) = app.automation.trigger_keys() {
            keys.drop_keys(id, None).map_err(|error| error.to_string())?;
        }
        self.tell(&gone.input.name, st().triggers.deleted_notice, &by);
        Ok(true)
    }

    fn open_session(&self, options: StartOptions) -> ApiFuture<'static, SessionInfo> {
        let app = self.app();
        let default = app.hub.settings.borrow().preferences.clone();
        let mode = match options.permission_mode.as_deref() {
            None => Some(default.permission_mode),
            Some(asked) => Some(PermissionMode::from(asked)).filter(|mode| !matches!(mode, PermissionMode::Other(_))),
        };
        let Some(mode) = mode else { return done(Err(st().triggers.errors.mode.to_owned())) };
        let role = options.role.filter(|role| !role.is_empty());
        if role.as_deref().is_some_and(|role| !is_role_name(role)) {
            return done(Err(st().triggers.errors.role.to_owned()));
        }
        let mut session: SessionOptions = serde_json::from_value(serde_json::json!({ "cwd": options.cwd })).expect("a session's options");
        session.text = Some(options.prompt);
        session.permission_mode = Some(mode);
        session.effort = options.effort;
        session.isolate = options.isolate.then(|| serde_json::from_value(serde_json::json!({})).expect("a branch of its own"));
        session.resume_id = options.resume_id.filter(|id| !id.is_empty());
        session.account = options.account;
        session.name = options.name.filter(|name| !name.is_empty());
        let model = options.model.filter(|model| !model.is_empty());
        match options.provider {
            Some(_) => session.provider_model = model,
            None => session.model = model.or_else(|| Some(default.model).filter(|model| !model.is_empty())),
        }
        let started = Started {
            role,
            remote: options.remote,
            spawned: true,
            spawned_by: options.spawned_by,
            afterwards: options.afterwards,
            provider: options.provider,
            from_run: options.from_run,
            ..Started::default()
        };
        async move {
            match app.sessions.start_session(session, started).await {
                Ok((session, _)) => Ok(session),
                Err(Refused::TrustNeeded { cwd, .. }) => Err((st().triggers.trust_needed)(&cwd)),
                Err(Refused::Said(why)) => Err(why),
            }
        }
        .boxed_local()
    }

    /// A file a session may send: of an allowed folder, or one the user sent, never one Snowkite keeps to itself.
    fn sendable(&self, file: &str) -> Option<std::path::PathBuf> {
        let config = self.hub.config();
        let path = Path::new(file);
        if !path.is_absolute() {
            return None;
        }
        let sent = [attachments_folder(&config.data_dir), uploads_folder(&config.data_dir)];
        let found = config.roots.iter().chain(&sent).find_map(|root| resolve_inside(root, file))?;
        let mut hidden = hidden_paths(&config.data_dir);
        hidden.extend(self.app().mcp.hidden_files());
        (!is_hidden_path(&found, &hidden) && found.is_file()).then_some(found)
    }

    /// A file that may be a picture to show behind Snowkite: none of those hidden from the sessions. Only its copy is
    /// kept, and only once its content is a picture's, so it may come from outside the folders, as from a temporary one.
    fn picture(&self, file: &str) -> Option<std::path::PathBuf> {
        let path = Path::new(file);
        let found = path.is_absolute().then(|| real_path(path).ok())??;
        let mut hidden = hidden_paths(&self.hub.config().data_dir);
        hidden.extend(self.app().mcp.hidden_files());
        let size = std::fs::metadata(&found).ok().filter(std::fs::Metadata::is_file)?.len();
        (!is_hidden_path(&found, &hidden) && size <= MAX_WALLPAPER_BYTES as u64).then_some(found)
    }
}

impl OpenSpaceApi for Api {
    fn triggers(&self) -> Vec<Trigger> {
        self.app().automation.triggers().list()
    }

    fn last_runs(&self) -> Vec<TriggerRun> {
        self.app().automation.triggers().recent_runs()
    }

    fn save_trigger<'a>(&'a self, id: Option<&'a str>, raw: Json, by: TriggerAuthor) -> ApiFuture<'a, Result<Trigger, TriggerError>> {
        done(self.save_trigger_now(id, raw, &by))
    }

    fn run_trigger<'a>(&'a self, id: &'a str, tune: RunTune) -> ApiFuture<'a, TriggerRun> {
        let run = self.app().automation.triggers().fire(id, TriggerRunSource::Agent, None, tune, Vec::new());
        async move { Ok(run.await) }.boxed_local()
    }

    fn delete_trigger<'a>(&'a self, id: &'a str, by: TriggerAuthor) -> ApiFuture<'a, bool> {
        done(self.delete_trigger_now(id, by))
    }

    fn trigger_has_keys(&self, id: &str) -> bool {
        self.app().automation.trigger_has_keys(id)
    }

    fn start_session(&self, options: StartOptions) -> ApiFuture<'_, SessionInfo> {
        self.open_session(options)
    }

    fn accounts(&self) -> Accounts {
        let app = self.app();
        Accounts { list: app.accounts.list(), default_id: app.accounts.default_account() }
    }

    fn session_agents(&self) -> Vec<SessionAgent> {
        let app = self.app();
        let details = app.accounts.worker_details();
        let clis = agent_clis(app.hub.settings.borrow().preferences.agents.as_deref().unwrap_or_default());
        let agent = |cli: WorkerCli| {
            let known = details.get(&cli);
            SessionAgent {
                name: agent_label(&cli),
                refusal: app.sessions.manager.agent_refused(&cli),
                models: known.map(|details| details.models.clone()).unwrap_or_default(),
                model: app.accounts.agent_model(&cli),
                efforts: Some(shared::accounts::agents::efforts_of(known.and_then(|details| details.options.as_deref()).unwrap_or_default())),
                cli,
            }
        };
        clis.into_iter().map(agent).collect()
    }

    fn usual_agent(&self) -> String {
        usual_agent(&self.hub, &self.app())
    }

    fn claude_found(&self) -> bool {
        self.hub.claude().is_some()
    }

    fn claude_models(&self) -> Vec<String> {
        self.manager().models().into_iter().map(|model| model.value).collect()
    }

    fn set_account(&self, session_id: &str, account: &str) -> Result<bool, String> {
        self.manager().set_account(session_id, account, false)
    }

    fn account_waits(&self, session_id: &str) -> Option<Hold> {
        self.manager().session(session_id).ok()?.account_waits()
    }

    fn agents(&self) -> Vec<LibraryAgent> {
        self.hub.agents.borrow().list()
    }

    fn create_agent(&self, fields: Agent) -> ApiFuture<'_, Option<LibraryAgent>> {
        let made = self.hub.agents.borrow_mut().create(fields).map_err(|error| error.to_string());
        if matches!(made, Ok(Some(_))) {
            self.app().accounts.agents_changed();
        }
        done(made)
    }

    fn roles<'a>(&'a self, cwd: &'a str) -> ApiFuture<'a, Vec<AgentRole>> {
        let folder = resolve_allowed_directory(cwd, &self.hub.config().roots, &self.hub.home);
        done(Ok(folder.map(|folder| roles_for(&folder, Path::new(&self.hub.home))).unwrap_or_default()))
    }

    fn settings(&self) -> Preferences {
        self.hub.settings.borrow().preferences.clone()
    }

    fn places(&self) -> Places {
        let config = self.hub.config();
        let max = u32::try_from(config.max_live).unwrap_or(u32::MAX);
        let live = u32::try_from(self.manager().live_count()).unwrap_or(u32::MAX);
        let set_by = if config.max_live_locked { "OFFICE_MAX_LIVE" } else { "settings" };
        Places { max, for_runs: shared_places(max), live, set_by }
    }

    fn place_for_run(&self) -> bool {
        self.manager().shared_room_for(1) >= 1
    }

    fn change_settings(&self, changes: Json) -> ApiFuture<'_, ()> {
        let allowed: Json = changes.into_iter().filter(|(key, _)| mcp_settings().contains(key)).collect();
        self.apply(parse_preferences(&Value::Object(allowed), &self.hub.home))
    }

    fn change_look(&self, changes: Json) -> ApiFuture<'_, ()> {
        self.apply(parse_preferences(&Value::Object(changes), &self.hub.home))
    }

    fn keep_wallpaper<'a>(&'a self, file: &'a str) -> ApiFuture<'a, Option<String>> {
        let Some(found) = self.picture(file) else { return done(Ok(None)) };
        let folder = wallpapers_folder(&self.hub.config().data_dir);
        let kept = tokio::task::spawn_blocking(move || std::fs::read(found).and_then(|bytes| save_wallpaper(&folder, &bytes)));
        async move { kept.await.map_err(|error| error.to_string())?.map_err(|error| error.to_string()) }.boxed_local()
    }

    fn caller_folder(&self, caller: &Caller) -> Option<String> {
        match caller {
            Caller::Session(id) => self.manager().folder_of(id),
            _ => None,
        }
    }

    fn sessions(&self) -> Vec<SessionInfo> {
        self.manager().list()
    }

    fn address(&self, session_id: &str) -> Option<String> {
        self.manager().address(session_id)
    }

    fn last_words(&self, session_id: &str) -> String {
        self.manager().last_said(session_id)
    }

    fn send(&self, session_id: &str, text: &str, caller: &Caller) -> Result<(), String> {
        if let Caller::Messenger(bot) = caller {
            self.app().mcp.bots().await_reply(bot, session_id);
        }
        self.manager().send(session_id, text, Vec::new(), Vec::new(), false)
    }

    fn send_from(&self, session_id: &str, sender: SessionSender, text: &str) -> Result<(), String> {
        self.manager().send_from(session_id, sender, text)
    }

    fn relay(&self, bot_id: &str, words: &str) -> String {
        self.app().mcp.bots().relay(bot_id, words)
    }

    fn answer(&self, session_id: &str, request_id: &str, decision: PermissionDecision) -> Result<(), String> {
        self.manager().answer(session_id, request_id, &decision)
    }

    fn reply(&self, session_id: &str, request_id: &str, answers: Json) -> Result<(), String> {
        self.manager().reply(session_id, request_id, &answers)
    }

    fn interrupt(&self, session_id: &str) -> Result<(), String> {
        self.manager().interrupt(session_id)
    }

    fn rest<'a>(&'a self, session_id: &'a str) -> ApiFuture<'a, ()> {
        let app = self.app();
        async move {
            app.sessions.manager.rest(session_id).await?;
            app.computer.rested(session_id);
            app.browser.rested(session_id);
            Ok(())
        }
        .boxed_local()
    }

    fn remote(&self, session_id: &str, enabled: bool) -> Result<(), String> {
        let (manager, id) = (self.manager(), session_id.to_owned());
        // a refusal shows on the session: nothing waits for it
        tokio::task::spawn_local(async move { manager.remote_control(&id, enabled).await });
        Ok(())
    }

    fn rename(&self, session_id: &str, name: &str) -> Result<(), String> {
        self.manager().rename(session_id, name)
    }

    fn set_tags(&self, session_id: &str, tags: &[String]) -> Result<(), String> {
        self.manager().set_tags(session_id, tags, false)
    }

    fn dismiss_suggested_tag(&self, session_id: &str) -> Result<(), String> {
        self.manager().dismiss_suggested_tag(session_id)
    }

    fn rename_tag<'a>(&'a self, from: &'a str, to: &'a str) -> ApiFuture<'a, ()> {
        let app = self.app();
        async move { app.accounts.rename_tag(from, to).await }.boxed_local()
    }

    fn tune<'a>(&'a self, session_id: &'a str, change: TuneChange) -> ApiFuture<'a, ()> {
        let manager = self.manager();
        async move { manager.tune(session_id, change).await }.boxed_local()
    }

    fn duplicate<'a>(&'a self, session_id: &'a str) -> ApiFuture<'a, SessionInfo> {
        let manager = self.manager();
        async move { manager.duplicate(session_id, None, false).await }.boxed_local()
    }

    fn set_pending(&self, session_id: &str, items: &[Value]) -> Result<Vec<String>, String> {
        let removed = self.manager().set_pending(session_id, &Value::Array(items.to_vec()))?;
        // a pipeline's blocked agent with nothing left is at work again
        self.app().automation.teams().pending_changed(session_id);
        Ok(removed)
    }

    fn finish(&self, session_id: &str, quiet: bool) {
        // one gone meanwhile has nothing left to close
        let _ = self.manager().finish_after_turn(session_id, quiet);
    }

    fn switch_browser(&self, session_id: &str, browser: AccountsBrowser) -> Result<BrowserSwitch, String> {
        self.manager().switch_browser_on_request(session_id, browser)
    }

    fn keep_site<'a>(&'a self, site: &'a str) -> ApiFuture<'a, ()> {
        let mut sites: Vec<Value> = self.hub.settings.borrow().preferences.kept_sites.iter().map(|site| site.clone().into()).collect();
        sites.push(site.into());
        self.apply(PartialPreferences { kept_sites: Some(kept_sites_of(&sites)), ..PartialPreferences::default() })
    }

    fn bots(&self) -> Vec<Bot> {
        self.app().mcp.bots().list()
    }

    fn mods(&self) -> Vec<ModInfo> {
        self.mods_kept().map(|mods| mods.list()).unwrap_or_default()
    }

    fn create_mod<'a>(&'a self, request: &'a str, by_session: bool, by_run: Option<&'a str>) -> ApiFuture<'a, CreatedMod> {
        let app = self.app();
        async move {
            if by_session {
                let (r#mod, session_id) = app.mods.make_mod(request, ModKind::Window, false, by_run).await?;
                return Ok(CreatedMod { r#mod, session_id: Some(session_id) });
            }
            let r#mod = app.mods.mods()?.create(request, ModKind::Window).map_err(|error| error.to_string())?;
            Ok(CreatedMod { r#mod, session_id: None })
        }
        .boxed_local()
    }

    fn mod_guide(&self) -> String {
        self.mods_kept().map(|mods| mods.guide()).unwrap_or_default()
    }

    fn edit_mod<'a>(&'a self, id: &'a str, request: &'a str, by_run: Option<&'a str>) -> ApiFuture<'a, Option<String>> {
        let app = self.app();
        async move { app.mods.change_mod(id, request, false, by_run).await }.boxed_local()
    }

    fn save_dashboards(&self, dashboards: Vec<Dashboard>) -> ApiFuture<'_, ()> {
        self.apply(PartialPreferences { dashboards: Some(dashboards), ..PartialPreferences::default() })
    }

    fn save_list_sections(&self, sections: ListSections) -> ApiFuture<'_, ()> {
        self.apply(PartialPreferences { list_sections: Some(sections), ..PartialPreferences::default() })
    }
    fn save_automation_sections(&self, sections: ListSections) -> ApiFuture<'_, ()> {
        self.apply(PartialPreferences { automation_sections: Some(sections), ..PartialPreferences::default() })
    }

    fn configure_mod<'a>(&'a self, id: &'a str, settings: ModSettings) -> ApiFuture<'a, ()> {
        done(self.mods_kept().and_then(|mods| mods.configure(id, &settings).map_err(|error| error.to_string())))
    }

    fn delete_mod<'a>(&'a self, id: &'a str) -> ApiFuture<'a, bool> {
        let mods = self.mods_kept();
        async move {
            let mods = mods?;
            if !mods.list().iter().any(|each| each.id == id) {
                return Ok(false);
            }
            mods.remove(id).await.map_err(|error| error.to_string())?;
            Ok(true)
        }
        .boxed_local()
    }

    fn send_file<'a>(&'a self, bot_id: &'a str, file: &'a str, caption: &'a str) -> ApiFuture<'a, ()> {
        let Some(found) = self.sendable(file) else { return done(Err(st().messengers.file_refused.to_owned())) };
        let bots = self.app().mcp.bots();
        async move { bots.send_file(bot_id, &found, caption).await }.boxed_local()
    }

    fn set_bot_model(&self, bot_id: &str, model: &str) {
        self.app().mcp.bots().set_model(bot_id, model);
    }

    fn notify<'a>(&'a self, bot_id: &'a str, session_id: Option<&'a str>, text: &'a str) -> ApiFuture<'a, ()> {
        let bots = self.app().mcp.bots();
        async move { bots.notify(bot_id, session_id, text).await }.boxed_local()
    }

    fn follow(&self, bot_id: &str, session_id: &str, mode: FollowMode) {
        self.app().mcp.bots().follow(bot_id, session_id, mode);
    }

    fn link_pull_request<'a>(&'a self, session_id: &'a str, asked: PullRequestAsked, watch: bool) -> ApiFuture<'a, PullRequestLink> {
        let Some(pull_requests) = self.app().mcp.pull_requests() else { return done(Err(gone())) };
        let asked = match asked {
            PullRequestAsked::Url(url) => Asked::Url(url),
            PullRequestAsked::Number(number) => Asked::Number(number as f64),
        };
        async move { pull_requests.link(session_id, asked, watch).await }.boxed_local()
    }

    fn watch_pull_request(&self, session_id: &str, url: &str, watched: bool) -> Option<PullRequestLink> {
        self.app().mcp.pull_requests()?.set_watched(session_id, url, watched, false)
    }

    fn workers_available(&self) -> Vec<WorkerCli> {
        self.app().accounts.workers().map(|workers| workers.available()).unwrap_or_default()
    }

    fn image_workers(&self) -> Vec<WorkerCli> {
        self.app().accounts.workers().map(|workers| workers.image_workers()).unwrap_or_default()
    }

    fn delegate(&self, session_id: &str, request: DelegateRequest) -> Result<Delegated, String> {
        self.app().accounts.workers().ok_or_else(gone)?.delegate(session_id, request)
    }

    fn list_workers(&self, session_id: &str) -> Vec<WorkerInfo> {
        self.app().accounts.workers().map(|workers| workers.list(session_id)).unwrap_or_default()
    }

    fn stop_worker(&self, session_id: &str, id: &str) -> bool {
        self.app().accounts.workers().is_some_and(|workers| workers.stop(session_id, id))
    }

    fn messages<'a>(&'a self, session_id: &'a str) -> ApiFuture<'a, Vec<(f64, f64, String)>> {
        let manager = self.manager();
        async move { Ok(manager.messages_of(session_id).await) }.boxed_local()
    }

    fn fork<'a>(&'a self, session_id: &'a str, before: Option<f64>) -> ApiFuture<'a, SessionInfo> {
        let manager = self.manager();
        async move { manager.fork(session_id, before, false).await }.boxed_local()
    }

    fn preview_rewind<'a>(&'a self, session_id: &'a str, before: f64) -> ApiFuture<'a, RewindPreview> {
        let manager = self.manager();
        async move { manager.preview_rewind(session_id, before).await }.boxed_local()
    }

    fn rewind<'a>(&'a self, session_id: &'a str, before: f64, files: bool) -> ApiFuture<'a, ()> {
        let manager = self.manager();
        async move { manager.rewind(session_id, before, files).await }.boxed_local()
    }

    fn undo_rewind<'a>(&'a self, session_id: &'a str) -> ApiFuture<'a, ()> {
        let manager = self.manager();
        async move { manager.undo_rewind(session_id).await }.boxed_local()
    }

    fn retry<'a>(&'a self, session_id: &'a str, model: Option<&'a str>) -> ApiFuture<'a, ()> {
        let manager = self.manager();
        async move { manager.retry(session_id, model).await }.boxed_local()
    }

    fn mark_unread(&self, session_id: &str) {
        self.manager().mark_unread(session_id);
    }

    fn machines(&self) -> Vec<MachineKnown> {
        self.app().machines.list()
    }

    fn start_on_machine<'a>(&'a self, machine: &'a str, options: SessionOptions) -> ApiFuture<'a, SessionInfo> {
        self.app().machines.start_on(machine, options)
    }

    fn shared_notes(&self, session_id: &str) -> Option<SharedNotes> {
        self.app().sessions.manager.shared_notes(session_id)
    }

    fn mac_apps_offered(&self, session_id: &str) -> bool {
        self.app().computer.offered_to(session_id)
    }

    fn turn_on_mac_apps<'a>(&'a self, session_id: &'a str) -> ApiFuture<'a, MacApps> {
        let app = self.app();
        async move {
            let Some(missing) = app.computer.turn_on_agreed(session_id).await? else { return Ok(MacApps::Unconfirmed) };
            Ok(match app.sessions.manager.mac_apps_on_request(session_id) {
                BrowserSwitch::Same => MacApps::Same,
                BrowserSwitch::Switching => MacApps::Missing(missing),
            })
        }
        .boxed_local()
    }

    fn connect_tool(&self, session_id: &str, tool: &str) -> Result<bool, String> {
        let app = self.app();
        let connections = app.tools.connections().ok_or_else(gone)?;
        if connections.connected(tool) {
            return Ok(true);
        }
        let name = TOOLS.iter().find(|each| each.id == tool).map_or(tool, |each| each.name).to_owned();
        let asked = connections.connect(tool)?;
        let session_id = session_id.to_owned();
        tokio::task::spawn_local(async move {
            let note = if connections.signed_in(&asked).await { (st().prompt.tool_connected)(&name) } else { (st().prompt.tool_not_connected)(&name) };
            app.sessions.manager.go_on_relaunched(&session_id, &note);
        });
        Ok(false)
    }

    fn show_result<'a>(&'a self, session_id: &'a str, request: ResultRequest) -> ApiFuture<'a, Result<Vec<ResultCheck>, CardRefused>> {
        let app = self.app();
        async move {
            match app.sessions.show_result(session_id, request).await {
                Ok(checks) => Ok(Ok(checks)),
                Err(NotShown::Refused(why)) => Ok(Err(CardRefused::Refused(why))),
                Err(NotShown::Missing(files)) => Ok(Err(CardRefused::Missing(files))),
                Err(NotShown::Gone(why)) => Err(why),
            }
        }
        .boxed_local()
    }

    fn report_points(&self, session_id: &str, url: &str, points: &Value) -> Result<usize, String> {
        self.app().branches.git().2.report(session_id, url, points)
    }

    fn report_review<'a>(&'a self, session_id: &'a str, url: &'a str, points: &'a Value) -> ApiFuture<'a, usize> {
        let app = self.app();
        async move {
            let (panel, _, pilots) = app.branches.git();
            if url.is_empty() { Ok(panel.report(session_id, points).await) } else { pilots.report_review(session_id, url, points) }
        }
        .boxed_local()
    }

    fn catalog(&self) -> Vec<CatalogMod> {
        self.mods_kept().map(|mods| mods.catalog()).unwrap_or_default()
    }

    fn install_mod(&self, entry: &str, another: bool) -> Result<Option<ModInfo>, String> {
        self.app().mods.install_mod(entry, another)
    }

    fn call_mod<'a>(&'a self, r#mod: &'a ModInfo, operation: &'a str, args: Json, acts: bool) -> ApiFuture<'a, ModAnswer> {
        let app = self.app();
        async move { app.mods.call_for_agent(r#mod, operation, args, acts).await }.boxed_local()
    }

    fn saved_names(&self, id: &str) -> Vec<String> {
        self.mods_kept().map(|mods| mods.stored_names(id)).unwrap_or_default()
    }

    fn saved_in_mod(&self, id: &str, name: &str) -> Value {
        self.mods_kept().map(|mods| mods.stored(id, name)).unwrap_or_default()
    }

    fn save_in_mod(&self, id: &str, name: &str, value: Value) -> bool {
        let kept = self.mods_kept().is_ok_and(|mods| mods.store(id, name, value.clone()));
        if kept {
            self.hub.broadcast(OwnMessage::ModStore { id: id.to_owned(), name: name.to_owned(), value });
        }
        kept
    }

    fn simulator_offered(&self, session_id: &str) -> bool {
        self.app().simulator.offered_to(session_id)
    }

    fn simulator(&self) -> Rc<dyn SimulatorApi> {
        self.app().simulator.for_agents()
    }

    fn teams(&self) -> Vec<Team> {
        self.app().automation.teams().list()
    }

    fn team_runs(&self) -> Vec<TeamRun> {
        self.app().automation.teams().state().runs
    }

    fn save_team<'a>(&'a self, id: Option<&'a str>, raw: Json) -> ApiFuture<'a, Result<Team, TeamError>> {
        let teams = self.app().automation.teams();
        let raw = Value::Object(raw);
        async move {
            // the second lock again, for the script steps
            let parsed = match parse_team_input(&raw) {
                Ok(parsed) => parsed,
                Err(error) => return Ok(Err(error)),
            };
            let saved = id.and_then(|id| teams.get(id));
            if !keeps_scripts(saved.as_ref().map(|team| team.input.members.as_slice()), &parsed.members) {
                return Ok(Err(TeamError::Script));
            }
            Ok(teams.save(id, &raw).await)
        }
        .boxed_local()
    }

    fn launch_team<'a>(&'a self, id: &'a str, task: &'a str, account: Option<&'a str>, choices: Vec<LaunchChoice>, by_run: Option<&'a str>) -> ApiFuture<'a, TeamRun> {
        let teams = self.app().automation.teams();
        let automaton_run = by_run.and_then(|session| self.manager().run_of(session));
        async move {
            let run = match by_run {
                Some(_) => teams.launch_from(automaton_run, id, task, account, &choices).await?,
                None => teams.launch(id, task, account, &choices, false, None).await?,
            };
            let run = run.borrow().clone();
            Ok(run)
        }
        .boxed_local()
    }

    fn team_of(&self, session_id: &str) -> Option<(TeamRun, String)> {
        let (run, member) = self.app().automation.teams().run_of(session_id)?;
        let run = run.borrow().clone();
        Some((run, member))
    }

    fn team_status(&self, run_id: &str) -> Value {
        self.app().automation.teams().status(run_id).unwrap_or_default()
    }

    fn start_teammate<'a>(&'a self, run_id: &'a str, member_id: &'a str) -> ApiFuture<'a, bool> {
        let teams = self.app().automation.teams();
        async move { Ok(teams.start_now(run_id, member_id).await) }.boxed_local()
    }

    fn team_lost_tags(&self, run_id: &str, text: &str) -> Option<LostTags> {
        let teams = self.app().automation.teams();
        Some(LostTags { tags: teams.lost_tags(run_id, text), names: teams.names_of(run_id) })
    }

    fn team_say<'a>(&'a self, session_id: &'a str, text: &'a str, news: bool) -> ApiFuture<'a, Result<TeamSaid, TeamGone>> {
        let teams = self.app().automation.teams();
        async move { Ok(teams.say(session_id, text, news).await) }.boxed_local()
    }

    fn team_send_back<'a>(&'a self, run_id: &'a str, member_id: &'a str, note: &'a str, from: &'a str) -> ApiFuture<'a, Result<(), SendBackRefusal>> {
        let teams = self.app().automation.teams();
        async move {
            let sent = teams.send_back(run_id, member_id, note, Some(from)).await;
            Ok(sent.map_err(|refused| match refused {
                SendBackError::Unknown => SendBackRefusal::Unknown,
                SendBackError::Ended => SendBackRefusal::Ended,
                SendBackError::Own => SendBackRefusal::Own,
                SendBackError::NotDone => SendBackRefusal::NotDone,
                SendBackError::TooMany => SendBackRefusal::TooMany,
                SendBackError::ByVerdict => SendBackRefusal::ByVerdict,
            }))
        }
        .boxed_local()
    }

    fn tag_team_run<'a>(&'a self, run_id: &'a str, tags: Vec<String>) -> ApiFuture<'a, ()> {
        self.app().automation.teams().set_tags(run_id, &tags, false);
        done(Ok(()))
    }

    fn stop_team_run<'a>(&'a self, run_id: &'a str) -> ApiFuture<'a, ()> {
        let app = self.app();
        async move {
            let sessions = app.automation.teams().end(run_id);
            app.automation.rest_team_sessions(&sessions).await;
            Ok(())
        }
        .boxed_local()
    }

    fn halt_team_run<'a>(&'a self, run_id: &'a str) -> ApiFuture<'a, bool> {
        done(Ok(self.app().automation.teams().halt(run_id)))
    }

    fn continue_team_run<'a>(&'a self, run_id: &'a str) -> ApiFuture<'a, bool> {
        let teams = self.app().automation.teams();
        async move { Ok(teams.go_on(run_id).await) }.boxed_local()
    }

    fn reopen_team_run<'a>(&'a self, run_id: &'a str) -> ApiFuture<'a, ()> {
        let teams = self.app().automation.teams();
        async move { teams.reopen(run_id).await }.boxed_local()
    }

    fn rename_team_run<'a>(&'a self, run_id: &'a str, name: &'a str) -> ApiFuture<'a, ()> {
        self.app().automation.teams().rename(run_id, name);
        done(Ok(()))
    }

    fn team_recruit<'a>(&'a self, session_id: &'a str, lots: Vec<Lot>) -> ApiFuture<'a, Vec<String>> {
        let app = self.app();
        let mode = app.sessions.manager.list().into_iter().find(|session| session.id == session_id).map(|session| session.permission_mode);
        done(app.automation.teams().recruit(session_id, &lots, mode.as_ref()))
    }

    fn team_verdict<'a>(&'a self, session_id: &'a str, ok: bool, reason: &'a str, agents: Vec<String>) -> ApiFuture<'a, Result<(), VerdictRefusal>> {
        let teams = self.app().automation.teams();
        async move {
            let given = teams.verdict_on(session_id, ok, reason, &agents).await;
            Ok(given.map_err(|refused| match refused {
                VerdictError::NotInTeam => VerdictRefusal::NotInTeam,
                VerdictError::Ended => VerdictRefusal::Ended,
                VerdictError::Lead => VerdictRefusal::Lead,
                VerdictError::Done => VerdictRefusal::Done,
                VerdictError::Unnamed(names) => VerdictRefusal::Unnamed(names),
            }))
        }
        .boxed_local()
    }
}
