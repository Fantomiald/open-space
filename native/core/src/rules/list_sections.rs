//! The user's own sections of the session list (shared/list-sections.ts): named by them, in their order, each session
//! placed in one by hand; the others come first, without a title. Kept in the settings, so every browser and the phone
//! see the same ones.

use std::collections::{BTreeMap, HashSet};

use serde_json::Value;

use super::js;
use super::tags::{fold_tag, strings};
use crate::protocol::{ListSection, ListSections};

pub const MAX_SECTIONS: usize = 30;
pub const MAX_SECTION_NAME: usize = 40;
const MAX_PLACED: usize = 2000;
const MAX_PINNED: usize = 200;

/// What a section is told of a session: its id, its pipeline run when it is a member of one, its tags.
#[derive(Debug, Clone, Copy)]
pub struct Listed<'a> {
    pub id: &'a str,
    pub run_id: Option<&'a str>,
    pub tags: &'a [String],
}

fn is_placed_key(value: &str) -> bool {
    js::is_id(value.strip_prefix("run:").unwrap_or(value), 80)
}

pub fn run_key(run_id: &str) -> String {
    format!("run:{run_id}")
}

pub fn section_name(raw: &str) -> String {
    js::head(&js::squeeze(raw), MAX_SECTION_NAME)
}

pub fn parse_list_sections(raw: &Value) -> Option<ListSections> {
    let given = raw.as_object()?;
    let mut sections: Vec<ListSection> = Vec::new();
    for each in given.get("sections").and_then(Value::as_array).into_iter().flatten() {
        if sections.len() == MAX_SECTIONS {
            break;
        }
        let Some(id) = each["id"].as_str().filter(|id| js::is_id(id, 40) && !sections.iter().any(|known| known.id == *id)) else { continue };
        let name = section_name(each["name"].as_str().unwrap_or_default());
        if !name.is_empty() {
            sections.push(ListSection { id: id.to_owned(), name });
        }
    }
    let known: HashSet<&str> = sections.iter().map(|section| section.id.as_str()).collect();
    let mut placed: Vec<(&String, &str)> = Vec::new();
    for (key, section) in given.get("placed").and_then(Value::as_object).into_iter().flatten() {
        if let Some(section) = section.as_str().filter(|section| is_placed_key(key) && known.contains(section)) {
            placed.push((key, section));
        }
    }
    let placed = placed.iter().skip(placed.len().saturating_sub(MAX_PLACED)).map(|(key, section)| ((*key).clone(), (*section).to_owned())).collect();
    let mut seen = HashSet::new();
    let mut pinned: Vec<String> = strings(given.get("pinned").unwrap_or(&Value::Null)).filter(|key| is_placed_key(key) && seen.insert(*key)).map(str::to_owned).collect();
    pinned.drain(..pinned.len().saturating_sub(MAX_PINNED));
    Some(ListSections { sections, placed, pinned: (!pinned.is_empty()).then_some(pinned) })
}

pub fn add_section(current: &ListSections, id: &str, name: &str) -> ListSections {
    let clean = section_name(name);
    let mut next = current.clone();
    if !clean.is_empty() && next.sections.len() < MAX_SECTIONS {
        next.sections.push(ListSection { id: id.to_owned(), name: clean });
    }
    next
}

pub fn rename_section(current: &ListSections, id: &str, name: &str) -> ListSections {
    let clean = section_name(name);
    let mut next = current.clone();
    if !clean.is_empty() {
        next.sections.iter_mut().filter(|section| section.id == id).for_each(|section| section.name.clone_from(&clean));
    }
    next
}

/// The placements for which `keep` holds.
fn placed_where(current: &ListSections, keep: impl Fn(&str, &str) -> bool) -> BTreeMap<String, String> {
    current.placed.iter().filter(|(key, section)| keep(key, section)).map(|(key, section)| (key.to_owned(), section.clone())).collect()
}

pub fn remove_section(current: &ListSections, id: &str) -> ListSections {
    ListSections {
        sections: current.sections.iter().filter(|section| section.id != id).cloned().collect(),
        placed: placed_where(current, |_, section| section != id),
        pinned: current.pinned.clone(),
    }
}

fn placed_with(mut placed: BTreeMap<String, String>, key: String, section: Option<&str>) -> BTreeMap<String, String> {
    if let Some(section) = section.filter(|section| !section.is_empty()) {
        placed.insert(key, section.to_owned());
    }
    placed
}

pub fn place_session(current: &ListSections, session_id: &str, section: Option<&str>) -> ListSections {
    let placed = placed_where(current, |key, _| key != session_id);
    ListSections { placed: placed_with(placed, session_id.to_owned(), section), ..current.clone() }
}

/// A run is listed as one, under its own key.
pub fn list_key(session: Listed) -> String {
    session.run_id.map_or_else(|| session.id.to_owned(), run_key)
}

pub fn is_pinned(current: &ListSections, session: Listed) -> bool {
    current.pinned.as_ref().is_some_and(|pinned| pinned.contains(&list_key(session)))
}

