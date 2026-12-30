//! The panel, on news the test gives; what it asks of the server is read as it would leave.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Cx, El, Env, Ime, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::words::t;

use super::{GitPanel, count};
use crate::testing::inks;
use crate::{Panel, Snowkite};

fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    GitPanel::of(app, "a", cx)
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

struct Bench {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
    now: f64,
}

fn with(mut value: Value, more: Value) -> Value {
    for (key, given) in more.as_object().expect("an object") {
        value[key] = given.clone();
    }
    value
}

fn session(more: Value) -> Value {
    with(json!({ "id": "a", "name": "Lina", "state": "wait", "cwd": "/w/web", "turns": 1 }), more)
}

fn file(path: &str, mine: bool) -> Value {
    json!({ "path": path, "status": "modified", "added": 3, "removed": 1, "patch": "", "mine": mine })
}

fn commit(sha: &str, pushed: bool) -> Value {
    json!({ "sha": sha, "subject": format!("Commit {sha}"), "author": "alex", "at": 0, "pushed": pushed })
}

fn repo(more: Value) -> Value {
    let repo = json!({ "root": "/w/web", "name": "web", "branch": "export", "base": "main", "onBase": false, "behind": 0, "unpushed": 0, "published": true,
        "remote": { "host": "github.com", "repo": "acme/web" }, "files": [], "more": 0, "commits": [] });
    with(repo, more)
}

fn link(more: Value) -> Value {
    let link = json!({ "forge": "github", "host": "github.com", "repo": "acme/web", "number": 7, "url": "https://github.com/acme/web/pull/7", "title": "Export", "state": "open",
        "checks": "none", "review": "none", "watched": false, "checkedAt": 0, "head": "export", "base": "main" });
    with(link, more)
}

impl Bench {
    fn new(sessions: Vec<Value>) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, waiting) = unbounded();
        let mut rt = Runtime::new(Snowkite::new(outbox, waiting, None, None), view, (480., 900.), Env::new(true, 1.0));
        rt.window_focus(true);
        rt.frame(0.0);
        let mut bench = Self { rt, up, sent, now: 1.0 };
        bench.says(json!({ "t": "hello", "sessions": sessions, "preferences": { "language": "en", "gitSuggest": false } }));
        bench
    }

    /// A session whose repositories are known.
    fn on(repos: Vec<Value>) -> Self {
        let mut bench = Self::new(vec![session(json!({}))]);
        bench.state(json!({ "repos": repos }));
        bench.asked();
        bench
    }

    fn state(&mut self, state: Value) {
        self.says(json!({ "t": "git", "sessionId": "a", "state": state }));
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            let now = self.now;
            self.rt.update(|app, tx| {
                crate::poll(app, now, tx);
            });
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn says(&mut self, message: Value) {
        let text = message.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn cut(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.draw();
    }

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.draw();
    }

    fn point_at(&mut self, key: &str) {
        let [x, y, w, h] = self.rt.presented(key).expect("on screen").0;
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.draw();
    }

    fn press(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.draw();
    }

    fn write(&mut self, words: &str) {
        self.click("git-message");
        self.rt.ime(Ime::Commit(words.into()));
        self.draw();
    }

    /// What was asked of Git since the last time.
    fn asked(&self) -> Vec<Value> {
        let all = self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("JSON"));
        all.filter(|message| ["git", "gitFiles", "gitAct", "pr", "prFiles", "prAct"].contains(&message["t"].as_str().unwrap_or_default())).collect()
    }

    /// The actions asked since the last time.
    fn acted(&self) -> Vec<Value> {
        self.asked().into_iter().filter(|message| message["t"] == "gitAct" || message["t"] == "prAct").collect()
    }

    /// The one action asked since the last time.
    fn act(&self) -> Value {
        let mut acts = self.acted();
        assert_eq!(acts.len(), 1, "{acts:?}");
        acts.remove(0)
    }

    fn done(&mut self, act: &Value, outcome: Value) {
        self.says(json!({ "t": "gitDone", "id": act["id"], "outcome": outcome }));
    }

    fn tree(&self) -> Value {
        serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree")
    }

    fn reads(&self, words: &str) -> bool {
        self.tree().to_string().contains(words)
    }

    /// Every element of this role, by its name.
    fn all(&self, role: &str) -> Vec<Value> {
        fn walk(node: &Value, role: &str, found: &mut Vec<Value>) {
            if node["role"] == role {
                found.push(node.clone());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, role, found));
        }
        let mut found = vec![];
        walk(&self.tree(), role, &mut found);
        found
    }

    fn names(&self, role: &str) -> Vec<String> {
        self.all(role).iter().map(|node| node["name"].as_str().unwrap_or_default().to_owned()).collect()
    }

    fn toasts(&self) -> Vec<String> {
        self.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.clone()).collect()
    }
}

