//! The forges, read through their own CLI (gh for GitHub, glab for GitLab, gt for Forgejo / Gitea).
//! With Telegram, the only way the server reaches out: never the network itself, only these programs, and only for a forge
//! the user turned on in the settings. Their versions are read whatever the settings (local); who they are signed in as
//! only for a forge that is on, since that asks the forge.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Duration;

use fancy_regex::Regex;
use futures_util::future::LocalBoxFuture;
use shared::types::{ChecksState, Forge, ForgeAccount, ForgeStatus, PullRequestState, ReviewState};

use super::gitlab::gitlab_accounts;
use super::run::{self, CliResult};
use crate::base::json::{self, Value, as_array, as_json, as_number, as_string};
use crate::base::text;
use crate::git::remotes::{ASKED, Remotes};
use crate::i18n::st;

#[cfg(test)]
#[path = "forges_tests.rs"]
mod tests;

pub const FORGES: [Forge; 3] = [Forge::Github, Forge::Gitlab, Forge::Gitea];
/// The branches that are production, the first there is.
pub(super) const PRODUCTION: [&str; 2] = ["main", "master"];
const CLI_TIMEOUT: Duration = Duration::from_secs(20);
const MOST_OUTPUT: u64 = 8 * 1024 * 1024;

/// The CLI each forge is read through.
pub fn cli_of(forge: &Forge) -> &'static str {
    match forge {
        Forge::Gitea => "gt",
        Forge::Gitlab => "glab",
        _ => "gh",
    }
}

/// Runs one of the programs, never with a prompt, an update notice nor colours: the answer is read, nobody is there to type.
pub async fn run_cli(command: &str, args: &[String], cwd: Option<&Path>) -> CliResult {
    let quiet = [
        ("GH_PROMPT_DISABLED", "1"),
        ("GH_NO_UPDATE_NOTIFIER", "1"),
        ("GH_SPINNER_DISABLED", "1"),
        ("NO_COLOR", "1"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GLAB_CHECK_UPDATE", "false"),
        ("NO_PROMPT", "1"),
    ];
    run::run(command, args, cwd, &quiet, CLI_TIMEOUT, MOST_OUTPUT).await
}

// ── what the addresses say ──

/// A repository on a forge: `host` is hostname[:port] (an SSH remote's hostname alone), `repo` OWNER/REPO, `path` all
/// of its path when it is longer, as a project of GitLab in a group's group.
#[derive(Debug, PartialEq)]
pub struct RepoRef {
    pub host: String,
    pub repo: String,
    pub path: Option<String>,
}

#[derive(Debug)]
pub struct PullRequestRef {
    pub host: String,
    pub repo: String,
    pub number: u32,
}

/// A project of GitLab under twenty groups, the most there is.
const MOST_SEGMENTS: usize = 21;

/// An owner's or a repository's name, never `.` or `..`.
fn is_segment(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
}

pub fn is_repository(repo: &str) -> bool {
    (2..=MOST_SEGMENTS).contains(&repo.split('/').count()) && repo.split('/').all(is_segment)
}

fn segments(pathname: &str) -> Vec<&str> {
    pathname.split('/').filter(|segment| !segment.is_empty()).collect()
}

/// OWNER/REPO from the last two segments of a path, without ".git", and the whole path when it has more.
fn repo_of(pathname: &str) -> Option<(String, Option<String>)> {
    let trimmed = pathname.strip_suffix(".git/").or_else(|| pathname.strip_suffix(".git")).unwrap_or(pathname);
    let parts = segments(trimmed);
    let [.., owner, name] = parts[..] else { return None };
    let path = (parts.len() > 2).then(|| parts.join("/")).filter(|path| is_repository(path));
    (is_segment(owner) && is_segment(name)).then(|| (format!("{owner}/{name}"), path))
}

/// hostname, and the port when it is not the scheme's own.
fn host_of(url: &url::Url) -> Option<String> {
    let name = url.host_str().filter(|name| !name.is_empty())?;
    Some(url.port().map_or_else(|| name.to_owned(), |port| format!("{name}:{port}")).to_lowercase())
}

/// The repository of a git remote: https, ssh:// or git:// URLs (ports kept for http), or scp-like `user@host:owner/repo.git`.
pub fn parse_remote(remote: &str) -> Option<RepoRef> {
    // scp-like; a one-letter "host" is a Windows drive
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^[a-z][a-z0-9+.-]*://").expect("a valid expression"));
    static SCP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[^@\s/]+@)?([A-Za-z0-9_.-]{2,}):(?!/)(\S+)$").expect("a valid expression"));
    let remote = text::trim(remote);
    if SCHEME.is_match(remote).unwrap_or(false) {
        let url = url::Url::parse(remote).ok()?;
        let (repo, path) = repo_of(url.path())?;
        // the port of an SSH URL is the SSH server's, not the forge's web one
        let host = if matches!(url.scheme(), "http" | "https") { host_of(&url)? } else { url.host_str().filter(|host| !host.is_empty())?.to_lowercase() };
        return Some(RepoRef { host, repo, path });
    }
    let found = SCP.captures(remote).ok()??;
    let (repo, path) = repo_of(found.get(2)?.as_str())?;
    Some(RepoRef { host: found.get(1)?.as_str().to_lowercase(), repo, path })
}

