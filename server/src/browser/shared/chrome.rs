//! The shared Chrome: one, kept signed in to the user's own accounts (Google's to start), which every session and every
//! tester drives, each in tabs of its own.
//!
//! A login cannot be moved from one browser to another: Google refuses copied cookies and signs the first browser out too.
//! So the accounts stay in this one Chrome, under a profile of its own that Snowkite never deletes, and the user signs in to
//! it by hand from a session's browser view. What an owner (a session's own lane, or one of its testers') may see of it is
//! its own tabs only: those it created, which come back with the address Snowkite gave them, and the popups they open.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use futures_util::future::{FutureExt, LocalBoxFuture, Shared, join_all};
use serde_json::json;
use shared::accounts::browser::{SHARED_LANE, browser_id, session_of_browser};
use shared::types::BrowserTab;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::task::spawn_local;
use tokio::time::Instant;
use tokio_tungstenite::WebSocketStream;

use super::{SITES_FILE, SharedCdpFilter, SharedTabs, cookies_to_clear, host_of, is_kept, read_sites, write_sites};
use crate::base::json::{self, Json, Value, as_json};
use crate::browser::session::{Browsers, Chrome, IDLE, SHARED_PROFILE, SharedHalf, relay, version_at};

type Log = Box<dyn Fn(&str, &str)>;
/// A launch, which several may wait for.
type Launch = Shared<LocalBoxFuture<'static, Result<Rc<Running>, String>>>;

/// The shared Chrome while it runs.
pub(super) struct Running {
    pub(super) chrome: Rc<Chrome>,
    /// its tabs, whoever owns them
    pub(super) tabs: RefCell<Vec<BrowserTab>>,
    /// how many Playwright are connected to it
    relays: Cell<u32>,
    idle_since: Cell<Instant>,
}

/// The shared half of the browsers. They hold it, it holds them by a `Weak`.
pub struct SharedBrowser {
    pub(super) browsers: Weak<Browsers>,
    /// OFFICE_DIR/browsers
    folder: PathBuf,
    pub(super) log: Log,
    /// who owns which tab
    pub(super) tabs: Rc<SharedTabs>,
    running: RefCell<Option<Rc<Running>>>,
    starting: RefCell<Option<Launch>>,
    /// the sites the owners went to and that are not cleared yet: their data goes at the next launch
    sites: RefCell<Vec<String>>,
}

fn text(holder: &Json, name: &str) -> String {
    holder.get(name).and_then(Value::as_str).unwrap_or_default().to_owned()
}

impl SharedBrowser {
    /// The shared half of `browsers`, whose profiles are in `folder`. `kept_sites` are the user's sites it keeps on top of
    /// Google's, read at each use.
    pub fn plug(browsers: &Rc<Browsers>, folder: PathBuf, kept_sites: impl Fn() -> Vec<String> + 'static, log: impl Fn(&str, &str) + 'static) -> Rc<Self> {
        let shared = Rc::new(Self {
            browsers: Rc::downgrade(browsers),
            folder,
            log: Box::new(log),
            tabs: Rc::new(SharedTabs::new(kept_sites)),
            running: RefCell::default(),
            starting: RefCell::default(),
            sites: RefCell::default(),
        });
        browsers.set_shared(Rc::new(shared.clone()));
        shared
    }

    pub(super) fn running(&self) -> Option<Rc<Running>> {
        self.running.borrow().clone()
    }

    fn is_current(&self, running: &Rc<Running>) -> bool {
        self.running.borrow().as_ref().is_some_and(|own| Rc::ptr_eq(own, running))
    }

    /// The shared Chrome, launched on its own profile if it is not running. A launch goes on even when the one who asked no
    /// longer waits, and nobody has the Chrome before what was left in it is cleared.
    pub(super) async fn ensure(self: &Rc<Self>) -> Result<Rc<Running>, String> {
        let starting = self.starting.borrow().clone();
        if let Some(starting) = starting {
            return starting.await;
        }
        if let Some(running) = self.running() {
            return Ok(running);
        }
        let shared = self.clone();
        let task = spawn_local(async move {
            let launched = shared.launch().await;
            shared.starting.take();
            launched
        });
        let launch = async move { task.await.unwrap_or_else(|error| Err(error.to_string())) }.boxed_local().shared();
        self.starting.replace(Some(launch.clone()));
        launch.await
    }

