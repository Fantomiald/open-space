//! The first half of the old `forges.test.ts`: what the addresses and the CLIs say (shapes taken from gh 2.105 and gt 2.0).

use serde_json::{Value, json};
use shared::types::{ChecksState, Forge, ForgeAccount, ForgeStatus, PullRequestState, ReviewState};

use super::*;

fn repo(host: &str, repo: &str) -> Option<(String, String)> {
    Some((host.to_owned(), repo.to_owned()))
}

fn account(host: &str, user: &str) -> ForgeAccount {
    ForgeAccount { host: host.to_owned(), user: user.to_owned() }
}

/// finds the repository of a git remote, whatever its form
#[test]
fn finds_the_repository_of_a_git_remote() {
    let cases = [
        ("https://github.com/Acme/app.git", repo("github.com", "Acme/app")),
        ("https://github.com/Acme/app", repo("github.com", "Acme/app")),
        ("http://10.0.0.5:3000/team/app.git\n", repo("10.0.0.5:3000", "team/app")),
        ("https://git.example.com/gitea/team/app.git", repo("git.example.com", "team/app")),
        // the port of SSH is not the forge's web one
        ("ssh://git@git.example.com:2222/team/app.git", repo("git.example.com", "team/app")),
        ("git@github.com:Acme/my.app.git", repo("github.com", "Acme/my.app")),
        ("git.example.com:team/app", repo("git.example.com", "team/app")),
        ("C:/work/app", None),
        ("/srv/git/app.git", None),
        ("https://github.com/Acme", None),
        ("", None),
    ];
    for (remote, expected) in cases {
        assert_eq!(parse_remote(remote).map(|found| (found.host, found.repo)), expected, "{remote}");
    }
}

/// reads a pull request address of GitHub and of Gitea, under a sub-path too, and nothing else
#[test]
fn reads_a_pull_request_address() {
    let read = |address: &str| parse_pull_request_url(address).map(|found| (found.host, found.repo, found.number));
    let found = |host: &str, repo: &str, number: u32| Some((host.to_owned(), repo.to_owned(), number));
    assert_eq!(read("https://github.com/Acme/app/pull/12"), found("github.com", "Acme/app", 12));
    assert_eq!(read("https://github.com/Acme/app/pull/12/files#diff"), found("github.com", "Acme/app", 12));
    assert_eq!(read("http://10.0.0.5:3000/team/app/pulls/31"), found("10.0.0.5:3000", "team/app", 31));
    assert_eq!(read("https://git.example.com/gitea/team/app/pulls/7"), found("git.example.com", "team/app", 7));
    assert_eq!(read("https://gitlab.com/acme/shop/web/-/merge_requests/12/diffs"), found("gitlab.com", "acme/shop/web", 12));
    for wrong in [
        "https://gitlab.com/acme/-/merge_requests/12",
        "https://gitlab.com/acme/web/-/issues/12",
        "https://github.com/Acme/app/issues/12",
        "https://github.com/Acme/app/pull/new",
        "https://github.com/pull/12",
        "file:///Acme/app/pull/12",
        "not a url",
        "https://github.com/Acme/app/pull/0",
        "https://github.com/Acme/app/pull/1234567890",
    ] {
        assert_eq!(read(wrong), None, "{wrong}");
    }
}

/// takes github.com for GitHub, and another host for the Gitea one of whose accounts it is
#[test]
fn takes_github_com_for_github() {
    let status = |forge: Forge, cli: &str, accounts: Vec<ForgeAccount>| ForgeStatus { forge, cli: cli.to_owned(), version: Some("1".to_owned()), accounts, error: None };
    let statuses = [
        status(Forge::Github, "gh", vec![account("github.com", "octo")]),
        status(Forge::Gitea, "gt", vec![account("http://10.0.0.5:3000", "me"), account("https://git.example.com", "me")]),
    ];
    let target = |forge: Forge, host: &str| Some(ForgeTarget { forge, host: host.to_owned() });
    assert_eq!(forge_for("github.com", &[]), target(Forge::Github, "github.com"));
    assert_eq!(forge_for("10.0.0.5:3000", &statuses), target(Forge::Gitea, "http://10.0.0.5:3000"));
    assert_eq!(forge_for("git.example.com", &statuses), target(Forge::Gitea, "https://git.example.com"), "an SSH remote names the hostname alone");
    assert_eq!(forge_for("bitbucket.org", &statuses), None);
}