/// A pull request's address: GitHub's …/OWNER/REPO/pull/N, Gitea's …/OWNER/REPO/pulls/N (under a sub-path too), GitLab's
/// …/GROUP/PROJECT/-/merge_requests/N.
pub fn parse_pull_request_url(address: &str) -> Option<PullRequestRef> {
    let url = url::Url::parse(text::trim(address)).ok().filter(|url| matches!(url.scheme(), "http" | "https"))?;
    let parts = segments(url.path());
    let digits = |at: usize| parts.get(at).filter(|part| part.len() <= 9 && part.bytes().all(|byte| byte.is_ascii_digit()));
    if let Some(at) = parts.windows(2).position(|pair| pair == ["-", "merge_requests"]) {
        let (repo, number) = (parts[..at].join("/"), digits(at + 2)?.parse::<u32>().ok()?);
        return (is_repository(&repo) && number >= 1).then(|| PullRequestRef { host: host_of(&url).unwrap_or_default(), repo, number });
    }
    let at = (2..parts.len()).find(|&at| matches!(parts[at], "pull" | "pulls") && digits(at + 1).is_some())?;
    let (owner, name) = (parts[at - 2], parts[at - 1]);
    let number: u32 = digits(at + 1)?.parse().ok()?;
    (is_segment(owner) && is_segment(name) && number >= 1).then(|| PullRequestRef { host: host_of(&url).unwrap_or_default(), repo: format!("{owner}/{name}"), number })
}

/// The forge of a host, and the host as its CLI names it: "github.com", or a gt account's base URL.
#[derive(Debug, Clone, PartialEq)]
pub struct ForgeTarget {
    pub forge: Forge,
    pub host: String,
}

/// github.com is GitHub and gitlab.com GitLab; another host is the forge one of whose accounts it is (GitHub Enterprise through gh, Gitea through gt).
pub fn forge_for(host: &str, statuses: &[ForgeStatus]) -> Option<ForgeTarget> {
    let wanted = host.to_lowercase();
    if wanted == "github.com" || wanted == "www.github.com" {
        return Some(ForgeTarget { forge: Forge::Github, host: "github.com".to_owned() });
    }
    if wanted == "gitlab.com" || wanted == "www.gitlab.com" {
        return Some(ForgeTarget { forge: Forge::Gitlab, host: "gitlab.com".to_owned() });
    }
    let is_wanted = |forge: &Forge, account: &ForgeAccount| match forge {
        Forge::Github | Forge::Gitlab => account.host.to_lowercase() == wanted,
        Forge::Gitea => {
            url::Url::parse(&account.host).is_ok_and(|url| host_of(&url).as_deref() == Some(&*wanted) || url.host_str().is_some_and(|name| name.eq_ignore_ascii_case(&wanted)))
        }
        Forge::Other(_) => false,
    };
    statuses.iter().find_map(|status| {
        let account = status.accounts.iter().find(|account| is_wanted(&status.forge, account))?;
        Some(ForgeTarget { forge: status.forge.clone(), host: account.host.clone() })
    })
}

