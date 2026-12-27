//! Settings: devices and computers, bots, access, forges and keys (`DevicesPanel.tsx`, `Messengers.tsx`,
//! `ConnectionsPage.tsx`, `KeysPanel.tsx`).
//!
//! A setting changed here is one of the settings' own draft ([`main::draft`](super::main::draft)), saved with the others.
//! What is typed here may be a key or a token: it lives in [`Links`] alone, and goes as soon as its section is left.

mod access;
mod bots;
mod devices;
mod entries;
mod forges;
mod keys;
mod link;
mod look;
#[cfg(test)]
mod tests;
mod tiles;

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use rune::{Cx, El, TextEdit, Tx};
use snowkite_core::help::format::Locale;
use snowkite_core::protocol::{self, ClientMessage, DevicesState, ForgeStatus, Machine, Message};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::store::scope::is_device;
use snowkite_core::state::{Change, desk, store, teams};

use crate::kit::Copied;
use crate::{Place, Snowkite};

/// How often the ages are written again, in milliseconds.
const EVERY: f64 = 15_000.0;

/// What a line shows in place of its buttons.
#[derive(Clone, Copy, Default, PartialEq)]
enum Mode {
    #[default]
    Show,
    Rename,
    /// before what cannot be undone
    Ask,
}

/// A linked phone or computer, or a machine this computer drives, by its id.
#[derive(Clone, PartialEq)]
enum Of {
    Device(String),
    Machine(String),
}

/// What the menu of a tile asks, or the button over them all.
#[derive(Clone, PartialEq)]
enum Asked {
    Rename(Of),
    Remove(Of),
    RemoveAll,
}

/// A line of a list: a key.
#[derive(Default)]
struct Line {
    mode: Mode,
    name: TextEdit,
}

/// What is open and typed in the section shown.
#[derive(Default)]
struct Open {
    /// by the id of what they are
    lines: HashMap<String, Line>,
    devices: devices::Open,
    link: link::Open,
    bots: bots::Open,
    /// the way another program is given the access: which of the three
    way: usize,
    keys: keys::Open,
    /// the button that has just copied, by its key
    copied: Option<(String, Copied)>,
}

#[derive(Default)]
pub struct Links {
    /// the phones and computers linked, as the server last said
    devices: DevicesState,
    /// the ids of the machines, in the order of the server
    machines: Vec<String>,
    /// none until the server says
    forges: Option<Vec<ForgeStatus>>,
    open: Open,
    section: Option<SettingsSection>,
    /// what the ages and the countdown are written from, in milliseconds
    now: f64,
}

impl Links {
    /// How many phones and computers are linked.
    pub fn linked(&self) -> usize {
        self.devices.devices.len()
    }
}

fn clock() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
}

fn locale() -> Locale {
    if snowkite_core::words::language() == "fr" { Locale::Fr } else { Locale::En }
}

/// The version of Snowkite: the one of the project it was built from.
fn version() -> &'static str {
    static VERSION: LazyLock<String> = LazyLock::new(|| {
        let package: serde_json::Value = serde_json::from_str(include_str!("../../../../../../package.json")).unwrap_or_default();
        package["version"].as_str().unwrap_or_default().to_owned()
    });
    &VERSION
}

/// False when it could not leave: the user was told why, and what was typed stays.
fn send(app: &mut Snowkite, message: &ClientMessage, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(message))
}

fn line<'a>(app: &'a mut Snowkite, id: &str) -> &'a mut Line {
    app.links.open.lines.entry(id.to_owned()).or_default()
}

fn mode(app: &Snowkite, id: &str) -> Mode {
    app.links.open.lines.get(id).map_or(Mode::Show, |line| line.mode)
}

/// Puts a line in a mode: the keyboard goes to the field, or to the button that does nothing.
fn put(app: &mut Snowkite, id: &str, mode: Mode, name: &str, tx: &mut Tx) {
    let line = line(app, id);
    line.mode = mode;
    if mode == Mode::Rename {
        line.name.replace_text(name);
    }
    match mode {
        Mode::Rename => tx.focus_when_shown(format!("{id}-name"), false),
        Mode::Ask => tx.focus_when_shown(format!("{id}-no"), false),
        Mode::Show => {}
    }
}

