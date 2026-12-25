//! mod-sentry.test.ts

use serde_json::{Value, json};
use shared::types::ModRefusal;

use super::super::ServiceError;
use super::super::sentry::Sentry;
use super::{Fake, refused};
use crate::tools::calls::{Reason, ToolCallError};

fn answers(name: &str, args: &Value) -> Value {
    let issue = json!({ "shortId": "WEB-12", "title": "TypeError: x is not a function", "url": "https://acme.sentry.io/issues/WEB-12", "status": "unresolved", "substatus": "new", "occurrences": 40, "usersImpacted": 7, "assignedTo": "Ana", "firstSeen": "2026-12-01T10:00:00Z", "lastSeen": "2026-12-23T10:00:00Z", "culprit": "cart.total", "projectSlug": "web" });
    match name {
        "find_organizations" => json!({ "organizations": [{ "slug": "nova" }, { "slug": "acme" }], "hasMore": false, "nextCursor": null }),
        "find_projects" if args.get("cursor").is_some() => json!({ "projects": [{ "slug": "api" }], "hasMore": false, "nextCursor": null }),
        "find_projects" => json!({ "projects": [{ "slug": "web" }], "hasMore": true, "nextCursor": "more" }),
        "whoami" => json!({ "user": { "id": "9", "name": "Ana" } }),
        "search_issues" => json!({ "issues": [issue] }),
        "get_issue_details" => {
            let mut told = issue;
            told.as_object_mut().unwrap().shift_remove("projectSlug");
            told["project"] = json!("web");
            json!({ "issue": told, "event": {
                "occurredAt": "2026-12-23T10:00:10.000Z", "message": null, "tags": [{ "key": "level", "value": "warning" }, { "key": "environment", "value": "production" }], "user": { "id": null, "username": "ana" }, "contexts": { "browser": { "name": "Firefox", "version": "140" } },
                "exceptions": [{ "type": "Error", "value": "first", "stacktrace": null }, { "type": "TypeError", "value": "x is not a function", "stacktrace": { "frames": [{ "filename": "app.js", "lineNo": 1, "inApp": false }, { "filename": "cart.js", "function": "total", "lineNo": 12, "inApp": true, "context": [[11, "a"], [12, "x()"]] }] } }],
            } })
        }
        "get_issue_breadcrumbs" => {
            json!({ "breadcrumbs": [{ "timestamp": "2026-12-23T10:00:00.000Z", "type": "http", "category": "fetch", "message": null, "data": "{\"method\":\"GET\",\"url\":\"/api/cart\",\"status_code\":500}" }, { "timestamp": null, "category": "ui.click", "message": "Pay", "data": "{\"cut\":\"sho…" }] })
        }
        "find_project_members" => json!({ "members": [{ "actor": "user:9", "name": "Ana", "email": "ana@example.com" }], "teams": [{ "actor": "team:3", "slug": "front" }] }),
        "get_issue_activity" => {
            json!({ "comments": [{ "id": "2", "author": "Bo", "dateCreated": "2026-12-02", "text": "two" }, { "id": "1", "author": "Ana", "dateCreated": "2026-12-01", "text": "one" }] })
        }
        _ => json!({}),
    }
}

const NAMES: [&str; 11] = [
    "find_organizations",
    "whoami",
    "search_issues",
    "get_issue_details",
    "get_issue_breadcrumbs",
    "find_project_members",
    "get_issue_activity",
    "find_projects",
    "update_issue",
    "add_issue_note",
    "extra",
];

fn access(names: &[&str], fails: &[(&str, Reason, &str)]) -> (Sentry<Fake>, Fake) {
    let fails: Vec<(String, ToolCallError)> = fails.iter().map(|&(name, reason, message)| (name.to_owned(), ToolCallError { reason, message: message.to_owned() })).collect();
    let tool = Fake::new(names, move |name, args| fails.iter().find(|(failing, _)| failing == name).map_or_else(|| Ok(answers(name, args)), |(_, failure)| Err(failure.clone())));
    (Sentry::new(tool.clone()), tool)
}

