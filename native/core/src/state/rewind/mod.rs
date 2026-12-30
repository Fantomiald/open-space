//! Going back in a conversation, before a message or on from it in a new session, and what comes back in the field with
//! it: the `rewindPreview`, `returning`, `sentBack` and `returnedFiles` of `src/state/sessions.ts`. The events cut are
//! taken out of the thread by `rules/cuts.rs`.
//!
//! A menu calls [`State::go_back`], [`State::undo_back`] and [`State::fork_before`]; asking the last message again and
//! showing another answer are messages of their own (`Retry`, `ShowVersion`), for a session that [`goes_back`].

use std::collections::BTreeMap;

use super::desk::Desk;
use super::store::Store;
use super::{Effects, Item, Kind, State};
use crate::protocol::{ClientMessage, LogLevel, Message, Session};
use crate::rules::machines::machine_of;
use crate::rules::providers::{Capability, provider_can};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// what going back would take out is known
    Preview,
    /// the draft of this session was written from here: its field reads it again, with [`Rewind::take_files`]
    Field(String),
}

/// What was sent with a message, on the computer of its session.
#[derive(Debug, Clone, PartialEq)]
pub enum Attached {
    /// its name among the attachments
    Picture(String),
    /// `id`: among the uploads
    File { id: String, name: String },
}

/// A message of the user's, to be written again.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OwnMessage {
    pub text: String,
    pub attached: Vec<Attached>,
}

impl OwnMessage {
    /// None for what someone else said.
    pub fn of(item: &Item) -> Option<Self> {
        let Kind::User { text, images, files, .. } = &item.kind else { return None };
        let pictures = images.iter().cloned().map(Attached::Picture);
        let files = files.iter().map(|file| Attached::File { id: file.id.clone(), name: file.name.clone() });
        Some(Self { text: text.clone(), attached: pictures.chain(files).collect() })
    }
}

/// Whether a session can go back, be forked or be asked again: one alone, whose conversation is kept
/// (`goesBack`, `src/state/message-points.ts`).
pub fn goes_back(session: &Session) -> bool {
    let kept = if session.provider.is_some() { session.turns > 0 || session.pending_handoff.is_some() } else { session.resumable || session.fork_of.is_some() };
    session.team.is_none() && provider_can(session.provider.as_deref(), Capability::Duplicate) && (kept || session.provider_fork.is_some())
}

/// A message to put in a field once the session it is for is there.
struct Returning {
    session: String,
    message: OwnMessage,
    awaits: Awaits,
}

#[derive(PartialEq)]
enum Awaits {
    /// the session to have gone back, by another cut than this one
    Rewind(Option<u64>),
    /// a new session
    Fork,
}

/// What going back before a message would take out.
#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    pub session: String,
    pub before: u64,
    pub exchanges: u64,
    /// the files that would change; none when they cannot come back, and `why` says it
    pub files: Option<Vec<String>>,
    pub why: Option<String>,
}

#[derive(Default)]
pub struct Rewind {
    preview: Option<Preview>,
    returning: Option<Returning>,
    /// the message that came back last: the session it is in the field of, and its text
    sent_back: Option<(String, String)>,
    /// what was attached to it, by session, until its field attaches it again
    files: BTreeMap<String, Vec<Attached>>,
}

impl Rewind {
    /// The last one asked for, with `ClientMessage::PreviewRewind`: check it is of this session and this message.
    pub fn preview(&self) -> Option<&Preview> {
        self.preview.as_ref()
    }

    /// What to attach again in the field of a session, once.
    pub fn take_files(&mut self, session: &str) -> Vec<Attached> {
        self.files.remove(session).unwrap_or_default()
    }

    /// Asked before the store and the desk hear `message`: the session whose field takes the message that waits.
    pub(super) fn arrives(&self, message: &Message, store: &Store, desk: &Desk) -> Option<String> {
        let returning = self.returning.as_ref()?;
        let gone_back = |session: &Session| {
            let cut = session.rewound.as_ref().map(|rewound| rewound.cut);
            session.id == returning.session && cut.is_some() && returning.awaits != Awaits::Rewind(cut)
        };
        let told: &[Session] = match message {
            Message::Session { session } if returning.awaits == Awaits::Fork => {
                let new = !store.sessions().iter().any(|known| known.id == session.id);
                let there = session.machine.as_deref() == machine_of(&returning.session);
                return (new && there && desk.ui().awaiting_new).then(|| session.id.clone());
            }
            Message::Session { session } => std::slice::from_ref(&**session),
            Message::Hello { sessions, .. } | Message::Machine { sessions, .. } if returning.awaits != Awaits::Fork => sessions,
            _ => return None,
        };
        told.iter().find(|session| gone_back(session)).map(|session| session.id.clone())
    }

