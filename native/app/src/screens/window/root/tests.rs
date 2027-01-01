//! The frame in a whole window: what shows at each width, the header's tools, presence and links, by real clicks.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::time::LocalTime;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::state::desk::{AddonsPage, NewSessionDraft, PanelView, SettingsSection, View};
use snowkite_core::words::{language, t};

use super::{AWAY, INPUT_EVERY, open_link};
use crate::{Snowkite, app};

const WIDTHS: [f32; 4] = [380.0, 640.0, 900.0, 1440.0];

struct Bench {
    rt: Runtime<Snowkite>,
    _up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

impl Bench {
    fn new(width: f32) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, none) = unbounded();
        let mut app = app(Snowkite::new(outbox, none, None, None));
        // the system's buttons where the main window puts them
        app.chrome.traffic_lights = Some((14.0, 13.0));
        let rt = app.headless_runtime((width, 700.), Env { system_dark: true, scale: 1.0 });
        let mut bench = Self { rt, _up: up, sent };
        bench.draw();
        bench
    }

    /// On sessions "a" and "b" and a mod, "a" shown.
    fn started(width: f32) -> Self {
        let mut bench = Self::new(width);
        bench.hears(&hello(json!({})));
        bench
    }

    fn draw(&mut self) {
        self.rt.frame(1.0 / 60.0);
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    /// Enough frames for measures and glides to come to rest.
    fn rest(&mut self) {
        for _ in 0..90 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn hears(&mut self, value: &Value) {
        let text = value.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn act<R>(&mut self, click: impl FnOnce(&mut snowkite_core::state::desk::Click) -> R) -> R {
        let mut click = Some(click);
        let mut answer = None;
        self.rt.update(|app, tx| answer = click.take().map(|click| app.act(tx, click)));
        self.draw();
        answer.expect("done")
    }

    /// Whether it shows: what is kept behind does not.
    fn there(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|element| element.path.rsplit('/').next() == Some(key) && element.opacity > 0.0)
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self.rt.find(key).unwrap_or_else(|| panic!("no {key}"));
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.draw();
    }

    fn says(&self, words: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(words)
    }

    /// Whether the keyboard can go there.
    fn focusable(&mut self, key: &str) -> bool {
        self.rt.update(|_, tx| tx.focus(key.to_owned(), true));
        self.draw();
        self.rt.elements().iter().any(|element| element.focused && element.path.ends_with(key))
    }

    /// What was sent of this kind since the last look.
    fn sent(&self, kind: &str) -> Vec<Value> {
        self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("a message")).filter(|message| message["t"] == kind).collect()
    }

    fn link(&mut self, link: &str) {
        self.rt.update(|app, tx| open_link(app, link, tx));
        self.draw();
    }

    /// The clock moves on by this many milliseconds, with nobody at the computer.
    fn later(&mut self, by: f64) {
        self.rt.update(|app, _| app.root.presence.skipped += by);
        self.draw();
    }

    fn opened(&self) -> Option<&str> {
        self.rt.state.state.opened()
    }
}

fn session(id: &str, seq: u64) -> Value {
    json!({ "id": id, "name": format!("Name {id}"), "title": null, "state": "wait", "turns": 1, "lastSeq": seq, "cwd": "/work/app" })
}

fn hello(more: Value) -> Value {
    let mut hello = json!({
        "t": "hello",
        "onboarded": true,
        "sessions": [session("a", 1), session("b", 1)],
        "mods": [{ "id": "demo", "name": "Demo", "icon": "chart", "width": 300, "height": 200, "url": "http://demo.localhost:9/mods/k/demo/", "version": 1 }],
        "claude": { "found": true, "version": "2.0.0" },
    });
    hello.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    hello
}

