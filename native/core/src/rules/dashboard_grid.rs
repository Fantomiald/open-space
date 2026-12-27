//! A dashboard's grid (shared/dashboard-grid.ts): tiles fall up as far as they can, and a tile moved or resized pushes
//! the ones in its way down. Pure functions over grid cells, and their size in pixels.

use std::cmp::Ordering;

use super::dashboards::{DASHBOARD_COLUMNS, DASHBOARD_ROW, TILE_MIN_H, TILE_MIN_W};
use super::js::round;
use crate::protocol::DashboardTile;

/// A tile as asked for (the MCP server's save_dashboard): only the mod is needed.
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
pub struct AskedTile {
    pub r#mod: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub w: Option<f64>,
    pub h: Option<f64>,
}

/// The space between two tiles, in pixels.
pub const DASHBOARD_GAP: f64 = 12.0;
/// The title bar over a mod's page, in pixels (MOD_HEAD in src/state/mods.ts).
const TITLE_BAR: f64 = 51.0;
/// The grid width a mod's own size is turned into cells for, when nothing else tells (a laptop's page).
const USUAL_WIDTH: f64 = 1400.0;
/// The most rows a new or resized tile takes: far past any page, and near enough to be walked row by row.
const FARTHEST_ROW: f64 = 10_000.0;
const COLUMNS: f64 = DASHBOARD_COLUMNS as f64;

