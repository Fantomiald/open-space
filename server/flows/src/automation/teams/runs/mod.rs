//! The saved file, the saved pipelines, the launch of a run and the orders on it.

pub(crate) mod launch;
pub(crate) mod orders;
mod pipelines;
pub(crate) mod recruits;
pub(crate) mod stored;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod words;

pub use orders::{SendBackError, VerdictError};
pub use recruits::Lot;
pub use words::{defused, unsigned};
