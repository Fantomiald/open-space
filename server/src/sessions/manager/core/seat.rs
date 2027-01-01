//! What each session is given: its process, its log, and the rest of the server through the list.

use shared::types::{GeneratedPicture, PostPage, ResultInfo};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use futures_util::future::{LocalBoxFuture, ready};
use shared::types::{AddedAgent, AttentionKind, ClaudeSettings, CodeRepo, ImageUpload, Quota, Record, SentFile, ServerMessage, SessionInfo, SlashCommand, WorkerCli};

use tokio::task::spawn_local;

use crate::base::environment::Environment;
use crate::claude::asides::Titler;
use crate::claude::process::{LaunchOptions, ProcessHandle, ProcessHandlers, Ways};
use crate::claude::stream::normalizer::AgentLaunch;
use crate::files::guard::attachments::{attachments_folder, bundle_page, copy_attachment, kept_image, save_attachment};
use crate::files::guard::paths::resolve_allowed_directory;
use crate::files::guard::uploads::{renew_upload, upload_path, uploads_folder};
use crate::git::worktrees::code_repo::{branch_at, code_repo_of, code_repo_of_command};
use crate::i18n::st;
use crate::mods::mods_folder;
use crate::scripts::shell::ShellRunner;
use crate::sessions::manager::{ClaudeAccounts, ManagerDeps, SessionManager};
use crate::sessions::session::{AccountSwitch, Session, SessionDeps, TurnEnd};
use crate::sessions::store::conversations::{agent_launch, linked_memory};
use crate::sessions::store::log::SessionLog;
use crate::settings::accounts::main_config;

struct Seat {
    manager: Weak<SessionManager>,
    deps: Rc<dyn ManagerDeps>,
    id: String,
    log: SessionLog,
}

impl Seat {
    fn manager(&self) -> Option<Rc<SessionManager>> {
        self.manager.upgrade()
    }

    fn attachments(&self) -> PathBuf {
        attachments_folder(&self.deps.config().data_dir)
    }

    /// The account it runs on, unless it runs on an agent: what an agent spends is its own account's, never Claude's.
    fn claude_account(&self) -> Option<String> {
        let manager = self.manager()?;
        let info = manager.get(&self.id)?.snapshot();
        info.provider.is_none().then(|| manager.running_account(&self.id))
    }
}

/// The mods Claude Code's own skill wrote for a conversation, in the config folder its process sees.
fn claude_mods_in(env: &Environment, home: &str, conversation: &str) -> Vec<String> {
    let Ok(folders) = std::fs::read_dir(main_config(env, home).dir.join("dev-mods").join(conversation)) else { return Vec::new() };
    let mut found: Vec<String> = folders
        .filter_map(Result::ok)
        .map(|folder| folder.path())
        .filter(|folder| ["hooks/hooks.json", ".claude-plugin/plugin.json"].iter().any(|manifest| folder.join(manifest).is_file()))
        .map(|folder| folder.to_string_lossy().into_owned())
        .collect();
    found.sort();
    found
}

impl SessionDeps for Seat {
    fn spawn_process(&self, launch: LaunchOptions, handlers: ProcessHandlers) -> Result<Rc<dyn ProcessHandle>, String> {
        let manager = self.manager().ok_or_else(|| st().sessions.stopping_no_start.to_owned())?;
        manager.spawn(&self.id, launch, handlers)
    }

    fn log(&self) -> SessionLog {
        self.log.clone()
    }

    fn broadcast(&self, message: ServerMessage) {
        self.deps.broadcast(message);
    }

    fn persist(&self) {
        if let Some(manager) = self.manager() {
            manager.save();
        }
    }

    fn on_init_commands(&self, names: Vec<String>) {
        if let Some(manager) = self.manager() {
            manager.on_init_commands(&self.id, names);
        }
    }

    fn on_command_details(&self, commands: Vec<SlashCommand>) {
        if let Some(manager) = self.manager() {
            manager.set_command_details(commands);
        }
    }

    fn on_quota(&self, quota: Quota) {
        if let Some(manager) = self.manager() {
            manager.set_quota(quota, &manager.running_account(&self.id));
        }
    }

    fn allowed_directory(&self, cwd: &str) -> Option<String> {
        self.manager()?.allowed(cwd)
    }

    fn save_image(&self, image: &ImageUpload) -> Result<String, String> {
        save_attachment(&self.attachments(), image).map_err(|error| error.to_string())
    }

    fn kept_image(&self, name: &str) -> Option<ImageUpload> {
        kept_image(&self.attachments(), name)
    }

