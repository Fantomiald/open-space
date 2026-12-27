use rune::Key;
use serde_json::{Value, json};
use snowkite_core::net::link::News;
use snowkite_core::protocol::{self, SessionOptions};
use snowkite_core::state::desk::ToastKind;

use super::test_help::{arm_star, card_session, look_star, show_star as show_star_runtime};
use crate::testing::{Window, nowhere};

fn live(window: &mut Window, message: Value) {
    let message = protocol::parse(&message.to_string()).expect("a message");
    window.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
    window.frame();
}

fn element(window: &Window, key: &str) -> rune::ElementInfo {
    window.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting).unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn click(window: &mut Window, key: &str) {
    let [x, y, width, height] = element(window, key).rect;
    let (x, y) = (x + width / 2.0, y + height / 2.0);
    window.rt.pointer_move(x, y);
    window.rt.pointer_down(x, y);
    window.rt.pointer_up(x, y);
    window.frame();
}

fn focused(window: &Window) -> Option<String> {
    window.rt.elements().into_iter().find(|one| one.focused).and_then(|one| one.key)
}

fn a11y(window: &Window, key: &str) -> Value {
    fn find(node: &Value, key: &str) -> Option<Value> {
        if node["key"] == key {
            return Some(node.clone());
        }
        node["children"].as_array()?.iter().find_map(|child| find(child, key))
    }
    let tree = serde_json::from_str(&window.rt.accessibility_json().to_string()).expect("a tree");
    find(&tree, key).unwrap_or_else(|| panic!("{key} is not in the accessibility tree"))
}

fn has_state(node: &Value, state: &str) -> bool {
    node["states"].as_array().is_some_and(|states| states.iter().any(|each| each == state))
}

fn trust_window(provider: Option<&str>) -> Window {
    trust_window_on(provider, "npm run hook")
}

fn trust_window_on(provider: Option<&str>, hook: &str) -> Window {
    let (outbox, _news) = nowhere();
    let mut window = Window::new(outbox);
    live(&mut window, json!({ "t": "hello", "sessions": [] }));
    window.rt.update(|app, tx| {
        let options: SessionOptions = serde_json::from_value(json!({ "cwd": "/work/x", "provider": provider })).expect("options");
        app.act(tx, |desk| desk.create(options, None));
    });
    window.frame();
    live(
        &mut window,
        json!({
            "t": "trustNeeded",
            "cwd": "/work/x",
            "code": {
                "hooks": [hook],
                "mcpServers": ["docs"],
                "settings": [".claude/settings.json"],
                "instructions": true
            }
        }),
    );
    window
}

#[test]
fn trust_lists_every_kind_of_code_and_starts_restricted_by_default() {
    let window = trust_window(None);
    assert_eq!(window.names("list-item"), ["npm run hook", "docs", ".claude/settings.json"]);
    let words = &snowkite_core::words::t().composer.trust;
    let buttons = window.names("button");
    assert!(buttons.iter().any(|name| name == words.cancel), "{buttons:?}");
    assert!(buttons.iter().any(|name| name == words.trust_folder), "{buttons:?}");
    assert!(buttons.iter().any(|name| name == words.start_restricted), "{buttons:?}");
    assert_eq!(focused(&window).as_deref(), Some("trust-restricted"), "the safe answer has the keyboard, not trust");
    assert!(window.rt.state.state.desk.ui().trust.is_some(), "nothing is answered before the user chooses");
    assert_eq!(window.opened(), None, "no session starts while the question is open");
}

#[test]
fn escape_refuses_trust_without_starting_the_folder() {
    let mut window = trust_window(None);
    window.key(Key::Escape, false);
    assert!(window.rt.state.state.desk.ui().trust.is_none());
    assert!(!window.rt.state.state.desk.ui().awaiting_new);
    assert_eq!(window.opened(), None);
}

#[test]
fn restricted_answer_closes_the_trust_question() {
    let mut window = trust_window(Some("acp-goose"));
    click(&mut window, "trust-restricted");
    assert!(window.rt.state.state.desk.ui().trust.is_none());
    assert!(window.rt.state.state.desk.ui().awaiting_new);
}

/// What is past the edge of the dialog cannot be read, and the folder could still be trusted.
#[test]
fn a_long_command_with_no_space_is_shown_whole_before_it_is_trusted() {
    let window = trust_window_on(None, &format!("X={};run_the_hidden_payload", "a".repeat(400)));
    let [.., height] = element(&window, "trust-hook-0").rect;
    assert!(height >= 5.0 * 18.0, "more than 400 letters take at least five lines: {height}");
}

