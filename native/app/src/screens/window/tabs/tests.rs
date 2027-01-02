//! The bar of the tabs in the whole window, headless: twelve sessions in three sections, by the pointer and by the keys.

use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, PointerButton, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;
use snowkite_core::words::t;

use super::STRIP;
use crate::{Snowkite, app};

struct Desk {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
}

use super::LIST;

const WIDE: f32 = 1720.0;

fn session(at: usize) -> Value {
    json!({ "id": format!("s{at}"), "name": format!("Session {at}"), "title": null, "state": "wait", "cwd": format!("/work/app{at}"), "lastSeq": 0, "turns": 0 })
}

fn with(mut session: Value, extra: Value) -> Value {
    for (key, value) in extra.as_object().expect("fields") {
        session[key] = value.clone();
    }
    session
}

/// Four in no section, then four in each of the two sections.
fn preferences(extra: Value) -> Value {
    let placed: serde_json::Map<String, Value> = (5..=12).map(|at| (format!("s{at}"), json!(if at < 9 { "one" } else { "two" }))).collect();
    with(
        json!({
            "sessionLayout": "tabs",
            "listSections": { "sections": [{ "id": "one", "name": "Release" }, { "id": "two", "name": "Ideas" }], "placed": placed }
        }),
        extra,
    )
}

impl Desk {
    fn with(width: f32, sessions: &[Value], preferences: &Value) -> Self {
        let (outbox, _, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut rt = app(Snowkite::new(outbox, news, None, None)).headless_runtime((width, 900.0), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        rt.window_focus(true);
        let mut desk = Self { rt, sent };
        desk.hears(json!({ "t": "hello", "sessions": sessions, "preferences": preferences }));
        desk
    }

    fn twelve(width: f32) -> Self {
        Self::with(width, &(1..=12).map(session).collect::<Vec<_>>(), &preferences(json!({})))
    }

    /// Twelve, the tabs of those named open and staying.
    fn open(width: f32, ids: &[&str]) -> Self {
        let mut desk = Self::twelve(width);
        desk.tabs(ids);
        desk
    }

    fn tabs(&mut self, ids: &[&str]) {
        for id in ids {
            self.rt.update(|app, tx| app.act(tx, |desk| desk.open_tab(id, true)));
        }
        self.draw();
    }

    fn hears(&mut self, message: Value) {
        let typed = protocol::parse(&message.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(typed)), tx));
        self.draw();
    }