fn overlap(a: &DashboardTile, b: &DashboardTile) -> bool {
    a.r#mod != b.r#mod && a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// `value` to the nearest cell, kept between `min` and `max`.
fn within(value: f64, min: u64, max: u64) -> u64 {
    (round(value).max(min as f64) as u64).min(max.max(min))
}

/// Top to bottom, then left to right; `first` before the others on its row.
fn reading(a: &DashboardTile, b: &DashboardTile, first: Option<&str>) -> Ordering {
    let is_first = |tile: &DashboardTile| Some(tile.r#mod.as_str()) == first;
    a.y.cmp(&b.y).then_with(|| match (is_first(a), is_first(b)) {
        (true, _) => Ordering::Less,
        (_, true) => Ordering::Greater,
        _ => a.x.cmp(&b.x),
    })
}

fn sorted(tiles: &[DashboardTile], first: Option<&str>) -> Vec<DashboardTile> {
    let mut sorted = tiles.to_vec();
    sorted.sort_by(|a, b| reading(a, b, first));
    sorted
}

/// The tiles in their order of `tiles`, at the place `placed` gives them.
fn in_order(tiles: &[DashboardTile], placed: &[DashboardTile]) -> Vec<DashboardTile> {
    tiles.iter().map(|tile| placed.iter().find(|each| each.r#mod == tile.r#mod).unwrap_or(tile).clone()).collect()
}

/// Each tile as high as it goes without covering another: the grid has no holes left above a tile.
pub fn compact(tiles: &[DashboardTile], first: Option<&str>) -> Vec<DashboardTile> {
    let mut placed: Vec<DashboardTile> = Vec::new();
    for mut tile in sorted(tiles, first) {
        // nothing is under the lowest tile: start there, however far down the tile was asked
        tile.y = tile.y.min(placed.iter().map(|each| each.y + each.h).max().unwrap_or(0));
        while tile.y > 0 {
            tile.y -= 1;
            if placed.iter().any(|each| overlap(&tile, each)) {
                tile.y += 1;
                break;
            }
        }
        placed.push(tile);
    }
    in_order(tiles, &placed)
}

/// `moved` where it is now, the others in its way pushed down below it (and below each other), then everything compacted.
fn settle(tiles: &[DashboardTile], moved: DashboardTile) -> Vec<DashboardTile> {
    let r#mod = moved.r#mod.clone();
    let mut placed = vec![moved];
    for mut next in sorted(tiles, None).into_iter().filter(|each| each.r#mod != r#mod) {
        while let Some(hit) = placed.iter().find(|each| overlap(&next, each)) {
            next.y = hit.y + hit.h;
        }
        placed.push(next);
    }
    compact(&in_order(tiles, &placed), Some(&r#mod))
}

/// Tile `mod` carried to the cell (x, y), kept within the grid's width.
pub fn move_tile(tiles: &[DashboardTile], r#mod: &str, x: f64, y: f64) -> Vec<DashboardTile> {
    match tiles.iter().find(|each| each.r#mod == r#mod) {
        Some(tile) => settle(tiles, DashboardTile { x: within(x, 0, DASHBOARD_COLUMNS.saturating_sub(tile.w)), y: round(y).max(0.0) as u64, ..tile.clone() }),
        None => tiles.to_vec(),
    }
}

/// Tile `mod` given w columns and h rows from where it stands, no smaller than the minimum nor past the grid's right edge.
pub fn resize_tile(tiles: &[DashboardTile], r#mod: &str, w: f64, h: f64) -> Vec<DashboardTile> {
    match tiles.iter().find(|each| each.r#mod == r#mod) {
        Some(tile) => settle(tiles, DashboardTile { w: within(w, TILE_MIN_W, DASHBOARD_COLUMNS.saturating_sub(tile.x)), h: rows(h), ..tile.clone() }),
        None => tiles.to_vec(),
    }
}

/// The rows a new or resized tile takes.
fn rows(h: f64) -> u64 {
    round(h).clamp(TILE_MIN_H as f64, FARTHEST_ROW) as u64
}

/// A new tile of w × h for `mod`, in the first free spot reading the grid from the top left.
pub fn add_tile(tiles: &[DashboardTile], r#mod: &str, w: f64, h: f64) -> Vec<DashboardTile> {
    let mut tile = DashboardTile { r#mod: r#mod.to_owned(), x: 0, y: 0, w: within(w, TILE_MIN_W, DASHBOARD_COLUMNS), h: rows(h) };
    while tiles.iter().any(|each| overlap(&tile, each)) {
        tile.x += 1;
        if tile.x + tile.w > DASHBOARD_COLUMNS {
            tile.x = 0;
            tile.y += 1;
        }
    }
    let mut all = tiles.to_vec();
    all.push(tile);
    all
}

pub fn remove_tile(tiles: &[DashboardTile], r#mod: &str) -> Vec<DashboardTile> {
    let left: Vec<DashboardTile> = tiles.iter().filter(|tile| tile.r#mod != r#mod).cloned().collect();
    compact(&left, None)
}

/// On a narrow page, one tile under the other in reading order, each the full width.
pub fn stacked(tiles: &[DashboardTile]) -> Vec<DashboardTile> {
    let mut y = 0;
    let mut placed = sorted(tiles, None);
    for tile in &mut placed {
        (tile.x, tile.w, tile.y) = (0, DASHBOARD_COLUMNS, y);
        y += tile.h;
    }
    in_order(tiles, &placed)
}

/// The width of one column for a grid this wide.
pub fn column_width(width: f64) -> f64 {
    (width - DASHBOARD_GAP * (COLUMNS - 1.0)) / COLUMNS
}

/// Where a tile sits in the grid's box, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileBox {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

pub fn tile_box(tile: &DashboardTile, column: f64) -> TileBox {
    let (x, y, w, h) = (tile.x as f64, tile.y as f64, tile.w as f64, tile.h as f64);
    let row = DASHBOARD_ROW as f64;
    TileBox {
        left: round(x * (column + DASHBOARD_GAP)),
        top: y * (row + DASHBOARD_GAP),
        width: round(w * column + (w - 1.0) * DASHBOARD_GAP),
        height: h * row + (h - 1.0) * DASHBOARD_GAP,
    }
}

/// How many columns (or rows, with `step` a row's height) a length in pixels is worth, to the nearest.
pub fn cells_of(pixels: f64, step: f64) -> f64 {
    round((pixels + DASHBOARD_GAP) / (step + DASHBOARD_GAP))
}

/// The grid's height in pixels: its lowest tile, and `spare` rows under it to drop a tile there.
pub fn grid_height(tiles: &[DashboardTile], spare: f64) -> f64 {
    let rows = tiles.iter().map(|tile| tile.y + tile.h).max().unwrap_or(0) as f64 + spare;
    if rows == 0.0 { 0.0 } else { rows * (DASHBOARD_ROW as f64 + DASHBOARD_GAP) - DASHBOARD_GAP }
}

/// The cells (w, h) a mod's window of this size (its page, title bar aside) takes on a usual page.
pub fn tile_size_of(width: f64, height: f64) -> (f64, f64) {
    (cells_of(width, column_width(USUAL_WIDTH)), cells_of(height + TITLE_BAR, DASHBOARD_ROW as f64))
}

/// The tiles asked, in their order: each at its size (`size_of` its mod's when not given), where it says or else in the
/// first free spot; the ones in the way pushed down, then all moved up as far as they go. The tiles of a row whose
/// height was not given take the row's tallest one, so no hole is left under the shorter ones.
pub fn arrange_tiles(asked: &[AskedTile], size_of: impl Fn(&str) -> (f64, f64)) -> Vec<DashboardTile> {
    let mut tiles: Vec<DashboardTile> = Vec::new();
    for each in asked {
        if tiles.iter().any(|tile| tile.r#mod == each.r#mod) {
            continue;
        }
        let (w, h) = size_of(&each.r#mod);
        tiles = add_tile(&tiles, &each.r#mod, each.w.unwrap_or(w), each.h.unwrap_or(h));
        if (each.x.is_some() || each.y.is_some())
            && let Some(placed) = tiles.last()
        {
            let (x, y) = (each.x.unwrap_or(placed.x as f64), each.y.unwrap_or(placed.y as f64));
            tiles = move_tile(&tiles, &each.r#mod, x, y);
        }
    }
    tiles = compact(&tiles, None);
    let order: Vec<String> = tiles.iter().map(|tile| tile.r#mod.clone()).collect();
    for r#mod in order {
        if asked.iter().find(|each| each.r#mod == r#mod).is_some_and(|each| each.h.is_some()) {
            continue;
        }
        let Some(now) = tiles.iter().find(|each| each.r#mod == r#mod) else { continue };
        let (w, h) = (now.w, now.h);
        let tallest = tiles.iter().filter(|each| each.y == now.y).map(|each| each.h).fold(h, u64::max);
        if h < tallest {
            tiles = resize_tile(&tiles, &r#mod, w as f64, tallest as f64);
        }
    }
    tiles
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn sized(r#mod: &str, x: u64, y: u64, w: u64, h: u64) -> DashboardTile {
        DashboardTile { r#mod: r#mod.into(), x, y, w, h }
    }

    fn tile(r#mod: &str, x: u64, y: u64) -> DashboardTile {
        sized(r#mod, x, y, 4, 4)
    }

    fn at(tiles: &[DashboardTile]) -> Value {
        tiles.iter().map(|tile| (tile.r#mod.clone(), json!([tile.x, tile.y]))).collect::<serde_json::Map<_, _>>().into()
    }

    fn asked(raw: Value) -> Vec<AskedTile> {
        serde_json::from_value(raw).expect("tiles")
    }

    /// lets tiles fall up into the holes above them
    #[test]
    fn lets_tiles_fall_up() {
        assert_eq!(at(&compact(&[tile("a", 0, 5), tile("b", 0, 20), tile("c", 4, 3)], None)), json!({ "a": [0, 0], "b": [0, 4], "c": [4, 0] }));
    }

    /// pushes the tiles in the way below the one moved
    #[test]
    fn pushes_the_tiles_in_the_way() {
        let tiles = [tile("a", 0, 0), tile("b", 0, 4)];
        // b carried to the top: a goes under it
        assert_eq!(at(&move_tile(&tiles, "b", 0.0, 0.0)), json!({ "a": [0, 4], "b": [0, 0] }));
        // carried beside a: both on the top row
        assert_eq!(at(&move_tile(&tiles, "b", 6.0, 0.0)), json!({ "a": [0, 0], "b": [6, 0] }));
    }

    /// keeps a moved tile within the grid
    #[test]
    fn keeps_a_moved_tile_within_the_grid() {
        let moved = move_tile(&[tile("a", 0, 0)], "a", 11.0, -3.0);
        assert_eq!(at(&moved), json!({ "a": [8, 0] }));
    }

    /// pushes down what a resized tile now covers, and keeps it within bounds
    #[test]
    fn pushes_down_what_a_resized_tile_covers() {
        let tiles = resize_tile(&[tile("a", 0, 0), tile("b", 4, 0)], "a", 6.0, 2.0);
        assert_eq!(tiles.iter().find(|each| each.r#mod == "a"), Some(&sized("a", 0, 0, 6, 3)));
        assert_eq!(at(&tiles)["b"], json!([4, 3]));
        assert_eq!(resize_tile(&[tile("a", 8, 0)], "a", 12.0, 4.0)[0].w, 4);
    }

    /// puts a new tile in the first free spot
    #[test]
    fn puts_a_new_tile_in_the_first_free_spot() {
        let tiles = [tile("a", 0, 0), tile("b", 8, 0)];
        assert_eq!(add_tile(&tiles, "c", 4.0, 4.0).last(), Some(&tile("c", 4, 0)));
        assert_eq!(add_tile(&tiles, "d", 6.0, 4.0).last(), Some(&sized("d", 0, 4, 6, 4)));
    }

    /// closes the gap of a tile taken off
    #[test]
    fn closes_the_gap() {
        assert_eq!(at(&remove_tile(&[tile("a", 0, 0), tile("b", 0, 4)], "a")), json!({ "b": [0, 0] }));
    }

    /// stacks the tiles in reading order on a narrow page
    #[test]
    fn stacks_the_tiles() {
        assert_eq!(stacked(&[sized("b", 6, 0, 6, 3), sized("a", 0, 0, 6, 5)]), [sized("b", 0, 5, 12, 3), sized("a", 0, 0, 12, 5)]);
    }

    /// measures the grid down to its lowest tile
    #[test]
    fn measures_the_grid() {
        assert_eq!(grid_height(&[], 0.0), 0.0);
        assert_eq!(grid_height(&[sized("a", 0, 0, 4, 2)], 0.0), 2.0 * 32.0 + 12.0);
    }

    #[test]
    fn turns_cells_into_pixels_and_back() {
        let column = column_width(1400.0);
        assert_eq!(column, (1400.0 - 12.0 * 11.0) / 12.0);
        assert_eq!(tile_box(&sized("a", 1, 2, 3, 4), 100.0), TileBox { left: 112.0, top: 88.0, width: 324.0, height: 164.0 });
        assert_eq!(cells_of(164.0, 32.0), 4.0);
        assert_eq!(tile_size_of(461.0, 301.0), (4.0, 8.0));
    }

    /// fills the rows in order when no place is given
    #[test]
    fn fills_the_rows_in_order() {
        let tiles = arrange_tiles(&asked(json!([{ "mod": "a" }, { "mod": "b" }, { "mod": "c", "w": 12, "h": 4 }])), |_| (6.0, 8.0));
        assert_eq!(at(&tiles), json!({ "a": [0, 0], "b": [6, 0], "c": [0, 8] }));
    }

    /// gives the tiles of a row the same height when none was asked
    #[test]
    fn gives_a_row_the_same_height() {
        let tiles = arrange_tiles(&asked(json!([{ "mod": "a" }, { "mod": "b", "h": 4 }, { "mod": "c" }])), |r#mod| (4.0, if r#mod == "a" { 9.0 } else { 6.0 }));
        assert_eq!(tiles.iter().map(|tile| (tile.r#mod.as_str(), tile.h)).collect::<Vec<_>>(), [("a", 9), ("b", 4), ("c", 9)]);
    }

    /// puts a tile where it is asked, the others making room, each mod once
    #[test]
    fn puts_a_tile_where_it_is_asked() {
        let tiles = arrange_tiles(&asked(json!([{ "mod": "a", "w": 12 }, { "mod": "b", "x": 0, "y": 0, "w": 4, "h": 4 }, { "mod": "b" }])), |_| (6.0, 8.0));
        assert_eq!(at(&tiles), json!({ "a": [0, 4], "b": [0, 0] }));
    }

    #[test]
    fn answers_at_once_when_an_agent_asks_for_a_row_out_of_reach() {
        let tiles = arrange_tiles(&asked(json!([{ "mod": "a", "h": 1e18 }, { "mod": "b", "y": 1e300 }, { "mod": "c", "x": 0, "y": 1e18 }])), |_| (6.0, 8.0));
        assert_eq!(at(&tiles), json!({ "a": [0, 0], "b": [6, 0], "c": [0, 10000] }), "under the tall one");
        assert_eq!(tiles[0].h, 10000);
        assert_eq!(resize_tile(&tiles, "b", 6.0, 1e18)[1].h, 10000);
    }
}