#[test]
fn a_wide_window_has_the_rail_the_list_and_the_sessions_side_by_side() {
    let bench = Bench::started(1440.0);
    let [rail, tools, list, conversation] = ["rail-top", "rail-foot", "list-nav", "conversation"].map(|key| bench.rect(key));
    // under the buttons of the system: a window without a screen has those of macOS on every system
    let top = 40.0;
    assert_eq!((rail[0], rail[1], rail[2]), (8.0, top, 44.0), "the rail at the edge, as in the page");
    assert_eq!(tools[1] + tools[3], 692.0, "its tools at the foot");
    assert_eq!((list[0], list[1], list[2], list[3]), (60.0, top, 300.0, 692.0 - top));
    assert!(conversation[0] >= 340.0 && conversation[0] + conversation[2] <= 1432.0, "{conversation:?}");
    let [x, _, width, _] = bench.rect("list-resize");
    assert_eq!(x + width / 2.0, 364.0, "the handle is in the middle of the gap");
}

#[test]
fn the_list_is_as_wide_as_it_was_dragged() {
    let mut bench = Bench::started(1440.0);
    bench.act(|desk| desk.keep("listWidth", json!(400)));
    assert_eq!(bench.rect("list-nav")[2], 400.0);
}

#[test]
fn a_narrow_window_shows_the_session_then_the_list_once_it_is_closed() {
    for width in [380.0, 640.0, 900.0] {
        let mut bench = Bench::started(width);
        assert!(bench.there("conversation") && !bench.there("list"), "{width}");
        bench.key(Key::Escape);
        assert_eq!(bench.opened(), None);
        assert!(bench.there("list") && !bench.there("conversation"), "{width}");
        bench.rt.update(|app, tx| app.show("b", tx));
        bench.draw();
        assert!(bench.there("conversation") && !bench.there("list"), "{width}");
        bench.click("close-b");
        assert_eq!(bench.opened(), None);
        assert!(bench.there("list") && !bench.there("conversation"), "its cross too, at {width}");
    }
}

#[test]
fn the_list_and_the_launcher_share_a_window_of_middling_width() {
    let mut bench = Bench::started(900.0);
    bench.rt.update(|app, tx| app.close("a", tx));
    bench.draw();
    let (list, launcher) = (bench.rect("list-nav"), bench.rect("launcher"));
    assert_eq!((list[0], list[2]), (60.0, 260.0));
    assert_eq!((launcher[0], launcher[0] + launcher[2]), (328.0, 892.0));
}

#[test]
fn a_small_window_folds_the_launcher_under_the_list() {
    let mut bench = Bench::started(380.0);
    bench.rt.update(|app, tx| app.close("a", tx));
    bench.draw();
    assert!(bench.there("list") && !bench.there("launcher"));
    bench.click("launcher-unfold");
    assert!(bench.there("launcher") && !bench.there("list"));
    bench.click("launcher-fold");
    assert!(bench.there("list") && !bench.there("launcher"));
    bench.click("launcher-unfold");
    bench.key(Key::Escape);
    assert!(bench.there("list"), "Escape folds it too");
    // asked for from elsewhere, it unfolds, and gives its place to what it starts
    bench.act(|desk| desk.open_new_session(Some(NewSessionDraft::default())));
    assert!(bench.there("launcher"));
    bench.rt.update(|app, tx| app.show("b", tx));
    bench.draw();
    assert!(bench.there("conversation") && !bench.there("launcher"));
    bench.rt.update(|app, tx| app.close("b", tx));
    bench.draw();
    assert!(bench.there("list") && !bench.there("launcher"));
}

#[test]
fn nothing_is_out_of_reach_at_any_width() {
    for width in WIDTHS {
        let mut bench = Bench::started(width);
        for open in [true, false] {
            if !open {
                bench.rt.update(|app, tx| app.close("a", tx));
                bench.draw();
            }
            let tree: Value = serde_json::from_str(&bench.rt.accessibility_json().to_string()).unwrap();
            assert!(!tree.is_null());
            for key in ["rail-sessions", "rail-pipelines", "rail-automations", "rail-dashboards", "header-search", "rail-tools", "rail-mods", "header-settings"] {
                let [x, y, w, h] = bench.rect(key);
                assert!(x >= 0.0 && y >= 0.0 && x + w <= width && y + h <= 700.0, "{key} at {width}: {:?}", [x, y, w, h]);
            }
            for key in ["conversation", "composer", "list-nav", "launcher", "launcher-unfold"].into_iter().filter(|key| bench.there(key)) {
                let [x, _, w, _] = bench.rect(key);
                assert!(x >= 56.0 && x + w <= width, "{key} at {width}: {x} {w}");
            }
        }
    }
}

