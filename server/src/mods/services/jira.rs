//! What a mod connected to Jira Cloud with a key may do there (server/mod-jira.ts): named operations over the REST API v3,
//! on the one site the user gave, `<name>.atlassian.net` and nothing else. The page names an operation and its arguments,
//! never a path nor a query: both are written here.

use std::rc::Rc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use shared::types::{ModRefusal, Secret};
use url::Url;

use super::fields::{TicketField, fields_of, jira_value, shown_field};
use super::moves::{TicketMove, TicketService, create_with, is_numeric, move_ticket, set_field};
use super::{Answered, Fetch, Kept, ServiceError, field, list, matches_pattern, number, objects, one_line, optional_text, or_null, points, said, start, written};
use crate::base::json::{self, Json, as_json};
use crate::i18n::st;

pub(super) const MAX_TEXT: usize = 20_000;
pub(super) const MAX_QUERY: usize = 100;
pub(super) const MAX_TITLE: usize = 255;
const MAX_MESSAGE: usize = 240;
/// the tickets shown at most, whatever the pages Jira cuts them in
pub(super) const MAX_TICKETS: usize = 100;
const MAX_PAGES: usize = 4;
const MAX_COMMENTS: usize = 50;
const MAX_PEOPLE: usize = 200;
const POINTS_KEPT: Duration = Duration::from_secs(10 * 60);
pub(super) const LIST_FIELDS: [&str; 8] = ["summary", "status", "priority", "assignee", "labels", "issuetype", "project", "updated"];
const WHOLE: &str = "fields=*all,-comment,-worklog,-attachment";

pub(super) fn is_issue_key(key: &str) -> bool {
    matches_pattern!(r"^[A-Za-z][A-Za-z0-9_]{0,19}-[0-9]{1,9}$", key)
}

pub(super) fn is_account_id(id: &str) -> bool {
    matches_pattern!(r"^[A-Za-z0-9_:-]{1,128}$", id)
}

/// The name of the field that holds a ticket's points: Jira has none of its own, only those Jira Software makes.
pub(super) fn is_points_name(name: &str) -> bool {
    matches_pattern!(r"(?i)^story points?( estimate)?$", name)
}

/// The host of the site as the user may write it: its name, its host, or an https address on it; None for anything else.
pub(crate) fn jira_host(site: &str) -> Option<String> {
    let given = site.trim().to_lowercase();
    let is_site = |host: &str| matches_pattern!(r"^[a-z0-9-]+\.atlassian\.net$", host);
    if given.contains("://") {
        let url = Url::parse(&given).ok()?;
        let plain = url.scheme() == "https" && url.port().is_none() && url.username().is_empty() && url.password().is_none();
        return url.host_str().filter(|host| plain && is_site(host)).map(str::to_owned);
    }
    let host = if given.contains('.') { given.strip_suffix('/').unwrap_or(&given).to_owned() } else { format!("{given}.atlassian.net") };
    is_site(&host).then_some(host)
}

// ── what the page gives ──

pub(super) fn refused(argument: &str) -> ServiceError {
    ServiceError::failed(format!("Jira: {argument}?"))
}

pub(super) fn matching<'a>(args: &'a Json, name: &str, fits: impl Fn(&str) -> bool) -> Result<&'a str, ServiceError> {
    args.get(name).and_then(Value::as_str).filter(|value| fits(value)).ok_or_else(|| refused(name))
}

pub(super) fn text_of<'a>(args: &'a Json, name: &str, max: usize) -> Result<&'a str, ServiceError> {
    written(args, name, max).ok_or_else(|| refused(name))
}

pub(super) fn query_of(args: &Json) -> Result<&str, ServiceError> {
    match args.get("query") {
        None => Ok(""),
        Some(query) => query.as_str().filter(|query| query.encode_utf16().count() <= MAX_QUERY).ok_or_else(|| refused("query")),
    }
}

fn issue_path(args: &Json) -> Result<String, ServiceError> {
    Ok(format!("/rest/api/3/issue/{}", matching(args, "key", is_issue_key)?.to_uppercase()))
}

