//! One GitHub pull request in detail, for the Git panel: its checks (and which of them already fail on the base), its
//! comments, its reviewers, how it may be merged; and what the user does to it from there. Only through gh, only for a
//! forge the user turned on, under the account gh is signed in as.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

use fancy_regex::Regex;
use futures_util::future::{LocalBoxFuture, join_all};
use shared::types::{
    CheckState, DiffSide, GitFile, GitFileStatus, MergeMethod, Num, PrCheck, PrComment, PrDetail, PrReviewState, PrReviewer, PrThread, PullRequestLink, PullRequestState,
    ReviewComment, ReviewEvent,
};

use super::cut_patch;
use super::run::CliResult;
use crate::base::json::{self, Value, as_array, as_number, as_string};
use crate::base::{self, text};
use crate::git::words::words;
use crate::i18n::st;

const BODY_LIMIT: i64 = 6_000;
const LOG_LINES: usize = 150;
const LOG_CHARS: i64 = 8_000;
const FILE_PAGES: u32 = 3;
/// how long what GitHub said of a member's rights is believed
const RIGHTS_FOR_MS: f64 = 3_600_000.0;

/// Review apps whose comments count as a reviewer's: their words come from their own reading of the code.
const REVIEW_BOTS: [&str; 15] = [
    "coderabbitai",
    "copilot-pull-request-reviewer",
    "copilot",
    "cursor",
    "greptile-apps",
    "sourcery-ai",
    "claude",
    "chatgpt-codex-connector",
    "gemini-code-assist",
    "sonarqubecloud",
    "codacy-production",
    "github-advanced-security",
    "graphite-app",
    "ellipsis-dev",
    "qodo-merge-pro",
];
const TRUSTED: [&str; 2] = ["OWNER", "COLLABORATOR"];

macro_rules! checks {
    () => {
        "statusCheckRollup { contexts(first: 100) { nodes {
  __typename
  ... on CheckRun { databaseId name status conclusion detailsUrl checkSuite { workflowRun { databaseId workflow { name } } } }
  ... on StatusContext { context state targetUrl }
} } }"
    };
}

