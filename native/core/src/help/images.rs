//! Pictures attached to a message (`src/lib/images.ts`): which are shrunk, and to what. The window encodes them.

/// The longest side Claude looks at, in pixels.
const LONGEST_SIDE: u32 = 1568;
/// Past this size, a shrunk picture goes as JPEG rather than PNG (the server takes 5 MB a picture).
pub const PNG_LIMIT_BYTES: usize = 2_500_000;
/// Pictures per message (as on the server).
pub const MAX_IMAGES: usize = 8;

pub fn is_picture(media_type: &str) -> bool {
    media_type.starts_with("image/")
}

/// The size to redraw a picture at, none when it goes as it is: small, light and of a type Claude reads.
pub fn fit(width: u32, height: u32, media_type: &str, bytes: usize) -> Option<(u32, u32)> {
    let longest = width.max(height);
    let accepted = matches!(media_type, "image/png" | "image/jpeg" | "image/gif" | "image/webp");
    if longest <= LONGEST_SIDE && accepted && bytes <= PNG_LIMIT_BYTES {
        return None;
    }
    let scale = (f64::from(LONGEST_SIDE) / f64::from(longest.max(1))).min(1.0);
    let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    Some((side(width), side(height)))
}
