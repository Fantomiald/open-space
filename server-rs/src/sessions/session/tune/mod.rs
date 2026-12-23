//! Settings, name, remote control.
//!
//! Not carried yet: until it is, what the turns and the process call here does nothing.

use super::Session;

impl Session {
    pub(crate) async fn set_remote(&self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }

    pub(crate) async fn stop_shells(&self) {}

    pub(crate) fn ask_title(&self, _text: &str) {}

    pub(crate) fn end_auto_compaction(&self) {}

    pub(crate) fn on_remote_state(&self, _state: &str) {}

    pub(crate) fn on_fast_mode(&self, _blocked: Option<String>) {}

    pub(crate) fn on_spend(&self, _dollars: f64, _model: &str, _uncounted: bool) {}
}