    async fn launch(self: &Rc<Self>) -> Result<Rc<Running>, String> {
        let browsers = self.browsers.upgrade().ok_or("browser stopped")?;
        let chrome = browsers.launch_chrome(SHARED_PROFILE).await?;
        let running = Rc::new(Running { chrome: chrome.clone(), tabs: RefCell::default(), relays: Cell::new(0), idle_since: Cell::new(Instant::now()) });
        self.running.replace(Some(running.clone()));
        let shared = Rc::downgrade(self);
        chrome.cdp.listen(move |method, params, session| {
            if let Some(shared) = shared.upgrade() {
                shared.on_event(method, params, session);
            }
        });
        let (shared, own) = (Rc::downgrade(self), Rc::downgrade(&running));
        chrome.on_gone(move || {
            if let (Some(shared), Some(own)) = (shared.upgrade(), own.upgrade())
                && shared.is_current(&own)
            {
                drop(shared.stop());
            }
        });
        if let Err(error) = self.prepare(&chrome).await {
            if self.is_current(&running) {
                drop(self.stop());
            }
            return Err(error);
        }
        // logins to apps left by a Snowkite that stopped, or a Chrome that idled out, before their owner went: only the kept
        // accounts last (every other cookie, and the data of the sites visited, in local storage too)
        for site in read_sites(&self.sites_file()) {
            self.remember(site);
        }
        let left = self.sites.borrow().clone();
        match self.clear_sites(&chrome, None, &left).await {
            // one that could not be cleared stays for the next launch
            Ok(()) => self.sites.borrow_mut().retain(|site| !left.contains(site)),
            Err(error) => (self.log)("cannot clear the shared browser", &error),
        }
        self.save_sites();
        if self.is_current(&running) { Ok(running) } else { Err("browser stopped".to_owned()) }
    }

    async fn prepare(&self, chrome: &Rc<Chrome>) -> Result<(), String> {
        chrome.cdp.send("Target.setDiscoverTargets", json!({ "discover": true }), None).await?;
        // one download folder for every owner: none, the shared browser is for reading (each owner's setting is answered by its filter)
        chrome.cdp.send("Browser.setDownloadBehavior", json!({ "behavior": "deny" }), None).await.map(drop)
    }

    /// An event of the shared Chrome, to the view of the session owning its tab: the tabs nobody owns (the one Chrome opens
    /// with) are in no view. Pictures and the cut of Snowkite's own session go to the view following that tab.
    fn on_event(self: &Rc<Self>, method: &str, params: &Json, session: Option<&str>) {
        let (Some(running), Some(browsers)) = (self.running(), self.browsers.upgrade()) else {
            return;
        };
        if session.is_some() || method == "Target.detachedFromTarget" {
            let followed = session.or_else(|| params.get("sessionId").and_then(Value::as_str)).map(str::to_owned);
            for (id, view) in browsers.views_of(&running.chrome) {
                if followed.is_some() && view.session() == followed {
                    browsers.view_event(&id, method, params, session);
                }
            }
            return;
        }
        let info = as_json(params.get("targetInfo").unwrap_or(&Value::Null));
        let mut target = text(info, "targetId");
        if target.is_empty() {
            target = text(params, "targetId");
        }
        let view_of = |owner: &str| browser_id(session_of_browser(owner), SHARED_LANE);
        match method {
            "Target.targetCreated" | "Target.targetInfoChanged" => {
                let Some(owner) = self.tabs.claim(info) else {
                    return;
                };
                let tab = BrowserTab { id: target.clone(), url: text(info, "url"), title: text(info, "title") };
                {
                    let mut tabs = running.tabs.borrow_mut();
                    match tabs.iter_mut().find(|own| own.id == target) {
                        Some(own) => *own = tab,
                        None => tabs.push(tab),
                    }
                }
                self.visited(self.tabs.visit(&target, &text(info, "url")));
                let id = view_of(&owner);
                match browsers.view(&id) {
                    // the session's first tab there: its view appears, with the tab in it
                    None => {
                        let shared = self.clone();
                        spawn_local(async move {
                            if let Err(error) = browsers.ensure(&id).await {
                                (shared.log)("cannot show the shared browser", &error);
                            }
                        });
                    }
                    Some(view) => {
                        let known = view.tabs().iter().any(|own| own.id == target);
                        browsers.view_event(&id, if known { method } else { "Target.targetCreated" }, params, None);
                    }
                }
            }
            "Target.targetDestroyed" => {
                running.tabs.borrow_mut().retain(|own| own.id != target);
                let owner = self.tabs.owner_of(&target);
                self.tabs.forget(&target);
                if let Some(owner) = owner {
                    browsers.view_event(&view_of(&owner), method, params, None);
                }
            }
            _ => {}
        }
    }

