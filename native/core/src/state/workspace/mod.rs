//! What is beside a conversation: files, terminals, browsers, Mac apps and mods.

use std::collections::BTreeSet;

use super::Effects;
use super::list::machines::offline_name;
use super::store::{Connection, Store, scope};
use crate::protocol::{ClientMessage, DeviceScope, MachineState, Message};
use crate::rules::machines::{QUIET, named_machine};

pub mod computer;
pub mod files;
pub mod lanes;
pub mod left_off;
pub mod making;
pub mod mod_data;
pub mod modpage;
pub mod mods;
pub mod modview;
pub mod picture;
pub mod tabs;
pub mod terminal;
pub mod text_search;
pub mod work;

#[cfg(test)]
pub(crate) mod testing;

/// Why something did not happen, to be said to the user.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Notice {
    /// this computer's server is not there
    NotConnected,
    /// a linked phone may not ask this
    NotFromPhone,
    /// by the machine's name
    MachineOffline(String),
    /// the machine of this name takes no such message from this computer
    NotOnMachine(String),
    /// what waited for its terminals is dropped
    MachineDropped(String),
    /// the server's own words
    Server(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    Notice(Notice),
    /// the explorer of this session
    Files(String),
    /// the tabs, what waits to be pasted, the panels open
    Terminals,
    /// a browser opened, changed or closed; `arrived`: a tester's just went to a page, worth floating in sight
    Browser {
        session: String,
        lane: u64,
        arrived: bool,
    },
    /// what is at the point of a page asked about
    Pointed,
    /// the apps of the Mac of this session
    Computer(String),
    /// this page of a mod: something to tell it, a question for the user, its button, its height
    ModPage(u64),
    /// the mods to install
    ModCatalog,
    /// the places that hold a text came
    TextFound,
    /// the pull requests and issues of every repository
    Work,
}

#[derive(Default)]
pub struct Workspace {
    pub files: files::Files,
    pub tabs: tabs::Tabs,
    pub browsers: lanes::Browsers,
    pub computers: computer::Computers,
    pub pages: modpage::Pages,
    pub making: making::Making,
    pub left_off: left_off::LeftOff,
    pub text: text_search::TextSearch,
    pub work: work::Work,
    /// the connection and the machines reached when last looked at
    connection: Connection,
    reached: BTreeSet<String>,
}

/// Which connection to a computer this is (`reachOf`, src/state/machines.ts): 0 for this one, a new number each time a
/// machine speaks, none while it is not reached.
pub fn reach_of(store: &Store, machine: Option<&str>) -> Option<u64> {
    let Some(id) = machine else { return Some(0) };
    let machine = store.machine(id)?;
    (store.connection() == Connection::Live && machine.listed.state == MachineState::Online).then_some(machine.heard)?
}

/// Not said at all when a linked phone may not ask it (`quietSend`, useModPage.tsx).
fn quiet_send(message: &ClientMessage, store: &Store, effects: &mut Effects) -> bool {
    let kind = serde_json::to_value(message).unwrap_or_default();
    scope::can(store.scope(), kind["t"].as_str().unwrap_or_default(), None) && send(message, store, effects)
}

/// Asks the server, as the page's `send` does (src/net/connection.ts): false when it cannot leave, and why is said.
/// Nothing is kept to be sent later.
pub(super) fn send(message: &ClientMessage, store: &Store, effects: &mut Effects) -> bool {
    let message = serde_json::to_value(message).unwrap_or_default();
    let kind = message["t"].as_str().unwrap_or_default();
    // what that machine lets this computer do, on top of the window's own scope
    let not_there = || {
        let machine = store.machine(&named_machine(&message)?)?;
        // one that said none is not held to the empty one it reads as
        let held = machine.scope.as_ref().filter(|scope| **scope != DeviceScope::default());
        (!scope::can(store.scope(), kind, held)).then(|| machine.listed.name.clone())
    };
    let why = if !scope::can(store.scope(), kind, None) {
        Notice::NotFromPhone
    } else if store.connection() != Connection::Live {
        Notice::NotConnected
    } else if let Some(name) = offline_name(store, &message).map(str::to_owned) {
        if QUIET.contains(&kind) {
            return false;
        }
        Notice::MachineOffline(name)
    } else if let Some(name) = not_there() {
        Notice::NotOnMachine(name)
    } else {
        effects.send.push(message);
        return true;
    };
    effects.changed(Change::Notice(why));
    false
}

impl Workspace {
    pub fn hear(&mut self, message: &Message, store: &Store, effects: &mut Effects) {
        self.files.hear(message, effects);
        self.text.hear(message, effects);
        self.work.hear(message, effects);
        self.tabs.hear(message, effects);
        self.browsers.hear(message, store, effects);
        self.computers.hear(message, effects);
        self.pages.hear(message, effects);
        self.making.hear(message, effects);
        self.left_off.hear(message, store);
        self.follow(store, effects);
    }

    /// The connection to this computer's server is lost.
    pub(super) fn lost(&mut self, store: &Store, effects: &mut Effects) {
        self.follow(store, effects);
    }

    /// What waited for a computer that is no longer reached: its answer will not come.
    fn follow(&mut self, store: &Store, effects: &mut Effects) {
        let connection = store.connection();
        let reached: BTreeSet<String> = store.machines().filter(|machine| reach_of(store, Some(&machine.listed.id)).is_some()).map(|machine| machine.listed.id.clone()).collect();
        if connection == self.connection && reached == self.reached {
            return;
        }
        self.files.unsave(store, effects);
        // the machines first: what waited for theirs is said by their name
        let lost: Vec<String> = self.reached.difference(&reached).cloned().collect();
        self.tabs.drop_waiting(&lost, store, effects);
        if connection != self.connection {
            self.work.lost();
            self.tabs.forget_asked(store, effects);
        }
        self.connection = connection;
        self.reached = reached;
    }
}
