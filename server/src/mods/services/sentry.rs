//! What a mod connected to Sentry may do there through the connection the user made on the Tools page
//! (server/mod-sentry.ts): named operations over Sentry's MCP server, whose answers are turned into what the mod's page
//! draws. The page names an operation and its arguments, never a tool. A mod given a key of its own talks to Sentry
//! directly instead (its source.js).

use serde_json::{Value, json};
use url::Url;

use super::{Answered, ServiceError, ToolAccess, field, list, matches_pattern, objects, one_line, or_null, said, start};
use crate::base::json::{self, Json};
use crate::i18n::st;
use crate::tools::calls::{Reason, ToolCallError};

const STATUSES: [(&str, &str); 3] = [("open", "is:unresolved"), ("resolved", "is:resolved"), ("ignored", "is:ignored")];
const SORTS: [&str; 4] = ["date", "new", "freq", "user"];
const PRIORITIES: [&str; 3] = ["high", "medium", "low"];
const MAX_SEARCH: usize = 200;
const MAX_NOTE: usize = 4000;
/// the most one search gives: a count that reaches it is "100+"
const MOST: usize = 100;
const SHOWN: usize = 50;
const MAX_PAGES: usize = 8;
const CRUMBS: usize = 8;
const DAY_MINUTES: u32 = 24 * 60;
/// Sentry's tools reached by name through this one, when it does not list them itself
const GATEWAY: &str = "execute_sentry_tool";
/// what an allowed sign-in may do on an issue
const UPDATE: &str = "update_issue";

fn refused(what: &str) -> ServiceError {
    ServiceError::failed(format!("Sentry: {what}?"))
}

fn is_slug(slug: &str) -> bool {
    matches_pattern!(r"(?i)^[a-z0-9][a-z0-9_-]{0,99}$", slug)
}

fn is_short_id(id: &str) -> bool {
    matches_pattern!(r"(?i)^[A-Z0-9][A-Z0-9_]*(?:-[A-Z0-9_]+)+$", id)
}

fn is_actor(actor: &str) -> bool {
    matches_pattern!(r"^(?:user|team):[0-9]{1,19}$", actor)
}

fn taken<'a>(args: &'a Json, name: &str, fits: fn(&str) -> bool, what: &str) -> Result<&'a str, ServiceError> {
    args.get(name).and_then(Value::as_str).filter(|value| fits(value)).ok_or_else(|| refused(what))
}

fn text<'a>(args: &'a Json, name: &str) -> &'a str {
    args.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// Each change the page may ask of an issue, as Sentry's tool takes it.
fn change_of(kind: &str, value: &Value) -> Option<Value> {
    let asked = value.as_str().unwrap_or_default();
    Some(match kind {
        "resolve" => json!({ "status": if asked == "next" { "resolvedInNextRelease" } else { "resolved" } }),
        "reopen" => json!({ "status": "unresolved" }),
        "ignore" => match asked {
            "day" => json!({ "status": "ignored", "ignoreMode": "forDuration", "ignoreDurationMinutes": DAY_MINUTES }),
            "count" => json!({ "status": "ignored", "ignoreMode": "untilOccurrenceCount", "ignoreCount": 100 }),
            _ => json!({ "status": "ignored", "ignoreMode": "forever" }),
        },
        "assign" if value == "" => json!({ "assignedTo": null }),
        "assign" if is_actor(asked) => json!({ "assignedTo": asked }),
        "prioritize" if PRIORITIES.contains(&asked) => json!({ "priority": asked }),
        _ => return None,
    })
}

/// "TypeError: x is not a function": the type and what it says; a title that names no type is all type.
fn title_parts(title: &str) -> (&str, &str) {
    let named = title.split_once(": ").filter(|(kind, message)| matches_pattern!(r"^[A-Za-z0-9_.$]{1,80}$", kind) && !message.is_empty());
    named.unwrap_or((title, ""))
}

fn count(value: &Value) -> Value {
    if value.is_number() { value.clone() } else { 0.into() }
}