fn is(node: &Value, state: &str) -> bool {
    node["states"].as_array().is_some_and(|states| states.contains(&json!(state)))
}

fn two_and_one() -> Value {
    repo(json!({ "files": [file("src/a.ts", true), file("src/b.ts", true), file("notes.md", false)] }))
}

#[test]
fn the_files_of_the_session_are_ticked_and_leave_with_the_message() {
    let mut bench = Bench::on(vec![two_and_one()]);
    let ticked: Vec<_> = bench.all("check-box").iter().map(|node| (node["name"].clone(), is(node, "checked"))).collect();
    let name = |path: &str| json!((t().git.work.tick)(path));
    assert_eq!(ticked.len(), 3, "{ticked:?}");
    assert_eq!(ticked.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>(), [name("src/a.ts"), name("src/b.ts"), name("notes.md")]);
    assert!(ticked[0].1 && ticked[1].1 && !ticked[2].1, "{ticked:?}");
    assert!(bench.reads(&(t().git.steps.picked)(2.0, 3.0)));

    bench.write("Export the invoices");
    bench.click("git-main");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "commit", "root": "/w/web", "message": "Export the invoices", "files": ["src/a.ts", "src/b.ts"], "push": true }));
    // once: it waits for its end
    bench.click("git-main");
    assert!(bench.acted().is_empty());
    bench.done(&act, json!({ "ok": true }));
    assert_eq!(bench.rt.state.state.git.drafted("commit a"), None, "the message has left");
}

#[test]
fn a_file_unticked_stays_and_one_of_another_goes_once_ticked() {
    let mut bench = Bench::on(vec![two_and_one()]);
    bench.click("git-tick-src/b.ts");
    bench.click("git-tick-notes.md");
    bench.write("Notes");
    bench.click("git-main");
    assert_eq!(bench.act()["action"]["files"], json!(["src/a.ts", "notes.md"]));
}

#[test]
fn a_push_refused_says_why_and_takes_the_others_work_in() {
    let mut bench = Bench::on(vec![two_and_one()]);
    bench.write("Export");
    bench.click("git-main");
    let act = bench.act();
    bench.done(&act, json!({ "ok": false, "refused": "push", "why": "rejected: fetch first" }));
    for words in [t().git.commit.refused_push, "rejected: fetch first", t().git.commit.committed_only] {
        assert!(bench.reads(words), "{words}");
    }
    bench.click("git-catch-up");
    let update = bench.act();
    assert_eq!(update["action"], json!({ "kind": "update", "root": "/w/web", "own": true }));
    bench.done(&update, json!({ "ok": true }));
    let push = bench.act();
    assert_eq!(push["action"], json!({ "kind": "push", "root": "/w/web" }));
    bench.done(&push, json!({ "ok": true }));
    assert!(!bench.reads(t().git.commit.refused_push));
}

#[test]
fn a_commit_refused_keeps_the_message_and_goes_to_the_session() {
    let mut bench = Bench::on(vec![two_and_one()]);
    bench.write("Export");
    bench.click("git-main");
    let act = bench.act();
    bench.done(&act, json!({ "ok": false, "refused": "commit", "why": "lint: 2 errors" }));
    assert!(bench.reads(t().git.commit.refused) && bench.reads("lint: 2 errors"));
    assert_eq!(bench.rt.state.state.git.drafted("commit a"), Some("Export"));
    bench.click("git-repair");
    let repair = bench.act();
    assert_eq!(repair["action"], json!({ "kind": "repair", "root": "/w/web", "output": "lint: 2 errors" }));
    bench.done(&repair, json!({ "ok": true }));
    assert!(!bench.reads(t().git.commit.refused));
}

