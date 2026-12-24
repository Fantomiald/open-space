//! Triggers, pipelines, scripts.

use std::rc::Rc;

use shared::types::{SentFile, SessionInfo};

use super::Area;
use crate::app::hub::Hub;
use crate::sessions::manager::PipelineRun;
use crate::sessions::session::TurnEnd;
use crate::web::http::sides::Hooks;

pub struct Automation {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Automation {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }

    /// The names of a pipeline run's agents.
    pub fn team_names(&self, _run_id: &str) -> Vec<String> {
        Vec::new()
    }

    /// The pipeline runs still open, as "@" finds them.
    pub fn pipelines(&self) -> Vec<PipelineRun> {
        Vec::new()
    }

    /// A session changed: the tag rules look at it.
    pub fn session_changed(&self, _session: &SessionInfo) {}

    pub fn session_forgotten(&self, _session_id: &str) {}

    pub fn turn_ended(&self, _session_id: &str, _how: TurnEnd) {}

    /// A session sent files to the user.
    pub fn files_sent(&self, _session_id: &str, _caption: &str, _files: &[SentFile]) {}

    /// The triggers' webhooks.
    pub fn web(&self) -> Option<Rc<dyn Hooks>> {
        None
    }
}

impl Area for Automation {}
