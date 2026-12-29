//! The session's browsers in place of its thread, picked above the page: `BrowserView` of
//! `src/command/BrowserView.tsx`, with its bar, and what the session saw in the user's own Chrome.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::{Cursor, Cx, El, Key, Mods, Pixels, SurfaceFit, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::net::files::attachment;
use snowkite_core::protocol::{AccountsBrowser, BrowserAction, BrowserFormat, BrowserState, ClientMessage, Preferences, Session};
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::rules::simulator::SIMULATOR_LANE;
use snowkite_core::state::workspace::lanes::{CHROME_LANE, SHARED_LANE, accounts_browser_of_lane, accounts_lanes, browser_lanes, shown_lane, testers_at_work, used_accounts_lane};
use snowkite_core::state::workspace::picture::decode;
use snowkite_core::state::workspace::reach_of;
use snowkite_core::words::t;

use super::pointing;
use super::screen::{Seat, Spot, browser_of, machine_of, note, said, screen, session_of, tab_of};
use crate::Snowkite;
use crate::icons;
use crate::kit::frames::{line, view_bar};
use crate::kit::{Button, Field, Tone, digits, icon_button};
use crate::screens::accounts::agents::{node_text, recheck};
use crate::screens::conversation::thread::clock;
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::shared::marks::can;
use crate::theme::sizes;

/// The address bar of a browser on screen: the address of its page, or what is typed over it.
#[derive(Default)]
pub(super) struct Address {
    edit: TextEdit,
    typing: bool,
    entered: bool,
}

impl Address {
    /// The whole address is chosen once the field was entered: after the press that did, which puts a caret in it.
    pub fn poll(&mut self) -> bool {
        let entered = std::mem::take(&mut self.entered);
        if entered {
            (self.edit.anchor, self.edit.focus) = (0, self.edit.text.len());
        }
        entered
    }

    #[cfg(test)]
    pub fn text(&self) -> &str {
        &self.edit.text
    }
}

/// The last screenshot of the user's Chrome.
pub(super) struct Shot {
    path: String,
    pixels: Pixels,
    failed: Arc<AtomicBool>,
}

/// One of the session's browsers to pick from.
pub(super) struct Lane {
    pub lane: u64,
    pub name: String,
    title: Option<String>,
    pub running: bool,
    /// its tester is at work
    live: bool,
    /// the one of the user's accounts the session uses
    current: bool,
}

impl Lane {
    /// The session's simulator, among its browsers. `acts`: its agent is at work in it.
    pub fn of_simulator(name: &str, device: &str, acts: bool) -> Self {
        Self { lane: SIMULATOR_LANE, name: name.to_owned(), title: Some(device.to_owned()), running: true, live: acts, current: false }
    }
}

/// The browser of the user's accounts the session uses: its own choice, else the setting's.
fn used_browser(app: &Snowkite, session: &Session) -> AccountsBrowser {
    let store = &app.state.store;
    let set = |preferences: Option<&Preferences>| preferences.and_then(|preferences| preferences.accounts_browser.clone());
    let own = session.accounts_browser.clone();
    own.or_else(|| set(store.home(session.machine.as_deref()).preferences.as_deref())).or_else(|| set(store.preferences())).unwrap_or(AccountsBrowser::Shared)
}

/// The session's browsers: its own always, those of the user's accounts with it. `live_only`: without the user's Chrome,
/// whose page Snowkite does not show live.
pub(super) fn lanes(app: &Snowkite, session: &Session, live_only: bool) -> Vec<Lane> {
    let words = &t().session.browser;
    let running = app.state.workspace.browsers.lanes_of(&session.id);
    let used = used_accounts_lane(&used_browser(app, session));
    let mut accounts = accounts_lanes(session.untrusted, app.state.store.home(session.machine.as_deref()).browser_available);
    if live_only || !provider_can(session.provider.as_ref().map(AsRef::as_ref), Capability::Chrome) {
        accounts.retain(|lane| *lane != CHROME_LANE);
    }
    let at_work = testers_at_work(&session.subagents);
    let lane_of = |lane: u64| {
        let (name, title) = match lane {
            SHARED_LANE => (words.shared.to_owned(), Some(words.shared_title)),
            CHROME_LANE => (words.chrome.to_owned(), Some(words.chrome_title)),
            0 => (words.own.to_owned(), Some(words.own_title)),
            _ => ((words.tester)(lane as f64), None),
        };
        let current = accounts.contains(&lane) && lane == used;
        let title = title.map(|title| if current { format!("{title} · {}", words.in_use) } else { title.to_owned() });
        Lane { lane, name, title, running: running.contains(&lane) || (lane == CHROME_LANE && session.chrome.is_some()), live: at_work.contains(&lane), current }
    };
    browser_lanes(&running, &accounts).into_iter().map(lane_of).collect()
}