/// The JQL of a list: the user's tickets still open or done lately, or everyone's lately. The words searched are only ever
/// letters and digits, inside quotes.
pub(crate) fn tickets_jql(mine: bool, query: &str) -> String {
    let asked = query.trim();
    if is_issue_key(asked) {
        return format!("issuekey = \"{}\"", asked.to_uppercase());
    }
    static WORD: std::sync::LazyLock<fancy_regex::Regex> = std::sync::LazyLock::new(|| fancy_regex::Regex::new(r"[\p{L}\p{N}]+").expect("a pattern"));
    let words: Vec<String> = WORD.find_iter(asked).filter_map(Result::ok).map(|word| format!("{}*", word.as_str())).collect();
    let scope = match (mine, words.is_empty()) {
        (true, _) => "assignee = currentUser() AND (statusCategory != Done OR updated >= -14d)",
        (false, false) => "updated >= -365d",
        (false, true) => "updated >= -30d",
    };
    let search = if words.is_empty() { String::new() } else { format!(" AND summary ~ \"{}\"", words.join(" ")) };
    format!("{scope}{search} ORDER BY updated DESC")
}

// ── the Atlassian Document Format ──

const BLOCKS: [&str; 21] = [
    "paragraph",
    "heading",
    "codeBlock",
    "blockquote",
    "bulletList",
    "orderedList",
    "listItem",
    "taskList",
    "taskItem",
    "decisionList",
    "decisionItem",
    "panel",
    "expand",
    "nestedExpand",
    "rule",
    "table",
    "tableRow",
    "mediaSingle",
    "mediaGroup",
    "blockCard",
    "embedCard",
];
const MAX_DEPTH: usize = 40;

fn inline_text(node: &Value) -> String {
    let attrs = field(node, "attrs");
    match said(node, "type") {
        "text" => said(node, "text").to_owned(),
        "hardBreak" => "\n".to_owned(),
        "mention" | "status" => said(attrs, "text").to_owned(),
        "emoji" => Some(said(attrs, "text")).filter(|text| !text.is_empty()).unwrap_or_else(|| said(attrs, "shortName")).to_owned(),
        "inlineCard" | "blockCard" | "embedCard" => said(attrs, "url").to_owned(),
        "date" => {
            let timestamp = field(attrs, "timestamp");
            let at = timestamp.as_f64().or_else(|| timestamp.as_str().and_then(|text| text.parse().ok()));
            let day = at.and_then(|at| jiff::Timestamp::from_millisecond(at as i64).ok());
            day.map(|day| day.to_string().chars().take(10).collect()).unwrap_or_default()
        }
        _ => String::new(),
    }
}

fn document_text(raw: &Value, depth: usize) -> String {
    if !raw.is_object() || depth > MAX_DEPTH {
        return String::new();
    }
    let own = inline_text(raw);
    let mut inside = String::new();
    for (index, child) in objects(field(raw, "content")).enumerate() {
        let mut part = document_text(child, depth + 1);
        match said(child, "type") {
            "listItem" => {
                let mark = if said(raw, "type") == "orderedList" { format!("{}.", index + 1) } else { "-".to_owned() };
                part = format!("{mark} {}", part.replace('\n', "\n  "));
            }
            "taskItem" => part = format!("{} {part}", if said(field(child, "attrs"), "state") == "DONE" { "[x]" } else { "[ ]" }),
            "tableCell" | "tableHeader" => part = format!("{}{}", if index > 0 { " | " } else { "" }, part.replace('\n', " ")),
            _ => {}
        }
        if BLOCKS.contains(&said(child, "type")) && !inside.is_empty() && !inside.ends_with('\n') {
            inside.push_str(if said(raw, "type") == "doc" { "\n\n" } else { "\n" });
        }
        inside.push_str(&part);
    }
    own + &inside
}

/// The plain text of a document: its blocks on lines of their own, its list items behind a dash or their number.
pub(crate) fn text_of_document(raw: &Value) -> String {
    let mut text = document_text(raw, 0);
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    text.trim().to_owned()
}