/// takes the checks together: a failure first, then one still running, then all passed
#[test]
fn takes_the_checks_together() {
    assert_eq!(checks_of(&[]), ChecksState::None);
    assert_eq!(checks_of(&["SUCCESS", "IN_PROGRESS", "FAILURE"]), ChecksState::Failure);
    assert_eq!(checks_of(&["success", "error"]), ChecksState::Failure);
    assert_eq!(checks_of(&["SUCCESS", "QUEUED"]), ChecksState::Pending);
    assert_eq!(checks_of(&["success", "pending"]), ChecksState::Pending);
    assert_eq!(checks_of(&["SUCCESS", "SKIPPED", "NEUTRAL"]), ChecksState::Success);
}

fn with(mut value: Value, more: Value) -> Value {
    value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    value
}

/// reads gh pr view: its state, its checks run or reported, and the review
#[test]
fn reads_gh_pr_view() {
    let merged = json!({
        "isDraft": false, "number": 65, "reviewDecision": "", "state": "MERGED", "title": "feat: quiet runs", "url": "https://github.com/Acme/app/pull/65", "latestReviews": [],
        "statusCheckRollup": [{ "__typename": "CheckRun", "conclusion": "SUCCESS", "name": "check (ubuntu-latest)", "status": "COMPLETED" }],
    });
    assert_eq!(
        from_gh(&merged),
        Some(PullRequestRead {
            number: 65.0,
            url: "https://github.com/Acme/app/pull/65".to_owned(),
            title: "feat: quiet runs".to_owned(),
            state: PullRequestState::Merged,
            checks: ChecksState::Success,
            review: ReviewState::None,
            base: None,
            head: None,
            head_sha: None,
            changes_at: None,
            conflicts: None,
        })
    );
    let running = json!([merged["statusCheckRollup"][0], { "__typename": "CheckRun", "conclusion": "", "status": "IN_PROGRESS" }]);
    let draft = from_gh(&with(merged.clone(), json!({ "state": "OPEN", "isDraft": true, "statusCheckRollup": running }))).unwrap();
    assert_eq!(draft.state, PullRequestState::Draft);
    assert_eq!(draft.checks, ChecksState::Pending, "a check run not completed yet");
    let read = |more: Value| from_gh(&with(merged.clone(), more)).unwrap();
    assert_eq!(read(json!({ "statusCheckRollup": [{ "__typename": "StatusContext", "context": "ci/legacy", "state": "FAILURE" }] })).checks, ChecksState::Failure);
    assert_eq!(read(json!({ "state": "CLOSED" })).state, PullRequestState::Closed);
    assert_eq!(read(json!({ "reviewDecision": "CHANGES_REQUESTED" })).review, ReviewState::ChangesRequested);
    let reviewed = |decision: &str, state: &str| read(json!({ "reviewDecision": decision, "latestReviews": [{ "author": { "login": "ana" }, "state": state }] })).review;
    assert_eq!(reviewed("REVIEW_REQUIRED", "COMMENTED"), ReviewState::Commented);
    assert_eq!(reviewed("", "APPROVED"), ReviewState::Approved, "no review required: the reviews say it");
    let branches = read(json!({ "baseRefName": "main", "headRefName": "é".repeat(300), "headRefOid": "abc" }));
    assert_eq!((branches.base.as_deref(), branches.head.map(|head| head.chars().count()), branches.head_sha.as_deref()), (Some("main"), Some(200), Some("abc")));
    assert_eq!(from_gh(&json!({ "title": "no number" })), None);
}

