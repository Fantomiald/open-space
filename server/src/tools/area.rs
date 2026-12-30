//! The Tools page in the server: what its messages do, what a session is handed of it, and the relay's two addresses.

use std::cell::RefCell;
use std::collections::HashSet;
use std::io;
use std::rc::{Rc, Weak};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use hyper::{Response, StatusCode};
use serde_json::{Map, Value, json};
use shared::accounts::agents::parse_custom_command;
use shared::types::{ClientMessage, ConnectionDo, OwnMessage, PartialPreferences, Secret, ToastKind, ToolsState};
use tokio::task::spawn_local;

use super::calls::ToolCalls;
use super::catalog::{self, NamedTool, SessionTool, agent_runner, catalog_tool, connection_for, forget_hidden, forget_uses, leave_connection};
use super::claude::{self, run_claude};
use super::connections::{Ask, Connections, ConnectionsDeps, Given, Gone, SignInAnswer};
use super::http::Web;
use super::imports::{Definition, Imports};
use super::local::{LocalLaunch, Locals, try_out};
use super::names::name_of_account;
use super::relay::{RelayedRequest, relay};
use crate::app::areas::{Area, Asker};
use crate::app::hub::{Hub, Page};
use crate::base::environment::{build_claude_environment, without_claude_only};
use crate::base::json;
use crate::keys::vault::{ShelfKind, prune_shelf};
use crate::settings::accounts::main_config;
use crate::web::http::{Body, reply, sides};
use crate::web::security::relay_key;

#[derive(Clone)]
struct Parts {
    connections: Rc<Connections>,
    claude: Rc<claude::Tools>,
    calls: ToolCalls,
    imports: Rc<Imports>,
    locals: Rc<Locals>,
}

/// How often the commands nobody uses any more are looked for.
const SWEEP_EVERY: Duration = Duration::from_secs(5 * 60);

pub struct Tools {
    hub: Rc<Hub>,
    /// None until the accounts area opened the shelf of the tokens
    parts: RefCell<Option<Parts>>,
    /// the commands being tried, so that a page asking again starts none twice
    trying: RefCell<HashSet<String>>,
}

/// The `--mcp-config` of the tools a session reaches through Snowkite.
fn config(servers: Vec<(String, String)>) -> Option<String> {
    let servers: Map<String, Value> = servers.into_iter().map(|(name, url)| (name, json!({ "type": "http", "url": url }))).collect();
    (!servers.is_empty()).then(|| json::stringify(&json!({ "mcpServers": servers })))
}

fn state_of(parts: &Parts, claude: claude::ClaudeServers) -> ToolsState {
    let connected = parts.connections.tools();
    let found = parts.imports.found(|name| connected.iter().any(|tool| tool.name == name));
    ToolsState { servers: claude.servers, connected, working: claude.working, found }
}

/// The preferences changed by a tool or a server gone, without holding up what removed it.
fn apply(hub: &Weak<Hub>, changes: PartialPreferences) {
    let Some(app) = hub.upgrade().and_then(|hub| hub.app()) else { return };
    spawn_local(async move {
        if let Err(error) = app.accounts.apply_preferences(changes).await {
            app.hub.log("cannot save the choices of the Tools page", Some(&error));
        }
    });
}

