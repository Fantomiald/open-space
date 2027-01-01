//! A mod's page wherever it is drawn, in a window or in a tile: a web view (wry) held by Rune's `native_view`. What it
//! says is answered by `snowkite_core::state::workspace::modpage`; here, the web views: made once their place is in a
//! window, made again when the page is to load again or died, and gone once they are no longer drawn.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rune::{Cursor, Cx, El, NativeView, PresentedOutcome, Tx, col, el, row, text};
use snowkite_core::state::desk::{NewSessionDraft, View};
use snowkite_core::state::workspace::modpage::{self, Around, Question, TimeZone, Wish};
use snowkite_core::state::workspace::modview::{ModData, answer};
use snowkite_core::state::{Change, Effects, State, accounts, desk, store, teams};
use snowkite_core::words::language;

use super::look;
use crate::desktop::webview;
pub(super) use crate::desktop::webview::Heard;
use crate::screens::mods::connect;
use crate::screens::settings::main::banner_pressed;
use crate::theme::sizes;
use crate::{MAIN, PLACES, Snowkite};

/// how long a page has to load before its window says it is not coming
const PATIENCE: Duration = Duration::from_secs(10);
/// one that dies again this soon is not loaded a third time by itself
const AGAIN: Duration = Duration::from_secs(30);
/// what the page tells of a mouse button going down in it (`webview::PRESS`)
pub(super) const PRESSED: &str = r#"{"openSpace":"pressed"}"#;

/// The place of the page of a mod being made ([`preview`]).
const PREVIEW: &str = "preview";

/// Where a page is: the window, the place in it (a mod's window, a tile), the mod.
type Key = (String, String, String);

/// Why there is no page.
#[derive(Clone)]
enum Trouble {
    /// the reason, as it is said
    Refused(String),
    Stopped,
}

#[derive(Default)]
struct Page {
    /// its number among the pages of the state
    number: Option<u64>,
    /// what the web view loaded: another one is made when it changes
    load: (u64, u64),
    // before the slot, which holds it
    web: Option<web::Web>,
    slot: NativeView,
    /// of its place, in the pixels of the screen
    size: (u32, u32),
    zoom: f32,
    /// how much smaller than the rest of the window it is, for one shown small
    shrunk: Option<f32>,
    /// the drawing of its window that last had it
    seen: u64,
    shown: bool,
    /// what the page wants under the pointer
    cursor: Cursor,
    /// asked to be told when its holder is on screen
    awaited: bool,
    opened: Option<Instant>,
    loaded: bool,
    /// drawn with the line that says it is late
    late: bool,
    died: Option<Instant>,
    trouble: Option<Trouble>,
    #[cfg(test)]
    pretended: Vec<Heard>,
    #[cfg(test)]
    told: Vec<serde_json::Value>,
}

impl Page {
    /// The web view was made long ago and no page came: nothing else would ever say so.
    fn stuck(&self, now: Instant) -> bool {
        !self.loaded && self.opened.is_some_and(|at| now.duration_since(at) > PATIENCE)
    }

    /// How large it is drawn when the window is at `zoom`.
    fn drawn_at(&self, zoom: f32) -> f32 {
        self.shrunk.map_or(zoom, |by| zoom * by)
    }

    /// The last drawing of its window, the `drawn`th, did not have it.
    fn undrawn(&self, drawn: u64) -> bool {
        self.seen + 1 < drawn
    }

    /// Nothing is left of the page: the next frame makes it anew.
    fn let_go(&mut self, pages: &mut modpage::Pages) {
        (self.web, self.opened, self.loaded, self.awaited, self.cursor) = (None, None, false, false, Cursor::Default);
        if let Some(number) = self.number.take() {
            pages.close(number);
        }
    }

    /// What draws the page is gone: it is loaded again, once.
    fn died(&mut self, now: Instant, pages: &mut modpage::Pages) {
        self.let_go(pages);
        if self.died.replace(now).is_some_and(|last| now.duration_since(last) < AGAIN) {
            self.trouble = Some(Trouble::Stopped);
        }
    }

