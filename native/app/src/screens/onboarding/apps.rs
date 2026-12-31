//! What the other coding apps of this computer hold, offered at the first start, and what is taken of it.

use std::collections::BTreeSet;
use std::path::Path;

use rune::Tx;
use snowkite_core::protocol::{ClientMessage, Conversation, ConversationCounts, CustomStyle, FoundServer, OtherApp};
use snowkite_core::words::t;

use super::setup::{self, Draft};
use crate::Snowkite;
use crate::theme::files;

/// The name of the theme taken from another app, where a style of Snowkite has its own.
pub const OWN: &str = "own";
pub const AGENTS: &str = "agents";

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Theme,
    Projects,
    Servers,
    Conversations,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Projects => "projects",
            Self::Servers => "servers",
            Self::Conversations => "conversations",
        }
    }
}

/// The theme of another app, as a style of Snowkite.
#[derive(Clone, PartialEq)]
pub struct Theme {
    pub app: String,
    pub app_name: String,
    pub name: String,
    pub colors: CustomStyle,
}

#[derive(Default)]
pub struct Others {
    apps: Vec<OtherApp>,
    themes: Vec<Theme>,
    conversations: ConversationCounts,
    pub recent: Vec<Conversation>,
    pub servers: Vec<FoundServer>,
}

pub struct Part {
    pub kind: Kind,
    /// what the line of the app says of it
    pub said: String,
    /// what its own line says at its right
    pub detail: String,
}

pub struct Offer {
    pub id: String,
    pub name: String,
    pub parts: Vec<Part>,
}

impl Offer {
    pub fn key(&self, kind: Kind) -> String {
        format!("{}.{}", self.id, kind.key())
    }

    pub fn keys(&self) -> Vec<String> {
        self.parts.iter().map(|part| self.key(part.kind)).collect()
    }
}

impl Others {
    pub fn new(apps: Vec<OtherApp>, conversations: ConversationCounts, recent: Vec<Conversation>, servers: Vec<FoundServer>) -> Self {
        let read = |app: &OtherApp| {
            let theme = app.theme.as_ref()?;
            let (_, colors) = files::read(&theme.text, &theme.name)?;
            Some(Theme { app: app.id.clone(), app_name: app.name.clone(), name: theme.name.clone(), colors })
        };
        let themes = apps.iter().filter_map(read).collect();
        Self { apps, themes, conversations, recent, servers }
    }

    fn servers_of(&self, app: &str) -> Vec<&FoundServer> {
        self.servers.iter().filter(|server| server.from.strip_prefix("acp-") == Some(app)).collect()
    }

    pub fn offers(&self) -> Vec<Offer> {
        let words = &t().onboarding.apps;
        let of_app = |app: &OtherApp| {
            let theme = self.themes.iter().find(|theme| theme.app == app.id);
            let theme = theme.map(|theme| Part { kind: Kind::Theme, said: (words.theme)(&theme.name), detail: theme.name.clone() });
            let projects = app.projects.len();
            let projects = (projects > 0).then(|| Part { kind: Kind::Projects, said: (words.projects)(projects as f64), detail: projects.to_string() });
            let servers = self.servers_of(&app.id);
            let names = servers.iter().map(|server| server.name.as_str()).collect::<Vec<_>>().join(", ");
            let servers = (!servers.is_empty()).then(|| Part { kind: Kind::Servers, said: (words.servers)(servers.len() as f64), detail: names });
            Offer { id: app.id.clone(), name: app.name.clone(), parts: [theme, projects, servers].into_iter().flatten().collect() }
        };
        let count = self.conversations.claude + self.conversations.codex;
        let agents = (count > 0 && !self.recent.is_empty()).then(|| {
            let part = Part { kind: Kind::Conversations, said: (words.conversations)(count as f64), detail: count.to_string() };
            Offer { id: AGENTS.to_owned(), name: words.agents.to_owned(), parts: vec![part] }
        });
        self.apps.iter().map(of_app).filter(|offer| !offer.parts.is_empty()).chain(agents).collect()
    }

    /// The first theme that is not left.
    pub fn theme(&self, left: &BTreeSet<String>) -> Option<&Theme> {
        self.themes.iter().find(|theme| !left.contains(&format!("{}.theme", theme.app)))
    }

    fn projects(&self, left: &BTreeSet<String>) -> impl Iterator<Item = &str> {
        self.apps.iter().filter(|app| !left.contains(&format!("{}.projects", app.id))).flat_map(|app| app.projects.iter().map(String::as_str))
    }
}

/// A user's whole folder, too wide for the agents.
fn is_home(folder: &Path) -> bool {
    folder.parent().is_none_or(|around| around.parent().is_none() || around.file_name().is_some_and(|name| name == "Users" || name == "home"))
}

/// The folders that let the agents into `projects`: one of `known` that holds them, else the folder they are in.
pub fn roots_of<'a>(projects: impl Iterator<Item = &'a str>, known: &[String]) -> Vec<String> {
    let mut roots: Vec<String> = Vec::new();
    for project in projects {
        let holds = |root: &String| Path::new(project).starts_with(root);
        if roots.iter().any(holds) {
            continue;
        }
        let own = || {
            let project = Path::new(project);
            project.parent().filter(|parent| !is_home(parent)).unwrap_or(project).to_string_lossy().into_owned()
        };
        let root = known.iter().find(|root| holds(root)).cloned().unwrap_or_else(own);
        roots.retain(|one| !Path::new(one).starts_with(&root));
        roots.push(root);
    }
    roots
}

pub fn flip(app: &mut Snowkite, keys: &[String], on: bool, tx: &mut Tx) {
    setup::edit(app, tx, |draft| {
        for key in keys {
            if on {
                draft.left.remove(key);
            } else {
                draft.left.insert(key.clone());
            }
        }
        draft.taken = false;
    });
}

/// Whether something is left to take.
pub fn takes(others: &Others, draft: &Draft) -> bool {
    others.offers().iter().flat_map(Offer::keys).any(|key| !draft.left.contains(&key))
}

/// Takes what is ticked: the folders and the theme in what is being chosen, the servers at once.
pub fn take(app: &mut Snowkite, tx: &mut Tx) {
    let Some(draft) = &app.onboarding.setup.draft else { return };
    let (others, left) = (&app.onboarding.setup.others, draft.left.clone());
    let known: Vec<String> = app.state.store.root_suggestions().unwrap_or_default().iter().filter(|folder| folder.projects > 0).map(|folder| folder.path.clone()).collect();
    let roots = roots_of(others.projects(&left), &known);
    let look = others.theme(&left).map(|_| OWN.to_owned());
    // only those offered: an agent's own are its business
    let servers: Vec<_> = others.apps.iter().filter(|app| !left.contains(&format!("{}.servers", app.id))).flat_map(|app| others.servers_of(&app.id)).cloned().collect();
    setup::edit(app, tx, |draft| {
        for root in roots {
            for folders in [&mut draft.added, &mut draft.roots] {
                if !folders.contains(&root) {
                    folders.push(root.clone());
                }
            }
        }
        if let Some(look) = look {
            draft.look = look;
        } else if draft.look == OWN {
            super::look::CLASSIC.clone_into(&mut draft.look);
        }
        draft.taken = true;
    });
    for FoundServer { from, name, .. } in servers {
        setup::send(app, &ClientMessage::ImportServer { from, name }, tx);
    }
}
