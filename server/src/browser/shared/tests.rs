//! The tabs of each owner, the sites kept, and the shared Chrome seen through an owner's filter.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{Value, json};

use super::*;
use crate::base::json::{Json, as_json, stringify};
use crate::browser::session::{CdpFilter, Forward, FromClient};

fn object(value: Value) -> Json {
    as_json(&value).clone()
}

fn page(target: &str, url: &str) -> Json {
    object(json!({ "targetId": target, "type": "page", "url": url }))
}

/// `owner`'s tab `target`, created through it.
fn claimed(tabs: &SharedTabs, target: &str, owner: &str) {
    let url = tabs.expect(owner);
    tabs.claim(&page(target, &url));
}

fn strings(all: &[&str]) -> Vec<String> {
    all.iter().map(|each| (*each).to_owned()).collect()
}

/// gives a tab created through an owner to that owner
#[test]
fn gives_a_tab_created_through_an_owner_to_that_owner() {
    let tabs = SharedTabs::default();
    let url = tabs.expect("s1");
    let nonce = url.strip_prefix("about:blank#os-").unwrap();
    assert!(nonce.len() == 16 && nonce.bytes().all(|digit| digit.is_ascii_digit() || (b'a'..=b'f').contains(&digit)), "{url}");
    assert_eq!(tabs.claim(&page("t1", &url)).as_deref(), Some("s1"));
    assert_eq!(tabs.owner_of("t1").as_deref(), Some("s1"));
}

/// gives a popup to the owner of its opener
#[test]
fn gives_a_popup_to_the_owner_of_its_opener() {
    let tabs = SharedTabs::default();
    claimed(&tabs, "t1", "s1.2");
    let popup = object(json!({ "targetId": "t2", "type": "page", "url": "", "openerId": "t1" }));
    assert_eq!(tabs.claim(&popup).as_deref(), Some("s1.2"));
}

/// owns nothing else
#[test]
fn owns_nothing_else() {
    let tabs = SharedTabs::default();
    let url = tabs.expect("s1");
    assert_eq!(tabs.claim(&page("t3", "about:blank")), None);
    assert_eq!(tabs.claim(&object(json!({ "targetId": "w", "type": "service_worker", "url": "https://x" }))), None);
    assert_eq!(tabs.claim(&object(json!({ "targetId": "w", "type": "worker", "url": url }))), None);
    assert_eq!(tabs.owner_of("t3"), None);
}

/// lists a session’s tabs, testers included
#[test]
fn lists_a_sessions_tabs_testers_included() {
    let tabs = SharedTabs::default();
    claimed(&tabs, "a", "s1");
    claimed(&tabs, "b", "s1.2");
    claimed(&tabs, "c", "s10");
    assert_eq!(tabs.tabs_of_session("s1"), ["a", "b"]);
}

/// forgets an owner’s tabs and the sites they visited, Google’s kept
#[test]
fn forgets_an_owners_tabs_and_the_sites_they_visited_googles_kept() {
    let tabs = SharedTabs::default();
    claimed(&tabs, "t1", "s1");
    tabs.visit("t1", "https://staging.example.org/login");
    tabs.visit("t1", "https://tagmanager.google.com/#/home");
    assert_eq!(tabs.visit("t1", "chrome://settings"), None);
    // the site's origin, port included: its storage belongs to the origin, not to the host
    assert_eq!(tabs.visit("t1", "https://staging.example.org/dashboard").as_deref(), Some("https://staging.example.org"));
    assert_eq!(tabs.visit("t1", "http://localhost:5173/login").as_deref(), Some("http://localhost:5173"));
    assert_eq!(tabs.release("s1"), (strings(&["t1"]), strings(&["https://staging.example.org", "http://localhost:5173"])));
    assert_eq!(tabs.owner_of("t1"), None);
    assert_eq!(tabs.release("s1"), (Vec::new(), Vec::new()));
}

#[test]
fn forgets_the_tabs_it_still_expected_from_an_owner_gone() {
    let tabs = SharedTabs::default();
    let url = tabs.expect("s1");
    tabs.release("s1");
    assert_eq!(tabs.claim(&page("t1", &url)), None);
}

/// keeps Google’s sites and nothing that only looks like them
#[test]
fn keeps_googles_sites_and_nothing_that_only_looks_like_them() {
    for host in ["google.com", "accounts.google.com", ".google.com", ".youtube.com", "accounts.youtube.com", ".google.fr", "www.google.co.uk", "google.co", "WWW.Google.Com.br"] {
        assert!(is_kept(host, &[]), "{host}");
    }
    // a Google sign-in sets its cookies on YouTube and on the local Google too
    for host in
        ["google.com.evil.example", "notgoogle.com", "google.fr.evil.example", "notyoutube.com", "google.f1", "google.info", "evilgoogle.fr", "google.co.evil", "google", ""]
    {
        assert!(!is_kept(host, &[]), "{host}");
    }
}

fn cookie(domain: &str) -> Value {
    json!({ "name": "n", "domain": domain, "path": "/" })
}

fn cleared(cookies: &[Value], sites: Option<&[&str]>, kept: &[&str]) -> Vec<Value> {
    let sites = sites.map(strings);
    cookies_to_clear(cookies, sites.as_deref(), &strings(kept)).into_iter().cloned().collect()
}

