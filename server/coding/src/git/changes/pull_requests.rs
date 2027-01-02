//! The pull requests linked to the sessions. A watched one is read again every
//! minute; what changed that is worth it (its checks finished, a review came, it was merged or closed) is written to its
//! session, as a message the user would type, and what the user must know (merged, changes requested, checks failed) is
//! told to the bots that follow the session.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use serde_json::json;
use shared::types::{ChecksState, Forge, Num, PullRequestLink, PullRequestState, ReviewState};

use super::forges::{ForgeTarget, Forges, Locate, PRODUCTION, PullRequestRead, is_repository, parse_pull_request_url};
use crate::base::json::{Value, as_array, as_number, as_string};
use crate::base::{self, text};
use crate::i18n::st;

#[cfg(test)]
#[path = "pull_requests_tests.rs"]
mod tests;

/// The pull requests a session keeps, the oldest dropped first.
pub const MAX_PULL_REQUESTS: usize = 20;
/// How often the watched pull requests are read again.
pub const PULL_REQUEST_POLL: Duration = Duration::from_secs(60);
/// The longest a pull request whose reads fail waits before the next try.
const MAX_BACKOFF_MS: f64 = 30.0 * 60_000.0;
/// A pull request nobody watches is read this often, for the user's notifications alone.
const FOLLOW_EVERY_MS: f64 = 3.0 * 60_000.0;
/// How often one merged elsewhere is looked for in main or master.
const SHIPPED_EVERY_MS: f64 = 5.0 * 60_000.0;

// ── what changed ──

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PullRequestNews {
    ChecksPassed,
    ChecksFailed,
    Approved,
    ChangesRequested,
    Commented,
    Conflicts,
    Merged,
    Closed,
}

impl PullRequestNews {
    fn words(self) -> &'static str {
        let news = &st().forges.news;
        match self {
            Self::ChecksPassed => news.checks_passed,
            Self::ChecksFailed => news.checks_failed,
            Self::Approved => news.approved,
            Self::ChangesRequested => news.changes_requested,
            Self::Commented => news.commented,
            Self::Conflicts => news.conflicts,
            Self::Merged => news.merged,
            Self::Closed => news.closed,
        }
    }

    /// The news that wakes the session: what it has to act on. Checks that pass, an approval or a merge only update its pull
    /// request, without a turn to pay for.
    fn wakes(self) -> bool {
        matches!(self, Self::ChecksFailed | Self::ChangesRequested)
    }

    /// The news the user is told on the chat too: what waits for them.
    fn for_the_user(self) -> bool {
        matches!(self, Self::Merged | Self::ChangesRequested | Self::ChecksFailed)
    }

    /// The news shown on the computer and the phones for a pull request nobody drives: what waits for the user, or what
    /// they waited for.
    fn on_the_desk(self) -> bool {
        matches!(self, Self::ChecksFailed | Self::ChangesRequested | Self::Commented | Self::Approved | Self::Conflicts | Self::Closed)
    }
}

/// Merged, but not known to be in main or master.
fn waits_to_ship(link: &PullRequestLink) -> bool {
    link.state == PullRequestState::Merged && link.shipped != Some(true) && link.base.as_deref().is_some_and(|base| !PRODUCTION.contains(&base))
}

fn ended(state: &PullRequestState) -> bool {
    matches!(state, PullRequestState::Merged | PullRequestState::Closed)
}

