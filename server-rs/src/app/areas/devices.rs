//! Phones and notifications.

use std::rc::Rc;

use serde_json::Value;
use shared::types::{AttentionKind, DeviceInfo, DeviceKind, LimitQuestion, SessionInfo};

use super::Area;
use crate::app::hub::{Hub, Page};
use crate::web::http::sides;

pub struct Devices {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Devices {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }

    /// A linked device, as it is now; None: it gets nothing.
    pub fn device(&self, _device_id: &str) -> Option<DeviceInfo> {
        None
    }

    /// A device in use is not idle.
    pub fn touch(&self, _device_id: &str, _address: &str) {}

    /// The kind of device a pairing under way is for.
    pub fn pairing_kind(&self) -> Option<DeviceKind> {
        None
    }

    /// A device's page came to the front or left it.
    pub fn page_moved(&self, _page: &Page, _was_in_front: bool, _in_front: bool) {}

    /// What is not a message the server knows.
    pub fn unread(&self, _raw: &Value, _page: &Page) {}

    /// A session starts to wait for the user: the phones' notification.
    pub fn push_attention(&self, _kind: AttentionKind, _session: &SessionInfo) {}

    /// The phones' notification for a question of Claude's usage limit.
    pub fn push_limit_question(&self, _question: LimitQuestion, _title: &str, _body: &str) {}

    /// A session or a phone changed: what the phones' app shows of them may have to.
    pub fn glance_changed(&self) {}

    /// The linked devices: their cookies and proofs, and the pairing.
    pub fn web(&self) -> Option<Rc<dyn sides::Devices>> {
        None
    }
}

impl Area for Devices {}
