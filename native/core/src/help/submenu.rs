//! Where a menu opens so that it stays in the window (`src/lib/submenu.ts`).

#[derive(Debug, Clone, Copy)]
pub struct Item {
    pub left: f32,
    pub right: f32,
    pub top: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Right,
    Left,
}

/// Between a submenu and its item.
pub const GAP: f32 = 4.0;
/// Between a menu and the window's edges.
pub const EDGE: f32 = 8.0;

/// Where a submenu opens beside its item, as (left, top, side): on the right when it fits, else on the left, else on
/// the side with more room, kept inside the window; its top at the item's, raised when it would pass the bottom.
pub fn submenu_place(item: Item, size: Size, view: Size, gap: f32) -> (f32, f32, Side) {
    let fits_right = item.right + gap + size.width <= view.width - gap;
    let fits_left = item.left - gap - size.width >= gap;
    let side = if fits_right || (!fits_left && view.width - item.right >= item.left) { Side::Right } else { Side::Left };
    let wanted = if side == Side::Right { item.right + gap } else { item.left - gap - size.width };
    // not `clamp`: a menu wider than the window must not panic
    let left = wanted.min(view.width - gap - size.width).max(gap);
    let top = (item.top - gap).min(view.height - gap - size.height).max(gap);
    (left, top, side)
}

/// Where a menu opens at the pointer, as (left, top).
pub fn menu_place((x, y): (f32, f32), size: Size, view: Size, edge: f32) -> (f32, f32) {
    let left = if x + size.width <= view.width - edge { x } else { x - size.width };
    let top = if y + size.height <= view.height - edge { y } else { view.height - edge - size.height };
    (left.min(view.width - edge - size.width).max(edge), top.max(edge))
}
