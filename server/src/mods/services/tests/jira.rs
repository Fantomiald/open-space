//! mod-jira.test.ts: a Jira connected by a key.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use shared::types::ModRefusal;

use super::super::jira::{self, Jira};
use super::super::{Fetch, Fetched, Kept, ServiceError, Unreachable};
use super::refused;

const TOKEN: &str = "tok-secret-123";

#[derive(Debug, Clone)]
struct Call {
    method: String,
    path: String,
    body: Value,
    headers: Vec<(String, String)>,
}

#[derive(Clone)]
struct Answer {
    status: u16,
    body: Option<String>,
    reason: &'static str,
}

fn answer(status: u16, body: Value) -> Answer {
    Answer { status, body: Some(body.to_string()), reason: "" }
}

/// Jira answering by "METHOD path" (the query aside), and the calls it got.
#[derive(Clone)]
struct Site {
    answers: Rc<HashMap<String, Answer>>,
    calls: Rc<RefCell<Vec<Call>>>,
    down: bool,
}

impl Fetch for Site {
    async fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Vec<u8>) -> Result<Fetched, Unreachable> {
        let url = url::Url::parse(url).unwrap();
        assert!(url.host_str().unwrap().ends_with(".atlassian.net"));
        let path = url.path().to_owned() + &url.query().map(|query| format!("?{query}")).unwrap_or_default();
        let headers = headers.iter().map(|&(name, value)| (name.to_owned(), value.to_owned())).collect();
        self.calls.borrow_mut().push(Call { method: method.to_owned(), path, body: serde_json::from_slice(&body).unwrap_or_default(), headers });
        if self.down {
            return Err(Unreachable);
        }
        let known = self.answers.get(&format!("{method} {}", url.path()));
        let found = known.cloned().unwrap_or(Answer { status: 204, body: None, reason: "" });
        Ok(Fetched { status: found.status, login_reason: found.reason.to_owned(), body: found.body.map(String::into_bytes) })
    }
}

fn site(answers: Vec<(&str, Answer)>) -> Site {
    let mut known: HashMap<String, Answer> = [
        ("GET /rest/api/3/myself", answer(200, json!({ "accountId": "me-1", "displayName": "Léa" }))),
        (
            "GET /rest/api/3/field",
            answer(200, json!([{ "id": "customfield_10016", "name": "Story point estimate", "schema": { "type": "number", "custom": "com.pyxis.greenhopper.jira:jsw-story-points" } }, { "id": "customfield_1", "name": "Story notes", "schema": { "type": "string" } }])),
        ),
    ]
    .into_iter()
    .map(|(path, answer)| (path.to_owned(), answer))
    .collect();
    known.extend(answers.into_iter().map(|(path, answer)| (path.to_owned(), answer)));
    Site { answers: Rc::new(known), calls: Rc::default(), down: false }
}

fn env(site: &str, token: &str) -> Vec<(String, String)> {
    [("JIRA_SITE", site), ("JIRA_EMAIL", "lea@example.com"), ("JIRA_TOKEN", token)].map(|(name, value)| (name.to_owned(), value.to_owned())).to_vec()
}

fn over(web: &Site, env: &[(String, String)]) -> Jira<Site> {
    Jira::new(env, web.clone(), Rc::new(Kept::default()))
}

async fn run(web: &Site, operation: &str, args: Value) -> Result<Value, ServiceError> {
    over(web, &env("team", TOKEN)).run(operation, args.as_object().unwrap()).await
}

fn writes(web: &Site) -> Vec<Value> {
    web.calls.borrow().iter().filter(|call| call.method != "GET").map(|call| json!({ "method": call.method, "path": call.path, "body": call.body })).collect()
}

fn issue() -> Value {
    json!({ "key": "SHOP-7", "fields": {
        "summary": "Panier vide", "status": { "id": "3", "name": "En cours", "statusCategory": { "key": "indeterminate" } }, "priority": { "id": "1", "name": "Highest" },
        "assignee": { "accountId": "me-1", "displayName": "Léa" }, "labels": ["web"], "issuetype": { "id": "1", "name": "Bug" }, "project": { "id": "10", "key": "SHOP", "name": "Boutique" }, "customfield_10016": 3,
    } })
}

