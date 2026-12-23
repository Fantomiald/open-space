//! Limits and accounts across the sessions.
//!
//! Not carried yet: until it is, no account is ever at its limit, and what the rest of the list calls here does what a
//! list without limits does.

use shared::types::Quota;

use super::SessionManager;

impl SessionManager {
    pub(crate) fn resume_due(&self) {}

    pub(crate) fn set_quota(&self, _quota: Quota, _account: &str) {}

    pub(crate) fn known_reset(&self, _account: &str) -> Option<f64> {
        None
    }

    pub(crate) fn full(&self, _account: &str) -> bool {
        false
    }

    pub(crate) fn spare_account(&self, _besides: &str) -> Option<String> {
        None
    }

    pub(crate) fn pause_changed(&self, _id: &str) {}

    pub(crate) fn fall_back(&self, _id: &str) {}
}
