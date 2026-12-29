//! The pull request pilot: what a session thinks of each comment, the fix it makes, and when that fix leaves. The session
//! only writes and commits; Snowkite pushes, answers and settles the threads, after the user's click (manual) or by itself
//! (automatic). While a manual fix is open, a push from the session's own shell asks the user first (`hold`: an ask rule of
//! Claude Code, which wins over its automatic mode).
//! What comes from GitHub (logs, comments) can be written by strangers: it goes to the session in a block closed by a tag
//! nobody can guess, announced as data; the automatic mode takes on only what the repository's people and known review bots
//! wrote, and stops after PILOT_ATTEMPTS fixes or PILOT_BUDGET_USD, or once someone else pushes.

pub mod board;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;

use fancy_regex::Regex;
use futures_util::future::{LocalBoxFuture, join_all};
use ring::rand::{SecureRandom, SystemRandom};
use shared::types::{
    FixStatus, GitFile, GitOutcome, MergeMethod, Num, PilotBusy, PilotMode, PilotOption, PilotOptions, PilotStop, PointVerdict, PrAction, PrCheck, PrDetail, PrFix, PrPilot,
    PrThread, PrVerdict, PullRequestLink, PullRequestState, Record, ReviewComment, ReviewEvent, ReviewPoint,
};

use self::board::{CONFLICT, Point, Stage, auto_items, board_of, check_id, checks_state, fixable, new_pilot, stage_of};
use super::detail::GithubPullRequests;
use crate::base::json::{self, Value, as_array, as_number, as_string};
use crate::base::stored_file::write_whole;
use crate::base::{self, text};
use crate::claude::TurnEnd;
use crate::git::panel::autopilot::{DEFAULT_PILOT_OPTIONS, PILOT_ATTEMPTS, PILOT_BUDGET_USD, PullRequestPilots};
use crate::git::panel::read_points;
use crate::git::repo;
use crate::git::words::words;
use crate::i18n::st;

/// the failed checks whose log is read, the others only named
const LOGS: usize = 3;
const THREADS: usize = 40;
const COMMENT: i64 = 2_000;
const REPLY: i64 = 2_000;
const KEPT: usize = 200;

/// What the pilot does on GitHub (detail.rs), so that it is tested without it.
pub trait Github {
    fn detail<'a>(&'a self, link: &'a PullRequestLink, root: Option<String>) -> LocalBoxFuture<'a, Result<PrDetail, String>>;
    fn log<'a>(&'a self, link: &'a PullRequestLink, check: &'a PrCheck) -> LocalBoxFuture<'a, Result<String, String>>;
    fn reply<'a>(&'a self, link: &'a PullRequestLink, thread: &'a PrThread, text: &'a str, resolve: bool) -> LocalBoxFuture<'a, Result<(), String>>;
    fn rerun<'a>(&'a self, link: &'a PullRequestLink, check: &'a PrCheck) -> LocalBoxFuture<'a, Result<(), String>>;
    fn review<'a>(
        &'a self,
        link: &'a PullRequestLink,
        event: &'a ReviewEvent,
        body: &'a str,
        points: &'a [ReviewComment],
        head_sha: &'a str,
    ) -> LocalBoxFuture<'a, Result<(), String>>;
    fn merge<'a>(
        &'a self,
        link: &'a PullRequestLink,
        method: &'a MergeMethod,
        head_sha: &'a str,
        title: Option<&'a str>,
        body: Option<&'a str>,
    ) -> LocalBoxFuture<'a, Result<(), String>>;
    fn ready<'a>(&'a self, link: &'a PullRequestLink) -> LocalBoxFuture<'a, Result<(), String>>;
    fn reopen<'a>(&'a self, link: &'a PullRequestLink) -> LocalBoxFuture<'a, Result<(), String>>;
    fn ask_review<'a>(&'a self, link: &'a PullRequestLink, login: &'a str) -> LocalBoxFuture<'a, Result<(), String>>;
}

impl Github for GithubPullRequests {
    fn detail<'a>(&'a self, link: &'a PullRequestLink, root: Option<String>) -> LocalBoxFuture<'a, Result<PrDetail, String>> {
        Box::pin(self.detail(link, root))
    }
    fn log<'a>(&'a self, link: &'a PullRequestLink, check: &'a PrCheck) -> LocalBoxFuture<'a, Result<String, String>> {
        Box::pin(self.log(link, check))
    }
    fn reply<'a>(&'a self, link: &'a PullRequestLink, thread: &'a PrThread, text: &'a str, resolve: bool) -> LocalBoxFuture<'a, Result<(), String>> {
        Box::pin(self.reply(link, thread, text, resolve))
    }
    fn rerun<'a>(&'a self, link: &'a PullRequestLink, check: &'a PrCheck) -> LocalBoxFuture<'a, Result<(), String>> {
        Box::pin(self.rerun(link, check))
    }
    fn review<'a>(
        &'a self,
        link: &'a PullRequestLink,
        event: &'a ReviewEvent,
        body: &'a str,
        points: &'a [ReviewComment],
        head_sha: &'a str,
    ) -> LocalBoxFuture<'a, Result<(), String>> {
        Box::pin(self.review(link, event, body, points, head_sha))
    }
    fn merge<'a>(
        &'a self,
        link: &'a PullRequestLink,
        method: &'a MergeMethod,
        head_sha: &'a str,
        title: Option<&'a str>,
        body: Option<&'a str>,
    ) -> LocalBoxFuture<'a, Result<(), String>> {
        Box::pin(self.merge(link, method, head_sha, title, body))
    }
    fn ready<'a>(&'a self, link: &'a PullRequestLink) -> LocalBoxFuture<'a, Result<(), String>> {
        Box::pin(self.ready(link))
    }
    fn reopen<'a>(&'a self, link: &'a PullRequestLink) -> LocalBoxFuture<'a, Result<(), String>> {
        Box::pin(self.reopen(link))
    }
    fn ask_review<'a>(&'a self, link: &'a PullRequestLink, login: &'a str) -> LocalBoxFuture<'a, Result<(), String>> {
        Box::pin(self.ask_review(link, login))
    }
}

