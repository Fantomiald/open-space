use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;
use snowkite_core::words::{self, t};

use super::clock::DAY;
use super::{Automations, Editing, View, editing};
use crate::testing::inks;
use crate::{Place, Snowkite};

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(Automations::view, app, cx)
}

struct Page {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
    now: i64,
}

const NIGHTLY: &str = "trigger00001";
const HOOK: &str = "trigger00002";
const CHECKS: &str = "trigger00003";

fn with(mut value: Value, more: Value) -> Value {
    for (key, each) in more.as_object().expect("an object") {
        value[key] = each.clone();
    }
    value
}

fn trigger(id: &str, name: &str, more: Value) -> Value {
    with(
        json!({ "id": id, "token": "key", "createdAt": 1, "name": name, "cwd": "/work/app", "prompt": "Look at the logs", "kind": "cron", "cron": "0 8 * * *",
            "enabled": true, "model": "sonnet", "permissionMode": "auto" }),
        more,
    )
}

fn three() -> Vec<Value> {
    vec![
        trigger(NIGHTLY, "Nightly", json!({})),
        trigger(HOOK, "Incoming", json!({ "kind": "webhook" })),
        trigger(CHECKS, "Checks", json!({ "enabled": false, "script": { "command": "npm test", "minutes": 10, "keys": [], "cwd": "", "only": true } })),
    ]
}

fn session(state: &str, more: Value) -> Value {
    with(json!({ "id": "s1", "name": "Ada", "cwd": "/work/app", "state": state, "stateSince": 0, "createdAt": 0, "turns": 1 }), more)
}