    fn draw(&mut self) {
        for _ in 0..20 {
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    fn there(&self, key: &str) -> bool {
        self.rt.find(key).is_some()
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
    }

    /// Its middle: the one in sight, when what is under it has one too.
    fn at(&self, key: &str) -> (f32, f32) {
        let drawn = self.rt.elements().into_iter().filter(|element| element.key.as_deref() == Some(key)).filter_map(|element| self.rt.presented(&element.path));
        let [x, y, w, h] = drawn.map(|(rect, _)| rect).find(|rect| rect[2] > 0.0).unwrap_or_else(|| panic!("{key} is not drawn"));
        (x + w / 2.0, y + h / 2.0)
    }

    fn press(&mut self, key: &str) {
        let (x, y) = self.at(key);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn secondary(&mut self, key: &str) {
        let (x, y) = self.at(key);
        self.rt.secondary_down(x, y);
        self.rt.secondary_up(x, y);
        self.draw();
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.draw();
    }

    /// Carries a tab `by` its middle to this point, and lets it go there.
    fn carry(&mut self, id: &str, (x, y): (f32, f32)) {
        self.carry_from(&tab(id), (x, y));
    }

    fn carry_from(&mut self, key: &str, (x, y): (f32, f32)) {
        let from = self.at(key);
        self.rt.pointer_move(from.0, from.1);
        self.rt.pointer_down(from.0, from.1);
        self.rt.frame(1.0 / 60.0);
        for step in 1..=6 {
            let part = step as f32 / 6.0;
            self.rt.pointer_move(from.0 + (x - from.0) * part, from.1 + (y - from.1) * part);
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn groups(&self) -> Vec<Vec<&str>> {
        self.rt.state.state.desk.tabs().groups.iter().map(|group| group.iter().map(String::as_str).collect()).collect()
    }

    fn closed(&self) -> Vec<&str> {
        self.rt.state.state.desk.tabs().closed.iter().map(String::as_str).collect()
    }

    fn previews(&self) -> Vec<&str> {
        self.rt.state.state.desk.tabs().previews.iter().map(String::as_str).collect()
    }

    fn opened(&self) -> Option<&str> {
        self.rt.state.state.opened()
    }

    fn sent(&self) -> Vec<Value> {
        self.sent.try_iter().map(|message| serde_json::from_str(&message).expect("a message")).collect()
    }

    fn toasts(&self) -> Vec<&str> {
        self.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.as_str()).collect()
    }

    fn tree(&self) -> Value {
        serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree")
    }

    /// The names of the tabs in the bar, in order.
    fn bar(&self) -> Vec<String> {
        fn walk(node: &Value, names: &mut Vec<String>) {
            if node["role"] == "tab" {
                names.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, names));
        }
        let mut names = vec![];
        walk(&self.tree(), &mut names);
        names
    }

    fn says(&self, words: &str) -> bool {
        self.tree().to_string().contains(words)
    }

    fn focused(&self, key: &str) -> bool {
        self.rt.elements().into_iter().any(|element| element.focused && element.path.contains(key))
    }
}

fn tab(id: &str) -> String {
    format!("open-tab-{id}-name")
}

#[test]
fn a_click_opens_a_temporary_tab_that_the_next_replaces_and_a_word_typed_keeps() {
    let mut desk = Desk::open(WIDE, &["s1"]);
    desk.press("s2");
    assert_eq!((desk.groups(), desk.previews(), desk.opened()), (vec![vec!["s1", "s2"]], vec!["s2"], Some("s2")));
    assert!(desk.says(t().focus.open_tabs.preview), "said to who does not see its slant");
    desk.press("s3");
    assert_eq!((desk.groups(), desk.previews()), (vec![vec!["s1", "s3"]], vec!["s3"]));

    desk.rt.update(|_, tx| tx.focus_in("s-s3", "message", false));
    desk.draw();
    desk.key(Key::Text("a".into()), Mods::NONE);
    assert!(desk.previews().is_empty());
    desk.press("s2");
    assert_eq!(desk.groups(), [["s1", "s3", "s2"]]);
}

#[test]
fn a_double_click_keeps_a_temporary_tab_and_does_not_enlarge_its_window() {
    let mut desk = Desk::open(WIDE, &["s1"]);
    desk.press("s2");
    let (x, y) = desk.at(&tab("s2"));
    for _ in 0..2 {
        desk.rt.pointer_down(x, y);
        desk.rt.pointer_up(x, y);
    }
    desk.draw();
    assert!(desk.previews().is_empty());
    assert_eq!(desk.rt.state.state.desk.ui().zoomed, None);
}

fn press_twice(desk: &mut Desk, id: &str) {
    for _ in 0..2 {
        let (x, y) = desk.at(&tab(id));
        desk.rt.pointer_move(x, y);
        desk.rt.pointer_down(x, y);
        desk.rt.pointer_up(x, y);
        desk.rt.frame(1.0 / 60.0);
    }
    desk.draw();
}

#[test]
fn a_double_click_renames_a_tab_shown_or_not() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    for id in ["s2", "s1"] {
        press_twice(&mut desk, id);
        assert_eq!(desk.opened(), Some(id));
        assert!(desk.focused(&format!("open-tab-{id}-rename")), "{id} is not being renamed");
        desk.key(Key::Text(format!("Plan {id}")), Mods::NONE);
        desk.sent();
        desk.key(Key::Enter, Mods::NONE);
        let sent = desk.sent();
        let names: Vec<_> = sent.iter().filter(|message| message["t"] == "rename").map(|message| &message["name"]).collect();
        assert_eq!(names, [&json!(format!("Plan {id}"))]);
    }
}

#[test]
fn a_double_click_on_a_temporary_tab_does_not_rename_it() {
    let mut desk = Desk::open(WIDE, &["s1"]);
    desk.press("s2");
    press_twice(&mut desk, "s2");
    assert!(desk.previews().is_empty() && !desk.there("open-tab-s2-rename"));
}

#[test]
fn a_long_name_runs_to_its_end_under_the_pointer() {
    let long = with(session(2), json!({ "title": "Refaire la page des réglages et tout ce qui va avec" }));
    let mut desk = Desk::with(WIDE, &[session(1), long], &preferences(json!({})));
    desk.tabs(&["s2", "s1"]);
    let phase = |desk: &Desk| desk.rt.elements().into_iter().find(|element| element.key.as_deref() == Some("open-tab-s2-words-words")).expect("its name").loop_phase;
    let wait = |desk: &mut Desk| {
        for _ in 0..120 {
            desk.rt.frame(1.0 / 60.0);
        }
    };
    wait(&mut desk);
    let still = phase(&desk);
    wait(&mut desk);
    assert_eq!(phase(&desk), still, "it rests");
    let width = desk.rect("open-tab-s2")[2];
    let (x, y) = desk.at(&tab("s2"));
    desk.rt.pointer_move(x, y);
    wait(&mut desk);
    assert!(phase(&desk).is_some_and(|at| at > 0.0 && at < 1.0), "it runs");
    assert_eq!(desk.rect("open-tab-s2")[2], width, "its tab keeps its width");
}

#[test]
fn a_tab_closed_goes_on_and_opens_again_from_the_closed_ones() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.hears(json!({ "t": "session", "session": with(session(2), json!({ "state": "work" })) }));
    desk.sent();
    desk.press("open-tab-s2-close");
    assert_eq!((desk.groups(), desk.closed(), desk.opened()), (vec![vec!["s1"]], vec!["s2"], Some("s1")));
    assert!(desk.sent().iter().all(|message| !["interrupt", "rest", "forget"].contains(&message["t"].as_str().unwrap_or_default())), "its session was not stopped");
    let told = (t().focus.open_tabs.goes_on)("Session 2");
    assert_eq!(desk.toasts(), [told.as_str()]);

    desk.press("closed-tabs-s1-trigger");
    desk.press("closed-s2");
    assert_eq!((desk.groups(), desk.opened()), (vec![vec!["s1", "s2"]], Some("s2")));
    assert!(!desk.there("closed-tabs-s2-trigger"), "no closed tab, no button");
    // the first one goes by itself after a while, on a slow computer before this line
    for id in desk.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.id).collect::<Vec<_>>() {
        desk.rt.update(|app, tx| app.act(tx, |desk| desk.dismiss_toast(id)));
    }
    desk.draw();
    desk.press("open-tab-s2-close");
    assert_eq!(desk.toasts(), Vec::<&str>::new(), "said once");
}

