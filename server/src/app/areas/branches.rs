//! Branches: what a folder has in git, the branch of a session merged, asked for review or dropped, and the cleaning
//! panel (server/index.ts). The questions of the usage limits are answered by the sessions.

use std::rc::Rc;

use shared::types::{BranchAction, ClientMessage, OwnMessage, ToastKind};

use super::{Area, Asker};
use crate::app::hub::Hub;

pub struct Branches {
    hub: Rc<Hub>,
}

impl Branches {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }
}

impl Area for Branches {
    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        use ClientMessage as M;
        let Some(app) = self.hub.app() else { return Ok(Some(message)) };
        let manager = &app.sessions.manager;
        let reply = |message| self.hub.send(&from.page, message);
        match message {
            M::FolderInfo { cwd, .. } => {
                let repo = manager.folder_info(&cwd).await;
                reply(OwnMessage::FolderInfo { cwd, repo });
            }
            M::Branch { session_id, action } => match action {
                BranchAction::Merge => manager.merge_branch(&session_id, false).await?,
                BranchAction::Pr => manager.pull_request(&session_id)?,
                BranchAction::Discard => manager.discard_branch(&session_id).await?,
                BranchAction::Refresh => manager.refresh_branch(&session_id).await,
                BranchAction::Dismiss => manager.dismiss_merge(&session_id)?,
                BranchAction::Other(_) => {}
            },
            M::Branches { cwd, .. } => {
                let (root, branches) = manager.branches(&cwd).await?;
                reply(OwnMessage::Branches { cwd, root, branches, failed: None });
            }
            M::CleanBranches { cwd, branches: chosen, .. } => {
                // the panel waits for this answer: it comes even when the cleaning failed as a whole
                let failed = manager.clean_branches(&cwd, &chosen).await.unwrap_or_else(|text| {
                    reply(OwnMessage::Toast { kind: ToastKind::Error, text, r#ref: None });
                    let name = |branch: String, folder: Option<String>| if branch.is_empty() { folder.unwrap_or_default() } else { branch };
                    chosen.into_iter().map(|row| name(row.branch, row.folder)).collect()
                });
                let (root, branches) = manager.branches(&cwd).await?;
                reply(OwnMessage::Branches { cwd, root, branches, failed: Some(failed).filter(|failed| !failed.is_empty()) });
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;
    use std::process::Command;
    use std::rc::Rc;

    use serde_json::{Value, json};

    use crate::app::App;
    use crate::app::areas::terminal::tests::{on_a_session, screen};
    use crate::app::hub::Page;
    use crate::i18n::st;

    fn git(folder: &Path, args: &[&str]) {
        let status = Command::new("git").args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(folder).status().unwrap();
        assert!(status.success(), "git {args:?}");
    }

    /// A repository on `main` with one commit and a branch already merged into it.
    fn repository(folder: &Path) {
        git(folder, &["init", "-q", "-b", "main"]);
        git(folder, &["commit", "-q", "--allow-empty", "-m", "start"]);
        git(folder, &["branch", "os/done"]);
        // the panel lists the branches Atrium made only
        git(folder, &["config", "branch.os/done.openspace-base", "main"]);
    }

    fn say(app: &Rc<App>, page: &Rc<Page>, message: Value) {
        app.hear(page, message.to_string());
    }

    #[tokio::test]
    async fn a_page_is_told_whether_a_folder_is_in_git_and_what_branches_it_has() {
        on_a_session(|app, work| async move {
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "folderInfo", "cwd": work }));
            assert_eq!(screen.next().await, json!({ "t": "folderInfo", "cwd": work, "repo": null }));
            repository(&work);
            say(&app, &page, json!({ "t": "folderInfo", "cwd": work }));
            assert_eq!(screen.next().await["repo"]["branch"], "main");
            say(&app, &page, json!({ "t": "branches", "cwd": work }));
            let told = screen.next().await;
            assert_eq!((&told["t"], &told["root"]), (&json!("branches"), &json!(work)));
            assert!(told["branches"].as_array().unwrap().iter().any(|row| row["branch"] == "os/done"), "{told}");
        })
        .await;
    }

    #[tokio::test]
    async fn the_branches_checked_are_removed_and_the_list_told_again() {
        on_a_session(|app, work| async move {
            repository(&work);
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "branches", "cwd": work }));
            let row = screen.next().await["branches"].as_array().unwrap().iter().find(|row| row["branch"] == "os/done").unwrap().clone();
            say(&app, &page, json!({ "t": "cleanBranches", "cwd": work, "branches": [{ "branch": "os/done", "folder": row["folder"], "head": row["head"], "dirty": 0 }] }));
            let told = screen.next().await;
            assert!(!told["branches"].to_string().contains("os/done"), "{told}");
            assert!(told.get("failed").is_none(), "{told}");
        })
        .await;
    }

    #[tokio::test]
    async fn what_git_cannot_do_is_said_to_the_page_that_asked() {
        on_a_session(|app, _| async move {
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "branch", "sessionId": "nobody", "action": "merge" }));
            let toast = screen.next().await;
            assert_eq!((&toast["t"], &toast["kind"]), (&json!("toast"), &json!("error")));
            // outside the folders of the sessions: the panel hears why, never a list
            say(&app, &page, json!({ "t": "cleanBranches", "cwd": "/", "branches": [{ "branch": "os/x", "folder": null, "head": "a".repeat(40), "dirty": 0 }] }));
            for _ in 0..2 {
                assert_eq!(screen.next().await["text"], st().sessions.outside_roots);
            }
        })
        .await;
    }
}