/// A browser's name, pressed when it is the one shown.
pub(super) fn lane_button(app: &Snowkite, key: String, lane: &Lane, shown: bool, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    let c = &app.look.theme.colors;
    // one that does not run stays muted, shown or pointed at
    let ink = if shown && lane.running { c.text } else { c.text_muted };
    let dot = (lane.live || lane.current).then(|| {
        let dot = el().size(6.0, 6.0).radius(3.0).fill(if lane.live { c.working } else { c.accent });
        if lane.live { dot.looping(rune::LoopSpec::opacity(1.4, 0.0, 0.3, 1.0)) } else { dot }
    });
    let name = text(lane.name.clone()).font(sizes::LABEL).color(ink).group_color(if lane.running { c.text } else { ink }).nowrap();
    let mut body = row().key(key).h(sizes::HEIGHT_SMALL).px(8.0).gap(4.0).items_center().radius(sizes::RADIUS_MD);
    body = body.hover_group().cursor(Cursor::Pointer).focus_ring(2.0, 0.0, c.focus).children(dot).child(name);
    body = if shown { body.fill(c.field).border(1.0, c.line) } else { body.hover_fill(c.field) };
    let mut button = headless::Button::new(body).label(lane.name.clone()).on_press(press);
    if let Some(title) = &lane.title {
        button = button.description(title.clone());
    }
    let button = button.build().role("tab").a11y_selected(shown);
    match &lane.title {
        Some(title) => button.help(title.clone()),
        None => button,
    }
}

/// Asks the session's browser something. False when it could not leave, and why is said.
pub(super) fn ask(app: &mut Snowkite, session: &str, lane: u64, action: BrowserAction, tx: &mut Tx) -> bool {
    let message = ClientMessage::Browser { session_id: session.to_owned(), lane, action };
    app.act(tx, |desk| desk.send(&message))
}

/// The same, for a button: what it could not do is said already.
fn tell(app: &mut Snowkite, session: &str, lane: u64, action: BrowserAction, tx: &mut Tx) {
    ask(app, session, lane, action, tx);
}

/// The format the shown page looks like: its agent may have resized it since the one picked. A phone's is under 768 wide.
pub(super) fn shown_format(browser: &BrowserState) -> BrowserFormat {
    match &browser.size {
        Some(size) if size.width < 768.0 => BrowserFormat::Mobile,
        Some(_) => BrowserFormat::Desktop,
        None => browser.format.clone(),
    }
}

fn other_format(format: Option<&BrowserFormat>) -> BrowserFormat {
    if format == Some(&BrowserFormat::Mobile) { BrowserFormat::Desktop } else { BrowserFormat::Mobile }
}

/// Whether the browser's pages lay out for a phone's screen, or for a computer's (1920 × 1080).
pub(super) fn format_switch(app: &Snowkite, key: &str, session: &str, lane: u64) -> El {
    let words = &t().session.browser;
    let format = browser_of(app, session, lane).map(shown_format);
    let phone = format == Some(BrowserFormat::Mobile);
    let (session, next) = (session.to_owned(), other_format(format.as_ref()));
    let button = Button::new(format!("{key}-mobile"), words.mobile).tone(Tone::Quiet).small().help(if phone { words.mobile_title } else { words.desktop_title });
    let button = button.pressed(phone).disabled(format.is_none());
    button.on_press(move |app: &mut Snowkite, tx: &mut Tx| tell(app, &session, lane, BrowserAction::Format { format: next.clone() }, tx)).build(&app.look.theme)
}

/// What a session's browser view shows: its lane, among those there are.
pub(super) fn lane_of(app: &Snowkite, session: &Session, lanes: &[Lane]) -> u64 {
    let chosen = app.state.desk.ui().lanes.get(&session.id).copied().unwrap_or(0);
    let running: Vec<u64> = lanes.iter().filter(|each| each.running).map(|each| each.lane).collect();
    let accounts: Vec<u64> = lanes.iter().map(|each| each.lane).filter(|lane| accounts_browser_of_lane(*lane).is_some()).collect();
    shown_lane(chosen, &running, &accounts)
}