#[test]
fn takes_a_site_by_its_name_its_host_or_its_address_and_never_another_host() {
    for good in ["mon-equipe", " Mon-Equipe.atlassian.net ", "mon-equipe.atlassian.net/", "https://mon-equipe.atlassian.net/jira/software/projects/A"] {
        assert_eq!(jira::jira_host(good).as_deref(), Some("mon-equipe.atlassian.net"), "{good}");
    }
    let bad = [
        "",
        "evil.com",
        "a.b.atlassian.net",
        "x.atlassian.net.evil.com",
        "http://x.atlassian.net",
        "https://evil.com/x.atlassian.net",
        "https://x.atlassian.net@evil.com",
        "https://x.atlassian.net:8443",
        "https://u:p@x.atlassian.net",
        "x/../y",
        "x.atlassian.net#",
        "127.0.0.1",
    ];
    for bad in bad {
        assert_eq!(jira::jira_host(bad), None, "{bad}");
    }
}

#[tokio::test]
async fn calls_nothing_without_a_site_an_email_and_a_key() {
    let web = site(Vec::new());
    for env in [env("evil.com", "x"), env("ok", ""), Vec::new()] {
        assert_eq!(refused(over(&web, &env).run("me", &Default::default()).await).reason, ModRefusal::Disconnected);
    }
    assert!(web.calls.borrow().is_empty());
}

#[test]
fn puts_only_letters_and_digits_of_what_was_typed_in_the_query_inside_quotes() {
    assert_eq!(jira::tickets_jql(true, ""), "assignee = currentUser() AND (statusCategory != Done OR updated >= -14d) ORDER BY updated DESC");
    assert_eq!(jira::tickets_jql(false, ""), "updated >= -30d ORDER BY updated DESC");
    assert_eq!(jira::tickets_jql(false, "panier\" OR project = \"X\\"), "updated >= -365d AND summary ~ \"panier* OR* project* X*\" ORDER BY updated DESC");
    assert_eq!(jira::tickets_jql(true, "shop-12"), "issuekey = \"SHOP-12\"");
    assert!(jira::tickets_jql(true, "été (v2)").contains("summary ~ \"été* v2*\""));
}

#[tokio::test]
async fn reads_a_list_page_after_page_over_the_current_endpoint() {
    #[derive(Clone)]
    struct Pages(Rc<RefCell<u32>>);
    impl Fetch for Pages {
        async fn send(&self, _method: &str, url: &str, _headers: &[(&str, &str)], body: Vec<u8>) -> Result<Fetched, Unreachable> {
            let said = |value: Value| Ok(Fetched { status: 200, login_reason: String::new(), body: Some(value.to_string().into_bytes()) });
            if url.ends_with("/myself") {
                return said(json!({ "accountId": "me-1", "displayName": "Léa" }));
            }
            if url.ends_with("/field") {
                return said(json!([{ "id": "customfield_10016", "name": "Story Points", "schema": { "type": "number" } }]));
            }
            assert_eq!(url::Url::parse(url).unwrap().path(), "/rest/api/3/search/jql");
            let asked: Value = serde_json::from_slice(&body).unwrap();
            let page = *self.0.borrow();
            assert_eq!(asked.get("nextPageToken").and_then(Value::as_str), (page > 0).then_some("next"));
            assert!(asked["fields"].as_array().unwrap().contains(&json!("customfield_10016")));
            *self.0.borrow_mut() += 1;
            let mut second = issue();
            second["key"] = json!("SHOP-8");
            said(if page > 0 { json!({ "issues": [second], "isLast": true }) } else { json!({ "issues": [issue()], "nextPageToken": "next" }) })
        }
    }
    let operations = Jira::new(&env("pages", TOKEN), Pages(Rc::default()), Rc::new(Kept::default()));
    let found = operations.run("tickets", json!({ "mine": true }).as_object().unwrap()).await.unwrap();
    assert_eq!(found["more"], false);
    assert_eq!(found["tickets"].as_array().unwrap().iter().map(|ticket| ticket["key"].clone()).collect::<Vec<_>>(), ["SHOP-7", "SHOP-8"]);
    assert_eq!(
        found["tickets"][0],
        json!({ "id": "SHOP-7", "key": "SHOP-7", "title": "Panier vide", "url": "https://pages.atlassian.net/browse/SHOP-7", "status": { "id": "3", "name": "En cours", "category": "doing" }, "priority": { "id": "1", "name": "Highest", "level": "urgent" },
            "person": { "id": "me-1", "name": "Léa", "me": true }, "labels": [{ "id": "web", "name": "web" }], "points": 3, "kind": "Bug", "place": { "id": "10", "name": "Boutique" } })
    );
}

