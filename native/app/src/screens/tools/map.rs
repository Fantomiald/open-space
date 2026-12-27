//! The user's tools plugged into Atrium, and who uses them (`src/command/ToolsMap.tsx`).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use rune::{Cursor, Cx, El, Icon, LineCap, LiveRev, Shadow, Shape, Tx, canvas, canvas_with_live, el, icon};
use rune_kit::headless;

use super::read::Page;
use super::{open_panel, words};
use crate::icons::tools::Tile;
use crate::kit::ring;
use crate::theme::sizes;
use crate::{Atrium, icons};

const WIDTH: f32 = 500.0;
const HEIGHT: f32 = 216.0;
const TILE: f32 = 40.0;
const HUB_TILE: f32 = 60.0;
const HUB: [f32; 2] = [292.0, HEIGHT / 2.0];
const MOST: usize = 4;
const TOOL_STEP: f32 = 46.0;
const RUNNER_STEP: f32 = 52.0;

/// The light that runs along the wires: twice, soon after the page opens.
const DELAY: f64 = 0.3;
const PERIOD: f64 = 2.6;
const TIMES: f64 = 2.0;
/// how much of a wire it covers
const LIGHT: f32 = 0.14;

/// Atrium's mark.
static BRAND: Icon = Icon::svg(
    "atrium-brand",
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><path fill="#000" d="M14 57.2V24A18 18 0 0 1 26.859 6.75C28.186 6.44 28.733 7.044 28.299 8.338C26.12 15.368 24 27.358 24 40V57.2A0.8 0.8 0 0 1 23.2 58H14.8A0.8 0.8 0 0 1 14 57.2ZM50 57.2V24A18 18 0 0 0 37.141 6.75C35.814 6.44 35.267 7.044 35.701 8.338C37.88 15.368 40 27.358 40 40V57.2A0.8 0.8 0 0 0 40.8 58H49.2A0.8 0.8 0 0 0 50 57.2Z"/></svg>"##,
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
        let at = (0.0..PERIOD * TIMES).contains(&ran).then(|| (ran % PERIOD / PERIOD) as f32);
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

fn tool_spot(at: usize, count: usize) -> [f32; 2] {
    let span = (HEIGHT - TILE).min((count - 1) as f32 * TOOL_STEP);
    let share = if count > 1 { at as f32 / (count - 1) as f32 - 0.5 } else { 0.0 };
    [40.0 + (share * 2.0).powi(2) * 64.0, HEIGHT / 2.0 + share * span]
}

fn runner_spot(at: usize, count: usize) -> [f32; 2] {
    [WIDTH - 28.0, HEIGHT / 2.0 + (at as f32 - (count - 1) as f32 / 2.0) * RUNNER_STEP]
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
            still = still.stroke_with(stretch(points, from, from + 3.0), false, 1.0, LineCap::Butt, c.tint_3);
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

/// `width`: how much room the map has; it is drawn smaller when it needs more.
pub fn map(page: &Page, width: f32, cx: &Cx<Atrium>) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let scale = (width / WIDTH).min(1.0);
    page.app.tools_page.wires.drawn.set(!cx.is_reduced_motion());
    let mut tools: Vec<_> = page.installed.iter().collect();
    tools.sort_by_key(|one| !page.live(one));
    tools.truncate(MOST);
    let runners = &page.runners[..page.runners.len().min(MOST)];
    let (count, next) = (tools.len() + 1, tool_spot(tools.len(), tools.len() + 1));

    let mut lines: Vec<_> = tools.iter().enumerate().map(|(at, one)| (curve(tool_spot(at, count), HUB), page.live(one))).collect();
    lines.push((curve(next, HUB), false));
    lines.extend(runners.iter().enumerate().map(|(at, runner)| (curve(HUB, runner_spot(at, runners.len())), tools.iter().any(|one| page.serves(one, &runner.id)))));

    let put = |spot: [f32; 2], size: f32, held: El| held.absolute(spot[0] - size / 2.0, spot[1] - size / 2.0).size(size, size);
    let edge = |color| Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color, inset: true };
    let under = |y, blur, color| Shadow { x: 0.0, y, blur, spread: 0.0, color, inset: false };
    let mut drawn = el().size(WIDTH, HEIGHT).children(wires(page, lines));
    for (at, one) in tools.into_iter().enumerate() {
        let (name, key) = (one.name().to_owned(), one.key.clone());
        let node = el().key(format!("map-{key}")).radius(sizes::RADIUS_MD).fill(c.work).box_shadow(under(6.0, 18.0, c.shade_2)).cursor(Cursor::Pointer).help(name.clone());
        let node = put(tool_spot(at, count), TILE, node.border(1.0, c.line).hover_border(c.tint_4).child(page.logo(one, Tile::Normal)));
        drawn = drawn.child(headless::Button::new(ring(node, theme)).label(name).on_press(move |app: &mut Atrium, _: &mut Tx| open_panel(app, &key)).build());
    }
    let more = el()
        .key("map-next")
        .center()
        .radius(sizes::RADIUS_MD)
        .fill(c.work)
        .border(1.0, c.tint_4)
        .border_dash(3.0, 3.0)
        .cursor(Cursor::Pointer)
        .hover_group()
        .help(words().tools.next);
    let more = put(next, TILE, more.child(icons::sized(icons::plus(), icons::SIZE).color(c.text_muted).group_color(c.text)));
    drawn = drawn.child(headless::Button::new(ring(more, theme)).label(words().tools.next).on_press(|_: &mut Atrium, tx: &mut Tx| tx.focus("tools-search", true)).build());
    let hub = el().center().radius(16.0).linear_gradient(std::f32::consts::PI, [(0.0, c.node.mix(c.text, 0.06)), (1.0, c.node)]);
    let hub = hub.box_shadow(edge(c.line)).box_shadow(Shadow { y: 1.0, spread: 0.0, ..edge(c.tint_4) });
    let hub = hub.box_shadow(under(0.0, 44.0, c.working.alpha(0.14))).box_shadow(under(10.0, 28.0, c.shade_3));
    drawn = drawn.child(put(HUB, HUB_TILE, hub.child(icon(&BRAND, 30.0).icon_one_color().color(c.text)).a11y_hidden()));
    for (at, runner) in runners.iter().enumerate() {
        let badge = el().radius(sizes::RADIUS_MD).fill(c.work).help(runner.name.clone()).child(runner.badge(TILE, sizes::RADIUS_MD, theme));
        drawn = drawn.child(put(runner_spot(at, runners.len()), TILE, badge));
    }
    let drawn = if scale < 1.0 { drawn.absolute((WIDTH * scale - WIDTH) / 2.0, (HEIGHT * scale - HEIGHT) / 2.0).scale(scale) } else { drawn };
    el().key("tools-map").size(WIDTH * scale, HEIGHT * scale).role("group").label(words().tools.map).child(drawn)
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
    fn the_tools_are_spread_on_an_arc() {
        assert_eq!(tool_spot(0, 1), [40.0, 108.0], "the next one alone");
        assert_eq!([tool_spot(0, 3), tool_spot(1, 3), tool_spot(2, 3)], [[104.0, 62.0], [40.0, 108.0], [104.0, 154.0]]);
        assert_eq!([runner_spot(0, 2), runner_spot(1, 2)], [[472.0, 82.0], [472.0, 134.0]]);
        let wire = curve([0.0, 0.0], [10.0, 10.0]);
        assert_eq!((wire[0], wire[wire.len() - 1]), ([0.0, 0.0], [10.0, 10.0]));
    }
}