fn issue_of(raw: &Value) -> Value {
    let (short_id, title, status) = (said(raw, "shortId"), said(raw, "title"), said(raw, "status"));
    let slug = Some(said(raw, "projectSlug")).filter(|slug| !slug.is_empty()).unwrap_or_else(|| said(raw, "project"));
    let (assignee, link) = (said(raw, "assignedTo"), said(raw, "url"));
    let (kind, message) = title_parts(title);
    let status_now = if status.starts_with("resolved") {
        "resolved"
    } else if status == "ignored" {
        "ignored"
    } else {
        "open"
    };
    json!({
        "id": short_id, "shortId": short_id, "title": title, "type": kind, "message": message, "place": said(raw, "culprit"), "level": null, "substatus": or_null(said(raw, "substatus")),
        "status": status_now,
        "assignee": if assignee.is_empty() { Value::Null } else { json!({ "key": null, "name": assignee }) }, "project": { "id": slug, "slug": slug },
        "count": count(field(raw, "occurrences")), "users": count(field(raw, "usersImpacted")), "firstSeen": or_null(said(raw, "firstSeen")), "lastSeen": or_null(said(raw, "lastSeen")),
        "link": if link.starts_with("https://") { link.into() } else { Value::Null },
        "details": { "nextRelease": status == "resolvedInNextRelease", "release": null, "until": null, "times": null }, "days": null,
    })
}

fn path_of(address: &str) -> String {
    let page = Url::parse("https://page.invalid").ok();
    page.and_then(|page| page.join(address).ok()).map(|url| url.path().to_owned()).unwrap_or_default()
}

