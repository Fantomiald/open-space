//! The user's tools plugged into Snowkite, and who uses them (`src/command/ToolsMap.tsx`).

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use rune::{Cursor, Cx, El, Icon, LineCap, LiveRev, Shape, Tx, canvas, canvas_with, canvas_with_live, el, icon, row, text};
use rune_kit::headless;

use snowkite_core::state::tools::in_language;

use super::read::Page;
use super::{open_panel, words};
use crate::icons::tools::{Tile, tool_logo};
use crate::kit::ring;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const WIDTH: f32 = 720.0;
const HEIGHT: f32 = 176.0;
const TILE: f32 = 40.0;
const HUB_TILE: f32 = 56.0;
const HUB: [f32; 2] = [WIDTH / 2.0, HEIGHT / 2.0];
/// what is left over and under the tiles
const EDGE: f32 = 8.0;
/// on each side, what says that there is more included
const MOST: usize = 3;
const STEP: f32 = 56.0;
/// between two points of the ground, that of the canvas of a pipeline
const DOTS: f32 = 20.0;
const POINT: f32 = 0.75;

/// The light that runs along the wires: twice, soon after the page opens.
const DELAY: f64 = 0.3;
const PERIOD: f64 = 2.6;
const TIMES: f64 = 2.0;
/// how much of a wire it covers
const LIGHT: f32 = 0.14;

/// Snowkite's mark.
static BRAND: Icon = Icon::svg(
    "snowkite-brand",
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><path fill="#000" d="M11.626 12.982C11.231 13.01 11.071 13.317 11.103 13.678C11.956 23.352 12.946 33.015 13.579 42.707C13.79 45.944 13.963 49.184 14.084 52.426C14.125 53.519 14.159 54.613 14.187 55.707C14.203 56.3 14.198 56.899 14.228 57.492C14.291 58.028 14.945 58.18 15.251 57.742C18.34 53.304 21.29 48.773 24.067 44.133C25.415 41.881 26.712 39.593 27.937 37.271C29.479 34.347 30.932 31.385 32.283 28.368C33.752 25.087 35.033 21.724 36.185 18.319C36.981 15.966 37.684 13.57 38.274 11.157C38.526 10.128 38.765 9.096 38.993 8.061C39.075 7.687 39.214 7.069 39.286 6.626C39.329 6.174 38.865 5.861 38.462 6.072C34.075 8.551 29.401 10.474 24.508 11.679C21.997 12.298 19.432 12.669 16.856 12.872C15.633 12.969 14.406 13 13.18 13.005C12.662 13.008 12.144 12.979 11.626 12.982ZM18.822 55.091C18.503 55.617 19.103 56.188 19.613 55.844C26.68 50.719 33.961 45.903 41.295 41.171C43.826 39.539 46.363 37.914 48.895 36.284C49.717 35.755 50.539 35.226 51.359 34.695C51.8 34.41 52.254 34.135 52.684 33.835C52.935 33.635 52.976 33.29 52.781 33.037C49.151 28.634 46.233 23.658 44.343 18.264C43.995 17.271 43.668 16.271 43.376 15.26C43.201 14.657 43.057 14.045 42.883 13.443C42.7 12.935 42.014 12.933 41.828 13.44C40.686 16.907 39.386 20.313 37.909 23.652C35.029 30.157 31.55 36.383 27.71 42.367C25.843 45.277 23.889 48.132 21.872 50.94C21.19 51.889 20.501 52.832 19.806 53.771C19.512 54.167 19.124 54.66 18.822 55.091Z"/></svg>"##,
);

/// How far the light is.
#[derive(Default)]
pub struct Wires {
    rev: LiveRev,
    /// out of 1 along the wires, none while it does not run
    at: Rc<Cell<Option<f32>>>,
    /// the map is drawn, and may move
    drawn: Cell<bool>,
    since: Option<f64>,
    /// the tools someone could use when it was opened, by key: they come first
    first: RefCell<Option<BTreeSet<String>>>,
}

impl Wires {
    /// Once the page opened: nothing else may wake the window after it is drawn.
    pub fn start(&self, tx: &mut Tx) {
        if self.since.is_none() {
            tx.wake_after(Duration::from_millis(50));
        }
    }

