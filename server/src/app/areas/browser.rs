//! Browsers: each session's own Chrome and the one shared by all, as the app gives them to the sessions, the
//! pages and the server's addresses.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use serde_json::Value;
use shared::accounts::browser::{browser_id, lane_of, session_of_browser};
use shared::lists::redact::mask_known;
use shared::types::{AccountsBrowser, ClientMessage, Hello, Num, OwnMessage, Secret};
use tokio::task::spawn_local;

use super::{Area, Asker};
use crate::agents::session::added::find_program;
use crate::app::hub::{Hub, Page};
use crate::base::json::Json;
use crate::browser::session::{
    Browsers, Npx, Options, accounts_browser_of, browser_mcp_config, find_chrome, has_own_playwright, open_user_chrome, playwright_program, run_quietly, tester_agents,
    tester_lane, user_mcp_servers,
};
use crate::browser::shared::SharedBrowser;
use crate::i18n::st;
use crate::sessions::manager::BrowserLaunch;
use crate::web::http::sides;
use crate::web::security::browser_key;

pub struct Browser {
    hub: Rc<Hub>,
    browsers: Rc<Browsers>,
    shared: Rc<SharedBrowser>,
    /// the user's own MCP servers, their Playwright among them
    user_servers: Box<dyn Fn() -> Json>,
}

/// The key to a session's own browser.
fn own_key(hub: &Hub, session_id: &str) -> Secret {
    browser_key(&hub.policy.borrow().secret, session_id)
}

/// The key to the shared browser, apart from the session's own: a restricted session never gets it.
fn shared_key(hub: &Hub, session_id: &str) -> Secret {
    own_key(hub, &format!("shared:{session_id}"))
}

fn known(hub: &Hub, session_id: &str) -> bool {
    hub.app().is_some_and(|app| app.sessions.manager.list().iter().any(|session| session.id == session_id))
}

