//! The mods' windows over the sessions (`src/state/mods.ts`, `mod-opening.ts`, `mods-news.ts`): where each one sits and
//! how it is resized, how the user likes each one opened, and whether one has news. Pure functions.

use serde::{Deserialize, Serialize};

use crate::protocol::Mod;
use crate::rules::js::round;
use crate::state::layout::out::MOD_HEAD;
use crate::state::layout::pip::{PIP_MARGIN, Surface, place_pip};
use crate::state::layout::windows::Edge;
use crate::state::layout::{Point, Rect, Size};

/// The sizes a window may be given, its title bar aside (`MOD_SIZE`, shared/mods.ts).
const WIDTH: (f64, f64) = (240.0, 1280.0);
const HEIGHT: (f64, f64) = (120.0, 900.0);
/// the first window opens at the top left, under the header; the next ones beside it
const OPENING_TOP: f64 = 72.0;
const STEP: f64 = 32.0;
const RAIL_WIDTH: f64 = 72.0;
const FLOATING_LEFT: f64 = 72.0;
const FLOATING_RIGHT: f64 = 24.0;
const FLOATING_TOP: f64 = 72.0;

/// The size the user gave a window, title bar aside.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowSize {
    pub width: f64,
    pub height: f64,
}

/// Where the user left a mod's window: `size` once they resized it (until then the mod's own size), folded to its title
/// or not. Kept between two starts, under [`placement_key`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModPlacement {
    pub left: Option<f64>,
    pub top: Option<f64>,
    pub size: Option<WindowSize>,
    pub folded: bool,
}

pub fn placement_key(id: &str) -> String {
    format!("mod-placement:{id}")
}

fn within(value: f64, min: f64, max: f64) -> f64 {
    value.max(min).min(max.max(min))
}

/// The size of a mod's window, title bar included, no bigger than the page nor taller than its content (`tallest`,
/// once its page told it).
fn sized(size: Size, surface: Surface, tallest: f64) -> Size {
    let across = surface.width - 2.0 * PIP_MARGIN;
    let under = surface.height - surface.top.unwrap_or(PIP_MARGIN) - PIP_MARGIN - MOD_HEAD;
    Size {
        width: round(within(size.width, WIDTH.0.min(across), WIDTH.1.min(across))),
        height: round(within(size.height, HEIGHT.0.min(tallest), HEIGHT.1.min(under).min(tallest)) + MOD_HEAD),
    }
}

/// The windows not placed yet, of these sizes (title bars aside): side by side from the top left, a new row when the
/// page is full.
pub fn opening_spots(sizes: &[Size], surface: Surface) -> Vec<Point> {
    let first = OPENING_TOP.max(surface.top.unwrap_or(0.0));
    let from = PIP_MARGIN.max(RAIL_WIDTH);
    let (mut left, mut top, mut row) = (from, first, 0.0_f64);
    sizes
        .iter()
        .map(|each| {
            let size = sized(*each, surface, f64::INFINITY);
            if left > from && left + size.width > surface.width - PIP_MARGIN {
                (left, top, row) = (from, top + row + PIP_MARGIN, 0.0);
            }
            // past the bottom: they start over at the top, a step aside, so none hides another's title
            if top + MOD_HEAD > surface.height - PIP_MARGIN {
                (left, top) = (from + STEP, first + STEP);
            }
            let spot = Point { x: left, y: top };
            left += size.width + PIP_MARGIN;
            row = row.max(size.height);
            spot
        })
        .collect()
}

/// A mod's window: where the user left it, else at `spot` (see [`opening_spots`]); always within the page. `own`: the
/// size its manifest gives. `content`: the height its page says its content needs; the window is never taller (smaller,
/// the page scrolls).
pub fn mod_box(own: Size, placement: &ModPlacement, spot: Point, surface: Surface, content: Option<f64>) -> Rect {
    let wanted = placement.size.map_or(Size { width: own.width, height: content.unwrap_or(own.height) }, |size| Size { width: size.width, height: size.height });
    let size = sized(wanted, surface, content.unwrap_or(f64::INFINITY));
    let rect = Rect { left: placement.left.unwrap_or(spot.x), top: placement.top.unwrap_or(spot.y), width: size.width, height: size.height };
    place_pip(rect, surface)
}

