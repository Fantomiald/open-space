//! src/state/list-groups.test.ts, and the time it takes on a full desk.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::{read, with};
use crate::protocol::{ListSections, SavedTag, Session};
use crate::state::list::list_groups::*;
use crate::state::list::queue::Seen;
use crate::state::list::status::{RunReason, Status};

/// A session of one turn in the same folder as the others, never changed.
fn session(id: &str, more: Value) -> Session {
    let base = json!({ "id": id, "name": id, "cwd": "/code/app", "state": "wait", "turns": 1, "createdAt": 0, "stateSince": 0, "lastSeq": 1 });
    read(with(base, more))
}

fn keys<'a>(groups: &[ListGroup<'a>]) -> Vec<(String, Vec<&'a str>)> {
    groups.iter().map(|group| (group.key.clone(), group.sessions.iter().map(|each| each.id.as_str()).collect())).collect()
}

fn group<'a>(key: &str, ids: &[&'a str]) -> (String, Vec<&'a str>) {
    (key.to_owned(), ids.to_vec())
}

fn seen(ids: &[&str]) -> Seen {
    ids.iter().map(|&id| (id.to_owned(), 1)).collect()
}

fn team(member: &str) -> Value {
    json!({ "team": { "runId": "abcdefgh12", "teamId": "team1234", "name": "Ship", "member": member } })
}

fn asks() -> Value {
    json!({ "state": "perm", "permissions": [{ "requestId": "r1", "who": "m1", "tool": "AskUserQuestion", "detail": "", "canAlways": false }] })
}

fn sections(value: Value) -> ListSections {
    read(value)
}

fn three() -> Vec<Session> {
    vec![session("a", json!({ "tags": ["shop"] })), session("b", json!({ "tags": ["shop"], "stateSince": 5 })), session("c", json!({ "tags": ["blog"] }))]
}

fn read_ones() -> Seen {
    seen(&["b", "c", "d"])
}

fn in_sections<'a>(sections: &'a ListSections) -> ListOptions<'a> {
    ListOptions { sections: Some(sections), ..ListOptions::default() }
}

/// puts the sessions in no section first, then every section in its order, even empty
#[test]
fn puts_the_sessions_in_no_section_first_then_every_section() {
    let all = three();
    let sections = sections(
        json!({ "sections": [{ "id": "one", "name": "One" }, { "id": "two", "name": "Two" }, { "id": "none", "name": "None" }], "placed": { "b": "two", "c": "one", "a": "gone" } }),
    );
    let groups = list_groups(&all, &read_ones(), &in_sections(&sections));
    assert_eq!(keys(&groups), [group("section:", &["a"]), group("section:one", &["c"]), group("section:two", &["b"]), group("section:none", &[])]);
    assert_eq!((groups[1].kind, groups[1].section, groups[1].label), (GroupKind::Section, Some("one"), Some("One")));
    assert_eq!(keys(&list_groups(&all[1..2], &read_ones(), &ListOptions::default())), [group("section:", &["b"])]);
}

/// orders each: questions, finished to read, errors, at work, then the others, the latest first
#[test]
fn orders_each_by_what_waits_then_who_works_then_the_latest() {
    let all = [
        session("idle", json!({ "stateSince": 9 })),
        session("older", json!({ "stateSince": 2 })),
        session("work", json!({ "state": "work" })),
        session("error", json!({ "state": "error" })),
        session("done", json!({ "stateSince": 1 })),
        session("fresh", json!({ "stateSince": 7 })),
        session("ask", asks()),
    ];
    let groups = list_groups(&all, &seen(&["idle", "older"]), &ListOptions::default());
    assert_eq!(keys(&groups), [group("section:", &["ask", "fresh", "done", "error", "work", "idle", "older"])]);
    assert_eq!((groups[0].waiting, groups[0].need), (4, Some(Need::Ask)));
}

