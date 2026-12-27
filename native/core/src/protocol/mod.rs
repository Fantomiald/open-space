//! The messages of the server, as `shared/protocol.ts` and the types it names write them, a file for each domain.
//! Read loosely: a field not known here is left out, a word or a kind not known is kept apart (`Other`), and a field
//! that is not there takes its default. Written as the page writes: what is not set is left out, a null the page says
//! is a null. What holds a key, or words that may hold one, is a [`Secret`], which prints nothing.
//! A list of words the server writes the same is the server's own (`shared::types`), taken by `pub use`; `words!` here is
//! for the others. Messages stay written on each side: the two read them differently.

use std::fmt;
use std::ops::{Deref, DerefMut};

use serde::{Deserialize, Serialize};

/// A word of a closed list of the TypeScript; one not known is kept as it came.
macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $word:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant,)*
            Other(String),
        }

        impl $name {
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $word,)*
                    Self::Other(word) => word,
                }
            }
        }

        impl From<&str> for $name {
            fn from(word: &str) -> Self {
                match word {
                    $($word => Self::$variant,)*
                    _ => Self::Other(word.to_owned()),
                }
            }
        }

        /// The empty word: a field the server did not say.
        impl Default for $name {
            fn default() -> Self {
                Self::Other(String::new())
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                String::deserialize(deserializer).map(|word| Self::from(word.as_str()))
            }
        }
    };
}

/// A type of which every field may be left out: what is not set is not written.
macro_rules! partial {
    ($(#[$doc:meta])* $name:ident { $($(#[$field_doc:meta])* $field:ident: $kind:ty),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "camelCase", default)]
        pub struct $name {
            $($(#[$field_doc])* #[serde(skip_serializing_if = "Option::is_none")] pub $field: Option<$kind>,)*
        }
    };
}

mod accounts;
mod automata;
mod browser;
mod client;
mod computer;
mod dashboards;
mod devices;
mod events;
mod files;
mod git;
mod journal;
mod machines;
mod messengers;
mod mods;
mod preferences;
mod providers;
mod secrets;
mod server;
mod session;
mod simulator;
mod teams;
mod terminal;
mod tools;
mod triggers;
mod usage;
mod worktrees;

#[cfg(test)]
mod tests;

pub use accounts::*;
pub use automata::*;
pub use browser::*;
pub use client::*;
pub use computer::*;
pub use dashboards::*;
pub use devices::*;
pub use events::*;
pub use files::*;
pub use git::*;
pub use journal::*;
pub use machines::*;
pub use messengers::*;
pub use mods::*;
pub use preferences::*;
pub use providers::*;
pub use secrets::*;
pub use server::*;
pub use session::*;
pub use simulator::*;
pub use teams::*;
pub use terminal::*;
pub use tools::*;
pub use triggers::*;
pub use usage::*;
pub use worktrees::*;

/// A key, a token, or words that may hold one. It is printed as nothing; it is sent as it is.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret<T = String>(pub T);

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<hidden>")
    }
}

impl<T> Deref for Secret<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> DerefMut for Secret<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

impl<T> From<T> for Secret<T> {
    fn from(value: T) -> Self {
        Self(value)
    }
}

fn is_false(flag: &bool) -> bool {
    !flag
}

/// A field written as null says something else than one left out: `Some(None)`.
fn present<'de, D: serde::Deserializer<'de>, T: serde::Deserialize<'de>>(deserializer: D) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

// What follows is for the two big messages, the first of a connection and a log: a newer server that changed the shape
// of one part must not leave the window empty.

/// The part, or its default when it cannot be read.
fn or_default<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(deserializer: D) -> Result<T, D::Error> {
    Ok(T::deserialize(serde_json::Value::deserialize(deserializer)?).unwrap_or_default())
}

/// The items that can be read.
fn those_read<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(deserializer: D) -> Result<Vec<T>, D::Error> {
    let items: Vec<serde_json::Value> = or_default(deserializer)?;
    Ok(items.into_iter().filter_map(|item| T::deserialize(item).ok()).collect())
}

/// A message of the server; None when it is not one, or one of a shape not read here.
pub fn parse(text: &str) -> Option<Message> {
    serde_json::from_str(text).ok()
}
