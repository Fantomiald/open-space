use serde_json::json;
use shared::types::WorkList;

use super::*;
use crate::git::worktrees::testing::{scratch, write};

fn pull(number: u32, updated: &str) -> Value {
    json!({
        "__typename": "PullRequest", "number": number, "title": "Round the total", "url": format!("https://github.com/acme/web/pull/{number}"), "isDraft": false, "updatedAt": updated,
        "body": " Why ", "headRefName": "total", "baseRefName": "main", "additions": 12, "deletions": 3, "changedFiles": 2, "reviewDecision": "CHANGES_REQUESTED", "mergeable": "CONFLICTING",
        "repository": { "nameWithOwner": "acme/web" }, "author": { "login": "lea" }, "comments": { "totalCount": 4 }, "labels": { "nodes": [{ "name": "bug", "color": "d73a4a" }] },
        "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "state": "FAILURE" } } }] },
    })
}

fn issue(number: u32) -> Value {
    json!({
        "__typename": "Issue", "number": number, "title": "Export is slow", "url": format!("https://github.com/acme/api/issues/{number}"), "updatedAt": "2026-12-28T10:00:00Z", "body": "",
        "repository": { "nameWithOwner": "acme/api" }, "author": null, "comments": { "totalCount": 0 }, "labels": { "nodes": [] },
    })
}

#[test]
fn github_is_asked_for_every_list_at_once() {
    let query = github_query();
    for words in ["review-requested:@me", "is:pr is:open archived:false author:@me", "is:issue is:open archived:false assignee:@me", "fragment Pull on PullRequest"] {
        assert!(query.contains(words), "{words}");
    }
}

#[test]
fn what_github_answers_becomes_one_list_each_item_once_the_latest_first() {
    let answer = json!({ "data": {
        "review": { "nodes": [pull(7, "2026-12-27T10:00:00Z"), {}] }, "mine": { "nodes": [pull(9, "2026-12-29T10:00:00Z")] },
        "assigned": { "nodes": [issue(3)] }, "opened": { "nodes": [issue(3)] },
    } });
    let items = gathered(from_github("github.com", &answer).unwrap());
    assert_eq!(
        items.iter().map(|item| (item.number.0, item.lists.clone())).collect::<Vec<_>>(),
        [(9.0, vec![WorkList::Mine]), (3.0, vec![WorkList::Issues]), (7.0, vec![WorkList::Review])]
    );
    let first = &items[0];
    assert_eq!((&first.kind, &first.checks, &first.review, first.conflicts), (&WorkKind::Pull, &ChecksState::Failure, &ReviewState::ChangesRequested, true));
    assert_eq!((first.repo.as_str(), first.author.as_str(), first.body.as_str(), first.labels[0].color.as_str()), ("acme/web", "lea", "Why", "#d73a4a"));
    assert_eq!((&items[1].kind, items[1].author.as_str(), &items[1].checks), (&WorkKind::Issue, "", &ChecksState::None));
    assert!(from_github("github.com", &json!({ "message": "Bad credentials" })).is_none());
}

#[test]
fn what_gitlab_answers_keeps_the_whole_path_of_its_project() {
    let raw = json!({
        "iid": 12, "title": "Round", "web_url": "https://gitlab.com/acme/shop/web/-/merge_requests/12", "references": { "full": "acme/shop/web!12" }, "author": { "username": "lea" },
        "draft": true, "source_branch": "total", "target_branch": "main", "has_conflicts": false, "user_notes_count": 2, "labels": ["bug"], "description": "Why", "updated_at": "2026-12-28T10:00:00.000Z",
    });
    let item = item_of_gitlab("gitlab.com", &WorkList::Review, &raw).unwrap();
    assert_eq!((item.repo.as_str(), item.number.0, &item.kind, &item.state), ("acme/shop/web", 12.0, &WorkKind::Pull, &PullRequestState::Draft));
    assert_eq!(item_of_gitlab("gitlab.com", &WorkList::Issues, &json!({ "iid": 3, "web_url": "u", "references": { "full": "acme/web2#3" } })).unwrap().repo, "acme/web2");
    assert!(gitlab_paths("octo")[0].1.contains("reviewer_username=octo"));
}

#[test]
fn an_item_knows_the_folder_of_its_repository() {
    let top = scratch();
    let web = top.path.join("web");
    write(&web.join(".git").join("config"), "[remote \"origin\"]\n\turl = git@github.com:Lea/web.git\n[remote \"upstream\"]\n\turl = https://github.com/acme/web.git\n");
    let folder = web.to_string_lossy().into_owned();
    let mut items = gathered([item_of_github("github.com", &WorkList::Mine, &pull(1, "")).unwrap(), item_of_github("github.com", &WorkList::Issues, &issue(2)).unwrap()]);
    placed(&mut items, &[top.path.to_string_lossy().into_owned(), folder.clone()]);
    let placed: Vec<_> = items.iter().map(|item| (item.repo.as_str(), item.folder.clone())).collect();
    assert!(placed.contains(&("acme/web", Some(folder))) && placed.contains(&("acme/api", None)), "{placed:?}");
}
