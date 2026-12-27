//! The open sessions' windows as boxes, in pixels of the area they are laid out in (`src/state/windows.ts`): the grid
//! (`stack` says which window goes where, this file how big each one is) and the windows placed by hand.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use super::stack::{Columns, Side, Tiling};
use super::{Point, Rect, Size, bounded};

/// `--gutter`
pub const GAP: f64 = 12.0;
pub const FOCUS_GAP: f64 = 8.0;
/// Smaller, a window's thread and message field no longer fit.
pub const MIN_WINDOW: Size = Size { width: 320.0, height: 192.0 };

/// Fractions summing to 1: the columns in the order of the grid, and each column's rows (one per window).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GridSizes {
    pub columns: Vec<f64>,
    pub rows: Vec<Vec<f64>>,
}

pub fn equal(count: usize) -> Vec<f64> {
    vec![1.0 / count as f64; count]
}

/// Where each track starts and how long it is, `fractions` sharing `length` less the gaps between the tracks.
fn tracks(fractions: &[f64], length: f64, gap: f64) -> Vec<(f64, f64)> {
    let free = length - (fractions.len() as f64 - 1.0) * gap;
    let mut start = 0.0;
    let track = |fraction: &f64| {
        let track = (start, free * fraction);
        start += track.1 + gap;
        track
    };
    fractions.iter().map(track).collect()
}

// each dimension set by hand is kept while it still fits the grid, the others are shared out evenly
pub fn widths_of(columns: &[Vec<String>], sizes: Option<&GridSizes>) -> Vec<f64> {
    match sizes {
        Some(sizes) if sizes.columns.len() == columns.len() => sizes.columns.clone(),
        _ => equal(columns.len()),
    }
}

pub fn heights_of(columns: &[Vec<String>], sizes: Option<&GridSizes>, column: usize) -> Vec<f64> {
    let count = columns.get(column).map_or(0, Vec::len);
    match sizes.and_then(|sizes| sizes.rows.get(column)) {
        Some(rows) if rows.len() == count => rows.clone(),
        _ => equal(count),
    }
}

/// The grid of `placement`, each window a box: the windows of a column share its whole height.
pub fn grid_boxes(columns: &[Vec<String>], sizes: Option<&GridSizes>, area: Size, tiling: Tiling, gap: f64) -> BTreeMap<String, Rect> {
    // the columns from the left: over the room the first one is on the right
    let mut widths = widths_of(columns, sizes);
    if tiling.side == Side::Right {
        widths.reverse();
    }
    let across = tracks(&widths, area.width, gap);
    let mut boxes = BTreeMap::new();
    for (column, ids) in columns.iter().enumerate() {
        let (left, width) = across[if tiling.side == Side::Right { columns.len() - 1 - column } else { column }];
        let down = tracks(&heights_of(columns, sizes, column), area.height, gap);
        for (id, (top, height)) in ids.iter().zip(down) {
            boxes.insert(id.clone(), Rect { left, top, width, height });
        }
    }
    boxes
}

/// The line between tracks `index` and `index + 1` moved by `delta` pixels, neither getting under `min` pixels.
pub fn resize_track(fractions: &[f64], index: usize, delta: f64, total: f64, min: f64) -> Vec<f64> {
    let mut next = fractions.to_vec();
    // the track may be gone: a session closed while its gutter was being pulled
    if index + 1 >= fractions.len() {
        return next;
    }
    let pair = (fractions[index] + fractions[index + 1]) * total;
    let first = bounded(fractions[index] * total + delta, min, pair - min);
    next[index] = first / total;
    next[index + 1] = (pair - first) / total;
    next
}

const LEAST_SHARE: f64 = 0.88;

