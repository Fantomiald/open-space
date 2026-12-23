//! The floating browser: where it sits and how big it is (`src/state/pip.ts`).

use super::windows::Edge;
use super::{Rect, Size, bounded, round};
use crate::protocol::{BrowserFormat, BrowserState};

/// The window, and where the floating windows may start under the header (`top`, `PIP_MARGIN` when not told).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    pub width: f64,
    pub height: f64,
    pub top: Option<f64>,
}

/// The height of its title bar, over the page.
pub const PIP_HEAD: f64 = 36.0;
/// Its distance to the edges of the window, where it sticks when brought near.
pub const PIP_MARGIN: f64 = 12.0;
const STICK: f64 = 20.0;
/// It opens at the top left, under the header: the sessions' windows and their message fields are on the right.
const OPENING_TOP: f64 = 72.0;

/// A format the server did not say, or does not exist yet, is laid out as a computer's screen.
fn phone(format: &BrowserFormat) -> bool {
    *format == BrowserFormat::Mobile
}

/// The narrowest picture, and the size it opens at: the picture's width for a computer's screen, its height for a
/// phone's.
fn limits(format: &BrowserFormat) -> (f64, f64) {
    if phone(format) { (160.0, 680.0) } else { (240.0, 480.0) }
}

/// The picture's height per pixel of width: that of the page a browser lays out (`FORMATS`, `shared/browser.ts`).
fn ratio(format: &BrowserFormat) -> f64 {
    if phone(format) { 844.0 / 390.0 } else { 1080.0 / 1920.0 }
}

/// As `bounded`, but `min` wins when they cross.
fn held(value: f64, min: f64, max: f64) -> f64 {
    bounded(value, min, min.max(max))
}

fn top_of(surface: Surface) -> f64 {
    surface.top.unwrap_or(PIP_MARGIN)
}

/// The width of a picture of `format` and the box that holds it with its title bar, no bigger than the window.
fn sized(width: f64, format: &BrowserFormat, surface: Surface) -> Size {
    let most = (surface.width - 2.0 * PIP_MARGIN).min((surface.height - top_of(surface) - PIP_MARGIN - PIP_HEAD) / ratio(format));
    let picture = held(width, limits(format).0.min(most), most);
    Size { width: round(picture), height: round(picture * ratio(format) + PIP_HEAD) }
}

/// Its title bar within the window; near an edge, against it.
pub fn place_pip(rect: Rect, surface: Surface) -> Rect {
    let rightmost = surface.width - rect.width - PIP_MARGIN;
    let lowest = surface.height - rect.height - PIP_MARGIN;
    let mut left = held(rect.left, PIP_MARGIN, rightmost);
    let mut top = held(rect.top, top_of(surface), lowest);
    if (left - PIP_MARGIN).abs() < STICK {
        left = PIP_MARGIN;
    }
    if (rightmost - left).abs() < STICK {
        left = rightmost;
    }
    if (top - top_of(surface)).abs() < STICK {
        top = top_of(surface);
    }
    if (lowest - top).abs() < STICK {
        top = lowest;
    }
    Rect { left: round(left), top: round(top), ..rect }
}

/// Its box for `format`, the picture without bands: the size it opens at, or the one it had when the format changes,
/// kept in the corner it is closest to.
pub fn fit_pip(previous: Option<Rect>, format: &BrowserFormat, surface: Surface) -> Rect {
    let opening = limits(format).1;
    let width = match previous {
        Some(previous) if phone(format) => (previous.height.max(opening) - PIP_HEAD) / ratio(format),
        Some(previous) => previous.width.max(opening),
        None if phone(format) => opening / ratio(format),
        None => opening,
    };
    let Size { width, height } = sized(width, format, surface);
    let Some(previous) = previous else { return place_pip(Rect { left: 0.0, top: OPENING_TOP, width, height }, surface) };
    let right = previous.left + previous.width / 2.0 > surface.width / 2.0;
    let bottom = previous.top + previous.height / 2.0 > surface.height / 2.0;
    let left = if right { previous.left + previous.width - width } else { previous.left };
    let top = if bottom { previous.top + previous.height - height } else { previous.top };
    place_pip(Rect { left, top, width, height }, surface)
}

fn shown_url(state: Option<&BrowserState>) -> Option<&str> {
    let state = state?;
    let shown = state.tabs.iter().find(|tab| Some(&tab.id) == state.active.as_ref())?;
    Some(&shown.url)
}

/// A browser shows a page, not a blank one: worth floating in sight.
pub fn shows_page(state: Option<&BrowserState>) -> bool {
    shown_url(state).is_some_and(|url| !url.is_empty() && url != "about:blank")
}

/// A browser just went to a page (not a blank one): its agent or a tester is at work in it, worth floating in sight.
pub fn went_to_page(previous: Option<&BrowserState>, next: Option<&BrowserState>) -> bool {
    shows_page(next) && shown_url(next) != shown_url(previous)
}

/// `start` pulled by `edge` by dx, dy, its picture keeping the format's proportions; the opposite side or corner stays.
pub fn resize_pip(start: Rect, edge: Edge, dx: f64, dy: f64, format: &BrowserFormat, surface: Surface) -> Rect {
    let across = matches!(edge, Edge::N | Edge::S);
    let pulled = if across { (start.height - PIP_HEAD + if edge == Edge::N { -dy } else { dy }) / ratio(format) } else { start.width + if edge.west() { -dx } else { dx } };
    let Size { width, height } = sized(pulled, format, surface);
    let left = if edge.west() {
        start.left + start.width - width
    } else if across {
        start.left + (start.width - width) / 2.0
    } else {
        start.left
    };
    let top = if edge.north() { start.top + start.height - height } else { start.top };
    Rect { left: round(held(left, 0.0, surface.width - width)), top: round(held(top, surface.top.unwrap_or(0.0), surface.height - height)), width, height }
}
