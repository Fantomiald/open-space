//! claude.ai pages inside the app, in the system's web view.
// only macOS uses all of it: popups are kept there, and Linux embeds nothing
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use rune::{Cx, El, NativeView, OpenUrlError, PresentedOutcome, Tx, el, text};

use crate::desktop::old_data;
use crate::{MAIN, Place, Snowkite};

const PATIENCE: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Key {
    window: String,
    panel: String,
    account: String,
    url: String,
}

impl Key {
    fn new(window: Option<&str>, panel: &str, account: &str, url: &str) -> Self {
        Self { window: window.unwrap_or(MAIN).to_owned(), panel: panel.to_owned(), account: account.to_owned(), url: url.to_owned() }
    }
}

struct Page {
    key: Key,
    account: String,
    url: String,
    // before the slot, which holds it
    web: Option<system::Web>,
    slot: NativeView,
    size: (u32, u32),
    awaited: bool,
    seen: u64,
    opened: Option<Instant>,
    loaded: bool,
    failed: bool,
    reported: bool,
    problem: Option<String>,
}

impl Page {
    fn new(key: Key) -> Self {
        Self {
            account: key.account.clone(),
            url: key.url.clone(),
            key,
            web: None,
            slot: NativeView::default(),
            size: (1, 1),
            awaited: false,
            seen: 0,
            opened: None,
            loaded: false,
            failed: false,
            reported: false,
            problem: None,
        }
    }

    fn stuck(&self, now: Instant) -> bool {
        !self.loaded && !self.failed && self.opened.is_some_and(|opened| now.duration_since(opened) > PATIENCE)
    }
}

type Signout = (Instant, Receiver<Result<(), String>>);

#[derive(Default)]
pub struct ClaudePages {
    pages: RefCell<HashMap<Key, Page>>,
    /// How many times each window was drawn: a page the last drawing did not ask for is closed.
    drawn: RefCell<HashMap<String, u64>>,
    /// Sign-outs waiting for the system's answer, and what the last one of an account could not do.
    signouts: RefCell<HashMap<String, Signout>>,
    /// the Electron app's folder, whose sign-ins a sign-out removes too; none looked for until one is asked
    old: Option<PathBuf>,
    unfinished: RefCell<HashMap<String, String>>,
    /// Addresses for the browser, with the page that asked.
    leaving: RefCell<Vec<(Key, String)>>,
}

impl ClaudePages {
    fn problem_of(&self, key: &Key) -> Option<String> {
        let unfinished = self.unfinished.borrow().get(&key.account).cloned();
        let own = self.pages.borrow().get(key).and_then(|page| page.problem.clone());
        // both: one must not hide the other
        let said: Vec<String> = [own, unfinished].into_iter().flatten().collect();
        (!said.is_empty()).then(|| said.join(" "))
    }

    fn opened(&self, key: &Key, result: Result<(), OpenUrlError>) {
        if let Err(error) = result
            && let Some(page) = self.pages.borrow_mut().get_mut(key)
        {
            page.problem = Some(format!("Your browser did not take the address: {error}"));
        }
    }

    fn leave(&self, key: &Key, url: &str) {
        if Rules::outside(url) {
            let mut leaving = self.leaving.borrow_mut();
            if !leaving.iter().any(|(asked, left)| asked == key && left == url) {
                leaving.push((key.clone(), url.to_owned()));
            }
        }
    }

    fn resize(&self, key: &Key, size: (u32, u32)) {
        if let Some(page) = self.pages.borrow_mut().get_mut(key) {
            page.size = size;
            if let Some(web) = &page.web {
                web.resize(size);
            }
        }
    }
}

fn handle_event(me: &ClaudePages, page: &mut Page, event: Event) -> bool {
    match (event.source, event.heard) {
        (Source::Main, Heard::Loaded(_)) => page.loaded = true,
        (_, Heard::Left(url)) => me.leave(&page.key, &url),
        (_, Heard::Loaded(_) | Heard::PopupOpened(_) | Heard::PopupClosed) => {}
        (_, Heard::PopupFailed(error)) => {
            page.problem = Some(error);
            return true;
        }
        (Source::Main, Heard::Stopped) => {
            page.failed = true;
            page.web = None;
            page.problem = Some("The Claude page stopped. It will open in your browser.".to_owned());
            return true;
        }
        (Source::Popup, Heard::Stopped) => {
            page.problem = Some("The sign-in popup stopped. Open it again.".to_owned());
            return true;
        }
    }
    false
}

impl Place for ClaudePages {
    /// Draws nothing: it is called once at the end of each drawing of a window.
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        *app.claude_pages.drawn.borrow_mut().entry(cx.window_key().unwrap_or(MAIN).to_owned()).or_default() += 1;
        None
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let window = tx.window_key().unwrap_or(MAIN).to_owned();
        let drawn = app.claude_pages.drawn.borrow().get(&window).copied().unwrap_or(0);
        // the second test is for a window that was closed: it is not drawn again
        app.claude_pages.pages.borrow_mut().retain(|key, page| (key.window != window || page.seen + 1 >= drawn) && (page.web.is_none() || page.slot.in_window()));

        let mut changed = false;
        let waker = app.waker.clone();
        let me = &mut app.claude_pages;
        let mut pages = me.pages.borrow_mut();
        for page in pages.values_mut().filter(|page| page.key.window == window) {
            if page.web.is_none() && !page.failed && page.slot.in_window() {
                match system::Web::open(&page.slot, &page.account, &page.url, waker.clone(), Rules::production()) {
                    Ok(web) => {
                        web.resize(page.size);
                        page.web = Some(web);
                        page.awaited = false;
                        page.opened = Some(Instant::now());
                        page.loaded = false;
                        page.problem = None;
                        if let Some(wake) = waker.clone() {
                            std::thread::spawn(move || {
                                std::thread::sleep(PATIENCE + Duration::from_secs(1));
                                wake();
                            });
                        }
                    }
                    Err(error) => {
                        page.failed = true;
                        page.problem = Some(format!("The Claude page could not be shown here: {error}"));
                    }
                }
                changed = true;
            }

            let heard: Vec<Event> = page.web.as_ref().map(|web| std::iter::from_fn(|| web.heard()).collect()).unwrap_or_default();
            for event in heard {
                changed |= handle_event(me, page, event);
            }

            if page.web.is_some() && page.stuck(Instant::now()) {
                page.failed = true;
                page.web = None;
                page.problem = Some("The Claude page did not load. It will open in your browser.".to_owned());
                changed = true;
            }

            if page.web.is_none() && !page.failed && !page.awaited {
                page.awaited = true;
                let key = page.key.clone();
                let wake = waker.clone();
                tx.after_presented(move |app: &mut Snowkite, outcome, _| {
                    let mut pages = app.claude_pages.pages.borrow_mut();
                    let Some(page) = pages.get_mut(&key) else { return };
                    let on_screen = outcome != PresentedOutcome::Discarded;
                    let in_window = page.slot.in_window();
                    if !on_screen {
                        page.awaited = false;
                    }
                    if on_screen && in_window {
                        page.awaited = false;
                        if let Some(wake) = wake {
                            wake();
                        }
                    }
                });
            }
        }
        drop(pages);

        me.signouts.get_mut().retain(|account, (since, received)| {
            let result = match received.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) if since.elapsed() <= PATIENCE => return true,
                Err(TryRecvError::Empty) => Err("the system did not answer".to_owned()),
                Err(TryRecvError::Disconnected) => Err("the system stopped before it answered".to_owned()),
            };
            if let Err(error) = result {
                me.unfinished.get_mut().insert(account.clone(), unfinished(&error));
            }
            changed = true;
            false
        });

        let leaving = std::mem::take(me.leaving.get_mut());
        for (key, url) in &leaving {
            let asked = key.clone();
            let sent = tx.open_url_then(url, move |app: &mut Snowkite, result, _| app.claude_pages.opened(&asked, result));
            if sent.is_err() {
                me.opened(key, sent);
            }
        }
        changed | !leaving.is_empty()
    }
}

fn unfinished(why: &str) -> String {
    format!("You may still be signed in to Claude: {why}")
}

/// The page, signed in as `account`; None where it cannot be shown, and it opens in the browser.
pub fn page(app: &Snowkite, account: &str, url: &str, cx: &mut Cx<Snowkite>) -> Option<El> {
    page_for(app, "main", account, url, cx)
}

/// The page in the panel named by a stable id, so two sessions can show the same account and address.
pub fn page_for(app: &Snowkite, panel: &str, account: &str, url: &str, cx: &mut Cx<Snowkite>) -> Option<El> {
    let inside = Rules::production().starts_page(url);
    if inside && app.claude_pages.signouts.borrow().contains_key(account) {
        return Some(status("Signing out…"));
    }

    let key = Key::new(cx.window_key(), panel, account, url);
    let drawn = app.claude_pages.drawn.borrow().get(&key.window).copied().unwrap_or(0);
    let mut pages = app.claude_pages.pages.borrow_mut();
    let page = pages.entry(key.clone()).or_insert_with(|| Page::new(key.clone()));
    page.seen = drawn;
    // an address elsewhere is a page that cannot be shown: it goes to the browser once, not at each drawing
    page.failed |= !inside;
    if page.failed {
        if !page.reported {
            page.reported = true;
            app.claude_pages.leave(&key, url);
            if let Some(wake) = &app.waker {
                wake();
            }
        }
        return None;
    }
    let slot = page.slot.clone();
    drop(pages);

    let layout_key = key.clone();
    Some(el().key(format!("claude-page-{key:?}")).w_full().grow(1.0).min_h(0.0).native_view(&slot).on_layout_tx(move |app: &mut Snowkite, [_, _, width, height], tx| {
        let pixels = |points: f32| (points * tx.scale()).round() as u32;
        app.claude_pages.resize(&layout_key, (pixels(width).max(1), pixels(height).max(1)));
    }))
}

