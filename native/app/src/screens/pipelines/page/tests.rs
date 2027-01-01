use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime};
use rune_kit::headless::node_graph::node_el_key;
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol::{self, TeamInput};
use snowkite_core::words::{self, t};

use super::{PipelinesPage, change, draft};
use crate::kit::frames::TILES;
use crate::{Place, Snowkite};

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(PipelinesPage::view, app, cx)
}

struct Page {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn team(id: &str, name: &str) -> Value {
    let member = json!({ "id": "dev", "name": "Builder", "job": "Builds", "command": "", "prompt": "", "model": "", "effort": "", "after": [] });
    json!({ "id": id, "createdAt": 1, "name": name, "note": "", "cwd": "/work", "permissionMode": "auto",
        "lead": { "name": "Lena", "prompt": "", "model": "", "effort": "" }, "members": [member] })
}

fn run(id: &str, team: &str, at: f64, more: Value) -> Value {
    let mut run = json!({ "id": id, "teamId": team, "teamName": "Release", "at": at, "task": format!("task {id}"), "leadSessionId": "lead",
        "members": [{ "memberId": "dev", "name": "Builder", "step": "started" }] });
    for (key, value) in more.as_object().expect("an object") {
        run[key] = value.clone();
    }
    run
}

fn account(id: &str, name: &str, logged_in: bool) -> Value {
    json!({ "id": id, "name": name, "loggedIn": logged_in })
}

const ONE: &str = "team00000001";
const TWO: &str = "team00000002";

impl Page {
    fn new(size: (f32, f32)) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut spec = AppSpec::<Snowkite>::without_init("Pipelines", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = crate::theme::sizes::FONTS;
        spec.families = crate::theme::sizes::FAMILIES;
        let mut rt = spec.with_state(Snowkite::new(outbox, news, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        let mut page = Self { rt, up, sent };
        page.hears(&json!({ "t": "hello", "sessions": [{ "id": "lead", "cwd": "/work", "state": "wait", "turns": 1, "createdAt": 0 }], "roots": ["/work"] }));
        page
    }

    /// Two pipelines, their page open.
    fn open() -> Self {
        Self::open_in((1200.0, 800.0))
    }

    fn open_in(size: (f32, f32)) -> Self {
        let mut page = Self::new(size);
        page.teams(&[team(ONE, "Release"), team(TWO, "Weekly news")], &[]);
        page.rt.update(|app, tx| app.act(tx, |desk| desk.open_teams(true, None)));
        page.draw();
        page.said();
        page
    }

    /// The first of the two over the page.
    fn opened() -> Self {
        let mut page = Self::open();
        page.click(&format!("pipe-{ONE}"));
        page
    }

    /// The tab of the runs, with these.
    fn runs(runs: &[Value]) -> Self {
        let mut page = Self::open();
        page.teams(&[team(ONE, "Release"), team(TWO, "Weekly news")], runs);
        page.click("pipes-view-runs");
        page
    }

    fn teams(&mut self, teams: &[Value], runs: &[Value]) {
        self.hears(&json!({ "t": "teams", "state": { "teams": teams, "runs": runs } }));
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

    fn wait(&mut self, seconds: f64) {
        self.rt.frame(seconds);
        self.draw();
    }

    fn there(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    fn click(&mut self, key: &str) {
        let found = self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting);
        let [x, y, w, h] = found.unwrap_or_else(|| panic!("{key} is not drawn")).rect;
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.draw();
    }

    fn key(&mut self, key: Key, shift: bool) {
        self.rt.key(KeyEvent { key, mods: Mods { shift, ..Mods::default() } });
        self.draw();
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
        }
        self.draw();
    }

    /// What was sent since the last time, but the questions the page asks by itself.
    fn said(&self) -> Vec<Value> {
        let said = self.sent.try_iter().map(|one| serde_json::from_str::<Value>(&one).expect("a message"));
        said.filter(|one| !["directories", "seen"].contains(&one["t"].as_str().unwrap_or_default())).collect()
    }

    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    fn draft(&self, id: &str) -> TeamInput {
        draft(&self.rt.state, id).expect("a draft").clone()
    }
}

#[test]
fn a_launch_takes_a_task_or_none_and_the_account_picked() {
    let mut page = Page::opened();
    page.click("pipe-launch-button");
    page.key(Key::Enter, false);
    assert_eq!(page.said(), [json!({ "t": "launchTeam", "id": ONE, "task": "", "account": "" })]);
    page.teams(&[team(ONE, "Release"), team(TWO, "Weekly news")], &[run("run000000001", ONE, 5.0, json!({}))]);
    page.teams(&[team(ONE, "Release"), team(TWO, "Weekly news")], &[run("run000000001", ONE, 5.0, json!({}))]);
    assert!(page.rt.state.state.desk.ui().teams_open && page.there("run-view"), "the page stays, and shows the run");
    page.click("run-back");
    assert!(page.there("pipe-views-runs") && page.there("run-run000000001"), "then the runs of this pipeline");

    let mut page = Page::opened();
    page.hears(&json!({ "t": "accounts", "accounts": [account("", "", true), account("abcd1234", "Side", true), account("abcd5678", "Out", false)] }));
    page.click("pipe-launch-button");
    page.types("line");
    page.key(Key::Enter, true);
    page.types("two");
    page.click("pipe-account-launch-trigger");
    assert!(page.tree().contains(t().teams.account_default));
    page.click("account-abcd1234");
    assert!(page.there("pipe-task"), "picking an account does not close the launch");
    page.click("pipe-go");
    assert_eq!(page.said(), [json!({ "t": "launchTeam", "id": ONE, "task": "line\ntwo", "account": "abcd1234" })]);
}

#[test]
fn an_account_claude_refuses_cannot_launch_until_it_signs_in_again() {
    let mut page = Page::opened();
    let side = |expired: bool| json!({ "id": "abcd1234", "name": "Side", "loggedIn": true, "email": "side@example.com", "expired": expired });
    page.hears(&json!({ "t": "accounts", "accounts": [account("", "", true), side(true)] }));
    page.click("pipe-launch-button");
    page.click("pipe-account-launch-trigger");
    assert!(page.tree().contains(t().common.accounts.expired) && !page.tree().contains("side@example.com"));
    page.click("account-abcd1234");
    page.key(Key::Escape, false);
    page.click("pipe-go");
    assert_eq!(page.said(), [json!({ "t": "launchTeam", "id": ONE, "task": "", "account": "" })]);
}

#[test]
fn a_task_the_server_would_cut_is_kept_and_said() {
    let mut page = Page::opened();
    page.click("pipe-launch-button");
    let long = "a".repeat(20_001);
    page.rt.update(|app, _| app.pipelines.details.get_mut(ONE).expect("a detail").task.replace_text(&long));
    page.click("pipe-go");
    assert_eq!(page.said(), Vec::<Value>::new());
    assert!(page.tree().contains(&(t().common.notices.too_long)(20_000.0)));
    page.rt.update(|app, _| app.pipelines.details.get_mut(ONE).expect("a detail").task.replace_text(&long[1..]));
    page.click("pipe-go");
    assert_eq!(page.said()[0]["task"].as_str().map(str::len), Some(20_000));
}

#[test]
fn a_task_is_not_lost_when_the_launch_fails() {
    let mut page = Page::opened();
    page.click("pipe-launch-button");
    page.types("ship it");
    page.cut();
    page.click("pipe-go");
    assert!(page.there("pipe-task") && page.tree().contains(t().teams.no_server));

    let mut page = Page::opened();
    page.click("pipe-launch-button");
    page.types("ship it");
    page.click("pipe-go");
    page.hears(&json!({ "t": "teamError", "error": "folder" }));
    assert!(page.tree().contains(t().teams.errors.folder), "the launch is still open and says why");
    assert_eq!(page.rt.state.pipelines.details[ONE].task.text, "ship it");
    page.click("pipe-go");
    page.teams(&[team(ONE, "Release")], &[run("run000000001", ONE, 5.0, json!({}))]);
    assert_eq!(page.rt.state.pipelines.details.get(ONE).map_or("", |detail| detail.task.text.as_str()), "", "launched: it is of no more use");
}

#[test]
fn a_pipeline_is_deleted_after_a_question_that_names_what_goes_with_it() {
    let mut page = Page::opened();
    page.click("pipe-more-trigger");
    page.click("remove");
    assert!(page.tree().contains(&(t().teams.remove_question)("Release")) && page.tree().contains(t().teams.remove_text));
    page.click("pipe-remove-no");
    assert!(!page.there("pipe-remove-yes"));
    assert_eq!(page.said(), Vec::<Value>::new());

    page.click("pipe-more-trigger");
    page.click("remove");
    page.click("pipe-remove-yes");
    assert_eq!(page.said(), [json!({ "t": "deleteTeam", "id": ONE })]);
    page.teams(&[team(TWO, "Weekly news")], &[]);
    assert!(!page.there("pipe-remove-yes") && !page.there(&format!("pipe-{ONE}")));
    assert!(page.there(&format!("pipe-{TWO}")), "the page shows those left");
}

#[test]
fn a_right_click_launches_duplicates_and_deletes_the_row_it_is_on() {
    let mut page = Page::open();
    let row = |page: &mut Page| {
        let [x, y, ..] = page.rt.presented(&format!("pipe-{TWO}")).expect("a row").0;
        page.rt.secondary_down(x + 8.0, y + 8.0);
        page.rt.secondary_up(x + 8.0, y + 8.0);
        page.draw();
    };
    row(&mut page);
    page.click("duplicate");
    let said = page.said();
    assert_eq!((said[0]["t"].as_str(), said[0].get("id"), said[0]["team"]["name"].as_str()), (Some("saveTeam"), None, Some("Weekly news (copy)")));
    row(&mut page);
    page.click("remove");
    assert!(page.tree().contains(&(t().teams.remove_question)("Weekly news")));
    page.click("pipe-remove-no");
    page.click("pipe-back");
    row(&mut page);
    page.click("launch");
    page.key(Key::Enter, false);
    assert_eq!(page.said()[0]["id"], TWO);
}

#[test]
fn a_new_name_is_saved_by_itself() {
    let mut page = Page::opened();
    page.click("pipe-name");
    page.types("X");
    assert_eq!(page.said(), Vec::<Value>::new());
    page.wait(0.6);
    let said = page.said();
    assert_eq!((said.len(), said[0]["id"].as_str(), said[0]["team"]["name"].as_str()), (1, Some(ONE), Some("ReleaseX")));
}

#[test]
fn a_draft_that_cannot_be_saved_waits_for_the_server_and_is_never_dropped() {
    let mut page = Page::opened();
    page.click("pipe-name");
    page.types("X");
    page.cut();
    page.click("pipe-back");
    page.click(&format!("pipe-{ONE}"));
    assert_eq!(page.draft(ONE).name, "ReleaseX");
    page.rt.update(|app, tx| app.act(tx, |desk| desk.open_teams(false, None)));
    page.draw();
    page.up.store(true, Ordering::SeqCst);
    page.hears(&json!({ "t": "hello", "sessions": [], "roots": ["/work"] }));
    page.wait(0.1);
    let saved: Vec<Value> = page.said().into_iter().filter(|said| said["t"] != "tools").collect();
    assert_eq!(saved[0]["team"]["name"], "ReleaseX", "sent when the server is back, the page being closed");
}

#[test]
fn what_another_window_saves_takes_the_place_of_the_draft() {
    let mut page = Page::opened();
    page.teams(&[team(ONE, "Elsewhere"), team(TWO, "Weekly news")], &[]);
    assert_eq!(page.draft(ONE).name, "Elsewhere");
    page.wait(0.6);
    assert_eq!(page.said(), Vec::<Value>::new());
}

#[test]
fn a_pipeline_is_made_once_it_has_what_it_needs() {
    let mut page = Page::open();
    page.click("pipe-new");
    page.click("pipe-create");
    assert!(page.tree().contains(t().teams.errors.name));
    assert_eq!(page.rt.presented_focus_key(), Some("pipe-create"), "the keyboard stays where it was");
    page.click("pipe-name");
    page.types("Mine");
    let input = TeamInput { lead: protocol::TeamLead { name: "Lena".into(), ..Default::default() }, ..page.draft("") };
    page.rt.update(|app, tx| change(app, "", input, None, tx));
    page.draw();
    page.click("pipe-back");
    page.click("pipe-new");
    assert_eq!(page.draft("").name, "Mine", "what was begun is still there");
    page.click("pipe-create");
    let said = page.said();
    assert_eq!((said[0]["t"].as_str(), said[0]["team"]["name"].as_str(), said[0]["team"]["cwd"].as_str()), (Some("saveTeam"), Some("Mine"), Some("/work")));
    page.teams(&[team("team00000003", "Mine"), team(ONE, "Release")], &[]);
    assert!(draft(&page.rt.state, "team00000003").is_some() && draft(&page.rt.state, "").is_none());
}

#[test]
fn an_agent_is_asked_to_change_the_pipeline_shown() {
    let mut page = Page::opened();
    page.click("pipe-describe");
    page.types("faster");
    page.key(Key::Enter, false);
    let said = page.said();
    assert_eq!((said[0]["t"].as_str(), said[0]["options"]["cwd"].as_str()), (Some("create"), Some("/work")));
    assert!(said[0]["options"]["text"].as_str().is_some_and(|text| text.contains(ONE) && text.ends_with("faster")));
    assert!(page.tree().contains(t().teams.describe.busy));
}

/// The folder was never trusted: the question comes, and "Trust" asks again for this, not for an earlier session.
#[test]
fn a_pipeline_described_in_a_folder_not_trusted_yet_is_asked_again_as_it_was() {
    let mut page = Page::opened();
    let earlier = protocol::SessionOptions { cwd: "/work/earlier".into(), extras: protocol::SessionExtras { text: Some("an earlier prompt".into()), ..Default::default() } };
    page.rt.update(|app, tx| assert!(app.act(tx, |desk| desk.create(earlier, None))));
    page.draw();
    page.said();
    page.click("pipe-describe");
    page.types("faster");
    page.key(Key::Enter, false);
    let asked = page.said();
    page.hears(&json!({ "t": "trustNeeded", "cwd": "/work", "code": { "hooks": ["a"] } }));
    assert_eq!(page.rt.state.state.desk.ui().trust.as_ref().map(|trust| trust.cwd.as_str()), Some("/work"), "the question shows");
    page.rt.update(|app, tx| {
        let effects = app.state.answer_trust(Some(protocol::Trust::Folder));
        app.apply(effects, tx);
    });
    page.draw();
    let mut again = asked[0].clone();
    again["options"]["trust"] = "folder".into();
    assert_eq!(page.said(), [again]);
}

#[test]
fn the_runs_are_listed_with_what_they_are_at_and_one_thing_to_do() {
    let member = |step: &str| json!([{ "memberId": "dev", "name": "Builder", "step": step }]);
    let day = 86_400_000.0;
    let now = super::clock();
    let mut page = Page::runs(&[
        run("rundone00001", ONE, now - 1000.0, json!({ "ended": true, "members": member("done") })),
        run("runwork00001", TWO, now - 3.0 * day, json!({})),
        run("runasks00001", ONE, now - 4.0 * day, json!({ "members": member("ready") })),
        run("runbroken001", ONE, now - 5.0 * day, json!({ "ended": true, "error": "No folder", "task": "" })),
    ]);
    let top = |page: &Page, id: &str| page.middle(&format!("run-{id}")).1;
    let order = ["runasks00001", "runwork00001", "rundone00001", "runbroken001"].map(|id| top(&page, id));
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "those that wait for the user, those under way, then the days: {order:?}");
    let (tree, words) = (page.tree(), &t().teams);
    let said = [words.page.runs.now, "No folder", words.run.no_task, &(words.list.progress.go)("Builder"), &(words.pipes.progress)(1.0, 1.0), words.page.runs.states.ask];
    assert!(said.iter().all(|said| tree.contains(said)), "{said:?}");
    page.click("run-runasks00001-go");
    assert_eq!(page.said(), [json!({ "t": "approveTeamMember", "runId": "runasks00001", "memberId": "dev" })]);
    page.click("run-runwork00001-more-trigger");
    page.click("run-end");
    page.click("run-rundone00001-more-trigger");
    page.click("run-reopen");
    assert_eq!(page.said(), [json!({ "t": "stopTeamRun", "runId": "runwork00001" }), json!({ "t": "reopenTeamRun", "runId": "rundone00001" })]);
    page.click("runs-search");
    page.types("weekly");
    assert!(!page.there("run-runwork00001"), "its name is the one it ran under");
}

#[test]
fn a_run_opens_live_and_gives_the_go_and_the_conversation() {
    let mut page = Page::runs(&[run("runasks00001", ONE, super::clock(), json!({ "members": [{ "memberId": "dev", "name": "Builder", "step": "ready" }] }))]);
    page.click("run-runasks00001");
    assert!(page.there("run-view") && page.there("run-flow-dev") && !page.there("run-runasks00001"));
    page.click("run-flow-go-dev");
    assert_eq!(page.said()[0]["t"], "approveTeamMember");
    page.key(Key::Escape, false);
    assert!(page.there("run-runasks00001"), "Escape goes back to them");
    page.click("run-runasks00001");
    page.click("run-talk");
    let desk = &page.rt.state.state.desk;
    assert!(!desk.ui().teams_open && desk.shown().iter().any(|id| id == "lead"));
}

#[test]
fn with_no_run_yet_there_are_pipelines_to_launch() {
    let mut page = Page::runs(&[]);
    assert!(page.tree().contains(t().teams.page.runs.none) && page.there("pipe-template-ticket"));
    page.click(&format!("pipe-{ONE}"));
    assert!(page.there("pipe-task"), "picked there, it asks for the task at once");
}

/// Two by two, as wide as each other, whatever they hold.
#[test]
fn the_cards_are_all_as_large() {
    let mut page = Page::new((1200.0, 800.0));
    let mut crowd = team(TWO, "A crowd");
    let member = |at: usize| json!({ "id": format!("m{at}"), "name": format!("Agent {at}"), "job": "", "command": "", "prompt": "", "model": "", "effort": "", "after": [] });
    crowd["members"] = (1..=8).map(member).collect();
    page.teams(&[team(ONE, "Release"), crowd], &[]);
    page.rt.update(|app, tx| app.act(tx, |desk| desk.open_teams(true, None)));
    page.draw();
    let rect = |key: &str| page.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0;
    let ([x, y, w, h], [x2, y2, w2, h2]) = (rect(&format!("pipe-{ONE}")), rect(&format!("pipe-{TWO}")));
    assert!((w - w2).abs() < 1.0 && (h - h2).abs() < 1.0 && (y - y2).abs() < 1.0 && (x2 - x - w - TILES).abs() < 1.5, "{:?} {:?}", [x, y, w, h], [x2, y2, w2, h2]);
    let [left, top, wide, high] = rect(&format!("pipe-{TWO}-flow"));
    let middle = (left + wide / 2.0, top + high / 2.0);
    for at in 1..=8 {
        let [mx, my, mw, mh] = rect(&format!("pipe-{TWO}-flow-m{at}"));
        assert!(mx >= left && mx + mw <= left + wide && my >= top - 0.5 && my + mh <= top + high + 0.5, "agent {at} is out of its card");
    }
    assert!((middle.0 - (x2 + w2 / 2.0)).abs() < 1.5);
}

/// The three are not as long: each takes what its words need.
#[test]
fn what_becomes_of_the_sessions_is_written_whole() {
    let page = Page::opened();
    let width = |key: &str| page.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0[2];
    assert!(width("pipe-spawned-close") > width("pipe-spawned-hide") + 10.0, "{} and {}", width("pipe-spawned-close"), width("pipe-spawned-hide"));
}

/// A step's script says which keys it needs: only their names are known here, and only their names can be read.
#[test]
fn no_key_is_ever_written_on_the_page() {
    let mut page = Page::opened();
    let mut scripted = team(ONE, "Release");
    scripted["members"][0]["script"] = json!({ "command": "npm test", "minutes": 10, "keys": ["API_TOKEN"], "secret": "made-up-value" });
    page.teams(&[scripted], &[]);
    page.click("pipe-launch-button");
    assert!(!page.tree().contains("made-up-value"));
    page.key(Key::Enter, false);
    assert_eq!(page.said(), [json!({ "t": "launchTeam", "id": ONE, "task": "", "account": "" })]);
}

#[test]
fn a_narrow_window_shows_the_list_or_the_pipeline() {
    let mut page = Page::new((900.0, 800.0));
    page.teams(&[team(ONE, "Release")], &[run("run000000001", ONE, 5.0, json!({ "ended": true }))]);
    page.rt.update(|app, tx| app.act(tx, |desk| desk.open_teams(true, None)));
    page.draw();
    assert!(page.there(&format!("pipe-{ONE}")) && !page.there("pipe-launch-button"));
    page.click(&format!("pipe-{ONE}"));
    assert!(!page.there(&format!("pipe-{ONE}")) && page.there("pipe-launch-button"));
    page.click("pipe-views-runs");
    assert!(page.tree().contains("Task run000000001"));
    page.click("pipe-back");
    assert!(page.there(&format!("pipe-{ONE}")));
}

#[test]
fn with_no_pipeline_the_page_has_whole_ones_to_take() {
    let mut page = Page::new((1200.0, 800.0));
    page.rt.update(|app, tx| app.act(tx, |desk| desk.open_teams(true, None)));
    page.draw();
    page.said();
    assert!(page.there("pipe-ask") && t().teams.templates.iter().all(|template| page.there(&format!("pipe-template-{}", template.id))));
    page.click("pipe-template-ticket");
    assert!(page.there("pipe-create") && page.draft("").members.len() == 6);
    assert_eq!(page.said(), Vec::<Value>::new(), "nothing is created yet");
    page.click("pipe-create");
    let said = page.said();
    assert_eq!((said[0]["t"].as_str(), said[0]["team"]["members"].as_array().map(Vec::len)), (Some("saveTeam"), Some(6)));
}

#[test]
fn a_template_names_no_agent_and_follows_the_one_of_the_user() {
    let mut page = Page::new((1200.0, 800.0));
    page.hears(&json!({ "t": "hello", "sessions": [], "roots": ["/work"], "preferences": { "defaultProvider": "codex", "model": "opus" }, "workerStatus": { "codex": "ready" } }));
    page.rt.update(|app, tx| app.act(tx, |desk| desk.open_teams(true, None)));
    page.draw();
    page.said();
    page.click("pipe-ask");
    page.types("Ship it");
    page.key(Key::Enter, false);
    let asked = page.said();
    assert_eq!(
        (asked[0]["t"].as_str(), asked[0]["options"].get("model"), asked[0]["options"].get("provider")),
        (Some("create"), None, None),
        "the server picks the agent: {asked:?}"
    );
    page.click("pipe-template-bugs");
    let draft = page.draft("");
    assert!(draft.lead.model.is_empty() && draft.lead.provider.is_none());
    assert!(draft.members.iter().all(|member| member.provider.is_none() && member.model.is_empty()));
}

#[test]
fn what_is_looked_for_is_found_among_the_pipelines() {
    let mut page = Page::open();
    page.click("pipe-search");
    page.types("weekly");
    assert!(!page.there(&format!("pipe-{ONE}")) && page.there(&format!("pipe-{TWO}")) && !page.there("pipe-template-ticket"));
    page.types("zzz");
    assert!(page.tree().contains(t().teams.page.none_found));
}

#[test]
fn the_settings_stay_beside_the_canvas_and_slide_over_it_where_there_is_no_room() {
    let mut page = Page::opened();
    assert!(page.there("pipe-panel") && !page.there("pipe-settings-open") && !page.there("pipe-settings-close"));
    page.key(Key::Escape, false);
    assert!(page.there("pipe-panel"));
    page.click("pipe-agent-dev");
    assert!(!page.there("pipe-panel") && page.there(&format!("text-{ONE}-prompt")), "an agent shows its fields in the same place");
    let back = page.rt.elements().into_iter().filter_map(|one| one.key.map(|key| key.to_string())).find(|key| key.ends_with("-back") && key.contains(ONE)).expect("the way back");
    page.click(&back);
    assert!(page.there("pipe-panel"));

    let mut page = Page::new((900.0, 800.0));
    page.teams(&[team(ONE, "Release")], &[]);
    page.rt.update(|app, tx| app.act(tx, |desk| desk.open_teams(true, None)));
    page.draw();
    page.click(&format!("pipe-{ONE}"));
    assert!(!page.there("pipe-panel"));
    page.click("pipe-settings-open");
    assert!(page.there("pipe-panel"));
    page.click("pipe-settings-close");
    assert!(!page.there("pipe-panel"));
}

/// The tools over the canvas and the field that asks for a change, both seen and both answering the hand.
#[test]
fn the_zoom_and_the_field_share_the_canvas_whatever_the_window() {
    // the largest is what the page is compared at, the last the smallest the window goes to
    for size in [(1440.0, 900.0), (900.0, 600.0), (380.0, 520.0)] {
        let mut page = Page::new(size);
        page.teams(&[team(ONE, "Release")], &[]);
        page.rt.update(|app, tx| app.act(tx, |desk| desk.open_teams(true, None)));
        page.draw();
        if !page.there("pipe-launch-button") {
            page.click(&format!("pipe-{ONE}"));
        }
        page.wait(1.0);
        let rect = |page: &Page, key: &str| page.rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn at {size:?}")).0;
        let ([x, y, w, h], [left, top, wide, tall]) = (rect(&page, &format!("tools-{ONE}")), rect(&page, "pipe-describe-box"));
        assert!(x >= 0.0 && x + w <= size.0 && left >= 0.0 && left + wide <= size.0 && top + tall <= size.1, "out of the window at {size:?}");
        assert!(x + w <= left || left + wide <= x || y + h <= top || top + tall <= y, "one over the other at {size:?}: {:?} {:?}", [x, y, w, h], [left, top, wide, tall]);

        let card = node_el_key(&format!("flow-{ONE}"), &"dev".into());
        let before = rect(&page, &card)[2];
        page.click(&format!("zoom-out-{ONE}"));
        page.wait(1.0);
        assert!(rect(&page, &card)[2] < before, "the zoom does not answer at {size:?}");
        page.click("pipe-describe");
        page.types("Add a tester");
        page.said();
        page.key(Key::Enter, false);
        assert!(page.said().iter().any(|one| one.to_string().contains("Add a tester")), "the field does not answer at {size:?}");
    }
}

/// The canvas of the page and its settings are one draft: what is added by hand is what gets created.
#[test]
fn a_new_pipeline_has_its_canvas_and_creates_what_it_shows() {
    let mut page = Page::open();
    page.click("pipe-new");
    assert!(page.there("first-step"), "the place of the first agent");
    page.click("first-step");
    let new = crate::screens::pipelines::graph::NEW;
    let mut next = page.draft("");
    next.members.push(protocol::TeamMember { id: "dev".into(), name: "Dev".into(), ..Default::default() });
    page.rt.update(|app, tx| crate::screens::pipelines::graph::change(app, new, next, None, tx));
    page.draw();
    assert_eq!(page.draft("").members.len(), 1, "added on the canvas, kept by the page");
    page.rt.update(|app, tx| {
        let next = TeamInput { name: "Mine".into(), lead: protocol::TeamLead { name: "Lena".into(), ..Default::default() }, ..draft(app, "").expect("a draft").clone() };
        change(app, "", next, None, tx);
    });
    page.draw();
    let shown = crate::screens::pipelines::graph::draft(&page.rt.state, new).cloned();
    assert_eq!(shown.map(|one| (one.name, one.members.len())), Some(("Mine".to_owned(), 1)));
    page.click("pipe-create");
    let said = page.said();
    assert_eq!(said[0]["team"]["members"][0]["name"].as_str(), Some("Dev"));
}

/// A step added with the keys of the canvas, then the pipeline renamed in the settings: one draft, nothing undone.
#[test]
fn the_canvas_and_the_settings_of_a_saved_pipeline_keep_what_the_other_changed() {
    let mut page = Page::opened();
    let card = node_el_key(&format!("flow-{ONE}"), &"dev".into());
    page.click(&card);
    page.rt.key(KeyEvent { key: Key::Text("d".into()), mods: Mods { cmd: true, ..Mods::default() } });
    page.draw();
    page.wait(0.6);
    let said = page.said();
    assert_eq!((said.len(), said[0]["team"]["members"].as_array().map(Vec::len)), (1, Some(2)), "one save for one change: {said:?}");
    let mut saved = team(ONE, "Release");
    saved["members"] = said[0]["team"]["members"].clone();
    page.teams(&[saved, team(TWO, "Weekly news")], &[]);
    page.key(Key::Escape, false);
    page.click("pipe-name");
    page.types("X");
    page.wait(0.6);
    let said = page.said();
    assert_eq!((said.len(), said[0]["team"]["name"].as_str(), said[0]["team"]["members"].as_array().map(Vec::len)), (1, Some("ReleaseX"), Some(2)), "{said:?}");
    assert_eq!(crate::screens::pipelines::graph::draft(&page.rt.state, ONE).map(|one| one.name.as_str()), Some("ReleaseX"), "the canvas has the new name");
}

/// The other way round, and launched before anything was saved: what starts is what is shown.
#[test]
fn what_was_just_changed_on_one_side_is_in_what_the_other_sends() {
    let mut page = Page::opened();
    page.click("pipe-name");
    page.types("X");
    page.click(&node_el_key(&format!("flow-{ONE}"), &"dev".into()));
    page.rt.key(KeyEvent { key: Key::Text("d".into()), mods: Mods { cmd: true, ..Mods::default() } });
    page.draw();
    page.click("pipe-launch-button");
    page.key(Key::Enter, false);
    let said = page.said();
    assert_eq!(
        (said[0]["t"].as_str(), said[0]["team"]["name"].as_str(), said[0]["team"]["members"].as_array().map(Vec::len)),
        (Some("saveTeam"), Some("ReleaseX"), Some(2)),
        "{said:?}"
    );
    assert_eq!(said[1]["t"], "launchTeam", "{said:?}");
}

/// What is opened on the canvas takes the place of the settings, not a third column beside them.
#[test]
fn what_the_canvas_opens_takes_the_place_of_the_settings() {
    let mut page = Page::open();
    page.click("pipe-new");
    page.click("first-step");
    let search = page.rt.elements().into_iter().find(|one| one.key.as_deref() == Some("text-new-search")).expect("the agents to add");
    assert!(search.rect[0] > 1200.0 - 400.0, "in the column of the settings, not beside the canvas: {:?}", search.rect);
    assert!(!page.there("flow-beside"));
    assert!(!page.there("pipe-panel"), "the settings give up their place");
    // the first Escape leaves the text being typed, as on the canvas
    page.key(Key::Escape, false);
    page.key(Key::Escape, false);
    assert!(page.there("pipe-panel"), "and have it back");
}

#[test]
fn an_agent_to_take_or_written_up_is_saved_only_once_reviewed() {
    let mut page = Page::open();
    page.click("pipes-view-agents");
    page.click("agent-ready-security");
    assert!(page.there("role-keep") && page.tree().contains(t().teams.agents.review));
    page.click("role-name");
    page.types(" bis");
    page.wait(1.0);
    assert_eq!(page.said(), Vec::<Value>::new(), "nothing leaves before it is asked");
    page.click("role-keep");
    let said = page.said();
    assert_eq!((said.len(), said[0]["t"].as_str(), said[0]["agent"]["name"].as_str()), (1, Some("saveAgent"), Some("Security bis")));
    let mut made = said[0]["agent"].clone();
    (made["preset"], made["modified"]) = (false.into(), false.into());
    page.hears(&json!({ "t": "agents", "agents": [made] }));
    assert!(page.there("role") && !page.there("role-keep"), "then it is one of the library");
    page.key(Key::Escape, false);

    page.click("agent-ask");
    page.types("Reads the PRs");
    page.key(Key::Enter, false);
    let asked = page.said();
    assert!(asked[0]["options"]["text"].as_str().is_some_and(|text| text.ends_with("Reads the PRs") && !text.to_lowercase().contains("claude")));
    assert!(asked[0]["options"].get("provider").is_none() && asked[0]["options"].get("model").is_none());
    let session = |state: &str| json!({ "t": "session", "session": { "id": "w1", "cwd": "/work", "state": state, "hidden": true, "turns": 1, "createdAt": 1 } });
    page.hears(&session("work"));
    page.hears(&session("wait"));
    let answer = "{ \"name\": \"Reader\", \"role\": \"Reads\", \"prompt\": \"You read.\", \"skills\": [] }";
    page.said();
    page.hears(&json!({ "t": "log", "sessionId": "w1", "events": [{ "seq": 1, "at": 1, "ev": { "k": "say", "who": "chef", "text": answer } }] }));
    assert!(page.there("role-keep") && page.tree().contains("You read."));
    page.click("role-give-up");
    assert!(!page.there("role"));
    assert!(page.said().iter().all(|said| said["t"] != "saveAgent"));
}

fn filed(sections: &[(&str, &str)], placed: Value) -> Value {
    let sections: Vec<Value> = sections.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
    json!({ "sections": sections, "placed": placed })
}

impl Page {
    /// The server's answer to what was asked of the sections, which it gives back.
    fn files(&mut self) -> Value {
        let asked = self.said().pop().expect("a change of the sections");
        let sections = asked["preferences"]["automationSections"].clone();
        self.sections(&sections);
        sections
    }