/// A document out of plain text: a paragraph per block of lines, a break per line.
pub(crate) fn document_of(text: &str) -> Value {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let paragraphs: Vec<Value> = text
        .split("\n\n")
        .map(|paragraph| paragraph.trim_matches('\n'))
        .filter(|paragraph| !paragraph.trim().is_empty())
        .map(|paragraph| {
            let mut content = Vec::new();
            for (index, line) in paragraph.split('\n').enumerate() {
                if index > 0 {
                    content.push(json!({ "type": "hardBreak" }));
                }
                if !line.is_empty() {
                    content.push(json!({ "type": "text", "text": line }));
                }
            }
            json!({ "type": "paragraph", "content": content })
        })
        .collect();
    json!({ "type": "doc", "version": 1, "content": paragraphs })
}

// ── what Jira answers ──

pub(super) fn named(raw: &Value) -> Value {
    json!({ "id": said(raw, "id"), "name": said(raw, "name") })
}

fn person_of(raw: &Value, me: &str) -> Value {
    let name = said(raw, "displayName");
    let id = Some(said(raw, "accountId")).filter(|id| !id.is_empty()).unwrap_or(name);
    if id.is_empty() {
        return Value::Null;
    }
    json!({ "id": id, "name": if name.is_empty() { id } else { name }, "me": id == me })
}

fn category_of(status: &Value) -> &'static str {
    let category = field(status, "statusCategory");
    let (key, name) = (said(category, "key"), said(category, "name"));
    if key == "done" || (key.is_empty() && matches_pattern!(r"(?i)^(done|complete|terminée?s?|listo|finalizado|fertig|erledigt|concluído|itens concluídos|completato)$", name)) {
        return "done";
    }
    if key == "indeterminate" || (key.is_empty() && matches_pattern!(r"(?i)^(in progress|en cours|en curso|in arbeit|em andamento|in corso)$", name)) { "doing" } else { "todo" }
}

pub(super) fn status_of(raw: &Value) -> Value {
    let mut status = named(raw);
    status["category"] = category_of(raw).into();
    status
}

/// How high a priority is: by its name, else by the id Jira gives its own five.
pub(super) fn level_of(id: &str, name: &str) -> &'static str {
    if matches_pattern!(r"(?i)highest|urgent|critical|blocker|plus (élevée|haute)|critique|bloquant", name) {
        "urgent"
    } else if matches_pattern!(r"(?i)^(high|major|élevée|haute|majeure)$", name) {
        "high"
    } else if matches_pattern!(r"(?i)lowest|^(low|minor|trivial|faible|basse|mineure)$|plus (faible|basse)", name) {
        "low"
    } else {
        match id {
            "1" => "urgent",
            "2" => "high",
            "4" | "5" => "low",
            _ => "normal",
        }
    }
}

fn priority_of(raw: &Value) -> Value {
    let (id, name) = (said(raw, "id"), said(raw, "name"));
    if id.is_empty() && name.is_empty() {
        return Value::Null;
    }
    let id = if id.is_empty() { name } else { id };
    json!({ "id": id, "name": name, "level": level_of(id, name) })
}

pub(super) fn ticket_of(raw: &Value, host: &str, me: &str, points_fields: &[String]) -> Value {
    let (fields, key) = (field(raw, "fields"), said(raw, "key"));
    let points = points_fields.iter().map(|id| field(fields, id)).find(|value| value.is_number()).cloned().unwrap_or_default();
    let labels: Vec<Value> = list(field(fields, "labels")).iter().filter_map(Value::as_str).map(|label| json!({ "id": label, "name": label })).collect();
    json!({
        "id": key, "key": key, "title": said(fields, "summary"), "url": format!("https://{host}/browse/{key}"),
        "status": status_of(field(fields, "status")), "priority": priority_of(field(fields, "priority")), "person": person_of(field(fields, "assignee"), me),
        "labels": labels, "points": points, "kind": or_null(said(field(fields, "issuetype"), "name")), "place": named(field(fields, "project")),
    })
}

fn is_plain(raw: &Value, depth: usize) -> bool {
    raw.is_object()
        && raw.get("marks").is_none()
        && ["doc", "paragraph", "text", "hardBreak"].contains(&said(raw, "type"))
        && depth < MAX_DEPTH
        && list(field(raw, "content")).iter().all(|each| is_plain(each, depth + 1))
}

fn document_field(raw: &Value) -> (String, bool) {
    (text_of_document(raw), raw.is_null() || is_plain(raw, 0))
}

