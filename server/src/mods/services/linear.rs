//! Linear through the account of the Tools page (server/mod-linear.ts).

use serde_json::{Value, json};

use super::asker::{Asker, unless_disconnected};
use super::fields::{FieldOption, TicketField};
use super::moves::{TicketMove, TicketService, create_with, move_ticket, set_field};
use super::{Answered, ServiceError, ToolAccess, field, list, matches_pattern, number, optional_text, points, said, written};
use crate::base::json::Json;
use crate::i18n::st;
use crate::tools::answers::{plain_text, record_in, rows_in};

const MAX_QUERY: usize = 100;
const MAX_TITLE: usize = 255;
const MAX_TEXT: usize = 20_000;
const TICKETS: usize = 100;
const MANY: usize = 250;
const COMMENTS: usize = 50;
const DAY_MS: i64 = 24 * 3_600_000;
const DONE_SHOWN_DAYS: i64 = 14;
const DONE: [&str; 3] = ["completed", "canceled", "duplicate"];
const ORDER: [&str; 7] = ["triage", "backlog", "unstarted", "started", "completed", "canceled", "duplicate"];
const LEVELS: [&str; 5] = ["none", "urgent", "high", "normal", "low"];
const PRIORITIES: [&str; 5] = ["No priority", "Urgent", "High", "Medium", "Low"];
const FIELDS: [&str; 13] = ["id", "title", "priority", "estimate", "url", "updatedAt", "status", "statusType", "labels", "assignee", "assigneeId", "team", "teamId"];

fn refused(argument: &str) -> ServiceError {
    ServiceError::failed(format!("Linear: {argument}?"))
}

fn matching<'a>(args: &'a Json, name: &str, fits: impl Fn(&str) -> bool) -> Result<&'a str, ServiceError> {
    args.get(name).and_then(Value::as_str).filter(|value| fits(value)).ok_or_else(|| refused(name))
}

fn text_of<'a>(args: &'a Json, name: &str, max: usize) -> Result<&'a str, ServiceError> {
    written(args, name, max).ok_or_else(|| refused(name))
}

fn is_issue_key(key: &str) -> bool {
    matches_pattern!(r"^[A-Za-z][A-Za-z0-9]{0,19}-[0-9]{1,9}$", key)
}

fn is_id(id: &str) -> bool {
    matches_pattern!(r"^[A-Za-z0-9_-]{1,64}$", id)
}

/// Linear's ids of a status are UUIDs: anything else is its name.
fn is_state_id(id: &str) -> bool {
    matches_pattern!(r"(?i)^[0-9a-f]{8}-[0-9a-f-]{27}$", id)
}

fn name_of(value: &Value) -> &str {
    [value.as_str().unwrap_or_default(), said(value, "displayName"), said(value, "name")].into_iter().find(|name| !name.is_empty()).unwrap_or_default()
}

fn first<'a>(texts: impl IntoIterator<Item = &'a str>) -> &'a str {
    texts.into_iter().find(|text| !text.is_empty()).unwrap_or_default()
}

fn is_issue(row: &Json) -> bool {
    let row = Value::Object(row.clone());
    is_issue_key(first([said(&row, "identifier"), said(&row, "id")])) && !said(&row, "title").is_empty()
}

fn filled(row: &Json, key: &str) -> bool {
    row.get(key).and_then(Value::as_str).is_some_and(|value| !value.is_empty())
}

fn is_named(row: &Json) -> bool {
    filled(row, "id") && filled(row, "name")
}

fn status_of(id: &str, name: &str, kind: &str, position: usize) -> Value {
    let category = if DONE.contains(&kind) {
        "done"
    } else if kind == "started" {
        "doing"
    } else {
        "todo"
    };
    let order = ORDER.iter().position(|each| *each == kind).map_or(-1, |at| i64::try_from(at).unwrap_or_default()) * 1000 + i64::try_from(position).unwrap_or_default();
    json!({ "id": id, "name": name, "category": category, "order": order })
}

/// `raw[key].value ?? raw[key]`
fn value_of<'a>(raw: &'a Value, key: &str) -> &'a Value {
    let given = field(raw, key);
    given.get("value").filter(|value| !value.is_null()).unwrap_or(given)
}

