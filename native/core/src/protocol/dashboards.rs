//! The dashboards of mods (`shared/dashboards.ts`).

use serde::{Deserialize, Serialize};

/// One mod on a dashboard, in grid cells.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DashboardTile {
    pub r#mod: String,
    pub x: u64,
    pub y: u64,
    pub w: u64,
    pub h: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dashboard {
    pub id: String,
    pub name: String,
    pub tiles: Vec<DashboardTile>,
}
