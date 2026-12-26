//! The commands typed with "!", and those Claude Code left running in the background.

use std::path::Path;

use serde_json::json;
use shared::types::{Num, OfficeEvent};
use tokio::sync::watch;

use super::request;
use crate::agents::specs::limit_question::random_id;
use crate::base::text;
use crate::i18n::st;
use crate::sessions::session::{RunningShell, Session};

/// Kept of what a command wrote, in the thread: its end.
const SHOWN_OUTPUT: usize = 20_000;

impl Session {
    /// Runs a command typed with "!" in the session's folder, without Claude, and shows it with its output. Like Claude
    /// Code's bash mode, Claude sees it with the user's next message, as the terminal writes it in the conversation
    /// (`<bash-input>`, then `<bash-stdout>` and `<bash-stderr>`, checked in transcripts of 2.1.302).
    pub async fn shell(&self, command: &str) -> Result<(), String> {
        if self.get().preparing {
            return Err(st().worktree.preparing_retry.to_owned());
        }
        let cwd = self.get().info.cwd.clone();
        let cwd = self.deps.allowed_directory(&cwd).ok_or_else(|| st().sessions.folder_gone.to_owned())?;
        let runner = self.deps.run_shell().ok_or_else(|| st().sessions.claude_missing.to_owned())?;
        let id = random_id();
        let (stop, stopping) = watch::channel(false);
        let (written, done) = watch::channel(false);
        self.record(OfficeEvent::Shell { id: id.clone(), command: command.to_owned() });
        let run = runner.run(command, Path::new(&cwd), vec![stopping], None);
        self.set().shells.insert(id.clone(), RunningShell { stop, done });
        let result = run.await;
        self.set().shells.remove(&id);
        let output = [result.stdout.as_str(), result.stderr.as_str()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n");
        let from = text::len(&output).saturating_sub(SHOWN_OUTPUT);
        self.record(OfficeEvent::ShellDone {
            id,
            code: result.code.filter(|_| !result.stopped).map(|code| Num(f64::from(code))),
            output: text::slice(&output, from as i64, None),
            ms: Num(result.ms as f64),
            by_user: result.stopped && !result.timed_out,
        });
        let stdout = match (result.stdout.as_str(), result.stderr.as_str()) {
            ("", "") => "(Bash completed with no output)",
            (stdout, _) => stdout,
        };
        self.set().shell_notes.push(format!("<bash-input>{command}</bash-input>\n<bash-stdout>{stdout}</bash-stdout><bash-stderr>{}</bash-stderr>", result.stderr));
        written.send_replace(true);
        Ok(())
    }

    /// Stops a "!" command still running (its whole process group); what it wrote so far is kept.
    pub fn stop_shell(&self, shell_id: &str) {
        if let Some(shell) = self.get().shells.get(shell_id) {
            shell.stop.send_replace(true);
        }
    }

    /// Stops every "!" command still running, once they have ended and been written down: none outlives the session.
    pub(crate) async fn stop_shells(&self) {
        let running: Vec<_> = self
            .get()
            .shells
            .values()
            .map(|shell| {
                shell.stop.send_replace(true);
                shell.done.clone()
            })
            .collect();
        for mut done in running {
            // an error: nothing will write it down any more
            let _ = done.wait_for(|written| *written).await;
        }
    }

    /// Stops one of the tasks Claude Code told of (stop_task), while its process lives: the tasks die with it.
    pub async fn stop_task(&self, task_id: &str) -> Result<(), String> {
        let Some(process) = self.live() else { return Ok(()) };
        if !self.get().info.background.iter().flatten().any(|task| task.id == task_id) {
            return Ok(());
        }
        process.control(request(json!({ "subtype": "stop_task", "task_id": task_id }))).await.map(drop)
    }
}
