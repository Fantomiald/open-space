//! The mods Atrium ships, to install (`modCatalog` of `src/state/sessions.ts`). Those being made are mods of the list,
//! with their `making`.

use super::Change;
use crate::protocol::{CatalogMod, Message};
use crate::state::Effects;

#[derive(Default)]
pub struct Making {
    catalog: Vec<CatalogMod>,
}

impl Making {
    pub fn catalog(&self) -> &[CatalogMod] {
        &self.catalog
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        if let Message::Hello { mod_catalog, .. } = message {
            self.catalog = mod_catalog.clone().unwrap_or_default();
            effects.changed(Change::ModCatalog);
        }
    }
}
