//! What a box of the grid and the floating windows get from the page around them (`src/command/boxes.ts`).

use super::{Rect, round};

/// The box on whole pixels. Its edges are rounded rather than its size, so boxes side by side on half pixels keep their
/// gap and the last one ends on the edge.
pub fn whole_pixels(Rect { left, top, width, height }: Rect) -> Rect {
    let (x, y) = (round(left), round(top));
    Rect { left: x, top: y, width: round(left + width) - x, height: round(top + height) - y }
}
