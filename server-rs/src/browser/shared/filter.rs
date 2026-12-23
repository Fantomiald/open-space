//! The shared browser as one owner's Playwright sees it: the CDP traffic between them, with every target of another owner
//! left out. Chrome attaches every client to every tab (Target.setAutoAttach), so the tabs of others are let go of here,
//! resumed first when they wait for the debugger (they would stay paused for everyone otherwise). The Target and Browser
//! domains reach the whole browser from any session, a tab's own included, so their rules hold on every session.

use std::collections::HashSet;
use std::rc::Rc;

use serde_json::json;

use super::SharedTabs;
use super::tabs::{host_of, origin_of};
use crate::base::json::{self, Json, Value, as_json};
use crate::browser::session::{CdpFilter, Forward, FromClient, FromUpstream};

/// The ids of the filter's own calls to Chrome (letting go of a hidden target), far above Playwright's.
const OWN_CALLS: u64 = 1_000_000_000;
/// Refused on any session: what reads or clears the cookies of every site, or a kept one's (copying the login out would
/// sign the user out, clearing it would too), what makes the shared Chrome crash for everybody, and what Chrome holds once
/// for every owner: the permissions of its one profile, and contexts (one of its own has none of the logins, and would be
/// another owner's to dispose of).
const BLOCKED: [&str; 16] = [
    "Storage.getCookies",
    "Storage.clearCookies",
    "Network.getAllCookies",
    "Network.getCookies",
    "Network.clearBrowserCookies",
    "Storage.clearDataForOrigin",
    "Storage.clearDataForStorageKey",
    "Browser.crash",
    "Browser.crashGpuProcess",
    "Page.crash",
    "Browser.grantPermissions",
    "Browser.resetPermissions",
    "Browser.setPermission",
    "Target.createBrowserContext",
    "Target.disposeBrowserContext",
    "Target.sendMessageToTarget",
];
/// Answered here without reaching Chrome: closing the browser of everybody, and the one download folder that each owner's
/// Playwright sets to its own when it connects (the last one would get every download). Downloads stay refused.
const ANSWERED: [&str; 3] = ["Browser.close", "Browser.setDownloadBehavior", "Page.setDownloadBehavior"];
/// The domains a connection may use on the browser itself (the root, or a session attached to it), whose rules are here
/// (Storage's by origin). Any other reaches every tab from there: Fetch would read and rewrite what every owner's pages ask
/// and get, the user's accounts included.
const BROWSER_DOMAINS: [&str; 3] = ["Target.", "Browser.", "Storage."];
/// The cookie writes, refused when they touch a kept site.
const COOKIE_WRITES: [&str; 4] = ["Network.deleteCookies", "Network.setCookie", "Network.setCookies", "Storage.setCookies"];
/// The domains of a site's storage (local storage, IndexedDB, Cache Storage, its quota and buckets): held to the origins
/// the owner visited.
const STORAGE_DOMAINS: [&str; 4] = ["DOMStorage.", "IndexedDB.", "CacheStorage.", "Storage."];
/// The storage calls that name no site and reach none (turning events on, a cookie write held by `touches_kept`, a frame's
/// key): every other one must name only sites visited.
const SITELESS_STORAGE: [&str; 6] = ["DOMStorage.enable", "DOMStorage.disable", "IndexedDB.enable", "IndexedDB.disable", "Storage.setCookies", "Storage.getStorageKey"];
/// The calls that attach to a target: only in flat mode, where every message names its session and goes through here.
const ATTACHING: [&str; 4] = ["Target.attachToTarget", "Target.setAutoAttach", "Target.autoAttachRelated", "Target.attachToBrowserTarget"];
/// The calls aimed at one target, refused for a target of another owner.
const AIMED: [&str; 6] =
    ["Target.attachToTarget", "Target.closeTarget", "Target.activateTarget", "Target.getTargetInfo", "Target.detachFromTarget", "Target.exposeDevToolsProtocol"];

