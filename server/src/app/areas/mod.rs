//! One part of the app for each area: what it handles, what it says to a new page, how it stops.
//!
//! Each area fills its own file: the methods of [`Area`] it needs, and the hooks the others already call, which answer as
//! a server that has nothing of the kind until then.

pub mod accounts;
pub mod automation;
pub mod branches;
pub mod browser;
pub mod computer;
pub mod devices;
pub mod files;
pub mod machines;
pub mod mcp;
pub mod messengers;
pub mod mods;
pub mod power;
#[cfg(test)]
mod runs_tests;
pub mod sessions;
pub mod simulators;
pub mod terminal;
pub mod usage;

use std::io;
use std::rc::Rc;

use shared::types::{ClientMessage, Hello, OwnMessage};

use super::hub::Page;

/// Who sent a message.
pub struct Asker {
    pub page: Rc<Page>,
    /// sent by a linked computer, or by a linked phone without full access, already let through by its scope
    pub from_device: bool,
}

impl Asker {
    /// a phone without full access: its sessions are held to what a phone may start
    pub fn from_phone(&self) -> bool {
        self.from_device && !self.page.computer()
    }
}

/// What the server asks of each area. One thread: none of these futures is sent anywhere.
#[allow(async_fn_in_trait)]
pub trait Area {
    /// Reads what it keeps. The sessions start in their turn: what they need starts before them.
    async fn start(&self) -> io::Result<()> {
        Ok(())
    }

    /// The saved sessions are read.
    async fn loaded(&self) {}

    /// The ports are open.
    fn listening(&self) {}

    /// Answers a message of its own (None), or gives back one that is not. Err: why it is refused, told to the page.
    async fn handle(&self, message: ClientMessage, _from: &Asker) -> Result<Option<ClientMessage>, String> {
        Ok(Some(message))
    }

    /// Fills its fields of the first message of a page, and gives what it says after it.
    fn hello(&self, _hello: &mut Hello, _page: &Page) -> Vec<OwnMessage> {
        Vec::new()
    }

    /// A page is gone.
    fn closed(&self, _page: &Page) {}

    /// The keys it holds.
    fn secrets(&self) -> Vec<String> {
        Vec::new()
    }

    /// Stops what it runs and saves what it must. The whole stop has 10 seconds.
    async fn shutdown(&self) {}
}
