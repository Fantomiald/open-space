//! The page of the tools (`src/command/AddonsPage.tsx`, `ToolsTab.tsx`, `ToolPanel.tsx`): the MCP servers the agents may
//! use, their catalogue, the connections of each.

mod add;
mod connections;
mod logo;
mod map;
mod panel;
mod read;
mod view;

#[cfg(test)]
mod tests;

pub use self::connections::{note, problem};
pub use self::view::{stated, waiting};

use std::collections::BTreeMap;

use rune::{Cx, El, Key, KeyEvent, Mods, ScrollSpec, Shadow, TextEdit, TextStyle, Transition, Tx, col, row, text};
use snowkite_core::protocol::{ClientMessage, ConnectionDo, Preferences};
use snowkite_core::rules::tools::CatalogTool;
use snowkite_core::state::Change;
use snowkite_core::state::desk::{AddonsPage, View};
use snowkite_core::state::store::{Connection, scope};
use snowkite_core::words::t;

use crate::kit::{Copied, frames};
use crate::theme::sizes;
use crate::{MAIN, Place, Snowkite, keys};

#[derive(Default)]
pub struct ToolsPage {
    query: TextEdit,
    /// the tool in the panel, by its key ([`snowkite_core::state::tools::ShownTool`])
    opened: Option<String>,
    /// it was there: the panel closes when it is not any more
    seen: bool,
    /// uninstalling was pressed once
    sure: bool,
    /// the connection whose name is typed
    renaming: Option<(String, TextEdit)>,
    /// whose connection is being chosen
    choosing: Option<String>,
    /// the server being added
    adding: Option<add::Adding>,
    copied: BTreeMap<String, Copied>,
    logo: logo::Reading,
    wires: map::Wires,
    /// with how many accounts the tools were asked for, while the server is there
    asked: Option<usize>,
}

impl Place for ToolsPage {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        view::page(app, cx)
    }

    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let here = cx.window_key().is_none_or(|key| key == MAIN) && shows(app);
        app.tools_page.adding.as_ref().filter(|_| here).map(|adding| add::dialog(app, adding, cx))
    }

    fn changed(app: &mut Snowkite, _: &Change, tx: &mut Tx) {
        if app.state.desk.ui().addons != Some(AddonsPage::Tools) {
            // a picture being read is still for the server it was chosen for
            let logo = std::mem::take(&mut app.tools_page.logo);
            app.tools_page = Self { logo: logo.left(), ..Self::default() };
            return;
        }
        follow_panel(app);
        app.tools_page.wires.start(tx);
        let there = app.state.store.connection() == Connection::Live && scope::can(app.state.store.scope(), "tools", None);
        let now = there.then(|| app.state.accounts.accounts().len());
        if std::mem::replace(&mut app.tools_page.asked, now) != now && there {
            tell(app, &ClientMessage::Tools { again: false, list: false }, tx);
            tell(app, &ClientMessage::Forges, tx);
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        if tx.window_key().is_some_and(|key| key != MAIN) {
            return false;
        }
        app.tools_page.wires.follow(now, tx);
        let mut changed = logo::poll(app, tx);
        for copied in app.tools_page.copied.values_mut() {
            changed |= copied.poll(now);
        }
        changed
    }

    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        let page = &app.tools_page;
        // what is over the page has its own Escape
        if tx.window_key().is_some_and(|key| key != MAIN) || !shows(app) || page.adding.is_some() || page.choosing.is_some() || keys::dialog(app) {
            return false;
        }
        match &event.key {
            Key::Escape if page.renaming.is_none() && page.seen => {
                close_panel(app);
                true
            }
            Key::Text(typed) if typed == "/" && event.mods == (Mods { shift: event.mods.shift, ..Mods::default() }) && !tx.text_focused() => {
                tx.focus("tools-search", true);
                true
            }
            _ => false,
        }
    }
}

/// Whether the page is what the main window shows.
fn shows(app: &Snowkite) -> bool {
    let ui = app.state.desk.ui();
    ui.addons == Some(AddonsPage::Tools) && !ui.settings_open && ui.mod_page.is_none() && ui.view == View::Focus
}

/// Sends it; false, said to the user, when it cannot leave.
fn tell(app: &mut Snowkite, message: &ClientMessage, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(message))
}

/// Asks for a change of the settings.
fn keep(app: &mut Snowkite, preferences: Preferences, tx: &mut Tx) -> bool {
    tell(app, &ClientMessage::Preferences { preferences: Box::new(preferences) }, tx)
}

fn turn_github(app: &mut Snowkite, on: bool, tx: &mut Tx) {
    let mut forges = read::preferences(app).forges.clone().unwrap_or_default();
    forges.insert("github".to_owned(), on);
    keep(app, Preferences { forges: Some(forges), ..Preferences::default() }, tx);
}

/// Signs in to a tool of the catalogue: the server opens the browser on the service's own page.
fn install(app: &mut Snowkite, tool: &'static CatalogTool, tx: &mut Tx) {
    if tool.url.is_none() {
        return turn_github(app, true, tx);
    }
    let accounts = app.state.accounts.accounts();
    let account = (tool.claude_only && accounts.len() < 2).then(|| accounts.first().map(|one| one.id.clone()).unwrap_or_default());
    tell(app, &ClientMessage::AddTool { tool: tool.id.to_owned(), account }, tx);
}