/// Why the panel's page, or the last sign-out of its account, could not finish: for the panel around the page.
pub fn problem(app: &Snowkite, panel: &str, account: &str, url: &str, cx: &mut Cx<Snowkite>) -> Option<String> {
    app.claude_pages.problem_of(&Key::new(cx.window_key(), panel, account, url))
}

/// Tries the panel's page again, in the app first, after [`problem`] said why it failed.
pub fn retry(app: &mut Snowkite, panel: &str, account: &str, url: &str, tx: &mut Tx) {
    app.claude_pages.pages.get_mut().remove(&Key::new(tx.window_key(), panel, account, url));
}

/// The most a page may answer to [`ask`], in bytes.
const ANSWER: usize = 4096;

/// Runs a script of the app in the panel's page; what it gives comes later, as JSON. None while there is no page. The
/// page decides what is answered: it is to be read as anything else that comes from outside.
pub fn ask(app: &Snowkite, panel: &str, account: &str, url: &str, script: &'static str, tx: &Tx) -> Option<Receiver<String>> {
    let pages = app.claude_pages.pages.borrow();
    let web = pages.get(&Key::new(tx.window_key(), panel, account, url))?.web.as_ref()?;
    let (send, answer) = channel();
    let waker = app.waker.clone();
    let asked = web.ask(script, move |said| {
        if said.len() <= ANSWER
            && send.send(said).is_ok()
            && let Some(wake) = &waker
        {
            wake();
        }
    });
    asked.then_some(answer)
}

/// Takes the panel's page back to its own address.
pub fn go_back(app: &Snowkite, panel: &str, account: &str, url: &str, tx: &Tx) {
    if let Some(web) = app.claude_pages.pages.borrow().get(&Key::new(tx.window_key(), panel, account, url)).and_then(|page| page.web.as_ref()) {
        web.go_back(url);
    }
}

pub fn sign_out(app: &mut Snowkite, account: &str, _: &mut Tx) {
    sign_out_where(app, account, system::keeps_sign_in());
}

fn sign_out_where(app: &mut Snowkite, account: &str, kept_here: bool) {
    let account = account.to_owned();
    let me = &mut app.claude_pages;
    me.unfinished.get_mut().remove(&account);
    if let Some(old) = me.old.clone().or_else(old_data::old_folder)
        && let Err(error) = old_data::forget_sign_in(&old, &account)
    {
        me.unfinished.get_mut().insert(account.clone(), unfinished(&error));
    }
    if !kept_here {
        // nothing to clear, and closing the page would open it in the browser again
        me.unfinished.get_mut().insert(account, unfinished("this system opens Claude pages in your browser, sign out there"));
        return;
    }
    me.pages.get_mut().retain(|_, page| page.account != account);
    let (send, received) = channel();
    me.signouts.get_mut().insert(account.clone(), (Instant::now(), received));
    let waker = app.waker.clone();
    if let Some(wake) = waker.clone() {
        // a frame once patience ran out, should the system never answer
        std::thread::spawn(move || {
            std::thread::sleep(PATIENCE + Duration::from_secs(1));
            wake();
        });
    }
    system::clear_store(&account, move |result| {
        if send.send(result).is_ok()
            && let Some(wake) = waker
        {
            wake();
        }
    });
}

fn status(words: &str) -> El {
    el().role("status").label(words.to_owned()).padding(12.0).child(text(words.to_owned()).wrap())
}

fn store_id(account: &str) -> [u8; 16] {
    use sha2::{Digest, Sha256};

    let account = if account.is_empty() { "main" } else { account };
    let hash = Sha256::digest(format!("snowkite-claude-page\0{account}").as_bytes());
    hash[..16].try_into().expect("a SHA-256 hash is 32 bytes")
}

fn chrome_agent() -> String {
    #[cfg(target_os = "macos")]
    let platform = "Macintosh; Intel Mac OS X 10_15_7";
    #[cfg(target_os = "windows")]
    let platform = "Windows NT 10.0; Win64; x64";
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let platform = "X11; Linux x86_64";
    format!("Mozilla/5.0 ({platform}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
}

#[derive(Clone)]
struct Rules {
    hosts: &'static [&'static str],
    local: bool,
}

impl Rules {
    const fn production() -> Self {
        Self { hosts: &["claude.ai", "accounts.google.com", "accounts.youtube.com", "appleid.apple.com", "idmsa.apple.com"], local: false }
    }

    #[cfg(any(test, all(target_os = "macos", debug_assertions)))]
    const fn local() -> Self {
        Self { hosts: &["127.0.0.1", "localhost"], local: true }
    }

    fn parse(url: &str) -> Option<wry::http::Uri> {
        let end = url.find('#').unwrap_or(url.len());
        url[..end].parse().ok()
    }

    fn allows(&self, url: &str) -> bool {
        let Some(uri) = Self::parse(url) else { return false };
        let secure = uri.scheme_str() == Some("https");
        if !secure && !(self.local && uri.scheme_str() == Some("http")) {
            return false;
        }
        let Some(authority) = uri.authority() else { return false };
        if authority.as_str().contains('@') || (!self.local && authority.port().is_some()) {
            return false;
        }
        uri.host().is_some_and(|host| self.hosts.iter().any(|allowed| host.eq_ignore_ascii_case(allowed)))
    }

    fn starts_page(&self, url: &str) -> bool {
        self.allows(url) && Self::parse(url).and_then(|uri| uri.host().map(str::to_owned)).is_some_and(|host| host.eq_ignore_ascii_case(self.hosts[0]))
    }

    fn outside(url: &str) -> bool {
        Self::parse(url).is_some_and(|uri| matches!(uri.scheme_str(), Some("http" | "https")) && uri.host().is_some())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Decision {
    Stay,
    Open,
    Leave(String),
    Block,
}

fn navigation(rules: &Rules, url: &str) -> Decision {
    if rules.allows(url) { Decision::Stay } else { leave(url) }
}

fn popup(rules: &Rules, url: &str, from_popup: bool) -> Decision {
    if !from_popup && rules.allows(url) { Decision::Open } else { leave(url) }
}

/// A frame inside a page: its content, or a sign-in challenge. The page's own policy says which hosts.
fn frame_loads(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| ["https", "http", "about", "blob", "data"].iter().any(|one| scheme.eq_ignore_ascii_case(one)))
}

fn leave(url: &str) -> Decision {
    if Rules::outside(url) { Decision::Leave(url.to_owned()) } else { Decision::Block }
}

#[derive(Debug, PartialEq, Eq)]
enum Heard {
    Loaded(String),
    Left(String),
    PopupOpened(String),
    PopupFailed(String),
    PopupClosed,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Main,
    Popup,
}

#[derive(Debug, PartialEq, Eq)]
struct Event {
    source: Source,
    heard: Heard,
}

#[derive(Clone)]
struct Events {
    sender: Sender<Event>,
    source: Source,
}

impl Events {
    fn new(sender: Sender<Event>, source: Source) -> Self {
        Self { sender, source }
    }

    fn with_source(&self, source: Source) -> Self {
        Self::new(self.sender.clone(), source)
    }
}

#[cfg(all(target_os = "macos", debug_assertions))]
#[doc(hidden)]
pub fn proof_main() -> Result<(), String> {
    proof::run()
}

#[cfg(target_os = "macos")]
mod system {
    use std::cell::{Cell, RefCell};
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::sync::mpsc::{Receiver, channel};

    use block2::Block;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
    use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_app_kit::{NSBackingStoreType, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask};
    use objc2_foundation::{NSDate, NSNotification, NSPoint, NSProcessInfo, NSRect, NSSize, NSUUID};
    use objc2_web_kit::{WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKUIDelegate, WKWebView, WKWebsiteDataStore};
    use rune::Waker;
    use wry::raw_window_handle::{AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
    use wry::{WebViewBuilder, WebViewBuilderExtDarwin, WebViewBuilderExtMacos, WebViewExtMacOS};

    use super::{Decision, Event, Events, Heard, Rules, Source, chrome_agent, frame_loads, navigation, popup, store_id};

    /// Older than macOS 14, there is no store per account: no page is shown, and there is none to clear.
    pub(super) fn keeps_sign_in() -> bool {
        persistent_stores_supported()
    }

    pub(super) struct Host(Retained<NSView>);

    impl Host {
        fn new(window: &NSWindow) -> Result<Self, String> {
            Ok(Self(window.contentView().ok_or("the window has no content view")?))
        }
    }

    impl HasWindowHandle for Host {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(NonNull::from(&*self.0).cast()));
            // SAFETY: the host retains the view and its window for the borrowed handle
            Ok(unsafe { WindowHandle::borrow_raw(raw) })
        }
    }

    struct GuardIvars {
        navigation: Retained<ProtocolObject<dyn WKNavigationDelegate>>,
        ui: Retained<ProtocolObject<dyn WKUIDelegate>>,
        /// A popup's own window, and who hears that it closed.
        window: Option<(Retained<NSWindow>, Events, Option<Waker>)>,
        closed: Cell<bool>,
    }

