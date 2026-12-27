//! The simulators and the phones of a session, a folder each: `view` is the panel, and draws with the others. A device
//! is named by its session, or `<session>.<place>` for one beside it (`snowkite_core::rules::simulator::simulator_id`).

pub mod android;
pub mod app;
pub mod eyes;
pub mod settings;
pub mod video;
pub mod view;
