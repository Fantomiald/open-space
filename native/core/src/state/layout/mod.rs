//! Where the sessions and mods sit: columns, slots, what is docked and what is taken out.
//!
//! Pure functions over sizes in logical pixels, one module for each file of the page they come from: `stack` says which
//! window goes where in the grid, `windows` how big each one is and where a floating one goes, `docking` how a window
//! passes from one to the other. The piece itself keeps what the grid and the mods' windows tell each other (`dock`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Effects;
use crate::protocol::Message;

pub mod below;
pub mod boxes;
pub mod dock;
pub mod docking;
pub mod out;
pub mod picture_ratio;
pub mod pip;
pub mod room_frame;
pub mod stack;
pub mod windows;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A press that moved less than this is still a click (`src/lib/drag.ts`).
pub const DRAG_THRESHOLD: f64 = 4.0;

pub fn starts_drag(from: Point, to: Point) -> bool {
    (to.x - from.x).hypot(to.y - from.y) > DRAG_THRESHOLD
}

/// Rounds as the page does: a half goes up, below zero too.
fn round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// `value` kept from `min` to `max`; `max` wins when they cross, as on a screen smaller than a window (no panic,
/// unlike `f64::clamp`).
fn bounded(value: f64, min: f64, max: f64) -> f64 {
    value.max(min).min(max)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// where the docked mods' slots are
    Slots,
    /// the floating mod carried by the grid's drag
    Carried,
    /// where the floating mods' windows are
    Floating,
    /// whether a zoomed session covers the docked mods
    Covered,
    /// where a floating mod is kept: its window reads it again
    ModPlaced,
}

#[derive(Debug, Default)]
pub struct Layout {
    slots: BTreeMap<String, Rect>,
    carried: Option<(String, Rect)>,
    floating: BTreeMap<String, Rect>,
    covered: bool,
    placed: u64,
}

impl Layout {
    pub fn hear(&mut self, _: &Message, _: &mut Effects) {}
}

#[cfg(test)]
mod tests;
