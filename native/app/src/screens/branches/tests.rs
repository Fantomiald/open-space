//! The card and the panel, on news the test gives; what they ask of the server is read as it would leave.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::state::list::worktrees::branch_signature;

use super::{Branches, name, news_item, written};
use crate::{Panel, Snowkite};

/// What the thread, the list and the launcher will draw, one under the other.
fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let told: Vec<u64> = app.state.items("a").iter().map(|item| item.id).collect();
    let told: Vec<El> = told.into_iter().map(|item| news_item(app, "a", item, cx)).collect();
    col()
        .w_full()
        .h_full()
        .gap(8.0)
        .padding(16.0)
        .children(told)
        .child(super::news(app, "a", cx))
        .child(super::mark(app, "a"))
        .child(name(app, "a", cx))
        .child(Branches::of(app, "a", cx))
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

struct Bench {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn session(more: Value) -> Value {
    let mut session = json!({ "id": "a", "name": "Lina", "title": "Apple Pay", "state": "wait", "cwd": "/w/garden/.claude/worktrees/os-pay", "turns": 1,
        "worktree": { "branch": "os/pay", "base": "main", "root": "/w/garden/.claude/worktrees/os-pay", "mainRoot": "/w/garden", "home": "/w/garden", "canPr": true, "status": status("h1") } });
    for (key, value) in more.as_object().expect("an object") {
        session[key] = value.clone();
    }
    session
}

fn status(head: &str) -> Value {
    json!({ "ahead": 2, "behind": 0, "files": 3, "dirty": 0, "head": head })
}

fn merge(step: Value) -> Value {
    let mut told = session(json!({}));
    told["worktree"]["merge"] = step;
    told
}

fn row(branch: &str, more: Value) -> Value {
    let mut row = json!({ "branch": branch, "folder": format!("/w/garden/.claude/worktrees/{}", branch.replace('/', "-")), "base": "main", "at": 1.0, "head": "h", "ahead": 0, "dirty": 0, "merged": true, "claude": false });
    for (key, value) in more.as_object().expect("an object") {
        row[key] = value.clone();
    }
    row
}

impl Bench {
    fn new(sessions: Vec<Value>) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, waiting) = unbounded();
        let mut rt = Runtime::new(Snowkite::new(outbox, waiting, None, None), view, (1000., 800.), Env::new(true, 1.0));
        rt.window_focus(true);
        rt.frame(0.0);
        let mut bench = Self { rt, up, sent };
        bench.says(json!({ "t": "hello", "sessions": sessions, "preferences": { "language": "en" } }));
        bench
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            self.rt.update(|app, tx| {
                crate::poll(app, 1.0, tx);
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

    fn told(&mut self, session: Value) {
        self.says(json!({ "t": "session", "session": session }));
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

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.draw();
    }

    /// What was asked about branches since the last time, but the state its window asks for by itself.
    fn asked(&self) -> Vec<Value> {
        self.sent
            .try_iter()
            .map(|text| serde_json::from_str::<Value>(&text).expect("JSON"))
            .filter(|message| message["t"].as_str().is_some_and(|kind| kind.to_lowercase().contains("branch")) && message["action"] != "refresh")
            .collect()
    }

    fn tree(&self) -> Value {
        serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree")
    }

    fn reads(&self, words: &str) -> bool {
        self.tree().to_string().contains(words)
    }

    /// The one element of this name.
    fn named(&self, name: &str) -> Option<Value> {
        fn walk(node: &Value, name: &str) -> Option<Value> {
            if node["name"] == name && node["role"] != "text" {
                return Some(node.clone());
            }
            node["children"].as_array().into_iter().flatten().find_map(|child| walk(child, name))
        }
        walk(&self.tree(), name)
    }

    fn off(&self, name: &str) -> bool {
        let found = self.named(name).unwrap_or_else(|| panic!("{name} is not drawn: {}", self.tree()));
        found["states"].as_array().is_some_and(|states| states.contains(&json!("disabled")))
    }

    fn busy(&self, name: &str) -> bool {
        self.named(name).is_some_and(|found| found["states"].as_array().is_some_and(|states| states.contains(&json!("busy"))))
    }

    fn open(&mut self, machine: Option<&str>, rows: Vec<Value>) {
        self.rt.update(|app, tx| app.act(tx, |desk| desk.open_branches(Some("/w/garden"), machine)));
        self.draw();
        self.list(machine, rows, vec![]);
    }

    fn list(&mut self, machine: Option<&str>, rows: Vec<Value>, failed: Vec<&str>) {
        let mut answer = json!({ "t": "branches", "cwd": "/w/garden", "root": "/w/garden", "branches": rows, "failed": failed });
        if let Some(machine) = machine {
            answer["machine"] = json!(machine);
        }
        self.says(answer);
    }
}

#[test]
fn a_branch_ready_is_merged_by_its_session() {
    let mut bench = Bench::new(vec![session(json!({}))]);
    for words in ["Ready to merge into main", "os/pay", "2 commits", "3 files", "nothing pending"] {
        assert!(bench.reads(words), "{words}: {}", bench.tree());
    }
    bench.click("branch-a-merge");
    assert_eq!(bench.asked(), [json!({ "t": "branch", "sessionId": "a", "action": "merge" })]);
    assert!(bench.off("Merge"), "a second press would ask twice");
    bench.click("branch-a-merge");
    assert_eq!(bench.asked(), Vec::<Value>::new());
    bench.told(merge(json!({ "step": "asked" })));
    assert!(!bench.reads("Ready to merge"), "it is under way");
}

#[test]
fn a_pull_request_is_offered_only_where_one_can_be_opened() {
    let mut bench = Bench::new(vec![session(json!({}))]);
    bench.click("branch-a-pr");
    assert_eq!(bench.asked(), [json!({ "t": "branch", "sessionId": "a", "action": "pr" })]);
    let mut alone = session(json!({}));
    alone["worktree"]["canPr"] = json!(false);
    bench.told(alone);
    assert!(bench.named("Open a PR").is_none());
}

#[test]
fn a_conflict_says_why_and_can_be_tried_again_or_left() {
    let mut bench = Bench::new(vec![merge(json!({ "step": "failed", "problem": { "kind": "overlap", "count": 2 } }))]);
    assert!(bench.reads("Commit the changes of garden first (2 files in common), then Try again."), "{}", bench.tree());
    bench.click("branch-a-merge");
    assert_eq!(bench.asked(), [json!({ "t": "branch", "sessionId": "a", "action": "merge" })]);
    assert!(bench.off("Try again"));
    bench.told(merge(json!({ "step": "asked" })));
    bench.told(merge(json!({ "step": "failed", "problem": { "kind": "behind" } })));
    assert!(bench.reads("main moved on again during the merge."));
    assert!(!bench.off("Leave it"), "a new answer gives the buttons back");
    bench.click("branch-a-dismiss");
    assert_eq!(bench.asked()[0]["action"], "dismiss");
}

/// each problem has its words
#[test]
fn every_problem_of_a_merge_is_worded() {
    for (problem, words) in [
        (json!({ "kind": "dirty", "count": 1 }), "The session left an uncommitted file on its branch."),
        (json!({ "kind": "elsewhere", "folder": "/w/other" }), "main is checked out in another folder (other)"),
        (json!({ "kind": "git", "text": "no" }), "Git refused: no"),
        (json!({ "kind": "stopped" }), "The session stopped before finishing."),
    ] {
        let bench = Bench::new(vec![merge(json!({ "step": "failed", "problem": problem }))]);
        assert!(bench.reads(words), "{words}: {}", bench.tree());
    }
}

#[test]
fn a_card_put_off_comes_back_when_the_branch_changes() {
    let mut bench = Bench::new(vec![session(json!({}))]);
    bench.click("branch-a-more-trigger");
    bench.click("branch-a-later");
    assert!(!bench.reads("Ready to merge"));
    assert_eq!(bench.asked(), Vec::<Value>::new(), "nothing is asked of the session");
    let mut same = session(json!({}));
    same["turns"] = json!(2);
    bench.told(same);
    assert!(!bench.reads("Ready to merge"), "the branch is the same");
    let mut moved = session(json!({}));
    moved["worktree"]["status"] = status("h2");
    bench.told(moved);
    assert!(bench.reads("Ready to merge"));
    let kept = bench.rt.state.state.desk.ui().branch_snoozes["a"].clone();
    assert_eq!(kept, branch_signature(&serde_json::from_value(status("h1")).expect("a status")));
}

#[test]
fn a_branch_is_thrown_away_only_once_confirmed() {
    let mut bench = Bench::new(vec![session(json!({}))]);
    bench.click("branch-a-more-trigger");
    bench.click("branch-a-discard");
    assert!(bench.reads("Delete os/pay?") && bench.reads("Its commits and changes will be lost. The session goes on in garden."), "{}", bench.tree());
    assert_eq!(bench.asked(), Vec::<Value>::new(), "nothing goes before it is confirmed");
    assert_eq!(bench.rt.presented_focus_key(), Some("sure-yes"));
    bench.click("sure-no");
    assert!(bench.named("Merge").is_some());
    bench.click("branch-a-more-trigger");
    bench.click("branch-a-discard");
    bench.key(Key::Enter);
    assert_eq!(bench.asked(), [json!({ "t": "branch", "sessionId": "a", "action": "discard" })]);
}

#[test]
fn a_branch_being_thrown_away_says_so_until_it_is_gone() {
    let mut bench = Bench::new(vec![session(json!({}))]);
    bench.click("branch-a-more-trigger");
    bench.click("branch-a-discard");
    bench.click("sure-yes");
    assert!(bench.busy("Deleting…"), "{}", bench.tree());
    assert!(bench.named("Merge").is_none(), "nothing else to do meanwhile");
    bench.click("branch-a-discarding");
    assert_eq!(bench.asked().len(), 1, "a second press asks nothing");
    bench.says(json!({ "t": "toast", "kind": "error", "text": "Not now" }));
    assert!(bench.named("Deleting…").is_none());
}

#[test]
fn only_the_button_pressed_turns() {
    let mut bench = Bench::new(vec![session(json!({}))]);
    bench.click("branch-a-merge");
    assert!(bench.busy("Merge"));
    assert!(bench.off("Open a PR") && !bench.busy("Open a PR"));
}

#[test]
fn a_branch_of_claude_desktop_says_it_goes_there_too() {
    let mut borrowed = session(json!({}));
    borrowed["worktree"]["borrowed"] = json!(true);
    let bench = Bench::new(vec![borrowed]);
    assert!(bench.reads("Claude Desktop"));
}

#[test]
fn a_refusal_gives_the_buttons_back() {
    let mut bench = Bench::new(vec![session(json!({}))]);
    bench.click("branch-a-merge");
    assert!(bench.off("Merge"));
    bench.says(json!({ "t": "toast", "kind": "error", "text": "Not now" }));
    assert!(!bench.off("Merge"));
}

/// The server went before it answered: nothing says whether it heard, so the choice is the user's again, and is never
/// asked again by itself.
#[test]
fn a_cut_gives_the_buttons_back_and_asks_nothing_by_itself() {
    let mut bench = Bench::new(vec![session(json!({}))]);
    bench.click("branch-a-merge");
    assert_eq!(bench.asked().len(), 1);
    bench.cut();
    assert!(!bench.off("Merge"));
    bench.click("branch-a-merge");
    assert!(!bench.off("Merge"), "it could not leave");
    assert!(!bench.rt.state.state.desk.ui().toasts.is_empty(), "and that is said");
    bench.up.store(true, Ordering::SeqCst);
    bench.says(json!({ "t": "hello", "sessions": [session(json!({}))], "preferences": { "language": "en" } }));
    assert!(bench.asked().iter().all(|message| message["action"] != "merge"));
    assert!(!bench.off("Merge"));
}

/// cleaning and merging from a phone need the desktop's leave; reading the branches does not
#[test]
fn a_phone_without_the_leave_reads_the_branches_and_changes_none() {
    let mut bench = Bench::new(vec![session(json!({}))]);
    bench.says(json!({ "t": "deviceScope", "scope": { "messages": ["branches"], "preferences": [], "full": false } }));
    assert!(!bench.reads("Ready to merge"));
    bench.open(None, garden());
    assert!(bench.reads("os/done"));
    assert!(bench.named("Clean 1 branch").is_none());
}

#[test]
fn what_became_of_a_branch_is_told_in_the_conversation() {
    let mut bench = Bench::new(vec![session(json!({ "state": "work", "busySince": 1 }))]);
    let events: Vec<Value> = ["moved", "merged", "discarded", "kept", "cleaned"]
        .iter()
        .enumerate()
        .map(|(at, what)| json!({ "seq": at + 1, "ev": { "k": "branch", "what": what, "branch": "os/old", "base": "main", "behind": 2 } }))
        .collect();
    bench.says(json!({ "t": "log", "sessionId": "a", "events": events }));
    for words in [
        "main moved on since",
        "2 new commits on main since the branch started.",
        "Merged into main",
        "The session goes on in garden, on main.",
        "Branch deleted",
        "os/old and its folder are removed.",
        "Branch kept",
        "The work is committed on os/old, the folder is removed.",
        "Branch cleaned",
        "os/old was cleaned from the project’s branches.",
    ] {
        assert!(bench.reads(words), "{words}: {}", bench.tree());
    }
}

#[test]
fn the_mark_of_the_list_is_an_icon_that_names_the_branch() {
    let bench = Bench::new(vec![session(json!({ "state": "work" }))]);
    assert!(bench.named("On the branch os/pay").is_some());
    let wide = bench.rt.presented("branch-a-mark").expect("the mark").0[2];
    assert!(wide < 20.0, "its icon alone, the branch on hover: {wide}");
    // a branch no session is on yet
    let _: El = written("os/pay", 12.0, &bench.rt.state.look.theme);
}

fn garden() -> Vec<Value> {
    vec![
        row("os/pay", json!({ "folder": "/w/garden/.claude/worktrees/os-pay", "merged": false, "ahead": 2, "at": 9.0 })),
        row("os/done", json!({ "at": 5.0, "name": "Zoe" })),
        row("os/lost", json!({ "at": 4.0, "merged": false, "ahead": 1, "dirty": 3 })),
        row("claude/mine", json!({ "at": 3.0, "claude": true, "inUse": true })),
    ]
}

#[test]
fn cleaning_names_what_goes_and_only_a_click_sends_it() {
    let mut bench = Bench::new(vec![session(json!({ "state": "work", "busySince": 1 }))]);
    bench.open(None, garden());
    assert_eq!(bench.asked(), [json!({ "t": "branches", "cwd": "/w/garden" })]);
    for words in [
        "Branches of garden",
        "Zoe · switched off",
        "Lina · 2 commits ahead",
        "Claude Code · switched off",
        "at work",
        "open elsewhere",
        "1 commit not merged",
        "uncommitted changes",
        "1 folder",
    ] {
        assert!(bench.reads(words), "{words}: {}", bench.tree());
    }
    // the merged one alone is checked; one more turns the button red with what it would lose
    assert!(bench.named("Clean 1 branch").is_some());
    bench.click("branches-row-2");
    assert!(bench.named("Clean 2 branches").is_some());
    assert!(bench.reads("1 commit lost, 3 files lost"));
    assert_eq!(bench.asked(), Vec::<Value>::new(), "checking sends nothing");
    bench.click("branches-clean");
    let done = json!({ "branch": "os/done", "folder": "/w/garden/.claude/worktrees/os-done", "head": "h", "dirty": 0 });
    let lost = json!({ "branch": "os/lost", "folder": "/w/garden/.claude/worktrees/os-lost", "head": "h", "dirty": 3 });
    assert_eq!(bench.asked(), [json!({ "t": "cleanBranches", "cwd": "/w/garden", "branches": [done, lost] })]);
    assert!(bench.off("Clean 2 branches"));
    bench.list(None, vec![garden().remove(2)], vec!["os/lost"]);
    assert!(bench.reads("git refused): os/lost"), "{}", bench.tree());
    assert!(bench.off("Clean 0 branches"), "nothing is checked any more");
}

#[test]
fn a_branch_at_work_or_open_elsewhere_cannot_be_checked() {
    let mut bench = Bench::new(vec![session(json!({ "state": "work", "busySince": 1 }))]);
    bench.open(None, garden());
    bench.click("branches-row-0");
    bench.click("branches-row-3");
    assert!(bench.named("Clean 1 branch").is_some());
    assert!(bench.reads("A session is working on it"));
    assert!(bench.reads("Locked (Claude Code in a terminal"));
}

#[test]
fn the_panel_works_from_the_keyboard_and_escape_closes_it() {
    let mut bench = Bench::new(vec![]);
    bench.open(None, garden());
    assert_eq!(bench.rt.presented_focus_key(), Some("branches-close"));
    bench.rt.update(|_, tx| tx.focus("branches-row-1", true));
    bench.draw();
    bench.key(Key::Enter);
    assert!(bench.off("Clean 0 branches"));
    bench.key(Key::Text(" ".into()));
    assert!(bench.named("Clean 1 branch").is_some());
    bench.key(Key::Escape);
    assert!(bench.rt.state.state.desk.ui().branches_for.is_none());
    assert!(!bench.reads("Branches of garden"));
}

#[test]
fn a_folder_with_nothing_to_clean_or_no_repository_says_so() {
    let mut bench = Bench::new(vec![]);
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_branches(Some("/w/garden"), None)));
    bench.draw();
    assert!(bench.reads("Reading the branches…"));
    bench.list(None, vec![], vec![]);
    assert!(bench.reads("Nothing to clean: no session branch in this project."));
    bench.says(json!({ "t": "branches", "cwd": "/w/garden", "root": "", "branches": [] }));
    assert!(bench.reads("This folder is not in a git repository."), "{}", bench.tree());
}