/// clears the cookies of the sites visited, or every one but the kept at launch
#[test]
fn clears_the_cookies_of_the_sites_visited_or_every_one_but_the_kept_at_launch() {
    let cookies = [cookie(".example.org"), cookie("staging.example.org"), cookie(".google.com"), cookie("other.example")];
    assert_eq!(cleared(&cookies, Some(&["https://staging.example.org"]), &[]), [cookie(".example.org"), cookie("staging.example.org")]);
    assert_eq!(cleared(&[cookie("127.0.0.1")], Some(&["http://127.0.0.1:8766"]), &[]), [cookie("127.0.0.1")]);
    assert_eq!(cleared(&cookies, None, &[]), [cookie(".example.org"), cookie("staging.example.org"), cookie("other.example")]);
    // no site visited: nothing goes, unlike at launch
    assert_eq!(cleared(&cookies, Some(&[]), &[]), Vec::<Value>::new());
}

/// keeps the sites the user added, with their subdomains, and Google’s whatever the list holds
#[test]
fn keeps_the_sites_the_user_added_with_their_subdomains_and_googles_whatever_the_list_holds() {
    let added = strings(&["example.org"]);
    for host in ["example.org", ".example.org", "sso.example.org", "SSO.Example.org", "accounts.google.com"] {
        assert!(is_kept(host, &added), "{host}");
    }
    assert!(!is_kept("example.org.evil.example", &added));
    assert!(!is_kept("notexample.org", &added));
    assert!(!is_kept("sso.example.org", &[]), "a site is not kept until the user adds it");
    assert!(is_kept(".youtube.com", &[]), "an empty list still keeps Google");
    assert!(is_kept("www.google.co.uk", &[]));
}

/// keeps the cookies of a site the user added, and still clears the others
#[test]
fn keeps_the_cookies_of_a_site_the_user_added_and_still_clears_the_others() {
    let cookies = [cookie("sso.example.org"), cookie(".example.org"), cookie("staging.example.com"), cookie(".google.com")];
    // at launch: every cookie but the kept ones
    assert_eq!(cleared(&cookies, None, &["example.org"]), [cookie("staging.example.com")]);
    // an owner gone: the sites it visited, a kept one aside
    assert_eq!(cleared(&cookies, Some(&["https://sso.example.org", "https://staging.example.com"]), &["example.org"]), [cookie("staging.example.com")]);
    assert_eq!(cleared(&cookies, Some(&["https://sso.example.org"]), &[]), [cookie("sso.example.org"), cookie(".example.org")], "unlisted, its login goes");
}

/// reads the user’s list each time: a site added later is no longer recorded for clearing
#[test]
fn reads_the_users_list_each_time_a_site_added_later_is_no_longer_recorded_for_clearing() {
    let added = Rc::new(RefCell::new(Vec::new()));
    let listed = added.clone();
    let tabs = SharedTabs::new(move || listed.borrow().clone());
    claimed(&tabs, "t1", "s1");
    assert_eq!(tabs.visit("t1", "https://sso.example.org/oauth2/start").as_deref(), Some("https://sso.example.org"));
    *added.borrow_mut() = strings(&["example.org"]);
    assert!(tabs.kept("sso.example.org"));
    assert_eq!(tabs.visit("t1", "https://app.example.org/"), None);
    assert_eq!(tabs.visit_as("s1", "https://sso.example.org/"), None);
    assert!(!tabs.visited_by("s1", "https://sso.example.org"), "kept now: its storage is no longer the owner's to name");
    assert_eq!(tabs.visit("t1", "https://staging.example.com/").as_deref(), Some("https://staging.example.com"));
}

/// outlive Snowkite: kept in a file, read back whole, nothing from a missing or broken one
#[test]
fn outlive_snowkite_kept_in_a_file_read_back_whole_nothing_from_a_missing_or_broken_one() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("sites.json");
    assert_eq!(read_sites(&file), Vec::<String>::new());
    let hosts = strings(&["staging.example.org", "app.example.com"]);
    write_sites(&file, &hosts).unwrap();
    assert_eq!(read_sites(&file), hosts);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    std::fs::write(&file, "{not json").unwrap();
    assert_eq!(read_sites(&file), Vec::<String>::new());
    std::fs::write(&file, "[1, \"a.example\", null]").unwrap();
    assert_eq!(read_sites(&file), ["a.example"]);
}

fn filter(owner: &str, tabs: &Rc<SharedTabs>) -> SharedCdpFilter {
    SharedCdpFilter::new(owner, tabs.clone())
}

fn alone() -> SharedCdpFilter {
    filter("s1", &Rc::default())
}

/// What the filter does with a message of Playwright: what reaches Chrome, what is answered, whether it closes.
fn said(filter: &mut SharedCdpFilter, message: Value) -> (Option<Value>, Option<Value>, bool) {
    let message = object(message);
    let FromClient { upstream, client, close } = filter.on_client(&message);
    let upstream = upstream.map(|forward| match forward {
        Forward::AsIs => Value::Object(message.clone()),
        Forward::Instead(other) => Value::Object(other),
    });
    (upstream, client.map(Value::Object), close)
}

/// What the filter does with a message of Chrome: what reaches Playwright, and the calls of its own.
fn heard(filter: &mut SharedCdpFilter, message: &Value) -> (Option<Value>, Vec<Value>) {
    let result = filter.on_upstream(as_json(message));
    let client = result.client.map(|forward| match forward {
        Forward::AsIs => message.clone(),
        Forward::Instead(other) => Value::Object(other),
    });
    (client, result.upstream.into_iter().map(Value::Object).collect())
}

fn refused(filter: &mut SharedCdpFilter, message: Value) -> bool {
    let (upstream, client, _) = said(filter, message);
    upstream.is_none() && client.is_some_and(|answer| answer["error"]["message"].is_string())
}

fn passed(filter: &mut SharedCdpFilter, message: Value) -> bool {
    said(filter, message).0.is_some()
}

