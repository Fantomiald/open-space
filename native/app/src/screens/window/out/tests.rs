use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;
use snowkite_core::state::desk::PanelView;
use snowkite_core::state::layout::out::OutTarget;
use snowkite_core::words::t;

use crate::Snowkite;
use crate::testing::Window;

fn session(id: &str, state: &str) -> Value {
    json!({ "id": id, "name": format!("Name {id}"), "title": null, "state": state, "turns": 1, "lastSeq": 1 })
}

fn hello() -> Value {
    json!({
        "t": "hello",
        "sessions": [session("a", "wait"), session("b", "wait")],
        "mods": [{ "id": "demo", "name": "Demo", "icon": "chart", "width": 300, "height": 200, "url": "http://demo.localhost:9/mods/k/demo/", "version": 1 }]
    })
}

fn hears(window: &mut Window, value: &Value) {
    let message = protocol::parse(&value.to_string()).expect("a message");
    window.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
    settle(window);
}

/// The main window's frame and those of the others.
fn settle(window: &mut Window) {
    window.frame();
    for key in keys(window) {
        window.rt.with_window(&key, |other| {
            other.frame(1.0 / 60.0);
            other.settle_all();
            other.frame(1.0 / 60.0);
        });
    }
    window.frame();
}

fn keys(window: &Window) -> Vec<String> {
    window.rt.shared_window_keys().into_iter().map(str::to_owned).collect()
}

/// A window on the two sessions and the mod, "a" shown, and what it sends.
fn start() -> (Window, Receiver<String>) {
    let (outbox, _, sent) = Outbox::kept();
    let mut window = Window::new(outbox);
    hears(&mut window, &hello());
    (window, sent)
}

fn a_session(id: &str) -> OutTarget {
    OutTarget::Session { session_id: id.into() }
}

fn a_mod() -> OutTarget {
    OutTarget::Mod { mod_id: "demo".into() }
}

fn pop_out(window: &mut Window, target: &OutTarget) {
    window.rt.update(|app, tx| app.act(tx, |desk| desk.pop_out(target)));
    settle(window);
}

fn there<R>(window: &mut Window, key: &str, act: impl FnOnce(&mut Runtime<Snowkite>) -> R) -> R {
    let answer = window.rt.with_window(key, act).expect("the other window");
    settle(window);
    answer
}

fn press(window: &mut Window, key: &str, button: &str) {
    there(window, key, |other| {
        let (x, y) = other.find(button).unwrap_or_else(|| panic!("no {button}"));
        other.pointer_down(x, y);
        other.pointer_up(x, y);
    });
}

fn says(window: &mut Window, key: &str, words: &str) -> bool {
    there(window, key, |other| other.accessibility_json().to_string().contains(words))
}

fn types(window: &mut Window, key: &str, pressed: Key, mods: Mods) {
    there(window, key, |other| other.key(KeyEvent { key: pressed, mods }));
}

fn sent(messages: &Receiver<String>, kind: &str) -> Vec<Value> {
    messages.try_iter().map(|message| serde_json::from_str::<Value>(&message).expect("a message")).filter(|message| message["t"] == kind).collect()
}

fn shown(window: &Window) -> Vec<String> {
    window.rt.state.state.desk.shown().to_vec()
}

fn out(window: &Window) -> Vec<String> {
    window.rt.state.state.desk.ui().out.clone()
}

#[test]
fn a_session_taken_out_leaves_the_main_window_and_its_news_reach_both() {
    let (mut window, _sent) = start();
    assert_eq!(shown(&window), ["a"]);
    pop_out(&mut window, &a_session("a"));
    assert_eq!((keys(&window), out(&window), shown(&window)), (vec!["session:a".into()], vec!["session:a".into()], vec![]));
    assert_eq!(there(&mut window, "session:a", |other| other.window_title().map(str::to_owned)).as_deref(), Some("Name a · Snowkite"));

    // answered there: what the server says of it is in the thread there, and in the one state the list is drawn from
    hears(&mut window, &json!({ "t": "partial", "sessionId": "a", "who": "chef", "text": "Seen in both" }));
    assert!(says(&mut window, "session:a", "Seen in both"));
    hears(&mut window, &json!({ "t": "session", "session": { "id": "a", "name": "Renamed", "title": null, "state": "work", "turns": 2, "lastSeq": 1 } }));
    assert!(says(&mut window, "session:a", "Renamed"));
    assert!(window.rt.accessibility_json().to_string().contains("Renamed"));
    assert_eq!(there(&mut window, "session:a", |other| other.window_title().map(str::to_owned)).as_deref(), Some("Renamed · Snowkite"));
}