#[test]
fn a_cut_while_cleaning_gives_the_button_back_and_the_branches_are_read_again() {
    let mut bench = Bench::new(vec![]);
    bench.open(None, garden());
    bench.click("branches-clean");
    assert!(bench.off("Clean 1 branch"));
    bench.asked();
    bench.cut();
    assert!(!bench.off("Clean 1 branch"));
    bench.up.store(true, Ordering::SeqCst);
    bench.says(json!({ "t": "hello", "sessions": [], "preferences": { "language": "en" } }));
    assert_eq!(bench.asked(), [json!({ "t": "branches", "cwd": "/w/garden" })], "read again, not cleaned again");
}

/// Opened in a session's own window, it goes with it: nothing stays open that no window shows.
#[test]
fn the_panel_goes_with_the_window_it_was_opened_in() {
    let mut bench = Bench::new(vec![]);
    let out = "session:a";
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.note_out(out, true)));
    bench.open(None, garden());
    bench.rt.state.branches.panel.as_mut().expect("the panel").window = Some(out.to_owned());
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.note_out("session:b", true)));
    assert!(bench.rt.state.state.desk.ui().branches_for.is_some(), "another window is no matter");
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.note_out(out, false)));
    assert!(bench.rt.state.state.desk.ui().branches_for.is_none());
}

