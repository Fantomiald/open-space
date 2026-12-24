//! Files.

use std::rc::Rc;

use super::Area;
use crate::app::hub::Hub;
use crate::web::http::SessionFile;

pub struct Files {
    #[allow(dead_code)] // its part is not plugged in yet
    hub: Rc<Hub>,
}

impl Files {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone() }
    }

    /// A session's file, under `/files/`.
    pub fn web(&self) -> Option<SessionFile> {
        None
    }
}

impl Area for Files {}