const DETAIL_QUERY: &str = concat!(
    "query($owner: String!, $name: String!, $number: Int!) {
  viewer { login }
  repository(owner: $owner, name: $name) {
    viewerPermission squashMergeAllowed mergeCommitAllowed rebaseMergeAllowed viewerDefaultMergeMethod
    pullRequest(number: $number) {
      url number title body state isDraft mergeable mergeStateStatus reviewDecision baseRefName headRefName headRefOid isCrossRepository
      additions deletions changedFiles viewerDidAuthor author { login }
      baseRef { target { ... on Commit { ",
    checks!(),
    " } } }
      commits(last: 1) { nodes { commit { ",
    checks!(),
    " } } }
      reviewRequests(first: 20) { nodes { requestedReviewer { __typename ... on User { login } ... on Team { name } ... on Mannequin { login } } } }
      latestOpinionatedReviews(first: 30) { nodes { state author { login } } }
      reviews(last: 40) { nodes { id databaseId state body url submittedAt authorAssociation author { __typename login } } }
      reviewThreads(first: 100) { nodes { id isResolved isOutdated path line originalLine diffSide comments(first: 30) { nodes { databaseId body url createdAt authorAssociation author { __typename login } } } } }
      comments(last: 40) { nodes { id databaseId body url createdAt authorAssociation author { __typename login } } }
    }
  }
}"
);

fn nodes(value: &Value) -> impl Iterator<Item = &Value> {
    as_array(&value["nodes"]).iter().filter(|each| each.is_object())
}

fn at(value: &Value) -> f64 {
    as_string(value, "").parse::<jiff::Timestamp>().map_or(0.0, |at| at.as_millisecond() as f64)
}

fn some(value: &Value) -> Option<String> {
    Some(as_string(value, "").to_owned()).filter(|said| !said.is_empty())
}

fn check_of(raw: &Value) -> Option<PrCheck> {
    let check = |name: String, state, url, run: Option<String>, job| PrCheck { name, state, url, job, run, red_on_base: false };
    if raw["__typename"] == "StatusContext" {
        let state = match &*as_string(&raw["state"], "").to_lowercase() {
            "success" => CheckState::Success,
            "failure" | "error" => CheckState::Failure,
            _ => CheckState::Pending,
        };
        return some(&raw["context"]).map(|name| check(name, state, some(&raw["targetUrl"]), None, None));
    }
    let suite = &raw["checkSuite"]["workflowRun"];
    let (workflow, own) = (as_string(&suite["workflow"]["name"], ""), some(&raw["name"])?);
    let state = if !as_string(&raw["status"], "").eq_ignore_ascii_case("completed") {
        CheckState::Pending
    } else {
        match &*as_string(&raw["conclusion"], "").to_lowercase() {
            "success" => CheckState::Success,
            "neutral" | "skipped" | "stale" => CheckState::Skipped,
            _ => CheckState::Failure,
        }
    };
    let id = |value: &Value| Some(as_number(value, 0.0)).filter(|id| *id != 0.0).map(text::number);
    let run = id(&suite["databaseId"]);
    let job = run.as_ref().and_then(|_| id(&raw["databaseId"]));
    let name = if !workflow.is_empty() && workflow != own { format!("{workflow} / {own}") } else { own };
    Some(check(name, state, some(&raw["detailsUrl"]), run, job))
}

/// The checks of a commit, each name once: one run again keeps its latest run (the last given).
fn checks_from(commit: &Value) -> Vec<PrCheck> {
    let mut found: Vec<PrCheck> = Vec::new();
    let number = |check: &PrCheck| check.job.as_deref().and_then(|job| job.parse::<f64>().ok()).unwrap_or(0.0);
    for check in nodes(&commit["statusCheckRollup"]["contexts"]).filter_map(check_of) {
        match found.iter_mut().find(|before| before.name == check.name) {
            Some(before) if number(&check) >= number(before) => *before = check,
            Some(_) => {}
            None => found.push(check),
        }
    }
    let order = |state: &CheckState| match state {
        CheckState::Failure => 0,
        CheckState::Pending => 1,
        CheckState::Success => 2,
        _ => 3,
    };
    found.sort_by_cached_key(|check| (order(&check.state), check.name.to_lowercase(), check.name.clone()));
    found
}

fn author_of(raw: &Value) -> &str {
    Some(as_string(&raw["author"]["login"], "")).filter(|login| !login.is_empty()).unwrap_or("ghost")
}

fn is_bot(raw: &Value) -> bool {
    raw["author"]["__typename"] == "Bot"
}

fn comment_of(raw: &Value, time: &Value) -> PrComment {
    let body = text::slice(text::trim(as_string(&raw["body"], "")), 0, Some(BODY_LIMIT));
    PrComment { id: Num(as_number(&raw["databaseId"], 0.0)), author: author_of(raw).to_owned(), bot: is_bot(raw), body, at: Num(at(time)) }
}

/// The organisation's members among the authors: MEMBER says nothing of their rights here, read apart.
fn members_in(raw: &Value) -> Vec<String> {
    let pr = &raw["data"]["repository"]["pullRequest"];
    let threads = nodes(&pr["reviewThreads"]).flat_map(|thread| nodes(&thread["comments"]));
    let mut members: Vec<String> = Vec::new();
    for said in nodes(&pr["reviews"]).chain(nodes(&pr["comments"])).chain(threads).filter(|each| each["authorAssociation"] == "MEMBER") {
        let login = author_of(said);
        let plain = login.starts_with(|first: char| first.is_ascii_alphanumeric()) && login.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte));
        if plain && members.len() < 15 && !members.iter().any(|known| known == login) {
            members.push(login.to_owned());
        }
    }
    members
}

/// What GitHub says of a pull request (DETAIL_QUERY), as the panel reads it; None when it is not one. `writers`: the
/// members who may write here.
fn detail_from(raw: &Value, link: &PullRequestLink, writers: &HashSet<String>, root: Option<String>, now: f64) -> Option<PrDetail> {
    let repository = &raw["data"]["repository"];
    let pr = &repository["pullRequest"];
    let number = as_number(&pr["number"], 0.0);
    if number == 0.0 {
        return None;
    }
    let text_of = |value: &Value| as_string(value, "").to_owned();
    let (viewer, author) = (text_of(&raw["data"]["viewer"]["login"]), author_of(pr).to_owned());
    let trusts = |each: &Value| {
        let login = author_of(each);
        if is_bot(each) {
            REVIEW_BOTS.contains(&login.to_lowercase().as_str())
        } else {
            TRUSTED.contains(&as_string(&each["authorAssociation"], "")) || login == viewer || writers.contains(login)
        }
    };
    let red: HashSet<String> = checks_from(&pr["baseRef"]["target"]).into_iter().filter(|check| check.state == CheckState::Failure).map(|check| check.name).collect();
    let mut checks = checks_from(nodes(&pr["commits"]).next().map_or(&Value::Null, |commit| &commit["commit"]));
    for check in &mut checks {
        check.red_on_base = check.state == CheckState::Failure && red.contains(&check.name);
    }
    let mut threads: Vec<PrThread> = nodes(&pr["reviewThreads"])
        .filter_map(|thread| {
            let said: Vec<&Value> = nodes(&thread["comments"]).collect();
            let first = said.first()?;
            let line = thread["line"].as_f64().or_else(|| thread["originalLine"].as_f64());
            Some(PrThread {
                id: text_of(&thread["id"]),
                path: text_of(&thread["path"]),
                line: line.map(Num),
                side: if thread["diffSide"] == "LEFT" { DiffSide::Old } else { DiffSide::New },
                resolved: thread["isResolved"] == true,
                outdated: thread["isOutdated"] == true,
                trusted: said.iter().all(|each| trusts(each)),
                url: Some(text_of(&first["url"])),
                comments: said.iter().map(|each| comment_of(each, &each["createdAt"])).collect(),
            })
        })
        .collect();
    // a person's words on the whole pull request; an app's are its report, read on GitHub
    let mut general: Vec<(&Value, &Value)> = nodes(&pr["reviews"])
        .map(|each| (each, &each["submittedAt"]))
        .chain(nodes(&pr["comments"]).map(|each| (each, &each["createdAt"])))
        .filter(|(each, _)| !is_bot(each) && !text::trim(as_string(&each["body"], "")).is_empty())
        .collect();
    general.sort_by(|a, b| at(a.1).total_cmp(&at(b.1)));
    let last_own = general.iter().filter(|(each, _)| author_of(each) == author).map(|(_, time)| at(time)).fold(0.0, f64::max);
    for (each, time) in general.into_iter().filter(|(each, _)| author_of(each) != author) {
        // the author wrote after it: answered, as far as a page without threads can tell
        threads.push(PrThread {
            id: text_of(&each["id"]),
            path: String::new(),
            line: None,
            side: DiffSide::New,
            resolved: at(time) < last_own,
            outdated: false,
            trusted: trusts(each),
            url: Some(text_of(&each["url"])),
            comments: vec![comment_of(each, time)],
        });
    }
    let mut reviewers: Vec<PrReviewer> = Vec::new();
    let mut reviewed = |login: &str, state: PrReviewState, over: bool| match reviewers.iter_mut().find(|each| each.login == login) {
        Some(before) if over => before.state = state,
        Some(_) => {}
        None => reviewers.push(PrReviewer { login: login.to_owned(), state }),
    };
    for review in nodes(&pr["latestOpinionatedReviews"]).filter(|review| author_of(review) != author) {
        match &*as_string(&review["state"], "").to_lowercase() {
            "approved" => reviewed(author_of(review), PrReviewState::Approved, true),
            "changes_requested" => reviewed(author_of(review), PrReviewState::ChangesRequested, true),
            _ => {}
        }
    }
    for review in nodes(&pr["reviews"]).filter(|review| !is_bot(review) && author_of(review) != author) {
        reviewed(author_of(review), PrReviewState::Commented, false);
    }
    for request in nodes(&pr["reviewRequests"]) {
        let who = &request["requestedReviewer"];
        if let Some(login) = some(&who["login"]).or_else(|| some(&who["name"])) {
            reviewed(&login, PrReviewState::Pending, true);
        }
    }
    let allowed = [(MergeMethod::Squash, "squashMergeAllowed"), (MergeMethod::Merge, "mergeCommitAllowed"), (MergeMethod::Rebase, "rebaseMergeAllowed")];
    let preferred = as_string(&repository["viewerDefaultMergeMethod"], "").to_lowercase();
    let mut methods: Vec<MergeMethod> = allowed.into_iter().filter(|(_, key)| repository[*key] == true).map(|(method, _)| method).collect();
    methods.sort_by_key(|method| method.as_str() != preferred);
    let state = as_string(&pr["state"], "").to_uppercase();
    let decision = as_string(&pr["reviewDecision"], "");
    Some(PrDetail {
        url: link.url.clone(),
        number: Num(number),
        host: link.host.clone(),
        repo: link.repo.clone(),
        title: text_of(&pr["title"]),
        body: text::slice(as_string(&pr["body"], ""), 0, Some(20_000)),
        state: match &*state {
            "MERGED" => PullRequestState::Merged,
            "CLOSED" => PullRequestState::Closed,
            _ if pr["isDraft"] == true => PullRequestState::Draft,
            _ => PullRequestState::Open,
        },
        mine: pr["viewerDidAuthor"] == true || root.is_some(),
        can_write: ["ADMIN", "MAINTAIN", "WRITE"].contains(&as_string(&repository["viewerPermission"], "")),
        author,
        viewer,
        base: text_of(&pr["baseRefName"]),
        head: text_of(&pr["headRefName"]),
        head_sha: text_of(&pr["headRefOid"]),
        conflicts: pr["mergeable"] == "CONFLICTING",
        moved: false,
        computing: pr["mergeable"] == "UNKNOWN" && state == "OPEN",
        held: pr["mergeStateStatus"] == "BLOCKED",
        needs_review: decision == "REVIEW_REQUIRED" || decision == "CHANGES_REQUESTED",
        checks,
        threads,
        reviewers,
        methods,
        added: Num(as_number(&pr["additions"], 0.0)),
        removed: Num(as_number(&pr["deletions"], 0.0)),
        files: Num(as_number(&pr["changedFiles"], 0.0)),
        root,
        read_at: Num(now),
    })
}

/// The end of a failed job's log, without its colours nor the runner's times.
fn trim_log(log: &str) -> String {
    static COLOURS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;]*m").expect("a valid pattern"));
    static STAMPS: LazyLock<[Regex; 2]> =
        LazyLock::new(|| [r"^[^\t]*\t[^\t]*\t", r"^\x{FEFF}?\d{4}-\d\d-\d\dT[0-9:.]+Z ?"].map(|source| Regex::new(source).expect("a valid pattern")));
    let plain = COLOURS.replace_all(log, "");
    let lines: Vec<String> = plain.split('\n').map(|line| STAMPS.iter().fold(line.to_owned(), |line, stamp| stamp.replace(&line, "").into_owned())).collect();
    let kept = lines[lines.len().saturating_sub(LOG_LINES)..].join("\n");
    if text::len(&kept) > LOG_CHARS as usize { text::slice(&kept, -LOG_CHARS, None) } else { kept }
}

/// What runs gh: it says why it may not (the forge is off).
pub trait GhRunner {
    fn gh<'a>(&'a self, args: Vec<String>) -> LocalBoxFuture<'a, Result<CliResult, String>>;
}

fn host_of(link: &PullRequestLink) -> Vec<String> {
    if link.host == "github.com" { Vec::new() } else { vec!["--hostname".to_owned(), link.host.clone()] }
}

fn repo_of(link: &PullRequestLink) -> String {
    if link.host == "github.com" { link.repo.clone() } else { format!("{}/{}", link.host, link.repo) }
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|&arg| arg.to_owned()).collect()
}

