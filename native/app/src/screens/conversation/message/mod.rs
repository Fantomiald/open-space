//! What can be done with a message (`src/command/MessageLayer.tsx`, `SelectionBubble.tsx`, `RewindDialog.tsx`,
//! `Quotes.tsx`): its buttons, its menu, a passage of it quoted. The menus and the dialogs are the `overlay` of the place.

mod bubble;
mod menu;
mod quotes;
mod rewind;
#[cfg(test)]
mod tests;

use rune::{Cx, El, Key, KeyEvent, Tx};
use snowkite_core::protocol::{PostKind, TeamPost};
use snowkite_core::state::rewind::goes_back;
use snowkite_core::state::thread::elements::{apart, brief};
use snowkite_core::state::thread::feed::{Item, author_name};
use snowkite_core::state::{Change, Kind, store};
use snowkite_core::words::t;

use crate::kit::Copied;
use crate::{Place, Snowkite};

pub use bubble::{into as into_bubble, pick, unpick};
pub use menu::{buttons, layer, leaving, turn_buttons};
pub use quotes::{THUMBNAIL, element_card, quotes};

/// The menu, the bubble or the dialog that is open.
#[derive(Default)]
pub struct Messages {
    // boxed: the whole of `Snowkite` is moved on the stack when a window starts
    picked: Option<Box<bubble::Picked>>,
    rewinding: Option<Box<rewind::Rewinding>>,
    /// the message whose "go back" has the choice in its menu, by the conversation and its id: what leaves with it fades
    lit: Option<String>,
    /// the button that says it copied
    copied: Box<(String, Copied)>,
    /// when Escape was last pressed in a field, on the window's clock
    escaped: Option<f64>,
}

/// The conversation a message is of.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    /// its field, where a quote goes: the session's id, or the draft of the pipeline
    pub field: &'a str,
    /// what it is called where a passage of it is quoted elsewhere
    pub name: &'a str,
    /// the session that can go back or be forked; none for what the agents of a pipeline say together
    pub session: Option<&'a str>,
    /// several people speak in it: a quote says whose words they are
    pub named: bool,
}

/// The same, for what outlives the drawing.
#[derive(Debug, Clone)]
struct Origin {
    field: String,
    name: String,
    session: Option<String>,
    named: bool,
}

impl From<Source<'_>> for Origin {
    fn from(of: Source) -> Self {
        Self { field: of.field.to_owned(), name: of.name.to_owned(), session: of.session.map(str::to_owned), named: of.named }
    }
}

/// A message, as it is copied, quoted or sent to another session.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub id: u64,
    pub author: String,
    pub mine: bool,
    /// its Markdown
    pub text: String,
}

impl Message {
    /// What was said in a conversation; none for what nobody said. `speaker`: the name of its session.
    pub fn of_item(item: &Item, speaker: &str) -> Option<Self> {
        let name = |author: &Option<String>| author_name(author.as_deref()).unwrap_or(speaker).to_owned();
        let (author, mine, text) = match &item.kind {
            Kind::User { text, .. } => (t().session.feed.you.to_owned(), true, apart(text).1),
            Kind::Assistant { author, text, .. } => (name(author), false, text.clone()),
            Kind::Peer { from, text, subagent } => (subagent.as_ref().map_or(from, |(_, name)| name).clone(), false, text.clone()),
            Kind::Files { author, caption, .. } => (name(author), false, caption.clone()),
            Kind::Artifact { author, title, url, .. } => (name(author), false, link(title, url)),
            _ => return None,
        };
        Some(Self { id: item.id, author, mine, text })
    }

    /// What was said in the room of a run. `me`: what the user is called there.
    pub fn of_post(post: &TeamPost, name_of: impl Fn(&str) -> String, me: &str) -> Option<Self> {
        let text = post.text.as_deref().filter(|text| !text.is_empty());
        let sent_back = post.kind == PostKind::SentBack;
        if !matches!(post.kind, PostKind::Say | PostKind::Message | PostKind::User) && !(sent_back && text.is_some()) {
            return None;
        }
        let mine = post.kind == PostKind::User || (sent_back && post.from.is_none());
        let to = post.members.iter().flatten().next().filter(|_| sent_back).map(|id| format!("@{} ", name_of(id))).unwrap_or_default();
        let page = || post.page.as_ref().map(|page| link(&page.title, &page.url)).unwrap_or_default();
        let author = if mine { me.to_owned() } else { name_of(post.from.as_deref().unwrap_or_default()) };
        Some(Self { id: post.id, author, mine, text: text.map_or_else(page, |text| format!("{to}{}", if mine { brief(text) } else { text.to_owned() })) })
    }
}

fn link(title: &str, url: &str) -> String {
    format!("[{}]({url})", if title.is_empty() { url } else { title })
}

/// The session of this id, when it can go back.
fn that_goes_back<'a>(app: &'a Snowkite, id: &str) -> Option<&'a snowkite_core::protocol::Session> {
    app.state.sessions().iter().find(|session| session.id == id && goes_back(session))
}

/// Another key than Escape: the next one is a first one again.
pub fn typing(app: &mut Snowkite) {
    app.messages.escaped = None;
}

/// Gives the keyboard to the field a quote was put over.
fn to_field(field: &str, tx: &mut Tx) {
    tx.focus_when_shown_in(format!("s-{field}"), "message", false);
}

impl Place for Messages {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        rewind::dialog(app, cx).or_else(|| bubble::bubble(app, cx))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Store(store::Change::Server) if !app.state.gone() => rewind::ask(app, tx),
            Change::Store(store::Change::Sessions) => rewind::forget(app),
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        let lit = tx.focused().filter(|_| app.menus.is_open()).and_then(|key| key.strip_prefix(menu::GO_BACK)).map(str::to_owned);
        let faded = std::mem::replace(&mut app.messages.lit, lit) != app.messages.lit;
        faded | bubble::left(app, tx) | app.messages.copied.1.poll(now)
    }

    /// Escape twice in the empty field of a session at rest offers to go back before the last message.
    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        event.key == Key::Escape && rewind::escaped(app, tx)
    }
}
