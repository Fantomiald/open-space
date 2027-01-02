use std::path::PathBuf;

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::state::desk::AddonsPage;
use snowkite_core::state::first_steps::{FirstStep, Kept};
use snowkite_core::words;

use crate::{Snowkite, app};

/// The window of a user past the first start, on a folder of its own.
struct Desk {
    rt: Runtime<Snowkite>,
    sent: std::sync::mpsc::Receiver<String>,
    folder: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn hello(sessions: Value) -> Value {
    let preferences = json!({ "language": "en", "roots": ["/work"], "reduceMotion": true });
    json!({ "t": "hello", "sessions": sessions, "roots": ["/work"], "claude": { "found": true }, "preferences": preferences, "onboarded": true })
}

impl Desk {
    fn new(name: &str, size: (f32, f32)) -> Self {
        words::follow(Some("en"));
        let folder = std::env::temp_dir().join(format!("snowkite-tour-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        let (outbox, _, sent) = Outbox::kept();
        let (_, news) = futures::channel::mpsc::unbounded();
        let mut snowkite = Snowkite::new(outbox, news, None, None);
        snowkite.remember(&folder);
        let _ = snowkite.state.act(|desk| {
            desk.keep("whats-new", json!("999.0.0"));
        });
        let mut rt = app(snowkite).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        Self { rt, sent, folder }
    }

    fn ready(name: &str) -> Self {
        let mut desk = Self::new(name, (1200.0, 900.0));
        desk.hears(&hello(json!([])));
        desk
    }

    fn hears(&mut self, value: &Value) {
        let news: Vec<News> = snowkite_core::net::link::news(&value.to_string()).collect();
        self.rt.update(|app, tx| news.into_iter().for_each(|one| app.hear(one, tx)));
        self.frames(3);
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn has(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| !one.exiting && one.key.as_deref() == Some(key))
    }

    fn open(&mut self, page: Option<AddonsPage>) {
        self.rt.update(|app, tx| app.act(tx, |desk| desk.open_addons(page)));
        self.frames(4);
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.frames(3);
    }

    fn press(&mut self, key: &str) {
        let [x, y, w, h] = self.rt.presented(key).unwrap_or_else(|| panic!("nothing to press is {key}")).0;
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frames(3);
    }

    fn step(&self) -> Option<usize> {
        self.rt.state.tour.open.as_ref().map(|open| open.step)
    }

    fn kept(&self) -> Option<Kept> {
        super::super::first_steps::kept(&self.rt.state)
    }

    /// The server says all the first steps are read from.
    fn told(&mut self, tools: &[&str]) {
        let servers: Vec<Value> = tools.iter().map(|name| json!({ "name": name, "kind": "remote", "tool": name, "accounts": {} })).collect();
        self.hears(&json!({ "t": "tools", "state": { "servers": servers, "connected": [], "working": [] } }));
    }
}

#[test]
fn a_page_shows_its_tour_once() {
    let mut desk = Desk::ready("once");
    assert!(!desk.has("tour"));
    desk.open(Some(AddonsPage::Mods));
    assert!(desk.has("tour"), "the first time");
    desk.key(Key::Escape);
    assert!(!desk.has("tour"));
    desk.open(None);
    desk.open(Some(AddonsPage::Mods));
    assert!(!desk.has("tour"), "then no more by itself");
    desk.press("tour-open");
    assert!(desk.has("tour"), "but when asked for");
    desk.key(Key::Escape);
    desk.open(Some(AddonsPage::Tools));
    assert!(desk.has("tour"), "another page has its own");
}

#[test]
fn skipped_or_closed_a_tour_never_comes_back_by_itself() {
    for (name, page, leave) in [("skip", AddonsPage::Mods, Some("tour-skip")), ("close", AddonsPage::Tools, Some("tour-close")), ("escape", AddonsPage::Mods, None)] {
        let mut desk = Desk::ready(name);
        desk.open(Some(page));
        desk.key(Key::Right);
        assert!(desk.has("tour-skip"), "at every step");
        match leave {
            Some(key) => desk.press(key),
            None => desk.key(Key::Escape),
        }
        assert!(!desk.has("tour"), "{name}");
        for _ in 0..3 {
            desk.open(None);
            desk.open(Some(page));
            desk.frames(20);
            assert!(!desk.has("tour"), "{name}: it came back");
        }
        desk.rt.state.flush();
        let folder = desk.folder.clone();
        let (outbox, news) = crate::testing::nowhere();
        let mut again = Snowkite::new(outbox, news, None, None);
        again.remember(&folder);
        assert_eq!(super::seen(again.state.desk.kept(super::page_tour::KEY)).len(), 1, "{name}: not at the next start either");
        desk.press("tour-open");
        assert!(desk.has("tour"), "the question mark shows it");
    }
}

#[test]
fn the_arrows_and_enter_go_through_it() {
    let mut desk = Desk::ready("keys");
    desk.open(Some(AddonsPage::Tools));
    assert_eq!(desk.step(), Some(0));
    desk.key(Key::Right);
    desk.key(Key::Down);
    assert_eq!(desk.step(), Some(2));
    desk.key(Key::Left);
    assert_eq!(desk.step(), Some(1));
    desk.press("tour-step-4");
    desk.key(Key::Right);
    assert_eq!(desk.step(), Some(3), "the last one is the last");
    assert!(!desk.has("tour-skip"), "nothing is left to skip");
    desk.press("tour-next");
    assert_eq!(desk.step(), None);
}

#[test]
fn nothing_is_shown_over_another_window_nor_over_the_first_start() {
    let mut desk = Desk::ready("under");
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_palette(Some(""))));
    desk.open(Some(AddonsPage::Mods));
    let over = desk.rt.state.state.desk.ui().palette.is_some();
    assert!(!over || !desk.has("tour"), "the search is over the page");
    let mut first = Desk::new("first", (1200.0, 900.0));
    let mut told = hello(json!([]));
    told["onboarded"] = json!(false);
    first.hears(&told);
    first.open(Some(AddonsPage::Mods));
    assert!(!first.has("tour"));
}

#[test]
fn every_scene_is_drawn_at_every_width() {
    for size in [(1440.0, 900.0), (820.0, 700.0), (420.0, 760.0)] {
        let mut desk = Desk::new("scenes", size);
        desk.hears(&hello(json!([])));
        for page in super::TourPage::ALL {
            desk.rt.update(|app, tx| {
                app.act(tx, |desk| match page {
                    super::TourPage::Automata => desk.open_automata(true, None, None, false),
                    super::TourPage::Pipelines => desk.open_teams(true, None),
                    super::TourPage::Tools => desk.open_addons(Some(AddonsPage::Tools)),
                    super::TourPage::Mods => desk.open_addons(Some(AddonsPage::Mods)),
                    super::TourPage::Dashboards => desk.set_view(snowkite_core::state::desk::View::Dashboards),
                    super::TourPage::Swarm => desk.set_view(snowkite_core::state::desk::View::Swarm),
                });
            });
            desk.frames(4);
            if !desk.has("tour") {
                assert_eq!(page, super::TourPage::Dashboards, "only the dashboards have no page before there is a mod");
                continue;
            }
            for step in 0..page.words().2.len() {
                assert!(desk.has(&format!("tour-scene-{}-{step}", page.as_str())), "{page:?} {step} at {size:?}");
                desk.key(Key::Right);
            }
            desk.key(Key::Escape);
        }
    }
}

#[test]
fn the_first_steps_are_checked_by_what_there_is() {
    let mut desk = Desk::ready("steps");
    assert!(!desk.has("first-steps"), "the tools are not known yet");
    assert!(desk.sent.try_iter().any(|said| said.contains(r#""t":"tools""#) && said.contains(r#""list":true"#)), "they are asked for");
    desk.told(&[]);
    assert!(desk.has("first-steps") && desk.has("first-step-tool"));
    assert_eq!(desk.kept(), Some(Kept::default()));
    desk.told(&["linear"]);
    assert_eq!(desk.kept().expect("kept").done, [FirstStep::Tool]);
    desk.press("first-step-automation");
    assert!(desk.rt.state.state.desk.ui().automata_open);
}

#[test]
fn the_cross_hides_them_and_the_menu_brings_them_back() {
    let mut desk = Desk::ready("cross");
    desk.told(&[]);
    desk.press("first-steps-close");
    assert!(!desk.has("first-steps") && desk.kept().expect("kept").closed);
    desk.told(&["linear"]);
    assert!(!desk.has("first-steps"));
    desk.rt.update(super::super::first_steps::open);
    desk.frames(3);
    assert!(desk.has("first-steps"));
}

#[test]
fn once_all_is_done_they_say_so_and_go() {
    let mut desk = Desk::ready("over");
    desk.told(&[]);
    desk.rt.update(|app, tx| {
        app.act(tx, |desk| desk.keep("first-steps", Kept { done: FirstStep::ALL.into_iter().filter(|step| *step != FirstStep::Tool).collect(), closed: false }.value()))
    });
    desk.told(&["linear"]);
    assert!(desk.has("first-steps") && !desk.has("first-step-tool"), "its last words");
    for _ in 0..90 {
        desk.rt.frame(0.05);
    }
    desk.frames(3);
    assert!(!desk.has("first-steps") && desk.kept().expect("kept").closed);
}

#[test]
fn a_low_window_shows_their_title_alone_until_it_is_pressed() {
    let mut desk = Desk::new("low", (1200.0, 620.0));
    desk.hears(&hello(json!([])));
    desk.told(&[]);
    assert!(desk.has("first-steps") && !desk.has("first-step-tool"));
    desk.press("first-steps-fold");
    assert!(desk.has("first-step-tool"));
}

#[test]
fn the_question_mark_stays_small_beside_the_name_and_faint_until_it_is_reached() {
    let mut desk = Desk::ready("mark");
    desk.open(Some(AddonsPage::Mods));
    desk.press("tour-skip");
    desk.rt.pointer_move(1.0, 899.0);
    desk.frames(3);
    let name = desk.rt.elements().into_iter().find(|one| one.text.as_deref() == Some(words::t().addons.mods_title) && one.role == "heading").expect("the name").rect;
    let mark = desk.rt.presented("tour-open").expect("the question mark").0;
    let gap = mark[0] + (mark[2] - 14.0) / 2.0 - (name[0] + name[2]);
    assert!((6.0..=8.0).contains(&gap), "{gap} between them");
    assert_eq!([mark[2], mark[3]], [24.0, 24.0], "as easy to press");
    assert!(!desk.rt.state.tour.focused);
    desk.rt.update(|_, tx| tx.focus("tour-open", false));
    desk.frames(3);
    assert!(desk.rt.state.tour.focused);
}
