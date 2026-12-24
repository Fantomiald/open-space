//! Mods.

use std::rc::Rc;

use super::Area;
use crate::app::hub::Hub;
use crate::web::http::sides;

pub struct Mods {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Mods {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }

    /// The mods' pages.
    pub fn web(&self) -> Option<Rc<dyn sides::Mods>> {
        None
    }
}

impl Area for Mods {}