    /// The frame asked about is done: true when the web view can now be made. A frame that was dropped (the window was
    /// hidden) is asked for again; a holder that a drawn frame left out is not, or frames would follow each other.
    fn presented(&mut self, on_screen: bool, in_window: bool) -> bool {
        self.awaited &= on_screen;
        on_screen && in_window
    }
}

#[derive(Default)]
pub(super) struct Pages {
    /// written as they are drawn, like the count of each window's drawings: a page the last one had not is closed
    open: RefCell<BTreeMap<Key, Page>>,
    drawn: RefCell<BTreeMap<String, u64>>,
    /// what changed since the pages were told
    news: BTreeSet<ModData>,
    /// the mods were listed again
    listed: bool,
    /// the system wishes less motion, as last drawn
    reduced: Cell<bool>,
}

fn window_of(key: Option<&str>) -> String {
    key.unwrap_or(MAIN).to_owned()
}

/// The page of a mod in `place`, a name of the caller's own: the same page from one frame to the next for as long as it
/// is drawn. Under an element that is `hidden` it stays loaded; `shown` says whether it is not.
pub fn page(app: &Snowkite, place: &str, id: &str, shown: bool, cx: &mut Cx<Snowkite>) -> El {
    let me = &app.mod_windows.pages;
    me.reduced.set(cx.system_reduced_motion());
    let window = window_of(cx.window_key());
    let drawn = me.drawn.borrow().get(&window).copied().unwrap_or(0);
    let key = (window, place.to_owned(), id.to_owned());
    let mut open = me.open.borrow_mut();
    let page = open.entry(key.clone()).or_insert_with(|| {
        // made by `poll`, which ran before this frame
        if let Some(wake) = &app.waker {
            wake();
        }
        Page { trouble: webview::why_not().map(Trouble::Refused), ..Page::default() }
    });
    page.seen = drawn;
    // out of sight, its holder may have missed the frame it asked about
    page.awaited &= page.shown || !shown;
    page.shown = shown;
    if let Some(trouble) = &page.trouble {
        return line(app, &said(trouble));
    }
    let slot = el().key(format!("mod-page-{id}")).w_full().grow(1.0).min_h(0.0).cursor(page.cursor).native_view(&page.slot).on_layout_tx(
        move |app: &mut Snowkite, [_, _, width, height], tx| {
            let pixels = |points: f32| (points * tx.scale()).round() as u32;
            if let Some(page) = app.mod_windows.pages.open.get_mut().get_mut(&key) {
                page.size = (pixels(width), pixels(height));
                if let Some(web) = &page.web {
                    web.resize(page.size);
                }
            }
        },
    );
    if !page.late || place == PREVIEW {
        return slot;
    }
    let late = if language() == "fr" { "Ce mod ne se charge pas. Rechargez-le depuis sa barre de titre." } else { "This mod is not loading. Reload it from its title bar." };
    col().w_full().grow(1.0).min_h(0.0).child(line(app, late)).child(slot)
}

/// The page of a mod being made, as it is so far: made smaller to show whole in its place when its own window is wider
/// (`own`), and only looked at.
pub fn preview(app: &Snowkite, id: &str, own: f32, cx: &mut Cx<Snowkite>) -> El {
    let key = (window_of(cx.window_key()), PREVIEW.to_owned(), id.to_owned());
    let (sized, seen) = (key.clone(), key);
    let page = page(app, PREVIEW, id, true, cx);
    let place = col().w_full().h_full().child(page).on_layout_tx(move |app: &mut Snowkite, [_, _, width, _], _| {
        if let Some(page) = app.mod_windows.pages.open.get_mut().get_mut(&sized) {
            page.shrunk = Some((width / own.max(1.0)).min(1.0));
        }
    });
    // out of sight, its holder may have missed the frame it asked about
    let place = place.on_visible(move |app: &mut Snowkite, on, _| {
        if let Some(page) = app.mod_windows.pages.open.get_mut().get_mut(&seen) {
            page.awaited &= !on;
        }
    });
    place.inert().a11y_hidden()
}

fn said(trouble: &Trouble) -> String {
    match trouble {
        Trouble::Refused(why) => why.clone(),
        Trouble::Stopped if language() == "fr" => "Ce mod s’est arrêté deux fois de suite. Rechargez-le depuis sa barre de titre.".to_owned(),
        Trouble::Stopped => "This mod stopped twice in a row. Reload it from its title bar.".to_owned(),
    }
}

