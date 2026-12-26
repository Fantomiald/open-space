//! The fields a ticket has of its own, whatever its project calls them (a deliverable's address, points, a due date):
//! read from what the service says can be changed, drawn by the mod's page and set by an agent through the same shape.

use serde::Serialize;
use serde_json::{Value, json};
use url::Url;

use super::{ServiceError, field, list, matches_pattern, number, objects, said};
use crate::base::json::{Json, as_json};
use crate::i18n::st;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldOption {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TicketField {
    pub id: String,
    pub name: String,
    /// text, long, url, number, date, choice, choices, words, person, links, or shown (read only)
    pub kind: &'static str,
    /// an option or a person by id, several as a list
    pub value: Value,
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<FieldOption>>,
    /// the name of the person in `value`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// the ticket's points, which its card shows too
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub points: bool,
}

impl TicketField {
    pub(crate) fn new(id: &str, name: &str, kind: &'static str, value: Value) -> Self {
        Self { id: id.to_owned(), name: name.to_owned(), kind, value, required: false, options: None, label: None, points: false }
    }
}

const MAX_LINE: usize = 255;
const MAX_LONG: usize = 20_000;
const MAX_LIST: usize = 100;
const OWN_ROWS: [&str; 15] = [
    "summary",
    "description",
    "priority",
    "labels",
    "assignee",
    "issuetype",
    "project",
    "comment",
    "attachment",
    "issuelinks",
    "environment",
    "issuerestriction",
    "timetracking",
    "worklog",
    "parent",
];

fn own_row(id: &str) -> bool {
    OWN_ROWS.contains(&id) || ["reporter", "security"].contains(&id)
}

/// A name of what a value holds: itself, its `value`, `name` or `displayName`.
fn name_of(raw: &Value) -> &str {
    [raw.as_str().unwrap_or_default(), said(raw, "value"), said(raw, "name"), said(raw, "displayName")].into_iter().find(|name| !name.is_empty()).unwrap_or_default()
}

fn id_of(raw: &Value) -> String {
    match field(raw, "id") {
        Value::Number(id) => id.to_string(),
        id => id.as_str().unwrap_or_default().to_owned(),
    }
}

fn custom_kind(own: &str) -> Option<&'static str> {
    Some(match own {
        "url" => "url",
        "textfield" => "text",
        "textarea" => "long",
        "float" | "jsw-story-points" => "number",
        "datepicker" | "duedate" => "date",
        "select" | "radiobuttons" => "choice",
        "multiselect" | "multicheckboxes" | "components" | "fixVersions" | "versions" => "choices",
        "labels" => "words",
        "userpicker" => "person",
        "gh-sprint" | "datetime" | "cascadingselect" => "shown",
        _ => return None,
    })
}

fn kind_of(schema: &Value) -> Option<&'static str> {
    let first = |keys: &[&str]| keys.iter().map(|key| said(schema, key)).find(|value| !value.is_empty()).unwrap_or_default();
    let (kind, custom) = (first(&["inputType", "type"]), first(&["fieldType", "custom", "system"]));
    if let Some(known) = custom_kind(custom.rsplit(':').next().unwrap_or_default()) {
        return Some(known);
    }
    if !custom.is_empty() {
        return match kind {
            "number" => Some("number"),
            "date" => Some("date"),
            _ => None,
        };
    }
    match kind {
        "array" => match said(schema, "items") {
            "option" | "component" | "version" => Some("choices"),
            "string" => Some("words"),
            _ => None,
        },
        "string" => Some("text"),
        "number" => Some("number"),
        "date" => Some("date"),
        "option" => Some("choice"),
        "user" => Some("person"),
        _ => None,
    }
}

fn shown_value(raw: &Value) -> Value {
    let all: Vec<&Value> = objects(raw).collect();
    let state = |wanted: &str| all.iter().find(|each| said(each, "state") == wanted);
    if let Some(sprint) = state("active").or_else(|| state("future")).or_else(|| all.last()) {
        return super::or_null(name_of(sprint));
    }
    let parts: Vec<&str> = [name_of(raw), name_of(field(raw, "child"))].into_iter().filter(|part| !part.is_empty()).collect();
    super::or_null(&parts.join(" / "))
}

/// The text of a long field when plain text says it whole, and whether writing it back would keep its layout.
pub type LongText = fn(&Value) -> (String, bool);

