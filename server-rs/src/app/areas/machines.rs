//! Remote machines.

use std::rc::Rc;

use shared::types::ClientMessage;

use super::{Area, Asker};
use crate::app::hub::Hub;
use crate::web::http::sides::MachineFiles;

pub struct Machines {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Machines {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }

    /// A message about a machine or a session of one is passed on to it: true, and it is not handled here.
    pub fn route(&self, _message: &ClientMessage, _from: &Asker) -> bool {
        false
    }

    /// The files of a linked machine.
    pub fn web(&self) -> Option<Rc<dyn MachineFiles>> {
        None
    }
}

impl Area for Machines {}
