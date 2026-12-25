//! mod-accounts.test.ts: Jira and Linear through a connection, GitHub through gh.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{Value, json};
use shared::types::ModRefusal;

use super::super::github::{self, Github};
use super::super::jira_account::JiraAccount;
use super::super::linear::Linear;
use super::super::{Gh, Kept, ServiceError};
use super::{Fake, failing, refused, table};
use crate::git::changes::run::CliResult;
use crate::tools::calls::Reason;

fn node() -> Value {
    json!({
        "id": "100", "key": "WEB-12", "webUrl": "https://acme.atlassian.net/browse/WEB-12",
        "fields": { "summary": "Fix the cart", "status": { "id": "3", "name": "In progress", "statusCategory": { "id": 4, "key": "indeterminate", "name": "In Progress" } }, "project": { "id": "10", "key": "WEB", "name": "Web" }, "labels": ["front"], "issuetype": { "id": "1", "name": "Bug" }, "priority": { "id": "2", "name": "High" }, "assignee": { "accountId": "me-1", "displayName": "Ana" }, "description": "## Steps\n\n- **Open** the [cart](https://x.y)", "customFields": { "Story Points": { "id": "customfield_10073", "value": 3 } } },
    })
}

fn jira_answers() -> Value {
    let mut whole = node();
    whole["editableFields"] = json!({ "assignee": { "name": "Assignee" }, "labels": {}, "customfield_10073": { "name": "Story Points" }, "priority": { "allowedValues": [{ "id": "1", "name": "Highest" }, { "id": "4", "name": "Low" }] } });
    json!({
        "getAccessibleAtlassianResources": { "data": { "resources": [{ "cloudId": "wiki", "url": "https://docs.atlassian.net", "products": [{ "id": "confluence" }] }, { "cloudId": "cloud", "url": "https://acme.atlassian.net", "products": [{ "id": "jira-software" }] }] } },
        "atlassianUserInfo": { "data": { "account_id": "me-1", "name": "Ana" } },
        "searchJiraIssuesUsingJql": { "issues": { "nodes": [node()], "pageInfo": { "hasNextPage": true, "endCursor": null } } },
        "getJiraIssue": { "issues": { "nodes": [whole] } },
        "listJiraIssueComments": { "data": { "total": 2, "comments": [{ "id": "2", "author": { "displayName": "Bo" }, "created": "2026-12-02T00:00:00Z", "body": "two" }, { "id": "1", "author": { "displayName": "Ana" }, "created": "2026-12-01T00:00:00Z", "body": "one" }] } },
        "listJiraIssueTransitions": { "transitions": [{ "id": "31", "name": "Finish", "to": { "id": "9", "name": "Done", "statusCategory": { "key": "done" } } }] },
        "listJiraIssueAssignableUsers": { "items": [{ "accountId": "me-1", "displayName": "Ana", "active": true }, { "accountId": "old", "displayName": "Old", "active": false }] },
        "listJiraProjects": { "values": [{ "id": "10", "key": "WEB", "name": "Web" }] },
        "listJiraProjectIssueTypesMetadata": { "issueTypes": [{ "id": "1", "name": "Bug", "subtask": false }, { "id": "5", "name": "Sub-task", "subtask": true }] },
        "createJiraIssue": { "data": { "id": "101", "key": "WEB-13" } },
    })
}

const PRIMARY: [&str; 11] = [
    "getAccessibleAtlassianResources",
    "atlassianUserInfo",
    "getJiraIssue",
    "listJiraIssueComments",
    "searchJiraIssuesUsingJql",
    "createJiraIssue",
    "editJiraIssue",
    "transitionJiraIssue",
    "addOrEditJiraIssueComment",
    "executeRead",
    "executeWrite",
];
const READ_ONLY: [&str; 6] = ["getAccessibleAtlassianResources", "atlassianUserInfo", "getJiraIssue", "listJiraIssueComments", "searchJiraIssuesUsingJql", "executeRead"];

fn over(answers: Value, names: &[&str], fails: &[(&str, Reason, &str)]) -> (JiraAccount<Fake>, Fake) {
    let tool = Fake::new(names, failing(answers, fails));
    (JiraAccount::new("account", tool.clone(), Rc::new(Kept::default())), tool)
}

async fn run(operations: &JiraAccount<Fake>, operation: &str, args: Value) -> Result<Value, ServiceError> {
    operations.run(operation, args.as_object().unwrap()).await
}

