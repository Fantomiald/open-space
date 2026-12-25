//! The Node a project's tools ask for, when the shell's own does not suit them.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fancy_regex::Regex;

use super::find::entries_of;
use crate::base::json;
use crate::simulators::{Run, RunOptions};

pub type Version = (u32, u32, u32);

const TOOLS: [&str; 3] = ["expo", "react-native", "metro"];

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a fixed pattern")
}

pub fn version_of(text: &str) -> Option<Version> {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| pattern(r"^v?(\d+)(?:\.(\d+))?(?:\.(\d+))?$"));
    let found = VERSION.captures(text.trim()).ok()??;
    let number = |at: usize| found.get(at).map_or(Ok(0), |each| each.as_str().parse::<u32>()).ok();
    Some((number(1)?, number(2)?, number(3)?))
}

fn fits(version: Version, comparator: &str) -> bool {
    let sign = [">=", "<=", ">", "<", "=", "^", "~"].into_iter().find(|sign| comparator.starts_with(sign)).unwrap_or("");
    let mut plain = &comparator[sign.len()..];
    while let Some(shorter) = [".x", ".X", ".*"].into_iter().find_map(|end| plain.strip_suffix(end)) {
        plain = shorter;
    }
    let Some(wanted) = version_of(plain) else { return true };
    let parts = plain.split('.').count();
    match sign {
        ">=" => version >= wanted,
        "<=" => version <= wanted,
        ">" => version > wanted,
        "<" => version < wanted,
        "^" => version >= wanted && version.0 == wanted.0,
        "~" => version >= wanted && version.0 == wanted.0 && (parts < 2 || version.1 == wanted.1),
        _ => [version.0, version.1, version.2].iter().zip([wanted.0, wanted.1, wanted.2]).take(parts).all(|(part, wanted)| *part == wanted),
    }
}

/// Whether a version is in a range as package.json writes them.
pub fn satisfies(version: Version, range: &str) -> bool {
    static SPACED: LazyLock<Regex> = LazyLock::new(|| pattern(r"(>=|<=|>|<|=|\^|~)\s+"));
    range.split("||").any(|each| SPACED.replace_all(each.trim(), "$1").split_whitespace().all(|comparator| fits(version, comparator)))
}

/// A folder and those above it, up to the top of its repository.
pub(super) fn upwards(root: &Path) -> Vec<&Path> {
    let mut folders = Vec::new();
    for folder in root.ancestors() {
        folders.push(folder);
        if folder.join(".git").exists() {
            break;
        }
    }
    folders
}

/// The versions a project asks for: the one it pins, its own `engines`, those of its tools.
fn node_ranges(root: &Path) -> Vec<String> {
    let folders = upwards(root);
    let read = |file: PathBuf| std::fs::read_to_string(file).ok();
    let engines = |file: PathBuf| {
        read(file).and_then(|text| json::parse(&text)).and_then(|manifest| manifest["engines"]["node"].as_str().map(str::to_owned)).filter(|range| !range.is_empty())
    };
    let pinned = folders
        .iter()
        .flat_map(|folder| [".nvmrc", ".node-version"].map(|name| read(folder.join(name))))
        .flatten()
        .map(|text| text.trim().to_owned())
        .find(|text| version_of(text).is_some());
    let tools = TOOLS.map(|name| folders.iter().find_map(|folder| engines(folder.join("node_modules").join(name).join("package.json"))));
    [pinned, engines(root.join("package.json"))].into_iter().chain(tools).flatten().collect()
}

/// The Nodes the version managers keep in a home folder.
pub fn installed_nodes(home: &Path) -> Vec<(PathBuf, Version)> {
    let places = [
        (".nvm/versions/node", "bin"),
        (".local/share/fnm/node-versions", "installation/bin"),
        ("Library/Application Support/fnm/node-versions", "installation/bin"),
        (".volta/tools/image/node", "bin"),
        (".asdf/installs/nodejs", "bin"),
        (".local/share/mise/installs/node", "bin"),
    ];
    places
        .into_iter()
        .flat_map(|(place, bin)| {
            let place = home.join(place);
            entries_of(&place).into_iter().filter_map(move |(name, _)| {
                let whole = name.trim_start_matches('v').split('.').count() == 3;
                let version = version_of(&name).filter(|_| whole)?;
                let folder = place.join(&name).join(bin);
                folder.join("node").exists().then_some((folder, version))
            })
        })
        .collect()
}

/// The folder of a Node that suits the project, None to keep the shell's.
pub async fn node_folder(root: &Path, run: &Run, installed: Vec<(PathBuf, Version)>) -> Option<PathBuf> {
    let ranges = node_ranges(root);
    if ranges.is_empty() || cfg!(windows) {
        return None;
    }
    let suits = |version: Version| ranges.iter().all(|range| satisfies(version, range));
    let current = run("node", &["--version".to_owned()], RunOptions::default()).await;
    if version_of(&current.stdout).is_some_and(suits) {
        return None;
    }
    installed.into_iter().filter(|(_, version)| suits(*version)).max_by_key(|(_, version)| (version.0 % 2 == 0, *version)).map(|(folder, _)| folder)
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use futures_util::FutureExt;
    use futures_util::future::ready;

    use super::*;
    use crate::simulators::Ran;
    use crate::simulators::apps::tests::folder;

    const RANGE: &str = "^20.19.4 || ^22.13.0 || ^24.3.0 || >= 25.0.0";

    fn running(version: &'static str) -> Run {
        Rc::new(move |_: &str, _: &[String], _| ready(Ran { code: 0, stdout: format!("{version}\n"), stderr: String::new() }).boxed_local())
    }

    #[test]
    fn reads_the_versions_a_package_asks_for() {
        for (version, fits) in [("14.18.2", false), ("20.19.0", false), ("20.19.4", true), ("21.0.0", false), ("22.23.1", true), ("26.0.0", true)] {
            assert_eq!(satisfies(version_of(version).unwrap(), RANGE), fits, "{version}");
        }
        assert!(satisfies((22, 1, 0), "22"));
        assert!(satisfies((22, 1, 0), "22.x"));
        assert!(!satisfies((22, 1, 0), ">=18 <22"));
        assert!(!satisfies((22, 1, 0), "~22.2"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn keeps_the_node_of_the_shell_when_it_suits_else_takes_one_installed_that_does() {
        let manifest = format!(r#"{{"engines":{{"node":"{RANGE}"}}}}"#);
        let root = folder(&[("node_modules/react-native/package.json", &manifest)]);
        let installed = || ["16.18.0", "20.19.0", "22.23.1", "25.1.0"].map(|version| (PathBuf::from(version), version_of(version).unwrap())).to_vec();
        assert_eq!(node_folder(root.path(), &running("v22.13.0"), installed()).await, None);
        assert_eq!(node_folder(root.path(), &running("v14.18.2"), installed()).await, Some(PathBuf::from("22.23.1")));
        assert_eq!(node_folder(root.path(), &running("v14.18.2"), Vec::new()).await, None);
    }

    #[test]
    fn finds_the_nodes_a_version_manager_keeps() {
        let home = folder(&[(".nvm/versions/node/v22.1.0/bin/node", ""), (".nvm/versions/node/system/bin/node", ""), (".volta/tools/image/node/20.0.0/bin/node", "")]);
        let found: Vec<Version> = installed_nodes(home.path()).into_iter().map(|(_, version)| version).collect();
        assert_eq!(found, [(22, 1, 0), (20, 0, 0)]);
    }
}