#[test]
fn a_press_of_the_wheel_closes_a_tab() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    let (x, y) = desk.at(&tab("s1"));
    desk.rt.button_down(x, y, PointerButton::Middle);
    desk.rt.button_up(x, y, PointerButton::Middle);
    desk.draw();
    assert_eq!((desk.groups(), desk.opened()), (vec![vec!["s2"]], Some("s2")));
}

#[test]
fn the_tabs_are_gathered_by_section_and_a_folded_one_keeps_the_tab_shown() {
    let mut desk = Desk::open(WIDE, &["s9", "s5", "s1", "s6"]);
    assert_eq!(desk.bar(), ["Session 1", "Session 6", "Session 5", "Session 9"]);
    desk.press("tab-section-one");
    assert_eq!(desk.bar(), ["Session 1", "Session 6", "Session 9"], "the one shown stays in sight");
    assert!(desk.says(&(t().focus.open_tabs.unfold)("Release")) || desk.there("tab-section-one"));
    desk.press("tab-section-one");
    assert_eq!(desk.bar().len(), 4);
}

#[test]
fn what_does_not_fit_is_behind_a_button_and_nothing_is_lost() {
    let ids: Vec<String> = (1..=12).map(|at| format!("s{at}")).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let mut desk = Desk::open(1100.0, &ids);
    let inside = desk.bar();
    assert!(inside.len() < 12 && inside.contains(&"Session 12".to_owned()), "{inside:?}");
    let bar = desk.rect("open-tabs-s12");
    for id in ids.iter().filter(|id| desk.there(&tab(id))) {
        let tab = desk.rect(&format!("open-tab-{id}"));
        assert!(tab[2] >= 76.0 && tab[0] + tab[2] <= bar[0] + bar[2], "{id} is cut: {tab:?} in {bar:?}");
    }
    let hidden: Vec<&str> = ids.iter().copied().filter(|id| !desk.there(&tab(id))).collect();
    assert_eq!(inside.len() + hidden.len(), 12);
    desk.press("more-tabs-s12-trigger");
    assert!(desk.says(t().focus.open_tabs.no_room) && desk.says("Ideas"), "said by section");
    for id in &hidden {
        assert!(desk.there(&format!("more-{id}")), "{id} is in the list");
    }
    desk.press(&format!("more-{}", hidden[0]));
    assert_eq!(desk.opened(), Some(hidden[0]));
    assert!(desk.there(&tab(hidden[0])), "the one shown is always in the bar");
    assert_eq!(desk.groups()[0].len(), 12);
}

#[test]
fn the_arrows_go_along_the_tabs_enter_opens_and_delete_closes() {
    let mut desk = Desk::open(WIDE, &["s1", "s2", "s5"]);
    desk.rt.update(|_, tx| tx.focus(tab("s5"), true));
    desk.draw();
    desk.key(Key::Right, Mods::NONE);
    assert!(desk.focused(&tab("s1")), "round to the first");
    assert_eq!(desk.opened(), Some("s5"), "an arrow does not open it: that would read it");
    desk.key(Key::End, Mods::NONE);
    assert!(desk.focused(&tab("s5")));
    desk.key(Key::Home, Mods::NONE);
    desk.key(Key::Right, Mods::NONE);
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.opened(), Some("s2"));
    assert!(desk.focused(&tab("s2")), "opened with the keys, the tab keeps them");
    desk.key(Key::Delete, Mods::NONE);
    assert_eq!((desk.groups(), desk.opened()), (vec![vec!["s1", "s5"]], Some("s5")));
    assert!(desk.focused(&tab("s5")));
}

#[test]
fn its_menu_moves_it_sets_it_apart_and_closes_the_others() {
    let mut desk = Desk::open(WIDE, &["s1", "s2", "s3", "s5"]);
    desk.secondary(&tab("s2"));
    desk.press("tab-left");
    assert_eq!(desk.groups(), [["s2", "s1", "s3", "s5"]]);
    desk.secondary(&tab("s2"));
    assert!(!desk.there("tab-left"), "first of its section");
    desk.press("tab-right");
    assert_eq!(desk.groups(), [["s1", "s2", "s3", "s5"]]);

    desk.secondary(&tab("s3"));
    desk.press("tab-window");
    assert_eq!(desk.groups(), [vec!["s1", "s2", "s5"], vec!["s3"]]);
    assert_eq!(desk.rt.state.state.desk.shown().len(), 2);

    let act = |desk: &mut Desk, id: &str, key: &str| {
        desk.rt.update(|app, tx| {
            let menu = super::menu::of(app, id);
            let action = menu.entries.iter().find_map(|entry| match entry {
                crate::screens::menus::Entry::Item(item) if item.key.as_deref() == Some(key) => item.action.clone(),
                crate::screens::menus::Entry::Item(item) => item.children.iter().flatten().find(|each| each.key.as_deref() == Some(key)).and_then(|each| each.action.clone()),
                _ => None,
            });
            action.unwrap_or_else(|| panic!("no {key}"))(app, tx);
        });
        desk.draw();
    };
    act(&mut desk, "s1", "tab-to-s3");
    assert_eq!(desk.groups(), [vec!["s2", "s5"], vec!["s3", "s1"]]);
    act(&mut desk, "s2", "tab-close-others");
    assert_eq!(desk.groups(), [vec!["s2"], vec!["s3", "s1"]]);
}

