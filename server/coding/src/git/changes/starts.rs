//! What a new session can start from on the forge of its repository: the open pull requests and issues, and all that is
//! needed to work on one pull request.

use std::path::Path;

use futures_util::future::{join, try_join};
use shared::types::{Forge, Num, StartItem};

use super::forges::{ForgeTarget, Forges, Locate};
use super::gitlab::project_path;
use crate::base::json::{Value, as_array, as_number, as_string};
use crate::base::text;
use crate::git::worktrees::starts::{Fork, PullStart};
use crate::i18n::st;

#[cfg(test)]
#[path = "starts_tests.rs"]
mod tests;

const MOST: &str = "50";
const MAX_TITLE: i64 = 300;

/// The open pull requests, then the open issues.
pub type StartItems = (Vec<StartItem>, Vec<StartItem>);

fn item_of(raw: &Value, number: &str, url: &str, author: &Value) -> Option<StartItem> {
    let (number, url) = (as_number(&raw[number], 0.0), as_string(&raw[url], ""));
    let title = text::slice(as_string(&raw["title"], ""), 0, Some(MAX_TITLE));
    (number >= 1.0 && url.starts_with("https://")).then(|| StartItem { number: Num(number), title, url: url.to_owned(), author: as_string(author, "").to_owned() })
}

fn items_of(forge: &Forge, answer: &Value) -> Vec<StartItem> {
    let read = |raw: &Value| match forge {
        Forge::Gitlab => item_of(raw, "iid", "web_url", &raw["author"]["username"]),
        _ => item_of(raw, "number", "url", &raw["author"]["login"]),
    };
    as_array(answer).iter().filter_map(read).collect()
}

fn github_pull(raw: &Value) -> Option<PullStart> {
    let field = |key: &str| as_string(&raw[key], "").to_owned();
    let owner = as_string(&raw["headRepositoryOwner"]["login"], "");
    let name = as_string(&raw["headRepository"]["name"], "");
    let fork = (raw["isCrossRepository"] == true).then(|| Fork { owner: owner.to_owned(), repo: (!owner.is_empty() && !name.is_empty()).then(|| format!("{owner}/{name}")) });
    let number = as_number(&raw["number"], 0.0) as u32;
    let pull =
        PullStart { number, title: field("title"), url: field("url"), head: field("headRefName"), base: field("baseRefName"), reference: format!("refs/pull/{number}/head"), fork };
    (number > 0 && !pull.head.is_empty() && !pull.base.is_empty()).then_some(pull)
}

fn gitlab_pull(raw: &Value, source: Option<&Value>) -> Option<PullStart> {
    let field = |key: &str| as_string(&raw[key], "").to_owned();
    let fork = (raw["source_project_id"] != raw["target_project_id"]).then(|| {
        let repo = source.map(|project| as_string(&project["path_with_namespace"], "")).filter(|path| !path.is_empty());
        Fork { owner: repo.and_then(|path| path.split('/').next()).unwrap_or("fork").to_owned(), repo: repo.map(str::to_owned) }
    });
    let number = as_number(&raw["iid"], 0.0) as u32;
    let reference = format!("refs/merge-requests/{number}/head");
    let pull = PullStart { number, title: field("title"), url: field("web_url"), head: field("source_branch"), base: field("target_branch"), reference, fork };
    (number > 0 && !pull.head.is_empty() && !pull.base.is_empty()).then_some(pull)
}

fn github_repo(target: &ForgeTarget, repo: &str) -> String {
    if target.host == "github.com" { repo.to_owned() } else { format!("{}/{repo}", target.host) }
}

impl Forges {
    /// The open pull requests and issues of a folder's repository, the latest first; why they cannot be read.
    pub async fn start_items(&self, cwd: &Path) -> Result<StartItems, String> {
        let (target, repo, _) = self.locate(Locate::Number { number: 0.0, cwd: cwd.to_owned() }).await?;
        let read = |answer: &Value| items_of(&target.forge, answer);
        let failed = st().forges.list_failed;
        match target.forge {
            Forge::Github => {
                let repo = github_repo(&target, &repo);
                let list = |kind| [kind, "list", "-R", &repo, "--state", "open", "--limit", MOST, "--json", "number,title,url,author"];
                let (pulls, issues) = (list("pr"), list("issue"));
                let (pulls, issues) = join(self.ask_or(&target, &pulls, failed), self.ask_or(&target, &issues, failed)).await;
                // refused in a repository without issues: its pull requests are worth showing
                Ok((read(&pulls?), read(&issues.unwrap_or_default())))
            }
            Forge::Gitlab => {
                let path = |kind| format!("{}/{kind}?state=opened&order_by=updated_at&per_page={MOST}", project_path(&repo));
                let (pulls, issues) = (path("merge_requests"), path("issues"));
                let (pulls, issues) = (["api", "--hostname", &target.host, &pulls], ["api", "--hostname", &target.host, &issues]);
                let (pulls, issues) = try_join(self.ask_or(&target, &pulls, failed), self.ask_or(&target, &issues, failed)).await?;
                Ok((read(&pulls), read(&issues)))
            }
            _ => Ok((Vec::new(), Vec::new())),
        }
    }

    /// The branch of a pull request of a folder's repository, and where it comes from; why it cannot be read.
    pub async fn pull_start(&self, cwd: &Path, number: f64) -> Result<PullStart, String> {
        let (target, repo, _) = self.locate(Locate::Number { number, cwd: cwd.to_owned() }).await?;
        let number = text::number(number);
        let read = match target.forge {
            Forge::Github => {
                let fields = "number,title,url,headRefName,baseRefName,isCrossRepository,headRepository,headRepositoryOwner";
                github_pull(&self.ask(&target, &["pr", "view", &number, "-R", &github_repo(&target, &repo), "--json", fields]).await?)
            }
            Forge::Gitlab => {
                let raw = self.ask(&target, &["api", "--hostname", &target.host, &format!("{}/merge_requests/{number}", project_path(&repo))]).await?;
                let source = as_number(&raw["source_project_id"], 0.0);
                let is_fork = raw["source_project_id"] != raw["target_project_id"] && source > 0.0;
                let source = if is_fork { self.ask(&target, &["api", "--hostname", &target.host, &format!("projects/{}", text::number(source))]).await.ok() } else { None };
                gitlab_pull(&raw, source.as_ref())
            }
            _ => return Err(st().forges.pull_unsupported.to_owned()),
        };
        read.ok_or_else(|| (st().forges.unreadable)(super::forges::cli_of(&target.forge)))
    }
}