pub fn pin_session(current: &ListSections, session: Listed, pinned: bool) -> ListSections {
    let key = list_key(session);
    let mut next: Vec<String> = current.pinned.iter().flatten().filter(|each| **each != key).cloned().collect();
    if pinned {
        next.push(key);
    }
    ListSections { pinned: (!next.is_empty()).then_some(next), ..current.clone() }
}

pub fn move_section(current: &ListSections, id: &str, before: Option<&str>) -> ListSections {
    let mut next = current.clone();
    let Some(from) = next.sections.iter().position(|section| section.id == id).filter(|_| before != Some(id)) else { return next };
    let moving = next.sections.remove(from);
    let at = before.and_then(|before| next.sections.iter().position(|section| section.id == before)).unwrap_or(next.sections.len());
    next.sections.insert(at, moving);
    next
}

/// One step up (`by` -1) or down (1).
pub fn shift_section(current: &ListSections, id: &str, by: i8) -> ListSections {
    let at = current.sections.iter().position(|section| section.id == id);
    let Some(to) = at.and_then(|at| at.checked_add_signed(by.into())).filter(|to| *to < current.sections.len()) else { return current.clone() };
    let before = current.sections.get(if by < 0 { to } else { to + 1 }).map(|section| section.id.as_str());
    move_section(current, id, before)
}

/// Where a session is shown. `by_tag` (Preferences.sectionsByTag): the section named like one of its tags, case and
/// accents aside, wins over where it was put by hand.
pub fn placement_of<'a>(current: &'a ListSections, session: Listed, by_tag: bool) -> Option<&'a str> {
    let own: HashSet<String> = if by_tag { session.tags.iter().map(|tag| fold_tag(tag)).collect() } else { HashSet::new() };
    if !own.is_empty()
        && let Some(tagged) = current.sections.iter().find(|section| own.contains(&fold_tag(&section.name)))
    {
        return Some(&tagged.id);
    }
    let of_run = session.run_id.and_then(|run_id| current.placed.get(&run_key(run_id)));
    of_run.or_else(|| current.placed.get(session.id)).map(String::as_str)
}

/// The runs that sit in a section.
pub fn filed_runs(current: &ListSections) -> Vec<&str> {
    let known: HashSet<&str> = current.sections.iter().map(|section| section.id.as_str()).collect();
    current.placed.iter().filter(|(_, section)| known.contains(section.as_str())).filter_map(|(key, _)| key.strip_prefix("run:")).collect()
}

