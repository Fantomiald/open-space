//! Who owns which tab of the shared browser, the sites each owner's tabs went to, and the sites whose logins are kept. An
//! owner is a browser's id.

use std::cell::RefCell;
use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::path::Path;

use ring::rand::{SecureRandom as _, SystemRandom};
use shared::accounts::browser::session_of_browser;
use url::Url;

use crate::base::json::{self, Json, Value};

/// The file, in the shared profile, of the sites visited and not cleared yet: Snowkite stopping or the Chrome idling out
/// loses none.
pub const SITES_FILE: &str = "open-space-sites.json";
/// The sites whose logins the shared browser keeps, with their subdomains: what an owner leaves on any other is cleared.
/// Google's always, whatever the user's list adds: a Google sign-in spans all of them.
pub const KEPT_SITES: [&str; 2] = ["google.com", "youtube.com"];

pub fn host_of(url: &str) -> String {
    Url::parse(url).ok().and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_default()
}

/// A web page's origin (its storage is the origin's, port included), none for another scheme.
pub(super) fn origin_of(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.origin().ascii_serialization())
}

/// The local Googles (google.fr, google.co.uk…): a Google sign-in sets its cookies there and on YouTube too.
fn local_google(name: &str) -> bool {
    let mut labels = name.rsplit('.');
    let country = labels.next().unwrap_or_default();
    let before = labels.next().unwrap_or_default();
    country.len() == 2 && country.bytes().all(|letter| letter.is_ascii_lowercase()) && (before == "google" || (matches!(before, "co" | "com") && labels.next() == Some("google")))
}

/// Whether `host` is `site` or under it, `site` being a domain (a cookie's leading dot aside).
fn under(host: &str, site: &str) -> bool {
    host.strip_suffix(site).is_some_and(|left| left.is_empty() || left.ends_with('.'))
}

/// A domain as Chrome reads it (`.ｇoogle.com` is `google.com`), its leading dot aside.
fn bare(domain: &str) -> String {
    let read = url::Host::parse(domain).map_or_else(|_| domain.to_lowercase(), |host| host.to_string());
    read.strip_prefix('.').map(str::to_owned).unwrap_or(read)
}

/// Whether `host` (or a cookie's domain) is one of the kept sites, or of the user's `added`, or under one.
pub fn is_kept(host: &str, added: &[String]) -> bool {
    let name = bare(host);
    local_google(&name) || KEPT_SITES.into_iter().chain(added.iter().map(String::as_str)).any(|site| under(&name, &bare(site)))
}

/// The cookies to delete: those sent to one of the `sites` (origins), or with no `sites` every one, the kept sites' (and
/// the user's `kept`) aside.
pub fn cookies_to_clear<'a>(cookies: &'a [Value], sites: Option<&[String]>, kept: &[String]) -> Vec<&'a Value> {
    let hosts: Option<Vec<String>> = sites.map(|sites| sites.iter().map(|site| host_of(site)).collect());
    let goes = |cookie: &&Value| {
        let domain = cookie.get("domain").and_then(Value::as_str).unwrap_or_default();
        !is_kept(domain, kept) && hosts.as_ref().is_none_or(|hosts| hosts.iter().any(|host| under(host, &bare(domain))))
    };
    cookies.iter().filter(goes).collect()
}

/// The sites left to clear, nothing from a missing or broken file.
pub fn read_sites(file: &Path) -> Vec<String> {
    let read = std::fs::read(file).ok().and_then(|bytes| json::parse(&String::from_utf8_lossy(&bytes)));
    read.as_ref().map_or_else(Vec::new, |read| json::as_array(read).iter().filter_map(Value::as_str).map(str::to_owned).collect())
}

pub fn write_sites(file: &Path, hosts: &[String]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file)?.write_all(json::stringify(&hosts).as_bytes())
}

type Kept = Box<dyn Fn() -> Vec<String>>;

/// Lives on one thread: every method takes `&self`, none keeps a borrow.
pub struct SharedTabs {
    /// target, owner, in the order they were claimed
    owners: RefCell<Vec<(String, String)>>,
    /// nonce, owner
    expected: RefCell<Vec<(String, String)>>,
    /// owner, origin
    visited: RefCell<Vec<(String, String)>>,
    /// the user's kept sites (Preferences.keptSites), read at each use: a change in the settings holds at once
    kept_sites: Kept,
}

impl Default for SharedTabs {
    fn default() -> Self {
        Self::new(Vec::new)
    }
}