/// What is worth waking its session for between two reads: merged or closed (alone: nothing else matters then), its
/// checks finished (passed or failed, from any other state, or failed again on a new head commit), a new review state
/// (or changes asked again in a new review).
pub fn pull_request_news(before: &PullRequestLink, after: &PullRequestLink) -> Vec<PullRequestNews> {
    if ended(&after.state) {
        let news = if after.state == PullRequestState::Merged { PullRequestNews::Merged } else { PullRequestNews::Closed };
        return if after.state == before.state { Vec::new() } else { vec![news] };
    }
    let mut news = Vec::new();
    let new_head = before.head_sha.is_some() && after.head_sha.is_some() && before.head_sha != after.head_sha;
    if after.checks != before.checks || new_head {
        match after.checks {
            ChecksState::Success => news.push(PullRequestNews::ChecksPassed),
            ChecksState::Failure => news.push(PullRequestNews::ChecksFailed),
            _ => {}
        }
    }
    let asked_again = after.review == ReviewState::ChangesRequested && after.changes_at.is_some() && after.changes_at != before.changes_at;
    if after.review != before.review || asked_again {
        match after.review {
            ReviewState::Approved => news.push(PullRequestNews::Approved),
            ReviewState::ChangesRequested => news.push(PullRequestNews::ChangesRequested),
            ReviewState::Commented => news.push(PullRequestNews::Commented),
            _ => {}
        }
    }
    if after.conflicts == Some(true) && before.conflicts != Some(true) {
        news.push(PullRequestNews::Conflicts);
    }
    news
}

// ── a session's pull requests ──

/// Two addresses of the same pull request (case and the address's form aside).
fn same_pull_request(link: &PullRequestLink, url: &str) -> bool {
    match (parse_pull_request_url(&link.url), parse_pull_request_url(url)) {
        (Some(a), Some(b)) => a.host == b.host && a.repo.eq_ignore_ascii_case(&b.repo) && a.number == b.number,
        _ => link.url == url,
    }
}

/// The pull request a session's agent asks to link.
pub enum Asked {
    Url(String),
    /// its number in the `origin` of the session's folder
    Number(f64),
}

/// What the pull requests need to know of a session.
#[derive(Clone)]
pub struct Linked {
    pub id: String,
    pub name: String,
    pub cwd: String,
    pub closed: bool,
    pub pull_requests: Vec<PullRequestLink>,
}

pub trait PullRequestsDeps {
    fn sessions(&self) -> Vec<Linked>;
    /// replaces the session's pull requests (published when something else than checkedAt changed): an empty list takes
    /// them all off, a session that is gone is left alone
    fn set_links(&self, session_id: &str, links: Vec<PullRequestLink>);
    /// writes to the session as the user would (queued during a turn, wakes it from rest)
    fn wake(&self, session_id: &str, text: &str) -> Result<(), String>;
    /// tells the bots that follow the session
    fn notify(&self, session_id: &str, text: &str);
    fn log(&self, message: &str);
    fn now(&self) -> f64 {
        base::now_ms() as f64
    }
    fn follows_all(&self) -> bool {
        false
    }
    /// whether the merged ones are followed until they are in main or master
    fn follows_shipped(&self) -> bool {
        false
    }
    /// whether the pilot drives it alone (pilot.rs): it is read every minute, and the pilot acts in place of a wake
    fn driven(&self, _session_id: &str, _url: &str) -> bool {
        false
    }
    fn drive<'a>(&'a self, _session_id: &'a str, _url: &'a str) -> LocalBoxFuture<'a, Result<(), String>> {
        Box::pin(std::future::ready(Ok(())))
    }
    /// whether there is a computer or a phone to show the news of any linked pull request on; without it, only the watched
    /// ones are read
    fn shows(&self) -> bool {
        false
    }
    fn show(&self, _session_id: &str, _text: &str) {}
}

/// The link with what was just read of it: what this read does not say keeps what was known.
fn updated(before: &PullRequestLink, fresh: PullRequestRead, now: f64) -> PullRequestLink {
    let mut after = before.clone();
    after.watched = before.watched && !ended(&fresh.state);
    after.checked_at = Num(now);
    (after.number, after.title, after.state) = (Num(fresh.number), fresh.title, fresh.state);
    (after.checks, after.review) = (fresh.checks, fresh.review);
    after.base = fresh.base.or(after.base);
    after.head = fresh.head.or(after.head);
    after.head_sha = fresh.head_sha.or(after.head_sha);
    after.changes_at = fresh.changes_at.or(after.changes_at);
    after.conflicts = fresh.conflicts.or(after.conflicts);
    after
}

