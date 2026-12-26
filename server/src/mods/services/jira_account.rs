//! Jira through the account of the Tools page (server/mod-jira-account.ts): the same operations as with a key, asked to
//! Atlassian's own tools, whose answers are turned into what the mod's page draws.

use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use url::Url;

use super::asker::{Asker, Gateway, unless_disconnected};
use super::fields::{LongText, TicketField, fields_of, jira_value, shown_field};
use super::jira::{
    LIST_FIELDS, MAX_TEXT, MAX_TICKETS, MAX_TITLE, is_account_id, is_issue_key, is_points_name, level_of, matching, query_of, refused, status_of, text_of, ticket_of, tickets_jql,
};
use super::moves::{TicketMove, TicketService, create_with, is_numeric, move_ticket, set_field};
use super::{Answered, Kept, ServiceError, ToolAccess, field, list, matches_pattern, number, one_line, optional_text, points, said};
use crate::base::json::{Json, as_json};
use crate::i18n::st;
use crate::tools::answers::{plain_text, record_in, rows_in};

const PLACE_KEPT: Duration = Duration::from_secs(5 * 60);
const COMMENTS: usize = 50;
const PEOPLE: usize = 100;

/// The site of an account that has Jira, and who the account is there.
#[derive(Debug, Clone)]
pub struct Place {
    site: String,
    host: String,
    me: String,
    /// the field of the points; None until a ticket told
    points: Option<Option<String>>,
}

fn is_custom_field(id: &str) -> bool {
    matches_pattern!(r"^customfield_[0-9]{1,12}$", id)
}

fn is_project_key(key: &str) -> bool {
    matches_pattern!(r"^[A-Za-z][A-Za-z0-9_]{0,19}$", key)
}

fn is_kind(kind: &str) -> bool {
    !kind.is_empty() && !kind.contains('\n') && kind.encode_utf16().count() <= 100
}

fn is_issue(row: &Json) -> bool {
    row.get("key").and_then(Value::as_str).is_some_and(is_issue_key) && row.get("fields").is_some_and(Value::is_object)
}

fn filled(row: &Json, key: &str) -> bool {
    row.get(key).and_then(Value::as_str).is_some_and(|value| !value.is_empty())
}

fn issue_in(answer: &Value) -> Option<Value> {
    record_in(answer, is_issue).map(|issue| Value::Object(issue.clone()))
}

fn points_in(answer: &Value, depth: usize) -> Option<String> {
    let entries: Vec<(String, &Value)> = match answer {
        Value::Object(fields) => fields.iter().map(|(key, value)| (key.clone(), value)).collect(),
        Value::Array(all) => all.iter().enumerate().map(|(at, value)| (at.to_string(), value)).collect(),
        _ => return None,
    };
    if depth > 6 {
        return None;
    }
    entries.into_iter().find_map(|(key, value)| {
        let ids = [key.as_str(), said(value, "id"), said(value, "key"), said(value, "fieldId")];
        let names = [key.as_str(), value.as_str().unwrap_or_default(), said(value, "name")];
        let own = names.iter().any(|name| is_points_name(name)).then(|| ids.iter().find(|id| is_custom_field(id))).flatten();
        own.map(|id| (*id).to_owned()).or_else(|| points_in(value, depth + 1))
    })
}

/// The fields a ticket's answer says can be changed, however it wraps them.
fn editable_section(answer: &Value) -> Option<&Value> {
    let is_section = |(key, value): &(&String, &Value)| matches_pattern!("(?i)editable.*fields|editmeta", key) && (value.is_object() || value.is_array());
    let holder = record_in(answer, |record| record.iter().any(|entry| is_section(&entry)))?;
    let section = holder.iter().find(is_section)?.1;
    Some(section.get("fields").filter(|fields| fields.is_object()).unwrap_or(section))
}

/// Whether `of` can be changed: its description when the answer gives one, true when it only names it, None when the
/// answer says nothing of what can be changed.
fn editable_in<'a>(answer: &'a Value, of: &str) -> Option<Option<&'a Value>> {
    let fields = editable_section(answer)?;
    Some(match fields {
        Value::Array(all) => all.iter().find(|each| each.as_str() == Some(of) || ["id", "key", "fieldId"].iter().any(|key| said(each, key) == of)),
        other => other.get(of),
    })
}

fn can_edit(answer: &Value, of: &str) -> bool {
    match editable_in(answer, of) {
        None => true,
        Some(found) => found.is_some_and(|found| !matches!(found, Value::Null | Value::Bool(false))),
    }
}

