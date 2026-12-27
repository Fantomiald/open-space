//! The saved prompts offered after "/": first in the list, written whole in the box, and never sent by themselves.

use super::*;

const THREE_LINES: &str = "Read it again:\n- the names\n- the tests";

impl Desk {
    fn saves(&mut self, prompts: &[(&str, &str, &str)]) {
        let prompts: Vec<Value> = prompts.iter().map(|(id, name, text)| json!({ "id": id, "name": name, "text": text })).collect();
        self.hears(&json!({ "t": "preferences", "preferences": { "snippets": prompts } }));
        self.sent();
    }
}

/// A box with a command of Claude Code, and three prompts kept: one is a terminal command, one has no name.
fn desk() -> Desk {
    let mut desk = Desk::two();
    desk.hears(&json!({ "t": "commands", "commands": [{ "name": "revert", "description": "Takes it back" }] }));
    desk.saves(&[("aaaa", "Review twice", THREE_LINES), ("bbbb", "tests", "!npm test"), ("cccc", "", "nameless"), ("dddd", "empty", "")]);
    desk
}

#[test]
fn a_prompt_is_first_and_goes_whole_in_the_box_without_being_sent() {
    let mut desk = desk();
    desk.types("/rev");
    let offered = desk.offered();
    assert_eq!((offered[0].as_str(), offered.last().map(String::as_str)), ("Review twice Read it again:", Some("/revert Takes it back")));
    desk.key(Key::Enter);
    assert_eq!(desk.text("a"), THREE_LINES);
    assert_eq!(desk.sent(), Vec::<Value>::new());
    // the caret is after it, and the user sends it
    desk.types("!");
    desk.key(Key::Enter);
    assert_eq!(desk.sent(), message("a", &format!("{THREE_LINES}!")));
}

#[test]
fn a_terminal_command_is_offered_only_where_it_runs() {
    let mut desk = desk();
    desk.types("/");
    assert_eq!(desk.offered()[..2], ["Review twice Read it again:", "tests !npm test"]);
    desk.types("tests");
    desk.key(Key::Tab);
    assert_eq!((desk.text("a"), desk.sent()), ("!npm test", vec![]));
    desk.window.rt.state.message_box.replace("a", "");
    desk.types("then /");
    assert_eq!(desk.offered()[0], "Review twice Read it again:");
    assert!(!desk.offered().iter().any(|line| line.starts_with("tests")), "{:?}", desk.offered());
}

#[test]
fn a_prompt_takes_the_space_after_what_was_typed_and_a_click_takes_it() {
    let mut desk = desk();
    desk.types("so  now");
    for _ in 0..4 {
        desk.key(Key::Left);
    }
    desk.types("/rev");
    desk.click("offer-a-0");
    assert_eq!(desk.text("a"), format!("so {THREE_LINES}now"));
    assert_eq!(desk.sent(), Vec::<Value>::new());
}

#[test]
fn eight_lines_at_most_with_the_prompts() {
    let mut desk = desk();
    let commands: Vec<Value> = (0..9).map(|at| json!({ "name": format!("do{at}") })).collect();
    desk.hears(&json!({ "t": "commands", "commands": commands }));
    let prompts: Vec<(String, String)> = (0..6).map(|at| (format!("id0{at}"), format!("Do {at}"))).collect();
    desk.saves(&prompts.iter().map(|(id, name)| (id.as_str(), name.as_str(), "Go")).collect::<Vec<_>>());
    desk.types("/do");
    let offered = desk.offered();
    assert_eq!((offered.len(), offered[4].as_str()), (8, "Do 4 Go"));
    assert!(offered[5].starts_with("/do"), "{offered:?}");
}

#[test]
fn a_new_session_is_offered_the_prompts_but_no_terminal_command() {
    let mut desk = desk();
    desk.window.rt.update(|app, tx| app.act(tx, |desk| desk.open_new_session(Some(snowkite_core::state::desk::NewSessionDraft::default()))));
    desk.window.frame();
    desk.window.frame();
    desk.types("/");
    assert_eq!(desk.offered()[0], "Review twice Read it again:");
    assert!(!desk.offered().iter().any(|line| line.starts_with("tests")), "{:?}", desk.offered());
    desk.key(Key::Enter);
    assert_eq!(crate::screens::new_session::field(&desk.window.rt.state).text, THREE_LINES);
    assert!(!sends(&desk));
}

/// Whether anything was sent or started since the last call.
fn sends(desk: &Desk) -> bool {
    desk.sent().iter().any(|said| ["send", "create", "shell"].iter().any(|kind| said["t"] == *kind))
}

/// Picks the prompt in the search palette, with the keyboard.
fn finds(desk: &mut Desk) {
    desk.window.rt.update(|app, tx| app.act(tx, |desk| desk.open_palette(Some("review twice"))));
    desk.window.frame();
    desk.key(Key::Enter);
    desk.window.frame();
}

#[test]
fn from_the_palette_a_prompt_goes_after_what_was_typed_and_the_box_has_the_keyboard() {
    let mut desk = desk();
    desk.types("First this.");
    desk.window.rt.update(|app, tx| app.act(tx, |desk| desk.open_recap(true)));
    desk.window.frame();
    finds(&mut desk);
    desk.types(" Thanks");
    assert_eq!(desk.text("a"), format!("First this.\n\n{THREE_LINES} Thanks"));
    assert!(!sends(&desk));
}

#[test]
fn from_the_palette_with_no_session_a_prompt_goes_in_a_new_one() {
    let mut desk = desk();
    desk.window.rt.update(|app, tx| app.act(tx, |desk| desk.select(None)));
    desk.window.frame();
    finds(&mut desk);
    desk.types(" Thanks");
    assert_eq!(crate::screens::new_session::field(&desk.window.rt.state).text, format!("{THREE_LINES} Thanks"));
    assert!(!sends(&desk));
}

#[test]
fn a_prompt_written_while_the_server_is_away_stays_in_the_box() {
    let mut desk = desk();
    desk.gone();
    finds(&mut desk);
    assert_eq!(desk.text("a"), THREE_LINES);
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(&json!({ "t": "hello", "sessions": [session("a", &json!({}))] }));
    assert_eq!(desk.text("a"), THREE_LINES);
    assert!(!sends(&desk), "nor sent once it is back");
}
