//! Branches and limits.

use std::rc::Rc;

use super::Area;
use crate::app::hub::Hub;

pub struct Branches {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Branches {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }
}

impl Area for Branches {}
