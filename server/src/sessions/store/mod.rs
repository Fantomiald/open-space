//! Saved sessions, read and written.

pub mod conversations;
#[cfg(test)]
mod conversations_tests;
pub mod log;
#[cfg(test)]
mod log_tests;
pub mod saved;
#[cfg(test)]
mod saved_tests;
pub mod shared_memory;
pub mod state;
#[cfg(test)]
mod state_tests;
pub mod tags;
#[cfg(test)]
mod tags_tests;
