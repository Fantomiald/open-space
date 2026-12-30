//! Limits and accounts across the sessions: the accounts they run on and their usage, the timer of
//! the pauses, and who takes over a session the usage limit stopped (`questions`).

mod questions;
mod shared_caps;
#[cfg(test)]
mod tests;

use shared::accounts::providers::{account_relay, provider_can, relay_account};
use shared::types::{Num, OwnMessage, ProviderCapability, Quota, QuotaWindow, SwitchReason};

use super::core::account_env;
use super::{ClaudeAccounts, SessionManager};
use crate::agents::specs::labels::agent_label;
use crate::i18n::st;
use crate::sessions::session::relay::Switched;

pub(crate) use shared_caps::SharedCaps;

/// A session paused by the usage limit resumes this long after the reset, for claude.ai to have reset it too.
const LIMIT_RESUME_DELAY_MS: f64 = 60_000.0;
/// The timer of the pauses never sleeps longer: its time stands still while the computer sleeps, the reset does not.
const LOOK_EVERY_MS: f64 = 60_000.0;
/// "Overage included": a weekly bucket Claude Code reports beside the model's own, with the same figures and no clear
/// meaning to the user.
const HIDDEN_WINDOW: &str = "seven_day_overage_included";
const FIVE_HOUR: &str = "five_hour";
/// an account's usage from which it is taken as at its limit (Preferences.accountFallback)
const FULL_ACCOUNT: f64 = 0.9;

/// Whether a reset, in epoch seconds or ms, is still to come. One unknown is.
fn ahead(resets_at: Option<Num>, now: f64) -> bool {
    resets_at.is_none_or(|at| in_ms(at.0) > now)
}

fn in_ms(at: f64) -> f64 {
    if at < 1e12 { at * 1000.0 } else { at }
}

impl SessionManager {
    // ── the pauses ──
    /// The sessions the usage limit paused whose reset is a minute past resume; the timer is set for the next one.
    pub(crate) fn resume_due(&self) {
        self.state.borrow_mut().limit_timer = None;
        let now = self.deps.now();
        let due = |at: f64| at + LIMIT_RESUME_DELAY_MS <= now;
        // an account that has just reset is left the same minute as a session's own reset
        let resetting = self.account_resets().iter().any(|&reset| reset <= now);
        for session in self.all() {
            let until = session.paused_until();
            if until.is_some_and(due) {
                session.resume_after_limit();
                self.leave_limit_question(&session.id());
            } else if until.is_some() && !resetting && !self.automatic_relays(&session.snapshot()).is_empty() {
                // another account can take it since its own reset
                self.fall_back(&session.id());
            }
            let origin = session.get().info.limit_origin.clone();
            if let Some(origin) = origin
                && origin.back_at.is_some_and(|at| due(at.0))
            {
                self.origin_is_back(&session.id(), &origin.agent);
            }
        }
        self.arm_limit_timer();
    }

    /// When each subscription at its limit takes sessions again (epoch ms): once the last of its full windows has reset.
    fn account_resets(&self) -> Vec<f64> {
        let Some(accounts) = self.deps.accounts().filter(|_| self.deps.account_fallback()) else { return Vec::new() };
        let now = self.deps.now();
        std::iter::once(String::new())
            .chain(accounts.ids())
            .filter(|account| !accounts.on_key(account))
            .filter_map(|account| {
                let quota = self.quota_of(&account)?;
                let five = (quota.five_hour.map_or(0.0, |used| used.0), quota.resets_at);
                let full = std::iter::once(five).chain(quota.windows.iter().map(|window| (window.utilization.0, window.resets_at))).filter(|(used, _)| *used >= FULL_ACCOUNT);
                let last = full.map(|(_, resets_at)| resets_at.map_or(f64::INFINITY, |at| in_ms(at.0))).max_by(f64::total_cmp)?;
                // one that has just reset still counts: the sessions go on a minute later
                (last.is_finite() && last + LIMIT_RESUME_DELAY_MS > now).then_some(last)
            })
            .collect()
    }

    fn arm_limit_timer(&self) {
        self.state.borrow_mut().limit_timer = None;
        let resets = if self.all().iter().any(|session| session.paused()) { self.account_resets() } else { Vec::new() };
        let first = self
            .all()
            .iter()
            .flat_map(|session| {
                let info = &session.get().info;
                [info.paused_until, info.limit_origin.as_ref().and_then(|origin| origin.back_at)]
            })
            .flatten()
            .map(|at| at.0)
            .chain(resets)
            .min_by(f64::total_cmp);
        let Some(first) = first.filter(|_| !self.stopping()) else { return };
        // already due: an agent to go back to that is not signed in, looked at again in a minute
        let next = first + LIMIT_RESUME_DELAY_MS - self.deps.now();
        let wait = if next > 0.0 { next.min(LOOK_EVERY_MS) } else { LOOK_EVERY_MS };
        let alarm = self.later(wait.ceil() as u64, |manager| manager.resume_due());
        self.state.borrow_mut().limit_timer = Some(alarm);
    }

