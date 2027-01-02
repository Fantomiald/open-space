//! The MCP tools, the keys the user gives the sessions and the pull requests they link.
//!
//! What the tools reach of Snowkite is in `mcp/api.rs`. The chat bots answer the tools about them once their area hands
//! itself over ([`Mcp::bots_by`]); until then there is no bot.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use shared::accounts::api::key_name;
use shared::types::{ClientMessage, FollowMode, Hello, KeysCard, KeysState, KeysStorage, OwnMessage, Secret, SessionState, Unreachable, VaultScope};
use tokio::task::spawn_local;
use tokio::time::sleep;

use super::branches::show_news;
use super::{Area, Asker};
use crate::app::hub::{Hub, Page};
use crate::automation::watch::tag_rules::{uses_pull_requests, uses_shipped};
use crate::base::environment::{Environment, build_claude_environment};
use crate::base::now_ms;
use crate::files::guard::paths::resolve_allowed_directory;
use crate::git::changes::pull_requests::{Linked, PULL_REQUEST_POLL, PullRequests, PullRequestsDeps};
use crate::git::panel::autopilot::PullRequestPilots;
use crate::git::worktrees::project_of;
use crate::keys::secrets::{AccountKey, Cookie, KeyPlace, Login, SecretStore, SecretsDeps, SecretsReply, StoreOptions, TypeInput, answer_secrets, install_script};
use crate::keys::vault::read_vault_owners;
use crate::mcp::automation::AutomationTools;
use crate::mcp::server::{self, ApiFuture, Bot, ExternalKey, McpServer, open_space_mcp_config};
use crate::mcp::sessions::SessionTools;
use crate::mcp::simulators::SimulatorTools;
use crate::web::http::sides;
use crate::web::security::{messenger_mcp_key, secrets_key, session_mcp_key};

mod api;
mod commands;
#[cfg(test)]
mod tests;

/// How often the keys given to one session only are looked at, to drop those too old.
const SWEEP_EVERY: Duration = Duration::from_secs(60);

/// The chat bots, as the tools, the keys and the pull requests need them.
pub trait Bots {
    fn list(&self) -> Vec<Bot>;
    /// a bot's words as its relay passes them on
    fn relay(&self, bot_id: &str, words: &str) -> String;
    /// a bot wrote to a session: its answer goes back to that bot
    fn await_reply(&self, bot_id: &str, session_id: &str);
    /// whether a bot follows the session: someone then answers its boxes from the chat
    fn followed(&self, session_id: &str) -> bool;
    fn tell_followers(&self, session_id: &str, text: &str);
    /// `file`: a real path the sessions may send
    fn send_file<'a>(&'a self, bot_id: &'a str, file: &'a Path, caption: &'a str) -> ApiFuture<'a, ()>;
    fn set_model(&self, bot_id: &str, model: &str);
    fn notify<'a>(&'a self, bot_id: &'a str, session_id: Option<&'a str>, text: &'a str) -> ApiFuture<'a, ()>;
    fn follow(&self, bot_id: &str, session_id: &str, mode: FollowMode);
}

/// A server with no bot.
struct NoBots;

impl Bots for NoBots {
    fn list(&self) -> Vec<Bot> {
        Vec::new()
    }

    fn relay(&self, _bot_id: &str, words: &str) -> String {
        words.to_owned()
    }

    fn await_reply(&self, _bot_id: &str, _session_id: &str) {}

    fn followed(&self, _session_id: &str) -> bool {
        false
    }

    fn tell_followers(&self, _session_id: &str, _text: &str) {}

    fn send_file<'a>(&'a self, _bot_id: &'a str, _file: &'a Path, _caption: &'a str) -> ApiFuture<'a, ()> {
        ready(Err(crate::i18n::st().triggers.mcp.no_bot.to_owned())).boxed_local()
    }

    fn set_model(&self, _bot_id: &str, _model: &str) {}