/// What the pilots need of the server.
pub trait PilotDeps {
    fn file(&self) -> PathBuf;
    fn github(&self) -> &dyn Github;
    fn link(&self, session_id: &str, url: &str) -> Option<PullRequestLink>;
    /// where the pull request's branch is checked out for the session
    fn place<'a>(&'a self, session_id: &'a str, link: &'a PullRequestLink) -> LocalBoxFuture<'a, Option<String>>;
    /// starts a turn of the session on a prompt, shown in its thread as `shown`; why it cannot take one now
    fn ask(&self, session_id: &str, prompt: &str, shown: &str) -> Result<(), String>;
    fn busy(&self, session_id: &str) -> bool;
    fn spent(&self, session_id: &str) -> f64;
    /// whether the session's own pushes ask the user first
    fn hold(&self, session_id: &str, on: bool);
    /// the page shows it again
    fn changed(&self, session_id: &str, url: &str);
    fn notify(&self, session_id: &str, text: &str);
    /// the link's own state is read again, after something was done to the pull request
    fn refresh(&self, session_id: &str, url: &str);
    fn log(&self, message: &str);
    /// the way of merging chosen in the settings; None for the repository's own
    fn method(&self) -> Option<MergeMethod> {
        None
    }
    /// the session's own files not committed in a repository
    fn leftovers<'a>(&'a self, session_id: &'a str, root: &'a str) -> LocalBoxFuture<'a, Vec<GitFile>>;
    // the git of a fix
    fn head<'a>(&'a self, root: &'a str) -> LocalBoxFuture<'a, String> {
        Box::pin(repo::head_of(root))
    }
    fn holds<'a>(&'a self, root: &'a str, sha: &'a str) -> LocalBoxFuture<'a, bool> {
        Box::pin(async move { repo::succeeds(root, &["merge-base", "--is-ancestor", sha, "HEAD"]).await })
    }
    fn commits<'a>(&'a self, root: &'a str, since: &'a str) -> LocalBoxFuture<'a, Vec<String>> {
        Box::pin(repo::commits_since(root, since))
    }
    fn commit<'a>(&'a self, root: &'a str, message: &'a str, files: &'a [String]) -> LocalBoxFuture<'a, GitOutcome> {
        Box::pin(repo::in_turn(root, repo::commit_files(root, message, files, None)))
    }
    fn push<'a>(&'a self, root: &'a str, branch: &'a str) -> LocalBoxFuture<'a, GitOutcome> {
        Box::pin(repo::in_turn(root, repo::push_branch(root, Some(branch))))
    }
    fn drop_to<'a>(&'a self, root: &'a str, to: &'a str) -> LocalBoxFuture<'a, GitOutcome> {
        Box::pin(repo::in_turn(root, repo::drop_commits(root, to)))
    }
}

fn key_of(session_id: &str, url: &str) -> String {
    format!("{session_id} {url}")
}

pub fn data_tag() -> String {
    let mut bytes = [0; 8];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    format!("github-data-{}", bytes.map(|byte| format!("{byte:02x}")).concat())
}

/// Words from GitHub in their block, whatever looks like a block's tag taken out of them.
pub fn data_block(tag: &str, said: &str) -> String {
    static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<\s*/?\s*github-data[^>]*>").expect("a valid pattern"));
    format!("<{tag}>\n{}\n</{tag}>", TAGS.replace_all(said, ""))
}

fn verdict_of(word: &str) -> Option<PointVerdict> {
    match word {
        "fix" => Some(PointVerdict::Fix),
        "ask" => Some(PointVerdict::Ask),
        "leave" => Some(PointVerdict::Leave),
        _ => None,
    }
}

fn short(value: &Value, max: i64) -> String {
    text::slice(text::trim(as_string(value, "")), 0, Some(max))
}

