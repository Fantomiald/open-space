//! What the grid and the mods' windows tell each other (`src/command/dock.ts`): the grid lays out a docked mod's slot
//! and says here where it is, the mod's window draws itself there.

use std::collections::BTreeMap;

use super::{Change, Layout, Rect};
use crate::state::Effects;

impl Layout {
    /// The box of each docked mod's slot, the carried one following the pointer.
    pub fn slots(&self) -> &BTreeMap<String, Rect> {
        &self.slots
    }

    /// The floating mod carried by the grid's drag, and its box.
    pub fn carried(&self) -> Option<(&str, Rect)> {
        self.carried.as_ref().map(|(id, rect)| (id.as_str(), *rect))
    }

    /// Where each floating mod's window is, for the grid to carry it from there.
    pub fn floating(&self) -> &BTreeMap<String, Rect> {
        &self.floating
    }

    /// A session's window is zoomed over the grid: the docked mods are under it.
    pub fn covered(&self) -> bool {
        self.covered
    }

    /// Counts the times the grid saved where a mod floats.
    pub fn placed(&self) -> u64 {
        self.placed
    }

    /// The docked mods' slots as the grid laid them out; nothing is drawn again when they did not move.
    pub fn publish_slots(&mut self, slots: BTreeMap<String, Rect>, effects: &mut Effects) {
        if self.slots != slots {
            self.slots = slots;
            effects.changed(Change::Slots);
        }
    }

    pub fn carry(&mut self, carried: Option<(String, Rect)>, effects: &mut Effects) {
        if self.carried != carried {
            self.carried = carried;
            effects.changed(Change::Carried);
        }
    }

    pub fn note_floating(&mut self, id: &str, rect: Option<Rect>, effects: &mut Effects) {
        let before = match rect {
            Some(rect) => self.floating.insert(id.to_owned(), rect),
            None => self.floating.remove(id),
        };
        if before != rect {
            effects.changed(Change::Floating);
        }
    }

    pub fn cover(&mut self, covered: bool, effects: &mut Effects) {
        if self.covered != covered {
            self.covered = covered;
            effects.changed(Change::Covered);
        }
    }

    /// The grid saved where a mod floats.
    pub fn note_mod_placed(&mut self, effects: &mut Effects) {
        self.placed += 1;
        effects.changed(Change::ModPlaced);
    }
}
