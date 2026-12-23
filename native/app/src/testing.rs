//! What the tests of the places share: the whole window, headless, on news the test gives.

use atrium_core::net::link::{Link, News, Outbox};
use atrium_core::protocol;
use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::Value;

use crate::{Atrium, app};

/// The whole window on news the test gives, with `outbox` as its way out.
pub struct Window {
    pub rt: Runtime<Atrium>,
}

impl Window {
    pub fn new(outbox: Outbox) -> Self {
        let (_, news) = unbounded();
        let mut rt = app(Atrium::new(outbox, news, None, None)).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        Self { rt }
    }

    /// The server says `message`, then is gone; returns once the window has drawn both.
    ///
    /// Given to the window directly: through the news thread, a second call found the server already gone and
    /// could return before its message had arrived.
    pub fn hears(&mut self, message: &Value) {
        let message = protocol::parse(&message.to_string()).expect("a message");
        self.rt.update(|app, tx| {
            app.hear(News::Message(Box::new(message)), tx);
            app.hear(News::Gone, tx);
        });
        self.frame();
    }

    pub fn frame(&mut self) {
        self.rt.frame(1.0 / 60.0);
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    pub fn key(&mut self, key: Key, shift: bool) {
        self.rt.key(KeyEvent { key, mods: Mods { shift, ..Mods::default() } });
        self.frame();
    }

    /// The names the accessibility tree gives to what has `role`.
    pub fn names(&self, role: &str) -> Vec<String> {
        fn walk(node: &Value, role: &str, names: &mut Vec<String>) {
            if node["role"] == role {
                names.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            for child in node["children"].as_array().into_iter().flatten() {
                walk(child, role, names);
            }
        }
        let mut names = vec![];
        walk(&serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree"), role, &mut names);
        names
    }

    pub fn opened(&self) -> Option<&str> {
        self.rt.state.state.opened()
    }
}

/// An outbox with no server behind it.
pub fn nowhere() -> (Outbox, futures::channel::mpsc::UnboundedReceiver<News>) {
    atrium_core::net::link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"))
}