fn machines(state: &str) -> Value {
    json!({ "t": "machines", "machines": [{ "id": "m1", "name": "Studio", "host": "studio.example.ts.net", "state": state }] })
}

#[test]
fn the_branches_of_another_computer_wait_for_it_and_leave_with_it() {
    let mut bench = Bench::new(vec![]);
    let spoke = || json!({ "t": "machine", "id": "m1", "sessions": [], "hello": { "device": { "scope": { "full": true } } } });
    bench.says(machines("online"));
    bench.says(spoke());
    bench.open(Some("m1"), garden());
    assert_eq!(bench.asked(), [json!({ "t": "branches", "cwd": "/w/garden", "machine": "m1" })]);
    assert!(bench.named("On Studio").is_some(), "{}", bench.tree());
    // the same folder of this computer is another one
    bench.list(None, vec![], vec![]);
    assert!(bench.reads("os/done"));
    bench.click("branches-clean");
    assert_eq!(bench.asked()[0]["machine"], "m1");
    bench.says(machines("offline"));
    assert!(bench.reads("Studio"));
    assert_eq!(bench.asked(), Vec::<Value>::new());
    bench.says(machines("online"));
    bench.says(spoke());
    assert_eq!(bench.asked(), [json!({ "t": "branches", "cwd": "/w/garden", "machine": "m1" })], "asked again once it is back");
    bench.says(json!({ "t": "machines", "machines": [] }));
    assert!(bench.rt.state.state.desk.ui().branches_for.is_none(), "removed, it takes its panel with it");
}

