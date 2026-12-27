//! What this window and the session's machine allow it to ask.

use snowkite_core::state::store::Store;
use snowkite_core::state::store::scope as permission;

/// Whether this window and the session's machine may send a message of this type.
pub fn can(store: &Store, kind: &str, machine: Option<&str>) -> bool {
    let machine = machine.and_then(|id| store.machine(id)).and_then(|machine| machine.scope.as_ref());
    permission::can(store.scope(), kind, machine)
}

/// The same check outside a component, for a menu built on the spot or a shortcut.
pub use can as can_now;

/// Whether this window is a linked device held to its scope.
pub fn is_limited(store: &Store) -> bool {
    permission::is_limited(store.scope())
}

/// Whether this setting may be changed from here.
pub fn can_set(store: &Store, key: &str) -> bool {
    permission::can_set(store.scope(), key)
}