async fn run(operations: &Sentry<Fake>, operation: &str, args: Value) -> Result<Value, ServiceError> {
    operations.run(operation, args.as_object().unwrap()).await
}

fn in_acme(more: Value) -> Value {
    let mut args = json!({ "organization": "acme" });
    for (key, value) in more.as_object().unwrap() {
        args[key] = value.clone();
    }
    args
}

#[tokio::test]
async fn starts_on_the_organization_last_shown_with_every_page_of_its_projects() {
    let operations = access(&NAMES, &[]).0;
    assert_eq!(
        run(&operations, "setup", json!({ "organization": "nova" })).await.unwrap(),
        json!({ "organization": "nova", "organizations": ["acme", "nova"], "projects": [{ "id": "api", "slug": "api" }, { "id": "web", "slug": "web" }], "me": "user:9", "writes": true })
    );
    assert_eq!(run(&operations, "setup", json!({ "organization": "gone" })).await.unwrap()["organization"], "acme");
}

#[tokio::test]
async fn searches_with_the_pages_filters_and_reads_the_issues() {
    let (operations, tool) = access(&NAMES, &[]);
    let found = run(&operations, "issues", in_acme(json!({ "status": "open", "project": "web", "sort": "freq", "mine": true, "text": "WEB-12" }))).await.unwrap();
    assert_eq!(
        tool.calls.borrow()[0],
        (
            "search_issues".to_owned(),
            json!({ "organizationSlug": "acme", "projectSlugOrId": "web", "query": "is:unresolved assigned:me issue:WEB-12", "sort": "freq", "limit": 50 })
        )
    );
    let found = &found[0];
    assert_eq!([&found["type"], &found["message"], &found["status"]], ["TypeError", "x is not a function", "open"]);
    assert_eq!((&found["assignee"], &found["project"]), (&json!({ "key": null, "name": "Ana" }), &json!({ "id": "web", "slug": "web" })));
}

#[tokio::test]
async fn reads_the_latest_event_the_last_exception_its_stack_from_the_top_and_what_came_before() {
    let told = run(&access(&NAMES, &[]).0, "issue", in_acme(json!({ "id": "WEB-12" }))).await.unwrap();
    let event = &told["event"];
    assert_eq!([&event["type"], &event["level"], &event["browser"], &event["person"]], ["TypeError", "warning", "Firefox 140", "ana"]);
    assert_eq!(event["frames"][0], json!({ "file": "cart.js", "line": 12, "name": "total", "own": true, "code": "x()" }));
    assert_eq!(
        event["crumbs"],
        json!([{ "kind": "call", "title": "GET /api/cart", "text": "500", "seconds": 10 }, { "kind": "click", "title": "Pay", "text": "ui.click", "seconds": null }])
    );
}

#[tokio::test]
async fn shows_the_event_even_when_what_came_before_cannot_be_read() {
    let told = run(&access(&NAMES, &[("get_issue_breadcrumbs", Reason::Refused, "no")]).0, "issue", in_acme(json!({ "id": "WEB-12" }))).await.unwrap();
    assert_eq!(told["event"]["crumbs"], json!([]));
}

#[tokio::test]
async fn gives_who_can_be_assigned_and_the_notes_from_the_oldest() {
    let operations = access(&NAMES, &[]).0;
    assert_eq!(
        run(&operations, "members", in_acme(json!({ "project": "web" }))).await.unwrap(),
        json!([{ "key": "user:9", "name": "Ana" }, { "key": "team:3", "name": "#front" }])
    );
    let notes = run(&operations, "notes", in_acme(json!({ "id": "WEB-12" }))).await.unwrap();
    assert_eq!([&notes[0]["text"], &notes[1]["text"]], ["one", "two"]);
}