/// Whether this window is the one of a linked device, which manages no computer.
fn on_device(app: &Snowkite) -> bool {
    is_device(app.state.store.scope())
}

/// The computers this one drives, in the order of the server; none from a linked device.
fn machines(app: &Snowkite) -> Vec<&Machine> {
    if on_device(app) {
        return vec![];
    }
    let mut machines: Vec<&Machine> = app.state.store.machines().map(|machine| &machine.listed).collect();
    machines.sort_by_key(|machine| app.links.machines.iter().position(|id| *id == machine.id));
    machines
}

/// The section of the settings that has these rows, while it is shown.
fn shown(app: &Snowkite) -> Option<SettingsSection> {
    use SettingsSection::{Connections, Devices, Keys};
    let ui = app.state.desk.ui();
    Some(ui.settings_section).filter(|section| ui.settings_open && [Connections, Devices, Keys].contains(section))
}

impl Place for Links {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        if cx.window_key().is_some_and(|key| key != crate::MAIN) {
            return None;
        }
        match app.links.section? {
            SettingsSection::Devices => tiles::dialog(app, cx).or_else(|| link::dialog(app, cx)),
            SettingsSection::Connections => bots::dialog(app, cx),
            _ => None,
        }
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Dialogs) => {
                let section = shown(app);
                if section != app.links.section {
                    app.links.section = section;
                    app.links.open = Open::default();
                    app.links.now = clock();
                    if section == Some(SettingsSection::Devices) {
                        link::resume(app, tx);
                    }
                }
            }
            Change::Store(store::Change::Server) if app.state.store.gone() => {
                // the offer lives in the server that made it
                app.links.devices.pairing = None;
                link::server_gone(app);
                bots::server_gone(app);
            }
            Change::Store(store::Change::Machines) => {
                tiles::follow(app);
                link::machines_changed(app);
            }
            Change::Teams(teams::Change::Automations) => bots::changed(app),
            _ => {}
        }
        link::follow(app, tx);
        bots::follow(app, tx);
    }

    fn heard(app: &mut Snowkite, text: &str, tx: &mut Tx) {
        let message = protocol::parse(text);
        if let Some(message) = &message {
            bots::heard(app, message);
        }
        match message {
            Some(Message::Devices { state }) => devices::heard(app, state, tx),
            Some(Message::Machines { machines, .. }) => {
                app.links.machines = machines.into_iter().map(|machine| machine.id).collect();
                link::machines_heard(app);
                link::machines_changed(app);
            }
            Some(Message::Forges { forges }) => app.links.forges = Some(forges),
            _ => {}
        }
        link::follow(app, tx);
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        let copied = app.links.open.copied.as_mut().is_some_and(|(_, copied)| copied.poll(now));
        if tx.window_key().is_some_and(|key| key != crate::MAIN) {
            return copied;
        }
        // the code leaves with its time, the settings closed or not
        let ended = devices::ended(app, clock());
        if app.links.section.is_none() {
            return copied || ended;
        }
        let every = if app.links.devices.pairing.is_some() { 1000.0 } else { EVERY };
        let now = clock();
        let due = now - app.links.now >= every - 20.0;
        if due {
            app.links.now = now;
        }
        tx.wake_at(tx.clock() + (every - (now - app.links.now)).max(20.0) / 1000.0);
        copied || ended || due
    }
}

/// The rows of one section, "devices" or "keys", or the groups of one: "bots", "access" and "forges".
pub fn section(app: &Snowkite, which: &str, cx: &mut Cx<Snowkite>) -> El {
    match which {
        "devices" => devices::panel(app, cx),
        "bots" => bots::panel(app, cx),
        "access" => access::panel(app, cx),
        "forges" => forges::panel(app, cx),
        "keys" => keys::panel(app, cx),
        _ => rune::el(),
    }
}