fn read(id: &str, about: &Value, raw: &Value, long_text: LongText) -> Option<TicketField> {
    let schema = field(about, "schema");
    let kind = kind_of(schema)?;
    let name = Some(said(about, "name")).filter(|name| !name.is_empty()).unwrap_or(id);
    let required = field(about, "required") == &Value::Bool(true) && field(about, "hasDefaultValue") != &Value::Bool(true);
    let set = about.get("operations").and_then(Value::as_array).is_none_or(|operations| operations.iter().any(|each| each == "set"));
    let made = |kind, value| TicketField { required, ..TicketField::new(id, name, kind, value) };
    if kind == "long" {
        let (text, whole) = long_text(raw);
        return Some(made(if whole && set { "long" } else { "shown" }, super::or_null(&text)));
    }
    if kind == "shown" || !set {
        return Some(made("shown", shown_value(raw)));
    }
    Some(match kind {
        "number" => {
            let points = matches_pattern!("(?i)^story points?( estimate)?$", name)
                || ["fieldType", "custom"].map(|key| said(schema, key)).into_iter().find(|value| !value.is_empty()).unwrap_or_default().ends_with(":jsw-story-points");
            TicketField { points, ..made(kind, if raw.is_number() { raw.clone() } else { Value::Null }) }
        }
        "person" => TicketField { label: Some(name_of(raw).to_owned()), ..made(kind, super::or_null(said(raw, "accountId"))) },
        "words" => made(kind, list(raw).iter().filter(|each| each.is_string()).cloned().collect()),
        "choice" | "choices" => {
            let kept = objects(field(about, "allowedValues")).filter(|each| field(each, "archived") != &Value::Bool(true) && field(each, "disabled") != &Value::Bool(true));
            let mut options: Vec<FieldOption> =
                kept.map(|each| FieldOption { id: id_of(each), name: name_of(each).to_owned() }).filter(|each| !each.id.is_empty() && !each.name.is_empty()).collect();
            let given: Vec<&Value> = match raw {
                Value::Array(all) => all.iter().collect(),
                Value::Null | Value::Bool(false) => Vec::new(),
                Value::String(text) if text.is_empty() => Vec::new(),
                one => vec![one],
            };
            let chosen: Vec<String> = given
                .into_iter()
                .map(|each| {
                    let known = options.iter().find(|option| option.id == id_of(each)).or_else(|| options.iter().find(|option| option.name == name_of(each)));
                    if let Some(known) = known {
                        return known.id.clone();
                    }
                    let id = Some(id_of(each)).filter(|id| !id.is_empty()).unwrap_or_else(|| name_of(each).to_owned());
                    options.push(FieldOption { id: id.clone(), name: name_of(each).to_owned() });
                    id
                })
                .collect();
            let value = if kind == "choices" { json!(chosen) } else { json!(chosen.first()) };
            TicketField { options: Some(options), ..made(kind, value) }
        }
        _ => made(kind, super::or_null(raw.as_str().unwrap_or_default())),
    })
}

/// The fields described in `about` (by id, or a list naming its `fieldId`), with their values; those the page draws on a
/// row of its own are left out.
pub(crate) fn fields_of<'a>(about: &Value, given: impl Fn(&str) -> &'a Value, long_text: LongText) -> Vec<TicketField> {
    let entries: Vec<(&str, &Value)> = match about {
        Value::Array(all) => {
            all.iter().filter(|each| each.is_object()).map(|each| (Some(said(each, "fieldId")).filter(|id| !id.is_empty()).unwrap_or_else(|| said(each, "id")), each)).collect()
        }
        other => as_json(other).iter().map(|(id, each)| (id.as_str(), each)).collect(),
    };
    let mut fields: Vec<TicketField> = entries
        .into_iter()
        .filter(|(id, _)| !id.is_empty() && !own_row(id))
        .filter_map(|(id, each)| read(id, each, given(id), long_text))
        .filter(|field| field.kind != "shown" || !field.value.is_null() || field.required)
        .collect();
    fields.sort_by_key(|field| match field.kind {
        "url" => 0,
        "number" => 1,
        "shown" => 3,
        _ => 2,
    });
    fields
}

pub(crate) fn shown_field(id: &str, name: &str, value: &str) -> Option<TicketField> {
    (!value.is_empty()).then(|| TicketField::new(id, name, "shown", value.into()))
}

/// The field asked by its id or its name.
pub(crate) fn field_named<'a>(fields: &'a [TicketField], asked: &str) -> Result<&'a TicketField, ServiceError> {
    let wanted = asked.trim().to_lowercase();
    let found = fields.iter().find(|field| field.id.to_lowercase() == wanted).or_else(|| fields.iter().find(|field| field.name.to_lowercase() == wanted));
    found.filter(|field| field.kind != "shown").ok_or_else(|| {
        let known: Vec<String> = fields.iter().filter(|field| field.kind != "shown").map(|field| field.name.clone()).collect();
        ServiceError::failed((st().mods.services.no_field)(asked, &known))
    })
}

