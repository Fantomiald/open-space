//! The first start and what is new.

use rune::Tx;

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Onboarding;

impl Place for Onboarding {}

/// Plays the opening again.
pub fn replay(_: &mut Atrium, _: &mut Tx) {}
