//! What this window may ask of the server (`src/state/scope.ts`): everything on a computer (no scope), and on a linked
//! device what the server says it may. The server refuses the rest whatever is shown here.

use serde_json::Value;

use crate::protocol::{DeviceScope, Preferences};

/// What only the computer changes (`MASTER_ONLY_PREFERENCES`, shared/devices.ts).
const MASTER_ONLY: [&str; 5] = ["devicePermissions", "agents", "projectScripts", "worktreesFolder", "lidAwake"];

/// Whether this window is a linked device's: what is about the device itself.
pub fn is_device(scope: Option<&DeviceScope>) -> bool {
    scope.is_some()
}

/// Whether this window is held to its scope: a linked device's without full access.
pub fn is_limited(scope: Option<&DeviceScope>) -> bool {
    scope.is_some_and(|scope| !scope.full)
}

fn allows(scope: Option<&DeviceScope>, kind: &str) -> bool {
    scope.is_none_or(|scope| scope.full || scope.messages.iter().any(|allowed| allowed == kind))
}

/// Whether a message of this type may be sent. `machine`: for a session of a machine, what that machine lets this
/// computer do, on top of the window's own scope.
pub fn can(scope: Option<&DeviceScope>, kind: &str, machine: Option<&DeviceScope>) -> bool {
    allows(scope, kind) && allows(machine, kind)
}

/// Whether this setting may be changed from here: the devices' permissions never from a device.
pub fn can_set(scope: Option<&DeviceScope>, key: &str) -> bool {
    match scope {
        None => true,
        Some(scope) if scope.full => !MASTER_ONLY.contains(&key),
        Some(held) => can(scope, "preferences", None) && held.preferences.iter().any(|allowed| allowed == key),
    }
}

/// The settings changed between `before` and `after` that may be sent, and only those: what was not changed is never
/// sent back, so a setting changed elsewhere meanwhile keeps its new value.
pub fn changed_settings(scope: Option<&DeviceScope>, before: &Preferences, after: &Preferences) -> Preferences {
    let written = |settings: &Preferences| match serde_json::to_value(settings) {
        Ok(Value::Object(settings)) => settings,
        _ => Default::default(),
    };
    let before = written(before);
    let changed = written(after).into_iter().filter(|(key, value)| can_set(scope, key) && before.get(key) != Some(value)).collect();
    // what was written by the type reads back as it
    serde_json::from_value(Value::Object(changed)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn phone() -> DeviceScope {
        DeviceScope { messages: vec!["send".into(), "preferences".into()], preferences: vec!["windowStyle".into(), "reduceMotion".into()], full: false }
    }

    fn settings(value: Value) -> Preferences {
        serde_json::from_value(value).expect("settings")
    }

    fn before() -> Value {
        json!({ "windowStyle": "light", "reduceMotion": false, "phoneAccess": true, "roots": ["/w"] })
    }

    fn with(mut value: Value, key: &str, new: Value) -> Value {
        value[key] = new;
        value
    }

    /// everything on a browser of this computer (no scope)
    #[test]
    fn everything_on_a_computer_no_scope() {
        assert!(can(None, "writeFile", None));
        assert!(can_set(None, "phoneAccess"));
    }

    /// on a phone, only the messages and the settings its scope lists
    #[test]
    fn on_a_phone_only_the_messages_and_the_settings_its_scope_lists() {
        let phone = phone();
        assert!(can(Some(&phone), "send", None));
        assert!(!can(Some(&phone), "writeFile", None));
        assert!(can_set(Some(&phone), "windowStyle"));
        assert!(!can_set(Some(&phone), "phoneAccess"));
        let mute = DeviceScope { messages: vec!["send".into()], ..phone };
        assert!(!can_set(Some(&mute), "windowStyle"), "no setting without the preferences message");
    }

    /// a phone sends back only the settings it changed and may change, never its copy of the others
    #[test]
    fn a_phone_sends_back_only_the_settings_it_changed_and_may_change() {
        let after = with(with(before(), "windowStyle", json!("nord")), "roots", json!(["/other"]));
        assert_eq!(changed_settings(Some(&phone()), &settings(before()), &settings(after)), settings(json!({ "windowStyle": "nord" })));
    }

    /// with full access, everything but the devices’ permissions, and the page is still a device’s
    #[test]
    fn with_full_access_everything_but_the_devices_permissions() {
        let full = DeviceScope { full: true, ..phone() };
        assert!(can(Some(&full), "writeFile", None));
        assert!(can_set(Some(&full), "phoneAccess"));
        assert!(!can_set(Some(&full), "devicePermissions"));
        for key in ["agents", "projectScripts", "worktreesFolder", "lidAwake"] {
            assert!(!can_set(Some(&full), key), "{key}");
        }
        assert!(is_device(Some(&full)));
        assert!(!is_limited(Some(&full)));
        assert!(is_limited(Some(&phone())));
        let after = with(with(before(), "windowStyle", json!("nord")), "devicePermissions", json!({ "full": false }));
        assert_eq!(changed_settings(Some(&full), &settings(before()), &settings(after)), settings(json!({ "windowStyle": "nord" })));
    }

    /// on this computer, only what the draft changed: a setting changed elsewhere since the draft was taken is not sent back
    #[test]
    fn on_this_computer_only_what_the_draft_changed() {
        let draft = with(before(), "shortcuts", json!({ "newSession": "mod+n" }));
        let after = with(draft.clone(), "reduceMotion", json!(true));
        assert_eq!(changed_settings(None, &settings(draft), &settings(after)), settings(json!({ "reduceMotion": true })));
    }

    /// only what both the page and the machine allow
    #[test]
    fn only_what_both_the_window_and_the_machine_allow() {
        let machine = DeviceScope { messages: vec!["send".into(), "shell".into()], preferences: vec![], full: false };
        let phone = phone();
        let full = DeviceScope { full: true, ..phone.clone() };
        assert!(can(None, "shell", Some(&machine)));
        assert!(!can(None, "saveKey", Some(&machine)));
        assert!(can(Some(&phone), "send", Some(&machine)));
        assert!(!can(Some(&phone), "shell", Some(&machine)), "the phone’s own scope applies first");
        assert!(!can(Some(&full), "saveKey", Some(&machine)));
        assert!(!can(Some(&phone), "writeFile", None), "a session of this computer: the window’s scope alone");
    }
}
