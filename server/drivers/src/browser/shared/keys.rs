//! What `os-secret` does in a session's browsers: a cookie, a key typed into a page, a password prompt answered.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use serde_json::json;
use shared::types::BrowserTab;
use tokio::sync::{mpsc, oneshot};
use tokio::task::spawn_local;
use url::Url;

use super::{SharedBrowser, host_of};
use crate::base::json::{Json, Value, as_json};
use crate::browser::session::{AuthAnswer, Cdp, Chrome, FOCUSED_FIELD, HELPER_TAB, auth_answer, short_address, typing_tab};
use crate::keys::secrets::{Cookie, Login, TypeInput};

/// How long Chrome may take to take a key typed (a page showing an alert answers nothing).
const TYPE_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a site may take to answer `os-secret auth`'s sign-in.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(20);
/// How long a refused or failed sign-in's tab may take to show its page before it is closed anyway.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

const REFUSED: &str = "the site refused this user and password";
const NO_ANSWER: &str = "the browser did not answer";

fn text<'a>(holder: &'a Json, name: &str) -> &'a str {
    holder.get(name).and_then(Value::as_str).unwrap_or_default()
}

impl SharedBrowser {
    /// A cookie of `os-secret cookie` in the session's own browser or the shared one, launched if needed. A session cookie:
    /// it goes with the browser, nothing of the key stays in the profile.
    pub async fn set_cookie(self: &Rc<Self>, session_id: &str, cookie: Cookie, shared: bool) -> Result<(), String> {
        // the user's own accounts (Google…) are kept in the shared browser: no session overwrites them, as its filter refuses too
        if shared && self.tabs.kept(&host_of(&cookie.url)) {
            return Err("that site holds your own accounts in the shared browser".to_owned());
        }
        let chrome = if shared {
            let running = self.ensure().await?;
            // reached without a tab: cleared when the session goes, and at the next launch
            self.visited(self.tabs.visit_as(session_id, &cookie.url));
            running.chrome.clone()
        } else {
            let browsers = self.browsers.upgrade().ok_or("browser stopped")?;
            browsers.ensure(session_id).await?.chrome().clone()
        };
        let cookie = json!({ "name": cookie.name, "value": cookie.value.expose(), "url": cookie.url });
        chrome.cdp.send("Storage.setCookies", json!({ "cookies": [cookie] }), None).await.map(drop)
    }

    /// `os-secret type`: the key typed into the field that has focus in a tab of the session's own browser, or of its own
    /// tabs in the shared one (its lane's and its testers', never another session's), as a paste would (Input.insertText),
    /// on a connection of Snowkite's own. The tab on the site of the address, else its only one. A password field only, unless
    /// `any_field`: another field may show the key back on the page. Answers the tab's address, shortened.
    pub async fn type_value(self: &Rc<Self>, session_id: &str, input: TypeInput) -> Result<String, String> {
        let (chrome, tabs): (Rc<Chrome>, Vec<BrowserTab>) = if input.shared {
            let running = self.running().ok_or("your shared browser is not open")?;
            let known = running.tabs.borrow();
            let tabs = self.tabs.tabs_of_session(session_id).iter().filter_map(|tab| known.iter().find(|own| own.id == *tab).cloned()).collect();
            (running.chrome.clone(), tabs)
        } else {
            let view = self.browsers.upgrade().and_then(|browsers| browsers.view(session_id)).ok_or("your browser is not open")?;
            (view.chrome().clone(), view.tabs())
        };
        let url = &input.url;
        let tab = typing_tab(&tabs, url).ok_or_else(|| {
            if !url.is_empty() {
                format!("no tab of yours is on {url}")
            } else if tabs.is_empty() {
                "no tab of yours is open".to_owned()
            } else {
                "several tabs: give the address of the one to type in (https://site/…)".to_owned()
            }
        })?;
        let address = short_address(&tab.url);
        let typed = async {
            let cdp = Cdp::connect(&chrome.socket, TYPE_TIMEOUT).await?;
            let attached = cdp.send("Target.attachToTarget", json!({ "targetId": tab.id, "flatten": true }), None).await?;
            let session = attached.get("sessionId").and_then(Value::as_str);
            let answer = cdp.send("Runtime.evaluate", json!({ "expression": FOCUSED_FIELD, "returnByValue": true }), session).await?;
            match answer.get("result").and_then(|result| result.get("value")).and_then(Value::as_str) {
                Some("frame") => return Err(format!("the field that has focus in {address} is in a frame of another site")),
                Some("password") => {}
                Some("text") if input.any_field => {}
                Some("text") => {
                    return Err(format!("the field that has focus in {address} is not a password field: add --any-field to type the key into it (the page may show it back)"));
                }
                _ => return Err(format!("no field to type in has focus in {address}: click in it first")),
            }
            cdp.send("Input.insertText", json!({ "text": input.value.expose() }), session).await.map(drop)
        };
        // given up, what was not sent yet never is
        tokio::time::timeout(TYPE_TIMEOUT, typed).await.map_err(|_| NO_ANSWER.to_owned())??;
        Ok(address)
    }

