//! The pull requests and issues of every repository: those the user has to review, their own, and the issues
//! that are theirs. Read through the forges' own programs, and only for a forge turned on in the settings.

use std::collections::HashMap;
use std::path::Path;

use futures_util::future::{join, try_join_all};
use shared::types::{ChecksState, Forge, Num, PullRequestState, ReviewState, WorkFailure, WorkItem, WorkKind, WorkLabel, WorkList};

use super::forges::{ForgeTarget, Forges, checks_of, parse_remote};
use super::gitlab::pipeline_state;
use crate::base::json::{Value, as_array, as_number, as_string};
use crate::base::text;
use crate::i18n::st;

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;

const MOST: usize = 50;
const MOST_BODY: i64 = 6_000;
const MOST_LABELS: usize = 8;

const FRAGMENTS: &str = "fragment Pull on PullRequest { number title url isDraft createdAt updatedAt bodyText body headRefName baseRefName additions deletions changedFiles reviewDecision mergeable \
     reviewThreads(first: 100) { nodes { isResolved } } repository { nameWithOwner } author { login avatarUrl } comments { totalCount } labels(first: 8) { nodes { name color } } \
     commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } } \
     fragment Issue on Issue { number title url createdAt updatedAt body repository { nameWithOwner } author { login avatarUrl } comments { totalCount } labels(first: 8) { nodes { name color } } }";

/// The lists asked of GitHub at once, each a search under its own name.
const SEARCHES: [(&str, WorkList, &str); 4] = [
    ("review", WorkList::Review, "is:pr is:open archived:false review-requested:@me sort:updated-desc"),
    ("mine", WorkList::Mine, "is:pr is:open archived:false author:@me sort:updated-desc"),
    ("assigned", WorkList::Issues, "is:issue is:open archived:false assignee:@me sort:updated-desc"),
    ("opened", WorkList::Issues, "is:issue is:open archived:false author:@me sort:updated-desc"),
];

pub(super) fn github_query() -> String {
    let searches: Vec<String> =
        SEARCHES.iter().map(|(name, _, words)| format!("{name}: search(query: \"{words}\", type: ISSUE, first: {MOST}) {{ nodes {{ __typename ...Pull ...Issue }} }}")).collect();
    format!("query {{ {} }} {FRAGMENTS}", searches.join(" "))
}

fn time_of(value: &Value) -> Num {
    Num(crate::usage::record::parse_time(as_string(value, "")).unwrap_or(0) as f64)
}

fn labels_of(nodes: &Value, color: impl Fn(&Value) -> String) -> Vec<WorkLabel> {
    as_array(nodes)
        .iter()
        .filter(|label| label.is_object())
        .take(MOST_LABELS)
        .map(|label| WorkLabel { name: as_string(&label["name"], "").to_owned(), color: color(label) })
        .collect()
}

fn picture_of(address: &Value) -> Option<String> {
    address.as_str().filter(|address| address.starts_with("https://")).map(str::to_owned)
}

fn body_of(raw: &Value, key: &str) -> String {
    text::slice(text::trim(as_string(&raw[key], "")), 0, Some(MOST_BODY))
}

fn item_of_github(host: &str, list: &WorkList, raw: &Value) -> Option<WorkItem> {
    let field = |key: &str| as_string(&raw[key], "").to_owned();
    let number = as_number(&raw["number"], 0.0);
    let url = field("url");
    if number < 1.0 || url.is_empty() {
        return None;
    }
    let pull = raw["__typename"] == "PullRequest";
    let named = |key: &str| Some(field(key)).filter(|said| !said.is_empty());
    let checks = raw["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"].as_str().map(|state| checks_of(&[state]));
    let review = match raw["reviewDecision"].as_str() {
        Some("APPROVED") => Some(ReviewState::Approved),
        Some("CHANGES_REQUESTED") => Some(ReviewState::ChangesRequested),
        _ => None,
    };
    Some(WorkItem {
        forge: Forge::Github,
        host: host.to_owned(),
        repo: as_string(&raw["repository"]["nameWithOwner"], "").to_owned(),
        number: Num(number),
        kind: if pull { WorkKind::Pull } else { WorkKind::Issue },
        lists: vec![list.clone()],
        assigned: false,
        title: field("title"),
        url,
        author: as_string(&raw["author"]["login"], "").to_owned(),
        avatar: picture_of(&raw["author"]["avatarUrl"]),
        state: if raw["isDraft"] == true { PullRequestState::Draft } else { PullRequestState::Open },
        branch: named("headRefName"),
        base: named("baseRefName"),
        added: Num(as_number(&raw["additions"], 0.0)),
        removed: Num(as_number(&raw["deletions"], 0.0)),
        files: Num(as_number(&raw["changedFiles"], 0.0)),
        checks: checks.filter(|_| pull).unwrap_or(ChecksState::None),
        review: review.unwrap_or(ReviewState::None),
        conflicts: raw["mergeable"] == "CONFLICTING",
        threads: Num(as_array(&raw["reviewThreads"]["nodes"]).iter().filter(|thread| thread["isResolved"] == false).count() as f64),
        comments: Num(as_number(&raw["comments"]["totalCount"], 0.0)),
        labels: labels_of(&raw["labels"]["nodes"], |label| format!("#{}", as_string(&label["color"], ""))),
        body: body_of(raw, "body"),
        created_at: time_of(&raw["createdAt"]),
        updated_at: time_of(&raw["updatedAt"]),
        folder: None,
    })
}