// the queue of merges

fn checked(id: &str, more: Value) -> Value {
    let mut told = session(json!({ "id": id }));
    told["worktree"]["canCheck"] = json!(true);
    for (key, value) in more.as_object().expect("an object") {
        told["worktree"][key] = value.clone();
    }
    told
}

fn in_queue(id: &str, name: &str, stage: &str, at: u64) -> Value {
    let mut told = checked(id, json!({ "merge": { "step": "queued", "stage": stage, "at": at } }));
    (told["name"], told["title"]) = (json!(name), Value::Null);
    told
}

impl Bench {
    /// What left that the queue asks: about a branch (its state aside), the settings, the project's commands.
    fn left(&self) -> Vec<Value> {
        self.sent
            .try_iter()
            .map(|text| serde_json::from_str::<Value>(&text).expect("JSON"))
            .filter(|message| message["action"] != "refresh" && ["branch", "preferences", "projectCommands"].iter().any(|kind| message["t"] == *kind))
            .collect()
    }

    fn write(&mut self, typed: &str) {
        self.rt.update(|_, tx| tx.focus("queue-command", true));
        self.draw();
        self.key(Key::Text(typed.into()));
    }

    /// The clock goes on by this many seconds.
    fn later(&mut self, seconds: f64) {
        self.rt.update(|app, tx| {
            crate::poll(app, 1.0 + seconds, tx);
        });
        self.draw();
    }