/// A panic is a fault of one screen: the window says so and goes on, the server it started with it.
#[test]
fn a_panic_in_a_screen_is_said_in_its_window_and_a_button_brings_it_back() {
    let (mut window, _sent) = start();
    pop_out(&mut window, &a_session("b"));
    let other = keys(&window).remove(0);
    let title = t().common.error_boundary.title;
    there(&mut window, &other, |other| other.update(|_, _| panic!("made up in the other window")));
    // a window of its own has Rune's words and button: only the main one can be given ours
    assert!(says(&mut window, &other, "made up in the other window"));
    window.rt.update(|_, _| panic!("made up"));
    settle(&mut window);
    assert!(window.rt.accessibility_json().to_string().contains(title));
    let (x, y) = window.rt.find("panic-reload").expect("a way back");
    window.rt.pointer_down(x, y);
    window.rt.pointer_up(x, y);
    settle(&mut window);
    assert!(!window.rt.accessibility_json().to_string().contains(title));
    assert_eq!(shown(&window), ["a"], "what was shown still is");
    press(&mut window, &other, "rune-panic-reload");
    assert!(!says(&mut window, &other, "made up in the other window"));
}

#[test]
fn asked_for_again_it_comes_forward_and_the_main_window_stays_as_it_is() {
    let (mut window, _sent) = start();
    pop_out(&mut window, &a_session("a"));
    window.rt.window_focus(true);
    window.rt.update(|app, tx| app.show("a", tx));
    settle(&mut window);
    assert_eq!((keys(&window), shown(&window)), (vec!["session:a".into()], vec![]));
    assert_eq!(window.rt.focused_window_key(), Some("session:a"));
}

#[test]
fn put_back_each_takes_its_place_and_its_window_closes() {
    let (mut window, _sent) = start();
    for target in [a_session("a"), a_mod(), OutTarget::Browser { session_id: "b".into(), lane: 1 }] {
        pop_out(&mut window, &target);
    }
    assert_eq!(keys(&window).len(), 3);
    press(&mut window, "session:a", "out-back");
    assert_eq!((shown(&window), window.opened()), (vec!["a".into()], Some("a")));
    press(&mut window, "mod:demo", "out-back");
    assert_eq!(window.rt.state.state.desk.ui().open_mods, ["demo"]);
    press(&mut window, "browser:b:1", "out-back");
    assert!(window.rt.state.state.desk.ui().pip.as_ref().is_some_and(|pip| pip.session_id == "b" && pip.lane == 1));
    assert_eq!((keys(&window), out(&window)), (vec![], vec![]));
}

#[test]
fn closed_it_does_not_come_back_in_the_main_window_and_can_be_taken_out_again() {
    let (mut window, _sent) = start();
    pop_out(&mut window, &a_session("a"));
    press(&mut window, "session:a", "out-close");
    assert_eq!((keys(&window), out(&window), shown(&window)), (vec![], vec![], vec![]));
    pop_out(&mut window, &a_session("a"));
    assert_eq!(keys(&window), ["session:a"]);
    // as Cmd+W does
    assert!(window.rt.request_close_window("session:a"));
    settle(&mut window);
    assert_eq!((keys(&window), out(&window)), (vec![], vec![]));
}

#[test]
fn what_it_showed_is_gone_and_the_window_closes() {
    let (mut window, _sent) = start();
    pop_out(&mut window, &a_session("a"));
    pop_out(&mut window, &a_mod());
    // the server away: nothing is gone yet
    window.rt.update(|app, tx| app.hear(News::Gone, tx));
    settle(&mut window);
    assert_eq!(keys(&window).len(), 2);
    hears(&mut window, &hello());
    assert_eq!(keys(&window).len(), 2);
    hears(&mut window, &json!({ "t": "forgotten", "sessionId": "a" }));
    assert_eq!((keys(&window), out(&window)), (vec!["mod:demo".into()], vec!["mod:demo".into()]));
    hears(&mut window, &json!({ "t": "mods", "mods": [] }));
    assert_eq!((keys(&window), out(&window)), (vec![], vec![]));
}

