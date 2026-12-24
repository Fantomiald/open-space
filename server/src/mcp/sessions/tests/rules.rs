//! The rules of Settings > Tags and sections.

use serde_json::{Value, json};

use super::*;

fn ids(api: &FakeApi) -> Vec<String> {
    api.preferences.borrow().tag_rules.as_ref().unwrap().rules.iter().map(|rule| rule.id.clone()).collect()
}

fn rules(api: &FakeApi) -> Value {
    json!(api.preferences.borrow().tag_rules)
}

/// sets up the rules of Tags and sections: the PR status group, rules with several conditions and actions, their order
#[tokio::test]
async fn sets_up_the_tag_rules() {
    let repo = |root: &str| json!({ "root": root, "main": "/work/acme-api" });
    let (api, server) = among(vec![
        json!({ "id": "a", "name": "Ada", "cwd": "/work", "repo": repo("/work/acme-api") }),
        json!({ "id": "b", "name": "Bob", "cwd": "/work", "repo": repo("/work/acme-api/.claude/worktrees/x") }),
    ]);
    let listed = answer(&server, &s1(), "list_tag_rules", json!({})).await;
    assert_eq!(listed["rules"], json!([]));
    assert_eq!(listed["repos"], json!([{ "folder": "/work", "sessions": 2, "repos": [{ "path": "/work/acme-api", "sessions": 2, "workingCopies": 1 }] }]));

    let status = answer(&server, &s1(), "set_status_rules", json!({ "repos": ["~/work"] })).await;
    let values: Vec<Vec<&str>> =
        status["rows"].as_array().unwrap().iter().map(|row| row["actions"].as_array().unwrap().iter().map(|action| action["value"].as_str().unwrap()).collect()).collect();
    assert_eq!(values, [["To MEP", "To MEP"], ["To staging", "To staging"], ["Done", "Done"], ["In progress", "In progress"]]);
    assert_eq!(status["repos"], json!(["~/work"]));
    let saved: Vec<String> = api.preferences.borrow().saved_tags.iter().map(|tag| tag.name.clone()).collect();
    assert_eq!(saved, ["To MEP", "To staging", "Done", "In progress"]);
    let plain = answer(&server, &s1(), "set_status_rules", json!({ "sections": false })).await;
    assert!(plain["rows"].as_array().unwrap().iter().all(|row| row["actions"].as_array().unwrap().iter().all(|action| action["kind"] == "add")), "{plain}");
    let back = answer(&server, &s1(), "set_status_rules", json!({ "sections": true })).await;
    assert_eq!(back["rows"][0]["actions"], json!([{ "kind": "add", "value": "To MEP" }, { "kind": "section", "value": "To MEP" }]));
    assert_eq!(back["repos"], json!(["~/work"]), "kept when left out");

    let made = answer(
        &server,
        &s1(),
        "save_tag_rule",
        json!({
            "when": [{ "kind": "text", "text": "PROJ-", "fields": ["branch"] }, { "kind": "repo", "repos": ["~/work/acme-api"] }],
            "actions": [{ "kind": "add", "value": "Acme" }, { "kind": "section", "value": "Work" }],
        }),
    )
    .await;
    assert_eq!(made["when"].as_array().unwrap().len(), 2);
    let second =
        answer(&server, &s1(), "save_tag_rule", json!({ "when": [{ "kind": "run", "state": "waiting" }], "actions": [{ "kind": "remove", "value": "Acme" }], "position": 0 }))
            .await;
    let id = |rule: &Value| rule["id"].as_str().unwrap().to_owned();
    assert_eq!(ids(&api), [id(&second), id(&made)]);
    assert_eq!(answer(&server, &s1(), "move_tag_rule", json!({ "id": made["id"], "position": 0 })).await, json!([made["id"], second["id"]]));
    assert_eq!(ids(&api), [id(&made), id(&second)]);
    ok(&server, &s1(), "save_tag_rule", json!({ "id": made["id"], "on": false, "when": made["when"], "actions": made["actions"] })).await;
    assert_eq!(rules(&api)["rules"][0]["on"], false);
    refused(&server, &s1(), "save_tag_rule", json!({ "when": [], "actions": [{ "kind": "add", "value": "x" }] })).await;
    refused(&server, &s1(), "save_tag_rule", json!({ "id": "nope", "when": made["when"], "actions": made["actions"] })).await;
    refused(&server, &s1(), "move_tag_rule", json!({ "id": "nope", "position": 0 })).await;

    let row = rules(&api)["status"]["rows"][2].clone();
    ok(&server, &s1(), "save_tag_rule", json!({ "id": row["id"], "when": row["when"], "actions": [{ "kind": "add", "value": "Shipped" }] })).await;
    assert_eq!(rules(&api)["status"]["rows"][2]["actions"], json!([{ "kind": "add", "value": "Shipped" }]));
    assert_eq!(ok(&server, &s1(), "delete_tag_rule", json!({ "id": second["id"] })).await, "deleted");
    assert_eq!(ids(&api).len(), 1);
    assert_eq!(ok(&server, &s1(), "set_status_rules", json!({ "delete": true })).await, "deleted");
    assert_eq!(rules(&api).get("status"), None);
    assert_eq!(refused(&server, &s1(), "set_status_rules", json!({ "delete": true })).await, crate::i18n::st().tag_rules.no_status);
}