    fn commands(&mut self, commands: &[(&str, &str)]) {
        let commands: Vec<Value> = commands.iter().map(|(name, command)| json!({ "name": name, "command": command })).collect();
        self.says(json!({ "t": "projectCommands", "sessionId": "a", "commands": commands }));
    }

    /// A project with its scripts, as the server told them.
    fn scripts(&mut self, scripts: Value) {
        self.says(json!({ "t": "preferences", "preferences": { "language": "en", "projectScripts": scripts } }));
    }
}

#[test]
fn a_ready_branch_joins_the_queue() {
    let mut bench = Bench::new(vec![checked("a", json!({}))]);
    bench.click("branch-a-queue");
    assert_eq!(bench.left(), [json!({ "t": "branch", "sessionId": "a", "action": "queue" })]);
    assert!(bench.busy("Merge when ready") && bench.off("Merge"));
    bench.told(in_queue("a", "Lina", "waiting", 1));
    assert!(bench.reads("In the queue for main") && bench.reads("Waiting for its turn"), "{}", bench.tree());
    assert!(!bench.reads("place 1 of 1"), "alone, it has no list");
    assert!(bench.named("Leave the queue").is_some() && bench.named("Merge").is_none());
}

#[test]
fn a_queued_card_says_its_place_and_every_stage() {
    let others = in_queue("b", "Zoe", "checking", 1);
    let mut bench = Bench::new(vec![in_queue("a", "Lina", "waiting", 2), others]);
    for words in ["In the queue for main", "place 2 of 2", "Running the check", "Zoe", "The sessions of the queue, in order"] {
        assert!(bench.reads(words), "{words}: {}", bench.tree());
    }
    for (stage, words) in [
        ("preparing", "Putting its work in one commit"),
        ("rebasing", "Rebasing"),
        ("checking", "Running the check"),
        ("landing", "Merging"),
        ("fixing", "Sent back: the session is fixing it"),
    ] {
        bench.told(in_queue("a", "Lina", stage, 2));
        assert!(bench.reads(words), "{words}: {}", bench.tree());
        assert_eq!(bench.named("Leave the queue").is_some(), stage != "landing", "{stage}");
    }
    let mut busy = in_queue("a", "Lina", "waiting", 2);
    busy["state"] = json!("work");
    bench.told(busy);
    assert!(bench.reads("Waiting for the session to finish"), "it stays while the session works");
    for (why, words) in [("conflict", "Sent back: the session resolves the conflicts"), ("red", "Sent back: the session fixes the check")] {
        let mut back = in_queue("a", "Lina", "fixing", 2);
        back["worktree"]["merge"]["why"] = json!(why);
        bench.told(back);
        assert!(bench.reads(words), "{words}: {}", bench.tree());
    }
}