/// The browser of the session that was picked among its tabs, in place of its thread.
pub(super) fn view(app: &Snowkite, session: &Session, draft: Option<&str>, cx: &mut Cx<Snowkite>) -> El {
    let lanes = lanes(app, session, false);
    let lane = lane_of(app, session, &lanes);
    let picker = col().w_full().children(lane_row(app, session, &lanes, lane)).children(accounts_switch(app, session, lane));
    let shown = if lane == CHROME_LANE { chrome(app, session, picker) } else { browser(app, session, lane, picker, draft, cx) };
    // another browser is another pane: what is typed and what is seen are its own
    shown.key(format!("browser-{}-{lane}", session.id)).w_full().h_full().grow(1.0).min_h(0.0)
}

/// The session's browsers by name above the page, the one shown pressed. One alone leaves nothing to pick.
fn lane_row(app: &Snowkite, session: &Session, lanes: &[Lane], shown: u64) -> Option<El> {
    if lanes.len() < 2 {
        return None;
    }
    let names = lanes.iter().map(|each| {
        let (id, picked) = (session.id.clone(), each.lane);
        let key = format!("panel-lane-{}-{picked}", session.id);
        let again = key.clone();
        let press = move |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.show_lane(&id, picked));
            // the row comes with the other browser's pane: the keyboard stays on the name
            tx.focus(again.clone(), tx.by_keys());
        };
        let name = lane_button(app, key.clone(), each, picked == shown, press);
        if picked != shown {
            return name;
        }
        // a row drawn anew starts at its first name: the one shown is brought back in sight
        name.on_mount(move |_: &mut Snowkite, tx: &mut Tx| tx.scroll_into_view(key.clone()))
    });
    let row = row().key("panel-lanes").role("tablist").label(t().session.browser.lanes).focus_group().scroll_x();
    let row = row.w_full().px(8.0).py(4.0).gap(4.0).items_center().children(names);
    Some(col().w_full().child(row).child(line(&app.look.theme)))
}

/// Over a browser of the user's accounts the session does not use: which one it uses, and the button that switches it to
/// this one.
fn accounts_switch(app: &Snowkite, session: &Session, lane: u64) -> Option<El> {
    let (theme, words) = (&app.look.theme, &t().session.browser);
    let shown = accounts_browser_of_lane(lane)?;
    let used = used_browser(app, session);
    if shown == used || !can(&app.state.store, "accountsBrowser", session.machine.as_deref()) {
        return None;
    }
    let uses = if used == AccountsBrowser::Chrome { words.uses_chrome } else { words.uses_shared };
    let id = session.id.clone();
    let button = Button::new("use-here", words.use_here).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        let message = ClientMessage::AccountsBrowser { session_id: id.clone(), browser: shown.clone() };
        app.act(tx, |desk| desk.send(&message));
    });
    let uses = text(uses).font(sizes::SMALL).color(theme.colors.text_muted).wrap().grow(1.0).min_w(0.0);
    Some(col().w_full().child(row().w_full().px(12.0).py(4.0).gap(8.0).items_center().child(uses).child(button.build(theme))).child(line(theme)))
}

/// An address that is only read.
fn address_shown(app: &Snowkite, words: &str, whole: Option<&str>) -> El {
    let c = &app.look.theme.colors;
    let words = text(words.to_owned()).key("address-words").font(sizes::BODY).color(c.text_muted).truncate().min_w(0.0).shrink();
    let body = row().key("address-shown").grow(1.0).min_w(0.0).h(sizes::BADGE).px(12.0).items_center().radius(sizes::RADIUS_MD).fill(c.shade_2).child(words);
    match whole {
        Some(whole) => body.help(whole.to_owned()),
        None => body,
    }
}

