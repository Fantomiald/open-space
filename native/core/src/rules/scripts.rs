//! shared/scripts.ts: a command Atrium runs itself, without the model, for a step of a pipeline or for a trigger. What is
//! saved, what a run of it gives back, and what its exit code means.

use serde_json::Value;

use super::is_secret_name;
use super::js;
use crate::protocol::{Script, ScriptOutcome, TriggerScript};

pub const MAX_SCRIPT_COMMAND: usize = 8000;
pub const DEFAULT_SCRIPT_MINUTES: u64 = 10;
pub const MAX_SCRIPT_MINUTES: u64 = 1440;
pub const MAX_SCRIPT_KEYS: usize = 20;
/// Characters kept of what a script wrote: the end.
pub const MAX_SCRIPT_OUTPUT: usize = 4000;
/// The exit code of a trigger's condition that found nothing to do. Not 1, which is what a broken script returns, nor 77
/// (a skipped test for some build tools), which curl returns on a certificate it cannot read.
pub const NOTHING_TO_DO: u8 = 118;

fn is_text(value: &str) -> bool {
    !value.contains('\0')
}

/// `Number.isInteger(value)`, from 1 to `MAX_SCRIPT_MINUTES`.
fn is_minutes(value: f64) -> bool {
    value.fract() == 0.0 && (1.0..=MAX_SCRIPT_MINUTES as f64).contains(&value)
}

fn parse_keys(raw: &Value) -> Option<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    for name in raw.as_array()? {
        let name = name.as_str().filter(|name| is_secret_name(name))?;
        if !names.iter().any(|kept| kept == name) {
            // one over the most is enough to refuse, however long the list
            if names.len() == MAX_SCRIPT_KEYS {
                return None;
            }
            names.push(name.to_owned());
        }
    }
    Some(names)
}

/// A script from a file, the page or a tool, with the defaults for what is left out; `None` when it does not fit.
pub fn parse_script(raw: &Value) -> Option<Script> {
    let given = raw.as_object()?;
    let command = given.get("command")?.as_str()?;
    let minutes = given.get("minutes").map_or(Some(DEFAULT_SCRIPT_MINUTES as f64), Value::as_f64)?;
    let keys = given.get("keys").map_or(Some(Vec::new()), parse_keys)?;
    if !is_text(command) || js::trim(command).is_empty() || js::len(command) > MAX_SCRIPT_COMMAND || !is_minutes(minutes) {
        return None;
    }
    Some(Script { command: command.to_owned(), minutes: minutes as u64, keys })
}

/// `parse_script` for a trigger's script; the folder is checked against the allowed roots by the server.
pub fn parse_trigger_script(raw: &Value) -> Option<TriggerScript> {
    let script = parse_script(raw)?;
    let cwd = raw.get("cwd").map_or(Some(""), Value::as_str).filter(|cwd| is_text(cwd))?;
    let switch = |key| raw.get(key).map_or(Some(false), Value::as_bool);
    Some(TriggerScript { script, cwd: cwd.to_owned(), only: switch("only")?, give: switch("give")? })
}

/// True when both are absent or both hold the same: what tells whether a save changes a command.
pub fn same_script<T: PartialEq>(a: Option<&T>, b: Option<&T>) -> bool {
    a == b
}

/// What the run of a trigger's condition says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptCondition {
    Go,
    Nothing,
    Error,
}