pub fn place_run(current: &ListSections, run_id: &str, member_ids: &[String], section: Option<&str>) -> ListSections {
    let run = run_key(run_id);
    let members: HashSet<&str> = member_ids.iter().map(String::as_str).collect();
    let placed = placed_where(current, |key, _| !members.contains(key) && key != run);
    ListSections { placed: placed_with(placed, run, section), ..current.clone() }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn none() -> ListSections {
        ListSections { sections: Vec::new(), placed: BTreeMap::default(), pinned: None }
    }

    fn read(raw: serde_json::Value) -> Option<ListSections> {
        parse_list_sections(&raw)
    }

    fn given(raw: serde_json::Value) -> ListSections {
        serde_json::from_value(raw).expect("sections")
    }

    fn placed(current: &ListSections) -> serde_json::Value {
        serde_json::to_value(&current.placed).expect("placed")
    }

    fn ids(current: &ListSections) -> Vec<&str> {
        current.sections.iter().map(|section| section.id.as_str()).collect()
    }

    fn alone(id: &str) -> Listed<'_> {
        Listed { id, run_id: None, tags: &[] }
    }

    fn member<'a>(id: &'a str, run_id: &'a str) -> Listed<'a> {
        Listed { id, run_id: Some(run_id), tags: &[] }
    }

    /// reads back only what is valid
    #[test]
    fn reads_back_only_what_is_valid() {
        assert_eq!(read(json!(null)), None);
        assert_eq!(read(json!([])), None);
        let parsed = read(json!({
            "sections": [{ "id": "a", "name": "  En   review " }, { "id": "a", "name": "twice" }, { "id": "b", "name": "" }, { "id": "bad id", "name": "x" }, { "id": "c", "name": "À MEP" }],
            "placed": { "s1": "a", "s2": "gone", "s 3": "a", "s4": 7 },
        }));
        assert_eq!(parsed, Some(given(json!({ "sections": [{ "id": "a", "name": "En review" }, { "id": "c", "name": "À MEP" }], "placed": { "s1": "a" } }))));
    }

    /// adds, renames, moves, places and removes
    #[test]
    fn adds_renames_moves_places_and_removes() {
        let mut current = add_section(&add_section(&none(), "a", "Review"), "b", "MEP");
        current = rename_section(&current, "a", "En review");
        assert_eq!(rename_section(&current, "a", "   "), current, "an empty name changes nothing");
        current = move_section(&current, "b", Some("a"));
        assert_eq!(ids(&current), ["b", "a"]);
        assert_eq!(ids(&move_section(&current, "b", None)), ["a", "b"]);
        current = place_session(&place_session(&current, "s1", Some("a")), "s2", Some("b"));
        assert_eq!(placed(&place_session(&current, "s1", None)), json!({ "s2": "b" }));
        current = remove_section(&current, "a");
        assert_eq!(current, given(json!({ "sections": [{ "id": "b", "name": "MEP" }], "placed": { "s2": "b" } })));
    }

    /// moves a section one step up or down, never past an end
    #[test]
    fn moves_a_section_one_step() {
        let three = given(json!({ "sections": [{ "id": "a", "name": "a" }, { "id": "b", "name": "b" }, { "id": "c", "name": "c" }], "placed": {} }));
        let order = |id, by| ids(&shift_section(&three, id, by)).concat();
        assert_eq!([order("c", -1), order("b", -1), order("a", 1), order("b", 1)], ["acb", "bac", "bac", "acb"]);
        assert_eq!(shift_section(&three, "a", -1), three);
        assert_eq!(shift_section(&three, "c", 1), three);
        assert_eq!(shift_section(&three, "gone", 1), three);
    }

    /// places a pipeline run as one, whoever fronts it
    #[test]
    fn places_a_run_as_one() {
        let base = add_section(&add_section(&none(), "a", "MEP"), "b", "Review");
        let mut raw = serde_json::to_value(&base).expect("sections");
        raw["placed"] = json!({ "run:abcdefgh12": "a" });
        assert_eq!(placed(&read(raw).expect("valid")), json!({ "run:abcdefgh12": "a" }));
        let members = ["lead1".to_owned(), "m1".to_owned()];
        let current = place_run(&place_session(&base, "lead1", Some("b")), "abcdefgh12", &members, Some("a"));
        assert_eq!(placed(&current), json!({ run_key("abcdefgh12"): "a" }), "a member's own placement goes");
        assert_eq!(placement_of(&current, member("m1", "abcdefgh12"), false), Some("a"));
        assert_eq!(placement_of(&current, member("lead1", "abcdefgh12"), false), Some("a"));
        assert_eq!(placement_of(&current, alone("s9"), false), None);
        assert_eq!(placed(&place_run(&current, "abcdefgh12", &members, None)), json!({}), "back to To sort");
    }

    /// counts a run among the filed ones until its section is removed
    #[test]
    fn keeps_the_place_of_an_ended_run() {
        let kept = place_run(&add_section(&none(), "a", "À déployer"), "abcdefgh12", &["lead1".to_owned(), "m1".to_owned()], Some("a"));
        assert_eq!(filed_runs(&kept), ["abcdefgh12"]);
        assert_eq!(filed_runs(&remove_section(&kept, "a")), Vec::<&str>::new(), "its section removed");
    }

    /// files a session under the section named like its tag, before where it was put by hand, when asked
    #[test]
    fn files_a_session_under_the_section_of_its_tag() {
        let base = add_section(&add_section(&none(), "a", "Facturation"), "b", "Perso");
        let tagged = |current: &ListSections, tag: &str, by_tag| {
            let tags = [tag.to_owned()];
            placement_of(current, Listed { id: "s1", run_id: None, tags: &tags }, by_tag).map(str::to_owned)
        };
        let at = |id: &str| Some(id.to_owned());
        assert_eq!(tagged(&base, "facturation", true), at("a"), "whatever the case");
        assert_eq!(tagged(&base, "PÉRSO", true), at("b"), "accents left aside");
        assert_eq!(tagged(&place_session(&base, "s1", Some("b")), "Facturation", true), at("a"), "the tag wins over the hand");
        assert_eq!(tagged(&place_session(&base, "s1", Some("b")), "autre", true), at("b"), "no section of its tag: the hand");
        assert_eq!(tagged(&base, "autre", true), None);
        let perso = ["Perso".to_owned()];
        assert_eq!(placement_of(&base, Listed { id: "lead1", run_id: Some("abcdefgh12"), tags: &perso }, true), Some("b"), "a run, by its front's tags");
        assert_eq!(tagged(&place_session(&base, "s1", Some("b")), "Facturation", false), at("b"), "the setting off: by hand only");
        assert_eq!(tagged(&rename_section(&base, "a", "Clients"), "Facturation", true), None, "renamed, its tag follows its name");
    }

    /// pins a session or its whole run, and takes it off
    #[test]
    fn pins_a_session_or_its_run() {
        let run = member("m1", "abcdefgh12");
        let pinned = pin_session(&pin_session(&none(), alone("s1"), true), run, true);
        assert_eq!(pinned.pinned.as_deref(), Some(&["s1".to_owned(), "run:abcdefgh12".to_owned()][..]));
        assert!(is_pinned(&pinned, member("lead1", "abcdefgh12")));
        assert_eq!(pin_session(&pin_session(&pinned, run, false), alone("s1"), false), none());
    }

    /// reads the saved pins, each once
    #[test]
    fn keeps_the_pins_of_open_sessions_only() {
        assert_eq!(read(json!({ "sections": [], "placed": {}, "pinned": ["s1", "s1", 4, "../x"] })).and_then(|read| read.pinned), Some(vec!["s1".to_owned()]));
        assert_eq!(read(json!({ "sections": [], "placed": {} })), Some(none()), "a file from before");
    }
}