fn line(app: &Snowkite, said: &str) -> El {
    let words = text(said.to_owned()).font(sizes::BODY).color(app.look.theme.colors.text_muted).wrap().grow(1.0).min_w(0.0).a11y_hidden();
    row().key("mod-line").w_full().padding(sizes::SPACE_3).role("status").label(said.to_owned()).child(words)
}

/// What the window around a page shows of it.
#[derive(Default)]
pub struct Shown {
    /// the height its content needs, once it said it
    pub fit: Option<f64>,
    pub refreshing: bool,
}

pub fn shown(app: &Snowkite, place: &str, id: &str, window: Option<&str>) -> Shown {
    let open = app.mod_windows.pages.open.borrow();
    let number = open.get(&(window_of(window), place.to_owned(), id.to_owned())).and_then(|page| page.number);
    let Some(page) = number.and_then(|number| app.state.workspace.pages.get(number)) else { return Shown::default() };
    Shown { fit: page.fit(), refreshing: page.refreshing() }
}

/// The refresh button of a page.
pub fn refresh(app: &mut Snowkite, place: &str, id: &str, tx: &mut Tx) {
    let key = (window_of(tx.window_key()), place.to_owned(), id.to_owned());
    let Some(page) = app.mod_windows.pages.open.get_mut().get_mut(&key) else { return };
    if page.trouble.is_some() || page.late {
        // there is no page to ask
        (page.trouble, page.late, page.died) = (webview::why_not().map(Trouble::Refused), false, None);
        page.let_go(&mut app.state.workspace.pages);
    } else if let Some(number) = page.number {
        tell(app, tx, |pages, around, effects| {
            if let Some(page) = pages.get_mut(number) {
                page.refresh_now(around, effects);
            }
        });
    }
}

/// The first question of a page of this window: the page's number, the name of its mod.
pub(super) fn question<'a>(app: &'a Snowkite, window: Option<&str>) -> Option<(u64, &'a str, &'a Question)> {
    let window = window_of(window);
    let open = app.mod_windows.pages.open.borrow();
    // one that is only looked at asks nothing
    open.iter().filter(|((of, place, _), _)| *of == window && place != PREVIEW).find_map(|((.., id), page)| {
        let number = page.number?;
        let question = app.state.workspace.pages.get(number)?.question()?;
        Some((number, app.state.mods().iter().find(|each| each.id == *id)?.name.as_str(), question))
    })
}

pub(super) fn answer_question(app: &mut Snowkite, number: u64, yes: bool, tx: &mut Tx) {
    tell(app, tx, |pages, around, effects| {
        if let Some(page) = pages.get_mut(number) {
            page.answer(yes, around.store, effects);
        }
    });
}

/// Calls the pages of the state with what they need of the rest.
fn tell(app: &mut Snowkite, tx: &mut Tx, act: impl FnOnce(&mut modpage::Pages, &Around, &mut Effects)) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0;
    let ((), effects) = app.state.edit(|state, effects| {
        let State { store, teams, accounts, workspace, desk, .. } = state;
        let around = Around {
            store,
            teams: teams.pipelines(),
            triggers: teams.automations(),
            costs: accounts.costs(),
            connections: desk.ui().mod_connections,
            zone: &TimeZone::system(),
            now,
        };
        act(&mut workspace.pages, &around, effects);
    });
    app.apply(effects, tx);
}

pub(super) fn changed(app: &mut Snowkite, change: &Change) {
    let me = &mut app.mod_windows.pages;
    let data = match change {
        Change::Store(store::Change::Sessions | store::Change::Session(_)) => ModData::Sessions,
        Change::Store(store::Change::Usage) => ModData::Quota,
        Change::Accounts(accounts::Change::Costs) => ModData::Costs,
        Change::Teams(teams::Change::Pipelines) => ModData::Pipeline,
        Change::Store(store::Change::Mods) => {
            me.listed = true;
            ModData::Connection
        }
        Change::Store(store::Change::Device) => ModData::Connection,
        // a dialog over the window hides the holders: one may have missed the frame it asked about
        Change::Desk(what) => {
            me.open.get_mut().values_mut().for_each(|page| page.awaited = false);
            if *what != desk::Change::Mods {
                return;
            }
            ModData::Connection
        }
        _ => return,
    };
    me.news.insert(data);
}