impl Browser {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self::with_chrome(hub, find_chrome(&hub.env))
    }

    /// `new` with the Chrome given (None: none on this computer).
    pub fn with_chrome(hub: &Rc<Hub>, chrome: Option<PathBuf>) -> Self {
        let folder = hub.config().data_dir.join("browsers");
        let (told, log) = (hub.clone(), hub.clone());
        let browsers = Browsers::new(Options {
            chrome,
            folder: folder.clone(),
            on_state: Box::new(move |id, browser| {
                let (session_id, lane) = (session_of_browser(id).to_owned(), Num(lane_of(id).into()));
                told.broadcast(OwnMessage::Browser { session_id, lane, browser: browser.cloned() });
            }),
            log: Box::new(move |what, why| log.log(what, Some(why))),
        });
        let (kept, log) = (hub.clone(), hub.clone());
        let shared = SharedBrowser::plug(&browsers, folder, move || kept.settings.borrow().preferences.kept_sites.clone(), move |what, why| log.log(what, Some(why)));
        let user_servers = Box::new(user_mcp_servers(PathBuf::from(&hub.home).join(".claude.json")));
        Self { hub: hub.clone(), browsers, shared, user_servers }
    }

    /// Where a session's Playwright finds its browser (launched on the first call), and the browser of the user's own
    /// accounts chosen in the settings, the shared one or their Chrome, unless the session's folder was not trusted.
    pub fn launch(&self, session_id: &str, untrusted: bool, accounts: AccountsBrowser) -> BrowserLaunch {
        let accounts = accounts_browser_of(accounts, untrusted);
        let chrome = accounts == Some(AccountsBrowser::Chrome);
        // this program, run as the filter that hides the session's keys in what Playwright answers: without it, no browser
        let filter = std::env::current_exe().ok().filter(|_| self.browsers.available());
        let Some(filter) = filter else { return BrowserLaunch { chrome, ..BrowserLaunch::default() } };
        let filter = filter.to_string_lossy();
        let base = format!("http://127.0.0.1:{}/browser/{session_id}", self.hub.config().port);
        let endpoint = format!("{base}/cdp/{}", own_key(&self.hub, session_id).expose());
        let shared = (accounts == Some(AccountsBrowser::Shared)).then(|| format!("{base}/shared/{}", shared_key(&self.hub, session_id).expose()));
        let servers = (self.user_servers)();
        let npx = match self.playwright(&servers) {
            Ok(npx) => npx,
            Err(program) => {
                self.hub.log(&format!("no browser for the session: {program} was not found (npx comes with Node.js 20 or newer)"), None);
                return BrowserLaunch { chrome, ..BrowserLaunch::default() };
            }
        };
        BrowserLaunch {
            mcp_config: Some(browser_mcp_config(&endpoint, &servers, shared.as_deref(), Some(&filter), npx.as_ref())),
            agents: Some(tester_agents(&endpoint, &servers, &st().prompt.tester, shared.as_deref(), chrome, Some(&filter), npx.as_ref())),
            chrome,
        }
    }

    /// What the Playwright server starts with: the `npx` beside the Node found when the PATH gives another or none (None:
    /// the config as it is). Err: the program that is not there.
    fn playwright(&self, servers: &Json) -> Result<Option<Npx>, String> {
        let node = self.hub.app().and_then(|app| app.accounts.browser_node_found());
        let Some(node) = node.filter(|_| !has_own_playwright(servers)) else {
            // the user's own, or Node not looked for yet
            let missing = playwright_program(servers).filter(|program| find_program(program, &self.hub.env).is_none());
            return missing.map_or(Ok(None), Err);
        };
        let (name, runs) = if cfg!(windows) { ("npx.cmd", "node.exe") } else { ("npx", "node") };
        let node = node.ok_or("npx")?;
        let npx = Some(node.with_file_name(name)).filter(|npx| npx.is_file()).ok_or("npx")?;
        let search = self.hub.env.get("PATH").or_else(|| self.hub.env.get("Path")).map(String::as_str).unwrap_or_default();
        let first = |name: &str| std::env::split_paths(search).map(|folder| folder.join(name)).find(|file| file.is_file());
        // `npx` runs the `node` the PATH gives first: both have to be those found
        if first(name).as_ref() == Some(&npx) && first(runs).as_ref() == Some(&node) {
            return Ok(None);
        }
        let folders = npx.parent().map(PathBuf::from).into_iter().chain(std::env::split_paths(search));
        // a folder whose name holds the separator of PATH cannot be in it
        let path = std::env::join_paths(folders).map_err(|_| "npx")?;
        Ok(Some(Npx { file: npx.to_string_lossy().into_owned(), path: path.to_string_lossy().into_owned() }))
    }

    /// Whether this computer has a Chrome but its Playwright server cannot start for want of Node.
    pub fn lacks_node(&self) -> bool {
        let of_node = |program: &str| Path::new(program).file_stem().is_some_and(|stem| stem == "npx" || stem == "node");
        let looked = self.hub.app().is_some_and(|app| app.accounts.browser_node_found().is_some());
        looked && self.browsers.available() && self.playwright(&(self.user_servers)()).is_err_and(|program| of_node(&program))
    }

    /// Opens the user's own Chrome.
    pub fn open_user_chrome(&self) {
        spawn_local(open_user_chrome(cfg!(target_os = "macos"), run_quietly));
    }

    /// The session rests: its browser stops.
    pub fn rested(&self, session_id: &str) {
        drop(self.browsers.stop_session(session_id));
    }

    /// The session is gone, its tabs with it.
    pub async fn forgotten(&self, session_id: &str) {
        self.browsers.forget(session_id).await;
    }

    /// A sub-agent of the session is done: a tester's browser goes with it, rather than staying in the views.
    pub fn subagent_left(&self, session_id: &str, kind: &str) {
        let lane = tester_lane(kind);
        if lane > 0 {
            drop(self.browsers.stop(&browser_id(session_id, lane)));
        }
    }

    /// Where `os-secret` puts a session's key: its own browser, or the shared one only if it was given it.
    pub fn keys_for(&self, session_id: &str, shared: bool) -> Result<Rc<SharedBrowser>, String> {
        if !self.browsers.available() {
            return Err(st().sessions.no_browser.to_owned());
        }
        if shared && !self.hub.app().is_some_and(|app| app.sessions.manager.has_shared_browser(session_id)) {
            return Err("this session has no shared browser".to_owned());
        }
        Ok(self.shared.clone())
    }

    /// The browsers behind the server's addresses.
    pub fn web(&self) -> Option<Rc<dyn sides::Browsers>> {
        Some(Rc::new(Web { hub: self.hub.clone(), browsers: self.browsers.clone(), shared: self.shared.clone() }))
    }
}