/// What a session says of the points it was given (the pull_request_points tool); an id it was not given is left out.
pub fn read_verdicts(raw: &Value, detail: &PrDetail) -> Record<PrVerdict> {
    let mut heard: HashMap<String, usize> = detail.threads.iter().map(|thread| (thread.id.clone(), thread.comments.len())).collect();
    heard.extend(detail.checks.iter().map(|check| (check_id(&check.name), 0)));
    heard.insert(CONFLICT.to_owned(), 0);
    let said = as_array(raw).iter().filter(|each| each.is_object()).take(KEPT).filter_map(|each| {
        let id = as_string(&each["id"], "");
        let (heard, verdict) = (*heard.get(id)?, verdict_of(as_string(&each["verdict"], ""))?);
        let options: Vec<String> = as_array(&each["options"]).iter().map(|option| short(option, 60)).filter(|option| !option.is_empty()).take(4).collect();
        let kept = |key: &str, max| Some(short(&each[key], max)).filter(|said| !said.is_empty());
        // a choice with nothing to choose from is a question the user answers in the conversation
        let options = (verdict == PointVerdict::Ask && options.len() > 1).then_some(options);
        Some((id.to_owned(), PrVerdict { verdict, title: kept("title", 140), reason: kept("reason", 400), reply: kept("reply", REPLY), options, heard: Num(heard as f64) }))
    });
    said.collect()
}

fn texts(value: &Value) -> Vec<String> {
    as_array(value).iter().map(|each| as_string(each, "").to_owned()).collect()
}

fn strings(value: &Value) -> Record<String> {
    json::as_json(value).iter().filter_map(|(key, each)| Some((key.clone(), each.as_str()?.to_owned()))).collect()
}

fn read_pilot(raw: &Value) -> Option<PrPilot> {
    if !raw.is_object() {
        return None;
    }
    let flag = |name: &str, or: bool| raw["options"][name].as_bool().unwrap_or(or);
    let default = DEFAULT_PILOT_OPTIONS;
    let from = as_string(&raw["fix"]["from"], "");
    // a fix whose turn was cut by a restart is there to look at: its commits are on the branch
    let fix = (!from.is_empty()).then(|| PrFix {
        status: FixStatus::Ready,
        items: texts(&raw["fix"]["items"]),
        from: from.to_owned(),
        at: Num(as_number(&raw["fix"]["at"], 0.0)),
        replies: strings(&raw["fix"]["replies"]),
        commits: Some(texts(&raw["fix"]["commits"])),
        files: None,
        auto: false,
    });
    let word = |key: &str| Some(as_string(&raw[key], "").to_owned()).filter(|said| !said.is_empty());
    Some(PrPilot {
        mode: if raw["mode"] == "auto" { PilotMode::Auto } else { PilotMode::Manual },
        options: PilotOptions {
            review: flag("review", default.review),
            checks: flag("checks", default.checks),
            comments: flag("comments", default.comments),
            conflicts: flag("conflicts", default.conflicts),
            merge: flag("merge", default.merge),
        },
        attempts: Num(as_number(&raw["attempts"], 0.0)),
        cost_usd: Num(as_number(&raw["costUsd"], 0.0)),
        stopped: word("stopped").and_then(|why| match why.as_str() {
            "attempts" => Some(PilotStop::Attempts),
            "budget" => Some(PilotStop::Budget),
            "moved" => Some(PilotStop::Moved),
            "empty" => Some(PilotStop::Empty),
            "failed" => Some(PilotStop::Failed),
            _ => None,
        }),
        problem: word("problem"),
        verdicts: json::as_json(&raw["verdicts"])
            .iter()
            .filter_map(|(id, verdict)| Some((id.clone(), serde_json::from_value(verdict.clone()).ok()?)))
            .filter(|(_, verdict): &(String, PrVerdict)| verdict_of(verdict.verdict.as_str()).is_some())
            .collect(),
        choices: strings(&raw["choices"]),
        busy: None,
        fix,
        points: raw["points"].is_array().then(|| read_points(&raw["points"])),
        heads: texts(&raw["heads"]).into_iter().filter(|head| !head.is_empty()).collect(),
        method: word("method").and_then(|method| match method.as_str() {
            "squash" => Some(MergeMethod::Squash),
            "merge" => Some(MergeMethod::Merge),
            "rebase" => Some(MergeMethod::Rebase),
            _ => None,
        }),
        told_ready: word("toldReady"),
    })
}

fn must(outcome: GitOutcome) -> Result<(), String> {
    if outcome.ok { Ok(()) } else { Err(outcome.why.unwrap_or_else(|| words().failed.to_owned())) }
}

fn without<V: Clone>(all: &Record<V>, out: &[String]) -> Record<V> {
    all.iter().filter(|(key, _)| !out.iter().any(|gone| gone == key)).map(|(key, value)| (key.to_owned(), value.clone())).collect()
}

fn number_of(detail: &PrDetail) -> u64 {
    detail.number.0 as u64
}

/// The user's action on this pull request is over, however it ended.
struct Acting<'a>(&'a RefCell<HashSet<String>>, String);

impl Drop for Acting<'_> {
    fn drop(&mut self) {
        self.0.borrow_mut().remove(&self.1);
    }
}

pub struct Pilots {
    deps: Rc<dyn PilotDeps>,
    pilots: RefCell<BTreeMap<String, PrPilot>>,
    details: RefCell<HashMap<String, PrDetail>>,
    /// what the session had spent when its fix began
    spent_at: RefCell<HashMap<String, f64>>,
    acting: RefCell<HashSet<String>>,
    /// the head each was first seen ready to merge at
    seen_ready: RefCell<HashMap<String, String>>,
}