/// What the panel asks of GitHub about one pull request, each through gh.
pub struct GithubPullRequests {
    run: Rc<dyn GhRunner>,
    /// whether a member of an organisation may write in a repository, and when GitHub said so
    writers: RefCell<HashMap<String, (bool, f64)>>,
}

impl GithubPullRequests {
    pub fn new(run: Rc<dyn GhRunner>) -> Self {
        Self { run, writers: RefCell::default() }
    }

    async fn gh(&self, args: Vec<String>) -> Result<CliResult, String> {
        let result = self.run.gh(args).await?;
        if result.missing {
            return Err((st().forges.missing)("gh"));
        }
        if result.code != 0 {
            return Err(result.gh_words());
        }
        Ok(result)
    }

    async fn api(&self, link: &PullRequestLink, args: Vec<String>) -> Result<CliResult, String> {
        self.gh([owned(&["api"]), host_of(link), args].concat()).await
    }

    /// `numbers` go typed (-F), `words` as they are (-f).
    async fn graphql(&self, link: &PullRequestLink, query: &str, words: &[(&str, &str)], numbers: &[(&str, f64)]) -> Result<CliResult, String> {
        let mut args = owned(&["graphql", "-f", &format!("query={query}")]);
        args.extend(words.iter().flat_map(|(name, value)| ["-f".to_owned(), format!("{name}={value}")]));
        args.extend(numbers.iter().flat_map(|(name, value)| ["-F".to_owned(), format!("{name}={}", text::number(*value))]));
        self.api(link, args).await
    }