    fn live_count(&self) -> usize {
        self.manager().map_or(0, |manager| manager.live_count())
    }

    fn max_live(&self) -> usize {
        self.deps.config().max_live as usize
    }

    fn idle_ms(&self) -> u64 {
        self.deps.config().idle_ms
    }

    fn agent_launch(&self, cwd: &str, conversation: &str, agent: &str) -> Option<AgentLaunch> {
        let launch = agent_launch(cwd, conversation, agent, &self.deps.home())?;
        Some(AgentLaunch { call: launch.call, r#type: launch.r#type, description: launch.description })
    }

    fn account_switch(&self) -> Option<AccountSwitch> {
        let manager = self.manager()?;
        if !manager.account_changed(&self.id) {
            return None;
        }
        let accounts = self.deps.accounts()?;
        let old = manager.running_account(&self.id);
        let old_at_limit = manager.full_at(&old, 1.0) || accounts.over_budget(&old);
        Some(AccountSwitch { name: accounts.name_of(&manager.account_of(&self.id)), old_at_limit })
    }

    fn on_spend(&self, dollars: f64, uncounted: Option<&str>) {
        if let Some(manager) = self.manager() {
            manager.spent_on(&self.id, dollars, uncounted);
        }
    }

    fn past_cap(&self) -> Option<bool> {
        self.manager()?.past_run_cost(&self.id)
    }

    fn on_capped(&self, note: &str) {
        if let Some(manager) = self.manager() {
            manager.on_capped(&self.id, note);
        }
    }

    fn settles(&self) -> bool {
        self.claude_account().zip(self.deps.accounts()).is_some_and(|(account, accounts)| accounts.settles(&account))
    }

    fn over_budget(&self) -> Option<String> {
        self.claude_account().zip(self.deps.accounts()).and_then(|(account, accounts)| over_budget(&*accounts, &account))
    }

    fn costless(&self) -> bool {
        self.claude_account().zip(self.deps.accounts()).is_some_and(|(account, accounts)| accounts.free(&account))
    }

    fn on_attention(&self, kind: AttentionKind, session: &SessionInfo) {
        // read back or stopping, the list tells it itself, once for all of them (cut.rs)
        if self.manager().is_some_and(|manager| !manager.state.borrow().loading && !manager.stopping()) {
            self.deps.on_attention(kind, session);
        }
    }

    fn on_subagent_left(&self, kind: &str) {
        self.deps.on_subagent_left(&self.id, kind);
    }

    fn on_files(&self, caption: &str, files: &[SentFile], result: Option<&ResultInfo>, generated: Option<&GeneratedPicture>) {
        self.deps.on_files(&self.id, caption, files, result, generated);
    }

    fn on_page(&self, page: PostPage) {
        self.deps.on_page(&self.id, page);
    }

    fn shared_browser(&self) -> bool {
        self.manager().is_some_and(|manager| manager.has_shared_browser(&self.id))
    }

    fn chrome(&self) -> bool {
        self.manager().is_some_and(|manager| manager.state.borrow().launched_browsers.get(&self.id).is_some_and(|browsers| browsers.chrome))
    }

    fn secret_names(&self) -> Option<Vec<String>> {
        Some(self.deps.secrets()?.names(&self.id))
    }

    fn titler(&self) -> Option<Titler> {
        let info = self.manager()?.get(&self.id)?.snapshot();
        self.deps.titler(info.provider.as_deref().unwrap_or("claude"))
    }

    fn claude_mods(&self) -> Option<Vec<String>> {
        let manager = self.manager()?;
        let info = manager.get(&self.id)?.snapshot();
        if info.provider.is_some() || self.deps.open_space_mcp(&self.id, manager.untrusted(&self.id)).is_none() {
            return None;
        }
        // the environment its process is launched with
        let env = self.deps.accounts().and_then(|accounts| accounts.env(&manager.account_of(&self.id)).ok()).unwrap_or_default();
        let conversation = info.conversation_id.as_deref().unwrap_or(&info.id);
        Some(claude_mods_in(&env, &self.deps.home().to_string_lossy(), conversation))
    }

    fn workers(&self) -> Vec<WorkerCli> {
        self.manager().map(|manager| manager.workers_of(&self.id)).unwrap_or_default()
    }

    fn image_workers(&self) -> Vec<WorkerCli> {
        self.manager().map(|manager| manager.image_workers_of(&self.id)).unwrap_or_default()
    }

    fn added_agents(&self) -> Vec<AddedAgent> {
        self.deps.added_agents()
    }

    fn stop_workers(&self) {
        if let Some(workers) = self.manager().and_then(|manager| manager.workers()) {
            workers.stop_session(&self.id);
        }
    }

    fn inherited_secrets(&self) -> Vec<String> {
        self.deps.secrets().filter(|secrets| secrets.lasting()).map(|secrets| secrets.inherited(&self.id)).unwrap_or_default()
    }

    fn upload_path(&self, id: &str) -> Option<PathBuf> {
        upload_path(&uploads_folder(&self.deps.config().data_dir), id)
    }

    fn renew_upload(&self, id: &str) {
        if let Err(error) = renew_upload(&uploads_folder(&self.deps.config().data_dir), id) {
            self.deps.log(&format!("cannot renew an upload: {error}"));
        }
    }

    fn copy_file(&self, path: String) -> LocalBoxFuture<'static, Option<String>> {
        let folder = self.attachments();
        Box::pin(async move { copy_attachment(&folder, Path::new(&path)).await })
    }

    fn bundle_page(&self, page: String, files: Record<String>) -> LocalBoxFuture<'static, Option<String>> {
        let folder = self.attachments();
        let sources: Vec<(String, PathBuf)> = files.iter().map(|(name, path)| (name.to_owned(), PathBuf::from(path))).collect();
        if sources.is_empty() {
            return Box::pin(ready(None));
        }
        Box::pin(async move { bundle_page(&folder, &page, &sources).await })
    }