/// The user's own Chrome: the page the agent last worked on there, and the last screenshot it took.
fn chrome(app: &Snowkite, session: &Session, picker: El) -> El {
    let (theme, words) = (&app.look.theme, &t().session.browser);
    let c = &theme.colors;
    let seen = session.chrome.as_ref();
    let picture = seen.and_then(|seen| seen.picture.as_ref());
    let time = seen.map(|seen| digits(text(clock(app, seen.at)).font(sizes::SMALL).color(c.text_muted)).px(4.0));
    let address = address_shown(app, seen.map_or(words.chrome_idle, |seen| &seen.url), seen.map(|seen| seen.url.as_str()));
    let shot = app.browser.shots.get(&session.id);
    let shown = match picture {
        Some(_) if shot.is_none_or(|shot| !shot.failed.load(Ordering::Relaxed)) => {
            let title = seen.map(|seen| seen.title.clone()).unwrap_or_default();
            let place = el().key("chrome-picture").absolute(0.0, 0.0).w_full().h_full().role("image").label(title);
            match shot {
                Some(shot) => place.pixels_fit(&shot.pixels, SurfaceFit::Fit),
                None => place,
            }
        }
        _ => note("note", said(app, if seen.is_some() { words.chrome_no_picture } else { words.chrome_empty }), None),
    };
    let caption = match (picture, seen) {
        (Some(picture), Some(seen)) if picture.url != seen.url => (words.chrome_older_picture)(&picture.url, &clock(app, picture.at)),
        _ => words.chrome_caption.to_owned(),
    };
    let (id, left) = (session.id.clone(), session.id.clone());
    col()
        .role("region")
        .label(words.chrome)
        .on_mount(move |app: &mut Snowkite, _: &mut Tx| {
            // until it leaves the screen, its screenshots are fetched as they come
            app.browser.chrome.insert(id.clone());
            fetch_shots(app);
        })
        .on_unmount(move |app: &mut Snowkite, _: &mut Tx| {
            app.browser.chrome.remove(&left);
            app.browser.shots.remove(&left);
        })
        .child(view_bar([Some(address), time].into_iter().flatten(), theme))
        .child(picker)
        .child(el().w_full().grow(1.0).min_h(0.0).fill(c.shade_2).clip_corners([0.0; 4]).child(shown))
        .child(line(theme))
        .child(text(caption).font(sizes::SMALL).color(c.text_muted).wrap().w_full().px(12.0).py(4.0))
}

/// Fetches the screenshots shown and not there yet.
pub(super) fn fetch_shots(app: &mut Snowkite) {
    for id in app.browser.chrome.clone() {
        let picture = session_of(app, &id).and_then(|session| session.chrome.as_ref()?.picture.as_ref());
        let (Some(path), Some(link)) = (picture.map(|picture| attachment(&id, &picture.name)), app.link.clone()) else { continue };
        if app.browser.shots.get(&id).is_some_and(|shot| shot.path == path) {
            continue;
        }
        let shot = Shot { path: path.clone(), pixels: Pixels::new(), failed: Arc::default() };
        let (drawn, failed, waker) = (shot.pixels.clone(), shot.failed.clone(), app.waker.clone());
        std::thread::spawn(move || {
            let bytes = futures::executor::block_on(link.fetch(path)).ok().and_then(Result::ok);
            match bytes.and_then(|bytes| decode(&bytes, Vec::new()).ok()) {
                Some(frame) => drop(drawn.replace(frame.width, frame.height, frame.rgba)),
                None => failed.store(true, Ordering::Relaxed),
            }
            if let Some(wake) = waker {
                wake();
            }
        });
        app.browser.shots.insert(id, shot);
    }
}

/// Writes the address of the page shown, unless one is being typed.
pub(super) fn follow_address(app: &mut Snowkite) {
    let keys: Vec<(String, u64)> = app.browser.addresses.keys().cloned().collect();
    for key in keys {
        let url = browser_of(app, &key.0, key.1).and_then(tab_of).map(|tab| tab.url.as_str()).filter(|url| *url != "about:blank").unwrap_or_default().to_owned();
        if let Some(address) = app.browser.addresses.get_mut(&key).filter(|address| !address.typing && address.edit.text != url) {
            address.edit.replace_text(url);
        }
    }
}

/// The address goes to the browser. One that could not leave stays as it was typed.
fn go(app: &mut Snowkite, session: &str, lane: u64, tx: &mut Tx) {
    let typed = app.browser.addresses.get(&(session.to_owned(), lane)).map(|address| address.edit.text.clone()).unwrap_or_default();
    if !typed.trim().is_empty() && !ask(app, session, lane, BrowserAction::Navigate { url: typed }, tx) {
        return;
    }
    tx.blur();
    left(app, session, lane);
}

fn left(app: &mut Snowkite, session: &str, lane: u64) {
    if let Some(address) = app.browser.addresses.get_mut(&(session.to_owned(), lane)) {
        address.typing = false;
    }
    follow_address(app);
}

