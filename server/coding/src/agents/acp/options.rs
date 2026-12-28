//! What a session of an agent can be set to: its model, its mode, its other options, as the agent says them.

use std::ptr;

use serde_json::{Value, json};
use shared::accounts::agents::stored_options;
use shared::types::{WorkerModel, WorkerOption};

use crate::base::json::as_array;

/// A session once opened or loaded. Its options and modes are kept as the agent said them.
#[derive(Debug, Clone, Default)]
pub struct AcpSession {
    pub session_id: String,
    pub config_options: Vec<Value>,
    pub modes: Value,
    pub loaded: bool,
    pub system_prompt_taken: bool,
}

/// A mode the session offers, with what the agent says of it.
#[derive(Debug, Clone, PartialEq)]
pub struct OfferedMode {
    pub id: String,
    pub name: String,
    pub description: String,
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn list<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value.get(name).map_or(&[], as_array)
}

/// The option of a category, or of that id.
pub(super) fn find_option<'a>(options: &'a [Value], category: &str) -> Option<&'a Value> {
    options.iter().find(|option| text(option, "category") == category || text(option, "id") == category)
}

/// The entries of a select option, those of its groups included.
fn entries(option: &Value) -> Vec<&Value> {
    list(option, "options").iter().flat_map(|each| if each.get("group").is_some() { list(each, "options").iter().collect() } else { vec![each] }).collect()
}

/// The values a select option takes.
pub(super) fn option_values(option: &Value) -> Vec<&str> {
    if text(option, "type") != "select" {
        return Vec::new();
    }
    entries(option).into_iter().map(|entry| text(entry, "value")).collect()
}

/// The values of a session's `model` option, with their names, as the model menu lists them; none without one.
pub fn model_choices(options: &[Value]) -> Vec<WorkerModel> {
    let Some(option) = find_option(options, "model").filter(|option| text(option, "type") == "select") else {
        return Vec::new();
    };
    let named = |entry: &Value| {
        let (id, name) = (text(entry, "value"), text(entry, "name"));
        (!id.is_empty()).then(|| WorkerModel { id: id.to_owned(), name: if name.is_empty() { id } else { name }.to_owned() })
    };
    entries(option).into_iter().filter_map(named).collect()
}

/// The model a session is on now, as its `model` option says; '' without one.
pub fn current_model(options: &[Value]) -> String {
    find_option(options, "model").map(|option| text(option, "currentValue").to_owned()).unwrap_or_default()
}

/// What a session can be set to besides its model and its mode: its other options, a boolean one as off and on.
pub fn option_choices(options: &[Value]) -> Vec<WorkerOption> {
    let (model, mode) = (find_option(options, "model"), find_option(options, "mode"));
    let others = options.iter().filter(|&option| !model.is_some_and(|model| ptr::eq(model, option)) && !mode.is_some_and(|mode| ptr::eq(mode, option)));
    let choices: Vec<Value> = others
        .map(|option| {
            let boolean = text(option, "type") == "boolean";
            let current = match option.get("currentValue") {
                Some(Value::Bool(true)) if boolean => "on",
                _ if boolean => "off",
                current => current.and_then(Value::as_str).unwrap_or_default(),
            };
            let values = if boolean {
                // a boolean option's two values, as a select's
                json!([{ "id": "off", "name": "" }, { "id": "on", "name": "" }])
            } else if text(option, "type") == "select" {
                entries(option).into_iter().map(|entry| json!({ "id": text(entry, "value"), "name": text(entry, "name"), "description": text(entry, "description") })).collect()
            } else {
                json!([])
            };
            json!({ "id": text(option, "id"), "name": text(option, "name"), "category": text(option, "category"), "current": current, "values": values })
        })
        .collect();
    stored_options(&Value::Array(choices))
}

/// The mode a session is in now, as the agent said when it was opened or loaded.
pub fn current_mode(session: &AcpSession) -> Option<String> {
    let mode = match find_option(&session.config_options, "mode") {
        Some(option) => text(option, "currentValue"),
        None => text(&session.modes, "currentModeId"),
    };
    (!mode.is_empty()).then(|| mode.to_owned())
}

