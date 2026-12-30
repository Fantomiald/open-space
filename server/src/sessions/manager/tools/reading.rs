//! What is read from disk for the list: the folders, what a session changed, the conversations not open yet.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use shared::types::{Conversation, SessionChanges};

use super::desktop;
use crate::base::now_ms;
use crate::files::explorer::recent_folders::{last_conversation_times, most_recent_first};
use crate::files::guard::paths::{list_project_directories, resolve_allowed_directory};
use crate::git::changes::{SessionFiles, logged_files, session_changes};
use crate::i18n::st;
use crate::sessions::manager::SessionManager;
use crate::sessions::store::conversations::{Reach, SearchLimits, list_conversations, search_conversations};

/// How many project folders are listed at most.
const DIRECTORY_LIMIT: usize = 1000;

impl SessionManager {
    /// The project folders, those a conversation was held in last first.
    pub async fn directories(&self) -> Vec<String> {
        let listed = list_project_directories(&self.deps.config().roots, DIRECTORY_LIMIT);
        let directories: Vec<String> = listed.iter().map(|folder| folder.to_string_lossy().into_owned()).collect();
        let times = last_conversation_times(&directories, &self.deps.home(), now_ms(), cfg!(windows)).await;
        most_recent_first(&directories, |directory| times.get(directory).copied())
    }

    /// What a session changed in its files.
    pub async fn changes(&self, id: &str) -> Result<SessionChanges, String> {
        let info = self.session(id)?.snapshot();
        // a session that ran on an agent has its edits in Snowkite's log only
        let ran_on_agent = info.provider.is_some() || info.provider_conversations.is_some();
        let logged = if ran_on_agent { logged_files(&self.read_log(id, 0.0).await.events, &info.cwd) } else { Vec::new() };
        let home = self.deps.home();
        let asked = SessionFiles {
            cwd: &info.cwd,
            session_id: info.conversation_id.as_deref().unwrap_or(id),
            home: &home,
            base: info.worktree.as_ref().map(|worktree| worktree.base.as_str()),
            logged: &logged,
        };
        let (roots, home_text) = (self.roots(), home.to_string_lossy().into_owned());
        Ok(session_changes(&asked, |directory| resolve_allowed_directory(&directory.to_string_lossy(), &roots, &home_text).is_some()).await)
    }

    /// The Claude Code conversations of an allowed folder that are not open here yet; with `query`, those that contain its
    /// words. `called_off`: set once nobody waits for the answer any more.
    pub async fn conversations(&self, directory: &str, query: Option<&str>, everywhere: bool, called_off: Arc<AtomicBool>) -> Result<Vec<Conversation>, String> {
        let cwd = self.allowed(directory).ok_or_else(|| st().sessions.outside_roots.to_owned())?;
        let open: HashSet<String> = self
            .all()
            .iter()
            .flat_map(|session| {
                // what a session left by going back is not one more conversation to resume
                let left = session.snapshot().left_conversations.unwrap_or_default();
                let agents = session.snapshot().provider_conversations.unwrap_or_default();
                let agents: Vec<String> = agents.iter().map(|(_, id)| id.clone()).collect();
                left.into_iter().chain(agents).chain([session.conversation_id()])
            })
            .collect();
        let home = self.deps.home();
        let codex = self.deps.agents_ready().iter().any(|ready| ready == "codex");
        let reach = Reach { cwd, everywhere: everywhere.then(|| self.roots()), codex };
        let found = match query.filter(|query| !query.is_empty()) {
            Some(query) => {
                let tags = self.state.borrow().conversation_tags.all();
                let limits = SearchLimits { called_off, ..Default::default() };
                search_conversations(reach, query.to_owned(), open, home.clone(), tags, limits).await.map_err(|_| String::new())?
            }
            None => list_conversations(reach, open, home.clone()).await,
        };
        let archived = tokio::task::spawn_blocking(move || desktop::archived(&home)).await.unwrap_or_default();
        let state = self.state.borrow();
        Ok(found
            .into_iter()
            .filter(|conversation| conversation.cwd.as_deref().is_none_or(|cwd| self.allowed(cwd).is_some()))
            .map(|mut conversation| {
                if let Some(title) = state.conversation_tags.title(&conversation.id) {
                    (conversation.title, conversation.name) = (title.to_owned(), None);
                }
                conversation.tags = state.conversation_tags.get(&conversation.id).cloned().or(conversation.tags);
                if archived.contains(&conversation.id) {
                    conversation.archived = Some(true);
                }
                conversation
            })
            .collect())
    }

    /// The branch the Claude Desktop session of a conversation started from, or "".
    pub(crate) async fn desktop_source_branch(&self, id: &str) -> String {
        let (conversation, home) = (id.to_owned(), self.deps.home());
        tokio::task::spawn_blocking(move || desktop::source_branch(&conversation, &home)).await.unwrap_or_default()
    }
}
