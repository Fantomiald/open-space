//! The sessions open side by side, as in a tiling window manager (`src/state/stack.ts`). Over the room: columns of
//! three from the right, each session keeping its column; closing one moves up only the ones under it, a column left
//! empty goes. In focus mode (no room) the newest opens in the top left corner: up to three columns from the left, each
//! window a column of its own while one fits, then each column hands its last window to the next; a column left empty is
//! filled again from the one before. In both, the windows can be moved by hand into any column, or into a column of
//! their own.

use super::{Point, Rect};

const REM: f64 = 16.0;
const GUTTER: f64 = REM;

/// The columns, each with its windows from the top.
pub type Columns = Vec<Vec<String>>;

/// Where the first column sits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Right,
    Left,
}

/// How the windows are laid out: over the room, or in focus mode beside the session list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tiling {
    /// more in one column would leave each one too short to read its thread
    pub per_column: usize,
    /// past six the room is gone (focus mode: the window is full): whoever needs more is better off in a terminal
    pub max_columns: usize,
    /// a column shrinks to this before another is refused
    pub min_column: f64,
    /// what the columns leave clear on the left: the status card over the room, the session list in focus mode
    pub aside: f64,
    /// the windows fill the whole area, the newest first (`lay_out`), rather than each keeping its column
    pub spread: bool,
    pub side: Side,
}

pub const ROOM_TILING: Tiling = Tiling { per_column: 3, max_columns: 2, min_column: 24.0 * REM, aside: 20.0 * REM, spread: false, side: Side::Right };
pub const FOCUS_TILING: Tiling = Tiling { per_column: 2, max_columns: 3, min_column: 20.0 * REM, aside: 18.0 * REM, spread: true, side: Side::Left };

/// Whether a window this wide holds several and has its room moved by hand (`canArrange`, src/lib/drag.ts: the wide
/// layout, from 60.01rem).
pub fn can_arrange(width: f64) -> bool {
    width >= 60.01 * REM
}

/// How many columns fit in a window this wide, leaving the status card (or the session list) clear.
pub fn max_columns(width: f64, tiling: Tiling) -> usize {
    let fit = ((width - tiling.aside - 2.0 * GUTTER) / (tiling.min_column + GUTTER)).floor();
    fit.max(1.0).min(tiling.max_columns as f64) as usize
}

pub fn is_full(columns: &[Vec<String>], max: usize, tiling: Tiling) -> bool {
    columns.len() >= max && columns.iter().all(|column| column.len() >= tiling.per_column)
}

/// Focus mode's windows, the newest first: a column each while one fits, then the first columns take a second one;
/// `None` when there is no room left.
pub fn lay_out(ids: &[String], max: usize, tiling: Tiling) -> Option<Columns> {
    if ids.len() > max * tiling.per_column {
        return None;
    }
    let count = ids.len().min(max);
    if count == 0 {
        return Some(Vec::new());
    }
    let (shared, taller) = (ids.len() / count, ids.len() % count);
    let mut rest = ids;
    let columns = (0..count).map(|column| {
        let (head, tail) = rest.split_at(shared + usize::from(column < taller));
        rest = tail;
        head.to_vec()
    });
    Some(columns.collect())
}

/// A session joins the first column with room (the first one first), else a new column; `None` when there is no room
/// left. With `spread` it opens in the top left corner: in a column of its own while one fits, else each column hands its
/// last window to the next.
pub fn add_to(columns: &[Vec<String>], id: &str, max: usize, tiling: Tiling) -> Option<Columns> {
    let mut next = columns.to_vec();
    if columns.iter().flatten().any(|other| other == id) {
        return Some(next);
    }
    if tiling.spread {
        if columns.len() < max {
            next.insert(0, vec![id.to_owned()]);
            return Some(next);
        }
        if is_full(columns, max, tiling) {
            return None;
        }
        let mut carried = id.to_owned();
        for column in &mut next {
            column.insert(0, carried);
            if column.len() <= tiling.per_column {
                break;
            }
            carried = column.pop()?;
        }
        return Some(next);
    }
    match next.iter_mut().find(|column| column.len() < tiling.per_column) {
        Some(column) => column.push(id.to_owned()),
        None if columns.len() < max => next.push(vec![id.to_owned()]),
        None => return None,
    }
    Some(next)
}

