//! src/state/worktrees.test.ts.

use serde_json::{Value, json};

use super::{read, with};
use crate::protocol::{BranchRow, BranchStatus, FolderRepo, Isolate, Session};
use crate::state::list::worktrees::*;

fn session(id: &str, state: &str, more: Value) -> Session {
    let base = json!({ "id": id, "name": id, "cwd": "/work/garden", "state": state, "stateSince": 1000, "createdAt": 0, "turns": 1, "lastSeq": 5 });
    read(with(base, more))
}

fn repo(branch: &str) -> FolderRepo {
    read(json!({ "root": "/work/garden", "sub": "", "branch": branch, "branches": ["main"], "dirty": 0, "merged": 0 }))
}

fn status(more: Value) -> Value {
    with(json!({ "ahead": 0, "behind": 0, "files": 0, "dirty": 0, "head": "abc" }), more)
}

const ROOT: &str = "/work/garden/.claude/worktrees/os-lina-pay";

fn worktree(more: Value) -> Value {
    with(json!({ "branch": "os/lina-pay", "base": "main", "root": ROOT, "mainRoot": "/work/garden", "home": "/work/garden" }), more)
}

fn row(branch: &str, more: Value) -> BranchRow {
    read(with(json!({ "branch": branch, "folder": null, "base": "main", "head": "a".repeat(40), "at": 1, "ahead": 0, "dirty": 0, "merged": true, "claude": false }), more))
}

/// counts the sessions of the main checkout, resting ones included, not the isolated ones nor those elsewhere
#[test]
fn counts_the_sessions_of_the_main_checkout() {
    let all = [
        session("Hugo", "work", json!({ "cwd": "/work/garden/mobile", "stateSince": 3 })),
        session("Zoe", "wait", json!({ "resting": true, "stateSince": 5 })),
        session("Lina", "wait", json!({ "cwd": ROOT, "worktree": worktree(json!({})) })),
        session("Tom", "work", json!({ "cwd": "/work/garden-web" })),
    ];
    let names = |except| occupants(&all, "/work/garden", except).iter().map(|one| one.name.as_str()).collect::<Vec<_>>();
    assert_eq!(names(None), ["Zoe", "Hugo"]);
    assert_eq!(names(Some("Zoe")), ["Hugo"]);
}

/// offers it when the folder is taken (checked), always when asked, and checked off when told never
#[test]
fn offers_isolation_when_the_folder_is_taken() {
    let offer = |mode, branch: Option<&str>, taken| {
        let repo = branch.map(repo);
        let offer = isolation_offer(&mode, repo.as_ref(), taken);
        (offer.shown, offer.checked)
    };
    assert_eq!(offer(Isolate::Busy, Some("main"), 0), (false, false));
    assert_eq!(offer(Isolate::Busy, Some("main"), 1), (true, true));
    assert_eq!(offer(Isolate::Always, Some("main"), 0), (true, true));
    assert_eq!(offer(Isolate::Never, Some("main"), 2), (true, false));
    assert_eq!(offer(Isolate::from("ask"), Some("main"), 2), (true, false), "a word this window does not know ticks nothing");
    assert_eq!(offer(Isolate::Busy, None, 2), (false, false));
    assert_eq!(offer(Isolate::Always, Some(""), 2), (false, false), "a detached checkout has no base");
}

/// shows the branch the server will name
#[test]
fn shows_the_branch_the_server_will_name() {
    assert_eq!(branch_preview("Lina", "Ajoute Apple Pay au checkout"), "os/apple-pay-checkout");
    assert_eq!(branch_preview("Zoé", ""), "os/zoe");
}

fn isolated(state: &str, more: Value) -> Session {
    session("Lina", state, json!({ "worktree": worktree(more) }))
}

/// shows ready when it waits and its branch has news, unless put off for this state of the branch
#[test]
fn shows_ready_when_its_branch_has_news() {
    let news = status(json!({ "ahead": 2, "files": 3 }));
    let ready = isolated("wait", json!({ "status": news }));
    let news: BranchStatus = read(news);
    assert_eq!(branch_card(&ready, None), Some(BranchCard::Ready(&news)));
    assert_eq!(branch_card(&ready, Some(&branch_signature(&news))), None);
    assert!(branch_card(&ready, Some(&branch_signature(&read(status(json!({ "ahead": 1 })))))).is_some(), "a change brings it back");
    assert_eq!(branch_card(&isolated("work", json!({ "status": status(json!({ "ahead": 2 })) })), None), None);
    assert_eq!(branch_card(&isolated("wait", json!({ "status": status(json!({})) })), None), None, "nothing new");
    assert_eq!(branch_card(&session("Lina", "wait", json!({})), None), None);
}