    /// A site's basic-auth login (`os-secret auth`) in the session's own browser: never the shared one, where Chrome would
    /// keep it after the session (no CDP call clears its login cache). A tab of Snowkite's own, on a connection of its own,
    /// opens the address and answers the password prompts of the site's host only (Fetch auth, at the request stage: a 401
    /// paused at the response stage never reaches the prompt, checked with Chrome 156). Only that page loads, its scripts off:
    /// nothing of the site runs there (no tag, no analytics hit), and the login is in no address. A page that asks for no
    /// login is a failure. Chrome keeps it for that site (by its realm, whatever the path) and sends it by itself with every
    /// page and call afterwards, in memory only, until that Chrome closes.
    pub async fn sign_in(self: &Rc<Self>, session_id: &str, login: Login) -> Result<(), String> {
        let browsers = self.browsers.upgrade().ok_or("browser stopped")?;
        let chrome = browsers.ensure(session_id).await?.chrome().clone();
        let shared = self.clone();
        // to its end even when the one who asked leaves: the tab is closed
        spawn_local(async move { shared.sign_in_there(&chrome, Rc::new(login)).await }).await.map_err(|error| error.to_string())?
    }

    async fn sign_in_there(&self, chrome: &Chrome, login: Rc<Login>) -> Result<(), String> {
        let cdp = Rc::new(Cdp::connect(&chrome.socket, SIGN_IN_TIMEOUT).await?);
        let tab = Rc::new(RefCell::new((String::new(), String::new())));
        let navigating = Rc::new(Cell::new(false));
        // the first says how it went
        let (done, mut outcome) = mpsc::unbounded_channel::<Result<(), String>>();
        let (loaded, settled) = oneshot::channel::<()>();
        listen(&cdp, login.clone(), tab.clone(), navigating.clone(), done.clone(), loaded);
        let signed = async {
            let created = cdp.send("Target.createTarget", json!({ "url": HELPER_TAB, "background": true }), None).await?;
            let target = created.get("targetId").and_then(Value::as_str).unwrap_or_default().to_owned();
            tab.borrow_mut().1.clone_from(&target);
            let attached = cdp.send("Target.attachToTarget", json!({ "targetId": target, "flatten": true }), None).await?;
            let session = attached.get("sessionId").and_then(Value::as_str).unwrap_or_default().to_owned();
            tab.borrow_mut().0.clone_from(&session);
            let session = Some(session.as_str());
            cdp.send("Page.enable", json!({}), session).await?;
            cdp.send("Network.enable", json!({}), session).await?;
            cdp.send("Emulation.setScriptExecutionDisabled", json!({ "value": true }), session).await?;
            cdp.send("Fetch.enable", json!({ "handleAuthRequests": true, "patterns": [{ "urlPattern": "*" }] }), session).await?;
            navigating.set(true);
            let navigated = cdp.send("Page.navigate", json!({ "url": login.url }), session);
            let failed = done.clone();
            spawn_local(async move {
                let error = match navigated.await {
                    Ok(answer) => answer.get("errorText").and_then(Value::as_str).filter(|error| !error.is_empty()).map(str::to_owned),
                    Err(error) => Some(error),
                };
                if let Some(error) = error {
                    let _ = failed.send(Err(if error == "net::ERR_INVALID_AUTH_CREDENTIALS" { REFUSED.to_owned() } else { error }));
                }
            });
            outcome.recv().await.unwrap_or_else(|| Err("browser closed".to_owned()))
        };
        let signed = tokio::time::timeout(SIGN_IN_TIMEOUT, signed).await.unwrap_or_else(|_| Err("the site did not answer".to_owned()));
        // a refused login still shows Chrome's 401 page: closed once there too, if it comes
        let _ = tokio::time::timeout(CLOSE_WAIT, settled).await;
        let target = tab.borrow().1.clone();
        if !target.is_empty() {
            let closed = cdp.send("Target.closeTarget", json!({ "targetId": target }), None);
            match tokio::time::timeout(CLOSE_WAIT, closed).await {
                Ok(Ok(_)) => {}
                Ok(Err(error)) => (self.log)("cannot close the sign-in tab", &error),
                Err(_) => (self.log)("cannot close the sign-in tab", NO_ANSWER),
            }
        }
        cdp.close();
        signed
    }
}