    pub async fn detail(&self, link: &PullRequestLink, root: Option<String>) -> Result<PrDetail, String> {
        let (owner, name) = link.repo.split_once('/').unwrap_or((&link.repo, ""));
        let answer = self.graphql(link, DETAIL_QUERY, &[("owner", owner), ("name", name)], &[("number", link.number.0)]).await?;
        let raw = json::parse(&answer.stdout).unwrap_or_default();
        let members = members_in(&raw);
        join_all(members.iter().map(|login| self.may_write(link, login))).await;
        let writers = members.into_iter().filter(|login| self.writers.borrow().get(&Self::key(link, login)).is_some_and(|(writes, _)| *writes)).collect();
        detail_from(&raw, link, &writers, root, base::now_ms() as f64).ok_or_else(|| (st().forges.unreadable)("gh"))
    }

    fn key(link: &PullRequestLink, login: &str) -> String {
        format!("{}/{}/{login}", link.host, link.repo)
    }

    async fn may_write(&self, link: &PullRequestLink, login: &str) {
        let (key, now) = (Self::key(link, login), base::now_ms() as f64);
        if self.writers.borrow().get(&key).is_some_and(|(_, at)| now - at < RIGHTS_FOR_MS) {
            return;
        }
        let asked = [owned(&["api"]), host_of(link), vec![format!("repos/{}/collaborators/{login}/permission", link.repo)]].concat();
        let writes = self.run.gh(asked).await.is_ok_and(|answer| {
            let said = json::parse(&answer.stdout).unwrap_or_default();
            answer.code == 0 && ["write", "maintain", "admin"].iter().any(|level| said["permission"] == *level || said["role_name"] == *level)
        });
        self.writers.borrow_mut().insert(key, (writes, now));
    }

