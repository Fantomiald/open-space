//! Moving, filling and creating a ticket, the same way for each service: what is given is checked against the ticket's own
//! fields, and a refusal comes back with the fields to fill (a workflow that wants a deliverable before a review).

use serde::Serialize;
use serde_json::Value;
use shared::types::ModRefusal;

use super::fields::{TicketField, checked_value, field_named, fields_to_fill, given_values};
use super::{ServiceError, matches_pattern};
use crate::base::json::Json;
use crate::i18n::st;

#[derive(Debug, Serialize)]
pub(super) struct TicketMove {
    pub id: String,
    pub name: String,
    pub status: Value,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<TicketField>,
}

/// A service's side of it: values go out by field id, as the service takes them.
pub(super) trait TicketService {
    async fn fields(&self) -> Result<Vec<TicketField>, ServiceError>;
    async fn moves(&self) -> Result<Vec<TicketMove>, ServiceError>;
    fn encode(&self, field: &TicketField, value: Value) -> Value;
    async fn edit(&self, values: Json) -> Result<(), ServiceError>;
    async fn go(&self, to: &str, values: Json) -> Result<(), ServiceError>;
}

const MAX_NAME: usize = 255;

fn encoded(fields: &[TicketField], given: &[(&String, &Value)], encode: impl Fn(&TicketField, Value) -> Value) -> Result<Json, ServiceError> {
    let mut values = Json::new();
    for &(name, value) in given {
        let field = field_named(fields, name)?;
        values.insert(field.id.clone(), encode(field, checked_value(field, value)?));
    }
    Ok(values)
}

/// `refused` with the fields it is about; `fields` is read only then.
async fn telling_fields(refused: ServiceError, fields: impl Future<Output = Result<Vec<TicketField>, ServiceError>>) -> ServiceError {
    if refused.reason == ModRefusal::Disconnected {
        return refused;
    }
    let known = fields.await.unwrap_or_default();
    ServiceError { fields: fields_to_fill(&known, &refused.message, &refused.named), ..ServiceError::failed(refused.message) }
}

pub(super) async fn set_field(args: &Json, service: &impl TicketService) -> Result<(), ServiceError> {
    let name = args.get("field").and_then(Value::as_str).unwrap_or_default().to_owned();
    let value = args.get("value").cloned().unwrap_or_default();
    let values = encoded(&service.fields().await?, &[(&name, &value)], |field, value| service.encode(field, value))?;
    service.edit(values).await
}

/// `move`: the id of a move, or the name of the status wanted. `set`: fields to fill first, by id or name. `is_id`: whether
/// what was asked is an id of the service's.
pub(super) async fn move_ticket(args: &Json, is_id: impl Fn(&str) -> bool, service: &impl TicketService) -> Result<(), ServiceError> {
    let asked = args.get("move").and_then(Value::as_str).unwrap_or_default().trim();
    let given = given_values(args.get("set"))?;
    let no_move = |asked: &str, known: &[String]| ServiceError::failed((st().mods.services.no_move)(asked, known));
    if asked.is_empty() || asked.encode_utf16().count() > MAX_NAME {
        return Err(no_move(super::start(asked, MAX_NAME), &[]));
    }
    let by_name = !is_id(asked);
    let moves = if by_name || !given.is_empty() { service.moves().await? } else { Vec::new() };
    let wanted = asked.to_lowercase();
    let status_name = |each: &TicketMove| super::said(&each.status, "name").to_owned();
    let found = moves
        .iter()
        .find(|each| each.id == asked)
        .or_else(|| moves.iter().find(|each| status_name(each).to_lowercase() == wanted))
        .or_else(|| moves.iter().find(|each| each.name.to_lowercase() == wanted));
    if by_name && found.is_none() {
        let mut known: Vec<String> = Vec::new();
        for name in moves.iter().map(status_name) {
            if !known.contains(&name) {
                known.push(name);
            }
        }
        return Err(no_move(asked, &known));
    }
    let needs: &[TicketField] = found.map_or(&[], |found| &found.needs);
    let every = async || -> Result<Vec<TicketField>, ServiceError> {
        let mut all = needs.to_vec();
        all.extend(service.fields().await?.into_iter().filter(|field| !needs.iter().any(|need| need.id == field.id)));
        Ok(all)
    };
    let values = if given.is_empty() { Json::new() } else { encoded(&every().await?, &given, |field, value| service.encode(field, value))? };
    let (on_move, first): (Json, Json) = values.into_iter().partition(|(id, _)| needs.iter().any(|need| need.id == *id));
    let done = async {
        if !first.is_empty() {
            service.edit(first).await?;
        }
        service.go(found.map_or(asked, |found| &found.id), on_move).await
    };
    match done.await {
        Ok(()) => Ok(()),
        Err(refused) => Err(telling_fields(refused, every()).await),
    }
}

/// Creates with the fields given in `set`, read from what the project asks for.
pub(super) async fn create_with<T>(
    args: &Json,
    needs: impl AsyncFn() -> Result<Vec<TicketField>, ServiceError>,
    encode: impl Fn(&TicketField, Value) -> Value,
    create: impl AsyncFnOnce(Json) -> Result<T, ServiceError>,
) -> Result<T, ServiceError> {
    let given = given_values(args.get("set"))?;
    let values = if given.is_empty() { Json::new() } else { encoded(&needs().await?, &given, encode)? };
    match create(values).await {
        Ok(made) => Ok(made),
        Err(refused) => Err(telling_fields(refused, needs()).await),
    }
}

/// An id of a move in Jira.
pub(super) fn is_numeric(id: &str) -> bool {
    matches_pattern!(r"^[0-9]{1,19}$", id)
}
