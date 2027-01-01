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
pub use self::read::runner_badge;
pub use self::view::stated;

use std::collections::BTreeMap;

use rune::{Cx, El, Key, KeyEvent, Mods, TextEdit, Tx};
use snowkite_core::protocol::{ClientMessage, ConnectionDo, Preferences};
use snowkite_core::rules::tools::CatalogTool;
use snowkite_core::state::Change;
use snowkite_core::state::desk::{AddonsPage, View};
use snowkite_core::state::store::{Connection, scope};
use snowkite_core::words::t;

use crate::kit::Copied;
use crate::{MAIN, Place, Snowkite, keys};

#[derive(Default)]
pub struct ToolsPage {
    query: TextEdit,
    /// the tool named, the address or the command pasted in the field over them
    asked_for: TextEdit,
    /// only those that answer
    connected_only: bool,
    /// of the tools to connect, by its place
    kind: usize,
    /// the tool in the panel, by its key ([`snowkite_core::state::tools::ShownTool`])
    opened: Option<String>,
    /// it was there: the panel closes when it is not any more
    seen: bool,
    /// uninstalling was pressed once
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
        if tx.window_key().is_some_and(|key| key != MAIN) || !shows(app) || page.choosing.is_some() || keys::dialog(app) {
            return false;
        }
        match &event.key {
            Key::Escape if page.renaming.is_none() && (page.seen || page.adding.is_some()) => {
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
    if app.tools_page.opened.as_deref() != Some(key) || app.tools_page.adding.is_some() {
        close_panel(app);
        app.tools_page.opened = Some(key.to_owned());
        follow_panel(app);
    }
}

fn close_panel(app: &mut Snowkite) {
    let page = &mut app.tools_page;
    (page.opened, page.seen, page.renaming, page.choosing, page.adding) = (None, false, None, None, None);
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

/// The words of the page.
fn words() -> &'static snowkite_core::words::Addons {
    &t().addons
}
