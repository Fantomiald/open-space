//! The "What's new" window and the changelog as the history of the versions (whats-new.ts).

use crate::rules::js;

pub const RELEASES: [&str; 1] = ["2.14"];

pub fn capture_of(release: &str) -> String {
    format!("/whats-new/{release}.webp")
}

/// The digits a text starts with, as a number, and what follows them.
fn number(text: &str) -> Option<(u64, &str)> {
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    Some((text[..end].parse().ok()?, &text[end..]))
}

/// "1.30.1" gives (1, 30); nothing for a version that is not one.
pub fn minor_of(version: &str) -> Option<(u64, u64)> {
    let (major, rest) = number(version)?;
    Some((major, number(rest.strip_prefix('.')?)?.0))
}

/// The release to tell at this start: the latest one up to the version running, once, if the window was not closed on it
/// already (`seen`: the version it was last closed on). Only that one, even after several updates: the older ones are in
/// the release notes.
pub fn release_to_show<'a>(current: &str, seen: Option<&str>, releases: &[&'a str]) -> Option<&'a str> {
    let now = minor_of(current)?;
    let latest = releases.iter().copied().find(|release| minor_of(release).is_some_and(|at| at <= now))?;
    let told = seen.and_then(minor_of).is_some_and(|last| minor_of(latest) <= Some(last));
    (!told).then_some(latest)
}

#[derive(Debug, Clone, PartialEq)]
pub struct PatchNotes {
    pub version: String,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MinorNotes {
    pub minor: String,
    pub patches: Vec<PatchNotes>,
}

/// The version of a heading "## 1.31.1".
fn heading(line: &str) -> Option<&str> {
    let after = line.strip_prefix("##")?;
    let version = after.trim_start();
    if version.len() == after.len() {
        return None;
    }
    let (_, rest) = number(version)?;
    let (_, rest) = number(rest.strip_prefix('.')?)?;
    let (_, rest) = number(rest.strip_prefix('.')?)?;
    Some(&version[..version.len() - rest.len()])
}

/// The versions of the changelog grouped by minor, in its order; `up_to`: none after that version.
pub fn parse_changelog(text: &str, up_to: Option<&str>) -> Vec<MinorNotes> {
    let mut minors: Vec<MinorNotes> = Vec::new();
    for line in text.lines() {
        if let Some(version) = heading(line) {
            let minor = version.rsplit_once('.').map_or(version, |(minor, _)| minor).to_owned();
            let patch = PatchNotes { version: version.to_owned(), items: Vec::new() };
            match minors.last_mut().filter(|last| last.minor == minor) {
                Some(last) => last.patches.push(patch),
                None => minors.push(MinorNotes { minor, patches: vec![patch] }),
            }
            continue;
        }
        let Some(patch) = minors.last_mut().and_then(|minor| minor.patches.last_mut()) else { continue };
        let trimmed = js::trim(line);
        if line.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        match patch.items.last_mut().filter(|_| line.starts_with(js::is_space)) {
            Some(item) => {
                item.push(' ');
                item.push_str(trimmed);
            }
            None => {
                let bare = line.strip_prefix('-').filter(|rest| rest.starts_with(js::is_space)).unwrap_or(line);
                patch.items.push(js::trim(bare).to_owned());
            }
        }
    }
    if let Some(limit) = up_to.and_then(minor_of) {
        minors.retain(|notes| minor_of(&notes.minor).is_some_and(|at| at <= limit));
    }
    minors
}
