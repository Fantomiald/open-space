//! The messages of the server, as `shared/protocol.ts` writes them: read loosely, an unknown kind kept apart.

use serde::Deserialize;
use serde_json::{Map, Value};

/// A session, with what every part reads; the rest of what the server says of it is in `rest`.
#[derive(Debug, Clone, Deserialize)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub title: Option<String>,
    pub state: String,
    #[serde(default)]
    pub resting: bool,
    #[allow(dead_code)] // what the list sorts and filters by is in it
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Mod {
    pub id: String,
    pub name: String,
    /// where its page is served, the key that lets a page without a cookie in included: never printed
    pub url: String,
    /// changes with its files: load the page again
    pub version: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "k", rename_all = "snake_case")]
pub enum Event {
    Start {
        text: String,
        /// the thread handed to another provider, not the user's words
        #[serde(default)]
        handoff: bool,
        /// an external agent's report, shown otherwise
        #[serde(default)]
        quiet: bool,
    },
    Say {
        who: String,
        text: String,
    },
    Act {
        who: String,
        id: String,
        tool: String,
        detail: String,
    },
    ActDone {
        id: String,
        ok: bool,
    },
    Error {
        message: String,
    },
    End {},
    State {
        state: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Logged {
    pub seq: u64,
    pub ev: Event,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Message {
    Hello {
        sessions: Vec<Session>,
        #[serde(default)]
        mods: Vec<Mod>,
    },
    Session {
        session: Session,
    },
    Forgotten {
        session_id: String,
    },
    Ev {
        session_id: String,
        seq: u64,
        ev: Event,
    },
    Log {
        session_id: String,
        events: Vec<Logged>,
    },
    Partial {
        session_id: String,
        who: String,
        text: String,
    },
    Mods {
        mods: Vec<Mod>,
    },
    #[serde(other)]
    Unknown,
}

/// A message of the server; None when it is not one, or one of a shape not read here.
pub fn parse(text: &str) -> Option<Message> {
    serde_json::from_str(text).ok()
}