fn priorities_in(described: Option<&Value>) -> Vec<Value> {
    let allowed = described.map_or(&[][..], |described| list(field(described, "allowedValues")));
    allowed
        .iter()
        .filter_map(|each| {
            let name = each.as_str().filter(|name| !name.is_empty()).unwrap_or_else(|| said(each, "name"));
            let id = Some(said(each, "id")).filter(|id| !id.is_empty()).unwrap_or(name);
            (!name.is_empty()).then(|| json!({ "id": id, "name": name, "level": level_of(id, name) }))
        })
        .collect()
}

fn markdown(raw: &Value) -> (String, bool) {
    let text = raw.as_str().unwrap_or_default();
    let marked = matches_pattern!("(?i)</?[a-z]", text);
    (if marked { plain_text(text) } else { text.to_owned() }, !marked)
}

const MARKDOWN: LongText = markdown;

fn encode(of: &TicketField, value: Value) -> Value {
    jira_value(of.kind, value, |text| text.into(), |id| json!({ "id": id }))
}

fn listed(values: Json) -> Value {
    values.into_iter().map(|(id, value)| json!({ "id": id, "value": value })).collect()
}

/// A ticket's own fields with their values; those only read when the connection may not write.
fn own_fields(answer: &Value, issue: &Value, writes: bool) -> Vec<TicketField> {
    let fields = field(issue, "fields");
    let custom: Vec<&Value> = as_json(field(fields, "customFields")).values().filter(|each| each.is_object()).collect();
    let value_of =
        |id: &str| custom.iter().find(|each| said(each, "id") == id).map(|each| field(each, "value")).filter(|value| !value.is_null()).unwrap_or_else(|| field(fields, id));
    let described = editable_section(answer).cloned().unwrap_or_else(|| json!({}));
    let mut found = fields_of(&described, value_of, MARKDOWN);
    if !writes {
        found = found
            .into_iter()
            .filter_map(|each| {
                let shown = match &each.value {
                    Value::String(text) => text.clone(),
                    Value::Number(number) => number.to_string(),
                    _ => return None,
                };
                let option = each.options.as_ref().and_then(|options| options.iter().find(|option| each.value.as_str() == Some(&option.id))).map(|option| option.name.clone());
                shown_field(&each.id, &each.name, &each.label.clone().or(option).unwrap_or(shown))
            })
            .collect();
    }
    let parent = field(fields, "parent");
    let parts: Vec<&str> = [said(parent, "key"), said(field(parent, "fields"), "summary")].into_iter().filter(|part| !part.is_empty()).collect();
    found.extend(shown_field("parent", "Parent", &parts.join(" · ")));
    found.extend(shown_field("reporter", "Reporter", said(field(fields, "reporter"), "displayName")));
    found
}

fn ticket_from(raw: &Value, place: &Place) -> Value {
    let fields = field(raw, "fields");
    let (project, key, link) = (field(fields, "project"), said(raw, "key"), said(raw, "webUrl"));
    let custom = as_json(field(fields, "customFields")).iter().find(|(name, _)| is_points_name(name)).map(|(_, value)| field(value, "value")).filter(|value| !value.is_null());
    let own = place.points.as_ref().and_then(Option::as_deref).map(|id| field(fields, id));
    let mut raw = raw.clone();
    raw["fields"]["points"] = custom.or(own).cloned().unwrap_or_default();
    let mut ticket = ticket_of(&raw, &place.host, &place.me, &["points".to_owned()]);
    let prefix = key.split('-').next().unwrap_or_default();
    let or_prefix = |of: &str| Some(said(project, of)).filter(|value| !value.is_empty()).unwrap_or(prefix).to_owned();
    if link.starts_with("https://") {
        ticket["url"] = link.into();
    }
    ticket["place"] = json!({ "id": or_prefix("key"), "name": or_prefix("name") });
    ticket
}

pub(crate) struct JiraAccount<T: ToolAccess> {
    account: String,
    tool: T,
    kept: Rc<Kept>,
}

impl<T: ToolAccess> JiraAccount<T> {
    pub fn new(account: &str, tool: T, kept: Rc<Kept>) -> Self {
        Self { account: account.to_owned(), tool, kept }
    }

