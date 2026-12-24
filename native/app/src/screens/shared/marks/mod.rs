//! The small marks drawn the same in every screen: faces, titles, badges, tags, meters.

mod agents;
mod cache;
mod faces;
mod machines;
mod meters;
mod pull_requests;
mod scope;

pub use agents::*;
pub use cache::*;
pub use faces::*;
pub use machines::*;
pub use meters::*;
pub use pull_requests::*;
pub use scope::*;

use crate::Place;

#[derive(Default)]
pub struct Marks;

impl Place for Marks {}

#[cfg(test)]
mod tests;