    fn notify<'a>(&'a self, _bot_id: &'a str, _session_id: Option<&'a str>, _text: &'a str) -> ApiFuture<'a, ()> {
        ready(Err(crate::i18n::st().triggers.mcp.no_bot.to_owned())).boxed_local()
    }

    fn follow(&self, _bot_id: &str, _session_id: &str, _mode: FollowMode) {}
}

pub struct Mcp {
    hub: Rc<Hub>,
    pub(super) server: Rc<McpServer>,
    /// the access of another program of this computer
    external: RefCell<ExternalKey>,
    /// made at its first use, once the accounts area has opened the vault
    secrets: RefCell<Option<Rc<SecretStore>>>,
    /// the folder of `os-secret`, put first in the sessions' PATH
    bin: RefCell<Option<PathBuf>>,
    bots: RefCell<Rc<dyn Bots>>,
    pull_requests: RefCell<Option<Rc<PullRequests>>>,
    /// without the desktop app: the names of the keys its vault holds
    elsewhere: RefCell<Option<Unreachable>>,
}

impl Mcp {
    pub fn new(hub: &Rc<Hub>) -> Self {
        let api = Rc::new(api::Api { hub: hub.clone() });
        let server = McpServer::new(api, vec![Box::new(AutomationTools), Box::new(SessionTools), Box::new(SimulatorTools)], hub.version.clone());
        Self {
            hub: hub.clone(),
            server: Rc::new(server),
            external: RefCell::new(ExternalKey::new(&hub.config().data_dir.join("mcp-key"))),
            secrets: RefCell::default(),
            bin: RefCell::default(),
            bots: RefCell::new(Rc::new(NoBots)),
            pull_requests: RefCell::default(),
            elsewhere: RefCell::default(),
        }
    }

    // ── for the other areas ──

    /// The chat bots, once they run.
    pub fn bots_by(&self, bots: Rc<dyn Bots>) {
        *self.bots.borrow_mut() = bots;
    }

    pub(crate) fn bots(&self) -> Rc<dyn Bots> {
        self.bots.borrow().clone()
    }

    /// The keys the user gives the sessions.
    pub fn secret_store(&self) -> Option<Rc<SecretStore>> {
        if let Some(store) = self.secrets.borrow().clone() {
            return Some(store);
        }
        let vault = self.hub.app()?.accounts.vault();
        let changed = Rc::downgrade(&self.hub);
        let on_change = Box::new(move |session_id: &str| {
            if let Some(app) = changed.upgrade().and_then(|hub| hub.app()) {
                app.sessions.manager.secrets_changed(session_id);
            }
        });
        let placed = Rc::downgrade(&self.hub);
        let place = Box::new(move |session_id: &str| {
            let place = placed.upgrade()?.app()?.sessions.manager.place_of(session_id)?;
            let project = place.project.unwrap_or_else(|| project_of(Path::new(&place.cwd)).to_string_lossy().into_owned());
            // a session an agent or a program started gets the box every time, like one of a folder not trusted
            Some(KeyPlace { name: place.name, project, trigger: place.trigger, untrusted: place.untrusted || place.spawned })
        });
        // the API accounts of Settings > Accounts, offered under the variable their provider's programs read
        let listed = Rc::downgrade(&self.hub);
        let accounts = Box::new(move || {
            let Some(app) = listed.upgrade().and_then(|hub| hub.app()) else { return Vec::new() };
            let offered = app.accounts.list().into_iter().filter_map(|account| {
                let env_name = key_name(&account.api?.provider)?.to_owned();
                Some(AccountKey { env_name, account: account.id, name: account.name })
            });
            offered.collect()
        });
        let store = Rc::new(SecretStore::new(on_change, Box::new(now_ms), StoreOptions { vault, place, accounts }));
        *self.secrets.borrow_mut() = Some(store.clone());
        Some(store)
    }