#[test]
fn the_server_gone_in_the_middle_frees_the_button_and_says_so() {
    let other = repo(json!({ "root": "/w/api", "name": "api", "files": [file("x.ts", true)] }));
    let mut bench = Bench::on(vec![two_and_one(), other]);
    bench.write("Export");
    bench.click("git-main");
    assert_eq!(bench.act()["action"]["root"], "/w/web");
    bench.cut();
    assert!(bench.reads(t().git.offline), "why it stopped is said");
    assert!(bench.acted().is_empty(), "the second repository does not leave by itself");
    assert_eq!(bench.rt.state.state.git.drafted("commit a"), Some("Export"), "the message stays");
    assert!(!bench.all("button").iter().any(|node| is(node, "busy")), "nothing is under way");
    // pressed again while it is away: said again, nothing is kept to leave later
    bench.click("git-main");
    bench.up.store(true, Ordering::SeqCst);
    bench.says(json!({ "t": "hello", "sessions": [session(json!({}))], "preferences": { "language": "en", "gitSuggest": false } }));
    assert!(bench.acted().is_empty());
}

#[test]
fn what_is_typed_while_a_commit_is_under_way_stays() {
    let mut bench = Bench::on(vec![two_and_one()]);
    bench.write("Export");
    bench.click("git-main");
    let act = bench.act();
    bench.write(" and more");
    bench.done(&act, json!({ "ok": true }));
    assert_eq!(bench.rt.state.state.git.drafted("commit a"), Some("Export and more"));
}

#[test]
fn a_message_is_proposed_once_when_the_settings_say_so() {
    let mut bench = Bench::new(vec![session(json!({}))]);
    bench.says(json!({ "t": "preferences", "preferences": { "language": "en", "gitSuggest": true } }));
    bench.state(json!({ "repos": [two_and_one()] }));
    bench.asked();
    assert!(bench.acted().is_empty(), "not at once");
    bench.now += 1.3;
    bench.draw();
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "suggest", "root": "/w/web", "files": ["src/a.ts", "src/b.ts"], "for": "commit" }));
    bench.done(&act, json!({ "ok": true, "text": "Export the invoices" }));
    assert_eq!(bench.rt.state.state.git.drafted("commit a"), Some("Export the invoices"));
    bench.rt.update(|app, _| app.state.git.draft("commit a", None));
    bench.now += 5.0;
    bench.draw();
    assert!(bench.acted().is_empty(), "the same changes are proposed for once");
}

#[test]
fn a_proposal_does_not_write_over_what_was_typed_meanwhile() {
    let mut bench = Bench::on(vec![two_and_one()]);
    bench.click("git-write");
    let act = bench.act();
    bench.write("Mine");
    bench.done(&act, json!({ "ok": true, "text": "Theirs" }));
    assert_eq!(bench.rt.state.state.git.drafted("commit a"), Some("Mine"));
}

#[test]
fn commits_wait_for_their_push() {
    let mut bench = Bench::on(vec![repo(json!({ "unpushed": 2, "commits": [commit("b2", false), commit("a1", false)] }))]);
    bench.click("git-main");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "push", "root": "/w/web" }));
    bench.done(&act, json!({ "ok": false, "why": "No network" }));
    assert!(bench.reads("No network"));
}

#[test]
fn on_the_base_the_menu_offers_a_branch_named_after_the_message() {
    let mut bench = Bench::on(vec![with(two_and_one(), json!({ "branch": "main", "onBase": true }))]);
    assert!(bench.reads(&(t().git.commit.on_base)("main")));
    bench.write("Export the invoices");
    bench.click("git-more-a-trigger");
    assert_eq!(bench.names("menu-item"), [t().git.commit.only, t().git.commit.branch]);
    bench.press(Key::End, Mods::default());
    bench.press(Key::Enter, Mods::default());
    let action = bench.act()["action"].clone();
    assert_eq!((action["push"].clone(), action["branch"].clone()), (json!(true), json!("export-the-invoices")));
}

#[test]
fn a_file_is_undone_once_confirmed_and_can_come_back() {
    let mut bench = Bench::on(vec![two_and_one()]);
    bench.point_at("git-open-src/a.ts");
    bench.click("git-undo-src/a.ts");
    assert!(bench.acted().is_empty());
    assert!(bench.names("button").contains(&t().common.sure.restore_yes.to_owned()));
    bench.click("sure-yes");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "discard", "root": "/w/web", "path": "src/a.ts" }));
    bench.done(&act, json!({ "ok": true, "undo": "u1" }));
    assert!(bench.reads(&(t().git.work.discarded)("a.ts")));
    bench.click("git-restore");
    assert_eq!(bench.act()["action"], json!({ "kind": "restore", "root": "/w/web", "undo": "u1" }));
}