    #[cfg(test)]
    pub fn runs(&self) -> bool {
        self.at.get().is_some()
    }

    /// The next image of the light, while it runs.
    pub fn follow(&mut self, now: f64, tx: &mut Tx) {
        if !self.drawn.get() {
            return;
        }
        let ran = now - *self.since.get_or_insert(now) - DELAY;
        let at = (0.0..PERIOD * TIMES).contains(&ran).then_some((ran % PERIOD / PERIOD) as f32);
        if at != self.at.replace(at) {
            self.rev.bump();
        }
        if ran < 0.0 {
            tx.wake_at(now - ran);
        } else if ran < PERIOD * TIMES {
            tx.wake_at(now + 1.0 / 60.0);
        }
    }
}

fn curve(from: [f32; 2], to: [f32; 2]) -> Vec<[f32; 2]> {
    const STEPS: u16 = 32;
    let middle = f32::midpoint(from[0], to[0]);
    let at = |t: f32| {
        let (left, u) = (1.0 - t, [from, [middle, from[1]], [middle, to[1]], to]);
        std::array::from_fn(|axis| left.powi(3) * u[0][axis] + 3.0 * left * left * t * u[1][axis] + 3.0 * left * t * t * u[2][axis] + t.powi(3) * u[3][axis])
    };
    (0..=STEPS).map(|step| at(f32::from(step) / f32::from(STEPS))).collect()
}

/// The `at`th of `count` tiles one over the other, at `x`.
fn spot(x: f32, at: usize, count: usize) -> [f32; 2] {
    let step = if count > 1 { STEP.min((HEIGHT - TILE - 2.0 * EDGE) / (count - 1) as f32) } else { 0.0 };
    [x, HEIGHT / 2.0 + (at as f32 - (count - 1) as f32 / 2.0) * step]
}

fn tool_spot(at: usize, count: usize) -> [f32; 2] {
    spot(TILE, at, count)
}

fn runner_spot(at: usize, count: usize) -> [f32; 2] {
    spot(WIDTH - TILE, at, count)
}

/// `cubic-bezier(0.45, 0, 0.55, 1)`, near enough for a light.
fn eased(at: f32) -> f32 {
    at * at * (3.0 - 2.0 * at)
}

fn length(points: &[[f32; 2]]) -> f32 {
    points.windows(2).map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1])).sum()
}

/// The part of a line between two distances along it.
fn stretch(points: &[[f32; 2]], from: f32, to: f32) -> Vec<[f32; 2]> {
    let (mut part, mut done) = (vec![], 0.0);
    for pair in points.windows(2) {
        let long = length(pair);
        let (start, end) = (from.max(done), to.min(done + long));
        if end > start {
            let at = |along: f32| std::array::from_fn(|axis| pair[0][axis] + (pair[1][axis] - pair[0][axis]) * (along - done) / long);
            if part.is_empty() {
                part.push(at(start));
            }
            part.push(at(end));
        }
        done += long;
    }
    part
}

/// The wires, dashed until something goes through them, and the lights that run along the others.
fn wires(page: &Page, lines: Vec<(Vec<[f32; 2]>, bool)>) -> [El; 2] {
    let c = page.theme.colors;
    let mut still = Shape::new();
    for (points, on) in &lines {
        if *on {
            still = still.stroke_with(points.clone(), false, 1.0, LineCap::Butt, c.tint_4);
            continue;
        }
        // 3 points drawn, 4 left out
        for dash in 0..(length(points) / 7.0).ceil() as u16 {
            let from = f32::from(dash) * 7.0;
            still = still.stroke_with(stretch(points, from, from + 3.0), false, 1.0, LineCap::Butt, c.tint_4);
        }
    }
    let live: Vec<_> = lines.into_iter().filter(|line| line.1).map(|line| line.0).collect();
    let (at, light) = (page.app.tools_page.wires.at.clone(), c.working.mix(c.text, 0.5));
    let run = canvas_with_live(&page.app.tools_page.wires.rev, move |_, _, blank| {
        let Some(at) = at.get() else { return blank };
        let front = eased(at) * (1.0 + LIGHT);
        let seen = (at / 0.1).min((1.0 - at) / 0.2).clamp(0.0, 1.0) * 0.9;
        live.iter().fold(blank, |shape, points| {
            let whole = length(points);
            shape.stroke_with(stretch(points, (front - LIGHT) * whole, front * whole), false, 1.5, LineCap::Round, light.alpha(light.a * seen))
        })
    });
    [canvas(still), run].map(|drawn| drawn.absolute(0.0, 0.0).w_full().h_full().inert().a11y_hidden())
}