fn connect(app: &mut Snowkite, id: &str, what: ConnectionDo, tx: &mut Tx) {
    tell(app, &ClientMessage::Connection { id: id.to_owned(), r#do: what }, tx);
}

fn sign_in(app: &mut Snowkite, name: &str, account: &str, tx: &mut Tx) {
    tell(app, &ClientMessage::ServerLogin { name: name.to_owned(), account: account.to_owned() }, tx);
}

fn open_panel(app: &mut Snowkite, key: &str) {
    if app.tools_page.opened.as_deref() != Some(key) {
        close_panel(app);
        app.tools_page.opened = Some(key.to_owned());
        follow_panel(app);
    }
}

fn close_panel(app: &mut Snowkite) {
    let page = &mut app.tools_page;
    (page.opened, page.seen, page.sure, page.renaming, page.choosing) = (None, false, false, None, None);
    page.logo.forget_trouble();
}

/// Closes the panel of a tool that is gone, and drops the name of a connection that is.
fn follow_panel(app: &mut Snowkite) {
    let Some(opened) = app.tools_page.opened.clone() else { return };
    let page = read::Page::new(app);
    let shown = page.shown(&opened);
    let there = shown.is_some() || page.waits_for(&opened);
    let renamed = app.tools_page.renaming.as_ref().is_some_and(|(id, _)| shown.and_then(|one| one.connected).is_some_and(|tool| tool.connections.iter().any(|one| one.id == *id)));
    if !renamed {
        app.tools_page.renaming = None;
    }
    if there {
        app.tools_page.seen = true;
    } else if app.tools_page.seen {
        close_panel(app);
    }
}

/// How wide what the page shows may be, the panel beside it left out, and whether the panel takes its place.
#[derive(Clone, Copy)]
pub struct Room {
    pub width: f32,
    pub panel: f32,
    pub alone: bool,
}

/// The rail and what is around a page: until the page was laid out once.
const AROUND: f32 = 72.0;

pub fn room(panel: bool, cx: &Cx<Snowkite>) -> Room {
    let window = cx.window_width();
    let side = if window <= 1120.0 { 336.0 } else { 376.0 };
    let alone = window <= 960.0;
    let whole = cx.layout_size("addons").map_or(window - AROUND, |[width, _]| width);
    let width = if panel && !alone { whole - side - sizes::GAP } else { whole };
    Room { width, panel: side, alone }
}

impl Room {
    /// How many tiles are side by side.
    pub fn columns(self) -> usize {
        match self.width {
            width if width <= 640.0 => 1,
            width if width <= 960.0 => 2,
            _ => 3,
        }
    }

    pub fn narrow(self) -> bool {
        self.width <= 640.0
    }
}

fn frame(app: &Snowkite, key: &str) -> El {
    let c = &app.look.theme.colors;
    let light = Shadow { x: 0.0, y: 1.0, blur: 0.0, spread: 0.0, color: c.tint_1, inset: true };
    frames::pane(app, key).h_full().min_w(0.0).min_h(0.0).box_shadow(light)
}

/// The frame of the page of the tools and of that of the mods: the title and the button at its right, the content that
/// scrolls, and the panel of what is picked, beside it, which Escape closes (the `key` of the page).
pub fn shell(app: &Snowkite, title: &str, action: Option<El>, panel: Option<El>, content: El, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let room = room(panel.is_some(), cx);
    let said = text(title.to_owned()).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).tracking(-0.01 * sizes::TEXT_MD)).color(c.text).truncate().role("heading");
    let head = row().w_full().h(48.0).shrink_by(0.0).pl(16.0).pr(10.0).gap(12.0).items_center().fill(c.head).child(said.grow(1.0).min_w(0.0)).children(action);
    let side = if room.narrow() { (16.0, 32.0) } else { (32.0, 48.0) };
    let content = col().w_full().max_w(1080.0).px(side.0).pb(side.1).child(content);
    let content = col().key("addons-scroll").w_full().grow(1.0).min_h(0.0).items_center().scroll(ScrollSpec::default()).child(content);
    let main = (!room.alone || panel.is_none()).then(|| frame(app, "addons-main").key("addons-main").grow(1.0).w(0.0).child(head).child(frames::line(theme)).child(content));
    let panel = panel.map(|panel| {
        let card = frame(app, "addons-panel").key("addons-panel").child(panel);
        let comes = Transition::asymmetric(Transition::offset(16.0, 0.0).combined(Transition::opacity()), Transition::identity());
        let card = if cx.is_reduced_motion() { card.transition(Transition::identity()) } else { card.transition(comes).transition_motion(sizes::ease(0.26), sizes::ease(0.26)) };
        if room.alone { card } else { card.w(room.panel).shrink_by(0.0) }
    });
    row().key("addons").w_full().h_full().gap(sizes::GAP).role("region").label(title.to_owned()).children(main).children(panel)
}

/// The words of the page.
fn words() -> &'static snowkite_core::words::Addons {
    &t().addons
}
