//! The server of Snowkite.

pub use coding::{agents, claude, git};
pub use common::{base, files, i18n, keys, power, scripts, settings, terminal, usage};

pub mod app;
pub mod automation;
pub mod browser;
pub mod cli;
pub mod computer;
pub mod devices;
pub mod dictation;
pub mod machines;
pub mod mcp;
pub mod messengers;
pub mod mods;
pub mod sessions;
pub mod simulators;
pub mod tools;
pub mod web;

/// The version of Snowkite: the one of package.json, read when the program is built.
pub fn version() -> String {
    let package: serde_json::Value = serde_json::from_str(include_str!("../../package.json")).expect("package.json is JSON");
    package["version"].as_str().expect("package.json has a version").to_owned()
}
