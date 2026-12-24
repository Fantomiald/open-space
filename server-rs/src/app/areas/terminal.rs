//! Terminals.

use std::rc::Rc;

use super::Area;
use crate::app::hub::Hub;

pub struct Terminal {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Terminal {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }

    /// The session's shells are stopped: it is gone, or its folder is about to be removed.
    pub fn close_session(&self, _session_id: &str) {}
}

impl Area for Terminal {}