#[test]
fn an_undo_called_off_touches_nothing() {
    let mut bench = Bench::on(vec![two_and_one()]);
    bench.point_at("git-open-src/a.ts");
    bench.click("git-undo-src/a.ts");
    bench.click("sure-no");
    assert!(bench.acted().is_empty() && !bench.names("button").contains(&t().common.sure.restore_yes.to_owned()));
}

#[test]
fn many_files_are_shown_a_few_at_a_time() {
    let files: Vec<Value> = (0..12).map(|at| file(&format!("f{at}.ts"), true)).collect();
    let mut bench = Bench::on(vec![repo(json!({ "files": files, "more": 4 }))]);
    assert_eq!(bench.all("check-box").len(), 6);
    assert!(bench.reads(&(t().git.work.hidden)(4.0)));
    let others = (t().git.work.see_others)(6.0);
    assert!(bench.names("button").contains(&others));
    bench.click("git-see-work");
    assert_eq!(bench.all("check-box").len(), 12);
}

#[test]
fn the_files_of_a_commit_are_asked_for_and_asked_again_when_it_moved() {
    let mut bench = Bench::on(vec![repo(json!({ "files": [file("a.ts", true)], "commits": [commit("c1", true)] }))]);
    bench.click("git-range-a-trigger");
    assert_eq!(bench.names("menu-item-radio").len(), 3);
    bench.press(Key::End, Mods::default());
    bench.press(Key::Enter, Mods::default());
    let files = json!({ "t": "gitFiles", "sessionId": "a", "root": "/w/web", "range": { "kind": "commit", "sha": "c1" } });
    assert_eq!(bench.asked(), std::slice::from_ref(&files));
    bench.says(json!({ "t": "gitFiles", "sessionId": "a", "root": "/w/web", "range": { "kind": "commit", "sha": "c1" }, "files": [file("old.ts", true)] }));
    assert!(bench.reads(&(t().git.work.open_file)("old.ts")));
    bench.says(json!({ "t": "gitStale", "sessionId": "a" }));
    let again = bench.asked();
    assert_eq!(again.len(), 2, "{again:?}");
    assert!(again.contains(&files) && again.contains(&json!({ "t": "git", "sessionId": "a" })));
    // another session is not shown
    bench.says(json!({ "t": "gitStale", "sessionId": "b" }));
    assert!(bench.asked().is_empty());
}

#[test]
fn a_file_pressed_opens_in_the_place_of_the_conversation() {
    let mut bench = Bench::on(vec![two_and_one()]);
    bench.click("git-open-src/a.ts");
    let open = bench.rt.state.state.git.opened("a").expect("a file open");
    assert_eq!((open.root.as_str(), open.path.as_str()), ("/w/web", "src/a.ts"));
}

#[test]
fn several_repositories_are_told_apart() {
    let api = || repo(json!({ "root": "/w/api", "name": "api", "remote": null, "branch": null, "files": [file("x.ts", true)] }));
    let mut bench = Bench::on(vec![two_and_one(), api()]);
    assert_eq!(bench.names("radio-button"), ["web", "api"]);
    bench.click("git-places-/w/api");
    assert!(bench.reads(t().git.detached));
    assert_eq!(bench.all("check-box").len(), 1);
    // more than three are in a list
    let more = |name: &str| repo(json!({ "root": format!("/w/{name}"), "name": name }));
    bench.state(json!({ "repos": [two_and_one(), api(), more("docs"), more("ops")] }));
    bench.click("git-places-a-trigger");
    assert_eq!(bench.names("menu-item-radio"), ["web", "api", "docs", "ops"]);
}

#[test]
fn the_place_shown_first_has_work_of_the_session_and_stays() {
    let idle = || repo(json!({ "root": "/w/docs", "name": "docs", "branch": "tidy" }));
    let mut bench = Bench::on(vec![idle(), two_and_one()]);
    assert!(bench.reads(&(t().git.work.tick)("src/a.ts")));
    // committed: it does not jump to another
    bench.state(json!({ "repos": [idle(), repo(json!({ "commits": [commit("c1", true)] }))] }));
    assert!(bench.reads("Commit c1") || bench.reads(t().git.review.ask), "still on web");
}

