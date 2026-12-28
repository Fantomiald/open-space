//! What `simctl` lists, and the places of a session's devices (shared/simulator.ts).

use std::cmp::Reverse;

use serde_json::Value;
use shared::types::{SimulatorFamily, SimulatorFold, SimulatorOrientation};

/// The devices a session may have side by side: each takes about 4 GB of memory (measured on iOS 27.3).
pub const MAX_SIMULATORS: u32 = 3;

/// Which device of a session: its own (0), which its app is launched on, or one put beside it. The key of the simulators,
/// in the server and in the page.
pub fn simulator_id(session_id: &str, place: u32) -> String {
    if place == 0 { session_id.to_owned() } else { format!("{session_id}.{place}") }
}

pub fn session_of_simulator(id: &str) -> &str {
    id.split('.').next().unwrap_or_default()
}

/// None when what follows the dot is no number.
pub fn place_of_simulator(id: &str) -> Option<u32> {
    id.split('.').nth(1).map_or(Some(0), |place| place.parse().ok())
}

/// The devices of a session among `ids`, its own first.
pub fn simulators_of<'a>(ids: impl Iterator<Item = &'a String>, session_id: &str) -> Vec<String> {
    let mut found: Vec<String> = ids.filter(|id| session_of_simulator(id) == session_id).cloned().collect();
    found.sort_by_key(|id| place_of_simulator(id));
    found.dedup();
    found
}

/// The fold nearest to the angle of its hinge: 0, 130 and 180 degrees are the three.
pub fn fold_at(degrees: f64) -> SimulatorFold {
    if degrees < 65.0 {
        SimulatorFold::Closed
    } else if degrees < 155.0 {
        SimulatorFold::Book
    } else {
        SimulatorFold::Open
    }
}

/// A point of the screen as shown, on the upright screen the simulator reads.
pub fn upright_point(orientation: &SimulatorOrientation, x: f64, y: f64) -> (f64, f64) {
    if *orientation == SimulatorOrientation::LandscapeLeft { (y, 1.0 - x) } else { (x, y) }
}

/// A move over the screen as shown, on the upright screen.
pub fn upright_delta(orientation: &SimulatorOrientation, dx: f64, dy: f64) -> (f64, f64) {
    if *orientation == SimulatorOrientation::LandscapeLeft { (dy, -dx) } else { (dx, dy) }
}

/// A device as `simctl` lists it.
#[derive(Debug, Clone)]
pub struct Listed {
    pub udid: String,
    pub name: String,
    pub version: String,
    pub family: SimulatorFamily,
    pub booted: bool,
    pub booted_at: String,
    /// its device type, and its runtime: what a copy of it is made of
    pub kind: String,
    pub runtime: String,
}

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// The major and minor of an iOS runtime, None for the runtime of another system.
fn ios(runtime: &str) -> Option<(u32, u32)> {
    let (_, version) = runtime.split_once("SimRuntime.iOS-")?;
    let number = |part: &str| part.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok();
    let (major, minor) = version.split_once('-')?;
    Some((number(major)?, number(minor)?))
}

/// The iPhones and iPads of `simctl list devices available -j`, the newest iOS first, then as Xcode lists them, iPhones
/// first. None when it is no JSON.
pub fn parse_devices(json: &str) -> Option<Vec<Listed>> {
    let listed: Value = serde_json::from_str(json).ok()?;
    let mut found = Vec::new();
    for (runtime, devices) in listed["devices"].as_object().into_iter().flatten() {
        let Some(rank) = ios(runtime) else { continue };
        for device in devices.as_array().into_iter().flatten().filter(|device| !string(&device["udid"]).is_empty()) {
            let (name, kind) = (string(&device["name"]), string(&device["deviceTypeIdentifier"]));
            let family = if format!("{kind} {name}").contains("iPad") { SimulatorFamily::Ipad } else { SimulatorFamily::Iphone };
            let listed = Listed {
                udid: string(&device["udid"]).to_owned(),
                name: name.to_owned(),
                version: format!("iOS {}.{}", rank.0, rank.1),
                family,
                booted: device["state"] == "Booted",
                booted_at: string(&device["lastBootedAt"]).to_owned(),
                kind: kind.to_owned(),
                runtime: runtime.clone(),
            };
            found.push((rank, listed));
        }
    }
    found.sort_by_key(|(rank, device)| (Reverse(*rank), device.family == SimulatorFamily::Ipad));
    Some(found.into_iter().map(|(_, device)| device).collect())
}

/// "iPhone 17" taken: "iPhone 17 (2)", or the next number free.
pub fn copy_name(name: &str, taken: &[&str]) -> String {
    let numbered = name.strip_suffix(')').and_then(|rest| rest.rsplit_once(" (")).filter(|(_, number)| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()));
    let stem = numbered.map_or(name, |(stem, _)| stem);
    let mut number = 2;
    loop {
        let copy = format!("{stem} ({number})");
        if !taken.contains(&copy.as_str()) {
            return copy;
        }
        number += 1;
    }
}

/// The screen simctl calls by this number when a foldable has two: the one of the live picture's size. None with a single
/// screen, which simctl finds by itself.
pub fn display_shown(enumerated: &str, width: f64, height: f64) -> Option<String> {
    let screens: Vec<(&str, [f64; 2])> = enumerated
        .split("Screen ID:")
        .skip(1)
        .filter_map(|screen| {
            let id = screen.trim_start().split(|c: char| !c.is_ascii_digit()).next().filter(|id| !id.is_empty())?;
            let (_, after) = screen.split_once("Screen Type: Integrated")?;
            let (_, size) = after.split_once("Pixel Size: {")?;
            let (first, second) = size.split_once('}')?.0.split_once(", ")?;
            Some((id, [first.parse().ok()?, second.parse().ok()?]))
        })
        .collect();
    if screens.len() < 2 {
        return None;
    }
    screens.iter().find(|(_, [first, second])| first.min(*second) == width && first.max(*second) == height).map(|(id, _)| (*id).to_owned())
}
