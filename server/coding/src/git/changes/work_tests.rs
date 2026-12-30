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
        "assigned": { "nodes": [issue(3)] }, "opened": { "nodes": [issue(3), issue(4)] },
    } });
    let items = gathered(from_github("github.com", &answer).unwrap());
    assert_eq!(
        items.iter().map(|item| (item.number.0, item.lists.clone())).collect::<Vec<_>>(),
        [(9.0, vec![WorkList::Mine]), (3.0, vec![WorkList::Issues]), (4.0, vec![WorkList::Issues]), (7.0, vec![WorkList::Review])]
    );
    assert_eq!(items.iter().map(|item| item.assigned).collect::<Vec<_>>(), [false, true, false, false]);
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

#[test]
fn an_item_says_what_is_left_to_resolve_and_whose_it_is() {
    let mut raw = pull(7, "2026-12-27T10:00:00Z");
    raw["reviewThreads"] = json!({ "nodes": [{ "isResolved": false }, { "isResolved": true }, { "isResolved": false }] });
    raw["author"]["avatarUrl"] = json!("https://avatars.githubusercontent.com/u/1");
    let item = item_of_github("github.com", &WorkList::Mine, &raw).unwrap();
    assert_eq!((item.threads.0, item.avatar.as_deref()), (2.0, Some("https://avatars.githubusercontent.com/u/1")));
    let raw = json!({ "iid": 3, "web_url": "u", "author": { "username": "lea", "avatar_url": "/uploads/lea.png" } });
    assert_eq!(item_of_gitlab("gitlab.com", &WorkList::Issues, &raw).unwrap().avatar, None, "not an address of its own");
}

/// The shapes gitlab.com gave of public merge requests on 2026-12-29.
#[test]
fn a_merge_request_gets_its_pipeline_its_approvals_and_its_open_threads() {
    let request = |iid: u32, status: &str| {
        let url = format!("https://gitlab.com/gitlab-org/cli/-/merge_requests/{iid}");
        json!({ "iid": iid, "web_url": url, "references": { "full": format!("gitlab-org/cli!{iid}") }, "detailed_merge_status": status, "has_conflicts": false })
    };
    let raws = [request(4858, "not_approved"), request(4867, "discussions_not_resolved"), request(4526, "requested_changes"), request(4866, "mergeable")];
    let mut items: Vec<WorkItem> = raws.iter().filter_map(|raw| item_of_gitlab("gitlab.com", &WorkList::Review, raw)).collect();
    let verdict = |iid: u32, status: Option<&str>, threads: [u32; 2]| {
        json!({
            "webUrl": format!("https://gitlab.com/gitlab-org/cli/-/merge_requests/{iid}"), "diffStatsSummary": { "additions": 15, "deletions": 2, "fileCount": 2 },
            "headPipeline": status.map(|status| json!({ "status": status })), "approvedBy": { "nodes": [{ "username": "GitLabDuo" }] },
            "resolvableDiscussionsCount": threads[0], "resolvedDiscussionsCount": threads[1],
        })
    };
    let review = json!({ "nodes": [verdict(4858, Some("FAILED"), [4, 4]), verdict(4867, Some("SUCCESS"), [2, 0]), verdict(4526, None, [0, 0])] });
    let answer = json!({ "data": { "currentUser": { "review": review, "mine": { "nodes": [verdict(4866, Some("RUNNING"), [0, 0])] } } } });
    let waiting = [items[0].url.clone()];
    judged(&mut items, &waiting, &answer);
    let read: Vec<_> = items.iter().map(|item| (item.checks.clone(), item.review.clone(), item.threads.0)).collect();
    assert_eq!(
        read,
        [
            (ChecksState::Failure, ReviewState::None, 0.0),
            (ChecksState::Success, ReviewState::Approved, 2.0),
            (ChecksState::None, ReviewState::ChangesRequested, 0.0),
            (ChecksState::Pending, ReviewState::Approved, 0.0),
        ]
    );
    assert_eq!((items[1].added.0, items[1].removed.0, items[1].files.0), (15.0, 2.0, 2.0));
    let before = items.clone();
    judged(&mut items, &[], &json!({ "errors": [{ "message": "Field 'approvedBy' doesn't exist" }] }));
    assert_eq!(items, before, "an older GitLab changes nothing");
}

/// `glab` signed in to a server of its own, whose lists answer and whose GraphQL does not.
struct Glab;

impl crate::git::changes::forges::ForgesDeps for Glab {
    fn enabled(&self, forge: &Forge) -> bool {
        *forge != Forge::Gitea
    }

    fn run<'a>(&'a self, command: &'a str, args: &'a [String], _: Option<&'a Path>) -> futures_util::future::LocalBoxFuture<'a, crate::git::changes::run::CliResult> {
        let said = args.join(" ");
        let issue = json!([{ "iid": 3, "title": "Slow", "web_url": "https://git.acme.dev/acme/api/-/issues/3", "references": { "full": "acme/api#3" }, "updated_at": "2026-12-28T10:00:00Z" }]);
        let answer = match said.as_str() {
            _ if command != "glab" => None,
            "--version" => Some("glab 1.80.0 (abc)".to_owned()),
            "auth status --all" => Some("git.acme.dev\n  ✓ Logged in to git.acme.dev as octo (token)".to_owned()),
            _ if said.contains("graphql") => None,
            _ if said.contains(" issues?") => Some(issue.to_string()),
            _ => Some("[]".to_owned()),
        };
        let code = i32::from(answer.is_none());
        let result = crate::git::changes::run::CliResult { code, stdout: answer.unwrap_or_default(), stderr: String::new(), missing: command != "glab" };
        Box::pin(async move { result })
    }
}

#[tokio::test]
async fn one_forge_is_read_alone_and_says_why_it_cannot_be() {
    let forges = Forges::new(std::rc::Rc::new(Glab));
    let (items, failed) = forges.work_of(&Forge::Gitlab).await.unwrap();
    assert_eq!(items.iter().map(|item| (item.host.as_str(), item.repo.as_str(), item.lists.len())).collect::<Vec<_>>(), [("git.acme.dev", "acme/api", 1)]);
    assert!(failed.is_empty(), "its verdicts are not needed");
    assert_eq!(forges.work_of(&Forge::Github).await, Err((st().forges.missing)("gh")));
}
