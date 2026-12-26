//! The keys handed to sessions and kept in the vault (`shared/secrets.ts`). Only [`SecretEntry`] holds a value.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Secret, is_false};

words!(PasteScope { Session = "session", Project = "project", All = "all" });
words!(OfferScope { Project = "project", All = "all", Account = "account" });
words!(KeyScope { Project = "project", All = "all", Trigger = "trigger", Mod = "mod", Account = "account", Tool = "tool" });
words!(
    /// Why a linked key cannot be given.
    KeyLinkProblem { Gone = "gone", Unreadable = "unreadable", OtherProject = "otherProject" }
);
words!(KeysStorage { Keychain = "keychain", Windows = "windows", Linux = "linux", Memory = "memory" });

/// A key as typed in the box.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SecretEntry {
    pub name: String,
    pub value: Secret,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<PasteScope>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoredOffer {
    pub name: String,
    pub scope: OfferScope,
    pub account: Option<String>,
}

/// What the box of `os-secret ask` shows besides the names to paste.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KeysCard {
    pub stored: Vec<StoredOffer>,
    #[serde(skip_serializing_if = "is_false")]
    pub again: bool,
    pub scopes: Option<BTreeMap<String, PasteScope>>,
    #[serde(skip_serializing_if = "is_false")]
    pub can_always: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub can_save: bool,
    pub project: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum VaultScope {
    Project { path: String },
    All,
    Trigger { id: String },
    Mod { id: String },
    Account { id: String },
    Tool { id: String },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyUse {
    pub at: f64,
    pub by: String,
}

/// A key of the vault as the page sees it: never its value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoredKey {
    pub id: String,
    pub name: String,
    pub scope: KeyScope,
    pub owner: Option<String>,
    pub used_in: Vec<String>,
    /// the triggers it is linked to, by id
    pub triggers: Option<Vec<String>>,
    /// its value cannot be opened on this computer any more
    pub unreadable: bool,
    pub last_used: Option<KeyUse>,
}

/// A saved key the user linked to a trigger: its name and scope, never a copy of its value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyLink {
    pub name: String,
    pub scope: KeyScope,
    pub project: Option<String>,
    pub problem: Option<KeyLinkProblem>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Unreachable {
    pub triggers: BTreeMap<String, Vec<String>>,
    pub mods: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KeysState {
    pub storage: KeysStorage,
    pub keys: Vec<StoredKey>,
    pub trashed_mods: Option<BTreeMap<String, String>>,
    pub unreachable: Option<Unreachable>,
}
