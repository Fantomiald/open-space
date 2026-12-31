//! Where each window of the stack is now, worked out from what is open and from what the pointer carries or pulls.

use std::collections::BTreeMap;

use snowkite_core::state::desk::Ui;
use snowkite_core::state::layout::docking::{dock, dock_at, mod_of_slot};
use snowkite_core::state::layout::stack::{Columns, DropSlot, FOCUS_TILING as TILING, Placed, add_to, max_columns, move_in};
use snowkite_core::state::layout::windows::{FOCUS_GAP, Guide, clamp_box, grid_boxes, snap_move, zone_at, zone_box};
use snowkite_core::state::layout::{Point, Rect, Size};

use crate::Snowkite;

/// The launcher's place in the grid, among the sessions' ids.
pub const LAUNCHER: &str = "launcher";
/// Narrower (`WIDE_LAYOUT` of the page), one window is shown at a time and none is moved by hand.
const WIDE: f64 = 960.16;

/// A window the pointer holds.
#[derive(Debug, Clone)]
pub struct Carry {
    /// a session's id, or `mod:<id>`
    pub id: String,
    /// its box when it was taken: it keeps that size
    pub start: Rect,
    /// where it was taken, from its top left corner
    pub grab: Point,
    /// where the pointer went down, in the window
    pub from: Point,
    /// where the pointer is in the stack; none while the press may still be a click
    pub pointer: Option<Point>,
    /// Cmd (Ctrl elsewhere) held: the magnets are off
    pub loose: bool,
}

/// A window carried as a floating one: its box, the zone of the screen it would take, the guides of its magnets.
#[derive(Debug, Clone, PartialEq)]
pub struct Afloat {
    pub rect: Rect,
    pub zone: Option<Rect>,
    pub guides: Vec<Guide>,
}

pub struct Scene {
    pub area: Rect,
    /// the grid as drawn: with the launcher, and as it would be if the window carried were let go
    pub columns: Columns,
    pub grid: BTreeMap<String, Rect>,
    pub floating: BTreeMap<String, Rect>,
    /// the one shown alone, over the others
    pub zoomed: Option<String>,
    pub afloat: Option<Afloat>,
    /// the place of the grid the window carried would take; none: it would float
    pub docking: Option<DropSlot>,
}

fn area_size(area: Rect) -> Size {
    Size { width: area.width, height: area.height }
}

/// In tabs it has none: it is asked for in the window in use, `asking`.
fn with_launcher(ui: &Ui, tabbed: bool, columns: &Columns, max: usize) -> Option<Columns> {
    (ui.launcher_open && !tabbed).then(|| add_to(columns, LAUNCHER, max, TILING)).flatten()
}

/// In tabs, the session in whose window a new one is being asked for.
pub fn asking(app: &Snowkite) -> Option<&str> {
    app.state.opened().filter(|_| app.state.desk.ui().launcher_open && in_a_tab(app))
}

/// Whether a new session is asked for in a tab. With only mods docked there is no bar to hold one: it is beside them.
pub fn in_a_tab(app: &Snowkite) -> bool {
    app.state.desk.tabbed() && app.state.opened().is_some()
}

pub fn is_docked(ui: &Ui, id: &str) -> bool {
    ui.columns.iter().flatten().any(|other| other == id)
}

/// Whether the window is wide enough for several sessions, moved by hand.
pub fn wide(app: &Snowkite) -> bool {
    app.stack.width() >= WIDE
}

/// Whether windows can be carried and resized: on a wide window, with none shown alone.
pub fn movable(app: &Snowkite) -> bool {
    let ui = app.state.desk.ui();
    wide(app) && ui.zoomed.is_none() && (!ui.launcher_open || in_a_tab(app) || with_launcher(ui, false, &ui.columns, max_columns(app.stack.width(), TILING)).is_some())
}