    fn asker(&self) -> Asker<'_, T> {
        let wrap = |name: &str, args: Value| json!({ "name": name, "cloudId": args["cloudId"], "inputs": args });
        Asker { service: "Jira", tool: &self.tool, only_reads: st().mods.services.jira_reads, gateway: Some(Gateway { reads: "executeRead", writes: "executeWrite", wrap }) }
    }

    async fn read(&self, name: &str, args: Value) -> Result<Value, ServiceError> {
        self.asker().read(name, args).await
    }

    async fn write(&self, name: &str, args: Value) -> Result<Value, ServiceError> {
        self.asker().write(name, args).await
    }

    async fn find_place(&self) -> Result<Place, ServiceError> {
        let (found, user) = tokio::try_join!(self.read("getAccessibleAtlassianResources", json!({})), self.read("atlassianUserInfo", json!({})))?;
        let sites = rows_in(&found, |row| filled(row, "cloudId") || filled(row, "id"));
        let any = |row: &Json, list_of: &str, fits: fn(&Value) -> bool| row.get(list_of).and_then(Value::as_array).is_some_and(|all| all.iter().any(fits));
        let site = sites
            .iter()
            .find(|row| any(row, "products", |product| said(product, "id").to_lowercase().contains("jira")))
            .or_else(|| sites.iter().find(|row| any(row, "scopes", |scope| scope.as_str().is_some_and(|scope| scope.contains("jira")))))
            .or_else(|| sites.first())
            .ok_or_else(|| ServiceError::failed(st().mods.services.jira_no_site))?;
        let site = Value::Object(site.clone());
        let who = record_in(&user, |record| filled(record, "accountId") || filled(record, "account_id")).map_or(Value::Null, |who| Value::Object(who.clone()));
        let first = |of: &Value, keys: [&str; 2]| keys.iter().map(|key| said(of, key)).find(|value| !value.is_empty()).unwrap_or_default().to_owned();
        let host = Url::parse(said(&site, "url")).ok().and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_default();
        Ok(Place { site: first(&site, ["cloudId", "id"]), host, me: first(&who, ["accountId", "account_id"]), points: None })
    }

    // ponytail: two calls at once before the first is kept both look for the site; share the lookup if it is felt
    async fn place(&self) -> Result<Place, ServiceError> {
        if let Some((at, place)) = self.kept.places.borrow().get(&self.account)
            && at.elapsed() < PLACE_KEPT
        {
            return Ok(place.clone());
        }
        let place = self.find_place().await?;
        self.kept.places.borrow_mut().insert(self.account.clone(), (Instant::now(), place.clone()));
        Ok(place)
    }

    fn keep_points(&self, points: Option<String>) {
        if let Some((_, place)) = self.kept.places.borrow_mut().get_mut(&self.account) {
            place.points = Some(points);
        }
    }

    async fn read_issue(&self, key: &str, mut extra: Value) -> Result<Value, ServiceError> {
        extra["cloudId"] = self.place().await?.site.into();
        extra["issueIdOrKey"] = key.into();
        self.read("getJiraIssue", extra).await
    }

    async fn edit(&self, key: &str, fields: Json) -> Result<(), ServiceError> {
        let site = self.place().await?.site;
        self.write("editJiraIssue", json!({ "cloudId": site, "issueIdOrKey": key, "fields": listed(fields) })).await.map(drop)
    }

    async fn may_write(&self) -> bool {
        self.tool.names().await.is_ok_and(|names| names.iter().any(|name| name == "editJiraIssue" || name == "executeWrite"))
    }

    async fn points_field(&self, key: &str) -> Result<Option<String>, ServiceError> {
        if let Some(known) = self.place().await?.points {
            return Ok(known);
        }
        let found = unless_disconnected(self.read_issue(key, json!({ "view": "evidence", "includeEditableFields": true })), json!({})).await?;
        let points = points_in(&found, 0);
        self.keep_points(points.clone());
        Ok(points)
    }

    async fn moves_of(&self, key: &str) -> Result<Vec<TicketMove>, ServiceError> {
        let site = self.place().await?.site;
        let found = self.read("listJiraIssueTransitions", json!({ "cloudId": site, "issueIdOrKey": key, "expand": "transitions.fields" })).await?;
        let rows = rows_in(&found, |row| row.get("id").is_some_and(|id| !id.is_null() && id != "") && (row.contains_key("to") || row.contains_key("toStatus")));
        Ok(rows
            .into_iter()
            .map(|row| {
                let row = Value::Object(row);
                let to = row.get("to").filter(|to| !to.is_null()).unwrap_or_else(|| field(&row, "toStatus"));
                let status = to.as_str().map_or_else(|| status_of(to), |name| status_of(&json!({ "id": name, "name": name })));
                let needs = fields_of(field(&row, "fields"), |_| &Value::Null, MARKDOWN).into_iter().filter(|field| field.required).collect();
                let id = field(&row, "id");
                TicketMove { id: id.as_str().map_or_else(|| id.to_string(), str::to_owned), name: said(&row, "name").to_owned(), status, needs }
            })
            .collect())
    }

    async fn kinds_of(&self, project: &str) -> Result<Vec<Value>, ServiceError> {
        let site = self.place().await?.site;
        let found = self.read("listJiraProjectIssueTypesMetadata", json!({ "cloudId": site, "projectIdOrKey": project })).await?;
        let rows = rows_in(&found, |row| row.get("id").is_some_and(|id| !id.is_null() && id != "") && filled(row, "name"));
        Ok(rows.into_iter().map(Value::Object).filter(|kind| field(kind, "subtask") != &Value::Bool(true)).collect())
    }

    async fn needs_of(&self, project: &str, kind: &str) -> Result<Vec<TicketField>, ServiceError> {
        let id = self.kinds_of(project).await?.into_iter().find(|each| said(each, "name") == kind).map(|each| field(&each, "id").clone());
        let id = id.ok_or_else(|| refused("kind"))?;
        let id = id.as_str().map_or_else(|| id.to_string(), str::to_owned);
        let site = self.place().await?.site;
        let found = self.read("getJiraIssueTypeMetaWithFields", json!({ "cloudId": site, "projectIdOrKey": project, "issueTypeId": id })).await?;
        let described: Value = rows_in(&found, |row| filled(row, "fieldId")).into_iter().map(Value::Object).collect();
        Ok(fields_of(&described, |_| &Value::Null, MARKDOWN).into_iter().filter(|field| field.required).collect())
    }

    async fn tickets(&self, args: &Json) -> Answered {
        let query = query_of(args)?;
        let mut place = self.place().await?;
        let search = async |place: &Place| {
            let fields: Vec<&str> = LIST_FIELDS.into_iter().chain(place.points.as_ref().and_then(Option::as_deref)).collect();
            let jql = tickets_jql(args.get("mine") == Some(&Value::Bool(true)), query);
            match self.read("searchJiraIssuesUsingJql", json!({ "cloudId": place.site, "jql": jql, "maxResults": MAX_TICKETS, "fields": fields })).await {
                Err(error) if is_issue_key(query.trim()) && error.reason == shared::types::ModRefusal::Failed => Ok(json!({})),
                found => found,
            }
        };
        let mut found = search(&place).await?;
        let mut nodes = rows_in(&found, is_issue);
        if place.points.is_none()
            && let Some(first) = nodes.first()
        {
            let key = first.get("key").and_then(Value::as_str).unwrap_or_default().to_owned();
            if let Some(points) = self.points_field(&key).await? {
                place.points = Some(Some(points));
                found = search(&place).await?;
                nodes = rows_in(&found, is_issue);
            }
        }
        let page = record_in(&found, |record| record.get("hasNextPage").is_some_and(Value::is_boolean));
        let more = page.is_some_and(|page| page.get("hasNextPage") == Some(&Value::Bool(true)))
            || (!said(&found, "nextPageToken").is_empty() && field(&found, "isLast") != &Value::Bool(true));
        let tickets: Vec<Value> = nodes.into_iter().map(|node| ticket_from(&Value::Object(node), &place)).collect();
        Ok(json!({ "tickets": tickets, "more": more }))
    }

    async fn ticket(&self, args: &Json) -> Answered {
        let key = matching(args, "key", is_issue_key)?.to_uppercase();
        let mut place = self.place().await?;
        let writes = self.may_write().await;
        let comments_asked = json!({ "cloudId": place.site, "issueIdOrKey": key, "orderBy": "-created", "maxResults": COMMENTS });
        let (found, moves, told) = tokio::try_join!(
            self.read_issue(&key, json!({ "view": "evidence", "includeEditableFields": true })),
            self.moves_of(&key),
            self.read("listJiraIssueComments", comments_asked)
        )?;
        let issue = issue_in(&found).ok_or_else(ServiceError::unreachable)?;
        if let Some(points) = points_in(&found, 0) {
            self.keep_points(Some(points.clone()));
            place.points = Some(Some(points));
        }
        let can = |of: &str| writes && can_edit(&found, of);
        let mut ticket = ticket_from(&issue, &place);
        let priorities = if writes { priorities_in(editable_in(&found, "priority").flatten()) } else { Vec::new() };
        if let Some(own) = priorities.iter().find(|priority| priority["name"] == ticket["priority"]["name"]) {
            ticket["priority"] = own.clone();
        }
        let at = |comment: &Value| said(comment, "at").parse::<jiff::Timestamp>().ok();
        let mut comments: Vec<Value> = rows_in(&told, |row| row.contains_key("body") && row.contains_key("created"))
            .into_iter()
            .map(|comment| {
                let comment = Value::Object(comment);
                let author = field(&comment, "author");
                let author = Some(said(author, "displayName")).filter(|name| !name.is_empty()).or_else(|| author.as_str()).unwrap_or_default();
                let id = field(&comment, "id");
                let id = if id.is_null() { String::new() } else { id.as_str().map_or_else(|| id.to_string(), str::to_owned) };
                json!({ "id": id, "author": author, "at": said(&comment, "created"), "text": plain_text(said(&comment, "body")) })
            })
            .collect();
        comments.sort_by_key(at);
        ticket["text"] = plain_text(said(field(&issue, "fields"), "description")).into();
        ticket["moves"] = serde_json::to_value(moves).unwrap_or_default();
        ticket["comments"] = comments.into();
        ticket["priorities"] = priorities.into();
        ticket["fields"] = serde_json::to_value(own_fields(&found, &issue, writes)).unwrap_or_default();
        let estimate = place.points.as_ref().and_then(Option::as_deref).is_some_and(&can);
        ticket["can"] = json!({ "assign": can("assignee"), "label": can("labels"), "estimate": estimate });
        Ok(ticket)
    }

    async fn create(&self, args: &Json) -> Answered {
        let text = optional_text(args, MAX_TEXT).ok_or_else(|| refused("text"))?;
        let (project, kind) = (matching(args, "project", is_project_key)?, matching(args, "kind", is_kind)?);
        let title = one_line(text_of(args, "title", MAX_TITLE)?);
        let Place { site, me, .. } = self.place().await?;
        let made = create_with(
            args,
            async || self.needs_of(project, kind).await,
            encode,
            async |values: Json| {
                let mut asked = json!({ "cloudId": site, "projectKey": project, "issueType": kind, "summary": title });
                if !text.is_empty() {
                    asked["description"] = text.into();
                }
                if !values.is_empty() {
                    asked["fields"] = listed(values);
                }
                self.write("createJiraIssue", asked).await
            },
        )
        .await?;
        let key = record_in(&made, |record| record.get("key").and_then(Value::as_str).is_some_and(is_issue_key));
        let key = key.and_then(|record| record.get("key")).and_then(Value::as_str).map(str::to_owned);
        let assigned = match &key {
            Some(key) if !me.is_empty() => {
                let mut values = Json::new();
                values.insert("assignee".to_owned(), json!({ "id": me }));
                self.edit(key, values).await.is_ok()
            }
            _ => false,
        };
        Ok(json!({ "id": key, "assigned": assigned }))
    }

    async fn edit_one(&self, key: &str, name: &str, value: Value) -> Answered {
        let mut values = Json::new();
        values.insert(name.to_owned(), value);
        self.edit(key, values).await.map(|()| Value::Null)
    }

    pub async fn run(&self, operation: &str, args: &Json) -> Answered {
        let key = || matching(args, "key", is_issue_key).map(str::to_uppercase);
        match operation {
            "me" => Ok(json!({ "id": self.place().await?.me })),
            "tickets" => self.tickets(args).await,
            "ticket" => self.ticket(args).await,
            "moves" => Ok(serde_json::to_value(self.moves_of(&key()?).await?).unwrap_or_default()),
            "people" => {
                let key = key()?;
                let site = self.place().await?.site;
                let found = self.read("listJiraIssueAssignableUsers", json!({ "cloudId": site, "issueKey": key, "maxResults": PEOPLE })).await?;
                let people = rows_in(&found, |row| filled(row, "accountId")).into_iter().map(Value::Object).filter(|user| field(user, "active") != &Value::Bool(false));
                Ok(people
                    .map(|user| json!({ "id": said(&user, "accountId"), "name": Some(said(&user, "displayName")).filter(|name| !name.is_empty()).unwrap_or_else(|| said(&user, "name")) }))
                    .collect())
            }
            "move" => move_ticket(args, is_numeric, &OfTicket { jira: self, key: key()? }).await.map(|()| Value::Null),
            "set" => set_field(args, &OfTicket { jira: self, key: key()? }).await.map(|()| Value::Null),
            "assign" => {
                let person = match args.get("person") {
                    Some(Value::Null) => Value::Null,
                    _ => json!({ "id": matching(args, "person", is_account_id)? }),
                };
                self.edit_one(&key()?, "assignee", person).await
            }
            "prioritize" => {
                let priority = matching(args, "priority", is_kind)?;
                let priority = if is_numeric(priority) { json!({ "id": priority }) } else { json!({ "name": priority }) };
                self.edit_one(&key()?, "priority", priority).await
            }
            "label" => {
                let key = key()?;
                let label = matching(args, "label", |label| matches_pattern!(r"^\S{1,255}$", label))?;
                let issue = issue_in(&self.read_issue(&key, json!({ "view": "full" })).await?).unwrap_or_default();
                let labels = field(field(&issue, "fields"), "labels").as_array().ok_or_else(ServiceError::unreachable)?;
                let mut labels: Vec<Value> = labels.iter().filter(|each| each.is_string() && *each != label).cloned().collect();
                if args.get("on") == Some(&Value::Bool(true)) {
                    labels.push(label.into());
                }
                self.edit_one(&key, "labels", labels.into()).await
            }
            "estimate" => {
                let key = key()?;
                let asked = points(args).ok_or_else(|| refused("points"))?;
                let of = self.points_field(&key).await?.ok_or_else(|| refused("points"))?;
                self.edit_one(&key, &of, asked.as_f64().map_or(Value::Null, number)).await
            }
            "comment" => {
                let key = key()?;
                let body = text_of(args, "text", MAX_TEXT)?;
                let site = self.place().await?.site;
                self.write("addOrEditJiraIssueComment", json!({ "cloudId": site, "issueIdOrKey": key, "commentBody": body })).await.map(|_| Value::Null)
            }
            "projects" => {
                let site = self.place().await?.site;
                let found = self.read("listJiraProjects", json!({ "cloudId": site })).await?;
                let rows = rows_in(&found, |row| row.get("key").and_then(Value::as_str).is_some_and(is_project_key) && filled(row, "name"));
                Ok(rows.into_iter().map(|row| json!({ "id": row["key"], "key": row["key"], "name": row["name"] })).collect())
            }
            "kinds" => {
                let kinds = self.kinds_of(matching(args, "project", is_project_key)?).await?;
                Ok(kinds.iter().map(|kind| json!({ "id": said(kind, "name"), "name": said(kind, "name") })).collect())
            }
            "needs" => {
                let needs = self.needs_of(matching(args, "project", is_project_key)?, matching(args, "kind", is_kind)?).await?;
                Ok(serde_json::to_value(needs).unwrap_or_default())
            }
            "create" => self.create(args).await,
            _ => Err(ServiceError::unknown(operation)),
        }
    }
}