fn attached(session: &str, target: &str, url: &str) -> Value {
    json!({ "method": "Target.attachedToTarget", "params": { "sessionId": session, "targetInfo": { "targetId": target, "type": "page", "url": url }, "waitingForDebugger": true } })
}

fn on_session(mut message: Value, session: &str) -> Value {
    message["sessionId"] = session.into();
    message
}

/// The address the filter gave a new tab of its owner (what Chrome then reports for that tab).
fn created(filter: &mut SharedCdpFilter) -> String {
    let (upstream, _, _) = said(filter, json!({ "id": 1, "method": "Target.createTarget", "params": { "url": "about:blank" } }));
    upstream.unwrap()["params"]["url"].as_str().unwrap().to_owned()
}

/// rewrites a new tab so that it comes back to its owner
#[test]
fn rewrites_a_new_tab_so_that_it_comes_back_to_its_owner() {
    let mut filter = alone();
    let url = created(&mut filter);
    assert!(url.contains("#os-"));
    // in a window of its own: a background tab of a shared window gets no animation frame, so Playwright could not click in it
    let (upstream, _, _) = said(&mut filter, json!({ "id": 2, "method": "Target.createTarget", "params": { "url": "about:blank" } }));
    assert_eq!(upstream.unwrap()["params"]["newWindow"], true);
    let event = attached("S", "t", &url);
    assert_eq!(heard(&mut filter, &event), (Some(event.clone()), Vec::new()));
}

/// hides another owner’s tab and lets it go
#[test]
fn hides_another_owners_tab_and_lets_it_go() {
    let tabs = Rc::default();
    let (mut mine, mut theirs) = (filter("s1", &tabs), filter("s2", &tabs));
    let url = created(&mut theirs);
    let (client, upstream) = heard(&mut mine, &attached("S", "t", &url));
    assert_eq!(client, None);
    let calls: Vec<_> = upstream.iter().map(|call| (call["method"].as_str().unwrap(), call["sessionId"].as_str().or(call["params"]["sessionId"].as_str()).unwrap())).collect();
    assert_eq!(calls, [("Runtime.runIfWaitingForDebugger", "S"), ("Target.detachFromTarget", "S")]);
    assert!(upstream.iter().all(|call| call["id"].as_u64().unwrap() >= 1_000_000_000));
    assert_eq!(heard(&mut mine, &json!({ "id": upstream[0]["id"], "result": {} })), (None, Vec::new()));
    assert_eq!(heard(&mut mine, &json!({ "method": "Page.frameNavigated", "sessionId": "S", "params": {} })).0, None);
    assert_eq!(heard(&mut mine, &json!({ "method": "Target.detachedFromTarget", "params": { "sessionId": "S" } })).0, None);
}

/// passes an owned tab to a new connection
#[test]
fn passes_an_owned_tab_to_a_new_connection() {
    let tabs: Rc<SharedTabs> = Rc::default();
    let url = created(&mut filter("s1", &tabs));
    tabs.claim(&page("t", &url));
    let mut again = filter("s1", &tabs);
    assert!(heard(&mut again, &attached("S2", "t", "https://tagmanager.google.com/")).0.is_some());
}

/// gives each of two owners creating at once only its own tab
#[test]
fn gives_each_of_two_owners_creating_at_once_only_its_own_tab() {
    let tabs = Rc::default();
    let (mut a, mut b) = (filter("s1", &tabs), filter("s2", &tabs));
    let (url_a, url_b) = (created(&mut a), created(&mut b));
    for (filter, own) in [(&mut a, "ta"), (&mut b, "tb")] {
        let seen: Vec<Value> = [attached("SA", "ta", &url_a), attached("SB", "tb", &url_b)].iter().filter_map(|event| heard(filter, event).0).collect();
        assert_eq!(seen.iter().map(|event| event["params"]["targetInfo"]["targetId"].as_str().unwrap()).collect::<Vec<_>>(), [own]);
    }
}

/// A filter whose owner holds the tab `t` on the session `S`.
fn holding(filter: &mut SharedCdpFilter) {
    let url = created(filter);
    heard(filter, &attached("S", "t", &url));
}

/// keeps popups and frames with their tab
#[test]
fn keeps_popups_and_frames_with_their_tab() {
    let mut filter = alone();
    holding(&mut filter);
    let popup = json!({ "method": "Target.attachedToTarget", "params": { "sessionId": "P", "targetInfo": { "targetId": "popup", "type": "page", "url": "", "openerId": "t" }, "waitingForDebugger": true } });
    assert!(heard(&mut filter, &popup).0.is_some());
    let frame = json!({ "method": "Target.attachedToTarget", "sessionId": "S", "params": { "sessionId": "F", "targetInfo": { "targetId": "f", "type": "iframe", "url": "https://checkout.example/" } } });
    assert!(heard(&mut filter, &frame).0.is_some());
    assert!(heard(&mut filter, &json!({ "method": "Runtime.consoleAPICalled", "sessionId": "F", "params": {} })).0.is_some());
    assert!(passed(&mut filter, json!({ "id": 9, "method": "Runtime.evaluate", "sessionId": "F", "params": {} })));
}

/// holds a session it attached to itself
#[test]
fn holds_a_session_it_attached_to_itself() {
    let tabs: Rc<SharedTabs> = Rc::default();
    let mut filter = filter("s1", &tabs);
    let url = created(&mut filter);
    tabs.claim(&page("t", &url));
    assert!(passed(&mut filter, json!({ "id": 5, "method": "Target.attachToTarget", "params": { "targetId": "t", "flatten": true } })));
    heard(&mut filter, &json!({ "id": 5, "result": { "sessionId": "X" } }));
    assert!(passed(&mut filter, json!({ "id": 6, "method": "Page.enable", "sessionId": "X", "params": {} })));
}