#[test]
fn a_place_is_left_and_the_button_is_not_busy_from_one_stage_to_the_next() {
    let mut bench = Bench::new(vec![in_queue("a", "Lina", "waiting", 1)]);
    bench.click("branch-a-leaveQueue");
    assert_eq!(bench.left(), [json!({ "t": "branch", "sessionId": "a", "action": "leaveQueue" })]);
    assert!(bench.busy("Leave the queue"));
    bench.told(in_queue("a", "Lina", "rebasing", 1));
    assert!(!bench.off("Leave the queue"), "the next stage gives it back");
}

#[test]
fn each_problem_of_the_queue_says_what_to_do_and_shows_the_end_of_the_output() {
    for (problem, words) in [
        (json!({ "kind": "conflict", "files": ["a.rs", "b.rs"] }), "The rebase on main met conflicts: a.rs, b.rs."),
        (json!({ "kind": "red", "code": 1, "output": "2 tests failed" }), "The project’s check fails (exit code 1)."),
        (json!({ "kind": "noStart", "code": 127, "output": "npm: not found" }), "could not start (exit code 127). Correct it in Settings > Worktrees > By project, then"),
        (json!({ "kind": "timedOut", "minutes": 1, "output": "" }), "The check was stopped after 1 minute."),
        (json!({ "kind": "noCheck" }), "This project has no check command any more."),
    ] {
        let bench = Bench::new(vec![checked("a", json!({ "merge": { "step": "failed", "queued": true, "problem": problem } }))]);
        assert!(bench.reads(words), "{words}: {}", bench.tree());
        if let Some(output) = problem["output"].as_str().filter(|output| !output.is_empty()) {
            assert!(bench.reads(output) && bench.named("End of the check’s output").is_some(), "{}", bench.tree());
        }
    }
    let mut away = checked("a", json!({ "merge": { "step": "failed", "queued": true, "problem": { "kind": "noCheck" } } }));
    away["machine"] = json!("studio");
    let bench = Bench::new(vec![away]);
    assert!(bench.reads("on the session’s computer"), "{}", bench.tree());
}

