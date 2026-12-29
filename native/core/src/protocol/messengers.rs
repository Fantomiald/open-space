//! The chat bots (`shared/messengers.ts`).

use serde::{Deserialize, Serialize};

use super::Secret;

pub use shared::types::{MessengerKind, MessengerProblem};

/// A bot as the page sees it: never its token.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Messenger {
    pub id: String,
    pub kind: MessengerKind,
    pub name: String,
    pub username: Option<String>,
    /// where the user adds it to a server, once Discord said it
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install: Option<String>,
    /// where the user opens its private chat
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    pub linked: bool,
    /// whoever sends it to the bot links their chat
    pub link_code: Option<Secret>,
    pub all_sessions: bool,
    pub mark_relayed: bool,
    pub model: String,
    pub problem: Option<MessengerProblem>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MessengerInput {
    /// absent: Telegram
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<MessengerKind>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<Secret>,
    /// the second key of a Slack app, which opens its socket
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_token: Option<Secret>,
    pub all_sessions: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark_relayed: Option<bool>,
    pub model: String,
}
