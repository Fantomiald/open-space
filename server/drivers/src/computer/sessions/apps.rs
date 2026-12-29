//! The app of a name, among those of the Mac.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use futures_util::future::join_all;
use shared::types::ComputerApp;
use tokio::process::Command;

use crate::base::text;

use super::AppSearch;

const CLOSE_NAMES: usize = 5;

/// Where apps are looked for by their name; a place that ends in .app is one app.
pub fn app_places() -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = [
        "/Applications",
        "/Applications/Utilities",
        "/System/Applications",
        "/System/Applications/Utilities",
        "/System/Library/CoreServices/Finder.app",
        // the iOS simulator
        "/Applications/Xcode.app/Contents/Developer/Applications",
    ]
    .map(PathBuf::from)
    .to_vec();
    places.extend(std::env::home_dir().map(|home| home.join("Applications")));
    places
}

pub(super) async fn bundle_id(app: PathBuf) -> Option<String> {
    let mut command = Command::new("/usr/bin/plutil");
    command.args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"]).arg(app.join("Contents").join("Info.plist"));
    let output = command.stdin(Stdio::null()).kill_on_drop(true).output().await.ok()?;
    output.status.success().then(|| text::trim(&String::from_utf8_lossy(&output.stdout)).to_owned())
}

fn is_app(path: &Path) -> bool {
    path.to_string_lossy().ends_with(".app")
}

/// The name and the path of each app of a place.
fn apps_in(place: &Path) -> Vec<(String, PathBuf)> {
    let mut files: Vec<PathBuf> = if is_app(place) { vec![place.to_owned()] } else { std::fs::read_dir(place).into_iter().flatten().flatten().map(|entry| entry.path()).collect() };
    // as Node lists a folder
    files.sort();
    files
        .into_iter()
        .filter(|file| is_app(file))
        .filter_map(|file| {
            let name = file.file_name()?.to_string_lossy().into_owned();
            let name = name.strip_suffix(".app").map(str::to_owned).unwrap_or(name);
            Some((name, file))
        })
        .collect()
}

/// The app of this name, or the close names when none or more than one could be meant.
pub async fn find_app<F: Future<Output = Option<String>>>(name: &str, places: &[PathBuf], bundle_id_of: impl Fn(PathBuf) -> F) -> AppSearch {
    let lower = text::trim(name).to_lowercase();
    let wanted = lower.strip_suffix(".app").unwrap_or(&lower);
    if wanted.is_empty() {
        return AppSearch::Close(Vec::new());
    }
    let found: Vec<(String, PathBuf)> = places.iter().flat_map(|place| apps_in(place)).collect();
    let exact: Vec<&(String, PathBuf)> = found.iter().filter(|(name, _)| name.to_lowercase() == wanted).collect();
    let mut ids: HashSet<String> = join_all(exact.iter().map(|(_, path)| bundle_id_of(path.clone()))).await.into_iter().flatten().collect();
    ids.remove("");
    if ids.len() == 1
        && let Some(bundle_id) = ids.into_iter().next()
    {
        return AppSearch::App(ComputerApp { bundle_id, name: exact[0].0.clone() });
    }
    let near = if exact.is_empty() {
        found
            .iter()
            .filter(|(name, _)| {
                let other = name.to_lowercase();
                other.contains(wanted) || wanted.contains(&other)
            })
            .collect()
    } else {
        exact
    };
    let mut close: Vec<String> = Vec::new();
    for (name, _) in near {
        if close.len() < CLOSE_NAMES && !close.contains(name) {
            close.push(name.clone());
        }
    }
    AppSearch::Close(close)
}
