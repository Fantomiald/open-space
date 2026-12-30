//! What connects a mod to its service (`src/command/ModConnect.tsx`): the dialog that says what the mod may do, the same
//! choice in the place of the page of a mod not connected yet, and the account in the head of its window. The user
//! agrees to it here, never the mod's page, which only asks for the dialog.

mod ways;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use rune::{Cx, El, TextEdit, Tx, el};
use snowkite_core::protocol::{ClientMessage, ConnectionDo, Mod, ModEnvValue, ModService, Preferences, ToolConnection, ToolStatus};
use snowkite_core::rules::js;
use snowkite_core::rules::mods::{forge_of_tool, tool_of_mod};
use snowkite_core::state::Change;
use snowkite_core::state::store::Connection;
use snowkite_core::words::t;

use crate::icons::tools::tool_mark;
use crate::kit::{Button, Copied};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::shared::marks::can;
use crate::theme::sizes;
use crate::{MAIN, Place, Snowkite, icons};

pub use self::ways::choice;

/// The place of the dialog, and the start of the keys of what is in it.
const DIALOG: &str = "connect";

/// Where a sign-in stands.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Waiting,
    Connected,
}

/// What is being chosen or typed for a mod, in the dialog or in its window.
#[derive(Default)]
struct Pick {
    of: String,
    /// its keys are typed, in place of an account
    keyed: bool,
    values: BTreeMap<String, TextEdit>,
    /// the connection being signed in to
    wanted: Option<String>,
    /// or a new one: those there were before it was asked for
    before: Option<BTreeSet<String>>,
    /// the sign-in was seen under way: only then is what it ends on given to the mod
    began: bool,
    last: Option<(Step, String)>,
}

impl Pick {
    fn wait_for(&mut self, wanted: Option<String>, before: Option<BTreeSet<String>>) {
        (self.wanted, self.before, self.began, self.last) = (wanted, before, false, None);
    }

    /// Follows the sign-in: the connection to give the mod, once it is done.
    fn follow(&mut self, connections: &[ToolConnection]) -> Option<String> {
        let awaited = connections.iter().find(|each| match &self.wanted {
            Some(wanted) => each.id == *wanted,
            None => self.before.as_ref().is_some_and(|before| !before.contains(&each.id)),
        });
        let step = awaited.and_then(|each| match each.status {
            _ if each.waiting.is_some() => Some((Step::Waiting, each.id.clone())),
            ToolStatus::Connected => Some((Step::Connected, each.id.clone())),
            _ => None,
        });
        if step == self.last {
            return None;
        }
        self.last = step;
        match self.last.clone()? {
            (Step::Waiting, _) => {
                self.began = true;
                None
            }
            (Step::Connected, id) => self.began.then_some(id),
        }
    }
}

#[derive(Default)]
pub struct ModConnect {
    /// the window that shows the dialog; none for the main one
    window: Option<String>,
    /// by place: the dialog, or the window of a mod
    picks: BTreeMap<String, Pick>,
    copied: BTreeMap<String, Copied>,
    /// where the accounts were asked for, while the server is there
    asked: BTreeSet<String>,
    /// their names were, for the head of a window
    named: bool,
}

/// Opens the dialog in the window the mod is in.
pub fn open(app: &mut Snowkite, id: &str, window: Option<&str>, tx: &mut Tx) {
    app.mod_connect.window = window.filter(|key| *key != MAIN).map(str::to_owned);
    app.act(tx, |desk| desk.open_mod_connect(Some(id)));
}

fn close(app: &mut Snowkite, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_mod_connect(None));
}

fn listed<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Mod> {
    app.state.mods().iter().find(|each| each.id == id)
}

/// The mod of the dialog.
fn connecting(app: &Snowkite) -> Option<(&Mod, &ModService)> {
    let of = listed(app, app.state.desk.ui().mod_connecting.as_deref()?)?;
    Some((of, of.connection.as_ref()?))
}

fn place_of(id: &str) -> String {
    format!("choice-{id}")
}

