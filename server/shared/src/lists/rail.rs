//! The shortcuts the user put on the side bar (shared/rail.ts).

use serde_json::Value;

use crate::types::{RailPage, RailShortcut, RailShortcutKind};

pub const RAIL_SHORTCUT_KINDS: [RailShortcutKind; 5] =
    [RailShortcutKind::Pipeline, RailShortcutKind::Trigger, RailShortcutKind::Command, RailShortcutKind::Snippet, RailShortcutKind::Session];
pub const MAX_RAIL_SHORTCUTS: usize = 6;

pub fn parse_rail_shortcuts(raw: &Value) -> Option<Vec<RailShortcut>> {
    let mut kept: Vec<RailShortcut> = Vec::new();
    for each in raw.as_array()? {
        let kind = each["kind"].as_str().map(RailShortcutKind::from).filter(|kind| RAIL_SHORTCUT_KINDS.contains(kind));
        let id = each["id"].as_str().filter(|id| (1..=120).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b)));
        let (Some(kind), Some(id)) = (kind, id) else { continue };
        let shortcut = RailShortcut { kind, id: id.to_owned() };
        if kept.len() < MAX_RAIL_SHORTCUTS && !kept.contains(&shortcut) {
            kept.push(shortcut);
        }
    }
    Some(kept)
}

/// The pages to take off the rail, in their order there, once each; None when `raw` is not a list.
pub fn parse_rail_hidden(raw: &Value) -> Option<Vec<RailPage>> {
    let asked = raw.as_array()?;
    let pages = [RailPage::Pipelines, RailPage::Automata, RailPage::Work, RailPage::Tools, RailPage::Mods, RailPage::Dashboards];
    Some(pages.into_iter().filter(|page| asked.iter().any(|each| each == page.as_str())).collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// keeps the known shortcuts, once each
    #[test]
    fn keeps_the_known_shortcuts() {
        let pipeline = json!({ "kind": "pipeline", "id": "ca8c" });
        let command = json!({ "kind": "command", "id": "kit:design" });
        let kept = parse_rail_shortcuts(
            &json!([pipeline, { "kind": "pipeline", "id": "ca8c", "extra": 1 }, command, { "kind": "shell", "id": "x" }, { "kind": "command", "id": "rm -rf /" }, null, "x"]),
        );
        assert_eq!(serde_json::to_value(kept).expect("shortcuts"), json!([pipeline, command]));
        assert_eq!(parse_rail_shortcuts(&json!("x")), None);
    }

    /// keeps so many shortcuts at most
    #[test]
    fn keeps_so_many_at_most() {
        let many: Vec<_> = (0..MAX_RAIL_SHORTCUTS + 3).map(|index| json!({ "kind": "session", "id": format!("s{index}") })).collect();
        assert_eq!(parse_rail_shortcuts(&many.into()).map(|kept| kept.len()), Some(MAX_RAIL_SHORTCUTS));
    }
}
