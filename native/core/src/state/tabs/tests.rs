//! The cases of `src/state/tabs.test.ts`.

use serde_json::{Value, json};

use super::*;
use crate::protocol::{Session, TeamTag};

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn groups(groups: &[&[&str]]) -> Vec<Vec<String>> {
    groups.iter().map(|group| words(group)).collect()
}

fn tabs(open: &[&[&str]]) -> Tabs {
    Tabs { on: true, groups: groups(open), ..Tabs::default() }
}

fn previewed(open: &[&[&str]], previews: &[&str]) -> Tabs {
    Tabs { previews: words(previews), ..tabs(open) }
}

fn visits(visits: &[(&str, f64)]) -> std::collections::BTreeMap<String, f64> {
    visits.iter().map(|(id, at)| ((*id).to_owned(), *at)).collect()
}

fn session(id: &str, run: Option<&str>) -> Session {
    let team = run.map(|run| TeamTag { run_id: run.into(), ..TeamTag::default() });
    Session { id: id.into(), name: id.into(), team, ..Session::default() }
}

/// opens after the one shown
#[test]
fn opens_after_the_one_shown() {
    assert_eq!(tabs(&[&["a", "b"]]).with_tab("c", Some("a"), false).groups, groups(&[&["a", "c", "b"]]));
}

/// a preview takes the place of the one before it, and only of a preview
#[test]
fn a_preview_takes_the_place_of_a_preview_only() {
    let first = tabs(&[&["a"]]).with_tab("b", Some("a"), true);
    assert_eq!((&first.groups, &first.previews), (&groups(&[&["a", "b"]]), &words(&["b"])));
    let second = first.with_tab("c", Some("b"), true);
    assert_eq!((&second.groups, &second.previews), (&groups(&[&["a", "c"]]), &words(&["c"])));
    assert_eq!(second.fixed("c").with_tab("d", Some("c"), true).groups, groups(&[&["a", "c", "d"]]));
}

/// a tab that stays leaves the preview beside it
#[test]
fn a_tab_that_stays_leaves_the_preview_beside_it() {
    let next = previewed(&[&["a", "b"]], &["b"]).with_tab("c", Some("b"), false);
    assert_eq!((next.groups, next.previews), (groups(&[&["a", "b", "c"]]), words(&["b"])));
}

/// one open already is not opened twice, wherever it is
#[test]
fn one_open_already_is_not_opened_twice() {
    assert_eq!(tabs(&[&["a"], &["b"]]).with_tab("b", Some("a"), true).groups, groups(&[&["a"], &["b"]]));
}

/// opened again, it is no longer among the closed ones
#[test]
fn opened_again_it_is_no_longer_among_the_closed_ones() {
    let closed = tabs(&[&["a", "b"]]).without_tabs(&["b"]);
    assert_eq!(closed.closed, words(&["b"]));
    assert!(closed.with_tab("b", Some("a"), false).closed.is_empty());
}

/// a pipeline has one tab, whichever of its agents is asked for
#[test]
fn a_pipeline_has_one_tab_whichever_agent_is_asked_for() {
    let sessions = [session("lead", Some("r")), session("dev", Some("r"))];
    assert_eq!(tabs(&[&["lead"]]).tab_for(&sessions, "dev"), "lead");
}

/// a click on a preview leaves it one, asking for it to stay does not
#[test]
fn a_click_on_a_preview_leaves_it_one() {
    let state = previewed(&[&["a", "b"]], &["b"]);
    assert_eq!(state.with_tab("b", Some("a"), true).previews, words(&["b"]));
    assert!(state.with_tab("b", Some("a"), false).previews.is_empty());
    assert!(state.apart("b").previews.is_empty());
}

/// shows the one after it, else the one before
#[test]
fn closing_shows_the_one_after_else_the_one_before() {
    assert_eq!(neighbour(&words(&["a", "b", "c"]), "b"), Some("c".into()));
    assert_eq!(neighbour(&words(&["a", "b", "c"]), "c"), Some("b".into()));
    assert_eq!(neighbour(&words(&["a"]), "a"), None);
}