/// reads gt pr view and gt pr checks, the latest review of each reviewer counting
#[test]
fn reads_gt_pr_view_and_gt_pr_checks() {
    let view = json!({ "draft": false, "merged": false, "number": 31, "review_decision": "", "state": "open", "title": "chore: release", "url": "http://10.0.0.5:3000/team/app/pulls/31", "reviews": [] });
    let read = |more: Value, checks: Value| from_gt(&with(view.clone(), more), &checks).unwrap();
    let plain = read(json!({}), json!([{ "name": "CI / tests (push)", "state": "success" }]));
    assert_eq!(
        (plain.number, plain.url.as_str(), plain.title.as_str(), plain.state, plain.checks, plain.review),
        (31.0, "http://10.0.0.5:3000/team/app/pulls/31", "chore: release", PullRequestState::Open, ChecksState::Success, ReviewState::None)
    );
    assert_eq!(read(json!({ "merged": true, "state": "merged" }), json!([])).state, PullRequestState::Merged);
    assert_eq!(read(json!({ "state": "closed" }), json!([])).state, PullRequestState::Closed);
    assert_eq!(read(json!({ "draft": true }), json!([])).state, PullRequestState::Draft);
    assert_eq!(read(json!({}), json!([])).checks, ChecksState::None);
    assert_eq!(read(json!({}), json!([{ "name": "a", "state": "success" }, { "name": "b", "state": "pending" }])).checks, ChecksState::Pending);
    assert_eq!(read(json!({ "review_decision": "changes_requested" }), json!([])).review, ReviewState::ChangesRequested);
    let reviews = json!([
        { "author": "henri", "state": "APPROVED", "submitted_at": "2026-01-15T09:02:01Z", "dismissed": false },
        { "author": "henri", "state": "REQUEST_CHANGES", "submitted_at": "2026-01-13T01:55:46Z", "dismissed": false },
        { "author": "zoe", "state": "REQUEST_CHANGES", "submitted_at": "2026-01-16T00:00:00Z", "dismissed": true },
    ]);
    assert_eq!(read(json!({ "reviews": reviews }), json!([])).review, ReviewState::Approved, "changes asked, then approved; a dismissed review does not count");
    let commented = json!([{ "author": "zoe", "state": "COMMENT", "submitted_at": "2026-01-16T00:00:00Z" }]);
    assert_eq!(read(json!({ "reviews": commented }), json!([])).review, ReviewState::Commented);
}

/// reads the accounts of gh auth status and of gt auth status
#[test]
fn reads_the_accounts() {
    let working = gh_accounts(&json!({ "hosts": { "github.com": [{ "state": "success", "active": true, "host": "github.com", "login": "octo", "token": "keyring" }] } }));
    assert_eq!(working, (vec![account("github.com", "octo")], None));
    let (accounts, error) = gh_accounts(&json!({ "hosts": { "github.com": [{ "state": "error", "host": "github.com", "login": "octo", "error": "token expired" }] } }));
    assert_eq!(accounts, []);
    assert!(error.is_some_and(|error| error.contains("token expired")));
    assert_eq!(
        gt_accounts(&json!([{ "active": true, "host": "http://10.0.0.5:3000", "user": "me" }, { "active": true, "host": "https://git.example.com/", "user": "alice" }])),
        [account("http://10.0.0.5:3000", "me"), account("https://git.example.com", "alice")]
    );
}

/// says whether it conflicts with its base, once GitHub worked it out
#[test]
fn says_whether_a_pull_request_conflicts_with_its_base() {
    let conflicts = |mergeable: &str| from_gh(&json!({ "number": 1, "url": "https://github.com/a/b/pull/1", "mergeable": mergeable })).unwrap().conflicts;
    assert_eq!((conflicts("CONFLICTING"), conflicts("MERGEABLE"), conflicts("UNKNOWN")), (Some(true), Some(false), None));
    assert!(GH_FIELDS.split(',').any(|field| field == "mergeable"));
}

#[test]
fn keeps_the_whole_path_of_a_project_in_a_group_s_group() {
    let path = |remote: &str| parse_remote(remote).and_then(|found| found.path);
    assert_eq!(path("git@gitlab.com:acme/shop/web.git").as_deref(), Some("acme/shop/web"));
    assert_eq!(path("https://gitlab.com/acme/web.git"), None);
    assert_eq!(forge_for("gitlab.com", &[]), Some(ForgeTarget { forge: Forge::Gitlab, host: "gitlab.com".to_owned() }));
}