/// What a condition's run says: go on 0, nothing to do on `NOTHING_TO_DO`, an error for everything else.
pub fn condition_of(outcome: &ScriptOutcome) -> ScriptCondition {
    match outcome.code {
        _ if outcome.timed_out || outcome.stopped => ScriptCondition::Error,
        Some(0) => ScriptCondition::Go,
        Some(code) if code == i64::from(NOTHING_TO_DO) => ScriptCondition::Nothing,
        _ => ScriptCondition::Error,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn parsed(raw: Value) -> Option<Value> {
        parse_script(&raw).map(|script| serde_json::to_value(script).expect("JSON"))
    }

    fn trigger(raw: Value) -> Option<Value> {
        parse_trigger_script(&raw).map(|script| serde_json::to_value(script).expect("JSON"))
    }

    fn keys(count: usize) -> Vec<String> {
        (0..count).map(|at| format!("K{at}")).collect()
    }

    /// fills in what is left out and drops what it does not know
    #[test]
    fn fills_in_what_is_left_out() {
        assert_eq!(parsed(json!({ "command": "npm test", "other": 1 })), Some(json!({ "command": "npm test", "minutes": DEFAULT_SCRIPT_MINUTES, "keys": [] })));
    }

    /// keeps the command as written, the duration and each key once
    #[test]
    fn keeps_the_command_the_duration_and_each_key_once() {
        assert_eq!(
            parsed(json!({ "command": " make\ncheck ", "minutes": 30, "keys": ["GH_TOKEN", "GH_TOKEN", "_b2"] })),
            Some(json!({ "command": " make\ncheck ", "minutes": 30, "keys": ["GH_TOKEN", "_b2"] }))
        );
    }

    /// takes the limits themselves
    #[test]
    fn takes_the_limits_themselves() {
        let script = parsed(json!({ "command": "x".repeat(MAX_SCRIPT_COMMAND), "minutes": MAX_SCRIPT_MINUTES, "keys": keys(MAX_SCRIPT_KEYS) })).expect("a script");
        assert_eq!(script["keys"].as_array().map(Vec::len), Some(MAX_SCRIPT_KEYS));
        assert_eq!(parsed(json!({ "command": "x", "minutes": 1.0 })).expect("a script")["minutes"], json!(1));
    }

    /// refuses what does not fit
    #[test]
    fn refuses_a_script_that_does_not_fit() {
        let refused = [
            json!(null),
            json!("npm test"),
            json!(["npm test"]),
            json!({}),
            json!({ "command": 3 }),
            json!({ "command": "" }),
            json!({ "command": " \n " }),
            json!({ "command": "echo \0" }),
            json!({ "command": "x".repeat(MAX_SCRIPT_COMMAND + 1) }),
            json!({ "command": "x", "minutes": 0 }),
            json!({ "command": "x", "minutes": MAX_SCRIPT_MINUTES + 1 }),
            json!({ "command": "x", "minutes": 1.5 }),
            json!({ "command": "x", "minutes": "10" }),
            json!({ "command": "x", "minutes": null }),
            json!({ "command": "x", "keys": "TOKEN" }),
            json!({ "command": "x", "keys": null }),
            json!({ "command": "x", "keys": [1] }),
            json!({ "command": "x", "keys": ["A-B"] }),
            json!({ "command": "x", "keys": ["1A"] }),
            json!({ "command": "x", "keys": [""] }),
            json!({ "command": "x", "keys": keys(MAX_SCRIPT_KEYS + 1) }),
        ];
        for raw in refused {
            assert_eq!(parsed(raw.clone()), None, "{raw:.80}");
        }
    }

    /// has a folder, empty when left out, and the two switches only when on
    #[test]
    fn has_a_folder_and_the_switches_only_when_on() {
        assert_eq!(trigger(json!({ "command": "x", "only": false })), Some(json!({ "command": "x", "minutes": DEFAULT_SCRIPT_MINUTES, "keys": [], "cwd": "" })));
        assert_eq!(
            trigger(json!({ "command": "x", "cwd": "~/work", "only": true, "give": true })),
            Some(json!({ "command": "x", "minutes": DEFAULT_SCRIPT_MINUTES, "keys": [], "cwd": "~/work", "only": true, "give": true }))
        );
    }

    /// refuses what does not fit
    #[test]
    fn refuses_a_trigger_script_that_does_not_fit() {
        for raw in [
            json!({ "command": "" }),
            json!({ "command": "x", "cwd": 3 }),
            json!({ "command": "x", "cwd": "a\0b" }),
            json!({ "command": "x", "only": "yes" }),
            json!({ "command": "x", "give": 1 }),
            json!({ "command": "x", "cwd": null }),
        ] {
            assert_eq!(trigger(raw.clone()), None, "{raw}");
        }
    }

    fn full() -> TriggerScript {
        TriggerScript { script: Script { command: "x".into(), minutes: 10, keys: vec!["A".into()] }, cwd: "/work".into(), only: false, give: false }
    }

    /// is true for two absent ones and for the same content, in any order of fields
    #[test]
    fn is_true_for_the_same_content() {
        assert!(same_script::<TriggerScript>(None, None));
        let read = parse_trigger_script(&json!({ "cwd": "/work", "keys": ["A"], "minutes": 10, "command": "x" })).expect("a script");
        assert!(same_script(Some(&full()), Some(&read)));
    }

    /// is false when one is absent or anything differs
    #[test]
    fn is_false_when_anything_differs() {
        assert!(!same_script(Some(&full()), None));
        assert!(!same_script(None, Some(&full())));
        let changes: [fn(&mut TriggerScript); 7] = [
            |it| it.script.command = "y".into(),
            |it| it.script.minutes = 11,
            |it| it.script.keys.clear(),
            |it| it.script.keys = vec!["B".into()],
            |it| it.cwd = "/other".into(),
            |it| it.only = true,
            |it| it.give = true,
        ];
        for change in changes {
            let mut other = full();
            change(&mut other);
            assert!(!same_script(Some(&full()), Some(&other)), "{other:?}");
        }
    }

    fn outcome(code: Option<i64>) -> ScriptOutcome {
        ScriptOutcome { code, ms: 1.0, output: String::new(), timed_out: false, stopped: false }
    }

    /// goes on 0, has nothing to do on 118 only
    #[test]
    fn goes_on_0_has_nothing_to_do_on_118() {
        assert_eq!(condition_of(&outcome(Some(0))), ScriptCondition::Go);
        assert_eq!(NOTHING_TO_DO, 118);
        assert_eq!(condition_of(&outcome(Some(i64::from(NOTHING_TO_DO)))), ScriptCondition::Nothing);
    }

    /// is an error for any other code, no code, a timeout and a stop
    #[test]
    fn is_an_error_for_anything_else() {
        for code in [Some(1), Some(2), Some(77), Some(126), Some(127), Some(255), None] {
            assert_eq!(condition_of(&outcome(code)), ScriptCondition::Error, "{code:?}");
        }
        assert_eq!(condition_of(&ScriptOutcome { timed_out: true, ..outcome(Some(0)) }), ScriptCondition::Error);
        assert_eq!(condition_of(&ScriptOutcome { stopped: true, ..outcome(Some(i64::from(NOTHING_TO_DO))) }), ScriptCondition::Error);
    }
}