    define_class!(
        /// Stands before wry's two delegates for what they leave out: a frame is not the page, and a popup can close.
        /// Everything else goes on to them.
        // SAFETY: NSObject asks nothing of its subclasses, and Guard has no Drop
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = GuardIvars]
        struct Guard;

        unsafe impl NSObjectProtocol for Guard {
            #[unsafe(method(respondsToSelector:))]
            fn responds(&self, selector: Sel) -> bool {
                // SAFETY: NSObject's own method, with its own types
                let own: bool = unsafe { msg_send![super(self), respondsToSelector: selector] };
                own || self.ivars().navigation.respondsToSelector(selector) || self.ivars().ui.respondsToSelector(selector)
            }
        }

        impl Guard {
            #[unsafe(method(forwardingTargetForSelector:))]
            fn forward(&self, selector: Sel) -> *mut AnyObject {
                let GuardIvars { navigation, ui, .. } = self.ivars();
                if navigation.respondsToSelector(selector) { Retained::as_ptr(navigation).cast_mut().cast() } else { Retained::as_ptr(ui).cast_mut().cast() }
            }
        }

        unsafe impl WKNavigationDelegate for Guard {
            #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
            fn decide(&self, view: &WKWebView, action: &WKNavigationAction, decision: &Block<dyn Fn(WKNavigationActionPolicy)>) {
                // SAFETY: WebKit calls this on the main thread with live arguments
                unsafe {
                    // no target is a new window, which wry judges as it does the page
                    let in_frame = action.targetFrame().is_some_and(|frame| !frame.isMainFrame());
                    if !in_frame || action.shouldPerformDownload() {
                        self.ivars().navigation.webView_decidePolicyForNavigationAction_decisionHandler(view, action, decision);
                        return;
                    }
                    let loads = action.request().URL().and_then(|url| url.absoluteString()).is_some_and(|url| frame_loads(&url.to_string()));
                    decision.call((if loads { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel },));
                }
            }
        }

        unsafe impl WKUIDelegate for Guard {
            #[unsafe(method(webViewDidClose:))]
            fn page_closed(&self, _: &WKWebView) {
                if let Some((window, ..)) = &self.ivars().window {
                    window.close();
                }
            }
        }

        unsafe impl NSWindowDelegate for Guard {
            #[unsafe(method(windowWillClose:))]
            fn window_closes(&self, _: &NSNotification) {
                if let Some((_, events, waker)) = &self.ivars().window
                    && !self.ivars().closed.replace(true)
                {
                    emit(events, waker, Heard::PopupClosed);
                }
            }
        }
    );

    impl Guard {
        /// Nothing else keeps it: WebKit and AppKit hold their delegates weakly.
        fn new(view: &wry::WebView, window: Option<(Retained<NSWindow>, Events, Option<Waker>)>) -> Result<Retained<Self>, String> {
            let mtm = MainThreadMarker::new().ok_or("the page is not on the main thread")?;
            let view = view.webview();
            // SAFETY: called on the main thread, on a live web view; the delegates are of the types WebKit asks for
            unsafe {
                let navigation = view.navigationDelegate().ok_or("the web view has no navigation guard")?;
                let ui = view.UIDelegate().ok_or("the web view has no window guard")?;
                let guard = mtm.alloc::<Self>().set_ivars(GuardIvars { navigation, ui, window, closed: Cell::new(false) });
                let guard: Retained<Self> = msg_send![super(guard), init];
                view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*guard)));
                view.setUIDelegate(Some(ProtocolObject::from_ref(&*guard)));
                if let Some((window, ..)) = &guard.ivars().window {
                    window.setDelegate(Some(ProtocolObject::from_ref(&*guard)));
                }
                Ok(guard)
            }
        }
    }

    struct Popup {
        view: wry::WebView,
        window: Retained<NSWindow>,
        guard: Retained<Guard>,
    }

    impl Drop for Popup {
        fn drop(&mut self) {
            // SAFETY: called on the main thread, on a live web view
            unsafe { self.view.webview().stopLoading() };
            let _ = self.view.set_visible(false);
            self.window.setDelegate(None);
            self.window.orderOut(None);
            self.window.close();
        }
    }

    pub(super) struct Web {
        view: wry::WebView,
        _guard: Retained<Guard>,
        heard: Receiver<Event>,
        popups: Rc<RefCell<Vec<Popup>>>,
    }

    impl Web {
        pub(super) fn open<W: HasWindowHandle>(holder: &W, account: &str, url: &str, waker: Option<Waker>, rules: Rules) -> Result<Self, String> {
            if !rules.starts_page(url) {
                return Err("the page does not start on an allowed Claude address".to_owned());
            }
            let expected = store_id(account);
            if expected == [0; 16] || !persistent_stores_supported() {
                return Err("this system cannot keep a separate Claude sign-in".to_owned());
            }
            let (send, heard) = channel();
            let events = Events::new(send, Source::Main);
            let popups = Rc::new(RefCell::new(Vec::new()));
            let view =
                builder(account, rules, events, waker, false, popups.clone()).with_data_store_identifier(expected).build_as_child(holder).map_err(|error| error.to_string())?;
            if !store_matches(&view, expected) {
                return Err("the system web view did not use the account's persistent store".to_owned());
            }
            let guard = Guard::new(&view, None)?;
            view.load_url(url).map_err(|error| error.to_string())?;
            Ok(Self { view, _guard: guard, heard, popups })
        }

        pub(super) fn heard(&self) -> Option<Event> {
            // dropped here, not while WebKit or AppKit is still telling the popup that it closes
            self.popups.borrow_mut().retain(|popup| !popup.guard.ivars().closed.get());
            self.heard.try_recv().ok()
        }

        /// False when the script cannot run; `answer` is dropped when nothing will come.
        pub(super) fn ask(&self, script: &'static str, answer: impl Fn(String) + Send + 'static) -> bool {
            self.view.evaluate_script_with_callback(script, answer).is_ok()
        }

        pub(super) fn go_back(&self, url: &str) {
            // refused: the page stays where it is, and says so when it is asked again
            let _ = self.view.load_url(url);
        }

        #[cfg(debug_assertions)]
        pub(super) fn view(&self) -> &wry::WebView {
            &self.view
        }

        /// Rune's native view holder sizes what it holds itself: the self-test checks it.
        pub(super) fn resize(&self, _: (u32, u32)) {}

        #[cfg(debug_assertions)]
        pub(super) fn popup_count(&self) -> usize {
            self.popups.borrow().len()
        }

        /// As its red button does.
        #[cfg(debug_assertions)]
        pub(super) fn close_popup(&self) {
            self.popups.borrow()[0].window.close();
        }
    }

    impl Drop for Web {
        fn drop(&mut self) {
            // SAFETY: called on the main thread, on a live web view
            unsafe { self.view.webview().stopLoading() };
            let _ = self.view.set_visible(false);
        }
    }

    pub(super) fn clear_store(account: &str, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        let Some(mtm) = MainThreadMarker::new() else {
            done(Err("sign-out is not on the main thread".to_owned()));
            return;
        };
        let identifier = NSUUID::from_bytes(store_id(account));
        let done = std::cell::RefCell::new(Some(done));
        let cleared = block2::RcBlock::new(move || {
            if let Some(done) = done.take() {
                done(Ok(()));
            }
        });
        // SAFETY: called on the main thread; the identifier is non-zero and this store belongs to one account
        unsafe {
            let store = WKWebsiteDataStore::dataStoreForIdentifier(&identifier, mtm);
            let types = WKWebsiteDataStore::allWebsiteDataTypes(mtm);
            let epoch = NSDate::dateWithTimeIntervalSince1970(0.0);
            store.removeDataOfTypes_modifiedSince_completionHandler(&types, &epoch, &cleared);
        }
    }

    fn persistent_stores_supported() -> bool {
        NSProcessInfo::processInfo().operatingSystemVersion().majorVersion >= 14
    }

    fn store_matches(view: &wry::WebView, expected: [u8; 16]) -> bool {
        // SAFETY: called on the main thread, on a live web view
        unsafe {
            let store = view.webview().configuration().websiteDataStore();
            store.isPersistent() && store.identifier().is_some_and(|identifier| identifier.as_bytes() == expected)
        }
    }

    fn builder<'a>(account: &str, rules: Rules, events: Events, waker: Option<Waker>, from_popup: bool, popups: Rc<RefCell<Vec<Popup>>>) -> WebViewBuilder<'a> {
        let navigate_rules = rules.clone();
        let navigate_events = events.clone();
        let navigate_waker = waker.clone();
        let window_rules = rules.clone();
        let window_account = account.to_owned();
        let window_popups = popups;
        let window_events = events.clone();
        let window_waker = waker.clone();
        let loaded_events = events.clone();
        let loaded_waker = waker.clone();
        let stopped_events = events;
        let stopped_waker = waker;
        WebViewBuilder::new()
            .with_user_agent(chrome_agent())
            .with_navigation_handler(move |url| match navigation(&navigate_rules, &url) {
                Decision::Stay => true,
                Decision::Leave(url) => {
                    emit(&navigate_events, &navigate_waker, Heard::Left(url));
                    false
                }
                Decision::Open | Decision::Block => false,
            })
            .with_new_window_req_handler(move |url, features| match popup(&window_rules, &url, from_popup) {
                Decision::Open => create_popup(&window_account, &window_rules, url, features, window_events.clone(), window_waker.clone(), window_popups.clone()),
                Decision::Leave(left) => {
                    emit(&window_events, &window_waker, Heard::Left(left));
                    wry::NewWindowResponse::Deny
                }
                Decision::Stay | Decision::Block => wry::NewWindowResponse::Deny,
            })
            .with_on_page_load_handler(move |event, url| {
                if matches!(event, wry::PageLoadEvent::Finished) {
                    emit(&loaded_events, &loaded_waker, Heard::Loaded(url));
                }
            })
            .with_on_web_content_process_terminate_handler(move || emit(&stopped_events, &stopped_waker, Heard::Stopped))
            .with_download_started_handler(|_, _| false)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            .with_focused(false)
    }

    fn create_popup(
        account: &str,
        rules: &Rules,
        url: String,
        features: wry::NewWindowFeatures,
        events: Events,
        waker: Option<Waker>,
        popups: Rc<RefCell<Vec<Popup>>>,
    ) -> wry::NewWindowResponse {
        let show = !rules.local;
        let built = (|| -> Result<Popup, String> {
            let mtm = MainThreadMarker::new().ok_or("the popup is not on the main thread")?;
            let size = features.size.unwrap_or(wry::dpi::LogicalSize::new(480.0, 680.0));
            let position = features.position;
            let configuration = features.opener.target_configuration;
            let rect = NSRect::new(NSPoint::new(position.map(|point| point.x).unwrap_or(0.0), position.map(|point| point.y).unwrap_or(0.0)), NSSize::new(size.width, size.height));
            // SAFETY: created on the main thread, deferred and kept hidden until the store is verified
            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    mtm.alloc::<NSWindow>(),
                    rect,
                    NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::Resizable,
                    NSBackingStoreType::Buffered,
                    true,
                )
            };
            unsafe { window.setReleasedWhenClosed(false) };
            window.orderOut(None);
            let host = Host::new(&window)?;
            let view = builder(account, rules.clone(), events.with_source(Source::Popup), waker.clone(), true, Rc::new(RefCell::new(Vec::new())))
                .with_webview_configuration(configuration)
                .with_visible(false)
                .build(&host)
                .map_err(|error| error.to_string())?;
            if !store_matches(&view, store_id(account)) {
                return Err("the popup did not use the account's persistent store".to_owned());
            }
            let guard = Guard::new(&view, Some((window.clone(), events.with_source(Source::Popup), waker.clone())))?;
            Ok(Popup { view, window, guard })
        })();
        match built {
            Ok(popup) => {
                let raw: Retained<WKWebView> = popup.view.webview().as_super().into();
                if show {
                    let _ = popup.view.set_visible(true);
                    popup.window.makeKeyAndOrderFront(None);
                }
                popups.borrow_mut().push(popup);
                emit(&events, &waker, Heard::PopupOpened(url));
                wry::NewWindowResponse::Create { webview: raw }
            }
            Err(error) => {
                emit(&events, &waker, Heard::PopupFailed(error));
                emit(&events, &waker, Heard::Left(url));
                wry::NewWindowResponse::Deny
            }
        }
    }

    fn emit(events: &Events, waker: &Option<Waker>, heard: Heard) {
        if events.sender.send(Event { source: events.source, heard }).is_ok()
            && let Some(wake) = waker
        {
            wake();
        }
    }
}