fn texts<'a>(list: &'a Value, key: &str) -> Vec<&'a str> {
    list.as_array().unwrap().iter().map(|each| each[key].as_str().unwrap_or_default()).collect()
}

#[tokio::test]
async fn lists_the_tickets_of_the_site_that_has_jira_with_their_points() {
    let (operations, tool) = over(jira_answers(), &PRIMARY, &[]);
    let found = run(&operations, "tickets", json!({ "mine": true, "query": "" })).await.unwrap();
    assert_eq!(found["more"], true);
    let mut ticket = found["tickets"][0].clone();
    ticket["status"] = ticket["status"]["category"].clone();
    ticket["priority"] = ticket["priority"]["level"].clone();
    assert_eq!(
        ticket,
        json!({ "id": "WEB-12", "key": "WEB-12", "title": "Fix the cart", "url": "https://acme.atlassian.net/browse/WEB-12", "status": "doing", "priority": "high", "person": { "id": "me-1", "name": "Ana", "me": true },
            "labels": [{ "id": "front", "name": "front" }], "points": 3, "kind": "Bug", "place": { "id": "WEB", "name": "Web" } })
    );
    let search = tool.asked("searchJiraIssuesUsingJql").pop().unwrap();
    assert_eq!(search["cloudId"], "cloud");
    assert!(search["jql"].as_str().unwrap().contains("assignee = currentUser()"));
    assert!(search["fields"].as_array().unwrap().contains(&json!("customfield_10073")));
}

#[tokio::test]
async fn tells_the_category_of_a_status_when_the_search_gives_only_its_name() {
    let statuses = [("To Do", "To Do"), ("Review", "In Progress"), ("DONE", "Done"), ("Recette", "En cours"), ("Livré", "Terminé")];
    let issues: Vec<Value> = statuses
        .iter()
        .enumerate()
        .map(|(index, (name, category))| {
            let mut issue = node();
            issue["key"] = json!(format!("WEB-{}", index + 1));
            issue["fields"]["status"] = json!({ "name": name, "statusCategory": { "name": category } });
            issue
        })
        .collect();
    let mut answers = jira_answers();
    answers["searchJiraIssuesUsingJql"] = json!({ "data": { "isLast": true, "issues": issues } });
    let found = run(&over(answers, &PRIMARY, &[]).0, "tickets", json!({ "mine": true })).await.unwrap();
    let told: Vec<Value> = found["tickets"].as_array().unwrap().iter().map(|ticket| json!([ticket["status"]["name"], ticket["status"]["category"]])).collect();
    assert_eq!(json!(told), json!([["To Do", "todo"], ["Review", "doing"], ["DONE", "done"], ["Recette", "doing"], ["Livré", "done"]]));
}

#[tokio::test]
async fn reads_a_ticket_with_what_can_be_changed() {
    let ticket = run(&over(jira_answers(), &PRIMARY, &[]).0, "ticket", json!({ "key": "web-12" })).await.unwrap();
    assert_eq!(ticket["text"], "Steps\n\n- Open the cart");
    assert_eq!(texts(&ticket["comments"], "text"), ["one", "two"]);
    let moves: Vec<Value> = ticket["moves"].as_array().unwrap().iter().map(|each| json!([each["id"], each["status"]["name"], each["status"]["category"]])).collect();
    assert_eq!(json!(moves), json!([["31", "Done", "done"]]));
    assert_eq!(ticket["can"], json!({ "assign": true, "label": true, "estimate": true }));
    assert_eq!(texts(&ticket["priorities"], "level"), ["urgent", "low"]);
}

