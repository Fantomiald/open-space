//! Browsers.

use std::rc::Rc;

use shared::types::AccountsBrowser;

use super::Area;
use crate::app::hub::Hub;
use crate::sessions::manager::BrowserLaunch;
use crate::web::http::sides::Browsers;

pub struct Browser {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Browser {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }

    /// The browser options of a session's launch: the browsers Atrium shows, for it and its testers.
    pub fn launch(&self, _session_id: &str, _untrusted: bool, _accounts: AccountsBrowser) -> BrowserLaunch {
        BrowserLaunch::default()
    }

    /// Opens the user's own Chrome.
    pub fn open_user_chrome(&self) {}

    /// The session rests: its browser stops.
    pub fn rested(&self, _session_id: &str) {}

    /// The session is gone, its tabs with it.
    pub async fn forgotten(&self, _session_id: &str) {}

    /// A sub-agent of the session is done: a tester's browser goes with it.
    pub fn subagent_left(&self, _session_id: &str, _kind: &str) {}

    /// The browsers behind the server's addresses.
    pub fn web(&self) -> Option<Rc<dyn Browsers>> {
        None
    }
}

impl Area for Browser {}