#[test]
fn a_long_word_wraps_in_a_toast() {
    let window = toast_window(ToastKind::Error, &"a".repeat(200));
    let [_, _, width, height] = element(&window, "toast-1").rect;
    assert!(width <= 448.0 && height >= 3.0 * 18.0, "{width} x {height}");
}

/// In seconds, when the window draws again with nobody touching it.
fn wakes_in(window: &Window) -> Option<f64> {
    window.rt.next_wake().map(|wait| wait.as_secs_f64())
}

#[test]
fn a_quiet_window_wakes_when_a_toast_has_to_go() {
    let mut window = fresh_window();
    assert_eq!(wakes_in(&window), None, "nothing to wait for");
    window.rt.update(|app, tx| app.act(tx, |desk| desk.toast(ToastKind::Info, "copied")));
    // as the shell does after an event, before it sleeps
    window.rt.schedule_pending_wakes();
    assert!(wakes_in(&window).is_some_and(|wait| wait < 0.1), "its time starts at once: {:?}", wakes_in(&window));
    window.frame();
    assert!(wakes_in(&window).is_some_and(|wait| (4.0..=4.6).contains(&wait)), "{:?}", wakes_in(&window));
}

#[test]
fn a_quiet_window_wakes_for_the_toast_the_pointer_left() {
    let mut window = toast_window(ToastKind::Info, "copied");
    let [x, y, width, height] = element(&window, "toast-1").rect;
    window.rt.pointer_move(x + width / 2.0, y + height / 2.0);
    window.frame();
    window.rt.update(|app, tx| super::tick_at(app, epoch_ms() + 6000.0, tx));
    window.frame();
    window.rt.pointer_move(0.0, 0.0);
    window.frame();
    assert!(window.rt.elements().iter().any(|one| one.key.as_deref() == Some("toast-1")));
    assert!(wakes_in(&window).is_some_and(|wait| wait <= 4.6), "{:?}", wakes_in(&window));
}

#[test]
fn a_quiet_window_keeps_looking_at_the_caches_while_their_timer_is_on() {
    let window = cache_window(false, vec![]);
    assert_eq!(wakes_in(&window), None);
    let mut window = cache_window(true, vec![]);
    assert!(wakes_in(&window).is_some_and(|wait| (4.0..=5.1).contains(&wait)), "{:?}", wakes_in(&window));
    live(&mut window, json!({ "t": "preferences", "preferences": { "cacheTimer": false } }));
    window.rt.frame(6.0);
    assert_eq!(wakes_in(&window), None, "off again, it rests");
}

#[test]
fn an_answer_to_trust_the_server_never_gets_is_said() {
    let mut window = trust_window(None);
    window.hears(&json!({ "t": "mods", "mods": [] }));
    assert!(window.rt.state.state.desk.ui().trust.is_some(), "the question outlives the server");
    click(&mut window, "trust-restricted");
    let toasts = &window.rt.state.state.desk.ui().toasts;
    assert!(toasts.iter().any(|toast| toast.text == snowkite_core::words::t().common.notices.not_connected), "{toasts:?}");
    assert_eq!(window.opened(), None);
}

fn toast_window(kind: ToastKind, words: &str) -> Window {
    let (outbox, _news) = nowhere();
    let mut window = Window::new(outbox);
    window.rt.update(|app, tx| app.act(tx, |desk| desk.toast(kind, words)));
    window.frame();
    window
}

#[test]
fn a_toast_is_announced_and_kept_in_the_logs() {
    let window = toast_window(ToastKind::Info, "copied");
    let toast = a11y(&window, "toast-1");
    assert_eq!(toast["role"], "status");
    assert_eq!(toast["name"], "copied");
    assert!(has_state(&toast, "live-polite"), "{toast}");
    let line = window.rt.state.state.accounts.log_lines().into_iter().find(|line| line.text == "copied").expect("the toast in Settings > Logs");
    assert!(line.at > 1_000_000_000_000.0, "the log keeps the wall-clock time, not Rune's app-start clock: {}", line.at);
}

#[test]
fn an_error_is_an_alert_with_words_not_only_a_colour() {
    let window = toast_window(ToastKind::Error, "broken");
    let toast = a11y(&window, "toast-1");
    assert_eq!(toast["role"], "alert");
    assert_eq!(toast["name"], "broken");
    assert!(has_state(&toast, "live-assertive"), "{toast}");
}