/// The window was drawn whole.
pub(super) fn window_drawn(app: &Snowkite, window: Option<&str>) {
    *app.mod_windows.pages.drawn.borrow_mut().entry(window_of(window)).or_default() += 1;
}

/// The pages of every window have their turn at each frame of any: true when what is shown of one changed.
pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let window = window_of(tx.window_key());
    let drawn = app.mod_windows.pages.drawn.get_mut().get(&window).copied().unwrap_or(0);
    // nothing draws until it is put back
    let mut open = app.mod_windows.pages.open.take();
    let out = &app.state.desk.ui().out;
    let gone: Vec<Key> = open.iter().filter(|((of, ..), page)| *of != MAIN && !out.contains(of) || *of == window && page.undrawn(drawn)).map(|(key, _)| key.clone()).collect();
    for key in &gone {
        if let Some(mut page) = open.remove(key) {
            page.let_go(&mut app.state.workspace.pages);
        }
    }
    let news = std::mem::take(&mut app.mod_windows.pages.news);
    let listed = std::mem::take(&mut app.mod_windows.pages.listed);
    if open.is_empty() {
        return false;
    }

    let (clock, mut changed) = (Instant::now(), false);
    let mut fresh = Vec::new();
    let mut heard = Vec::new();
    let mut looked_at = BTreeMap::new();
    for ((_, place, id), page) in &mut open {
        changed |= follow(app, id, page, &mut fresh, clock);
        let Some(number) = page.number else { continue };
        if place == PREVIEW {
            looked_at.insert(number, id.clone());
        }
        let said = std::iter::from_fn(|| page.web.as_ref().and_then(web::Web::heard));
        #[cfg(test)]
        let said = said.chain(page.pretended.drain(..));
        for one in said {
            page.loaded |= one == Heard::Loaded;
            if let Heard::Said(message) = &one
                && let Some(cursor) = webview::pointed(message)
            {
                changed |= std::mem::replace(&mut page.cursor, cursor) != cursor;
                continue;
            }
            heard.push((number, one));
        }
        // nothing else changes when patience runs out, and the line must be drawn then
        if let Some(at) = page.opened.filter(|_| !page.loaded && !page.late) {
            tx.wake_after((PATIENCE + Duration::from_millis(100)).saturating_sub(clock.duration_since(at)));
        }
        let late = page.stuck(clock);
        changed |= std::mem::replace(&mut page.late, late) != late;
    }

    let mut messages = Vec::new();
    for (number, one) in heard {
        match one {
            // not one of the kit's: what is open over the window closes
            Heard::Said(message) if message == PRESSED => {
                PLACES.iter().for_each(|place| (place.heard)(app, PRESSED, tx));
                if let Some(id) = looked_at.get(&number) {
                    banner_pressed(app, id, tx);
                }
            }
            Heard::Said(message) => messages.push((number, Some(message))),
            Heard::Loaded => messages.push((number, None)),
            // a page that asks for a bad address is not worth a word
            Heard::Left(url) => {
                if !looked_at.contains_key(&number) {
                    drop(tx.open_url(&url));
                }
            }
            Heard::Stopped => {
                if let Some(page) = open.values_mut().find(|page| page.number == Some(number)) {
                    page.died(clock, &mut app.state.workspace.pages);
                }
                changed = true;
                tx.wake_after(Duration::ZERO);
            }
        }
    }

    let look = look::told(app, app.mod_windows.pages.reduced.get());
    let visible = tx.window_visible();
    let numbers: Vec<u64> = open.values().filter_map(|page| page.number).collect();
    let mut due: Option<f64> = None;
    tell(app, tx, |pages, around, effects| {
        for number in numbers {
            let Some(page) = pages.get_mut(number) else { continue };
            let before = (page.fit(), page.refreshing(), page.question().cloned());
            page.set_theme(look.clone(), effects);
            for (_, message) in messages.iter().filter(|(of, _)| *of == number) {
                match message {
                    Some(message) => page.heard(message, around, effects),
                    None => page.loaded(around.now, effects),
                }
            }
            for data in &news {
                page.changed_data(*data, around, effects);
            }
            if listed || fresh.contains(&number) {
                page.see(around.store, effects);
            }
            page.tick(around, visible, effects);
            changed |= before != (page.fit(), page.refreshing(), page.question().cloned());
            due = [due, page.due_at().map(|at| at - around.now)].into_iter().flatten().min_by(f64::total_cmp);
        }
    });
    if let Some(due) = due {
        tx.wake_after(Duration::from_secs_f64(due.max(0.0) / 1000.0));
    }

    for page in open.values_mut() {
        let Some(of_state) = page.number.and_then(|number| app.state.workspace.pages.get_mut(number)) else { continue };
        if page.web.is_some() && page.load != of_state.load() {
            // to load again: what waits is for the page to come
            tx.wake_after(Duration::ZERO);
            continue;
        }
        let posts = of_state.take_posts();
        if let Some(web) = &page.web {
            posts.iter().for_each(|post| web.tell(&answer(post)));
        }
        #[cfg(test)]
        page.told.extend(posts);
    }
    let mut wishes = Vec::new();
    for ((of, place, id), page) in &open {
        let asked = page.number.and_then(|number| app.state.workspace.pages.get_mut(number)).map(modpage::Page::take_wishes).unwrap_or_default();
        // one that is only looked at asks nothing
        wishes.extend(asked.into_iter().filter(|_| place != PREVIEW).map(|wish| (of.clone(), id.clone(), wish)));
    }
    await_holders(&mut open, &window, tx);
    app.mod_windows.pages.open.replace(open);
    changed |= !wishes.is_empty();
    for (of, id, wish) in wishes {
        match wish {
            Wish::Connect => connect::open(app, &id, Some(&of), tx),
            Wish::Draft { text, ticket, folder } => {
                app.act(tx, |desk| desk.open_new_session(Some(NewSessionDraft { command: Some(text), ticket, folder, ..NewSessionDraft::default() })))
            }
            Wish::Show(id) => {
                app.act(tx, |desk| desk.set_view(View::Focus));
                app.show(&id, tx);
            }
        }
    }
    changed
}