fn moves_of(raw: &Value) -> Vec<TicketMove> {
    objects(field(raw, "transitions"))
        .map(|transition| {
            let needs = fields_of(field(transition, "fields"), |_| &Value::Null, document_field).into_iter().filter(|field| field.required).collect();
            TicketMove { id: said(transition, "id").to_owned(), name: said(transition, "name").to_owned(), status: status_of(field(transition, "to")), needs }
        })
        .filter(|each| !each.id.is_empty())
        .collect()
}

fn own_fields(editable: &Value, values: &Value) -> Vec<TicketField> {
    let parent = field(values, "parent");
    let parts: Vec<&str> = [said(parent, "key"), said(field(parent, "fields"), "summary")].into_iter().filter(|part| !part.is_empty()).collect();
    let mut fields = fields_of(editable, |id| field(values, id), document_field);
    fields.extend(shown_field("parent", "Parent", &parts.join(" · ")));
    fields.extend(shown_field("reporter", "Reporter", said(field(values, "reporter"), "displayName")));
    fields
}

/// The first thing Jira says is wrong, short enough for a line, the key never in it.
fn complaint_of(raw: &Value, token: &str) -> String {
    let listed = list(field(raw, "errorMessages")).iter();
    let by_field = as_json(field(raw, "errors")).values();
    let first = listed.chain(by_field).filter_map(Value::as_str).find(|each| !each.trim().is_empty()).unwrap_or_default();
    // hidden before it is cut: a key cut in half would no longer be found
    let words = one_line(&first.replace(token, "…"));
    start(&words, MAX_MESSAGE).to_owned()
}

pub(crate) struct Jira<F: Fetch> {
    host: Option<String>,
    email: String,
    token: Secret,
    web: F,
    kept: Rc<Kept>,
}

impl<F: Fetch> Jira<F> {
    pub fn new(credentials: &[(String, String)], web: F, kept: Rc<Kept>) -> Self {
        let given = |name: &str| credentials.iter().find(|(known, _)| known == name).map_or("", |(_, value)| value.trim());
        Self { host: jira_host(given("JIRA_SITE")), email: given("JIRA_EMAIL").to_owned(), token: Secret::from(given("JIRA_TOKEN").to_owned()), web, kept }
    }

    async fn ask(&self, method: &str, address: &str, body: Option<Value>) -> Answered {
        let token = self.token.expose();
        let host = self.host.as_deref().filter(|_| !self.email.is_empty() && !token.is_empty()).ok_or_else(ServiceError::disconnected)?;
        let authorization = format!("Basic {}", STANDARD.encode(format!("{}:{token}", self.email)));
        let mut headers = vec![("authorization", authorization.as_str()), ("accept", "application/json")];
        headers.extend(body.as_ref().map(|_| ("content-type", "application/json")));
        let sent = body.as_ref().map(|body| json::stringify(body).into_bytes()).unwrap_or_default();
        let answer = self.web.send(method, &format!("https://{host}{address}"), &headers, sent).await.map_err(|_| ServiceError::unreachable())?;
        // a 403 is a right the user lacks on this ticket, unless Jira says it refused the sign-in itself
        if answer.status == 401 || (answer.status == 403 && matches_pattern!("AUTHENTICATION_DENIED|AUTHENTICATED_FAILED", &answer.login_reason)) {
            return Err(ServiceError::disconnected());
        }
        let ok = (200..300).contains(&answer.status);
        let text = String::from_utf8_lossy(&answer.body.unwrap_or_default()).into_owned();
        let parsed = if text.is_empty() { Some(Value::Null) } else { json::parse(&text) };
        if ok {
            return parsed.ok_or_else(ServiceError::unreachable);
        }
        let parsed = parsed.unwrap_or_default();
        let complaint = complaint_of(&parsed, token);
        let message = if complaint.is_empty() { format!("{} ({})", st().mods.services.unreachable, answer.status) } else { complaint };
        let named = as_json(field(&parsed, "errors")).keys().cloned().collect();
        Err(ServiceError { named, status: Some(answer.status), ..ServiceError::failed(message) })
    }

    async fn get(&self, address: &str) -> Answered {
        self.ask("GET", address, None).await
    }

