//! Limits and change of agent.
//!
//! Not carried yet: until it is, a session is never paused nor handed over, and what the turns call here does what a
//! session with neither does.

use shared::types::{Handoff, PendingSwitch, Provider, SwitchReason, WorkerCli};

use super::Session;
use crate::claude::stream::normalizer::LimitHit;

impl Session {
    pub(crate) fn live_switch(&self) -> Option<PendingSwitch> {
        None
    }

    pub(crate) fn can_hand_over(&self) -> bool {
        true
    }

    pub(crate) fn hand_over(&self, _to: Provider, _reason: SwitchReason, _send: bool) {}

    pub(crate) fn retry_switch(&self, _send: bool) -> bool {
        false
    }

    pub(crate) fn on_limit_hit(&self, _hit: LimitHit) {}

    pub(crate) fn retry_soon(&self, _provider: &WorkerCli) {}

    pub(crate) fn requeue_last_ask(&self) -> bool {
        false
    }

    pub(crate) fn settle_relay(&self, _succeeded: bool, _carried: Option<Handoff>, _resent: bool) {}

    pub(crate) fn resume_after_limit(&self) {}

    pub(crate) fn on_provider_conversation(&self, _provider: &WorkerCli, _id: String) {}
}