#[test]
fn every_page_takes_the_place_of_the_sessions_and_gives_it_back() {
    type Open = fn(&mut snowkite_core::state::desk::Click);
    let pages: [(&str, Open, Open); 6] = [
        ("pipelines", |desk| desk.open_teams(true, None), |desk| desk.open_teams(false, None)),
        ("automations", |desk| desk.open_automata(true, None, None, false), |desk| desk.open_automata(false, None, None, false)),
        ("recap", |desk| desk.open_recap(true), |desk| desk.open_recap(false)),
        ("dashboards", |desk| desk.set_view(View::Dashboards), |desk| desk.set_view(View::Focus)),
        ("mod", |desk| desk.open_mod_page(Some("demo")), |desk| desk.open_mod_page(None)),
        ("settings", |desk| desk.open_settings(true, None, None), |desk| desk.open_settings(false, None, None)),
    ];
    for width in WIDTHS {
        let mut bench = Bench::started(width);
        let new_session = format!("{:?}", t().focus.new_session);
        assert_eq!(bench.says(&new_session), width == 1440.0, "beside a session, the list only shows in a wide window");
        for (page, open, close) in pages {
            bench.act(open);
            assert!(!bench.there("conversation") && !bench.there("list"), "{page} at {width}");
            assert!(bench.there(&format!("page-{page}")), "{page} at {width}");
            assert!(bench.there("rail-sessions"), "the rail stays beside {page}");
            let (said, reached) = (bench.says(&new_session), bench.focusable("message"));
            assert!(!said && !reached, "what {page} covers: read out {said}, reached {reached}");
            let unnamed: Vec<_> = bench.rt.a11y_audit().into_iter().filter(|issue| issue.rule == rune::A11yAuditRule::UnnamedControl).collect();
            assert!(unnamed.is_empty(), "{page} at {width}: {unnamed:#?}");
            bench.act(close);
            assert!(bench.there("conversation") && !bench.there(&format!("page-{page}")), "{page} at {width}");
        }
    }
}

#[test]
fn a_conversation_is_where_it_was_once_a_page_over_it_closes() {
    let mut bench = Bench::started(1440.0);
    let events: Vec<_> = (1..=30).map(|seq| json!({ "seq": seq, "ev": { "k": "say", "who": "chef", "text": format!("## Part {seq}\n\n- one\n- two") } })).collect();
    bench.hears(&json!({ "t": "log", "sessionId": "a", "events": events }));
    bench.rest();
    bench.rt.set_wheel_glide(false);
    let [x, y, w, h] = bench.rect("conversation");
    bench.rt.wheel(x + w / 2.0, y + h / 2.0, 900.0);
    bench.rest();
    assert_eq!(bench.rt.scroll_at_bottom("feed-a"), Some(false));
    let before = bench.rt.scroll_offset_f64("feed-a");
    // `draw` would carry every glide to its end, the conversation's too
    for open in [true, false] {
        bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(open, None, None)));
        bench.rest();
    }
    assert_eq!(bench.rt.scroll_offset_f64("feed-a"), before);
}

#[test]
fn the_header_opens_the_search_and_the_settings() {
    let mut bench = Bench::started(1440.0);
    let ui = |bench: &Bench| {
        let ui = bench.rt.state.state.desk.ui();
        (ui.palette.is_some(), ui.settings_open)
    };
    bench.click("header-search");
    assert_eq!(ui(&bench), (true, false));
    bench.act(|desk| desk.open_palette(None));
    bench.click("header-settings");
    assert_eq!(ui(&bench), (false, true));
    bench.click("header-settings");
    assert_eq!(ui(&bench), (false, false), "a second click closes them");
}