    /// The pull request's files as GitHub holds them, for one whose branch is not in the session's folder.
    pub async fn files(&self, link: &PullRequestLink) -> Result<Vec<GitFile>, String> {
        let mut found = Vec::new();
        for page in 1..=FILE_PAGES {
            let path = format!("repos/{}/pulls/{}/files?per_page=100&page={page}", link.repo, text::number(link.number.0));
            let answer = json::parse(&self.api(link, vec![path]).await?.stdout).unwrap_or_default();
            let rows = as_array(&answer);
            for row in rows.iter().filter(|row| row.is_object()) {
                let (patch, truncated) = cut_patch(as_string(&row["patch"], "").to_owned());
                let status = match as_string(&row["status"], "") {
                    "added" => GitFileStatus::Added,
                    "removed" => GitFileStatus::Deleted,
                    _ => GitFileStatus::Modified,
                };
                found.push(GitFile {
                    path: as_string(&row["filename"], "").to_owned(),
                    status,
                    added: Num(as_number(&row["additions"], 0.0)),
                    removed: Num(as_number(&row["deletions"], 0.0)),
                    binary: patch.is_empty() && !truncated && as_number(&row["changes"], 0.0) == 0.0,
                    patch,
                    truncated,
                    mine: true,
                    by: None,
                });
            }
            if rows.len() < 100 {
                break;
            }
        }
        Ok(found)
    }

    /// The end of a failed check's log, or where to read it.
    pub async fn log(&self, link: &PullRequestLink, check: &PrCheck) -> Result<String, String> {
        let elsewhere = check.url.as_deref().map(|url| (words().log_elsewhere)(url)).unwrap_or_default();
        let Some(job) = &check.job else { return Ok(elsewhere) };
        let result = self.run.gh(owned(&["run", "view", "--job", job, "-R", &repo_of(link), "--log-failed"])).await?;
        Ok(if result.code == 0 && !text::trim(&result.stdout).is_empty() { trim_log(&result.stdout) } else { elsewhere })
    }

    pub async fn rerun(&self, link: &PullRequestLink, check: &PrCheck) -> Result<(), String> {
        let run = check.run.as_deref().ok_or_else(|| words().cannot_rerun.to_owned())?;
        let what = check.job.as_deref().map_or_else(|| owned(&[run, "--failed"]), |job| owned(&["--job", job]));
        self.gh([owned(&["run", "rerun"]), what, owned(&["-R", &repo_of(link)])].concat()).await.map(drop)
    }