    fn project_home(&self, cwd: &str) -> Option<String> {
        // every mod's session counts in one project, the mods folder
        let parent = Path::new(cwd).parent()?;
        self.deps.config().own_roots.iter().find(|root| root.as_path() == parent).map(|root| root.to_string_lossy().into_owned())
    }

    fn make_room(&self) -> bool {
        self.manager().is_some_and(|manager| manager.make_room(&self.id))
    }

    fn mentioned(&self, text: &str) -> String {
        self.manager().map(|manager| manager.introduce_mentioned(&self.id, text)).unwrap_or_default()
    }

    fn identity(&self) -> (String, String) {
        self.deps.identity()
    }

    fn agent_ways(&self, id: &str) -> Option<Ways> {
        self.deps.agent_ways(id)
    }

    fn claude_settings(&self) -> Option<ClaudeSettings> {
        self.deps.claude_settings()
    }

    fn hidden(&self) -> Vec<String> {
        self.deps.hidden()
    }

    fn prompt_suggestions(&self) -> bool {
        self.deps.prompt_suggestions()
    }

    fn peer_name(&self, address: &str) -> Option<String> {
        Some(self.manager()?.peer_name(address))
    }

    fn name_taken(&self, name: &str) -> bool {
        self.manager().is_some_and(|manager| manager.taken_names(&self.id).contains(&name.to_lowercase()))
    }

    fn now(&self) -> f64 {
        self.deps.now()
    }

    fn run_shell(&self) -> Option<Rc<dyn ShellRunner>> {
        self.deps.run_shell()
    }

    fn grace_ms(&self) -> u64 {
        self.deps.grace_ms()
    }

    fn on_turn_end(&self, session: &SessionInfo, how: TurnEnd) {
        if let Some(manager) = self.manager() {
            manager.turn_ended(&session.id, how);
        }
    }

    fn on_rest(&self) {
        if let Some(manager) = self.manager() {
            manager.wake_queues();
        }
    }

    fn on_agent_turn(&self, tokens: Option<f64>) {
        if let Some(manager) = self.manager() {
            manager.record_agent_turn(&self.id, tokens);
        }
    }

    fn on_checkpoint(&self, turn: f64) {
        if let Some(manager) = self.manager() {
            let id = self.id.clone();
            spawn_local(async move { manager.checkpoint(&id, turn).await });
        }
    }

    fn on_sign_in(&self, works: bool) {
        let Some(manager) = self.manager() else { return };
        let account = manager.running_account(&self.id);
        if works {
            manager.account_signed_in(&account);
        } else {
            manager.sign_in_refused(&account);
        }
    }

    fn on_key(&self) -> bool {
        self.manager().zip(self.deps.accounts()).is_some_and(|(manager, accounts)| accounts.on_key(&manager.running_account(&self.id)))
    }

    fn on_auto_compact_failed(&self) {
        if let Some(manager) = self.manager() {
            manager.state.borrow_mut().idle_compact_paused = true;
        }
    }

