//! Every message and saved type: the Rust side of the types of shared/*.ts, under the same names, one flat module.
//!
//! - A field that may be left out (`?:`) is an `Option` not written when `None`; `?: true` is a `bool` written only when true.
//! - `T | null` is an `Option` written as `null`; `?: T | null` is an `Option<Option<T>>`.
//! - A `number` is a [`Num`]; a key or a token is a [`Secret`]; a table by name is a [`Record`].
//! - A union of words is an enum with `Other`, which keeps a word of another version as it was.
//! - An unknown field is ignored. A thread event or a server message of an unknown kind or shape is kept whole in `Other`;
//!   a message of a page is refused.

#[macro_use]
mod base;
mod automation;
mod devices;
mod events;
mod git;
mod messages;
pub mod page_element;
mod session;
mod settings;
mod simulator;
mod tools;
mod tools_page;

pub use automation::*;
pub use base::*;
pub use devices::*;
pub use events::*;
pub use git::*;
pub use messages::*;
pub use session::*;
pub use settings::*;
pub use simulator::*;
pub use tools::*;
pub use tools_page::*;

#[cfg(test)]
mod tests;