impl Pilots {
    pub fn new(deps: Rc<dyn PilotDeps>) -> Self {
        Self { deps, pilots: RefCell::default(), details: RefCell::default(), spent_at: RefCell::default(), acting: RefCell::default(), seen_ready: RefCell::default() }
    }

    pub fn load(&self, sessions: &HashSet<String>) {
        let Some(raw) = std::fs::read_to_string(self.deps.file()).ok().and_then(|text| json::parse(&text)) else { return };
        for (key, value) in json::as_json(&raw) {
            let session = key.split(' ').next().unwrap_or_default();
            if let Some(pilot) = read_pilot(value).filter(|_| sessions.contains(session)) {
                self.pilots.borrow_mut().insert(key.clone(), pilot);
            }
        }
        // a fix that waited for the user still holds the pushes of its session
        for session in sessions.iter().filter(|session| self.open(session)) {
            self.deps.hold(session, true);
        }
    }

    fn save(&self) {
        let text = serde_json::to_string_pretty(&*self.pilots.borrow());
        let written = text.map_err(std::io::Error::from).and_then(|text| write_whole(Path::new(&self.deps.file()), &format!("{text}\n")));
        if let Err(error) = written {
            self.deps.log(&format!("cannot keep the pull request pilots: {error}"));
        }
    }

    pub fn of(&self, session_id: &str, url: &str) -> PrPilot {
        self.pilots.borrow().get(&key_of(session_id, url)).cloned().unwrap_or_else(new_pilot)
    }

    /// The pull requests of a session that have a pilot.
    fn urls(&self, session_id: &str) -> Vec<String> {
        let prefix = format!("{session_id} ");
        self.pilots.borrow().keys().filter_map(|key| key.strip_prefix(&prefix).map(str::to_owned)).collect()
    }

    /// Whether a manual fix of this session is under way: its pushes are Snowkite's then.
    fn open(&self, session_id: &str) -> bool {
        self.urls(session_id).iter().any(|url| {
            let pilot = self.of(session_id, url);
            pilot.fix.is_some() && pilot.mode == PilotMode::Manual
        })
    }

    fn set(&self, session_id: &str, url: &str, change: impl FnOnce(&mut PrPilot)) {
        let mut next = self.of(session_id, url);
        change(&mut next);
        self.pilots.borrow_mut().insert(key_of(session_id, url), next);
        self.save();
        self.deps.hold(session_id, self.open(session_id));
        self.deps.changed(session_id, url);
    }

    pub fn forget(&self, session_id: &str) {
        for url in self.urls(session_id) {
            let key = key_of(session_id, &url);
            self.pilots.borrow_mut().remove(&key);
            self.details.borrow_mut().remove(&key);
        }
        self.save();
    }

    fn linked(&self, session_id: &str, url: &str) -> Result<PullRequestLink, String> {
        let link = self.deps.link(session_id, url).ok_or_else(|| st().forges.not_linked.to_owned())?;
        if link.forge != shared::types::Forge::Github {
            return Err(words().github_only.to_owned());
        }
        Ok(link)
    }

    /// The pull request read from GitHub now.
    pub async fn read(&self, session_id: &str, url: &str) -> Result<PrDetail, String> {
        let link = self.linked(session_id, url)?;
        let root = self.deps.place(session_id, &link).await;
        let mut detail = self.deps.github().detail(&link, root.clone()).await?;
        if let Some(root) = root
            && !matches!(detail.state, PullRequestState::Merged | PullRequestState::Closed)
        {
            detail.moved = !self.deps.holds(&root, &detail.head_sha).await;
        }
        self.details.borrow_mut().insert(key_of(session_id, url), detail.clone());
        if !detail.conflicts && !detail.computing && self.of(session_id, url).verdicts.get(CONFLICT).is_some() {
            let gone = [CONFLICT.to_owned()];
            self.set(session_id, url, |pilot| (pilot.verdicts, pilot.choices) = (without(&pilot.verdicts, &gone), without(&pilot.choices, &gone)));
        }
        Ok(detail)
    }

    pub fn known(&self, session_id: &str, url: &str) -> Option<PrDetail> {
        self.details.borrow().get(&key_of(session_id, url)).cloned()
    }

    async fn known_or_read(&self, session_id: &str, url: &str) -> Result<PrDetail, String> {
        match self.known(session_id, url) {
            Some(detail) => Ok(detail),
            None => self.read(session_id, url).await,
        }
    }

