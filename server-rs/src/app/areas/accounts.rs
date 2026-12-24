//! Accounts and agents.

use std::rc::Rc;

use shared::types::WorkerCli;

use super::Area;
use crate::app::hub::Hub;
use crate::sessions::manager::{AcpFactory, ClaudeAccounts};

pub struct Accounts {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Accounts {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }

    /// The other Claude accounts; None: only the main one.
    pub fn claude_accounts(&self) -> Option<Rc<dyn ClaudeAccounts>> {
        None
    }

    /// The account new sessions run on ("": the main one).
    pub fn default_account(&self) -> String {
        String::new()
    }

    /// The last usage of an account changed.
    pub fn quota_changed(&self) {}

    /// Starts a session on another agent than Claude Code; None: no session may.
    pub fn spawn_agent(&self) -> Option<AcpFactory> {
        None
    }

    /// The other agents found and signed in.
    pub fn agents_ready(&self) -> Vec<WorkerCli> {
        Vec::new()
    }

    /// The other agents found, signed in or not.
    pub fn agents_found(&self) -> Vec<WorkerCli> {
        Vec::new()
    }

    /// The model of an agent when a session chose none ("": the agent's own).
    pub fn agent_model(&self, _provider: &str) -> String {
        String::new()
    }

    /// Turned off by the user: never started nor switched to.
    pub fn agent_off(&self, _provider: &str) -> bool {
        false
    }

    /// A turn of this session ended: the usage of its agent moved.
    pub fn turn_ended(&self, _session_id: &str) {}

    /// A session is gone: it leaves the sections of the list.
    pub fn session_forgotten(&self, _session_id: &str) {}
}

impl Area for Accounts {}
