//! The user's own sections of the Pipelines and Automations pages (src/state/automation-sections.ts): one set for both,
//! each page showing those that hold something on it.

use std::collections::HashSet;

use crate::protocol::{ListSection, ListSections};
use crate::rules::list_sections::move_section;

/// `section` none: those in no section, first and without a title.
#[derive(Debug, Clone, PartialEq)]
pub struct FiledGroup<'a> {
    pub section: Option<&'a ListSection>,
    pub items: Vec<&'a str>,
}

/// The section something is in, one deleted since being none.
pub fn place_of<'a>(sections: &'a ListSections, id: &str) -> Option<&'a str> {
    let placed = sections.placed.get(id)?;
    sections.sections.iter().map(|section| section.id.as_str()).find(|section| section == placed)
}

/// The groups of a page, in order. `known`: the ids of every pipeline and automation. A section with nothing here shows
/// when it holds nothing anywhere, so that it can be filled or deleted; the second list has the others, and the one of
/// no section when it is empty: places to drop on while something is carried.
pub fn filed_groups<'a>(items: &[&'a str], sections: &'a ListSections, known: &HashSet<&str>) -> (Vec<FiledGroup<'a>>, Vec<FiledGroup<'a>>) {
    let used: HashSet<&str> = sections.placed.keys().filter(|id| known.contains(id.as_str())).filter_map(|id| place_of(sections, id)).collect();
    let all = std::iter::once(None).chain(sections.sections.iter().map(Some)).map(|section| {
        let id = section.map(|section| section.id.as_str());
        FiledGroup { section, items: items.iter().copied().filter(|item| place_of(sections, item) == id).collect() }
    });
    let (groups, mut apart): (Vec<_>, Vec<_>) = all.partition(|group| !group.items.is_empty() || group.section.is_some_and(|section| !used.contains(section.id.as_str())));
    apart.reverse();
    if sections.sections.is_empty() {
        apart.clear();
    }
    (groups, apart)
}

/// What a page shows first.
pub fn first_filed<'a>(items: &[&'a str], sections: &'a ListSections) -> Option<&'a str> {
    filed_groups(items, sections, &HashSet::new()).0.into_iter().flat_map(|group| group.items).next()
}

/// Moves a section past the next one shown, whatever is hidden between the two.
pub fn step_section(sections: &ListSections, shown: &[&str], id: &str, by: isize) -> ListSections {
    let beside = shown.iter().position(|each| *each == id).and_then(|at| at.checked_add_signed(by)).and_then(|at| shown.get(at));
    let Some(beside) = beside else { return sections.clone() };
    if by < 0 {
        return move_section(sections, id, Some(beside));
    }
    let after = sections.sections.iter().skip_while(|section| section.id != *beside).nth(1);
    move_section(sections, id, after.map(|section| section.id.as_str()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sections() -> ListSections {
        serde_json::from_value(json!({
            "sections": [{ "id": "pro", "name": "Pro" }, { "id": "home", "name": "Home" }, { "id": "new", "name": "New" }],
            "placed": { "p1": "pro", "t1": "home", "t2": "gone", "deleted": "new" },
        }))
        .expect("sections")
    }

    fn said(items: &[&str], sections: &ListSections) -> serde_json::Value {
        let (groups, apart) = filed_groups(items, sections, &HashSet::from(["p1", "p2", "t1", "t2"]));
        let said = |groups: Vec<FiledGroup>| groups.into_iter().map(|group| json!([group.section.map(|section| section.id.clone()), group.items])).collect::<Vec<_>>();
        json!([said(groups), said(apart)])
    }

    #[test]
    fn is_one_group_without_a_title_when_there_is_no_section() {
        assert_eq!(said(&["p1", "p2"], &ListSections::default()), json!([[[null, ["p1", "p2"]]], []]));
    }

    #[test]
    fn puts_those_in_no_section_first_and_leaves_out_a_section_of_the_other_page() {
        assert_eq!(said(&["p1", "p2"], &sections()), json!([[[null, ["p2"]], ["pro", ["p1"]], ["new", []]], [["home", []]]]));
        assert_eq!(said(&["p1"], &sections())[1], json!([["home", []], [null, []]]));
        assert_eq!(said(&["t1", "t2"], &sections())[0], json!([[null, ["t2"]], ["home", ["t1"]], ["new", []]]));
        assert_eq!(first_filed(&["t1", "t2"], &sections()), Some("t2"));
    }

    #[test]
    fn moves_a_section_past_the_next_one_shown() {
        let order = |id: &str, by| step_section(&sections(), &["pro", "new"], id, by).sections.into_iter().map(|section| section.id).collect::<Vec<_>>();
        assert_eq!(order("new", -1), ["new", "pro", "home"]);
        assert_eq!(order("pro", 1), ["home", "new", "pro"]);
        assert_eq!(order("pro", -1), ["pro", "home", "new"]);
        assert_eq!(order("home", 1), ["pro", "home", "new"]);
    }
}
