use super::*;

const CUT: Mods = Mods { shift: true, ..Mods::CMD };

fn at_work(more: Value) -> Desk {
    let mut work = json!({ "state": "work" });
    work.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
    Desk::new(&[session("a", &work)])
}

fn sent_when(text: &str, when: &str) -> Vec<Value> {
    vec![json!({ "t": "send", "sessionId": "a", "text": text, "when": when })]
}

#[test]
fn enter_sends_without_cutting_and_the_other_button_cuts() {
    let mut desk = at_work(json!({ "steers": true }));
    assert!(desk.window.rt.find("box-choices").is_none(), "nothing to send");
    desk.types("two");
    assert!(desk.tree().contains(t().composer.composer.send_along));
    desk.key(Key::Enter);
    assert_eq!((desk.sent(), desk.text("a")), (sent_when("two", "steer"), ""));
    desk.hears(&json!({ "t": "session", "session": session("a", &json!({ "state": "work", "steers": true, "queued": [{ "id": "q", "text": "two", "steering": true }] })) }));
    desk.types("three");
    desk.click("cut-a");
    assert_eq!(desk.sent(), sent_when("three", "cut"));
}

#[test]
fn the_keys_cut_too() {
    let mut desk = at_work(json!({ "steers": true }));
    desk.types("two");
    desk.window.rt.key(KeyEvent { key: Key::Enter, mods: CUT });
    desk.window.frame();
    assert_eq!(desk.sent(), sent_when("two", "cut"));
}

#[test]
fn an_agent_that_cannot_read_on_the_way_says_it_queues() {
    let mut desk = at_work(json!({}));
    desk.types("two");
    let tree = desk.tree();
    assert!(tree.contains(&format!("\"{}\"", t().composer.composer.queue)) && !tree.contains(t().composer.composer.send_along));
}

#[test]
fn a_session_at_rest_has_one_way_to_send() {
    let mut desk = Desk::two();
    desk.types("one");
    assert!(desk.window.rt.find("box-choices").is_none());
    desk.key(Key::Enter);
    assert_eq!(desk.sent(), message("a", "one"));
}

#[test]
fn up_brings_back_what_was_sent() {
    let mut desk = Desk::two();
    desk.hears(&json!({ "t": "log", "sessionId": "a", "events": [] }));
    desk.hears(&said_by_the_user("a", 1, "one"));
    desk.hears(&said_by_the_user("a", 2, "two"));
    let mut seen = vec![];
    for key in [Key::Up, Key::Up, Key::Up, Key::Down, Key::Down] {
        desk.key(key);
        seen.push(desk.text("a").to_owned());
    }
    assert_eq!(seen, ["two", "one", "one", "two", ""]);
    desk.types("mine");
    desk.key(Key::Up);
    assert_eq!(desk.text("a"), "mine", "what is typed is never replaced");
}