/// Headers without their cookies: an object of names, a list of `{name, value}`, or their raw text.
fn cookies_out(holder: &mut Json) {
    let cookie = |name: &str| name.eq_ignore_ascii_case("cookie") || name.eq_ignore_ascii_case("set-cookie");
    for key in ["headers", "requestHeaders", "responseHeaders"] {
        match holder.get_mut(key) {
            Some(Value::Array(headers)) => headers.retain(|header| !cookie(header["name"].as_str().unwrap_or_default())),
            Some(Value::Object(headers)) => {
                let kept = std::mem::take(headers).into_iter().filter(|(name, _)| !cookie(name)).collect();
                *headers = kept;
            }
            _ => {}
        }
    }
    for key in ["headersText", "requestHeadersText"] {
        if let Some(Value::String(text)) = holder.get_mut(key) {
            let mut cut = false;
            let kept = text.split_inclusive(['\r', '\n', '\u{2028}', '\u{2029}']).filter(|line| {
                // the second half of a cookie line's end
                if std::mem::take(&mut cut) && *line == "\n" {
                    return false;
                }
                let gone = line.split_once(':').is_some_and(|(name, _)| cookie(name));
                cut = gone && line.ends_with('\r');
                !gone
            });
            *text = kept.collect();
        }
    }
    for key in ["associatedCookies", "blockedCookies", "exemptedCookies"] {
        if let Some(cookies) = holder.get_mut(key) {
            *cookies = json!([]);
        }
    }
}

/// A Network or Fetch event without the cookies its requests and responses carry (the ExtraInfo events hold the HttpOnly
/// ones): the cookies are refused to read on every site (BLOCKED), through these events too. None for another message.
pub fn without_cookies(message: &Json) -> Option<Json> {
    let method = message.get("method").and_then(Value::as_str)?;
    if !method.starts_with("Network.") && !method.starts_with("Fetch.") {
        return None;
    }
    let mut params = message.get("params")?.as_object()?.clone();
    cookies_out(&mut params);
    for key in ["request", "response", "redirectResponse"] {
        if let Some(Value::Object(holder)) = params.get_mut(key) {
            cookies_out(holder);
        }
    }
    let mut out = message.clone();
    out.insert("params".to_owned(), params.into());
    Some(out)
}

fn text<'a>(holder: &'a Json, name: &str) -> &'a str {
    holder.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn object<'a>(holder: &'a Json, name: &str) -> &'a Json {
    as_json(holder.get(name).unwrap_or(&Value::Null))
}

/// `message`, on the session it is about (Playwright would take an answer of the filter for another one's otherwise).
fn on_session(mut message: Value, session: Option<&str>) -> Json {
    if let Some(session) = session {
        message["sessionId"] = session.into();
    }
    as_json(&message).clone()
}

fn reply(answer: Value, session: Option<&str>) -> FromClient {
    FromClient { client: Some(on_session(answer, session)), ..FromClient::default() }
}

/// The origins a storage call names: an origin, a storage key, a storage id or bucket, a cache's id (its storage key, then
/// `|` and the cache's name). One that is no web origin stays as given, and is never one visited.
fn storage_origins(params: &Json) -> Vec<String> {
    let storage = object(params, "storageId");
    let cache = text(params, "cacheId");
    let named = ["securityOrigin", "origin", "storageKey", "ownerOrigin", "issuerOrigin", "topLevelSite"]
        .map(|name| params.get(name))
        .into_iter()
        .chain([storage.get("securityOrigin"), storage.get("storageKey"), object(params, "storageBucket").get("storageKey"), object(params, "bucket").get("storageKey")])
        .flatten()
        .filter_map(Value::as_str)
        .chain((!cache.is_empty()).then(|| cache.split('|').next().unwrap_or_default()));
    named.map(|named| origin_of(named).unwrap_or_else(|| named.to_owned())).collect()
}

/// One owner's connection to the shared Chrome.
pub struct SharedCdpFilter {
    owner: String,
    tabs: Rc<SharedTabs>,
    /// the sessions of this owner's targets (its tabs, their frames and workers), the only ones it may send to
    held: HashSet<String>,
    /// the sessions of others' targets that Chrome attached this connection to, until they are let go of
    hidden: HashSet<String>,
    /// sessions on the browser itself (Target.attachToBrowserTarget, behind Playwright's newCDPSession)
    browser_sessions: HashSet<String>,
    /// the targets this owner was shown, so that it hears when they go even once they are forgotten
    shown: HashSet<String>,
    /// the ids, as written, of the calls whose answer names a new session
    attaching: HashSet<String>,
    opening: HashSet<String>,
    next: u64,
}

impl SharedCdpFilter {
    pub fn new(owner: &str, tabs: Rc<SharedTabs>) -> Self {
        Self {
            owner: owner.to_owned(),
            tabs,
            held: HashSet::new(),
            hidden: HashSet::new(),
            browser_sessions: HashSet::new(),
            shown: HashSet::new(),
            attaching: HashSet::new(),
            opening: HashSet::new(),
            next: OWN_CALLS,
        }
    }

    fn knows(&self, session: &str) -> bool {
        self.held.contains(session) || self.browser_sessions.contains(session)
    }