// ── what the CLIs answer ──

/// What is read of a pull request each time.
#[derive(Debug, Clone, PartialEq)]
pub struct PullRequestRead {
    pub number: f64,
    pub title: String,
    pub url: String,
    pub state: PullRequestState,
    pub checks: ChecksState,
    pub review: ReviewState,
    pub base: Option<String>,
    pub head: Option<String>,
    pub head_sha: Option<String>,
    pub changes_at: Option<String>,
    /// it conflicts with its base; None: not known
    pub conflicts: Option<bool>,
}

pub const GH_FIELDS: &str = "number,title,url,state,isDraft,reviewDecision,latestReviews,statusCheckRollup,baseRefName,headRefName,headRefOid,mergeable";
pub const GT_FIELDS: &str = "number,title,url,state,draft,merged,review_decision,reviews";

/// The checks of a head commit taken together: one failed, else one still running (or unknown), else all passed; none reported.
pub fn checks_of(states: &[&str]) -> ChecksState {
    if states.is_empty() {
        return ChecksState::None;
    }
    let known: Vec<String> = states.iter().map(|state| state.to_lowercase()).collect();
    if known.iter().any(|state| matches!(&**state, "failure" | "error" | "timed_out" | "cancelled" | "action_required" | "startup_failure")) {
        return ChecksState::Failure;
    }
    let passed = known.iter().all(|state| matches!(&**state, "success" | "skipped" | "neutral" | "stale" | "warning"));
    if passed { ChecksState::Success } else { ChecksState::Pending }
}

struct Review<'a> {
    author: &'a str,
    state: String,
    at: &'a str,
}

fn review_read<'a>(review: &'a Value, at: &str) -> Review<'a> {
    let author = Some(as_string(&review["author"], "")).filter(|author| !author.is_empty()).unwrap_or_else(|| as_string(&review["author"]["login"], ""));
    Review { author, state: as_string(&review["state"], "").to_lowercase(), at: as_string(&review[at], "") }
}

fn asks_for_changes(state: &str) -> bool {
    matches!(state, "changes_requested" | "request_changes")
}

/// The review: the forge's decision when it has one, else the latest review of each reviewer (changes asked over an
/// approval over a comment); `reviews` in the order they were given.
fn review_of(decision: &str, reviews: &[Review]) -> ReviewState {
    match &*decision.to_lowercase() {
        "approved" => return ReviewState::Approved,
        "changes_requested" => return ReviewState::ChangesRequested,
        _ => {}
    }
    let latest: HashMap<&str, &str> =
        reviews.iter().filter(|review| !matches!(&*review.state, "pending" | "request_review" | "dismissed")).map(|review| (review.author, &*review.state)).collect();
    let any = |wanted: &str| latest.values().any(|state| *state == wanted);
    if latest.values().any(|state| asks_for_changes(state)) {
        ReviewState::ChangesRequested
    } else if any("approved") {
        ReviewState::Approved
    } else if any("commented") || any("comment") {
        ReviewState::Commented
    } else {
        ReviewState::None
    }
}

/// `text.slice(0, max)`, None when empty.
pub(super) fn short(text: &str, max: i64) -> Option<String> {
    (!text.is_empty()).then(|| text::slice(text, 0, Some(max)))
}

/// When the latest review asking for changes was given, its time as the forge writes it.
fn changes_at(reviews: &[Review]) -> Option<String> {
    let latest = reviews.iter().filter(|review| asks_for_changes(&review.state) && !review.at.is_empty()).map(|review| review.at).max()?;
    short(latest, 100)
}

/// The number and the address of what a CLI calls a pull request; None when it is not one.
fn identity(raw: &Value) -> Option<(f64, String)> {
    let number = as_number(&raw["number"], 0.0);
    let url = as_string(&raw["url"], "");
    (number.fract() == 0.0 && number >= 1.0 && !url.is_empty()).then(|| (number, url.to_owned()))
}