/// remembers the latest first, two hundred at most
#[test]
fn remembers_the_latest_closed_first_two_hundred_at_most() {
    let many: Vec<String> = (0..205).map(|index| format!("s{index}")).collect();
    let all = Tabs { on: true, groups: vec![std::iter::once("stays".to_owned()).chain(many.clone()).collect()], ..Tabs::default() };
    let next = many.iter().fold(all, |state, id| state.without_tabs(&[id]));
    assert_eq!((next.closed.len(), next.closed[0].as_str()), (200, "s204"));
}

/// a session that no longer exists leaves the closed ones too
#[test]
fn a_session_that_no_longer_exists_leaves_the_closed_ones_too() {
    let state = Tabs { closed: words(&["c"]), ..tabs(&[&["a", "b"]]) };
    assert!(state.keeping(|id| id == "a").closed.is_empty());
}

/// a session in the place of another takes its tab, preview or not
#[test]
fn a_session_in_the_place_of_another_takes_its_tab() {
    let next = previewed(&[&["a", "lead", "b"]], &["lead"]).settled(&words(&["lead"]), &words(&["dev"]), |_| false);
    assert_eq!((next.groups, next.previews), (groups(&[&["a", "dev", "b"]]), words(&["dev"])));
}

fn settled(open: &[&[&str]], before: &[&str], shown: &[&str]) -> Vec<Vec<String>> {
    tabs(open).settled(&words(before), &words(shown), |_| false).groups
}

/// a tab opened in a window of its own leaves its group
#[test]
fn a_tab_opened_in_a_window_of_its_own_leaves_its_group() {
    assert_eq!(settled(&[&["a", "b", "c"]], &["a"], &["b", "a"]), groups(&[&["a", "c"], &["b"]]));
}

/// the window that was there keeps the group, wherever the new one stands in it
#[test]
fn the_window_that_was_there_keeps_the_group() {
    assert_eq!(settled(&[&["b", "a", "c"]], &["a"], &["b", "a"]), groups(&[&["a", "c"], &["b"]]));
}

/// the tabs of a window that closed join the one before
#[test]
fn the_tabs_of_a_window_that_closed_join_the_one_before() {
    assert_eq!(settled(&[&["a"], &["b", "c"]], &["a", "b"], &["a"]), groups(&[&["a", "b", "c"]]));
}

/// those of the first window join the next
#[test]
fn those_of_the_first_window_join_the_next() {
    assert_eq!(settled(&[&["a", "x"], &["b"]], &["a", "b"], &["b"]), groups(&[&["b", "a", "x"]]));
}

/// a window that joins another brings no second preview
#[test]
fn a_window_that_joins_another_brings_no_second_preview() {
    let next = previewed(&[&["a"], &["b"]], &["a", "b"]).settled(&words(&["a", "b"]), &words(&["a"]), |_| false);
    assert_eq!(next.previews, words(&["b"]));
}

/// a new window has a group of its own
#[test]
fn a_new_window_has_a_group_of_its_own() {
    assert_eq!(settled(&[&["a"]], &["a"], &["n", "a"]), groups(&[&["a"], &["n"]]));
}

/// forgets when the tabs gone were shown
#[test]
fn forgets_when_the_tabs_gone_were_shown() {
    let state = Tabs { visited: visits(&[("a", 1.0), ("b", 2.0)]), ..tabs(&[&["a", "b"]]) };
    assert_eq!(state.without_tabs(&["a"]).visited, visits(&[("b", 2.0)]));
}

/// with no window left, every tab is closed
#[test]
fn with_no_window_left_every_tab_is_closed() {
    let next = tabs(&[&["a", "b"]]).settled(&words(&["a"]), &[], |_| false);
    assert!(next.groups.is_empty());
    assert_eq!(next.closed, words(&["a", "b"]));
}

/// is the same object when nothing changed
#[test]
fn nothing_changes_when_the_windows_show_the_same() {
    let state = tabs(&[&["a", "b"]]);
    assert_eq!(state.settled(&words(&["a"]), &words(&["a"]), |_| false), state);
}

