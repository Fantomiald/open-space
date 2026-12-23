//! System notifications and the count of what waits.

use rune::Tx;

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Notify;

impl Place for Notify {}

/// Says `title` and `body` to the system; a click opens the session.
pub fn show(_: &mut Atrium, _: &str, _: &str, _: &str, _: &mut Tx) {}

/// The count shown on the icon of the app; none at zero.
pub fn waiting(_: usize, _: &mut Tx) {}