/// What the sign-in tab (`tab`: its session, its target) asks and tells.
fn listen(
    cdp: &Rc<Cdp>,
    login: Rc<Login>,
    tab: Rc<RefCell<(String, String)>>,
    navigating: Rc<Cell<bool>>,
    done: mpsc::UnboundedSender<Result<(), String>>,
    loaded: oneshot::Sender<()>,
) {
    let connection = Rc::downgrade(cdp);
    // the origins given the login, and the page's own answer once signed in: a 403 or 500 after the login is no way in
    let answered: RefCell<HashSet<String>> = RefCell::default();
    let status = Cell::new(0);
    let loaded = Cell::new(Some(loaded));
    let closed = done.clone();
    cdp.on_close(move || drop(closed.send(Err("browser closed".to_owned()))));
    cdp.listen(move |method, params, session| {
        let (own, target) = tab.borrow().clone();
        let Some(cdp) = connection.upgrade().filter(|_| !own.is_empty() && session == Some(own.as_str())) else {
            return;
        };
        let request = params.get("requestId").cloned().unwrap_or(Value::Null);
        let of_the_page = || text(params, "frameId") == target;
        let fail = |why: String| drop(done.send(Err(why)));
        match method {
            "Fetch.authRequired" => {
                let challenge = as_json(params.get("authChallenge").unwrap_or(&Value::Null));
                let answer = auth_answer(&login.url, challenge, &answered.borrow());
                let response = if answer == AuthAnswer::Login {
                    answered.borrow_mut().insert(text(challenge, "origin").to_owned());
                    json!({ "response": "ProvideCredentials", "username": login.username.expose(), "password": login.password.expose() })
                } else {
                    json!({ "response": "CancelAuth" })
                };
                drop(cdp.send("Fetch.continueWithAuth", json!({ "requestId": request, "authChallengeResponse": response }), session));
                if answer == AuthAnswer::Refused {
                    fail(REFUSED.to_owned());
                }
                if answer == AuthAnswer::Elsewhere {
                    let asking = if text(challenge, "source") == "Proxy" { "a proxy".to_owned() } else { text(challenge, "origin").to_owned() };
                    let site = Url::parse(&login.url).map(|site| site.origin().ascii_serialization()).unwrap_or_default();
                    fail(format!("{asking} asked for the login, not {site}: not given"));
                }
            }
            "Fetch.requestPaused" => {
                let (verdict, asked) = if text(params, "resourceType") == "Document" && of_the_page() {
                    ("Fetch.continueRequest", json!({ "requestId": request }))
                } else {
                    ("Fetch.failRequest", json!({ "requestId": request, "errorReason": "Aborted" }))
                };
                drop(cdp.send(verdict, asked, session));
            }
            "Network.responseReceived" if text(params, "type") == "Document" && of_the_page() => {
                let response = as_json(params.get("response").unwrap_or(&Value::Null));
                status.set(response.get("status").and_then(Value::as_u64).unwrap_or_default());
            }
            // not at Page.navigate's answer: Chrome may still be committing the page then, and ignores a close meanwhile
            "Page.loadEventFired" if navigating.get() => {
                if let Some(loaded) = loaded.take() {
                    let _ = loaded.send(());
                }
                let signed = !answered.borrow().is_empty();
                match status.get() {
                    status if signed && status >= 400 => fail(format!("the site took the login but answered {status}")),
                    _ if signed => drop(done.send(Ok(()))),
                    _ => fail("this page asked for no login (or this browser is signed in to it already): give the address of a page behind the password prompt".to_owned()),
                }
            }
            _ => {}
        }
    });
}