#[tokio::test]
async fn reads_a_ticket_answered_alone_whose_priority_and_people_come_without_an_id() {
    let parts = json!({ "status": { "name": "Review", "statusCategory": { "name": "In Progress" } }, "priority": { "name": "Low" }, "subtasks": [{ "key": "WEB-99", "fields": { "summary": "Not this one" } }] });
    let fields = |assignee: Option<Value>| {
        let mut fields = node()["fields"].clone();
        for (key, value) in parts.as_object().unwrap() {
            fields[key] = value.clone();
        }
        if let Some(assignee) = assignee {
            fields["assignee"] = assignee;
        }
        fields
    };
    let mut answers = jira_answers();
    answers["getJiraIssue"] = json!({ "data": { "editableFields": { "priority": { "allowedValues": [{ "id": "1", "name": "Highest" }, { "id": "4", "name": "Low" }] } }, "key": "WEB-12", "fields": fields(None) } });
    let mut listed = node();
    listed["fields"] = fields(Some(json!({ "displayName": "Ana" })));
    answers["searchJiraIssuesUsingJql"] = json!({ "data": { "isLast": true, "issues": [listed] } });
    let operations = over(answers, &PRIMARY, &[]).0;
    let ticket = run(&operations, "ticket", json!({ "key": "WEB-12" })).await.unwrap();
    assert_eq!(ticket["title"], "Fix the cart");
    assert_eq!(ticket["priority"], json!({ "id": "4", "name": "Low", "level": "low" }));
    let found = run(&operations, "tickets", json!({ "mine": true })).await.unwrap();
    assert_eq!([&found["tickets"][0]["priority"]["name"], &found["tickets"][0]["person"]["name"]], ["Low", "Ana"]);
}

#[tokio::test]
async fn changes_a_ticket_as_the_page_asks() {
    let (operations, tool) = over(jira_answers(), &PRIMARY, &[]);
    let cases = [
        ("move", json!({ "move": "31" }), "transitionJiraIssue", json!({ "transition": { "id": "31" } })),
        ("assign", json!({ "person": null }), "editJiraIssue", json!({ "fields": [{ "id": "assignee", "value": null }] })),
        ("label", json!({ "label": "back", "on": true }), "editJiraIssue", json!({ "fields": [{ "id": "labels", "value": ["front", "back"] }] })),
        ("estimate", json!({ "points": 5 }), "editJiraIssue", json!({ "fields": [{ "id": "customfield_10073", "value": 5 }] })),
        ("comment", json!({ "text": "ok" }), "addOrEditJiraIssueComment", json!({ "commentBody": "ok" })),
    ];
    for (operation, mut args, name, mut sent) in cases {
        args["key"] = json!("WEB-12");
        run(&operations, operation, args).await.unwrap();
        (sent["cloudId"], sent["issueIdOrKey"]) = (json!("cloud"), json!("WEB-12"));
        assert_eq!(tool.last(), (name.to_owned(), sent), "{operation}");
    }
}

#[tokio::test]
async fn offers_where_to_create_and_creates() {
    let (operations, tool) = over(jira_answers(), &PRIMARY, &[]);
    assert_eq!(run(&operations, "projects", json!({})).await.unwrap(), json!([{ "id": "WEB", "key": "WEB", "name": "Web" }]));
    assert_eq!(run(&operations, "kinds", json!({ "project": "WEB" })).await.unwrap(), json!([{ "id": "Bug", "name": "Bug" }]));
    assert_eq!(run(&operations, "people", json!({ "key": "WEB-12" })).await.unwrap(), json!([{ "id": "me-1", "name": "Ana" }]));
    assert_eq!(run(&operations, "create", json!({ "project": "WEB", "kind": "Bug", "title": "New one" })).await.unwrap(), json!({ "id": "WEB-13", "assigned": true }));
    assert_eq!(tool.asked("createJiraIssue"), [json!({ "cloudId": "cloud", "projectKey": "WEB", "issueType": "Bug", "summary": "New one" })]);
}

#[tokio::test]
async fn says_so_when_the_connection_only_reads_is_lost_or_is_refused() {
    let reading = over(jira_answers(), &READ_ONLY, &[]).0;
    let refusal = refused(run(&reading, "move", json!({ "key": "WEB-12", "move": "31" })).await);
    assert!(refusal.reason == ModRefusal::Failed && (refusal.message.contains("lire Jira") || refusal.message.contains("only read Jira")), "{}", refusal.message);
    assert_eq!(run(&reading, "ticket", json!({ "key": "WEB-12" })).await.unwrap()["can"], json!({ "assign": false, "label": false, "estimate": false }));
    let lost = over(jira_answers(), &PRIMARY, &[("getAccessibleAtlassianResources", Reason::SignedOut, "")]).0;
    assert_eq!(refused(run(&lost, "tickets", json!({})).await).reason, ModRefusal::Disconnected);
    let not_installed = over(jira_answers(), &PRIMARY, &[("searchJiraIssuesUsingJql", Reason::Refused, "app not installed")]).0;
    assert!(refused(run(&not_installed, "tickets", json!({})).await).message.contains("app not installed"));
    let no = over(jira_answers(), &PRIMARY, &[("searchJiraIssuesUsingJql", Reason::Refused, "no")]).0;
    assert_eq!(run(&no, "tickets", json!({ "query": "WEB-999" })).await.unwrap(), json!({ "tickets": [], "more": false }));
}

