use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use serde_json::json;
use shared::types::Forge;

use super::*;
use crate::git::changes::forges::{ForgesDeps, Locate};
use crate::git::changes::run::CliResult;

const STATUS: &str = "gitlab.com\n  \u{2713} Logged in to gitlab.com as octo (/home/octo/.config/glab-cli/config.yml)\ngit.acme.dev\n  \u{2713} Logged in to git.acme.dev as octo.acme (GITLAB_TOKEN)\nbroken.dev\n  x broken.dev: API call failed\n";

struct Fake {
    on: bool,
    asked: RefCell<Vec<Vec<String>>>,
}

fn said(code: i32, stdout: &str) -> CliResult {
    CliResult { code, stdout: stdout.to_owned(), stderr: String::new(), missing: false }
}

fn request(state: &str) -> Value {
    json!({
        "iid": 12, "title": "Round the total", "web_url": "https://gitlab.com/acme/shop/web/-/merge_requests/12", "state": state, "draft": false,
        "source_branch": "total", "target_branch": "main", "sha": "abc1234", "has_conflicts": false, "detailed_merge_status": "mergeable",
        "head_pipeline": { "status": "failed" }, "source_project_id": 7, "target_project_id": 7,
    })
}

impl ForgesDeps for Fake {
    fn enabled(&self, forge: &Forge) -> bool {
        self.on && *forge == Forge::Gitlab
    }
    fn run<'a>(&'a self, command: &'a str, args: &'a [String], _: Option<&'a Path>) -> LocalBoxFuture<'a, CliResult> {
        async move {
            if command != "glab" {
                return CliResult { code: -1, stdout: String::new(), stderr: String::new(), missing: true };
            }
            self.asked.borrow_mut().push(args.to_vec());
            let path = args.iter().find(|arg| arg.starts_with("projects/")).map_or("", String::as_str);
            match args[0].as_str() {
                "--version" => said(0, "glab 1.90.0 (abc)\n"),
                "auth" => said(1, STATUS),
                _ if args.iter().any(|arg| arg == "POST") => said(0, &request("opened").to_string()),
                _ if path.ends_with("/approvals") => said(0, r#"{"approved_by":[{"user":{"username":"lea"}}]}"#),
                _ if path.contains("?state=opened") => said(0, &json!([request("opened")]).to_string()),
                _ if path == "projects/lea%2Fweb" => said(0, r#"{"id":9}"#),
                _ if path == "projects/acme%2Fshop%2Fweb" => said(0, r#"{"id":7}"#),
                _ => said(0, &request("opened").to_string()),
            }
        }
        .boxed_local()
    }
}

fn forges(on: bool) -> (Rc<Fake>, Forges) {
    let fake = Rc::new(Fake { on, asked: RefCell::default() });
    (fake.clone(), Forges::new(fake))
}

fn target() -> ForgeTarget {
    ForgeTarget { forge: Forge::Gitlab, host: "gitlab.com".to_owned() }
}

#[test]
fn the_accounts_that_work_are_read_from_what_glab_says() {
    let accounts: Vec<(String, String)> = gitlab_accounts(STATUS).into_iter().map(|account| (account.host, account.user)).collect();
    assert_eq!(accounts, [("gitlab.com".to_owned(), "octo".to_owned()), ("git.acme.dev".to_owned(), "octo.acme".to_owned())]);
}

#[test]
fn a_merge_request_is_read_as_a_pull_request() {
    let read = from_gitlab(&request("opened"), &json!({ "approved_by": [] })).unwrap();
    assert_eq!((read.number, read.state, read.checks, read.review), (12.0, PullRequestState::Open, ChecksState::Failure, ReviewState::None));
    assert_eq!((read.base.as_deref(), read.head.as_deref(), read.head_sha.as_deref(), read.conflicts), (Some("main"), Some("total"), Some("abc1234"), Some(false)));
    assert_eq!(from_gitlab(&request("merged"), &Value::Null).unwrap().state, PullRequestState::Merged);
    let mut asked = request("opened");
    asked["detailed_merge_status"] = json!("requested_changes");
    assert_eq!(from_gitlab(&asked, &json!({ "approved_by": [{}] })).unwrap().review, ReviewState::ChangesRequested);
    asked["detailed_merge_status"] = json!("checking");
    assert_eq!(from_gitlab(&asked, &Value::Null).unwrap().conflicts, None);
    assert_eq!(from_gitlab(&json!({ "message": "404 Not found" }), &Value::Null), None);
}

#[tokio::test]
async fn a_merge_request_is_read_by_its_address_groups_included() {
    let (fake, forges) = forges(true);
    let (found, repo, number) = forges.locate(Locate::Url("https://gitlab.com/acme/shop/web/-/merge_requests/12".to_owned())).await.unwrap();
    assert_eq!((found.clone(), repo.as_str(), number), (target(), "acme/shop/web", 12.0));
    let read = forges.read(&found, &repo, number).await.unwrap();
    assert_eq!((read.title.as_str(), read.review), ("Round the total", ReviewState::Approved));
    assert!(fake.asked.borrow().contains(&["api", "--hostname", "gitlab.com", "projects/acme%2Fshop%2Fweb/merge_requests/12"].map(str::to_owned).to_vec()));
}

#[tokio::test]
async fn nothing_is_asked_of_gitlab_while_it_is_off() {
    let (fake, forges) = forges(false);
    assert!(forges.locate(Locate::Url("https://gitlab.com/acme/web/-/merge_requests/1".to_owned())).await.is_err());
    assert_eq!(*fake.asked.borrow(), [vec!["--version".to_owned()]]);
}

#[tokio::test]
async fn a_merge_request_is_opened_in_the_project_even_from_a_fork() {
    let (fake, forges) = forges(true);
    forges.detect().await;
    let new = NewRequest { base: "main", head: "total", title: "Round", body: "Why", draft: true };
    let url = forges.open_gitlab(&target(), "acme/shop/web", "acme/shop/web", &new).await.unwrap();
    assert_eq!(url, "https://gitlab.com/acme/shop/web/-/merge_requests/12");
    let made = fake.asked.borrow().last().unwrap().clone();
    let fields = ["source_branch=total", "target_branch=main", "title=Draft: Round", "description=Why"];
    let wanted: Vec<&str> = ["api", "--hostname", "gitlab.com", "--method", "POST", "projects/acme%2Fshop%2Fweb/merge_requests"]
        .into_iter()
        .chain(fields.into_iter().flat_map(|field| ["--raw-field", field]))
        .collect();
    assert_eq!(made, wanted);
    forges.open_gitlab(&target(), "acme/shop/web", "lea/web", &new).await.unwrap();
    let made = fake.asked.borrow().last().unwrap().clone();
    assert!(made.contains(&"projects/lea%2Fweb/merge_requests".to_owned()) && made.contains(&"target_project_id=7".to_owned()), "{made:?}");
}

#[tokio::test]
async fn the_merge_request_of_a_branch_is_the_one_of_its_own_project() {
    let (_, forges) = forges(true);
    forges.detect().await;
    let found = forges.of_branch_gitlab(&target(), "acme/shop/web", "acme/shop/web", "total").await.unwrap();
    assert!(found.is_some());
    assert_eq!(forges.of_branch_gitlab(&target(), "acme/shop/web", "lea/web", "total").await.unwrap(), None);
}