/// The sizes set by hand carried over from the grid `previous` to the grid `next`, as far as they still mean something.
pub fn keep_sizes(previous: &Columns, next: &Columns, sizes: Option<&GridSizes>) -> Option<GridSizes> {
    let sizes = sizes?;
    if previous.len() == next.len() {
        let same = |column: usize| previous.get(column).map(Vec::len) == next.get(column).map(Vec::len);
        let rows = sizes.rows.iter().enumerate().map(|(column, rows)| if same(column) { rows.clone() } else { Vec::new() });
        return Some(GridSizes { columns: sizes.columns.clone(), rows: rows.collect() });
    }
    // for each column of the new grid, the one it comes from
    let kept: Vec<Option<usize>> = next.iter().map(|column| previous.iter().position(|before| before.iter().any(|id| column.contains(id)))).collect();
    let size_of = |at: usize| sizes.columns.get(at).copied().unwrap_or(0.0);
    let fresh = kept.iter().filter(|at| at.is_none()).count();
    let total: f64 = kept.iter().flatten().map(|&at| size_of(at)).sum();
    let mut from: Vec<usize> = kept.iter().flatten().copied().collect();
    from.sort_unstable();
    from.dedup();
    if total == 0.0 || from.len() != kept.len() - fresh {
        return None;
    }
    let count = next.len() as f64;
    let share = 1.0 - fresh as f64 / count;
    let least = LEAST_SHARE / count;
    let shares: Vec<f64> = kept.iter().map(|at| at.map_or(1.0 / count, |at| size_of(at) / total * share).max(least)).collect();
    let over = shares.iter().sum::<f64>() - 1.0;
    let spare: f64 = shares.iter().map(|each| each - least).sum();
    let columns = shares.iter().map(|each| if spare > 0.0 { each - over * (each - least) / spare } else { 1.0 / count });
    Some(GridSizes { columns: columns.collect(), rows: vec![Vec::new(); next.len()] })
}

/// A window's title bar, which must stay within reach.
pub const TITLE_HEIGHT: f64 = 56.0;
/// How much of a window stays on screen, across.
pub const KEEP_VISIBLE: f64 = 120.0;
/// How close an edge comes to another before it sticks.
pub const SNAP: f64 = 8.0;
pub const CASCADE_STEP: f64 = 32.0;
/// How close the pointer comes to the edge of the screen for a window to take its half, its quarter or all of it.
pub const EDGE_ZONE: f64 = 6.0;

/// A side or a corner of a window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Edge {
    N,
    S,
    E,
    W,
    Ne,
    Nw,
    Se,
    Sw,
}

impl Edge {
    pub fn north(self) -> bool {
        matches!(self, Self::N | Self::Ne | Self::Nw)
    }

    pub fn south(self) -> bool {
        matches!(self, Self::S | Self::Se | Self::Sw)
    }

    pub fn east(self) -> bool {
        matches!(self, Self::E | Self::Ne | Self::Se)
    }

