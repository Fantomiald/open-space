//! How the keys of a shortcut are written on each system (`src/lib/platform.ts`).

/// The modifier of the app's shortcuts: Command on a Mac, Control elsewhere.
pub fn modifier(mac: bool) -> &'static str {
    if mac { "⌘" } else { "Ctrl" }
}

/// A shortcut as shown: ⌘E on a Mac, Ctrl+E elsewhere.
pub fn shortcut(mac: bool, key: &str) -> String {
    if mac { format!("⌘{key}") } else { format!("Ctrl+{key}") }
}

pub fn option(mac: bool) -> &'static str {
    if mac { "⌥" } else { "Alt" }
}

pub fn shift(mac: bool) -> &'static str {
    if mac { "⇧" } else { "Shift" }
}