pub(super) fn from_github(host: &str, answer: &Value) -> Option<Vec<WorkItem>> {
    let data = answer["data"].is_object().then(|| &answer["data"])?;
    let found = SEARCHES.iter().flat_map(|(name, list, words)| {
        let items = as_array(&data[*name]["nodes"]).iter().filter_map(|raw| item_of_github(host, list, raw));
        items.map(|item| WorkItem { assigned: words.contains("assignee:@me"), ..item })
    });
    Some(found.collect())
}

/// What GitLab is asked, by address: the merge requests to review and the user's own, the issues given to them or theirs.
pub(super) fn gitlab_paths(user: &str) -> [(WorkList, String); 4] {
    let page = format!("state=opened&order_by=updated_at&per_page={MOST}");
    [
        (WorkList::Review, format!("merge_requests?scope=all&reviewer_username={user}&{page}")),
        (WorkList::Mine, format!("merge_requests?scope=created_by_me&{page}")),
        (WorkList::Issues, format!("issues?scope=assigned_to_me&{page}")),
        (WorkList::Issues, format!("issues?scope=created_by_me&{page}")),
    ]
}

pub(super) fn item_of_gitlab(host: &str, list: &WorkList, raw: &Value) -> Option<WorkItem> {
    let field = |key: &str| as_string(&raw[key], "").to_owned();
    let (number, url) = (as_number(&raw["iid"], 0.0), field("web_url"));
    if number < 1.0 || url.is_empty() {
        return None;
    }
    let pull = *list != WorkList::Issues;
    let named = |key: &str| Some(field(key)).filter(|said| !said.is_empty());
    let reference = as_string(&raw["references"]["full"], "");
    Some(WorkItem {
        forge: Forge::Gitlab,
        host: host.to_owned(),
        repo: reference.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches(['!', '#']).to_owned(),
        number: Num(number),
        kind: if pull { WorkKind::Pull } else { WorkKind::Issue },
        lists: vec![list.clone()],
        assigned: false,
        title: field("title"),
        url,
        author: as_string(&raw["author"]["username"], "").to_owned(),
        avatar: picture_of(&raw["author"]["avatar_url"]),
        state: if raw["draft"] == true { PullRequestState::Draft } else { PullRequestState::Open },
        branch: named("source_branch"),
        base: named("target_branch"),
        added: Num(0.0),
        removed: Num(0.0),
        files: Num(0.0),
        checks: ChecksState::None,
        review: if raw["detailed_merge_status"] == "requested_changes" { ReviewState::ChangesRequested } else { ReviewState::None },
        conflicts: raw["has_conflicts"] == true,
        threads: Num(0.0),
        comments: Num(as_number(&raw["user_notes_count"], 0.0)),
        labels: as_array(&raw["labels"]).iter().filter_map(Value::as_str).take(MOST_LABELS).map(|name| WorkLabel { name: name.to_owned(), color: String::new() }).collect(),
        body: body_of(raw, "description"),
        created_at: time_of(&raw["created_at"]),
        updated_at: time_of(&raw["updated_at"]),
        folder: None,
    })
}

/// What GitLab's lists of merge requests leave out, each found again by its address.
pub(super) fn gitlab_verdicts_query() -> String {
    let list = |name: &str, of: &str| format!("{name}: {of}(state: opened, first: {MOST}, sort: UPDATED_DESC) {{ nodes {{ ...Verdict }} }}");
    format!(
        "query {{ currentUser {{ {} {} }} }} fragment Verdict on MergeRequest {{ webUrl diffStatsSummary {{ additions deletions fileCount }} headPipeline {{ status }} \
         approvedBy(first: 1) {{ nodes {{ username }} }} resolvableDiscussionsCount resolvedDiscussionsCount }}",
        list("review", "reviewRequestedMergeRequests"),
        list("mine", "authoredMergeRequests")
    )
}

/// `waiting`: the addresses of those that lack an approval still.
pub(super) fn judged(items: &mut [WorkItem], waiting: &[String], answer: &Value) {
    let user = &answer["data"]["currentUser"];
    for raw in ["review", "mine"].iter().flat_map(|list| as_array(&user[*list]["nodes"])) {
        for item in items.iter_mut().filter(|item| raw["webUrl"] == item.url.as_str()) {
            let count = |value: &Value| Num(as_number(value, 0.0));
            let changed = &raw["diffStatsSummary"];
            (item.added, item.removed, item.files) = (count(&changed["additions"]), count(&changed["deletions"]), count(&changed["fileCount"]));
            item.checks = pipeline_state(&as_string(&raw["headPipeline"]["status"], "").to_lowercase());
            item.threads = Num((as_number(&raw["resolvableDiscussionsCount"], 0.0) - as_number(&raw["resolvedDiscussionsCount"], 0.0)).max(0.0));
            if item.review == ReviewState::None && !as_array(&raw["approvedBy"]["nodes"]).is_empty() && !waiting.contains(&item.url) {
                item.review = ReviewState::Approved;
            }
        }
    }
}

