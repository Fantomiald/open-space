//! GitLab, through `glab`: its accounts, a merge request read, opened, or found from its branch. Everything but the
//! accounts goes through `glab api`, whose answers are those of GitLab's own API.

use std::sync::LazyLock;

use fancy_regex::Regex;
use shared::types::{ChecksState, ForgeAccount, PullRequestState, ReviewState};

use super::forges::{ForgeTarget, Forges, PRODUCTION, PullRequestRead, short};
use crate::base::json::{Value, as_array, as_number, as_string};
use crate::base::text;
use crate::i18n::st;

#[cfg(test)]
#[path = "gitlab_tests.rs"]
mod tests;

/// A pull request to open.
pub struct NewRequest<'a> {
    pub base: &'a str,
    pub head: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub draft: bool,
}

/// The accounts `glab auth status` names: "Logged in to gitlab.com as octo (...)".
pub fn gitlab_accounts(said: &str) -> Vec<ForgeAccount> {
    static LOGGED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Logged in to (\S+) as (\S+)").expect("a valid expression"));
    let mut accounts: Vec<ForgeAccount> = Vec::new();
    for found in LOGGED.captures_iter(said).flatten() {
        let (Some(host), Some(user)) = (found.get(1), found.get(2)) else { continue };
        if !accounts.iter().any(|account| account.host == host.as_str()) {
            accounts.push(ForgeAccount { host: host.as_str().to_owned(), user: user.as_str().to_owned() });
        }
    }
    accounts
}

/// The checks of a merge request, from its pipeline.
pub(super) fn pipeline_state(status: &str) -> ChecksState {
    match status {
        "" => ChecksState::None,
        "success" | "skipped" => ChecksState::Success,
        "failed" | "canceled" => ChecksState::Failure,
        _ => ChecksState::Pending,
    }
}

/// What the API says of a merge request, and of its approvals; None when it is not one.
pub fn from_gitlab(raw: &Value, approvals: &Value) -> Option<PullRequestRead> {
    let field = |key: &str| as_string(&raw[key], "");
    let (number, url) = (as_number(&raw["iid"], 0.0), field("web_url"));
    if number < 1.0 || url.is_empty() {
        return None;
    }
    let merging = field("detailed_merge_status");
    Some(PullRequestRead {
        number,
        url: url.to_owned(),
        title: field("title").to_owned(),
        state: match field("state") {
            "merged" => PullRequestState::Merged,
            "closed" => PullRequestState::Closed,
            _ if raw["draft"] == true => PullRequestState::Draft,
            _ => PullRequestState::Open,
        },
        checks: pipeline_state(as_string(&raw["head_pipeline"]["status"], "")),
        review: if merging == "requested_changes" {
            ReviewState::ChangesRequested
        } else if as_array(&approvals["approved_by"]).is_empty() {
            ReviewState::None
        } else {
            ReviewState::Approved
        },
        base: short(field("target_branch"), 200),
        head: short(field("source_branch"), 200),
        head_sha: short(field("sha"), 100),
        changes_at: None,
        // while GitLab works it out, what was known stays
        conflicts: raw["has_conflicts"].as_bool().filter(|_| !matches!(merging, "unchecked" | "checking" | "preparing")),
    })
}

/// A project as the API takes it in an address.
pub fn project_path(repo: &str) -> String {
    format!("projects/{}", repo.replace('/', "%2F"))
}

fn address_of(made: &Value) -> Option<String> {
    Some(as_string(&made["web_url"], "").to_owned()).filter(|url| !url.is_empty())
}

impl Forges {
    pub(super) async fn read_gitlab(&self, target: &ForgeTarget, repo: &str, number: f64) -> Result<PullRequestRead, String> {
        let path = format!("{}/merge_requests/{}", project_path(repo), text::number(number));
        let raw = self.ask(target, &["api", "--hostname", &target.host, &path]).await?;
        let approvals = format!("{path}/approvals");
        // refused to who may not see them: the rest is worth showing
        let approvals = self.ask(target, &["api", "--hostname", &target.host, &approvals]).await.unwrap_or_default();
        from_gitlab(&raw, &approvals).ok_or_else(|| (st().forges.unreadable)("glab"))
    }

    pub(super) async fn shipped_gitlab(&self, target: &ForgeTarget, repo: &str, number: f64) -> Result<bool, String> {
        let project = project_path(repo);
        let path = format!("{project}/merge_requests/{}", text::number(number));
        let raw = self.ask(target, &["api", "--hostname", &target.host, &path]).await?;
        let commit = ["merge_commit_sha", "squash_commit_sha", "sha"].into_iter().map(|key| as_string(&raw[key], "")).find(|commit| !commit.is_empty());
        let Some(commit) = commit else { return Ok(false) };
        let path = format!("{project}/repository/commits/{commit}/refs?type=branch&per_page=100");
        let branches = self.ask(target, &["api", "--hostname", &target.host, &path]).await?;
        Ok(as_array(&branches).iter().any(|branch| PRODUCTION.contains(&as_string(&branch["name"], ""))))
    }

    /// Opens a merge request in `repo` from a branch of `from` (the same project, or a fork) and gives its address.
    pub async fn open_gitlab(&self, target: &ForgeTarget, repo: &str, from: &str, request: &NewRequest<'_>) -> Result<String, String> {
        let title = if request.draft { format!("Draft: {}", request.title) } else { request.title.to_owned() };
        let mut fields =
            vec![format!("source_branch={}", request.head), format!("target_branch={}", request.base), format!("title={title}"), format!("description={}", request.body)];
        if !from.eq_ignore_ascii_case(repo) {
            let project = self.ask(target, &["api", "--hostname", &target.host, &project_path(repo)]).await?;
            fields.push(format!("target_project_id={}", text::number(as_number(&project["id"], 0.0))));
        }
        let path = format!("{}/merge_requests", project_path(from));
        let mut args = vec!["api", "--hostname", &target.host, "--method", "POST", &path];
        for field in &fields {
            args.extend(["--raw-field", field]);
        }
        let made = self.ask(target, &args).await?;
        address_of(&made).ok_or_else(|| (st().forges.unreadable)("glab"))
    }

    /// The open merge request of a branch of `from`, if it has one: a branch of the same name in another fork is not it.
    pub async fn of_branch_gitlab(&self, target: &ForgeTarget, repo: &str, from: &str, branch: &str) -> Result<Option<String>, String> {
        let branch: String = url::form_urlencoded::byte_serialize(branch.as_bytes()).collect();
        let path = format!("{}/merge_requests?state=opened&per_page=50&source_branch={branch}", project_path(repo));
        let listed = self.ask(target, &["api", "--hostname", &target.host, &path]).await?;
        let own = from.eq_ignore_ascii_case(repo);
        let mut candidates = as_array(&listed).iter().filter(|each| (each["source_project_id"] == each["target_project_id"]) == own);
        if own {
            return Ok(candidates.next().and_then(address_of));
        }
        let fork = self.ask(target, &["api", "--hostname", &target.host, &project_path(from)]).await?;
        Ok(candidates.find(|each| each["source_project_id"] == fork["id"]).and_then(address_of))
    }
}