#[test]
fn the_review_is_asked_for_passed_or_handed_over() {
    let pushed = || repo(json!({ "commits": [commit("c1", true)] }));
    let mut bench = Bench::on(vec![pushed()]);
    bench.click("git-left");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "passReview", "root": "/w/web" }));
    bench.done(&act, json!({ "ok": true }));
    bench.click("git-main");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "review" }));
    bench.done(&act, json!({ "ok": false, "why": "The session is busy" }));
    assert!(bench.toasts().contains(&"The session is busy".to_owned()));

    let point = json!({ "id": "p1", "path": "src/a.ts", "line": 4, "text": "The total is wrong", "root": "/w/web" });
    bench.state(json!({ "repos": [pushed()], "points": [point] }));
    assert!(bench.reads("The total is wrong"));
    bench.click("git-seen-p1");
    assert_eq!(bench.act()["action"], json!({ "kind": "seen", "point": "p1" }));
    bench.click("git-point-p1");
    assert_eq!(bench.rt.state.state.git.opened("a").map(|open| open.line), Some(Some(4)));
    bench.rt.update(|app, _| app.state.git.open_file("a", None));
    bench.draw();
    bench.click("git-main");
    assert_eq!(bench.act()["action"], json!({ "kind": "fixPoints", "root": "/w/web" }));
}

#[test]
fn another_agent_reviews_when_one_is_ready() {
    let mut bench = Bench::on(vec![repo(json!({ "commits": [commit("c1", true)] }))]);
    bench.says(json!({ "t": "workerStatus", "workers": { "codex": "ready", "gemini": "missing" }, "details": {} }));
    bench.click("git-main");
    assert_eq!(bench.act()["action"], json!({ "kind": "review", "by": "codex" }));
}

fn flying(more: Value) -> Value {
    let options = json!({ "review": true, "checks": true, "comments": true, "conflicts": true, "merge": false });
    with(two_and_one(), json!({ "flight": with(json!({ "options": options, "attempts": 0, "costUsd": 0 }), more), "options": options }))
}

#[test]
fn the_autopilot_is_turned_on_set_and_taken_over() {
    let mut bench = Bench::on(vec![two_and_one()]);
    bench.click("git-auto");
    assert_eq!(bench.act()["action"], json!({ "kind": "fly", "root": "/w/web", "on": true }));
    bench.click("git-auto-name");
    assert_eq!(bench.names("switch").len(), 5);
    bench.click("git-auto-merge");
    assert_eq!(bench.act()["action"], json!({ "kind": "flyOption", "root": "/w/web", "option": "merge", "on": true }));
    bench.press(Key::Escape, Mods::default());
    assert_eq!(bench.names("switch").len(), 1);

    // while it drives, nothing is asked of the user but to take over
    bench.state(json!({ "repos": [flying(json!({ "step": "commit" }))] }));
    assert!(bench.reads(t().git.autopilot.driving) && !bench.names("button").contains(&t().git.commit.write.to_owned()));
    bench.click("git-take-over");
    assert_eq!(bench.act()["action"], json!({ "kind": "fly", "root": "/w/web", "on": false }));
}

#[test]
fn the_autopilot_stopped_says_why_and_starts_again() {
    let mut bench = Bench::on(vec![flying(json!({ "stopped": "failed", "problem": "The hook said no\nline 2" }))]);
    assert!(bench.reads("The hook said no") && bench.reads("line 2"));
    bench.click("git-main");
    assert_eq!(bench.act()["action"], json!({ "kind": "fly", "root": "/w/web", "on": true }));
}

#[test]
fn what_the_agent_does_shows_under_the_step_while_it_works() {
    let mut bench = Bench::on(vec![flying(json!({ "step": "repair" }))]);
    bench.rt.update(|app, tx| app.show("a", tx));
    bench.says(json!({ "t": "session", "session": session(json!({ "state": "work" })) }));
    bench.says(json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 1, "at": 0, "ev": { "k": "act", "who": "chef", "id": "x", "tool": "Bash", "detail": "npm test" } }], "more": false }));
    assert!(bench.reads("npm test"));
}

#[test]
fn the_base_moved_is_taken_in_and_its_conflict_handed_to_the_session() {
    let mut bench = Bench::on(vec![with(two_and_one(), json!({ "behind": 2 }))]);
    bench.click("git-update");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "update", "root": "/w/web" }));
    bench.done(&act, json!({ "ok": false, "why": "Both changed", "conflict": ["src/a.ts"] }));
    assert!(bench.reads(&(t().git.commit.conflict)("main")) && bench.reads("Both changed src/a.ts"));
    bench.click("git-settle");
    assert_eq!(bench.act()["action"], json!({ "kind": "settle", "root": "/w/web", "files": ["src/a.ts"] }));
}