    /// Whether a cookie write sets or deletes a cookie of a kept site.
    fn touches_kept(&self, method: &str, params: &Json) -> bool {
        let kept = |cookie: &Json| {
            let host = Some(text(cookie, "domain")).filter(|domain| !domain.is_empty()).map_or_else(|| host_of(text(cookie, "url")), str::to_owned);
            !host.is_empty() && self.tabs.kept(&host)
        };
        COOKIE_WRITES.contains(&method)
            && if method == "Network.setCookies" || method == "Storage.setCookies" {
                json::as_array(params.get("cookies").unwrap_or(&Value::Null)).iter().any(|cookie| kept(as_json(cookie)))
            } else {
                kept(params)
            }
    }

    /// Whether a storage call names only sites this owner's tabs visited, or is one that names none.
    fn storage_allowed(&self, method: &str, params: &Json) -> bool {
        let origins = storage_origins(params);
        if origins.is_empty() {
            return SITELESS_STORAGE.contains(&method);
        }
        origins.iter().all(|origin| self.tabs.visited_by(&self.owner, origin))
    }

    fn mine(&mut self, info: &Json) -> bool {
        let mine = self.tabs.claim(info).as_ref() == Some(&self.owner);
        if mine {
            self.shown.insert(text(info, "targetId").to_owned());
        }
        mine
    }

    /// A target Chrome attached this connection to, on `session` (none: the root): kept if it is the owner's, let go of
    /// there otherwise.
    fn attached(&mut self, params: &Json, session: Option<&str>) -> FromUpstream {
        let child = text(params, "sessionId").to_owned();
        let info = object(params, "targetInfo");
        let passed = FromUpstream { client: Some(Forward::AsIs), upstream: Vec::new() };
        // the browser itself is only ever attached to on this connection's request (Target.attachToBrowserTarget)
        if text(info, "type") == "browser" {
            self.browser_sessions.insert(child);
            return passed;
        }
        if self.mine(info) {
            self.held.insert(child);
            return passed;
        }
        let mut release = Vec::new();
        if params.get("waitingForDebugger") == Some(&Value::Bool(true)) {
            self.next += 1;
            release.push(on_session(json!({ "id": self.next, "method": "Runtime.runIfWaitingForDebugger", "params": {} }), Some(&child)));
        }
        self.next += 1;
        release.push(on_session(json!({ "id": self.next, "method": "Target.detachFromTarget", "params": { "sessionId": child } }), session));
        self.hidden.insert(child);
        FromUpstream { client: None, upstream: release }
    }

    fn answer(&mut self, message: &Json) -> FromUpstream {
        if message.get("id").and_then(Value::as_u64).is_some_and(|id| id > OWN_CALLS) {
            return FromUpstream::default();
        }
        let id = json::stringify(&message.get("id"));
        let result = object(message, "result");
        let (attaching, opening) = (self.attaching.remove(&id), self.opening.remove(&id));
        if let Some(session) = result.get("sessionId").and_then(Value::as_str) {
            if attaching {
                self.held.insert(session.to_owned());
            }
            if opening {
                self.browser_sessions.insert(session.to_owned());
            }
        }
        // any list of targets, whatever call its id was: the owner's own only
        let Some(infos) = result.get("targetInfos") else {
            return FromUpstream { client: Some(Forward::AsIs), upstream: Vec::new() };
        };
        let infos: Vec<Value> = json::as_array(infos).iter().filter(|info| self.mine(as_json(info))).cloned().collect();
        let mut result = result.clone();
        result.insert("targetInfos".to_owned(), infos.into());
        let mut out = message.clone();
        out.insert("result".to_owned(), result.into());
        FromUpstream { client: Some(Forward::Instead(out)), upstream: Vec::new() }
    }
}

