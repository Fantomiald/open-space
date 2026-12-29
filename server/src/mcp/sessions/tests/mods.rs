//! Mods and their dashboards.

use serde_json::{Value, json};

use super::*;

/// makes, changes and deletes mods
#[tokio::test]
async fn makes_changes_and_deletes_mods() {
    let (api, server) = made();
    refused(&server, &s1(), "create_mod", json!({ "request": " " })).await;
    assert_eq!(answer(&server, &EXTERNAL, "create_mod", json!({ "request": "my Claude costs" })).await["sessionId"], "s9");
    let own = answer(&server, &s1(), "create_mod", json!({ "request": "my list" })).await;
    assert_eq!((&own["folder"], &own["guide"], own.get("sessionId")), (&json!("/mods/couts"), &json!("# the rules"), None));
    let next = own["next"].as_str().unwrap();
    assert!(next.contains("draft: false"));
    assert!(next.contains("two or three sentences") && next.contains("the Mods button"), "once ready, the user is told what it shows and where it is: {next}");
    assert_eq!(answer(&server, &s1(), "create_mod", json!({ "request": "my tasks", "build": "session" })).await["sessionId"], "s9");
    let listed = answer(&server, &s1(), "list_mods", json!({})).await;
    assert_eq!(listed, json!([{ "id": "couts", "name": "couts", "description": "", "icon": "puzzle", "folder": "/mods/couts", "draft": true }]));
    assert_eq!(answer(&server, &s1(), "update_mod", json!({ "id": "couts", "request": "in euros" })).await, json!({ "sessionId": "s9" }));
    refused(&server, &s1(), "update_mod", json!({ "id": "couts", "request": "  " })).await;
    assert!(refused(&server, &s1(), "update_mod", json!({ "id": "ventes", "request": "in euros" })).await.contains("couts"));
    assert_eq!(done(&api), ["mod my Claude costs", "mod my list by the caller", "mod my tasks", "change couts in euros"]);
    assert_eq!(ok(&server, &s1(), "delete_mod", json!({ "id": "couts" })).await, "deleted");
    refused(&server, &s1(), "delete_mod", json!({ "id": "couts" })).await;
}

/// marks the session a run has write a mod as born from it, and keeps it off the places of the user
#[tokio::test]
async fn marks_a_runs_mod_session() {
    let (api, server) = made();
    let run = session_of("s5");
    ok(&server, &run, "create_mod", json!({ "request": "costs", "build": "session" })).await;
    ok(&server, &run, "update_mod", json!({ "id": "couts", "request": "in euros" })).await;
    assert_eq!(done(&api), ["mod costs from a run", "change couts in euros from a run"]);
    api.place_free.set(false);
    for (name, args) in [("create_mod", json!({ "request": "x", "build": "session" })), ("update_mod", json!({ "id": "couts", "request": "x" }))] {
        assert_eq!(refused(&server, &run, name, args).await, (said().no_place_for_run)(2.0), "{name}");
    }
    ok(&server, &EXTERNAL, "create_mod", json!({ "request": "by hand", "build": "session" })).await;
}

/// changes a mod's name, icon and pace, keeping its variables
#[tokio::test]
async fn changes_a_mods_settings() {
    let (api, server) = made();
    ok(&server, &EXTERNAL, "create_mod", json!({ "request": "costs" })).await;
    api.triggers.borrow_mut().push(fake::trigger(json!({ "id": "abcdef1234" })));
    api.mods.borrow_mut()[0].env_set = vec!["TOKEN".into()];
    for args in [
        json!({ "id": "nope", "name": "x" }),
        json!({ "id": "couts" }),
        json!({ "id": "couts", "icon": "unicorn" }),
        json!({ "id": "couts", "refresh": 42 }),
        json!({ "id": "couts", "refreshTrigger": "916f9cd5fbc90b8c" }),
        json!({ "id": "couts", "env": [{ "name": "A", "value": "1" }] }),
        json!({ "id": "couts", "name": "  " }),
    ] {
        refused(&server, &s1(), "configure_mod", args).await;
    }
    let changed = answer(&server, &s1(), "configure_mod", json!({ "id": "couts", "name": " Coûts ", "icon": "coins", "refresh": 300, "refreshTrigger": "abcdef1234" })).await;
    assert_eq!(changed, json!({ "id": "couts", "name": "Coûts", "icon": "coins", "refresh": 300, "refreshTrigger": "abcdef1234" }));
    let configured: Vec<String> = done(&api).into_iter().filter(|line| line.starts_with("configure")).collect();
    assert_eq!(configured.len(), 1);
    // its variables are named with no value, which keeps them
    assert!(configured[0].contains(r#""env":[{"name":"TOKEN""#), "{}", configured[0]);
}

/// lays out dashboards of mods for an agent
#[tokio::test]
async fn lays_out_dashboards() {
    let (api, server) = made();
    ok(&server, &s1(), "create_mod", json!({ "request": "my Claude costs", "build": "session" })).await;
    assert_eq!(refused(&server, &s1(), "save_dashboard", json!({ "tiles": [{ "mod": "couts" }] })).await, crate::i18n::st().mods.mcp.no_dashboard_name);
    let unknown = refused(&server, &s1(), "save_dashboard", json!({ "name": "Apps", "tiles": [{ "mod": "ventes" }] })).await;
    assert!(unknown.contains("ventes") && unknown.contains("couts"), "{unknown}");
    let saved = answer(&server, &s1(), "save_dashboard", json!({ "name": " Mes  apps ", "tiles": [{ "mod": "couts", "x": 20, "w": 6 }] })).await;
    assert_eq!(saved["name"], "Mes apps");
    assert_eq!(saved["tiles"], json!([{ "mod": "couts", "x": 6, "y": 0, "w": 6, "h": 9 }]));
    let id: &Value = &saved["id"];
    assert!(id.as_str().unwrap().len() == 11 && id.as_str().unwrap().starts_with('d'), "{id}");
    ok(&server, &s1(), "save_dashboard", json!({ "id": id, "tiles": [{ "mod": "couts" }] })).await;
    let kept = api.preferences.borrow().dashboards.clone().unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].name.as_str(), json!(kept[0].tiles[0])["x"].clone()), ("Mes apps", json!(0)));
    assert_eq!(answer(&server, &s1(), "list_dashboards", json!({})).await[0]["tiles"][0]["name"], "couts");
    refused(&server, &s1(), "save_dashboard", json!({ "id": "nope", "tiles": [] })).await;
    assert_eq!(ok(&server, &s1(), "delete_dashboard", json!({ "id": id })).await, "deleted");
    assert_eq!(api.preferences.borrow().dashboards, Some(vec![]));
    refused(&server, &s1(), "delete_dashboard", json!({ "id": id })).await;
}