/// What `gh pr view --json GH_FIELDS` says; None when it is not a pull request.
pub fn from_gh(raw: &Value) -> Option<PullRequestRead> {
    let (number, url) = identity(raw)?;
    let field = |key: &str| as_string(&raw[key], "");
    let state = field("state").to_uppercase();
    // a CheckRun is pending until COMPLETED, then its conclusion; a StatusContext has a state
    let checks: Vec<&str> = as_array(&raw["statusCheckRollup"])
        .iter()
        .filter(|check| check.is_object())
        .map(|check| {
            let of = |key: &str| as_string(&check[key], "");
            let run = if of("status").to_uppercase() == "COMPLETED" { of("conclusion") } else { of("status") };
            [of("state"), run].into_iter().find(|said| !said.is_empty()).unwrap_or("pending")
        })
        .collect();
    let reviews: Vec<Review> = as_array(&raw["latestReviews"]).iter().filter(|review| review.is_object()).map(|review| review_read(review, "submittedAt")).collect();
    Some(PullRequestRead {
        number,
        url,
        title: field("title").to_owned(),
        state: match &*state {
            "MERGED" => PullRequestState::Merged,
            "CLOSED" => PullRequestState::Closed,
            _ if raw["isDraft"] == true => PullRequestState::Draft,
            _ => PullRequestState::Open,
        },
        checks: checks_of(&checks),
        review: review_of(field("reviewDecision"), &reviews),
        base: short(field("baseRefName"), 200),
        head: short(field("headRefName"), 200),
        head_sha: short(field("headRefOid"), 100),
        changes_at: changes_at(&reviews),
        // UNKNOWN while GitHub works it out: what was known stays
        conflicts: match field("mergeable") {
            "CONFLICTING" => Some(true),
            "MERGEABLE" => Some(false),
            _ => None,
        },
    })
}

/// What `gt pr view --json GT_FIELDS` and `gt pr checks --json name,state` say; None when it is not a pull request.
pub fn from_gt(raw: &Value, checks: &Value) -> Option<PullRequestRead> {
    let (number, url) = identity(raw)?;
    let state = as_string(&raw["state"], "").to_lowercase();
    let mut reviews: Vec<Review> =
        as_array(&raw["reviews"]).iter().filter(|review| review.is_object() && review["dismissed"] != true).map(|review| review_read(review, "submitted_at")).collect();
    reviews.sort_by_key(|review| review.at);
    let checks: Vec<&str> = as_array(checks)
        .iter()
        .filter(|check| check.is_object())
        .map(|check| Some(as_string(&check["state"], "")).filter(|state| !state.is_empty()).unwrap_or("pending"))
        .collect();
    Some(PullRequestRead {
        number,
        url,
        title: as_string(&raw["title"], "").to_owned(),
        state: if raw["merged"] == true || state == "merged" {
            PullRequestState::Merged
        } else if state == "closed" {
            PullRequestState::Closed
        } else if raw["draft"] == true {
            PullRequestState::Draft
        } else {
            PullRequestState::Open
        },
        checks: checks_of(&checks),
        review: review_of(as_string(&raw["review_decision"], ""), &reviews),
        base: None,
        head: None,
        head_sha: None,
        changes_at: changes_at(&reviews),
        conflicts: None,
    })
}

/// The accounts of `gh auth status --json hosts` that work, and why the others do not.
pub fn gh_accounts(raw: &Value) -> (Vec<ForgeAccount>, Option<String>) {
    let mut accounts = Vec::new();
    let mut problems = Vec::new();
    for (host, entries) in as_json(&raw["hosts"]) {
        for entry in as_array(entries).iter().filter(|entry| entry.is_object()) {
            let field = |key: &str| Some(as_string(&entry[key], "")).filter(|said| !said.is_empty());
            match field("login") {
                Some(user) if entry["state"] == "success" => accounts.push(ForgeAccount { host: field("host").unwrap_or(host).to_owned(), user: user.to_owned() }),
                _ => problems.push(format!("{host}: {}", field("error").or_else(|| field("state")).unwrap_or("error"))),
            }
        }
    }
    (accounts, (!problems.is_empty()).then(|| problems.join("; ")))
}

