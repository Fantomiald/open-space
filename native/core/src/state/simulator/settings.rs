//! How each device is set, once asked.

use std::collections::BTreeMap;

use super::Change;
use crate::protocol::{Message, SimulatorSettings};
use crate::state::Effects;

#[derive(Default)]
pub struct Settings(BTreeMap<String, SimulatorSettings>);

impl Settings {
    /// None until asked for, with `SimulatorSettingsAction::Read`.
    pub fn of(&self, id: &str) -> Option<&SimulatorSettings> {
        self.0.get(id)
    }

    pub(super) fn forget(&mut self, id: &str, effects: &mut Effects) {
        if self.0.remove(id).is_some() {
            effects.changed(Change::Settings(id.to_owned()));
        }
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::Hello { .. } => self.0.clear(),
            Message::SimulatorSettings { session_id, settings } => {
                self.0.insert(session_id.clone(), settings.clone());
                effects.changed(Change::Settings(session_id.clone()));
            }
            _ => {}
        }
    }
}
