//! What a screen asks about the machines this computer drives (src/state/machines.ts). What each one said of itself is
//! kept by the store ([`crate::state::store::machines`]): here, what is worked out from it.

use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::labels::date_of;
use crate::help::format::{self, ClockFormat, Locale};
use crate::protocol::{Machine as Listed, MachineState, Session};
use crate::rules::machines::{is_machine_id, machine_of, named_machine};
use crate::state::store::{Connection, Store};

/// What keeps a session from starting on a machine, none when one can: listed as online, it may not have spoken to this
/// window yet.
pub fn start_state(store: &Store, machine: &str) -> Option<MachineState> {
    let Some(found) = store.machine(machine) else { return Some(MachineState::Offline) };
    if found.listed.state != MachineState::Online {
        return Some(found.listed.state.clone());
    }
    reach_of(store, Some(machine)).is_none().then_some(MachineState::Connecting)
}

/// The sessions of one computer: this one (no machine), or a machine.
pub fn on_computer<'a>(sessions: impl IntoIterator<Item = &'a Session>, machine: Option<&str>) -> Vec<&'a Session> {
    sessions.into_iter().filter(|session| session.machine.as_deref() == machine).collect()
}

/// The folder of the project picked in the header (a [`place_of`](crate::state::store::machines::place_of)), when it is
/// on that computer; "" for another's.
pub fn project_folder<'a>(project: &'a str, machine: Option<&str>) -> &'a str {
    let (on, path) = match project.split_once(':') {
        Some((id, path)) if is_machine_id(id) => (Some(id), path),
        _ => (None, project),
    };
    if on == machine { path } else { "" }
}

/// `encodeURIComponent`: every byte but the letters, the digits and `-_.!~*'()`.
fn encoded(text: &str) -> String {
    let kept = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte);
    text.bytes().map(|byte| if kept(byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

/// Where a file attached for a session of that computer is sent: through this computer for a machine.
pub fn upload_url(name: &str, machine: Option<&str>) -> String {
    let through = machine.map_or_else(String::new, |machine| format!("/machines/{machine}"));
    format!("{through}/upload?name={}", encoded(name))
}

/// Where the window gets a file of a session: from this computer, which fetches it from the session's machine.
pub fn file_url(session: &str, path: &str) -> String {
    match machine_of(session) {
        Some(machine) => format!("/machines/{machine}{path}"),
        None => path.to_owned(),
    }
}

/// Which connection to a session's computer this is, for what has to be asked again after a cut: 0 for this computer
/// (whose own connection says it), a new number each time a machine speaks, none while it is not reached.
pub fn reach_of(store: &Store, machine: Option<&str>) -> Option<u64> {
    let Some(machine) = machine else { return Some(0) };
    let found = store.machine(machine)?;
    found.heard.filter(|_| store.connection() == Connection::Live && found.listed.state == MachineState::Online)
}

/// What a session's window asks on its own, as it opens, after each of its turns and once its machine is back: what it
/// changed, and its branch when it is isolated (`branch`). Nothing while its machine has not spoken to this window
/// (`reach` none, see [`reach_of`]): it would be refused, and said so, at every start.
pub fn window_asks(session: &str, reach: Option<u64>, turns: Option<u64>, branch: bool) -> Vec<Value> {
    if reach.is_none() {
        return Vec::new();
    }
    let changes = turns.map(|_| json!({ "t": "changes", "sessionId": session }));
    let branch = branch.then(|| json!({ "t": "branch", "sessionId": session, "action": "refresh" }));
    changes.into_iter().chain(branch).collect()
}

/// Since when a machine out of reach was last there, with the day once that is not today; "" when it never was, none
/// while it is not offline. `now` in milliseconds.
pub fn away_since(machine: &Listed, now: i64, locale: Locale, clock: ClockFormat, zone: &TimeZone) -> Option<String> {
    if machine.state != MachineState::Offline {
        return None;
    }
    let Some(seen_at) = machine.seen_at.map(|at| at as i64) else { return Some(String::new()) };
    let time = format::clock(locale, clock, zone, seen_at);
    Some(if date_of(seen_at, zone) == date_of(now, zone) { time } else { format!("{} {time}", format::day(locale, zone, seen_at)) })
}

/// The name of the machine a message is for while that one, or this window's own link to it, cannot take it; none when it
/// may leave.
pub fn offline_name<'a>(store: &'a Store, message: &Value) -> Option<&'a str> {
    let machine = store.machine(&named_machine(message)?)?;
    (machine.listed.state != MachineState::Online || machine.heard.is_none()).then_some(machine.listed.name.as_str())
}