#[tokio::test]
async fn refuses_what_the_page_has_no_business_asking_before_anything_is_sent() {
    let (operations, tool) = over(jira_answers(), &PRIMARY, &[]);
    let wrong = [
        ("move", json!({ "key": "../x", "move": "1" })),
        ("move", json!({ "key": "WEB-1", "move": "" })),
        ("create", json!({ "project": "a/b", "kind": "Bug", "title": "x" })),
        ("comment", json!({ "key": "WEB-1", "text": " " })),
        ("estimate", json!({ "key": "WEB-1", "points": -1 })),
    ];
    for (name, args) in wrong {
        assert_eq!(refused(run(&operations, name, args).await).reason, ModRefusal::Failed, "{name}");
    }
    assert!(tool.calls.borrow().is_empty());
}

fn linear_issue() -> Value {
    json!({ "id": "ENG-4", "uuid": "u", "title": "Slow list", "url": "https://linear.app/acme/issue/ENG-4/slow", "priority": { "value": 2, "name": "High" }, "estimate": 3, "status": "In Progress", "statusType": "started", "labels": ["bug"], "assignee": "Ana", "assigneeId": "user-1", "team": "Engineering", "teamId": "team-1", "updatedAt": jiff::Timestamp::now().to_string(), "description": "It **lags**" })
}

fn linear_answers() -> Value {
    let mut old = linear_issue();
    (old["id"], old["status"], old["statusType"], old["updatedAt"]) = (json!("ENG-2"), json!("Done"), json!("completed"), json!("2020-01-01T00:00:00Z"));
    let mut saved = linear_issue();
    saved["id"] = json!("ENG-5");
    json!({
        "get_user": { "id": "user-1", "name": "Ana", "email": "ana@example.com" },
        "list_issues": { "issues": [linear_issue(), old], "hasNextPage": false },
        "get_issue": linear_issue(),
        "list_comments": { "comments": [{ "id": "c1", "body": "Seen", "author": { "name": "Bo" }, "createdAt": "2026-12-01" }] },
        "list_issue_statuses": { "items": [{ "id": "s3", "type": "completed", "name": "Done" }, { "id": "s1", "type": "unstarted", "name": "Todo" }, { "id": "s2", "type": "started", "name": "In Progress" }] },
        "list_users": { "users": [{ "id": "user-1", "name": "Ana", "isActive": true }, { "id": "user-2", "name": "Gone", "isActive": false }] },
        "list_issue_labels": { "labels": [{ "id": "l1", "name": "bug" }] },
        "list_teams": { "teams": [{ "id": "team-1", "name": "Engineering" }] },
        "save_issue": saved,
    })
}

const LINEAR: [&str; 9] = ["get_user", "list_issues", "get_issue", "list_comments", "list_issue_statuses", "list_users", "list_issue_labels", "list_teams", "save_issue"];

fn linear(names: &[&str]) -> (Linear<Fake>, Fake) {
    let tool = Fake::new(names, table(linear_answers()));
    (Linear::new(tool.clone()), tool)
}

#[tokio::test]
async fn lists_my_tickets_but_those_done_long_ago() {
    let (operations, tool) = linear(&LINEAR);
    let found = operations.run("tickets", json!({ "mine": true, "query": "" }).as_object().unwrap()).await.unwrap();
    assert_eq!(texts(&found["tickets"], "key"), ["ENG-4"]);
    let ticket = &found["tickets"][0];
    assert_eq!(
        json!([ticket["points"], ticket["status"]["category"], ticket["priority"]["level"], ticket["person"]]),
        json!([3, "doing", "high", { "id": "user-1", "name": "Ana", "me": true }])
    );
    assert_eq!(tool.asked("list_issues")[0]["assignee"], "me");
}

