//! The widths at which the layout changes (`src/lib/media.ts`), in the window's logical pixels (16 to the page's rem).

/// Wide enough for the two-column layout.
pub fn is_wide(width: f32) -> bool {
    width >= 60.01 * 16.0
}

/// Wide enough for the home to be split.
pub fn is_split_home(width: f32) -> bool {
    width >= 44.01 * 16.0
}

pub fn is_small(width: f32) -> bool {
    width <= 40.0 * 16.0
}
