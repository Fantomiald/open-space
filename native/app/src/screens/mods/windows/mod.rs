//! The panel of the first mod: its page in a web view (wry) held by Rune's `native_view`, and a menu of the app drawn
//! above it. What the window answers to the mod kit is in `atrium_core::state::workspace::modview`.

use std::cell::Cell;
use std::time::{Duration, Instant};

use atrium_core::protocol::Session;
use atrium_core::state::workspace::modview::{Ask, answer, asked, sessions_data, theme};
use atrium_core::state::{Change, State, store};
use rune::tok::{self, type_};
use rune::{Cx, El, NativeView, PresentedOutcome, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Placement, Popover};
use serde_json::Value;

use crate::desktop::webview::{self, Heard};
use crate::{Atrium, Place};

/// how long a page has to load before the panel says it is not coming
const PATIENCE: Duration = Duration::from_secs(10);
/// what the page tells of a mouse button going down in it (`webview::PRESS`)
const PRESSED: &str = r#"{"openSpace":"pressed"}"#;

#[derive(Default)]
pub struct ModWindows {
    page: Option<Page>,
    menu: bool,
    hidden: bool,
    /// why there is no page, when there is a mod
    trouble: Option<String>,
    /// the theme the window was last drawn in: what the page is told
    dark: Cell<bool>,
    /// the page's place in the pixels of the screen; kept from page to page, as layout tells only of changes
    size: (u32, u32),
    #[cfg(all(target_os = "macos", debug_assertions))]
    proof: Option<proof::Proof>,
}

#[derive(Default)]
struct Page {
    name: String,
    /// what was loaded: the page is made again when either changes
    url: String,
    version: u64,
    // before the slot, which holds it
    web: Option<web::Web>,
    slot: NativeView,
    /// the kit asked for the theme
    ready: bool,
    /// the theme it was told
    told: Option<bool>,
    watching: bool,
    /// the sessions changed since it was told
    stale: bool,
    /// the height its content needs, once the kit said it
    fit: Option<f32>,
    /// when the web view was made
    opened: Option<Instant>,
    loaded: bool,
    /// the panel was drawn again to say it is late
    late: bool,
    /// asked to be told when its holder is on screen
    awaited: bool,
}

impl Page {
    fn hear(&mut self, message: &str) {
        match asked(message) {
            Some(Ask::Ready) => {
                self.ready = true;
                self.told = None;
            }
            Some(Ask::Size(height)) => self.fit = Some(height),
            Some(Ask::Watch(watching)) => {
                self.watching = watching;
                self.stale = watching;
            }
            None => {}
        }
    }

    /// The frame asked about is done: true when the web view can now be made. A frame that was dropped (the window was
    /// hidden) is asked for again; a holder that a drawn frame left out is not, or frames would follow each other.
    fn presented(&mut self, on_screen: bool, in_window: bool) -> bool {
        if !on_screen {
            self.awaited = false;
        }
        on_screen && in_window
    }

    fn sessions_changed(&mut self) {
        self.stale = true;
    }

    /// The web view was made long ago and no page came: nothing else would ever say so.
    fn stuck(&self, now: Instant) -> bool {
        !self.loaded && self.opened.is_some_and(|at| now.duration_since(at) > PATIENCE)
    }

    /// What the page is owed, once each. A hidden page is told its sessions when it is shown again.
    // ponytail: the whole list at each frame that brought news, as the page does; send at most every so often if it shows
    fn due(&mut self, dark: bool, shown: bool, sessions: &[Session]) -> Vec<Value> {
        let mut due = Vec::new();
        if self.ready && self.told != Some(dark) {
            self.told = Some(dark);
            due.push(theme(dark));
        }
        if shown && self.watching && std::mem::take(&mut self.stale) {
            due.push(sessions_data(sessions));
        }
        due
    }
}

