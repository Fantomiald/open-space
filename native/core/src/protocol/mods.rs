//! The user's mods (`shared/mods.ts`).

use serde::{Deserialize, Serialize};

use super::Secret;

words!(ModIcon {
    Puzzle = "puzzle",
    Chart = "chart",
    Bars = "bars",
    Coins = "coins",
    Timer = "timer",
    List = "list",
    Bell = "bell",
    Calendar = "calendar",
    Star = "star",
    Heart = "heart",
    Bolt = "bolt",
    Globe = "globe",
    Note = "note",
    Terminal = "terminal",
    Trophy = "trophy",
    Shield = "shield",
    Message = "message",
    Hourglass = "hourglass",
});

/// A variable a mod asks for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModEnvNeed {
    pub name: String,
    pub label: String,
}

/// A mod (`ModInfo`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Mod {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: ModIcon,
    pub width: u64,
    pub height: u64,
    pub draft: bool,
    pub refresh: u64,
    pub env: Vec<ModEnvNeed>,
    pub trigger: Option<String>,
    pub pipeline: Option<String>,
    pub refresh_trigger: Option<String>,
    pub folder: String,
    /// where its page is served, the key that lets a page without a cookie in included
    pub url: Secret,
    /// changes with its files: load the page again
    pub version: u64,
    pub unread: bool,
    pub data_at: Option<f64>,
    pub env_set: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModEnvValue {
    pub name: String,
    pub value: Secret,
}

/// What the settings change in a mod; a value of "" keeps the one given before.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModSettings {
    pub name: String,
    pub description: String,
    pub icon: ModIcon,
    pub refresh: u64,
    pub refresh_trigger: Option<String>,
    pub env: Vec<ModEnvValue>,
}