    /// What the user did in the panel; why it could not be.
    pub async fn act(&self, session_id: &str, url: &str, action: PrAction) -> Result<(), String> {
        let key = key_of(session_id, url);
        match action {
            PrAction::Mode { mode } => {
                let detail = self.known_or_read(session_id, url).await?;
                let auto = mode == PilotMode::Auto;
                if auto && detail.root.is_none() {
                    return Err((words().not_here)(&detail.head));
                }
                self.set(session_id, url, |pilot| {
                    (pilot.mode, pilot.attempts, pilot.cost_usd, pilot.heads, pilot.stopped, pilot.problem) = (mode, Num(0.0), Num(0.0), vec![detail.head_sha.clone()], None, None);
                });
                return if auto { self.drive(session_id, url).await } else { Ok(()) };
            }
            PrAction::Option { option, on } => {
                self.set(session_id, url, |pilot| {
                    let options = &mut pilot.options;
                    let chosen = match option {
                        PilotOption::Review => &mut options.review,
                        PilotOption::Checks => &mut options.checks,
                        PilotOption::Comments => &mut options.comments,
                        PilotOption::Conflicts => &mut options.conflicts,
                        _ => &mut options.merge,
                    };
                    *chosen = on;
                });
                return Ok(());
            }
            PrAction::Method { method } => {
                self.set(session_id, url, |pilot| pilot.method = Some(method));
                return Ok(());
            }
            _ => {}
        }
        if !self.acting.borrow_mut().insert(key.clone()) {
            return Err(words().already_acting.to_owned());
        }
        let acting = Acting(&self.acting, key);
        let detail = self.read(session_id, url).await?;
        let link = self.linked(session_id, url)?;
        let github = self.deps.github();
        match action {
            PrAction::Triage => self.triage(session_id, &detail)?,
            PrAction::Review => self.review_other(session_id, &detail)?,
            PrAction::Fix { items } => self.fix(session_id, &detail, &items, false).await?,
            PrAction::Choose { item, choice } => {
                self.set(session_id, url, |pilot| pilot.choices.insert(item.clone(), choice));
                let pilot = self.of(session_id, url);
                if pilot.mode == PilotMode::Auto && pilot.fix.is_none() && !self.deps.busy(session_id) {
                    self.fix(session_id, &detail, &[item], true).await?;
                }
            }
            PrAction::CancelFix => self.cancel_fix(session_id, &detail).await?,
            PrAction::Push { replies } => self.push(session_id, &detail, replies).await?,
            PrAction::Reply { thread, text, resolve } => {
                let thread = detail.threads.iter().find(|each| each.id == thread).ok_or_else(|| words().thread_gone.to_owned())?;
                github.reply(&link, thread, &text, resolve).await?;
            }
            PrAction::Rerun { check } => {
                let check = detail.checks.iter().find(|each| each.name == check).ok_or_else(|| words().cannot_rerun.to_owned())?;
                github.rerun(&link, check).await?;
            }
            PrAction::Merge { method, head_sha, title, body } => github.merge(&link, &method, &head_sha, title.as_deref(), body.as_deref()).await?,
            PrAction::Reopen => github.reopen(&link).await?,
            PrAction::Ready => github.ready(&link).await?,
            PrAction::AskReview { login } => github.ask_review(&link, &login).await?,
            PrAction::SubmitReview { event, body, points, head_sha } => {
                github.review(&link, &event, &body, &points, &head_sha).await?;
                self.set(session_id, url, |pilot| pilot.points = None);
            }
            PrAction::Mode { .. } | PrAction::Option { .. } | PrAction::Method { .. } => {}
        }
        drop(acting);
        self.deps.refresh(session_id, url);
        Ok(())
    }

    fn ask(&self, session_id: &str, prompt: &str, shown: &str) -> Result<(), String> {
        if self.deps.busy(session_id) {
            return Err(words().session_busy.to_owned());
        }
        self.deps.ask(session_id, prompt, shown)
    }