/// Gives a page what it lacks: its number, its web view once its holder is in a window, a new one to load it again.
fn follow(app: &mut Snowkite, id: &str, page: &mut Page, fresh: &mut Vec<u64>, clock: Instant) -> bool {
    if page.trouble.is_some() {
        return false;
    }
    let mut changed = false;
    if page.number.is_none() {
        let Some(listed) = app.state.mods().iter().find(|each| each.id == id).cloned() else { return false };
        let number = app.state.workspace.pages.open(&listed);
        page.number = Some(number);
        fresh.push(number);
        changed = true;
    }
    let Some(of_state) = page.number.and_then(|number| app.state.workspace.pages.get(number)) else { return changed };
    if page.web.is_some() && page.load != of_state.load() {
        (page.web, page.opened, page.loaded) = (None, None, false);
    }
    if page.web.is_none() && page.slot.in_window() {
        // the pages keep what they save where the window keeps what is open
        match web::Web::open(&page.slot, &of_state.address(), page.size, app.waker.clone(), app.memory.is_some()) {
            Ok(web) => {
                (page.web, page.load, page.zoom, page.opened) = (Some(web), of_state.load(), 1.0, Some(clock));
            }
            Err(error) => {
                let why = if language() == "fr" { "Ce mod n’a pas pu être affiché :" } else { "This mod could not be shown:" };
                page.trouble = Some(Trouble::Refused(format!("{why} {error}")));
            }
        }
        changed = true;
    }
    let zoom = page.drawn_at(app.look.zoom());
    if page.zoom != zoom
        && let Some(web) = &page.web
    {
        web.zoom(zoom);
        page.zoom = zoom;
    }
    changed
}