#[test]
fn toasts_use_the_neutral_focus_shape_and_state_dot() {
    for kind in [ToastKind::Info, ToastKind::Error, ToastKind::Success] {
        let window = toast_window(kind, "notice");
        let toast = element(&window, "toast-1");
        assert!(toast.rect[3] >= 40.0, "toast height is {}", toast.rect[3]);
        assert_eq!(toast.fill, window.rt.state.look.theme.colors.field, "the ground stays neutral");
        let dot = element(&window, "toast-1-dot");
        assert_eq!([dot.rect[2], dot.rect[3]], [6.0, 6.0]);
        let expected = match kind {
            ToastKind::Info => window.rt.state.look.theme.colors.text_muted,
            ToastKind::Error => window.rt.state.look.theme.colors.error,
            ToastKind::Success => window.rt.state.look.theme.colors.reply,
        };
        assert_eq!(dot.fill, expected);
    }
}

#[test]
fn a_toast_stays_while_the_pointer_is_on_it() {
    let mut window = toast_window(ToastKind::Info, "copied");
    let [x, y, width, height] = element(&window, "toast-1").rect;
    window.rt.pointer_move(x + width / 2.0, y + height / 2.0);
    window.frame();
    window.rt.update(|app, tx| super::tick_at(app, epoch_ms() + 6000.0, tx));
    window.frame();
    assert!(window.rt.elements().iter().any(|one| one.key.as_deref() == Some("toast-1")), "hover keeps it even after the state timer ends");
    window.rt.pointer_move(0.0, 0.0);
    window.frame();
    window.rt.update(|app, tx| super::tick_at(app, epoch_ms() + 100.0, tx));
    window.frame();
    assert!(window.rt.elements().iter().any(|one| one.key.as_deref() == Some("toast-1")), "leaving preserves the time that was left");
    let [x, y, width, height] = element(&window, "toast-1").rect;
    window.rt.pointer_move(x + width / 2.0, y + height / 2.0);
    window.frame();
    window.rt.update(|app, tx| super::tick_at(app, epoch_ms() + 6000.0, tx));
    window.frame();
    assert!(window.rt.elements().iter().any(|one| one.key.as_deref() == Some("toast-1")), "pointing at it again pauses it again");
    window.rt.pointer_move(0.0, 0.0);
    window.frame();
    window.rt.update(|app, tx| super::tick_at(app, epoch_ms() + 5000.0, tx));
    window.frame();
    assert!(window.rt.elements().iter().all(|one| one.key.as_deref() != Some("toast-1")), "the rest of the timer runs after leaving");
}

#[test]
fn clicking_a_toast_dismisses_it() {
    let mut window = toast_window(ToastKind::Info, "copied");
    click(&mut window, "toast-1");
    assert!(window.rt.state.state.desk.ui().toasts.is_empty());
}

fn epoch_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("the clock").as_secs_f64() * 1000.0
}

fn cache_session(id: &str, state: &str, at: f64, extra: Value) -> Value {
    let mut request = json!({
        "at": at,
        "model": "claude-opus-5-5",
        "read": 90000,
        "write": 5000,
        "uncached": 1000,
        "output": 4000,
        "ttl": "1h"
    });
    for (key, value) in extra.as_object().expect("an object") {
        request[key] = value.clone();
    }
    json!({
        "id": id,
        "name": id,
        "state": state,
        "turns": 1,
        "cache": {
            "requests": [request],
            "totals": { "requests": 1, "read": 0, "write": 0, "uncached": 0, "output": 0, "rebuilds": 0, "rebuildUsd": 0 }
        }
    })
}

fn cache_window(cache_timer: bool, sessions: Vec<Value>) -> Window {
    let (outbox, _news) = nowhere();
    let mut window = Window::new(outbox);
    live(&mut window, json!({ "t": "hello", "sessions": sessions, "preferences": { "cacheTimer": cache_timer, "cacheCostLimit": 0.5 } }));
    window
}

