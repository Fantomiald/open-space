//! Who takes over at a usage limit: their order (`src/command/RelayOrder.tsx`), changed by the buttons, with Alt and an
//! arrow, or carried with the pointer, and who can now (`src/command/useRelays.ts`).

use atrium_core::protocol::{AccountInfo, Preferences, Session, WorkerSignIn};
use atrium_core::rules::providers::{LimitedSession, Provider, Relay, RelayAccount, account_relay, agents_at_limit, is_worker_cli, relay_account, relay_list, saved_relays};
use atrium_core::state::accounts::agents::{agent_default, agent_name, moved_relay};
use atrium_core::state::list::machines::on_computer;
use atrium_core::state::list::queue::{Relays, agent_on, claude_can_resume, relays_at_limit};
use atrium_core::words::t;
use rune::{Anim, Cursor, Cx, El, Key, KeyEvent, Phase, Tx, row};

use super::panel::{self, RowLook};
use super::{keep, read};
use crate::kit::{icon_button, switch};
use crate::{Atrium, icons};

/// How far a press goes before it carries: under it, it is a click.
const CARRY_AFTER: f32 = 4.0;

pub struct Carried {
    relay: Relay,
    dy: f32,
}

/// The order as it is now, and what of it is shown.
struct Order {
    first: Relay,
    saved: Vec<Relay>,
    /// everyone, first one first
    list: Vec<Relay>,
    /// after the first one: who takes over
    shown: Vec<Relay>,
    /// paid per use, and not turned on
    unused: Vec<Relay>,
}

fn account_of<'a>(app: &'a Atrium, relay: &str) -> Option<&'a AccountInfo> {
    read::find(app, relay_account(relay)?)
}

fn visible(app: &Atrium, relay: &str) -> bool {
    let home = app.state.store.home(None);
    if is_worker_cli(relay) {
        home.worker_status.contains_key(relay) && agent_on(relay, read::preferences(app))
    } else {
        claude_found(app, None) && account_of(app, relay).is_some()
    }
}

fn claude_found(app: &Atrium, machine: Option<&str>) -> bool {
    app.state.store.home(machine).claude.as_ref().is_none_or(|claude| claude.found)
}

fn order(app: &Atrium) -> Order {
    let preferences = read::preferences(app);
    let accounts = app.state.accounts.accounts();
    let status = &app.state.store.home(None).worker_status;
    let first = agent_default(preferences, status).unwrap_or_else(|| account_relay(read::default_account(app)));
    let saved = saved_relays(preferences.agents.as_deref().unwrap_or_default(), preferences.provider_fallback_order.as_deref().unwrap_or_default());
    let known: Vec<RelayAccount> = accounts.iter().map(|account| RelayAccount { id: &account.id, paid: account.api.is_some() }).collect();
    let list = relay_list(&saved, &known, &first);
    let shown = list.iter().filter(|relay| **relay != first && visible(app, relay)).cloned().collect();
    let paid = accounts.iter().filter(|account| account.api.is_some() && claude_found(app, None)).map(|account| account_relay(&account.id));
    let unused = paid.filter(|relay| !list.contains(relay)).collect();
    Order { first, saved, list, shown, unused }
}

fn save(app: &mut Atrium, order: &Order, list: Vec<Relay>, tx: &mut Tx) {
    // a key is not put in the order by being the default account
    let paid = account_of(app, &order.first).is_some_and(|account| account.api.is_some());
    let kept = !paid || order.saved.contains(&order.first);
    let list = list.into_iter().filter(|relay| *relay != order.first || kept).collect();
    keep(app, Preferences { provider_fallback_order: Some(list), ..Preferences::default() }, tx);
}

fn step(app: &mut Atrium, relay: &str, by: isize, tx: &mut Tx) {
    let order = order(app);
    let list = moved_relay(&order.list, &order.shown, relay, by);
    if list != order.list {
        save(app, &order, list, tx);
    }
}

