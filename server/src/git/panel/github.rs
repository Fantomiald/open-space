//! The two things the panel asks of GitHub, through gh: the open pull request of a branch, and a new one.

use std::sync::LazyLock;

use fancy_regex::Regex;
use shared::types::GitRemote;

use super::PanelDeps;
use crate::base::json::{self, as_string};
use crate::base::text;
use crate::git::changes::run::CliResult;
use crate::i18n::st;

/// gh's own words for what went wrong, its usage left out.
fn gh_words(result: &CliResult) -> String {
    let answer = json::parse(&result.stdout).unwrap_or_default();
    let rows = result.stderr.split('\n').map(text::trim).find(|line| {
        let lower = line.to_ascii_lowercase();
        !line.is_empty() && !["usage:", "flags:", "flag:"].iter().any(|mark| lower.starts_with(mark))
    });
    let said = rows.unwrap_or_else(|| as_string(&answer["message"], ""));
    let said = text::slice(said.strip_prefix("gh: ").unwrap_or(said), 0, Some(400));
    if said.is_empty() { format!("gh: exit {}", result.code) } else { said }
}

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
        return Err(gh_words(&made));
    }
    let found = ADDRESS.find(&made.stdout).ok().flatten();
    found.map(|found| found.as_str().to_owned()).ok_or_else(|| (st().forges.unreadable)("gh"))
}

/// The open pull request of a branch, if it has one.
pub async fn of_branch(deps: &dyn PanelDeps, remote: &GitRemote, branch: &str) -> Result<Option<String>, String> {
    let repo = repo_of(remote);
    let result = deps.gh(words_of(&["pr", "list", "-R", &repo, "--head", branch, "--state", "open", "--limit", "1", "--json", "url"])).await?;
    let listed = json::parse(&result.stdout).unwrap_or_default();
    Ok(Some(as_string(&listed[0]["url"], "").to_owned()).filter(|url| !url.is_empty()))
}