impl ModWindows {
    /// Only macOS has a web view that follows its holder by itself: the others are told.
    fn sized(&mut self, size: (u32, u32)) {
        self.size = size;
        if let Some(web) = self.page.as_ref().and_then(|page| page.web.as_ref()) {
            web.resize(size);
        }
    }

    /// The web view needs its holder in the window, and Rune puts it there once the frame is drawn, after its `poll`,
    /// waking nobody: asks to be told when that frame is on screen.
    fn await_holder(&mut self, tx: &mut Tx) {
        let Some(page) = &mut self.page else { return };
        if self.hidden || self.trouble.is_some() || page.web.is_some() || page.awaited {
            return;
        }
        page.awaited = true;
        tx.after_presented(|app: &mut Atrium, outcome, _| {
            let Some(page) = &mut app.mod_windows.page else { return };
            if page.presented(outcome != PresentedOutcome::Discarded, page.slot.in_window())
                && let Some(wake) = &app.waker
            {
                wake();
            }
        });
    }

    fn said(&mut self, message: &str) {
        if message == PRESSED {
            self.menu = false;
        } else if let Some(page) = &mut self.page {
            page.hear(message);
        }
    }

    /// Holds the page of the first mod, made again when it is not the one held or `again` is asked.
    fn follow(&mut self, state: &State, again: bool) {
        let first = state.mods().first();
        if !again && first.map(|first| (&*first.url, first.version)) == self.page.as_ref().map(|page| (&page.url, page.version)) {
            return;
        }
        // a menu left open would open again over the next page
        self.menu = false;
        self.trouble = first.and_then(|_| webview::why_not());
        self.page = first.map(|first| Page { name: first.name.clone(), url: first.url.0.clone(), version: first.version, ..Page::default() });
    }
}

