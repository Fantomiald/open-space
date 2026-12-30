//! `src/state/starts.test.ts`

use serde_json::json;

use crate::protocol::{FolderRepo, Isolation, StartPoints};
use crate::state::list::starts::{StartFrom, StartKind, isolation_of, issue_ticket, pull_number, start_groups, start_id};

fn repo() -> FolderRepo {
    FolderRepo { root: "/work/web".into(), branch: "main".into(), branches: vec!["main".into(), "next".into()], ..FolderRepo::default() }
}

fn points() -> StartPoints {
    serde_json::from_value(json!({
        "worktrees": [{ "folder": "/work/trees/pay", "branch": "pay" }], "remote": ["release"], "repo": "acme/web",
        "pulls": [{ "number": 12, "title": "Round the total", "url": "https://github.com/acme/web/pull/12", "author": "lea" }],
        "issues": [{ "number": 7, "title": "Export is slow", "url": "https://github.com/acme/web/issues/7", "author": "sam" }],
    }))
    .unwrap()
}

fn ids(points: Option<&StartPoints>, query: &str) -> Vec<String> {
    start_groups(&repo(), points, query).into_iter().flat_map(|(_, rows)| rows).map(|row| row.id).collect()
}

#[test]
fn lists_the_branches_the_worktrees_the_pull_requests_and_the_issues() {
    let points = points();
    assert_eq!(ids(Some(&points), ""), ["branch-main", "branch-next", "branch-release", "worktree-/work/trees/pay", "pull-12", "issue-7"]);
    let groups = start_groups(&repo(), Some(&points), "");
    let branches = groups.iter().find(|(kind, _)| *kind == StartKind::Branches).unwrap();
    assert_eq!(branches.1.iter().map(|row| row.remote).collect::<Vec<_>>(), [false, false, true]);
    assert_eq!(ids(None, ""), ["branch-main", "branch-next"]);
}

#[test]
fn finds_by_name_title_author_number_or_address() {
    let points = points();
    let found = |query: &str| ids(Some(&points), query);
    assert_eq!(found("REL"), ["branch-release"]);
    assert_eq!(found("sam"), ["issue-7"]);
    assert_eq!(found("#12"), ["pull-12"]);
    assert_eq!(found("#7"), ["issue-7"]);
    assert_eq!(found("#99"), ["pull-99"]);
    assert_eq!(found("https://github.com/Acme/web/pull/99/files"), ["pull-99"]);
    assert!(found("https://github.com/other/web/pull/99").is_empty() && found("nothing").is_empty());
    assert!(ids(Some(&StartPoints { repo: None, ..points.clone() }), "99").is_empty());
    assert_eq!(pull_number("https://gitlab.com/a/b/c/-/merge_requests/4", "a/b/c"), Some(4));
    assert_eq!(pull_number("#0", "a/b"), None);
}

#[test]
fn knows_the_row_of_what_was_chosen_the_base_when_nothing_was() {
    for row in start_groups(&repo(), Some(&points()), "").into_iter().flat_map(|(_, rows)| rows) {
        assert_eq!(start_id(Some(&row.from), "main"), row.id);
    }
    assert_eq!(start_id(None, "next"), "branch-next");
}

#[test]
fn asks_the_server_for_one_start_only() {
    let base = |from: StartFrom| isolation_of(Some(&from), "main");
    assert_eq!(isolation_of(None, "main"), Isolation::default());
    assert_eq!(base(StartFrom::Branch("main".into())), Isolation::default());
    assert_eq!(base(StartFrom::Branch("next".into())), Isolation { base: Some("next".into()), ..Isolation::default() });
    assert_eq!(base(StartFrom::Worktree { folder: "/w".into(), branch: "pay".into() }), Isolation { worktree: Some("/w".into()), ..Isolation::default() });
    assert_eq!(base(StartFrom::Pull { number: 12, title: String::new() }), Isolation { pull: Some(12), ..Isolation::default() });
    assert_eq!(issue_ticket(7, "Export is slow", "https://a.b/7").key, "#7");
}
