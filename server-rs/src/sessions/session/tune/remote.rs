//! Remote Control: the session reached from claude.ai and the app.

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use serde_json::json;
use shared::types::{RemoteControl, RemoteState, SessionState};
use tokio::time::timeout;

use super::{request, text_of};
use crate::claude::process::ProcessHandle;
use crate::i18n::st;
use crate::sessions::session::Session;

/// How long Claude Code is waited for when turning it off: closing must not hang on one that does not answer.
const OFF_WAIT: Duration = Duration::from_secs(5);

impl Session {
    /// Turns Remote Control on (the process starts without a message when there is none, and stays) or off (the process may
    /// then be released as usual). Its session on claude.ai outlives the process (keep_session_on_exit): after a restart of
    /// the server, the session reattaches to it, the same conversation on the phone (checked with 2.1.302).
    pub async fn set_remote(&self, enabled: bool) -> Result<(), String> {
        if !enabled {
            self.remote_off().await;
            return Ok(());
        }
        if self.get().remote.is_some() {
            return Ok(());
        }
        // reachable from elsewhere: out of the break room
        self.set().info.resting = None;
        let process = self.live_process()?;
        self.clear_idle_timer();
        self.set().remote = Some(RemoteControl { url: String::new(), state: RemoteState::Connecting });
        self.publish();
        let connected = self.connect_remote(process).await;
        self.publish();
        connected
    }

    async fn remote_off(&self) {
        let was_on = {
            let inner = self.get();
            inner.remote.is_some() || inner.info.remote_session.is_some()
        };
        self.set().info.remote_session = None;
        if !was_on {
            return;
        }
        self.set().remote = None;
        self.publish();
        if let Some(process) = self.live() {
            let _ = timeout(OFF_WAIT, process.control(request(json!({ "subtype": "remote_control", "enabled": false })))).await;
        }
        if self.get().context == SessionState::Wait {
            self.arm_idle_timer();
        }
    }

    /// Remote Control works in -p as this control request, not as the /remote-control command nor the --remote-control flag
    /// (both do nothing there). Checked with 2.1.302: the answer carries session_url, then system/bridge_state messages
    /// follow ("ready", "connected").
    async fn connect_remote(&self, process: Rc<dyn ProcessHandle>) -> Result<(), String> {
        let generation = self.get().generation;
        // its title on claude.ai and in the app (`name`, kept apart from --name, which other sessions write to): what it is
        // about, then who
        let title = {
            let info = &self.get().info;
            let about = info.tags.as_ref().map(|tags| tags.join(", ")).filter(|about| !about.is_empty());
            let folder = || Path::new(&info.cwd).file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            format!("{} - {}", about.unwrap_or_else(folder), info.name)
        };
        let ask = |reattach: Option<String>| {
            let mut fields = request(json!({ "subtype": "remote_control", "enabled": true, "name": title, "keep_session_on_exit": true }));
            if let Some(earlier) = reattach.filter(|earlier| !earlier.is_empty()) {
                fields.insert("reattach_session_id".to_owned(), json!(earlier));
            }
            process.control(fields)
        };
        let earlier = self.get().info.remote_session.clone();
        let mut answer = ask(earlier).await;
        // a session ended on claude.ai meanwhile cannot be reattached to: a new one then
        if answer.is_err() && self.alive() && self.get().info.remote_session.is_some() {
            answer = ask(None).await;
        }
        match answer {
            Ok(answer) => {
                let same = self.get().generation == generation && self.alive();
                // turned off while it was connecting: the late answer brings nothing back
                if same && self.get().remote.is_none() {
                    return Ok(());
                }
                let mut inner = self.set();
                inner.info.remote_session = Some(text_of(&answer, "bridge_session_id")).filter(|id| !id.is_empty());
                if let Some(remote) = inner.remote.as_mut().filter(|_| same) {
                    remote.url = text_of(&answer, "session_url");
                }
                Ok(())
            }
            Err(error) => {
                // a process gone (the server stopping, a crash) refused nothing: its session of claude.ai is come back to
                let refused = self.alive();
                {
                    let mut inner = self.set();
                    inner.remote = None;
                    if refused {
                        inner.info.remote_session = None;
                    }
                }
                if self.get().context == SessionState::Wait {
                    self.arm_idle_timer();
                }
                Err((st().sessions.remote_failed)(&error))
            }
        }
    }

    pub(crate) fn on_remote_state(&self, state: &str) {
        let state = match state {
            "connected" => RemoteState::Connected,
            "failed" => RemoteState::Failed,
            other if other.ends_with("disabled") => RemoteState::Failed,
            _ => RemoteState::Connecting,
        };
        match self.set().remote.as_mut() {
            Some(remote) => remote.state = state,
            None => return,
        }
        self.publish();
    }
}