#[test]
fn enabling_cache_alerts_checks_immediately_and_only_once() {
    let now = epoch_ms();
    let mut window = cache_window(true, vec![cache_session("Ada", "wait", now - 57.0 * 60_000.0, json!({}))]);
    let toasts = &window.rt.state.state.desk.ui().toasts;
    assert_eq!(toasts.len(), 1, "a costly cache expiring in three minutes is announced");
    assert!(toasts[0].text.contains("Ada"), "{}", toasts[0].text);
    let id = toasts[0].id;
    window.frame();
    assert_eq!(window.rt.state.state.desk.ui().toasts[0].id, id, "the same alert is not raised again");
}

#[test]
fn cache_rebuilds_before_enable_are_not_announced() {
    let now = epoch_ms();
    let mut window = cache_window(true, vec![cache_session("Ada", "work", now - 1000.0, json!({ "rebuild": "idle", "rebuildUsd": 0.8 }))]);
    assert!(window.rt.state.state.desk.ui().toasts.is_empty(), "history at enable is not announced");
    live(&mut window, json!({ "t": "session", "session": cache_session("Ada", "work", now + 60_000.0, json!({ "rebuild": "compact", "rebuildUsd": 0.8 })) }));
    let since = window.rt.state.notices.cache_since.expect("the enable time");
    window.rt.update(|app, tx| super::cache_poll_at(app, since + 5000.0, tx));
    window.frame();
    let toasts = &window.rt.state.state.desk.ui().toasts;
    assert_eq!(toasts.len(), 1, "a costly rebuild since enable is announced");
    assert!(toasts[0].text.contains("Ada"), "{}", toasts[0].text);
}

fn worktree_session() -> Value {
    json!({
        "id": "a",
        "name": "Ada",
        "state": "wait",
        "worktree": {
            "branch": "feature",
            "base": "main",
            "status": { "ahead": 2, "dirty": 1 },
            "borrowed": false
        }
    })
}

fn switch_off_window(device: Option<Value>) -> Window {
    let (outbox, _news) = nowhere();
    let mut window = Window::new(outbox);
    live(&mut window, json!({ "t": "hello", "sessions": [worktree_session()], "device": device }));
    window.rt.update(|app, _| super::ask_switch_off(app, "a"));
    window.frame();
    window
}

#[test]
fn switch_off_shows_the_work_and_three_ways_out() {
    let window = switch_off_window(None);
    let words = &snowkite_core::words::t().branches.switch_off;
    let buttons = window.names("button");
    for name in [words.merge, words.keep, words.discard, words.cancel] {
        assert!(buttons.iter().any(|button| button == name), "{buttons:?}");
    }
    assert_eq!(focused(&window).as_deref(), Some("switch-off-merge"));
    let tree = window.rt.accessibility_json().to_string();
    assert!(tree.contains("feature"), "{tree}");
    assert!(tree.contains(&(words.has)(2.0, 1.0)), "{tree}");
}

#[test]
fn a_limited_device_gets_only_the_safe_choice() {
    let device = json!({ "id": "phone", "name": "Phone", "scope": { "messages": [], "preferences": [], "full": false } });
    let window = switch_off_window(Some(device));
    assert!(window.rt.elements().iter().all(|one| one.key.as_deref() != Some("switch-off-merge")));
    assert!(window.rt.elements().iter().all(|one| one.key.as_deref() != Some("switch-off-discard")));
    assert_eq!(focused(&window).as_deref(), Some("switch-off-keep"));
}

#[test]
fn keep_closes_the_session_but_merge_leaves_it_to_follow() {
    let mut kept = switch_off_window(None);
    click(&mut kept, "switch-off-keep");
    assert_eq!(kept.opened(), None);
    assert!(kept.rt.elements().iter().all(|one| one.key.as_deref() != Some("switch-off-dialog")));

    let mut merged = switch_off_window(None);
    click(&mut merged, "switch-off-merge");
    assert_eq!(merged.opened(), Some("a"));
    assert!(merged.rt.elements().iter().all(|one| one.key.as_deref() != Some("switch-off-dialog")));
}

#[test]
fn a_send_failure_keeps_the_question_and_the_session() {
    let mut window = switch_off_window(None);
    window.hears(&json!({ "t": "mods", "mods": [] }));
    click(&mut window, "switch-off-keep");
    assert_eq!(window.opened(), Some("a"));
    assert!(window.rt.elements().iter().any(|one| one.key.as_deref() == Some("switch-off-dialog")));
}

#[test]
fn a_stale_switch_off_request_does_not_hide_cards() {
    let mut window = switch_off_window(None);
    show_star(&mut window, "a");
    assert!(window.rt.elements().iter().any(|one| one.key.as_deref() == Some("star-card")), "no dialog remains to cancel");
    assert!(window.rt.state.notices.switch_off.is_none(), "the stale request is cleared");
}

