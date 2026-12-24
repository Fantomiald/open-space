//! Costs and absences.

use std::rc::Rc;

use shared::types::AgentTurn;

use super::Area;
use crate::app::hub::Hub;

pub struct Usage {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Usage {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }

    /// A turn ended on another agent than Claude Code.
    pub fn agent_turn(&self, _turn: AgentTurn) {}

    /// The user touched a page.
    pub fn user_active(&self) {}
}

impl Area for Usage {}