/// before another of its window
#[test]
fn a_tab_moves_before_another_of_its_window() {
    assert_eq!(tabs(&[&["a", "b", "c"]]).moved("c", "a", Some("a")).groups, groups(&[&["c", "a", "b"]]));
}

/// dropped on itself, it stays where it is and is no longer a preview
#[test]
fn a_tab_dropped_on_itself_stays_and_is_no_longer_a_preview() {
    let next = previewed(&[&["a", "b", "c"]], &["b"]).moved("b", "a", Some("b"));
    assert_eq!((next.groups, next.previews), (groups(&[&["a", "b", "c"]]), vec![]));
}

/// to another window, where it stays
#[test]
fn a_tab_moves_to_another_window_where_it_stays() {
    let next = previewed(&[&["a", "b"], &["c"]], &["b"]).moved("b", "c", None);
    assert_eq!((next.groups, next.previews), (groups(&[&["a"], &["c", "b"]]), vec![]));
}

/// the last one of a window takes the window with it
#[test]
fn the_last_tab_of_a_window_takes_the_window_with_it() {
    assert_eq!(tabs(&[&["a"], &["c"]]).moved("a", "c", Some("c")).groups, groups(&[&["a", "c"]]));
}

/// gathers every window in one
#[test]
fn gathers_every_window_in_one() {
    assert_eq!(tabs(&[&["a"], &["c", "d"]]).gathered("n", Some("a")).groups, groups(&[&["a", "n", "c", "d"]]));
}

/// reads anything
#[test]
fn reads_anything() {
    assert_eq!(Tabs::parse(&json!("x")), Tabs::default());
    assert_eq!(Tabs::parse(&json!({ "on": true, "groups": [["a", 3, "b"], ["b"], "x"], "previews": ["z"] })).groups, groups(&[&["a", "b"]]));
}

/// What the page keeps under `tabs` is read and written in the same words.
#[test]
fn what_the_page_kept_is_read_back_as_written() {
    let kept: Value =
        json!({ "on": true, "groups": [["a", "b"], ["c"]], "previews": ["b"], "closed": ["d"], "after": { "d": "a" }, "folded": ["pro"], "visited": { "a": 1.0, "b": 2.0 } });
    assert_eq!(serde_json::to_value(Tabs::parse(&kept)).unwrap(), kept);
}

/// a session gone gives its window to another tab of it
#[test]
fn a_session_gone_gives_its_window_to_another_tab() {
    let known = |id: &str| id != "gone";
    assert_eq!(tabs(&[&["gone", "c", "b"]]).stand_ins(&words(&["gone", "c"]), known), [("gone".to_owned(), "b".to_owned())]);
    assert!(tabs(&[&["gone"]]).stand_ins(&words(&["gone"]), known).is_empty());
}

const NOW: f64 = 10.0 * 24.0 * 60.0 * 60.0 * 1000.0;

fn quiet() -> Tabs {
    let visited = visits(&[("shown", 0.0), ("old", 0.0), ("busy", 0.0), ("recent", NOW - 1000.0)]);
    Tabs { visited, ..tabs(&[&["shown", "old", "busy", "recent", "undated"]]) }
}

/// are those not opened for long that have nothing to say
#[test]
fn the_quiet_tabs_are_those_not_opened_for_long() {
    assert_eq!(quiet().quiet(&words(&["shown"]), 7, NOW, |id| id != "busy"), words(&["old"]));
}

/// count in days
#[test]
fn quiet_tabs_count_in_days() {
    assert!(quiet().quiet(&words(&["shown"]), 11, NOW, |_| true).is_empty());
}

/// stay when the setting is off
#[test]
fn quiet_tabs_stay_when_the_setting_is_off() {
    assert!(quiet().quiet(&words(&["shown"]), 0, NOW, |_| true).is_empty());
}

/// the last ones shown keep their conversation
#[test]
fn the_last_tabs_shown_come_first() {
    assert_eq!(quiet().recent(&words(&["shown"]), 1), words(&["recent"]));
}