    /// Who the key belongs to. Jira answers some reads to a stranger, with nothing in them: this one tells a key that no
    /// longer works.
    async fn me(&self) -> Result<(String, String), ServiceError> {
        let user = self.get("/rest/api/3/myself").await.map_err(|error| {
            // no Jira at this name: the site is wrong, and the user gives it again where they gave the key
            if error.status == Some(404) { ServiceError::disconnected() } else { error }
        })?;
        let id = said(&user, "accountId");
        if id.is_empty() {
            return Err(ServiceError::disconnected());
        }
        let name = Some(said(&user, "displayName")).filter(|name| !name.is_empty()).unwrap_or(id);
        Ok((id.to_owned(), name.to_owned()))
    }

    async fn points_fields(&self) -> Result<Vec<String>, ServiceError> {
        let owner = format!("{} {}", self.host.as_deref().unwrap_or_default(), self.email);
        if let Some((at, ids)) = self.kept.points.borrow().get(&owner)
            && at.elapsed() < POINTS_KEPT
        {
            return Ok(ids.clone());
        }
        let fields = match self.get("/rest/api/3/field").await {
            Err(error) if error.reason == ModRefusal::Disconnected => return Err(error),
            found => found.unwrap_or_default(),
        };
        let ids: Vec<String> = objects(&fields)
            .filter(|each| {
                let schema = field(each, "schema");
                said(schema, "type") == "number" && (said(schema, "custom").ends_with(":jsw-story-points") || is_points_name(said(each, "name")))
            })
            .map(|each| said(each, "id").to_owned())
            .filter(|id| matches_pattern!(r"^customfield_[0-9]{1,12}$", id))
            .collect();
        self.kept.points.borrow_mut().insert(owner, (Instant::now(), ids.clone()));
        Ok(ids)
    }

    async fn editable(&self, path: &str) -> Answered {
        Ok(field(&self.get(&format!("{path}/editmeta")).await?, "fields").clone())
    }

    async fn needs_of(&self, project: &str, kind: &str) -> Result<Vec<TicketField>, ServiceError> {
        let answer = self.get(&format!("/rest/api/3/issue/createmeta/{project}/issuetypes/{kind}?maxResults=200")).await?;
        let described = answer.get("fields").filter(|fields| !fields.is_null()).unwrap_or_else(|| field(&answer, "results"));
        Ok(fields_of(described, |_| &Value::Null, document_field).into_iter().filter(|field| field.required).collect())
    }

    async fn tickets(&self, args: &Json) -> Answered {
        let query = query_of(args)?;
        let ((me, _), points) = tokio::try_join!(self.me(), self.points_fields())?;
        let jql = tickets_jql(args.get("mine") == Some(&Value::Bool(true)), query);
        let fields: Vec<&str> = LIST_FIELDS.into_iter().chain(points.iter().map(String::as_str)).collect();
        let (mut found, mut next, mut more) = (Vec::new(), String::new(), false);
        for _ in 0..MAX_PAGES {
            let mut asked = json!({ "jql": jql, "maxResults": MAX_TICKETS - found.len(), "fields": fields });
            if !next.is_empty() {
                asked["nextPageToken"] = next.as_str().into();
            }
            let answer = match self.ask("POST", "/rest/api/3/search/jql", Some(asked)).await {
                // a key nobody has is a mistake in the query for Jira, an empty list for the user
                Err(error) if is_issue_key(query.trim()) && error.status == Some(400) => break,
                answer => answer?,
            };
            found.extend(list(field(&answer, "issues")).iter().cloned());
            next = said(&answer, "nextPageToken").to_owned();
            more = !next.is_empty() && field(&answer, "isLast") != &Value::Bool(true);
            if !more || found.len() >= MAX_TICKETS {
                break;
            }
        }
        let host = self.host.as_deref().unwrap_or_default();
        let tickets: Vec<Value> = found.iter().take(MAX_TICKETS).map(|issue| ticket_of(issue, host, &me, &points)).collect();
        Ok(json!({ "tickets": tickets, "more": more }))
    }