    /// The variables that let a session's os-secret reach them.
    pub fn secret_env(&self, session_id: &str) -> Environment {
        let Some(bin) = self.bin.borrow().clone() else { return Environment::new() };
        let port = self.hub.config().port;
        let key = secrets_key(&self.hub.policy.borrow().secret, session_id);
        let bin = bin.to_string_lossy().into_owned();
        let search = build_claude_environment(&self.hub.env, &self.hub.config().passthrough).remove("PATH").filter(|path| !path.is_empty());
        let delimiter = if cfg!(windows) { ';' } else { ':' };
        let path = match search {
            Some(search) => format!("{bin}{delimiter}{search}"),
            None => bin,
        };
        Environment::from([("OPEN_SPACE_SECRETS".to_owned(), format!("http://127.0.0.1:{port}/secrets/{session_id}/{}", key.expose())), ("PATH".to_owned(), path)])
    }

    /// The --mcp-config of the open-space server, for a session whose folder was trusted: a restricted one could widen
    /// its own rights through it.
    pub fn open_space_config(&self, session_id: &str, untrusted: bool) -> Option<String> {
        if untrusted {
            return None;
        }
        let key = session_mcp_key(&self.hub.policy.borrow().secret, session_id);
        let url = format!("http://127.0.0.1:{}/mcp/{session_id}/{}", self.hub.config().port, key.expose());
        Some(open_space_mcp_config(&url))
    }

    /// The files of its own that the sessions may not read nor change.
    pub fn hidden_files(&self) -> Vec<String> {
        let vault = self.hub.app().and_then(|app| app.accounts.vault_file());
        vault.map(|file| file.to_string_lossy().into_owned()).into_iter().collect()
    }

    /// The open-space MCP server, and the address of `os-secret`.
    pub fn web(&self) -> Option<Rc<dyn sides::Mcp>> {
        Some(Rc::new(Web { hub: self.hub.clone(), server: self.server.clone() }))
    }

    pub fn web_secrets(&self) -> Option<Rc<dyn sides::Secrets>> {
        Some(Rc::new(Web { hub: self.hub.clone(), server: self.server.clone() }))
    }

    /// A key of the vault changed: the sessions it was handed to, and Settings > Keys.
    pub fn vault_changed(&self) {
        let store = self.secrets.borrow().clone();
        if let Some(store) = store {
            store.vault_changed();
        }
        self.hub.broadcast(self.keys_message());
        if let Some(app) = self.hub.app() {
            app.automation.vault_changed();
        }
    }

    // ── what it says ──

    fn keys_message(&self) -> OwnMessage {
        let app = self.hub.app();
        let vault = app.as_ref().and_then(|app| app.accounts.vault());
        let state = KeysState {
            storage: vault.as_ref().map_or(KeysStorage::Memory, |vault| vault.storage()),
            keys: vault.map(|vault| vault.list()).unwrap_or_default(),
            trashed_mods: app.map(|app| app.mods.in_trash()),
            unreachable: self.elsewhere.borrow().clone(),
        };
        OwnMessage::Keys { state }
    }

    /// The address other programs reach the MCP server at, with its key: the automatons' panel shows it.
    fn tell_external(&self) {
        let port = self.hub.config().port;
        let address = self.external.borrow().current().map(|key| Secret::from(format!("http://127.0.0.1:{port}/mcp/external/{}", key.expose())));
        if let Some(app) = self.hub.app() {
            app.automation.external_mcp(address);
        }
    }

    // ── pull requests ──

    /// The pull requests the sessions link; None once the server is gone.
    pub(crate) fn pull_requests(&self) -> Option<Rc<PullRequests>> {
        if let Some(pull_requests) = self.pull_requests.borrow().clone() {
            return Some(pull_requests);
        }
        let forges = self.hub.app()?.accounts.forges();
        let pull_requests = Rc::new(PullRequests::new(forges, Rc::new(Links { hub: self.hub.clone() })));
        *self.pull_requests.borrow_mut() = Some(pull_requests.clone());
        Some(pull_requests)
    }
}