/// One browser of the session: a row with its address, its pages and the rest in menus, then the page.
fn browser(app: &Snowkite, session: &Session, lane: u64, picker: El, draft: Option<&str>, cx: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().session.browser);
    let id = &session.id;
    let browser = browser_of(app, id, lane);
    let available = app.state.store.home(machine_of(app, id)).browser_available;
    // a machine may let this computer watch the page only
    let drives = can(&app.state.store, "browser", session.machine.as_deref());
    let mut inside = vec![];
    if drives {
        let act = |key: &str, name: &'static str, icon: El, action: BrowserAction| {
            let id = id.clone();
            let button = icon_button(key, name, icon).disabled(browser.is_none());
            button.on_press(move |app: &mut Snowkite, tx: &mut Tx| tell(app, &id, lane, action.clone(), tx)).build(theme)
        };
        inside.push(
            row()
                .child(act("back", words.back, icons::chevron_left(), BrowserAction::Back))
                .child(act("forward", words.forward, icons::chevron_right(), BrowserAction::Forward))
                .child(act("reload", words.reload, icons::refresh(), BrowserAction::Reload)),
        );
        inside.push(address(app, id, lane, available));
    } else {
        let tab = browser.and_then(tab_of);
        let title = tab.map(|tab| if tab.title.is_empty() { tab.url.as_str() } else { tab.title.as_str() }).filter(|title| !title.is_empty());
        inside.push(address_shown(app, title.unwrap_or(words.address_placeholder), tab.map(|tab| tab.url.as_str())));
    }
    let points = can(&app.state.store, "pointElement", session.machine.as_deref());
    inside.extend(draft.filter(|_| points).map(|draft| {
        let (spot, draft) = (Spot::new(Seat::Panel, id, lane), draft.to_owned());
        let on = pointing::is_on(app, &spot);
        let blank = browser.and_then(tab_of).is_none_or(|tab| tab.url == "about:blank");
        let button = icon_button("point", words.point, icons::point()).disabled(blank).on_press(move |app: &mut Snowkite, tx: &mut Tx| pointing::toggle(app, &spot, &draft, tx));
        if on { button.build(theme).fill(theme.colors.tint_2) } else { button.build(theme) }
    }));
    inside.extend(browser.filter(|browser| browser.tabs.len() > 1).map(|browser| {
        let c = &theme.colors;
        let count = digits(text(browser.tabs.len().to_string()).font(TextStyle::new(10.0, sizes::SEMIBOLD).lh(10.0))).color(c.text_secondary);
        let count = row().min_w(16.0).h(16.0).shrink_by(0.0).px(3.0).center().radius(4.0).border(1.25, c.text_secondary).child(count);
        let id = id.clone();
        // the icon of a button is 14 points: the count goes a little over
        let button = icon_button("pages", words.tabs, row().center().child(count)).build(theme);
        menu_under("browser-pages", button, move |app| pages_menu(app, &id, lane))
    }));
    let of = id.clone();
    inside.push(menu_under("browser-more", icon_button("more", words.more, icons::more()).build(theme), move |app| more_menu(app, &of, lane)));
    let page = screen(app, &Spot::new(Seat::Panel, id, lane), [0.0; 4], cx);
    let (at, gone) = ((id.clone(), lane), (id.clone(), lane));
    col()
        .role("region")
        .label(words.label)
        .on_mount(move |app: &mut Snowkite, _: &mut Tx| {
            app.browser.addresses.entry(at.clone()).or_default();
            follow_address(app);
        })
        .on_unmount(move |app: &mut Snowkite, _: &mut Tx| drop(app.browser.addresses.remove(&gone)))
        .child(view_bar(inside, theme))
        .child(picker)
        .children(node_note(app, session, lane))
        .child(page)
}

/// Why the session's agent cannot drive the browser shown: its computer has a Chrome, and no recent Node. The page
/// below stays the user's.
fn node_note(app: &Snowkite, session: &Session, lane: u64) -> Option<El> {
    let (theme, words) = (&app.look.theme, &t().session.browser);
    let store = &app.state.store;
    let machine = session.machine.as_deref();
    let home = store.home(machine);
    let lacks = home.browser_available && home.needs_node.iter().any(|each| each == "browser");
    if !lacks || reach_of(store, machine).is_none() || (lane != 0 && lane != SHARED_LANE) {
        return None;
    }
    let why = match machine {
        Some(id) => (words.needs_node_on)(store.machine(id).map_or(id, |machine| machine.listed.name.as_str())),
        None => words.needs_node.to_owned(),
    };
    // a linked machine is checked again in its own Snowkite
    let again = (machine.is_none() && can(store, "checkSetup", None)).then(|| recheck(app, "browser-recheck").small().build(theme));
    let why = col().grow(1.0).flex_basis(0.0).min_w(0.0).role("status").child(node_text(&why, sizes::SMALL, theme));
    let note = row().key("browser-node").w_full().px(12.0).py(4.0).gap(8.0).items_center().child(why).children(again);
    Some(col().w_full().child(note).child(line(theme)))
}