#[test]
fn a_session_of_a_machine_not_heard_yet_is_waited_for() {
    let (mut window, _sent) = start();
    let mut hello = hello();
    hello["machines"] = json!([{ "id": "ab12cd34", "name": "Studio", "state": "connecting" }]);
    hears(&mut window, &hello);
    pop_out(&mut window, &a_session("ab12cd34_s"));
    assert_eq!(keys(&window), ["session:ab12cd34_s"]);
    // the machine is no longer one of this computer's
    hears(&mut window, &json!({ "t": "machines", "machines": [] }));
    assert_eq!(keys(&window), [] as [&str; 0]);
}

#[test]
fn above_the_others_is_remembered_for_each_window() {
    let (mut window, _sent) = start();
    pop_out(&mut window, &a_session("a"));
    pop_out(&mut window, &a_mod());
    let on_top = |window: &mut Window, key: &str| {
        fn pin(node: &Value) -> Option<bool> {
            if node["name"] == t().common.out.pin {
                return Some(node["states"].as_array().is_some_and(|states| states.contains(&json!("checked"))));
            }
            node["children"].as_array().into_iter().flatten().find_map(pin)
        }
        pin(&there(window, key, |other| serde_json::from_str(&other.accessibility_json().to_string()).expect("a tree"))).expect("the pin")
    };
    assert_eq!((on_top(&mut window, "session:a"), on_top(&mut window, "mod:demo")), (true, true));
    press(&mut window, "session:a", "out-pin");
    assert_eq!((on_top(&mut window, "session:a"), on_top(&mut window, "mod:demo")), (false, true));
    press(&mut window, "session:a", "out-close");
    pop_out(&mut window, &a_session("a"));
    assert!(!on_top(&mut window, "session:a"));
}

#[test]
fn what_is_seen_there_is_seen_once_for_both() {
    let (mut window, messages) = start();
    pop_out(&mut window, &a_session("a"));
    drop(sent(&messages, "seen"));
    let news = |seq: u64| json!({ "t": "session", "session": { "id": "a", "name": "Name a", "title": null, "state": "wait", "turns": 2, "lastSeq": seq } });
    // behind the others: not seen
    window.rt.window_focus(true);
    hears(&mut window, &news(5));
    assert_eq!(sent(&messages, "seen"), [] as [Value; 0]);
    there(&mut window, "session:a", |other| other.window_focus(true));
    settle(&mut window);
    assert_eq!(window.rt.state.state.store.seen().get("a"), Some(&5));
    assert_eq!(sent(&messages, "seen"), [json!({ "t": "seen", "sessionId": "a", "seq": 5 })]);
    hears(&mut window, &news(6));
    assert_eq!(sent(&messages, "seen"), [json!({ "t": "seen", "sessionId": "a", "seq": 6 })]);
}

/// The message box keeps Escape from the field: it must still go to its own window, whatever the main one is on.
#[test]
fn escape_from_the_message_box_of_a_window_stops_its_session_whatever_the_main_one_shows() {
    let (mut window, messages) = start();
    window.rt.update(|app, tx| app.show("b", tx));
    pop_out(&mut window, &a_session("a"));
    hears(&mut window, &json!({ "t": "session", "session": session("a", "work") }));
    for page in ["launcher", "settings"] {
        window.rt.update(|app, tx| {
            app.act(tx, |desk| match page {
                "launcher" => desk.open_new_session(Some(Default::default())),
                _ => desk.open_settings(true, None, None),
            });
        });
        settle(&mut window);
        there(&mut window, "session:a", |other| other.update(|_, tx| tx.focus_in("s-a", "message", true)));
        drop(sent(&messages, ""));
        types(&mut window, "session:a", Key::Escape, Mods::default());
        assert_eq!(sent(&messages, "interrupt"), [json!({ "t": "interrupt", "sessionId": "a" })], "{page}");
        let ui = window.rt.state.state.desk.ui();
        assert!(if page == "launcher" { ui.launcher_open } else { ui.settings_open }, "the main window keeps its {page}");
    }
}

#[test]
fn escape_is_for_the_session_of_the_window() {
    let (mut window, messages) = start();
    window.rt.update(|app, tx| app.show("b", tx));
    pop_out(&mut window, &a_session("a"));
    hears(&mut window, &json!({ "t": "session", "session": session("a", "work") }));
    window.rt.update(|app, tx| {
        app.act(tx, |desk| {
            desk.set_panel("a", PanelView::Changes);
            desk.set_panel("b", PanelView::Changes);
        });
    });
    settle(&mut window);
    drop(sent(&messages, ""));
    types(&mut window, "session:a", Key::Escape, Mods::default());
    let panel = |window: &Window, id: &str| window.rt.state.state.desk.ui().panel(id);
    assert_eq!((panel(&window, "a"), panel(&window, "b")), (PanelView::Thread, PanelView::Changes));
    assert_eq!(sent(&messages, "interrupt"), [] as [Value; 0]);
    types(&mut window, "session:a", Key::Escape, Mods::default());
    assert_eq!(sent(&messages, "interrupt"), [json!({ "t": "interrupt", "sessionId": "a" })]);
    assert_eq!(shown(&window), ["b"], "the main window stays as it is");
}

