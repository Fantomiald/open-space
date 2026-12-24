//! The machine a session runs on, and how long it has been out of reach.

use atrium_core::protocol::{Machine, MachineState, Session};
use atrium_core::state::store::Store;
use atrium_core::words::t;
use rune::{El, col, row, text};

use crate::icons;
use crate::theme::{Theme, sizes};

fn offline(machine: &Machine, away: &dyn Fn(&Machine) -> Option<String>) -> Option<String> {
    let since = away(machine)?;
    Some(if since.is_empty() { t().session.machine.offline.to_owned() } else { (t().session.machine.offline_since)(&since) })
}

/// The other computer's name, and while it is offline how long it has been out of reach.
/// `away` gives the raw `away_since` text: empty when the machine was never seen, none while it is reachable.
pub fn machine_badge(key: &str, session: &Session, store: &Store, since: bool, theme: &Theme, away: impl Fn(&Machine) -> Option<String>) -> Option<El> {
    let machine = &store.machine(session.machine.as_deref()?)?.listed;
    let offline = offline(machine, &away);
    let on = (t().session.machine.on)(&machine.name);
    let said = offline.as_ref().map_or(on.clone(), |offline| format!("{on}, {offline}"));
    let c = &theme.colors;
    let name =
        text(machine.name.clone()).key(format!("{key}-name")).font(sizes::CAPTION).color(c.text_muted).truncate().shrink().min_w(24.0).max_w(144.0).help(machine.name.clone());
    let mut badge = row()
        .key(key.to_owned())
        .min_w(0.0)
        .max_w_full()
        .gap(4.0)
        .items_center()
        .shrink()
        .role("status")
        .label(said.clone())
        .help(said)
        .child(icons::sized(icons::machine(), sizes::ICON_XS).color(c.text_muted))
        .child(name);
    if since && let Some(offline) = offline {
        badge = badge.child(text(format!("· {offline}")).font(sizes::CAPTION).color(c.text_secondary));
    }
    Some(badge)
}

/// The offline duration on a line of its own in the list.
pub fn machine_offline(key: &str, session: &Session, store: &Store, theme: &Theme, away: impl Fn(&Machine) -> Option<String>) -> Option<El> {
    let machine = &store.machine(session.machine.as_deref()?)?.listed;
    let offline = offline(machine, &away)?;
    Some(col().key(key.to_owned()).w_full().role("status").label(offline.clone()).child(text(offline).font(sizes::CAPTION).color(theme.colors.text_muted).wrap()))
}

/// The flat line above the message field while the session's machine is offline.
pub fn machine_away_line(key: &str, session: &Session, store: &Store, theme: &Theme) -> Option<El> {
    let machine = &store.machine(session.machine.as_deref()?)?.listed;
    if machine.state != MachineState::Offline {
        return None;
    }
    let said = (t().session.machine.away)(&machine.name);
    let c = &theme.colors;
    Some(
        row()
            .key(key.to_owned())
            .w_full()
            .gap(8.0)
            .items_center()
            .px(10.0)
            .py(6.0)
            .radius(sizes::RADIUS_SM)
            .fill(c.tint_1)
            .role("status")
            .label(said.clone())
            .child(icons::sized(icons::machine(), sizes::ICON_SM).color(c.text_secondary))
            .child(text(said).font(sizes::SMALL).color(c.text_secondary).wrap()),
    )
}
