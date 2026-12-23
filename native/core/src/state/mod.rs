//! What the window knows, one piece a folder. A piece is a struct with `hear(&Message)`: it changes only what the
//! message touches and says so in `Effects`, for the places to draw no more than that. Screens never write a
//! piece's fields: they call the functions here or in the piece.

pub mod accounts;
pub mod desk;
pub mod layout;
pub mod list;
pub mod store;
pub mod teams;
pub mod thread;
pub mod workspace;

#[cfg(test)]
mod tests;

use serde_json::Value;

use crate::protocol::{Message, Mod, Session};

pub use thread::Row;

/// Everything, one for all the windows.
#[derive(Default)]
pub struct State {
    pub store: store::Store,
    pub layout: layout::Layout,
    pub desk: desk::Desk,
    pub thread: thread::Threads,
    pub list: list::List,
    pub teams: teams::Teams,
    pub accounts: accounts::Accounts,
    pub workspace: workspace::Workspace,
}

macro_rules! changes {
    ($($piece:ident: $name:ident),*) => {
        /// What a message or a click changed. Each piece names its own changes, in its folder.
        #[derive(Debug, Clone, PartialEq)]
        pub enum Change {
            $($name($piece::Change)),*
        }
        $(impl From<$piece::Change> for Change {
            fn from(change: $piece::Change) -> Self {
                Self::$name(change)
            }
        })*
    };
}

changes!(store: Store, layout: Layout, desk: Desk, thread: Thread, list: List, teams: Teams, accounts: Accounts, workspace: Workspace);

#[derive(Debug, Default, PartialEq)]
pub struct Effects {
    pub changes: Vec<Change>,
    /// what to tell the server
    pub send: Vec<Value>,
}

impl Effects {
    pub fn changed(&mut self, change: impl Into<Change>) {
        self.changes.push(change.into());
    }

    /// Each change once, however many of the messages heard together say it.
    fn once(&mut self) {
        let mut at = 0;
        while at < self.changes.len() {
            if self.changes[..at].contains(&self.changes[at]) {
                self.changes.remove(at);
            } else {
                at += 1;
            }
        }
    }
}

impl State {
    /// A message of the server, told to every piece.
    pub fn hear(&mut self, message: &Message) -> Effects {
        let mut effects = Effects::default();
        self.hear_into(message, &mut effects);
        effects
    }

    /// One of several messages heard together: `effects` gathers what they change, to be applied once.
    pub fn hear_into(&mut self, message: &Message, effects: &mut Effects) {
        self.store.hear(message, effects);
        self.layout.hear(message, effects);
        self.desk.hear(message, &self.store, effects);
        self.thread.hear(message, effects);
        self.list.hear(message, effects);
        self.teams.hear(message, effects);
        self.accounts.hear(message, effects);
        self.workspace.hear(message, effects);
        self.follow(effects);
        effects.once();
    }

    /// The connection is lost.
    pub fn lost(&mut self) -> Effects {
        let mut effects = Effects::default();
        self.store.lost(store::Connection::Stopped, &mut effects);
        effects
    }

    /// The server answers and no longer takes the pair link.
    pub fn refused(&mut self) -> Effects {
        let mut effects = Effects::default();
        self.store.lost(store::Connection::Unpaired, &mut effects);
        effects
    }

    /// The user is looking at this session (`here`: they are at the computer).
    pub fn mark_seen(&mut self, id: &str, here: bool) -> Effects {
        let mut effects = Effects::default();
        self.store.mark_seen(id, here, &mut effects);
        effects
    }

    /// Keeps what is typed in a session's field and not sent.
    pub fn write_draft(&mut self, id: &str, words: &str) -> Effects {
        let mut effects = Effects::default();
        self.store.write_draft(id, words, &mut effects);
        effects
    }

    /// Shows a session in the place of the one that has the keyboard.
    pub fn show(&mut self, id: &str) -> Effects {
        self.desk_did(|desk, effects| desk.show(id, effects))
    }

    /// Shows a session beside those already there.
    pub fn show_beside(&mut self, id: &str) -> Effects {
        self.desk_did(|desk, effects| desk.show_beside(id, effects))
    }

    pub fn close(&mut self, id: &str) -> Effects {
        self.desk_did(|desk, effects| desk.close(id, effects))
    }

    fn desk_did(&mut self, act: impl FnOnce(&mut desk::Desk, &mut Effects)) -> Effects {
        let mut effects = Effects::default();
        act(&mut self.desk, &mut effects);
        self.follow(&mut effects);
        effects
    }

    /// Brings the logs and their rows up to what the windows draw and what was heard.
    fn follow(&mut self, effects: &mut Effects) {
        self.store.keep(self.desk.held(), effects);
        self.thread.follow(&self.store, effects);
    }

    pub fn sessions(&self) -> &[Session] {
        self.store.sessions()
    }

    pub fn mods(&self) -> &[Mod] {
        self.store.mods()
    }

    /// The session that has the keyboard.
    pub fn opened(&self) -> Option<&str> {
        self.desk.focused()
    }

    pub fn rows(&self, session: &str) -> &[Row] {
        self.thread.rows(session)
    }

    /// The text of the message being written, until its `say` replaces it.
    pub fn writing(&self, session: &str) -> Option<&str> {
        self.store.writing(session)
    }

    pub fn gone(&self) -> bool {
        self.store.gone()
    }
}
