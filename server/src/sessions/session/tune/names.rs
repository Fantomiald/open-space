//! The session's name, and the title Claude Code or another agent's titler gives it.

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use serde_json::json;
use tokio::task::spawn_local;

use super::{request, text_of};
use crate::base::text;
use crate::sessions::session::Session;

/// How much of the first message the title is made from, and how long the title may be, in UTF-16 units.
const TITLE_SOURCE: i64 = 4000;
const TITLE_LENGTH: i64 = 120;

impl Session {
    pub fn rename(&self, name: &str) {
        {
            let mut inner = self.set();
            inner.info.name = name.to_owned();
            inner.info.title = None;
            inner.info.title_draft = false;
            inner.info.named = true;
        }
        self.publish();
        self.follow_name();
    }

    /// Gives its running process the name it now has, so that other sessions reach it by it.
    fn follow_name(&self) {
        let Some(process) = self.live() else { return };
        let name = self.launch_name();
        if name == self.get().launched_name {
            return;
        }
        let generation = self.get().generation;
        let renamed = process.control(request(json!({ "subtype": "rename_session", "title": name })));
        let session = self.this.clone();
        spawn_local(async move {
            // refused: asked again at the next change of name
            if let (Ok(_), Some(session)) = (renamed.await, session.upgrade())
                && session.get().generation == generation
            {
                session.set().launched_name = name;
            }
        });
    }

    fn title_of(&self, message: &str) -> Option<LocalBoxFuture<'static, Option<String>>> {
        if self.get().info.provider.is_some() {
            return self.deps.titler().map(|titler| titler(message));
        }
        let process = self.live()?;
        let description = text::slice(message, 0, Some(TITLE_SOURCE));
        let answer = process.control(request(json!({ "subtype": "generate_session_title", "description": description, "persist": false })));
        Some(answer.map(|answer| answer.ok().map(|answer| text_of(&answer, "title"))).boxed_local())
    }

    pub(crate) fn ask_title(&self, message: &str) {
        if self.get().titling {
            return;
        }
        let Some(asked) = self.title_of(message) else { return };
        self.set().titling = true;
        let session = self.this.clone();
        spawn_local(async move {
            let answer = asked.await;
            if let Some(session) = session.upgrade() {
                session.titled(answer.as_deref().unwrap_or_default());
                session.set().titling = false;
            }
        });
    }

    /// The title asked for: kept unless the user named the session, or it got a title of its own meanwhile.
    fn titled(&self, answer: &str) {
        let title = text::slice(text::trim(answer), 0, Some(TITLE_LENGTH));
        {
            let mut inner = self.set();
            let own = inner.info.title.as_ref().is_some_and(|title| !title.is_empty()) && !inner.info.title_draft;
            if title.is_empty() || inner.info.named || own {
                return;
            }
            inner.info.title = Some(title);
            inner.info.title_draft = false;
        }
        self.publish();
        self.follow_name();
    }
}
