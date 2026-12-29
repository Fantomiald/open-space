//! Titles, tags and side questions.
//!
//! What the sessions are given: each is a trait object, so that a test hands them a fake. All of them start `claude`, so
//! they are called on the server's `LocalSet`.

mod aside;
mod auto_tag;
mod auto_title;
mod haiku;
mod turn_result;

pub use aside::*;
pub use auto_tag::*;
pub use auto_title::*;
pub use haiku::*;
pub use turn_result::*;

#[cfg(test)]
mod tests;
