//! The two things the panel asks of GitHub, through gh: the open pull request of a branch, and a new one.

use std::sync::LazyLock;

use fancy_regex::Regex;
use shared::types::GitRemote;

use super::PanelDeps;
use crate::base::json::{self, as_array, as_string};
use crate::i18n::st;

fn repo_of(remote: &GitRemote) -> String {
    if remote.host == "github.com" { remote.repo.clone() } else { format!("{}/{}", remote.host, remote.repo) }
}

fn words_of(args: &[&str]) -> Vec<String> {
    args.iter().map(|&arg| arg.to_owned()).collect()
}

/// Opens a pull request from a pushed branch and gives its address.
pub async fn open(deps: &dyn PanelDeps, remote: &GitRemote, base: &str, head: &str, title: &str, body: &str, draft: bool) -> Result<String, String> {
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+/pull/[0-9]+").expect("a valid pattern"));
    let repo = repo_of(remote);
    let mut args = words_of(&["pr", "create", "-R", &repo, "--base", base, "--head", head, "--title", title, "--body", body]);
    if draft {
        args.push("--draft".to_owned());
    }
    let made = deps.gh(args).await?;
    if made.missing {
        return Err((st().forges.missing)("gh"));
    }
    if made.code != 0 {
        return Err(made.gh_words());
    }
    let found = ADDRESS.find(&made.stdout).ok().flatten();
    found.map(|found| found.as_str().to_owned()).ok_or_else(|| (st().forges.unreadable)("gh"))
}

/// A branch as a pull request names it: with its owner when it is pushed to a fork.
pub fn head_of(project: &GitRemote, pushed: Option<&GitRemote>, branch: &str) -> String {
    let fork = pushed.filter(|pushed| pushed.host == project.host && !pushed.repo.eq_ignore_ascii_case(&project.repo));
    fork.and_then(|fork| fork.repo.split_once('/')).map_or_else(|| branch.to_owned(), |(owner, _)| format!("{owner}:{branch}"))
}

/// The open pull request of a branch, if it has one: a branch of the same name in someone else's fork is not it.
pub async fn of_branch(deps: &dyn PanelDeps, remote: &GitRemote, head: &str) -> Result<Option<String>, String> {
    let repo = repo_of(remote);
    let (owner, branch) = head.split_once(':').unwrap_or_else(|| (remote.repo.split('/').next().unwrap_or_default(), head));
    let result = deps.gh(words_of(&["pr", "list", "-R", &repo, "--head", branch, "--state", "open", "--limit", "50", "--json", "url,headRepositoryOwner"])).await?;
    let listed = json::parse(&result.stdout).unwrap_or_default();
    let ours = as_array(&listed).iter().find(|each| each["headRepositoryOwner"]["login"].as_str().is_none_or(|login| login.eq_ignore_ascii_case(owner)));
    Ok(ours.map(|each| as_string(&each["url"], "").to_owned()).filter(|url| !url.is_empty()))
}
