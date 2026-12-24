//! The Mac apps.

use std::rc::Rc;

use shared::types::SessionInfo;

use super::Area;
use crate::app::hub::Hub;
use crate::web::http::sides;

pub struct Computer {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Computer {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }

    /// A session changed: whether it may still use the Mac's apps.
    pub fn session_changed(&self, _session: &SessionInfo) {}

    pub fn session_forgotten(&self, _session_id: &str) {}

    pub fn turn_ended(&self, _session_id: &str) {}

    /// The session rests.
    pub fn rested(&self, _session_id: &str) {}

    /// The --mcp-config of the computer server while the session has the Mac apps on.
    pub fn mcp_config(&self, _session_id: &str) -> Option<String> {
        None
    }

    /// What answers behind the computer's addresses.
    pub fn web(&self) -> Option<Rc<dyn sides::Computer>> {
        None
    }
}

impl Area for Computer {}