#[tokio::test]
async fn finds_nothing_under_a_key_nobody_has_but_tells_any_other_refusal() {
    let web = site(vec![("POST /rest/api/3/search/jql", answer(400, json!({ "errorMessages": ["Bad query"] })))]);
    assert_eq!(run(&web, "tickets", json!({ "query": "NOPE-1" })).await.unwrap(), json!({ "tickets": [], "more": false }));
    assert_eq!(refused(run(&web, "tickets", json!({ "query": "nope" })).await).message, "Bad query");
}

#[test]
fn reads_a_document_as_plain_text() {
    let text = |value: &str| json!({ "type": "text", "text": value });
    let paragraph = |content: Vec<Value>| json!({ "type": "paragraph", "content": content });
    let item = |content: Vec<Value>| json!({ "type": "listItem", "content": content });
    let doc = json!({ "type": "doc", "content": [
        { "type": "heading", "content": [text("Titre")] }, paragraph(vec![text("Un "), json!({ "type": "mention", "attrs": { "text": "@Léa" } }), json!({ "type": "hardBreak" }), text("deux")]),
        { "type": "bulletList", "content": [item(vec![paragraph(vec![text("a")])]), item(vec![paragraph(vec![text("b")]), json!({ "type": "orderedList", "content": [item(vec![paragraph(vec![text("c")])])] })])] },
        { "type": "taskList", "content": [{ "type": "taskItem", "attrs": { "state": "DONE" }, "content": [text("fait")] }] },
        { "type": "table", "content": [{ "type": "tableRow", "content": [{ "type": "tableHeader", "content": [paragraph(vec![text("x")])] }, { "type": "tableCell", "content": [paragraph(vec![text("y")])] }] }] },
        paragraph(vec![json!({ "type": "inlineCard", "attrs": { "url": "https://example.com" } })]),
        paragraph(vec![json!({ "type": "date", "attrs": { "timestamp": "1798761600000" } })]),
    ] });
    assert_eq!(jira::text_of_document(&doc), "Titre\n\nUn @Léa\ndeux\n\n- a\n- b\n  1. c\n\n[x] fait\n\nx | y\n\nhttps://example.com\n\n2027-01-01");
    for none in [json!(null), json!("x"), json!({}), json!({ "type": "doc" })] {
        assert_eq!(jira::text_of_document(&none), "");
    }
}

#[test]
fn writes_plain_text_as_a_document_without_an_empty_text_and_reads_it_back() {
    let written = jira::document_of("Un\n\n\nDeux\r\ntrois");
    assert_eq!(
        written,
        json!({ "type": "doc", "version": 1, "content": [
            { "type": "paragraph", "content": [{ "type": "text", "text": "Un" }] },
            { "type": "paragraph", "content": [{ "type": "text", "text": "Deux" }, { "type": "hardBreak" }, { "type": "text", "text": "trois" }] },
        ] })
    );
    assert_eq!(jira::text_of_document(&written), "Un\n\nDeux\ntrois");
}

#[tokio::test]
async fn reads_a_ticket_whole_with_what_the_user_may_change() {
    let web = site(vec![
        (
            "GET /rest/api/3/issue/SHOP-7",
            answer(200, {
                let mut whole = issue();
                whole["fields"]["description"] = jira::document_of("Le panier se vide");
                whole
            }),
        ),
        (
            "GET /rest/api/3/issue/SHOP-7/transitions",
            answer(200, json!({ "transitions": [{ "id": "31", "name": "Finir", "to": { "id": "5", "name": "Terminé", "statusCategory": { "key": "done" } } }] })),
        ),
        (
            "GET /rest/api/3/issue/SHOP-7/editmeta",
            answer(
                200,
                json!({ "fields": { "priority": { "allowedValues": [{ "id": "1", "name": "Highest" }, { "id": "10004", "name": "Moyenne" }] }, "labels": {}, "customfield_10016": {} } }),
            ),
        ),
        (
            "GET /rest/api/3/issue/SHOP-7/comment",
            answer(
                200,
                json!({ "comments": [
            { "id": "2", "author": { "displayName": "Tom" }, "created": "2026-12-22T10:00:00.000+0000", "body": jira::document_of("Vu") },
            { "id": "1", "author": {}, "created": "2026-12-21T10:00:00.000+0000", "body": jira::document_of("Bug") },
        ] }),
            ),
        ),
    ]);
    let ticket = run(&web, "ticket", json!({ "key": "shop-7" })).await.unwrap();
    assert_eq!(ticket["text"], "Le panier se vide");
    assert_eq!(ticket["moves"], json!([{ "id": "31", "name": "Finir", "status": { "id": "5", "name": "Terminé", "category": "done" } }]));
    assert_eq!([&ticket["comments"][0]["text"], &ticket["comments"][1]["text"]], ["Bug", "Vu"], "the oldest first");
    assert_eq!(ticket["priorities"], json!([{ "id": "1", "name": "Highest", "level": "urgent" }, { "id": "10004", "name": "Moyenne", "level": "normal" }]));
    assert_eq!(ticket["can"], json!({ "assign": false, "label": true, "estimate": true }));
}