/// The accounts of `gt auth status --json active,host,user`, each instance once.
pub fn gt_accounts(raw: &Value) -> Vec<ForgeAccount> {
    let mut accounts: Vec<ForgeAccount> = Vec::new();
    for entry in as_array(raw).iter().filter(|entry| entry.is_object()) {
        let host = as_string(&entry["host"], "").trim_end_matches('/');
        let user = as_string(&entry["user"], "");
        if host.is_empty() || user.is_empty() {
            continue;
        }
        match accounts.iter_mut().find(|account| account.host == host) {
            Some(account) if entry["active"] == true => user.clone_into(&mut account.user),
            Some(_) => {}
            None => accounts.push(ForgeAccount { host: host.to_owned(), user: user.to_owned() }),
        }
    }
    accounts
}

/// The line of a CLI's error output that says what went wrong.
fn why_failed(result: &CliResult) -> String {
    const WORDS: [&str; 6] = ["error", "could not", "not found", "failed", "denied", "authenticat"];
    let said = format!("{}\n{}", result.stderr, result.stdout);
    let lines: Vec<&str> = said.split('\n').map(text::trim).filter(|line| !line.is_empty()).collect();
    let telling = lines.iter().find(|line| {
        let line = line.to_lowercase();
        WORDS.iter().any(|word| line.contains(word))
    });
    telling.or_else(|| lines.last()).map_or_else(|| format!("exit {}", result.code), |line| text::slice(line, 0, Some(300)))
}

// ── the forges ──

/// What the forges need of the server.
pub trait ForgesDeps {
    /// whether the forge is turned on in the settings
    fn enabled(&self, forge: &Forge) -> bool;
    /// runs a program without a shell
    fn run<'a>(&'a self, command: &'a str, args: &'a [String], cwd: Option<&'a Path>) -> LocalBoxFuture<'a, CliResult> {
        Box::pin(run_cli(command, args, cwd))
    }
}

/// The pull request asked for: by its address, or by its number in the project of the folder.
pub enum Locate {
    Url(String),
    Number { number: f64, cwd: PathBuf },
}

/// The forges' CLIs: what was found of them, and the reads of pull requests through them.
pub struct Forges {
    deps: Rc<dyn ForgesDeps>,
    found: RefCell<Vec<ForgeStatus>>,
    /// the detections one after the other: the last one asked for has the last word
    detections: tokio::sync::Mutex<()>,
    detected: Cell<bool>,
}

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|&arg| arg.to_owned()).collect()
}

impl Forges {
    pub fn new(deps: Rc<dyn ForgesDeps>) -> Self {
        Self { deps, found: RefCell::default(), detections: tokio::sync::Mutex::new(()), detected: Cell::new(false) }
    }

    /// none before the first detection ends: the page says it is checking rather than "not installed"
    pub fn status(&self) -> Vec<ForgeStatus> {
        if self.detected.get() { self.found.borrow().clone() } else { Vec::new() }
    }

    pub fn is_on(&self, forge: &Forge) -> bool {
        self.deps.enabled(forge)
    }

    /// Reads the CLIs again: their versions, and the accounts of the forges that are on.
    pub async fn detect(&self) -> Vec<ForgeStatus> {
        let _turn = self.detections.lock().await;
        let found: Vec<ForgeStatus> = futures_util::future::join_all(FORGES.map(|forge| self.detect_one(forge))).await;
        self.found.replace(found.clone());
        self.detected.set(true);
        found
    }

    async fn run(&self, command: &str, args: &[&str], cwd: Option<&Path>) -> CliResult {
        self.deps.run(command, &words(args), cwd).await
    }

