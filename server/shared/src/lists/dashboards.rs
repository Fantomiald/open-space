//! Dashboards: pages of mods laid out on a grid (shared/dashboards.ts). Here: their shape, and how they are read back.

use std::collections::HashSet;

use serde_json::Value;

use super::js;
use crate::types::{Dashboard, DashboardTile, Num};

/// The grid's columns; a tile's x and w count in them, its y and h in rows (DASHBOARD_ROW pixels each).
pub const DASHBOARD_COLUMNS: f64 = 12.0;
pub const DASHBOARD_ROW: f64 = 32.0;
/// The smallest tile: under this a mod's page has no room left under its title bar.
pub const TILE_MIN_W: f64 = 2.0;
pub const TILE_MIN_H: f64 = 3.0;
const TILE_MAX_H: f64 = 60.0;
pub const MAX_DASHBOARDS: usize = 20;
const MAX_TILES: usize = 40;
pub const MAX_DASHBOARD_NAME: usize = 40;

/// `isModId` of shared/mods.ts.
fn is_mod_id(id: &str) -> bool {
    js::is_id(id, 40) && !id.starts_with('-') && !id.bytes().any(|b| b.is_ascii_uppercase() || b == b'_')
}

fn cell(value: &Value, min: f64, max: f64) -> Option<f64> {
    value.as_f64().filter(|number| number.is_finite()).map(|number| js::round(number.max(min).min(max)))
}

fn parse_tile(raw: &Value) -> Option<DashboardTile> {
    let r#mod = raw["mod"].as_str().filter(|id| is_mod_id(id))?;
    let w = cell(&raw["w"], TILE_MIN_W, DASHBOARD_COLUMNS)?;
    let h = cell(&raw["h"], TILE_MIN_H, TILE_MAX_H)?;
    let x = cell(&raw["x"], 0.0, DASHBOARD_COLUMNS - w)?;
    let y = cell(&raw["y"], 0.0, 10_000.0)?;
    Some(DashboardTile { r#mod: r#mod.to_owned(), x: Num(x), y: Num(y), w: Num(w), h: Num(h) })
}

/// The dashboards found in untrusted JSON: what is valid is kept, a mod at most once per dashboard.
pub fn parse_dashboards(raw: &Value) -> Option<Vec<Dashboard>> {
    let mut kept: Vec<Dashboard> = Vec::new();
    for each in raw.as_array()? {
        if kept.len() == MAX_DASHBOARDS {
            break;
        }
        let Some(id) = each["id"].as_str().filter(|id| js::is_id(id, 40) && !kept.iter().any(|known| known.id == *id)) else { continue };
        let name = js::head(&js::squeeze(each["name"].as_str().unwrap_or_default()), MAX_DASHBOARD_NAME);
        let mut mods = HashSet::new();
        let tiles = each["tiles"].as_array().into_iter().flatten().filter_map(parse_tile).filter(|tile| mods.insert(tile.r#mod.clone())).take(MAX_TILES).collect();
        kept.push(Dashboard { id: id.to_owned(), name, tiles });
    }
    Some(kept)
}

/// A mod on this dashboard has something new the user has not seen (its id is in `unread`).
pub fn has_news(dashboard: &Dashboard, unread: &HashSet<String>) -> bool {
    dashboard.tiles.iter().any(|tile| unread.contains(&tile.r#mod))
}

/// The mods with something new, by id, out of each mod's id and whether it has.
pub fn unread_mods<'a>(mods: impl IntoIterator<Item = (&'a str, bool)>) -> HashSet<String> {
    mods.into_iter().filter(|(_, unread)| *unread).map(|(id, _)| id.to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::json;

    use super::*;

    /// keeps what is valid, each mod once per dashboard
    #[test]
    fn keeps_what_is_valid() {
        assert_eq!(parse_dashboards(&json!("nope")), None);
        let tile = |x: i32, y: i32, w: i32, h: i32| json!({ "mod": "chiffres", "x": x, "y": y, "w": w, "h": h });
        let read = parse_dashboards(&json!([
            { "id": "main", "name": "  Mes   apps ", "tiles": [tile(10, 0, 4, 1), tile(0, 9, 4, 4), { "mod": "../x", "x": 0, "y": 0, "w": 4, "h": 4 }] },
            { "id": "main", "name": "twin", "tiles": [] },
            { "id": "bad id!", "name": "x", "tiles": [] },
        ]));
        assert_eq!(serde_json::to_value(read).expect("dashboards"), json!([{ "id": "main", "name": "Mes apps", "tiles": [tile(8, 0, 4, 3)] }]));
    }

    #[test]
    fn says_which_mods_have_news() {
        let unread: HashSet<String> = unread_mods([("a", true), ("b", false)]);
        assert_eq!(unread, HashSet::from(["a".to_owned()]));
        let board: Dashboard = serde_json::from_value(json!({ "id": "d", "name": "", "tiles": [{ "mod": "a", "x": 0, "y": 0, "w": 4, "h": 4 }] })).expect("a dashboard");
        assert!(has_news(&board, &unread));
        assert!(!has_news(&board, &HashSet::new()));
    }
}