/// What is at the end of a wire to say that there is more.
fn more(key: &str, said: &str, held: El, theme: &Theme) -> El {
    let c = &theme.colors;
    el().key(key.to_owned()).center().radius(sizes::RADIUS_MD).fill(c.work).border(1.0, c.tint_4).border_dash(3.0, 3.0).hover_group().help(said.to_owned()).child(held)
}

/// The tools plugged into Snowkite and who uses them; those to connect take the places left, at the end of a dashed
/// wire. `room`: how much of it the map has; it is drawn smaller when it needs more.
pub fn map(page: &Page, room: f32, cx: &Cx<Snowkite>) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let said = &words().tools;
    let scale = ((room - 2.0 * TILE) / WIDTH).min(1.0);
    page.app.tools_page.wires.drawn.set(!cx.is_reduced_motion());
    let mut tools: Vec<_> = page.installed.iter().collect();
    // the order of when it was opened: what is turned on and off under it does not move it
    let mut first = page.app.tools_page.wires.first.borrow_mut();
    if first.is_none() && page.state.is_some() {
        *first = Some(tools.iter().filter(|one| page.live(one)).map(|one| one.key.clone()).collect());
    }
    tools.sort_by_key(|one| !first.as_ref().is_some_and(|first| first.contains(&one.key)));
    let left = tools.len().saturating_sub(MOST - 1);
    tools.truncate(MOST - 1);
    let proposed = &page.offered[..page.offered.len().min(MOST - 1 - tools.len())];
    let shown = if page.runners.len() > MOST { MOST - 1 } else { page.runners.len() };
    let (runners, others) = page.runners.split_at(shown);
    let users = shown + usize::from(!others.is_empty());
    let count = tools.len() + proposed.len() + 1;

    let mut lines: Vec<_> = tools.iter().enumerate().map(|(at, one)| (curve(tool_spot(at, count), HUB), page.live(one))).collect();
    lines.extend((tools.len()..count).map(|at| (curve(tool_spot(at, count), HUB), false)));
    lines.extend(runners.iter().enumerate().map(|(at, runner)| (curve(HUB, runner_spot(at, users)), page.installed.iter().any(|one| page.serves(one, &runner.id)))));
    lines.extend((shown..users).map(|at| (curve(HUB, runner_spot(at, users)), false)));

    let put = |spot: [f32; 2], size: f32, held: El| held.absolute(spot[0] - size / 2.0, spot[1] - size / 2.0).size(size, size);
    let mut drawn = el().size(WIDTH, HEIGHT).children(wires(page, lines));
    let node = |at: usize, key: String, name: String, logo: El| {
        let node = el().key(format!("map-{key}")).radius(sizes::RADIUS_MD).fill(c.node).cursor(Cursor::Pointer).hover_group().help(name.clone());
        let node = put(tool_spot(at, count), TILE, node.child(logo.hover_border(c.tint_4)));
        headless::Button::new(ring(node, theme)).label(name).on_press(move |app: &mut Snowkite, _: &mut Tx| open_panel(app, &key)).build()
    };
    drawn = drawn.children(tools.iter().enumerate().map(|(at, one)| node(at, one.key.clone(), one.name().to_owned(), page.logo(one, Tile::Normal))));
    let quiet = proposed.iter().enumerate().map(|(at, tool)| {
        let logo = tool_logo(Some(tool.id), false, Tile::Normal, theme).group_opacity(0.6, 1.0);
        node(tools.len() + at, tool.id.to_owned(), (said.connect_named)(in_language(&tool.name)), logo)
    });
    drawn = drawn.children(quiet.collect::<Vec<_>>());
    let (name, held) = match left {
        0 => (said.next.to_owned(), icons::sized(icons::plus(), icons::SIZE).color(c.text_muted).group_color(c.text)),
        left => ((said.others)(left as f64), text(format!("+{left}")).font(sizes::LABEL).color(c.text_muted).group_color(c.text).a11y_hidden()),
    };
    let next = put(tool_spot(count - 1, count), TILE, more("map-next", &name, held, theme).cursor(Cursor::Pointer));
    drawn = drawn.child(headless::Button::new(ring(next, theme)).label(name).on_press(|_: &mut Snowkite, tx: &mut Tx| tx.focus("tools-search", true)).build());
    let hub = el().center().radius(sizes::RADIUS_LG).fill(c.node).border(1.0, c.line);
    drawn = drawn.child(put(HUB, HUB_TILE, hub.child(icon(&BRAND, 28.0).icon_one_color().color(c.text)).a11y_hidden()));
    for (at, runner) in runners.iter().enumerate() {
        let badge = el().radius(sizes::RADIUS_MD).fill(c.work).help(runner.name.clone()).child(runner.badge(TILE, sizes::RADIUS_MD, theme));
        drawn = drawn.child(put(runner_spot(at, users), TILE, badge));
    }
    if !others.is_empty() {
        let names = others.iter().map(|runner| runner.name.as_str()).collect::<Vec<_>>().join(", ");
        let held = text(format!("+{}", others.len())).font(sizes::LABEL).color(c.text_muted);
        drawn = drawn.child(put(runner_spot(shown, users), TILE, more("map-others", &names, held, theme)));
    }
    let drawn = if scale < 1.0 { drawn.absolute((WIDTH * scale - WIDTH) / 2.0, (HEIGHT * scale - HEIGHT) / 2.0).scale(scale) } else { drawn };
    let drawn = el().size(WIDTH * scale, HEIGHT * scale).child(drawn);
    let ink = c.text.alpha(0.3);
    let ground = canvas_with(move |[wide, high], _| {
        let (across, down) = ((wide / DOTS) as u16, (high / DOTS) as u16);
        // as far from an edge as from the other
        let from = |length: f32, count: u16| (length - f32::from(count.saturating_sub(1)) * DOTS) / 2.0;
        let (left, top) = (from(wide, across), from(high, down));
        let spots = (0..down).flat_map(|y| (0..across).map(move |x| [left + f32::from(x) * DOTS, top + f32::from(y) * DOTS]));
        spots.fold(Shape::new(), |shape, [x, y]| shape.rounded_rect([x - POINT, y - POINT, 2.0 * POINT, 2.0 * POINT], POINT, ink))
    });
    let ground = ground.absolute(0.0, 0.0).w_full().h_full().inert().a11y_hidden();
    row().key("tools-map").w_full().h(HEIGHT * scale).center().role("group").label(words().tools.map).child(ground).child(drawn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wire_is_cut_along_its_length() {
        let line = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
        assert_eq!(stretch(&line, 5.0, 12.0), [[5.0, 0.0], [10.0, 0.0], [10.0, 2.0]]);
        assert!(stretch(&line, -3.0, 0.0).is_empty() && stretch(&line, 20.0, 23.0).is_empty(), "not there yet, or gone");
    }

    #[test]
    fn the_tiles_of_a_side_are_as_far_from_each_other() {
        assert_eq!(tool_spot(0, 1), [40.0, 88.0], "the next one alone");
        assert_eq!([tool_spot(0, 3), tool_spot(1, 3), tool_spot(2, 3)], [[40.0, 32.0], [40.0, 88.0], [40.0, 144.0]]);
        assert_eq!([runner_spot(0, 2), runner_spot(1, 2)], [[680.0, 60.0], [680.0, 116.0]]);
        let wire = curve([0.0, 0.0], [10.0, 10.0]);
        assert_eq!((wire[0], wire[wire.len() - 1]), ([0.0, 0.0], [10.0, 10.0]));
    }
}