    /// The shared Chrome's /json/version, launching it if needed (its WebSocket is replaced by Snowkite's, by the server).
    pub async fn version(self: &Rc<Self>) -> Result<Value, String> {
        version_at(self.ensure().await?.chrome.port).await
    }

    /// The shared Chrome's own WebSocket, which an owner's Playwright reaches through [`Self::connect`] only.
    pub async fn socket(self: &Rc<Self>) -> Result<String, String> {
        Ok(self.ensure().await?.chrome.socket.clone())
    }

    /// An owner's Playwright connected to the shared Chrome, each message through its filter.
    pub fn connect<S>(self: &Rc<Self>, mut client: WebSocketStream<S>, upstream_url: &str, owner: &str)
    where
        S: AsyncRead + AsyncWrite + Unpin + 'static,
    {
        let (Some(running), Some(browsers)) = (self.running(), self.browsers.upgrade()) else {
            spawn_local(async move { client.close(None).await });
            return;
        };
        running.relays.set(running.relays.get() + 1);
        let view = browser_id(session_of_browser(owner), SHARED_LANE);
        let filter = SharedCdpFilter::new(owner, self.tabs.clone());
        let upstream_url = upstream_url.to_owned();
        spawn_local(async move {
            relay(client, &upstream_url, Some(Box::new(filter)), |command| browsers.pointed(&view, command)).await;
            running.relays.set(running.relays.get() - 1);
            running.idle_since.set(Instant::now());
        });
    }

    fn sites_file(&self) -> PathBuf {
        self.folder.join(SHARED_PROFILE).join(SITES_FILE)
    }

    fn remember(&self, site: String) -> bool {
        let mut sites = self.sites.borrow_mut();
        let new = !sites.contains(&site);
        if new {
            sites.push(site);
        }
        new
    }

    fn save_sites(&self) {
        if let Err(error) = write_sites(&self.sites_file(), &self.sites.borrow()) {
            (self.log)("cannot keep the shared browser’s sites", &error.to_string());
        }
    }

    /// A site (origin) an owner's tab went to, kept on disk until the next launch clears it (Snowkite may stop before its owner
    /// goes).
    pub(super) fn visited(&self, origin: Option<String>) {
        if origin.is_some_and(|origin| self.remember(origin)) {
            self.save_sites();
        }
    }

    /// The cookies sent to the `sites` (origins) deleted (every one with no `sites`), the kept sites' aside, and the data of
    /// `storage`.
    async fn clear_sites(&self, chrome: &Chrome, sites: Option<&[String]>, storage: &[String]) -> Result<(), String> {
        let answer = chrome.cdp.send("Storage.getCookies", json!({}), None).await?;
        let kept = self.tabs.kept_sites();
        let cookies = json::as_array(answer.get("cookies").unwrap_or(&Value::Null));
        // a cookie set again already expired is deleted (Network.deleteCookies needs a page)
        let gone: Vec<Value> = cookies_to_clear(cookies, sites, &kept)
            .into_iter()
            .map(|cookie| {
                let mut expired = json!({ "value": "", "expires": 1 });
                for name in ["name", "domain", "path", "secure", "httpOnly", "sameSite", "partitionKey"] {
                    if let Some(value) = cookie.get(name).filter(|value| !value.is_null()) {
                        expired[name] = value.clone();
                    }
                }
                expired
            })
            .collect();
        if !gone.is_empty() {
            chrome.cdp.send("Storage.setCookies", json!({ "cookies": gone }), None).await?;
        }
        // a site visited before the user kept it keeps its data too
        let storage: Vec<&String> = storage.iter().filter(|origin| !is_kept(&host_of(origin), &kept)).collect();
        self.clear_storage(chrome, &storage).await
    }