#[test]
fn a_file_in_conflict_cannot_be_ticked() {
    let conflict = with(file("src/a.ts", true), json!({ "status": "conflict" }));
    let bench = Bench::on(vec![repo(json!({ "files": [conflict], "operation": "merge" }))]);
    assert!(bench.reads("One file in conflict") && bench.reads(t().git.work.status.conflict));
    assert!(is(&bench.all("check-box")[0], "disabled"));
}

#[test]
fn a_merge_under_way_has_its_message() {
    let mut bench = Bench::on(vec![repo(json!({ "operation": "merge" }))]);
    bench.click("git-main");
    let action = bench.act()["action"].clone();
    assert_eq!((action["message"].clone(), action["files"].clone()), (json!((t().git.commit.merge)("main")), json!([])));
}

#[test]
fn no_repository_and_a_repository_being_read_say_so() {
    let mut bench = Bench::new(vec![session(json!({}))]);
    assert_eq!(bench.asked(), [json!({ "t": "git", "sessionId": "a" })], "asked once");
    assert!(bench.reads(t().git.reading));
    bench.state(json!({ "repos": [], "outside": ["/tmp/x.txt"] }));
    assert!(bench.reads(t().git.work.no_repository) && bench.reads(t().git.work.outside));
    bench.click("git-fold-outside");
    assert!(bench.reads("x.txt"));
}

#[test]
fn a_machine_away_is_said_and_asked_once_it_is_back() {
    let machine = |state: &str| json!([{ "id": "abcd1234", "name": "Studio", "state": state }]);
    let away = with(session(json!({})), json!({ "machine": "abcd1234" }));
    let mut bench = Bench::new(vec![]);
    bench.says(json!({ "t": "hello", "sessions": [away], "machines": machine("offline"), "preferences": { "language": "en" } }));
    assert!(bench.asked().is_empty());
    assert!(bench.reads(&(t().focus.machine_away)("Studio")));
}

#[test]
fn a_turn_that_ends_asks_again() {
    let mut bench = Bench::on(vec![two_and_one()]);
    bench.says(json!({ "t": "session", "session": session(json!({ "turns": 2 })) }));
    assert_eq!(bench.asked(), [json!({ "t": "git", "sessionId": "a" })]);
}

#[test]
fn a_pull_request_is_read_while_shown_every_half_minute() {
    let mut bench = Bench::new(vec![session(json!({ "pullRequests": [link(json!({}))] }))]);
    bench.state(json!({ "repos": [repo(json!({ "commits": [commit("c1", true)] }))] }));
    let read = json!({ "t": "pr", "sessionId": "a", "url": "https://github.com/acme/web/pull/7", "known": true });
    assert!(bench.asked().contains(&read));
    bench.now += 31.0;
    bench.draw();
    assert_eq!(bench.asked(), [read]);
    // and now, when asked to
    bench.click("git-refresh");
    assert_eq!(bench.asked(), [json!({ "t": "git", "sessionId": "a" }), json!({ "t": "pr", "sessionId": "a", "url": "https://github.com/acme/web/pull/7" })]);
}

#[test]
fn a_step_past_opens_and_one_to_come_does_not() {
    let mut bench = Bench::on(vec![repo(json!({ "commits": [commit("c1", true)] }))]);
    let steps = &t().git.steps;
    let step = |bench: &Bench, name: &str| {
        let found = bench.all("button").into_iter().find(|node| node["name"].as_str().is_some_and(|said| said.starts_with(name)));
        found.unwrap_or_else(|| panic!("no step {name}"))
    };
    let open = |bench: &Bench, name: &str| is(&step(bench, name), "expanded");
    assert!(open(&bench, steps.review) && !open(&bench, steps.changes));
    assert!(is(&step(&bench, steps.merge), "disabled"));
    bench.click("git-step-changes");
    assert!(open(&bench, steps.changes));
    bench.click("git-step-changes");
    assert!(!open(&bench, steps.changes));
}