impl Scene {
    pub fn of(app: &Snowkite) -> Self {
        let (ui, area, tabbed) = (app.state.desk.ui(), app.stack.area(), in_a_tab(app));
        let max = max_columns(app.stack.width(), TILING);
        let size = area_size(area);
        let boxes = |columns: &Columns| grid_boxes(columns, ui.grid_sizes.as_ref(), size, TILING, FOCUS_GAP);
        let floating: BTreeMap<String, Rect> =
            app.state.desk.shown().iter().filter(|id| !is_docked(ui, id)).filter_map(|id| Some((id.clone(), clamp_box(to_pixels(*ui.free.boxes.get(id)?, size), size)))).collect();

        let carry = app.stack.carry.as_ref().and_then(|carry| Some((carry, carry.pointer?)));
        let docking = carry.and_then(|(_, pointer)| {
            let grid = boxes(&with_launcher(ui, tabbed, &ui.columns, max).unwrap_or_else(|| ui.columns.clone()));
            let places = ui.columns.iter().enumerate().flat_map(|(column, ids)| ids.iter().enumerate().map(move |(row, id)| (id, column, row)));
            let slots: Vec<Placed> = places.filter_map(|(id, column, row)| Some(Placed { id, column, row, rect: *grid.get(id)? })).collect();
            let inside = Point { x: pointer.x.max(1.0).min(size.width - 1.0), y: pointer.y.max(1.0).min(size.height - 1.0) };
            dock_at(&slots, inside, ui.columns.len(), TILING)
        });
        let preview = match (carry, docking) {
            (Some((carry, _)), Some(to)) if is_docked(ui, &carry.id) => Some(move_in(&ui.columns, &carry.id, to, max, TILING)),
            (Some((carry, _)), Some(to)) => dock(&ui.columns, &carry.id, Some(to), max, TILING),
            _ => None,
        };
        let shown = preview.unwrap_or_else(|| ui.columns.clone());
        let launched = with_launcher(ui, tabbed, &shown, max);
        let zoomed = if ui.launcher_open && !tabbed && launched.is_none() { Some(LAUNCHER.to_owned()) } else { ui.zoomed.clone() };
        let columns = launched.unwrap_or(shown);
        let grid = boxes(&columns);

        // a window carried to float, or a floating one carried anywhere, follows the pointer as a floating window would
        let afloat = carry.filter(|(carry, _)| docking.is_none() || !is_docked(ui, &carry.id)).map(|(carry, pointer)| {
            let others: Vec<Rect> = grid.iter().chain(&floating).filter(|(id, _)| **id != carry.id).map(|(_, rect)| *rect).collect();
            afloat(carry, pointer, &others, size)
        });
        Self { area, columns, grid, floating, zoomed, afloat, docking }
    }

    /// Where the window of the grid at `rect` meets the edges of the frame they share: at its top, right, bottom and left.
    pub fn edges(&self, rect: Rect) -> [bool; 4] {
        let near = |a: f64, b: f64| (a - b).abs() < 1.0;
        [near(rect.top, 0.0), near(rect.left + rect.width, self.area.width), near(rect.top + rect.height, self.area.height), near(rect.left, 0.0)]
    }

    pub fn size(&self) -> Size {
        area_size(self.area)
    }

    /// Where a window of the stack is, in the stack.
    pub fn rect(&self, id: &str) -> Option<Rect> {
        self.floating.get(id).or_else(|| self.grid.get(id)).copied()
    }

    /// How many windows the grid holds.
    pub fn count(&self) -> usize {
        self.columns.iter().map(Vec::len).sum()
    }

    /// `rect`, of the stack, in the window.
    pub fn in_window(&self, rect: Rect) -> Rect {
        Rect { left: rect.left + self.area.left, top: rect.top + self.area.top, ..rect }
    }
}

/// Where a window carried to float is: snapped to the edges near it, unless the magnets are off; a session's over the
/// edge of the screen, the zone it would take. A mod keeps its size.
fn afloat(carry: &Carry, pointer: Point, others: &[Rect], size: Size) -> Afloat {
    let spot = Rect { left: pointer.x - carry.grab.x, top: pointer.y - carry.grab.y, ..carry.start };
    let session = mod_of_slot(&carry.id).is_none();
    let rect = if session { clamp_box(spot, size) } else { spot };
    if let Some(zone) = zone_at(pointer, size).filter(|_| session) {
        return Afloat { rect, zone: Some(zone_box(zone, size)), guides: vec![] };
    }
    if carry.loose {
        return Afloat { rect, zone: None, guides: vec![] };
    }
    let snapped = snap_move(rect, others, size);
    Afloat { rect: snapped.rect, zone: None, guides: snapped.guides }
}

fn to_pixels(rect: Rect, size: Size) -> Rect {
    Rect { left: rect.left * size.width, top: rect.top * size.height, width: rect.width * size.width, height: rect.height * size.height }
}

pub fn to_fractions(rect: Rect, size: Size) -> Rect {
    Rect { left: rect.left / size.width, top: rect.top / size.height, width: rect.width / size.width, height: rect.height / size.height }
}
