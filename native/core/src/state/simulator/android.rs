//! What this computer has for Android: the SDK, its emulators.

use super::Change;
use crate::protocol::{AndroidSupport, Message};
use crate::state::Effects;

#[derive(Default)]
pub struct Android {
    support: Option<AndroidSupport>,
}

impl Android {
    pub fn support(&self) -> AndroidSupport {
        self.support.clone().unwrap_or(AndroidSupport::NoSdk)
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::Hello { android_support, .. } => self.support.clone_from(android_support),
            Message::AndroidSupport { support } => self.support = Some(support.clone()),
            _ => return,
        }
        effects.changed(Change::Support);
    }
}
