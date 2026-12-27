use serde::Serialize;
use serde_json::{Value, json};

use super::*;
use crate::base::json::{as_array, as_string, parse, stringify_pretty};
use crate::mcp::server::fake;

#[derive(Serialize)]
struct Item {
    id: String,
    name: String,
    cwd: String,
    enabled: bool,
    state: String,
}

impl Listed for Item {
    fn id(&self) -> &str {
        &self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn cwd(&self) -> &str {
        &self.cwd
    }
    fn field(&self, filter: Filter) -> Value {
        match filter {
            Filter::State => json!(self.state),
            Filter::Enabled => json!(self.enabled),
        }
    }
}

fn item(id: &str, name: &str, cwd: &str, enabled: bool, state: &str) -> Item {
    Item { id: id.into(), name: name.into(), cwd: cwd.into(), enabled, state: state.into() }
}

fn items() -> Vec<Item> {
    vec![item("a1", "Nightly tests", "/work/app", true, "wait"), item("b2", "Deploy", "/work/app/web", false, "work"), item("c3", "Nightly report", "/work/apple", true, "work")]
}

/// What an answer holds: its rows, its note, whether it failed, and whether the rows are indented.
#[derive(Debug, PartialEq)]
struct Read {
    ids: Vec<String>,
    note: Option<String>,
    error: Option<String>,
    indented: bool,
    whole: bool,
    blocks: usize,
}

fn read_over(items: &[Item], args: Value, external: bool, filter: Option<Filter>) -> Read {
    let list = Listing { tool: "list_things", left_out: "the rest", filter, short: &|item: &Item| json!({ "id": item.id }), whole: &|item: &Item| json!(item) };
    let answer = list_answer(items, args.as_object().unwrap(), external, &list);
    let texts: Vec<String> = as_array(&answer["content"]).iter().map(|block| as_string(&block["text"], "?").to_owned()).collect();
    if answer["isError"] == true {
        return Read { ids: Vec::new(), note: None, error: Some(texts[0].clone()), indented: false, whole: false, blocks: texts.len() };
    }
    let rows = parse(&texts[0]).unwrap();
    Read {
        ids: as_array(&rows).iter().map(|row| as_string(&row["id"], "?").to_owned()).collect(),
        note: texts.get(1).cloned(),
        error: None,
        indented: texts[0].contains('\n'),
        whole: texts[0].contains("cwd"),
        blocks: texts.len(),
    }
}

fn read(args: Value) -> Read {
    read_over(&items(), args, false, Some(Filter::Enabled))
}

/// gives a short row each, not indented, and says what is left out and how to get it
#[test]
fn gives_a_short_row_each_and_says_what_is_left_out() {
    let note = "3 of 3 shown. Left out: the rest. ids: [\"<id or name>\"] gives those whole; name, cwd or enabled filter.";
    assert_eq!(read(json!({})), Read { ids: vec!["a1".into(), "b2".into(), "c3".into()], note: Some(note.into()), error: None, indented: false, whole: false, blocks: 2 });
    assert!(read_over(&items(), json!({}), false, None).note.unwrap().ends_with("; name or cwd filter."));
}

/// gives whole the ones asked by id or by name in any case, with no note
#[test]
fn gives_whole_the_ones_asked_by_id_or_name() {
    assert_eq!(read(json!({ "ids": ["b2"] })), Read { ids: vec!["b2".into()], note: None, error: None, indented: false, whole: true, blocks: 1 });
    assert_eq!(read(json!({ "ids": ["NIGHTLY TESTS"] })).ids, ["a1"]);
    assert_eq!(read(json!({ "ids": ["c3", "Deploy"] })).ids, ["b2", "c3"]);
}

/// names the ids it does not know, and fails when it knows none
#[test]
fn names_the_ids_it_does_not_know() {
    let some = read(json!({ "ids": ["b2", "nope"] }));
    assert_eq!((some.ids, some.note.unwrap(), some.whole), (vec!["b2".to_owned()], "Not found: nope.".to_owned(), true));
    assert_eq!(read(json!({ "ids": ["nope", "gone"] })).error.unwrap(), "Not found: nope, gone. Call list_things without ids to see them all.");
    // part of a name is not a name
    assert!(read(json!({ "ids": ["Nightly"] })).error.is_some());
}

/// filters by part of the name, by folder and below, and by its own filter, alone and together
#[test]
fn filters_by_name_folder_and_its_own_field() {
    assert_eq!(read(json!({ "name": "NIGHT" })).ids, ["a1", "c3"]);
    assert_eq!(read(json!({ "cwd": "/work/app" })).ids, ["a1", "b2"]);
    assert_eq!(read(json!({ "enabled": false })).ids, ["b2"]);
    assert_eq!(read(json!({ "enabled": "false" })).ids, ["b2"]);
    assert_eq!(read_over(&items(), json!({ "state": "work" }), false, Some(Filter::State)).ids, ["b2", "c3"]);
    assert_eq!(read(json!({ "name": "night", "cwd": "/work/app", "enabled": true })).ids, ["a1"]);
    assert!(read(json!({ "name": "night", "cwd": "/work/app" })).note.unwrap().starts_with("1 of 3 shown."));
    let none = read(json!({ "name": "zzz" }));
    assert_eq!(none.ids, Vec::<String>::new());
    assert!(none.note.unwrap().starts_with("0 of 3 shown."));
}

// a small model took full: true to read one item and got the whole list with it
/// keeps a session on short rows whatever full says: whole ones are asked by ids
#[test]
fn keeps_a_session_on_short_rows_whatever_full_says() {
    assert_eq!(read(json!({ "full": true })), read(json!({})));
    assert_eq!(read(json!({ "full": true, "name": "deploy" })), read(json!({ "name": "deploy" })));
}

/// matches a folder through a symlink, on the side asked and on the side saved
#[cfg(unix)]
#[test]
fn matches_a_folder_through_a_symlink() {
    let tree = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(tree.path()).unwrap();
    let real = root.join("app");
    let link = root.join("link");
    std::fs::create_dir_all(real.join("web")).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let text = |path: &std::path::Path| path.to_str().unwrap().to_owned();
    let ids = |saved: &std::path::Path, asked: &std::path::Path| read_over(&[item("a1", "Nightly", &text(saved), true, "wait")], json!({ "cwd": text(asked) }), false, None).ids;
    assert_eq!(ids(&real.join("web"), &link), ["a1"]);
    assert_eq!(ids(&link.join("web"), &real), ["a1"]);
    // a folder since deleted is still found by its own path
    assert_eq!(ids(&root.join("gone"), &root.join("gone")), ["a1"]);
    assert_eq!(ids(&real, &root.join("other")), Vec::<String>::new());
}

/// keeps the external program on whole indented rows, one block, unless full is false
#[test]
fn keeps_the_external_program_on_whole_indented_rows() {
    let items = items();
    let list =
        Listing { tool: "list_things", left_out: "the rest", filter: Some(Filter::Enabled), short: &|item: &Item| json!({ "id": item.id }), whole: &|item: &Item| json!(item) };
    assert_eq!(list_answer(&items, &Json::new(), true, &list), json!({ "content": [{ "type": "text", "text": stringify_pretty(&items) }] }));
    assert_eq!(read_over(&items, json!({ "full": false }), true, Some(Filter::Enabled)), read(json!({})));
    assert!(read_over(&items, json!({ "ids": ["a1"] }), true, Some(Filter::Enabled)).indented);
}

/// keeps in a trigger's row what tells it apart
#[test]
fn keeps_in_a_triggers_row_what_tells_it_apart() {
    let trigger = fake::trigger(json!({ "id": "t1", "name": "Push", "kind": "cron", "cron": "0 8 * * *", "prompt": "Go", "token": "secret" }));
    assert_eq!(short_trigger(&trigger, false), json!({ "id": "t1", "name": "Push", "enabled": true, "kind": "cron", "cron": "0 8 * * *" }));
    let mut hook = fake::trigger(json!({ "id": "t1", "name": "Push", "kind": "webhook", "mayStart": ["t2"] }));
    assert_eq!(short_trigger(&hook, true), json!({ "id": "t1", "name": "Push", "enabled": true, "kind": "webhook", "atOnce": 3, "mayStart": ["t2"], "needsApproval": true }));
    hook.input.at_once = Some(shared::types::Num(8.0));
    assert_eq!(short_trigger(&hook, false)["atOnce"], 8);
}

/// keeps in a pipeline's row its name and note
#[test]
fn keeps_in_a_pipelines_row_its_name_and_note() {
    let mut team = fake::team(json!({ "id": "p1", "name": "Release" }));
    assert_eq!(short_pipeline(&team, false), json!({ "id": "p1", "name": "Release" }));
    team.input.note = "back, QA".into();
    assert_eq!(short_pipeline(&team, true), json!({ "id": "p1", "name": "Release", "note": "back, QA", "needsApproval": true }));
}

/// keeps in a session's row its address, state, folder and the kinds it waits for
#[test]
fn keeps_in_a_sessions_row_its_address_state_folder_and_waits() {
    let session = fake::session(json!({ "id": "s1", "name": "Hugo", "state": "wait", "cwd": "/w" }));
    assert_eq!(short_session(&session, None, &[]), json!({ "id": "s1", "name": "Hugo", "state": "wait", "cwd": "/w" }));
    let waits = ["permission", "question", "permission"];
    assert_eq!(
        short_session(&session, Some("Hugo 2"), &waits),
        json!({ "id": "s1", "name": "Hugo", "address": "Hugo 2", "state": "wait", "cwd": "/w", "waitsFor": ["permission", "question"] })
    );
}

/// names a session as the list on screen does: its title, but the role of a pipeline's agent
#[test]
fn names_a_session_as_the_screen_does() {
    let titled = fake::session(json!({ "id": "s1", "name": "Session 10", "title": "Checkout bug", "state": "wait", "cwd": "/w" }));
    let row = json!({ "id": "s1", "name": "Checkout bug", "state": "wait", "cwd": "/w" });
    assert_eq!(short_session(&titled, Some("Checkout bug"), &[]), row);
    let mut reached = row.clone();
    reached["address"] = json!("Session 10");
    assert_eq!(short_session(&titled, None, &[]), reached, "SendMessage still reaches it by its first name");
    let team = json!({ "runId": "r1", "teamId": "t1", "name": "Ticket", "member": "m1" });
    let agent = fake::session(json!({ "id": "s2", "name": "Dev", "title": "Checkout bug", "state": "wait", "cwd": "/w", "team": team }));
    let row = json!({ "id": "s2", "name": "Dev", "address": "Checkout bug", "state": "wait", "cwd": "/w" });
    assert_eq!(short_session(&agent, Some("Checkout bug"), &[]), row);
}

/// says the new order of the agents when those who stay changed places, and only then
#[test]
fn says_the_new_order_of_the_agents() {
    let [scout, dev, qa] = ["Scout", "Dev", "QA"].map(|name| json!({ "name": name }));
    let was = json!({ "members": [scout, dev, qa] });
    let changed = |members: Value| changed_pipeline(&was, &json!({ "members": members }));
    assert_eq!(changed(json!([qa, dev, scout])), json!({ "members": { "added": [], "removed": [], "changed": {}, "order": ["QA", "Dev", "Scout"] } }));
    assert_eq!(changed(json!([scout, qa])), json!({ "members": { "added": [], "removed": ["Dev"], "changed": {} } }));
    assert_eq!(changed(json!([{ "name": "Lea" }, scout, dev, qa])), json!({ "members": { "added": ["Lea"], "removed": [], "changed": {} } }));
    assert_eq!(changed(json!([scout, dev, qa])), json!({}));
    let renamed = changed(json!([scout, { "name": "Dev", "model": "opus" }, qa]));
    assert_eq!(renamed, json!({ "members": { "added": [], "removed": [], "changed": { "Dev": ["model"] } } }));
}

/// says a changed value whole up to 200 characters of JSON, by its length beyond
#[test]
fn says_a_long_changed_value_by_its_length() {
    let was = json!({ "note": "", "cwd": "/w", "members": [] });
    let with = |note: String| {
        let mut now = was.clone();
        now["note"] = json!(note);
        changed_pipeline(&was, &now)
    };
    assert_eq!(with("x".repeat(198)), json!({ "note": "x".repeat(198) }));
    assert_eq!(with("x".repeat(3412)), json!({ "note": "(3,412 characters)" }));
    // a length counts UTF-16 units, as in JavaScript
    assert_eq!(with("\u{1F600}".repeat(150)), json!({ "note": "(300 characters)" }));
}

#[test]
fn says_what_a_save_changed_of_a_trigger() {
    let before = fake::trigger(json!({ "id": "t1", "name": "Push", "prompt": "Go" }));
    let mut after = before.clone();
    after.input.prompt = "Stop".into();
    after.input.enabled = false;
    let shown = serde_json::to_value(&after).unwrap();
    assert_eq!(changed_trigger(&before.input, &after.input, &shown, &[]), json!({ "prompt": "Stop", "enabled": false }));
    assert_eq!(changed_trigger(&before.input, &before.input, &shown, &["cwd"]), json!({ "cwd": before.input.cwd }));
}