#[test]
fn the_panel_is_whole_from_the_keyboard() {
    let mut bench = Bench::on(vec![with(two_and_one(), json!({ "commits": [commit("c1", true)] }))]);
    let tab = |bench: &mut Bench| {
        bench.press(Key::Tab, Mods::default());
        bench.rt.presented_focus_key().unwrap_or_default().to_owned()
    };
    let mut reached = vec![];
    for _ in 0..30 {
        let key = tab(&mut bench);
        if reached.contains(&key) {
            break;
        }
        reached.push(key);
    }
    for key in [
        "git-auto-name",
        "git-auto",
        "git-refresh",
        "git-step-changes",
        "git-range-a-trigger",
        "git-tick-src/a.ts",
        "git-open-src/a.ts",
        "git-undo-src/a.ts",
        "git-tick-notes.md",
        "git-fold-commits",
        "git-message",
        "git-write",
        "git-tune",
        "git-main",
    ] {
        assert!(reached.iter().any(|at| at == key), "{key} not in {reached:?}");
    }
    // every control says what it is
    for role in ["button", "check-box", "switch", "multiline-text-input"] {
        assert!(bench.names(role).iter().all(|name| !name.is_empty()), "{role}: {:?}", bench.names(role));
    }
    // Space ticks, Enter in the message does not go to the next line, Cmd+Enter from anywhere commits
    bench.rt.update(|_, tx| tx.focus("git-tick-src/b.ts", true));
    bench.draw();
    bench.press(Key::Text(" ".into()), Mods::default());
    bench.write("Export");
    bench.press(Key::Enter, Mods::default());
    assert_eq!(bench.rt.state.state.git.drafted("commit a"), Some("Export"));
    bench.press(Key::Enter, Mods { cmd: true, ..Mods::default() });
    let act = bench.act();
    assert_eq!((act["action"]["files"].clone(), act["action"]["message"].clone()), (json!(["src/a.ts"]), json!("Export")));
}

#[test]
fn how_many_files_wait_is_known_once_read() {
    let bench = Bench::new(vec![session(json!({}))]);
    assert_eq!(count(&bench.rt.state, "a"), None);
    assert_eq!(count(&Bench::on(vec![two_and_one()]).rt.state, "a"), Some(2));
}

#[test]
fn what_is_left_to_finish_is_under_the_steps() {
    let mut bench = Bench::on(vec![two_and_one()]);
    let pending = json!([{ "id": "p", "text": "Approve the wording", "since": 0 }]);
    bench.says(json!({ "t": "session", "session": session(json!({ "pending": pending, "git": { "dirty": 2, "unpushed": 0 } })) }));
    assert!(bench.reads("Approve the wording"));
    bench.click("git-later");
    let session = bench.rt.state.state.sessions()[0].clone();
    assert!(bench.rt.state.state.list.is_put_off(&session));
}

/// A file left out steps back by the colour of its words, never by a dimming that no theme can make up for.
#[test]
fn a_file_left_out_is_written_in_the_muted_colour() {
    let mut bench = Bench::on(vec![repo(json!({ "files": [file("src/a.ts", true), with(file("notes.md", false), json!({ "by": "Marc", "added": 8, "removed": 6 }))] }))]);
    let c = bench.rt.state.look.theme.colors;
    assert_eq!(inks(&bench.rt, "a.ts"), [(c.text, 1.0)]);
    for words in ["notes.md", "Marc", "+8", "\u{2212}6"] {
        assert_eq!(inks(&bench.rt, words), [(c.text_muted, 1.0)], "{words}");
    }
    bench.click("git-tick-notes.md");
    assert_eq!(inks(&bench.rt, "notes.md"), [(c.text, 1.0)]);
    assert_eq!(inks(&bench.rt, "+8"), [(c.reply, 1.0)]);
}

#[test]
fn the_point_of_a_pull_request_stays_a_point_among_the_places() {
    let mut bench = Bench::new(vec![session(json!({ "pullRequests": [link(json!({}))] }))]);
    bench.state(json!({ "repos": [two_and_one(), repo(json!({ "root": "/w/api", "name": "api" }))] }));
    let [x, y, w, h] = bench.rt.elements().into_iter().find(|one| one.key.as_deref() == Some("git-places-/w/web")).expect("the choice").rect;
    // the only rounded square inside the choice is its point
    let points: Vec<_> = bench
        .rt
        .elements()
        .into_iter()
        .filter(|one| one.radius == 3.0 && one.rect[0] >= x && one.rect[1] >= y && one.rect[0] < x + w && one.rect[1] < y + h)
        .map(|one| (one.rect[2], one.rect[3]))
        .collect();
    assert_eq!(points, [(6.0, 6.0)]);
}
