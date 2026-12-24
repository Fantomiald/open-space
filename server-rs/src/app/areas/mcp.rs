//! The MCP tools.

use std::rc::Rc;

use super::Area;
use crate::app::hub::Hub;
use crate::base::environment::Environment;
use crate::keys::secrets::SecretStore;
use crate::web::http::sides;

pub struct Mcp {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Mcp {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }

    /// The keys the user gives the sessions.
    pub fn secret_store(&self) -> Option<Rc<SecretStore>> {
        None
    }

    /// The variables that let a session's os-secret reach them.
    pub fn secret_env(&self, _session_id: &str) -> Environment {
        Environment::new()
    }

    /// The --mcp-config of the open-space server, for a session whose folder was trusted.
    pub fn open_space_config(&self, _session_id: &str, _untrusted: bool) -> Option<String> {
        None
    }

    /// The files of its own that the sessions may not read nor change.
    pub fn hidden_files(&self) -> Vec<String> {
        Vec::new()
    }

    /// The open-space MCP server, and the address of `os-secret`.
    pub fn web(&self) -> Option<Rc<dyn sides::Mcp>> {
        None
    }

    pub fn web_secrets(&self) -> Option<Rc<dyn sides::Secrets>> {
        None
    }
}

impl Area for Mcp {}
