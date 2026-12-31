//! The picture a user chooses as a logo (`src/lib/logo-picture.ts`): made small and square once, then drawn from the
//! preferences or a mod's manifest.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rune::{Image, ImageCache, ImageLimits, Pixels, SurfaceFit};

use super::tools::is_logo_picture;

pub(super) const PREFIX: &str = "data:image/png;base64,";
/// Its side, in pixels.
const SIDE: u32 = 96;
/// How many are kept ready to draw.
const MOST: usize = 128;

/// Any kind of picture Rune reads, no larger than `SIDE`; blocks until it is read.
fn read(bytes: Vec<u8>) -> Option<Image> {
    static READER: LazyLock<ImageCache> = LazyLock::new(|| ImageCache::new(Arc::new(|| {})));
    let limits = ImageLimits::new().with_first_frame_only(true);
    let image = READER.load_resized_with_limits(bytes, [SIDE as f32; 2], 1.0, SurfaceFit::Fit, limits);
    image.wait().is_ok_and(|[width, height]| width > 0 && height > 0).then_some(image)
}

/// The colour at a point of a picture, between its pixels; clear outside it. Premultiplied by its alpha.
fn between(rgba: &[u8], (width, height): (i64, i64), x: f32, y: f32) -> [f32; 4] {
    let (left, top) = (x.floor(), y.floor());
    let mut mixed = [0.0; 4];
    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let part = |at: f32, low: f32, one: i64| if one == 0 { 1.0 - (at - low) } else { at - low };
        let share = part(x, left, dx) * part(y, top, dy);
        // its edge goes on, so that it is not faded there
        let (column, line) = ((left as i64 + dx).clamp(0, width - 1), (top as i64 + dy).clamp(0, height - 1));
        let at = ((line * width + column) * 4) as usize;
        let alpha = f32::from(rgba[at + 3]) * share;
        for channel in 0..3 {
            mixed[channel] += f32::from(rgba[at + channel]) * alpha / 255.0;
        }
        mixed[3] += alpha;
    }
    mixed
}

/// The picture whole in the middle of a clear square, its longest side as long as the square.
fn squared(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let scale = SIDE as f32 / width.max(height) as f32;
    let (wide, high) = (width as f32 * scale, height as f32 * scale);
    let (left, top) = ((SIDE as f32 - wide) / 2.0, (SIDE as f32 - high) / 2.0);
    let mut square = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for line in 0..SIDE {
        for column in 0..SIDE {
            let (x, y) = (column as f32 + 0.5 - left, line as f32 + 0.5 - top);
            if x < 0.0 || y < 0.0 || x > wide || y > high {
                square.extend([0; 4]);
                continue;
            }
            let [red, green, blue, alpha] = between(rgba, (width.into(), height.into()), x / scale - 0.5, y / scale - 0.5);
            let whole = |channel: f32| if alpha > 0.0 { (channel * 255.0 / alpha).round() as u8 } else { 0 };
            square.extend([whole(red), whole(green), whole(blue), alpha.round() as u8]);
        }
    }
    square
}

/// The logo made of a file the user chose, as the preferences keep it; none when it cannot be read. Reads and draws the
/// whole file: not for the thread of the window.
pub fn logo_picture(bytes: Vec<u8>) -> Option<String> {
    let (width, height, rgba) = read(bytes)?.pixels().to_rgba()?;
    let png = Pixels::from_rgba(SIDE, SIDE, squared(width, height, &rgba)).to_png().ok()?;
    Some(format!("{PREFIX}{}", STANDARD.encode(png))).filter(|logo| is_logo_picture(logo))
}

/// A picture of the app itself, by its name: read once, and made small.
pub fn bundled(name: &str, bytes: &'static [u8]) -> Option<Pixels> {
    thread_local! {
        static READ: RefCell<HashMap<String, Option<Image>>> = RefCell::default();
    }
    READ.with_borrow_mut(|known| known.entry(name.to_owned()).or_insert_with(|| read(bytes.to_vec())).as_ref().map(|image| image.pixels().clone()))
}

/// What to draw for a chosen picture (`is_logo_picture`), read once; none when it is no picture after all.
pub(super) fn pixels(logo: &str) -> Option<Pixels> {
    thread_local! {
        static READ: RefCell<HashMap<String, Option<Image>>> = RefCell::default();
    }
    READ.with_borrow_mut(|known| {
        if let Some(image) = known.get(logo) {
            return image.as_ref().map(|image| image.pixels().clone());
        }
        if known.len() >= MOST {
            known.clear();
        }
        let image = logo.strip_prefix(PREFIX).and_then(|data| STANDARD.decode(data).ok()).and_then(read);
        known.entry(logo.to_owned()).or_insert(image).as_ref().map(|image| image.pixels().clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        Pixels::from_rgba(width, height, color.repeat((width * height) as usize)).to_png().expect("a PNG")
    }

    /// The square the logo holds.
    fn square(logo: &str) -> Vec<u8> {
        let (width, height, rgba) = pixels(logo).expect("a picture").to_rgba().expect("its pixels");
        assert_eq!((width, height), (SIDE, SIDE));
        rgba
    }

    fn at(square: &[u8], x: usize, y: usize) -> [u8; 4] {
        square.as_chunks::<4>().0[y * SIDE as usize + x]
    }

    #[test]
    fn a_chosen_picture_is_made_a_small_square_with_all_of_it_in_the_middle() {
        const RED: [u8; 4] = [200, 30, 30, 255];
        // larger, smaller, and higher than wide
        for (width, height, inside, outside) in [(400, 200, (48, 26), (48, 20)), (8, 4, (48, 26), (48, 20)), (10, 40, (48, 1), (30, 48))] {
            let square = square(&logo_picture(png(width, height, RED)).expect("a logo"));
            assert_eq!(at(&square, 48, 48), RED, "{width} x {height}");
            assert_eq!(at(&square, inside.0, inside.1), RED, "{width} x {height}");
            assert_eq!(at(&square, outside.0, outside.1)[3], 0, "{width} x {height}");
        }
    }

    #[test]
    fn a_drawing_is_taken_too_and_what_is_no_picture_is_not() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 2 2"><path fill="#0000ff" d="M0 0h2v2H0z"/></svg>"##;
        assert_eq!(at(&square(&logo_picture(svg.to_vec()).expect("a logo")), 48, 48), [0, 0, 255, 255]);
        let cut = &png(300, 300, [1, 2, 3, 255])[..60];
        for bad in [&b""[..], b"hello", cut] {
            assert_eq!(logo_picture(bad.to_vec()), None);
        }
    }

    #[test]
    fn a_picture_that_cannot_be_read_draws_nothing_of_its_own() {
        let bad = format!("{PREFIX}iVBORw0KGgo=");
        assert!(is_logo_picture(&bad));
        assert!(pixels(&bad).is_none() && pixels(&bad).is_none());
    }
}