/// A web view needs its holder in the window, and Rune puts it there once the frame is drawn, after its `poll`, waking
/// nobody: asks to be told when that frame is on screen.
fn await_holders(open: &mut BTreeMap<Key, Page>, window: &str, tx: &mut Tx) {
    for (key, page) in open.iter_mut().filter(|((of, ..), page)| of == window && page.web.is_none() && page.trouble.is_none() && page.shown && !page.awaited) {
        page.awaited = true;
        let key = key.clone();
        tx.after_presented(move |app: &mut Snowkite, outcome, _| {
            let Some(page) = app.mod_windows.pages.open.get_mut().get_mut(&key) else { return };
            let in_window = page.slot.in_window();
            if page.presented(outcome != PresentedOutcome::Discarded, in_window)
                && let Some(wake) = &app.waker
            {
                wake();
            }
        });
    }
}

/// The web view itself, and what it tells. On Linux a process of its own draws the page.
#[cfg(target_os = "linux")]
mod web {
    use rune::{NativeView, Waker};

    use crate::desktop::webview::{Heard, helper};

    pub struct Web(helper::Web);

    impl Web {
        // ponytail: the helper is told neither `kept` nor the zoom: there a page finds nothing of its own `localStorage`
        // after a restart (what it saves through the kit stays), and keeps its natural size
        pub fn open(slot: &NativeView, url: &str, size: (u32, u32), waker: Option<Waker>, _kept: bool) -> Result<Self, String> {
            helper::Web::open(slot, url, size, waker).map(Self)
        }

        pub fn resize(&self, size: (u32, u32)) {
            self.0.resize(size);
        }

        pub fn zoom(&self, _: f32) {}

        pub fn heard(&self) -> Option<Heard> {
            self.0.heard()
        }

        pub fn tell(&self, script: &str) {
            self.0.tell(script);
        }
    }
}
#[cfg(not(target_os = "linux"))]
mod web {
    use std::sync::mpsc::{Receiver, channel};

    use rune::{NativeView, Waker};
    use snowkite_core::state::workspace::modview::{base, bridge, leaving, stays};

    #[cfg(target_os = "windows")]
    use crate::desktop::webview;
    use crate::desktop::webview::{Heard, POINTS, PRESS, top_only};

    /// Where macOS keeps what the pages save in their own storage, apart from the pages of claude.ai. Each mod has an
    /// address of its own, so its own part of it.
    #[cfg(target_os = "macos")]
    const STORE: [u8; 16] = *b"snowkite-mods-pg";

    pub struct Web {
        pub view: wry::WebView,
        heard: Receiver<Heard>,
    }

