//! The web view of `desktop::claude_pages`, as this screen asks it: the tests stand here for claude.ai.

use std::sync::mpsc::Receiver;

use rune::{Cx, El, Tx};

use crate::Snowkite;
#[cfg(not(test))]
use crate::desktop::claude_pages as real;

/// Whose page, where: the account's store, and the panel it is in.
#[derive(Clone, Copy)]
pub(super) struct At<'a> {
    pub panel: &'a str,
    pub store: &'a str,
    pub url: &'a str,
}

/// The page; None where it cannot be shown, and it opens in the browser.
#[cfg(not(test))]
pub(super) fn page(app: &Snowkite, at: At, cx: &mut Cx<Snowkite>) -> Option<El> {
    real::page_for(app, at.panel, at.store, at.url, cx)
}

#[cfg(not(test))]
pub(super) fn problem(app: &Snowkite, at: At, cx: &mut Cx<Snowkite>) -> Option<String> {
    real::problem(app, at.panel, at.store, at.url, cx)
}

#[cfg(not(test))]
pub(super) fn again(app: &mut Snowkite, at: At, tx: &mut Tx) {
    real::retry(app, at.panel, at.store, at.url, tx);
}

#[cfg(not(test))]
pub(super) fn sign_out(app: &mut Snowkite, store: &str, tx: &mut Tx) {
    real::sign_out(app, store, tx);
}

/// Runs `script` in the page: its answer comes later, as JSON. None while there is no page to ask.
#[cfg(not(test))]
pub(super) fn ask(app: &Snowkite, at: At, script: &'static str, tx: &Tx) -> Option<Receiver<String>> {
    real::ask(app, at.panel, at.store, at.url, script, tx)
}

/// Back to the page's own address, after a sign-in that ended elsewhere.
#[cfg(not(test))]
pub(super) fn go_back(app: &Snowkite, at: At, tx: &Tx) {
    real::go_back(app, at.panel, at.store, at.url, tx);
}

#[cfg(test)]
pub(super) use stand_in::{again, ask, go_back, page, problem, sign_out};

#[cfg(test)]
pub(super) mod stand_in {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::mpsc::channel;

    use rune::el;
    use serde_json::json;

    use super::*;

    /// What claude.ai would do, by the store of the account that looks.
    #[derive(Default)]
    pub struct Claude {
        pub says: HashMap<String, (&'static str, &'static str, &'static str)>,
        /// why no web view can be made
        pub broken: Option<&'static str>,
        /// what was done, in turn
        pub done: Vec<String>,
    }

    std::thread_local!(static CLAUDE: RefCell<Claude> = RefCell::default());

    pub fn claude<R>(with: impl FnOnce(&mut Claude) -> R) -> R {
        CLAUDE.with_borrow_mut(with)
    }

    pub fn page(_: &Snowkite, at: At, _: &mut Cx<Snowkite>) -> Option<El> {
        claude(|claude| {
            let broken = claude.broken.is_some();
            if broken {
                claude.done.push(format!("browser {}", at.url));
            }
            (!broken).then(|| el().key(format!("web-{}", at.store)).w_full().grow(1.0).min_h(0.0))
        })
    }

    pub fn problem(_: &Snowkite, _: At, _: &mut Cx<Snowkite>) -> Option<String> {
        claude(|claude| claude.broken.map(str::to_owned))
    }

    pub fn again(_: &mut Snowkite, at: At, _: &mut Tx) {
        claude(|claude| claude.done.push(format!("again {}", at.store)));
    }

    pub fn sign_out(_: &mut Snowkite, store: &str, _: &mut Tx) {
        claude(|claude| claude.done.push(format!("out {store}")));
    }

    pub fn go_back(_: &Snowkite, at: At, _: &Tx) {
        claude(|claude| claude.done.push(format!("back {}", at.store)));
    }

    /// An account nothing is said of does not answer, as a page that is still coming.
    pub fn ask(_: &Snowkite, at: At, script: &'static str, _: &Tx) -> Option<Receiver<String>> {
        assert!(script.contains("frame-slot") && at.panel.starts_with("pages-"));
        let (state, org, title) = claude(|claude| claude.says.get(at.store).copied())?;
        let (send, answer) = channel();
        send.send(json!({ "state": state, "org": org, "title": title }).to_string()).expect("listened to");
        Some(answer)
    }
}
