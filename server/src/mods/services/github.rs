//! GitHub through the `gh` command (server/mod-github.ts): what the page asks becomes a search written here.

use serde_json::{Value, json};

use super::{Answered, Gh, ServiceError, field, list, matches_pattern, objects, one_line, or_null, said, start};
use crate::base::json::{self, Json};
use crate::i18n::st;

const MAX_PLACES: usize = 30;
const MOST: u32 = 50;
const MAX_SAID: usize = 240;
macro_rules! common {
    () => {
        "number title url state createdAt updatedAt repository { nameWithOwner } author { login avatarUrl } labels(first: 10) { nodes { name color } } comments { totalCount }"
    };
}
const PULLS: &str = concat!(
    "query($search: String!, $first: Int!) { search(query: $search, type: ISSUE, first: $first) { issueCount nodes { ... on PullRequest {\n  ",
    common!(),
    " isDraft headRefName baseRefName additions deletions changedFiles reviewDecision mergeable\n  reviewThreads(first: 100) { nodes { isResolved } }\n  commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } } } } }"
);
const ISSUES: &str = concat!(
    "query($search: String!, $first: Int!) { search(query: $search, type: ISSUE, first: $first) { issueCount nodes { ... on Issue { ",
    common!(),
    " assignees(first: 10) { nodes { login } } } } } }"
);

fn refused(argument: &str) -> ServiceError {
    ServiceError::failed(format!("GitHub: {argument}?"))
}

fn places(args: &Json, name: &str, fits: fn(&str) -> bool, word: &str) -> Result<Vec<String>, ServiceError> {
    let given = match args.get(name) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(given) => given.as_array().filter(|all| all.len() <= MAX_PLACES).ok_or_else(|| refused(name))?,
    };
    given.iter().map(|each| each.as_str().filter(|each| fits(each)).map(|each| format!("{word}:{each}")).ok_or_else(|| refused(name))).collect()
}

/// The search words of a list of pull requests (`pr`) or issues.
pub(crate) fn search_of(kind: &str, args: &Json) -> Result<String, ServiceError> {
    let word = |name: &str, fallback: &'static str| match args.get(name) {
        None | Some(Value::Null) => Ok(fallback.to_owned()),
        Some(given) => given.as_str().map(str::to_owned).ok_or_else(|| refused(name)),
    };
    let (role, state) = (word("role", "author")?, word("state", "open")?);
    let by_role = match role.as_str() {
        "author" => "author:@me",
        "review" if kind != "issue" => "review-requested:@me",
        "assigned" => "assignee:@me",
        "involved" => "involves:@me",
        "all" => "",
        _ => return Err(refused("role")),
    };
    let by_state = match state.as_str() {
        "open" => "is:open",
        "closed" => "is:closed",
        "merged" if kind != "issue" => "is:merged",
        _ => return Err(refused("state")),
    };
    let mut where_ = places(args, "repos", |repo| matches_pattern!(r"^[A-Za-z0-9_.-]{1,100}/[A-Za-z0-9_.-]{1,100}$", repo), "repo")?;
    where_.extend(places(args, "owners", |owner| matches_pattern!(r"^[A-Za-z0-9-]{1,39}$", owner), "user")?);
    if role == "all" && where_.is_empty() {
        return Err(refused("repos"));
    }
    let kind = format!("is:{kind}");
    let mut words = vec![kind.as_str(), "archived:false", by_state, by_role];
    words.extend(where_.iter().map(String::as_str));
    words.push("sort:updated-desc");
    words.retain(|word| !word.is_empty());
    Ok(words.join(" "))
}

fn checks(state: &str) -> Value {
    match state {
        "SUCCESS" => "passed".into(),
        "FAILURE" | "ERROR" => "failed".into(),
        "PENDING" | "EXPECTED" => "running".into(),
        _ => Value::Null,
    }
}

fn review(decision: &str) -> Value {
    match decision {
        "APPROVED" => "approved".into(),
        "CHANGES_REQUESTED" => "changes".into(),
        "REVIEW_REQUIRED" => "waiting".into(),
        _ => Value::Null,
    }
}

fn nodes_of(of: &Value) -> impl Iterator<Item = &Value> {
    objects(field(of, "nodes"))
}

fn count(value: &Value) -> Value {
    if value.is_number() { value.clone() } else { 0.into() }
}

