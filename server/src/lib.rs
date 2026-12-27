//! The server of Snowkite.

pub mod agents;
pub mod app;
pub mod automation;
pub mod base;
pub mod browser;
pub mod claude;
pub mod cli;
pub mod computer;
pub mod devices;
pub mod dictation;
pub mod files;
pub mod git;
pub mod i18n;
pub mod keys;
pub mod machines;
pub mod mcp;
pub mod messengers;
pub mod mods;
pub mod power;
pub mod scripts;
pub mod sessions;
pub mod settings;
pub mod simulators;
pub mod terminal;
pub mod tools;
pub mod usage;
pub mod web;

/// The version of Snowkite: the one of package.json, read when the program is built.
pub fn version() -> String {
    let package: serde_json::Value = serde_json::from_str(include_str!("../../package.json")).expect("package.json is JSON");
    package["version"].as_str().expect("package.json has a version").to_owned()
}