impl Page {
    fn new(size: (f32, f32)) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut spec = AppSpec::<Snowkite>::without_init("Automations", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = crate::theme::sizes::FONTS;
        spec.families = crate::theme::sizes::FAMILIES;
        let mut rt = spec.with_state(Snowkite::new(outbox, news, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        let mut page = Self { rt, up, sent, now: 0 };
        page.hello(&[]);
        page
    }

    /// Three automations with `runs`, their page open.
    fn open(runs: impl FnOnce(i64) -> Vec<Value>) -> Self {
        Self::sized((1440.0, 900.0), runs)
    }

    fn sized(size: (f32, f32), runs: impl FnOnce(i64) -> Vec<Value>) -> Self {
        let mut page = Self::new(size);
        page.rt.update(|app, tx| app.act(tx, |desk| desk.open_automata(true, None, None, false)));
        page.now = page.rt.state.automations.now;
        page.triggers(&three(), &runs(page.now), json!({}));
        page.rt.update(|app, _| app.automations.chosen = None);
        page.draw();
        page.said();
        page
    }

    fn hello(&mut self, sessions: &[Value]) {
        self.hears(&json!({ "t": "hello", "sessions": sessions, "roots": ["/work"] }));
    }

    fn triggers(&mut self, triggers: &[Value], runs: &[Value], more: Value) {
        self.hears(&json!({ "t": "triggers", "state": with(json!({ "triggers": triggers, "runs": runs, "hookBase": "http://127.0.0.1:1/hooks" }), more) }));
    }

    fn hears(&mut self, message: &Value) {
        let message = protocol::parse(&message.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.draw();
    }

    fn cut(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.draw();
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn there(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    fn at(&self, key: &str) -> [f32; 4] {
        let found = self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting);
        found.unwrap_or_else(|| panic!("{key} is not drawn")).rect
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.at(key);
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.draw();
    }

    fn menu(&mut self, key: &str) {
        let [x, y, ..] = self.at(key);
        self.rt.secondary_down(x + 60.0, y + 8.0);
        self.rt.secondary_up(x + 60.0, y + 8.0);
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.draw();
    }

    /// What was sent since the last time, but the questions the page asks by itself.
    fn said(&self) -> Vec<Value> {
        let said = self.sent.try_iter().map(|one| serde_json::from_str::<Value>(&one).expect("a message"));
        said.filter(|one| !["seen", "directories"].contains(&one["t"].as_str().unwrap_or_default())).collect()
    }

    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    fn tells(&self, words: &str) -> bool {
        self.tree().contains(words)
    }
}

fn run(id: &str, trigger: &str, at: i64, outcome: &str, more: Value) -> Value {
    with(json!({ "id": id, "triggerId": trigger, "at": at, "source": "manual", "outcome": outcome }), more)
}

#[test]
fn a_run_by_hand_is_followed_from_its_start_to_its_end() {
    let mut page = Page::open(|_| vec![]);
    assert!(page.tells(t().automata.triggers.no_runs));
    page.click("auto-run-now");
    assert_eq!(page.said(), [json!({ "t": "runTrigger", "id": NIGHTLY })]);

    let started = |more| run("r1", NIGHTLY, page.now, "started", with(json!({ "sessionId": "s1" }), more));
    let (first, last) = (started(json!({})), started(json!({ "end": "succeeded" })));
    let since = page.now - 60_000;
    page.hears(&json!({ "t": "session", "session": session("work", json!({ "busySince": since })) }));
    page.triggers(&three(), std::slice::from_ref(&first), json!({}));
    assert!(page.tells(&(t().automata.triggers.working)("Ada")) && page.tells("Running for 1m"));
    page.click("auto-run-now");
    assert_eq!(page.said(), Vec::<Value>::new(), "one run at a time");
    page.click("auto-stop");
    assert_eq!(page.said(), [json!({ "t": "interrupt", "sessionId": "s1" })]);

    page.hears(&json!({ "t": "session", "session": session("perm", json!({})) }));
    assert!(page.tells(&(t().automata.triggers.asking)("Ada")) && page.there(&format!("watch-{NIGHTLY}-reply")), "it waits for a go: the first thing to look at");

    page.hears(&json!({ "t": "session", "session": session("wait", json!({ "runEnd": "succeeded" })) }));
    page.triggers(&three(), &[last], json!({}));
    assert!(page.tells("Succeeded, by hand") && !page.there("auto-watch"));
    page.click("run-r1-action");
    assert!(!page.rt.state.state.desk.ui().automata_open, "its conversation takes the place of the page");
    assert_eq!(page.rt.state.state.opened(), Some("s1"));
}

#[test]
fn a_run_that_waits_or_whose_script_works_is_cancelled() {
    let mut page = Page::open(|now| vec![run("r2", NIGHTLY, now, "queued", json!({})), run("r1", CHECKS, now, "script", json!({}))]);
    page.click("run-r2-action");
    assert_eq!(page.said(), [json!({ "t": "cancelTriggerRun", "id": "r2" })]);
    page.click(&format!("watch-{CHECKS}-name"));
    assert!(page.tells(t().automata.board.detail.script_working));
    page.click("auto-stop");
    assert_eq!(page.said(), [json!({ "t": "cancelTriggerRun", "id": "r1" })]);
    page.triggers(&three(), &[run("r1", CHECKS, page.now, "cancelled", json!({}))], json!({}));
    assert!(page.tells("Cancelled, by hand") && !page.there("auto-watch"));
}

#[test]
fn a_run_that_failed_says_why_and_its_alert_put_aside_stays_so() {
    let failed = |id: &str, at| run(id, NIGHTLY, at, "failed", json!({ "error": "The folder\nis gone" }));
    let mut page = Page::open(|now| vec![failed("r1", now - 60_000)]);
    assert!(page.tells("Never started, by hand, The folder is gone"));
    page.click(&format!("watch-{NIGHTLY}-retry"));
    assert_eq!(page.said(), [json!({ "t": "runTrigger", "id": NIGHTLY })]);
    page.click(&format!("watch-{NIGHTLY}-close"));
    assert!(!page.there("auto-watch"));
    let kept = page.rt.state.state.desk.kept("automata-dismissed").cloned();
    assert_eq!(kept, Some(json!([format!("{NIGHTLY}:{}", page.now - 60_000)])), "written as the page writes it");
    page.triggers(&three(), &[failed("r2", page.now), failed("r1", page.now - 60_000)], json!({}));
    assert!(page.there("auto-watch"), "the next one that fails is said again");
}

#[test]
fn what_a_script_wrote_opens_under_its_run() {
    let script = json!({ "script": { "code": 1, "ms": 2000, "output": "<b>2 tests failed</b>" }, "end": "errored" });
    let mut page = Page::open(|now| vec![run("r1", CHECKS, now, "started", script)]);
    page.click(&format!("auto-{CHECKS}-name"));
    assert!(!page.tells("2 tests failed"));
    page.click("run-r1-action");
    assert!(page.tells("<b>2 tests failed</b>") && page.tells(&(t().common.script.exit_code)(1.0)));
    page.click("run-r1-action");
    assert!(!page.tells("2 tests failed"));
}

#[test]
fn a_deleted_one_is_restored_and_a_refusal_is_said() {
    let mut page = Page::open(|_| vec![]);
    let deleted = json!({ "deleted": [{ "at": page.now - 120_000, "by": { "kind": "session", "name": "Ada" }, "trigger": trigger("trigger00009", "Old one", json!({})) }] });
    page.triggers(&three(), &[], deleted.clone());
    assert!(page.tells("Deleted by the session Ada · 2m ago"));
    page.click("restore-trigger00009");
    assert_eq!(page.said(), [json!({ "t": "restoreTrigger", "id": "trigger00009", "at": page.now - 120_000 })]);
    page.hears(&json!({ "t": "triggerError", "error": "folder" }));
    assert!(page.tells(t().automata.triggers.errors.folder));

    let mut all = three();
    all.push(trigger("trigger00009", "Old one", json!({})));
    page.triggers(&all, &[], json!({}));
    assert!(!page.there("auto-deleted") && page.there("auto-trigger00009"));
    assert_eq!(page.rt.state.automations.chosen.as_deref(), Some("trigger00009"), "the one that came back is shown");

    page.triggers(&three(), &[], deleted);
    page.cut();
    page.click("restore-trigger00009");
    assert!(page.tells(t().common.notices.not_connected));
}

#[test]
fn of_five_hundred_runs_only_those_in_view_are_built() {
    let one = |at: i64, now: i64| {
        let (trigger, outcome) = if at % 5 == 0 { (NIGHTLY, "failed") } else { (HOOK, "skipped") };
        run(&format!("r{at}"), trigger, now - at * DAY / 50, outcome, json!({}))
    };
    let mut page = Page::open(|now| (0..500).map(|at| one(at, now)).collect());
    let built = |page: &Page| (0..500).filter(|at| page.there(&format!("run-r{at}"))).count();
    page.click("auto-view-history");
    assert!((10..60).contains(&built(&page)), "{}", built(&page));
    assert!(page.tells("Today") && page.there("run-r0") && !page.there("run-r499"));
    page.click("auto-history-failed");
    assert_eq!(page.rt.state.automations.lines.iter().filter(|line| matches!(line, super::Line::Run { .. })).count(), 100);
    assert!(page.there("run-r5") && !page.there("run-r1"));
    page.click("run-r5-name");
    assert!(page.rt.state.automations.view == View::List && page.rt.state.automations.all_runs, "every run of the one picked");
    assert!((10..60).contains(&built(&page)), "{}", built(&page));
    page.rt.set_wheel_glide(false);
    let [x, y, w, h] = page.at("auto-body");
    for _ in 0..30 {
        page.rt.wheel(x + w / 2.0, y + h / 2.0, -400.0);
        page.draw();
    }
    assert!(page.there("run-r495"), "the last one is reached");
    page.click("auto-view-list");
    assert!(page.tells("2 active") && page.there(&format!("auto-{NIGHTLY}")));
}

#[test]
fn an_automation_is_turned_off_and_all_are_paused() {
    let mut page = Page::open(|_| vec![]);
    page.click(&format!("auto-{NIGHTLY}-on"));
    let said = page.said();
    assert_eq!((&said[0]["t"], &said[0]["id"], &said[0]["trigger"]["enabled"], said.len()), (&json!("saveTrigger"), &json!(NIGHTLY), &json!(false), 1));
    assert_eq!(said[0]["trigger"]["prompt"], "Look at the logs");

    page.click("auto-page-trigger");
    page.click("auto-pause-all");
    assert_eq!(page.said(), [json!({ "t": "preferences", "preferences": { "automataPaused": true } })]);
    page.hears(&json!({ "t": "preferences", "preferences": { "automataPaused": true } }));
    assert!(page.there("auto-paused") && page.tells(t().automata.board.all_paused_short));
    page.click("auto-resume");
    assert_eq!(page.said(), [json!({ "t": "preferences", "preferences": { "automataPaused": false } })]);
}

#[test]
fn nothing_is_written_over_what_was_saved_while_the_server_was_away() {
    let mut page = Page::open(|_| vec![]);
    page.cut();
    page.click(&format!("auto-{NIGHTLY}-on"));
    assert!(page.tells(t().common.notices.not_connected));
    page.click("auto-run-now");
    page.up.store(true, Ordering::SeqCst);
    page.hello(&[]);
    page.click(&format!("auto-{NIGHTLY}-on"));
    assert!(page.said().iter().all(|one| one["t"] != "saveTrigger" && one["t"] != "runTrigger"), "the automations are not said again yet");
    page.triggers(&three(), &[], json!({}));
    page.click(&format!("auto-{NIGHTLY}-on"));
    assert_eq!(page.said().last().expect("a message")["t"], "saveTrigger");
}

#[test]
fn a_deletion_is_confirmed_from_the_panel_and_a_row_has_its_menu() {
    let mut page = Page::open(|_| vec![]);
    page.click("auto-more-trigger");
    page.click("auto-delete");
    assert_eq!(page.said(), Vec::<Value>::new());
    assert!(page.tells(t().common.sure.automation));
    page.key(Key::Escape);
    assert!(!page.tells(t().common.sure.automation));
    page.click("auto-more-trigger");
    page.click("auto-delete");
    page.click("sure-yes");
    assert_eq!(page.said(), [json!({ "t": "deleteTrigger", "id": NIGHTLY })]);

    page.menu(&format!("auto-{HOOK}"));
    page.click("auto-run");
    assert_eq!(page.said(), [json!({ "t": "runTrigger", "id": HOOK })]);
    let clipboard = rune::clipboard::memory();
    page.rt.use_clipboard(&clipboard);
    page.menu(&format!("auto-{HOOK}"));
    page.click("auto-hook");
    assert_eq!(clipboard.text().map(|text| text.to_string()).unwrap_or_default(), format!("http://127.0.0.1:1/hooks/{HOOK}/key"));
    page.menu(&format!("auto-{HOOK}"));
    page.click("auto-edit");
    assert_eq!(editing(&page.rt.state), Some(&Editing { id: Some(HOOK.into()), test: false }));
    assert!(!page.there("auto-side"));
    page.triggers(&three()[..1], &[], json!({}));
    assert_eq!(editing(&page.rt.state), None, "it was deleted meanwhile");
}

#[test]
fn the_rows_are_filtered_and_sorted() {
    let mut page = Page::open(|now| vec![run("r1", HOOK, now, "missed", json!({}))]);
    let top = |page: &Page, id: &str| page.at(&format!("auto-{id}"))[1];
    assert!(top(&page, NIGHTLY) < top(&page, HOOK) && top(&page, HOOK) < top(&page, CHECKS), "the next to start first, the paused last");
    page.click("auto-sort-trigger");
    page.click("auto-sort-option-name");
    assert!(top(&page, CHECKS) < top(&page, HOOK) && top(&page, HOOK) < top(&page, NIGHTLY));
    page.click("auto-filter-check");
    assert!(page.there(&format!("auto-{HOOK}")) && !page.there(&format!("auto-{NIGHTLY}")));
    page.triggers(&three(), &[], json!({}));
    assert!(page.tells(t().common.empty.automata_filtered.title));
}

#[test]
fn a_narrow_window_shows_the_list_or_the_one_picked() {
    let mut page = Page::sized((900.0, 900.0), |_| vec![]);
    assert!(page.there("auto-rows") && !page.there("auto-side"));
    page.click(&format!("auto-{HOOK}-name"));
    assert!(!page.there("auto-rows") && page.there("auto-side") && page.tells(t().automata.board.detail.waiting_hook));
    page.click("auto-back");
    assert!(page.there("auto-rows") && !page.there("auto-side"));
}

#[test]
fn the_panel_keeps_its_width_beside_the_list() {
    // the frame of the panel takes one point of its width, for the hairline
    for (window, side) in [(1440.0, 376.0 - 1.0), (1000.0, 336.0 - 1.0)] {
        let mut page = Page::sized((window, 900.0), |_| vec![]);
        page.click(&format!("auto-{NIGHTLY}-name"));
        assert!((page.at("auto-side")[2] - side).abs() < 0.5, "{window}: {}", page.at("auto-side")[2]);
    }
}

#[test]
fn what_starts_reads_well_with_and_without_a_model() {
    let mut page = Page::open(|_| vec![]);
    page.click(&format!("auto-{NIGHTLY}-name"));
    assert!(page.tells("\"A Sonnet session\""));
    page.triggers(&[trigger(NIGHTLY, "Nightly", json!({ "model": "" }))], &[], json!({}));
    assert!(page.tells("\"A Claude session\""), "{}", page.tree());
}

#[test]
fn it_opens_on_a_new_one_and_shows_it_once_made() {
    let mut page = Page::new((1440.0, 900.0));
    page.triggers(&[], &[], json!({}));
    page.rt.update(|app, tx| app.act(tx, |desk| desk.open_automata(true, None, None, true)));
    page.draw();
    assert_eq!(editing(&page.rt.state), Some(&Editing { id: None, test: false }));
    page.rt.update(|app, _| super::edit(app, None));
    page.draw();
    assert!(page.tells(t().common.empty.automata.title));
    page.click("auto-first");
    page.triggers(&three()[..1], &[], json!({}));
    assert!(editing(&page.rt.state).is_none() && page.there("auto-side"));
}

const LOGGED: &str = "0a1b2c3d-0000-4000-8000-000000000001";

fn outside(runs: &[(&str, &str)]) -> Value {
    let one = |(id, status): &(&str, &str)| json!({ "id": id, "sessionId": LOGGED, "cwd": "/Users/ada/app", "status": status, "startedAt": 0, "endedAt": 60_000, "role": "code-reviewer", "task": format!("Task {id}") });
    let running: Vec<Value> = runs.iter().filter(|(_, status)| *status == "running").map(one).collect();
    let recent: Vec<Value> = runs.iter().filter(|(_, status)| *status != "running").map(one).collect();
    json!({ "t": "automata", "state": { "folder": "ok", "running": running, "recent": recent, "roles": [{ "name": "code-reviewer", "description": "Reads the change", "model": "opus" }], "agents": {} } })
}

#[test]
fn the_runs_of_another_program_are_read_with_their_thread() {
    let mut page = Page::open(|_| vec![]);
    assert!(!page.there("auto-view-outside"));
    page.hears(&outside(&[("run-2", "running"), ("run-1", "failed")]));
    page.click("auto-view-outside");
    assert_eq!(page.said(), [json!({ "t": "automatonLog", "runId": "run-2" })], "the first one, its thread asked for");
    assert!(page.tells("Code reviewer") && page.tells("Reads the change") && page.tells("~/app") && page.there("outside-loading"));
    let event = |seq: u64, ev: Value| json!({ "seq": seq, "at": 0, "ev": ev });
    let events = [event(1, json!({ "k": "start", "text": "Read it" })), event(2, json!({ "k": "say", "who": "chef", "text": "The **second** test is red" }))];
    page.hears(&json!({ "t": "automatonLog", "runId": "run-2", "events": events, "truncated": true }));
    assert!(page.tells("Read it") && page.tells("test is red") && page.tells(t().automata.runs.truncated));
    page.hears(&json!({ "t": "automatonEvents", "runId": "run-2", "events": [event(3, json!({ "k": "say", "who": "chef", "text": "Fixed" }))] }));
    assert!(page.tells("Fixed"));

    page.cut();
    page.up.store(true, Ordering::SeqCst);
    page.hello(&[]);
    page.hears(&outside(&[("run-2", "running"), ("run-1", "failed")]));
    assert!(page.said().contains(&json!({ "t": "automatonLog", "runId": "run-2" })), "asked again, or it would stay as it was");

    page.click("outside-run-1");
    assert_eq!(page.said(), [json!({ "t": "automatonLog", "runId": "run-1" })]);
    assert!(!page.tells("Fixed"));
}

#[test]
fn without_its_folder_the_outside_view_says_why() {
    let mut page = Page::open(|_| vec![]);
    page.hears(&json!({ "t": "preferences", "preferences": { "automataFolder": "/Users/ada/runs" } }));
    page.hears(&json!({ "t": "automata", "state": { "folder": "missing", "running": [], "recent": [], "roles": [], "agents": {} } }));
    page.click("auto-view-outside");
    assert!(page.tells(&(t().automata.runs.missing)("~/runs")));
}

#[test]
fn a_linked_key_that_no_longer_works_is_said_on_its_automation() {
    let mut page = Page::open(|_| vec![]);
    let link = |more| with(json!({ "name": "SHOP_KEY", "scope": "all" }), more);
    page.triggers(&three(), &[], json!({ "links": { NIGHTLY: [link(json!({}))] } }));
    assert!(!page.there("auto-keys-broken"));
    page.triggers(&three(), &[], json!({ "links": { NIGHTLY: [link(json!({ "problem": "gone" }))] } }));
    assert!(page.there("auto-keys-broken") && page.tells(&(t().automata.triggers.fields.link_broken)(&["SHOP_KEY".to_owned()])));
    page.click(&format!("auto-{HOOK}-name"));
    assert!(!page.there("auto-keys-broken"), "the other one has all its keys");
}

#[test]
fn the_rows_wear_their_points_of_light() {
    let mut page = Page::open(|_| vec![]);
    let light = |id: &str| format!("auto-light-{id}");
    assert!(page.there(&light(NIGHTLY)) && page.there(&light(HOOK)));
    assert!(!page.there(&light(CHECKS)), "a script alone has the terminal");
    page.hears(&json!({ "t": "mods", "mods": [{ "id": "m1", "name": "Coffee", "icon": "coffee", "trigger": HOOK }] }));
    assert!(!page.there(&light(HOOK)), "one of a mod has the mod's own mark");
    page.triggers(&[], &[], json!({}));
    assert!(page.there("auto-empty-halo") && page.there("auto-first"));
}

/// Its icon alone is dimmed.
#[test]
fn a_paused_automation_is_written_in_the_muted_colour() {
    let page = Page::open(|_| vec![]);
    let c = page.rt.state.look.theme.colors;
    assert!(inks(&page.rt, "Nightly").contains(&(c.text, 1.0)));
    assert_eq!(inks(&page.rt, "Checks"), [(c.text_muted, 1.0)]);
    assert!(page.rt.elements().iter().any(|one| one.opacity == 0.5), "its tile");
}