    /// A pause began, moved or was lifted.
    pub(crate) fn pause_changed(&self, id: &str) {
        self.arm_limit_timer();
        self.fall_back(id);
    }

    /// The user would not wait for the usage limit to reset: the session resumes now.
    pub fn resume_now(&self, id: &str) -> Result<(), String> {
        self.session(id)?.resume_after_limit();
        self.leave_limit_question(id);
        Ok(())
    }

    // ── other providers ──
    /// The session goes on with another provider, its thread kept (Session::switch_provider). false: it cannot.
    pub fn switch_provider(&self, id: &str, to: &str, reason: SwitchReason, by_hand: bool) -> Result<bool, String> {
        if to != "claude" && self.deps.spawn_acp_process().is_none() {
            return Ok(false);
        }
        let switched = self.session(id)?.switch_provider(to, reason, by_hand) != Switched::Refused;
        if switched {
            self.save();
        }
        Ok(switched)
    }

    /// The user moved a session from its pause banner or its own bar: only to an agent signed in now, and it leaves the
    /// limit's question, whose later answer must not move it again. The agent it is on calls off a switch still waiting,
    /// or the offer to go back to the one a limit made it leave.
    pub fn switch_by_hand(&self, id: &str, to: &str) -> Result<bool, String> {
        let session = self.session(id)?;
        let info = session.snapshot();
        let on = info.provider.as_deref().unwrap_or("claude");
        if to == on && info.pending_switch.is_none() && info.limit_origin.is_some() {
            session.stay_on_provider();
            self.leave_limit_question(id);
            self.save();
            return Ok(true);
        }
        if to != "claude" && Some(to) != info.provider.as_deref() && !self.deps.agents_ready().iter().any(|ready| ready == to) {
            return Ok(false);
        }
        let reason = if session.paused() { SwitchReason::Limit } else { SwitchReason::User };
        let moved = self.switch_provider(id, to, reason, true)?;
        if moved {
            self.leave_limit_question(id);
        }
        Ok(moved)
    }

    /// Another account of an agent is removed: its sessions go on on `to`, its process stopped first. Refused while one works.
    pub async fn agent_account_removed(&self, cli: &str, to: &str) -> Result<(), String> {
        let on_it: Vec<_> = self.all().into_iter().filter(|session| session.get().info.provider.as_deref() == Some(cli)).collect();
        if let Some(busy) = on_it.iter().find(|session| session.busy()) {
            return Err((st().checkpoints.working)(&busy.snapshot().name));
        }
        for session in on_it {
            session.stop_for_move((st().sessions.provider_takes)(&agent_label(to)).as_str()).await;
            session.switch_provider(to, SwitchReason::User, true);
        }
        self.save();
        Ok(())
    }

    // ── accounts ──
    /// Whether an account's last usage says it is at its limit (or close): a window at `threshold` or more that has not
    /// reset.
    pub(crate) fn full_at(&self, account: &str, threshold: f64) -> bool {
        let Some(quota) = self.quota_of(account) else { return false };
        let now = self.deps.now();
        quota.five_hour.is_some_and(|used| used.0 >= threshold && ahead(quota.resets_at, now))
            || quota.windows.iter().any(|window| window.utilization.0 >= threshold && ahead(window.resets_at, now))
    }

    pub(crate) fn full(&self, account: &str) -> bool {
        self.full_at(account, FULL_ACCOUNT)
    }

    /// The first signed-in subscription of the order other than `besides` and not at its limit.
    pub(crate) fn spare_account(&self, besides: &str) -> Option<String> {
        let accounts = self.deps.accounts()?;
        self.relays_in_order()
            .iter()
            .filter_map(|relay| relay_account(relay))
            .find(|&id| id != besides && self.takes_over(&account_relay(id)) && self.signed_in(&*accounts, id) && !accounts.on_key(id) && !self.full(id))
            .map(str::to_owned)
    }

    /// Signed in, and its sign-in not refused since.
    pub(super) fn signed_in(&self, accounts: &dyn ClaudeAccounts, id: &str) -> bool {
        accounts.signed_in(id) && !self.state.borrow().refused_accounts.contains(id)
    }

    /// A conversation goes from one account to another only between those that run Claude's models.
    fn can_move(&self, id: &str, account: &str) -> bool {
        let from = self.account_of(id);
        if from == account || !self.get(id).is_some_and(|session| session.get().info.resumable) {
            return true;
        }
        let claude = |each: &str| self.deps.accounts().is_none_or(|accounts| accounts.runs_claude(each));
        claude(&from) && claude(account)
    }

    /// Whether a session's process was started on another account than the one it now runs on.
    pub(crate) fn account_changed(&self, id: &str) -> bool {
        let launched = self.state.borrow().launched_accounts.get(id).cloned();
        launched.is_some_and(|launched| launched != self.account_of(id))
    }