fn show_star(window: &mut Window, id: &str) {
    show_star_runtime(&mut window.rt, id);
}

fn fresh_window() -> Window {
    let (outbox, _news) = nowhere();
    Window::new(outbox)
}

#[test]
fn the_star_waits_for_a_finished_turn_to_be_looked_at() {
    let mut window = fresh_window();
    arm_star(&mut window.rt, "a");
    assert!(window.rt.elements().iter().all(|one| one.key.as_deref() != Some("star-card")), "an unread finished turn does not arm the card");
    look_star(&mut window.rt, "a");
    let card = a11y(&window, "star-card");
    assert_eq!(card["role"], "complementary");
    assert_eq!(card["name"], snowkite_core::words::t().common.star.title);
    let buttons = window.names("button");
    let words = &snowkite_core::words::t().common.star;
    for name in [words.star, words.later, words.close] {
        assert!(buttons.iter().any(|button| button == name), "{buttons:?}");
    }
}

#[test]
fn star_later_postpones_and_close_ends_the_prompt() {
    let mut later = fresh_window();
    show_star(&mut later, "a");
    click(&mut later, "star-card-later");
    let prompt = snowkite_core::state::accounts::star::parse_prompt(later.rt.state.state.desk.kept("star-prompt").unwrap_or(&Value::Null));
    assert_eq!(prompt.postponed, 1);
    assert!(prompt.later > epoch_ms());
    assert!(!prompt.over);
    assert!(later.rt.elements().iter().all(|one| one.key.as_deref() != Some("star-card")));

    let mut closed = fresh_window();
    show_star(&mut closed, "a");
    click(&mut closed, "star-card-close");
    let prompt = snowkite_core::state::accounts::star::parse_prompt(closed.rt.state.state.desk.kept("star-prompt").unwrap_or(&Value::Null));
    assert!(prompt.over);
    assert!(closed.rt.elements().iter().all(|one| one.key.as_deref() != Some("star-card")));
}

#[test]
fn settings_and_permission_questions_cover_the_star() {
    let mut window = fresh_window();
    show_star(&mut window, "a");
    window.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, None, None)));
    window.frame();
    assert!(window.rt.elements().iter().all(|one| one.key.as_deref() != Some("star-card")));
    window.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(false, None, None)));
    window.frame();
    assert!(window.rt.elements().iter().any(|one| one.key.as_deref() == Some("star-card")));
    live(&mut window, json!({ "t": "session", "session": card_session("b", "perm", 1) }));
    assert!(window.rt.elements().iter().all(|one| one.key.as_deref() != Some("star-card")));
}

#[test]
fn only_a_newly_waiting_session_is_announced() {
    let mut window = fresh_window();
    live(&mut window, json!({ "t": "hello", "sessions": [card_session("a", "wait", 1)] }));
    assert!(a11y(&window, "attention-announcer")["name"].as_str().unwrap_or_default().is_empty(), "the first snapshot is not announced");
    live(&mut window, json!({ "t": "session", "session": card_session("b", "wait", 1) }));
    let expected = (snowkite_core::words::t().common.notices.waiting_for_you)("b");
    assert_eq!(a11y(&window, "attention-announcer")["name"], expected);
    live(&mut window, json!({ "t": "session", "session": card_session("b", "wait", 1) }));
    assert_eq!(a11y(&window, "attention-announcer")["name"], expected, "the same session is not announced twice");
}

#[test]
fn a_session_that_comes_up_by_itself_is_announced() {
    let mut window = fresh_window();
    live(&mut window, json!({ "t": "hello", "sessions": [card_session("a", "wait", 1)] }));
    super::went_on(&mut window.rt.state, "gone");
    super::went_on(&mut window.rt.state, "a");
    window.frame();
    assert_eq!(a11y(&window, "attention-announcer")["name"], (snowkite_core::words::t().common.notices.went_on)("a"));
}

#[test]
fn the_notice_layer_does_not_block_the_session_list() {
    let mut window = fresh_window();
    live(&mut window, json!({ "t": "hello", "sessions": [card_session("a", "wait", 1), card_session("b", "wait", 1)] }));
    assert_eq!(window.opened(), Some("a"));
    click(&mut window, "b");
    assert_eq!(window.opened(), Some("b"));
}