    async fn detect_one(&self, forge: Forge) -> ForgeStatus {
        let cli = cli_of(&forge);
        let mut status = ForgeStatus { forge: forge.clone(), cli: cli.to_owned(), version: None, accounts: Vec::new(), error: None };
        let version = self.run(cli, &["--version"], None).await;
        if version.missing || version.code != 0 {
            return status;
        }
        let first = text::trim(version.stdout.split('\n').next().unwrap_or_default());
        // without "gh version " or "glab " before it
        let first = first.strip_prefix("glab ").unwrap_or(first);
        let bare = first.split_once(" version ").filter(|(name, _)| !name.contains(char::is_whitespace)).map_or(first, |(_, rest)| rest);
        status.version = Some(bare.to_owned());
        if !self.is_on(&forge) {
            return status;
        }
        if forge == Forge::Gitlab {
            // it ends badly as soon as one of its hosts does not work, the others said all the same
            let auth = self.run(cli, &["auth", "status", "--all"], None).await;
            status.accounts = gitlab_accounts(&format!("{}\n{}", auth.stdout, auth.stderr));
            status.error = (status.accounts.is_empty() && auth.code != 0 && auth.stderr.contains("unknown flag")).then(|| why_failed(&auth));
            return status;
        }
        let asked: &[&str] = if forge == Forge::Github { &["auth", "status", "--json", "hosts"] } else { &["auth", "status", "--json", "active,host,user", "--no-input"] };
        let auth = self.run(cli, asked, None).await;
        match json::parse(&auth.stdout) {
            None => status.error = Some(why_failed(&auth)),
            Some(answer) if forge == Forge::Gitea => status.accounts = gt_accounts(&answer),
            Some(answer) => (status.accounts, status.error) = gh_accounts(&answer),
        }
        status
    }

    /// The forge, repository and number of the pull request asked for; why not.
    pub async fn locate(&self, asked: Locate) -> Result<(ForgeTarget, String, f64), String> {
        let (host, repo, number) = match asked {
            Locate::Url(address) => {
                let found = parse_pull_request_url(&address).ok_or_else(|| st().forges.not_apull_request.to_owned())?;
                (found.host, found.repo, f64::from(found.number))
            }
            Locate::Number { number, cwd } => {
                let config = self.run("git", &ASKED, Some(&cwd)).await;
                let base = Remotes::read(if config.code == 0 { &config.stdout } else { "" }, "").base;
                let origin = self.run("git", &["remote", "get-url", &base], Some(&cwd)).await;
                if origin.code != 0 {
                    return Err(st().forges.no_origin.to_owned());
                }
                let remote = parse_remote(&origin.stdout).ok_or_else(|| (st().forges.unknown_remote)(text::trim(&origin.stdout)))?;
                let whole = forge_for(&remote.host, &self.found.borrow()).is_some_and(|target| target.forge == Forge::Gitlab);
                (remote.host, remote.path.filter(|_| whole).unwrap_or(remote.repo), number)
            }
        };
        if self.detected.get() {
            drop(self.detections.lock().await);
        } else {
            self.detect().await;
        }
        let target =
            forge_for(&host, &self.found.borrow()).ok_or_else(|| if self.is_on(&Forge::Gitea) { (st().forges.unknown_host)(&host) } else { (st().forges.off)("gitea") })?;
        self.usable(&target)?;
        Ok((target, repo, number))
    }

    /// Why the forge cannot be read: off in the settings, its CLI missing, or signed in nowhere.
    pub(super) fn usable(&self, target: &ForgeTarget) -> Result<(), String> {
        if !self.is_on(&target.forge) {
            return Err((st().forges.off)(target.forge.as_str()));
        }
        let cli = cli_of(&target.forge);
        let found = self.found.borrow();
        let Some(status) = found.iter().find(|status| status.forge == target.forge && status.version.is_some()) else {
            return Err((st().forges.missing)(cli));
        };
        let host = target.host.to_lowercase();
        // an error names the host it is about (gh): only that host is unknown, the accounts that did parse stay good
        let unknown = status.error.as_ref().is_some_and(|error| status.accounts.is_empty() || error.to_lowercase().contains(&format!("{host}:")));
        if !unknown && !status.accounts.iter().any(|account| account.host.to_lowercase() == host) {
            return Err((st().forges.signed_out)(cli, &target.host));
        }
        Ok(())
    }

    /// Where a host is read; None for one that is on no forge known here.
    pub fn target_of(&self, host: &str) -> Option<ForgeTarget> {
        forge_for(host, &self.found.borrow())
    }