impl SharedTabs {
    pub fn new(kept_sites: impl Fn() -> Vec<String> + 'static) -> Self {
        Self { owners: RefCell::default(), expected: RefCell::default(), visited: RefCell::default(), kept_sites: Box::new(kept_sites) }
    }

    /// The user's sites, on top of Google's.
    pub fn kept_sites(&self) -> Vec<String> {
        (self.kept_sites)()
    }

    /// Whether a host (or a cookie's domain) is kept: Google's, or one of the user's sites.
    pub fn kept(&self, host: &str) -> bool {
        is_kept(host, &self.kept_sites())
    }

    /// The address to create a tab of `owner` with: the tab is known to be its own when Chrome reports it.
    pub fn expect(&self, owner: &str) -> String {
        let mut bytes = [0; 8];
        SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
        let nonce = format!("{:016x}", u64::from_be_bytes(bytes));
        let url = format!("about:blank#os-{nonce}");
        self.expected.borrow_mut().push((nonce, owner.to_owned()));
        url
    }

    /// The owner of a target (Chrome's `targetInfo`), found once by its address or its opener and kept: none for a target
    /// nobody created.
    pub fn claim(&self, info: &Json) -> Option<String> {
        if info.get("type").is_some_and(|kind| kind.as_str() != Some("page")) {
            return None;
        }
        let text = |name: &str| info.get(name).and_then(Value::as_str).unwrap_or_default();
        let target = text("targetId");
        if let Some(known) = self.owner_of(target) {
            return Some(known);
        }
        let nonce = text("url").rsplit_once("#os-").map(|(_, nonce)| nonce);
        let by_address = nonce.and_then(|nonce| {
            let mut expected = self.expected.borrow_mut();
            let at = expected.iter().position(|(own, _)| own == nonce)?;
            Some(expected.remove(at).1)
        });
        let owner = by_address.or_else(|| self.owner_of(text("openerId")))?;
        self.owners.borrow_mut().push((target.to_owned(), owner.clone()));
        Some(owner)
    }

    pub fn owner_of(&self, target: &str) -> Option<String> {
        self.owners.borrow().iter().find(|(own, _)| own == target).map(|(_, owner)| owner.clone())
    }

    /// A page an owner's tab went to: its site is cleared when the owner goes. Its origin, unless kept or not on the web.
    pub fn visit(&self, target: &str, url: &str) -> Option<String> {
        self.visit_as(&self.owner_of(target)?, url)
    }

    /// A site an owner reached without a tab of its own (`os-secret cookie`): cleared when it goes, like its visits.
    pub fn visit_as(&self, owner: &str, url: &str) -> Option<String> {
        let origin = origin_of(url).filter(|origin| !self.kept(&host_of(origin)))?;
        if !self.went(owner, &origin) {
            self.visited.borrow_mut().push((owner.to_owned(), origin.clone()));
        }
        Some(origin)
    }

    fn went(&self, owner: &str, origin: &str) -> bool {
        self.visited.borrow().iter().any(|(own, site)| own == owner && site == origin)
    }

    /// Whether an owner's tabs went to this origin, a kept site never counting: the only storage it may name.
    pub fn visited_by(&self, owner: &str, origin: &str) -> bool {
        !self.kept(&host_of(origin)) && self.went(owner, origin)
    }

    pub fn forget(&self, target: &str) {
        self.owners.borrow_mut().retain(|(own, _)| own != target);
    }

    /// The tabs of every owner of a session: its own lane and its testers'.
    pub fn tabs_of_session(&self, session_id: &str) -> Vec<String> {
        self.owners.borrow().iter().filter(|(_, owner)| session_of_browser(owner) == session_id).map(|(tab, _)| tab.clone()).collect()
    }

    /// The owner is gone: its tabs to close and the sites (origins) to clear, the kept ones aside, forgotten here.
    pub fn release(&self, owner: &str) -> (Vec<String>, Vec<String>) {
        let taken = |from: &RefCell<Vec<(String, String)>>| {
            let all = from.take();
            let (gone, left): (Vec<_>, Vec<_>) = all.into_iter().partition(|(_, own)| own == owner);
            from.replace(left);
            gone.into_iter().map(|(first, _)| first).collect::<Vec<_>>()
        };
        let tabs = taken(&self.owners);
        taken(&self.expected);
        let mut origins = Vec::new();
        self.visited.borrow_mut().retain(|(own, origin)| {
            if own == owner {
                origins.push(origin.clone());
            }
            own != owner
        });
        (tabs, origins)
    }
}