    /// `arrived`: what [`Self::arrives`] said of this message.
    pub(super) fn hear(&mut self, message: &Message, arrived: Option<String>, store: &mut Store, effects: &mut Effects) {
        if let Some(session) = arrived
            && let Some(Returning { message: OwnMessage { text, attached }, .. }) = self.returning.take()
        {
            let typed = store.drafts().read(&session).trim_end();
            let words = if typed.is_empty() || text.is_empty() { format!("{typed}{text}") } else { format!("{typed}\n\n{text}") };
            store.write_draft(&session, &words, effects);
            if !attached.is_empty() {
                self.files.insert(session.clone(), attached);
            }
            self.sent_back = Some((session.clone(), text));
            effects.changed(Change::Field(session));
        }
        match message {
            Message::RewindPreview { session_id, before, exchanges, files, why } => {
                self.preview = Some(Preview { session: session_id.clone(), before: *before, exchanges: *exchanges, files: files.clone(), why: why.clone() });
                effects.changed(Change::Preview);
            }
            // refused, by this computer or by the one asked
            Message::Toast { kind: LogLevel::Error, machine, .. } => {
                self.returning.take_if(|returning| machine.is_none() || machine.as_deref() == machine_of(&returning.session));
            }
            // whether a fork was made is not known: its message is for no other session
            Message::Hello { .. } => {
                self.returning.take_if(|returning| returning.awaits == Awaits::Fork);
            }
            Message::Forgotten { session_id } => {
                self.files.remove(session_id);
            }
            _ => {}
        }
    }
}

impl State {
    fn can_go_back(&self, session: &str) -> bool {
        self.sessions().iter().any(|known| known.id == session && goes_back(known))
    }

    /// Back before the message `before`, with the files of then or not. `message`: the user's own that comes back in
    /// the field. False, and nothing waits, when it could not be asked.
    pub fn go_back(&mut self, session: &str, before: u64, files: bool, message: Option<OwnMessage>) -> (bool, Effects) {
        self.edit(|state, effects| {
            let sent = state.can_go_back(session) && super::workspace::send(&ClientMessage::Rewind { session_id: session.to_owned(), before, files }, &state.store, effects);
            if sent {
                let cut = state.sessions().iter().find(|known| known.id == session).and_then(|known| known.rewound.as_ref()).map(|rewound| rewound.cut);
                state.rewind.returning = message.map(|message| Returning { session: session.to_owned(), message, awaits: Awaits::Rewind(cut) });
            }
            sent
        })
    }

    /// Brings back what going back took out, and takes the message out of the field when it is still as it came.
    pub fn undo_back(&mut self, session: &str) -> (bool, Effects) {
        self.edit(|state, effects| {
            if !super::workspace::send(&ClientMessage::UndoRewind { session_id: session.to_owned() }, &state.store, effects) {
                return false;
            }
            let typed = state.store.drafts().read(session).trim();
            if state.rewind.sent_back.take_if(|(of, text)| of == session && text.trim() == typed).is_some() {
                state.store.write_draft(session, "", effects);
                effects.changed(Change::Field(session.to_owned()));
            }
            true
        })
    }

    /// A new session that goes on from this one before the message `before` (none: as it is now), which opens once it
    /// is there. `message`: the user's own that waits in its field.
    pub fn fork_before(&mut self, session: &str, before: Option<u64>, message: Option<OwnMessage>) -> (bool, Effects) {
        if !self.can_go_back(session) {
            return (false, Effects::default());
        }
        let (sent, effects) = self.act(|desk| desk.fork(session, before));
        if sent {
            self.rewind.returning = message.map(|message| Returning { session: session.to_owned(), message, awaits: Awaits::Fork });
        }
        (sent, effects)
    }
}