/// `relay` put where the one at `to` of those shown is; what is not shown keeps its place.
fn put(app: &mut Atrium, relay: &str, to: usize, tx: &mut Tx) {
    let order = order(app);
    let Some(from) = order.shown.iter().position(|each| each == relay) else { return };
    let way: isize = if to > from { 1 } else { -1 };
    let list = (0..to.abs_diff(from)).fold(order.list.clone(), |list, _| {
        let shown: Vec<Relay> = list.iter().filter(|each| order.shown.contains(each)).cloned().collect();
        moved_relay(&list, &shown, relay, way)
    });
    if list != order.list {
        save(app, &order, list, tx);
    }
}

fn take(app: &mut Atrium, relay: &str, on: bool, tx: &mut Tx) {
    let order = order(app);
    let list = order.list.iter().filter(|each| *each != relay).cloned().chain(on.then(|| relay.to_owned())).collect();
    save(app, &order, list, tx);
}

/// Where what is carried by `dy` lands, from the heights of the rows.
fn landing(from: usize, dy: f32, heights: &[f32]) -> usize {
    let (mut at, mut left) = (from, dy.abs());
    while let Some(next) = if dy > 0.0 { at.checked_add(1).filter(|next| *next < heights.len()) } else { at.checked_sub(1) } {
        if left < heights[next] / 2.0 {
            break;
        }
        left -= heights[next];
        at = next;
    }
    at
}

pub fn section(app: &Atrium, look: RowLook, cx: &mut Cx<Atrium>) -> Option<El> {
    let order = order(app);
    if order.shown.is_empty() && order.unused.is_empty() {
        return None;
    }
    let heights: Vec<f32> = order.shown.iter().map(|relay| cx.layout_size(&key(relay)).map_or(65.0, |[_, height]| height + 1.0)).collect();
    let mut rows = vec![];
    rows.extend(visible(app, &order.first).then(|| line(app, &order, &order.first, true, look)));
    rows.extend(order.shown.iter().map(|relay| carried(app, &order, relay, &heights, line(app, &order, relay, true, look))));
    rows.extend(order.unused.iter().map(|relay| line(app, &order, relay, false, look)));
    Some(panel::group("providerFallbackOrder", Some(t().common.accounts.agents.relays), rows, false, look, &app.look.theme))
}

fn key(relay: &str) -> String {
    format!("relay-{relay}")
}

fn line(app: &Atrium, order: &Order, relay: &str, used: bool, look: RowLook) -> El {
    let theme = &app.look.theme;
    let words = &t().common.accounts.agents;
    let preferences = read::preferences(app);
    let account = account_of(app, relay);
    let status = app.state.store.home(None).worker_status.get(relay);
    let (name, badge, missing) = match account {
        Some(account) => (read::name(account).to_owned(), read::account_badge(account, 36.0, theme), !account.claude.logged_in),
        None => {
            let missing = status != Some(&WorkerSignIn::Ready);
            (agent_name(relay, preferences), read::cli_badge(relay, missing, 36.0, theme), missing)
        }
    };
    let first = relay == order.first;
    let paid = account.is_some_and(|account| account.api.is_some());
    let hint = match (first, account.is_some()) {
        (true, _) => words.relay_first,
        _ if missing => words.relay_signed_out,
        _ if paid && used => words.relay_paid,
        _ if paid => words.relay_paid_off,
        (_, true) if preferences.account_fallback == Some(false) => words.relay_accounts_off,
        _ => words.relay_ready,
    };
    let mut controls = row().gap(2.0).items_center();
    if !first {
        if paid {
            let turned = relay.to_owned();
            let toggle = switch(format!("{}-use", key(relay)), (words.relay_use)(&name), used).on_change(move |app: &mut Atrium, on, tx| take(app, &turned, on, tx));
            controls = controls.child(row().pr(6.0).child(toggle.build(theme)));
        }
        if used {
            let at = order.shown.iter().position(|each| each == relay);
            for (end, said, icon, by, stuck) in
                [("up", words.move_up, icons::chevron_up(), -1, at == Some(0)), ("down", words.move_down, icons::chevron_down(), 1, at == Some(order.shown.len() - 1))]
            {
                let moved = relay.to_owned();
                let button = icon_button(format!("{}-{end}", key(relay)), format!("{said}: {name}"), icon).disabled(stuck).help(said);
                controls = controls.child(button.on_press(move |app: &mut Atrium, tx: &mut Tx| step(app, &moved, by, tx)).build(theme));
            }
        }
    }
    let tags = if first { vec![panel::tag(t().common.accounts.is_default, false, theme)] } else { vec![] };
    let said = panel::said(&name, missing, tags, hint, vec![], theme);
    look.pad(row().key(key(relay)).w_full().gap(16.0).items_center().child(badge).child(said).child(controls))
}

