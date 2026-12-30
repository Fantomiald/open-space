//! The user's mods (`shared/mods.ts`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Secret, present};

pub use shared::types::{ModFile, ModFileAccess, ModFileAsked, ModFileState, ModIcon, ModRefusal, ModSort};

/// The outside services a mod may work with once the user connected it.
pub use shared::types::ModService;

/// A variable a mod asks for: `url`, the page where it is made; `plain`, not a secret.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModEnvNeed {
    pub name: String,
    pub label: String,
    pub url: Option<String>,
    pub example: Option<String>,
    pub plain: bool,
}

/// The mod of the catalogue one was installed from, and at which version.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModOrigin {
    pub id: String,
    pub version: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModMaking {
    pub request: String,
    pub at: f64,
    pub written: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogModEnv {
    pub name: String,
    /// by language
    pub label: BTreeMap<String, String>,
    pub url: Option<String>,
    pub example: Option<String>,
    pub plain: bool,
}

/// A mod the server ships, to be installed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogMod {
    pub id: String,
    pub version: u64,
    pub icon: ModIcon,
    pub width: u64,
    pub height: u64,
    pub refresh: u64,
    pub connection: Option<ModService>,
    /// by language
    pub name: BTreeMap<String, String>,
    pub description: BTreeMap<String, String>,
    pub env: Vec<CatalogModEnv>,
}

/// What a mod's service answered its page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModAnswer {
    pub ok: bool,
    pub value: Option<Secret<serde_json::Value>>,
    pub reason: Option<ModRefusal>,
    pub message: Option<String>,
    /// a ticket's fields to fill before asking again
    pub fields: Option<Vec<serde_json::Value>>,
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
    /// shown instead of its icon: a shipped logo or a picture
    pub logo: Option<String>,
    pub catalog: Option<ModOrigin>,
    pub connection: Option<ModService>,
    /// when it was made or installed
    pub added_at: f64,
    pub opened: bool,
    /// the connection of the Tools page the user gave it, by id
    pub uses: Option<String>,
    /// it has what its service asks for
    pub connected: bool,
    /// the files outside its folder its page asks to read and change
    pub files: Vec<ModFile>,
    /// where each leads now, and what the user answered
    pub file_states: Vec<ModFileState>,
    /// made to be shown in the banner
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub banner: bool,
    pub making: Option<ModMaking>,
    pub made_in: Option<f64>,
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
    /// none written: none; left out: it stays as it is
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub logo: Option<Option<String>>,
    pub refresh: u64,
    pub refresh_trigger: Option<String>,
    pub env: Vec<ModEnvValue>,
}