    /// The data of `origins` (local storage, IndexedDB…), cleared through a tab's session: Chrome 156 answers "Internal
    /// error" at the browser level. A blank tab of its own, closed after: the owner's tabs are closing when it goes.
    async fn clear_storage(&self, chrome: &Chrome, origins: &[&String]) -> Result<(), String> {
        if origins.is_empty() {
            return Ok(());
        }
        let created = chrome.cdp.send("Target.createTarget", json!({ "url": "about:blank" }), None).await?;
        let target = created.get("targetId");
        let cleared = async {
            let attached = chrome.cdp.send("Target.attachToTarget", json!({ "targetId": target, "flatten": true }), None).await?;
            let session = attached.get("sessionId").and_then(Value::as_str);
            for origin in origins {
                if let Err(error) = chrome.cdp.send("Storage.clearDataForOrigin", json!({ "origin": origin, "storageTypes": "all" }), session).await {
                    (self.log)(&format!("cannot clear {origin} in the shared browser"), &error);
                }
            }
            Ok(())
        }
        .await;
        let _ = chrome.cdp.send("Target.closeTarget", json!({ "targetId": target }), None).await;
        cleared
    }

    /// The shared Chrome stopped (idle, gone or Snowkite closing), its views with it; its profile stays.
    fn stop(&self) -> LocalBoxFuture<'static, ()> {
        let Some(running) = self.running.take() else {
            return std::future::ready(()).boxed_local();
        };
        if let Some(browsers) = self.browsers.upgrade() {
            for (id, _) in browsers.views_of(&running.chrome) {
                drop(browsers.stop(&id));
            }
        }
        running.chrome.clone().stop().boxed_local()
    }
}

impl SharedHalf for Rc<SharedBrowser> {
    fn open(&self, id: &str) -> LocalBoxFuture<'static, Result<(), String>> {
        let (shared, id) = (self.clone(), id.to_owned());
        async move {
            let running = shared.ensure().await?;
            let browsers = shared.browsers.upgrade().ok_or("browser stopped")?;
            let tabs = shared.tabs.tabs_of_session(session_of_browser(&id));
            let known = running.tabs.borrow();
            let tabs = tabs.iter().filter_map(|tab| known.iter().find(|own| own.id == *tab).cloned()).collect();
            drop(known);
            browsers.add_view(&id, running.chrome.clone(), tabs);
            Ok(())
        }
        .boxed_local()
    }

    fn blank(&self, session_id: &str) -> String {
        self.tabs.expect(&browser_id(session_id, 0))
    }

    /// An owner is gone (a tester done, a session rested or forgotten): its tabs close, and what it left on other sites than
    /// the kept ones goes.
    fn release(&self, owner: &str) -> LocalBoxFuture<'static, ()> {
        // forgotten at once: what the owner does from now on is another's
        let (tabs, origins) = self.tabs.release(owner);
        let (shared, running) = (self.clone(), self.running());
        async move {
            let Some(running) = running else {
                return;
            };
            join_all(tabs.iter().map(|target| running.chrome.cdp.send("Target.closeTarget", json!({ "targetId": target }), None))).await;
            if !origins.is_empty()
                && let Err(error) = shared.clear_sites(&running.chrome, Some(&origins), &origins).await
            {
                (shared.log)("cannot clear the shared browser", &error);
            }
        }
        .boxed_local()
    }

    /// It goes when nobody watches it and no Playwright is connected to it.
    fn close_idle(&self) {
        let (Some(running), Some(browsers)) = (self.running(), self.browsers.upgrade()) else {
            return;
        };
        if running.relays.get() > 0 || browsers.views_of(&running.chrome).iter().any(|(_, view)| view.watched()) {
            running.idle_since.set(Instant::now());
        } else if running.idle_since.get().elapsed() > IDLE {
            drop(self.stop());
        }
    }

    fn shutdown(&self) -> LocalBoxFuture<'static, ()> {
        let stopped = self.stop();
        let (shared, starting) = (self.clone(), self.starting.borrow().clone());
        async move {
            stopped.await;
            if let Some(starting) = starting {
                let _ = starting.await;
                shared.stop().await;
            }
        }
        .boxed_local()
    }
}