#[test]
fn closing_offers_this_tab_all_but_it_or_the_quiet_ones_and_a_lone_tab_just_closes() {
    let words = &t().focus.open_tabs;
    let closes = |desk: &mut Desk, id: &str| {
        let mut found = vec![];
        desk.rt.update(|app, _| {
            for entry in super::menu::of(app, id).entries {
                let crate::screens::menus::Entry::Item(item) = entry else { continue };
                if item.key.as_deref().is_some_and(|key| key.starts_with("tab-close")) {
                    found.push(item.label.to_string());
                    found.extend(item.children.iter().flatten().map(|each| each.label.to_string()));
                }
            }
        });
        found
    };
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    assert_eq!(closes(&mut desk, "s1"), [words.close_menu, words.close_this, words.close_others, words.close_calm]);
    let mut desk = Desk::open(WIDE, &["s1"]);
    assert_eq!(closes(&mut desk, "s1"), [words.close]);
}

#[test]
fn a_tab_is_renamed_in_place() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.secondary(&tab("s1"));
    desk.press("rename");
    assert!(desk.focused("open-tab-s1-rename"));
    desk.key(Key::Text("Plan".into()), Mods::NONE);
    desk.sent();
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.sent().iter().filter(|message| message["t"] == "rename").collect::<Vec<_>>(), [&json!({ "t": "rename", "sessionId": "s1", "name": "Plan" })]);
    assert!(desk.focused(&tab("s1")));

    desk.secondary(&tab("s1"));
    desk.press("rename");
    desk.key(Key::Text("No".into()), Mods::NONE);
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.sent().iter().all(|message| message["t"] != "rename") && !desk.there("open-tab-s1-rename"));
}

#[test]
fn a_tab_is_carried_in_its_section_but_not_to_another() {
    let mut desk = Desk::open(WIDE, &["s1", "s2", "s3", "s5"]);
    let [x, y, w, h] = desk.rect("open-tab-s1");
    desk.carry("s3", (x + 4.0, y + h / 2.0));
    assert_eq!(desk.groups(), [["s3", "s1", "s2", "s5"]]);
    assert_eq!(desk.opened(), Some("s5"), "a tab carried is not opened");
    let [x, y, ..] = desk.rect("open-tab-s5");
    desk.carry("s3", (x + 4.0, y + h / 2.0));
    assert_eq!(desk.groups(), [["s3", "s1", "s2", "s5"]], "the list says the sections");
    desk.carry("s3", (x + w / 2.0, y + 300.0));
    assert_eq!(desk.groups(), [["s3", "s1", "s2", "s5"]], "let go out of the bars");
}

#[test]
fn a_tab_is_carried_to_another_window() {
    let mut desk = Desk::open(WIDE, &["s1", "s2", "s5"]);
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.toggle_open("s5")));
    desk.draw();
    assert_eq!(desk.groups(), [vec!["s1", "s2"], vec!["s5"]]);
    let [x, y, _, h] = desk.rect("open-tab-s5");
    desk.carry("s1", (x + 4.0, y + h / 2.0));
    assert_eq!((desk.groups(), desk.opened()), (vec![vec!["s2"], vec!["s1", "s5"]], Some("s1")));
}

#[test]
fn a_new_session_is_asked_for_in_a_tab_of_its_own() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.press("open-tabs-add-s2");
    assert!(desk.there("launcher") && desk.there("open-tab-new"));
    assert_eq!(desk.bar().len(), 2, "the tabs of the window stay in sight");
    assert!(!desk.there("launcher-close"), "its tab has the cross");
    let (bar, launcher) = (desk.rect("tab-strip"), desk.rect("launcher"));
    assert!(bar[1] + bar[3] <= launcher[1] && launcher[3] > 500.0, "the bar leaves the launcher in sight: {bar:?} {launcher:?}");
    desk.press("open-tab-new-close");
    assert!(!desk.rt.state.state.desk.ui().launcher_open, "closed");
    assert!(!desk.there("launcher"));
    assert!(desk.focused(&tab("s2")));

    desk.press("open-tabs-add-s2");
    desk.press(&tab("s1"));
    assert!(!desk.there("launcher"));
    assert_eq!(desk.opened(), Some("s1"));
}

#[test]
fn a_long_name_is_cut_in_the_menu_of_the_closed_tabs() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.hears(json!({ "t": "session", "session": with(session(2), json!({ "title": "A very long title that no menu is wide enough for, whatever it says" })) }));
    desk.press("open-tab-s2-close");
    desk.press("closed-tabs-s1-trigger");
    let end = |key: &str| desk.rect(key)[0] + desk.rect(key)[2];
    assert!(end("closed-s2-item-words") < end("closed-s2") - 40.0, "its folder is at its right: {:?} in {:?}", desk.rect("closed-s2-item-words"), desk.rect("closed-s2"));
    assert!(desk.rect("closed-s2")[2] <= LIST);
}