#[test]
fn the_shortcuts_of_the_main_window_do_nothing_there() {
    let (mut window, _sent) = start();
    pop_out(&mut window, &a_session("a"));
    types(&mut window, "session:a", Key::Command('k'), Mods::CMD);
    types(&mut window, "session:a", Key::Command(','), Mods::CMD);
    let ui = window.rt.state.state.desk.ui();
    assert!(ui.palette.is_none() && !ui.settings_open);
    types(&mut window, "session:a", Key::Command('f'), Mods::CMD);
    assert!(there(&mut window, "session:a", |other| other.find("s-a/feed/find/query").is_some()), "its own search opens");
}

#[test]
fn a_window_that_could_not_open_gives_back_what_it_took() {
    let (mut window, _sent) = start();
    pop_out(&mut window, &a_session("a"));
    there(&mut window, "session:a", |other| other.update(|app, tx| super::failed(app, "no window", tx)));
    assert_eq!((out(&window), shown(&window)), (vec![], vec!["a".into()]));
}

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("snowkite-out-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("a folder");
    path
}

fn start_in(folder: &std::path::Path) -> Window {
    let (outbox, _, _sent) = Outbox::kept();
    let mut window = Window::new(outbox);
    window.rt.update(|app, _| {
        app.remember(folder);
        app.out.folder = Some(folder.to_owned());
    });
    hears(&mut window, &hello());
    settle(&mut window);
    window
}

fn saved(folder: &std::path::Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(folder.join("out-windows.json")).expect("the file")).expect("JSON")
}

#[test]
fn those_out_when_the_app_quits_open_again_at_the_next_start() {
    let folder = folder("start");
    // as the Electron app wrote it: one that is gone, one that is no key, and fields of its own
    let bounds = json!({ "session:b": { "x": 1, "y": 2, "width": 500, "height": 600 } });
    std::fs::write(folder.join("out-windows.json"), json!({ "open": ["session:b", "session:gone", "nonsense"], "bounds": bounds, "behind": ["mod:demo"] }).to_string()).unwrap();
    let mut window = start_in(&folder);
    assert_eq!((keys(&window), out(&window)), (vec!["session:b".into()], vec!["session:b".into()]));
    pop_out(&mut window, &a_mod());
    pop_out(&mut window, &a_session("a"));
    press(&mut window, "session:a", "out-close");
    assert_eq!(saved(&folder), json!({ "open": ["session:b", "mod:demo"], "bounds": bounds, "behind": ["mod:demo"] }));
    // quitting: the windows close after the app has written what it remembers
    window.rt.update(|app, _| app.flush());
    assert!(window.rt.request_close_window("session:b"));
    drop(window);

    let window = start_in(&folder);
    assert_eq!(keys(&window), ["session:b", "mod:demo"]);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_list_that_cannot_be_read_opens_nothing_and_loses_no_place() {
    let folder = folder("damaged");
    std::fs::write(folder.join("out-windows.json"), "{ \"open\": [").unwrap();
    let mut window = start_in(&folder);
    assert_eq!(keys(&window), [] as [&str; 0]);
    pop_out(&mut window, &a_session("a"));
    assert_eq!(saved(&folder)["open"], json!(["session:a"]));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn every_control_has_its_name() {
    let (mut window, _sent) = start();
    pop_out(&mut window, &a_mod());
    let words = &t().common.out;
    for name in [words.pin, words.put_back, words.close, "Demo"] {
        assert!(says(&mut window, "mod:demo", name), "{name}");
    }
}

#[test]
fn the_menu_of_a_session_has_what_its_head_has_no_room_for() {
    let (mut window, _sent) = start();
    pop_out(&mut window, &a_session("a"));
    let words = &t().common.out;
    let labels = |window: &Window| super::rows(&window.rt.state, "a").into_iter().map(|item| item.label).collect::<Vec<_>>();
    assert_eq!(labels(&window), [words.unpin, words.put_back]);
    press(&mut window, "session:a", "out-pin");
    assert_eq!(labels(&window), [words.pin, words.put_back]);
}

/// A run with its lead and one agent, the lead's window taken out.
fn run_out() -> (Window, Receiver<String>) {
    let (mut window, sent) = start();
    let of = |id: &str, member: &str| {
        let mut own = session(id, "wait");
        own["team"] = json!({ "runId": "run1", "teamId": "team1", "name": "Flow", "member": member });
        own
    };
    let mut hello = hello();
    hello["sessions"] = json!([of("lead", "chef"), of("dev", "build"), session("b", "wait")]);
    let run = json!({ "id": "run1", "teamId": "team1", "teamName": "Flow", "at": 1, "task": "", "leadSessionId": "lead", "feed": [], "members": [{ "memberId": "build", "sessionId": "dev", "step": "started" }] });
    hears(&mut window, &hello);
    hears(&mut window, &json!({ "t": "teams", "state": { "teams": [], "runs": [run] } }));
    pop_out(&mut window, &a_session("lead"));
    (window, sent)
}

#[test]
fn an_agent_opened_in_a_window_taken_out_stays_in_it_and_goes_back_to_its_group() {
    let (mut window, _sent) = run_out();
    let main = shown(&window);
    there(&mut window, "session:lead", |other| other.update(|app, tx| super::team_tab(app, "run1", "lead", Some("dev"), "lead", tx)));
    assert!(there(&mut window, "session:lead", |other| other.find("s-dev").is_some()), "the window shows the agent");
    assert_eq!((keys(&window), shown(&window)), (vec!["session:lead".into()], main.clone()), "the main window is left as it is");
    press(&mut window, "session:lead", "bar-back-run1");
    assert!(there(&mut window, "session:lead", |other| other.find("s-dev").is_none() && other.find("s-run:run1").is_some()));
    assert_eq!(shown(&window), main);
}

#[test]
fn escape_stops_the_commands_of_the_session_of_the_window_too() {
    let (mut window, messages) = start();
    pop_out(&mut window, &a_session("a"));
    let shell = json!({ "k": "shell", "id": "sh1", "command": "sleep 60" });
    hears(&mut window, &json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 1, "at": 1, "ev": shell }] }));
    messages.try_iter().for_each(drop);
    types(&mut window, "session:a", Key::Escape, Mods::NONE);
    assert_eq!(sent(&messages, "stopShell"), [json!({ "t": "stopShell", "sessionId": "a", "shellId": "sh1" })]);
}

