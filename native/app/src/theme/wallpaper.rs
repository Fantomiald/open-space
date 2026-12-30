//! What is behind the panels: a picture, made softer under them and dimmed until what is written on it reads
//! (`src/lib/wallpaper-light.ts`, `src/state/wallpaper.ts`). All of it is worked out once per picture and theme, away from
//! the window: a frame only draws two pictures.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use rune::{Color, El, ImageCache, Pixels, PixelsWrap, SurfaceFit, Tx, el};
use snowkite_core::net::files::Answer;
use snowkite_core::net::link::Link;
use snowkite_core::rules::wallpapers::wallpaper_path;

use super::sizes;
use super::style::Rgb;
use crate::Snowkite;

const SOFT_WIDTH: usize = 480;
const SOFT_DRAWN: usize = 1280;
const LARGEST: usize = 2560;
const SOFT_FROM: f64 = 0.3;
const SOFT_RADIUS: usize = 9;
const SATURATION: f32 = 1.4;
const GRAIN: f32 = 3.0;
const EDGE: f64 = 0.01;
const TONE: i32 = 3;
const TEXT_RATIO: f64 = 8.0;
const BUSY_RATIO: f64 = 13.0;
const BUSY_DETAIL: f64 = 0.1;
const MOST_VEIL: f64 = 0.94;
const VEIL_STEP: f64 = 0.02;
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
const LOOK: Duration = Duration::from_millis(30);

/// The darkest and the lightest colours of a picture, but for its rare ones.
type Ends = [Rgb; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    sharp: Ends,
    soft: Ends,
    detail: f64,
}

/// How the panels let what is behind them through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panes {
    /// from 0, no panel at all, to 1
    pub opacity: f32,
    veil: f32,
    soft: f32,
}

impl Default for Panes {
    fn default() -> Self {
        Self { opacity: 1.0, veil: 0.0, soft: 1.0 }
    }
}

impl Panes {
    pub fn see_through(self) -> bool {
        self.opacity < 1.0
    }

    /// The veil and a panel's colour over it, as one: each layer as large as the window is dear to the graphics card.
    fn over_picture(self, color: Color, floor: Color) -> Color {
        let (opacity, veil) = (f64::from(self.opacity), f64::from(self.veil));
        let whole = opacity + (1.0 - opacity) * veil;
        if whole <= 0.0 {
            return Color::TRANSPARENT;
        }
        Color::srgb(Rgb::of(floor).mix(Rgb::of(color), opacity / whole).packed()).alpha(whole as f32)
    }

    /// With the colours text may then be written on.
    pub(super) fn over(light: Option<&Light>, opacity: f32, floor: Rgb, surfaces: [Rgb; 2], text: Rgb) -> (Self, Vec<Rgb>) {
        let soft = (f64::from(opacity) / SOFT_FROM).min(1.0);
        let plain = Self { opacity, veil: 0.0, soft: soft as f32 };
        let Some(light) = light else { return (plain, vec![]) };
        let ends: Ends = std::array::from_fn(|at| light.sharp[at].mix(light.soft[at], soft));
        let seen = |veil: f64| -> Vec<Rgb> { surfaces.iter().flat_map(|surface| ends.map(|end| end.mix(floor, veil).mix(*surface, f64::from(opacity)))).collect() };
        let ratio = TEXT_RATIO + (BUSY_RATIO - TEXT_RATIO) * (light.detail / BUSY_DETAIL).min(1.0) * (1.0 - soft);
        let steps = (MOST_VEIL / VEIL_STEP).round() as u32;
        let veil = (0..steps).map(|step| f64::from(step) * VEIL_STEP).find(|veil| seen(*veil).iter().all(|ground| text.contrast(*ground) >= ratio)).unwrap_or(MOST_VEIL);
        (Self { veil: veil as f32, ..plain }, if opacity < 1.0 { seen(veil) } else { vec![] })
    }
}

/// Eight-bit pixels, opaque: what shows through a picture is black.
struct Raster {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

impl Raster {
    fn color(&self, at: usize) -> Rgb {
        Rgb([self.data[at * 4], self.data[at * 4 + 1], self.data[at * 4 + 2]])
    }