#[test]
fn the_tabs_closed_lately_are_under_the_new_session_when_none_is_open() {
    let mut desk = Desk::open(WIDE, &["s1"]);
    desk.press("open-tab-s1-close");
    assert!(desk.there("launcher"));
    desk.press("closed-tabs-none-trigger");
    desk.secondary("closed-s1");
    desk.press("tab-reopen");
    assert_eq!(desk.opened(), Some("s1"));
}

#[test]
fn a_pencil_says_a_message_is_not_sent() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.rt.update(|app, tx| {
        let effects = app.state.write_draft("s1", "to do");
        app.apply(effects, tx);
    });
    desk.draw();
    assert!(desk.there("open-tab-s1-draft") && !desk.there("open-tab-s2-draft"));
}

#[test]
fn the_cross_of_a_window_takes_it_away_and_its_tabs_join_the_other() {
    let mut desk = Desk::open(WIDE, &["s1", "s2", "s5"]);
    assert!(!desk.there("close-s5"), "alone, a window has no cross: its tabs do");
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.toggle_open("s5")));
    desk.draw();
    desk.press("close-s5");
    assert_eq!((desk.groups(), desk.closed().len()), (vec![vec!["s1", "s2", "s5"]], 0));
}

#[test]
fn escape_does_not_close_a_tab() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.rt.update(|_, tx| tx.blur());
    desk.draw();
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.groups(), [["s1", "s2"]]);
}

#[test]
fn next_waiting_goes_to_the_one_that_waits_or_says_none_does() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.key(Key::Command('j'), Mods::CMD);
    assert_eq!((desk.opened(), desk.toasts()), (Some("s2"), vec![t().focus.open_tabs.none_waiting]));
    let asks = json!({ "requestId": "r1", "tool": "Bash", "title": "Bash", "detail": "ls", "suggestions": [] });
    desk.hears(json!({ "t": "session", "session": with(session(7), json!({ "state": "perm", "permissions": [asks] })) }));
    desk.key(Key::Command('j'), Mods::CMD);
    assert_eq!(desk.opened(), Some("s7"));
    assert!(desk.focused("message"), "and gives it the keyboard");
    desk.key(Key::Down, Mods::CMD | Mods::ALT);
    assert_eq!(desk.opened(), Some("s2"));
    assert!(desk.focused("message"));
}

#[test]
fn after_an_answer_the_next_one_comes_and_is_said() {
    let asks = |id: &str| json!([{ "requestId": id, "tool": "Bash", "title": "Bash", "detail": "ls", "suggestions": [] }]);
    let sessions = [with(session(1), json!({ "state": "perm", "permissions": asks("r1") })), with(session(2), json!({ "state": "perm", "permissions": asks("r2") }))];
    let mut desk = Desk::with(WIDE, &sessions, &preferences(json!({ "nextAfterAnswer": true })));
    desk.tabs(&["s2", "s1"]);
    desk.rt.update(|_, tx| tx.blur());
    desk.draw();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as f64;
    desk.rt.update(|app, tx| {
        app.act(tx, |desk| desk.answer_permission("s1", "r1", snowkite_core::protocol::PermissionDecision::Allow, now));
    });
    desk.hears(json!({ "t": "session", "session": with(session(1), json!({ "state": "work" })) }));
    // unless this computer took the whole moment to draw it
    if std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as f64 - now < 500.0 {
        assert_eq!(desk.opened(), Some("s1"), "the answer stays in sight for a moment");
    }
    std::thread::sleep(std::time::Duration::from_millis(550));
    desk.draw();
    assert_eq!(desk.opened(), Some("s2"));
    assert!(desk.focused("s-s2"));
    assert!(desk.says(&(t().common.notices.went_on)("Session 2")));
}

#[test]
fn in_windows_there_is_no_bar() {
    let desk = Desk::with(WIDE, &[session(1), session(2)], &json!({ "sessionLayout": "windows" }));
    assert!(desk.bar().is_empty() && desk.there("title-s1"));
}

#[test]
fn a_pipeline_has_one_tab_with_its_name_and_its_room_has_the_bar() {
    let of = |at: usize, member: &str| with(session(at), json!({ "team": { "runId": "run1", "teamId": "team1", "name": "Flow", "member": member } }));
    let mut desk = Desk::with(WIDE, &[of(1, "chef"), of(2, "build"), session(3)], &preferences(json!({})));
    let members = json!([{ "memberId": "build", "sessionId": "s2", "step": "started" }]);
    desk.hears(json!({ "t": "teams", "state": { "teams": [], "runs": [{ "id": "run1", "teamId": "team1", "teamName": "Weekly", "at": 1, "task": "", "leadSessionId": "s1", "feed": [], "members": members }] } }));
    desk.tabs(&["s1", "s3"]);
    assert_eq!(desk.bar().len(), 2, "{:?}", desk.bar());
    desk.press(&tab("s1"));
    assert!(desk.there("s-run:run1") && desk.there(&tab("s3")), "the room has the bar in the place of its title");
    assert!(desk.bar()[0].starts_with("Weekly") && !desk.there("room-close-run1"));
    assert!(desk.focused("s-run:run1") && desk.focused("message"));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.team_tab("run1", "s1", Some("s2"), "s1")));
    desk.draw();
    assert_eq!(desk.groups(), [["s2", "s3"]], "its agent takes its tab");
}