    async fn ticket(&self, args: &Json) -> Answered {
        let path = issue_path(args)?;
        let ((me, _), points) = tokio::try_join!(self.me(), self.points_fields())?;
        let (whole, transitions, comments) =
            (format!("{path}?{WHOLE}"), format!("{path}/transitions?expand=transitions.fields"), format!("{path}/comment?orderBy=-created&maxResults={MAX_COMMENTS}"));
        let (issue, moves, editable, comments) = tokio::try_join!(self.get(&whole), self.get(&transitions), self.editable(&path), self.get(&comments))?;
        let values = field(&issue, "fields");
        let mut comments: Vec<Value> = objects(field(&comments, "comments"))
            .map(|comment| json!({ "id": said(comment, "id"), "author": said(field(comment, "author"), "displayName"), "at": said(comment, "created"), "text": text_of_document(field(comment, "body")) }))
            .collect();
        comments.reverse();
        let priorities: Vec<Value> = list(field(field(&editable, "priority"), "allowedValues")).iter().map(priority_of).filter(|priority| !priority.is_null()).collect();
        let mut ticket = ticket_of(&issue, self.host.as_deref().unwrap_or_default(), &me, &points);
        ticket["text"] = text_of_document(field(values, "description")).into();
        ticket["moves"] = serde_json::to_value(moves_of(&moves)).unwrap_or_default();
        ticket["comments"] = comments.into();
        ticket["priorities"] = priorities.into();
        ticket["fields"] = serde_json::to_value(own_fields(&editable, values)).unwrap_or_default();
        let is = |name: &str| field(&editable, name).is_object();
        ticket["can"] = json!({ "assign": is("assignee"), "label": is("labels"), "estimate": points.iter().any(|id| is(id)) });
        Ok(ticket)
    }

    async fn create(&self, args: &Json) -> Answered {
        let text = optional_text(args, MAX_TEXT).ok_or_else(|| refused("text"))?;
        let (project, kind) = (matching(args, "project", is_numeric)?, matching(args, "kind", is_numeric)?);
        let title = one_line(text_of(args, "title", MAX_TITLE)?);
        let (me, _) = self.me().await?;
        let made = create_with(
            args,
            async || self.needs_of(project, kind).await,
            encode,
            async |mut values: Json| {
                values.insert("project".to_owned(), json!({ "id": project }));
                values.insert("issuetype".to_owned(), json!({ "id": kind }));
                values.insert("summary".to_owned(), title.as_str().into());
                if !text.is_empty() {
                    values.insert("description".to_owned(), document_of(text));
                }
                self.ask("POST", "/rest/api/3/issue", Some(json!({ "fields": values }))).await
            },
        )
        .await?;
        let key = said(&made, "key");
        if !is_issue_key(key) {
            return Err(ServiceError::unreachable());
        }
        let assigned = self.ask("PUT", &format!("/rest/api/3/issue/{key}/assignee"), Some(json!({ "accountId": me }))).await.is_ok();
        Ok(json!({ "id": key, "assigned": assigned }))
    }