    /// Each pixel is the mean of those it stands for.
    fn narrowed(&self, width: usize) -> Self {
        let width = width.min(self.width).max(1);
        let height = (width * self.height / self.width).max(1);
        let span = |at: usize, of: usize, from: usize| (at * from / of, ((at + 1) * from / of).max(at * from / of + 1));
        let mut data = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            let (top, bottom) = span(y, height, self.height);
            for x in 0..width {
                let (left, right) = span(x, width, self.width);
                let mut sums = [0_u64; 3];
                for row in top..bottom {
                    for pixel in self.data[(row * self.width + left) * 4..(row * self.width + right) * 4].as_chunks::<4>().0 {
                        sums.iter_mut().zip(pixel).for_each(|(sum, part)| *sum += u64::from(*part));
                    }
                }
                let count = ((bottom - top) * (right - left)) as u64;
                data.extend(sums.map(|sum| ((sum + count / 2) / count) as u8));
                data.push(255);
            }
        }
        Self { width, height, data }
    }

    fn is_light(&self) -> bool {
        let sum: f64 = self.data.as_chunks::<4>().0.iter().map(|pixel| f64::from((0..3).map(|channel| LUMA[channel] * f32::from(pixel[channel])).sum::<f32>())).sum();
        sum / (self.width * self.height) as f64 > 127.5
    }

    /// A light picture on a dark theme, or the other way round: taken to the theme's side with its colours, which a veil
    /// alone would turn grey.
    fn toned(&mut self, dark_theme: bool) {
        let curve: [u8; 256] = std::array::from_fn(|value| {
            let part = value as f32 / 255.0;
            (255.0 * if dark_theme { part.powi(TONE) } else { 1.0 - (1.0 - part).powi(TONE) }).round() as u8
        });
        for pixel in self.data.as_chunks_mut::<4>().0 {
            pixel[..3].iter_mut().for_each(|part| *part = curve[usize::from(*part)]);
        }
    }

    fn pixels(self) -> Pixels {
        Pixels::from_rgba(self.width as u32, self.height as u32, self.data)
    }
}

/// The mean of its neighbours, along lines of `length` values `step` apart.
fn spread(from: &[f32], to: &mut [f32], length: usize, starts: impl Iterator<Item = usize>, step: usize) {
    let share = 1.0 / (SOFT_RADIUS * 2 + 1) as f32;
    for start in starts {
        let value = |at: isize| from[start + at.clamp(0, length as isize - 1) as usize * step];
        let reach = SOFT_RADIUS as isize;
        let mut sum: f32 = (-reach..=reach).map(value).sum();
        for at in 0..length {
            to[start + at * step] = sum * share;
            sum += value(at as isize + reach + 1) - value(at as isize - reach);
        }
    }
}

struct Soft {
    width: usize,
    height: usize,
    planes: [Vec<f32>; 3],
}

impl Soft {
    fn of(raster: &Raster) -> Self {
        let (width, height) = (raster.width, raster.height);
        let mut planes = [0, 1, 2].map(|channel| {
            let mut plane: Vec<f32> = raster.data.iter().skip(channel).step_by(4).map(|part| f32::from(*part)).collect();
            let mut other = vec![0.0; plane.len()];
            for _ in 0..3 {
                spread(&plane, &mut other, width, (0..height).map(|line| line * width), 1);
                spread(&other, &mut plane, height, 0..width, width);
            }
            plane
        });
        for at in 0..width * height {
            let grey: f32 = (0..3).map(|channel| LUMA[channel] * planes[channel][at]).sum();
            for plane in &mut planes {
                plane[at] = (grey + (plane[at] - grey) * SATURATION).clamp(0.0, 255.0);
            }
        }
        Self { width, height, planes }
    }

    fn color(&self, at: usize) -> Rgb {
        Rgb(std::array::from_fn(|channel| self.planes[channel][at].round() as u8))
    }

    /// Larger, with a grain that hides the steps between two shades.
    fn drawn(&self) -> Raster {
        let (width, height) = (SOFT_DRAWN, (SOFT_DRAWN * self.height / self.width).max(1));
        let place = |at: usize, of: usize, from: usize| {
            let at = ((at as f32 + 0.5) * from as f32 / of as f32 - 0.5).clamp(0.0, (from - 1) as f32);
            (at as usize, (at as usize + 1).min(from - 1), at.fract())
        };
        let across: Vec<_> = (0..width).map(|x| place(x, width, self.width)).collect();
        let mut noise = 0x9e37_79b9_u32;
        let mut data = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            let (top, bottom, low) = place(y, height, self.height);
            for (left, right, aside) in &across {
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let grain = (noise as f32 / u32::MAX as f32 - 0.5) * GRAIN;
                for plane in &self.planes {
                    let line = |row: usize| plane[row * self.width + left] * (1.0 - aside) + plane[row * self.width + right] * aside;
                    data.push((line(top) * (1.0 - low) + line(bottom) * low + grain).round() as u8);
                }
                data.push(255);
            }
        }
        Raster { width, height, data }
    }
}

