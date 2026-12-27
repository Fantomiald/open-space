//! What the page shows that is easy to lose: the notice at the top, the days of the star, the shape of the choices.

use rune::time::LocalTime;
use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};
use snowkite_core::state::desk::ToastKind;
use snowkite_core::words::t;

use super::test_help::{a11y, live, runtime};
use super::{Notices, ask_switch_off, wall_now};
use crate::{Place, Snowkite};

fn window() -> Runtime<Snowkite> {
    runtime(|app, cx| Notices::overlay(app, cx).unwrap_or_else(rune::el), 1200.0, 800.0)
}

fn found(rt: &Runtime<Snowkite>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting)
}

fn said(rt: &Runtime<Snowkite>) -> Option<String> {
    found(rt, "connection-notice").map(|_| a11y(rt, "connection-notice")["name"].as_str().unwrap_or_default().to_owned())
}

fn hello(claude: bool, onboarded: bool, extra: Value) -> Value {
    let mut hello = json!({ "t": "hello", "sessions": [], "onboarded": onboarded, "claude": { "found": claude }, "preferences": {} });
    hello.as_object_mut().expect("an object").extend(extra.as_object().expect("an object").clone());
    hello
}

#[test]
fn the_notice_at_the_top_says_whether_the_server_is_there() {
    let mut rt = window();
    assert_eq!(said(&rt).as_deref(), Some(t().common.notices.connecting));
    live(&mut rt, hello(true, true, json!({})));
    assert_eq!(said(&rt), None);
    rt.update(|app, _| {
        app.state.lost();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(said(&rt).as_deref(), Some(t().common.notices.stopped));
    assert_eq!(a11y(&rt, "connection-notice")["role"], "status");
}

#[test]
fn a_refused_window_is_told_once_while_its_toast_is_there() {
    let mut rt = window();
    let words = t().common.notices.unpaired;
    rt.update(|app, tx| {
        app.state.refused();
        app.act(tx, |desk| desk.toast(ToastKind::Error, words));
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(said(&rt), None);
    rt.update(|app, tx| app.act(tx, |desk| desk.dismiss_toast(1)));
    rt.frame(1.0 / 60.0);
    assert_eq!(said(&rt).as_deref(), Some(words), "it stays after the toast");
}

#[test]
fn a_computer_without_claude_code_says_what_sessions_run_on() {
    let words = &t().common.notices;
    let mut rt = window();
    live(&mut rt, hello(false, false, json!({})));
    assert_eq!(said(&rt), None, "the first steps say it themselves");
    live(&mut rt, hello(false, true, json!({})));
    assert_eq!(said(&rt).as_deref(), Some(words.claude_missing));
    live(&mut rt, hello(false, true, json!({ "workerStatus": { "codex": "ready", "gemini": "ready" }, "preferences": { "geminiWorker": false } })));
    assert_eq!(said(&rt), Some((words.claude_missing_agents)("Codex")), "an agent switched off is not named");
    live(&mut rt, hello(false, true, json!({ "workerStatus": { "codex": "ready" }, "preferences": { "defaultProvider": "codex" } })));
    assert_eq!(said(&rt), None, "sessions start on another agent by choice");
}

#[test]
fn the_star_counts_the_day_snowkite_is_opened_once() {
    let mut rt = window();
    let LocalTime { year, month, day, .. } = LocalTime::at(wall_now() as i64);
    live(&mut rt, hello(true, true, json!({})));
    live(&mut rt, hello(true, true, json!({})));
    let kept = rt.state.state.desk.kept("star-prompt").expect("the day is remembered");
    assert_eq!(kept["days"], json!([format!("{year}-{month}-{day}")]));
}

#[test]
fn a_toast_is_as_wide_as_its_words_and_centred() {
    let mut rt = window();
    live(&mut rt, hello(true, true, json!({})));
    rt.update(|app, tx| {
        app.act(tx, |desk| desk.toast(ToastKind::Info, "copied"));
        app.act(tx, |desk| desk.toast(ToastKind::Info, &"a long sentence that goes on ".repeat(8)));
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let short = found(&rt, "toast-1").expect("the toast").rect;
    assert!(short[2] < 120.0, "{short:?}");
    assert!((short[0] + short[2] / 2.0 - 600.0).abs() < 1.0, "{short:?}");
    let long = found(&rt, "toast-2").expect("the toast").rect;
    assert!(long[2] <= 448.0 && long[3] > 40.0, "it wraps: {long:?}");
}

#[test]
fn the_ways_out_are_rows_with_their_icon_in_a_tile() {
    let mut rt = window();
    let session = json!({ "id": "a", "name": "Ada", "state": "wait", "worktree": { "branch": "feature", "base": "main" } });
    live(&mut rt, hello(true, true, json!({ "sessions": [session] })));
    rt.update(|app, _| ask_switch_off(app, "a"));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let rows = ["switch-off-merge", "switch-off-keep", "switch-off-discard"].map(|key| found(&rt, key).unwrap_or_else(|| panic!("{key}")));
    assert_eq!(rows[1].fill.a, 0.0, "no ground until it is pointed at");
    assert_eq!(rows[1].rect[1] - rows[0].rect[1] - rows[0].rect[3], 2.0);
    let tile = found(&rt, "switch-off-merge-tile").expect("the tile").rect;
    assert_eq!([tile[2], tile[3]], [36.0, 36.0]);
    assert_eq!(tile[0] - rows[0].rect[0], 12.0);
}