/// The modes the session offers (its `mode` option, else its modes), with their names and descriptions.
pub fn offered_modes(session: &AcpSession) -> Vec<OfferedMode> {
    let (offered, id): (Vec<&Value>, _) = match find_option(&session.config_options, "mode") {
        Some(option) => (entries(option).into_iter().filter(|entry| !text(entry, "value").is_empty()).collect(), "value"),
        None => (list(&session.modes, "availableModes").iter().collect(), "id"),
    };
    offered
        .into_iter()
        .map(|entry| OfferedMode { id: text(entry, id).to_owned(), name: text(entry, "name").to_owned(), description: text(entry, "description").to_owned() })
        .collect()
}

/// The first of the wanted modes the session offers, or None when it offers none of them.
pub fn pick_mode(session: &AcpSession, wanted: &[&str]) -> Option<String> {
    let offered = match find_option(&session.config_options, "mode") {
        Some(option) => option_values(option),
        None => list(&session.modes, "availableModes").iter().map(|mode| text(mode, "id")).collect(),
    };
    wanted.iter().find(|mode| offered.contains(mode)).map(|mode| (*mode).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Vec<Value> {
        let grouped = json!({ "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "b", "options": [
            { "group": "g", "name": "G", "options": [{ "value": "a", "name": "A" }, { "value": "b" }] }, { "value": "c", "name": "C" }, { "name": "no value" }] });
        let mode = json!({ "id": "mode", "type": "select", "currentValue": "read-only", "options": [{ "value": "read-only", "name": "Read", "description": "d" }, { "value": "auto", "name": "Auto" }] });
        let web = json!({ "id": "web", "name": "Web", "type": "boolean", "currentValue": true });
        let effort = json!({ "id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "low", "options": [{ "value": "low", "name": "Low" }, { "value": "high", "name": "High", "description": "slow" }] });
        vec![grouped, mode, web, effort]
    }

    #[test]
    fn lists_the_models_of_the_model_option() {
        let models: Vec<(String, String)> = model_choices(&options()).into_iter().map(|model| (model.id, model.name)).collect();
        assert_eq!(models, [("a", "A"), ("b", "b"), ("c", "C")].map(|(id, name)| (id.to_owned(), name.to_owned())));
        assert_eq!(current_model(&options()), "b");
        assert_eq!((current_model(&[]), model_choices(&[]).len()), (String::new(), 0));
    }

    #[test]
    fn offers_what_is_neither_the_model_nor_the_mode() {
        let offered = serde_json::to_value(option_choices(&options())).unwrap();
        assert_eq!(
            offered,
            json!([
                { "id": "web", "name": "Web", "current": "on", "values": [{ "id": "off", "name": "off" }, { "id": "on", "name": "on" }] },
                { "id": "effort", "name": "Effort", "category": "thought_level", "current": "low", "values": [{ "id": "low", "name": "Low" }, { "id": "high", "name": "High", "description": "slow" }] },
            ])
        );
    }

    #[test]
    fn reads_the_modes_from_the_mode_option_else_the_sessions_modes() {
        let session = AcpSession { config_options: options(), ..AcpSession::default() };
        assert_eq!(current_mode(&session).as_deref(), Some("read-only"));
        assert_eq!(offered_modes(&session)[0], OfferedMode { id: "read-only".into(), name: "Read".into(), description: "d".into() });
        assert_eq!(pick_mode(&session, &["plan", "auto", "read-only"]).as_deref(), Some("auto"));
        let modes = AcpSession { modes: json!({ "currentModeId": "ask", "availableModes": [{ "id": "ask", "name": "Ask" }] }), ..AcpSession::default() };
        assert_eq!(current_mode(&modes).as_deref(), Some("ask"));
        assert_eq!(offered_modes(&modes), [OfferedMode { id: "ask".into(), name: "Ask".into(), description: String::new() }]);
        assert_eq!(pick_mode(&modes, &["auto", "ask"]).as_deref(), Some("ask"));
        assert_eq!(pick_mode(&modes, &["auto"]), None);
        assert_eq!((current_mode(&AcpSession::default()), offered_modes(&AcpSession::default()).len()), (None, 0));
    }
}