impl Area for Mcp {
    async fn start(&self) -> io::Result<()> {
        *self.bin.borrow_mut() = Some(install_script(&self.hub.config().data_dir, &std::env::current_exe()?)?);
        self.tell_external();
        let hub = Rc::downgrade(&self.hub);
        spawn_local(async move {
            loop {
                sleep(SWEEP_EVERY).await;
                let Some(app) = hub.upgrade().filter(|hub| !hub.stopping()).and_then(|hub| hub.app()) else { return };
                let store = app.mcp.secrets.borrow().clone();
                if let Some(store) = store {
                    store.sweep();
                }
            }
        });
        Ok(())
    }

    async fn loaded(&self) {
        let with_vault = self.hub.app().is_some_and(|app| app.accounts.vault().is_some());
        if !with_vault {
            *self.elsewhere.borrow_mut() = read_vault_owners(&self.hub.config().data_dir.join("vault-keys.json"));
        }
    }

    fn listening(&self) {
        // the watched pull requests are read again every minute
        let hub = Rc::downgrade(&self.hub);
        spawn_local(async move {
            loop {
                sleep(PULL_REQUEST_POLL).await;
                let Some(app) = hub.upgrade().filter(|hub| !hub.stopping()).and_then(|hub| hub.app()) else { return };
                if let Some(pull_requests) = app.mcp.pull_requests() {
                    pull_requests.poll().await;
                }
            }
        });
    }

    async fn handle(&self, message: ClientMessage, _from: &Asker) -> Result<Option<ClientMessage>, String> {
        use ClientMessage as M;
        let vault = || self.hub.app().and_then(|app| app.accounts.vault());
        match message {
            M::ExternalMcp { enabled } => {
                let changed = {
                    let mut external = self.external.borrow_mut();
                    if enabled { external.renew().map(drop) } else { external.disable() }
                };
                // the key before stops working even when the file cannot be written: the pages hear it all the same
                self.tell_external();
                changed.map_err(|error| error.to_string())?;
            }
            M::SaveKey { name, value, scope } => {
                if let Some(vault) = vault() {
                    let scope = match scope {
                        VaultScope::Project { path } => {
                            let folder = resolve_allowed_directory(&path, &self.hub.config().roots, &self.hub.home);
                            folder.map(|folder| VaultScope::Project { path: project_of(&folder).to_string_lossy().into_owned() })
                        }
                        _ => Some(VaultScope::All),
                    };
                    if let Some(scope) = scope {
                        vault.set(&name, scope, &value);
                    }
                }
            }
            M::ReplaceKey { id, value } => {
                if let Some(vault) = vault() {
                    vault.replace(&id, &value);
                }
            }
            M::DeleteKey { id } => {
                if let Some(vault) = vault() {
                    vault.remove(&id);
                }
            }
            M::PullRequest { session_id, url, watched, unlink } => {
                if let Some(pull_requests) = self.pull_requests() {
                    pull_requests.set_watched(&session_id, &url, watched, unlink);
                }
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn hello(&self, _hello: &mut Hello, _page: &Page) -> Vec<OwnMessage> {
        vec![self.keys_message()]
    }

    fn secrets(&self) -> Vec<String> {
        let store = self.secrets.borrow().clone();
        let mut known: Vec<String> = store.map(|store| store.values().iter().map(|value| value.expose().to_owned()).collect()).unwrap_or_default();
        known.extend(self.external.borrow().current().map(|key| key.expose().to_owned()));
        known
    }
}

/// What the pull requests need of the sessions.
struct Links {
    hub: Rc<Hub>,
}

impl PullRequestsDeps for Links {
    fn sessions(&self) -> Vec<Linked> {
        let Some(app) = self.hub.app() else { return Vec::new() };
        let linked = app.sessions.manager.list().into_iter().map(|session| Linked {
            id: session.id,
            name: session.name,
            cwd: session.cwd,
            closed: session.state == SessionState::Closed,
            pull_requests: session.pull_requests.unwrap_or_default(),
        });
        linked.collect()
    }

    fn set_links(&self, session_id: &str, links: Vec<shared::types::PullRequestLink>) {
        if let Some(app) = self.hub.app() {
            app.sessions.manager.set_pull_requests(session_id, links);
        }
    }

    // the path of a reply from a bot: queued during a turn, a resting session wakes up
    fn wake(&self, session_id: &str, text: &str) -> Result<(), String> {
        match self.hub.app() {
            Some(app) => app.automation.wake(session_id, text),
            None => Ok(()),
        }
    }

    fn notify(&self, session_id: &str, text: &str) {
        if let Some(app) = self.hub.app() {
            app.mcp.bots().tell_followers(session_id, text);
        }
    }

    fn log(&self, message: &str) {
        self.hub.log(message, None);
    }

    fn follows_all(&self) -> bool {
        uses_pull_requests(self.hub.settings.borrow().preferences.tag_rules.as_ref())
    }

    fn follows_shipped(&self) -> bool {
        uses_shipped(self.hub.settings.borrow().preferences.tag_rules.as_ref())
    }

    fn driven(&self, session_id: &str, url: &str) -> bool {
        self.hub.app().is_some_and(|app| app.branches.git().2.is_auto(session_id, url))
    }

    fn drive<'a>(&'a self, session_id: &'a str, url: &'a str) -> LocalBoxFuture<'a, Result<(), String>> {
        async move {
            match self.hub.app() {
                Some(app) => app.branches.git().2.drive(session_id, url).await,
                None => Ok(()),
            }
        }
        .boxed_local()
    }

    // a computer or a phone is there for the news of any linked pull request
    fn shows(&self) -> bool {
        true
    }

    fn show(&self, session_id: &str, text: &str) {
        if let Some(app) = self.hub.app() {
            show_news(&app, session_id, text);
        }
    }
}

/// What answers behind `/mcp/…` and `/secrets/…`.
struct Web {
    hub: Rc<Hub>,
    server: Rc<McpServer>,
}

impl sides::Mcp for Web {
    fn key(&self, session_id: &str) -> Secret {
        session_mcp_key(&self.hub.policy.borrow().secret, session_id)
    }

