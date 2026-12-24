//! claude.ai pages inside the app, in the system's web view.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use rune::{Cx, El, NativeView, PresentedOutcome, Tx, el, text};

use crate::{Atrium, MAIN, Place};

const PATIENCE: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Key {
    window: String,
    panel: String,
    account: String,
    url: String,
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
        }
    }

    fn stuck(&self, now: Instant) -> bool {
        !self.loaded && !self.failed && self.opened.is_some_and(|opened| now.duration_since(opened) > PATIENCE)
    }
}

type Signout = (String, Receiver<(String, Result<(), String>)>);

#[derive(Default)]
pub struct ClaudePages {
    pages: RefCell<HashMap<Key, Page>>,
    generations: RefCell<HashMap<String, u64>>,
    signing_out: RefCell<HashSet<String>>,
    signouts: RefCell<Vec<Signout>>,
    leaving: RefCell<Vec<String>>,
    problem: RefCell<Option<String>>,
}

impl ClaudePages {
    fn leave(&self, url: &str) {
        if Rules::outside(url) {
            let mut leaving = self.leaving.borrow_mut();
            if !leaving.iter().any(|left| left == url) {
                leaving.push(url.to_owned());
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

impl Place for ClaudePages {
    fn poll(app: &mut Atrium, _: f64, tx: &mut Tx) -> bool {
        let window = tx.window_key().unwrap_or(MAIN).to_owned();
        let previous = {
            let mut generations = app.claude_pages.generations.borrow_mut();
            let generation = generations.entry(window.clone()).or_default();
            let previous = *generation;
            *generation += 1;
            previous
        };
        app.claude_pages.pages.borrow_mut().retain(|key, page| key.window != window || page.seen >= previous);

        let mut changed = false;
        let waker = app.waker.clone();
        let me = &mut app.claude_pages;
        let mut pages = me.pages.borrow_mut();
        for page in pages.values_mut().filter(|page| page.key.window == window) {
            if page.web.is_none() && !page.failed && page.slot.in_window() {
                match system::Web::open(&page.slot, &page.account, &page.url, waker.clone(), Rules::production()) {
                    Ok(web) => {
                        page.web = Some(web);
                        page.awaited = false;
                        page.opened = Some(Instant::now());
                        page.loaded = false;
                        me.problem.replace(None);
                        if let Some(wake) = waker.clone() {
                            std::thread::spawn(move || {
                                std::thread::sleep(PATIENCE + Duration::from_secs(1));
                                wake();
                            });
                        }
                    }
                    Err(error) => {
                        page.failed = true;
                        me.problem.replace(Some(format!("The Claude page could not be shown here: {error}")));
                    }
                }
                changed = true;
            }

            let heard: Vec<Heard> = page.web.as_ref().map(|web| std::iter::from_fn(|| web.heard()).collect()).unwrap_or_default();
            for one in heard {
                match one {
                    Heard::Loaded(_) => page.loaded = true,
                    Heard::Left(url) => me.leave(&url),
                    Heard::PopupOpened(_) => {}
                    Heard::PopupFailed(error) => {
                        me.problem.replace(Some(error));
                        changed = true;
                    }
                    Heard::Stopped => {
                        page.failed = true;
                        page.web = None;
                        me.problem.replace(Some("The Claude page stopped. It will open in your browser.".to_owned()));
                        changed = true;
                    }
                }
            }

            if page.web.is_some() && page.stuck(Instant::now()) {
                page.failed = true;
                page.web = None;
                me.problem.replace(Some("The Claude page did not load. It will open in your browser.".to_owned()));
                changed = true;
            }

            if page.web.is_none() && !page.failed && !page.awaited {
                page.awaited = true;
                let key = page.key.clone();
                let wake = waker.clone();
                tx.after_presented(move |app: &mut Atrium, outcome, _| {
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

        let mut signouts = me.signouts.borrow_mut();
        let mut index = 0;
        while index < signouts.len() {
            match signouts[index].1.try_recv() {
                Ok((account, result)) => {
                    signouts.remove(index);
                    match result {
                        Ok(()) => {
                            me.signing_out.borrow_mut().remove(&account);
                            me.problem.replace(None);
                        }
                        Err(error) => {
                            me.problem.replace(Some(format!("The Claude sign-out could not finish: {error}")));
                        }
                    }
                    changed = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => index += 1,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    signouts.remove(index);
                    changed = true;
                }
            }
        }
        drop(signouts);

        let leaving: Vec<String> = me.leaving.borrow_mut().drain(..).collect();
        for url in &leaving {
            drop(tx.open_url(url));
        }
        changed | !leaving.is_empty()
    }
}

/// The page, signed in as `account`; None where it cannot be shown, and it opens in the browser.
pub fn page(app: &Atrium, account: &str, url: &str, cx: &mut Cx<Atrium>) -> Option<El> {
    page_for(app, "main", account, url, cx)
}

/// The page in the panel named by a stable id, so two sessions can show the same account and address.
pub fn page_for(app: &Atrium, panel: &str, account: &str, url: &str, cx: &mut Cx<Atrium>) -> Option<El> {
    let rules = Rules::production();
    if !rules.starts_page(url) {
        app.claude_pages.leave(url);
        return None;
    }
    if app.claude_pages.signing_out.borrow().contains(account) {
        let words = app.claude_pages.problem.borrow().clone().unwrap_or_else(|| "Signing out…".to_owned());
        return Some(status(&words));
    }

    let window = cx.window_key().unwrap_or(MAIN).to_owned();
    let generation = app.claude_pages.generations.borrow().get(&window).copied().unwrap_or(0);
    let key = Key { window, panel: panel.to_owned(), account: account.to_owned(), url: url.to_owned() };
    let mut pages = app.claude_pages.pages.borrow_mut();
    let page = pages.entry(key.clone()).or_insert_with(|| Page::new(key.clone()));
    page.seen = generation;
    if page.failed {
        if !page.reported {
            page.reported = true;
            app.claude_pages.leave(url);
        }
        return None;
    }
    let slot = page.slot.clone();
    drop(pages);

    let layout_key = key.clone();
    Some(el().key(format!("claude-page-{key:?}")).w_full().grow(1.0).min_h(0.0).native_view(&slot).on_layout_tx(move |app: &mut Atrium, [_, _, width, height], tx| {
        let pixels = |points: f32| (points * tx.scale()).round() as u32;
        app.claude_pages.resize(&layout_key, (pixels(width).max(1), pixels(height).max(1)));
    }))
}

/// Why the last page or sign-out could not finish, for the panel around the page.
pub fn problem(app: &Atrium) -> Option<String> {
    app.claude_pages.problem.borrow().clone()
}

pub fn sign_out(app: &mut Atrium, account: &str, _: &mut Tx) {
    let account = account.to_owned();
    app.claude_pages.pages.borrow_mut().retain(|_, page| page.account != account);
    app.claude_pages.signing_out.borrow_mut().insert(account.clone());
    app.claude_pages.problem.replace(Some("Signing out…".to_owned()));
    let (send, received) = channel();
    app.claude_pages.signouts.borrow_mut().push((account.clone(), received));
    let waker = app.waker.clone();
    let said = account.clone();
    system::clear_store(&account, move |result| {
        if send.send((said, result)).is_ok()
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
    let hash = Sha256::digest(format!("atrium-claude-page\0{account}").as_bytes());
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

fn leave(url: &str) -> Decision {
    if Rules::outside(url) { Decision::Leave(url.to_owned()) } else { Decision::Block }
}

#[derive(Debug, PartialEq, Eq)]
enum Heard {
    Loaded(String),
    Left(String),
    PopupOpened(String),
    PopupFailed(String),
    Stopped,
}

#[cfg(all(target_os = "macos", debug_assertions))]
#[doc(hidden)]
pub fn proof_main() -> Result<(), String> {
    proof::run()
}

#[cfg(target_os = "macos")]
mod system {
    use std::cell::RefCell;
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::sync::mpsc::{Receiver, Sender, channel};

    use objc2::rc::Retained;
    use objc2::{ClassType, MainThreadMarker};
    use objc2_app_kit::{NSBackingStoreType, NSView, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSDate, NSPoint, NSProcessInfo, NSRect, NSSize, NSUUID};
    use objc2_web_kit::{WKWebView, WKWebsiteDataStore};
    use rune::Waker;
    use wry::raw_window_handle::{AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
    use wry::{WebViewBuilder, WebViewBuilderExtDarwin, WebViewBuilderExtMacos, WebViewExtMacOS};

    use super::{Decision, Heard, Rules, chrome_agent, navigation, popup, store_id};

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

    struct Popup {
        view: wry::WebView,
        window: Retained<NSWindow>,
    }

    impl Drop for Popup {
        fn drop(&mut self) {
            // SAFETY: called on the main thread, on a live web view
            unsafe { self.view.webview().stopLoading() };
            let _ = self.view.set_visible(false);
            self.window.orderOut(None);
            self.window.close();
        }
    }

    pub(super) struct Web {
        view: wry::WebView,
        heard: Receiver<Heard>,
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
            let popups = Rc::new(RefCell::new(Vec::new()));
            let view =
                builder(account, rules, send, waker, false, popups.clone()).with_data_store_identifier(expected).build_as_child(holder).map_err(|error| error.to_string())?;
            if !store_matches(&view, expected) {
                return Err("the system web view did not use the account's persistent store".to_owned());
            }
            view.load_url(url).map_err(|error| error.to_string())?;
            Ok(Self { view, heard, popups })
        }

        pub(super) fn heard(&self) -> Option<Heard> {
            self.heard.try_recv().ok()
        }

        pub(super) fn view(&self) -> &wry::WebView {
            &self.view
        }

        pub(super) fn resize(&self, _: (u32, u32)) {}

        #[cfg(debug_assertions)]
        pub(super) fn popup_count(&self) -> usize {
            self.popups.borrow().len()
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

    fn builder<'a>(account: &str, rules: Rules, events: Sender<Heard>, waker: Option<Waker>, from_popup: bool, popups: Rc<RefCell<Vec<Popup>>>) -> WebViewBuilder<'a> {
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
        events: Sender<Heard>,
        waker: Option<Waker>,
        popups: Rc<RefCell<Vec<Popup>>>,
    ) -> wry::NewWindowResponse {
        let show = !rules.local;
        let built = (|| {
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
            let view = builder(account, rules.clone(), events.clone(), waker.clone(), true, Rc::new(RefCell::new(Vec::new())))
                .with_webview_configuration(configuration)
                .with_visible(false)
                .build(&host)
                .map_err(|error| error.to_string())?;
            if !store_matches(&view, store_id(account)) {
                return Err("the popup did not use the account's persistent store".to_owned());
            }
            Ok((view, window))
        })();
        match built {
            Ok((view, window)) => {
                let raw: Retained<WKWebView> = view.webview().as_super().into();
                let popup = Popup { view, window };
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

    fn emit(events: &Sender<Heard>, waker: &Option<Waker>, heard: Heard) {
        if events.send(heard).is_ok()
            && let Some(wake) = waker
        {
            wake();
        }
    }
}

#[cfg(target_os = "windows")]
mod system {
    use std::path::PathBuf;
    use std::sync::mpsc::{Receiver, Sender, channel};

    use rune::Waker;
    use wry::raw_window_handle::HasWindowHandle;
    use wry::{WebViewBuilder, WebViewExtWindows};

    use super::{Decision, Heard, Rules, chrome_agent, navigation, popup, store_id};

    pub(super) struct Web {
        view: wry::WebView,
        _context: wry::WebContext,
        heard: Receiver<Heard>,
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
            let view = builder(&mut context, rules, send.clone(), waker.clone()).build_as_child(holder).map_err(|error| error.to_string())?;
            watch(&view, send, waker).map_err(|error| error.to_string())?;
            view.load_url(url).map_err(|error| error.to_string())?;
            Ok(Self { view, _context: context, heard })
        }

        pub(super) fn heard(&self) -> Option<Heard> {
            self.heard.try_recv().ok()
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
        let root = if let Some(folder) = std::env::var_os("ATRIUM_DATA") {
            PathBuf::from(folder)
        } else if let Some(folder) = std::env::var_os("LOCALAPPDATA") {
            PathBuf::from(folder).join("Atrium")
        } else {
            return Err("Windows gave no folder for the Claude sign-in".to_owned());
        };
        let name = store_id(account).iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        Ok(root.join("ClaudePages").join(name))
    }

    fn builder<'a>(context: &'a mut wry::WebContext, rules: Rules, events: Sender<Heard>, waker: Option<Waker>) -> WebViewBuilder<'a> {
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

    fn watch(view: &wry::WebView, events: Sender<Heard>, waker: Option<Waker>) -> wry::Result<()> {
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

    fn emit(events: &Sender<Heard>, waker: &Option<Waker>, heard: Heard) {
        if events.send(heard).is_ok()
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

    use super::{Heard, Rules};

    pub(super) struct Web;

    impl Web {
        pub(super) fn open<W: HasWindowHandle>(_: &W, _: &str, _: &str, _: Option<Waker>, _: Rules) -> Result<Self, String> {
            Err("this system opens Claude pages in the browser".to_owned())
        }

        pub(super) fn heard(&self) -> Option<Heard> {
            None
        }

        pub(super) fn resize(&self, _: (u32, u32)) {}
    }

    pub(super) fn clear_store(_: &str, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        done(Ok(()));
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
        let account = std::env::var("ATRIUM_CLAUDE_ACCOUNT").unwrap_or_else(|_| "manual".to_owned());
        let url = std::env::var("ATRIUM_CLAUDE_URL").unwrap_or_else(|_| "https://claude.ai/".to_owned());
        let window = Hidden::new(mtm)?;
        let web = Web::open(&window.host, &account, &url, None, Rules::production())?;
        window.window.makeKeyAndOrderFront(None);
        println!("Try Google and Apple sign-in. External links open in your browser. Close the window to quit.");
        loop {
            turn(mtm);
            while let Some(heard) = web.heard() {
                match heard {
                    Heard::Loaded(_) => {}
                    Heard::Left(url) => open_outside(&url),
                    Heard::PopupOpened(_) => println!("sign-in popup opened"),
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
            assert!(!agent.contains("Atrium"), "{agent}");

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
            assert_eq!(probe["openSpace"], "undefined", "the page received Atrium's bridge: {probe}");
            assert!(!probe["scripts"].to_string().contains("open-space"), "an Atrium script was injected: {probe}");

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

            if std::env::var_os("ATRIUM_CLAUDE_POPUP_PROOF").is_some() {
                second.view().load_url(&server.url("/link")).map_err(|error| error.to_string())?;
                loaded(mtm, &second, &server.url("/link"))?;
                evaluate(mtm, &second, "document.getElementById('signin').click(); 'clicked'")?;
                assert_eq!(next_event(mtm, &second)?, Heard::PopupOpened(server.url("/signin")));
                assert_eq!(second.popup_count(), 1);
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
            if let Some(heard) = web.heard() {
                return Ok(heard);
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
                    <a id="signin" href="/signin" target="_blank">sign in</a></body>"#,
                None,
            ),
            "/probe" => ("<body>probe</body>", None),
            "/signin" => ("sign-in", None),
            _ => ("not found", None),
        };
        let content_type = if matches!(path, "/link" | "/probe") { "text/html" } else { "text/plain" };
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

    use atrium_core::Part;
    use atrium_core::net::link::{self, Link};
    use futures::channel::mpsc::unbounded;
    use rune::{AppSpec, Cx, El, Env, Runtime, col, el};

    use super::{Decision, Key, PATIENCE, Page, Rules, chrome_agent, navigation, page, page_for, popup, sign_out, store_id};
    use crate::Atrium;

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
    fn the_page_reads_as_chrome_without_an_atrium_token() {
        let agent = chrome_agent();
        assert!(agent.contains("Chrome/"), "{agent}");
        assert!(!agent.contains("Atrium"), "{agent}");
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
    fn only_the_page_opens_a_sign_in_popup() {
        let rules = Rules::production();
        assert!(matches!(popup(&rules, "https://accounts.google.com/signin", false), Decision::Open));
        assert_eq!(popup(&rules, "https://evil.example/", false), Decision::Leave("https://evil.example/".to_owned()));
        assert_eq!(popup(&rules, "file:///etc/passwd", false), Decision::Block);
        assert_eq!(popup(&rules, "https://accounts.google.com/signin", true), Decision::Leave("https://accounts.google.com/signin".to_owned()));
    }

    fn runtime(view: fn(&Atrium, &mut Cx<Atrium>) -> El) -> Runtime<Atrium> {
        let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (_send, news) = unbounded();
        AppSpec::<Atrium>::without_init("Claude pages", (800.0, 600.0), view)
            .with_state(Atrium::new(outbox, news, None, None::<Part>))
            .headless_runtime((800.0, 600.0), Env { system_dark: true, scale: 1.0 })
    }

    fn valid(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        page(app, "one", "https://claude.ai/public/artifacts/one", cx).unwrap_or_else(|| el().key("fallback"))
    }

    fn external(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        page(app, "one", "https://evil.example/", cx).unwrap_or_else(|| el().key("fallback"))
    }

    fn file(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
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
        assert_eq!(rt.state.claude_pages.leaving.borrow().as_slice(), ["https://evil.example/"]);

        let mut rt = runtime(file);
        rt.frame(0.0);
        assert!(rt.native_views().is_empty());
        assert!(rt.state.claude_pages.leaving.borrow().is_empty());
    }

    #[test]
    fn two_panels_can_show_the_same_account_and_url() {
        fn two(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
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

    #[test]
    fn sign_out_waits_before_the_page_can_return() {
        let mut rt = runtime(valid);
        rt.frame(0.0);
        assert_eq!(rt.native_views().len(), 1);
        rt.update(|app, tx| sign_out(app, "one", tx));
        assert!(rt.state.claude_pages.pages.borrow().is_empty());
        assert!(rt.state.claude_pages.signing_out.borrow().contains("one"));
        rt.frame(1.0 / 60.0);
        assert!(rt.native_views().is_empty());
        assert!(rt.accessibility_json().to_string().contains("Signing out"));
    }
}