/// Lowers the flag when the poll ends, or is dropped before its end.
struct Polling<'a>(&'a Cell<bool>);

impl Drop for Polling<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// The pull requests linked to the sessions: linking, watching, and the reads of the watched ones.
pub struct PullRequests {
    forges: Rc<Forges>,
    deps: Rc<dyn PullRequestsDeps>,
    /// the reads that failed in a row, by address, and until when the next one waits
    failures: RefCell<HashMap<String, (i32, f64)>>,
    polling: Cell<bool>,
}

impl PullRequests {
    pub fn new(forges: Rc<Forges>, deps: Rc<dyn PullRequestsDeps>) -> Self {
        Self { forges, deps, failures: RefCell::default(), polling: Cell::new(false) }
    }

    fn session(&self, id: &str) -> Option<Linked> {
        self.deps.sessions().into_iter().find(|session| session.id == id)
    }

    fn links(&self, session_id: &str) -> Vec<PullRequestLink> {
        self.session(session_id).map(|session| session.pull_requests).unwrap_or_default()
    }

    /// Reads a pull request from its forge and links it to the session, or updates it when linked already; why not. It
    /// goes on to its end even when the one who asked leaves.
    pub async fn link(self: &Rc<Self>, session_id: &str, asked: Asked, watch: bool) -> Result<PullRequestLink, String> {
        let (this, session_id) = (self.clone(), session_id.to_owned());
        let linking = tokio::task::spawn_local(async move { this.read_and_link(&session_id, asked, watch).await });
        linking.await.unwrap_or_else(|error| Err(error.to_string()))
    }

    async fn read_and_link(&self, session_id: &str, asked: Asked, watch: bool) -> Result<PullRequestLink, String> {
        let session = self.session(session_id).ok_or_else(|| (st().triggers.mcp.no_session)(session_id))?;
        let asked = match asked {
            Asked::Url(url) => Locate::Url(url),
            Asked::Number(number) => Locate::Number { number, cwd: session.cwd.into() },
        };
        let (target, repo, number) = self.forges.locate(asked).await?;
        let fresh = self.forges.read(&target, &repo, number).await?;
        // OWNER/REPO as the forge writes it, whatever the case it was asked in
        let repo = parse_pull_request_url(&fresh.url).map_or(repo, |found| found.repo);
        let watched = watch && !ended(&fresh.state);
        let PullRequestRead { number, title, url, state, checks, review, base, head, head_sha, changes_at, conflicts } = fresh;
        let ForgeTarget { forge, host } = target;
        let mut link = PullRequestLink {
            forge,
            host,
            repo,
            number: Num(number),
            url,
            title,
            state,
            base,
            head,
            checks,
            review,
            head_sha,
            changes_at,
            watched,
            checked_at: Num(self.deps.now()),
            conflicts,
            shipped: None,
        };
        let mut links = self.links(session_id);
        match links.iter_mut().find(|each| same_pull_request(each, &link.url)) {
            Some(before) => {
                link.shipped = before.shipped;
                *before = link.clone();
            }
            None => {
                links.push(link.clone());
                links.drain(..links.len().saturating_sub(MAX_PULL_REQUESTS));
            }
        }
        self.deps.set_links(session_id, links);
        Ok(link)
    }

    /// Watches a linked pull request or stops (`unlink`: takes it off the session); None when the session has no such one.
    pub fn set_watched(&self, session_id: &str, url: &str, watched: bool, unlink: bool) -> Option<PullRequestLink> {
        let mut links = self.links(session_id);
        let at = links.iter().position(|each| same_pull_request(each, url))?;
        let mut link = links[at].clone();
        link.watched = watched && !ended(&link.state);
        if unlink {
            links.remove(at);
        } else {
            links[at] = link.clone();
        }
        self.deps.set_links(session_id, links);
        Some(link)
    }