    /// The session goes on on another account ("": the main one): its process is released, the next message starts on it
    /// (--resume). `forced`: not the user's choice, whatever its conversation can take.
    pub fn set_account(&self, id: &str, account: &str, forced: bool) -> Result<bool, String> {
        if !account.is_empty() && !self.deps.accounts().is_some_and(|accounts| accounts.has(account)) {
            return Ok(false);
        }
        let session = self.session(id)?;
        let (provider, to_claude) = {
            let info = &session.get().info;
            (info.provider.clone(), info.pending_switch.as_ref().is_some_and(|pending| pending.to == "claude"))
        };
        if !provider_can(provider.as_deref(), &ProviderCapability::Account) && !to_claude {
            return Ok(false);
        }
        if !forced && !self.can_move(id, account) {
            return Ok(false);
        }
        let from = self.account_of(id);
        session.set_account(Some(account.to_owned()).filter(|account| !account.is_empty()), !forced);
        // moved by hand off the account whose limit pauses it: nothing is left to wait for
        if forced || from == self.account_of(id) || !self.go_on_moved(id) {
            self.switch_browsers(id);
        }
        Ok(true)
    }

    /// A paused session the user moved to another account goes on at once on it, unless that one is at its limit too or no
    /// process can start on it (past its budget, signed in to another email). false: it stays as it is, work and all.
    pub(super) fn go_on_moved(&self, id: &str) -> bool {
        let Some(session) = self.get(id) else { return false };
        let account = self.account_of(id);
        let refused = || self.deps.accounts().is_some_and(|accounts| account_env(&*accounts, &account).is_err());
        if session.get().info.provider.is_some() || self.full_at(&account, 1.0) || refused() || !session.resume_moved(&self.goes_on_note(&account)) {
            return false;
        }
        self.leave_limit_question(id);
        true
    }

    /// An account was removed: its sessions go on on the main one.
    pub fn account_removed(&self, account: &str) {
        for session in self.all() {
            if session.get().info.account.as_deref() == Some(account) {
                // the session is there, and the main account always is
                let _ = self.set_account(&session.id(), "", true);
            }
        }
        {
            let mut state = self.state.borrow_mut();
            state.quotas.remove(account);
            state.refused_accounts.remove(account);
        }
        self.save();
    }

    // ── usage ──
    /// The usage the header shows: the default account's.
    pub fn quota(&self) -> Option<Quota> {
        self.quota_of(&self.deps.default_account())
    }

    /// The last usage known of an account ("": the main one).
    pub fn quota_of(&self, account: &str) -> Option<Quota> {
        let state = self.state.borrow();
        if account.is_empty() { state.quota.clone() } else { state.quotas.get(account).cloned() }
    }

    /// A report replaces the windows it carries and keeps the others until they reset: rate_limit_event has no model's
    /// own weekly limit (Fable), only get_usage answers have it. A report without five hours is a plan without them (Max
    /// Ultra): the five hours of the plan before go.
    pub(crate) fn set_quota(&self, quota: Quota, account: &str) {
        let now = self.deps.now();
        let shown = |window: &QuotaWindow| window.name != HIDDEN_WINDOW;
        let Quota { five_hour, resets_at, windows, .. } = quota;
        let mut windows: Vec<QuotaWindow> = windows.into_iter().filter(shown).collect();
        let kept: Vec<QuotaWindow> = self
            .quota_of(account)
            .map(|before| before.windows)
            .unwrap_or_default()
            .into_iter()
            .filter(|window| shown(window) && !windows.iter().any(|fresh| fresh.name == window.name))
            .filter(|window| (five_hour.is_some() || window.name != FIVE_HOUR) && ahead(window.resets_at, now))
            .collect();
        windows.extend(kept);
        let merged = Quota { five_hour, resets_at, windows, seen_at: Some(Num(now)) };
        {
            let mut state = self.state.borrow_mut();
            if account.is_empty() {
                state.quota = Some(merged.clone());
            } else {
                state.quotas.insert(account.to_owned(), merged.clone());
            }
        }
        if account == self.deps.default_account() {
            self.tell(OwnMessage::Quota { quota: merged });
        }
        self.deps.on_account_quota();
        self.save();
    }

    /// When the five-hour window of an account's last usage known resets, in epoch ms, if it is still ahead.
    pub(crate) fn known_reset(&self, account: &str) -> Option<f64> {
        let resets_at = in_ms(self.quota_of(account)?.resets_at?.0);
        (resets_at > self.deps.now()).then_some(resets_at)
    }

    /// What a session paused by the limit is told when another account takes it on.
    fn goes_on_note(&self, account: &str) -> String {
        let name = self.deps.accounts().map(|accounts| accounts.name_of(account)).unwrap_or_default();
        (st().sessions.stopped.fallback)(&name)
    }
}
