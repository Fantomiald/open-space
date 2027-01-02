use std::sync::mpsc::Receiver;

use rune::{Env, Key, KeyEvent, MagnifyEvent, Mods, Runtime, WheelEvent};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::state::desk::{SwarmPanel, View};
use snowkite_core::words;

use crate::{Snowkite, app};

struct Desk {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
}

fn session(id: &str, changes: &Value) -> Value {
    let mut session = json!({
        "id": id, "name": id, "cwd": "/work", "state": "wait", "lastMessage": "", "permissions": [], "subagents": [], "turns": 1, "lastSeq": 0, "createdAt": 1, "stateSince": 1,
    });
    for (key, value) in changes.as_object().expect("an object") {
        session[key] = value.clone();
    }
    session
}

fn crew(step: &str) -> Value {
    let own = |member: &str| json!({ "team": { "runId": "r1", "teamId": "t1", "name": "Release", "member": member } });
    json!([session("lead", &own("lead")), session(step, &own("build"))])
}

fn teams() -> Value {
    let crew = json!({ "lead": { "name": "Lena" }, "cwd": "/work", "members": [{ "id": "build", "name": "Builder", "job": "Builds", "after": [] }] });
    let members = json!([{ "memberId": "build", "step": "started", "sessionId": "builder" }]);
    json!({ "t": "teams", "state": { "teams": [], "runs": [{ "id": "r1", "teamId": "t1", "teamName": "Release", "at": 1, "task": "", "leadSessionId": "lead", "members": members, "crew": crew }] } })
}

fn hello(still: bool) -> Value {
    let mut sessions = vec![
        session("alpha", &json!({ "state": "work", "lastMessage": "Reads the code.", "subagents": [{ "id": "h1", "name": "Explorer", "type": "Explore" }] })),
        session("beta", &json!({})),
    ];
    sessions.extend(crew("builder").as_array().expect("its sessions").clone());
    json!({
        "t": "hello", "sessions": sessions, "roots": ["/work"], "claude": { "found": true }, "onboarded": true,
        "preferences": { "language": "en", "roots": ["/work"], "reduceMotion": still },
    })
}

