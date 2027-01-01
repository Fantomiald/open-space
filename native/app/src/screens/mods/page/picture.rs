//! What a mod of the catalogue looks like, on the cards that offer it and in the ready-made dashboards: its picture, painted
//! in the colours of the style in use (`shared/mod-previews.ts`).

use std::cell::RefCell;
use std::collections::HashMap;

use rune::theme::srgb_encode;
use rune::{Color, El, Pixels, SurfaceFit, el, row};
use snowkite_core::protocol::CatalogMod;
use snowkite_core::words::language;

use crate::Snowkite;
use crate::icons::tools::mod_mark;
use crate::screens::shared::media::pixels;
use crate::theme::{Theme, sizes};

/// Of one plane, in pixels.
const WIDE: usize = 960;
const HIGH: usize = 600;
const SHAPE: f32 = WIDE as f32 / HIGH as f32;
/// Where the bottom of one that is cut starts to fade.
const FADE: f32 = 0.16;

type Inks = [[u8; 3]; 9];

/// The colours the planes are made of, in the order of `PREVIEW_PLANES`.
fn inks(theme: &Theme) -> Inks {
    let c = &theme.colors;
    let bytes = |color: Color| [color.r, color.g, color.b].map(|channel| (srgb_encode(channel) * 255.0).round() as u8);
    [c.text, c.text_muted, c.field, c.reply, c.permission, c.error, c.working, c.compact, c.peer].map(bytes)
}

/// `paintPreview` of the page: each byte of a plane is how much of its colour is there, already times how opaque it is.
fn painted(planes: &[u8], inks: &Inks) -> Vec<u8> {
    let size = WIDE * HIGH;
    let mut all = vec![0; size * 4];
    for (at, pixel) in all.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (mut mixed, mut weight) = ([0_u32; 3], 0_u32);
        for (index, ink) in inks.iter().enumerate() {
            let share = u32::from(planes[(index / 3 * size + at) * 4 + index % 3]);
            if share > 0 {
                weight += share;
                for (sum, channel) in mixed.iter_mut().zip(ink) {
                    *sum += share * u32::from(*channel);
                }
            }
        }
        if weight > 0 {
            let [red, green, blue] = mixed.map(|sum| ((sum + weight / 2) / weight) as u8);
            *pixel = [red, green, blue, weight.min(255) as u8];
        }
    }
    all
}

/// The one of this address in these colours, painted again when they change. None when it is no picture of the catalogue.
fn in_colors(address: &str, planes: &Pixels, inks: Inks) -> Option<Pixels> {
    thread_local! {
        static PAINTED: RefCell<HashMap<String, (Inks, Pixels)>> = RefCell::default();
    }
    PAINTED.with_borrow_mut(|known| {
        if let Some((_, picture)) = known.get(address).filter(|(worn, _)| *worn == inks) {
            return Some(picture.clone());
        }
        let (width, height, rgba) = planes.to_rgba()?;
        if (width as usize, height as usize) != (WIDE, HIGH * inks.len() / 3) {
            return None;
        }
        let picture = Pixels::from_rgba(WIDE as u32, HIGH as u32, painted(&rgba, &inks));
        known.insert(address.to_owned(), (inks, picture.clone()));
        Some(picture)
    })
}

/// Its picture, in a place of this size: cut at the right or at the bottom. Its mark when the picture is missing.
pub fn of_catalog(app: &Snowkite, entry: &CatalogMod, (width, height): (f32, f32)) -> El {
    let theme = &app.look.theme;
    let address = format!("/mod-catalog/{}/preview.{}.webp", entry.id, language());
    let shown = pixels(app, &address).map(|planes| match planes.and_then(|planes| in_colors(&address, &planes, inks(theme))) {
        Some(picture) => {
            let (wide, high) = if width >= height * SHAPE { (width, width / SHAPE) } else { (height * SHAPE, height) };
            el().absolute(0.0, 0.0).size(wide, high).pixels_fit(&picture, SurfaceFit::Fill)
        }
        None => row().size(width, height).items_center().justify_center().child(mod_mark(Some(&entry.id), entry.icon.as_str(), None, sizes::ICON_LG, theme.colors.text_faint)),
    });
    el().size(width, height).clip_soft(0.0).mask_fade_y(0.0, FADE).children(shown).inert().a11y_hidden()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_takes_the_colours_it_is_given_as_much_as_its_planes_say() {
        let mut planes = vec![0; WIDE * HIGH * 3 * 4];
        planes[0] = 255;
        // half of the second colour of the last plane, over nothing
        planes[(2 * WIDE * HIGH + 1) * 4 + 1] = 128;
        // two colours, half each
        planes[2 * 4 + 1] = 100;
        planes[(WIDE * HIGH + 2) * 4] = 100;
        let mut inks: Inks = [[0; 3]; 9];
        (inks[0], inks[1], inks[3], inks[7]) = ([10, 20, 30], [200, 0, 0], [0, 100, 0], [7, 8, 9]);
        let all = painted(&planes, &inks);
        assert_eq!(all.as_chunks::<4>().0[..4], [[10, 20, 30, 255], [7, 8, 9, 128], [100, 50, 0, 200], [0; 4]]);
    }
}