/// says the most urgent need: a question, else an error, else something finished, else nothing
#[test]
fn says_the_most_urgent_need() {
    let [unseen, read_one, broken] = [session("a", json!({})), session("b", json!({ "stateSince": 5 })), session("e", json!({ "state": "error" }))];
    let need = |all: &[Session]| list_groups(all, &seen(&["b"]), &ListOptions::default())[0].need;
    assert_eq!(need(&[unseen.clone(), broken]), Some(Need::Error));
    assert_eq!(need(&[unseen, read_one.clone()]), Some(Need::Finished));
    assert_eq!(need(&[read_one]), None);
}

/// keeps the pinned ones at the top of their section
#[test]
fn keeps_the_pinned_ones_at_the_top_of_their_section() {
    let sections = sections(json!({ "sections": [{ "id": "one", "name": "One" }], "placed": { "b": "one", "a": "one" }, "pinned": ["b"] }));
    let all = three();
    assert_eq!(keys(&list_groups(&all, &read_ones(), &in_sections(&sections))), [group("section:", &["c"]), group("section:one", &["b", "a"])]);
}

/// leaves the resting ones out of their section
#[test]
fn leaves_the_resting_ones_out_of_their_section() {
    let sections = sections(json!({ "sections": [{ "id": "one", "name": "One" }], "placed": { "d": "one" } }));
    let resting = [session("d", json!({ "resting": true }))];
    assert_eq!(keys(&list_groups(&resting, &read_ones(), &in_sections(&sections))), [group("section:one", &[])]);
    let awake = [session("d", json!({}))];
    assert_eq!(keys(&list_groups(&awake, &read_ones(), &in_sections(&sections))), [group("section:one", &["d"])], "back in it once awake");
}

/// files by tag when asked, wherever it was put
#[test]
fn files_by_tag_when_asked_wherever_it_was_put() {
    let sections = sections(json!({ "sections": [{ "id": "blog", "name": "Blog" }, { "id": "shop", "name": "Shop" }], "placed": { "a": "blog" } }));
    let all = three();
    let by_tag = ListOptions { by_tag: true, ..in_sections(&sections) };
    assert_eq!(keys(&list_groups(&all, &read_ones(), &by_tag)), [group("section:blog", &["c"]), group("section:shop", &["a", "b"])]);
    assert_eq!(
        keys(&list_groups(&all, &read_ones(), &in_sections(&sections))),
        [group("section:", &["b", "c"]), group("section:blog", &["a"]), group("section:shop", &[])],
        "by hand only"
    );
}

/// keeps the session just opened where it was
#[test]
fn keeps_the_session_just_opened_where_it_was() {
    let all = [session("a", json!({ "tags": ["shop"] })), session("w", json!({ "state": "work" }))];
    let rank = list_rank(&all[0], &Seen::new(), None);
    assert_eq!(keys(&list_groups(&all, &seen(&["a"]), &ListOptions::default())), [group("section:", &["w", "a"])]);
    let kept = ListOptions { kept: &[Kept { id: "a", rank }], ..ListOptions::default() };
    assert_eq!(keys(&list_groups(&all, &seen(&["a"]), &kept)), [group("section:", &["a", "w"])]);
}

/// sorts inside each section by tag, name or creation, the pinned ones still on top
#[test]
fn sorts_inside_each_section_by_tag_name_or_creation() {
    let all = [
        session("a", json!({ "name": "Zoo", "tags": ["shop", "web"], "stateSince": 1, "createdAt": 9 })),
        session("b", json!({ "name": "écran", "stateSince": 3, "createdAt": 2 })),
        session("c", json!({ "name": "Page 10", "tags": ["Shop", "api"], "stateSince": 2, "createdAt": 5 })),
        session("d", json!({ "name": "Page 2", "tags": ["web"], "stateSince": 4, "createdAt": 1 })),
    ];
    let order = |sort: ListSort, pinned: &[&str]| {
        let sections = sections(json!({ "sections": [{ "id": "s", "name": "Shop" }], "placed": { "a": "s", "b": "s", "c": "s", "d": "s" }, "pinned": pinned }));
        let groups = list_groups(&all, &seen(&["a", "b", "c", "d"]), &ListOptions { sort, ..in_sections(&sections) });
        keys(&groups)[0].1.concat()
    };
    assert_eq!([ListSort::Tag, ListSort::Name, ListSort::Created].map(|sort| order(sort, &[])), ["cdab", "bdca", "acbd"]);
    assert_eq!(order(ListSort::Name, &["a"]), "abdc");
}