fn sections() -> ListSections {
    serde_json::from_value(json!({ "sections": [{ "id": "pro", "name": "Pro" }, { "id": "home", "name": "Perso" }], "placed": { "a": "home", "b": "pro" } })).unwrap()
}

fn tagged() -> Vec<Session> {
    vec![session("a", None), session("b", None), session("c", None), Session { tags: Some(words(&["perso"])), ..session("d", None) }]
}

fn named(found: Vec<TabSection>) -> Vec<(Option<String>, Vec<String>)> {
    found.into_iter().map(|section| (section.name, section.ids)).collect()
}

fn section(name: Option<&str>, ids: &[&str]) -> (Option<String>, Vec<String>) {
    (name.map(str::to_owned), words(ids))
}

/// follows the sections of the list, their order and the tags
#[test]
fn the_bar_follows_the_sections_of_the_list() {
    let sections = sections();
    let grouping = Grouping { sections: Some(&sections), by_tag: true, grouped: true };
    let found = tab_sections(&words(&["a", "b", "gone", "c", "d"]), &tagged(), grouping, |_| None);
    assert_eq!(named(found), [section(None, &["c"]), section(Some("Pro"), &["b"]), section(Some("Perso"), &["a", "d"])]);
}

/// follows the tags of a pipeline, and a section that is gone holds nothing
#[test]
fn the_bar_follows_the_tags_of_a_pipeline() {
    let mut gone = sections();
    gone.placed = [("a".to_owned(), "deleted".to_owned())].into();
    let grouping = Grouping { sections: Some(&gone), by_tag: true, grouped: true };
    let tags = words(&["pro"]);
    let all = [tagged(), vec![session("r", Some("run"))]].concat();
    let found = tab_sections(&words(&["a", "r"]), &all, grouping, |_| Some(&tags));
    assert_eq!(named(found), [section(None, &["a"]), section(Some("Pro"), &["r"])]);
}

/// ungrouped, keeps the order they were opened in
#[test]
fn an_ungrouped_bar_keeps_the_order_of_opening() {
    let sections = sections();
    let grouping = Grouping { sections: Some(&sections), by_tag: true, grouped: false };
    let found = tab_sections(&words(&["a", "b"]), &tagged(), grouping, |_| None);
    assert_eq!(found.into_iter().map(|section| section.ids).collect::<Vec<_>>(), [words(&["a", "b"])]);
}

fn row(tabs: &[(&str, f64, Option<f64>)]) -> Vec<Fitting> {
    tabs.iter().map(|(id, need, visited)| Fitting { id: (*id).into(), need: *need, visited: *visited }).collect()
}

fn fit(tabs: &[(&str, f64, Option<f64>)], shown: &str, room: f64) -> Vec<String> {
    fitting_tabs(&row(tabs), Some(shown), room, 40.0)
}

/// keeps the tab shown and the first ones when they do not all fit
#[test]
fn keeps_the_tab_shown_and_the_first_ones() {
    let four = ["a", "b", "c", "d"].map(|id| (id, 100.0, None));
    assert_eq!(fit(&four, "d", 400.0), words(&["a", "b", "c", "d"]));
    assert_eq!(fit(&four, "d", 300.0), words(&["a", "d"]));
    assert_eq!(fit(&four, "d", 50.0), words(&["d"]));
}

/// leaves no tab out before a smaller one
#[test]
fn leaves_no_tab_out_before_a_smaller_one() {
    assert_eq!(fit(&[("a", 100.0, None), ("b", 200.0, None), ("c", 50.0, None)], "a", 250.0), words(&["a"]));
}

/// those shown last come before the first ones
#[test]
fn those_shown_last_come_before_the_first_ones() {
    let four = [("a", 100.0, Some(1.0)), ("b", 100.0, Some(9.0)), ("c", 100.0, Some(5.0)), ("d", 100.0, Some(2.0))];
    assert_eq!(fit(&four, "d", 340.0), words(&["b", "c", "d"]));
}