#[test]
fn trying_again_goes_back_where_it_failed() {
    let failed = |queued: bool| checked("a", json!({ "merge": { "step": "failed", "queued": queued, "problem": { "kind": "stopped" } } }));
    let mut bench = Bench::new(vec![failed(true)]);
    bench.click("branch-a-queue");
    assert_eq!(bench.left()[0]["action"], "queue");
    assert!(bench.busy("Try again"));
    let mut bench = Bench::new(vec![failed(false)]);
    bench.click("branch-a-merge");
    assert_eq!(bench.left()[0]["action"], "merge");
}

/// A card whose project has no check command yet, its dialog open.
fn asking(scripts: Value) -> Bench {
    let mut bench = Bench::new(vec![session(json!({}))]);
    bench.scripts(scripts);
    bench.left();
    bench.click("branch-a-queue");
    bench
}

#[test]
fn without_a_check_command_it_is_asked_for_and_none_is_chosen() {
    let mut bench = asking(json!({}));
    assert!(bench.reads("Which command checks this project?") && bench.reads("garden has no check command yet."), "{}", bench.tree());
    assert_eq!(bench.left(), [json!({ "t": "projectCommands", "sessionId": "a" })], "no place is taken yet");
    bench.commands(&[("dev", "npm run dev"), ("start", "node ."), ("serve:web", "vite"), ("test", "npm test")]);
    assert!(bench.reads("Found in the project") && bench.reads("npm test"), "{}", bench.tree());
    assert!(!bench.reads("npm run dev") && !bench.reads("vite"), "a server that never ends checks nothing");
    assert!(bench.off("Save and join the queue"));
    bench.click("queue-found-test");
    assert!(!bench.off("Save and join the queue"));
}

