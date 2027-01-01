//! The machine a session runs on, and how long it has been out of reach.

use rune::{El, TextStyle, row, text};
use snowkite_core::protocol::{Machine, MachineState, Session};
use snowkite_core::state::store::Store;
use snowkite_core::state::workspace::reach_of;
use snowkite_core::words::t;

use crate::icons;
use crate::theme::{Theme, sizes};

/// The words of a list's second line.
const SMALL: TextStyle = TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM);

fn offline(machine: &Machine, away: &dyn Fn(&Machine) -> Option<String>) -> Option<String> {
    let since = away(machine)?;
    Some(if since.is_empty() { t().session.machine.offline.to_owned() } else { (t().session.machine.offline_since)(&since) })
}

/// The other computer in words, with since when it is out of reach: "On Studio, offline since 14:02". `away` as below.
pub fn machine_text(machine: &Machine, away: impl Fn(&Machine) -> Option<String>) -> String {
    let on = (t().session.machine.on)(&machine.name);
    offline(machine, &away).map_or(on.clone(), |offline| format!("{on}, {offline}"))
}

/// The other computer's name, and while it is offline how long it has been out of reach.
/// `away` gives when it was last there: empty when the machine was never seen, none while it is reachable.
pub fn machine_badge(key: &str, session: &Session, store: &Store, since: bool, theme: &Theme, away: impl Fn(&Machine) -> Option<String>) -> Option<El> {
    let machine = &store.machine(session.machine.as_deref()?)?.listed;
    let offline = offline(machine, &away);
    let said = machine_text(machine, &away);
    let c = &theme.colors;
    let name = text(machine.name.clone()).key(format!("{key}-name")).font(SMALL).color(c.text_muted).truncate().shrink().min_w(24.0).max_w(144.0).help(machine.name.clone());
    let mut badge = row()
        .key(key.to_owned())
        // in a list, room for its icon and the start of its name
        .min_w(if since { 0.0 } else { 56.0 })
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
        badge = badge.child(text(format!("· {offline}")).font(SMALL).color(c.text_secondary));
    }
    Some(badge)
}

/// The other computer on a row of the list: its icon, its name on hover.
pub fn machine_mark(key: &str, session: &Session, store: &Store, theme: &Theme, away: impl Fn(&Machine) -> Option<String>) -> Option<El> {
    let said = machine_text(&store.machine(session.machine.as_deref()?)?.listed, away);
    let icon = icons::sized(icons::machine(), sizes::ICON_XS).color(theme.colors.text_muted);
    Some(row().key(key.to_owned()).shrink_by(0.0).items_center().role("status").label(said.clone()).help(said).child(icon))
}

/// Which computer is out of reach and since when, on a line of its own in the list.
pub fn machine_offline(key: &str, session: &Session, store: &Store, theme: &Theme, away: impl Fn(&Machine) -> Option<String>) -> Option<El> {
    let machine = &store.machine(session.machine.as_deref()?)?.listed;
    let offline = format!("{}, {}", machine.name, offline(machine, &away)?);
    Some(
        row()
            .key(key.to_owned())
            .w_full()
            .min_w(0.0)
            .role("status")
            .label(offline.clone())
            .child(text(offline).font(sizes::SMALL).color(theme.colors.text_muted).truncate().shrink()),
    )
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
            .px(12.0)
            .py(8.0)
            .fill(c.tint_1)
            .role("status")
            .label(said.clone())
            .child(icons::sized(icons::machine(), sizes::ICON_SM).color(c.text_secondary))
            .child(text(said).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(c.text_secondary).wrap().shrink()),
    )
}

/// In a view of a session (files, changes, browser, terminal, branches): why it does not answer, while its machine is
/// away. `words`: what the view says in place of "what shows here is from before".
pub fn away_note(key: &str, machine: Option<&str>, words: Option<fn(&str) -> String>, store: &Store, theme: &Theme) -> Option<El> {
    if reach_of(store, machine).is_some() {
        return None;
    }
    let machine = machine.unwrap_or_default();
    let name = store.machine(machine).map_or(machine, |machine| machine.listed.name.as_str());
    let said = words.unwrap_or(t().focus.machine_away)(name);
    Some(text(said).key(key.to_owned()).font(sizes::SMALL).color(theme.colors.text_muted).wrap().w_full().role("status"))
}