/// refuses what reaches beyond the owner
#[test]
fn refuses_what_reaches_beyond_the_owner() {
    let mut filter = alone();
    assert!(refused(&mut filter, json!({ "id": 1, "method": "Runtime.evaluate", "sessionId": "unknown", "params": {} })));
    assert!(refused(&mut filter, json!({ "id": 2, "method": "Target.closeTarget", "params": { "targetId": "other" } })));
    assert!(refused(&mut filter, json!({ "id": 3, "method": "Target.attachToTarget", "params": { "targetId": "other", "flatten": true } })));
    assert!(refused(&mut filter, json!({ "id": 4, "method": "Target.createTarget", "params": { "url": "https://example.com" } })));
    for method in ["Storage.getCookies", "Storage.clearCookies", "Network.getAllCookies", "Network.clearBrowserCookies", "Storage.clearDataForOrigin"] {
        assert!(refused(&mut filter, json!({ "id": 6, "method": method, "params": {} })), "{method}");
    }
    assert!(refused(&mut filter, json!({ "id": 8 })), "not a command");
    assert_eq!(said(&mut filter, json!({ "id": 7, "method": "Browser.close", "params": {} })), (None, Some(json!({ "id": 7, "result": {} })), true));
}

/// holds a session on the browser itself to the same rules (Playwright’s newCDPSession)
#[test]
fn holds_a_session_on_the_browser_itself_to_the_same_rules() {
    let tabs = Rc::default();
    let (mut filter, mut other) = (filter("s1", &tabs), filter("s2", &tabs));
    assert!(passed(&mut filter, json!({ "id": 1, "method": "Target.attachToBrowserTarget", "params": {} })));
    // Chrome tells of the session before it answers, as a target of type "browser": it must not be let go of
    let told = json!({ "method": "Target.attachedToTarget", "params": { "sessionId": "B", "targetInfo": { "targetId": "br", "type": "browser", "url": "" }, "waitingForDebugger": false } });
    assert_eq!(heard(&mut filter, &told), (Some(told.clone()), Vec::new()));
    heard(&mut filter, &json!({ "id": 1, "result": { "sessionId": "B" } }));
    let close = |id: u32| on_session(json!({ "id": id, "method": "Target.closeTarget", "params": { "targetId": "other" } }), "B");
    // an answer goes back on the session it was asked on, or Playwright takes it for another
    let (_, answer, _) = said(&mut filter, close(2));
    let answer = answer.unwrap();
    assert_eq!(answer["sessionId"], "B");
    assert!(answer["error"].is_object());
    assert!(refused(&mut filter, on_session(json!({ "id": 3, "method": "Storage.getCookies", "params": {} }), "B")));
    let (upstream, _, _) = said(&mut filter, on_session(json!({ "id": 4, "method": "Target.createTarget", "params": { "url": "about:blank" } }), "B"));
    assert!(upstream.unwrap()["params"]["url"].as_str().unwrap().contains("#os-"));
    let browser_close = on_session(json!({ "id": 5, "method": "Browser.close", "params": {} }), "B");
    assert_eq!(said(&mut filter, browser_close), (None, Some(json!({ "id": 5, "result": {}, "sessionId": "B" })), true));
    let url = created(&mut other);
    let (client, calls) = heard(&mut filter, &on_session(attached("S", "t", &url), "B"));
    assert_eq!(client, None);
    // let go of on the session it was attached on: Chrome knows no such session at the root
    assert_eq!(calls[1]["sessionId"], "B");
    assert!(passed(&mut filter, on_session(json!({ "id": 6, "method": "Target.detachFromTarget", "params": { "sessionId": "B" } }), "B")));
}

/// holds a page session to the browser’s rules too: Target and Browser reach the whole browser from there
#[test]
fn holds_a_page_session_to_the_browsers_rules_too() {
    let tabs: Rc<SharedTabs> = Rc::default();
    let (mut filter, mut other) = (filter("s1", &tabs), filter("s2", &tabs));
    holding(&mut filter);
    let url = created(&mut other);
    tabs.claim(&page("o", &url));
    let on_page = |message: Value| on_session(message, "S");
    let refused_on_page = |filter: &mut SharedCdpFilter, message: Value| {
        let (upstream, client, _) = said(filter, on_page(message));
        upstream.is_none() && client.is_some_and(|answer| answer["sessionId"] == "S" && answer["error"].is_object())
    };
    assert!(refused_on_page(&mut filter, json!({ "id": 1, "method": "Target.attachToTarget", "params": { "targetId": "o", "flatten": true } })));
    assert!(refused_on_page(&mut filter, json!({ "id": 2, "method": "Target.closeTarget", "params": { "targetId": "o" } })));
    let close = on_page(json!({ "id": 3, "method": "Browser.close", "params": {} }));
    assert_eq!(said(&mut filter, close), (None, Some(json!({ "id": 3, "result": {}, "sessionId": "S" })), true));
    let (upstream, _, _) = said(&mut filter, on_page(json!({ "id": 4, "method": "Target.createTarget", "params": { "url": "about:blank" } })));
    assert!(upstream.unwrap()["params"]["url"].as_str().unwrap().contains("#os-"));
    assert!(passed(&mut filter, on_page(json!({ "id": 5, "method": "Target.getTargets", "params": {} }))));
    let owned = json!({ "targetId": "t", "type": "page", "url": "x" });
    let theirs = json!({ "targetId": "o", "type": "page", "url": "y" });
    let (client, _) = heard(&mut filter, &json!({ "id": 5, "sessionId": "S", "result": { "targetInfos": [owned, theirs] } }));
    assert_eq!(client, Some(json!({ "id": 5, "sessionId": "S", "result": { "targetInfos": [owned] } })));
    // another owner's tab attached through the page session: let go of there, never shown
    let nested = json!({ "method": "Target.attachedToTarget", "sessionId": "S", "params": { "sessionId": "X", "targetInfo": theirs, "waitingForDebugger": true } });
    let (client, calls) = heard(&mut filter, &nested);
    assert_eq!(client, None);
    let calls: Vec<_> = calls.iter().map(|call| (call["method"].as_str().unwrap().to_owned(), call["sessionId"].clone())).collect();
    assert_eq!(calls, [("Runtime.runIfWaitingForDebugger".to_owned(), json!("X")), ("Target.detachFromTarget".to_owned(), json!("S"))]);
    assert!(refused(&mut filter, json!({ "id": 6, "method": "Runtime.evaluate", "sessionId": "X", "params": {} })));
    assert_eq!(heard(&mut filter, &json!({ "method": "Target.targetCreated", "sessionId": "S", "params": { "targetInfo": theirs } })).0, None);
    for method in ["Browser.crash", "Browser.crashGpuProcess"] {
        assert!(refused(&mut filter, json!({ "id": 7, "method": method, "params": {} })), "{method}");
    }
}