    /// Answers a thread (a comment on the pull request itself for words that have none), then marks it settled if asked.
    pub async fn reply(&self, link: &PullRequestLink, thread: &PrThread, answer: &str, resolve: bool) -> Result<(), String> {
        let answer = text::trim(answer);
        if !answer.is_empty() {
            let number = text::number(link.number.0);
            let (path, body) = match thread.comments.first() {
                Some(root) if !thread.path.is_empty() => (format!("repos/{}/pulls/{number}/comments/{}/replies", link.repo, text::number(root.id.0)), answer.to_owned()),
                root => {
                    let quoted = root.map(|root| format!("> {}\n\n", text::slice(root.body.split('\n').next().unwrap_or_default(), 0, Some(200)))).unwrap_or_default();
                    (format!("repos/{}/issues/{number}/comments", link.repo), format!("{quoted}{answer}"))
                }
            };
            self.api(link, owned(&["-X", "POST", &path, "-f", &format!("body={body}")])).await?;
        }
        if resolve && !thread.path.is_empty() && !thread.resolved {
            let settle = "mutation($id: ID!) { resolveReviewThread(input: { threadId: $id }) { thread { id } } }";
            self.graphql(link, settle, &[("id", &thread.id)], &[]).await?;
        }
        Ok(())
    }

    pub async fn review(&self, link: &PullRequestLink, event: &ReviewEvent, body: &str, points: &[ReviewComment], head_sha: &str) -> Result<(), String> {
        let on_line = |point: &&ReviewComment| !point.path.is_empty() && point.line.is_some_and(|line| line.0 != 0.0);
        let rest = points.iter().filter(|point| !on_line(point)).map(|point| if point.path.is_empty() { point.text.clone() } else { format!("{}: {}", point.path, point.text) });
        let said = std::iter::once(text::trim(body).to_owned()).chain(rest).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
        let path = format!("repos/{}/pulls/{}/reviews", link.repo, text::number(link.number.0));
        let mut args = owned(&["-X", "POST", &path, "-f", &format!("event={}", event.as_str()), "-f", &format!("commit_id={head_sha}")]);
        if !said.is_empty() {
            args.extend(owned(&["-f", &format!("body={said}")]));
        }
        for point in points.iter().filter(on_line) {
            let line = text::number(point.line.map_or(0.0, |line| line.0));
            args.extend(owned(&["-f", &format!("comments[][path]={}", point.path), "-F", &format!("comments[][line]={line}"), "-f", "comments[][side]=RIGHT"]));
            args.extend(owned(&["-f", &format!("comments[][body]={}", point.text)]));
        }
        self.api(link, args).await.map(drop)
    }

    async fn pr(&self, link: &PullRequestLink, verb: &str, more: &[&str]) -> Result<(), String> {
        let (number, repo) = (text::number(link.number.0), repo_of(link));
        self.gh([owned(&["pr", verb, &number, "-R", &repo]), owned(more)].concat()).await.map(drop)
    }

    /// Merges at the commit the user saw: GitHub refuses if anything was pushed since.
    pub async fn merge(&self, link: &PullRequestLink, method: &MergeMethod, head_sha: &str, title: Option<&str>, body: Option<&str>) -> Result<(), String> {
        let flag = format!("--{}", method.as_str());
        let mut more = vec![flag.as_str(), "--match-head-commit", head_sha];
        if *method != MergeMethod::Rebase {
            if let Some(title) = title.filter(|title| !title.is_empty()) {
                more.extend(["--subject", text::trim(title)]);
            }
            if let Some(body) = body {
                more.extend(["--body", text::trim(body)]);
            }
        }
        self.pr(link, "merge", &more).await
    }

    pub async fn reopen(&self, link: &PullRequestLink) -> Result<(), String> {
        self.pr(link, "reopen", &[]).await
    }

    pub async fn ready(&self, link: &PullRequestLink) -> Result<(), String> {
        self.pr(link, "ready", &[]).await
    }

    pub async fn ask_review(&self, link: &PullRequestLink, login: &str) -> Result<(), String> {
        self.pr(link, "edit", &["--add-reviewer", login]).await
    }
}

#[cfg(test)]
pub(crate) mod tests;