/// The tool a mod waits for an account of, in place of its page.
pub fn lacks(app: &Snowkite, of: &Mod) -> Option<&'static str> {
    let tool = of.connection.as_ref().and_then(tool_of_mod)?;
    (!of.draft && !of.connected && can(&app.state.store, "connectMod", None)).then_some(tool)
}

fn connections<'a>(app: &'a Snowkite, tool: &str) -> &'a [ToolConnection] {
    app.state.tools.state().and_then(|state| state.connected.iter().find(|each| each.name == tool)).map_or(&[], |tool| &tool.connections)
}

/// Its name, as it is written.
pub fn name_of(service: &ModService) -> &str {
    t().mods.connect.services.get(service.as_str()).unwrap_or(service.as_str())
}

/// The name of one of these connections; none for the only one, not named.
fn label(connections: &[ToolConnection], at: usize) -> Option<String> {
    let unnamed = || (connections.len() > 1).then(|| (t().addons.panel.unnamed)((at + 1) as f64));
    Some(connections[at].label.clone()).filter(|label| !label.is_empty()).or_else(unnamed)
}

/// The account of the Tools page a mod works with, when it has a name or is one of several.
pub fn account_name(app: &Snowkite, of: &Mod) -> Option<String> {
    let connections = connections(app, of.connection.as_ref().and_then(tool_of_mod)?);
    label(connections, connections.iter().position(|each| Some(&each.id) == of.uses.as_ref())?)
}

/// The logo of the tool, in the place of an icon.
fn mark(app: &Snowkite, tool: &str, size: f32) -> El {
    tool_mark(forge_of_tool(tool).unwrap_or(tool), size, false, app.look.theme.colors.text)
}

/// The account a mod uses and the menu to change it, in the head of its window; none for a mod that uses none.
pub fn account(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> Option<El> {
    let of = listed(app, id).filter(|of| !of.draft && of.uses.is_some() && can(&app.state.store, "connectMod", None))?;
    let service = of.connection.as_ref()?;
    let all = connections(app, tool_of_mod(service)?);
    let at = all.iter().position(|each| Some(&each.id) == of.uses.as_ref())?;
    let shown = label(all, at).unwrap_or_else(|| name_of(service).to_owned());
    let chevron = icons::sized(icons::chevron_down(), sizes::ICON_XS).color(app.look.theme.colors.text_muted);
    let button = Button::new("account", shown.clone()).icon(mark(app, tool_of_mod(service)?, sizes::ICON_SM)).after(chevron).build(&app.look.theme);
    let button = button.label(t().mods.connect.accounts).description(shown).max_w(224.0);
    let (id, window) = (id.to_owned(), cx.window_key().map(str::to_owned));
    let menu = menu_under(format!("mod-{id}-account"), button, move |app| accounts(app, &id, window.as_deref()));
    Some(el().grow(1.0).min_w(0.0).child(menu))
}

/// The accounts a mod may use, another one, and one more copy of the mod for it.
fn accounts(app: &Snowkite, id: &str, window: Option<&str>) -> MenuItems {
    let words = &t().mods.connect;
    let mut menu = MenuItems::new(words.accounts);
    let Some(of) = listed(app, id) else { return menu };
    let Some((service, tool)) = of.connection.as_ref().and_then(|service| Some((service, tool_of_mod(service)?))) else { return menu };
    let all = connections(app, tool);
    let dialog = |id: &str| {
        let (id, window) = (id.to_owned(), window.map(str::to_owned));
        move |app: &mut Snowkite, tx: &mut Tx| open(app, &id, window.as_deref(), tx)
    };
    for (at, each) in all.iter().enumerate() {
        let used = Some(&each.id) == of.uses.as_ref();
        let item = Item::new(label(all, at).unwrap_or_else(|| name_of(service).to_owned())).key(format!("mod-account-{}", each.id));
        // one of them, and a tick at its end though it has a mark
        let item = item.many(used).radio(used).close_on_select(true).mark(mark(app, tool, sizes::ICON_SM));
        let (own, given) = (id.to_owned(), each.id.clone());
        menu = menu.item(match each.status {
            _ if used => item.on_select(|_, _| {}),
            ToolStatus::SignedOut => item.on_select(dialog(id)),
            _ => item.on_select(move |app: &mut Snowkite, tx| {
                app.act(tx, |desk| desk.give_connection(&own, &given));
            }),
        });
    }
    menu = menu.item(Item::new((words.another)(name_of(service))).key("mod-account-another").icon(icons::plus()).apart(true).on_select(dialog(id)));
    if of.catalog.is_some() && all.len() > 1 {
        let id = id.to_owned();
        let beside = Item::new(words.beside).key("mod-account-beside").icon(icons::columns());
        menu = menu.item(beside.on_select(move |app: &mut Snowkite, tx| app.act(tx, |desk| desk.install_beside(&id))));
    }
    menu
}

// ---- what is done

fn pick<'a>(app: &'a mut Snowkite, place: &str, id: &str) -> &'a mut Pick {
    let pick = app.mod_connect.picks.entry(place.to_owned()).or_default();
    if pick.of != id {
        *pick = Pick { of: id.to_owned(), ..Pick::default() };
    }
    pick
}