impl Area for Browser {
    async fn loaded(&self) {
        let Some(app) = self.hub.app() else { return };
        let known: HashSet<String> = app.sessions.manager.list().into_iter().map(|session| session.id).collect();
        let browsers = self.browsers.clone();
        spawn_local(async move { browsers.sweep_profiles(&known).await });
    }

    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        match message {
            ClientMessage::Browser { session_id, lane, action } => {
                if known(&self.hub, &session_id)
                    && let Err(why) = self.browsers.act(&browser_id(&session_id, lane.0 as u32), action).await
                {
                    self.hub.log("browser", Some(&why));
                }
            }
            // a click lost while a tab closes is not worth telling
            ClientMessage::BrowserInput { session_id, lane, input } => {
                let _ = self.browsers.input(&browser_id(&session_id, lane.0 as u32), input).await;
            }
            // said to the one who pointed only; a page that goes away meanwhile has no element
            ClientMessage::PointElement { session_id, lane, x, y, pick } => {
                let intro = pick.then(|| st().prompt.page_element);
                let mut element = self.browsers.point(&browser_id(&session_id, lane.0 as u32), x.0, y.0, intro).await.unwrap_or_default();
                if let (Some(found), Some(app)) = (&mut element, self.hub.app()) {
                    let hide = |text: &mut String| *text = mask_known(text, &app.known_secrets(), true);
                    hide(&mut found.label);
                    found.text.iter_mut().for_each(hide);
                }
                self.hub.send(&from.page, OwnMessage::PointedElement { session_id, lane, pick, element });
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn hello(&self, hello: &mut Hello, _page: &Page) -> Vec<OwnMessage> {
        hello.browsers = self.browsers.states();
        hello.browser_available = self.browsers.available();
        Vec::new()
    }

    async fn shutdown(&self) {
        // waited for: a Chrome left to be killed with the server could spoil its profile (3 s at most, STOP_TIMEOUT)
        self.browsers.shutdown().await;
    }
}

struct Web {
    hub: Rc<Hub>,
    browsers: Rc<Browsers>,
    shared: Rc<SharedBrowser>,
}

impl sides::Browsers for Web {
    fn key(&self, session_id: &str) -> Secret {
        own_key(&self.hub, session_id)
    }

    fn known(&self, session_id: &str) -> bool {
        known(&self.hub, session_id)
    }

    fn watch(&self, session_id: String, lane: u32) -> LocalBoxFuture<'static, Result<sides::Pictures, String>> {
        let browsers = self.browsers.clone();
        async move { browsers.watch(&browser_id(&session_id, lane)).await.map(|viewer| Box::pin(viewer) as sides::Pictures) }.boxed_local()
    }

    fn version(&self, session_id: String, lane: u32) -> LocalBoxFuture<'static, Result<Value, String>> {
        let browsers = self.browsers.clone();
        async move { browsers.version(&session_id, lane).await }.boxed_local()
    }

    fn socket(&self, session_id: String, lane: u32) -> LocalBoxFuture<'static, Result<String, String>> {
        let browsers = self.browsers.clone();
        async move { browsers.socket(&session_id, lane).await }.boxed_local()
    }

    fn connect(&self, client: sides::ClientSocket, upstream_url: String, session_id: &str, lane: u32) {
        self.browsers.connect(client, &upstream_url, &browser_id(session_id, lane));
    }

    fn shared(&self) -> Option<Rc<dyn sides::SharedBrowser>> {
        self.browsers.available().then(|| Rc::new(SharedWeb { hub: self.hub.clone(), shared: self.shared.clone() }) as Rc<dyn sides::SharedBrowser>)
    }
}

struct SharedWeb {
    hub: Rc<Hub>,
    shared: Rc<SharedBrowser>,
}

impl sides::SharedBrowser for SharedWeb {
    fn key(&self, session_id: &str) -> Secret {
        shared_key(&self.hub, session_id)
    }