#[tokio::test]
async fn changes_an_issue_as_the_page_asks() {
    let (operations, tool) = access(&NAMES, &[]);
    let cases = [
        (json!({ "kind": "resolve", "value": "now" }), json!({ "status": "resolved" })),
        (json!({ "kind": "resolve", "value": "next" }), json!({ "status": "resolvedInNextRelease" })),
        (json!({ "kind": "reopen" }), json!({ "status": "unresolved" })),
        (json!({ "kind": "ignore", "value": "forever" }), json!({ "status": "ignored", "ignoreMode": "forever" })),
        (json!({ "kind": "ignore", "value": "day" }), json!({ "status": "ignored", "ignoreMode": "forDuration", "ignoreDurationMinutes": 1440 })),
        (json!({ "kind": "assign", "value": "" }), json!({ "assignedTo": null })),
        (json!({ "kind": "assign", "value": "user:9" }), json!({ "assignedTo": "user:9" })),
        (json!({ "kind": "prioritize", "value": "high" }), json!({ "priority": "high" })),
    ];
    for (mut args, sent) in cases {
        args["id"] = json!("WEB-12");
        run(&operations, "change", in_acme(args)).await.unwrap();
        let mut expected = json!({ "organizationSlug": "acme", "issueId": "WEB-12" });
        for (key, value) in sent.as_object().unwrap() {
            expected[key] = value.clone();
        }
        assert_eq!(tool.last(), ("update_issue".to_owned(), expected));
    }
}

#[tokio::test]
async fn refuses_what_the_page_has_no_business_asking_before_anything_is_sent() {
    let (operations, tool) = access(&NAMES, &[]);
    for args in [
        json!({ "kind": "constructor" }),
        json!({ "kind": "delete" }),
        json!({ "kind": "assign", "value": "everyone" }),
        json!({ "kind": "resolve", "id": "../x" }),
        json!({ "kind": "resolve", "organization": "a/b" }),
    ] {
        let mut asked = in_acme(json!({ "id": "WEB-12" }));
        for (key, value) in args.as_object().unwrap() {
            asked[key] = value.clone();
        }
        assert_eq!(refused(run(&operations, "change", asked).await).reason, ModRefusal::Failed, "{args}");
    }
    assert_eq!(refused(run(&operations, "note", in_acme(json!({ "id": "WEB-12", "text": "  " }))).await).reason, ModRefusal::Failed);
    assert!(tool.calls.borrow().is_empty());
}

#[tokio::test]
async fn goes_through_sentrys_gateway_for_a_tool_it_does_not_list_and_says_when_the_connection_only_reads() {
    let (through, tool) = access(&["execute_sentry_tool"], &[]);
    let _ = run(&through, "notes", in_acme(json!({ "id": "WEB-12" }))).await;
    assert_eq!(
        tool.calls.borrow()[0],
        ("execute_sentry_tool".to_owned(), json!({ "name": "get_issue_activity", "arguments": { "organizationSlug": "acme", "issueId": "WEB-12" } }))
    );
    let reading = access(&NAMES[..8], &[]).0;
    assert_eq!(run(&reading, "setup", json!({})).await.unwrap()["writes"], false);
    assert!(refused(run(&reading, "change", in_acme(json!({ "id": "WEB-12", "kind": "reopen" }))).await).message.contains("Triage Issues"));
}

#[tokio::test]
async fn tells_a_lost_connection_from_a_refusal() {
    let failure = async |reason, message: &str| refused(run(&access(&NAMES, &[("search_issues", reason, message)]).0, "issues", in_acme(json!({ "status": "open" }))).await);
    assert_eq!(failure(Reason::SignedOut, "").await.reason, ModRefusal::Disconnected);
    let said = failure(Reason::Refused, "**Bad** query").await;
    assert_eq!(said.reason, ModRefusal::Failed);
    assert!(said.message.contains("Bad query"), "{}", said.message);
}