    /// Reads each watched pull request of an open session again, one after the other, and tells its session what changed.
    pub async fn poll(&self) {
        if self.polling.replace(true) {
            return;
        }
        let _polling = Polling(&self.polling);
        let (follows_all, shows, now) = (self.deps.follows_all(), self.deps.shows(), self.deps.now());
        let due: Vec<(String, PullRequestLink)> = self
            .deps
            .sessions()
            .into_iter()
            .filter(|session| !session.closed)
            .flat_map(|session| session.pull_requests.into_iter().map(move |link| (session.id.clone(), link)))
            .filter(|(session_id, link)| {
                let wanted = link.watched || follows_all || self.deps.driven(session_id, &link.url) || (shows && now - link.checked_at.0 >= FOLLOW_EVERY_MS);
                wanted && !ended(&link.state) && self.forges.is_on(&link.forge)
            })
            .collect();
        for (session_id, link) in due {
            self.poll_one(&session_id, &link).await;
        }
        if self.deps.follows_shipped() {
            self.poll_shipped().await;
        }
    }

    /// Looks for the merged pull requests in main or master, until each is there.
    async fn poll_shipped(&self) {
        let now = self.deps.now();
        let sessions = self.deps.sessions().into_iter().filter(|session| !session.closed);
        let links = sessions.flat_map(|session| session.pull_requests.into_iter().map(move |link| (session.id.clone(), link)));
        let due: Vec<_> = links.filter(|(_, link)| waits_to_ship(link) && now - link.checked_at.0 >= SHIPPED_EVERY_MS && self.forges.is_on(&link.forge)).collect();
        for (session_id, link) in due {
            if self.waits(&link.url) {
                continue;
            }
            let target = ForgeTarget { forge: link.forge.clone(), host: link.host.clone() };
            match self.forges.shipped(&target, &link.repo, link.number.0).await {
                Ok(shipped) => {
                    self.failures.borrow_mut().remove(&link.url);
                    let mut links = self.links(&session_id);
                    if let Some(found) = links.iter_mut().find(|each| each.url == link.url) {
                        (found.shipped, found.checked_at) = (shipped.then_some(true), Num(self.deps.now()));
                        self.deps.set_links(&session_id, links);
                    }
                }
                Err(error) => self.failed(&link.url, &error),
            }
        }
    }

    /// Whether its last read failed, and the next one is for later.
    fn waits(&self, url: &str) -> bool {
        self.failures.borrow().get(url).is_some_and(|(_, until)| *until > self.deps.now())
    }

    /// The last state stays; the next tries come later and later.
    fn failed(&self, url: &str, error: &str) {
        let count = self.failures.borrow().get(url).map_or(0, |(count, _)| *count).saturating_add(1);
        let wait = (PULL_REQUEST_POLL.as_millis() as f64 * 2_f64.powi(count)).min(MAX_BACKOFF_MS);
        self.failures.borrow_mut().insert(url.to_owned(), (count, self.deps.now() + wait));
        self.deps.log(&format!("pull request {url}: cannot read it: {error}"));
    }

    async fn poll_one(&self, session_id: &str, link: &PullRequestLink) {
        if self.waits(&link.url) {
            return;
        }
        let target = ForgeTarget { forge: link.forge.clone(), host: link.host.clone() };
        let fresh = match self.forges.read(&target, &link.repo, link.number.0).await {
            Ok(fresh) => fresh,
            Err(error) => return self.failed(&link.url, &error),
        };
        self.failures.borrow_mut().remove(&link.url);
        // unwatched or unlinked while it was read
        let mut links = self.links(session_id);
        let driven = self.deps.driven(session_id, &link.url);
        let kept = driven || self.deps.follows_all() || self.deps.shows();
        let Some(at) = links.iter().position(|each| each.url == link.url).filter(|&at| links[at].watched || kept) else { return };
        let before = links[at].clone();
        let after = updated(&before, fresh, self.deps.now());
        links[at] = after.clone();
        self.deps.set_links(session_id, links);
        if !driven {
            self.tell(session_id, &before, &after);
        } else if let Err(error) = self.deps.drive(session_id, &link.url).await {
            self.deps.log(&format!("pull request {}: its pilot failed: {error}", link.url));
        }
    }

