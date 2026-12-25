//! What "@" offers besides the sessions, and how what is named shows in the field.

use super::*;

/// Two tools, one of them signed out, and a session that has the name of a third.
fn with_tools(sessions: &[Value]) -> Desk {
    let mut desk = Desk::with(&json!({ "t": "hello", "sessions": sessions }));
    let on = |status: &str| json!({ "": { "status": status } });
    desk.hears(&json!({ "t": "tools", "state": { "connected": [], "servers": [
        { "name": "linear", "kind": "remote", "tool": "linear", "accounts": on("connected") },
        { "name": "sentry", "kind": "remote", "tool": "sentry", "accounts": on("signedOut") },
        { "name": "notes", "kind": "local", "accounts": on("connected") },
    ] } }));
    desk
}

fn both() -> Vec<Value> {
    vec![session("a", &json!({})), session("b", &json!({ "name": "Linear", "title": "Linear" }))]
}

/// The words of a line, up to the first space.
fn first_words(desk: &Desk) -> Vec<String> {
    desk.offered().iter().map(|line| line.split_whitespace().next().unwrap_or_default().to_owned()).collect()
}

#[test]
fn the_tools_are_asked_for_once_the_server_is_there_and_not_again() {
    let (outbox, up, sent) = Outbox::kept();
    let mut desk = Desk { window: Window::new(outbox), up, sent };
    let hello = json!({ "t": "hello", "sessions": [session("a", &json!({}))] });
    let asked = |desk: &Desk| desk.sent().into_iter().filter(|value| value["t"] == "tools").collect::<Vec<_>>();
    desk.hears(&hello);
    desk.window.frame();
    assert_eq!(asked(&desk), [json!({ "t": "tools", "list": true })]);
    desk.gone();
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(&hello);
    assert_eq!(asked(&desk).len(), 1, "the answer was lost with the connection");
    desk.hears(&json!({ "t": "tools", "state": { "connected": [], "servers": [] } }));
    desk.gone();
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(&hello);
    assert_eq!(asked(&desk), Vec::<Value>::new(), "known");
}

#[test]
fn an_at_offers_the_tools_after_the_first_sessions() {
    let many: Vec<Value> = ["a", "b", "c", "d", "e", "f"].iter().map(|id| session(id, &json!({}))).collect();
    let mut desk = with_tools(&many);
    desk.types("@");
    assert_eq!(first_words(&desk), ["@b", "@c", "@d", "@Linear", "@Sentry", "@notes", "@e", "@f"]);
    assert!(desk.offered()[4].contains(t().addons.tools.states.signed_out), "{:?}", desk.offered());
    assert!(desk.offered()[5].contains(t().addons.tools.own_local), "{:?}", desk.offered());
    desk.types("lin");
    assert_eq!(first_words(&desk), ["@Linear"]);
    desk.key(Key::Enter);
    assert_eq!(desk.text("a"), "@Linear ");
    desk.key(Key::Enter);
    assert_eq!(desk.sent(), message("a", "@Linear"));
}

#[test]
fn a_session_hides_the_tool_of_its_name() {
    let mut desk = with_tools(&both());
    desk.types("@");
    assert_eq!(first_words(&desk), ["@Linear", "@Sentry", "@notes"]);
    assert!(desk.offered()[0].contains('b'), "the session: {:?}", desk.offered());
    desk.types("lin");
    assert_eq!(desk.offered().len(), 1);
}

#[test]
fn a_session_of_a_machine_is_offered_no_tool() {
    let there = "ab12cd34_s";
    let mut desk = with_tools(&both());
    desk.hears(&json!({ "t": "machines", "machines": [{ "id": "ab12cd34", "name": "Studio", "state": "online" }] }));
    desk.hears(&json!({ "t": "machine", "id": "ab12cd34", "sessions": [session(there, &json!({ "machine": "ab12cd34" }))], "hello": {} }));
    desk.at(there);
    desk.types("@");
    assert_eq!(desk.offered(), Vec::<String>::new());
}

/// Where the "@" of a mark is drawn and where its logo is.
fn over(desk: &Desk, at: usize) -> [[f32; 4]; 2] {
    let logo = desk.window.rt.presented(&format!("mark-logo-a-{at}")).unwrap_or_else(|| panic!("no logo {at}")).0;
    let layer = desk.window.rt.presented("s-a/composer/scroll/message").expect("the field").0;
    [logo, layer]
}

fn logos(desk: &Desk) -> usize {
    desk.window.rt.elements().iter().filter(|one| !one.exiting && one.key.as_deref().is_some_and(|key| key.starts_with("mark-logo-"))).count()
}

#[test]
fn a_tool_and_a_file_wear_their_logo_and_a_session_its_colour_alone() {
    let mut desk = with_tools(&both());
    desk.types("@Sentry ");
    let [first, field] = over(&desk, 0);
    assert!((first[0] - field[0]).abs() < 1.5 && first[1] >= field[1] && first[1] + first[3] <= field[1] + 22.0, "{first:?} in {field:?}");
    desk.types("then @Linear and @docs/a.md");
    assert_eq!(logos(&desk), 2, "a session has none");
    let [file, _] = over(&desk, 2);
    assert!(file[0] > first[0] + 100.0, "{file:?}");
    // what is written before moves it, in the same frame
    desk.key(Key::Home);
    desk.types("so ");
    let [moved, _] = over(&desk, 0);
    assert!(moved[0] > first[0] + 10.0, "{first:?} {moved:?}");
    assert_eq!(desk.text("a"), "so @Sentry then @Linear and @docs/a.md");
}

#[test]
fn a_command_of_the_shell_marks_nothing() {
    let mut desk = with_tools(&both());
    desk.types("!echo @Sentry");
    assert_eq!(logos(&desk), 0);
}

#[test]
fn accents_and_a_composition_go_in_after_a_mark() {
    let mut desk = with_tools(&both());
    desk.types("@Sentry é ");
    desk.ime(Ime::Preedit("^".into(), Some((1, 1)), vec![]));
    desk.ime(Ime::Commit("ê".into()));
    let [before, _] = over(&desk, 0);
    desk.ime(Ime::Preedit("にほん".into(), Some((9, 9)), vec![]));
    desk.ime(Ime::Preedit("日本".into(), Some((6, 6)), vec![]));
    assert_eq!(over(&desk, 0)[0], before, "the mark stays where it is");
    desk.ime(Ime::Commit("日本".into()));
    assert_eq!(desk.text("a"), "@Sentry é ê日本");
    // and before one, while it is composed
    desk.key(Key::Home);
    desk.ime(Ime::Preedit("日本".into(), Some((6, 6)), vec![]));
    assert!(over(&desk, 0)[0][0] > before[0] + 10.0);
    desk.ime(Ime::Commit("日本 ".into()));
    assert_eq!(desk.text("a"), "日本 @Sentry é ê日本");
    desk.key(Key::Enter);
    assert_eq!(desk.sent(), message("a", "日本 @Sentry é ê日本"));
}