/// The window of one mod.
pub fn window(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The button of the mods, in the header.
pub fn button(_: &Atrium, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The settings of one mod.
pub fn settings(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The menu of what can be done with one mod.
pub fn actions(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

impl Place for ModWindows {
    fn view(app: &Atrium, _: &mut Cx<Atrium>) -> El {
        let me = &app.mod_windows;
        let dark = !app.look.theme.light;
        // the page is told from `poll`, which ran before this frame
        if me.dark.replace(dark) != dark
            && let Some(wake) = &app.waker
        {
            wake();
        }
        let t = tok::theme(dark);
        let line = |words: &str| {
            let words = words.to_owned();
            col().key("mod-line").w_full().role("status").label(words.clone()).padding(12.0).child(text(words).font(type_::BODY).color(t.text_secondary).wrap())
        };
        let kit = Kit::neutral(dark);
        let mut overlays = Vec::new();
        let mut header = row().w_full().px(12.0).py(6.0).gap(8.0).items_center();
        let body = match &me.page {
            None => line("No mod"),
            Some(page) => {
                let item = |key: &str, words: &str| Button::new(words).variant(ButtonVariant::Ghost).build(&kit).key(key).role("menuitem").w_full();
                let items = col()
                    .role("menu")
                    .label("Mod menu")
                    .gap(2.0)
                    .child(item("mod-reload", "Reload the mod").on_press(|app: &mut Atrium, tx: &mut Tx| {
                        app.mod_windows.menu = false;
                        app.mod_windows.follow(&app.state, true);
                        app.mod_windows.await_holder(tx);
                    }))
                    .child(item("mod-hide", if me.hidden { "Show the mod" } else { "Hide the mod" }).on_press(|app: &mut Atrium, tx: &mut Tx| {
                        app.mod_windows.menu = false;
                        app.mod_windows.hidden = !app.mod_windows.hidden;
                        // a page hidden before it was made may have asked about a frame that did not hold it
                        if let Some(page) = &mut app.mod_windows.page {
                            page.awaited = false;
                        }
                        app.mod_windows.await_holder(tx);
                    }));
                let button = Button::new("Menu").build(&kit).on_press(|app: &mut Atrium, _: &mut Tx| app.mod_windows.menu = !app.mod_windows.menu);
                // no scrim and no focus trap: a modal would hide the whole page instead of cutting the menu out of it
                let menu = Popover::new("mod-menu")
                    .trigger(button)
                    .open(me.menu)
                    .placement(Placement::BottomEnd)
                    .padding(4.0)
                    .non_blocking_dismiss(true)
                    .close_on_escape(true)
                    .on_close(|app: &mut Atrium| app.mod_windows.menu = false)
                    .child(items)
                    .build(&kit, &mut overlays);
                header = header.child(col().grow(1.0).min_w(0.0).child(text(page.name.clone()).font(type_::LABEL).color(t.text_secondary))).child(menu);
                match (&me.trouble, me.hidden) {
                    (Some(trouble), _) => line(trouble),
                    (None, true) => line("The mod is hidden"),
                    (None, false) => {
                        let late = (page.opened.is_some() && page.stuck(Instant::now())).then(|| line("The mod is not loading. Reload it from the menu."));
                        let slot = el().key("mod-page").w_full().grow(1.0).min_h(0.0).native_view(&page.slot).on_layout_tx(|app: &mut Atrium, [_, _, width, height], tx| {
                            let pixels = |points: f32| (points * tx.scale()).round() as u32;
                            app.mod_windows.sized((pixels(width), pixels(height)));
                        });
                        // as tall as its content, no taller than the panel
                        let slot = match page.fit {
                            Some(fit) => slot.max_h(fit),
                            None => slot,
                        };
                        match late {
                            Some(late) => col().w_full().grow(1.0).min_h(0.0).child(late).child(slot),
                            None => slot,
                        }
                    }
                }
            }
        };
        let panel = col().key("mod").role("region").label("Mod").w_full().h_full().child(header).child(body);
        rune_kit::root(panel, overlays)
    }

    fn changed(app: &mut Atrium, change: &Change, _: &mut Tx) {
        match change {
            Change::Store(store::Change::Mods) => app.mod_windows.follow(&app.state, false),
            Change::Store(store::Change::Sessions | store::Change::Session(_)) => {
                if let Some(page) = &mut app.mod_windows.page {
                    page.sessions_changed();
                }
            }
            _ => {}
        }
    }

    fn poll(app: &mut Atrium, _: f64, tx: &mut Tx) -> bool {
        // the page lives in the main window
        if tx.window_key().is_some_and(|key| key != crate::MAIN) {
            return false;
        }
        #[cfg(all(target_os = "macos", debug_assertions))]
        let driven = proof::step(app);
        #[cfg(not(all(target_os = "macos", debug_assertions)))]
        let driven = false;
        let me = &mut app.mod_windows;
        let Some(page) = &mut me.page else { return driven };
        let mut changed = driven;
        if page.web.is_none() && me.trouble.is_none() && page.slot.in_window() {
            match web::Web::open(&page.slot, &page.url, me.size, app.waker.clone()) {
                Ok(web) => {
                    // a frame once patience ran out, to say that no page came
                    if let Some(wake) = app.waker.clone() {
                        std::thread::spawn(move || {
                            std::thread::sleep(PATIENCE + Duration::from_secs(1));
                            wake();
                        });
                    }
                    page.web = Some(web);
                    page.opened = Some(Instant::now());
                }
                Err(error) => me.trouble = Some(format!("The mod could not be shown: {error}")),
            }
            changed = true;
        }
        while let Some(heard) = me.page.as_ref().and_then(|page| page.web.as_ref()).and_then(web::Web::heard) {
            match heard {
                Heard::Said(message) => me.said(&message),
                Heard::Loaded => {
                    if let Some(page) = &mut me.page {
                        page.loaded = true;
                    }
                }
                // a page that asks for a bad address is not worth a word
                Heard::Left(url) => drop(tx.open_url(&url)),
                Heard::Stopped => me.trouble = Some("The mod stopped. Reload it from the menu.".to_owned()),
            }
            changed = true;
        }
        me.await_holder(tx);
        let Some(page) = &mut me.page else { return changed };
        // the frame asked once patience ran out: nothing else changed, and the line must be drawn
        let late = page.opened.is_some() && page.stuck(Instant::now());
        changed |= std::mem::replace(&mut page.late, late) != late;
        for message in page.due(me.dark.get(), !me.hidden, app.state.sessions()) {
            if let Some(web) = &page.web {
                web.tell(&answer(&message));
            }
        }
        changed
    }
}

/// What a picture from `headless.sh` cannot hold, tried on the real page: `examples/mod_hidden.rs`.
#[cfg(all(target_os = "macos", debug_assertions))]
mod proof;

/// The web view itself, and what it tells. On Linux a process of its own draws the page.
#[cfg(target_os = "linux")]
use crate::desktop::webview::helper as web;
#[cfg(not(target_os = "linux"))]
mod web {
    use std::sync::mpsc::{Receiver, channel};

    use atrium_core::state::workspace::modview::{base, bridge, leaving, stays};
    use rune::{NativeView, Waker};

    #[cfg(target_os = "windows")]
    use crate::desktop::webview;
    use crate::desktop::webview::{Heard, PRESS, top_only};

    pub struct Web {
        pub view: wry::WebView,
        heard: Receiver<Heard>,
    }

    impl Web {
        pub fn open(slot: &NativeView, url: &str, size: (u32, u32), waker: Option<Waker>) -> wry::Result<Self> {
            let (send, heard) = channel();
            let say = move |one| {
                if send.send(one).is_ok()
                    && let Some(wake) = &waker
                {
                    wake();
                }
            };
            let own = base(url).to_owned();
            let (said, spoken, kept, left, loaded) = (say.clone(), own.clone(), own.clone(), say.clone(), say.clone());
            #[cfg(target_os = "windows")]
            let mut context = webview::context();
            #[cfg(target_os = "windows")]
            let builder = wry::WebViewBuilder::new_with_web_context(&mut context);
            #[cfg(not(target_os = "windows"))]
            let builder = wry::WebViewBuilder::new();
            let builder = builder
                .with_url(url)
                .with_initialization_script(top_only(&bridge(&own)))
                .with_initialization_script(top_only(PRESS))
                .with_on_page_load_handler(move |event, _| {
                    if matches!(event, wry::PageLoadEvent::Finished) {
                        loaded(Heard::Loaded);
                    }
                })
                .with_ipc_handler(move |request| {
                    // every frame has the channel: only the mod's own page is listened to
                    if request.uri().to_string().starts_with(&spoken) {
                        said(Heard::Said(request.into_body()));
                    }
                })
                .with_navigation_handler(move |to| stays(&to, &kept))
                .with_new_window_req_handler(move |to, _| {
                    if leaving(&to, &own) {
                        left(Heard::Left(to));
                    }
                    wry::NewWindowResponse::Deny
                })
                .with_download_started_handler(|_, _| false)
                .with_permission_handler(|_| wry::PermissionResponse::Deny)
                // the keyboard stays where it is until the page is clicked
                .with_focused(false)
                // nothing of it is left on the disk
                .with_incognito(true);
            #[cfg(target_os = "macos")]
            let builder = {
                use wry::WebViewBuilderExtDarwin;
                builder.with_on_web_content_process_terminate_handler(move || say(Heard::Stopped))
            };
            let view = builder.build_as_child(slot)?;
            #[cfg(target_os = "windows")]
            webview::watch(&view, say)?;
            #[cfg(target_os = "macos")]
            {
                use wry::WebViewExtMacOS;
                // as in a browser, only a click opens a window: a script cannot fill the browser with tabs
                // SAFETY: called on the main thread, on a web view that is alive
                unsafe { view.webview().configuration().preferences().setJavaScriptCanOpenWindowsAutomatically(false) };
            }
            let web = Self { view, heard };
            web.resize(size);
            Ok(web)
        }

        /// The web view of macOS follows its holder; WebView2 is told.
        pub fn resize(&self, _size: (u32, u32)) {
            #[cfg(target_os = "windows")]
            {
                use wry::dpi::{PhysicalPosition, PhysicalSize};
                let size = PhysicalSize::new(_size.0.max(1), _size.1.max(1));
                // a page that is going away keeps its size
                let _ = self.view.set_bounds(wry::Rect { position: PhysicalPosition::new(0, 0).into(), size: size.into() });
            }
        }

        pub fn heard(&self) -> Option<Heard> {
            self.heard.try_recv().ok()
        }

        pub fn tell(&self, script: &str) {
            // a page that is going away hears nothing
            let _ = self.view.evaluate_script(script);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use atrium_core::Part;
    use atrium_core::net::link::{self, Link, News};
    use atrium_core::protocol::{self, Session};
    use futures::channel::mpsc::{UnboundedSender, unbounded};
    use rune::native_view::cutout::ClipMask;
    use rune::native_view::draw::AppliedState;
    use rune::{Cx, El, Env, Runtime, col, el, row};
    use serde_json::{Value, json};

    use super::{ModWindows, PATIENCE, Page};
    use crate::{Atrium, Place, app};

    /// The panel at the right of an empty window.
    fn panel(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        let beside = |app: &Atrium, cx: &mut Cx<Atrium>| row().w_full().h_full().child(el().grow(1.0)).child(col().w(320.0).h_full().child(ModWindows::view(app, cx)));
        crate::frame(beside, app, cx)
    }

    fn window() -> (Runtime<Atrium>, UnboundedSender<News>) {
        window_at(1.0)
    }

    fn window_at(scale: f32) -> (Runtime<Atrium>, UnboundedSender<News>) {
        let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (send, news) = unbounded();
        let mut app = app(Atrium::new(outbox, news, None, None::<Part>));
        app.spec.view = panel;
        let mut rt = app.headless_runtime((1200., 800.), Env { system_dark: true, scale });
        rt.frame(0.0);
        (rt, send)
    }

    fn mods(version: u64) -> Value {
        json!([{ "id": "demo", "name": "Demo", "url": "http://demo.localhost:9/mods/k3y/demo/", "version": version }])
    }

    fn tell(send: &UnboundedSender<News>, value: Value) {
        send.unbounded_send(News::Message(Box::new(protocol::parse(&value.to_string()).expect("a message")))).unwrap();
    }

    /// Frames until `done`: news comes from a thread of its own.
    fn until(rt: &mut Runtime<Atrium>, what: &str, done: impl Fn(&mut Runtime<Atrium>) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            rt.frame(1.0 / 60.0);
            if done(rt) {
                return;
            }
            assert!(Instant::now() < end, "never {what}: {}", rt.accessibility_json());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn says(rt: &mut Runtime<Atrium>, words: &str) {
        until(rt, words, |rt| rt.accessibility_json().to_string().contains(words));
    }

    fn settle(rt: &mut Runtime<Atrium>) {
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
    }

    fn press(rt: &mut Runtime<Atrium>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}: {}", rt.accessibility_json()));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    fn with_mod() -> (Runtime<Atrium>, UnboundedSender<News>) {
        let (mut rt, send) = window();
        tell(&send, json!({ "t": "hello", "sessions": [], "mods": mods(1) }));
        until(&mut rt, "a place for the page", |rt| !rt.native_views().is_empty());
        settle(&mut rt);
        (rt, send)
    }

    #[test]
    fn without_a_mod_a_line_says_so_and_nothing_is_held_for_a_page() {
        let (mut rt, send) = window();
        tell(&send, json!({ "t": "hello", "sessions": [], "mods": [] }));
        until(&mut rt, "connected", |rt| rt.state.connected);
        says(&mut rt, "No mod");
        assert!(rt.native_views().is_empty());
    }

    #[test]
    fn a_mod_has_its_place_in_the_panel_and_a_mod_removed_leaves_the_line() {
        let (mut rt, send) = with_mod();
        says(&mut rt, "Demo");
        assert_eq!(rt.native_views().len(), 1);
        let [x, y, w, h] = rt.presented("mod-page").expect("the page's place").0;
        assert!(x >= 880.0 && w >= 300.0 && h > 600.0, "in the panel on the right: {x} {y} {w} {h}");
        tell(&send, json!({ "t": "mods", "mods": [] }));
        says(&mut rt, "No mod");
        settle(&mut rt);
        assert!(rt.native_views().is_empty());
    }

    #[test]
    fn the_open_menu_is_cut_out_of_the_page_and_the_page_stays() {
        let (mut rt, _send) = with_mod();
        assert!(rt.native_views()[0].occluders.is_empty(), "nothing above it: {:?}", rt.native_views()[0].occluders);
        press(&mut rt, "mod-menu-trigger");
        let [x, y, w, h] = rt.presented("mod-menu-content").expect("the menu").0;
        let [_, page_y, _, _] = rt.presented("mod-page").unwrap().0;
        assert!(y + h > page_y + 20.0, "the menu is over the page: {y} {h} {page_y}");
        // a menu that were modal would hide the page: it is still there
        assert_eq!(rt.native_views().len(), 1);
        let holes = &rt.native_views()[0].occluders;
        let covers = |hole: [f32; 4]| hole[0] <= x + 0.5 && hole[1] <= y + 0.5 && hole[0] + hole[2] >= x + w - 0.5 && hole[1] + hole[3] >= y + h - 0.5;
        assert!(holes.iter().any(|hole| covers(hole.rect)), "the menu at {x} {y} {w} {h} is not given up: {holes:?}");
        assert!(holes.iter().all(|hole| hole.rect[3] < 300.0), "the rest of the page stays: {holes:?}");

        // the mask macOS and Windows make of it, by Rune's own code: what is drawn and what takes a click
        let state = AppliedState::from_draw(&rt.native_views()[0], 1.0);
        let [page_x, page_y, width, height] = state.clip_frame;
        let mask = ClipMask::new(width, height, state.cutouts);
        assert!(mask.occludes_point(f64::from(x + w / 2.0) - page_x, f64::from(y + h / 2.0) - page_y), "the menu takes the click");
        assert!(!mask.occludes_point(width / 2.0, height - 10.0), "the page takes it elsewhere");
    }

    #[test]
    fn a_press_in_the_page_closes_the_menu() {
        // Rune hears nothing of a click that lands in the page
        let mut view = ModWindows { page: Some(Page::default()), menu: true, ..ModWindows::default() };
        view.said(r#"{"openSpace":"ready"}"#);
        assert!(view.menu);
        view.said(r#"{"openSpace":"pressed"}"#);
        assert!(!view.menu);
    }

    #[test]
    fn a_menu_left_open_does_not_come_back_with_the_next_mod() {
        let (mut rt, send) = with_mod();
        press(&mut rt, "mod-menu-trigger");
        tell(&send, json!({ "t": "mods", "mods": [] }));
        says(&mut rt, "No mod");
        tell(&send, json!({ "t": "mods", "mods": mods(1) }));
        until(&mut rt, "the page again", |rt| !rt.native_views().is_empty());
        settle(&mut rt);
        assert!(rt.find("mod-menu-content").is_none());
    }

    fn asked_for_its_holder(rt: &Runtime<Atrium>) -> bool {
        rt.state.mod_windows.page.as_ref().is_some_and(|page| page.awaited)
    }

    #[test]
    fn a_page_asks_to_be_told_when_its_holder_is_on_screen() {
        // the web view needs its holder in the window, which Rune does after the frame's poll and wakes nobody
        let (mut rt, send) = with_mod();
        assert!(asked_for_its_holder(&rt), "a new page asks");
        press(&mut rt, "mod-menu-trigger");
        press(&mut rt, "mod-reload");
        assert!(asked_for_its_holder(&rt), "a reloaded page asks");
        press(&mut rt, "mod-menu-trigger");
        press(&mut rt, "mod-hide");
        tell(&send, json!({ "t": "mods", "mods": mods(2) }));
        until(&mut rt, "the new version", |rt| rt.state.mod_windows.page.as_ref().is_some_and(|page| page.version == 2));
        settle(&mut rt);
        assert!(!asked_for_its_holder(&rt), "a hidden page has no holder to wait for");
        press(&mut rt, "mod-menu-trigger");
        press(&mut rt, "mod-hide");
        assert!(asked_for_its_holder(&rt), "shown, it asks");
    }

    #[test]
    fn a_frame_on_screen_wakes_the_window_only_when_the_holder_is_in_it() {
        let mut page = Page { awaited: true, ..Page::default() };
        assert!(page.presented(true, true), "the web view can be made");
        // headless, or a panel not drawn: asking again would draw frame after frame
        assert!(!page.presented(true, false));
        assert!(page.awaited);
        // the frame was dropped (the window was hidden): the next frame asks again
        assert!(!page.presented(false, false));
        assert!(!page.awaited);
    }

    #[test]
    fn a_page_that_does_not_load_is_said() {
        let start = Instant::now();
        let mut page = Page::default();
        assert!(!page.stuck(start + PATIENCE * 2), "no web view yet");
        page.opened = Some(start);
        assert!(!page.stuck(start + PATIENCE / 2));
        assert!(page.stuck(start + PATIENCE * 2));
        page.loaded = true;
        assert!(!page.stuck(start + PATIENCE * 2));
    }

    #[test]
    fn a_window_left_alone_still_says_that_no_page_came() {
        let (mut rt, _send) = with_mod();
        // as if the web view had been made longer ago than a page takes
        rt.state.mod_windows.page.as_mut().unwrap().opened = Instant::now().checked_sub(PATIENCE * 2);
        // the frame the timer asks for: nothing else happens
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.accessibility_json().to_string().contains("The mod is not loading"), "{}", rt.accessibility_json());
    }

    #[test]
    fn the_menu_hides_the_page_and_shows_it_again() {
        let (mut rt, _send) = with_mod();
        press(&mut rt, "mod-menu-trigger");
        press(&mut rt, "mod-hide");
        assert!(rt.find("mod-menu-content").is_none(), "a chosen item closes the menu");
        assert!(rt.native_views().is_empty());
        says(&mut rt, "The mod is hidden");
        press(&mut rt, "mod-menu-trigger");
        press(&mut rt, "mod-hide");
        assert_eq!(rt.native_views().len(), 1);
    }

    #[test]
    fn a_reload_or_a_new_version_makes_the_page_again() {
        let (mut rt, send) = with_mod();
        let first = rt.native_views()[0].view_id;
        press(&mut rt, "mod-menu-trigger");
        press(&mut rt, "mod-reload");
        let second = rt.native_views()[0].view_id;
        assert_ne!(first, second, "reloaded");
        // the same mod told again is the same page
        tell(&send, json!({ "t": "mods", "mods": mods(1) }));
        tell(&send, json!({ "t": "session", "session": { "id": "a", "name": "A", "state": "wait" } }));
        says(&mut rt, "A");
        assert_eq!(rt.native_views()[0].view_id, second);
        tell(&send, json!({ "t": "mods", "mods": mods(2) }));
        until(&mut rt, "a new page", |rt| rt.native_views().first().is_some_and(|draw| draw.view_id != second));
    }

    #[test]
    fn a_system_with_no_web_view_says_why_and_the_rest_works() {
        let why = "Mods need the system's web view, which is not installed.";
        crate::desktop::webview::pretend(Some(why));
        let (mut rt, send) = window();
        tell(&send, json!({ "t": "hello", "sessions": [{ "id": "a", "name": "Count the lines", "state": "wait" }], "mods": mods(1) }));
        says(&mut rt, why);
        until(&mut rt, "the session", |rt| rt.state.state.sessions().len() == 1);
        settle(&mut rt);
        // the words are longer than the panel is wide: all of them must be there to read
        let [_, _, _, height] = rt.presented("mod-line").expect("the line").0;
        assert!(height > 50.0, "on one line, cut at the edge: {height}");
        assert!(rt.native_views().is_empty(), "no place is held for a page that cannot come");
        assert!(!asked_for_its_holder(&rt));
        // still so after a reload, and gone with the mod
        press(&mut rt, "mod-menu-trigger");
        press(&mut rt, "mod-reload");
        says(&mut rt, why);
        tell(&send, json!({ "t": "mods", "mods": [] }));
        says(&mut rt, "No mod");
        crate::desktop::webview::pretend(None);
    }

    #[test]
    fn the_page_is_given_the_size_of_its_place_in_pixels() {
        let (mut rt, send) = window_at(2.0);
        tell(&send, json!({ "t": "hello", "sessions": [], "mods": mods(1) }));
        until(&mut rt, "a place for the page", |rt| !rt.native_views().is_empty());
        settle(&mut rt);
        let [_, _, w, h] = rt.presented("mod-page").expect("the page's place").0;
        let size = rt.state.mod_windows.size;
        assert_eq!(size, ((w * 2.0).round() as u32, (h * 2.0).round() as u32));
        assert!(size.0 > 600);
        // the place does not change for a page made again, and layout only tells of changes
        press(&mut rt, "mod-menu-trigger");
        press(&mut rt, "mod-reload");
        assert_eq!(rt.state.mod_windows.size, size, "a reloaded page");
        tell(&send, json!({ "t": "mods", "mods": mods(2) }));
        until(&mut rt, "the new version", |rt| rt.state.mod_windows.page.as_ref().is_some_and(|page| page.version == 2));
        settle(&mut rt);
        assert_eq!(rt.state.mod_windows.size, size, "a new version");
    }

    #[test]
    fn what_the_page_asks_is_answered() {
        let session: Session = serde_json::from_value(json!({ "id": "a", "name": "A", "state": "wait" })).unwrap();
        let sessions = std::slice::from_ref(&session);
        let said = |told: &[Value]| told.iter().map(|one| one["openSpace"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        let mut page = Page::default();
        assert!(page.due(true, true, sessions).is_empty(), "nothing before it asks");

        page.hear(r#"{"openSpace":"ready"}"#);
        let told = page.due(true, true, sessions);
        assert_eq!(said(&told), ["theme"]);
        assert_eq!(told[0]["vars"]["color-scheme"], "dark");
        assert!(page.due(true, true, sessions).is_empty(), "once");
        assert_eq!(page.due(false, true, sessions)[0]["vars"]["color-scheme"], "light");

        page.hear(r#"{"openSpace":"watch","name":"sessions"}"#);
        let told = page.due(false, true, sessions);
        assert_eq!(said(&told), ["data"]);
        assert_eq!(told[0]["value"].as_array().unwrap().len(), 1);
        assert!(page.due(false, true, sessions).is_empty());

        page.sessions_changed();
        assert!(page.due(false, false, sessions).is_empty(), "not while hidden");
        assert_eq!(said(&page.due(false, true, sessions)), ["data"], "once shown again");

        page.hear(r#"{"openSpace":"unwatch","name":"sessions"}"#);
        page.sessions_changed();
        assert!(page.due(false, true, sessions).is_empty());

        // a page that reloaded itself asks again, and is answered again
        page.hear(r#"{"openSpace":"ready"}"#);
        assert_eq!(said(&page.due(false, true, sessions)), ["theme"]);

        page.hear(r#"{"openSpace":"size","height":212}"#);
        assert_eq!(page.fit, Some(212.0));
    }
}