    fn sections(&mut self, sections: &Value) {
        self.hears(&json!({ "t": "preferences", "preferences": { "automationSections": sections } }));
    }

    fn middle(&self, key: &str) -> (f32, f32) {
        let found = self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting);
        let [x, y, w, h] = found.unwrap_or_else(|| panic!("{key} is not drawn")).rect;
        (x + w / 2.0, y + h / 2.0)
    }

    fn drag(&mut self, from: &str, to: &str) {
        let ((x, y), (tx, ty)) = (self.middle(from), self.middle(to));
        self.rt.pointer_down(x, y);
        for step in 1..=6 {
            let part = step as f32 / 6.0;
            self.rt.pointer_move(x + (tx - x) * part, y + (ty - y) * part);
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.pointer_up(tx, ty);
        self.draw();
    }

    fn menu(&mut self, key: &str) {
        let (x, y) = self.middle(key);
        self.rt.secondary_down(x, y);
        self.rt.secondary_up(x, y);
        self.draw();
    }

    fn above(&self, first: &str, then: &str) -> bool {
        self.middle(first).1 < self.middle(then).1
    }
}

#[test]
fn the_pipelines_are_filed_in_the_sections_of_the_user() {
    let mut page = Page::open_in((1200.0, 1600.0));
    let (one, two) = (format!("pipe-{ONE}"), format!("pipe-{TWO}"));
    assert!(!page.there("filed-title-pro"));
    page.sections(&filed(&[("pro", "Pro"), ("home", "Home")], json!({ ONE: "pro" })));
    assert!(page.above(&two, "filed-title-pro") && page.above("filed-title-pro", &one), "those in no section come first");
    page.drag(&two, "filed-title-home");
    assert_eq!(page.files()["placed"], json!({ ONE: "pro", TWO: "home" }));
    assert!(page.above("filed-title-home", &two));
    page.drag("filed-title-home", "filed-title-pro");
    assert_eq!(page.files()["sections"][0]["id"], "home");
    page.click("filed-title-home");
    assert!(!page.there(&two) && page.there(&one), "a section folds");
    let kept = |key: &str| page.rt.state.state.desk.kept(key).cloned();
    assert_eq!((kept("pipelinesFolded"), kept("automationsFolded")), (Some(json!(["home"])), None), "on this page only");
    page.click("filed-title-home");
    assert!(page.there(&two));
}

/// With nothing out of the sections the first one is at the top, and the place to leave them shows while one is carried.
#[test]
fn the_last_one_out_of_the_sections_has_a_place_to_go_back_to() {
    let mut page = Page::open_in((1200.0, 1600.0));
    page.sections(&filed(&[("pro", "Pro")], json!({ ONE: "pro", TWO: "pro" })));
    assert!(!page.there("filed-none"), "no empty room");
    let (x, y) = page.middle(&format!("pipe-{ONE}"));
    page.rt.pointer_down(x, y);
    page.rt.pointer_move(x, y - 20.0);
    page.draw();
    assert!(page.above("filed-none", "filed-title-pro") && page.there("filed-out"));
    let (x, y) = page.middle("filed-none");
    page.rt.pointer_move(x, y);
    page.draw();
    page.rt.pointer_up(x, y);
    page.draw();
    assert_eq!(page.files()["placed"], json!({ TWO: "pro" }));
    assert!(!page.there("filed-out") && page.above(&format!("pipe-{ONE}"), "filed-title-pro"));
}

#[test]
fn an_agent_is_carried_to_a_section() {
    let mut page = Page::open_in((1200.0, 1600.0));
    let agent = json!({ "id": "developer", "name": "Developer", "role": "Developer", "prompt": "You build.", "preset": true, "modified": false });
    page.hears(&json!({ "t": "agents", "agents": [agent] }));
    page.click("pipes-view-agents");
    page.sections(&filed(&[("pro", "Pro")], json!({})));
    page.drag("agent-developer", "filed-title-pro");
    assert_eq!(page.files()["placed"], json!({ "developer": "pro" }));
}

#[test]
fn a_new_section_is_made_from_the_menu_of_a_pipeline_and_named_in_its_place() {
    let mut page = Page::open();
    page.menu(&format!("pipe-{ONE}"));
    page.click("file-in");
    page.click("file-new");
    let made = page.files();
    let id = made["sections"][0]["id"].as_str().expect("a section").to_owned();
    assert_eq!(made["placed"], json!({ ONE: id }));
    page.types("Work");
    page.key(Key::Enter, false);
    assert_eq!(page.files()["sections"], json!([{ "id": id, "name": "Work" }]));
    page.menu(&format!("filed-title-{id}"));
    page.click("section-remove");
    assert!(page.said().is_empty(), "it asks first");
    page.click("sure-yes");
    assert_eq!(page.files(), json!({ "sections": [], "placed": {} }));
    assert!(page.there(&format!("pipe-{ONE}")));
}

#[test]
fn a_section_used_by_an_automation_alone_is_not_shown_with_the_pipelines() {
    let mut page = Page::open();
    let trigger =
        json!({ "id": "trigger00001", "token": "made-up", "createdAt": 1, "name": "Night", "cwd": "/work", "prompt": "go", "kind": "cron", "cron": "0 8 * * *", "enabled": true });
    page.hears(&json!({ "t": "triggers", "state": { "triggers": [trigger], "runs": [] } }));
    page.sections(&filed(&[("pro", "Pro"), ("night", "Night"), ("empty", "Empty")], json!({ ONE: "pro", TWO: "pro", "trigger00001": "night" })));
    assert!(page.there("filed-pro") && page.there("filed-empty"));
    assert!(!page.there("filed-night") && !page.there("filed-none"));
}

#[test]
fn filing_the_pipeline_that_is_open_leaves_it_open() {
    let mut page = Page::opened();
    assert!(page.there("pipe-launch-button"));
    page.sections(&filed(&[("pro", "Pro")], json!({ ONE: "pro" })));
    assert_eq!(page.draft(ONE).name, "Release");
    assert!(page.there("pipe-launch-button"));
}

#[test]
fn an_empty_section_is_made_from_the_menu_of_the_list() {
    let mut page = Page::open();
    let found = page.rt.elements().into_iter().find(|one| one.key.as_deref() == Some("pipe-list")).expect("the list");
    let [x, y, w, h] = found.rect;
    page.rt.secondary_down(x + w / 2.0, y + h - 20.0);
    page.rt.secondary_up(x + w / 2.0, y + h - 20.0);
    page.draw();
    page.click("filed-new");
    let made = page.files();
    let id = made["sections"][0]["id"].as_str().expect("a section").to_owned();
    assert_eq!(made["placed"], json!({}));
    page.types("Later");
    page.key(Key::Enter, false);
    page.files();
    assert!(page.there(&format!("filed-title-{id}")), "it shows while nothing is in it");
}