fn common(raw: &Value) -> Json {
    let author = field(raw, "author");
    let labels: Vec<Value> = nodes_of(field(raw, "labels")).map(|label| json!({ "name": said(label, "name"), "color": format!("#{}", said(label, "color")) })).collect();
    let common = json!({
        "number": count(field(raw, "number")), "title": said(raw, "title"), "url": said(raw, "url"), "repo": said(field(raw, "repository"), "nameWithOwner"), "state": said(raw, "state").to_lowercase(),
        "author": or_null(said(author, "login")), "avatar": or_null(said(author, "avatarUrl")), "createdAt": said(raw, "createdAt"), "updatedAt": said(raw, "updatedAt"),
        "labels": labels, "comments": count(field(field(raw, "comments"), "totalCount")),
    });
    json::as_json(&common).clone()
}

fn with(mut base: Json, more: Value) -> Value {
    base.extend(json::as_json(&more).clone());
    base.into()
}

fn pull_of(raw: &Value) -> Value {
    let commit = nodes_of(field(raw, "commits")).next().map_or(&Value::Null, |node| field(node, "commit"));
    with(
        common(raw),
        json!({
            "draft": field(raw, "isDraft") == &Value::Bool(true), "branch": said(raw, "headRefName"), "base": said(raw, "baseRefName"),
            "added": count(field(raw, "additions")), "removed": count(field(raw, "deletions")), "files": count(field(raw, "changedFiles")), "conflicts": said(raw, "mergeable") == "CONFLICTING",
            "checks": checks(said(field(commit, "statusCheckRollup"), "state")), "review": review(said(raw, "reviewDecision")),
            "threads": nodes_of(field(raw, "reviewThreads")).filter(|thread| field(thread, "isResolved") == &Value::Bool(false)).count(),
        }),
    )
}

fn issue_of(raw: &Value) -> Value {
    let assignees: Vec<&str> = nodes_of(field(raw, "assignees")).map(|each| said(each, "login")).collect();
    with(common(raw), json!({ "assignees": assignees }))
}

pub(crate) struct Github<G: Gh> {
    gh: G,
}

impl<G: Gh> Github<G> {
    pub fn new(gh: G) -> Self {
        Self { gh }
    }

    async fn ask(&self, args: &[String]) -> Answered {
        let args: Vec<String> = std::iter::once("api".to_owned()).chain(args.iter().cloned()).collect();
        let result = self.gh.run(&args).await?;
        if result.missing {
            return Err(ServiceError::failed(st().mods.services.no_gh));
        }
        if result.code != 0 {
            let words = one_line(&result.stderr);
            return Err(ServiceError::failed((st().mods.services.said)("GitHub", start(&words, MAX_SAID))));
        }
        json::parse(&result.stdout).ok_or_else(ServiceError::unreachable)
    }

    async fn search(&self, query: &str, words: &str) -> Result<(Vec<Value>, Value), ServiceError> {
        let args = ["graphql".to_owned(), "-f".to_owned(), format!("query={query}"), "-f".to_owned(), format!("search={words}"), "-F".to_owned(), format!("first={MOST}")];
        let answer = self.ask(&args).await?;
        let found = field(field(&answer, "data"), "search");
        let rows = list(field(found, "nodes")).iter().filter(|row| field(row, "number").is_number()).cloned().collect();
        Ok((rows, count(field(found, "issueCount"))))
    }

    pub async fn run(&self, operation: &str, args: &Json) -> Answered {
        match operation {
            "me" => {
                let user = self.ask(&["user".to_owned()]).await?;
                let login = said(&user, "login");
                let name = Some(said(&user, "name")).filter(|name| !name.is_empty()).unwrap_or(login);
                Ok(json!({ "login": login, "name": name, "avatar": or_null(said(&user, "avatar_url")) }))
            }
            "pulls" => {
                let (rows, total) = self.search(PULLS, &search_of("pr", args)?).await?;
                Ok(json!({ "pulls": rows.iter().map(pull_of).collect::<Vec<_>>(), "total": total }))
            }
            "issues" => {
                let (rows, total) = self.search(ISSUES, &search_of("issue", args)?).await?;
                Ok(json!({ "issues": rows.iter().map(issue_of).collect::<Vec<_>>(), "total": total }))
            }
            _ => Err(ServiceError::unknown(operation)),
        }
    }
}