    // never a session of a folder not trusted
    fn known(&self, session_id: &str) -> bool {
        self.hub.app().and_then(|app| app.sessions.manager.place_of(session_id)).is_some_and(|place| !place.untrusted)
    }

    fn external(&self) -> Option<Secret> {
        self.hub.app().and_then(|app| app.mcp.external.borrow().current().cloned())
    }

    fn messenger(&self, bot_id: &str) -> Option<Secret> {
        let bots = self.hub.app()?.mcp.bots();
        bots.list().iter().any(|bot| bot.id == bot_id).then(|| messenger_mcp_key(&self.hub.policy.borrow().secret, bot_id))
    }

    fn handle(&self, caller: sides::Caller, body: String) -> LocalBoxFuture<'static, sides::McpReply> {
        let server = self.server.clone();
        let caller = match caller {
            sides::Caller::Session(id) => server::Caller::Session(id),
            sides::Caller::External => server::Caller::External,
            sides::Caller::Messenger(id) => server::Caller::Messenger(id),
        };
        async move {
            let server::McpReply { status, json, notification, ready, sent } = server.handle(&caller, &body).await;
            sides::McpReply { status, json, notification, ready, sent }
        }
        .boxed_local()
    }
}

impl sides::Secrets for Web {
    fn key(&self, session_id: &str) -> Secret {
        secrets_key(&self.hub.policy.borrow().secret, session_id)
    }

    fn known(&self, session_id: &str) -> bool {
        self.hub.app().and_then(|app| app.sessions.manager.place_of(session_id)).is_some()
    }