/// The columns without `id`, the ones left empty gone.
pub(super) fn without(columns: &[Vec<String>], id: &str) -> Columns {
    let kept = columns.iter().map(|column| column.iter().filter(|other| *other != id).cloned().collect::<Vec<_>>());
    kept.filter(|column| !column.is_empty()).collect()
}

pub fn remove_from(columns: &[Vec<String>], id: &str, tiling: Tiling) -> Columns {
    let mut next = without(columns, id);
    // in focus mode a column that goes is made again from the last one holding two, so the windows stay spread out
    if tiling.spread
        && next.len() < columns.len()
        && let Some(shared) = next.iter().rposition(|column| column.len() > 1)
        && let Some(last) = next[shared].pop()
    {
        next.insert(shared + 1, vec![last]);
    }
    next
}

/// `next`, not open yet, takes the place of `previous`, in its column and row.
pub fn replace_in(columns: &[Vec<String>], previous: &str, next: &str) -> Columns {
    columns.iter().map(|column| column.iter().map(|id| if id == previous { next.to_owned() } else { id.clone() }).collect()).collect()
}

/// After the window was resized: the columns that no longer fit close (with `spread`, the oldest windows, and the rest
/// spread out again).
pub fn fit_columns(columns: &[Vec<String>], max: usize, tiling: Tiling) -> Columns {
    if tiling.spread {
        let ids: Vec<String> = columns.iter().flatten().take(max * tiling.per_column).cloned().collect();
        return lay_out(&ids, max, tiling).unwrap_or_default();
    }
    columns.iter().take(max).cloned().collect()
}

/// The open sessions laid out again for the other tiling; the ones with no room left go. The room's order is the order
/// they were opened in, focus mode's the other way round.
pub fn retile(columns: &[Vec<String>], max: usize, tiling: Tiling) -> Columns {
    let mut ids: Vec<String> = columns.iter().flatten().rev().cloned().collect();
    if tiling.spread {
        ids.truncate(max * tiling.per_column);
        return lay_out(&ids, max, tiling).unwrap_or_default();
    }
    ids.iter().fold(Vec::new(), |placed, id| add_to(&placed, id, max, tiling).unwrap_or(placed))
}

/// The session that takes the keyboard when `closed` leaves: the one under it, else above it, else in the other column.
pub fn next_focus<'a>(columns: &'a [Vec<String>], closed: &str) -> Option<&'a str> {
    let beside = columns.iter().find_map(|column| {
        let at = column.iter().position(|id| id == closed)?;
        column.get(at + 1).or_else(|| column.get(at.checked_sub(1)?))
    });
    beside.or_else(|| columns.iter().flatten().find(|id| *id != closed)).map(String::as_str)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot<'a> {
    pub id: &'a str,
    pub column: usize,
    pub row: usize,
    pub span: usize,
}

#[derive(Debug, PartialEq)]
pub struct Placement<'a> {
    pub rows: usize,
    pub slots: Vec<Slot<'a>>,
}

/// Where each session sits: its column from the right (the grid's own order, whatever side the first column is on), its
/// row from the top and how many rows it takes, and how many rows the grid has. Each column shares its whole height
/// between its windows (`windows`); the rows only place them before the stack is measured.
pub fn placement(columns: &[Vec<String>], tiling: Tiling) -> Placement<'_> {
    let rows = columns.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let from_right = |column: usize| if tiling.side == Side::Right { column } else { columns.len() - 1 - column };
    let slots = columns.iter().enumerate().flat_map(|(column, ids)| {
        let span = if ids.len() == 1 { rows } else { 1 };
        ids.iter().enumerate().map(move |(row, id)| Slot { id, column: from_right(column), row, span })
    });
    Placement { rows, slots: slots.collect() }
}

/// A column of its own, before or after another one (in the order of the columns).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Beside {
    Before,
    After,
}

