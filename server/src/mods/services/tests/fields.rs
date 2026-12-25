//! ticket-fields.test.ts: the fields of Jira and Linear tickets, moving and creating them.

use std::rc::Rc;

use serde_json::{Value, json};

use super::super::fields::{TicketField, checked_value, fields_to_fill};
use super::super::jira::{self, Jira};
use super::super::jira_account::JiraAccount;
use super::super::linear::Linear;
use super::super::{Fetch, Fetched, Kept, ServiceError, Unreachable};
use super::{Fake, failing, refused, table};
use crate::tools::answers::refusal_in;
use crate::tools::calls::Reason;

const CUSTOM: &str = "com.atlassian.jira.plugin.system.customfieldtypes";

fn described(name: &str, input: &str, kind: &str) -> Value {
    json!({ "name": name, "required": false, "schema": { "inputType": input, "fieldType": kind }, "operations": ["set"] })
}

fn with(mut base: Value, more: Value) -> Value {
    for (key, value) in more.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

/// The shape of Atlassian's own answers.
fn editable() -> Value {
    json!({
        "summary": with(described("Summary", "string", "summary"), json!({ "required": true })),
        "issuetype": with(described("Issue Type", "issuetype", "issuetype"), json!({ "operations": [] })),
        "parent": described("Parent", "issuelink", "parent"),
        "customfield_10010": described("Sprint", "array", "com.pyxis.greenhopper.jira:gh-sprint"),
        "customfield_10000": described("Development", "any", "com.atlassian.jira.plugins.jira-development-integration-plugin:devsummarycf"),
        "customfield_10011": described("Rank", "any", "com.pyxis.greenhopper.jira:gh-lexo-rank"),
        "customfield_10202": with(described("Outcome", "string", &format!("{CUSTOM}:textfield")), json!({ "required": true })),
        "customfield_10201": described("Deliverable URL", "string", &format!("{CUSTOM}:url")),
        "customfield_10028": described("Story point estimate", "number", "com.pyxis.greenhopper.jira:jsw-story-points"),
        "customfield_10018": with(described("Flagged", "array", &format!("{CUSTOM}:multicheckboxes")), json!({ "allowedValues": [{ "id": "10003", "value": "Blocked" }] })),
        "customfield_10040": with(described("Team size", "option", &format!("{CUSTOM}:select")), json!({ "allowedValues": [{ "id": "1", "value": "Small" }, { "id": "2", "value": "Big" }] })),
        "duedate": described("Due date", "date", "duedate"),
        "environment": described("Environment", "string", "environment"),
    })
}

fn answers() -> Value {
    let issue = json!({ "data": {
        "editableFields": editable(), "id": "66", "key": "WEB-12",
        "fields": {
            "summary": "Cart", "status": { "name": "In Progress", "statusCategory": { "name": "In Progress" } }, "issuetype": { "id": "1", "name": "Task" }, "labels": [], "duedate": "2027-01-08", "reporter": { "accountId": "r", "displayName": "Bo" },
            "parent": { "key": "WEB-1", "fields": { "summary": "Audit" } },
            "customFields": { "Rank": { "id": "customfield_10011", "value": "0|i" }, "Outcome": { "id": "customfield_10202", "value": "It works" }, "Story point estimate": { "id": "customfield_10028", "value": 3 }, "Sprint": { "id": "customfield_10010", "value": [{ "id": 1, "name": "S1", "state": "closed" }, { "id": 2, "name": "S2", "state": "active" }] } },
        },
    } });
    let transitions = json!({ "data": { "transitions": [
        { "id": "41", "name": "Review", "to": { "name": "Review", "statusCategory": { "key": "indeterminate" } }, "hasScreen": false, "isAvailable": true, "fields": {} },
        { "id": "61", "name": "Close", "to": { "name": "DONE", "statusCategory": { "key": "done" } }, "hasScreen": true, "fields": { "resolution": { "name": "Reason", "required": true, "schema": { "type": "option" }, "allowedValues": [{ "id": "7", "name": "Fixed" }] } } },
    ] } });
    json!({
        "getAccessibleAtlassianResources": { "data": { "resources": [{ "cloudId": "cloud", "url": "https://acme.atlassian.net", "products": [{ "id": "jira" }] }] } },
        "atlassianUserInfo": { "data": { "account_id": "me-1" } }, "getJiraIssue": issue, "listJiraIssueTransitions": transitions, "listJiraIssueComments": { "data": { "comments": [] } },
        "listJiraProjectIssueTypesMetadata": { "data": { "issueTypes": [{ "id": "10008", "name": "Task", "subtask": false }] } },
        "getJiraIssueTypeMetaWithFields": { "data": { "fields": [{ "fieldId": "customfield_10202", "name": "Outcome", "required": true, "schema": { "type": "string" } }, { "fieldId": "project", "name": "Project", "required": true, "schema": { "type": "project" } }, { "fieldId": "summary", "name": "Summary", "required": true, "schema": { "type": "string" } }] } },
        "createJiraIssue": { "data": { "key": "WEB-13" } },
    })
}

const NAMES: [&str; 8] =
    ["getAccessibleAtlassianResources", "atlassianUserInfo", "getJiraIssue", "listJiraIssueComments", "createJiraIssue", "editJiraIssue", "transitionJiraIssue", "executeRead"];
const READING: [&str; 5] = ["getAccessibleAtlassianResources", "atlassianUserInfo", "getJiraIssue", "listJiraIssueComments", "executeRead"];

fn account(names: &[&str], fails: &[(&str, Reason, &str)]) -> (JiraAccount<Fake>, Fake) {
    let tool = Fake::new(names, failing(answers(), fails));
    (JiraAccount::new("fields", tool.clone(), Rc::new(Kept::default())), tool)
}

async fn run(operations: &JiraAccount<Fake>, operation: &str, args: Value) -> Result<Value, ServiceError> {
    operations.run(operation, args.as_object().unwrap()).await
}

fn writes(tool: &Fake) -> Vec<(String, Value)> {
    let calls = tool.calls.borrow();
    let written = calls.iter().filter(|(name, _)| ["edit", "transition", "create"].iter().any(|verb| name.starts_with(verb)));
    written
        .map(|(name, args)| {
            let mut sent = args.as_object().unwrap().clone();
            sent.shift_remove("cloudId");
            sent.shift_remove("issueIdOrKey");
            (name.clone(), Value::Object(sent))
        })
        .collect()
}

fn write(name: &str, sent: Value) -> (String, Value) {
    (name.to_owned(), sent)
}

fn names_of(fields: &Value) -> Vec<&str> {
    fields.as_array().unwrap().iter().filter_map(|field| field["name"].as_str()).collect()
}

#[tokio::test]
async fn are_read_whatever_the_project_calls_them_without_the_rows_drawn_apart() {
    let ticket = run(&account(&NAMES, &[]).0, "ticket", json!({ "key": "WEB-12" })).await.unwrap();
    let fields: Vec<Value> = ticket["fields"].as_array().unwrap().iter().map(|field| json!([field["name"], field["kind"], field["value"]])).collect();
    assert_eq!(
        json!(fields),
        json!([
            ["Deliverable URL", "url", null],
            ["Story point estimate", "number", 3],
            ["Outcome", "text", "It works"],
            ["Flagged", "choices", []],
            ["Team size", "choice", null],
            ["Due date", "date", "2027-01-08"],
            ["Sprint", "shown", "S2"],
            ["Parent", "shown", "WEB-1 · Audit"],
            ["Reporter", "shown", "Bo"]
        ])
    );
    assert_eq!((&ticket["fields"][1]["points"], &ticket["fields"][2]["required"]), (&json!(true), &json!(true)));
}

#[tokio::test]
async fn are_only_shown_when_the_connection_cannot_write() {
    let ticket = run(&account(&READING, &[]).0, "ticket", json!({ "key": "WEB-12" })).await.unwrap();
    let fields = ticket["fields"].as_array().unwrap();
    assert!(fields.iter().all(|field| field["kind"] == "shown"));
    assert!(fields.iter().any(|field| field["name"] == "Story point estimate" && field["value"] == "3"));
}

#[tokio::test]
async fn are_set_by_name_in_the_format_atlassian_documents() {
    let cases = [
        ("deliverable url", json!("https://github.com/acme/site/pull/7"), json!({ "id": "customfield_10201", "value": "https://github.com/acme/site/pull/7" })),
        ("Story point estimate", json!("5"), json!({ "id": "customfield_10028", "value": 5 })),
        ("Team size", json!("big"), json!({ "id": "customfield_10040", "value": { "id": "2" } })),
        ("Flagged", json!(["Blocked"]), json!({ "id": "customfield_10018", "value": [{ "id": "10003" }] })),
        ("duedate", json!(null), json!({ "id": "duedate", "value": null })),
    ];
    for (field, value, expected) in cases {
        let (operations, tool) = account(&NAMES, &[]);
        run(&operations, "set", json!({ "key": "WEB-12", "field": field, "value": value })).await.unwrap();
        assert_eq!(writes(&tool), [write("editJiraIssue", json!({ "fields": [expected] }))], "{field}");
    }
}

#[tokio::test]
async fn refuse_what_does_not_fit_before_anything_is_written_and_say_what_would() {
    let (operations, tool) = account(&NAMES, &[]);
    let set = async |field: &str, value: &str| refused(run(&operations, "set", json!({ "key": "WEB-12", "field": field, "value": value })).await).message;
    assert!(set("Nope", "x").await.contains("Deliverable URL"));
    assert!(set("Team size", "Huge").await.contains("Small, Big"));
    for (field, value) in [("Deliverable URL", "javascript:alert(1)"), ("Due date", "8/1/27"), ("Story point estimate", "x"), ("Sprint", "S3"), ("Rank", "1")] {
        set(field, value).await;
    }
    assert!(writes(&tool).is_empty());
}

#[tokio::test]
async fn goes_to_a_status_by_its_name_the_fields_given_filled_first() {
    let (operations, tool) = account(&NAMES, &[]);
    run(&operations, "move", json!({ "key": "WEB-12", "move": "review", "set": { "Deliverable URL": "https://x.y/7" } })).await.unwrap();
    assert_eq!(
        writes(&tool),
        [
            write("editJiraIssue", json!({ "fields": [{ "id": "customfield_10201", "value": "https://x.y/7" }] })),
            write("transitionJiraIssue", json!({ "transition": { "id": "41" } }))
        ]
    );
    assert!(refused(run(&operations, "move", json!({ "key": "WEB-12", "move": "Shipped" })).await).message.contains("Review, DONE"));
}

const GUARD: &str = r#"{"error":true,"message":"Deliverable URL must be filled before a review","statusCode":400}"#;

#[tokio::test]
async fn says_in_plain_words_why_the_workflow_refuses_with_the_field_to_fill() {
    let refusal = async |words: &str| refused(run(&account(&NAMES, &[("transitionJiraIssue", Reason::Refused, words)]).0, "move", json!({ "key": "WEB-12", "move": "41" })).await);
    let error = refusal(GUARD).await;
    assert!(error.message.ends_with(": Deliverable URL must be filled before a review"), "{}", error.message);
    assert_eq!(error.fields.iter().map(|field| field.id.as_str()).collect::<Vec<_>>(), ["customfield_10201"]);
    let unnamed = refusal("Ask your lead").await;
    assert!(unnamed.message.ends_with("Ask your lead"));
    assert!(unnamed.fields.is_empty());
}

#[tokio::test]
async fn knows_what_the_move_itself_asks_for_and_gives_it_with_the_move() {
    let (operations, tool) = account(&NAMES, &[]);
    let moves = run(&operations, "moves", json!({ "key": "WEB-12" })).await.unwrap();
    assert_eq!((moves[0].get("needs"), names_of(&moves[1]["needs"])), (None, vec!["Reason"]));
    run(&operations, "move", json!({ "key": "WEB-12", "move": "61", "set": { "Reason": "Fixed" } })).await.unwrap();
    assert_eq!(writes(&tool), [write("transitionJiraIssue", json!({ "transition": { "id": "61" }, "fields": [{ "id": "resolution", "value": { "id": "7" } }] }))]);
}

#[tokio::test]
async fn asks_for_the_fields_its_project_requires() {
    let (operations, tool) = account(&NAMES, &[]);
    assert_eq!(names_of(&run(&operations, "needs", json!({ "project": "WEB", "kind": "Task" })).await.unwrap()), ["Outcome"]);
    run(&operations, "create", json!({ "project": "WEB", "kind": "Task", "title": "New", "set": { "customfield_10202": "Done well" } })).await.unwrap();
    assert_eq!(
        writes(&tool)[0],
        write("createJiraIssue", json!({ "projectKey": "WEB", "issueType": "Task", "summary": "New", "fields": [{ "id": "customfield_10202", "value": "Done well" }] }))
    );
    let refusing = account(&NAMES, &[("createJiraIssue", Reason::Refused, r#"{"errors":{"customfield_10202":"Required"}}"#)]).0;
    let error = refused(run(&refusing, "create", json!({ "project": "WEB", "kind": "Task", "title": "New" })).await);
    assert_eq!(error.fields.iter().map(|field| field.name.as_str()).collect::<Vec<_>>(), ["Outcome"]);
}

/// A site over REST that answers by "METHOD path", and keeps what was written.
#[derive(Clone)]
struct Rest(Rc<Vec<(&'static str, u16, Value)>>, Rc<std::cell::RefCell<Vec<Value>>>);

impl Fetch for Rest {
    async fn send(&self, method: &str, url: &str, _headers: &[(&str, &str)], body: Vec<u8>) -> Result<Fetched, Unreachable> {
        let path = url::Url::parse(url).unwrap().path().to_owned();
        if method != "GET" {
            self.1.borrow_mut().push(json!([method, path, serde_json::from_slice::<Value>(&body).unwrap()]));
        }
        let found = self.0.iter().find(|(known, _, _)| *known == format!("{method} {path}"));
        let (status, body) = found.map_or((204, None), |(_, status, body)| (*status, Some(body.to_string().into_bytes())));
        Ok(Fetched { status, login_reason: String::new(), body })
    }
}

const PATH: &str = "/rest/api/3/issue/WEB-12";

fn rest(issue: Value, more: Vec<(&'static str, u16, Value)>) -> (Jira<Rest>, Rest) {
    let editmeta = json!({ "fields": {
        "customfield_1": { "name": "Deliverable URL", "required": false, "schema": { "type": "string", "custom": format!("{CUSTOM}:url") }, "operations": ["set"] },
        "customfield_2": { "name": "Notes", "required": false, "schema": { "type": "string", "custom": format!("{CUSTOM}:textarea") }, "operations": ["set"] },
        "customfield_3": { "name": "Owner", "required": false, "schema": { "type": "user", "custom": format!("{CUSTOM}:userpicker") }, "operations": ["set"] },
    } });
    let mut answers = vec![("GET /rest/api/3/issue/WEB-12/editmeta", 200, editmeta), ("GET /rest/api/3/issue/WEB-12", 200, issue)];
    answers.extend(more);
    let web = Rest(Rc::new(answers), Rc::default());
    let env = [("JIRA_SITE", "acme"), ("JIRA_EMAIL", "a@example.com"), ("JIRA_TOKEN", "tok")].map(|(name, value)| (name.to_owned(), value.to_owned()));
    (Jira::new(&env, web.clone(), Rc::new(Kept::default())), web)
}

fn noted(body: Value) -> Value {
    json!({ "key": "WEB-12", "fields": { "customfield_2": body } })
}

#[tokio::test]
async fn fills_a_field_as_its_api_takes_it() {
    let (operations, web) = rest(noted(jira::document_of("Plain")), Vec::new());
    operations.run("set", json!({ "key": "WEB-12", "field": "Owner", "value": "abc:1" }).as_object().unwrap()).await.unwrap();
    operations.run("set", json!({ "key": "WEB-12", "field": "Notes", "value": "Hi" }).as_object().unwrap()).await.unwrap();
    assert_eq!(
        *web.1.borrow(),
        [json!(["PUT", PATH, { "fields": { "customfield_3": { "accountId": "abc:1" } } }]), json!(["PUT", PATH, { "fields": { "customfield_2": jira::document_of("Hi") } }])]
    );
}

#[tokio::test]
async fn never_offers_to_rewrite_a_text_whose_layout_would_be_lost() {
    let rich = json!({ "type": "doc", "version": 1, "content": [{ "type": "bulletList", "content": [{ "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "a" }] }] }] }] });
    let (operations, web) = rest(noted(rich), Vec::new());
    refused(operations.run("set", json!({ "key": "WEB-12", "field": "Notes", "value": "Hi" }).as_object().unwrap()).await);
    assert!(web.1.borrow().is_empty());
}

#[tokio::test]
async fn names_the_field_a_refused_move_is_about() {
    let refusal = json!({ "errorMessages": [], "errors": { "customfield_1": "Needed" } });
    let (operations, _) = rest(noted(json!(null)), vec![("POST /rest/api/3/issue/WEB-12/transitions", 400, refusal)]);
    let error = refused(operations.run("move", json!({ "key": "WEB-12", "move": "41" }).as_object().unwrap()).await);
    assert_eq!((error.message.as_str(), error.fields.iter().map(|field| field.name.as_str()).collect::<Vec<_>>()), ("Needed", vec!["Deliverable URL"]));
}

fn linear(takes: bool) -> (Linear<Fake>, Fake) {
    let issue = json!({ "id": "ENG-4", "title": "Slow", "status": "Todo", "statusType": "unstarted", "team": "Eng", "teamId": "team-1", "dueDate": "2027-01-08", "project": "Cart", "attachments": [{ "title": "PR", "url": "https://x.y/1" }] });
    let answers = json!({ "get_issue": issue, "list_issue_statuses": { "items": [{ "id": "s3", "type": "completed", "name": "Done" }] }, "list_projects": { "projects": [{ "id": "p1", "name": "Cart" }, { "id": "p2", "name": "Pay" }] }, "list_cycles": { "cycles": [{ "id": "c1", "number": 4 }] } });
    let names = ["get_issue", "list_issue_statuses", "list_projects", "list_cycles", "save_issue", "list_comments", "get_user"];
    let tool = Fake::new(&names, table(answers)).taking(move |_| takes);
    (Linear::new(tool.clone()), tool)
}

#[tokio::test]
async fn are_its_links_due_date_project_and_cycle_when_its_server_takes_them() {
    let (operations, tool) = linear(true);
    let run = async |operation: &str, args: Value| operations.run(operation, args.as_object().unwrap()).await.unwrap();
    let ticket = run("ticket", json!({ "key": "ENG-4" })).await;
    let fields: Vec<Value> = ticket["fields"].as_array().unwrap().iter().map(|field| json!([field["id"], field["value"]])).collect();
    assert_eq!(json!(fields), json!([["links", [{ "title": "PR", "url": "https://x.y/1" }]], ["dueDate", "2027-01-08"], ["project", "p1"], ["cycle", null]]));
    run("set", json!({ "key": "ENG-4", "field": "Links", "value": "https://x.y/2" })).await;
    run("set", json!({ "key": "ENG-4", "field": "Cycle", "value": "Cycle 4" })).await;
    run("move", json!({ "key": "ENG-4", "move": "done", "set": { "project": "Pay" } })).await;
    assert_eq!(
        tool.asked("save_issue"),
        [
            json!({ "id": "ENG-4", "links": [{ "url": "https://x.y/2", "title": "https://x.y/2" }] }),
            json!({ "id": "ENG-4", "cycle": "c1" }),
            json!({ "id": "ENG-4", "project": "p2" }),
            json!({ "id": "ENG-4", "state": "s3" })
        ]
    );
    let without = linear(false).0.run("ticket", json!({ "key": "ENG-4" }).as_object().unwrap()).await.unwrap();
    assert_eq!(without["fields"], json!([]));
}

fn text_field(id: &str, name: &str, kind: &'static str) -> TicketField {
    TicketField { id: id.to_owned(), name: name.to_owned(), kind, value: Value::Null, required: false, options: None, label: None, points: false }
}

#[test]
fn finds_a_field_in_a_refusal_by_its_whole_name_only() {
    let fields = [text_field("1", "URL", "text"), text_field("2", "Deliverable URL", "text"), text_field("3", "Team", "text")];
    let found = |message: &str, ids: &[&str]| {
        fields_to_fill(&fields, message, &ids.iter().map(|&id| id.to_owned()).collect::<Vec<_>>()).into_iter().map(|field| field.id).collect::<Vec<_>>()
    };
    assert!(found("Teams must agree on the curls", &[]).is_empty());
    assert_eq!(found("The team is missing", &[]), ["3"]);
    assert_eq!(found("x", &["2"]), ["2"]);
}

#[test]
fn empties_a_list_with_a_list_and_anything_else_with_null() {
    assert_eq!(checked_value(&text_field("1", "A", "text"), &json!("")).unwrap(), json!(null));
    assert_eq!(checked_value(&text_field("1", "A", "words"), &json!(null)).unwrap(), json!([]));
}

#[test]
fn reads_the_words_of_a_refusal_out_of_its_json() {
    assert_eq!(refusal_in(GUARD), ("Deliverable URL must be filled before a review".to_owned(), Vec::new()));
    assert_eq!(refusal_in(r#"Bad Request: {"errorMessages":["No"],"errors":{"a":"Fill it"}}"#), ("No Fill it".to_owned(), vec!["a".to_owned()]));
    assert_eq!(refusal_in("plain {words}"), ("plain {words}".to_owned(), Vec::new()));
}