/// sorts a section its own way, the others like the list
#[test]
fn sorts_a_section_its_own_way_and_the_others_like_the_list() {
    let all = ["a", "b", "c", "d", "e"].map(|id| session(id, json!({ "name": id, "createdAt": id.as_bytes()[0] })));
    let sections = sections(json!({ "sections": [{ "id": "one", "name": "One" }, { "id": "two", "name": "Two" }], "placed": { "a": "one", "b": "one", "c": "two", "d": "two" } }));
    let own = HashMap::from([("one".to_owned(), ListSort::Name)]);
    let options = ListOptions { sort: ListSort::Created, section_sorts: Some(&own), ..in_sections(&sections) };
    let expected = [group("section:", &["e"]), group("section:one", &["a", "b"]), group("section:two", &["d", "c"])];
    assert_eq!(keys(&list_groups(&all, &seen(&["a", "b", "c", "d", "e"]), &options)), expected);
}

/// sorts by tag in the order of the saved tags, then the other tags by name, then no tag
#[test]
fn sorts_by_tag_in_the_order_of_the_saved_tags() {
    let all = [
        session("a", json!({ "tags": ["Web"] })),
        session("b", json!({})),
        session("c", json!({ "tags": ["zed"] })),
        session("d", json!({ "tags": ["global", "Web"] })),
        session("e", json!({ "tags": ["api"] })),
    ];
    let saved: Vec<SavedTag> = read(json!([{ "name": "Global", "hint": "" }, { "name": "Web", "hint": "" }]));
    let options = ListOptions { sort: ListSort::Tag, saved_tags: &saved, ..ListOptions::default() };
    assert_eq!(keys(&list_groups(&all, &seen(&["a", "b", "c", "d", "e"]), &options)), [group("section:", &["d", "a", "e", "c", "b"])]);
}

/// sorts a pipeline run by its own name and tags
#[test]
fn sorts_a_pipeline_run_by_its_own_name_and_tags() {
    let member = with(team("m1"), json!({ "name": "Aaa", "tags": ["aaa"] }));
    let all = [session("m1", member), session("z", json!({ "name": "Middle", "tags": ["middle"] }))];
    let faces = HashMap::from([("abcdefgh12".to_owned(), RunFace { name: "Zeta".into(), tags: vec!["zeta".into()] })]);
    for sort in [ListSort::Name, ListSort::Tag] {
        let options = ListOptions { sort, faces: Some(&faces), ..ListOptions::default() };
        assert_eq!(keys(&list_groups(&all, &seen(&["m1", "z"]), &options)), [group("section:", &["z", "m1"])]);
    }
}

/// puts the runs of triggers last, apart
#[test]
fn puts_the_runs_of_triggers_last_apart() {
    let all = [session("t", json!({ "trigger": { "id": "x", "name": "Daily" } })), session("b", json!({}))];
    let groups = list_groups(&all, &seen(&["b", "t"]), &ListOptions::default());
    assert_eq!(keys(&groups), [group("section:", &["b"]), group("automata", &["t"])]);
    assert_eq!(groups[1].kind, GroupKind::Automata);
}

/// keeps a pipeline run in its section whoever fronts it
#[test]
fn keeps_a_pipeline_run_in_its_section_whoever_fronts_it() {
    let lead = session("lead1", with(team("lead"), json!({ "stateSince": 9 })));
    let sections = sections(json!({ "sections": [{ "id": "one", "name": "One" }], "placed": { "run:abcdefgh12": "one" } }));
    let read_all = seen(&["lead1", "m1"]);
    let quiet = [lead.clone(), session("m1", team("m1"))];
    assert_eq!(keys(&list_groups(&quiet, &read_all, &in_sections(&sections))), [group("section:one", &["lead1"])]);
    let asking = [lead, session("m1", with(team("m1"), asks()))];
    assert_eq!(keys(&list_groups(&asking, &read_all, &in_sections(&sections))), [group("section:one", &["m1"])]);
}