    pub async fn run(&self, operation: &str, args: &Json) -> Answered {
        match operation {
            "me" => self.me().await.map(|(id, name)| json!({ "id": id, "name": name })),
            "tickets" => self.tickets(args).await,
            "ticket" => self.ticket(args).await,
            "moves" => {
                let path = issue_path(args)?;
                let moves = OfTicket { jira: self, path }.moves().await?;
                Ok(serde_json::to_value(moves).unwrap_or_default())
            }
            "people" => {
                let key = matching(args, "key", is_issue_key)?.to_uppercase();
                let users = self.get(&format!("/rest/api/3/user/assignable/search?issueKey={key}&maxResults={MAX_PEOPLE}")).await?;
                let people = objects(&users).filter(|user| field(user, "active") != &Value::Bool(false));
                Ok(people.map(|user| json!({ "id": said(user, "accountId"), "name": said(user, "displayName") })).filter(|user| user["id"] != "").collect())
            }
            "move" => {
                let path = issue_path(args)?;
                move_ticket(args, is_numeric, &OfTicket { jira: self, path }).await.map(|()| Value::Null)
            }
            "set" => {
                let path = issue_path(args)?;
                set_field(args, &OfTicket { jira: self, path }).await.map(|()| Value::Null)
            }
            "assign" => {
                let account = match args.get("person") {
                    Some(Value::Null) => Value::Null,
                    _ => matching(args, "person", is_account_id)?.into(),
                };
                let path = issue_path(args)?;
                self.ask("PUT", &format!("{path}/assignee"), Some(json!({ "accountId": account }))).await.map(|_| Value::Null)
            }
            "prioritize" => {
                let id = matching(args, "priority", is_numeric)?;
                self.ask("PUT", &issue_path(args)?, Some(json!({ "fields": { "priority": { "id": id } } }))).await.map(|_| Value::Null)
            }
            "label" => {
                let label = matching(args, "label", |label| matches_pattern!(r"^\S{1,255}$", label))?;
                let change = if args.get("on") == Some(&Value::Bool(true)) { json!({ "add": label }) } else { json!({ "remove": label }) };
                self.ask("PUT", &issue_path(args)?, Some(json!({ "update": { "labels": [change] } }))).await.map(|_| Value::Null)
            }
            "estimate" => {
                let asked = points(args).ok_or_else(|| refused("points"))?;
                let path = issue_path(args)?;
                let (known, editable) = tokio::try_join!(self.points_fields(), self.editable(&path))?;
                let of = known.into_iter().find(|id| field(&editable, id).is_object()).ok_or_else(|| refused("points"))?;
                let asked = asked.as_f64().map_or(Value::Null, number);
                self.ask("PUT", &path, Some(json!({ "fields": { of: asked } }))).await.map(|_| Value::Null)
            }
            "comment" => {
                let body = document_of(text_of(args, "text", MAX_TEXT)?);
                self.ask("POST", &format!("{}/comment", issue_path(args)?), Some(json!({ "body": body }))).await.map(|_| Value::Null)
            }
            "projects" => {
                let found = self.get("/rest/api/3/project/search?action=create&orderBy=-lastIssueUpdatedDate&maxResults=100").await?;
                let projects = list(field(&found, "values")).iter().map(|project| {
                    let mut named = named(project);
                    named["key"] = said(project, "key").into();
                    named
                });
                Ok(projects.filter(|project| project["id"] != "").collect())
            }
            "kinds" => {
                let project = matching(args, "project", is_numeric)?;
                let answer = self.get(&format!("/rest/api/3/issue/createmeta/{project}/issuetypes?maxResults=100")).await?;
                // a sub-task needs a parent, which this form does not ask for
                let kinds = list(field(&answer, "issueTypes")).iter().filter(|kind| field(kind, "subtask") != &Value::Bool(true)).map(named);
                Ok(kinds.filter(|kind| kind["id"] != "").collect())
            }
            "needs" => {
                let needs = self.needs_of(matching(args, "project", is_numeric)?, matching(args, "kind", is_numeric)?).await?;
                Ok(serde_json::to_value(needs).unwrap_or_default())
            }
            "create" => self.create(args).await,
            _ => Err(ServiceError::unknown(operation)),
        }
    }
}

fn encode(of: &TicketField, value: Value) -> Value {
    jira_value(of.kind, value, document_of, |account| json!({ "accountId": account }))
}

struct OfTicket<'a, F: Fetch> {
    jira: &'a Jira<F>,
    path: String,
}

impl<F: Fetch> TicketService for OfTicket<'_, F> {
    async fn fields(&self) -> Result<Vec<TicketField>, ServiceError> {
        let whole = format!("{}?{WHOLE}", self.path);
        let (editable, issue) = tokio::try_join!(self.jira.editable(&self.path), self.jira.get(&whole))?;
        Ok(own_fields(&editable, field(&issue, "fields")))
    }

    async fn moves(&self) -> Result<Vec<TicketMove>, ServiceError> {
        Ok(moves_of(&self.jira.get(&format!("{}/transitions?expand=transitions.fields", self.path)).await?))
    }

    fn encode(&self, of: &TicketField, value: Value) -> Value {
        encode(of, value)
    }

    async fn edit(&self, values: Json) -> Result<(), ServiceError> {
        self.jira.ask("PUT", &self.path, Some(json!({ "fields": values }))).await.map(drop)
    }

    async fn go(&self, to: &str, values: Json) -> Result<(), ServiceError> {
        let mut asked = json!({ "transition": { "id": to } });
        if !values.is_empty() {
            asked["fields"] = values.into();
        }
        self.jira.ask("POST", &format!("{}/transitions", self.path), Some(asked)).await.map(drop)
    }
}