fn ticket_of(raw: &Value, me: &str) -> Value {
    let key = first([said(raw, "identifier"), said(raw, "id")]);
    let state = Some(field(raw, "status")).filter(|status| !status.is_null()).unwrap_or_else(|| field(raw, "state"));
    let level = value_of(raw, "priority").as_f64().filter(|level| level.fract() == 0.0 && *level >= 0.0).map_or(0, |level| level as usize);
    let person = name_of(field(raw, "assignee"));
    let person_id = first([said(raw, "assigneeId"), said(field(raw, "assignee"), "id"), person]);
    let estimate = value_of(raw, "estimate");
    let priority = first([name_of(field(raw, "priority")), PRIORITIES.get(level).copied().unwrap_or_default()]);
    let labels: Vec<Value> = list(field(raw, "labels")).iter().map(name_of).filter(|name| !name.is_empty()).map(|name| json!({ "id": name, "name": name })).collect();
    let team = field(raw, "team");
    json!({
        "id": key, "key": key, "title": said(raw, "title"), "url": said(raw, "url"),
        "status": status_of(first([said(state, "id"), name_of(state)]), name_of(state), first([said(raw, "statusType"), said(state, "type")]), 0),
        "priority": { "id": level.to_string(), "name": priority, "level": LEVELS.get(level).copied().unwrap_or("none") },
        "person": if person.is_empty() { Value::Null } else { json!({ "id": person_id, "name": person, "me": !me.is_empty() && person_id == me }) },
        "labels": labels, "points": if estimate.is_number() { estimate.clone() } else { Value::Null }, "pointLabel": null, "kind": null,
        "place": { "id": first([said(raw, "teamId"), said(team, "id")]), "name": name_of(team) },
    })
}

fn team_of(ticket: &Value) -> String {
    first([said(&ticket["place"], "id"), said(&ticket["place"], "name")]).to_owned()
}

fn cycle_name(row: &Value) -> String {
    let name = said(row, "name");
    if !name.is_empty() {
        return name.to_owned();
    }
    field(row, "number").as_i64().map(|number| format!("Cycle {number}")).unwrap_or_default()
}

fn encode(of: &TicketField, value: Value) -> Value {
    if of.kind == "links" { json!([{ "url": value, "title": value }]) } else { value }
}

pub(crate) struct Linear<T: ToolAccess> {
    tool: T,
}

impl<T: ToolAccess> Linear<T> {
    pub fn new(tool: T) -> Self {
        Self { tool }
    }

