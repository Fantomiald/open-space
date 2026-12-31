//! Files.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use shared::lists::paths::expand_home_path;
use shared::types::{ClientMessage, EditorKind, FileAction, FileOutcome, OpenTarget, OpenedFile, OwnMessage, PartialPreferences};
use tokio::sync::Mutex;
use tokio::task::{spawn_blocking, spawn_local};

use super::{Area, Asker};
use crate::app::hub::{Hub, Page};
use crate::files::explorer::file_mentions::PathFinder;
use crate::files::explorer::files::{change_files, file_at, list_folder, read_session_file, reveal_file, write_session_file};
use crate::files::explorer::journal::{delete_note, list_notes, read_note, rename_note, search_notes, write_note};
use crate::files::explorer::other_apps::other_apps;
use crate::files::guard::hidden::{closed_to_explorer, key_paths};
use crate::files::guard::paths::{resolve_allowed_directory, suggest_roots};
use crate::files::guard::system_folders::windows_known_folders;
use crate::i18n::st;
use crate::sessions::store::conversations::known_conversations;
use crate::terminal::desktop::{Shown, open_folder, open_in_editor};
use crate::web::http::SessionFile;

/// More than are offered: those outside the folders chosen are left out.
const RECENT_CONVERSATIONS: usize = 30;

fn allowed(hub: &Hub) -> Vec<PathBuf> {
    let config = hub.config();
    config.roots.iter().chain(&config.own_roots).cloned().collect()
}

/// The real folder a session's explorer works in: its own, as long as it stays among the allowed ones.
fn root(hub: &Hub, session_id: &str) -> Result<PathBuf, String> {
    let cwd = hub.app().and_then(|app| app.sessions.manager.folder_of(session_id)).ok_or_else(|| st().sessions.not_found.to_owned())?;
    resolve_allowed_directory(&cwd, &allowed(hub), &hub.home).ok_or_else(|| st().files.outside.to_owned())
}

fn closed(hub: &Hub, from_device: bool) -> impl Fn(&Path) -> bool + use<> {
    let data_dir = hub.config().data_dir.clone();
    let mut keys = key_paths(&data_dir);
    if let Some(app) = hub.app() {
        keys.extend(app.accounts.vault_file().map(|file| file.to_string_lossy().into_owned()));
    }
    closed_to_explorer(&data_dir, &keys, from_device)
}

pub struct Files {
    hub: Rc<Hub>,
    finder: PathFinder,
    note_changes: Mutex<()>,
}

impl Files {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone(), finder: PathFinder::new(Duration::from_secs(5)), note_changes: Mutex::new(()) }
    }

    fn folder(&self, session_id: &str, from: &Asker) -> Result<(PathBuf, impl Fn(&Path) -> bool + use<>), String> {
        Ok((root(&self.hub, session_id)?, closed(&self.hub, from.from_device)))
    }

    /// The real folder and file an editor opens, both among the allowed folders, and the line.
    fn opened(&self, session_id: &str, file: &OpenedFile, from: &Asker) -> Result<(String, String, Option<u32>), String> {
        let (own, closed) = self.folder(session_id, from)?;
        let root = match &file.root {
            Some(root) => resolve_allowed_directory(root, &allowed(&self.hub), &self.hub.home).ok_or_else(|| st().files.outside.to_owned())?,
            None => own,
        };
        let found = file_at(&root, &file.path, &closed).ok_or_else(|| st().files.outside.to_owned())?;
        Ok((root.to_string_lossy().into_owned(), found.to_string_lossy().into_owned(), file.line.map(|line| line.0 as u32)))
    }

    fn journal(&self) -> (String, PathBuf) {
        let folder = self.hub.settings.borrow().preferences.journal_folder.clone();
        let path = crate::base::config::resolve(&expand_home_path(&folder, &self.hub.home));
        (folder, path)
    }

    fn notes_message(&self) -> OwnMessage {
        let (folder, path) = self.journal();
        OwnMessage::Notes { folder, files: list_notes(&path) }
    }

    fn send_notes(&self, page: &Page) {
        self.hub.send(page, self.notes_message());
    }

    fn favorites_changed(&self, favorites: Vec<String>) -> Result<(), String> {
        let changes = PartialPreferences { favorite_notes: Some(favorites), ..PartialPreferences::default() };
        self.hub.settings.borrow_mut().update(changes, None).map_err(|error| error.to_string())?;
        if let Some(app) = self.hub.app() {
            app.accounts.preferences_changed();
        }
        Ok(())
    }

    /// A session's file, under `/files/`.
    pub fn web(&self) -> Option<SessionFile> {
        let hub = Rc::downgrade(&self.hub);
        Some(Box::new(move |session_id, relative, from_device| {
            let hub = hub.upgrade()?;
            let root = root(&hub, session_id).ok()?;
            let closed = closed(&hub, from_device);
            file_at(&root, relative, &closed)
        }))
    }
}