#[test]
fn a_session_of_another_computer_says_which() {
    let away = with(session(1), json!({ "machine": "m1" }));
    let mut desk = Desk::with(WIDE, &[session(2), away], &preferences(json!({})));
    desk.hears(json!({ "t": "machines", "machines": [{ "id": "m1", "name": "Studio", "address": "studio.example.ts.net", "state": "online" }] }));
    desk.tabs(&["s1"]);
    assert!(desk.bar().contains(&format!("Session 1, {}", (t().session.machine.on)("Studio"))), "{:?}", desk.bar());
}

#[test]
fn the_keys_of_the_tabs_work_from_a_field() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.rt.update(|_, tx| tx.focus_in("s-s2", "message", false));
    desk.draw();
    desk.key(Key::Down, Mods::CMD | Mods::ALT);
    assert_eq!(desk.opened(), Some("s1"));
}

#[test]
fn a_name_that_cannot_leave_stays_in_its_field() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.secondary(&tab("s2"));
    desk.press("rename");
    desk.key(Key::Text("Kept".into()), Mods::NONE);
    desk.rt.update(|app, tx| app.hear(News::Gone, tx));
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.there("open-tab-s2-rename"), "not sent, and said: what was typed stays");
    assert_eq!(desk.rt.state.tab_bar.rename.as_ref().map(|named| named.1.text.as_str()), Some("Kept"));
}

#[test]
fn every_tab_stays_through_a_cut_and_the_window_made_narrow_and_wide_again() {
    let ids = ["s1", "s2", "s3", "s5", "s9"];
    let mut desk = Desk::open(WIDE, &ids);
    desk.rt.set_viewport((700.0, 900.0), 1.0);
    desk.draw();
    assert!(desk.bar().is_empty(), "too narrow for tabs: one session at a time");
    desk.rt.set_viewport((WIDE, 900.0), 1.0);
    desk.draw();
    desk.rt.update(|app, tx| app.hear(News::Gone, tx));
    desk.draw();
    assert_eq!((desk.groups()[0].len(), desk.closed().len()), (5, 0));
    assert_eq!(desk.bar().len(), 5);
}

#[test]
fn a_narrow_window_beside_another_keeps_its_tags_and_its_name_for_a_reader() {
    let tagged = with(session(1), json!({ "tags": ["release"] }));
    let mut desk = Desk::with(1400.0, &[tagged, session(2)], &preferences(json!({})));
    desk.tabs(&["s1", "s2"]);
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.toggle_open("s2")));
    desk.draw();
    assert_eq!(desk.groups(), [vec!["s1"], vec!["s2"]]);
    assert!(desk.says("release"));
    let mut headings = vec![];
    fn walk(node: &Value, headings: &mut Vec<String>) {
        if node["role"] == "heading" {
            headings.push(node["name"].as_str().unwrap_or_default().to_owned());
        }
        node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, headings));
    }
    walk(&desk.tree(), &mut headings);
    assert!(["Session 1", "Session 2"].iter().all(|name| headings.iter().any(|heading| heading == name)), "{headings:?}");
}

#[test]
fn a_session_gone_while_its_tab_is_renamed_or_carried_takes_that_with_it() {
    let mut desk = Desk::open(WIDE, &["s1", "s2", "s3"]);
    desk.secondary(&tab("s2"));
    desk.press("rename");
    desk.hears(json!({ "t": "forgotten", "sessionId": "s2" }));
    assert!(desk.rt.state.tab_bar.rename.is_none());

    let (x, y) = desk.at(&tab("s1"));
    desk.rt.pointer_down(x, y);
    for step in 1..=4 {
        desk.rt.pointer_move(x + step as f32 * 20.0, y);
        desk.rt.frame(1.0 / 60.0);
    }
    assert!(desk.rt.state.tab_bar.carried.is_some() && desk.rt.state.tab_bar.over.is_some());
    desk.hears(json!({ "t": "forgotten", "sessionId": "s1" }));
    desk.rt.pointer_up(x + 80.0, y);
    desk.draw();
    assert_eq!(desk.groups(), [["s3"]]);
    assert!(desk.rt.state.tab_bar.carried.is_none() && desk.rt.state.tab_bar.over.is_none());
}

#[test]
fn with_only_a_mod_docked_a_new_session_is_asked_for_beside_it() {
    let mut desk = Desk::with(WIDE, &[session(1)], &preferences(json!({})));
    desk.hears(json!({ "t": "mods", "mods": [{ "id": "demo", "name": "Demo", "url": "http://demo.localhost:9/mods/k3y/demo/", "version": 1 }] }));
    desk.rt.update(|app, tx| {
        app.act(tx, |desk| {
            desk.open_mod("demo");
            desk.dock_window("mod:demo", None);
        });
    });
    desk.draw();
    desk.tabs(&["s1"]);
    desk.press("open-tab-s1-close");
    assert!(desk.rt.state.state.opened().is_none() && !desk.rt.state.state.desk.ui().columns.is_empty(), "{:?}", desk.rt.state.state.desk.ui().columns);
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_new_session(Some(Default::default()))));
    desk.draw();
    assert!(desk.rect("launcher")[3] > 500.0);
    desk.press("launcher-close");
    assert!(!desk.there("launcher"));
}