/// refuses reading or changing the kept accounts’ cookies
#[test]
fn refuses_reading_or_changing_the_kept_accounts_cookies() {
    let mut filter = alone();
    holding(&mut filter);
    let messages = [
        json!({ "id": 1, "method": "Network.getCookies", "sessionId": "S", "params": { "urls": ["https://accounts.google.com"] } }),
        json!({ "id": 2, "method": "Storage.clearDataForStorageKey", "params": { "storageKey": "https://accounts.google.com/", "storageTypes": "all" } }),
        json!({ "id": 3, "method": "Network.deleteCookies", "sessionId": "S", "params": { "name": "SID", "domain": ".google.com" } }),
        json!({ "id": 4, "method": "Storage.setCookies", "params": { "cookies": [{ "name": "SID", "value": "", "domain": ".google.com", "path": "/" }] } }),
        json!({ "id": 5, "method": "Network.setCookie", "sessionId": "S", "params": { "name": "SID", "value": "", "url": "https://accounts.google.com/" } }),
        json!({ "id": 8, "method": "Network.setCookies", "sessionId": "S", "params": { "cookies": [{ "name": "qa", "value": "1", "domain": "a.example" }, { "name": "SID", "value": "", "url": "https://www.youtube.com/" }] } }),
    ];
    for message in messages {
        assert!(refused(&mut filter, message.clone()), "{message}");
    }
    assert!(passed(&mut filter, json!({ "id": 6, "method": "Storage.setCookies", "params": { "cookies": [{ "name": "qa", "value": "1", "domain": "127.0.0.1", "path": "/" }] } })));
    assert!(passed(&mut filter, json!({ "id": 7, "method": "Network.deleteCookies", "sessionId": "S", "params": { "name": "qa", "url": "http://127.0.0.1:8766/" } })));
}

/// reaches the storage of the sites its own tabs visited only, never a kept site’s nor another owner’s
#[test]
fn reaches_the_storage_of_the_sites_its_own_tabs_visited_only() {
    let tabs: Rc<SharedTabs> = Rc::default();
    let mut filter = filter("s1", &tabs);
    holding(&mut filter);
    tabs.visit("t", "https://shop.example/cart");
    tabs.visit("t", "https://accounts.google.com/");
    tabs.visit_as("s2", "https://bank.example/");
    let on_page = |id: u32, method: &str, params: Value| json!({ "id": id, "method": method, "sessionId": "S", "params": params });
    let on_root = |id: u32, method: &str, params: Value| json!({ "id": id, "method": method, "params": params });
    assert!(passed(&mut filter, on_page(1, "DOMStorage.getDOMStorageItems", json!({ "storageId": { "securityOrigin": "https://shop.example", "isLocalStorage": true } }))));
    assert!(passed(&mut filter, on_page(2, "IndexedDB.requestDatabaseNames", json!({ "storageKey": "https://shop.example/" }))));
    assert!(passed(&mut filter, on_page(3, "DOMStorage.enable", json!({}))), "naming no site");
    assert!(
        refused(&mut filter, on_page(4, "DOMStorage.getDOMStorageItems", json!({ "storageId": { "storageKey": "https://accounts.google.com/", "isLocalStorage": true } }))),
        "a kept site"
    );
    assert!(refused(&mut filter, on_page(5, "IndexedDB.requestData", json!({ "securityOrigin": "https://bank.example", "databaseName": "db" }))), "another owner's site");
    assert!(refused(&mut filter, on_page(6, "CacheStorage.requestEntries", json!({ "cacheId": "https://bank.example/|v1", "skipCount": 0 }))));
    assert!(refused(&mut filter, on_root(7, "Storage.getUsageAndQuota", json!({ "origin": "https://www.youtube.com" }))));
    assert!(refused(&mut filter, on_root(8, "Storage.getStorageKey", json!({ "storageKey": "chrome-extension://abc/" }))), "no web origin");
    assert!(refused(&mut filter, on_root(9, "Storage.getSharedStorageEntries", json!({ "ownerOrigin": "https://bank.example" }))), "named in another field");
    assert!(refused(&mut filter, on_root(10, "Storage.runBounceTrackingMitigations", json!({}))), "naming no site, and not one of those that reach none");
    assert!(passed(&mut filter, on_page(11, "Storage.getStorageKey", json!({ "frameId": "f" }))), "its own frame's key");
    assert!(
        refused(&mut filter, on_page(12, "Storage.getUsageAndQuota", json!({ "origin": "https://shop.example", "storageBucket": { "storageKey": "https://bank.example/" } }))),
        "every origin named"
    );
}