    fn answer(&self, session_id: String, action: String, form: String) -> LocalBoxFuture<'static, SecretsReply> {
        let hub = self.hub.clone();
        async move {
            let Some(store) = hub.app().and_then(|app| app.mcp.secret_store()) else {
                return SecretsReply { status: 404, text: Secret::from("Unknown action.".to_owned()) };
            };
            answer_secrets(&store, &Asked { hub }, &session_id, &action, &form).await
        }
        .boxed_local()
    }

    fn run(&self, session_id: String, client: sides::ClientSocket) -> LocalBoxFuture<'static, ()> {
        let hub = self.hub.clone();
        async move {
            if let Some(store) = hub.app().and_then(|app| app.mcp.secret_store()) {
                commands::serve(&store, &Asked { hub }, &session_id, client).await;
            }
        }
        .boxed_local()
    }
}

/// What a session's `os-secret` needs of the server.
struct Asked {
    hub: Rc<Hub>,
}

impl Asked {
    /// The browsers that put a key in the session's own, or in the shared one.
    fn browser(&self, session_id: &str, shared: bool) -> Result<Rc<crate::browser::shared::SharedBrowser>, String> {
        let app = self.hub.app().ok_or_else(|| crate::i18n::st().sessions.no_browser.to_owned())?;
        app.browser.keys_for(session_id, shared)
    }
}

impl SecretsDeps for Asked {
    fn roots(&self) -> Vec<PathBuf> {
        self.hub.config().roots.clone()
    }

    fn ask<'a>(&'a self, session_id: &'a str, names: Vec<String>, why: &'a str, card: KeysCard) -> LocalBoxFuture<'a, Result<bool, String>> {
        let asked =
            self.hub.app().ok_or_else(|| crate::i18n::st().sessions.not_found.to_owned()).and_then(|app| app.sessions.manager.ask_secrets(session_id, names, why, Some(card)));
        async move { Ok(asked?.await.is_some()) }.boxed_local()
    }

    // a run nobody follows on a chat bot cannot wait for an answer in the page
    fn unattended(&self, session_id: &str) -> bool {
        let Some(app) = self.hub.app() else { return false };
        app.sessions.manager.place_of(session_id).is_some_and(|place| place.trigger) && !app.mcp.bots().followed(session_id)
    }

    fn sandboxed(&self, session_id: &str) -> bool {
        self.hub.app().is_none_or(|app| app.sessions.manager.sandboxed(session_id))
    }

    fn allow_command<'a>(&'a self, session_id: &'a str, command: String, cwd: &'a str, names: &'a [String]) -> LocalBoxFuture<'a, Result<bool, String>> {
        let app = self.hub.app().ok_or_else(|| crate::i18n::st().sessions.not_found.to_owned());
        let asked = app.and_then(|app| app.sessions.manager.ask_command(session_id, &command, cwd, names));
        async move { Ok(asked?.await) }.boxed_local()
    }

    fn clean_environment(&self, session_id: &str) -> Environment {
        let mut env = build_claude_environment(&self.hub.env, &self.hub.config().passthrough);
        if let Some(app) = self.hub.app() {
            env.extend(app.mcp.secret_env(session_id));
        }
        env
    }

    fn set_cookie(&self, session_id: &str, cookie: Cookie, shared: bool) -> LocalBoxFuture<'_, Result<(), String>> {
        let session_id = session_id.to_owned();
        async move { self.browser(&session_id, shared)?.set_cookie(&session_id, cookie, shared).await }.boxed_local()
    }

    fn sign_in(&self, session_id: &str, login: Login) -> LocalBoxFuture<'_, Result<(), String>> {
        let session_id = session_id.to_owned();
        async move { self.browser(&session_id, false)?.sign_in(&session_id, login).await }.boxed_local()
    }

    fn type_value(&self, session_id: &str, input: TypeInput) -> LocalBoxFuture<'_, Result<String, String>> {
        let session_id = session_id.to_owned();
        async move { self.browser(&session_id, input.shared)?.type_value(&session_id, input).await }.boxed_local()
    }
}