    pub fn west(self) -> bool {
        matches!(self, Self::W | Self::Nw | Self::Sw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Axis {
    X,
    Y,
}

impl Axis {
    /// Where `rect` starts along this axis, and how long it is.
    fn span(self, rect: Rect) -> (f64, f64) {
        match self {
            Self::X => (rect.left, rect.width),
            Self::Y => (rect.top, rect.height),
        }
    }

    fn other(self) -> Self {
        match self {
            Self::X => Self::Y,
            Self::Y => Self::X,
        }
    }

    fn with(self, rect: Rect, start: f64, size: f64) -> Rect {
        match self {
            Self::X => Rect { left: start, width: size, ..rect },
            Self::Y => Rect { top: start, height: size, ..rect },
        }
    }
}

/// A line drawn while an edge sticks: across (x) or down (y), at `at`, from `from` to `to` on the other axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Guide {
    pub axis: Axis,
    pub at: f64,
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapped {
    pub rect: Rect,
    pub guides: Vec<Guide>,
}

/// No smaller than a readable window, no bigger than the screen, its title bar within reach.
pub fn clamp_box(rect: Rect, surface: Size) -> Rect {
    let width = bounded(rect.width, MIN_WINDOW.width.min(surface.width), surface.width);
    let height = bounded(rect.height, MIN_WINDOW.height.min(surface.height), surface.height);
    Rect { left: bounded(rect.left, KEEP_VISIBLE - width, surface.width - KEEP_VISIBLE), top: bounded(rect.top, 0.0, (surface.height - TITLE_HEIGHT).max(0.0)), width, height }
}

/// `start` pulled by `edge` by dx, dy; the opposite side stays where it was.
pub fn resize_box(start: Rect, edge: Edge, dx: f64, dy: f64) -> Rect {
    let Rect { mut left, mut top, mut width, mut height } = start;
    let (right, bottom) = (left + width, top + height);
    if edge.west() {
        left = (left + dx).min(right - MIN_WINDOW.width);
        width = right - left;
    }
    if edge.east() {
        width = (width + dx).max(MIN_WINDOW.width);
    }
    if edge.north() {
        top = (top + dy).min(bottom - MIN_WINDOW.height);
        height = bottom - top;
    }
    if edge.south() {
        height = (height + dy).max(MIN_WINDOW.height);
    }
    Rect { left, top, width, height }
}

/// A line an edge may stick to, and how far a guide drawn along it reaches.
#[derive(Clone, Copy)]
struct Line {
    at: f64,
    from: f64,
    to: f64,
}

/// The lines the start side (left or top) and the end side (right or bottom) of a window may stick to, along one axis,
/// and the middle of the screen.
fn lines(axis: Axis, others: &[Rect], surface: Size) -> (Vec<Line>, Vec<Line>, Line) {
    let (length, across) = match axis {
        Axis::X => (surface.width, surface.height),
        Axis::Y => (surface.height, surface.width),
    };
    let edge = |at| Line { at, from: 0.0, to: across };
    let mut starts = vec![edge(GAP)];
    let mut ends = vec![edge(length - GAP)];
    for &other in others {
        let (start, size) = axis.span(other);
        let (from, span) = axis.other().span(other);
        let along = |at| Line { at, from, to: from + span };
        starts.extend([along(start), along(start + size + GAP)]);
        ends.extend([along(start + size), along(start - GAP)]);
    }
    (starts, ends, edge(length / 2.0))
}

/// The closest line within `SNAP` of `value`, the first one on a tie, and how far it is.
fn nearest(value: f64, candidates: &[Line]) -> Option<(Line, f64)> {
    let close = candidates.iter().map(|&line| (line, line.at - value)).filter(|(_, distance)| distance.abs() <= SNAP);
    close.min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
}

/// The guide drawn for a line, reaching across the window too.
fn guide_of(axis: Axis, line: Line, rect: Rect) -> Guide {
    let (from, span) = axis.other().span(rect);
    Guide { axis, at: line.at, from: line.from.min(from), to: line.to.max(from + span) }
}

/// A window carried: each axis sticks to the nearest line within `SNAP` (the screen's edges and middle, the other
/// windows).
pub fn snap_move(rect: Rect, others: &[Rect], surface: Size) -> Snapped {
    let mut placed = rect;
    let mut guides = Vec::new();
    for axis in [Axis::X, Axis::Y] {
        let (starts, ends, centre) = lines(axis, others, surface);
        let (start, size) = axis.span(placed);
        let options = [nearest(start, &starts), nearest(start + size, &ends), nearest(start + size / 2.0, &[centre])];
        let Some((line, distance)) = options.into_iter().flatten().min_by(|a, b| a.1.abs().total_cmp(&b.1.abs())) else { continue };
        placed = axis.with(placed, start + distance, size);
        guides.push(guide_of(axis, line, placed));
    }
    Snapped { rect: placed, guides }
}

/// A window pulled by `edge`: only the sides being pulled stick.
pub fn snap_resize(rect: Rect, edge: Edge, others: &[Rect], surface: Size) -> Snapped {
    let mut placed = rect;
    let mut guides = Vec::new();
    for axis in [Axis::X, Axis::Y] {
        let (starts, ends, _) = lines(axis, others, surface);
        let (before, after, min) = match axis {
            Axis::X => (edge.west(), edge.east(), MIN_WINDOW.width),
            Axis::Y => (edge.north(), edge.south(), MIN_WINDOW.height),
        };
        let (start, size) = axis.span(placed);
        if before
            && let Some((line, distance)) = nearest(start, &starts)
            && size - distance >= min
        {
            placed = axis.with(placed, start + distance, size - distance);
            guides.push(guide_of(axis, line, placed));
        }
        if after
            && let Some((line, distance)) = nearest(start + size, &ends)
            && size + distance >= min
        {
            placed = axis.with(placed, start, size + distance);
            guides.push(guide_of(axis, line, placed));
        }
    }
    Snapped { rect: placed, guides }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Zone {
    Left,
    Right,
    Full,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// The zone of the screen the pointer pushes against: a side is a half, a corner (a sixth of the side) a quarter, the top
/// all of it.
pub fn zone_at(point: Point, surface: Size) -> Option<Zone> {
    let Size { width, height } = surface;
    let (top, bottom) = (point.y < height / 6.0, point.y > height * 5.0 / 6.0);
    let (leftmost, rightmost) = (point.x < width / 6.0, point.x > width * 5.0 / 6.0);
    let side = |whole, upper, lower| {
        Some(if top {
            upper
        } else if bottom {
            lower
        } else {
            whole
        })
    };
    if point.x <= EDGE_ZONE {
        return side(Zone::Left, Zone::TopLeft, Zone::BottomLeft);
    }
    if point.x >= width - EDGE_ZONE {
        return side(Zone::Right, Zone::TopRight, Zone::BottomRight);
    }
    if point.y <= EDGE_ZONE {
        return Some(if leftmost {
            Zone::TopLeft
        } else if rightmost {
            Zone::TopRight
        } else {
            Zone::Full
        });
    }
    if point.y >= height - EDGE_ZONE {
        return if leftmost { Some(Zone::BottomLeft) } else { rightmost.then_some(Zone::BottomRight) };
    }
    None
}

pub fn zone_box(zone: Zone, surface: Size) -> Rect {
    let (half, half_height) = ((surface.width - 3.0 * GAP) / 2.0, (surface.height - 3.0 * GAP) / 2.0);
    let full = Rect { left: GAP, top: GAP, width: surface.width - 2.0 * GAP, height: surface.height - 2.0 * GAP };
    let (right, lower) = (GAP + half + GAP, GAP + half_height + GAP);
    let quarter = |left, top| Rect { left, top, width: half, height: half_height };
    match zone {
        Zone::Full => full,
        Zone::Left => Rect { width: half, ..full },
        Zone::Right => Rect { left: right, width: half, ..full },
        Zone::TopLeft => quarter(GAP, GAP),
        Zone::TopRight => quarter(right, GAP),
        Zone::BottomLeft => quarter(GAP, lower),
        Zone::BottomRight => quarter(right, lower),
    }
}

/// Where a new window placed by hand opens: a step down and right of the last one, or back in the corner.
pub fn cascade(last: Option<Rect>, size: Size, surface: Size) -> Rect {
    let Size { width, height } = size;
    let corner = Rect { left: GAP, top: GAP, width, height };
    let Some(last) = last else { return corner };
    let next = Rect { left: last.left + CASCADE_STEP, top: last.top + CASCADE_STEP, width, height };
    if next.left + width > surface.width - GAP || next.top + height > surface.height - GAP { corner } else { next }
}

/// The windows floating (each window is docked in the grid otherwise): their boxes in fractions of the area they float
/// in, and their order, the front one last. Only open windows have a box here.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct FreeLayout {
    pub boxes: BTreeMap<String, Rect>,
    pub order: Vec<String>,
}

/// How the windows were arranged by hand, as it is remembered.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WindowsPreference {
    pub version: u8,
    pub free: FreeLayout,
    pub sizes: Option<GridSizes>,
}

/// Shares of a whole: each above 0, adding up to 1.
fn fractions(value: Option<&Value>) -> Option<Vec<f64>> {
    let shares = value?.as_array()?.iter().map(|share| share.as_f64().filter(|share| *share > 0.0)).collect::<Option<Vec<_>>>()?;
    (!shares.is_empty() && (shares.iter().sum::<f64>() - 1.0).abs() < 0.001).then_some(shares)
}

fn read_box(value: &Value) -> Option<Rect> {
    let number = |key| value.get(key).and_then(Value::as_f64);
    Some(Rect { left: number("left")?, top: number("top")?, width: number("width")?, height: number("height")? })
}

fn read_free(raw: Option<&Value>) -> FreeLayout {
    let saved = raw.and_then(|raw| raw.get("boxes")).and_then(Value::as_object);
    let boxes: BTreeMap<String, Rect> = saved.into_iter().flatten().filter_map(|(id, value)| Some((id.clone(), read_box(value)?))).collect();
    let order = raw.and_then(|raw| raw.get("order")).and_then(Value::as_array);
    let order = order.into_iter().flatten().filter_map(Value::as_str).filter(|id| boxes.contains_key(*id)).map(str::to_owned).collect();
    FreeLayout { boxes, order }
}

fn read_sizes(raw: Option<&Value>) -> Option<GridSizes> {
    let columns = fractions(raw?.get("columns"))?;
    let rows = raw?.get("rows")?.as_array()?.iter().map(|column| fractions(Some(column)).unwrap_or_default()).collect();
    Some(GridSizes { columns, rows })
}

/// What was remembered, of this version or an older one, without whatever is broken in it. `open` are the sessions open.
pub fn sanitize_windows(raw: &Value, open: &[&str]) -> WindowsPreference {
    let version = raw.get("version");
    let number = version.and_then(Value::as_f64);
    let of = |key| if number == Some(3.0) { raw.get(key) } else { raw.get(key).and_then(|value| value.get("focus")) };
    let mut free = read_free(of("free"));
    let floats = number == Some(3.0) || number == Some(2.0) || raw.get("mode").and_then(|mode| mode.get("focus")).and_then(Value::as_str) == Some("free");
    if !floats {
        free = FreeLayout::default();
    } else if version.is_none() {
        free.boxes.retain(|id, _| open.contains(&id.as_str()));
        free.order.retain(|id| free.boxes.contains_key(id));
    }
    WindowsPreference { version: 3, free, sizes: read_sizes(of("sizes")) }
}

pub fn without_window(free: &FreeLayout, id: &str) -> FreeLayout {
    let mut left = free.clone();
    left.boxes.remove(id);
    left.order.retain(|other| other != id);
    left
}