fn ends_of(count: usize, color: impl Fn(usize) -> Rgb) -> (Ends, Vec<f64>) {
    let mut colors: Vec<(f64, Rgb)> = (0..count).step_by(7).map(|at| (color(at).luminance(), color(at))).collect();
    let lights = colors.iter().map(|(light, _)| *light).collect();
    colors.sort_by(|a, b| a.0.total_cmp(&b.0));
    let edge = (colors.len() as f64 * EDGE) as usize;
    ([colors[edge].1, colors[colors.len() - 1 - edge].1], lights)
}

fn light_of(small: &Raster, soft: &Soft) -> Light {
    let count = small.width * small.height;
    let (sharp, lights) = ends_of(count, |at| small.color(at));
    let (blurred, soft_lights) = ends_of(count, |at| soft.color(at));
    let detail = lights.iter().zip(&soft_lights).map(|(a, b)| (a - b).abs()).sum::<f64>() / lights.len() as f64;
    Light { sharp, soft: blurred, detail }
}

/// A picture ready to be drawn.
pub struct Backdrop {
    sharp: Pixels,
    soft: Pixels,
    size: [f32; 2],
    pub(super) light: Light,
}

/// The pixels of a file, or None when it is no picture.
fn decoded(bytes: Vec<u8>) -> Option<Raster> {
    let image = ImageCache::new(Arc::new(|| {})).load(bytes);
    image.wait().ok()?;
    let (width, height, data) = image.pixels().to_rgba()?;
    (width > 1 && height > 1).then_some(Raster { width: width as usize, height: height as usize, data })
}

pub fn is_picture(bytes: Vec<u8>) -> bool {
    decoded(bytes).is_some()
}

fn prepare(bytes: Vec<u8>, dark_theme: bool) -> Option<Backdrop> {
    let mut whole = decoded(bytes)?;
    if whole.width > LARGEST {
        whole = whole.narrowed(LARGEST);
    }
    let mut small = whole.narrowed(SOFT_WIDTH);
    if small.is_light() == dark_theme {
        small.toned(dark_theme);
        whole.toned(dark_theme);
    }
    let soft = Soft::of(&small);
    let light = light_of(&small, &soft);
    Some(Backdrop { size: [whole.width as f32, whole.height as f32], sharp: whole.pixels(), soft: soft.drawn().pixels(), light })
}

/// The picture chosen, as the settings say it.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub id: String,
    pub version: String,
    pub opacity: f32,
}

#[derive(Default)]
enum Coming {
    #[default]
    Nothing,
    Asked(Answer<Vec<u8>>, bool),
    Prepared(Receiver<Option<Backdrop>>),
}

#[derive(Default)]
pub struct Wallpaper {
    /// what is shown, being fetched or failed: its address, and whether the theme is dark
    of: Option<(String, bool)>,
    coming: Coming,
    pub(super) shown: Option<Backdrop>,
    window: RefCell<(String, [f32; 2])>,
    /// where the panels are in each window
    places: RefCell<HashMap<String, [f32; 4]>>,
}

impl Wallpaper {
    pub(super) fn draws(&self, window: &str, size: [f32; 2]) {
        *self.window.borrow_mut() = (window.to_owned(), size);
    }

    /// True when what is shown changed.
    pub(super) fn follow(&mut self, wanted: &Wanted, light_theme: bool, link: Option<&Link>, tx: &mut Tx) -> bool {
        let of = (!wanted.id.is_empty()).then(|| (wallpaper_path(&wanted.id, &wanted.version, !light_theme, false), !light_theme));
        if self.of != of {
            // no server yet: asked for again at the next frame
            if of.is_some() && link.is_none() {
                return false;
            }
            self.coming = match (&of, link) {
                (Some((path, dark)), Some(link)) => Coming::Asked(link.fetch(path.clone()), *dark),
                _ => Coming::Nothing,
            };
            self.of = of;
            if self.of.is_none() {
                return self.shown.take().is_some();
            }
        }
        match &mut self.coming {
            Coming::Nothing => return false,
            Coming::Asked(answer, dark) => match answer.try_recv() {
                Ok(None) => {}
                Ok(Some(Ok(bytes))) => {
                    let (told, prepared) = std::sync::mpsc::channel();
                    let dark = *dark;
                    std::thread::spawn(move || {
                        // nobody waits for it any more: another was chosen
                        let _ = told.send(prepare(bytes, dark));
                    });
                    self.coming = Coming::Prepared(prepared);
                }
                Ok(Some(Err(_))) | Err(_) => {
                    self.coming = Coming::Nothing;
                    return self.shown.take().is_some();
                }
            },
            Coming::Prepared(prepared) => match prepared.try_recv() {
                Err(TryRecvError::Empty) => {}
                answer => {
                    self.coming = Coming::Nothing;
                    self.shown = answer.ok().flatten();
                    return true;
                }
            },
        }
        tx.wake_after(LOOK);
        false
    }

