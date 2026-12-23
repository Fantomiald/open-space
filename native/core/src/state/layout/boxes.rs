//! What a box of the grid and the floating windows get from the page around them (`src/command/boxes.ts`).

use super::pip::{PIP_MARGIN, Surface};
use super::{Rect, Size, round};

/// The box on whole pixels. Its edges are rounded rather than its size, so boxes side by side on half pixels keep their
/// gap and the last one ends on the edge.
pub fn whole_pixels(Rect { left, top, width, height }: Rect) -> Rect {
    let (x, y) = (round(left), round(top));
    Rect { left: x, top: y, width: round(left + width) - x, height: round(top + height) - y }
}

/// The window for the floating windows (mods, the browser out of its window): they stay under the header, which may
/// wrap. `header_bottom` is `None` without a header across the top, `strip_top` without a strip along the bottom.
pub fn floating_surface(window: Size, header_bottom: Option<f64>, strip_top: Option<f64>) -> Surface {
    let height = round(strip_top.unwrap_or(window.height));
    Surface { width: window.width, height, top: Some(round(header_bottom.unwrap_or(0.0)) + PIP_MARGIN) }
}