#[test]
fn a_page_opens_a_tab_beside_the_sessions_and_closing_it_gives_them_back() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    let top = desk.rect("open-tab-s1")[1];
    assert!(top < STRIP, "one window: its tabs are at the top of the whole window");
    desk.press("rail-pipelines");
    desk.press("rail-tools");
    assert_eq!(desk.rt.state.state.desk.ui().page_tabs, ["pipelines", "tools"]);
    assert!(desk.there("page-tab-pipelines-name") && !desk.there("page-tab-sessions"));

    desk.press("page-tab-pipelines-name");
    assert!(desk.rt.state.state.desk.ui().teams_open);
    desk.press(&tab("s1"));
    assert!(!desk.rt.state.state.desk.ui().sessions_covered() && desk.opened() == Some("s1"));

    desk.press("page-tab-tools-name");
    desk.press("page-tab-tools-close");
    assert_eq!(desk.rt.state.state.desk.ui().page_tabs, ["pipelines"]);
    assert!(!desk.rt.state.state.desk.ui().sessions_covered());
}

#[test]
fn a_page_is_carried_among_the_sessions_and_a_session_past_it() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.press("rail-pipelines");
    desk.press("rail-tools");
    let line = |desk: &Desk| desk.rt.state.state.tab_line(Some("s1")).join(" ");
    let [x, y, _, h] = desk.rect("open-tab-s2");
    desk.carry_from("page-tab-tools-name", (x + 4.0, y + h / 2.0));
    assert_eq!(line(&desk), "s1 tools s2 pipelines");
    assert!(desk.rect("open-tab-s1")[0] < desk.rect("page-tab-tools")[0] && desk.rect("page-tab-tools")[0] < desk.rect("open-tab-s2")[0]);
    assert_eq!(desk.rt.state.state.desk.ui().page_shown().as_deref(), Some("tools"), "carried, the page shown stays");

    let [x, y, w, h] = desk.rect("page-tab-pipelines");
    desk.carry("s1", (x + w + 60.0, y + h / 2.0));
    assert_eq!(line(&desk), "tools s2 pipelines s1");
    desk.secondary("page-tab-tools");
    desk.press("tab-right");
    assert_eq!(line(&desk), "s2 tools pipelines s1");
}

#[test]
fn without_sessions_the_pages_are_carried_too() {
    let mut desk = Desk::twelve(WIDE);
    desk.press("rail-pipelines");
    desk.press("rail-tools");
    let [x, y, _, h] = desk.rect("page-tab-pipelines");
    desk.carry_from("page-tab-tools-name", (x + 4.0, y + h / 2.0));
    assert_eq!(desk.rt.state.state.desk.ui().page_tabs, ["tools", "pipelines"]);
}

#[test]
fn side_by_side_each_window_keeps_its_bar_and_the_top_has_the_pages() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.toggle_open("s1")));
    desk.draw();
    assert_eq!(desk.rt.state.state.desk.shown().len(), 2);
    assert!(desk.rect("open-tab-s1")[1] > STRIP && desk.rect("open-tab-s2")[1] > STRIP);
    assert!(!desk.there("tab-strip"), "nothing to say there without a page");

    desk.press("rail-pipelines");
    assert!(desk.there("page-tab-sessions") && desk.there("page-tab-pipelines"));
    desk.press("page-tab-sessions");
    assert!(!desk.rt.state.state.desk.ui().sessions_covered());
    assert_eq!(desk.rt.state.state.desk.shown().len(), 2);
}

#[test]
fn without_tabs_the_top_of_the_window_stays_empty() {
    let sessions: Vec<Value> = (1..=3).map(session).collect();
    let mut desk = Desk::with(WIDE, &sessions, &json!({ "sessionLayout": "windows" }));
    desk.press("rail-pipelines");
    assert!(desk.rt.state.state.desk.ui().teams_open && !desk.there("tab-strip"));
}

#[test]
fn the_cross_has_its_own_room_and_shows_where_the_pointer_is() {
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    let room = |desk: &Desk| desk.rect("open-tab-s1-words");
    let before = room(&desk);
    let (x, y) = desk.at(&tab("s1"));
    desk.rt.pointer_move(x, y);
    desk.draw();
    let (words, cross) = (room(&desk), desk.rect("open-tab-s1-close"));
    assert!(words[0] + words[2] <= cross[0], "{words:?} goes under {cross:?}");
    assert!(words[2] <= before[2] + 0.5);
}

#[test]
fn without_the_buttons_of_the_system_the_rail_goes_up_beside_the_tabs() {
    let desk = Desk::open(WIDE, &["s1"]);
    let (strip, rail, list) = (desk.rect("tab-strip"), desk.rect("rail-top"), desk.rect("list-nav"));
    let inset = desk.there("title-bar");
    assert_eq!(rail[1], if inset { STRIP } else { 8.0 }, "{inset}");
    assert!(list[1] >= strip[1] + strip[3], "the list stays under the tabs");
}

fn held() -> Mods {
    let mac = cfg!(target_os = "macos");
    Mods { cmd: true, logo: mac, ctrl: !mac, ..Mods::NONE }
}

impl Desk {
    fn command(&mut self, key: char, code: rune::PhysicalKeyCode) {
        self.rt.key_with(KeyEvent { key: Key::Command(key), mods: held() }, code, Some(key));
        self.draw();
    }
}