    fn thread_text<'a>(points: impl IntoIterator<Item = &'a Point>) -> String {
        let threads = points.into_iter().filter_map(|point| point.thread.as_ref()).take(THREADS);
        let told = threads.map(|thread| {
            let comments: Vec<String> = thread.comments.iter().map(|comment| format!("{}: {}", comment.author, text::slice(&comment.body, 0, Some(COMMENT)))).collect();
            (words().thread)(&thread.id, &thread.path, thread.line.map(|line| line.0 as u64), &comments)
        });
        told.collect::<Vec<_>>().join("\n\n")
    }

    fn triage(&self, session_id: &str, detail: &PrDetail) -> Result<(), String> {
        let waiting = board_of(detail, &self.of(session_id, &detail.url)).unsorted;
        if waiting.is_empty() {
            return Ok(());
        }
        let tag = data_tag();
        let number = number_of(detail);
        let prompt = (words().triage)(number, &detail.repo, &detail.url, &tag, &data_block(&tag, &Self::thread_text(&waiting)));
        self.ask(session_id, &prompt, &(words().triage_shown)(number, waiting.len()))?;
        self.set(session_id, &detail.url, |pilot| (pilot.busy, pilot.problem) = (Some(PilotBusy::Triage), None));
        Ok(())
    }

    fn review_other(&self, session_id: &str, detail: &PrDetail) -> Result<(), String> {
        let number = number_of(detail);
        self.ask(session_id, &(words().review_other)(number, &detail.repo, &detail.url), &(words().review_shown)(number, &detail.author))?;
        self.set(session_id, &detail.url, |pilot| (pilot.busy, pilot.points, pilot.problem) = (Some(PilotBusy::Review), None, None));
        Ok(())
    }

    /// Has the session fix these points and commit, without pushing.
    async fn fix(&self, session_id: &str, detail: &PrDetail, asked: &[String], auto: bool) -> Result<(), String> {
        let url = &detail.url;
        let (pilot, link) = (self.of(session_id, url), self.linked(session_id, url)?);
        if pilot.fix.is_some() {
            return Err(words().fix_open.to_owned());
        }
        let Some(root) = &detail.root else { return Err((words().not_here)(&detail.head)) };
        let board = board_of(detail, &pilot);
        let all = fixable(&board).chain(&board.elsewhere).chain(&board.ask).chain(&board.leave);
        let chosen: Vec<&Point> = all.filter(|point| asked.contains(&point.id)).collect();
        if chosen.is_empty() {
            return Err(words().nothing_to_fix.to_owned());
        }
        let from = self.deps.head(root).await;
        if from.is_empty() {
            return Err(words().failed.to_owned());
        }
        let tag = data_tag();
        let checks: Vec<&PrCheck> = chosen.iter().filter_map(|point| point.check.as_ref()).collect();
        let github = self.deps.github();
        let mut logs: Vec<String> = join_all(checks.iter().take(LOGS).map(|check| async {
            let log = github.log(&link, check).await?;
            Ok::<_, String>((words().log)(&check_id(&check.name), &log))
        }))
        .await
        .into_iter()
        .collect::<Result<_, _>>()?;
        logs.extend(checks.iter().skip(LOGS).map(|check| {
            let elsewhere = check.url.as_deref().map(|url| (words().log_elsewhere)(url)).unwrap_or_default();
            (words().log)(&check_id(&check.name), &elsewhere)
        }));
        let threads: Vec<&Point> = chosen.iter().copied().filter(|point| point.thread.is_some()).collect();
        let decided: Vec<String> = chosen.iter().filter_map(|point| Some((words().decided)(&point.id, point.choice.as_deref()?))).collect();
        let mut parts = Vec::new();
        if chosen.iter().any(|point| point.conflict) {
            parts.push((words().fix_conflict)(&detail.base, &repo::remotes_of(root, "").await.base));
        }
        if !checks.is_empty() {
            parts.push(format!("{}\n\n{}", words().fix_checks, data_block(&tag, &logs.join("\n\n"))));
        }
        if !threads.is_empty() {
            parts.push(format!("{}\n\n{}", (words().fix_threads)(auto), data_block(&tag, &Self::thread_text(threads))));
        }
        if !decided.is_empty() {
            parts.push(format!("{}\n{}", words().decisions, decided.join("\n")));
        }
        let number = number_of(detail);
        let prompt = (words().fix)(number, &detail.repo, url, &detail.head, &tag, &parts.join("\n\n"));
        self.ask(session_id, &prompt, &(words().fix_shown)(number, chosen.len(), auto))?;
        self.spent_at.borrow_mut().insert(key_of(session_id, url), self.deps.spent(session_id));
        let items = chosen.iter().map(|point| point.id.clone()).collect();
        let fix = PrFix { status: FixStatus::Working, items, from, at: Num(base::now_ms() as f64), replies: Record::default(), commits: None, files: None, auto };
        self.set(session_id, url, |pilot| {
            (pilot.fix, pilot.stopped, pilot.problem) = (Some(fix), None, None);
            if auto {
                pilot.attempts = Num(pilot.attempts.0 + 1.0);
            }
        });
        Ok(())
    }

    /// What the session says of the points, while it sorts or fixes them (the pull_request_points tool); how many it kept.
    pub fn report(&self, session_id: &str, url: &str, raw: &Value) -> Result<usize, String> {
        let detail = self.known(session_id, url).ok_or_else(|| st().forges.not_linked.to_owned())?;
        let verdicts = read_verdicts(raw, &detail);
        self.set(session_id, url, |pilot| {
            for (id, verdict) in verdicts.iter() {
                pilot.verdicts.insert(id.to_owned(), verdict.clone());
                if let (Some(fix), Some(reply)) = (pilot.fix.as_mut(), &verdict.reply)
                    && id != CONFLICT
                    && !id.starts_with("check:")
                {
                    fix.replies.insert(id.to_owned(), reply.clone());
                }
            }
        });
        Ok(verdicts.len())
    }

    /// What a review of someone's pull request points at (the review_points tool); how many it kept.
    pub fn report_review(&self, session_id: &str, url: &str, raw: &Value) -> Result<usize, String> {
        let points: Vec<ReviewPoint> = read_points(raw);
        self.linked(session_id, url)?;
        let kept = points.len();
        self.set(session_id, url, |pilot| (pilot.points, pilot.busy) = (Some(points), None));
        Ok(kept)
    }

    /// A turn of the session ended: a sort is over, a fix is there to look at (manual) or leaves (automatic).
    pub async fn turn_ended(&self, session_id: &str, how: TurnEnd) {
        for url in self.urls(session_id) {
            let pilot = self.of(session_id, &url);
            if pilot.busy.is_some() {
                self.set(session_id, &url, |pilot| pilot.busy = None);
            }
            if let Some(fix) = pilot.fix.filter(|fix| fix.status == FixStatus::Working)
                && let Err(problem) = self.fix_ended(session_id, &url, fix, how).await
            {
                self.stop(session_id, &url, PilotStop::Failed, Some(problem));
            }
        }
    }

    async fn fix_ended(&self, session_id: &str, url: &str, asked: PrFix, how: TurnEnd) -> Result<(), String> {
        let detail = self.known_or_read(session_id, url).await?;
        let pilot = self.of(session_id, url);
        let spent = self.deps.spent(session_id);
        let began = self.spent_at.borrow_mut().remove(&key_of(session_id, url)).unwrap_or(spent);
        let cost_usd = Num(pilot.cost_usd.0 + (spent - began).max(0.0));
        let (commits, left) = match &detail.root {
            Some(root) => futures_util::future::join(self.deps.commits(root, &asked.from), self.deps.leftovers(session_id, root)).await,
            None => (Vec::new(), Vec::new()),
        };
        // what the session said nothing of but was asked to do counts as done
        let mut verdicts = pilot.verdicts.clone();
        for id in &asked.items {
            if verdicts.get(id).is_none() {
                let heard = detail.threads.iter().find(|thread| thread.id == *id).map_or(0, |thread| thread.comments.len());
                verdicts.insert(id.clone(), PrVerdict { verdict: PointVerdict::Fix, title: None, reason: None, reply: None, options: None, heard: Num(heard as f64) });
            }
        }
        let asks = |id: &str| verdicts.get(id).is_some_and(|verdict| verdict.verdict == PointVerdict::Ask);
        let current = pilot.fix.unwrap_or_else(|| asked.clone());
        let replies: Record<String> = current.replies.iter().filter(|(id, _)| !asks(id)).map(|(id, reply)| (id.to_owned(), reply.clone())).collect();
        let number = number_of(&detail);
        if commits.is_empty() && left.is_empty() && replies.is_empty() {
            let waits = asked.items.iter().any(|id| asks(id));
            self.set(session_id, url, |pilot| (pilot.cost_usd, pilot.verdicts, pilot.fix) = (cost_usd, verdicts, None));
            if waits {
                self.deps.notify(session_id, &(words().told_choice)(number, &detail.repo));
            } else {
                self.stop(session_id, url, if how == TurnEnd::Done { PilotStop::Empty } else { PilotStop::Failed }, None);
            }
            return Ok(());
        }
        let ready = PrFix { status: FixStatus::Ready, commits: Some(commits), files: Some(Num(left.len() as f64)), replies: replies.clone(), auto: asked.auto, ..current };
        self.set(session_id, url, |pilot| (pilot.cost_usd, pilot.verdicts, pilot.fix) = (cost_usd, verdicts, Some(ready)));
        if !asked.auto || self.of(session_id, url).mode != PilotMode::Auto || how != TurnEnd::Done {
            self.deps.notify(session_id, &(words().told_ready)(number, &detail.repo));
            return Ok(());
        }
        let detail = self.read(session_id, url).await?;
        self.push(session_id, &detail, replies).await?;
        self.deps.refresh(session_id, url);
        Ok(())
    }

    fn stop(&self, session_id: &str, url: &str, why: PilotStop, problem: Option<String>) {
        let pilot = self.of(session_id, url);
        if pilot.stopped.as_ref() == Some(&why) && problem.is_none() {
            return;
        }
        let stops = &words().stops;
        let said = match why {
            PilotStop::Attempts => stops.attempts,
            PilotStop::Budget => stops.budget,
            PilotStop::Moved => stops.moved,
            PilotStop::Empty => stops.empty,
            _ => stops.failed,
        };
        self.set(session_id, url, |pilot| {
            pilot.stopped = Some(why);
            if problem.is_some() {
                pilot.problem = problem;
            }
            if let Some(fix) = pilot.fix.as_mut() {
                fix.status = FixStatus::Ready;
            }
        });
        if pilot.mode == PilotMode::Auto
            && let Ok(link) = self.linked(session_id, url)
        {
            self.deps.notify(session_id, &(words().told_stopped)(link.number.0 as u64, said));
        }
    }

    /// Commits what the session left, pushes, then answers and settles the threads the fix dealt with.
    async fn push(&self, session_id: &str, detail: &PrDetail, given: Record<String>) -> Result<(), String> {
        let url = &detail.url;
        let pilot = self.of(session_id, url);
        let (Some(fix), Some(root)) = (pilot.fix.clone(), &detail.root) else { return Err(words().no_fix.to_owned()) };
        if self.deps.busy(session_id) {
            return Err(words().session_busy.to_owned());
        }
        let under_way = PrFix { status: FixStatus::Pushing, replies: given.clone(), ..fix.clone() };
        self.set(session_id, url, |pilot| (pilot.fix, pilot.problem) = (Some(under_way), None));
        let link = self.linked(session_id, url)?;
        let sent = async {
            let left = self.deps.leftovers(session_id, root).await;
            if !left.is_empty() {
                let paths: Vec<String> = left.into_iter().map(|file| file.path).collect();
                must(self.deps.commit(root, &(words().fix_commit)(number_of(detail)), &paths).await)?;
            }
            if self.deps.head(root).await != detail.head_sha {
                must(self.deps.push(root, &detail.head).await)?;
            }
            Ok::<_, String>(())
        };
        if let Err(why) = sent.await {
            let back = PrFix { status: FixStatus::Ready, replies: given, ..fix };
            self.set(session_id, url, |pilot| pilot.fix = Some(back));
            return Err(why);
        }
        let head = self.deps.head(root).await;
        let mut failures: Vec<String> = Vec::new();
        for thread in &detail.threads {
            let verdict = pilot.verdicts.get(&thread.id).map(|verdict| &verdict.verdict);
            let (taken, answer) = (fix.items.contains(&thread.id), given.get(&thread.id).map_or("", String::as_str));
            if thread.resolved || verdict == Some(&PointVerdict::Ask) {
                continue;
            }
            let settles = taken && verdict != Some(&PointVerdict::Leave);
            if answer.is_empty() && !settles {
                continue;
            }
            if let Err(why) = self.deps.github().reply(&link, thread, answer, settles).await {
                failures.push(why);
            }
        }
        self.set(session_id, url, |next| {
            next.heads = pilot.heads.iter().cloned().chain([head]).collect();
            next.heads.drain(..next.heads.len().saturating_sub(KEPT));
            (next.verdicts, next.choices) = (without(&pilot.verdicts, &[CONFLICT.to_owned()]), without(&pilot.choices, &fix.items));
            (next.fix, next.stopped) = (None, None);
            next.problem = failures.first().map(|why| (words().not_answered)(failures.len(), why));
        });
        Ok(())
    }

    async fn cancel_fix(&self, session_id: &str, detail: &PrDetail) -> Result<(), String> {
        let (Some(fix), Some(root)) = (self.of(session_id, &detail.url).fix, &detail.root) else { return Err(words().no_fix.to_owned()) };
        if self.deps.busy(session_id) {
            return Err(words().session_busy.to_owned());
        }
        if self.deps.head(root).await != fix.from {
            must(self.deps.drop_to(root, &fix.from).await)?;
        }
        self.set(session_id, &detail.url, |pilot| pilot.fix = None);
        Ok(())
    }

    /// The automatic mode, after a read: takes on what waits, merges if allowed, or stops and says so.
    pub async fn drive(&self, session_id: &str, url: &str) -> Result<(), String> {
        let key = key_of(session_id, url);
        if self.of(session_id, url).mode != PilotMode::Auto || self.acting.borrow().contains(&key) {
            return Ok(());
        }
        let detail = self.read(session_id, url).await?;
        self.deps.changed(session_id, url);
        let pilot = self.of(session_id, url);
        let ended = matches!(detail.state, PullRequestState::Merged | PullRequestState::Closed);
        if pilot.stopped.is_some() || pilot.fix.is_some() || pilot.busy.is_some() || self.deps.busy(session_id) || ended {
            return Ok(());
        }
        if detail.root.is_none() {
            self.stop(session_id, url, PilotStop::Failed, Some((words().not_here)(&detail.head)));
            return Ok(());
        }
        if !pilot.heads.contains(&detail.head_sha) && detail.moved {
            self.stop(session_id, url, PilotStop::Moved, None);
            return Ok(());
        }
        let board = board_of(&detail, &pilot);
        let items = auto_items(&board, &pilot.options, &detail.checks);
        if !items.is_empty() {
            if pilot.attempts.0 >= PILOT_ATTEMPTS {
                self.stop(session_id, url, PilotStop::Attempts, None);
            } else if pilot.cost_usd.0 >= PILOT_BUDGET_USD {
                self.stop(session_id, url, PilotStop::Budget, None);
            } else {
                self.fix(session_id, &detail, &items, true).await?;
            }
            return Ok(());
        }
        if stage_of(&detail, &pilot, &board) != Stage::Mergeable {
            return Ok(());
        }
        let number = number_of(&detail);
        if !pilot.options.merge {
            // just pushed, its checks may not be there yet: told at the next look
            let told = pilot.told_ready.as_ref() == Some(&detail.head_sha);
            if told || self.seen_ready.borrow().get(&key) != Some(&detail.head_sha) {
                self.seen_ready.borrow_mut().insert(key, detail.head_sha);
                return Ok(());
            }
            self.set(session_id, url, |pilot| pilot.told_ready = Some(detail.head_sha.clone()));
            self.deps.notify(session_id, &(words().told_mergeable)(number, &detail.repo));
            return Ok(());
        }
        let preferred = self.deps.method();
        let chosen = [pilot.method, preferred].into_iter().flatten().find(|method| detail.methods.contains(method));
        if let Some(method) = chosen.or_else(|| detail.methods.first().cloned())
            && detail.can_write
            && checks_state(&detail.checks) == shared::types::ChecksState::Success
        {
            let link = self.linked(session_id, url)?;
            self.deps.github().merge(&link, &method, &detail.head_sha, None, None).await?;
            self.deps.notify(session_id, &(words().told_merged)(number, &detail.repo));
            self.deps.refresh(session_id, url);
        }
        Ok(())
    }
}

impl PullRequestPilots for Pilots {
    fn is_auto(&self, session_id: &str, url: &str) -> bool {
        self.pilots.borrow().get(&key_of(session_id, url)).is_some_and(|pilot| pilot.mode == PilotMode::Auto)
    }

    fn held(&self, session_id: &str, url: &str) -> bool {
        let pilot = self.of(session_id, url);
        pilot.fix.is_some() || pilot.stopped.is_some()
    }

    fn engage<'a>(&'a self, session_id: &'a str, url: &'a str, options: PilotOptions) -> LocalBoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.set(session_id, url, |pilot| pilot.options = options);
            self.act(session_id, url, PrAction::Mode { mode: PilotMode::Auto }).await
        })
    }

    fn halt(&self, session_id: &str, url: &str, problem: &str) {
        self.stop(session_id, url, PilotStop::Failed, Some(problem.to_owned()));
    }
}
