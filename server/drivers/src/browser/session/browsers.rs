//! The browsers running and what is shown of each: their tabs, the pictures of the shown one, what the user does in it.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use futures_util::Stream;
use futures_util::future::{FutureExt, LocalBoxFuture, Shared, join_all};
use http_body_util::{BodyExt, Empty};
use hyper_util::rt::TokioIo;
use serde_json::json;
use shared::accounts::browser::{SHARED_LANE, address_of, browser_id, lane_of, screen_of, session_of_browser, shown_format};
use shared::types::{BrowserAction, BrowserFormat, BrowserInput, BrowserPointer, BrowserState, BrowserTab, KeyEvent, MouseEvent, Num, PageElement, PageSize, Record};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, spawn_local};
use tokio::time::Instant;
use tokio_tungstenite::WebSocketStream;

use super::config::TESTERS;
use super::element;
use super::launch::{self, Chrome, SHARED_PROFILE};
use super::page::{FOCUSED_FIELD, PICTURE_HEAD, Zoom, key_event, picture_part, zoom_key};
use super::relay::relay;
use crate::base::json::{self, Json, Value, as_json};

/// A browser nobody watches and no Playwright is connected to is closed after this.
pub const IDLE: Duration = Duration::from_secs(10 * 60);
/// A page that does not read its pictures fast enough skips some rather than piling them up.
const MAX_PENDING_BYTES: usize = 2_000_000;
/// The largest picture asked for, either side: a computer's screen, or a phone's at its scale, whatever the agent resized it to.
const PICTURE_MAX: u32 = 1920;
/// The zooms of the zoom shortcuts, one key from one to the next.
const ZOOMS: [f64; 13] = [0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
/// The address a tab Snowkite opens for itself starts on (an `os-secret auth` sign-in): no view shows it, and its closing does
/// not stop a session's browser left with blank tabs only. In the shared browser it has no owner, like any tab without one.
pub const HELPER_TAB: &str = "about:blank#open-space-helper";

type OnState = Box<dyn Fn(&str, Option<&BrowserState>)>;
type Log = Box<dyn Fn(&str, &str)>;
/// A launch, which several may wait for.
type Launch = Shared<LocalBoxFuture<'static, Result<(), String>>>;

pub struct Options {
    /// [`super::find_chrome`]
    pub chrome: Option<PathBuf>,
    /// OFFICE_DIR/browsers: one profile per browser (its id)
    pub folder: PathBuf,
    /// by the browser's id; None once it is gone
    pub on_state: OnState,
    /// what failed, and why
    pub log: Log,
}

/// How long the first tab of a browser is waited for.
const FIRST_TAB: Duration = Duration::from_secs(5);
/// How long a page has to say what is at a point of it.
const POINTING: Duration = Duration::from_secs(3);

/// What browser/shared adds: the one Chrome signed in to the user's own accounts. It launches it with
/// [`Browsers::launch_chrome`], shows a session's tabs there with [`Browsers::add_view`] and hands the views their events
/// with [`Browsers::view_event`].
pub trait SharedHalf {
    /// The session's view `id` (lane SHARED_LANE), its Chrome launched if needed.
    fn open(&self, id: &str) -> LocalBoxFuture<'static, Result<(), String>>;
    /// The address to create a tab of the session with, which makes the tab known as its own.
    fn blank(&self, session_id: &str) -> String;
    /// An owner (a browser's id) is gone: its tabs close and what it left is cleared.
    fn release(&self, owner: &str) -> LocalBoxFuture<'static, ()>;
    /// Each minute: its Chrome goes once nobody has watched it nor been connected to it for [`IDLE`].
    fn close_idle(&self);
    /// Snowkite stops.
    fn shutdown(&self) -> LocalBoxFuture<'static, ()>;
}

struct Frame {
    data: Bytes,
    width: f64,
    height: f64,
    /// the zoom the page was laid out at when pictured
    zoom: f64,
}

struct Watcher {
    number: u64,
    chunks: mpsc::UnboundedSender<Bytes>,
    /// bytes sent and not read yet
    waiting: Rc<Cell<usize>>,
}

impl Watcher {
    fn send(&self, chunk: Bytes) {
        self.waiting.set(self.waiting.get() + chunk.len());
        let _ = self.chunks.send(chunk);
    }

    fn picture(&self, data: &[u8]) {
        if self.waiting.get() <= MAX_PENDING_BYTES {
            self.send(picture_part(data));
        }
    }
}

struct Shown {
    tabs: Vec<BrowserTab>,
    active: Option<String>,
    /// Snowkite's own CDP session on the shown tab, for its pictures and the user's input: the tab, the session
    attached: Option<(String, String)>,
    casting: bool,
    /// a first tab was asked for, and is not told yet
    coming: bool,
    frame: Option<Frame>,
    format: BrowserFormat,
    /// picked with the zoom shortcuts
    zoom: f64,
    /// the zoom of the last layout asked, which the pictures show
    laid_zoom: f64,
    /// the code of the zoom shortcut held down, whose release the page does not get either
    zoom_held: Option<String>,
    pointer: Option<BrowserPointer>,
    typing: bool,
    password: bool,
    /// how often the focus was looked at, so that a view sees each new answer
    typing_checks: u32,
    watchers: Vec<Watcher>,
    relays: u32,
    idle_since: Instant,
}

/// A browser as the views show it: a session's or a tester's Chrome, or a session's tabs of the shared one.
pub struct View {
    chrome: Rc<Chrome>,
    /// the moves of `attached`, one after the other: a new tab and a page that starts watching can come together
    following: tokio::sync::Mutex<()>,
    stopped: Cell<bool>,
    shown: RefCell<Shown>,
}

impl View {
    pub fn chrome(&self) -> &Rc<Chrome> {
        &self.chrome
    }

    pub fn tabs(&self) -> Vec<BrowserTab> {
        self.shown.borrow().tabs.clone()
    }

    pub fn watched(&self) -> bool {
        !self.shown.borrow().watchers.is_empty()
    }

    /// Snowkite's CDP session on the shown tab.
    pub fn session(&self) -> Option<String> {
        self.shown.borrow().attached.as_ref().map(|(_, session)| session.clone())
    }

    fn state(&self) -> BrowserState {
        let shown = self.shown.borrow();
        BrowserState {
            tabs: shown.tabs.clone(),
            active: shown.active.clone(),
            format: shown.format.clone(),
            // without the zoom, so that a desktop page zoomed to 300 % does not read as a phone's
            size: shown.frame.as_ref().map(|frame| PageSize { width: Num((frame.width * frame.zoom).round()), height: Num((frame.height * frame.zoom).round()) }),
            pointer: shown.pointer.clone(),
            typing: shown.typing,
            password: Some(shown.password),
            typing_checks: Some(Num(shown.typing_checks.into())),
        }
    }

    /// The size of the pictured page, the desktop's until there is one.
    fn size(&self) -> (f64, f64) {
        let desktop = screen_of(&BrowserFormat::Desktop);
        self.shown.borrow().frame.as_ref().map_or((desktop.width.into(), desktop.height.into()), |frame| (frame.width, frame.height))
    }

    /// Pictures only while someone watches. Asked at once; the future says how it went.
    fn cast(&self) -> impl Future<Output = Result<(), String>> + use<> {
        let mut shown = self.shown.borrow_mut();
        let wanted = !shown.watchers.is_empty();
        let session = shown.attached.as_ref().map(|(_, session)| session.clone()).filter(|_| wanted != shown.casting);
        let asked = session.map(|session| {
            shown.casting = wanted;
            let (method, params) = if wanted {
                ("Page.startScreencast", json!({ "format": "jpeg", "quality": 75, "maxWidth": PICTURE_MAX, "maxHeight": PICTURE_MAX }))
            } else {
                ("Page.stopScreencast", json!({}))
            };
            self.chrome.cdp.send(method, params, Some(&session))
        });
        async move {
            match asked {
                Some(answered) => answered.await.map(drop).or_else(|error| if wanted { Err(error) } else { Ok(()) }),
                None => Ok(()),
            }
        }
    }

    /// The first tab, while the browser has none: its own is about to be told, or one is made.
    async fn page(&self) -> Option<String> {
        let first = async {
            loop {
                if let Some(page) = self.session() {
                    return page;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        };
        tokio::time::timeout(FIRST_TAB, first).await.ok()
    }

    /// Whether to make a first tab: there is none, and none was asked for.
    fn needs_tab(&self) -> bool {
        let mut shown = self.shown.borrow_mut();
        let needs = shown.tabs.is_empty() && !shown.coming;
        shown.coming |= needs;
        needs
    }

    /// The shown tab laid out for the browser's format, as on that screen. Set on Snowkite's own CDP session: it lasts while
    /// Snowkite follows the tab (a headless window's own size does not reach the page's layout reliably).
    async fn fit(&self) -> Result<(), String> {
        let Some(page) = self.session() else {
            return Ok(());
        };
        let (screen, zoom) = {
            let shown = self.shown.borrow();
            (screen_of(&shown.format), shown.zoom)
        };
        // Chrome takes no zoom of its own here: a smaller page at a larger scale looks and lays out the same
        let side = |side: u32| Num((f64::from(side) / zoom).round());
        let (width, height, scale) = (side(screen.width), side(screen.height), Num(f64::from(screen.scale) * zoom));
        let metrics = json!({ "width": width, "height": height, "deviceScaleFactor": scale, "mobile": screen.mobile });
        self.chrome.cdp.send("Emulation.setDeviceMetricsOverride", metrics, Some(&page)).await?;
        self.shown.borrow_mut().laid_zoom = zoom;
        let touch = if screen.mobile { json!({ "enabled": true, "maxTouchPoints": 5 }) } else { json!({ "enabled": false }) };
        self.chrome.cdp.send("Emulation.setTouchEmulationEnabled", touch, Some(&page)).await.map(drop)
    }

    async fn follow(&self) -> Result<(), String> {
        let (tab, followed) = {
            let shown = self.shown.borrow();
            (shown.active.clone(), shown.attached.as_ref().map(|(tab, _)| tab.clone()))
        };
        if tab.is_some() && followed == tab {
            return self.cast().await;
        }
        let previous = {
            let mut shown = self.shown.borrow_mut();
            shown.casting = false;
            shown.attached.take()
        };
        if let Some((_, session)) = previous {
            let _ = self.chrome.cdp.send("Target.detachFromTarget", json!({ "sessionId": session }), None).await;
        }
        let Some(tab) = tab else {
            return Ok(());
        };
        let answer = self.chrome.cdp.send("Target.attachToTarget", json!({ "targetId": tab, "flatten": true }), None).await?;
        let session = json::as_string(answer.get("sessionId").unwrap_or(&Value::Null), "").to_owned();
        if self.stopped.get() || self.shown.borrow().active.as_ref() != Some(&tab) {
            let _ = self.chrome.cdp.send("Target.detachFromTarget", json!({ "sessionId": session }), None).await;
            return Ok(());
        }
        self.shown.borrow_mut().attached = Some((tab, session.clone()));
        self.chrome.cdp.send("Page.enable", json!({}), Some(&session)).await?;
        self.fit().await?;
        self.cast().await
    }

    /// The pictures asked for again, and with `refit` the format laid out again. Not refitted otherwise: the layout lasts
    /// through navigations, and setting it once more after the agent resized the page (browser_resize) would size the
    /// pictures for the format around a page left at the agent's size.
    async fn restart(&self, refit: bool) -> Result<(), String> {
        let _turn = self.following.lock().await;
        let Some(page) = self.session() else {
            return Ok(());
        };
        if refit {
            self.fit().await?;
        }
        if !self.shown.borrow().casting {
            return Ok(());
        }
        let _ = self.chrome.cdp.send("Page.stopScreencast", json!({}), Some(&page)).await;
        self.shown.borrow_mut().casting = false;
        self.cast().await
    }
}

/// The shown tab as a stream of JPEG pictures (multipart/x-mixed-replace with [`super::BOUNDARY`], which an `<img>` plays).
/// Dropping it stops watching.
pub struct Viewer {
    number: u64,
    chunks: mpsc::UnboundedReceiver<Bytes>,
    waiting: Rc<Cell<usize>>,
    view: Weak<View>,
}

impl Stream for Viewer {
    type Item = Bytes;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Bytes>> {
        let next = self.chunks.poll_recv(context);
        if let Poll::Ready(Some(chunk)) = &next {
            self.waiting.set(self.waiting.get() - chunk.len());
        }
        next
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        let Some(view) = self.view.upgrade() else {
            return;
        };
        {
            let mut shown = view.shown.borrow_mut();
            shown.watchers.retain(|watcher| watcher.number != self.number);
            if shown.watchers.is_empty() {
                shown.idle_since = Instant::now();
            }
        }
        // asked at once, its answer of no interest
        drop(view.cast());
    }
}

/// A launch under way, which anyone asking for the same browser waits for.
struct Starting {
    cancelled: Rc<Cell<bool>>,
    done: Launch,
}

/// The browsers, by id (the session's, a tester's `<session>.<lane>`). Lives in a `LocalSet`.
pub struct Browsers {
    options: Options,
    views: RefCell<Vec<(String, Rc<View>)>>,
    starting: RefCell<HashMap<String, Starting>>,
    /// the format last picked for each browser, kept when it is closed and launched again
    formats: RefCell<HashMap<String, BrowserFormat>>,
    shared: RefCell<Option<Rc<dyn SharedHalf>>>,
    user_agent: tokio::sync::OnceCell<Option<String>>,
    sweeping: RefCell<Option<JoinHandle<()>>>,
    watchers: Cell<u64>,
    /// Snowkite stops: nothing is launched any more
    closed: Cell<bool>,
}

/// The /json/version of the Chrome on `port`.
pub async fn version_at(port: u16) -> Result<Value, String> {
    let asked = async {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.map_err(|error| error.to_string())?;
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.map_err(|error| error.to_string())?;
        spawn_local(connection);
        let request =
            hyper::Request::get("/json/version").header(hyper::header::HOST, format!("127.0.0.1:{port}")).body(Empty::<Bytes>::new()).map_err(|error| error.to_string())?;
        let answer = sender.send_request(request).await.map_err(|error| error.to_string())?;
        let body = answer.into_body().collect().await.map_err(|error| error.to_string())?.to_bytes();
        json::parse(&String::from_utf8_lossy(&body)).map(|version| Value::Object(as_json(&version).clone())).ok_or_else(|| "the browser's version is not JSON".to_owned())
    };
    tokio::time::timeout(Duration::from_secs(15), asked).await.map_err(|_| "the browser did not answer".to_owned())?
}

fn number_or(value: &Value, fallback: u32) -> f64 {
    value.as_f64().filter(|number| *number != 0.0).unwrap_or_else(|| fallback.into())
}

fn text<'a>(value: &'a Json, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// A profile (or a stray file) deleted, off the server's thread: it holds hundreds of files. Tried again while Chrome's own
/// helpers still write in it, just after it exited.
async fn remove(path: PathBuf) {
    let removing = tokio::task::spawn_blocking(move || {
        for tried in 1..=6 {
            match std::fs::remove_dir_all(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotADirectory => return drop(std::fs::remove_file(&path)),
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => std::thread::sleep(Duration::from_millis(100 * tried)),
                _ => return,
            }
        }
    });
    let _ = removing.await;
}

impl Browsers {
    pub fn new(options: Options) -> Rc<Self> {
        Rc::new(Self {
            options,
            views: RefCell::default(),
            starting: RefCell::default(),
            formats: RefCell::default(),
            shared: RefCell::default(),
            user_agent: tokio::sync::OnceCell::new(),
            sweeping: RefCell::default(),
            watchers: Cell::new(0),
            closed: Cell::new(false),
        })
    }

    /// The shared half holds the browsers by a `Weak`: they hold it.
    pub fn set_shared(&self, shared: Rc<dyn SharedHalf>) {
        self.shared.replace(Some(shared));
    }

    pub fn available(&self) -> bool {
        self.options.chrome.is_some()
    }

    pub fn view(&self, id: &str) -> Option<Rc<View>> {
        self.views.borrow().iter().find(|(own, _)| own == id).map(|(_, view)| view.clone())
    }

    /// The views of one Chrome (the shared one has one per session).
    pub fn views_of(&self, chrome: &Rc<Chrome>) -> Vec<(String, Rc<View>)> {
        self.views.borrow().iter().filter(|(_, view)| Rc::ptr_eq(&view.chrome, chrome)).cloned().collect()
    }

    pub fn state(&self, id: &str) -> Option<BrowserState> {
        self.view(id).map(|view| view.state())
    }

    pub fn states(&self) -> Record<BrowserState> {
        self.views.borrow().iter().map(|(id, view)| (id.clone(), view.state())).collect()
    }

    fn emit(&self, id: &str) {
        (self.options.on_state)(id, self.state(id).as_ref());
    }

    fn log(&self, what: &str, why: &str) {
        (self.options.log)(what, why);
    }

    /// The browser, launched if it is not running. A launch goes on even when the one who asked no longer waits.
    pub async fn ensure(self: &Rc<Self>, id: &str) -> Result<Rc<View>, String> {
        if let Some(view) = self.view(id) {
            return Ok(view);
        }
        if self.closed.get() {
            return Err("browser stopped".to_owned());
        }
        if lane_of(id) == SHARED_LANE {
            let shared = self.shared.borrow().clone().ok_or("no such browser")?;
            spawn_local(shared.open(id)).await.map_err(|error| error.to_string())??;
        } else {
            self.start(id).await?;
        }
        self.view(id).ok_or_else(|| "browser stopped".to_owned())
    }

    fn start(self: &Rc<Self>, id: &str) -> Launch {
        if let Some(starting) = self.starting.borrow().get(id) {
            return starting.done.clone();
        }
        let cancelled = Rc::new(Cell::new(false));
        let task = spawn_local(self.clone().launch(id.to_owned(), cancelled.clone()));
        let done = async move { task.await.unwrap_or_else(|error| Err(error.to_string())) }.boxed_local().shared();
        self.starting.borrow_mut().insert(id.to_owned(), Starting { cancelled, done: done.clone() });
        done
    }

    async fn launch(self: Rc<Self>, id: String, cancelled: Rc<Cell<bool>>) -> Result<(), String> {
        let launched = self.open(&id, &cancelled).await;
        let mut starting = self.starting.borrow_mut();
        if starting.get(&id).is_some_and(|own| Rc::ptr_eq(&own.cancelled, &cancelled)) {
            starting.remove(&id);
        }
        launched
    }

    async fn open(self: &Rc<Self>, id: &str, cancelled: &Cell<bool>) -> Result<(), String> {
        let chrome = self.chrome_on(id, cancelled).await?;
        let view = self.push(id, chrome.clone(), Vec::new());
        // the events only come once they are asked for
        let (browsers, own, name) = (Rc::downgrade(self), Rc::downgrade(&view), id.to_owned());
        chrome.cdp.listen(move |method, params, session| {
            if let (Some(browsers), Some(view)) = (browsers.upgrade(), own.upgrade())
                && !view.stopped.get()
            {
                browsers.on_event(&name, &view, method, params, session);
            }
        });
        let (browsers, own, name) = (Rc::downgrade(self), Rc::downgrade(&view), id.to_owned());
        chrome.on_gone(move || {
            if let (Some(browsers), Some(view)) = (browsers.upgrade(), own.upgrade())
                && !view.stopped.get()
            {
                drop(browsers.stop(&name));
            }
        });
        chrome.cdp.send("Target.setDiscoverTargets", json!({ "discover": true }), None).await.map(drop)
    }

    /// Launches a Chrome on the profile `name`: the shared browser's.
    pub async fn launch_chrome(self: &Rc<Self>, name: &str) -> Result<Rc<Chrome>, String> {
        self.chrome_on(name, &self.closed).await
    }

    async fn chrome_on(self: &Rc<Self>, name: &str, cancelled: &Cell<bool>) -> Result<Rc<Chrome>, String> {
        let program = self.options.chrome.clone().ok_or("no Chrome installed")?;
        let profile = self.options.folder.join(name);
        let mut folder = std::fs::DirBuilder::new();
        folder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.create(&profile).map_err(|error| format!("cannot make the browser's profile: {error}"))?;
        if let Err(error) = launch::free_profile(&profile, &program).await {
            self.log("cannot free the browser profile", &error);
        }
        // looked up once, from the installed Chrome's version
        let user_agent = self.user_agent.get_or_init(|| launch::version_of(&program)).await;
        self.sweep_every_minute();
        Chrome::start(&program, &profile, name == SHARED_PROFILE, user_agent.as_deref(), cancelled).await
    }

    fn push(&self, id: &str, chrome: Rc<Chrome>, tabs: Vec<BrowserTab>) -> Rc<View> {
        let format = self.formats.borrow().get(id).cloned().unwrap_or(BrowserFormat::Desktop);
        let shown = Shown {
            tabs,
            active: None,
            attached: None,
            casting: false,
            frame: None,
            format,
            zoom: 1.0,
            laid_zoom: 1.0,
            zoom_held: None,
            pointer: None,
            typing: false,
            password: false,
            coming: false,
            typing_checks: 0,
            watchers: Vec::new(),
            relays: 0,
            idle_since: Instant::now(),
        };
        let view = Rc::new(View { chrome, following: tokio::sync::Mutex::new(()), stopped: Cell::new(false), shown: RefCell::new(shown) });
        self.views.borrow_mut().push((id.to_owned(), view.clone()));
        view
    }

    /// A view of `chrome` under `id`, with the tabs it has already, the last one shown. The one there is when there is one.
    pub fn add_view(self: &Rc<Self>, id: &str, chrome: Rc<Chrome>, tabs: Vec<BrowserTab>) -> Rc<View> {
        if let Some(view) = self.view(id) {
            return view;
        }
        let last = tabs.last().map(|tab| tab.id.clone());
        let view = self.push(id, chrome, tabs);
        self.show(id, &view, last);
        view
    }

    fn sweep_every_minute(self: &Rc<Self>) {
        if self.sweeping.borrow().is_some() || self.closed.get() {
            return;
        }
        let browsers = Rc::downgrade(self);
        let minute = Duration::from_secs(60);
        let mut every = tokio::time::interval_at(Instant::now() + minute, minute);
        self.sweeping.replace(Some(spawn_local(async move {
            loop {
                every.tick().await;
                let Some(browsers) = browsers.upgrade() else {
                    break;
                };
                browsers.close_idle();
            }
        })));
    }

    fn close_idle(self: &Rc<Self>) {
        let now = Instant::now();
        let idle: Vec<String> = self
            .views
            .borrow()
            .iter()
            .filter(|(_, view)| {
                let mut shown = view.shown.borrow_mut();
                if !shown.watchers.is_empty() || shown.relays > 0 {
                    shown.idle_since = now;
                }
                now.duration_since(shown.idle_since) > IDLE
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in idle {
            drop(self.stop(&id));
        }
        let shared = self.shared.borrow().clone();
        if let Some(shared) = shared {
            shared.close_idle();
        }
    }

    /// What Playwright asks for before connecting: the browser's own /json/version, with its WebSocket address. A session's
    /// browser or a tester's: the view of the shared one is reached through its filter only.
    pub async fn version(self: &Rc<Self>, session_id: &str, lane: u32) -> Result<Value, String> {
        let view = self.own(session_id, lane).await?;
        version_at(view.chrome.port).await
    }

    /// The WebSocket of a session's own browser or a tester's, which its Playwright reaches through [`Self::connect`] (to see
    /// its mouse).
    pub async fn socket(self: &Rc<Self>, session_id: &str, lane: u32) -> Result<String, String> {
        Ok(self.own(session_id, lane).await?.chrome.socket.clone())
    }

    async fn own(self: &Rc<Self>, session_id: &str, lane: u32) -> Result<Rc<View>, String> {
        if lane > TESTERS {
            return Err("no such browser".to_owned());
        }
        self.ensure(&browser_id(session_id, lane)).await
    }

    /// A session's Playwright connected to its own browser (or a tester's), its mouse shown in the views.
    pub fn connect<S>(self: &Rc<Self>, client: WebSocketStream<S>, upstream_url: &str, id: &str)
    where
        S: AsyncRead + AsyncWrite + Unpin + 'static,
    {
        let view = self.view(id);
        if let Some(view) = &view {
            view.shown.borrow_mut().relays += 1;
        }
        let (browsers, upstream_url, id) = (self.clone(), upstream_url.to_owned(), id.to_owned());
        spawn_local(async move {
            relay(client, &upstream_url, None, |command| browsers.pointed(&id, command)).await;
            if let Some(view) = view {
                let mut shown = view.shown.borrow_mut();
                shown.relays -= 1;
                shown.idle_since = Instant::now();
            }
        });
    }

    /// The agent's mouse moved or pressed in the shown page: the views draw its cursor there.
    pub fn pointed(&self, id: &str, command: &Json) {
        if text(command, "method") != "Input.dispatchMouseEvent" {
            return;
        }
        let Some(view) = self.view(id) else {
            return;
        };
        let params = as_json(command.get("params").unwrap_or(&Value::Null));
        let (width, height) = view.size();
        let at = |name: &str, size: f64| params.get(name).and_then(Value::as_f64).map(|at| at / size).filter(|at| at.is_finite());
        let (Some(x), Some(y)) = (at("x", width), at("y", height)) else {
            return;
        };
        let kind = text(params, "type");
        if kind == "mouseReleased" {
            return;
        }
        {
            let mut shown = view.shown.borrow_mut();
            let clicks = shown.pointer.as_ref().map_or(0.0, |pointer| pointer.clicks.0) + if kind == "mousePressed" { 1.0 } else { 0.0 };
            shown.pointer = Some(BrowserPointer { x: Num(x.clamp(0.0, 1.0)), y: Num(y.clamp(0.0, 1.0)), clicks: Num(clicks) });
        }
        self.emit(id);
    }

    /// Hands a view an event of its Chrome.
    pub fn view_event(self: &Rc<Self>, id: &str, method: &str, params: &Json, session: Option<&str>) {
        if let Some(view) = self.view(id) {
            self.on_event(id, &view, method, params, session);
        }
    }

    fn on_event(self: &Rc<Self>, id: &str, view: &Rc<View>, method: &str, params: &Json, session: Option<&str>) {
        let object = |name: &str| as_json(params.get(name).unwrap_or(&Value::Null));
        let followed = view.session();
        if method == "Page.screencastFrame" && session.is_some() && session == followed.as_deref() {
            drop(view.chrome.cdp.send("Page.screencastFrameAck", json!({ "sessionId": params.get("sessionId") }), session));
            self.on_frame(id, view, text(params, "data"), object("metadata"));
            return;
        }
        // Snowkite's session on the tab was cut (the tab moved to another process, or another client detached it): followed again
        if method == "Target.detachedFromTarget" && followed.is_some() && params.get("sessionId").and_then(Value::as_str) == followed.as_deref() {
            let again = {
                let mut shown = view.shown.borrow_mut();
                shown.attached = None;
                shown.casting = false;
                shown.active.clone().filter(|active| shown.tabs.iter().any(|tab| tab.id == *active))
            };
            if again.is_some() {
                self.show(id, view, again);
            }
            return;
        }
        let info = object("targetInfo");
        let target = text(info, "targetId");
        let known = view.shown.borrow().tabs.iter().position(|tab| tab.id == target);
        let told = method == "Target.targetCreated" || method == "Target.targetInfoChanged";
        // Snowkite's own tab, known by its first address (Chrome may tell it only once the tab exists): out of the view
        if told && text(info, "url") == HELPER_TAB {
            if known.is_some() {
                self.close_tab(id, view, target);
            }
            return;
        }
        let tab = || BrowserTab { id: target.to_owned(), url: text(info, "url").to_owned(), title: text(info, "title").to_owned() };
        if method == "Target.targetCreated" && text(info, "type") == "page" {
            {
                let mut shown = view.shown.borrow_mut();
                shown.coming = false;
                match known {
                    Some(at) => shown.tabs[at] = tab(),
                    None => shown.tabs.push(tab()),
                }
            }
            // a new tab, opened by the agent or by a link, is the one to look at
            self.show(id, view, Some(target.to_owned()));
        } else if method == "Target.targetInfoChanged"
            && let Some(at) = known
        {
            // another site may run in another process, whose pictures and size are to be asked for again
            let moved = {
                let mut shown = view.shown.borrow_mut();
                let moved = shown.active.as_deref() == Some(target) && shown.tabs[at].url != text(info, "url");
                shown.tabs[at] = tab();
                moved
            };
            if moved {
                let view = view.clone();
                spawn_local(async move { view.restart(false).await });
            }
            self.emit(id);
        } else if method == "Target.targetDestroyed" {
            let gone = text(params, "targetId");
            if view.shown.borrow().tabs.iter().any(|tab| tab.id == gone) {
                self.close_tab(id, view, gone);
                // its last page closed (Playwright's browser_close, or the user's last tab): the browser goes, rather than
                // staying blank in the views
                if view.shown.borrow().tabs.iter().all(|tab| tab.url == "about:blank") {
                    drop(self.stop(id));
                }
            }
        }
    }

    /// Takes a tab out of the view; the last one left is shown when it was the shown one.
    fn close_tab(self: &Rc<Self>, id: &str, view: &Rc<View>, gone: &str) {
        let (was_shown, last) = {
            let mut shown = view.shown.borrow_mut();
            shown.tabs.retain(|tab| tab.id != gone);
            (shown.active.as_deref() == Some(gone), shown.tabs.last().map(|tab| tab.id.clone()))
        };
        if was_shown {
            self.show(id, view, last);
        } else {
            self.emit(id);
        }
    }

    fn on_frame(&self, id: &str, view: &View, data: &str, metadata: &Json) {
        let Ok(data) = STANDARD.decode(data) else {
            return;
        };
        let desktop = screen_of(&BrowserFormat::Desktop);
        let width = number_or(metadata.get("deviceWidth").unwrap_or(&Value::Null), desktop.width);
        let height = number_or(metadata.get("deviceHeight").unwrap_or(&Value::Null), desktop.height);
        let resized = {
            let mut shown = view.shown.borrow_mut();
            let resized = shown.frame.as_ref().is_none_or(|frame| (frame.width, frame.height) != (width, height));
            for watcher in &shown.watchers {
                watcher.picture(&data);
            }
            shown.frame = Some(Frame { data: data.into(), width, height, zoom: shown.laid_zoom });
            resized
        };
        if resized {
            self.emit(id);
        }
    }

    /// Shows `tab`: Snowkite's CDP session moves to it, and its pictures go on if a page watches.
    fn show(self: &Rc<Self>, id: &str, view: &Rc<View>, tab: Option<String>) {
        view.shown.borrow_mut().active = tab;
        self.emit(id);
        self.attach(view);
    }

    /// The view follows its shown tab, in a task of its own: whoever waits for it may leave.
    fn attach(self: &Rc<Self>, view: &Rc<View>) -> JoinHandle<()> {
        let (browsers, view) = (self.clone(), view.clone());
        spawn_local(async move {
            let _turn = view.following.lock().await;
            if let Err(error) = view.follow().await {
                browsers.log("cannot follow the browser tab", &error);
            }
        })
    }

    /// The address of a new empty tab: in the shared browser, one the session owns.
    fn blank(&self, id: &str) -> String {
        let shared = self.shared.borrow().clone().filter(|_| lane_of(id) == SHARED_LANE);
        shared.map_or_else(|| "about:blank".to_owned(), |shared| shared.blank(session_of_browser(id)))
    }

    /// Watches the browser, launching it if needed.
    pub async fn watch(self: &Rc<Self>, id: &str) -> Result<Viewer, String> {
        let view = self.ensure(id).await?;
        let number = self.watchers.get() + 1;
        self.watchers.set(number);
        let (sender, chunks) = mpsc::unbounded_channel();
        let watcher = Watcher { number, chunks: sender, waiting: Rc::default() };
        let viewer = Viewer { number, chunks, waiting: watcher.waiting.clone(), view: Rc::downgrade(&view) };
        watcher.send(Bytes::from_static(PICTURE_HEAD.as_bytes()));
        let tab = {
            let mut shown = view.shown.borrow_mut();
            if let Some(frame) = &shown.frame {
                watcher.picture(&frame.data);
            }
            shown.watchers.push(watcher);
            shown.active.clone()
        };
        if tab.is_some() {
            let _ = self.attach(&view).await;
        } else if view.needs_tab() {
            let mut params = json!({ "url": self.blank(id) });
            if lane_of(id) == SHARED_LANE {
                params["newWindow"] = true.into();
            }
            view.chrome.cdp.send("Target.createTarget", params, None).await.inspect_err(|_| view.shown.borrow_mut().coming = false)?;
        }
        Ok(viewer)
    }

    /// What the user asks of a view.
    pub async fn act(self: &Rc<Self>, id: &str, action: BrowserAction) -> Result<(), String> {
        if action == BrowserAction::Stop {
            drop(self.stop(id));
            return Ok(());
        }
        let view = self.ensure(id).await?;
        let page = view.session();
        let cdp = &view.chrome.cdp;
        match action {
            BrowserAction::Open | BrowserAction::Stop => {}
            BrowserAction::Format { format } => {
                // picked again while the agent's resizing shows another one: laid out again, the user takes the page back
                let state = view.state();
                if state.format != format || shown_format(&state) != format {
                    view.shown.borrow_mut().format = format.clone();
                    self.formats.borrow_mut().insert(id.to_owned(), format);
                    self.emit(id);
                    let view = view.clone();
                    spawn_local(async move { view.restart(true).await }).await.map_err(|error| error.to_string())??;
                }
            }
            BrowserAction::Navigate { url } => {
                let Some(url) = address_of(&url) else {
                    return Ok(());
                };
                let own = lane_of(id) != SHARED_LANE;
                // the tab a view just opened, or Chrome's first one, may not be followed yet
                let page = if page.is_none() && own && !view.needs_tab() { view.page().await } else { page };
                if let Some(page) = page {
                    cdp.send("Page.navigate", json!({ "url": url }), Some(&page)).await?;
                } else if own {
                    cdp.send("Target.createTarget", json!({ "url": url }), None).await.inspect_err(|_| view.shown.borrow_mut().coming = false)?;
                } else {
                    // a tab of the shared browser is created empty, to be known as the session's, then sent to the address
                    let created = cdp.send("Target.createTarget", json!({ "url": self.blank(id), "newWindow": true }), None).await?;
                    let target = created.get("targetId");
                    let attached = cdp.send("Target.attachToTarget", json!({ "targetId": target, "flatten": true }), None).await?;
                    let session = attached.get("sessionId");
                    let navigated = cdp.send("Page.navigate", json!({ "url": url }), session.and_then(Value::as_str)).await;
                    let _ = cdp.send("Target.detachFromTarget", json!({ "sessionId": session }), None).await;
                    navigated?;
                }
            }
            BrowserAction::Reload => {
                if let Some(page) = page {
                    cdp.send("Page.reload", json!({}), Some(&page)).await?;
                }
            }
            BrowserAction::Back | BrowserAction::Forward => {
                let Some(page) = page else {
                    return Ok(());
                };
                let history = cdp.send("Page.getNavigationHistory", json!({}), Some(&page)).await?;
                let current = history.get("currentIndex").and_then(Value::as_i64).unwrap_or_default();
                let at = if action == BrowserAction::Back { current - 1 } else { current + 1 };
                let entries = json::as_array(history.get("entries").unwrap_or(&Value::Null));
                if let Some(entry) = usize::try_from(at).ok().and_then(|at| entries.get(at)) {
                    cdp.send("Page.navigateToHistoryEntry", json!({ "entryId": entry.get("id") }), Some(&page)).await?;
                }
            }
            BrowserAction::Tab { id: tab } => {
                if view.shown.borrow().tabs.iter().any(|own| own.id == tab) {
                    cdp.send("Target.activateTarget", json!({ "targetId": tab }), None).await?;
                    self.show(id, &view, Some(tab));
                }
            }
            BrowserAction::CloseTab { id: tab } => {
                if view.shown.borrow().tabs.iter().any(|own| own.id == tab) {
                    cdp.send("Target.closeTarget", json!({ "targetId": tab }), None).await?;
                }
            }
        }
        Ok(())
    }

    /// The zoom shortcuts are the browser's, not the page's: whether `key` was one, or the release of one.
    async fn zoom(&self, id: &str, view: &Rc<View>, kind: &KeyEvent, key: &str, code: &str, held: u32) -> Result<bool, String> {
        if *kind == KeyEvent::Up {
            return Ok(view.shown.borrow_mut().zoom_held.take_if(|down| down == code).is_some());
        }
        let Some(asked) = zoom_key(key, code, held) else {
            view.shown.borrow_mut().zoom_held = None;
            return Ok(false);
        };
        let state = view.state();
        {
            let mut shown = view.shown.borrow_mut();
            shown.zoom_held = Some(code.to_owned());
            let zoom = match asked {
                Zoom::In => ZOOMS.into_iter().find(|level| *level > shown.zoom),
                Zoom::Out => ZOOMS.into_iter().rev().find(|level| *level < shown.zoom),
                Zoom::Reset => Some(1.0),
            };
            let Some(zoom) = zoom.filter(|zoom| *zoom != shown.zoom) else {
                return Ok(true);
            };
            shown.zoom = zoom;
            // laid out again in the format looked at, which the agent's resizing may have changed
            shown.format = shown_format(&state);
            self.formats.borrow_mut().insert(id.to_owned(), shown.format.clone());
        }
        self.emit(id);
        let view = view.clone();
        spawn_local(async move { view.restart(true).await }).await.map_err(|error| error.to_string())??;
        Ok(true)
    }

    /// What the user does over the picture: nothing is launched for it.
    pub async fn input(&self, id: &str, input: BrowserInput) -> Result<(), String> {
        let Some((view, page)) = self.view(id).and_then(|view| view.session().map(|page| (view, page))) else {
            return Ok(());
        };
        let (width, height) = view.size();
        let cdp = &view.chrome.cdp;
        let typing = match input {
            BrowserInput::Mouse { r#type, x, y, button, clicks, modifiers } => {
                let released = r#type == MouseEvent::Released;
                let event = json!({ "type": r#type, "x": x.0 * width, "y": y.0 * height, "button": button, "clickCount": clicks, "modifiers": modifiers });
                cdp.send("Input.dispatchMouseEvent", event, Some(&page)).await?;
                released
            }
            BrowserInput::Wheel { x, y, dx, dy } => {
                let event = json!({ "type": "mouseWheel", "x": x.0 * width, "y": y.0 * height, "deltaX": dx, "deltaY": dy });
                cdp.send("Input.dispatchMouseEvent", event, Some(&page)).await?;
                false
            }
            BrowserInput::Key { r#type, key, code, modifiers } => {
                if self.zoom(id, &view, &r#type, &key, &code, modifiers.0 as u32).await? {
                    return Ok(());
                }
                let event = key_event(&r#type, &key, &code, modifiers.0 as u32);
                let leaves = event["type"] == "keyUp" && ["Enter", "Tab", "Escape"].contains(&key.as_str());
                cdp.send("Input.dispatchKeyEvent", event, Some(&page)).await?;
                leaves
            }
            BrowserInput::Text { text } => {
                cdp.send("Input.insertText", json!({ "text": text }), Some(&page)).await?;
                false
            }
        };
        if typing {
            let answer = cdp.send("Runtime.evaluate", json!({ "expression": FOCUSED_FIELD, "returnByValue": true }), Some(&page)).await?;
            let focused = answer.get("result").and_then(|result| result.get("value")).and_then(Value::as_str);
            {
                let mut shown = view.shown.borrow_mut();
                shown.typing = matches!(focused, Some("text" | "password" | "frame"));
                shown.password = focused == Some("password");
                shown.typing_checks += 1;
            }
            self.emit(id);
        }
        Ok(())
    }

    /// The element at a point of the picture, None when there is none. `intro`: it is picked, described for the agent and
    /// pictured.
    pub async fn point(&self, id: &str, x: f64, y: f64, intro: Option<&str>) -> Result<Option<PageElement>, String> {
        // a page being replaced may leave a question without an answer
        tokio::time::timeout(POINTING, self.pointed_at(id, x, y, intro)).await.unwrap_or(Ok(None))
    }

    async fn pointed_at(&self, id: &str, x: f64, y: f64, intro: Option<&str>) -> Result<Option<PageElement>, String> {
        let Some((view, page)) = self.view(id).and_then(|view| view.session().map(|page| (view, page))) else {
            return Ok(None);
        };
        let (width, height) = view.size();
        let cdp = &view.chrome.cdp;
        let tree = cdp.send("Page.getFrameTree", json!({}), Some(&page)).await?;
        let frame = tree.get("frameTree").map(|tree| tree["frame"]["id"].clone()).unwrap_or_default();
        let world = cdp.send("Page.createIsolatedWorld", json!({ "frameId": frame, "worldName": element::WORLD }), Some(&page)).await?;
        let asked =
            json!({ "expression": element::script(x * width, y * height, intro.is_some()), "contextId": world.get("executionContextId"), "returnByValue": true, "timeout": 2000 });
        let answer = cdp.send("Runtime.evaluate", asked, Some(&page)).await?;
        let Some(found) = answer.get("result").and_then(|result| result["value"].as_str()).and_then(element::read) else {
            return Ok(None);
        };
        // cut from what the user sees: asked for a part of the page, Chrome lays the whole page out for it a moment, and the
        // view may stay on that
        let seen = view.shown.borrow().frame.as_ref().map(|frame| frame.data.clone()).filter(|_| intro.is_some());
        let at = found.at.clone();
        let picture = match seen {
            Some(seen) => tokio::task::spawn_blocking(move || element::cut(&seen, &at)).await.ok().flatten().map(|cut| STANDARD.encode(cut)),
            None => None,
        };
        let text = intro.map(|intro| found.told(intro));
        Ok(Some(PageElement { label: found.label, at: found.at, text, picture }))
    }

    fn release(&self, owner: &str) -> Option<JoinHandle<()>> {
        let shared = self.shared.borrow().clone();
        shared.map(|shared| spawn_local(shared.release(owner)))
    }

    /// A browser or a view stopped, or its launch given up: all of it is asked at once, and the future resolves once its
    /// Chrome has exited (it still writes to its profile while it shuts down), a view's at once.
    pub fn stop(self: &Rc<Self>, id: &str) -> impl Future<Output = ()> + use<> {
        let lane = lane_of(id);
        if lane > 0 && lane <= TESTERS {
            self.release(id);
        }
        let starting = self.starting.borrow_mut().remove(id);
        if let Some(starting) = &starting {
            starting.cancelled.set(true);
        }
        let view = {
            let mut views = self.views.borrow_mut();
            views.iter().position(|(own, _)| own == id).map(|at| views.remove(at).1)
        };
        let exited = view.and_then(|view| {
            view.stopped.set(true);
            // their streams end
            view.shown.borrow_mut().watchers.clear();
            let exited = if lane == SHARED_LANE {
                if let Some(session) = view.session() {
                    drop(view.chrome.cdp.send("Target.detachFromTarget", json!({ "sessionId": session }), None));
                }
                None
            } else {
                Some(view.chrome.clone().stop())
            };
            self.emit(id);
            exited
        });
        let (browsers, id) = (self.clone(), id.to_owned());
        let done = spawn_local(async move {
            let launched = exited.is_some() || starting.is_some();
            if let Some(starting) = starting {
                let _ = starting.done.await;
            }
            if let Some(exited) = exited {
                exited.await;
            }
            // a tester starts from a clean profile each time its browser is launched
            if launched && lane != SHARED_LANE && id != session_of_browser(&id) && browsers.view(&id).is_none() && !browsers.starting.borrow().contains_key(&id) {
                remove(browsers.options.folder.join(&id)).await;
            }
        });
        async move {
            let _ = done.await;
        }
    }

    /// The browsers running or being launched.
    fn ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.views.borrow().iter().map(|(id, _)| id.clone()).collect();
        ids.extend(self.starting.borrow().keys().filter(|id| self.view(id).is_none()).cloned());
        ids
    }

    /// The session's browser and its testers'. Like [`Self::stop`], all of it goes on without the future.
    pub fn stop_session(self: &Rc<Self>, session_id: &str) -> impl Future<Output = ()> + use<> {
        let done = self.end_session(session_id, false);
        async move {
            let _ = done.await;
        }
    }

    /// The session is gone: its browsers and its profile (cookies, history) with them.
    pub fn forget(self: &Rc<Self>, session_id: &str) -> impl Future<Output = ()> + use<> {
        let done = self.end_session(session_id, true);
        async move {
            let _ = done.await;
        }
    }

    fn end_session(self: &Rc<Self>, session_id: &str, forgotten: bool) -> JoinHandle<()> {
        let stopped: Vec<_> = self.ids().iter().filter(|id| session_of_browser(id) == session_id).map(|id| self.stop(id)).collect();
        let (browsers, session_id) = (self.clone(), session_id.to_owned());
        spawn_local(async move {
            join_all(stopped).await;
            // its tabs of the shared browser, its own lane's and its testers'
            let released: Vec<_> = (0..=TESTERS).filter_map(|lane| browsers.release(&browser_id(&session_id, lane))).collect();
            join_all(released).await;
            if forgotten {
                remove(browsers.options.folder.join(&session_id)).await;
            }
        })
    }

    /// The profiles of sessions that no longer exist (forgotten while Snowkite was not running), and the testers' left behind.
    pub async fn sweep_profiles(&self, known: &HashSet<String>) {
        // a list of sessions set aside as damaged named sessions that are not in `known`: their profiles stay
        if crate::files::guard::was_set_aside(&self.options.folder.with_file_name("sessions.json")) {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&self.options.folder) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name != SHARED_PROFILE && !name.to_str().is_some_and(|name| known.contains(name)) {
                remove(entry.path()).await;
            }
        }
    }

    /// Every Chrome is asked to stop at once; the future resolves once they have all exited.
    pub fn shutdown(self: &Rc<Self>) -> impl Future<Output = ()> + use<> {
        self.closed.set(true);
        if let Some(sweeping) = self.sweeping.take() {
            sweeping.abort();
        }
        let stopped: Vec<_> = self.ids().iter().map(|id| self.stop(id)).collect();
        let shared = self.shared.borrow().clone().map(|shared| shared.shutdown());
        async move {
            join_all(stopped).await;
            if let Some(shared) = shared {
                shared.await;
            }
        }
    }
}