/// What was given for a field, checked: an option by its id (it may be asked by name), a list as a list, null to empty it.
pub(crate) fn checked_value(of: &TicketField, given: &Value) -> Result<Value, ServiceError> {
    let options = of.options.as_deref().unwrap_or_default();
    let bad = || ServiceError::failed((st().mods.services.bad_value)(&of.name, &options.iter().map(|each| each.name.clone()).collect::<Vec<_>>()));
    let many = of.kind == "choices" || of.kind == "words";
    if given.is_null() || given == "" {
        return Ok(if many { json!([]) } else { Value::Null });
    }
    let listed = || {
        let all = given.as_array().map_or_else(|| vec![given], |all| all.iter().collect());
        (all.len() <= MAX_LIST).then_some(all).ok_or_else(bad)
    };
    let option = |asked: &Value| {
        let text = asked.as_str().map_or_else(|| asked.to_string(), str::to_owned);
        let wanted = text.trim().to_lowercase();
        let found = options.iter().find(|each| asked.as_str() == Some(&each.id)).or_else(|| options.iter().find(|each| each.name.to_lowercase() == wanted));
        found.map(|each| each.id.clone()).ok_or_else(bad)
    };
    let unique = |all: Vec<String>| {
        let mut kept: Vec<String> = Vec::new();
        for each in all {
            if !kept.contains(&each) {
                kept.push(each);
            }
        }
        json!(kept)
    };
    match of.kind {
        "number" => {
            let value = match given {
                Value::String(text) => text.trim().parse::<f64>().ok(),
                other => other.as_f64(),
            };
            value.filter(|value| value.is_finite()).map(number).ok_or_else(bad)
        }
        "choice" => option(given).map(Value::from),
        "choices" => Ok(unique(listed()?.into_iter().map(option).collect::<Result<_, _>>()?)),
        "words" => {
            let word = |each: &Value| each.as_str().filter(|word| matches_pattern!(r"^\S{1,255}$", word)).map(str::to_owned).ok_or_else(bad);
            Ok(unique(listed()?.into_iter().map(word).collect::<Result<_, _>>()?))
        }
        "shown" => Err(bad()),
        kind => {
            let text = given.as_str().ok_or_else(bad)?.trim();
            let fits = match kind {
                "date" => matches_pattern!(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}$", text) && text.parse::<jiff::civil::Date>().is_ok(),
                "person" => matches_pattern!(r"^[A-Za-z0-9_:-]{1,128}$", text),
                "url" | "links" => Url::parse(text).is_ok_and(|url| matches!(url.scheme(), "http" | "https")),
                _ => text.encode_utf16().count() <= if kind == "long" { MAX_LONG } else { MAX_LINE },
            };
            fits.then(|| text.into()).ok_or_else(bad)
        }
    }
}

/// A checked value as Jira takes it.
pub(crate) fn jira_value(kind: &str, value: Value, long: fn(&str) -> Value, person: fn(&str) -> Value) -> Value {
    match value {
        Value::Array(all) if kind == "choices" => all.into_iter().map(|id| json!({ "id": id })).collect(),
        Value::String(text) => match kind {
            "choice" => json!({ "id": text }),
            "person" => person(&text),
            "long" => long(&text),
            _ => Value::String(text),
        },
        other => other,
    }
}

/// The fields a refusal is about: those the service names, else those whose name is in what it says.
pub(crate) fn fields_to_fill(fields: &[TicketField], message: &str, ids: &[String]) -> Vec<TicketField> {
    let message = message.to_lowercase();
    let open = || fields.iter().filter(|field| field.kind != "shown");
    let named: Vec<TicketField> = open().filter(|field| ids.contains(&field.id)).cloned().collect();
    if !named.is_empty() {
        return named;
    }
    let letter = |char: Option<char>| char.is_some_and(char::is_alphanumeric);
    let whole = |name: &str| message.find(name).is_some_and(|at| !letter(message[..at].chars().next_back()) && !letter(message[at + name.len()..].chars().next()));
    open().filter(|field| whole(&field.name.to_lowercase())).cloned().collect()
}

/// The values the page or an agent gives several fields at once, by id or name.
pub(crate) fn given_values(raw: Option<&Value>) -> Result<Vec<(&String, &Value)>, ServiceError> {
    let object: Option<&Json> = match raw {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(value) => value.as_object(),
    };
    object.filter(|given| given.len() <= MAX_LIST).map(|given| given.iter().collect()).ok_or_else(|| ServiceError::failed("set?"))
}
