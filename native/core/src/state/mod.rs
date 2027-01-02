//! What the window knows, one piece a folder. A piece is a struct with `hear(&Message)`: it changes only what the
//! message touches and says so in `Effects`, for the places to draw no more than that. Screens never write a
//! piece's fields: they call the functions here or in the piece.

pub mod accounts;
pub mod desk;
pub mod first_steps;
pub mod git;
pub mod layout;
pub mod list;
pub mod page_tour;
pub mod rewind;
pub mod simulator;
pub mod store;
pub mod swarm;
pub mod tabs;
pub mod teams;
pub mod thread;
pub mod tools;
pub mod tour_films;
pub mod workspace;

#[cfg(test)]
mod tests;

use serde_json::Value;

use crate::protocol::{Message, Mod, Session};
use thread::path_mentions::PathScope;

pub use thread::{Item, Kind, Row};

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
    pub git: git::Git,
    pub tools: tools::Tools,
    pub simulators: simulator::Simulators,
    pub rewind: rewind::Rewind,
}

macro_rules! changes {
    ($($piece:ident: $name:ident),*) => {
        /// What a message or a click changed. Each piece names its own changes, in its folder.
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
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

changes!(store: Store, layout: Layout, desk: Desk, thread: Thread, list: List, teams: Teams, accounts: Accounts, workspace: Workspace, git: Git, tools: Tools, simulator: Simulator, rewind: Rewind);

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
}

impl State {
    /// A message of the server, told to every piece.
    pub fn hear(&mut self, message: &Message) -> Effects {
        self.hear_all([message])
    }

    /// Messages heard together: what they change is told once, to be applied once.
    pub fn hear_all<'a>(&mut self, messages: impl IntoIterator<Item = &'a Message>) -> Effects {
        let mut effects = Effects::default();
        for message in messages {
            let before = self.desk.before(message, &self.store);
            let returns = self.rewind.arrives(message, &self.store, &self.desk);
            self.store.hear(message, &mut effects);
            self.layout.hear(message, &mut effects);
            desk::Click { desk: &mut self.desk, store: &mut self.store, effects: &mut effects }.hear(message, before);
            self.thread.hear(message, &mut effects);
            self.list.hear(message, &mut effects);
            let heard = effects.changes.len();
            self.teams.hear(message, &mut effects);
            let asked: Vec<Change> = effects.changes[heard..].to_vec();
            for change in asked {
                let mut desk = desk::Click { desk: &mut self.desk, store: &mut self.store, effects: &mut effects };
                match change {
                    Change::Teams(teams::Change::Launched(lead)) => desk.open_launched(&lead),
                    Change::Teams(teams::Change::LaunchRefused(team)) => desk.open_teams(true, Some(&team)),
                    _ => {}
                }
            }
            self.accounts.hear(message, &mut effects);
            let heard = effects.changes.len();
            self.workspace.hear(message, &self.store, &mut effects);
            if let Message::Browser { session_id, lane, browser } = message {
                let arrived = effects.changes[heard..].iter().any(|change| matches!(change, Change::Workspace(workspace::Change::Browser { arrived: true, .. })));
                desk::Click { desk: &mut self.desk, store: &mut self.store, effects: &mut effects }.browser_told(session_id, *lane, browser.is_some(), arrived);
            }
            self.git.hear(message, &self.store, &mut effects);
            self.tools.hear(message, &mut effects);
            self.simulators.hear(message, &mut effects);
            self.rewind.hear(message, returns, &mut self.store, &mut effects);
            self.follow(&mut effects);
        }
        // once, at the end: a backlog holds thousands of changes
        self.settle(&mut effects);
        effects
    }

    /// The connection is lost.
    pub fn lost(&mut self) -> Effects {
        let mut effects = Effects::default();
        self.store.lost(store::Connection::Stopped, &mut effects);
        self.workspace.lost(&self.store, &mut effects);
        self.git.follow(&self.store, &mut effects);
        self.settle(&mut effects);
        effects
    }

    /// The server answers and no longer takes the pair link.
    pub fn refused(&mut self) -> Effects {
        let mut effects = Effects::default();
        self.store.lost(store::Connection::Unpaired, &mut effects);
        self.workspace.lost(&self.store, &mut effects);
        self.git.follow(&self.store, &mut effects);
        self.settle(&mut effects);
        effects
    }

    pub fn load_earlier(&mut self, session: &str) -> Effects {
        let mut effects = Effects::default();
        self.store.load_earlier(session, &mut effects);
        self.settle(&mut effects);
        effects
    }

    /// The user is looking at this session (`here`: they are at the computer).
    pub fn mark_seen(&mut self, id: &str, here: bool) -> Effects {
        let mut effects = Effects::default();
        self.store.mark_seen(id, here, false, &mut effects);
        self.settle(&mut effects);
        effects
    }

    /// Keeps what is typed in a session's field and not sent.
    pub fn write_draft(&mut self, id: &str, words: &str) -> Effects {
        let mut effects = Effects::default();
        self.store.write_draft(id, words, &mut effects);
        // what is written in keeps its tab
        if !words.trim().is_empty() && effects.changes.contains(&store::Change::Drafts.into()) {
            desk::Click { desk: &mut self.desk, store: &mut self.store, effects: &mut effects }.keep_tab(id);
        }
        self.settle(&mut effects);
        effects
    }

    /// Brings the logs and their rows up to what the windows draw and what was heard.
    fn follow(&mut self, effects: &mut Effects) {
        self.store.keep(&self.desk.logs_kept(), effects);
        self.thread.follow(&self.store, effects);
    }

    /// What was said in a session's conversation, by anyone.
    #[cfg(test)]
    pub(crate) fn said(&self, session: &str) -> Vec<&str> {
        self.rows(session)
            .iter()
            .filter_map(|row| match row {
                Row::Item(at) => match &self.items(session)[*at].kind {
                    Kind::Assistant { text, .. } => Some(text.as_str()),
                    _ => None,
                },
                _ => None,
            })
            .collect()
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

    /// The items the entries of a session point into.
    pub fn items(&self, session: &str) -> &[Item] {
        self.thread.items(session)
    }

    /// Asks the server for the files and folders "@" offers in `scope`.
    pub fn ask_paths(&mut self, scope: &PathScope, query: &str) -> Effects {
        let mut effects = Effects::default();
        self.thread.paths.ask(scope, query, false, &mut effects);
        effects
    }

    /// Asks the server for the files of `scope` alone, by their name.
    pub fn ask_files(&mut self, scope: &PathScope, query: &str) -> Effects {
        let mut effects = Effects::default();
        self.thread.paths.ask(scope, query, true, &mut effects);
        effects
    }

    /// The text of the message being written, until its `say` replaces it.
    pub fn writing(&self, session: &str) -> Option<&str> {
        self.store.writing(session)
    }

    pub fn gone(&self) -> bool {
        self.store.gone()
    }
}
