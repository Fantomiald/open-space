//! What is done to sessions left alone: compaction, a release for a newer Claude Code, settings changed.

use futures_util::future::join_all;
use shared::accounts::providers::provider_can;
use shared::types::ProviderCapability;

use crate::base::json::Json;
use crate::i18n::st;
use crate::sessions::manager::SessionManager;

/// A shorter conversation is not worth compacting while idle (Preferences.idleCompact): Claude Code alone starts near 45k.
const IDLE_COMPACT_MIN_TOKENS: f64 = 100_000.0;

impl SessionManager {
    /// Compacts, one at a time, the long conversations left alone for `minutes` (0: never), at their desk or resting.
    /// Run every minute.
    pub fn compact_idle(&self, minutes: f64) {
        let sessions = self.all();
        if minutes == 0.0 || self.stopping() || self.state.borrow().idle_compact_paused || sessions.iter().any(|session| session.auto_compacting()) {
            return;
        }
        let now = self.deps.now();
        let mut due: Vec<_> = sessions
            .into_iter()
            .filter_map(|session| {
                let info = session.snapshot();
                let long = info.context.is_some_and(|context| context.used.0 >= IDLE_COMPACT_MIN_TOKENS);
                let alone = now - info.state_since.0 >= minutes * 60_000.0;
                let compacts = provider_can(info.provider.as_deref(), &ProviderCapability::Compact);
                (compacts && long && alone && info.compacting.is_none()).then_some((info.state_since.0, session))
            })
            .collect();
        due.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, session) in due {
            match session.auto_compact(st().prompt.idle_compact) {
                Ok(true) => return,
                Ok(false) => {}
                // too many live sessions: the next minute tries again
                Err(error) => return self.deps.log(&format!("cannot compact {}: {error}", session.snapshot().name)),
            }
        }
    }

    /// Releases the waiting sessions whose process runs another Claude Code than `version`; how many were.
    pub fn release_outdated(&self, version: &str) -> usize {
        let outdated = self.all().into_iter().filter(|session| {
            let running = session.snapshot().claude_version;
            running.is_some_and(|running| running != version) && session.release(st().sessions.stopped.updated, None)
        });
        outdated.count()
    }

    /// Tells the running sessions about Claude Code settings changed in Snowkite; one that refuses keeps its own.
    pub async fn apply_settings(&self, changes: &Json) {
        if changes.is_empty() {
            return;
        }
        let sessions = self.all();
        join_all(sessions.iter().map(|session| async move {
            if let Err(error) = session.apply_settings(changes.clone()).await {
                self.deps.log(&format!("cannot apply the Claude Code settings to {}: {error}", session.snapshot().name));
            }
        }))
        .await;
    }
}