#[tokio::test]
async fn reads_a_ticket_its_moves_in_order_and_changes_it() {
    let mut names = LINEAR.to_vec();
    names.push("save_comment");
    let (operations, tool) = linear(&names);
    let run = async |operation: &str, args: Value| operations.run(operation, args.as_object().unwrap()).await.unwrap();
    let ticket = run("ticket", json!({ "key": "ENG-4" })).await;
    assert_eq!(texts(&ticket["moves"], "name"), ["Todo", "Done"]);
    assert_eq!(
        json!([ticket["text"], ticket["people"], ticket["labelling"]]),
        json!(["It lags", [{ "id": "user-1", "name": "Ana" }], { "options": [{ "id": "bug", "name": "bug" }] }])
    );
    run("move", json!({ "key": "ENG-4", "move": "s3" })).await;
    assert_eq!(tool.last(), ("save_issue".to_owned(), json!({ "id": "ENG-4", "state": "s3" })), "a move by its name");
    run("label", json!({ "key": "ENG-4", "label": "bug", "on": false })).await;
    assert_eq!(tool.last(), ("save_issue".to_owned(), json!({ "id": "ENG-4", "removeLabels": ["bug"] })));
    assert_eq!(run("create", json!({ "project": "team-1", "title": "New" })).await, json!({ "id": "ENG-5", "assigned": true }));
}

#[tokio::test]
async fn says_so_when_linear_only_reads() {
    let (operations, _) = linear(&LINEAR[..8]);
    let refusal = refused(operations.run("move", json!({ "key": "ENG-4", "move": "s3" }).as_object().unwrap()).await);
    assert!(refusal.message.contains("lire Linear") || refusal.message.contains("only read Linear"), "{}", refusal.message);
    assert_eq!(operations.run("ticket", json!({ "key": "ENG-4" }).as_object().unwrap()).await.unwrap()["people"], Value::Null);
}

#[test]
fn writes_the_search_itself_from_what_the_page_may_ask() {
    let search = |kind: &str, args: Value| github::search_of(kind, args.as_object().unwrap());
    assert_eq!(search("pr", json!({})).unwrap(), "is:pr archived:false is:open author:@me sort:updated-desc");
    assert_eq!(
        search("pr", json!({ "role": "all", "state": "merged", "repos": ["acme/site"], "owners": ["nova"] })).unwrap(),
        "is:pr archived:false is:merged repo:acme/site user:nova sort:updated-desc"
    );
    for args in [json!({ "role": "toString" }), json!({ "role": "all" }), json!({ "state": "x" }), json!({ "repos": ["acme/site is:public"] }), json!({ "owners": "acme" })] {
        assert_eq!(refused(search("pr", args.clone())).reason, ModRefusal::Failed, "{args}");
    }
    assert_eq!(refused(search("issue", json!({ "state": "merged" }))).reason, ModRefusal::Failed);
}

#[derive(Clone)]
struct Cli(CliResult, Rc<RefCell<Vec<Vec<String>>>>);

impl Gh for Cli {
    async fn run(&self, args: &[String]) -> Result<CliResult, ServiceError> {
        self.1.borrow_mut().push(args.to_vec());
        Ok(self.0.clone())
    }
}

fn gh(code: i32, stdout: &str, stderr: &str, missing: bool) -> Github<Cli> {
    Github::new(Cli(CliResult { code, stdout: stdout.to_owned(), stderr: stderr.to_owned(), missing }, Rc::default()))
}

#[tokio::test]
async fn reads_the_pull_requests_and_says_what_gh_said() {
    let pull = json!({ "number": 7, "title": "Cart", "url": "https://github.com/acme/site/pull/7", "state": "OPEN", "isDraft": false, "repository": { "nameWithOwner": "acme/site" }, "reviewDecision": "CHANGES_REQUESTED", "mergeable": "CONFLICTING", "labels": { "nodes": [{ "name": "ui", "color": "ff0000" }] }, "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "state": "FAILURE" } } }] } });
    let answer = json!({ "data": { "search": { "issueCount": 1, "nodes": [pull, {}] } } });
    let found = gh(0, &answer.to_string(), "", false).run("pulls", &Default::default()).await.unwrap();
    assert_eq!((&found["total"], found["pulls"].as_array().unwrap().len()), (&json!(1), 1));
    let pull = &found["pulls"][0];
    assert_eq!(json!([pull["repo"], pull["checks"], pull["review"], pull["conflicts"], pull["state"]]), json!(["acme/site", "failed", "changes", true, "open"]));
    assert!(refused(gh(1, "", "gh: not logged in", false).run("pulls", &Default::default()).await).message.contains("not logged in"));
    assert!(refused(gh(127, "", "", true).run("pulls", &Default::default()).await).message.contains("gh"));
}