fn address(app: &Snowkite, id: &str, lane: u64, available: bool) -> El {
    let words = &t().session.browser;
    let at = (id.to_owned(), lane);
    let edit = app.browser.addresses.get(&at).map(|address| address.edit.clone()).unwrap_or_default();
    let (kept, sent, typed) = (at.clone(), at.clone(), at);
    let field = Field::new("address", words.address, &edit)
        .placeholder(words.address_placeholder)
        .disabled(!available)
        .on_edit(move |app: &mut Snowkite| &mut app.browser.addresses.entry(kept.clone()).or_default().edit)
        .on_submit(move |app: &mut Snowkite, tx| go(app, &sent.0, sent.1, tx))
        .on_key(|_: &mut Snowkite, event, tx| {
            let leaves = event.key == Key::Escape && event.mods == Mods::NONE;
            if leaves {
                tx.blur();
            }
            leaves
        })
        .build(&app.look.theme);
    // the page's address comes back when it is left
    row().grow(1.0).min_w(96.0).child(field).on_focus_within_change(move |app: &mut Snowkite, within, _: &mut Tx| {
        if !within {
            left(app, &typed.0, typed.1);
        } else if let Some(address) = app.browser.addresses.get_mut(&typed) {
            (address.typing, address.entered) = (true, true);
        }
    })
}

/// The pages open in the browser, and closing the one shown. A row with an icon shows there that it is the one chosen.
fn pages_menu(app: &Snowkite, id: &str, lane: u64) -> MenuItems {
    let words = &t().session.browser;
    let title = |title: &str| if title.is_empty() || title == "about:blank" { words.untitled.to_owned() } else { title.to_owned() };
    let menu = MenuItems::new(words.tabs).min_width(184.0).max_width(420.0);
    let Some(browser) = browser_of(app, id, lane) else { return menu };
    let does = |action: BrowserAction| {
        let id = id.to_owned();
        move |app: &mut Snowkite, tx: &mut Tx| tell(app, &id, lane, action.clone(), tx)
    };
    let menu = browser.tabs.iter().enumerate().fold(menu, |menu, (at, tab)| {
        let shown = Some(&tab.id) == browser.active.as_ref();
        menu.item(
            Item::new(title(&tab.title))
                .key(format!("browser-page-{at}"))
                .icon(if shown { icons::check() } else { icons::globe() })
                .radio(shown)
                .on_select(does(BrowserAction::Tab { id: tab.id.clone() })),
        )
    });
    match tab_of(browser) {
        Some(tab) => {
            let close = Item::new((words.close_tab)(&title(&tab.title))).key("browser-page-close").icon(icons::close()).apart(true);
            menu.item(close.on_select(does(BrowserAction::CloseTab { id: tab.id.clone() })))
        }
        None => menu,
    }
}

/// What is not on the bar: the phone's screen, the floating window, closing the browser.
fn more_menu(app: &Snowkite, id: &str, lane: u64) -> MenuItems {
    let words = &t().session.browser;
    let format = browser_of(app, id, lane).filter(|_| can(&app.state.store, "browser", machine_of(app, id))).map(shown_format);
    let mut menu = MenuItems::new(words.more).min_width(184.0);
    if let Some(format) = &format {
        let (id, next) = (id.to_owned(), other_format(Some(format)));
        let on = *format == BrowserFormat::Mobile;
        let phone = Item::new(words.mobile).key("browser-mobile").icon(if on { icons::check() } else { icons::phone() }).radio(on);
        menu = menu.item(phone.on_select(move |app, tx| tell(app, &id, lane, BrowserAction::Format { format: next.clone() }, tx)));
    }
    let of = id.to_owned();
    let pip = Item::new(words.pip).key("browser-pip").icon(icons::pip()).disabled(!app.state.store.home(machine_of(app, id)).browser_available);
    menu = menu.item(pip.on_select(move |app, tx| app.act(tx, |desk| desk.open_pip(&of, lane))));
    if format.is_some() {
        let id = id.to_owned();
        let stop = Item::new(words.close).key("browser-stop").icon(icons::power()).danger(true);
        menu = menu.item(stop.on_select(move |app, tx| tell(app, &id, lane, BrowserAction::Stop, tx)));
    }
    menu
}