    fn on_cleared(&self) {
        if let Some(manager) = self.manager() {
            manager.state.borrow_mut().awaiting_tag.insert(self.id.clone());
        }
    }

    fn known_reset(&self) -> Option<f64> {
        let manager = self.manager()?;
        manager.known_reset(&manager.running_account(&self.id))
    }

    fn on_pause_changed(&self) {
        if let Some(manager) = self.manager() {
            manager.pause_changed(&self.id);
        }
    }

    fn agent_off(&self, provider: &str) -> bool {
        self.deps.agent_off(provider)
    }

    fn code_repo(&self, file: &str) -> Option<CodeRepo> {
        code_repo_of(Path::new(file))
    }

    fn code_repo_of_command(&self, command: &str) -> Option<CodeRepo> {
        code_repo_of_command(command, &self.deps.home().to_string_lossy())
    }

    fn branch_at(&self, root: &str) -> Option<String> {
        branch_at(Path::new(root))
    }

    fn run_permission_ms(&self) -> u64 {
        self.deps.run_permission_ms()
    }
}

impl SessionManager {
    /// The folders a session may run in: the user's, and Snowkite's own.
    pub(crate) fn roots(&self) -> Vec<PathBuf> {
        let config = self.deps.config();
        let mut allowed: Vec<PathBuf> = config.roots.iter().chain(&config.own_roots).cloned().collect();
        // a worktree made while the user kept them in another folder: its session goes on there
        let within = |folder: &str, roots: &[PathBuf]| roots.iter().any(|root| Path::new(folder).starts_with(root));
        let elsewhere: Vec<PathBuf> = self
            .list()
            .into_iter()
            .filter_map(|info| info.worktree)
            .filter(|worktree| !within(&worktree.root, &allowed) && within(&worktree.main_root, &allowed))
            .map(|worktree| PathBuf::from(worktree.root))
            .collect();
        allowed.extend(elsewhere);
        allowed
    }

    /// The real path of a folder inside the roots.
    pub(crate) fn allowed(&self, directory: &str) -> Option<String> {
        let home = self.deps.home().to_string_lossy().into_owned();
        resolve_allowed_directory(directory, &self.roots(), &home).map(|folder| folder.to_string_lossy().into_owned())
    }

    pub(crate) fn create_session(&self, info: SessionInfo, log: SessionLog) -> Rc<Session> {
        let seat = Seat { manager: self.this.clone(), deps: self.deps.clone(), id: info.id.clone(), log };
        Session::new(info, Rc::new(seat))
    }

    /// The process of a session: Claude Code with its account, its browsers and its tools, or another agent.
    fn spawn(&self, id: &str, mut launch: LaunchOptions, handlers: ProcessHandlers) -> Result<Rc<dyn ProcessHandle>, String> {
        if self.stopping() {
            return Err(st().sessions.stopping_no_start.to_owned());
        }
        if launch.acp.is_some() {
            return self.spawn_on_agent(id, launch, handlers);
        }
        let factory = self.deps.spawn_process().ok_or_else(|| st().sessions.claude_missing.to_owned())?;
        let account = self.account_of(id);
        if let Some(accounts) = self.deps.accounts() {
            launch.env = account_env(&*accounts, &account)?;
            launch.memory = launch.env.get("CLAUDE_CONFIG_DIR").and_then(|config| linked_memory(Path::new(config), Path::new(&launch.cwd)));
        }
        launch.env.extend(self.deps.secret_env(id));
        self.state.borrow_mut().launched_accounts.insert(id.to_owned(), account);
        let browsers = self.browser_launch(id);
        self.state.borrow_mut().launched_browsers.insert(id.to_owned(), browsers.clone());
        if browsers.chrome {
            self.deps.open_user_chrome();
        }
        let untrusted = self.untrusted(id);
        if !untrusted {
            self.share_with_claude(id, &mut launch)?;
        }
        launch.open_space_mcp = self.deps.open_space_mcp(id, untrusted);
        launch.tools_mcp = self.tools_mcp(id, &self.account_of(id), &launch);
        launch.hidden_servers = self.deps.hidden_servers(&self.account_of(id));
        launch.workers = self.workers_of(id);
        if !launch.workers.is_empty() {
            launch.image_workers = self.image_workers_of(id);
        }
        launch.allowed_tools.extend(self.tools_allowed_with(&browsers));
        let data_dir = self.deps.config().data_dir.clone();
        launch.add_dirs = [uploads_folder(&data_dir), mods_folder(&data_dir)].map(|folder| folder.to_string_lossy().into_owned()).to_vec();
        (launch.mcp_config, launch.agents, launch.chrome) = (browsers.mcp_config, browsers.agents, browsers.chrome);
        Ok(factory(launch, handlers))
    }