/// places a pipeline run by its own status, not by the agent that just finished
#[test]
fn places_a_pipeline_run_by_its_own_status() {
    let all = [session("m1", team("m1")), session("i", json!({ "stateSince": 5 }))];
    let list = |status: Option<Status>| {
        let runs = HashMap::from([("abcdefgh12".to_owned(), status)]);
        let groups = list_groups(&all, &seen(&["i"]), &ListOptions { runs: Some(&runs), ..ListOptions::default() });
        (groups[0].need, groups[0].sessions[0].id.clone())
    };
    let statuses = [Some(Status::Working), Some(Status::Paused), Some(Status::Question), Some(Status::Finished), None];
    assert_eq!(statuses.map(|status| list(status).0), [None, None, Some(Need::Ask), Some(Need::Finished), None]);
    assert_eq!([list(Some(Status::Working)).1, list(None).1], ["m1", "i"]);
}

/// A big desk: 2,300 sessions, some in pipelines, tagged, in sections, sorted each of the four ways. The 5 ms are
/// those of an optimised build (`cargo test --release`); unoptimised, the bound only catches a cost that grows as the
/// square of the desk.
#[test]
fn groups_and_sorts_2300_sessions_in_under_5_ms() {
    let all: Vec<Session> = (0..2300)
        .map(|i| {
            let state = ["wait", "work", "perm", "error", "closed"][i % 5];
            let mut more = json!({ "state": state, "name": format!("Session {i}"), "title": format!("Tâche numéro {}", 2300 - i), "tags": [format!("Étiquette {}", i % 7)], "stateSince": i % 97, "createdAt": i });
            if i % 11 == 0 {
                more = with(more, json!({ "team": { "runId": format!("run{}", i % 40), "teamId": "t", "name": "Flow", "member": "m1" } }));
            }
            session(&format!("s{i}"), more)
        })
        .collect();
    let names: Vec<Value> = (0..5).map(|n| json!({ "id": format!("section{n}"), "name": format!("étiquette {n}") })).collect();
    let sections = sections(json!({ "sections": names, "placed": {}, "pinned": ["s3", "s40"] }));
    let saved: Vec<SavedTag> = read(json!([{ "name": "Étiquette 2", "hint": "" }]));
    let read_half: Seen = (0..2300).step_by(2).map(|i| (format!("s{i}"), 1)).collect();
    for sort in [ListSort::State, ListSort::Tag, ListSort::Name, ListSort::Created] {
        let options = ListOptions { sections: Some(&sections), by_tag: true, sort, saved_tags: &saved, ..ListOptions::default() };
        // the best of several: another program may take the processor during one
        let best = (0..15)
            .map(|_| {
                let start = std::time::Instant::now();
                let groups = list_groups(&all, &read_half, &options);
                let taken = start.elapsed();
                assert!(groups.len() >= 6);
                taken
            })
            .min()
            .unwrap();
        let bound = if cfg!(debug_assertions) { 250 } else { 5 };
        println!("{sort:?}: {best:?}");
        assert!(best < std::time::Duration::from_millis(bound), "{sort:?}: {best:?}");
    }
}

/// counts a pipeline run once, without the ended runs nor the triggers
#[test]
fn counts_a_pipeline_run_once_without_the_ended_runs_nor_the_triggers() {
    let agents = ["lead", "m1", "m2"].map(|member| session(member, team(member)));
    let others = [session("u", json!({ "lastSeq": 2 })), session("r", json!({})), session("t", json!({ "trigger": { "id": "t1", "name": "Night" } }))];
    let all: Vec<&Session> = others.iter().chain(&agents).collect();
    let run = json!({ "id": "abcdefgh12", "teamId": "team1234", "teamName": "Ship", "at": 0, "task": "", "leadSessionId": "lead", "members": [], "feed": [] });
    let count = |run: Value| listed_count(all.iter().copied(), &[read(run)], &seen(&["r"]), None, |_| RunReason::Working);
    assert_eq!(count(run.clone()), 3);
    assert_eq!(count(with(run, json!({ "ended": true }))), 2);
}