#[test]
fn an_agent_shown_in_a_window_taken_out_is_the_one_searched() {
    let (mut window, _sent) = run_out();
    there(&mut window, "session:lead", |other| other.update(|app, tx| super::team_tab(app, "run1", "lead", Some("dev"), "lead", tx)));
    types(&mut window, "session:lead", Key::Command('f'), Mods { cmd: true, ..Mods::NONE });
    assert!(there(&mut window, "session:lead", |other| other.find("find").is_some()), "the search opens in what the window shows");
}

#[cfg(target_os = "macos")]
#[test]
fn a_typed_plus_zooms_in_from_every_window_taken_out() {
    let (mut window, _sent) = start();
    for target in [a_session("a"), a_mod(), OutTarget::Browser { session_id: "b".into(), lane: 1 }] {
        pop_out(&mut window, &target);
    }
    window.rt.update(|app, _| app.look.zoom_by(1));
    let one_step = window.rt.state.look.zoom();
    let taken_out = keys(&window);
    assert_eq!(taken_out.len(), 3);
    for key in taken_out {
        window.rt.update(|app, _| app.look.zoom_reset());
        types(&mut window, &key, Key::Command('+'), Mods::CMD);
        assert_eq!(window.rt.state.look.zoom(), one_step, "{key}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_users_dictation_on_cmd_and_a_typed_plus_wins_over_the_zoom_in_a_session_taken_out() {
    let (mut window, _sent) = start();
    let mut own = hello();
    own["preferences"] = json!({ "shortcuts": { "dictate": "Mod++" } });
    hears(&mut window, &own);
    pop_out(&mut window, &a_session("a"));
    let normal = window.rt.state.look.zoom();
    let before = there(&mut window, "session:a", |other| other.accessibility_json().to_string());
    types(&mut window, "session:a", Key::Command('+'), Mods::CMD);
    let after = there(&mut window, "session:a", |other| other.accessibility_json().to_string());
    assert_eq!(window.rt.state.look.zoom(), normal);
    assert_ne!(before, after, "dictation did not start");
}