    /// The tools connected, for a session of `runner`: like the open-space server, not for a folder that was not trusted;
    /// without those its trigger or its role turns off.
    pub(crate) fn tools_mcp(&self, id: &str, runner: &str, launch: &LaunchOptions) -> Option<String> {
        if self.untrusted(id) {
            return None;
        }
        self.deps.tool_servers(id, runner, launch.restrict.as_ref().map_or(&[], |restrict| &restrict.mcp_servers))
    }

    fn untrusted(&self, id: &str) -> bool {
        self.get(id).is_some_and(|session| session.get().info.untrusted == Some(true))
    }

    /// The account a session runs on: its own while that account is still there, else the main one ("").
    pub(crate) fn account_of(&self, id: &str) -> String {
        let account = self.get(id).and_then(|session| session.get().info.account.clone());
        account.filter(|account| self.deps.accounts().is_some_and(|accounts| accounts.has(account))).unwrap_or_default()
    }

    /// The account its live Claude process was started on, which what it reports belongs to; else [`account_of`].
    ///
    /// [`account_of`]: Self::account_of
    pub(crate) fn running_account(&self, id: &str) -> String {
        let live = self.get(id).is_some_and(|session| session.alive() && session.get().info.provider.is_none());
        let launched = live.then(|| self.state.borrow().launched_accounts.get(id).cloned()).flatten();
        launched.unwrap_or_else(|| self.account_of(id))
    }

    /// The workers a session may delegate to: none without the open-space tools (an untrusted folder, no MCP server).
    pub(crate) fn workers_of(&self, id: &str) -> Vec<WorkerCli> {
        let untrusted = self.untrusted(id);
        if self.deps.open_space_mcp(id, untrusted).is_none() {
            return Vec::new();
        }
        self.workers().map(|workers| workers.available()).unwrap_or_default()
    }

    fn image_workers_of(&self, id: &str) -> Vec<WorkerCli> {
        if self.workers_of(id).is_empty() {
            return Vec::new();
        }
        self.workers().map(|workers| workers.image_workers()).unwrap_or_default()
    }

    /// What an answer cost: on Claude its account's budget, on an agent the usage ledger's at the turn's end.
    fn spent_on(&self, id: &str, dollars: f64, uncounted: Option<&str>) {
        self.spent_in_run(id, dollars);
        let Some(session) = self.get(id) else { return };
        if session.snapshot().provider.is_none() {
            if let Some(accounts) = self.deps.accounts() {
                accounts.spend(&self.running_account(id), dollars, uncounted);
            }
        } else if dollars > 0.0 {
            *self.state.borrow_mut().agent_spent.entry(id.to_owned()).or_default() += dollars;
        }
    }
}

/// The environment of a process on an account, or why none can start on it.
pub(crate) fn account_env(accounts: &dyn ClaudeAccounts, account: &str) -> Result<Environment, String> {
    if let Some(refused) = over_budget(accounts, account) {
        return Err(refused);
    }
    if let Some((was, now)) = accounts.moved(account) {
        return Err((st().sessions.account_moved)(&accounts.name_of(account), &was, &now));
    }
    accounts.env(account)
}

fn over_budget(accounts: &dyn ClaudeAccounts, account: &str) -> Option<String> {
    accounts.over_budget(account).then(|| (st().sessions.over_budget)(&accounts.name_of(account)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// looks in the config folder of the session's account, and finds nothing in a folder that is not there
    #[test]
    fn looks_for_mods_in_the_account_it_runs_on() {
        let dir = tempfile::TempDir::new().expect("a temporary folder");
        let mine = dir.path().join("side").join("dev-mods").join("c-1").join("clock");
        std::fs::create_dir_all(mine.join("hooks")).unwrap();
        std::fs::write(mine.join("hooks/hooks.json"), "{}").unwrap();
        let env = Environment::from([("CLAUDE_CONFIG_DIR".to_owned(), dir.path().join("side").to_string_lossy().into_owned())]);
        let home = dir.path().to_string_lossy();
        assert_eq!(claude_mods_in(&env, &home, "c-1"), [mine.to_string_lossy()]);
        assert!(claude_mods_in(&env, &home, "c-2").is_empty());
        assert!(claude_mods_in(&Environment::new(), &home, "c-1").is_empty());
    }
}