/// Each one once, with every list it is in, the latest changed first.
pub(super) fn gathered(found: impl IntoIterator<Item = WorkItem>) -> Vec<WorkItem> {
    let mut items: Vec<WorkItem> = Vec::new();
    for item in found {
        match items.iter_mut().find(|each| each.url == item.url) {
            Some(known) => {
                known.assigned |= item.assigned;
                for list in item.lists {
                    if !known.lists.contains(&list) {
                        known.lists.push(list);
                    }
                }
            }
            None => items.push(item),
        }
    }
    items.sort_by(|a, b| b.updated_at.0.total_cmp(&a.updated_at.0));
    items
}

/// Where each repository is on this computer, by its host and its path in lower case, from the remotes these folders name.
pub fn folders_of(directories: &[String]) -> HashMap<(String, String), String> {
    let mut folders = HashMap::new();
    for directory in directories {
        let config = std::fs::read_to_string(Path::new(directory).join(".git").join("config")).unwrap_or_default();
        let addresses = config.lines().filter_map(|line| line.trim().strip_prefix("url")?.trim_start().strip_prefix('='));
        for remote in addresses.filter_map(parse_remote) {
            for repo in [Some(remote.repo), remote.path].into_iter().flatten() {
                folders.entry((remote.host.clone(), repo.to_lowercase())).or_insert_with(|| directory.clone());
            }
        }
    }
    folders
}

/// Says of each item where its repository is here.
pub fn placed(items: &mut [WorkItem], directories: &[String]) {
    let folders = folders_of(directories);
    for item in items {
        item.folder = folders.get(&(item.host.to_lowercase(), item.repo.to_lowercase())).cloned();
    }
}

impl Forges {
    /// What waits for the user on a forge, wherever they are signed in, and why a host of it could not be read; or why there is nothing to read.
    pub async fn work_of(&self, forge: &Forge) -> Result<(Vec<WorkItem>, Vec<WorkFailure>), String> {
        let accounts = async || self.signed_in().await.into_iter().filter(|(target, _)| target.forge == *forge).collect::<Vec<_>>();
        let mut targets = accounts().await;
        if targets.is_empty() && self.is_on(forge) {
            // the user may have installed it or signed in since
            self.detect().await;
            targets = accounts().await;
        }
        if targets.is_empty() {
            let host = if *forge == Forge::Gitlab { "gitlab.com" } else { "github.com" };
            self.usable(&ForgeTarget { forge: forge.clone(), host: host.to_owned() })?;
        }
        let (items, mut failed) = self.read_work(targets).await;
        if items.is_empty() && !failed.is_empty() {
            return Err(failed.swap_remove(0).why);
        }
        Ok((items, failed))
    }

    async fn read_work(&self, targets: Vec<(ForgeTarget, String)>) -> (Vec<WorkItem>, Vec<WorkFailure>) {
        let mut found = Vec::new();
        let mut failed = Vec::new();
        for (target, user) in targets {
            let read = match target.forge {
                Forge::Github => self.work_of_github(&target).await,
                Forge::Gitlab => self.work_of_gitlab(&target, &user).await,
                _ => continue,
            };
            match read {
                Ok(items) => found.extend(items),
                Err(why) => failed.push(WorkFailure { forge: target.forge, host: target.host, why }),
            }
        }
        (gathered(found), failed)
    }

    async fn work_of_github(&self, target: &ForgeTarget) -> Result<Vec<WorkItem>, String> {
        let query = format!("query={}", github_query());
        let answer = self.ask(target, &["api", "graphql", "--hostname", &target.host, "-f", &query]).await?;
        from_github(&target.host, &answer).ok_or_else(|| (st().forges.unreadable)("gh"))
    }

    async fn work_of_gitlab(&self, target: &ForgeTarget, user: &str) -> Result<Vec<WorkItem>, String> {
        let paths = gitlab_paths(user);
        let lists = try_join_all(paths.iter().map(async |(list, path)| Ok::<_, String>((list, path, self.ask(target, &["api", "--hostname", &target.host, path]).await?))));
        let query = format!("query={}", gitlab_verdicts_query());
        let verdicts = ["api", "graphql", "--hostname", &target.host, "--raw-field", &query];
        let (lists, verdicts) = join(lists, self.ask(target, &verdicts)).await;
        let (mut items, mut waiting) = (Vec::new(), Vec::new());
        for (list, path, answer) in lists? {
            for raw in as_array(&answer) {
                let Some(item) = item_of_gitlab(&target.host, list, raw) else { continue };
                if raw["detailed_merge_status"] == "not_approved" {
                    waiting.push(item.url.clone());
                }
                items.push(WorkItem { assigned: path.contains("assigned_to_me"), ..item });
            }
        }
        // an older GitLab may not know all of it: the lists are worth showing without
        judged(&mut items, &waiting, &verdicts.unwrap_or_default());
        Ok(items)
    }
}