    // one Chrome for every lane: an owner's tabs are told apart by its filter
    fn version(&self, _session_id: String, _lane: u32) -> LocalBoxFuture<'static, Result<Value, String>> {
        let shared = self.shared.clone();
        async move { shared.version().await }.boxed_local()
    }

    fn socket(&self, _session_id: String, _lane: u32) -> LocalBoxFuture<'static, Result<String, String>> {
        let shared = self.shared.clone();
        async move { shared.socket().await }.boxed_local()
    }

    fn connect(&self, client: sides::ClientSocket, upstream_url: String, owner: &str) {
        self.shared.connect(client, &upstream_url, owner);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::{Path, PathBuf};
    use std::rc::Rc;

    use tokio::task::LocalSet;

    use serde_json::{Value, json};
    use shared::types::AccountsBrowser;

    use super::{Area, Browser};
    use crate::app::App;
    use crate::app::areas::terminal::tests::{on_a_session, screen};
    use crate::i18n::st;
    use crate::web::security::browser_key;

    /// The browsers of an app whose Chrome is `program` (None: no Chrome on this computer). Never a real one.
    fn with_chrome(app: &Rc<App>, program: Option<&str>) -> Browser {
        Browser::with_chrome(&app.hub, program.map(PathBuf::from))
    }

    fn key(app: &App, id: &str) -> String {
        browser_key(&app.hub.policy.borrow().secret, id).expose().to_owned()
    }

    /// A Playwright of the user's own that is on every unix: whether `npx` is found depends on where Node is installed.
    fn with_a_playwright_at_hand(app: &App) {
        let own = json!({ "mcpServers": { "playwright": { "command": "/bin/sh", "args": ["@playwright/mcp"] } } });
        std::fs::write(PathBuf::from(&app.hub.home).join(".claude.json"), own.to_string()).unwrap();
    }

    /// A script that can be run, written by another process: one this process still holds open for writing cannot be run
    /// on Linux ("text file busy") while another test forks.
    fn program(file: &Path, script: &str) {
        use std::io::Write;
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mut writer = std::process::Command::new("/bin/sh").args(["-c", "cat > \"$0\" && chmod 755 \"$0\""]).arg(file).stdin(std::process::Stdio::piped()).spawn().unwrap();
        writer.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
        assert!(writer.wait().unwrap().success());
    }

    /// `node` of that version in the made-up home's nvm, with `npx` beside it or not: its folder.
    fn nvm(home: &Path, version: &str, npx: bool) -> PathBuf {
        let folder = home.join(".nvm/versions/node").join(format!("v{version}")).join("bin");
        program(&folder.join("node"), &format!("#!/bin/sh\necho v{version}\n"));
        if npx {
            program(&folder.join("npx"), "#!/bin/sh\n");
        }
        folder
    }

    /// An app whose PATH is `path` and whose home is `home`, its Node looked for.
    async fn looked(home: &Path, path: &str) -> Rc<App> {
        let env = [("OFFICE_DIR", home.to_string_lossy().into_owned()), ("PATH", path.to_owned()), ("OFFICE_CHROME", "/usr/bin/false".to_owned())];
        let app = crate::app::tests::app_from(home, env.into_iter().map(|(name, value)| (name.to_owned(), value)).collect(), None, Vec::new());
        app.accounts.look_for_node().await;
        app
    }

    /// The default Playwright server a session and its first tester are given.
    fn given(app: &Rc<App>) -> Option<(Value, Value)> {
        let launch = with_chrome(app, Some("/usr/bin/false")).launch("kept", true, AccountsBrowser::Shared);
        let config: Value = serde_json::from_str(&launch.mcp_config?).unwrap();
        let agents: Value = serde_json::from_str(&launch.agents?).unwrap();
        Some((config["mcpServers"]["playwright"].clone(), agents["browser-tester-1"]["mcpServers"][0]["tester-browser-1"].clone()))
    }

    #[tokio::test]
    async fn a_node_off_the_path_gives_the_npx_beside_it_and_its_folder_first_in_path() {
        LocalSet::new()
            .run_until(async {
                let home = tempfile::tempdir().unwrap();
                let folder = nvm(home.path(), "22.1.0", true);
                let app = looked(home.path(), "/nowhere").await;
                let (own, tester) = given(&app).expect("a Playwright server");
                for server in [own, tester] {
                    assert_eq!(server["args"][1], folder.join("npx").to_string_lossy().as_ref(), "{server}");
                    assert_eq!(server["env"]["PATH"], format!("{}:/nowhere", folder.display()), "{server}");
                }
                assert!(!app.browser.lacks_node());
            })
            .await;
    }

    #[tokio::test]
    async fn the_npx_the_path_gives_first_leaves_the_config_as_it_was() {
        LocalSet::new()
            .run_until(async {
                let home = tempfile::tempdir().unwrap();
                let folder = nvm(home.path(), "22.1.0", true);
                let app = looked(home.path(), &folder.to_string_lossy()).await;
                let (server, _) = given(&app).expect("a Playwright server");
                assert_eq!((&server["args"][1], &server["env"]), (&json!("npx"), &Value::Null), "{server}");
            })
            .await;
    }

    #[tokio::test]
    async fn an_old_node_or_one_without_npx_gives_no_browser_and_says_it() {
        LocalSet::new()
            .run_until(async {
                // 18 starts Codex, but the Playwright server quits on it
                for (version, npx) in [("16.20.0", true), ("18.19.0", true), ("22.1.0", false)] {
                    let home = tempfile::tempdir().unwrap();
                    let folder = nvm(home.path(), version, npx);
                    let app = looked(home.path(), &folder.to_string_lossy()).await;
                    assert_eq!(given(&app), None, "{version}");
                    assert!(app.browser.lacks_node(), "{version}");
                }
            })
            .await;
    }

    #[tokio::test]
    async fn a_node_18_first_on_the_path_gives_way_to_a_newer_one_of_a_version_manager() {
        LocalSet::new()
            .run_until(async {
                let home = tempfile::tempdir().unwrap();
                let old = home.path().join("usr/bin");
                program(&old.join("node"), "#!/bin/sh\necho v18.20.8\n");
                program(&old.join("npx"), "#!/bin/sh\n");
                let folder = nvm(home.path(), "24.18.0", true);
                let app = looked(home.path(), &old.to_string_lossy()).await;
                let (own, tester) = given(&app).expect("a Playwright server");
                for server in [own, tester] {
                    assert_eq!(server["args"][1], folder.join("npx").to_string_lossy().as_ref(), "{server}");
                    assert_eq!(server["env"]["PATH"], format!("{}:{}", folder.display(), old.display()), "{server}");
                }
                assert!(!app.browser.lacks_node());
            })
            .await;
    }

    /// `npx` runs the `node` the PATH gives first: an old one without `npx` would be it
    #[tokio::test]
    async fn an_old_node_ahead_of_the_newer_npx_on_the_path_has_the_newer_folder_put_before_it() {
        LocalSet::new()
            .run_until(async {
                let home = tempfile::tempdir().unwrap();
                let old = home.path().join("usr/bin");
                program(&old.join("node"), "#!/bin/sh\necho v18.20.8\n");
                let folder = nvm(home.path(), "22.1.0", true);
                let search = format!("{}:{}", old.display(), folder.display());
                let app = looked(home.path(), &search).await;
                let (server, _) = given(&app).expect("a Playwright server");
                assert_eq!(server["env"]["PATH"], format!("{}:{search}", folder.display()), "{server}");
            })
            .await;
    }

    #[tokio::test]
    async fn a_session_is_given_the_address_of_its_browser_with_a_key_of_its_own() {
        on_a_session(|app, _| async move {
            with_a_playwright_at_hand(&app);
            let launch = with_chrome(&app, Some("/usr/bin/false")).launch("kept", true, AccountsBrowser::Shared);
            let config = launch.mcp_config.expect("a Playwright server");
            let address = format!("http://127.0.0.1:{}/browser/kept/cdp/{}", app.hub.config().port, key(&app, "kept"));
            assert!(config.contains(&address), "{config}");
            assert!(!config.contains("/shared/"), "{config}");
            assert!(config.contains("playwright-filter"), "{config}");
            assert!(launch.agents.expect("its testers").contains(&format!("{address}/lane/1")));
            assert!(!launch.chrome);
        })
        .await;
    }

    /// A server that cannot start is not given: Playwright runs through `npx`, which a computer without Node.js lacks.
    #[tokio::test]
    async fn a_session_is_given_no_playwright_whose_command_is_not_there() {
        on_a_session(|app, _| async move {
            let own = json!({ "mcpServers": { "playwright": { "command": "no-such-npx", "args": ["@playwright/mcp"] } } });
            std::fs::write(PathBuf::from(&app.hub.home).join(".claude.json"), own.to_string()).unwrap();
            let launch = with_chrome(&app, Some("/usr/bin/false")).launch("kept", false, AccountsBrowser::Chrome);
            assert_eq!((launch.mcp_config, launch.agents, launch.chrome), (None, None, true));
        })
        .await;
    }

    #[tokio::test]
    async fn the_browser_of_your_accounts_is_given_to_a_trusted_folder_only() {
        on_a_session(|app, _| async move {
            with_a_playwright_at_hand(&app);
            let browser = with_chrome(&app, Some("/usr/bin/false"));
            let shared = browser.launch("kept", false, AccountsBrowser::Shared).mcp_config.unwrap();
            assert!(shared.contains(&format!("/browser/kept/shared/{}", key(&app, "shared:kept"))), "{shared}");
            let untrusted = browser.launch("kept", true, AccountsBrowser::Shared).mcp_config.unwrap();
            assert!(!untrusted.contains("/shared/"), "{untrusted}");
            assert!(browser.launch("kept", false, AccountsBrowser::Chrome).chrome);
            assert!(!browser.launch("kept", true, AccountsBrowser::Chrome).chrome);
        })
        .await;
    }

    #[tokio::test]
    async fn with_no_chrome_there_is_no_browser_and_claude_in_chrome_still_works() {
        on_a_session(|app, _| async move {
            let browser = with_chrome(&app, None);
            let launch = browser.launch("kept", false, AccountsBrowser::Chrome);
            assert_eq!((launch.mcp_config, launch.agents, launch.chrome), (None, None, true));
            let (page, _screen) = screen(&app).await;
            let mut hello = app.hello_of_the_server();
            browser.hello(&mut hello, &page);
            assert!(!hello.browser_available);
            assert_eq!(browser.keys_for("kept", false).err().as_deref(), Some(st().sessions.no_browser));
        })
        .await;
    }

    #[tokio::test]
    async fn a_session_without_the_shared_browser_puts_no_key_in_it() {
        on_a_session(|app, _| async move {
            let browser = with_chrome(&app, Some("/usr/bin/false"));
            assert!(browser.keys_for("kept", false).is_ok());
            assert_eq!(browser.keys_for("kept", true).err().as_deref(), Some("this session has no shared browser"));
        })
        .await;
    }

    #[tokio::test]
    async fn the_addresses_of_the_browsers_know_the_sessions_and_give_each_its_keys() {
        on_a_session(|app, _| async move {
            let web = with_chrome(&app, Some("/usr/bin/false")).web().expect("addresses");
            assert!(web.known("kept") && !web.known("nobody"));
            assert_eq!(web.key("kept").expose(), key(&app, "kept"));
            let shared = web.shared().expect("the shared one");
            assert_eq!(shared.key("kept").expose(), key(&app, "shared:kept"));
            assert!(web.version("kept".to_owned(), 0).await.is_err(), "that Chrome does not start");
        })
        .await;
    }

    #[tokio::test]
    async fn a_page_acts_on_the_browser_of_a_session_only_and_a_failure_is_logged() {
        on_a_session(|app, _| async move {
            let browser = with_chrome(&app, Some("/usr/bin/false"));
            let (page, _screen) = screen(&app).await;
            let ask = async |id: &str| {
                let message = json!({ "t": "browser", "sessionId": id, "lane": 0, "action": { "kind": "reload" } });
                let message = crate::web::messages::parse_client_message(&message, &app.hub.home).unwrap();
                browser.handle(message, &super::Asker { page: page.clone(), from_device: false }).await.unwrap();
            };
            ask("nobody").await;
            assert_eq!(app.hub.logs().len(), 0);
            ask("kept").await;
            let logged: Value = serde_json::to_value(app.hub.logs()).unwrap();
            assert!(logged[0]["text"].as_str().unwrap().starts_with("browser "), "{logged}");
        })
        .await;
    }

    #[tokio::test]
    async fn a_forgotten_sessions_profile_goes_and_so_do_those_left_by_sessions_that_are_gone() {
        on_a_session(|app, _| async move {
            let folder = app.hub.config().data_dir.join("browsers");
            for name in ["kept", "gone", "_shared"] {
                std::fs::create_dir_all(folder.join(name)).unwrap();
            }
            let browser = with_chrome(&app, Some("/usr/bin/false"));
            browser.loaded().await;
            while folder.join("gone").exists() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            assert!(folder.join("kept").exists() && folder.join("_shared").exists());
            browser.forgotten("kept").await;
            assert!(!folder.join("kept").exists());
        })
        .await;
    }
}
