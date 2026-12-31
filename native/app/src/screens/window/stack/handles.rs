//! The handles of the stack: the gutters that share the room of the grid, and the sides and corners of a window left
//! free.

use rune::{Color, Cursor, Drag, El, Key, KeyEvent, Mods, Phase, Tx, el, row};
use snowkite_core::state::desk::GridSizes;
use snowkite_core::state::layout::Rect;
use snowkite_core::state::layout::stack::{Columns, FOCUS_TILING as TILING};
use snowkite_core::state::layout::windows::{Edge, FOCUS_GAP, MIN_WINDOW, equal, heights_of, resize_track, widths_of};
use snowkite_core::words::t;

use super::placed;
use super::scene::Scene;
use crate::Snowkite;

/// How far an arrow moves a gutter, as the other handles of the window.
const NUDGE: f64 = 16.0;

const EDGES: [(Edge, &str, Cursor); 8] = [
    (Edge::N, "n", Cursor::ResizeNs),
    (Edge::S, "s", Cursor::ResizeNs),
    (Edge::E, "e", Cursor::ResizeEw),
    (Edge::W, "w", Cursor::ResizeEw),
    (Edge::Ne, "ne", Cursor::ResizeNesw),
    (Edge::Nw, "nw", Cursor::ResizeNwse),
    (Edge::Se, "se", Cursor::ResizeNwse),
    (Edge::Sw, "sw", Cursor::ResizeNesw),
];

/// The line pulled: the one after a column, or after a window of a column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Line {
    Column(usize),
    Row(usize, usize),
}

/// A gutter held by the pointer.
#[derive(Debug, Clone)]
pub struct Pulled {
    line: Line,
    /// the grid it was taken in: another one ends it
    pub columns: Columns,
    before: Option<GridSizes>,
}

/// The sizes of the grid once `line` went `by` pixels from where `sizes` has it; none: shared out evenly.
fn moved(line: Line, columns: &Columns, sizes: Option<&GridSizes>, by: Option<f64>, area: Rect) -> GridSizes {
    let mut next = GridSizes { columns: widths_of(columns, sizes), rows: (0..columns.len()).map(|column| heights_of(columns, sizes, column)).collect() };
    let free = |length: f64, count: usize| length - (count as f64 - 1.0) * FOCUS_GAP;
    match (line, by) {
        (Line::Column(at), Some(by)) => next.columns = resize_track(&next.columns, at, by, free(area.width, columns.len()), TILING.min_column),
        (Line::Column(_), None) => next.columns = equal(columns.len()),
        (Line::Row(column, at), Some(by)) => next.rows[column] = resize_track(&next.rows[column], at, by, free(area.height, columns[column].len()), MIN_WINDOW.height),
        (Line::Row(column, _), None) => next.rows[column] = vec![],
    }
    next
}

/// The gutters of the grid, pulled or moved by the arrows; a double click, or Enter, shares the room out evenly again.
pub fn gutters(app: &Snowkite, scene: &Scene) -> Vec<El> {
    let columns = &scene.columns;
    let size = scene.size();
    let across = columns.iter().take(columns.len().saturating_sub(1)).enumerate().map(|(at, ids)| {
        let rect = scene.grid[&ids[0]];
        (Line::Column(at), &ids[0], Rect { left: rect.left + rect.width, top: 0.0, width: FOCUS_GAP, height: size.height })
    });
    let down = columns.iter().enumerate().flat_map(|(column, ids)| {
        ids.iter().take(ids.len().saturating_sub(1)).enumerate().map(move |(at, id)| {
            let rect = scene.grid[id];
            (Line::Row(column, at), id, Rect { left: rect.left, top: rect.top + rect.height, width: rect.width, height: FOCUS_GAP })
        })
    });
    across.chain(down).map(|(line, id, rect)| gutter(app, scene, line, id, rect)).collect()
}

/// The hairlines between the windows of the grid, which share one frame.
pub fn hairlines(scene: &Scene, color: Color) -> Vec<El> {
    let size = scene.size();
    let mut lines = vec![];
    for (at, ids) in scene.columns.iter().enumerate() {
        for (row, id) in ids.iter().enumerate() {
            let rect = scene.grid[id];
            if row + 1 < ids.len() {
                lines.push((format!("under-{id}"), Rect { left: rect.left, top: rect.top + rect.height, width: rect.width, height: FOCUS_GAP }));
            }
            if row == 0 && at + 1 < scene.columns.len() {
                lines.push((format!("after-{id}"), Rect { left: rect.left + rect.width, top: 0.0, width: FOCUS_GAP, height: size.height }));
            }
        }
    }
    lines.into_iter().map(|(key, rect)| placed(el(), rect).key(format!("line-{key}")).a11y_hidden().fill(color).inert()).collect()
}