impl Tools {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone(), parts: RefCell::default(), trying: RefCell::default() }
    }

    fn parts(&self) -> Option<Parts> {
        self.parts.borrow().clone()
    }

    fn ready(&self) -> Result<Parts, String> {
        self.parts().ok_or_else(|| "the tools are not ready".to_owned())
    }

    /// The connections, for the mods and for a session that asks for a sign-in.
    pub fn connections(&self) -> Option<Rc<Connections>> {
        self.parts().map(|parts| parts.connections)
    }

    /// Snowkite's own calls to the tools connected, for the mods' services.
    pub fn calls(&self) -> Option<ToolCalls> {
        self.parts().map(|parts| parts.calls)
    }

    pub fn tell(&self) {
        let Some(parts) = self.parts() else { return };
        let state = state_of(&parts, parts.claude.state());
        self.hub.broadcast(OwnMessage::Tools { state });
    }

    /// The connection a session of `runner` (an account's id, or `agent:<cli>`) uses of each tool, by the tool's name.
    fn connections_of(&self, runner: &str) -> Vec<(String, String)> {
        let Some(parts) = self.parts() else { return Vec::new() };
        let uses = self.hub.settings.borrow().preferences.tool_uses.clone();
        let used = |tool: &shared::types::ConnectedTool| connection_for(tool, uses.as_ref(), runner).map(|id| (tool.name.clone(), id.to_owned()));
        parts.connections.tools().iter().filter_map(used).collect()
    }

    /// The `--mcp-config` that hands a session of `runner` the tools Snowkite is signed in to, without those `off` (its
    /// trigger's or role's). The caller gives none to a session whose folder was not trusted.
    pub fn tool_servers(&self, session_id: &str, runner: &str, off: &[String]) -> Option<String> {
        let port = self.hub.config().port;
        let secret = self.hub.policy.borrow().secret.clone();
        let address = |id: &str| format!("http://127.0.0.1:{port}/relay/{session_id}/{id}/{}", relay_key(&secret, session_id, id).expose());
        config(self.connections_of(runner).into_iter().filter(|(name, _)| !off.contains(name)).map(|(name, id)| (name, address(&id))).collect())
    }

    /// The servers of Claude Code a session on this account starts without.
    pub fn hidden_servers(&self, account: &str) -> Vec<String> {
        let Some(parts) = self.parts() else { return Vec::new() };
        let hidden = self.hub.settings.borrow().preferences.hidden_servers.clone();
        catalog::denied_servers(&parts.claude.state().servers, &parts.connections.tools(), account, hidden.as_ref())
    }

    /// The tools "@" can name in a session of `runner`; `claude`: it runs on Claude Code, whose own servers it has.
    pub fn named_tools(&self, runner: &str, claude: bool) -> Vec<NamedTool> {
        let Some(parts) = self.parts() else { return Vec::new() };
        let (uses, hidden, github) = {
            let settings = self.hub.settings.borrow();
            let preferences = &settings.preferences;
            (preferences.tool_uses.clone(), preferences.hidden_servers.clone(), preferences.forges.as_ref().is_some_and(|forges| forges.get("github") == Some(&true)))
        };
        let servers: Vec<SessionTool> = catalog::servers_of(&parts.claude.state().servers, &parts.connections.tools(), runner, claude, uses.as_ref(), hidden.as_ref());
        catalog::named_tools(&servers, github)
    }

    /// The relay's addresses, for the web server.
    pub fn web(&self) -> Option<Rc<dyn sides::Tools>> {
        let app = self.hub.app()?;
        Some(Rc::new(WebTools { hub: Rc::downgrade(&app.hub) }))
    }

    /// Whether a session may reach a connection now: its tool not turned off since for the account or agent it is on.
    fn reaches(&self, session_id: &str, connection: &str) -> bool {
        let Some(app) = self.hub.app() else { return false };
        let Some(session) = app.sessions.manager.list().into_iter().find(|session| session.id == session_id) else { return false };
        let Some(name) = self.connections().and_then(|connections| connections.name_of(connection)) else { return false };
        if session.untrusted == Some(true) {
            return false;
        }
        let runner = session.provider.as_deref().map_or_else(|| session.account.clone().unwrap_or_default(), agent_runner);
        self.connections_of(&runner).iter().any(|(used, _)| *used == name)
    }

    /// What runs the server of a connection, in the folder of the session that uses it; None when no program does.
    fn command_launch(&self, connection: &str, session_id: Option<&str>) -> Option<LocalLaunch> {
        let (program, args, variables) = self.connections()?.command_of(connection)?;
        let app = self.hub.app()?;
        let session = session_id.and_then(|id| app.sessions.manager.list().into_iter().find(|session| session.id == id));
        let base = without_claude_only(&build_claude_environment(&self.hub.env, &self.hub.config().passthrough));
        let node = app.accounts.browser_node_found().flatten().map(|node| node.to_string_lossy().into_owned());
        let cwd = session.map_or_else(|| self.hub.home.clone(), |session| session.cwd).into();
        Some(LocalLaunch { program, args, variables, base, node, cwd })
    }

    fn sweep_often(&self) {
        let hub = Rc::downgrade(&self.hub);
        spawn_local(async move {
            loop {
                tokio::time::sleep(SWEEP_EVERY).await;
                let Some(app) = hub.upgrade().filter(|hub| !hub.stopping()).and_then(|hub| hub.app()) else { return };
                if let Some(parts) = app.tools.parts() {
                    parts.locals.sweep(|session, connection| app.tools.reaches(session, connection));
                }
            }
        });
    }

    fn gone(&self, gone: &Gone) {
        let uses = self.hub.settings.borrow().preferences.tool_uses.clone().unwrap_or_default();
        let uses = if gone.last {
            forget_uses(uses, Some(&gone.name), None)
        } else {
            let Some(app) = self.hub.app() else { return };
            let accounts = app.accounts.list().into_iter().map(|account| account.id);
            let runners: Vec<String> = accounts.chain(app.accounts.agents_ready().iter().map(|cli| agent_runner(cli.as_str()))).collect();
            leave_connection(uses, &runners, &gone.connection, &gone.name, gone.first)
        };
        apply(&Rc::downgrade(&self.hub), PartialPreferences { tool_uses: Some(uses), ..PartialPreferences::default() });
        // a mod that used it says it is not connected any more
        if let Some(app) = self.hub.app() {
            app.mods.announce();
        }
    }

    fn server_removed(&self, name: &str) {
        let hidden = self.hub.settings.borrow().preferences.hidden_servers.clone();
        if let Some(hidden) = hidden {
            let hidden = forget_hidden(hidden, Some(name), None);
            apply(&Rc::downgrade(&self.hub), PartialPreferences { hidden_servers: Some(hidden), ..PartialPreferences::default() });
        }
    }

    /// Hears a server run by a command answer once, as the user has just asked for it; it stays in the list when it does not.
    fn try_command(&self, page: &Rc<Page>, id: String) {
        let (Some(parts), Some(launch)) = (self.parts(), self.command_launch(&id, None)) else { return };
        self.trying.borrow_mut().insert(id.clone());
        let hub = self.hub.clone();
        self.later(page, async move {
            let answered = try_out(&launch).await;
            parts.connections.heard(&id, answered.is_ok());
            if let Some(app) = hub.app() {
                app.tools.trying.borrow_mut().remove(&id);
            }
            answered
        });
    }

    /// Starts once each command of an earlier run, to know how it stands. None is told of: its tile says it.
    fn try_unheard(&self, connections: &Rc<Connections>) {
        for id in connections.unheard_commands() {
            let Some(launch) = self.command_launch(&id, None).filter(|_| self.trying.borrow_mut().insert(id.clone())) else { continue };
            let (hub, connections) = (self.hub.clone(), connections.clone());
            spawn_local(async move {
                connections.heard(&id, try_out(&launch).await.is_ok());
                if let Some(app) = hub.app() {
                    app.tools.trying.borrow_mut().remove(&id);
                }
            });
        }
    }

    fn import(&self, page: &Rc<Page>, from: &str, name: &str) -> Result<(), String> {
        let Parts { connections, imports, .. } = self.ready()?;
        match imports.read(from, name)? {
            Definition::Remote { url, headers } if headers.is_empty() => {
                connections.add_as(Ask::Server { name, url: &url }, true)?;
            }
            Definition::Remote { url, headers } => {
                connections.add_given(name, Given::Remote(&url), &headers, true)?;
            }
            Definition::Command { program, args, variables } => {
                let id = connections.add_given(name, Given::Command(&program, &args), &variables, true)?;
                self.try_command(page, id);
            }
        }
        Ok(())
    }

    /// Runs what takes long on its own, and tells the page that asked why it failed.
    fn later(&self, page: &Rc<Page>, work: impl Future<Output = Result<(), String>> + 'static) {
        let (hub, page) = (self.hub.clone(), page.clone());
        spawn_local(async move {
            if let Err(text) = work.await {
                hub.send(&page, OwnMessage::Toast { kind: ToastKind::Error, text, r#ref: None, back: None });
            }
        });
    }
}

/// A callback of the tools' own, to the area while the server is there.
fn back(hub: &Weak<Hub>, call: impl FnOnce(&Tools)) {
    if let Some(app) = hub.upgrade().and_then(|hub| hub.app()) {
        call(&app.tools);
    }
}

impl Area for Tools {
    async fn start(&self) -> io::Result<()> {
        let app = self.hub.app().ok_or_else(|| io::Error::other("the app is gone"))?;
        let config = self.hub.config();
        let hub = Rc::downgrade(&self.hub);
        let keys = app.accounts.key_shelf(ShelfKind::Tool);
        let web = Rc::new(Web::new(&self.hub.env));
        let port = config.port;
        let calls: Rc<std::cell::OnceCell<ToolCalls>> = Rc::default();
        let naming = calls.clone();
        let (changed, removed, taken, logs) = (hub.clone(), hub.clone(), hub.clone(), self.hub.clone());
        let connections = Connections::new(ConnectionsDeps {
            file: config.data_dir.join("connections.json"),
            keys: keys.clone(),
            redirect: format!("http://127.0.0.1:{port}/relay/callback"),
            open_browser: Box::new(crate::terminal::desktop::open_web_page),
            changed: Box::new(move || back(&changed, Tools::tell)),
            removed: Box::new(move |gone| back(&removed, |tools| tools.gone(gone))),
            taken: Box::new(move |name| {
                let parts = taken.upgrade().and_then(|hub| hub.app()).and_then(|app| app.tools.parts());
                parts.is_some_and(|parts| parts.claude.state().servers.iter().any(|server| server.name == name))
            }),
            log: Box::new(move |message| logs.log(message, None)),
            name_for: Some(Box::new(move |id, tool| {
                let Some(calls) = naming.get().cloned() else { return ready(String::new()).boxed_local() };
                async move { name_of_account(tool.as_deref(), async |name, args| calls.call(&id, name, args, false).await).await }.boxed_local()
            })),
            web,
            now: Box::new(crate::base::now_ms),
        });
        let shared = ToolCalls::new(connections.clone());
        let _ = calls.set(shared.clone());
        if let Err(error) = prune_shelf(keys.as_ref(), |id| connections.has(id)) {
            self.hub.log("cannot forget the sign-ins of tools gone", Some(&error.to_string()));
        }
        let own = main_config(&self.hub.env, &self.hub.home).global_file;
        let imports = Rc::new(Imports::new(self.hub.env.clone(), self.hub.home.clone().into(), own));
        let (finds, envs, lists, changed, removed) = (hub.clone(), hub.clone(), hub.clone(), hub.clone(), hub.clone());
        let claude = claude::Tools::new(claude::ToolsDeps {
            claude: Box::new(move || Some(finds.upgrade()?.claude()?.binary.path.clone())),
            env: Box::new(move |account| {
                let accounts = envs.upgrade().and_then(|hub| hub.app()).and_then(|app| app.accounts.claude_accounts());
                accounts.ok_or_else(|| "the app is stopping".to_owned())?.env(account)
            }),
            accounts: Box::new(move || {
                let accounts = lists.upgrade().and_then(|hub| hub.app()).and_then(|app| app.accounts.claude_accounts());
                std::iter::once(String::new()).chain(accounts.map(|accounts| accounts.ids()).unwrap_or_default()).collect()
            }),
            file: main_config(&self.hub.env, &self.hub.home).global_file,
            folder: config.data_dir.join("empty"),
            changed: Box::new(move |state| {
                back(&changed, |tools| {
                    if let Some(parts) = tools.parts() {
                        tools.hub.broadcast(OwnMessage::Tools { state: state_of(&parts, state) });
                    }
                });
            }),
            removed: Box::new(move |name| back(&removed, |tools| tools.server_removed(name))),
            run: run_claude(),
            now: Box::new(crate::base::now_ms),
        });
        *self.parts.borrow_mut() = Some(Parts { connections, claude, calls: shared, imports, locals: Rc::default() });
        self.sweep_often();
        Ok(())
    }

    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        use ClientMessage as M;
        match message {
            M::Tools { list: true, .. } => self.tell(),
            // none is waited for: Claude Code takes a second to answer, a sign-in minutes
            M::Tools { again, .. } => {
                let Parts { connections, claude, .. } = self.ready()?;
                self.try_unheard(&connections);
                spawn_local(async move { tokio::join!(claude.refresh(again), connections.refresh(again)) });
            }
            M::AddTool { tool, account } => {
                let Parts { connections, claude, .. } = self.ready()?;
                if !catalog_tool(&tool).is_some_and(|tool| tool.claude_only) {
                    connections.add(Ask::Tool(&tool))?;
                } else {
                    self.later(&from.page, async move {
                        let name = claude.add(Ask::Tool(&tool)).await?;
                        if let Some(account) = account {
                            claude.login(&name, &account).await;
                        }
                        Ok(())
                    });
                }
            }
            M::AddServer { name, url, key: None, .. } => {
                self.ready()?.connections.add(Ask::Server { name: &name, url: url.expose() })?;
            }
            M::AddServer { name, url, key: Some(key), header } => {
                let header = header.unwrap_or_else(|| "Authorization".to_owned());
                // a key alone goes as a bearer; one typed with its scheme ("Basic …") as it is
                let bare = header.eq_ignore_ascii_case("authorization") && !key.expose().contains(' ');
                let value = if bare { Secret::from(format!("Bearer {}", key.expose())) } else { key };
                self.ready()?.connections.add_given(&name, Given::Remote(url.expose()), &[(header, value)], false)?;
            }
            M::AddCommand { name, command } => {
                let command = parse_custom_command(command.expose()).command.ok_or_else(|| crate::i18n::st().tools.bad_command.to_owned())?;
                let variables: Vec<(String, Secret)> = command.env.iter().map(|(name, value)| (name.to_owned(), value.clone())).collect();
                let id = self.ready()?.connections.add_given(&name, Given::Command(&command.program, &command.args), &variables, false)?;
                self.try_command(&from.page, id);
            }
            M::ImportServer { from: agent, name } => self.import(&from.page, &agent, &name)?,
            M::Connection { id, r#do } => {
                let Parts { connections, .. } = self.ready()?;
                match r#do {
                    ConnectionDo::Cancel => connections.cancel(&id),
                    ConnectionDo::Login if connections.command_of(&id).is_some() => self.try_command(&from.page, id),
                    ConnectionDo::Login => drop(spawn_local(async move { connections.login(&id).await })),
                    ConnectionDo::Remove => drop(spawn_local(async move { connections.remove(&id).await })),
                    ConnectionDo::Other(_) => {}
                }
            }
            M::NameConnection { id, label } => self.ready()?.connections.name(&id, &label),
            M::RemoveServer { name } => {
                let Parts { connections, claude, .. } = self.ready()?;
                if connections.imported(&name) {
                    // the agent it was taken from keeps its own
                    spawn_local(async move { connections.remove_tool(&name).await });
                    return Ok(None);
                }
                self.later(&from.page, async move {
                    let (_, removed) = tokio::join!(connections.remove_tool(&name), claude.remove(&name));
                    removed
                });
            }
            M::ServerLogin { name, account } => {
                let Parts { claude, .. } = self.ready()?;
                spawn_local(async move { claude.login(&name, &account).await });
            }
            M::ServerLoginCancel { name, account } => self.ready()?.claude.cancel(&name, &account),
            M::ServerLogout { name, account } => {
                let Parts { claude, .. } = self.ready()?;
                spawn_local(async move { claude.logout(&name, &account).await });
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    async fn shutdown(&self) {
        let Some(Parts { connections, claude, locals, .. }) = self.parts() else { return };
        connections.stop();
        locals.stop();
        claude.stop();
        // what was waiting is let go, and ends the program it ran
        tokio::task::yield_now().await;
    }
}

struct WebTools {
    hub: Weak<Hub>,
}

impl sides::Tools for WebTools {
    fn key(&self, session_id: &str, connection: &str) -> Secret {
        let Some(hub) = self.hub.upgrade() else { return Secret::from(String::new()) };
        let secret = hub.policy.borrow().secret.clone();
        relay_key(&secret, session_id, connection)
    }

    fn known(&self, session_id: &str, connection: &str) -> bool {
        self.hub.upgrade().and_then(|hub| hub.app()).is_some_and(|app| app.tools.reaches(session_id, connection))
    }

    fn relay(&self, session_id: String, connection: String, request: RelayedRequest) -> LocalBoxFuture<'static, Response<Body>> {
        let app = self.hub.upgrade().and_then(|hub| hub.app());
        let parts = app.as_ref().and_then(|app| app.tools.parts());
        let launch = app.and_then(|app| app.tools.command_launch(&connection, Some(&session_id)));
        async move {
            let Some(Parts { connections, locals, .. }) = parts else { return reply::empty(StatusCode::NOT_FOUND) };
            match launch {
                Some(launch) => locals.relay(&session_id, &connection, &connections.name_of(&connection).unwrap_or_default(), &launch, request).await,
                None => relay(&connections, &connection, request).await,
            }
        }
        .boxed_local()
    }

    fn answer(&self, state: &str, code: Option<&str>, issuer: Option<&str>) -> SignInAnswer {
        let connections = self.hub.upgrade().and_then(|hub| hub.app()).and_then(|app| app.tools.connections());
        connections.map_or(SignInAnswer::Unknown, |connections| connections.answer(state, code, issuer))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;
    use std::rc::Rc;

    use serde_json::{Value, json};
    use shared::types::ClientMessage;

    use super::*;
    use crate::app::App;
    use crate::claude::process::ClaudeBinary;
    use crate::i18n::st;
    use crate::tools::connections::tests::{local, until};
    use crate::tools::fake::Service;
    use crate::web::security::Principal;

    struct Ui {
        asker: Asker,
        screen: crate::app::tests::Screen,
    }

    impl Ui {
        async fn next(&mut self) -> Value {
            self.screen.next().await
        }

        /// The next Tools page state that passes.
        async fn state(&mut self, passes: impl Fn(&Value) -> bool) -> Value {
            loop {
                let message = self.next().await;
                if message["t"] == "tools" && passes(&message["state"]) {
                    return message["state"].clone();
                }
            }
        }

        async fn send(&mut self, app: &App, message: Value) -> Result<(), String> {
            let message: ClientMessage = serde_json::from_value(message).unwrap();
            app.tools.handle(message, &self.asker).await.map(|left| assert!(left.is_none(), "not answered"))
        }
    }

    async fn page(app: &Rc<App>) -> Ui {
        let (page, screen) = crate::app::tests::page(app, Principal::Master, false).await;
        Ui { asker: Asker { page, from_device: false }, screen }
    }

    /// An app on `folder`, its areas the tools need started, and a `claude` that says its servers need a sign-in.
    async fn app(folder: &Path) -> Rc<App> {
        use std::os::unix::fs::PermissionsExt;
        let app = crate::app::tests::app(folder);
        let script = folder.join("claude");
        std::fs::write(&script, "#!/bin/sh\necho '  Status: ! Needs authentication'\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        app.hub.set_claude(ClaudeBinary { path: script.to_string_lossy().into_owned(), version: "1.0.0".to_owned() });
        app.tools.start().await.unwrap();
        app
    }

    /// A tool signed in to from the page, as the user would.
    async fn signed_in(app: &Rc<App>, page: &mut Ui, tool: &Service) -> String {
        tool.set(|how| how.open = true);
        page.send(app, json!({ "t": "addServer", "name": "mine", "url": tool.url })).await.unwrap();
        let state = page.state(|state| state["connected"][0]["connections"][0]["status"] == "connected").await;
        state["connected"][0]["connections"][0]["id"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn tells_the_page_the_servers_of_claude_code_and_reads_how_they_stand() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let definitions = json!({ "mcpServers": { "linear": { "type": "http", "url": "https://mcp.linear.app/mcp" } } });
            std::fs::write(folder.path().join(".claude.json"), definitions.to_string()).unwrap();
            let app = app(folder.path()).await;
            let mut page = page(&app).await;
            page.send(&app, json!({ "t": "tools", "list": true })).await.unwrap();
            let state = page.state(|_| true).await;
            assert_eq!((&state["servers"][0]["name"], &state["servers"][0]["accounts"][""]["status"]), (&json!("linear"), &json!("checking")));
            assert_eq!((&state["connected"], &state["working"]), (&json!([]), &json!([])));
            page.send(&app, json!({ "t": "tools" })).await.unwrap();
            page.state(|state| state["servers"][0]["accounts"][""]["status"] == "signedOut").await;
        })
        .await;
    }

    #[tokio::test]
    async fn hands_a_session_the_tools_connected_for_its_account_and_takes_them_back() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let app = app(folder.path()).await;
            let mut page = page(&app).await;
            let tool = Service::start("http://127.0.0.1:4848/relay/callback").await;
            assert_eq!(app.tools.tool_servers("s1", "", &[]), None, "nothing connected, nothing added");
            let id = signed_in(&app, &mut page, &tool).await;
            // the user then defines a server of the same name in Claude Code
            let definitions = json!({ "mcpServers": { "mine": { "type": "http", "url": "https://mcp.example.com" }, "other": { "command": "x" } } });
            std::fs::write(folder.path().join(".claude.json"), definitions.to_string()).unwrap();
            let config: Value = serde_json::from_str(&app.tools.tool_servers("s1", "", &[]).unwrap()).unwrap();
            let address = config["mcpServers"]["mine"]["url"].as_str().unwrap();
            let port = app.hub.config().port;
            assert!(address.starts_with(&format!("http://127.0.0.1:{port}/relay/s1/{id}/")) && config["mcpServers"]["mine"]["type"] == "http", "{config}");
            assert!(!config.to_string().contains(&tool.origin), "the session is never told where the tool is");
            assert_eq!(app.tools.tool_servers("s1", "", &["mine".to_owned()]), None, "turned off by its trigger");
            // Claude Code's own server of the same name gives way, and "@" names what is left
            assert_eq!(app.tools.hidden_servers(""), ["mine"]);
            let named: Vec<String> = app.tools.named_tools("", true).into_iter().map(|tool| tool.name).collect();
            assert_eq!(named, ["mine", "other"]);
            app.hub.settings.borrow_mut().preferences.tool_uses = Some([(String::new(), [("mine".to_owned(), "off".to_owned())].into_iter().collect())].into_iter().collect());
            assert_eq!(app.tools.tool_servers("s1", "", &[]), None, "turned off for the account");
            assert!(app.tools.tool_servers("s1", "agent:codex", &[]).is_some());
        })
        .await;
    }

    #[tokio::test]
    async fn forgets_the_choices_of_a_tool_removed_and_keeps_those_left_without_a_word() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let app = app(folder.path()).await;
            let mut page = page(&app).await;
            let tool = Service::start("http://127.0.0.1:4848/relay/callback").await;
            let id = signed_in(&app, &mut page, &tool).await;
            page.send(&app, json!({ "t": "nameConnection", "id": id, "label": "Work" })).await.unwrap();
            page.state(|state| state["connected"][0]["connections"][0]["label"] == "Work").await;
            app.hub.settings.borrow_mut().preferences.tool_uses = Some([(String::new(), [("mine".to_owned(), id.clone())].into_iter().collect())].into_iter().collect());
            page.send(&app, json!({ "t": "removeServer", "name": "mine" })).await.unwrap();
            page.state(|state| state["connected"] == json!([])).await;
            until(|| app.hub.settings.borrow().preferences.tool_uses.as_ref().is_some_and(|uses| uses.is_empty())).await;
            assert!(folder.path().join("connections.json").exists());
        })
        .await;
    }

    #[tokio::test]
    async fn refuses_out_loud_what_it_cannot_add() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let app = app(folder.path()).await;
            let mut page = page(&app).await;
            let tool = Service::start("http://127.0.0.1:4848/relay/callback").await;
            signed_in(&app, &mut page, &tool).await;
            let again = page.send(&app, json!({ "t": "addServer", "name": "mine", "url": tool.url })).await;
            assert_eq!(again, Err((st().tools.taken)("mine")));
        })
        .await;
    }
}