    /// Asked for again: the server is back.
    pub(super) fn retry(&mut self) {
        if self.shown.is_none() {
            self.of = None;
        }
    }

    /// Behind everything a window draws.
    pub(super) fn floor(&self, panes: Panes, floor: Color) -> Option<El> {
        let shown = self.shown.as_ref()?;
        let whole = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
        let veil = (panes.veil > 0.0).then(|| whole().fill(floor.alpha(panes.veil)));
        Some(whole().key("wallpaper").a11y_hidden().pixels_fit(&shown.sharp, SurfaceFit::Fill).children(veil))
    }

    /// Where the picture is, from the corner of a panel at `x`, `y`, as large as it must be to cover the window.
    fn seen_from(&self, size: [f32; 2], [x, y, ..]: [f32; 4]) -> [f32; 4] {
        let window = self.window.borrow().1;
        let scale = (window[0] / size[0]).max(window[1] / size[1]);
        let [wide, high] = size.map(|side| side * scale);
        [(window[0] - wide) / 2.0 - x, (window[1] - high) / 2.0 - y, wide, high]
    }

    /// A black picture of the shape of the window the tests draw.
    #[cfg(test)]
    pub(super) fn wear_for_a_test(&mut self) {
        let raster = || Raster { width: 12, height: 8, data: [0, 0, 0, 255].repeat(96) };
        let light = light_of(&raster(), &Soft::of(&raster()));
        self.shown = Some(Backdrop { sharp: raster().pixels(), soft: raster().pixels(), size: [12.0, 8.0], light });
    }

    #[cfg(test)]
    pub(super) fn seen_by(&self, key: &str) -> [f32; 4] {
        let at = self.places.borrow()[&format!("{} {key}", self.window.borrow().0)];
        self.seen_from(self.shown.as_ref().expect("a picture").size, at)
    }

    /// What a panel is on: the picture where it stands in the window, so that it hides what it is over, then its own
    /// colour.
    pub(super) fn ground(&self, key: &str, fill: [(f32, Color); 2], panes: Panes, floor: Color, radius: f32) -> El {
        let whole = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(radius);
        let edge = Some(sizes::BORDER);
        let tint = whole().linear_gradient(std::f32::consts::PI, fill.map(|(at, color)| (at, panes.over_picture(color, floor))));
        let ground = el().pin(edge, edge, edge, edge).key("ground").a11y_hidden();
        let Some(shown) = &self.shown else { return ground.child(tint) };
        let place = format!("{} {key}", self.window.borrow().0);
        let at = self.places.borrow().get(&place).copied();
        let ground = ground.on_drawn_layout(move |app: &mut Snowkite, rect| {
            app.look.wallpaper.places.get_mut().insert(place.clone(), rect);
        });
        let Some(at) = at else { return ground.child(tint) };
        let place = self.seen_from(shown.size, at);
        let sharp = (panes.soft < 1.0).then(|| whole().pixels_wrap(&shown.sharp, place, PixelsWrap::Extend));
        let soft = (panes.soft > 0.0).then(|| whole().pixels_wrap(&shown.soft, place, PixelsWrap::Extend).opacity(panes.soft));
        ground.children(sharp).children(soft).child(tint)
    }
}

/// The place of the ground of an opaque panel: what the panel holds stays the same when it becomes see-through.
pub(super) fn no_ground() -> El {
    el().key("ground").absolute(0.0, 0.0).size(0.0, 0.0)
}