    impl Web {
        /// `kept`: what the page saves in its own storage is there at the next start, as in a browser.
        pub fn open(slot: &NativeView, url: &str, size: (u32, u32), waker: Option<Waker>, kept: bool) -> wry::Result<Self> {
            let (send, heard) = channel();
            let say = move |one| {
                if send.send(one).is_ok()
                    && let Some(wake) = &waker
                {
                    wake();
                }
            };
            let own = base(url).to_owned();
            let (said, spoken, stay, left, loaded) = (say.clone(), own.clone(), own.clone(), say.clone(), say.clone());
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
                .with_initialization_script(top_only(POINTS))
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
                .with_navigation_handler(move |to| stays(&to, &stay))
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
                .with_incognito(!kept);
            #[cfg(target_os = "macos")]
            let builder = {
                use wry::WebViewBuilderExtDarwin;
                let builder = builder.with_transparent(true).with_on_web_content_process_terminate_handler(move || say(Heard::Stopped));
                if kept { builder.with_data_store_identifier(STORE) } else { builder }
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

        /// As large as the rest of the window.
        pub fn zoom(&self, by: f32) {
            // a page that is going away keeps its own
            let _ = self.view.zoom(by.into());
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

/// What the proof asks of the real pages (`examples/mod_hidden.rs`).
#[cfg(all(target_os = "macos", debug_assertions))]
impl Pages {
    /// As had by the last drawing of the main window: one never shown may draw nothing more.
    pub(super) fn hold(&mut self, id: &str) {
        let seen = self.drawn.get_mut().get(MAIN).copied().unwrap_or(0);
        self.open.get_mut().entry((MAIN.to_owned(), super::WINDOW.to_owned(), id.to_owned())).or_insert_with(|| Page { shown: true, seen, ..Page::default() });
    }

    /// As no longer drawn.
    pub(super) fn let_go(&mut self, id: &str, pages: &mut modpage::Pages) {
        self.open.get_mut().retain(|(.., of), page| {
            if of == id {
                page.let_go(pages);
            }
            of != id
        });
    }

    pub(super) fn slots(&self) -> Vec<NativeView> {
        self.open.borrow().values().map(|page| page.slot.clone()).collect()
    }

    /// The web view of a mod, once its page loaded.
    pub(super) fn with_view<R>(&self, id: &str, act: impl FnOnce(&wry::WebView) -> R) -> Option<R> {
        let open = self.open.borrow();
        let page = open.iter().find(|((.., of), page)| of == id && page.loaded)?.1;
        page.web.as_ref().map(|web| act(&web.view))
    }

    /// Where each page stands, for a proof that waits in vain.
    pub(super) fn standing(&self) -> Vec<String> {
        let stands =
            |page: &Page| format!("web view {}, holder in a window {}, loaded {}, trouble {}", page.web.is_some(), page.slot.in_window(), page.loaded, page.trouble.is_some());
        self.open.borrow().iter().map(|((.., id), page)| format!("{id}: {}", stands(page))).collect()
    }

    pub(super) fn trouble(&self, id: &str) -> Option<String> {
        self.open.borrow().iter().find(|((.., of), _)| of == id)?.1.trouble.as_ref().map(said)
    }
}

#[cfg(any(test, all(target_os = "macos", debug_assertions)))]
impl Pages {
    pub(super) fn number(&self, id: &str) -> Option<u64> {
        self.open.borrow().iter().find(|((.., of), _)| of == id)?.1.number
    }
}

#[cfg(test)]
impl Pages {
    fn of(&mut self, id: &str) -> &mut Page {
        self.open.get_mut().iter_mut().find(|((.., of), _)| of == id).unwrap_or_else(|| panic!("no page of {id}")).1
    }

    /// The web view of `id`, which a test has not, tells this.
    pub(super) fn pretend(&mut self, id: &str, heard: Heard) {
        self.of(id).pretended.push(heard);
    }

    /// What was told to the page since last asked.
    pub(super) fn told(&mut self, id: &str) -> Vec<serde_json::Value> {
        std::mem::take(&mut self.of(id).told)
    }

    pub(super) fn size(&mut self, id: &str) -> (u32, u32) {
        self.of(id).size
    }

    /// As if its web view had been made longer ago than a page takes.
    pub(super) fn make_late(&mut self, id: &str) {
        self.of(id).opened = Instant::now().checked_sub(PATIENCE * 2);
    }

    pub(super) fn shrunk(&mut self, id: &str) -> Option<f32> {
        self.of(id).shrunk
    }

    pub(super) fn awaits(&mut self, id: &str) -> bool {
        self.of(id).awaited
    }

    pub(super) fn count(&self) -> usize {
        self.open.borrow().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_page_let_go_asks_for_its_holder_again() {
        // it died, or its button tries again: the frame asked about before is not one of the page to come
        let mut page = Page { awaited: true, ..Page::default() };
        page.let_go(&mut modpage::Pages::default());
        assert!(!page.awaited);
    }

    #[cfg(all(target_os = "macos", debug_assertions))]
    #[test]
    fn a_page_held_by_the_proof_stays_in_a_window_already_drawn() {
        let mut pages = Pages::default();
        pages.drawn.get_mut().insert(MAIN.to_owned(), 5);
        pages.hold("clock");
        assert!(!pages.of("clock").undrawn(5));
    }

    #[test]
    fn a_page_shown_small_keeps_to_the_zoom_of_the_window() {
        let page = Page { shrunk: Some(0.5), ..Page::default() };
        assert_eq!((page.drawn_at(1.0), page.drawn_at(1.5)), (0.5, 0.75));
        assert_eq!(Page::default().drawn_at(1.5), 1.5);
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
    fn only_a_page_that_dies_twice_in_a_row_is_left_alone() {
        let (mut page, mut pages, start) = (Page::default(), modpage::Pages::default(), Instant::now());
        page.died(start, &mut pages);
        assert!(page.trouble.is_none());
        page.died(start + AGAIN * 2, &mut pages);
        assert!(page.trouble.is_none(), "long after");
        page.died(start + AGAIN * 2 + AGAIN / 2, &mut pages);
        assert!(page.trouble.is_some());
    }
}