impl CdpFilter for SharedCdpFilter {
    /// A message of Playwright: passed on to Chrome, or answered here when it reaches beyond the owner.
    fn on_client(&mut self, message: &Json) -> FromClient {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let params = object(message, "params");
        let session = message.get("sessionId").and_then(Value::as_str);
        let refusal = |why: String| reply(json!({ "id": id, "error": { "code": -32000, "message": why } }), session);
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return refusal("Not a command".to_owned());
        };
        let on_the_browser = session.is_none_or(|session| self.browser_sessions.contains(session));
        // a trace is of the whole browser, from a tab's session too
        let reaches_all = method.starts_with("Tracing.") || (on_the_browser && !BROWSER_DOMAINS.iter().any(|domain| method.starts_with(domain)));
        if BLOCKED.contains(&method) || reaches_all || self.touches_kept(method, params) {
            return refusal(format!("{method} is not allowed in the shared browser"));
        }
        if STORAGE_DOMAINS.iter().any(|domain| method.starts_with(domain)) && !self.storage_allowed(method, params) {
            return refusal(format!("{method} reaches only the sites this browser's own tabs visited"));
        }
        if ATTACHING.contains(&method) && params.get("flatten") == Some(&Value::Bool(false)) {
            return refusal("Only flat sessions in the shared browser".to_owned());
        }
        if session.is_some_and(|session| !self.knows(session)) {
            return refusal("Session with given id not found.".to_owned());
        }
        if ANSWERED.contains(&method) {
            return FromClient { close: method == "Browser.close", ..reply(json!({ "id": id, "result": {} }), session) };
        }
        // where a tab may go: the web (chrome:// pages can crash the whole browser, file:// reads the disk)
        let navigable = |url: &str| url.split_once(':').is_some_and(|(scheme, _)| ["http", "https", "about", "data"].iter().any(|web| scheme.eq_ignore_ascii_case(web)));
        if method == "Page.navigate" && !navigable(text(params, "url")) {
            return refusal("Only web pages open in the shared browser".to_owned());
        }
        if method == "Target.createTarget" {
            if params.get("url").is_some_and(|url| !matches!(url.as_str(), Some("" | "about:blank"))) {
                return refusal("Only about:blank opens in the shared browser".to_owned());
            }
            // in a window of its own: a background tab of a shared window gets no animation frame, so its owner could not click in it
            let mut params = params.clone();
            params.insert("url".to_owned(), self.tabs.expect(&self.owner).into());
            params.insert("newWindow".to_owned(), true.into());
            let mut command = message.clone();
            command.insert("params".to_owned(), params.into());
            return FromClient { upstream: Some(Forward::Instead(command)), ..FromClient::default() };
        }
        if AIMED.contains(&method) {
            if params.get("targetId").and_then(Value::as_str).is_some_and(|target| self.tabs.owner_of(target).as_ref() != Some(&self.owner)) {
                return refusal("No target with given id found".to_owned());
            }
            if params.get("sessionId").and_then(Value::as_str).is_some_and(|named| !self.knows(named)) {
                return refusal("Session with given id not found.".to_owned());
            }
        }
        match method {
            "Target.attachToTarget" => drop(self.attaching.insert(json::stringify(&Some(&id)))),
            "Target.attachToBrowserTarget" => drop(self.opening.insert(json::stringify(&Some(&id)))),
            _ => {}
        }
        // written again from what was checked: Chrome must not read in the text something else than what was read here
        FromClient { upstream: Some(Forward::Instead(message.clone())), ..FromClient::default() }
    }

    /// A message of Chrome: passed on to Playwright when it concerns this owner's targets.
    fn on_upstream(&mut self, message: &Json) -> FromUpstream {
        if message.contains_key("id") {
            return self.answer(message);
        }
        let method = text(message, "method");
        let params = object(message, "params");
        let session = message.get("sessionId").and_then(Value::as_str);
        if session.is_some_and(|session| !self.knows(session)) {
            return FromUpstream::default();
        }
        let passed = FromUpstream { client: Some(Forward::AsIs), upstream: Vec::new() };
        let only_if = |mine: bool| FromUpstream { client: mine.then_some(Forward::AsIs), upstream: Vec::new() };
        if !method.starts_with("Target.") {
            return without_cookies(message).map_or(passed, |out| FromUpstream { client: Some(Forward::Instead(out)), upstream: Vec::new() });
        }
        match method {
            "Target.attachedToTarget" => {
                // the frames and workers inside a tab, held with it when they come through its session; never through a
                // session on the browser itself, which reaches everybody's
                let inside = matches!(text(object(params, "targetInfo"), "type"), "iframe" | "worker");
                if inside && session.is_some_and(|session| self.held.contains(session) && !self.browser_sessions.contains(session)) {
                    self.held.insert(text(params, "sessionId").to_owned());
                    return passed;
                }
                self.attached(params, session)
            }
            "Target.detachedFromTarget" => {
                let detached = text(params, "sessionId");
                if self.browser_sessions.remove(detached) {
                    self.held.remove(detached);
                    return passed;
                }
                only_if(!self.hidden.remove(detached) && self.held.remove(detached))
            }
            "Target.receivedMessageFromTarget" => only_if(self.held.contains(text(params, "sessionId"))),
            "Target.targetCreated" | "Target.targetInfoChanged" => only_if(self.mine(object(params, "targetInfo"))),
            "Target.targetDestroyed" | "Target.targetCrashed" => only_if(self.shown.remove(text(params, "targetId"))),
            _ => passed,
        }
    }
}