/// `start` pulled by `edge` by dx, dy: the opposite side or corner stays where it is.
pub fn resize_mod(start: Rect, edge: Edge, dx: f64, dy: f64, surface: Surface, content: Option<f64>) -> Rect {
    let east = matches!(edge, Edge::E | Edge::Ne | Edge::Se);
    let south = matches!(edge, Edge::S | Edge::Se | Edge::Sw);
    let pulled = Size {
        width: start.width
            + if east {
                dx
            } else if edge.west() {
                -dx
            } else {
                0.0
            },
        height: start.height - MOD_HEAD
            + if south {
                dy
            } else if edge.north() {
                -dy
            } else {
                0.0
            },
    };
    let size = sized(pulled, surface, content.unwrap_or(f64::INFINITY));
    let left = if edge.west() { start.left + start.width - size.width } else { start.left };
    let top = if edge.north() { start.top + start.height - size.height } else { start.top };
    Rect {
        left: round(within(left, 0.0, surface.width - size.width)),
        top: round(within(top, surface.top.unwrap_or(0.0), surface.height - size.height)),
        width: size.width,
        height: size.height,
    }
}

/// How the user likes a mod opened.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ModOpening {
    Page,
    Beside,
    Floating,
}

impl ModOpening {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Beside => "beside",
            Self::Floating => "floating",
        }
    }
}

pub fn opening_key(id: &str) -> String {
    format!("mod-opening:{id}")
}

/// As kept under [`opening_key`]; a page until the user chose otherwise.
pub fn mod_opening(kept: Option<&str>) -> ModOpening {
    [ModOpening::Beside, ModOpening::Floating].into_iter().find(|how| Some(how.as_str()) == kept).unwrap_or(ModOpening::Page)
}

/// What opening or closing a mod does to the window, in order: the piece that holds what is open applies it.
#[derive(Debug, Clone, PartialEq)]
pub enum ModStep {
    /// the mod shown as a page, or none
    Page(Option<String>),
    Close(String),
    Open(String),
    /// where to keep its window
    Place(ModPlacement),
    Undock(String),
}

/// `out`: it is in a window of its own. `width`: the mod's own.
pub fn open_as(id: &str, how: ModOpening, out: bool, kept: ModPlacement, width: f64, window_width: f64) -> Vec<ModStep> {
    let owned = || id.to_owned();
    if how == ModOpening::Page {
        return vec![ModStep::Page(Some(owned()))];
    }
    let mut steps = vec![ModStep::Page(None)];
    if !out {
        steps.push(ModStep::Close(owned()));
    }
    steps.push(ModStep::Open(owned()));
    if out || how == ModOpening::Beside {
        return steps;
    }
    let mut placement = ModPlacement { folded: false, ..kept };
    if placement.left.is_none() {
        placement.left = Some(FLOATING_LEFT.max(window_width - width - FLOATING_RIGHT));
        placement.top = Some(FLOATING_TOP);
    }
    steps.extend([ModStep::Place(placement), ModStep::Undock(owned())]);
    steps
}

pub fn is_mod_shown(open: &[String], page: Option<&str>, id: &str) -> bool {
    match page {
        Some(page) => page == id,
        None => open.iter().any(|each| each == id),
    }
}

/// The mod's button: none when it is to be opened as usual ([`open_as`] with [`mod_opening`]).
pub fn toggle_mod(open: &[String], page: Option<&str>, id: &str) -> Option<ModStep> {
    if !is_mod_shown(open, page, id) {
        None
    } else if page.is_some() {
        Some(ModStep::Page(None))
    } else {
        Some(ModStep::Close(id.to_owned()))
    }
}

/// A mod's data changed while it was not open.
pub fn mods_news(mods: &[Mod], open: &[String]) -> bool {
    mods.iter().any(|each| each.unread && !open.contains(&each.id))
}

#[cfg(test)]
mod tests;