/// Where a dragged window goes: a column in the order of the columns (their count for a new one), and its row there;
/// with `side`, a column of its own before or after that one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropSlot {
    pub column: usize,
    pub row: usize,
    pub side: Option<Beside>,
}

/// `id` moved by hand. It joins the column it was dropped on, trading places with the window there when that column is
/// full; dropped on the side of a column, it takes a column of its own there, while the columns fit (else it joins that
/// column as if dropped on it).
pub fn move_in(columns: &[Vec<String>], id: &str, to: DropSlot, max: usize, tiling: Tiling) -> Columns {
    let mut next = columns.to_vec();
    let Some(from) = columns.iter().position(|column| column.iter().any(|other| other == id)) else { return next };
    if let Some(side) = to.side {
        let mut apart = next.clone();
        apart[from].retain(|other| other != id);
        let at = to.column + usize::from(side == Beside::After);
        apart.insert(at.min(apart.len()), vec![id.to_owned()]);
        apart.retain(|column| !column.is_empty());
        if apart.len() <= max {
            return apart;
        }
    }
    if to.column >= columns.len() {
        if columns.len() >= max || columns[from].len() == 1 {
            return next;
        }
        next[from].retain(|other| other != id);
        next.push(vec![id.to_owned()]);
        return next;
    }
    if to.column == from {
        let column = &mut next[from];
        if let Some(index) = column.iter().position(|other| other == id) {
            let moved = column.remove(index);
            let row = if to.row > index { to.row - 1 } else { to.row };
            column.insert(row.min(column.len()), moved);
        }
        return next;
    }
    if next[to.column].len() >= tiling.per_column {
        let at = to.row.min(next[to.column].len() - 1);
        let other = std::mem::replace(&mut next[to.column][at], id.to_owned());
        for each in &mut next[from] {
            if each == id {
                each.clone_from(&other);
            }
        }
        return next;
    }
    next[from].retain(|other| other != id);
    let row = to.row.min(next[to.column].len());
    next[to.column].insert(row, id.to_owned());
    next.retain(|column| !column.is_empty());
    next
}

/// How close to a column's side the pointer comes for the window carried to take a column of its own there.
pub const SIDE_ZONE: f64 = 64.0;

/// A window of the grid where it is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed<'a> {
    pub id: &'a str,
    pub column: usize,
    pub row: usize,
    pub rect: Rect,
}

/// The slot under the pointer: before a window over its upper half, after it over its lower half; near the side of a
/// column, a column of its own there; beyond the last column, a new one. `None` elsewhere (between columns, or on the
/// side they never grow). `columns` is how many the grid has.
pub fn drop_at(slots: &[Placed], point: Point, columns: usize, tiling: Tiling) -> Option<DropSlot> {
    if slots.is_empty() {
        return None;
    }
    let distance = |slot: &&Placed| (point.y - (slot.rect.top + slot.rect.height / 2.0)).abs();
    let across = slots.iter().filter(|slot| point.x >= slot.rect.left && point.x <= slot.rect.left + slot.rect.width);
    if let Some(nearest) = across.min_by(|a, b| distance(a).total_cmp(&distance(b))) {
        let rect = nearest.rect;
        let row = nearest.row + usize::from(point.y > rect.top + rect.height / 2.0);
        let zone = SIDE_ZONE.min(rect.width / 5.0);
        let (left, right) = (point.x < rect.left + zone, point.x > rect.left + rect.width - zone);
        // the columns run from the left in focus mode, from the right over the room
        let side = (left || right).then(|| if left == (tiling.side == Side::Left) { Beside::Before } else { Beside::After });
        return Some(DropSlot { column: nearest.column, row, side });
    }
    let left = slots.iter().map(|slot| slot.rect.left).fold(f64::INFINITY, f64::min);
    let right = slots.iter().map(|slot| slot.rect.left + slot.rect.width).fold(f64::NEG_INFINITY, f64::max);
    let beyond = if tiling.side == Side::Right { point.x < left } else { point.x > right };
    (beyond && !tiling.spread).then_some(DropSlot { column: columns, row: 0, side: None })
}