impl Area for Files {
    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        use ClientMessage as M;
        match message {
            M::SuggestRoots => {
                let home = PathBuf::from(&self.hub.home);
                // whoever starts the server may say where they are, which saves asking Windows
                let given = self.hub.env.get("OPEN_SPACE_KNOWN_FOLDERS").map(String::as_str);
                let known = if cfg!(windows) { Some(windows_known_folders(&home, given).await) } else { None };
                let suggestions = suggest_roots(&home, known.as_deref());
                self.hub.send(&from.page, OwnMessage::RootSuggestions { suggestions });
            }
            M::FindApps => {
                let (hub, page, home, env) = (self.hub.clone(), from.page.clone(), PathBuf::from(&self.hub.home), self.hub.env.clone());
                spawn_local(async move {
                    let place = home.clone();
                    let apps = spawn_blocking(move || other_apps(&place, &env, Path::new("/Applications"))).await.unwrap_or_default();
                    let (conversations, recent) = known_conversations(home, RECENT_CONVERSATIONS).await;
                    hub.send(&page, OwnMessage::OtherApps { apps, conversations, recent });
                });
            }
            M::ListFolder { session_id, folder } => {
                let (root, closed) = self.folder(&session_id, from)?;
                let entries = list_folder(&root, &folder, &closed);
                self.hub.send(&from.page, OwnMessage::Folder { session_id, folder, entries });
            }
            M::ReadFile { session_id, path } => {
                let (root, closed) = self.folder(&session_id, from)?;
                let file = read_session_file(&root, &path, &closed)?;
                self.hub.send(&from.page, OwnMessage::File { session_id, file, outcome: FileOutcome::Read });
            }
            M::WriteFile { session_id, path, text, version } => {
                let (root, closed) = self.folder(&session_id, from)?;
                let (saved, file) = write_session_file(&root, &path, &text, &version, &closed)?;
                let outcome = if saved { FileOutcome::Saved } else { FileOutcome::Conflict };
                self.hub.send(&from.page, OwnMessage::File { session_id, file, outcome });
            }
            M::FileAction { session_id, action } => {
                let (root, closed) = self.folder(&session_id, from)?;
                let new_file = match &action {
                    FileAction::NewFile { folder, name } => Some((folder.clone(), name.clone())),
                    _ => None,
                };
                for folder in change_files(&root, &action, None, &closed).await? {
                    let entries = list_folder(&root, &folder, &closed);
                    self.hub.send(&from.page, OwnMessage::Folder { session_id: session_id.clone(), folder, entries });
                }
                if let Some((folder, name)) = new_file {
                    let path = if folder.is_empty() { name } else { format!("{folder}/{name}") };
                    let file = read_session_file(&root, &path, &closed)?;
                    self.hub.send(&from.page, OwnMessage::File { session_id, file, outcome: FileOutcome::Read });
                }
            }
            M::RevealFile { session_id, path } => {
                let (root, closed) = self.folder(&session_id, from)?;
                reveal_file(&root, &path, &closed)?;
            }
            M::OpenIn { session_id, target, file } => {
                // the session's own folder, as the server knows it, never one from the page
                let folder = self.hub.app().and_then(|app| app.sessions.manager.folder_of(&session_id)).ok_or_else(|| st().terminal.no_folder.to_owned())?;
                let opened = file.map(|file| self.opened(&session_id, &file, from)).transpose()?;
                let (folder, shown) = match &opened {
                    Some((root, file, line)) => (root.as_str(), Some(Shown { file, line: *line })),
                    None => (folder.as_str(), None),
                };
                match target {
                    OpenTarget::Folder => open_folder(folder),
                    OpenTarget::Vscode => open_in_editor(folder, &EditorKind::Vscode, shown)?,
                    OpenTarget::Cursor => open_in_editor(folder, &EditorKind::Cursor, shown)?,
                    OpenTarget::Zed => open_in_editor(folder, &EditorKind::Zed, shown)?,
                    OpenTarget::Other(_) => unreachable!("the message parser refuses an unknown open target"),
                }
            }
            M::SearchText { id, query, session_id } => {
                let (root, closed) = self.folder(&session_id, from)?;
                let found = self.finder.search(&root, &query, &closed).await;
                self.hub.send(&from.page, OwnMessage::TextFound { id, session_id, query, matches: found.matches, more: found.more });
            }
            M::FindPaths { id, query, session_id, cwd, files_only, .. } => {
                let root = match session_id {
                    Some(session_id) => root(&self.hub, &session_id).ok(),
                    None => resolve_allowed_directory(&cwd.unwrap_or_default(), &self.hub.config().roots, &self.hub.home),
                };
                let paths = match root {
                    Some(root) if files_only => self.finder.find_files(&root, &query, &closed(&self.hub, from.from_device)).await,
                    Some(root) => self.finder.find(&root, &query, &closed(&self.hub, from.from_device)).await,
                    None => Vec::new(),
                };
                self.hub.send(&from.page, OwnMessage::Paths { id, query, paths });
            }
            M::Notes => self.send_notes(&from.page),
            M::ReadNote { name } => {
                let (_, folder) = self.journal();
                let note = read_note(&folder, &name)?;
                self.hub.send(&from.page, OwnMessage::Note { note, outcome: FileOutcome::Read });
            }
            M::WriteNote { name, text, version } => {
                let _change = self.note_changes.lock().await;
                let (_, folder) = self.journal();
                let (saved, note) = write_note(&folder, &name, &text, version.as_deref())?;
                let outcome = if saved { FileOutcome::Saved } else { FileOutcome::Conflict };
                self.hub.send(&from.page, OwnMessage::Note { note, outcome });
                self.send_notes(&from.page);
            }
            M::RenameNote { name, new_name } => {
                let _change = self.note_changes.lock().await;
                let (_, folder) = self.journal();
                rename_note(&folder, &name, &new_name)?;
                let favorites = self.hub.settings.borrow().preferences.favorite_notes.clone();
                if favorites.contains(&name) {
                    let favorites = favorites.into_iter().map(|favorite| if favorite == name { new_name.clone() } else { favorite }).collect();
                    self.favorites_changed(favorites)?;
                }
                self.send_notes(&from.page);
            }
            M::DeleteNote { name } => {
                let _change = self.note_changes.lock().await;
                let (_, folder) = self.journal();
                delete_note(&folder, &name, None).await?;
                let favorites = self.hub.settings.borrow().preferences.favorite_notes.clone();
                if favorites.contains(&name) {
                    self.favorites_changed(favorites.into_iter().filter(|favorite| favorite != &name).collect())?;
                }
                self.send_notes(&from.page);
            }
            M::SearchNotes { query } => {
                let (_, folder) = self.journal();
                let matches = search_notes(&folder, &query).await;
                self.hub.send(&from.page, OwnMessage::NoteMatches { query, matches });
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::app::App;
    use crate::app::hub::Started;
    use crate::base::config::load_config;
    use crate::base::environment::Environment;
    use crate::keys::app_port::AppPort;
    use crate::settings::agents::Agents;
    use crate::settings::crew::Crew;
    use crate::settings::preferences::Settings;
    use crate::web::security::{create_secret, loopback_policy};
    use tokio::task::LocalSet;

    /// the explorer closes an external vault file too
    #[tokio::test]
    async fn closes_the_external_vault_file() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let home = folder.path().to_string_lossy().into_owned();
                let vault = folder.path().join("elsewhere/vault.json");
                let env = Environment::from([
                    ("OFFICE_DIR".to_owned(), home.clone()),
                    ("OPEN_SPACE_VAULT".to_owned(), vault.to_string_lossy().into_owned()),
                    ("OPEN_SPACE_VAULT_STORAGE".to_owned(), "keychain".to_owned()),
                ]);
                let config = load_config(&env, &home, Path::exists);
                let settings = Settings::new(folder.path().join("settings.json"), home.clone());
                let (app_port, _) = AppPort::new(std::io::empty(), std::io::sink());
                let app = App::new(Started {
                    env,
                    home,
                    build: "dev".to_owned(),
                    dev: false,
                    config,
                    settings,
                    crew: Crew::new(folder.path().join("crew.json")),
                    agents: Agents::new(folder.path().join("agents.json")),
                    claude_defaults: serde_json::from_value(json!({ "current": {}, "outputStyles": [] })).unwrap(),
                    policy: loopback_policy(&[4848], create_secret()),
                    app_port: Some(app_port),
                });
                let closed = closed(&app.hub, false);
                assert!(closed(&vault), "the external vault is readable");
                assert!(!closed(&folder.path().join("ordinary.txt")));
            })
            .await;
    }

    async fn asker(app: &Rc<App>) -> (Asker, crate::app::tests::Screen) {
        let (page, screen) = crate::app::tests::page(app, crate::web::security::Principal::Master, false).await;
        (Asker { page, from_device: false }, screen)
    }

    /// a mention from a session that is gone finds nothing, with no error
    #[tokio::test]
    async fn a_mention_from_a_session_that_is_gone_finds_nothing() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let (from, mut screen) = asker(&app).await;
                let message = ClientMessage::FindPaths { id: 1.0.into(), query: "a".to_owned(), session_id: Some("gone".to_owned()), cwd: None, machine: None, files_only: false };
                app.files.handle(message, &from).await.expect("no error");
                let answer = screen.next().await;
                assert_eq!((&answer["t"], &answer["paths"]), (&json!("paths"), &json!([])));
            })
            .await;
    }

    /// opening the folder of a session that is gone says there is none
    #[tokio::test]
    async fn opening_what_has_no_folder_says_so() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let (from, _screen) = asker(&app).await;
                let message = ClientMessage::OpenIn { session_id: "gone".to_owned(), target: OpenTarget::Folder, file: None };
                assert_eq!(app.files.handle(message, &from).await.err().as_deref(), Some(st().terminal.no_folder));
            })
            .await;
    }
}