    /// Reads one linked pull request again now, after something was done to it.
    pub async fn refresh(&self, session_id: &str, url: &str) -> Result<(), String> {
        let Some(link) = self.links(session_id).into_iter().find(|each| each.url == url) else { return Ok(()) };
        let target = ForgeTarget { forge: link.forge, host: link.host };
        let fresh = self.forges.read(&target, &link.repo, link.number.0).await?;
        let mut links = self.links(session_id);
        if let Some(at) = links.iter().position(|each| each.url == url) {
            links[at] = updated(&links[at], fresh, self.deps.now());
            self.deps.set_links(session_id, links);
        }
        Ok(())
    }

    fn tell(&self, session_id: &str, before: &PullRequestLink, after: &PullRequestLink) {
        let news = pull_request_news(before, after);
        let shown: Vec<String> = news.iter().filter(|news| news.on_the_desk()).map(|news| news.words().to_owned()).collect();
        if !shown.is_empty() {
            self.deps.show(session_id, &(st().forges.shown)(after.number.0, &after.repo, &shown));
        }
        if !before.watched || news.is_empty() {
            return;
        }
        let words: Vec<String> = news.iter().map(|news| news.words().to_owned()).collect();
        let summary = (st().forges.summary)(after.number.0, &after.repo, &words, &after.url);
        if news.iter().any(|news| news.wakes())
            && let Err(error) = self.deps.wake(session_id, &(st().forges.wake)(&summary))
        {
            self.deps.log(&format!("pull request {}: cannot tell its session: {error}", after.url));
        }
        if news.iter().any(|news| news.for_the_user()) {
            let name = self.session(session_id).map(|session| session.name).unwrap_or_default();
            self.deps.notify(session_id, &(st().forges.told)(&name, &summary));
        }
    }
}

// ── sessions.json ──

/// The pull requests of a saved session, each checked; None when none is valid.
pub fn parse_pull_request_links(raw: &Value) -> Option<Vec<PullRequestLink>> {
    let mut links: Vec<PullRequestLink> = as_array(raw).iter().filter_map(parse_pull_request_link).collect();
    links.drain(..links.len().saturating_sub(MAX_PULL_REQUESTS));
    (!links.is_empty()).then_some(links)
}

fn parse_pull_request_link(item: &Value) -> Option<PullRequestLink> {
    let field = |key: &str| as_string(&item[key], "");
    let (host, repo, address) = (field("host"), field("repo"), field("url"));
    let number = as_number(&item["number"], 0.0);
    let readable = !host.is_empty() && text::len(host) <= 300 && is_repository(repo) && number.fract() == 0.0 && number >= 1.0;
    if !readable || parse_pull_request_url(address).is_none() || text::len(address) > 2000 {
        return None;
    }
    let short = |key: &str, max: i64| (!field(key).is_empty()).then(|| text::slice(field(key), 0, Some(max)));
    // the words of the states are those of the types: another is no state
    let link: PullRequestLink = serde_json::from_value(json!({
        "forge": field("forge"), "host": host, "repo": repo, "number": number, "url": address, "title": text::slice(field("title"), 0, Some(300)),
        "state": field("state"), "base": short("base", 200), "head": short("head", 200), "checks": field("checks"), "review": field("review"),
        "headSha": short("headSha", 100), "changesAt": short("changesAt", 100), "conflicts": (item["conflicts"] == true).then_some(true),
        "shipped": (item["shipped"] == true).then_some(true),
        "watched": item["watched"] == true,
        "checkedAt": as_number(&item["checkedAt"], 0.0).max(0.0),
    }))
    .ok()?;
    let known = !matches!(link.forge, Forge::Other(_))
        && !matches!(link.state, PullRequestState::Other(_))
        && !matches!(link.checks, ChecksState::Other(_))
        && !matches!(link.review, ReviewState::Other(_));
    known.then_some(link)
}