struct OfTicket<'a, T: ToolAccess> {
    jira: &'a JiraAccount<T>,
    key: String,
}

impl<T: ToolAccess> TicketService for OfTicket<'_, T> {
    async fn fields(&self) -> Result<Vec<TicketField>, ServiceError> {
        let found = self.jira.read_issue(&self.key, json!({ "view": "evidence", "includeEditableFields": true })).await?;
        let issue = issue_in(&found).unwrap_or_else(|| json!({}));
        Ok(own_fields(&found, &issue, true))
    }

    async fn moves(&self) -> Result<Vec<TicketMove>, ServiceError> {
        self.jira.moves_of(&self.key).await
    }

    fn encode(&self, of: &TicketField, value: Value) -> Value {
        encode(of, value)
    }

    async fn edit(&self, values: Json) -> Result<(), ServiceError> {
        self.jira.edit(&self.key, values).await
    }

    async fn go(&self, to: &str, values: Json) -> Result<(), ServiceError> {
        let site = self.jira.place().await?.site;
        let mut asked = json!({ "cloudId": site, "issueIdOrKey": self.key, "transition": { "id": to } });
        if !values.is_empty() {
            asked["fields"] = listed(values);
        }
        self.jira.write("transitionJiraIssue", asked).await.map(drop)
    }
}