    /// Every account of the forges that are on.
    pub(super) async fn signed_in(&self) -> Vec<(ForgeTarget, String)> {
        if self.detected.get() {
            drop(self.detections.lock().await);
        } else {
            self.detect().await;
        }
        let found = self.found.borrow();
        let on = found.iter().filter(|status| self.is_on(&status.forge));
        on.flat_map(|status| status.accounts.iter().map(|account| (ForgeTarget { forge: status.forge.clone(), host: account.host.clone() }, account.user.clone()))).collect()
    }

    /// What a forge's CLI answers, as JSON; why it could not.
    pub(super) async fn ask(&self, target: &ForgeTarget, args: &[&str]) -> Result<Value, String> {
        self.ask_or(target, args, st().forges.failed).await
    }

    /// `ask`, and how to say that its CLI failed.
    pub(super) async fn ask_or(&self, target: &ForgeTarget, args: &[&str], failed: fn(&str, &str) -> String) -> Result<Value, String> {
        self.usable(target)?;
        let cli = cli_of(&target.forge);
        let result = self.run(cli, args, None).await;
        if result.code != 0 {
            return Err(failed(cli, &why_failed(&result)));
        }
        json::parse(&result.stdout).ok_or_else(|| (st().forges.unreadable)(cli))
    }

    /// Whether the code of a merged pull request is in main, or in master; why it could not be known. A release that squashes
    /// what it takes leaves no trace of it.
    pub async fn shipped(&self, target: &ForgeTarget, repo: &str, number: f64) -> Result<bool, String> {
        if target.forge == Forge::Gitlab {
            return self.shipped_gitlab(target, repo, number).await;
        }
        if target.forge != Forge::Github {
            return Ok(false);
        }
        let place = if target.host == "github.com" { repo.to_owned() } else { format!("{}/{repo}", target.host) };
        let view = self.ask(target, &["pr", "view", &text::number(number), "-R", &place, "--json", "mergeCommit"]).await?;
        let commit = as_string(&view["mergeCommit"]["oid"], "");
        if commit.is_empty() {
            return Ok(false);
        }
        let mut compared = Err(String::new());
        for branch in PRODUCTION {
            let path = format!("repos/{repo}/compare/{commit}...{branch}?per_page=1");
            compared = self.ask(target, &["api", "--hostname", &target.host, &path, "--jq", "{status}"]).await;
            if compared.is_ok() {
                break;
            }
        }
        // the branch is ahead of the commit, or on it: it holds it
        compared.map(|said| matches!(as_string(&said["status"], ""), "ahead" | "identical"))
    }

    /// Reads a pull request from its forge; why it could not.
    pub async fn read(&self, target: &ForgeTarget, repo: &str, number: f64) -> Result<PullRequestRead, String> {
        self.usable(target)?;
        if target.forge == Forge::Gitlab {
            return self.read_gitlab(target, repo, number).await;
        }
        let cli = cli_of(&target.forge);
        let number = text::number(number);
        let failed = |result: &CliResult| (st().forges.failed)(cli, &why_failed(result));
        let unreadable = || (st().forges.unreadable)(cli);
        if target.forge == Forge::Github {
            let repo = if target.host == "github.com" { repo.to_owned() } else { format!("{}/{repo}", target.host) };
            let view = self.run(cli, &["pr", "view", &number, "-R", &repo, "--json", GH_FIELDS], None).await;
            if view.code != 0 {
                return Err(failed(&view));
            }
            return json::parse(&view.stdout).and_then(|raw| from_gh(&raw)).ok_or_else(unreadable);
        }
        let place = ["--host", &target.host, "-R", repo, "--no-input"];
        let view = self.run(cli, &[&["pr", "view", &number], &place[..], &["--json", GT_FIELDS]].concat(), None).await;
        if view.code != 0 {
            return Err(failed(&view));
        }
        // gt exits 8 while checks are pending and 1 when one failed, its JSON printed all the same
        let checks = self.run(cli, &[&["pr", "checks", &number], &place[..], &["--json", "name,state"]].concat(), None).await;
        let listed = json::parse(&checks.stdout).filter(Value::is_array).ok_or_else(|| failed(&checks))?;
        json::parse(&view.stdout).and_then(|raw| from_gt(&raw, &listed)).ok_or_else(unreadable)
    }
}