fn named(context: &Value) -> String {
    [said(context, "name"), said(context, "version")].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The line of code a frame stopped at, among those Sentry gives around it.
fn code_at(frame: &Value) -> &str {
    let line = list(field(frame, "context")).iter().find(|each| each.get(0) == Some(field(frame, "lineNo")));
    line.and_then(|line| line.get(1)).and_then(Value::as_str).unwrap_or_default()
}

fn frames_of(stacktrace: &Value) -> Vec<Value> {
    let frame_of = |frame: &Value| {
        let file = ["filename", "module", "absPath"].iter().map(|key| said(frame, key)).find(|file| !file.is_empty()).unwrap_or_default();
        let line = field(frame, "lineNo");
        json!({ "file": file, "line": if line.is_number() { line.clone() } else { Value::Null }, "name": said(frame, "function"), "own": field(frame, "inApp") == &Value::Bool(true), "code": code_at(frame) })
    };
    let mut frames: Vec<Value> = objects(field(stacktrace, "frames")).map(frame_of).collect();
    frames.reverse();
    frames
}

fn millis(date: &str) -> Option<i64> {
    date.parse::<jiff::Timestamp>().ok().map(|at| at.as_millisecond())
}

fn crumb_of(raw: &Value, at: &str) -> Value {
    let (category, kind, message) = (said(raw, "category"), said(raw, "type"), said(raw, "message"));
    // cut short by Sentry past a length: what cannot be read is left out
    let data = json::parse(said(raw, "data")).unwrap_or_default();
    let seconds = millis(at).zip(millis(said(raw, "timestamp"))).map(|(at, then)| super::number(((at - then) as f64 / 1000.0).max(0.0)));
    let or = |text: String, other: &str| if text.is_empty() { if message.is_empty() { other.to_owned() } else { message.to_owned() } } else { text };
    if kind == "http" || ["xhr", "fetch", "http"].contains(&category) {
        let title = [said(&data, "method").to_owned(), path_of(said(&data, "url"))];
        let title = title.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
        let status = Some(field(&data, "status_code")).filter(|status| !status.is_null()).unwrap_or_else(|| field(&data, "reason"));
        let status = match status {
            Value::Null => String::new(),
            other => other.as_str().map_or_else(|| other.to_string(), str::to_owned),
        };
        return json!({ "kind": "call", "title": or(title, category), "text": status, "seconds": seconds });
    }
    if kind == "navigation" || category == "navigation" {
        let from = if said(&data, "from").is_empty() { String::new() } else { path_of(said(&data, "from")) };
        return json!({ "kind": "page", "title": or(path_of(said(&data, "to")), category), "text": from, "seconds": seconds });
    }
    let shown = if category.starts_with("ui.") || kind == "user" {
        "click"
    } else if ["query", "sql"].iter().any(|word| category.contains(word)) {
        "data"
    } else if said(raw, "level") == "error" {
        "error"
    } else {
        "log"
    };
    let title = [message, category, kind].into_iter().find(|title| !title.is_empty()).unwrap_or_default();
    json!({ "kind": shown, "title": title, "text": if message.is_empty() { "" } else { category }, "seconds": seconds })
}

fn event_of(raw: &Value, crumbs: &[Value]) -> Value {
    let (contexts, user) = (field(raw, "contexts"), field(raw, "user"));
    let tag = |key: &str| objects(field(raw, "tags")).find(|each| said(each, "key") == key).map_or("", |tag| said(tag, "value")).to_owned();
    let exception = list(field(raw, "exceptions")).last().unwrap_or(&Value::Null);
    let thread = objects(field(raw, "threads")).next().map_or(&Value::Null, |thread| field(thread, "stacktrace"));
    let at = said(raw, "occurredAt");
    let trace = [field(exception, "stacktrace"), field(field(raw, "crashedThread"), "stacktrace"), thread, field(raw, "stacktrace")]
        .into_iter()
        .find(|each| !list(field(each, "frames")).is_empty());
    let first = |texts: [String; 2]| texts.into_iter().find(|text| !text.is_empty()).unwrap_or_default();
    let person = ["id", "username", "email", "ipAddress"]
        .iter()
        .map(|key| {
            let value = field(user, key);
            value.as_str().map_or_else(|| if value.is_number() { value.to_string() } else { String::new() }, str::to_owned)
        })
        .find(|person| !person.is_empty())
        .unwrap_or_default();
    let system = [named(field(contexts, "os")), named(field(contexts, "client_os")), tag("os")].into_iter().find(|text| !text.is_empty()).unwrap_or_default();
    json!({
        "at": or_null(at), "type": said(exception, "type"), "message": Some(said(exception, "value")).filter(|value| !value.is_empty()).unwrap_or_else(|| said(raw, "message")),
        "browser": first([named(field(contexts, "browser")), tag("browser")]), "system": system, "runtime": first([named(field(contexts, "runtime")), tag("runtime")]),
        "level": or_null(&tag("level")), "release": tag("release"), "environment": tag("environment"), "person": person,
        "page": first([if tag("url").is_empty() { String::new() } else { path_of(&tag("url")) }, tag("transaction")]),
        "frames": trace.map(frames_of).unwrap_or_default(),
        "crumbs": crumbs.iter().skip(crumbs.len().saturating_sub(CRUMBS)).map(|each| crumb_of(each, at)).collect::<Vec<_>>(),
    })
}

fn organization_of(args: &Json) -> Result<Value, ServiceError> {
    Ok(json!({ "organizationSlug": taken(args, "organization", is_slug, "organization")? }))
}

fn issue_args(args: &Json) -> Result<Value, ServiceError> {
    let mut asked = organization_of(args)?;
    asked["issueId"] = taken(args, "id", is_short_id, "id")?.into();
    Ok(asked)
}

pub(crate) struct Sentry<T: ToolAccess> {
    tool: T,
}

impl<T: ToolAccess> Sentry<T> {
    pub fn new(tool: T) -> Self {
        Self { tool }
    }

    fn told(error: ToolCallError) -> ServiceError {
        if error.reason == Reason::SignedOut {
            return ServiceError::disconnected();
        }
        let words = one_line(&error.message).replace('*', "");
        let words = start(words.trim(), 300);
        let refusal = error.reason == Reason::Refused && !words.is_empty();
        ServiceError::failed(if refusal { (st().mods.services.said)("Sentry", words) } else { st().mods.services.unreachable.to_owned() })
    }

    async fn ask(&self, name: &str, args: Value) -> Result<Value, ServiceError> {
        let names = self.tool.names().await.map_err(Self::told)?;
        let has = |name: &str| names.iter().any(|known| known == name);
        let through = !has(name) && has(GATEWAY);
        if !through && !has(name) {
            return Err(ServiceError::failed(st().mods.services.sentry_reads));
        }
        let answer = if through { self.tool.call(GATEWAY, json!({ "name": name, "arguments": args })).await } else { self.tool.call(name, args).await };
        answer.map_err(Self::told)
    }

    /// Every page of a list.
    async fn all(&self, name: &str, key: &str, args: Value) -> Result<Vec<Value>, ServiceError> {
        let (mut found, mut cursor) = (Vec::new(), String::new());
        for _ in 0..MAX_PAGES {
            let mut asked = args.clone();
            if !cursor.is_empty() {
                asked["cursor"] = cursor.as_str().into();
            }
            let answer = self.ask(name, asked).await?;
            found.extend(objects(field(&answer, key)).cloned());
            said(&answer, "nextCursor").clone_into(&mut cursor);
            if cursor.is_empty() || field(&answer, "hasMore") == &Value::Bool(false) {
                break;
            }
        }
        Ok(found)
    }

    async fn search(&self, args: &Json, words: &[&str], limit: usize) -> Result<Vec<Value>, ServiceError> {
        let mut asked = organization_of(args)?;
        if args.get("project").is_some_and(|project| project != "") {
            asked["projectSlugOrId"] = taken(args, "project", is_slug, "project")?.into();
        }
        asked["query"] = words.iter().filter(|word| !word.is_empty()).copied().collect::<Vec<_>>().join(" ").into();
        let sort = text(args, "sort");
        asked["sort"] = if SORTS.contains(&sort) { sort } else { "date" }.into();
        asked["limit"] = limit.into();
        Ok(objects(field(&self.ask("search_issues", asked).await?, "issues")).cloned().collect())
    }

    async fn setup(&self, args: &Json) -> Answered {
        self.tool.forget();
        let mut organizations: Vec<String> =
            self.all("find_organizations", "organizations", json!({})).await?.iter().map(|each| said(each, "slug").to_owned()).filter(|slug| is_slug(slug)).collect();
        organizations.sort();
        let organization = organizations.iter().find(|slug| args.get("organization").and_then(Value::as_str) == Some(slug)).or_else(|| organizations.first()).cloned();
        let projects = async {
            match &organization {
                Some(organization) => self.all("find_projects", "projects", json!({ "organizationSlug": organization })).await,
                None => Ok(Vec::new()),
            }
        };
        let me = super::asker::unless_disconnected(async { Ok(said(field(&self.ask("whoami", json!({})).await?, "user"), "id").to_owned()) }, String::new());
        let (projects, me) = tokio::try_join!(projects, me)?;
        let writes = self.tool.names().await.map_err(Self::told)?.iter().any(|name| name == UPDATE);
        let mut slugs: Vec<&str> = projects.iter().map(|each| said(each, "slug")).filter(|slug| !slug.is_empty()).collect();
        slugs.sort_by(|a, b| crate::base::order::compare(a, b));
        let projects: Vec<Value> = slugs.into_iter().map(|slug| json!({ "id": slug, "slug": slug })).collect();
        Ok(
            json!({ "organization": organization, "organizations": organizations, "projects": projects, "me": if me.is_empty() { Value::Null } else { format!("user:{me}").into() }, "writes": writes }),
        )
    }

    pub async fn run(&self, operation: &str, args: &Json) -> Answered {
        match operation {
            "setup" => self.setup(args).await,
            "issues" => {
                let typed = match args.get("text") {
                    None => "",
                    Some(typed) => typed.as_str().filter(|typed| typed.encode_utf16().count() <= MAX_SEARCH).ok_or_else(|| refused("text"))?,
                };
                let words = one_line(typed);
                // what is typed in the search as an issue's own name
                let named = matches_pattern!(r"^[A-Z][A-Z0-9_]*(?:-[A-Z0-9_]+)+$", &words);
                let words = if named { format!("issue:{words}") } else { words };
                let status = STATUSES.iter().find(|(name, _)| *name == text(args, "status")).unwrap_or(&STATUSES[0]).1;
                let mine = if args.get("mine") == Some(&Value::Bool(true)) { "assigned:me" } else { "" };
                Ok(self.search(args, &[status, mine, &words], SHOWN).await?.iter().map(issue_of).collect())
            }
            "figures" => {
                let mut by_date = args.clone();
                by_date.insert("sort".to_owned(), "date".into());
                let count = async |word: &str| {
                    let found = self.search(&by_date, &[STATUSES[0].1, word], MOST).await?.len();
                    Ok(json!({ "number": found, "more": found >= MOST }))
                };
                let (fresh, mine) = tokio::try_join!(count("firstSeen:-24h"), super::asker::unless_disconnected(async { count("assigned:me").await }, Value::Null))?;
                Ok(json!({ "fresh": fresh, "mine": mine, "received": null }))
            }
            "issue" => {
                let asked = issue_args(args)?;
                let (found, trail) =
                    tokio::try_join!(self.ask("get_issue_details", asked.clone()), super::asker::unless_disconnected(self.ask("get_issue_breadcrumbs", asked), json!({})))?;
                let crumbs: Vec<Value> = objects(field(&trail, "breadcrumbs")).cloned().collect();
                let event = field(&found, "event");
                Ok(json!({ "issue": issue_of(field(&found, "issue")), "event": if event.is_object() { event_of(event, &crumbs) } else { Value::Null } }))
            }
            "notes" => {
                let answer = self.ask("get_issue_activity", issue_args(args)?).await?;
                let mut notes: Vec<Value> = objects(field(&answer, "comments"))
                    .map(|each| json!({ "id": said(each, "id"), "author": Some(said(each, "author")).filter(|author| !author.is_empty()).unwrap_or("Sentry"), "at": or_null(said(each, "dateCreated")), "text": said(each, "text") }))
                    .collect();
                notes.sort_by(|a, b| said(a, "at").cmp(said(b, "at")));
                Ok(notes.into())
            }
            "members" => {
                let mut asked = organization_of(args)?;
                asked["projectSlug"] = taken(args, "project", is_slug, "project")?.into();
                let answer = self.ask("find_project_members", asked).await?;
                let people = objects(field(&answer, "members"))
                    .map(|each| (said(each, "actor"), Some(said(each, "name")).filter(|name| !name.is_empty()).unwrap_or_else(|| said(each, "email")).to_owned()));
                let teams = objects(field(&answer, "teams")).map(|each| (said(each, "actor"), format!("#{}", said(each, "slug"))));
                Ok(people.chain(teams).filter(|(key, _)| is_actor(key)).map(|(key, name)| json!({ "key": key, "name": name })).collect())
            }
            "change" => {
                let change = change_of(text(args, "kind"), args.get("value").unwrap_or(&Value::Null)).ok_or_else(|| refused("change"))?;
                let mut asked = issue_args(args)?;
                for (name, value) in json::as_json(&change) {
                    asked[name] = value.clone();
                }
                self.ask(UPDATE, asked).await.map(|_| Value::Null)
            }
            "note" => {
                let written = text(args, "text").trim();
                if written.is_empty() || written.encode_utf16().count() > MAX_NOTE {
                    return Err(refused("text"));
                }
                let mut asked = issue_args(args)?;
                asked["text"] = written.into();
                self.ask("add_issue_note", asked).await.map(|_| Value::Null)
            }
            _ => Err(ServiceError::unknown(operation)),
        }
    }
}