#[cfg(target_os = "windows")]
mod system {
    use std::path::PathBuf;
    use std::sync::mpsc::{Receiver, channel};

    use rune::Waker;
    use wry::raw_window_handle::HasWindowHandle;
    use wry::{WebViewBuilder, WebViewExtWindows};

    use super::{Decision, Event, Events, Heard, Rules, Source, chrome_agent, navigation, popup, store_id};

    pub(super) fn keeps_sign_in() -> bool {
        true
    }

    pub(super) struct Web {
        view: wry::WebView,
        _context: wry::WebContext,
        heard: Receiver<Event>,
    }

    impl Web {
        pub(super) fn open<W: HasWindowHandle>(holder: &W, account: &str, url: &str, waker: Option<Waker>, rules: Rules) -> Result<Self, String> {
            if !rules.starts_page(url) {
                return Err("the page does not start on an allowed Claude address".to_owned());
            }
            let directory = store_dir(account)?;
            std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
            let mut context = wry::WebContext::new(Some(directory));
            let (send, heard) = channel();
            let events = Events::new(send, Source::Main);
            let view = builder(&mut context, rules, events.clone(), waker.clone()).build_as_child(holder).map_err(|error| error.to_string())?;
            watch(&view, events, waker).map_err(|error| error.to_string())?;
            view.load_url(url).map_err(|error| error.to_string())?;
            Ok(Self { view, _context: context, heard })
        }

        pub(super) fn heard(&self) -> Option<Event> {
            self.heard.try_recv().ok()
        }

        /// False when the script cannot run; `answer` is dropped when nothing will come.
        pub(super) fn ask(&self, script: &'static str, answer: impl Fn(String) + Send + 'static) -> bool {
            self.view.evaluate_script_with_callback(script, answer).is_ok()
        }

        pub(super) fn go_back(&self, url: &str) {
            // refused: the page stays where it is, and says so when it is asked again
            let _ = self.view.load_url(url);
        }

        pub(super) fn resize(&self, size: (u32, u32)) {
            let size = wry::dpi::PhysicalSize::new(size.0.max(1), size.1.max(1));
            let _ = self.view.set_bounds(wry::Rect { position: wry::dpi::PhysicalPosition::new(0, 0).into(), size: size.into() });
        }
    }