#[test]
fn the_settings_button_says_what_waits_there() {
    let mut bench = Bench::started(1440.0);
    let words = &t().common.header;
    assert!(!bench.there("header-settings-news"));
    let mut old = session("a", 1);
    old["claudeVersion"] = json!("1.0.0");
    bench.hears(&json!({ "t": "session", "session": old }));
    assert!(bench.there("header-settings-news") && bench.says(words.settings_update));
    bench.hears(&json!({ "t": "appUpdate", "update": { "state": "ready", "version": "9.9.9" } }));
    assert!(bench.says(words.settings_app_update));
}

#[test]
fn the_button_at_the_top_hides_the_list_and_shows_it_again() {
    let mut bench = Bench::started(1440.0);
    let words = &t().session.list;
    let sessions = bench.rect("conversation");
    let [x, y, w, h] = bench.rect("list-hide");
    assert_eq!([x, y, w, h], [82.0, 6.0, 28.0, 28.0], "after the buttons of the system");
    assert!(bench.says(words.hide_list) && bench.focusable("list-hide"));
    bench.click("list-hide");
    assert!(!bench.there("list-nav") && bench.says(words.show_list) && !bench.says(words.hide_list));
    let new_session = format!("{:?}", t().focus.new_session);
    assert!(!bench.says(&new_session), "it is not read either");
    let wide = bench.rect("conversation");
    assert!(wide[2] > sessions[2] + 200.0, "its place goes to the sessions: {sessions:?} {wide:?}");
    // from the keyboard too
    assert!(bench.focusable("list-hide"));
    bench.key(Key::Enter);
    assert!(bench.there("list-nav"));
    assert_eq!(bench.rect("conversation"), sessions);
}

#[test]
fn zoomed_the_button_stays_clear_of_the_buttons_of_the_system() {
    let mut bench = Bench::started(1440.0);
    for steps in [-1, -3, -5, 3] {
        bench.rt.update(|app, _| {
            app.look.zoom_reset();
            app.look.zoom_by(steps);
        });
        bench.draw();
        // in the view's points: times the zoom on screen, where the system's buttons stay as they are
        let x = bench.rect("list-hide")[0] * bench.rt.state.look.zoom();
        assert!(x > 76.0, "zoom {steps}: at {x} on screen");
    }
}

#[test]
fn the_list_can_only_be_hidden_where_it_has_its_place() {
    let mut bench = Bench::started(1440.0);
    bench.click("list-hide");
    type Open = fn(&mut snowkite_core::state::desk::Click);
    let pages: [Open; 7] = [
        |desk| desk.open_teams(true, None),
        |desk| desk.open_automata(true, None, None, false),
        |desk| desk.open_recap(true),
        |desk| desk.open_addons(Some(AddonsPage::Tools)),
        |desk| desk.set_view(View::Dashboards),
        |desk| desk.open_mod_page(Some("demo")),
        |desk| desk.open_settings(true, None, None),
    ];
    for (at, open) in pages.into_iter().enumerate() {
        bench.act(open);
        assert!(!bench.there("list-hide"), "page {at}");
    }
    bench.act(|desk| desk.open_settings(false, None, None));
    bench.act(|desk| desk.set_view(View::Focus));
    assert!(bench.there("list-hide") && !bench.there("list-nav"), "still hidden");
    // a narrow window has the list and the sessions in turn: it is not hidden there
    let mut bench = Bench::started(900.0);
    bench.act(|desk| desk.hide_list(true));
    bench.key(Key::Escape);
    assert!(!bench.there("list-hide") && bench.there("list"));
}

