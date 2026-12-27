//! What is on each device's screen, as a screen reader finds it, while the window asks.

use std::collections::BTreeMap;

use super::Change;
use crate::protocol::{Message, ScreenElement};
use crate::state::Effects;

/// What was found on the screen of the device `udid`.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub udid: String,
    /// none when iOS does not tell
    pub elements: Option<Vec<ScreenElement>>,
}

#[derive(Default)]
pub struct Elements(BTreeMap<String, Found>);

impl Elements {
    /// None until asked for, with `SimulatorAction::Elements`.
    pub fn of(&self, id: &str) -> Option<&Found> {
        self.0.get(id)
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::Hello { .. } => self.0.clear(),
            Message::SimulatorElements { session_id, udid, elements } => {
                self.0.insert(session_id.clone(), Found { udid: udid.clone(), elements: elements.clone() });
                effects.changed(Change::Elements(session_id.clone()));
            }
            _ => {}
        }
    }
}