/// shows the failure of a merge, and nothing while it merges
#[test]
fn shows_the_failure_of_a_merge() {
    let failed = isolated("wait", json!({ "merge": { "step": "failed", "problem": { "kind": "behind" } } }));
    assert_eq!(branch_card(&failed, None), Some(BranchCard::Failed));
    let merging = isolated("wait", json!({ "status": status(json!({ "ahead": 1 })), "merge": { "step": "asked", "retried": false } }));
    assert_eq!(branch_card(&merging, None), None);
}

/// asks before switching off only with work on the branch, and shows the main folder
#[test]
fn asks_before_switching_off_only_with_work_on_the_branch() {
    assert!(asks_before_switching_off(&isolated("wait", json!({ "status": status(json!({ "dirty": 1 })) }))));
    assert!(!asks_before_switching_off(&isolated("wait", json!({ "status": status(json!({})) }))));
    assert!(asks_before_switching_off(&isolated("wait", json!({}))), "not known yet: asked");
    assert!(!asks_before_switching_off(&session("Lina", "wait", json!({}))));
    assert_eq!(shown_folder(&session("Lina", "wait", json!({ "cwd": ROOT, "worktree": worktree(json!({})) }))), "/work/garden");
}

fn panel() -> (Vec<BranchRow>, Vec<Session>) {
    let on = |root: &str, branch: &str| json!({ "worktree": worktree(json!({ "root": root, "branch": branch })) });
    let lina = session("Lina", "work", on("/w/os-lina", "os/lina-pay"));
    let zoe = session("Zoe", "wait", with(on("/w/os-zoe", "os/zoe-hero"), json!({ "resting": true })));
    let rows = vec![
        row("os/lina-pay", json!({ "folder": "/w/os-lina", "merged": false, "ahead": 3, "at": 50 })),
        row("os/zoe-hero", json!({ "folder": "/w/os-zoe", "at": 40 })),
        row("os/hugo-migration", json!({ "name": "Hugo", "at": 30 })),
        row("os/tom-dark", json!({ "merged": false, "ahead": 2, "name": "Tom", "at": 20 })),
        row("os/nora-links", json!({ "folder": "/w/os-nora", "merged": false, "dirty": 4, "at": 10 })),
    ];
    (rows, vec![lina, zoe])
}

/// finds the session on each branch and how it is doing
#[test]
fn finds_the_session_on_each_branch() {
    let (rows, sessions) = panel();
    let lines: Vec<(&str, Option<&str>, RowSession, bool)> =
        branch_lines(&rows, &sessions, None).iter().map(|line| (line.row.branch.as_str(), line.name, line.state, line.locked)).collect();
    assert_eq!(
        lines,
        [
            ("os/lina-pay", Some("Lina"), RowSession::Working, true),
            ("os/zoe-hero", Some("Zoe"), RowSession::Resting, false),
            ("os/hugo-migration", Some("Hugo"), RowSession::Off, false),
            ("os/tom-dark", Some("Tom"), RowSession::Off, false),
            ("os/nora-links", None, RowSession::Off, false),
        ]
    );
}

/// checks the merged branches nobody works on, and says what the others would lose
#[test]
fn checks_the_merged_branches_nobody_works_on() {
    let (rows, sessions) = panel();
    let lines = branch_lines(&rows, &sessions, None);
    let mut checked = checked_by_default(&lines);
    let branches: Vec<&str> = lines.iter().filter(|line| checked.contains(&key_of(line))).map(|line| line.row.branch.as_str()).collect();
    assert_eq!((branches, checked.len()), (vec!["os/zoe-hero", "os/hugo-migration"], 2));
    assert_eq!(loss(&lines, &checked), Loss { commits: 0, files: 0 });
    checked.extend([key_of(&lines[3]), key_of(&lines[4])]);
    assert_eq!(loss(&lines, &checked), Loss { commits: 2, files: 4 });
}

/// a worktree still in use (Claude Code in a terminal) is locked, and never checked
#[test]
fn a_worktree_still_in_use_is_locked() {
    let rows = [row("worktree-spike", json!({ "folder": "/w/spike", "claude": true, "inUse": true }))];
    let lines = branch_lines(&rows, &[], None);
    assert!(lines[0].locked);
    assert!(checked_by_default(&lines).is_empty());
}

/// are never matched with a session of the other, whose paths can be the same
#[test]
fn a_branch_is_never_matched_with_a_session_of_another_computer() {
    let rows = [row("os/lina-pay", json!({ "folder": ROOT }))];
    let here = session("here", "work", json!({ "name": "Here", "worktree": worktree(json!({})) }));
    let there = session("abcd1234_s1", "work", json!({ "name": "There", "machine": "abcd1234", "worktree": worktree(json!({})) }));
    let name = |sessions: &[Session], machine| branch_lines(&rows, sessions, machine)[0].name.map(str::to_owned);
    assert_eq!(name(&[there.clone(), here.clone()], None).as_deref(), Some("Here"));
    assert_eq!(name(&[here, there.clone()], Some("abcd1234")).as_deref(), Some("There"));
    assert!(branch_lines(&rows, &[there], None)[0].session.is_none());
}