pub(super) const PANEL_RADIUS: f32 = sizes::RADIUS_LG - sizes::BORDER;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::style::{built_in, built_ins};
    use crate::theme::{Choice, Theme};

    fn raster(color: impl Fn(usize, usize) -> [u8; 3]) -> Raster {
        let (width, height) = (96, 60);
        let data = (0..width * height)
            .flat_map(|at| {
                let [r, g, b] = color(at % width, at / width);
                [r, g, b, 255]
            })
            .collect();
        Raster { width, height, data }
    }

    fn lit(shown: &Raster) -> Light {
        light_of(shown, &Soft::of(shown))
    }

    fn checks() -> Raster {
        raster(|x, y| if (x / 4 + y / 4) % 2 == 1 { [255; 3] } else { [0; 3] })
    }

    /// The colours text is on, of a style over a picture.
    fn grounds(theme: &Theme, light: &Light, opacity: f32) -> Vec<Rgb> {
        let c = &theme.colors;
        Panes::over(Some(light), opacity, Rgb::of(c.floor), [c.nav, c.work].map(Rgb::of), Rgb::of(c.text)).1
    }

    #[test]
    fn text_reads_over_any_picture_in_every_style_at_any_opacity() {
        let pictures = [raster(|_, _| [255; 3]), raster(|_, _| [0; 3]), checks(), raster(|x, _| [x as u8 * 2, 40, 255 - x as u8])];
        for light in pictures.iter().map(lit) {
            for name in built_ins() {
                let style = built_in(name).unwrap();
                for opacity in [0.0, 0.15, 0.3, 0.6, 0.99] {
                    let over = Theme::over(name, &style, opacity, Some(&light)).colors;
                    for ground in grounds(&Theme::of(name, &style), &light, opacity) {
                        for ink in [over.text, over.text_secondary, over.text_muted, over.text_faint] {
                            assert!(Rgb::of(ink).contrast(ground) >= 4.5, "{name} at {opacity}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn opaque_panels_are_those_of_the_style() {
        for name in built_ins() {
            let style = built_in(name).unwrap();
            let (plain, light) = (Theme::of(name, &style), lit(&checks()));
            assert_eq!(Theme::over(name, &style, 1.0, None), plain);
            assert_eq!(Theme::over(name, &style, 1.0, Some(&light)).colors, plain.colors);
        }
        let choice = Choice::read(&serde_json::json!({}));
        assert_eq!((choice.wallpaper.id.as_str(), choice.wallpaper.opacity), ("", 1.0));
    }

    #[test]
    fn dialogs_and_menus_stay_opaque_over_see_through_panels() {
        let style = built_in("classic").unwrap();
        let (plain, over) = (Theme::of("classic", &style).colors, Theme::over("classic", &style, 0.0, Some(&lit(&checks()))));
        assert_eq!((over.colors.work, over.colors.field, over.colors.floor), (plain.work, plain.field, plain.floor));
        assert_eq!((over.colors.canvas.a, over.sheet(), over.step()), (0.0, Color::TRANSPARENT, plain.node));
    }

    #[test]
    fn a_veil_and_a_panel_make_one_colour() {
        let panes = Panes { opacity: 0.5, veil: 0.5, soft: 1.0 };
        let one = panes.over_picture(Color::WHITE, Color::BLACK);
        assert_eq!((one.a, Rgb::of(one)), (0.75, Rgb([170; 3])));
        let bare = Panes { opacity: 0.0, veil: 0.0, soft: 0.0 };
        assert_eq!(bare.over_picture(Color::WHITE, Color::BLACK), Color::TRANSPARENT);
    }

    #[test]
    fn every_picture_that_comes_with_snowkite_opens_in_both_versions() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../public");
        for id in snowkite_core::rules::wallpapers::WALLPAPERS {
            for dark in [true, false] {
                let bytes = std::fs::read(format!("{folder}{}", wallpaper_path(id, "auto", dark, true))).expect(id);
                assert_eq!(decoded(bytes).expect(id).is_light(), !dark, "{id}");
                let whole = std::fs::metadata(format!("{folder}{}", wallpaper_path(id, "auto", dark, false))).expect(id);
                assert!(whole.len() < 400_000, "{id} weighs {}", whole.len());
            }
        }
        assert!(prepare(b"not a picture".to_vec(), true).is_none());
    }

    #[test]
    fn a_large_picture_is_cut_to_what_a_screen_shows() {
        let wide = Raster { width: 400, height: 100, data: (0..40_000).flat_map(|at| if at % 2 == 0 { [0, 0, 0, 255] } else { [200, 100, 50, 255] }).collect() };
        let narrowed = wide.narrowed(200);
        assert_eq!((narrowed.width, narrowed.height, narrowed.color(0)), (200, 50, Rgb([100, 50, 25])));
        assert_eq!(Soft::of(&narrowed).drawn().width, SOFT_DRAWN);
    }
}