fn tell(app: &mut Snowkite, message: &ClientMessage, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(message))
}

/// Gives the mod this connection. Not sent, the reason is said and what was chosen stays.
fn give(app: &mut Snowkite, place: &str, id: &str, connection: &str, tx: &mut Tx) {
    if app.act(tx, |desk| desk.give_connection(id, connection)) {
        done(app, place, tx);
    }
}

fn done(app: &mut Snowkite, place: &str, tx: &mut Tx) {
    app.mod_connect.picks.remove(place);
    if place == DIALOG {
        close(app, tx);
    }
}

fn sign_in(app: &mut Snowkite, place: &str, id: &str, connection: &str, tx: &mut Tx) {
    if tell(app, &ClientMessage::Connection { id: connection.to_owned(), r#do: ConnectionDo::Login }, tx) {
        pick(app, place, id).wait_for(Some(connection.to_owned()), None);
    }
}

fn cancel(app: &mut Snowkite, place: &str, id: &str, connection: &str, tx: &mut Tx) {
    pick(app, place, id).wait_for(None, None);
    tell(app, &ClientMessage::Connection { id: connection.to_owned(), r#do: ConnectionDo::Cancel }, tx);
}

/// Another account: the server opens the browser on the service's own page.
fn add(app: &mut Snowkite, place: &str, id: &str, tool: &str, tx: &mut Tx) {
    let before = connections(app, tool).iter().map(|each| each.id.clone()).collect();
    if tell(app, &ClientMessage::AddTool { tool: tool.to_owned(), account: None }, tx) {
        pick(app, place, id).wait_for(None, Some(before));
    }
}

/// Lets the mod read a forge through its command, which is its connection.
fn allow_command(app: &mut Snowkite, place: &str, id: &str, (command, forge): (&str, &str), tx: &mut Tx) {
    let mut forges = app.state.store.preferences().and_then(|preferences| preferences.forges.clone()).unwrap_or_default();
    if forges.insert(forge.to_owned(), true) != Some(true) {
        tell(app, &ClientMessage::Preferences { preferences: Box::new(Preferences { forges: Some(forges), ..Preferences::default() }) }, tx);
    }
    give(app, place, id, command, tx);
}

/// The values typed, for each variable its mod.json asks; none while one is missing.
fn given(of: &Mod, pick: Option<&Pick>) -> Option<Vec<ModEnvValue>> {
    let typed = |name: &str| pick.and_then(|pick| pick.values.get(name)).map(|edit| js::trim(&edit.text).to_owned()).unwrap_or_default();
    let all: Vec<(&String, String)> = of.env.iter().map(|need| (&need.name, typed(&need.name))).collect();
    let complete = all.iter().all(|(name, value)| !value.is_empty() || of.env_set.contains(name));
    complete.then(|| all.into_iter().filter(|(_, value)| !value.is_empty()).map(|(name, value)| ModEnvValue { name: name.clone(), value: value.into() }).collect())
}

fn submit(app: &mut Snowkite, place: &str, id: &str, tx: &mut Tx) {
    let Some(env) = listed(app, id).and_then(|of| given(of, app.mod_connect.picks.get(place))) else { return };
    if app.act(tx, |desk| desk.connect_mod(id, env)) {
        done(app, place, tx);
    }
}

fn field_key(place: &str, name: &str) -> String {
    format!("{place}-field-{name}")
}

/// Its keys are typed, or no longer.
fn key_in(app: &mut Snowkite, place: &str, id: &str, on: bool, tx: &mut Tx) {
    // what was typed is not kept: it is a key
    *pick(app, place, id) = Pick { of: id.to_owned(), keyed: on, ..Pick::default() };
    let first = listed(app, id).and_then(|of| of.env.first()).map(|need| field_key(place, &need.name));
    let focused = first.filter(|_| on).unwrap_or_else(|| format!("{place}-key"));
    tx.focus_when_shown(focused, true);
}

// ---- what follows the server

/// Where an account is being chosen: the place, the mod, the tool.
fn choosing(app: &Snowkite) -> Vec<(String, String, &'static str)> {
    let dialog = connecting(app).and_then(|(of, service)| Some((DIALOG.to_owned(), of.id.clone(), tool_of_mod(service)?)));
    let open = app.state.desk.ui().open_mods.iter().filter_map(|id| Some((place_of(id), id.clone(), lacks(app, listed(app, id)?)?)));
    dialog.into_iter().chain(open).collect()
}

/// Asks for the accounts once where they are to be chosen, and for their names where one is shown.
fn ask(app: &mut Snowkite, choosing: &[(String, String, &'static str)], tx: &mut Tx) {
    let there = app.state.store.connection() == Connection::Live && can(&app.state.store, "tools", None);
    let places: BTreeSet<String> = choosing.iter().filter(|(.., tool)| there && forge_of_tool(tool).is_none()).map(|(place, ..)| place.clone()).collect();
    let fresh = !places.is_subset(&app.mod_connect.asked);
    app.mod_connect.asked = places;
    let uses = |id: &String| listed(app, id).is_some_and(|of| of.uses.is_some() && of.connection.is_some());
    let ui = app.state.desk.ui();
    let named = there && app.state.tools.state().is_none() && ui.open_mods.iter().chain(&ui.mod_settings).any(uses);
    let names = named && !app.mod_connect.named;
    app.mod_connect.named = named;
    if fresh || names {
        tell(app, &ClientMessage::Tools { again: false, list: !fresh }, tx);
    }
}

impl Place for ModConnect {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let (of, service) = connecting(app)?;
        let out = &app.state.desk.ui().out;
        // a window closed since shows nothing: the main one does
        let window = app.mod_connect.window.as_ref().filter(|key| out.contains(key)).map_or(MAIN, String::as_str);
        (cx.window_key().unwrap_or(MAIN) == window).then(|| ways::dialog(app, of, service, cx))
    }

    fn changed(app: &mut Snowkite, _: &Change, tx: &mut Tx) {
        let choosing = choosing(app);
        // the keys typed go with the dialog, or the window, they were typed in
        let dialog = connecting(app).map(|(of, _)| of.id.clone());
        app.mod_connect.picks.retain(|place, pick| {
            let kept = |(own, of, _): &(String, String, &str)| own == place && *of == pick.of;
            choosing.iter().any(kept) || place == DIALOG && dialog.as_ref() == Some(&pick.of)
        });
        if app.state.desk.ui().mod_connecting.is_none() {
            app.mod_connect.window = None;
        }
        // a service with no tool of the Tools page has its keys typed at once
        if let Some((of, service)) = connecting(app)
            && tool_of_mod(service).is_none()
            && !app.mod_connect.picks.contains_key(DIALOG)
        {
            let id = of.id.clone();
            key_in(app, DIALOG, &id, true, tx);
        }
        ask(app, &choosing, tx);
        for (place, id, tool) in choosing {
            let connections = connections(app, tool).to_vec();
            let signed = app.mod_connect.picks.get_mut(&place).and_then(|pick| pick.follow(&connections));
            if let Some(connection) = signed {
                give(app, &place, &id, &connection, tx);
            }
        }
    }

    fn poll(app: &mut Snowkite, now: f64, _: &mut Tx) -> bool {
        app.mod_connect.copied.values_mut().fold(false, |changed, copied| copied.poll(now) | changed)
    }
}