impl Desk {
    fn new(still: bool) -> Self {
        words::follow(Some("en"));
        let (outbox, _, sent) = Outbox::kept();
        let (_, news) = futures::channel::mpsc::unbounded();
        let mut snowkite = Snowkite::new(outbox, news, None, None);
        snowkite.state.restore([("view".to_owned(), json!("swarm"))].into());
        let mut rt = app(snowkite).headless_runtime((1400., 900.), Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        let mut desk = Self { rt, sent };
        desk.hears(&hello(still));
        desk.hears(&teams());
        desk.frames(30);
        desk
    }

    fn told(&mut self, value: &Value) {
        let news: Vec<News> = snowkite_core::net::link::news(&value.to_string()).collect();
        self.rt.update(|app, tx| news.into_iter().for_each(|one| app.hear(one, tx)));
    }

    fn hears(&mut self, value: &Value) {
        self.told(value);
        self.frames(20);
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn has(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| !one.exiting && one.key.as_deref() == Some(key))
    }

    fn reads(&self, words: &str) -> bool {
        self.rt.elements().iter().any(|one| !one.exiting && one.text.as_deref() == Some(words))
    }

    /// How many times it is written: the list of the sessions behind has names too.
    fn written(&self, words: &str) -> usize {
        self.rt.elements().iter().filter(|one| !one.exiting && one.text.as_deref() == Some(words)).count()
    }

    fn right_press(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.rt.secondary_down(x, y);
        self.rt.secondary_up(x, y);
        self.frames(20);
    }

    fn middle(&self, key: &str) -> (f32, f32) {
        let [x, y, w, h] = self.rt.presented(key).unwrap_or_else(|| panic!("nothing is {key}")).0;
        (x + w / 2.0, y + h / 2.0)
    }

    fn press_at(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.frames(90);
    }

    fn press(&mut self, key: &str) {
        let (x, y) = self.middle(key);
        self.press_at(x, y);
    }

    fn escape(&mut self) {
        self.rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        self.frames(90);
    }

    fn panel(&self) -> Option<SwarmPanel> {
        self.rt.state.state.desk.ui().swarm_panel()
    }

    fn opened(&self) -> Option<&str> {
        self.rt.state.state.opened()
    }

    fn view(&self) -> View {
        self.rt.state.state.desk.ui().view
    }

    fn zoom(&self) -> f32 {
        self.rt.state.swarm.camera.expect("a camera").zoom
    }
}

#[test]
fn it_opens_on_everyone_with_no_panel() {
    let desk = Desk::new(true);
    assert_eq!((desk.view(), desk.panel()), (View::Swarm, None));
    for agent in ["swarm-alpha", "swarm-alpha/h1", "swarm-beta", "swarm-r1/lead", "swarm-r1/build"] {
        assert!(desk.has(agent), "{agent}");
    }
    assert!(!desk.reads("Reads the code."), "what it says is in its session");
    assert!(desk.reads("3") && desk.reads("1 pipeline, 2 sessions"));
}

#[test]
fn an_agent_opens_its_session_over_the_page_and_escape_closes_it_without_stopping_it() {
    for still in [true, false] {
        let mut desk = Desk::new(still);
        desk.press("swarm-alpha");
        assert_eq!((desk.view(), desk.panel(), desk.opened()), (View::Swarm, Some(SwarmPanel::Session), Some("alpha")));
        assert_eq!(desk.rt.elements().iter().filter(|one| one.key.as_deref() == Some("s-alpha")).count(), 1, "drawn once");
        desk.press("swarm-beta");
        assert_eq!(desk.opened(), Some("beta"), "the others are still pressed beside it");
        desk.press("swarm-alpha");
        let _ = desk.sent.try_iter().count();
        desk.escape();
        assert_eq!((desk.view(), desk.panel()), (View::Swarm, None));
        assert!(!desk.sent.try_iter().any(|message| message.contains("interrupt")), "the agent works on");
    }
}

#[test]
fn a_step_opens_its_session_and_the_name_of_a_pipeline_what_they_say_together() {
    let mut desk = Desk::new(true);
    desk.press("swarm-r1/build");
    assert_eq!(desk.opened(), Some("builder"));
    assert!(desk.has("swarm-open-builder"));
    desk.press("swarm-run-r1");
    assert_eq!(desk.opened(), Some("lead"));
    assert!(desk.has("room-lead") && desk.has("swarm-close-r1"));
    desk.press("swarm-close-r1");
    assert_eq!(desk.panel(), None);
}

#[test]
fn the_session_goes_on_in_its_page() {
    let mut desk = Desk::new(true);
    desk.press("swarm-alpha");
    desk.press("swarm-open-alpha");
    assert_eq!((desk.view(), desk.opened()), (View::Focus, Some("alpha")));
    assert!(desk.has("s-alpha") && !desk.has("swarm"));
}

#[test]
fn a_new_session_is_asked_for_here_and_comes_among_the_others() {
    let mut desk = Desk::new(true);
    desk.press("swarm-new");
    assert_eq!(desk.panel(), Some(SwarmPanel::New));
    assert!(desk.has("launcher"));
    desk.rt.update(|app, tx| {
        crate::screens::new_session::field_mut(app).replace_text("Fix the login");
        tx.focus(crate::screens::new_session::FIELD, false);
    });
    desk.frames(5);
    let _ = desk.sent.try_iter().count();
    desk.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    desk.frames(10);
    assert!(desk.sent.try_iter().any(|message| message.contains(r#""t":"create""#) && message.contains("Fix the login")));
    desk.hears(&json!({ "t": "session", "session": session("fresh", &json!({ "state": "work" })) }));
    desk.frames(40);
    assert_eq!((desk.view(), desk.panel(), desk.opened()), (View::Swarm, None, Some("fresh")));
    assert!(desk.has("swarm-fresh"));
}

#[test]
fn the_wheel_and_the_hand_look_closer_and_escape_shows_everyone_again() {
    let mut desk = Desk::new(true);
    let whole = desk.zoom();
    let (x, y) = desk.middle("swarm-alpha");
    desk.rt.set_wheel_glide(false);
    for _ in 0..4 {
        desk.rt.wheel_event(WheelEvent::new(0.0, 40.0).at(x, y));
        desk.frames(2);
    }
    let close = desk.zoom();
    assert!(close > whole * 1.3);
    let (now_x, now_y) = desk.middle("swarm-alpha");
    assert!((now_x - x).hypot(now_y - y) < 2.0, "what is under the pointer stays there");
    desk.rt.magnify_event(MagnifyEvent::new(0.1).at(x, y));
    desk.frames(2);
    assert!(desk.zoom() > close);

    let (from_x, from_y) = desk.middle("swarm-ground");
    let (from_x, from_y) = (from_x + 180.0, from_y + 120.0);
    let before = desk.middle("swarm-alpha");
    desk.rt.pointer_move(from_x, from_y);
    desk.rt.pointer_down(from_x, from_y);
    for step in 1..=5_u8 {
        desk.rt.pointer_move(from_x - 10.0 * f32::from(step), from_y);
        desk.frames(1);
    }
    desk.rt.pointer_up(from_x - 50.0, from_y);
    desk.frames(3);
    let after = desk.middle("swarm-alpha");
    assert!((before.0 - 50.0 - after.0).abs() < 1.0, "it follows the hand: {before:?} {after:?}");
    desk.escape();
    assert!((desk.zoom() - whole).abs() < 0.001);
}

#[test]
fn a_press_on_the_ground_closes_the_panel() {
    let mut desk = Desk::new(true);
    desk.press("swarm-beta");
    let [x, y, _, height] = desk.rt.presented("swarm-ground").expect("the ground").0;
    desk.press_at(x + 12.0, y + height - 12.0);
    assert_eq!(desk.panel(), None);
}

#[test]
fn the_names_go_and_the_roles_stay() {
    let mut desk = Desk::new(true);
    let written = ["alpha", "Release", "Builder"].map(|words| desk.written(words));
    let far = |desk: &Desk| (desk.middle("swarm-alpha/h1").1 - desk.middle("swarm-alpha").1).abs() / desk.zoom();
    let before = far(&desk);
    desk.press("swarm-names");
    let left = ["alpha", "Release", "Builder"].map(|words| desk.written(words));
    assert_eq!(left, [written[0] - 1, written[1] - 1, written[2]]);
    assert!(far(&desk) <= before, "no hole is left where they were");
    desk.press("swarm-names");
    assert_eq!(["alpha", "Release", "Builder"].map(|words| desk.written(words)), written);
}

#[test]
fn it_takes_the_whole_window_and_gives_it_back() {
    let mut desk = Desk::new(true);
    desk.press("swarm-full");
    assert!(!desk.has("swarm-head") && !desk.has("rail-sessions") && desk.has("swarm-alpha"));
    desk.escape();
    assert!(desk.has("swarm-head") && desk.has("rail-sessions"));
}

#[test]
fn nobody_there_is_said() {
    let mut desk = Desk::new(true);
    desk.hears(&json!({ "t": "hello", "sessions": [], "claude": { "found": true }, "onboarded": true, "preferences": { "language": "en" } }));
    desk.hears(&json!({ "t": "teams", "state": { "teams": [], "runs": [] } }));
    desk.frames(30);
    desk.frames(40);
    assert!(desk.reads("No agents yet") && desk.has("swarm-first-left") && desk.has("swarm-first-right"));
    desk.press("swarm-first-+");
    assert_eq!(desk.panel(), Some(SwarmPanel::New));
    desk.escape();
    desk.hears(&json!({ "t": "session", "session": session("first", &json!({ "state": "work" })) }));
    desk.frames(40);
    assert!(desk.has("swarm-first-at") && !desk.has("swarm-first-left") && !desk.reads("No agents yet"));
}

#[test]
fn nobody_is_said_to_be_missing_before_the_server_spoke() {
    let (outbox, _, _sent) = Outbox::kept();
    let (_, news) = futures::channel::mpsc::unbounded();
    let mut snowkite = Snowkite::new(outbox, news, None, None);
    snowkite.state.restore([("view".to_owned(), json!("swarm"))].into());
    let mut rt = app(snowkite).headless_runtime((1400., 900.), Env { system_dark: true, scale: 1.0 });
    rt.window_focus(true);
    for _ in 0..200 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.state.swarm.awaits && !rt.elements().iter().any(|one| one.key.as_deref() == Some("swarm-empty")));
}

#[test]
fn it_moves_by_itself_while_someone_works_and_rests_otherwise() {
    let mut desk = Desk::new(false);
    desk.frames(200);
    let soon = desk.rt.next_wake().expect("another image");
    assert!(soon.as_secs_f64() < 0.03, "{soon:?}");
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.set_view(View::Focus)));
    desk.frames(5);
    assert!(desk.rt.state.swarm.camera.is_none(), "nothing is kept of it elsewhere");
    let mut desk = Desk::new(false);
    desk.hears(&json!({ "t": "teams", "state": { "teams": [], "runs": [] } }));
    desk.hears(&json!({ "t": "hello", "sessions": [session("beta", &json!({}))], "claude": { "found": true }, "onboarded": true, "preferences": { "language": "en" } }));
    let (mut rests, mut strolls) = (false, false);
    for _ in 0..500 {
        desk.frames(1);
        let long = desk.rt.next_wake().is_none_or(|next| next.as_secs_f64() > 0.05);
        strolls |= rests && !long;
        rests |= long;
    }
    assert!(rests && strolls, "it rests between two lights: {rests} {strolls}");
}

#[test]
fn a_sub_agent_appears_and_goes_with_nobody_else_nor_the_camera_moving() {
    let mut desk = Desk::new(false);
    desk.frames(120);
    let seen = |desk: &Desk| ["swarm-alpha", "swarm-beta", "swarm-r1/lead", "swarm-r1/build", "swarm-plus"].map(|key| desk.middle(key));
    let before = seen(&desk);
    for helpers in [&["h1", "h2", "h3"][..], &["h3"], &[], &["h4", "h5"]] {
        let helpers: Vec<Value> = helpers.iter().map(|id| json!({ "id": id, "name": id, "type": "Explore" })).collect();
        desk.hears(&json!({ "t": "session", "session": session("alpha", &json!({ "state": "work", "subagents": helpers })) }));
        for _ in 0..40 {
            desk.frames(1);
            assert_eq!(seen(&desk), before);
        }
        desk.frames(40);
        assert!(helpers.iter().all(|one| desk.has(&format!("swarm-alpha/{}", one["id"].as_str().expect("an id")))));
    }
}

#[test]
fn a_new_session_comes_in_steps_too_small_to_be_seen() {
    let mut desk = Desk::new(false);
    desk.frames(120);
    for id in ["one", "two", "three", "four"] {
        let mut before = desk.middle("swarm-beta");
        desk.told(&json!({ "t": "session", "session": session(id, &json!({ "state": "work" })) }));
        for _ in 0..100 {
            desk.frames(1);
            let now = desk.middle("swarm-beta");
            assert!((now.0 - before.0).hypot(now.1 - before.1) < 12.0, "{before:?} {now:?}");
            before = now;
        }
        assert!(desk.has(&format!("swarm-{id}")));
    }
}

#[test]
fn the_ground_and_an_agent_have_their_menu_and_the_plus_starts_something() {
    let mut desk = Desk::new(true);
    let [x, y, _, height] = desk.rt.presented("swarm-ground").expect("the ground").0;
    desk.right_press(x + 12.0, y + height - 12.0);
    assert!(desk.has("swarm-starts-session") && desk.has("swarm-starts-pipeline") && desk.has("swarm-names-too") && desk.has("swarm-full-too"));
    desk.press("swarm-starts-session");
    assert_eq!(desk.panel(), Some(SwarmPanel::New));
    desk.escape();

    let (x, y) = desk.middle("swarm-alpha");
    desk.right_press(x, y);
    assert!(desk.rt.state.menus.is_open());
    desk.escape();
    assert_eq!(desk.panel(), None, "a right click opens nothing else");

    desk.press("swarm-plus");
    let (plus, row) = (desk.middle("swarm-plus"), desk.middle("swarm-starts-session"));
    assert!((plus.0 - row.0).abs() < 200.0 && (plus.1 - row.1).abs() < 60.0, "beside it: {plus:?} {row:?}");
    desk.press("swarm-starts-pipeline");
    assert!(desk.rt.state.state.desk.ui().teams_open && desk.view() == View::Focus);
}

#[test]
fn those_left_alone_for_long_wait_at_the_foot_and_open_from_there() {
    let mut desk = Desk::new(true);
    let many: Vec<Value> = (0..30).map(|at| session(&format!("old{at}"), &json!({ "stateSince": at }))).collect();
    desk.hears(&json!({ "t": "hello", "sessions": many, "claude": { "found": true }, "onboarded": true, "preferences": { "language": "en", "reduceMotion": true } }));
    desk.hears(&json!({ "t": "teams", "state": { "teams": [], "runs": [] } }));
    desk.frames(30);
    assert!(desk.has("swarm-old29-at") && !desk.has("swarm-old3-at") && desk.has("swarm-old3"));
    assert!(desk.reads("24 at rest") && desk.reads("0 pipelines, 30 sessions"));
    desk.press("swarm-old3");
    assert_eq!((desk.panel(), desk.opened()), (Some(SwarmPanel::Session), Some("old3")));
    desk.escape();
    desk.hears(&json!({ "t": "session", "session": session("old3", &json!({ "state": "work" })) }));
    desk.frames(40);
    assert!(desk.has("swarm-old3-at"), "at work again, it is in the scene");
}

#[test]
fn with_a_session_open_one_still_goes_where_one_wants() {
    let mut desk = Desk::new(true);
    desk.press("swarm-alpha");
    let before = desk.middle("swarm-beta");
    let [x, y, _, height] = desk.rt.presented("swarm-ground").expect("the ground").0;
    let (x, y) = (x + 40.0, y + height - 120.0);
    desk.rt.pointer_move(x, y);
    desk.rt.pointer_down(x, y);
    for step in 1..=6_u8 {
        desk.rt.pointer_move(x + 10.0 * f32::from(step), y);
        desk.frames(1);
    }
    desk.rt.pointer_up(x + 60.0, y);
    desk.frames(90);
    assert!((desk.middle("swarm-beta").0 - before.0 - 60.0).abs() < 1.0, "it stays where it was pulled");
    assert_eq!((desk.panel(), desk.opened()), (Some(SwarmPanel::Session), Some("alpha")));
    let zoom = desk.zoom();
    desk.rt.set_wheel_glide(false);
    for _ in 0..4 {
        desk.rt.wheel_event(WheelEvent::new(0.0, 40.0).at(x, y));
        desk.frames(30);
    }
    assert!(desk.zoom() > zoom * 1.3 && desk.panel().is_some());
    desk.press("swarm-whole");
    assert!((desk.zoom() - zoom).abs() < 0.01 && desk.panel().is_some());
}

#[test]
fn the_lead_of_a_pipeline_opens_what_they_all_say() {
    let mut desk = Desk::new(true);
    desk.press("swarm-r1/lead");
    assert!(desk.has("room-lead") && desk.opened() == Some("lead"));
}

#[test]
fn who_is_done_who_stopped_and_who_waits_have_their_badge_and_a_finished_pipeline_its_own() {
    let mut desk = Desk::new(true);
    assert!(desk.has("swarm-r1/lead-state") && !desk.has("swarm-r1/build-state") && !desk.has("swarm-alpha-state"));
    let mut goes = |step: &str| {
        let mut said = teams();
        said["state"]["runs"][0]["members"][0]["step"] = json!(step);
        desk.hears(&said);
        (desk.has("swarm-r1/build-state"), desk.has("swarm-run-r1-over"))
    };
    assert_eq!(goes("blocked"), (true, false));
    assert_eq!(goes("failed"), (true, false));
    assert_eq!(goes("done"), (true, true));
    assert_eq!(goes("started"), (false, false));
}