#[test]
fn in_full_screen_the_button_is_only_there_to_show_the_list_again() {
    let mut bench = Bench::started(1440.0);
    bench.rt.set_full_screen(true);
    bench.draw();
    assert!(!bench.there("list-hide") && !bench.there("title-bar"));
    assert_eq!(bench.rect("rail-top")[1], 8.0);
    bench.act(|desk| desk.hide_list(true));
    assert_eq!(bench.rect("list-hide")[0], 60.0, "after the rail, without the buttons of the system");
    assert_eq!(bench.rect("rail-top")[1], 8.0, "the rail stays at the edge");
    bench.click("list-hide");
    assert!(!bench.there("list-hide") && bench.there("list-nav"));
}

#[test]
fn a_hidden_list_is_hidden_at_the_next_start() {
    let folder = std::env::temp_dir().join(format!("snowkite-hidden-list-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let start = || {
        let mut bench = Bench::new(1440.0);
        bench.rt.update(|app, _| app.remember(&folder));
        bench.hears(&hello(json!({})));
        bench
    };
    let mut bench = start();
    bench.click("list-hide");
    drop(bench);
    let bench = start();
    assert!(!bench.there("list-nav") && bench.there("list-hide"));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_dashboards_stay_open_with_nothing_on_them_but_on_a_phone_with_no_mod() {
    let mut bench = Bench::started(1440.0);
    let view = |bench: &Bench| bench.rt.state.state.desk.ui().view;
    bench.act(|desk| desk.set_view(View::Dashboards));
    bench.hears(&json!({ "t": "mods", "mods": [] }));
    assert_eq!(view(&bench), View::Dashboards, "where they are made");
    bench.hears(&json!({ "t": "deviceScope", "scope": { "messages": [], "preferences": [], "full": false } }));
    assert_eq!(view(&bench), View::Focus);
}

#[test]
fn the_bar_of_the_mac_apps_is_not_shown_twice() {
    let mut bench = Bench::started(1440.0);
    bench.hears(&json!({ "t": "computer", "sessionId": "a", "computer": { "on": true, "phase": "paused" } }));
    let shown = |bench: &Bench| bench.rt.elements().iter().any(|one| one.key.as_deref() == Some("computer-bar"));
    assert!(shown(&bench));
    bench.act(|desk| desk.show_panel(PanelView::Computer));
    assert!(!shown(&bench), "the view has its own Stop");
    bench.act(|desk| desk.open_mod_page(Some("demo")));
    assert!(shown(&bench), "a page covers the view");
    bench.act(|desk| desk.open_mod_page(None));
    bench.act(|desk| desk.show("b"));
    assert!(shown(&bench), "another session has the keyboard");
}

#[test]
fn the_phone_that_cannot_reach_this_computer_is_told_of() {
    let mut bench = Bench::new(1440.0);
    let access = |state: Value| json!({ "t": "devices", "state": { "devices": [], "max": 5, "access": { "tailscale": state }, "pairing": null } });
    bench.hears(&hello(json!({ "preferences": { "phoneAccess": true } })));
    bench.hears(&access(json!({ "state": "waiting", "reason": "starting" })));
    assert!(!bench.there("header-phone"), "nothing while it starts");
    bench.hears(&access(json!({ "state": "waiting", "reason": "signedOut" })));
    assert!(bench.says(&(t().common.header.phone_down)(t().settings.devices.reasons.signed_out)));
    bench.click("header-phone");
    let ui = bench.rt.state.state.desk.ui();
    assert!(ui.settings_open && ui.settings_section == SettingsSection::Devices);
    bench.hears(&access(json!({ "state": "ready", "address": "https://box.example.ts.net" })));
    assert!(!bench.there("header-phone"));
}

#[test]
fn the_usage_is_in_the_header_with_one_account_only() {
    let quota = json!({ "fiveHour": 0.4, "resetsAt": null, "windows": [{ "name": "five_hour", "utilization": 0.4, "resetsAt": 4_000_000_000_u64 }] });
    let mut bench = Bench::new(1440.0);
    bench.hears(&hello(json!({ "quota": quota })));
    assert!(bench.there("quota-button"));
    let account = |id: &str| json!({ "loggedIn": true, "email": format!("{id}@example.com"), "id": id, "name": id });
    bench.hears(&json!({ "t": "accounts", "accounts": [account("one"), account("two")] }));
    assert!(!bench.there("quota-button"), "with two, it is on the account's badge");
}

#[test]
fn when_a_usage_window_starts_again_is_said_as_the_page_says_it() {
    // 23 Dec 2026, a Wednesday
    let now = 1_798_000_000_000;
    let said = |days: i64| super::tools::reset_label(&LocalTime::at_offset(now + days * 86_400_000, 0), &LocalTime::at_offset(now, 0));
    let words = &t().common.reset;
    let friday = if language() == "fr" { "vendredi" } else { "Friday" };
    assert_eq!([said(0), said(1), said(2)], [words.today, words.tomorrow, friday].map(|day| (words.at)(day, "04:26")));
    assert_eq!(said(9), (words.at)(&(words.on_date)(1.0, "01"), "04:26"));
    assert_eq!(said(-1), (words.at)(words.today, "04:26"), "one already past");
}

#[test]
fn the_server_is_told_whether_the_window_is_in_front() {
    let mut bench = Bench::started(1440.0);
    bench.sent("presence");
    bench.rt.window_focus(true);
    bench.draw();
    assert_eq!(bench.sent("presence"), [json!({ "t": "presence", "active": true, "input": true })]);
    bench.rt.window_focus(false);
    bench.draw();
    assert_eq!(bench.sent("presence"), [json!({ "t": "presence", "active": false })], "away once it is behind");
    bench.draw();
    assert!(bench.sent("presence").is_empty(), "said once");
}

#[test]
fn a_server_that_comes_back_is_told_again() {
    let mut bench = Bench::started(1440.0);
    bench.rt.window_focus(true);
    bench.draw();
    bench.sent("presence");
    bench.rt.update(|app, tx| app.hear(News::Gone, tx));
    bench.draw();
    assert!(bench.sent("presence").is_empty(), "nobody to tell");
    bench.hears(&hello(json!({})));
    assert_eq!(bench.sent("presence"), [json!({ "t": "presence", "active": true, "input": true })]);
}

#[test]
fn what_the_user_does_is_told_every_thirty_seconds_at_most() {
    let mut bench = Bench::started(1440.0);
    bench.rt.window_focus(true);
    bench.draw();
    bench.sent("presence");
    bench.click("conversation");
    assert!(bench.sent("presence").is_empty());
    bench.later(INPUT_EVERY);
    assert!(bench.sent("presence").is_empty(), "time alone says nothing");
    bench.click("conversation");
    assert_eq!(bench.sent("presence").len(), 1);
}

#[test]
fn what_happens_while_the_user_is_away_is_not_seen_until_they_are_back() {
    let mut bench = Bench::started(1440.0);
    let seen = |bench: &Bench| bench.rt.state.state.store.seen().get("a").copied();
    bench.rt.window_focus(true);
    bench.click("conversation");
    assert_eq!(seen(&bench), Some(1));
    let wake = bench.rt.next_wake().expect("a window at rest is woken to see them leave");
    assert!(wake.as_secs_f64() * 1000.0 <= AWAY, "{wake:?}");
    bench.later(AWAY);
    bench.hears(&json!({ "t": "session", "session": session("a", 2) }));
    assert_eq!(seen(&bench), Some(1), "nobody saw it");
    bench.click("conversation");
    assert_eq!(seen(&bench), Some(2));
}

#[test]
fn after_a_long_absence_the_server_says_how_long_before_the_open_session_is_seen() {
    let mut bench = Bench::started(1440.0);
    let seen = |bench: &Bench| bench.rt.state.state.store.seen().get("a").copied();
    bench.rt.window_focus(true);
    bench.click("conversation");
    bench.later(3.0 * 3_600_000.0);
    bench.hears(&json!({ "t": "session", "session": session("a", 2) }));
    bench.click("conversation");
    assert_eq!(seen(&bench), Some(1), "the recap would miss it");
    assert!(bench.rt.next_wake().is_some_and(|wake| wake.as_secs_f64() <= 1.5), "a window at rest is woken for it");
    bench.later(1_500.0);
    assert_eq!(seen(&bench), Some(2));
}

#[test]
fn a_link_opens_a_session_a_mod_or_a_browser() {
    let mut bench = Bench::started(1440.0);
    bench.link("#session=b");
    assert_eq!(bench.opened(), Some("b"));
    bench.link("http://127.0.0.1:4848/#mod=demo");
    assert_eq!(bench.rt.state.state.desk.ui().open_mods, ["demo"]);
    bench.link("#browser=a:1");
    let pip = bench.rt.state.state.desk.ui().pip.clone().expect("the floating browser");
    assert_eq!((pip.session_id.as_str(), pip.lane), ("a", 1));
    bench.link("#settings");
    bench.link("nothing");
    assert_eq!(bench.opened(), Some("b"));
    assert!(bench.rt.state.state.desk.ui().toasts.is_empty(), "what is no link of ours is left alone");
}

#[test]
fn a_link_to_a_session_or_a_mod_that_is_gone_says_so() {
    for link in ["#session=nobody", "#browser=nobody:0", "#mod=nothing"] {
        let mut bench = Bench::started(1440.0);
        bench.link(link);
        assert_eq!(bench.rt.state.state.desk.ui().toasts.len(), 1, "{link}");
        assert_eq!(bench.opened(), Some("a"));
        assert!(bench.rt.state.state.desk.ui().open_mods.is_empty());
    }
}

#[test]
fn a_link_followed_before_the_server_speaks_waits_for_it() {
    let mut bench = Bench::new(1440.0);
    bench.link("#session=b");
    assert!(bench.rt.state.state.desk.ui().toasts.is_empty());
    bench.hears(&hello(json!({})));
    assert_eq!(bench.opened(), Some("b"));
    // once: a server that comes back opens nothing by itself
    bench.rt.update(|app, tx| app.show("a", tx));
    bench.rt.update(|app, tx| app.hear(News::Gone, tx));
    bench.hears(&hello(json!({})));
    assert_eq!(bench.opened(), Some("a"));
}

#[test]
fn a_link_that_waited_too_long_is_given_up_with_a_word() {
    let mut bench = Bench::new(1440.0);
    bench.link("#session=b");
    bench.later(60_000.0);
    assert_eq!(bench.rt.state.state.desk.ui().toasts.len(), 1);
    bench.hears(&hello(json!({})));
    assert_eq!(bench.opened(), Some("a"));
}

#[test]
fn a_session_or_a_mod_opened_from_the_dashboards_is_shown_beside_the_list() {
    let mut bench = Bench::started(1440.0);
    let view = |bench: &Bench| bench.rt.state.state.desk.ui().view;
    bench.act(|desk| desk.set_view(View::Dashboards));
    bench.act(|desk| desk.show("b"));
    assert_eq!(view(&bench), View::Focus);
    bench.act(|desk| desk.set_view(View::Dashboards));
    bench.act(|desk| desk.open_mod("demo"));
    assert_eq!(view(&bench), View::Focus);
    bench.act(|desk| desk.set_view(View::Dashboards));
    bench.act(|desk| desk.close_mod("demo"));
    assert_eq!(view(&bench), View::Dashboards, "what closes does not leave them");
}

#[test]
fn the_dashboards_left_open_are_there_at_the_next_start() {
    let mut bench = Bench::new(1440.0);
    let kept = [("view", json!("dashboards")), ("layout", json!({ "columns": [["b"]], "selectedId": "b" }))];
    bench.rt.update(|app, _| app.state.restore(kept.iter().map(|(key, value)| ((*key).to_owned(), value.clone())).collect()));
    bench.hears(&hello(json!({})));
    assert_eq!((bench.rt.state.state.desk.ui().view, bench.opened()), (View::Dashboards, Some("b")));
}

/// What can be pressed, and is in sight, but shows no hand.
fn without_a_hand(bench: &mut Bench, place: &str) -> Vec<String> {
    const PRESSED: [&str; 11] = ["button", "link", "tab", "option", "switch", "checkbox", "radio", "combobox", "menuitem", "menuitemradio", "menuitemcheckbox"];
    let mut bare = vec![];
    let elements = bench.rt.elements();
    let clips: Vec<_> = elements.iter().filter(|one| one.clips).collect();
    for one in &elements {
        let (x, y) = (one.rect[0] + one.rect[2] / 2.0, one.rect[1] + one.rect[3] / 2.0);
        let holds = |[left, top, w, h]: [f32; 4]| (left..left + w).contains(&x) && (top..top + h).contains(&y);
        let scrolled_away = clips.iter().any(|clip| one.path.starts_with(&format!("{}/", clip.path)) && !holds(clip.rect));
        let seen = one.opacity > 0.0 && holds(one.rect) && holds([0.0, 0.0, 1440.0, 700.0]) && !scrolled_away;
        if !seen || one.exiting || one.disabled || one.inert || !PRESSED.contains(&one.role) {
            continue;
        }
        bench.rt.pointer_move(x, y);
        bench.rt.frame(0.0);
        if bench.rt.cursor() != rune::Cursor::Pointer {
            bare.push(format!("{place}: {} {} ({:?})", one.role, one.path, bench.rt.cursor()));
        }
    }
    bare
}

#[test]
fn what_is_pressed_shows_a_hand() {
    let mut bare = vec![];
    let mut look = |place: &str, open: &dyn Fn(&mut snowkite_core::state::desk::Click)| {
        let mut bench = Bench::started(1440.0);
        bench.act(open);
        bare.extend(without_a_hand(&mut bench, place));
    };
    look("sessions", &|_| {});
    look("new session", &|desk| desk.open_new_session(None));
    look("pipelines", &|desk| desk.open_teams(true, None));
    look("automations", &|desk| desk.open_automata(true, None, None, false));
    look("dashboard", &|desk| desk.open_board(true));
    look("tools", &|desk| desk.open_addons(Some(AddonsPage::Tools)));
    look("mods", &|desk| desk.open_addons(Some(AddonsPage::Mods)));
    look("search", &|desk| desk.open_palette(None));
    look("recap", &|desk| desk.open_recap(true));
    for section in SettingsSection::ALL {
        look(&format!("settings {section:?}"), &|desk| desk.open_settings(true, Some(section), None));
    }
    assert!(bare.is_empty(), "{}", bare.join("\n"));
}

#[test]
fn what_opens_over_a_page_is_over_the_strip_at_the_bottom() {
    let mut bench = Bench::new(1440.0);
    bench.rt.set_viewport((1440.0, 900.0), 1.0);
    bench.hears(&hello(json!({ "preferences": { "aquarium": true, "bannerPlace": "bottom" } })));
    bench.act(|desk| desk.open_settings(true, Some(SettingsSection::Office), None));
    bench.click("style-colors");
    // just enough room for the picker to open under its button, down over the strip
    let button = bench.rect("color-bg");
    bench.rt.set_viewport((1440.0, (button[1] + button[3] + 270.0).round()), 1.0);
    bench.draw();
    bench.click("color-bg");
    let (picker, strip) = (bench.rect("color-bg-picker-content"), bench.rect("aquarium"));
    assert!(picker[1] + picker[3] > strip[1], "the picker does not reach the strip");
    let drawn = |bench: &Bench, rect: [f32; 4]| bench.rt.instances().iter().rposition(|one| one.rect == rect).expect("drawn");
    assert!(drawn(&bench, picker) > drawn(&bench, strip), "the strip is drawn over the picker");
}