    pub(super) fn clear_store(account: &str, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        done(match store_dir(account) {
            Ok(directory) => match std::fs::remove_dir_all(directory) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error.to_string()),
            },
            Err(error) => Err(error),
        });
    }

    fn store_dir(account: &str) -> Result<PathBuf, String> {
        let root = if let Some(folder) = std::env::var_os("SNOWKITE_DATA") {
            PathBuf::from(folder)
        } else if let Some(folder) = std::env::var_os("LOCALAPPDATA") {
            PathBuf::from(folder).join("Snowkite")
        } else {
            return Err("Windows gave no folder for the Claude sign-in".to_owned());
        };
        let name = store_id(account).iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        Ok(root.join("ClaudePages").join(name))
    }

    fn builder<'a>(context: &'a mut wry::WebContext, rules: Rules, events: Events, waker: Option<Waker>) -> WebViewBuilder<'a> {
        let navigate_rules = rules.clone();
        let navigate_events = events.clone();
        let navigate_waker = waker.clone();
        let window_events = events.clone();
        let window_waker = waker.clone();
        let loaded_events = events;
        let loaded_waker = waker;
        WebViewBuilder::new_with_web_context(context)
            .with_user_agent(chrome_agent())
            .with_navigation_handler(move |url| match navigation(&navigate_rules, &url) {
                Decision::Stay => true,
                Decision::Leave(url) => {
                    emit(&navigate_events, &navigate_waker, Heard::Left(url));
                    false
                }
                Decision::Open | Decision::Block => false,
            })
            .with_new_window_req_handler(move |url, _| {
                match popup(&rules, &url, false) {
                    Decision::Open => {
                        emit(&window_events, &window_waker, Heard::PopupFailed("Sign-in popups open in your browser on this system.".to_owned()));
                        emit(&window_events, &window_waker, Heard::Left(url));
                    }
                    Decision::Leave(url) => emit(&window_events, &window_waker, Heard::Left(url)),
                    Decision::Stay | Decision::Block => {}
                }
                wry::NewWindowResponse::Deny
            })
            .with_on_page_load_handler(move |event, url| {
                if matches!(event, wry::PageLoadEvent::Finished) {
                    emit(&loaded_events, &loaded_waker, Heard::Loaded(url));
                }
            })
            .with_download_started_handler(|_, _| false)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            .with_focused(false)
    }

    fn watch(view: &wry::WebView, events: Events, waker: Option<Waker>) -> wry::Result<()> {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        };

        let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(move |_, failed| {
            let Some(failed) = failed else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: called by WebView2 with arguments that live until the return
            unsafe { failed.ProcessFailedKind(&mut kind)? };
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                emit(&events, &waker, Heard::Stopped);
            }
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: on the main thread, on a web view that is alive
        unsafe { view.webview().add_ProcessFailed(&handler, &mut token) }.map_err(wry::Error::from)
    }

    fn emit(events: &Events, waker: &Option<Waker>, heard: Heard) {
        if events.sender.send(Event { source: events.source, heard }).is_ok()
            && let Some(wake) = waker
        {
            wake();
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod system {
    use rune::Waker;
    use wry::raw_window_handle::HasWindowHandle;

    use super::{Event, Rules};

    pub(super) fn keeps_sign_in() -> bool {
        false
    }

    pub(super) struct Web;

    impl Web {
        pub(super) fn open<W: HasWindowHandle>(_: &W, _: &str, _: &str, _: Option<Waker>, _: Rules) -> Result<Self, String> {
            Err("this system opens Claude pages in the browser".to_owned())
        }

        pub(super) fn heard(&self) -> Option<Event> {
            None
        }

        pub(super) fn ask(&self, _: &'static str, _: impl Fn(String) + Send + 'static) -> bool {
            false
        }

        pub(super) fn go_back(&self, _: &str) {}

        pub(super) fn resize(&self, _: (u32, u32)) {}
    }

    pub(super) fn clear_store(_: &str, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        done(Err("this system keeps no Claude sign-in".to_owned()));
    }
}

#[cfg(all(target_os = "macos", debug_assertions))]
mod proof {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::ptr::NonNull;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, rc::autoreleasepool};
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSView, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize, ns_string};
    use rune::NativeView;
    use wry::WebViewExtMacOS;
    use wry::raw_window_handle::{AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};

    use super::system::Web;
    use super::{Heard, Rules};

    const PATIENCE: Duration = Duration::from_secs(20);

    pub(super) fn run() -> Result<(), String> {
        if std::env::args().any(|arg| arg == "--self-test") {
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_secs(90));
                eprintln!("claude pages: self-test did not finish after 90 s");
                std::process::exit(3);
            });
            autoreleasepool(|_| self_test())
        } else {
            autoreleasepool(|_| manual())
        }
    }

    fn manual() -> Result<(), String> {
        let mtm = MainThreadMarker::new().ok_or("the proof is not on the main thread")?;
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        app.finishLaunching();
        let account = std::env::var("SNOWKITE_CLAUDE_ACCOUNT").unwrap_or_else(|_| "manual".to_owned());
        let url = std::env::var("SNOWKITE_CLAUDE_URL").unwrap_or_else(|_| "https://claude.ai/".to_owned());
        let window = Hidden::new(mtm)?;
        let web = Web::open(&window.host, &account, &url, None, Rules::production())?;
        window.window.makeKeyAndOrderFront(None);
        println!("Try Google and Apple sign-in. External links open in your browser. Close the window to quit.");
        loop {
            turn(mtm);
            while let Some(event) = web.heard() {
                match event.heard {
                    Heard::Loaded(_) => {}
                    Heard::Left(url) => open_outside(&url),
                    Heard::PopupOpened(_) => println!("sign-in popup opened"),
                    Heard::PopupClosed => println!("sign-in popup closed"),
                    Heard::PopupFailed(error) => eprintln!("sign-in popup: {error}"),
                    Heard::Stopped => {
                        eprintln!("the web view stopped; opening the page in your browser");
                        open_outside(&url);
                    }
                }
            }
            if !window.window.isVisible() {
                return Ok(());
            }
        }
    }

    fn open_outside(url: &str) {
        if let Err(error) = std::process::Command::new("/usr/bin/open").arg(url).spawn() {
            eprintln!("could not open the browser: {error}");
        }
    }

    fn self_test() -> Result<(), String> {
        let mtm = MainThreadMarker::new().ok_or("the proof is not on the main thread")?;
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
        let server = Server::start()?;
        let suffix = std::process::id();
        let one = format!("loopback-one-{suffix}");
        let two = format!("loopback-two-{suffix}");
        let result: Result<(), String> = (|| {
            let hidden_one = Hidden::new(mtm)?;
            let hidden_two = Hidden::new(mtm)?;
            let mut first = Web::open(&hidden_one.host, &one, &server.url("/set/one"), None, Rules::local())?;
            loaded(mtm, &first, &server.url("/set/one"))?;
            let second = Web::open(&hidden_two.host, &two, &server.url("/set/two"), None, Rules::local())?;
            loaded(mtm, &second, &server.url("/set/two"))?;
            assert_eq!(cookie(&first)?, "one");
            assert_eq!(cookie(&second)?, "two");
            follows_its_panel(mtm, &two, &server)?;

            drop(first);
            first = Web::open(&hidden_one.host, &one, &server.url("/cookie"), None, Rules::local())?;
            loaded(mtm, &first, &server.url("/cookie"))?;
            assert_eq!(cookie(&first)?, "one", "the first sign-in was not kept");

            drop(first);
            clear_and_wait(mtm, &one)?;
            first = Web::open(&hidden_one.host, &one, &server.url("/cookie"), None, Rules::local())?;
            loaded(mtm, &first, &server.url("/cookie"))?;
            assert_eq!(cookie(&first)?, "", "sign-out left the first account's cookie");
            assert_eq!(cookie(&second)?, "two", "sign-out cleared the second account");

            second.view().load_url(&server.url("/ua")).map_err(|error| error.to_string())?;
            loaded(mtm, &second, &server.url("/ua"))?;
            let agent = evaluate(mtm, &second, "document.body.innerText")?;
            assert!(agent.contains("Chrome/"), "{agent}");
            assert!(!agent.contains("Snowkite"), "{agent}");

            second.view().load_url(&server.url("/probe")).map_err(|error| error.to_string())?;
            loaded(mtm, &second, &server.url("/probe"))?;
            evaluate(
                mtm,
                &second,
                r#"window.probeResult = 'waiting';
                fetch('file:///etc/passwd').then(() => window.probeResult = 'read').catch(() => window.probeResult = 'blocked');
                'started'"#,
            )?;
            let end = Instant::now() + PATIENCE;
            loop {
                let file = evaluate(mtm, &second, "window.probeResult")?;
                if file != "waiting" {
                    assert_eq!(file, "blocked", "the page read a local file");
                    break;
                }
                assert!(Instant::now() < end, "the file fetch did not answer");
                pump(mtm)?;
            }
            let probe = evaluate(
                mtm,
                &second,
                r#"JSON.stringify({ file: window.probeResult,
                ipc: typeof window.ipc, openSpace: typeof window.openSpace,
                scripts: [...document.scripts].map(script => script.src) })"#,
            )?;
            let probe: serde_json::Value = serde_json::from_str(&probe).map_err(|error| error.to_string())?;
            assert_eq!(probe["file"], "blocked", "the page read a local file: {probe}");
            assert_eq!(probe["ipc"], "undefined", "the page received an IPC bridge: {probe}");
            assert_eq!(probe["openSpace"], "undefined", "the page received Snowkite's bridge: {probe}");
            assert!(!probe["scripts"].to_string().contains("open-space"), "a Snowkite script was injected: {probe}");

            second.view().load_url(&server.url("/link")).map_err(|error| error.to_string())?;
            loaded(mtm, &second, &server.url("/link"))?;
            evaluate(mtm, &second, "document.getElementById('self').click(); 'clicked'")?;
            assert_eq!(next_event(mtm, &second)?, Heard::Left("http://example.com/self".to_owned()));
            assert!(!second.view().url().map_err(|error| error.to_string())?.starts_with("http://example.com"));
            evaluate(mtm, &second, "document.getElementById('popup').click(); 'clicked'")?;
            assert_eq!(next_event(mtm, &second)?, Heard::Left("http://example.com/popup".to_owned()));

            second.view().load_url(&server.url("/redirect")).map_err(|error| error.to_string())?;
            assert_eq!(next_event(mtm, &second)?, Heard::Left("http://example.com/redirected".to_owned()));
            let provisional = second.view().url().map_err(|error| error.to_string())?;
            let location = evaluate(mtm, &second, "location.href").unwrap_or_else(|error| format!("evaluation failed: {error}"));
            let body = evaluate(mtm, &second, "document.body.innerText").unwrap_or_else(|error| format!("evaluation failed: {error}"));
            assert!(!location.starts_with("http://example.com"), "the redirect committed: view {provisional}, location {location}, body {body}");

            frames(mtm, &second, &server)?;

            if std::env::var_os("SNOWKITE_CLAUDE_POPUP_PROOF").is_some() {
                second.view().load_url(&server.url("/link")).map_err(|error| error.to_string())?;
                loaded(mtm, &second, &server.url("/link"))?;
                evaluate(mtm, &second, "document.getElementById('signin').click(); 'clicked'")?;
                assert_eq!(next_event(mtm, &second)?, Heard::PopupOpened(server.url("/signin")));
                assert_eq!(second.popup_count(), 1);
                second.close_popup();
                popup_closed(mtm, &second)?;

                evaluate(mtm, &second, "document.getElementById('done').click(); 'clicked'")?;
                assert_eq!(next_event(mtm, &second)?, Heard::PopupOpened(server.url("/done")));
                popup_closed(mtm, &second)?;
            } else {
                println!("approved popup: try it in manual mode, where a person can see and close the window");
            }
            Ok(())
        })();
        for account in [&one, &two] {
            let _ = clear_and_wait(mtm, account);
        }
        result?;
        println!("loopback pages: cookies, sign-out, navigation, user agent and page isolation passed");
        Ok(())
    }

    /// What a page holds loads whatever its host, and still cannot carry the page away.
    fn frames(mtm: MainThreadMarker, web: &Web, server: &Server) -> Result<(), String> {
        web.view().load_url(&server.url("/probe")).map_err(|error| error.to_string())?;
        loaded(mtm, web, &server.url("/probe"))?;
        // the final dot makes it another host for the rules, and the same server
        let elsewhere = format!("http://localhost.:{}/frame", server.address.port());
        assert!(!Rules::local().allows(&elsewhere));
        let code = r#"window.framed = [];
            addEventListener('message', (event) => framed.push(event.data));
            const said = (name) => `<script>parent.postMessage('${name}', '*')<\/script>`;
            const add = (change) => { const frame = document.createElement('iframe'); change(frame); document.body.append(frame); return frame; };
            add((frame) => { frame.src = 'ELSEWHERE'; });
            add((frame) => { frame.src = URL.createObjectURL(new Blob([said('blob')], { type: 'text/html' })); });
            window.inside = add((frame) => { frame.srcdoc = said('srcdoc') + '<a target="_top" href="http://example.com/top">top</a>'; });
            'added'"#;
        evaluate(mtm, web, &code.replace("ELSEWHERE", &elsewhere))?;
        let end = Instant::now() + PATIENCE;
        loop {
            let framed = evaluate(mtm, web, "framed.sort().join()")?;
            if framed == "blob,elsewhere,srcdoc" {
                break;
            }
            if let Some(event) = web.heard() {
                return Err(format!("a frame was taken for the page: {event:?}"));
            }
            if Instant::now() >= end {
                return Err(format!("frames loaded: {framed:?}"));
            }
            pump(mtm)?;
        }
        evaluate(mtm, web, "inside.contentDocument.querySelector('a').click(); 'clicked'")?;
        assert_eq!(next_event(mtm, web)?, Heard::Left("http://example.com/top".to_owned()));
        assert_eq!(evaluate(mtm, web, "location.pathname")?, "/probe");
        Ok(())
    }

    fn popup_closed(mtm: MainThreadMarker, web: &Web) -> Result<(), String> {
        loop {
            match next_event(mtm, web)? {
                Heard::Loaded(_) => {}
                Heard::PopupClosed => break,
                other => return Err(format!("expected the popup to close, heard {other:?}")),
            }
        }
        assert_eq!(web.popup_count(), 0, "the closed popup is still kept");
        Ok(())
    }

    fn follows_its_panel(mtm: MainThreadMarker, account: &str, server: &Server) -> Result<(), String> {
        let hidden = Hidden::new(mtm)?;
        let slot = NativeView::default();
        let RawWindowHandle::AppKit(raw) = slot.window_handle().map_err(|error| error.to_string())?.as_raw() else {
            return Err("the Rune holder is not an AppKit view".to_owned());
        };
        // SAFETY: the holder keeps its view alive, and this is the main thread
        let holder = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
        holder.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(400.0, 300.0)));
        hidden.host.0.addSubview(holder);
        let web = Web::open(&slot, account, &server.url("/probe"), None, Rules::local())?;
        loaded(mtm, &web, &server.url("/probe"))?;
        for (width, height) in [(640.0, 480.0), (320.0, 240.0)] {
            holder.setFrameSize(NSSize::new(width, height));
            let size = web.view().webview().frame().size;
            assert_eq!((size.width, size.height), (width, height), "the web view did not follow its panel");
        }
        holder.removeFromSuperview();
        Ok(())
    }

    struct Host(Retained<NSView>);

    impl HasWindowHandle for Host {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(NonNull::from(&*self.0).cast()));
            // SAFETY: the host retains the view, attached to its retained hidden window
            Ok(unsafe { WindowHandle::borrow_raw(raw) })
        }
    }

    struct Hidden {
        window: Retained<NSWindow>,
        host: Host,
    }

    impl Hidden {
        fn new(mtm: MainThreadMarker) -> Result<Self, String> {
            let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 600.0));
            // SAFETY: a deferred window is created on the main thread and never ordered front
            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    mtm.alloc::<NSWindow>(),
                    rect,
                    NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                    NSBackingStoreType::Buffered,
                    true,
                )
            };
            unsafe { window.setReleasedWhenClosed(false) };
            window.orderOut(None);
            let view = window.contentView().ok_or("the hidden window has no content view")?;
            Ok(Self { window, host: Host(view) })
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            self.window.orderOut(None);
            self.window.close();
        }
    }

    fn turn(_: MainThreadMarker) {
        let run_loop = NSRunLoop::mainRunLoop();
        let date = NSDate::dateWithTimeIntervalSinceNow(0.01);
        run_loop.acceptInputForMode_beforeDate(ns_string!("NSDefaultRunLoopMode"), &date);
    }

    fn pump(mtm: MainThreadMarker) -> Result<(), String> {
        turn(mtm);
        if NSApplication::sharedApplication(mtm).windows().iter().any(|window| window.isVisible()) {
            return Err("a window became visible during the hidden self-test".to_owned());
        }
        Ok(())
    }

    fn next_event(mtm: MainThreadMarker, web: &Web) -> Result<Heard, String> {
        let end = Instant::now() + PATIENCE;
        loop {
            if let Some(event) = web.heard() {
                return Ok(event.heard);
            }
            if Instant::now() >= end {
                return Err("the page did not answer in time".to_owned());
            }
            pump(mtm)?;
        }
    }

    fn loaded(mtm: MainThreadMarker, web: &Web, url: &str) -> Result<(), String> {
        match next_event(mtm, web)? {
            Heard::Loaded(got) if got == url => Ok(()),
            other => Err(format!("expected {url} to load, heard {other:?}")),
        }
    }

    fn wait<T>(mtm: MainThreadMarker, receiver: Receiver<T>) -> Result<T, String> {
        let end = Instant::now() + PATIENCE;
        loop {
            if let Ok(value) = receiver.recv_timeout(Duration::from_millis(1)) {
                return Ok(value);
            }
            if Instant::now() >= end {
                return Err("the web view did not answer in time".to_owned());
            }
            pump(mtm)?;
        }
    }

    fn evaluate(mtm: MainThreadMarker, web: &Web, code: &str) -> Result<String, String> {
        let (send, received) = channel();
        web.view()
            .evaluate_script_with_callback(code, move |value| {
                let _ = send.send(value);
            })
            .map_err(|error| error.to_string())?;
        let value = wait(mtm, received)?;
        serde_json::from_str(&value).map_err(|error| format!("bad script answer {value:?} for {code}: {error}"))
    }

    fn cookie(web: &Web) -> Result<String, String> {
        Ok(web
            .view()
            .cookies()
            .map_err(|error| error.to_string())?
            .into_iter()
            .find(|cookie| cookie.name() == "account")
            .map(|cookie| cookie.value().to_owned())
            .unwrap_or_default())
    }

    fn clear_and_wait(mtm: MainThreadMarker, account: &str) -> Result<(), String> {
        let (send, received) = channel();
        super::system::clear_store(account, move |result| {
            let _ = send.send(result);
        });
        wait(mtm, received)?
    }

    struct Server {
        address: std::net::SocketAddr,
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl Server {
        fn start() -> Result<Self, String> {
            let listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
            let address = listener.local_addr().map_err(|error| error.to_string())?;
            let stop = Arc::new(AtomicBool::new(false));
            let stopping = stop.clone();
            let thread = std::thread::spawn(move || {
                while !stopping.load(Ordering::Relaxed) {
                    let Ok((mut stream, _)) = listener.accept() else { break };
                    answer(&mut stream);
                }
            });
            Ok(Self { address, stop, thread: Some(thread) })
        }

        fn url(&self, path: &str) -> String {
            format!("http://{}{path}", self.address)
        }
    }

    impl Drop for Server {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            let _ = TcpStream::connect(self.address);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    fn answer(stream: &mut TcpStream) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut request = Vec::new();
        let mut buffer = [0; 2048];
        while request.len() < 16 * 1024 && !request.windows(4).any(|window| window == b"\r\n\r\n") {
            let Ok(count) = stream.read(&mut buffer) else { return };
            if count == 0 {
                return;
            }
            request.extend_from_slice(&buffer[..count]);
        }
        let request = String::from_utf8_lossy(&request);
        let path = request.lines().next().and_then(|line| line.split_whitespace().nth(1)).unwrap_or("/");
        let header_value = |name: &str| {
            request
                .lines()
                .find_map(|line| line.to_ascii_lowercase().starts_with(&format!("{name}:")).then(|| line.split_once(':').map(|(_, value)| value.trim()).unwrap_or("")))
                .unwrap_or("")
        };
        let cookie = header_value("cookie");
        if path == "/redirect" {
            let header = "HTTP/1.1 302 Found\r\nLocation: http://example.com/redirected\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(header.as_bytes());
            return;
        }
        let (body, set_cookie) = match path {
            "/set/one" => ("one", Some("account=one; Path=/; HttpOnly")),
            "/set/two" => ("two", Some("account=two; Path=/; HttpOnly")),
            "/cookie" => (cookie, None),
            "/ua" => (header_value("user-agent"), None),
            "/link" => (
                r#"<body><a id="self" href="http://example.com/self">self</a>
                    <a id="popup" href="http://example.com/popup" target="_blank">popup</a>
                    <a id="signin" href="/signin" target="_blank">sign in</a>
                    <a id="done" href="/done" target="_blank" rel="opener">signed in</a></body>"#,
                None,
            ),
            "/probe" => ("<body>probe</body>", None),
            "/signin" => ("sign-in", None),
            "/done" => ("<script>window.close()</script>", None),
            "/frame" => ("<script>parent.postMessage('elsewhere', '*')</script>", None),
            _ => ("not found", None),
        };
        let content_type = if matches!(path, "/link" | "/probe" | "/done" | "/frame") { "text/html" } else { "text/plain" };
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n",
            body.len(),
            set_cookie.map(|cookie| format!("Set-Cookie: {cookie}\r\n")).unwrap_or_default()
        );
        let _ = stream.write_all(header.as_bytes());
        let _ = stream.write_all(body.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use futures::channel::mpsc::unbounded;
    use rune::{AppSpec, Cx, El, Env, Runtime, col, el};
    use snowkite_core::Part;
    use snowkite_core::net::link::{self, Link};

    use rune::OpenUrlError;

    use super::{
        Decision, Event, Heard, Key, PATIENCE, Page, Rules, Source, chrome_agent, frame_loads, handle_event, navigation, page, page_for, popup, retry, sign_out, sign_out_where,
        store_id,
    };
    use crate::{Place, Snowkite};

    #[test]
    fn only_claude_and_its_sign_in_pages_stay_inside() {
        let rules = Rules::production();
        for url in [
            "https://claude.ai/public/artifacts/one",
            "https://claude.ai/login?next=/public/artifacts/one#top",
            "https://accounts.google.com/signin/oauth",
            "https://accounts.youtube.com/signin",
            "https://appleid.apple.com/auth/authorize",
            "https://idmsa.apple.com/appleauth/auth",
        ] {
            assert!(rules.allows(url), "{url}");
        }
        for url in [
            "http://claude.ai/public/artifacts/one",
            "https://www.claude.ai/public/artifacts/one",
            "https://claude.ai.evil.example/public/artifacts/one",
            "https://claude.ai@evil.example/public/artifacts/one",
            "https://claude.ai:444/public/artifacts/one",
            "https://evil.example/public/artifacts/one",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "not a URL",
        ] {
            assert!(!rules.allows(url), "{url}");
        }
    }

    #[test]
    fn a_page_starts_on_claude_not_on_a_sign_in_host() {
        let rules = Rules::production();
        assert!(rules.starts_page("https://claude.ai/public/artifacts/one"));
        assert!(!rules.starts_page("https://accounts.google.com/signin/oauth"));
        assert!(!rules.starts_page("https://evil.example/"));
    }

    #[test]
    fn only_web_addresses_go_to_the_browser() {
        assert!(Rules::outside("https://evil.example/path"));
        assert!(Rules::outside("http://127.0.0.1:9/path"));
        assert!(!Rules::outside("file:///etc/passwd"));
        assert!(!Rules::outside("javascript:alert(1)"));
        assert!(!Rules::outside("not a URL"));
    }

    #[cfg(test)]
    #[test]
    fn local_pages_can_stand_in_for_claude_in_real_view_tests() {
        let rules = Rules::local();
        assert!(rules.starts_page("http://127.0.0.1:9123/public/artifacts/one"));
        assert!(rules.allows("http://localhost:9123/signin"));
        assert!(!rules.allows("http://evil.example/"));
    }

    #[test]
    fn each_account_has_its_own_stable_store() {
        assert_eq!(store_id("one@example.com"), store_id("one@example.com"));
        assert_ne!(store_id("one@example.com"), store_id("two@example.com"));
        assert_eq!(store_id(""), store_id("main"));
        assert_ne!(store_id(""), [0; 16]);
    }

    #[test]
    fn the_page_reads_as_chrome_without_a_snowkite_token() {
        let agent = chrome_agent();
        assert!(agent.contains("Chrome/"), "{agent}");
        assert!(!agent.contains("Snowkite"), "{agent}");
        assert!(!agent.contains("open-space"), "{agent}");
    }

    #[test]
    fn a_link_or_redirect_elsewhere_leaves_the_page_where_it_is() {
        let rules = Rules::production();
        assert!(matches!(navigation(&rules, "https://claude.ai/login"), Decision::Stay));
        assert_eq!(navigation(&rules, "https://evil.example/after-redirect"), Decision::Leave("https://evil.example/after-redirect".to_owned()));
        assert_eq!(navigation(&rules, "file:///etc/passwd"), Decision::Block);
    }

    #[test]
    fn a_frame_loads_from_the_web_or_from_its_page_only() {
        for url in
            ["https://www.claudeusercontent.com/one", "https://challenges.cloudflare.com/turnstile", "about:srcdoc", "about:blank", "blob:https://claude.ai/1", "data:text/html,x"]
        {
            assert!(frame_loads(url), "{url}");
        }
        for url in ["file:///etc/passwd", "mailto:one@example.com", "snowkite://open", "not a URL", ""] {
            assert!(!frame_loads(url), "{url}");
        }
    }

    #[test]
    fn only_the_page_opens_a_sign_in_popup() {
        let rules = Rules::production();
        assert!(matches!(popup(&rules, "https://accounts.google.com/signin", false), Decision::Open));
        assert_eq!(popup(&rules, "https://evil.example/", false), Decision::Leave("https://evil.example/".to_owned()));
        assert_eq!(popup(&rules, "file:///etc/passwd", false), Decision::Block);
        assert_eq!(popup(&rules, "https://accounts.google.com/signin", true), Decision::Leave("https://accounts.google.com/signin".to_owned()));
    }

    fn runtime(view: fn(&Snowkite, &mut Cx<Snowkite>) -> El) -> Runtime<Snowkite> {
        let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (_send, news) = unbounded();
        AppSpec::<Snowkite>::without_init("Claude pages", (800.0, 600.0), view)
            .with_state(Snowkite::new(outbox, news, None, None::<Part>))
            .headless_runtime((800.0, 600.0), Env { system_dark: true, scale: 1.0 })
    }

    /// The window as it runs: this place has its turn once a frame.
    fn polled(view: fn(&Snowkite, &mut Cx<Snowkite>) -> El) -> Runtime<Snowkite> {
        let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (_send, news) = unbounded();
        let mut spec = AppSpec::<Snowkite>::without_init("Claude pages", (800.0, 600.0), view);
        spec.poll = Some(<super::ClaudePages as Place>::poll);
        spec.with_state(Snowkite::new(outbox, news, None, None::<Part>)).headless_runtime((800.0, 600.0), Env { system_dark: true, scale: 1.0 })
    }

    fn frames(rt: &mut Runtime<Snowkite>, count: u32) {
        for one in 0..count {
            rt.frame(f64::from(one) / 60.0);
        }
    }

    fn valid(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        page(app, "one", "https://claude.ai/public/artifacts/one", cx).unwrap_or_else(|| el().key("fallback"))
    }

    fn external(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        page(app, "one", "https://evil.example/", cx).unwrap_or_else(|| el().key("fallback"))
    }

    fn file(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        page(app, "one", "file:///etc/passwd", cx).unwrap_or_else(|| el().key("fallback"))
    }

    #[test]
    fn a_valid_page_keeps_its_native_place() {
        let mut rt = runtime(valid);
        rt.frame(0.0);
        assert_eq!(rt.native_views().len(), 1);
        let first = rt.native_views()[0].view_id;
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.native_views()[0].view_id, first);
        assert_eq!(rt.state.claude_pages.pages.borrow().len(), 1);
    }

    #[test]
    fn an_external_page_goes_to_the_browser_but_a_file_does_not() {
        let mut rt = runtime(external);
        rt.frame(0.0);
        assert!(rt.native_views().is_empty());
        let leaving: Vec<String> = rt.state.claude_pages.leaving.borrow().iter().map(|(_, url)| url.clone()).collect();
        assert_eq!(leaving, ["https://evil.example/"]);

        let mut rt = runtime(file);
        rt.frame(0.0);
        assert!(rt.native_views().is_empty());
        assert!(rt.state.claude_pages.leaving.borrow().is_empty());
    }

    #[test]
    fn a_page_stays_through_frames_where_nothing_changes() {
        let mut rt = polled(valid);
        frames(&mut rt, 1);
        let first = rt.native_views()[0].view_id;
        frames(&mut rt, 8);
        assert_eq!(rt.native_views()[0].view_id, first);
        assert_eq!(rt.state.claude_pages.pages.borrow().len(), 1);
    }

    #[test]
    fn an_address_elsewhere_is_opened_once_however_often_it_is_drawn() {
        let mut rt = polled(external);
        let mut opened = 0;
        for one in 0..8 {
            rt.frame(f64::from(one) / 60.0);
            opened += rt.take_url_requests().len();
            rt.update(|_, _| {});
        }
        assert_eq!(opened, 1);
    }

    fn key(panel: &str) -> Key {
        Key { window: "main".to_owned(), panel: panel.to_owned(), account: "one".to_owned(), url: "https://claude.ai/public/artifacts/one".to_owned() }
    }

    fn two_panels(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        let url = "https://claude.ai/public/artifacts/one";
        col().w_full().grow(1.0).children(["a", "b"].map(|panel| page_for(app, panel, "one", url, cx).unwrap_or_else(|| el().key(format!("fallback-{panel}")))))
    }

    fn framed_two_panels(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        crate::frame(two_panels, app, cx)
    }

    /// Drawn only while connected: a panel that closes.
    fn closing(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        if app.connected { el() } else { valid(app, cx) }
    }

    fn framed_closing(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        crate::frame(closing, app, cx)
    }

    #[test]
    fn a_panel_that_closed_drops_its_page() {
        let mut rt = polled(framed_closing);
        frames(&mut rt, 3);
        rt.update(|app, _| app.connected = true);
        frames(&mut rt, 3);
        assert!(rt.state.claude_pages.pages.borrow().is_empty());
    }

    #[test]
    fn one_panel_s_trouble_is_not_said_by_another() {
        let mut rt = polled(framed_two_panels);
        frames(&mut rt, 2);
        rt.update(|app, _| {
            let pages = &app.claude_pages;
            let mut page = pages.pages.borrow_mut().remove(&key("a")).expect("the first panel's page");
            handle_event(pages, &mut page, Event { source: Source::Main, heard: Heard::PopupFailed("no popup".to_owned()) });
            pages.pages.borrow_mut().insert(key("a"), page);
        });
        assert_eq!(rt.state.claude_pages.problem_of(&key("a")).as_deref(), Some("no popup"));
        assert_eq!(rt.state.claude_pages.problem_of(&key("b")), None);
    }

    /// Lets a sign-out answer as the system would, or never.
    fn signing_out(rt: &mut Runtime<Snowkite>) -> std::sync::mpsc::Sender<Result<(), String>> {
        let (send, received) = std::sync::mpsc::channel();
        rt.update(|app, _| {
            app.claude_pages.signouts.borrow_mut().insert("one".to_owned(), (Instant::now(), received));
        });
        send
    }

    fn polled_once(rt: &mut Runtime<Snowkite>) {
        rt.update(|app, tx| {
            <super::ClaudePages as Place>::poll(app, 0.0, tx);
        });
    }

    fn assert_released(rt: &Runtime<Snowkite>) {
        let me = &rt.state.claude_pages;
        assert!(me.signouts.borrow().is_empty(), "the account is still held back");
        let said = me.problem_of(&key("a")).expect("said");
        assert!(said.starts_with("You may still be signed in to Claude"), "{said}");
        let other = Key { account: "two".to_owned(), ..key("a") };
        assert_eq!(me.problem_of(&other), None, "another account was told");
    }

    // only where a page is shown in the app is there something to sign out of
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    fn a_sign_out_that_fails_says_so_and_lets_the_page_back() {
        let mut rt = polled(framed_two_panels);
        let send = signing_out(&mut rt);
        send.send(Err("the folder is in use".to_owned())).unwrap();
        polled_once(&mut rt);
        assert_released(&rt);
        frames(&mut rt, 3);
        assert_eq!(rt.native_views().len(), 2);
        rt.update(|app, tx| sign_out(app, "one", tx));
        assert_eq!(rt.state.claude_pages.problem_of(&key("a")), None, "trying again drops the old words");
    }

    #[test]
    fn a_sign_out_that_stops_without_an_answer_says_so() {
        let mut rt = polled(framed_two_panels);
        drop(signing_out(&mut rt));
        polled_once(&mut rt);
        assert_released(&rt);
    }

    #[test]
    fn a_sign_out_that_never_answers_says_so() {
        let mut rt = polled(framed_two_panels);
        let _send = signing_out(&mut rt);
        polled_once(&mut rt);
        assert!(!rt.state.claude_pages.signouts.borrow().is_empty(), "too soon to give up");
        rt.update(|app, _| app.claude_pages.signouts.borrow_mut().get_mut("one").unwrap().0 = Instant::now() - PATIENCE * 2);
        polled_once(&mut rt);
        assert_released(&rt);
    }

    #[test]
    fn a_system_that_keeps_no_sign_in_does_not_claim_a_sign_out() {
        let mut rt = polled(framed_two_panels);
        frames(&mut rt, 2);
        rt.update(|app, _| sign_out_where(app, "one", false));
        let me = &rt.state.claude_pages;
        assert!(me.signouts.borrow().is_empty());
        assert_eq!(me.pages.borrow().len(), 2, "nothing closed, so no page goes to the browser again");
        assert!(me.problem_of(&key("a")).expect("said").contains("in your browser"));
    }

    /// The sign-ins the Electron app kept are still in its folder: signing out of an account takes its own away.
    #[test]
    fn signing_out_also_removes_what_the_electron_app_kept_of_that_account() {
        let old = std::env::temp_dir().join(format!("snowkite-old-partitions-{}", std::process::id()));
        let kept = |name: &str| old.join("Partitions").join(name);
        for name in ["claude-one_example_com", "claude-main", "other"] {
            std::fs::create_dir_all(kept(name).join("Network")).expect("made");
            std::fs::write(kept(name).join("Network/Cookies"), b"made up").expect("written");
        }
        let mut rt = polled(framed_two_panels);
        frames(&mut rt, 2);
        rt.update(|app, _| app.claude_pages.old = Some(old.clone()));
        // whatever this system can clear of its own
        rt.update(|app, _| sign_out_where(app, "persist:claude-one_example_com", false));
        assert!(!kept("claude-one_example_com").exists());
        assert!(kept("claude-main").exists() && kept("other").exists());
        for unsafe_name in ["persist:claude-..", "persist:claude-/../other", "persist:other", "other"] {
            rt.update(|app, _| sign_out_where(app, unsafe_name, false));
        }
        assert!(kept("claude-main").exists() && kept("other").exists() && old.exists());
        std::fs::remove_dir_all(&old).expect("cleared");
    }

    #[test]
    fn a_browser_that_does_not_open_is_said_and_can_be_tried_again() {
        let mut rt = polled(framed_two_panels);
        frames(&mut rt, 2);
        rt.update(|app, _| app.claude_pages.opened(&key("a"), Err(OpenUrlError::Failed("no browser".to_owned()))));
        let said = rt.state.claude_pages.problem_of(&key("a")).expect("said");
        assert!(said.contains("no browser"), "{said}");
        assert_eq!(rt.state.claude_pages.problem_of(&key("b")), None);
        rt.update(|app, _| {
            let mut pages = app.claude_pages.pages.borrow_mut();
            let page = pages.get_mut(&key("a")).expect("kept");
            (page.failed, page.reported) = (true, true);
        });
        rt.update(|app, tx| retry(app, "a", "one", &key("a").url, tx));
        assert_eq!(rt.state.claude_pages.problem_of(&key("a")), None);
        frames(&mut rt, 2);
        assert!(!rt.state.claude_pages.pages.borrow()[&key("a")].failed, "the page is tried again");
    }

    #[test]
    fn an_unfinished_sign_out_does_not_hide_a_browser_that_does_not_open() {
        let mut rt = polled(framed_two_panels);
        frames(&mut rt, 2);
        rt.update(|app, _| {
            sign_out_where(app, "one", false);
            app.claude_pages.opened(&key("a"), Err(OpenUrlError::Failed("no browser".to_owned())));
        });
        let said = rt.state.claude_pages.problem_of(&key("a")).expect("said");
        assert!(said.contains("no browser"), "{said}");
        assert!(said.contains("You may still be signed in"), "{said}");
    }

    #[test]
    fn a_link_the_browser_refuses_is_said_on_its_page() {
        let mut rt = polled(framed_two_panels);
        frames(&mut rt, 2);
        let long = format!("https://example.com/{}", "a".repeat(9000));
        rt.update(|app, _| {
            let pages = &app.claude_pages;
            let mut page = pages.pages.borrow_mut().remove(&key("a")).expect("the first panel's page");
            handle_event(pages, &mut page, Event { source: Source::Main, heard: Heard::Left(long) });
            pages.pages.borrow_mut().insert(key("a"), page);
        });
        polled_once(&mut rt);
        assert!(rt.state.claude_pages.problem_of(&key("a")).is_some(), "a refused link said nothing");
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    #[test]
    fn sign_out_on_this_system_sends_the_person_to_the_browser() {
        let mut rt = polled(framed_two_panels);
        frames(&mut rt, 2);
        rt.update(|app, tx| sign_out(app, "one", tx));
        assert!(rt.state.claude_pages.signouts.borrow().is_empty());
        assert!(rt.state.claude_pages.problem_of(&key("a")).expect("said").contains("in your browser"));
    }

    #[test]
    fn two_panels_can_show_the_same_account_and_url() {
        fn two(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
            col()
                .child(page_for(app, "session-a", "one", "https://claude.ai/public/artifacts/one", cx).unwrap())
                .child(page_for(app, "session-b", "one", "https://claude.ai/public/artifacts/one", cx).unwrap())
        }
        let mut rt = runtime(two);
        rt.frame(0.0);
        assert_eq!(rt.native_views().len(), 2);
        assert_eq!(rt.state.claude_pages.pages.borrow().len(), 2);
    }

    #[test]
    fn popup_events_do_not_finish_or_stop_the_main_page() {
        let key = Key { window: "main".to_owned(), panel: "main".to_owned(), account: "one".to_owned(), url: "https://claude.ai/".to_owned() };
        let mut page = Page::new(key);
        page.opened = Some(Instant::now());
        let pages = super::ClaudePages::default();
        for heard in [Heard::Loaded("https://claude.ai/signin".to_owned()), Heard::Stopped] {
            handle_event(&pages, &mut page, Event { source: Source::Popup, heard });
            assert!(!page.loaded, "a popup finished the main page");
            assert!(!page.failed, "a popup stopped the main page");
        }
        handle_event(&pages, &mut page, Event { source: Source::Main, heard: Heard::Loaded("https://claude.ai/".to_owned()) });
        assert!(page.loaded);
    }

    #[test]
    fn a_page_that_never_loads_falls_back() {
        let key = Key { window: "main".to_owned(), panel: "main".to_owned(), account: "one".to_owned(), url: "https://claude.ai/".to_owned() };
        let mut page = Page::new(key);
        let start = Instant::now();
        page.opened = Some(start);
        assert!(!page.stuck(start + PATIENCE / 2));
        assert!(page.stuck(start + PATIENCE * 2));
        page.loaded = true;
        assert!(!page.stuck(start + PATIENCE * 2));
    }

    // only where a page is shown in the app is there something to sign out of
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    fn sign_out_waits_before_the_page_can_return() {
        let mut rt = runtime(valid);
        rt.frame(0.0);
        assert_eq!(rt.native_views().len(), 1);
        rt.update(|app, tx| sign_out(app, "one", tx));
        assert!(rt.state.claude_pages.pages.borrow().is_empty());
        assert!(rt.state.claude_pages.signouts.borrow().contains_key("one"));
        rt.frame(1.0 / 60.0);
        assert!(rt.native_views().is_empty());
        assert!(rt.accessibility_json().to_string().contains("Signing out"));
    }
}