/// The row of `relay`, which may be carried and moved with the keys.
fn carried(app: &Atrium, order: &Order, relay: &str, heights: &[f32], line: El) -> El {
    let theme = &app.look.theme;
    let (relay, shown) = (relay.to_owned(), &order.shown);
    let mut line = line;
    if let Some(carried) = app.claude.carried.as_ref().filter(|carried| carried.dy.abs() > CARRY_AFTER) {
        let at = |wanted: &str| shown.iter().position(|each| each == wanted);
        if let (Some(from), Some(index)) = (at(&carried.relay), at(&relay)) {
            let to = landing(from, carried.dy, heights);
            line = if from == index {
                line.offset(0.0, carried.dy).offset_motion(Anim::INSTANT).raise().fill(theme.colors.panel_selected)
            } else if from < index && index <= to {
                line.offset(0.0, -heights[from])
            } else if to <= index && index < from {
                line.offset(0.0, heights[from])
            } else {
                line
            };
        }
    }
    let (held, pressed, heights) = (relay.clone(), relay, heights.to_vec());
    line.shortcut_hint(if cfg!(target_os = "macos") { "⌥↑ ⌥↓" } else { "Alt+↑ Alt+↓" })
        .cursor(Cursor::Grab)
        .click_slop(CARRY_AFTER)
        .on_drag(move |app: &mut Atrium, drag, tx: &mut Tx| match drag.phase {
            Phase::Down => app.claude.carried = Some(Carried { relay: held.clone(), dy: 0.0 }),
            Phase::Move => {
                if let Some(carried) = &mut app.claude.carried {
                    carried.dy = drag.dy;
                    tx.animated();
                }
            }
            Phase::Up => {
                let Some(carried) = app.claude.carried.take() else { return };
                tx.animated();
                if drag.cancelled() || drag.dy.abs() <= CARRY_AFTER {
                    return;
                }
                let shown = self::order(app).shown;
                if shown.len() == heights.len()
                    && let Some(from) = shown.iter().position(|each| *each == carried.relay)
                {
                    put(app, &carried.relay, landing(from, drag.dy, &heights), tx);
                }
            }
        })
        .chain_on_key(move |app: &mut Atrium, event: &KeyEvent, tx: &mut Tx| {
            let by = match event.key {
                Key::Up => -1,
                Key::Down => 1,
                _ => return false,
            };
            if event.mods.alt {
                step(app, &pressed, by, tx);
            }
            event.mods.alt
        })
}

/// What was carried is gone from the order: its release is never heard.
pub fn poll(app: &mut Atrium) -> bool {
    let gone = app.claude.carried.as_ref().is_some_and(|carried| !order(app).shown.contains(&carried.relay));
    if gone {
        app.claude.carried = None;
    }
    gone
}

/// Who can take over sessions a usage limit stopped on the same agent, first one first: the agents, the limits and
/// Claude Code of the computer the sessions are on.
pub fn relays(app: &Atrium, stopped: &[&Session]) -> Vec<Provider> {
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
        let back_at = session.limit_origin.as_ref().filter(|origin| origin.agent == "claude").and_then(|origin| origin.back_at);
        claude_can_resume(claude_found(app, machine), quota_of(session), back_at, now as i64)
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