/// A gutter is taken from this far on each side of its hairline.
const REACH: f64 = 4.0;

fn gutter(app: &Snowkite, scene: &Scene, line: Line, id: &str, rect: Rect) -> El {
    let (c, words) = (&app.look.theme.colors, &t().common.stack);
    let pulled = app.stack.gutter.as_ref().is_some_and(|gutter| gutter.line == line);
    let sizes = app.state.desk.ui().grid_sizes.as_ref();
    let (upright, name, share) = match line {
        Line::Column(at) => (true, words.resize_columns, widths_of(&scene.columns, sizes)[at]),
        Line::Row(column, at) => (false, words.resize_rows, heights_of(&scene.columns, sizes, column)[at]),
    };
    let hair = if upright { el().w(2.0).h_full() } else { el().w_full().h(2.0) };
    let hair = if pulled { hair.fill(c.accent) } else { hair.group_fill(c.accent.alpha(0.35)) };
    let rect =
        if upright { Rect { left: rect.left - REACH, width: rect.width + 2.0 * REACH, ..rect } } else { Rect { top: rect.top - REACH, height: rect.height + 2.0 * REACH, ..rect } };
    let handle = placed(row(), rect).key(format!("gutter-{}-{id}", if upright { "column" } else { "row" }));
    handle
        .paint_order(2)
        .items_center()
        .justify_center()
        .hover_group()
        .cursor(if upright { Cursor::ResizeColumn } else { Cursor::ResizeRow })
        .role("separator")
        .label(name)
        .help(words.resize_title)
        .range_value((share * 100.0).round(), 0.0, 100.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus)
        .on_drag(move |app: &mut Snowkite, drag: &mut Drag, tx| pull(app, line, drag, tx))
        .on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            if event.mods != Mods::default() {
                return false;
            }
            let by = match (&event.key, upright) {
                (Key::Left, true) | (Key::Up, false) => Some(-NUDGE),
                (Key::Right, true) | (Key::Down, false) => Some(NUDGE),
                (Key::Enter, _) => None,
                _ => return false,
            };
            share_out(app, line, by, tx);
            true
        })
        .on_double_press(move |app: &mut Snowkite, tx: &mut Tx| share_out(app, line, None, tx))
        .child(hair)
}

fn share_out(app: &mut Snowkite, line: Line, by: Option<f64>, tx: &mut Tx) {
    let scene = Scene::of(app);
    let next = moved(line, &scene.columns, app.state.desk.ui().grid_sizes.as_ref(), by, scene.area);
    app.act(tx, |desk| desk.resize_grid(Some(next)));
}

fn pull(app: &mut Snowkite, line: Line, drag: &mut Drag, tx: &mut Tx) {
    if drag.phase == Phase::Down {
        app.stack.gutter = Some(Pulled { line, columns: Scene::of(app).columns, before: app.state.desk.ui().grid_sizes.clone() });
        return;
    }
    // the grid changed under the pointer: the gutter taken is no more
    let Some(gutter) = app.stack.gutter.clone() else { return };
    let by = if let Line::Column(_) = line { drag.dx } else { drag.dy };
    // back where it was taken, or never moved: as before
    let next =
        if drag.cancelled() || by == 0.0 { gutter.before.clone() } else { Some(moved(line, &gutter.columns, gutter.before.as_ref(), Some(f64::from(by)), app.stack.area())) };
    tx.instant();
    app.act(tx, |desk| desk.resize_grid(next));
    if drag.phase == Phase::Up {
        app.stack.gutter = None;
    }
}

/// The sides and corners of a window left free, pulled to resize it: nothing is drawn, the pointer's shape shows them.
/// They go in the window's own element, over what it holds. Not in the accessibility tree, as in the page.
pub fn handles(key: &str, pulled: impl Fn(&mut Snowkite, Edge, &mut Drag, &mut Tx) + Clone + 'static) -> El {
    let (out, corner) = (Some(-3.0), Some(12.0));
    let handles = EDGES.map(|(edge, name, cursor)| {
        let side = |here: bool, there: bool| {
            if here {
                out
            } else if there {
                None
            } else {
                corner
            }
        };
        let handle = el().key(format!("{key}-{name}")).a11y_hidden().cursor(cursor).pin(
            side(edge.west(), edge.east()),
            side(edge.north(), edge.south()),
            side(edge.east(), edge.west()),
            side(edge.south(), edge.north()),
        );
        let handle = match edge {
            Edge::N | Edge::S => handle.h(6.0),
            Edge::E | Edge::W => handle.w(6.0),
            _ => handle.size(14.0, 14.0),
        };
        let pulled = pulled.clone();
        handle.on_drag(move |app: &mut Snowkite, drag: &mut Drag, tx| pulled(app, edge, drag, tx))
    });
    el().key(key.to_owned()).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).paint_order(2).children(handles)
}
