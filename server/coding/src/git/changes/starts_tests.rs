use serde_json::json;

use super::*;

#[test]
fn a_pull_request_of_the_project_and_one_of_a_fork_say_where_they_come_from() {
    let raw = |cross: bool, repository: Value| {
        json!({
            "number": 12, "title": "Round the total", "url": "https://github.com/acme/web/pull/12", "headRefName": "total", "baseRefName": "main",
            "isCrossRepository": cross, "headRepository": repository, "headRepositoryOwner": { "login": "lea" },
        })
    };
    let own = github_pull(&raw(false, json!({ "name": "web" }))).unwrap();
    assert_eq!((own.number, own.head.as_str(), own.base.as_str(), own.reference.as_str(), own.fork), (12, "total", "main", "refs/pull/12/head", None));
    let fork = github_pull(&raw(true, json!({ "name": "web-2" }))).unwrap().fork.unwrap();
    assert_eq!((fork.owner.as_str(), fork.repo.as_deref()), ("lea", Some("lea/web-2")));
    assert_eq!(github_pull(&raw(true, json!(null))).unwrap().fork.unwrap().repo, None);
    assert_eq!(github_pull(&json!({ "message": "Not Found" })), None);
}

#[test]
fn a_merge_request_names_its_fork_by_the_whole_path() {
    let raw = |source: u32| json!({ "iid": 4, "title": "T", "web_url": "https://gitlab.com/a/b/-/merge_requests/4", "source_branch": "x", "target_branch": "main", "source_project_id": source, "target_project_id": 1 });
    assert_eq!(gitlab_pull(&raw(1), None).unwrap().fork, None);
    let pull = gitlab_pull(&raw(2), Some(&json!({ "path_with_namespace": "lea/tools/b" }))).unwrap();
    assert_eq!((pull.reference.as_str(), pull.fork), ("refs/merge-requests/4/head", Some(Fork { owner: "lea".to_owned(), repo: Some("lea/tools/b".to_owned()) })));
}

#[test]
fn the_lists_keep_what_can_be_opened() {
    let raw = json!([
        { "number": 3, "title": "Slow", "url": "https://github.com/acme/web/issues/3", "author": { "login": "lea" } },
        { "number": 4, "title": "No address", "url": "javascript:alert(1)" },
    ]);
    let items = items_of(&Forge::Github, &raw);
    assert_eq!(items, [StartItem { number: Num(3.0), title: "Slow".to_owned(), url: "https://github.com/acme/web/issues/3".to_owned(), author: "lea".to_owned() }]);
}
