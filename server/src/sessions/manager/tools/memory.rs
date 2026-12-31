//! Settings > Memory: the notes of each project, read, corrected and deleted by the user.

use std::path::{Path, PathBuf};

use shared::lists::js::once;
use shared::types::OwnMessage;

use crate::git::worktrees::project_of;
use crate::sessions::manager::SessionManager;
use crate::sessions::store::shared_memory::{Places, correct_note, listed_notes, note_body, notes_folder, remove_note};
use crate::settings::accounts::main_config;

impl SessionManager {
    /// The folder of a project's notes, from the main account's config folder, to which the added ones link.
    fn notes_of_project(&self, project: &Path) -> PathBuf {
        let home = self.deps.home();
        let account = self.deps.accounts().and_then(|accounts| accounts.env("").ok()).unwrap_or_default();
        let config = main_config(&account, &home.to_string_lossy()).dir;
        notes_folder(&Places { config: &config, home: &home, own: &self.own_notes() }, project)
    }

    /// The projects of the sessions and of the user's folders that hold notes, those of the latest sessions first.
    fn projects_with_notes(&self) -> Vec<String> {
        let mut sessions = self.list();
        sessions.sort_by(|a, b| b.state_since.0.total_cmp(&a.state_since.0));
        let worked = sessions.into_iter().filter(|session| session.untrusted != Some(true)).map(|session| PathBuf::from(session.cwd));
        let folders = worked.chain(self.deps.config().roots.clone());
        let projects = once(folders.map(|folder| project_of(&folder).to_string_lossy().into_owned()));
        projects.into_iter().filter(|project| !listed_notes(&self.notes_of_project(Path::new(project))).is_empty()).collect()
    }

    /// The notes of a project, else of the first that has some.
    pub fn memory(&self, asked: Option<&str>) -> OwnMessage {
        let projects = self.projects_with_notes();
        let project = asked.map(str::to_owned).filter(|asked| projects.contains(asked)).or_else(|| projects.first().cloned());
        let notes = project.as_ref().map(|project| listed_notes(&self.notes_of_project(Path::new(project)))).unwrap_or_default();
        OwnMessage::Memory { projects, project, notes }
    }

    /// The folder of a project the page names: only one of those it was told of.
    fn known_notes(&self, project: &str) -> Option<PathBuf> {
        self.projects_with_notes().iter().any(|known| known == project).then(|| self.notes_of_project(Path::new(project)))
    }

    /// What a note says; None once it is gone.
    pub fn memory_note(&self, project: &str, name: &str) -> Option<OwnMessage> {
        let text = note_body(&self.known_notes(project)?, name)?;
        Some(OwnMessage::MemoryNote { project: project.to_owned(), name: name.to_owned(), text })
    }

    pub fn correct_memory(&self, project: &str, name: &str, text: &str) -> Result<(), String> {
        let Some(folder) = self.known_notes(project) else { return Ok(()) };
        correct_note(&folder, &self.notes_before(), name, text).map_err(|error| error.to_string())
    }

    pub fn delete_memory(&self, project: &str, name: &str) -> Result<(), String> {
        let Some(folder) = self.known_notes(project) else { return Ok(()) };
        remove_note(&folder, &self.notes_before(), name).map_err(|error| error.to_string())
    }
}