    fn asker(&self) -> Asker<'_, T> {
        Asker { service: "Linear", tool: &self.tool, only_reads: st().mods.services.linear_reads, gateway: None }
    }

    async fn read(&self, name: &str, args: Value) -> Result<Value, ServiceError> {
        self.asker().read(name, args).await
    }

    async fn write(&self, name: &str, args: Value) -> Result<Value, ServiceError> {
        self.asker().write(name, args).await
    }

    async fn me(&self) -> Result<String, ServiceError> {
        let asked = async {
            let answer = self.read("get_user", json!({ "query": "me" })).await?;
            Ok(record_in(&answer, is_named).and_then(|user| user.get("id")).and_then(Value::as_str).unwrap_or_default().to_owned())
        };
        unless_disconnected(asked, String::new()).await
    }

    async fn save(&self, args: &Json, mut change: Value) -> Answered {
        change["id"] = matching(args, "key", is_issue_key)?.to_uppercase().into();
        self.write("save_issue", change).await.map(|_| Value::Null)
    }

    async fn issue_of(&self, key: &str) -> Result<Value, ServiceError> {
        let answer = self.read("get_issue", json!({ "id": key })).await?;
        record_in(&answer, is_issue).map(|issue| Value::Object(issue.clone())).ok_or_else(ServiceError::unreachable)
    }

    async fn has(&self, name: &str) -> bool {
        self.tool.names().await.is_ok_and(|names| names.iter().any(|known| known == name))
    }

    async fn takes(&self, name: &str, argument: &str) -> bool {
        self.tool.takes(name, argument).await.unwrap_or(false)
    }

    async fn saves(&self, argument: &str) -> bool {
        self.has("save_issue").await && self.takes("save_issue", argument).await
    }

    async fn choices_of(&self, name: &str, team: &str, name_one: fn(&Value) -> String) -> Result<Vec<FieldOption>, ServiceError> {
        let mut asked = if self.takes(name, "teamId").await { json!({ "teamId": team }) } else { json!({ "team": team }) };
        if self.takes(name, "limit").await {
            asked["limit"] = MANY.into();
        }
        let found = unless_disconnected(self.read(name, asked), json!({})).await?;
        let rows = rows_in(&found, |row| filled(row, "id") && !name_one(&Value::Object(row.clone())).is_empty());
        Ok(rows.into_iter().map(Value::Object).map(|row| FieldOption { id: said(&row, "id").to_owned(), name: name_one(&row) }).collect())
    }

    async fn choice(&self, issue: &Value, id: &str, name: &str, of: &str, team: &str, name_one: fn(&Value) -> String) -> Result<TicketField, ServiceError> {
        let mut options = self.choices_of(of, team, name_one).await?;
        let own = field(issue, id);
        let current = Some(name_of(own).to_owned()).filter(|name| !name.is_empty()).unwrap_or_else(|| cycle_name(own));
        let given = first([said(issue, &format!("{id}Id")), said(own, "id")]).to_owned();
        let known = options.iter().find(|option| option.id == given || option.name == current).map(|option| option.id.clone());
        let value = match known {
            Some(known) => Some(known),
            None if !given.is_empty() || !current.is_empty() => {
                let id = if given.is_empty() { current.clone() } else { given.clone() };
                options.insert(0, FieldOption { id: id.clone(), name: if current.is_empty() { given } else { current } });
                Some(id)
            }
            None => None,
        };
        Ok(TicketField { options: Some(options), ..TicketField::new(id, name, "choice", json!(value)) })
    }

    /// Linear has no fields of the user's own: these are its own, each there only when the connection may write it.
    async fn fields_from(&self, issue: &Value, team: &str) -> Result<Vec<TicketField>, ServiceError> {
        let (due, project, cycle, links) = tokio::join!(self.saves("dueDate"), self.saves("project"), self.saves("cycle"), self.saves("links"));
        let mut fields = Vec::new();
        if links {
            let attached: Vec<Value> = list(field(issue, "attachments"))
                .iter()
                .chain(list(field(issue, "links")))
                .filter(|each| said(each, "url").starts_with("https://") || said(each, "url").starts_with("http://"))
                .map(|each| json!({ "title": said(each, "title"), "url": said(each, "url") }))
                .collect();
            fields.push(TicketField::new("links", "Links", "links", attached.into()));
        }
        if due {
            let day: String = said(issue, "dueDate").chars().take(10).collect();
            fields.push(TicketField::new("dueDate", "Due date", "date", super::or_null(&day)));
        }
        let projects = async {
            match project {
                true => self.choice(issue, "project", "Project", "list_projects", team, |row| said(row, "name").to_owned()).await.map(Some),
                false => Ok(None),
            }
        };
        let cycles = async {
            match cycle {
                true => self.choice(issue, "cycle", "Cycle", "list_cycles", team, cycle_name).await.map(Some),
                false => Ok(None),
            }
        };
        let (projects, cycles) = tokio::try_join!(projects, cycles)?;
        fields.extend(projects);
        fields.extend(cycles);
        Ok(fields)
    }

    async fn moves_from(&self, ticket: &Value) -> Result<Vec<TicketMove>, ServiceError> {
        let found = self.read("list_issue_statuses", json!({ "team": team_of(ticket) })).await?;
        let mut moves: Vec<TicketMove> = rows_in(&found, |row| is_named(row) && filled(row, "type"))
            .into_iter()
            .enumerate()
            .map(|(at, row)| {
                let row = Value::Object(row);
                let (id, name) = (said(&row, "id"), said(&row, "name"));
                TicketMove { id: id.to_owned(), name: name.to_owned(), status: status_of(id, name, said(&row, "type"), at), needs: Vec::new() }
            })
            .filter(|each| each.name != said(&ticket["status"], "name"))
            .collect();
        moves.sort_by_key(|each| each.status["order"].as_i64());
        Ok(moves)
    }

    async fn tickets(&self, args: &Json) -> Answered {
        let query = match args.get("query") {
            None => "",
            Some(query) => query.as_str().filter(|query| query.encode_utf16().count() <= MAX_QUERY).ok_or_else(|| refused("query"))?,
        };
        let mine = args.get("mine") == Some(&Value::Bool(true));
        let asked = query.trim();
        if is_issue_key(asked) {
            let key = asked.to_uppercase();
            let (user, issue) = tokio::try_join!(self.me(), unless_disconnected(async { self.issue_of(&key).await.map(Some) }, None))?;
            let tickets: Vec<Value> = issue.iter().map(|issue| ticket_of(issue, &user)).collect();
            return Ok(json!({ "tickets": tickets, "more": false }));
        }
        let mut search = json!({ "limit": TICKETS, "orderBy": "updatedAt", "fields": FIELDS });
        if !asked.is_empty() {
            search["query"] = asked.into();
        }
        if mine {
            search["assignee"] = "me".into();
        } else {
            search["updatedAt"] = if asked.is_empty() { "-P30D" } else { "-P365D" }.into();
        }
        let (user, found) = tokio::try_join!(self.me(), self.read("list_issues", search))?;
        let since = crate::base::now_ms() - DONE_SHOWN_DAYS * DAY_MS;
        let old = |row: &Value| DONE.contains(&said(row, "statusType")) && said(row, "updatedAt").parse::<jiff::Timestamp>().is_ok_and(|at| at.as_millisecond() < since);
        let tickets: Vec<Value> = rows_in(&found, is_issue).into_iter().map(Value::Object).filter(|row| !mine || !old(row)).map(|row| ticket_of(&row, &user)).collect();
        let more = record_in(&found, |record| record.get("hasNextPage").is_some_and(Value::is_boolean)).is_some_and(|page| page.get("hasNextPage") == Some(&Value::Bool(true)));
        Ok(json!({ "tickets": tickets, "more": more }))
    }

    async fn ticket(&self, args: &Json) -> Answered {
        let key = matching(args, "key", is_issue_key)?.to_uppercase();
        let (user, issue, told) = tokio::try_join!(self.me(), self.issue_of(&key), self.read("list_comments", json!({ "issueId": key, "limit": COMMENTS })))?;
        let writes = self.has("save_issue").await;
        let mut ticket = ticket_of(&issue, &user);
        let team = team_of(&ticket);
        let choosing = |name: &'static str| {
            let asked = json!({ "team": team, "limit": MANY });
            async move {
                match writes {
                    true => unless_disconnected(self.read(name, asked), json!({})).await,
                    false => Ok(json!({})),
                }
            }
        };
        let (moves, fields, people, labels) = tokio::try_join!(self.moves_from(&ticket), self.fields_from(&issue, &team), choosing("list_users"), choosing("list_issue_labels"))?;
        let mut comments: Vec<Value> = rows_in(&told, |row| row.contains_key("id") && row.get("body").is_some_and(Value::is_string))
            .into_iter()
            .map(|row| {
                let row = Value::Object(row);
                let author = Some(field(&row, "author")).filter(|author| !author.is_null()).unwrap_or_else(|| field(&row, "user"));
                json!({ "id": said(&row, "id"), "author": first([name_of(author), "Linear"]), "at": said(&row, "createdAt"), "text": plain_text(said(&row, "body")) })
            })
            .collect();
        comments.sort_by(|a, b| said(a, "at").cmp(said(b, "at")));
        let people: Vec<Value> = rows_in(&people, is_named)
            .into_iter()
            .filter(|row| row.get("isActive") != Some(&Value::Bool(false)) && row.get("active") != Some(&Value::Bool(false)))
            .map(|row| json!({ "id": row["id"], "name": row["name"] }))
            .collect();
        let labels: Vec<Value> = rows_in(&labels, is_named)
            .into_iter()
            .filter(|row| row.get("isGroup") != Some(&Value::Bool(true)))
            .map(|row| json!({ "id": row["name"], "name": row["name"] }))
            .collect();
        let priorities: Vec<Value> =
            PRIORITIES.iter().zip(LEVELS).enumerate().map(|(level, (name, word))| json!({ "id": level.to_string(), "name": name, "level": word })).collect();
        ticket["text"] = plain_text(said(&issue, "description")).into();
        ticket["moves"] = serde_json::to_value(moves).unwrap_or_default();
        ticket["fields"] = serde_json::to_value(fields).unwrap_or_default();
        ticket["comments"] = comments.into();
        ticket["people"] = if writes { people.into() } else { Value::Null };
        ticket["priorities"] = if writes { priorities.into() } else { Value::Null };
        ticket["labelling"] = if writes { json!({ "options": labels }) } else { Value::Null };
        ticket["estimating"] = if writes { json!({ "free": true }) } else { Value::Null };
        Ok(ticket)
    }

    async fn create(&self, args: &Json) -> Answered {
        let text = optional_text(args, MAX_TEXT).ok_or_else(|| refused("text"))?;
        let (team, title) = (matching(args, "project", is_id)?, text_of(args, "title", MAX_TITLE)?);
        let made = create_with(
            args,
            async || self.fields_from(&json!({}), team).await,
            encode,
            async |values: Json| {
                let mut asked = json!({ "team": team, "title": title, "assignee": "me" });
                if !text.is_empty() {
                    asked["description"] = text.into();
                }
                for (name, value) in values {
                    asked[name] = value;
                }
                self.write("save_issue", asked).await
            },
        )
        .await?;
        let issue = record_in(&made, is_issue).map_or(Value::Null, |issue| Value::Object(issue.clone()));
        Ok(json!({ "id": super::or_null(first([said(&issue, "identifier"), said(&issue, "id")])), "assigned": true }))
    }

    pub async fn run(&self, operation: &str, args: &Json) -> Answered {
        let key = || matching(args, "key", is_issue_key).map(str::to_uppercase);
        match operation {
            "tickets" => self.tickets(args).await,
            "ticket" => self.ticket(args).await,
            "moves" => {
                let ticket = ticket_of(&self.issue_of(&key()?).await?, "");
                Ok(serde_json::to_value(self.moves_from(&ticket).await?).unwrap_or_default())
            }
            "move" => move_ticket(args, is_state_id, &OfTicket { linear: self, key: key()? }).await.map(|()| Value::Null),
            "set" => set_field(args, &OfTicket { linear: self, key: key()? }).await.map(|()| Value::Null),
            "assign" => {
                let person = match args.get("person") {
                    Some(Value::Null) => Value::Null,
                    _ => matching(args, "person", is_id)?.into(),
                };
                self.save(args, json!({ "assignee": person })).await
            }
            "prioritize" => {
                let level: u8 = matching(args, "priority", |level| matches_pattern!("^[0-4]$", level))?.parse().unwrap_or_default();
                self.save(args, json!({ "priority": level })).await
            }
            "label" => {
                let change = if args.get("on") == Some(&Value::Bool(true)) { "addLabels" } else { "removeLabels" };
                let label = matching(args, "label", |label| !label.is_empty() && !label.contains('\n') && label.encode_utf16().count() <= 255)?;
                self.save(args, json!({ (change): [label] })).await
            }
            "estimate" => {
                let asked = points(args).ok_or_else(|| refused("points"))?;
                self.save(args, json!({ "estimate": asked.as_f64().map_or(Value::Null, number) })).await
            }
            "comment" => {
                let key = key()?;
                let body = text_of(args, "text", MAX_TEXT)?;
                self.write("save_comment", json!({ "issueId": key, "body": body })).await.map(|_| Value::Null)
            }
            "projects" => {
                let found = self.read("list_teams", json!({ "limit": MANY })).await?;
                Ok(rows_in(&found, is_named).into_iter().map(|row| json!({ "id": row["id"], "name": row["name"] })).collect())
            }
            "kinds" => Ok(json!([])),
            "create" => self.create(args).await,
            _ => Err(ServiceError::unknown(operation)),
        }
    }
}

struct OfTicket<'a, T: ToolAccess> {
    linear: &'a Linear<T>,
    key: String,
}

impl<T: ToolAccess> OfTicket<'_, T> {
    async fn save(&self, mut change: Value) -> Result<(), ServiceError> {
        change["id"] = self.key.as_str().into();
        self.linear.write("save_issue", change).await.map(drop)
    }
}

impl<T: ToolAccess> TicketService for OfTicket<'_, T> {
    async fn fields(&self) -> Result<Vec<TicketField>, ServiceError> {
        let issue = self.linear.issue_of(&self.key).await?;
        let team = team_of(&ticket_of(&issue, ""));
        self.linear.fields_from(&issue, &team).await
    }

    async fn moves(&self) -> Result<Vec<TicketMove>, ServiceError> {
        let ticket = ticket_of(&self.linear.issue_of(&self.key).await?, "");
        self.linear.moves_from(&ticket).await
    }

    fn encode(&self, of: &TicketField, value: Value) -> Value {
        encode(of, value)
    }

    async fn edit(&self, values: Json) -> Result<(), ServiceError> {
        self.save(values.into()).await
    }

    async fn go(&self, to: &str, _values: Json) -> Result<(), ServiceError> {
        self.save(json!({ "state": to })).await
    }
}