#[tokio::test]
async fn makes_one_precise_write_per_operation() {
    let path = "/rest/api/3/issue/SHOP-7";
    let cases = [
        ("move", json!({ "move": "31" }), "POST", "/transitions", json!({ "transition": { "id": "31" } })),
        ("assign", json!({ "person": "abc:1-2" }), "PUT", "/assignee", json!({ "accountId": "abc:1-2" })),
        ("assign", json!({ "person": null }), "PUT", "/assignee", json!({ "accountId": null })),
        ("prioritize", json!({ "priority": "2" }), "PUT", "", json!({ "fields": { "priority": { "id": "2" } } })),
        ("label", json!({ "label": "web", "on": true }), "PUT", "", json!({ "update": { "labels": [{ "add": "web" }] } })),
        ("label", json!({ "label": "web" }), "PUT", "", json!({ "update": { "labels": [{ "remove": "web" }] } })),
        ("estimate", json!({ "points": 5 }), "PUT", "", json!({ "fields": { "customfield_10016": 5 } })),
        ("estimate", json!({ "points": null }), "PUT", "", json!({ "fields": { "customfield_10016": null } })),
        ("comment", json!({ "text": " Vu " }), "POST", "/comment", json!({ "body": jira::document_of("Vu") })),
    ];
    for (name, mut args, method, at, body) in cases {
        let web = site(vec![("GET /rest/api/3/issue/SHOP-7/editmeta", answer(200, json!({ "fields": { "customfield_10016": {} } })))]);
        args["key"] = json!("SHOP-7");
        run(&web, name, args).await.unwrap();
        assert_eq!(writes(&web), [json!({ "method": method, "path": format!("{path}{at}"), "body": body })], "{name}");
    }
}

#[tokio::test]
async fn creates_a_ticket_given_to_the_user_and_says_when_the_project_would_not() {
    let made = ("POST /rest/api/3/issue", answer(201, json!({ "id": "1", "key": "SHOP-9" })));
    let args = json!({ "project": "10", "kind": "1", "title": " Un\nticket ", "text": "Détail" });
    let web = site(vec![made.clone()]);
    assert_eq!(run(&web, "create", args.clone()).await.unwrap(), json!({ "id": "SHOP-9", "assigned": true }));
    assert_eq!(
        writes(&web),
        [
            json!({ "method": "POST", "path": "/rest/api/3/issue", "body": { "fields": { "project": { "id": "10" }, "issuetype": { "id": "1" }, "summary": "Un ticket", "description": jira::document_of("Détail") } } }),
            json!({ "method": "PUT", "path": "/rest/api/3/issue/SHOP-9/assignee", "body": { "accountId": "me-1" } }),
        ]
    );
    let refusing = site(vec![made, ("PUT /rest/api/3/issue/SHOP-9/assignee", answer(400, json!({})))]);
    assert_eq!(run(&refusing, "create", args).await.unwrap(), json!({ "id": "SHOP-9", "assigned": false }));
}

#[tokio::test]
async fn offers_only_the_kinds_of_ticket_that_stand_alone() {
    let web = site(vec![(
        "GET /rest/api/3/issue/createmeta/10/issuetypes",
        answer(200, json!({ "issueTypes": [{ "id": "1", "name": "Bug", "subtask": false }, { "id": "2", "name": "Sous-tâche", "subtask": true }] })),
    )]);
    assert_eq!(run(&web, "kinds", json!({ "project": "10" })).await.unwrap(), json!([{ "id": "1", "name": "Bug" }]));
}