#[test]
fn saving_writes_the_check_keeps_the_rest_and_then_joins() {
    let mut bench = asking(json!({ "/w/garden": { "setup": "npm ci", "archive": "" }, "/w/web": { "setup": "make", "archive": "", "check": "make test" } }));
    bench.left();
    bench.write("  npm test ");
    bench.key(Key::Enter);
    let sent = bench.left();
    assert_eq!(sent.len(), 1, "{sent:?}");
    let scripts = &sent[0]["preferences"]["projectScripts"];
    assert_eq!(scripts["/w/garden"], json!({ "setup": "npm ci", "archive": "", "check": "npm test" }));
    assert_eq!(scripts["/w/web"]["check"], "make test", "another project keeps its own");
    assert!(bench.busy("Saving…"));
    bench.told(checked("a", json!({})));
    assert_eq!(bench.left(), [json!({ "t": "branch", "sessionId": "a", "action": "queue" })]);
    assert!(!bench.reads("Which command checks this project?"));
}

#[test]
fn a_command_the_server_never_confirms_is_said_and_takes_no_place() {
    let mut bench = asking(json!({}));
    bench.write("npm test");
    bench.key(Key::Enter);
    bench.left();
    bench.later(9.0);
    assert!(bench.reads("the session is not in the queue"), "{}", bench.tree());
    assert!(!bench.off("Save and join the queue"));
    bench.told(checked("a", json!({})));
    assert_eq!(bench.left(), Vec::<Value>::new(), "nothing goes on by itself");
}

#[test]
fn a_cut_while_saving_says_so_and_a_cancel_takes_no_place() {
    let mut bench = asking(json!({}));
    bench.write("npm test");
    bench.key(Key::Enter);
    bench.left();
    bench.cut();
    assert!(bench.reads("the session is not in the queue"), "{}", bench.tree());
    bench.up.store(true, Ordering::SeqCst);
    bench.says(json!({ "t": "hello", "sessions": [checked("a", json!({}))], "preferences": { "language": "en" } }));
    assert!(bench.left().iter().all(|message| message["t"] != "branch"), "nothing goes on by itself");

    let mut bench = asking(json!({}));
    bench.write("npm test");
    bench.key(Key::Enter);
    bench.left();
    bench.click("queue-cancel");
    bench.told(checked("a", json!({})));
    assert_eq!(bench.left(), Vec::<Value>::new());
}

#[test]
fn where_the_settings_cannot_be_written_the_dialog_says_where_to_go() {
    let mut away = session(json!({}));
    away["machine"] = json!("studio");
    let mut bench = Bench::new(vec![away]);
    bench.click("branch-a-queue");
    assert!(bench.reads("Give it on the session’s computer"), "{}", bench.tree());
    assert!(bench.named("Save and join the queue").is_none());
    bench.click("queue-close");
    assert!(!bench.reads("Which command checks this project?"));
}

#[test]
fn a_long_output_is_opened_on_its_end() {
    let output = (0..80).map(|at| format!("line {at}")).collect::<Vec<_>>().join("\n");
    let problem = json!({ "kind": "red", "code": 1, "output": output });
    let bench = Bench::new(vec![checked("a", json!({ "merge": { "step": "failed", "queued": true, "problem": problem } }))]);
    let [_, top, _, tall] = bench.rt.presented("branch-a-output").expect("the output").0;
    let [_, first, _, all] = bench.rt.presented("branch-a-output-text").expect("its words").0;
    assert!(all > tall && first < top && first + all <= top + tall + 1.0, "box {top} {tall}, words {first} {all}");
}
