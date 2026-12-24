//! The Telegram bots.

use std::rc::Rc;

use super::Area;
use crate::app::hub::Hub;
use crate::messengers::telegram::voice::Transcriber;

pub struct Messengers {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Messengers {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }

    /// Tells the chat bots what the user is told.
    pub fn tell(&self, _text: &str, _session_id: &str) {}

    /// What writes down a recording of the page.
    pub fn web(&self) -> Option<Transcriber> {
        None
    }
}

impl Area for Messengers {}