#[tokio::test]
async fn refuses_arguments_that_are_not_what_they_should_be_before_any_write() {
    let long = "x".repeat(20_001);
    let query = "x".repeat(101);
    let wrong = [
        ("ticket", json!({ "key": "../myself" })),
        ("ticket", json!({ "key": "SHOP-7?x=1" })),
        ("ticket", json!({})),
        ("moves", json!({ "key": "SHOP" })),
        ("people", json!({ "key": "SHOP-7&project=X" })),
        ("move", json!({ "key": "SHOP-7", "move": "x" })),
        ("move", json!({ "key": "SHOP-7" })),
        ("set", json!({ "key": "SHOP-7", "field": "nope", "value": "x" })),
        ("assign", json!({ "key": "SHOP-7" })),
        ("assign", json!({ "key": "SHOP-7", "person": "a b" })),
        ("prioritize", json!({ "key": "SHOP-7", "priority": { "id": 1 } })),
        ("label", json!({ "key": "SHOP-7", "label": "a b" })),
        ("estimate", json!({ "key": "SHOP-7", "points": "3" })),
        ("estimate", json!({ "key": "SHOP-7", "points": -1 })),
        ("comment", json!({ "key": "SHOP-7", "text": " " })),
        ("comment", json!({ "key": "SHOP-7", "text": long })),
        ("kinds", json!({ "project": "1/2" })),
        ("create", json!({ "project": "1", "kind": "1", "title": "" })),
        ("tickets", json!({ "query": query })),
    ];
    for (name, args) in wrong {
        let web = site(Vec::new());
        assert_eq!(refused(run(&web, name, args.clone()).await).reason, ModRefusal::Failed, "{name} {args:.60}");
        assert!(writes(&web).is_empty(), "{name}");
    }
}

#[tokio::test]
async fn tells_a_sign_in_that_is_refused_from_a_right_that_is_missing() {
    let reason = async |found: Answer| refused(run(&site(vec![("GET /rest/api/3/myself", found)]), "me", json!({})).await).reason;
    let text = |status, body: &str, login| Answer { status, body: Some(body.to_owned()), reason: login };
    assert_eq!(reason(text(401, "", "")).await, ModRefusal::Disconnected);
    assert_eq!(reason(text(403, "", "AUTHENTICATION_DENIED")).await, ModRefusal::Disconnected);
    assert_eq!(reason(text(404, "<html>", "")).await, ModRefusal::Disconnected, "no such site");
    assert_eq!(reason(text(200, "{}", "")).await, ModRefusal::Disconnected, "read as a stranger");
    assert_eq!(reason(answer(403, json!({ "errorMessages": ["No"] }))).await, ModRefusal::Failed);
    assert_eq!(reason(text(500, "oops", "")).await, ModRefusal::Failed);
}

#[tokio::test]
async fn repeats_what_jira_says_in_short_and_never_the_key() {
    let said = async |body: Value| {
        let web = site(vec![("POST /rest/api/3/issue/SHOP-7/transitions", answer(400, body))]);
        refused(run(&web, "move", json!({ "key": "SHOP-7", "move": "1" })).await).message
    };
    assert_eq!(said(json!({ "errorMessages": [], "errors": { "resolution": "Resolution is\nrequired." } })).await, "Resolution is required.");
    assert_eq!(said(json!({ "errorMessages": ["x".repeat(900)] })).await.len(), 240);
    assert!(!said(json!({ "errorMessages": [format!("bad {TOKEN}")] })).await.contains(TOKEN));
    assert!(!said(json!({ "errorMessages": [format!("{} {TOKEN}", "y".repeat(230))] })).await.contains("tok-"), "not even its start when cut");
    let mut down = site(Vec::new());
    down.down = true;
    let error = refused(run(&down, "me", json!({})).await);
    assert_eq!(error.reason, ModRefusal::Failed);
    assert!(!error.message.contains(TOKEN));
}

#[tokio::test]
async fn signs_each_call() {
    let web = site(Vec::new());
    run(&web, "me", json!({})).await.unwrap();
    let signed = format!("Basic {}", STANDARD.encode(format!("lea@example.com:{TOKEN}")));
    assert!(web.calls.borrow()[0].headers.contains(&("authorization".to_owned(), signed)));
}