/// attaches only in flat mode, where every message goes through the filter
#[test]
fn attaches_only_in_flat_mode_where_every_message_goes_through_the_filter() {
    let mut filter = alone();
    holding(&mut filter);
    assert!(refused(
        &mut filter,
        json!({ "id": 1, "method": "Target.sendMessageToTarget", "params": { "sessionId": "S", "message": "{\"id\":1,\"method\":\"Storage.getCookies\"}" } })
    ));
    assert!(refused(&mut filter, json!({ "id": 2, "method": "Target.setAutoAttach", "params": { "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": false } })));
    assert!(passed(&mut filter, json!({ "id": 3, "method": "Target.setAutoAttach", "params": { "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true } })));
}

/// passes the network events on without the cookies they carry
#[test]
fn passes_the_network_events_on_without_the_cookies_they_carry() {
    let mut filter = alone();
    holding(&mut filter);
    let event = |method: &str, params: Value| json!({ "method": method, "sessionId": "S", "params": params });
    let sent = heard(
        &mut filter,
        &event(
            "Network.requestWillBeSentExtraInfo",
            json!({ "requestId": "r1", "headers": { "Cookie": "SID=secret", "Accept": "*/*" }, "associatedCookies": [{ "blockedReasons": [], "cookie": { "name": "SID", "value": "secret", "domain": ".google.com" } }] }),
        ),
    );
    assert_eq!(sent.0.unwrap()["params"], json!({ "requestId": "r1", "headers": { "Accept": "*/*" }, "associatedCookies": [] }));
    let answered = heard(
        &mut filter,
        &event("Network.responseReceivedExtraInfo", json!({ "requestId": "r1", "headers": { "set-cookie": "SID=secret; HttpOnly", "content-type": "text/html" }, "headersText": "HTTP/1.1 200 OK\r\nSet-Cookie: SID=secret\r\nContent-Type: text/html\r\nCookie: a=secret", "blockedCookies": [] })),
    )
    .0
    .unwrap();
    assert!(!answered.to_string().contains("secret"), "{answered}");
    assert_eq!(answered["params"]["headersText"], "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n");
    let paused = heard(
        &mut filter,
        &event("Fetch.requestPaused", json!({ "requestId": "f1", "request": { "url": "https://a.example/", "headers": { "cookie": "a=1" } }, "responseHeaders": [{ "name": "Set-Cookie", "value": "b=2" }, { "name": "Content-Length", "value": "0" }] })),
    )
    .0
    .unwrap();
    assert_eq!(paused["params"]["responseHeaders"], json!([{ "name": "Content-Length", "value": "0" }]));
    assert_eq!(paused["params"]["request"]["headers"], json!({}));
    let other = event("Page.frameNavigated", json!({ "frame": { "id": "f" } }));
    assert_eq!(heard(&mut filter, &other).0, Some(other.clone()));
}

/// refuses changing the cookies of a site the user keeps, as Google’s
#[test]
fn refuses_changing_the_cookies_of_a_site_the_user_keeps_as_googles() {
    let tabs = Rc::new(SharedTabs::new(|| vec!["example.org".to_owned()]));
    let mut filter = filter("s1", &tabs);
    holding(&mut filter);
    assert!(refused(
        &mut filter,
        json!({ "id": 1, "method": "Network.setCookie", "sessionId": "S", "params": { "name": "_oauth2_proxy", "value": "x", "url": "https://sso.example.org/" } })
    ));
    assert!(refused(&mut filter, json!({ "id": 2, "method": "Network.deleteCookies", "sessionId": "S", "params": { "name": "_oauth2_proxy", "domain": ".example.org" } })));
    assert!(refused(
        &mut filter,
        json!({ "id": 3, "method": "Storage.setCookies", "params": { "cookies": [{ "name": "SID", "value": "", "domain": ".google.com", "path": "/" }] } })
    ));
    assert!(passed(
        &mut filter,
        json!({ "id": 4, "method": "Storage.setCookies", "params": { "cookies": [{ "name": "qa", "value": "1", "domain": "staging.example.com", "path": "/" }] } })
    ));
}

/// keeps the owners apart where Chrome has one setting for all, and lets no tab crash the browser
#[test]
fn keeps_the_owners_apart_where_chrome_has_one_setting_for_all_and_lets_no_tab_crash_the_browser() {
    let mut filter = alone();
    holding(&mut filter);
    // a context of its own has none of the logins, and would be another owner's to dispose of
    for method in ["Target.createBrowserContext", "Target.disposeBrowserContext", "Browser.grantPermissions", "Browser.resetPermissions", "Browser.setPermission"] {
        assert!(refused(&mut filter, json!({ "id": 1, "method": method, "params": {} })), "{method}");
    }
    assert!(refused(&mut filter, json!({ "id": 2, "method": "Page.crash", "sessionId": "S", "params": {} })));
    for url in ["chrome://inducebrowsercrashforrealz", "chrome://settings", "file:///etc/hosts", "devtools://devtools/bundled/inspector.html"] {
        assert!(refused(&mut filter, json!({ "id": 3, "method": "Page.navigate", "sessionId": "S", "params": { "url": url } })), "{url}");
    }
    assert!(passed(&mut filter, json!({ "id": 4, "method": "Page.navigate", "sessionId": "S", "params": { "url": "https://tagmanager.google.com/" } })));
    assert!(passed(&mut filter, json!({ "id": 4, "method": "Page.navigate", "sessionId": "S", "params": { "url": "HTTP://a.example/" } })));
    // every owner's Playwright sets the one download folder at connect: answered here, downloads stay refused
    let download = json!({ "id": 5, "method": "Browser.setDownloadBehavior", "params": { "behavior": "allowAndName", "downloadPath": "/tmp/a", "eventsEnabled": true } });
    assert_eq!(said(&mut filter, download), (None, Some(json!({ "id": 5, "result": {} })), false));
    let download = json!({ "id": 6, "method": "Page.setDownloadBehavior", "sessionId": "S", "params": { "behavior": "allow", "downloadPath": "/tmp/a" } });
    assert_eq!(said(&mut filter, download), (None, Some(json!({ "id": 6, "result": {}, "sessionId": "S" })), false));
}

/// lists only the owner’s targets
#[test]
fn lists_only_the_owners_targets() {
    let mut filter = alone();
    let owned = json!({ "targetId": "t", "type": "page", "url": created(&mut filter) });
    let other = json!({ "targetId": "o", "type": "page", "url": "https://example.com/" });
    assert!(passed(&mut filter, json!({ "id": 7, "method": "Target.getTargets", "params": {} })));
    let (client, _) = heard(&mut filter, &json!({ "id": 7, "result": { "targetInfos": [owned, other] } }));
    assert_eq!(client, Some(json!({ "id": 7, "result": { "targetInfos": [owned] } })));
    // whatever the id was used for meanwhile: any list of targets is the owner's only
    let (client, _) = heard(&mut filter, &json!({ "id": 7, "result": { "targetInfos": [other] } }));
    assert_eq!(client, Some(json!({ "id": 7, "result": { "targetInfos": [] } })));
}

/// Two calls under one id, which Playwright never does and a program holding the key could: a session on the browser
/// itself never becomes one of a tab, whose frames and workers are taken with it.
#[test]
fn takes_no_frame_of_another_owner_through_a_browser_session_attached_under_a_reused_id() {
    let tabs: Rc<SharedTabs> = Rc::default();
    let mut filter = filter("s1", &tabs);
    holding(&mut filter);
    said(&mut filter, json!({ "id": 9, "method": "Target.attachToTarget", "params": { "targetId": "t", "flatten": true } }));
    said(&mut filter, json!({ "id": 9, "method": "Target.attachToBrowserTarget", "params": {} }));
    let told = json!({ "method": "Target.attachedToTarget", "params": { "sessionId": "B", "targetInfo": { "targetId": "br", "type": "browser", "url": "" } } });
    heard(&mut filter, &told);
    heard(&mut filter, &json!({ "id": 9, "result": { "sessionId": "B" } }));
    let frame = json!({ "method": "Target.attachedToTarget", "sessionId": "B", "params": { "sessionId": "F", "targetInfo": { "targetId": "f", "type": "iframe", "url": "https://bank.example/" } } });
    let (client, calls) = heard(&mut filter, &frame);
    assert_eq!(client, None);
    assert_eq!(calls.last().unwrap()["method"], "Target.detachFromTarget");
    assert!(refused(&mut filter, json!({ "id": 10, "method": "Runtime.evaluate", "sessionId": "F", "params": {} })));
}

/// What Chrome reads is what was checked: a command is written again from what the filter read, never sent as it came.
#[test]
fn sends_chrome_what_it_checked_not_what_came() {
    let mut filter = alone();
    let message = object(json!({ "id": 1, "method": "Target.setDiscoverTargets", "params": { "discover": true } }));
    let result = filter.on_client(&message);
    assert!(matches!(result.upstream, Some(Forward::Instead(ref other)) if stringify(other) == stringify(&message)));
}

/// Fetch and Tracing on the browser itself reach the requests and pages of every tab, the user's accounts included.
#[test]
fn refuses_from_the_browser_itself_what_reaches_every_tab() {
    let mut filter = alone();
    holding(&mut filter);
    said(&mut filter, json!({ "id": 1, "method": "Target.attachToBrowserTarget", "params": {} }));
    heard(&mut filter, &json!({ "id": 1, "result": { "sessionId": "B" } }));
    for method in ["Fetch.enable", "Fetch.getResponseBody", "IO.read", "Tracing.start", "Network.enable", "SystemInfo.getProcessInfo"] {
        assert!(refused(&mut filter, json!({ "id": 2, "method": method, "params": {} })), "{method} at the root");
        assert!(refused(&mut filter, json!({ "id": 3, "method": method, "sessionId": "B", "params": {} })), "{method} on a browser session");
    }
    // on a tab of its own, what reaches that tab only
    for method in ["Fetch.enable", "Network.enable", "IO.read"] {
        assert!(passed(&mut filter, json!({ "id": 4, "method": method, "sessionId": "S", "params": {} })), "{method}");
    }
    // a trace is of the whole browser from a tab too
    assert!(refused(&mut filter, json!({ "id": 5, "method": "Tracing.start", "sessionId": "S", "params": {} })));
    for method in ["Browser.getVersion", "Target.getTargets", "Storage.getStorageKey"] {
        assert!(passed(&mut filter, json!({ "id": 6, "method": method, "params": {} })), "{method}");
    }
}

fn on_tab(method: &str, params: Value) -> Value {
    json!({ "id": 20, "method": method, "sessionId": "S", "params": params })
}

/// What is not on the list does not reach Chrome: a call Chrome adds, or one nobody thought of, is refused.
#[test]
fn refuses_every_call_it_does_not_list() {
    let mut filter = alone();
    holding(&mut filter);
    for method in [
        // a channel to the whole browser inside the page, past this filter
        "Target.exposeDevToolsProtocol",
        "Target.openDevTools",
        "Target.autoAttachRelated",
        // every origin's service workers, from any tab
        "ServiceWorker.enable",
        "ServiceWorker.unregister",
        "ServiceWorker.deliverPushMessage",
        "BackgroundService.startObserving",
        "Cast.startTabMirroring",
        "Memory.setPressureNotificationsSuppressed",
        "Browser.executeBrowserCommand",
        "Page.getCookies",
        "Page.deleteCookie",
        "Network.loadNetworkResource",
        "Something.new",
    ] {
        assert!(refused(&mut filter, on_tab(method, json!({ "targetId": "t" }))), "{method}");
    }
    // what a Playwright does with its own tab
    for method in [
        "Page.enable",
        "Page.captureScreenshot",
        "Runtime.callFunctionOn",
        "DOM.setFileInputFiles",
        "Input.dispatchMouseEvent",
        "Network.getResponseBody",
        "Emulation.setDeviceMetricsOverride",
        "Fetch.continueRequest",
        "Log.enable",
    ] {
        assert!(passed(&mut filter, on_tab(method, json!({}))), "{method}");
    }
    // the cache is everybody's: said done, never asked of Chrome
    assert_eq!(said(&mut filter, on_tab("Network.clearBrowserCache", json!({}))), (None, Some(json!({ "id": 20, "result": {}, "sessionId": "S" })), false));
}

#[test]
fn refuses_a_call_naming_another_owners_target_or_window_whatever_the_call() {
    let tabs: Rc<SharedTabs> = Rc::default();
    let mut filter = filter("s1", &tabs);
    holding(&mut filter);
    claimed(&tabs, "o", "s2");
    for method in ["Browser.getWindowForTarget", "Target.getTargetInfo", "Page.enable", "Runtime.evaluate"] {
        assert!(refused(&mut filter, on_tab(method, json!({ "targetId": "o" }))), "{method}");
    }
    assert!(refused(&mut filter, on_tab("Browser.setWindowBounds", json!({ "windowId": 7, "bounds": { "windowState": "minimized" } }))), "a window not shown to be its own");
    assert!(passed(&mut filter, on_tab("Browser.getWindowForTarget", json!({}))));
    heard(&mut filter, &json!({ "id": 20, "sessionId": "S", "result": { "windowId": 7, "bounds": {} } }));
    for method in ["Browser.setWindowBounds", "Browser.getWindowBounds"] {
        assert!(passed(&mut filter, on_tab(method, json!({ "windowId": 7 }))), "{method}");
        assert!(refused(&mut filter, on_tab(method, json!({ "windowId": 8 }))), "{method}");
    }
}

/// Chrome reads `.ｇoogle.com` as `.google.com`: the guard of the kept sites must too.
#[test]
fn reads_a_cookies_domain_as_chrome_does() {
    let tabs = Rc::new(SharedTabs::new(|| vec!["münchen.example".to_owned()]));
    let mut filter = filter("s1", &tabs);
    holding(&mut filter);
    for domain in [".\u{ff47}oogle.com", "\u{ff0e}google.com", "google\u{3002}com", "google%2ecom", "GOOGLE\u{ff0e}COM", "xn--mnchen-3ya.example", "no domain at all"] {
        assert!(refused(&mut filter, on_tab("Network.setCookie", json!({ "name": "SID", "value": "x", "domain": domain }))), "{domain}");
        assert!(refused(&mut filter, on_tab("Network.deleteCookies", json!({ "name": "SID", "domain": domain }))), "{domain}");
    }
    assert!(refused(&mut filter, on_tab("Network.deleteCookies", json!({ "name": "SID", "domain": "other.example", "url": "https://google.com/" }))), "the address counts too");
    for domain in ["other.example", ".other.example", "127.0.0.1", "localhost", ".my_host.local"] {
        assert!(passed(&mut filter, on_tab("Network.setCookie", json!({ "name": "qa", "value": "1", "domain": domain }))), "{domain}");
    }
    assert!(is_kept("sso.xn--mnchen-3ya.example", &strings(&["München.example"])), "the user's own site as typed");
}

/// A response made up for a tab on a kept site would write its cookies.
#[test]
fn lets_no_made_up_response_set_a_cookie() {
    let mut filter = alone();
    holding(&mut filter);
    let header = |name: &str, value: &str| json!({ "requestId": "r", "responseCode": 200, "responseHeaders": [{ "name": "Content-Type", "value": "text/html" }, { "name": name, "value": value }] });
    for method in ["Fetch.fulfillRequest", "Fetch.continueResponse"] {
        for (name, value) in [
            ("Set-Cookie", "SID=x; Domain=.google.com"),
            ("set-cookie", "a=1"),
            ("Set-Cookie ", "a=1"),
            ("Set-Cookie: SID=x", ""),
            ("X-A", "1\u{0}Set-Cookie: SID=x"),
            ("X-A", "1\r\nSet-Cookie: SID=x"),
        ] {
            assert!(refused(&mut filter, on_tab(method, header(name, value))), "{method} {name:?} {value:?}");
        }
        assert!(refused(&mut filter, on_tab(method, json!({ "requestId": "r", "binaryResponseHeaders": "U2V0LUNvb2tpZTogYT0x" }))), "{method}");
    }
    assert!(passed(&mut filter, on_tab("Fetch.fulfillRequest", header("Cache-Control", "no-store, max-age=0"))));
    assert!(passed(&mut filter, on_tab("Fetch.fulfillRequest", json!({ "requestId": "r", "responseCode": 204 }))));
}
