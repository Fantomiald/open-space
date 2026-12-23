//! Each window, a session's or a mod's, is either docked (a slot in the grid, see `stack`) or floating (a box of its
//! own over the rest, see `windows`) (`src/state/docking.ts`). The grid holds the sessions' ids and `mod:<id>` for the
//! mods docked in it; the floating sessions are the boxes of the arrangement's `FreeLayout`.

use super::stack::{Beside, Columns, DropSlot, Placed, Tiling, add_to, drop_at, move_in, remove_from};
use super::windows::FreeLayout;
use super::{Point, Rect};

/// Docked again, a window floats no longer.
pub use super::windows::without_window as unfloat;

const MOD_SLOT: &str = "mod:";
/// How far from the top or the bottom of a docked window, in focus mode, a floating one is dropped to dock there.
pub const DOCK_BAND: f64 = 56.0;
/// How far from the grid, over the room, a docked window is let go to float.
pub const FLOAT_AWAY: f64 = 48.0;

pub fn mod_slot(id: &str) -> String {
    format!("{MOD_SLOT}{id}")
}

/// The mod docked in this slot, `None` for a session.
pub fn mod_of_slot(slot: &str) -> Option<&str> {
    slot.strip_prefix(MOD_SLOT)
}

pub fn sessions_in(columns: &[Vec<String>]) -> Vec<&str> {
    columns.iter().flatten().map(String::as_str).filter(|id| mod_of_slot(id).is_none()).collect()
}

pub fn mods_in(columns: &[Vec<String>]) -> Vec<&str> {
    columns.iter().flatten().filter_map(|id| mod_of_slot(id)).collect()
}

/// The floating windows from back to front.
fn floating_ids(free: &FreeLayout) -> impl Iterator<Item = &str> {
    let ordered = free.order.iter().filter(|id| free.boxes.contains_key(*id));
    let others = free.boxes.keys().filter(|id| !free.order.contains(id));
    ordered.chain(others).map(String::as_str)
}

/// The sessions open in an arrangement: the docked ones in the grid's order, then the floating ones from back to front.
pub fn open_sessions<'a>(columns: &'a [Vec<String>], free: &'a FreeLayout) -> Vec<&'a str> {
    let mut open = sessions_in(columns);
    let docked = open.len();
    let floating: Vec<&str> = floating_ids(free).filter(|id| !open[..docked].contains(id)).collect();
    open.extend(floating);
    open
}

/// `id` docked at `to` (the first place with room when not told): a column of its own on the side of a column while the
/// columns fit, else the column it was dropped on while it has room, else the first place with room. Already docked, it
/// moves there. `None` when the grid is full.
pub fn dock(columns: &[Vec<String>], id: &str, to: Option<DropSlot>, max: usize, tiling: Tiling) -> Option<Columns> {
    let mut next = columns.to_vec();
    if columns.iter().flatten().any(|other| other == id) {
        return Some(match to {
            Some(to) => move_in(columns, id, to, max, tiling),
            None => next,
        });
    }
    let Some(to) = to else { return add_to(columns, id, max, tiling) };
    if columns.is_empty() {
        return Some(vec![vec![id.to_owned()]]);
    }
    if let Some(side) = to.side
        && columns.len() < max
    {
        let at = to.column + usize::from(side == Beside::After);
        next.insert(at.min(next.len()), vec![id.to_owned()]);
        return Some(next);
    }
    if to.column >= columns.len() {
        if columns.len() >= max {
            return add_to(columns, id, max, tiling);
        }
        next.push(vec![id.to_owned()]);
        return Some(next);
    }
    let target = &mut next[to.column];
    if target.len() >= tiling.per_column {
        return add_to(columns, id, max, tiling);
    }
    target.insert(to.row.min(target.len()), id.to_owned());
    Some(next)
}

/// `id` floating at `rect` (in fractions of the area), in front of the others, out of the grid.
pub fn float(columns: &[Vec<String>], free: &FreeLayout, id: &str, rect: Rect, tiling: Tiling) -> (Columns, FreeLayout) {
    let docked = columns.iter().flatten().any(|other| other == id);
    let columns = if docked { remove_from(columns, id, tiling) } else { columns.to_vec() };
    let mut free = unfloat(free, id);
    free.boxes.insert(id.to_owned(), rect);
    free.order.push(id.to_owned());
    (columns, free)
}

/// Every floating window docked (the sessions from back to front, then `mods`, the mods' slots), each in the first
/// place with room; the ones that find none keep floating.
pub fn tidy_all(columns: &[Vec<String>], free: &FreeLayout, mods: &[String], max: usize, tiling: Tiling) -> (Columns, FreeLayout) {
    let mut next = columns.to_vec();
    let mut left = free.clone();
    for id in floating_ids(free).chain(mods.iter().map(String::as_str)) {
        if let Some(docked) = dock(&next, id, None, max, tiling) {
            next = docked;
            left = unfloat(&left, id);
        }
    }
    (next, left)
}

/// The grid of only its mods: the sessions closed, the mods docked where they were.
pub fn mods_only(columns: &[Vec<String>]) -> Columns {
    let mods = columns.iter().map(|column| column.iter().filter(|id| mod_of_slot(id).is_some()).cloned().collect::<Vec<_>>());
    mods.filter(|column| !column.is_empty()).collect()
}

/// Where the keyboard moves a window: the next column that way, or a column of its own when it shares one; `None` at
/// the edge.
pub fn shift_slot(columns: &[Vec<String>], id: &str, toward: Beside) -> Option<DropSlot> {
    let slot = |column| Some(DropSlot { column, row: 0, side: Some(toward) });
    let Some(last) = columns.len().checked_sub(1) else { return Some(DropSlot { column: 0, row: 0, side: None }) };
    let Some(from) = columns.iter().position(|column| column.iter().any(|other| other == id)) else {
        return slot(if toward == Beside::Before { 0 } else { last });
    };
    let column = match toward {
        Beside::Before => from.checked_sub(1),
        Beside::After => (from < last).then_some(from + 1),
    };
    match column {
        Some(column) => slot(column),
        None if columns[from].len() > 1 => slot(from),
        None => None,
    }
}

/// Where a window carried in focus mode docks, where the grid fills the whole area: only over the top or bottom band of a
/// docked window (before or after it) or the side of a column (a column of its own); `None` elsewhere, where it floats.
pub fn dock_at(slots: &[Placed], point: Point, columns: usize, tiling: Tiling) -> Option<DropSlot> {
    let slot = drop_at(slots, point, columns, tiling)?;
    if slot.side.is_some() {
        return Some(slot);
    }
    let under = slots.iter().find(|under| within(under.rect, point, 0.0))?;
    let band = DOCK_BAND.min(under.rect.height / 4.0);
    let row = if point.y <= under.rect.top + band {
        under.row
    } else if point.y >= under.rect.top + under.rect.height - band {
        under.row + 1
    } else {
        return None;
    };
    Some(DropSlot { column: under.column, row, side: None })
}

/// Whether the point is in `rect`, grown by `margin` on every side.
pub fn within(rect: Rect, point: Point, margin: f64) -> bool {
    point.x >= rect.left - margin && point.x <= rect.left + rect.width + margin && point.y >= rect.top - margin && point.y <= rect.top + rect.height + margin
}
