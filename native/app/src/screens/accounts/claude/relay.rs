//! Who takes over at a usage limit: their order and what changes it (`src/command/useRelayOrder.ts`), and who can now
//! (`src/command/useRelays.ts`).

use rune::Tx;
use snowkite_core::protocol::{AccountInfo, Preferences, Session};
use snowkite_core::rules::providers::{LimitedSession, Provider, Relay, RelayAccount, account_relay, agents_at_limit, is_worker_cli, relay_account, relay_list, saved_relays};
use snowkite_core::state::accounts::agents::{agent_default, dropped_relay, moved_relay};
use snowkite_core::state::list::machines::on_computer;
use snowkite_core::state::list::queue::{Relays, agent_on, claude_can_resume, relay_off, relays_at_limit};

use super::{keep, read};
use crate::Snowkite;

/// The order as it is now.
pub struct Order {
    /// the default one, which stays first
    pub first: Relay,
    saved: Vec<Relay>,
    /// everyone who may take over, first one first
    list: Vec<Relay>,
    /// those that change places
    moving: Vec<Relay>,
    /// those that take over, by rank
    ranks: Vec<Relay>,
}

/// Where one stands in the order.
pub struct Standing {
    /// it takes over
    pub on: bool,
    pub rank: Option<usize>,
    /// it can be carried
    pub movable: bool,
    pub up: bool,
    pub down: bool,
}

pub fn account_of<'a>(app: &'a Snowkite, relay: &str) -> Option<&'a AccountInfo> {
    read::find(app, relay_account(relay)?)
}

fn usable(app: &Snowkite, relay: &str) -> bool {
    if is_worker_cli(relay) { app.state.store.home(None).worker_status.contains_key(relay) && agent_on(relay, read::preferences(app)) } else { account_of(app, relay).is_some() }
}

pub fn order(app: &Snowkite) -> Order {
    let preferences = read::preferences(app);
    let first = agent_default(preferences, &app.state.store.home(None).worker_status).unwrap_or_else(|| account_relay(read::default_account(app)));
    let saved = saved_relays(preferences.agents.as_deref().unwrap_or_default(), preferences.provider_fallback_order.as_deref().unwrap_or_default());
    let known: Vec<RelayAccount> = app.state.accounts.accounts().iter().map(|account| RelayAccount { id: &account.id, paid: account.api.is_some() }).collect();
    let list = relay_list(&saved, &known, &first);
    let (usable, off): (Vec<Relay>, _) = (list.iter().filter(|relay| usable(app, relay)).cloned().collect(), |relay: &Relay| relay_off(relay, preferences));
    let moving = usable.iter().filter(|relay| **relay != first).cloned().collect();
    let ranks = usable.into_iter().filter(|relay| !off(relay)).collect();
    Order { first, saved, list, moving, ranks }
}

impl Order {
    /// Everyone, those that never take over last.
    pub fn everyone(&self, app: &Snowkite) -> Vec<Relay> {
        let others = app.state.accounts.accounts().iter().map(|account| account_relay(&account.id)).filter(|relay| !self.list.contains(relay));
        self.list.iter().cloned().chain(others).collect()
    }

    /// None for one that cannot take over: an agent that is off, or not there.
    pub fn standing(&self, app: &Snowkite, relay: &str) -> Option<Standing> {
        if !usable(app, relay) {
            return None;
        }
        let rank = self.ranks.iter().position(|each| each == relay).map(|at| at + 1);
        let at = self.moving.iter().position(|each| each == relay);
        let last = self.moving.len().saturating_sub(1);
        Some(Standing { on: rank.is_some(), rank, movable: at.is_some() && last > 0, up: at.is_some_and(|at| at > 0), down: at.is_some_and(|at| at < last) })
    }

    /// `list` as it is saved: a key is not put in the order by being the default account.
    fn kept(&self, app: &Snowkite, list: Vec<Relay>) -> Vec<Relay> {
        let paid = account_of(app, &self.first).is_some_and(|account| account.api.is_some());
        let first = !paid || self.saved.contains(&self.first);
        list.into_iter().filter(|relay| *relay != self.first || first).collect()
    }

    fn save(&self, app: &mut Snowkite, list: Vec<Relay>, tx: &mut Tx) {
        if list != self.list {
            let list = self.kept(app, list);
            keep(app, Preferences { provider_fallback_order: Some(list), ..Preferences::default() }, tx);
        }
    }
}

/// One place up (-1) or down (1).
pub fn step(app: &mut Snowkite, relay: &str, by: isize, tx: &mut Tx) {
    let order = order(app);
    let list = moved_relay(&order.list, &order.moving, relay, by);
    order.save(app, list, tx);
}

/// Just before or after `target`; the first one stays so.
pub fn put(app: &mut Snowkite, relay: &str, target: &str, after: bool, tx: &mut Tx) {
    let order = order(app);
    let list = dropped_relay(&order.list, relay, target, after || target == order.first);
    order.save(app, list, tx);
}

/// Whether it takes over. A key is put in the order the first time.
pub fn turn(app: &mut Snowkite, relay: &str, on: bool, tx: &mut Tx) {
    let order = order(app);
    let mut change = Preferences::default();
    if on && !order.list.iter().any(|each| each == relay) {
        let list = order.list.iter().cloned().chain([relay.to_owned()]).collect();
        change.provider_fallback_order = Some(order.kept(app, list));
    }
    let off = read::preferences(app).relays_off.iter().flatten().filter(|each| *each != relay).cloned();
    change.relays_off = Some(off.chain((!on).then(|| relay.to_owned())).collect());
    keep(app, change, tx);
}

/// Who can take over sessions a usage limit stopped on the same agent, first one first: the agents, the limits and
/// Claude Code of the computer the sessions are on.
pub fn relays(app: &Snowkite, stopped: &[&Session]) -> Vec<Provider> {
    let machine = stopped.first().and_then(|session| session.machine.as_deref());
    let store = &app.state.store;
    let home = store.home(machine);
    let now = read::now();
    let preferences = home.preferences.as_deref().unwrap_or(read::preferences(app));
    let quota_of = |session: &Session| {
        let own = machine.is_none().then(|| read::find(app, session.account.as_deref().unwrap_or_default())).flatten();
        own.and_then(|account| account.quota.as_ref()).or(home.quota.as_ref())
    };
    let claude = stopped.iter().any(|session| {
        if relay_off(&account_relay(session.account.as_deref().unwrap_or_default()), preferences) {
            return false;
        }
        let back_at = session.limit_origin.as_ref().filter(|origin| origin.agent == "claude").and_then(|origin| origin.back_at);
        claude_can_resume(home.claude.as_ref().is_none_or(|claude| claude.found), quota_of(session), back_at, now as i64)
    });
    let limited: Vec<LimitedSession> = on_computer(store.sessions(), machine)
        .into_iter()
        .map(|session| LimitedSession {
            provider: session.provider.as_deref(),
            paused_until: session.paused_until,
            limit_origin: session.limit_origin.as_ref(),
            agent_limits: session.agent_limits.as_ref(),
        })
        .collect();
    let limited = agents_at_limit(&limited, now);
    let from = stopped.first().and_then(|session| session.provider.as_deref()).unwrap_or("claude");
    let mut relays = relays_at_limit(&Relays { preferences, status: &home.worker_status, limited: &limited, claude, from });
    if stopped.iter().all(|session| session.untrusted) {
        relays.retain(|each| each == "claude");
    }
    relays
}