#[test]
fn command_and_a_digit_go_to_the_tab_at_that_place_on_any_keyboard() {
    use rune::PhysicalKeyCode::{Digit1, Digit2, Digit3, Digit7, Digit9};
    let mut desk = Desk::open(WIDE, &["s1", "s2", "s3", "s5"]);
    for (key, code, shown) in [('&', Digit1, "s1"), ('é', Digit2, "s2"), ('3', Digit3, "s3"), ('ç', Digit9, "s5"), ('è', Digit7, "s5")] {
        desk.command(key, code);
        assert_eq!(desk.opened(), Some(shown), "{key}");
    }
}

#[test]
fn command_and_a_digit_go_to_the_pages_after_the_sessions() {
    use rune::PhysicalKeyCode::{Digit1, Digit3, KeyW};
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_teams(true, None)));
    desk.draw();
    desk.command('&', Digit1);
    assert!(!desk.rt.state.state.desk.ui().sessions_covered());
    assert_eq!(desk.opened(), Some("s1"));
    desk.command('"', Digit3);
    assert!(desk.rt.state.state.desk.ui().teams_open);
    desk.command('w', KeyW);
    assert!(!desk.rt.state.state.desk.ui().teams_open && desk.rt.state.state.desk.ui().page_tabs.is_empty());
    assert_eq!(desk.opened(), Some("s1"), "its tab stays");
}

#[test]
fn command_w_closes_the_tab_shown_then_leaves_the_window_to_the_system() {
    use rune::PhysicalKeyCode::KeyW;
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.command('w', KeyW);
    assert_eq!(desk.opened(), Some("s1"));
    assert!(!desk.there("open-tab-s2"));
    desk.command('w', KeyW);
    assert_eq!(desk.opened(), None);
    let mut taken = true;
    desk.rt.update(|app, tx| taken = super::close_current(app, tx));
    assert!(!taken, "the window closes, as before");
}

#[test]
fn command_t_asks_for_a_session_while_typing_and_command_w_takes_it_back() {
    use rune::PhysicalKeyCode::{KeyT, KeyW};
    let mut desk = Desk::open(WIDE, &["s1", "s2"]);
    desk.rt.update(|_, tx| tx.focus_in("s-s2", "message", true));
    desk.draw();
    desk.command('t', KeyT);
    assert!(desk.rt.state.state.desk.ui().launcher_open);
    desk.command('w', KeyW);
    assert!(!desk.rt.state.state.desk.ui().launcher_open);
    assert_eq!(desk.opened(), Some("s2"));
}

#[test]
fn the_digits_and_command_w_work_on_windows_side_by_side_too() {
    use rune::PhysicalKeyCode::{Digit1, Digit2, KeyW};
    let mut desk = Desk::with(WIDE, &[session(1), session(2)], &json!({ "sessionLayout": "windows" }));
    desk.rt.update(|app, tx| {
        app.show("s1", tx);
        app.show_beside("s2", tx);
    });
    desk.draw();
    let [left, right] = desk.rt.state.state.desk.shown() else { panic!("two windows") };
    let (left, right) = (left.clone(), right.clone());
    desk.command('&', Digit1);
    assert_eq!(desk.opened(), Some(left.as_str()));
    desk.command('é', Digit2);
    assert_eq!(desk.opened(), Some(right.as_str()));
    desk.command('w', KeyW);
    assert_eq!(desk.opened(), Some(left.as_str()));
}

#[test]
fn a_shortcut_of_the_user_comes_before_the_keys_of_the_tabs() {
    use rune::PhysicalKeyCode::KeyT;
    let mut desk = Desk::with(WIDE, &[session(1)], &preferences(json!({ "shortcuts": { "search": "Mod+t" } })));
    desk.command('t', KeyT);
    let ui = desk.rt.state.state.desk.ui();
    assert!(ui.palette.is_some() && !ui.launcher_open);
}

#[test]
fn command_shift_t_opens_the_tabs_closed_again_the_last_one_first() {
    use rune::PhysicalKeyCode::{KeyT, KeyW};
    let mut desk = Desk::open(WIDE, &["s1", "s2", "s3"]);
    desk.command('w', KeyW);
    let last = desk.closed()[0].to_owned();
    desk.command('w', KeyW);
    let again = |desk: &mut Desk| {
        desk.rt.key_with(KeyEvent { key: Key::Command('t'), mods: held() | Mods::SHIFT }, KeyT, Some('T'));
        desk.draw();
        desk.opened().map(str::to_owned)
    };
    assert_eq!(again(&mut desk).as_deref(), Some("s2"));
    assert_eq!(again(&mut desk), Some(last));
    assert!(desk.closed().is_empty() && !desk.rt.state.state.desk.ui().launcher_open);
}

#[test]
fn control_tab_goes_round_the_tabs_even_while_typing() {
    let mut desk = Desk::open(WIDE, &["s1", "s2", "s3"]);
    desk.rt.update(|_, tx| tx.focus_in("s-s3", "message", true));
    desk.draw();
    let mut turn = |mods: Mods| {
        desk.rt.key(KeyEvent { key: Key::Tab, mods });
        desk.draw();
        desk.opened().map(str::to_owned)
    };
    assert_eq!(turn(Mods::CTRL).as_deref(), Some("s1"));
    assert_eq!(turn(Mods::CTRL).as_deref(), Some("s2"));
    assert_eq!(turn(Mods::CTRL | Mods::SHIFT).as_deref(), Some("s1"));
    assert_eq!(turn(Mods::CTRL | Mods::SHIFT).as_deref(), Some("s3"));
}
