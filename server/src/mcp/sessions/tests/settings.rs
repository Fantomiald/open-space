//! The settings, the places, and the browser of the user's accounts.

use serde_json::{Value, json};

use super::*;
use crate::mcp::server::{Places, mcp_settings, tools_for};

fn named(caller: &Caller, on_agent: bool) -> Vec<String> {
    tools_for(caller, &[], on_agent, &[], Default::default()).iter().map(|tool| tool["name"].as_str().unwrap().to_owned()).collect()
}

/// reads and changes the harmless settings only
#[tokio::test]
async fn reads_and_changes_harmless_settings_only() {
    let (api, server) = made();
    let shown = answer(&server, &s1(), "get_settings", json!({})).await;
    let keys: Vec<&str> = shown.as_object().unwrap().keys().map(String::as_str).collect();
    // the language, the rail's mods, shortcuts and hidden pages, the mods' order, the tag rules and the number of places
    // are left out until chosen
    let until_chosen = ["language", "railMods", "railShortcuts", "railHidden", "modSort", "tagRules", "maxLive"];
    let mut wanted: Vec<&str> = mcp_settings().iter().map(String::as_str).filter(|key| !until_chosen.contains(key)).collect();
    wanted.push("places");
    assert_eq!(keys, wanted);
    for key in ["roots", "agentNote", "permissionMode", "automataFolder", "claude", "accountsBrowser", "keptSites", "journalFolder", "agents", "defaultProvider"] {
        assert!(!mcp_settings().iter().any(|each| each == key), "{key}");
    }
    let before = api.preferences.borrow().clone();
    let command = refused(&server, &s1(), "update_settings", json!({ "settings": { "agents": [{ "id": "acp-mine", "name": "Mine", "command": "agent --acp" }] } })).await;
    assert_eq!(command, (said().setting_refused)("agents"));
    refused(&server, &s1(), "update_settings", json!({ "settings": { "roots": ["/"], "timestamps": true } })).await;
    assert_eq!(*api.preferences.borrow(), before, "nothing changes when one key is refused");
    assert_eq!(answer(&server, &s1(), "update_settings", json!({ "settings": { "timestamps": true, "autoPip": false } })).await, json!({ "timestamps": true, "autoPip": false }));
    assert!(api.preferences.borrow().timestamps);
    assert!(!api.preferences.borrow().auto_pip);
}

/// pins mods in the rail, and pauses the automatons except from one of their runs
#[tokio::test]
async fn pins_mods_and_pauses_automatons() {
    let (api, server) = made();
    ok(&server, &EXTERNAL, "create_mod", json!({ "request": "costs" })).await;
    assert!(["railMods", "automataPaused"].iter().all(|key| mcp_settings().iter().any(|each| each == key)));
    assert!(refused(&server, &s1(), "update_settings", json!({ "settings": { "railMods": ["couts", "ghost"] } })).await.contains("ghost"));
    ok(&server, &s1(), "update_settings", json!({ "settings": { "railMods": ["couts"] } })).await;
    assert_eq!(api.preferences.borrow().rail_mods, Some(vec!["couts".to_owned()]));
    ok(&server, &s1(), "update_settings", json!({ "settings": { "automataPaused": true } })).await;
    assert_eq!(refused(&server, &session_of("s5"), "update_settings", json!({ "settings": { "automataPaused": false } })).await, said().paused_from_run);
    assert!(api.preferences.borrow().automata_paused);
}

/// A session the user opened, a trigger's run, a pipeline's agent and a session a run started.
fn callers() -> (std::rc::Rc<FakeApi>, McpServer) {
    let (api, server) = among(vec![
        json!({ "id": "mine", "permissionMode": "auto" }),
        json!({ "id": "run1", "trigger": { "id": "abcdef1234", "name": "Night" } }),
        json!({ "id": "agent1", "team": { "runId": "teamrun1", "teamId": "t1", "name": "P", "member": "m1" } }),
        json!({ "id": "child", "fromRun": true }),
    ]);
    api.places.set(Places { max: 12, for_runs: 10, live: 4, set_by: "settings" });
    (api, server)
}

async fn change(server: &McpServer, caller: &Caller, changes: Value) -> (String, bool) {
    tool(server, caller, "update_settings", json!({ "settings": changes })).await
}

/// reads the places with the settings
#[tokio::test]
async fn reads_the_places() {
    let (_, server) = callers();
    assert_eq!(answer(&server, &session_of("agent1"), "get_settings", json!({})).await["places"], json!({ "max": 12, "forRuns": 10, "live": 4, "setBy": "settings" }));
}

/// lets a session the user opened and the external program change maxLive, within 3 to 40, and answers the new places
#[tokio::test]
async fn changes_max_live() {
    let (api, server) = callers();
    for (caller, max) in [(session_of("mine"), 3), (EXTERNAL, 40)] {
        let (text, error) = change(&server, &caller, json!({ "maxLive": max })).await;
        assert!(!error, "{text}");
        assert_eq!(parsed(&text), json!({ "maxLive": max, "places": { "max": max, "forRuns": max - 2, "live": 4, "setBy": "settings" } }));
    }
    for wrong in [json!(2), json!(41), json!(0), json!(12.5), json!("20"), Value::Null] {
        let (text, error) = change(&server, &session_of("mine"), json!({ "maxLive": wrong, "timestamps": true })).await;
        assert_eq!((error, text), (true, (said().max_live_bounds)(3.0, 40.0)), "{wrong}");
    }
    assert_eq!(json!(api.preferences.borrow().max_live), json!(40));
    assert!(!api.preferences.borrow().timestamps);
}

/// refuses maxLive from a run, a pipeline and what they started, unchanged
#[tokio::test]
async fn refuses_max_live_from_automation() {
    let (api, server) = callers();
    for id in ["run1", "agent1", "child"] {
        assert_eq!(change(&server, &session_of(id), json!({ "maxLive": 20 })).await, (said().places_from_user.to_owned(), true), "{id}");
    }
    assert_eq!(api.preferences.borrow().max_live, None);
}

/// refuses maxLive when OFFICE_MAX_LIVE decides
#[tokio::test]
async fn refuses_max_live_set_by_the_environment() {
    let (api, server) = callers();
    api.places.set(Places { max: 12, for_runs: 10, live: 4, set_by: "OFFICE_MAX_LIVE" });
    assert_eq!(change(&server, &EXTERNAL, json!({ "maxLive": 20 })).await, (said().max_live_locked.to_owned(), true));
    assert_eq!(api.preferences.borrow().max_live, None);
}

/// lets a session keep a site signed in in the shared browser, once, and only a real site
#[tokio::test]
async fn keeps_a_site_signed_in() {
    let (api, server) = made();
    assert!(named(&s1(), false).contains(&"keep_signed_in".to_owned()) && !named(&EXTERNAL, false).contains(&"keep_signed_in".to_owned()));
    for site in ["https://www.Notion.so/my-page?x=1", "app.notion.so", "mail.google.com"] {
        ok(&server, &s1(), "keep_signed_in", json!({ "site": site })).await;
    }
    for wrong in ["127.0.0.1", ""] {
        assert_eq!(refused(&server, &s1(), "keep_signed_in", json!({ "site": wrong })).await, said().bad_site);
    }
    assert_eq!(done(&api), ["keep notion.so"]);
    api.preferences.borrow_mut().kept_sites = (0..50).map(|number| format!("site{number}.org")).collect();
    assert_eq!(refused(&server, &s1(), "keep_signed_in", json!({ "site": "one-more.org" })).await, (said().too_many_sites)(50.0));
}

/// offers neither switch_browser nor keep_signed_in to a session on another agent, and refuses them
#[tokio::test]
async fn offers_no_browser_tools_on_another_agent() {
    let given = named(&s1(), true);
    assert!(!given.iter().any(|name| ["switch_browser", "keep_signed_in", "with_approval"].contains(&name.as_str())));
    assert!(given.contains(&"set_pending".to_owned()));
    let (api, server) = among(vec![json!({ "id": "s1", "provider": "codex" })]);
    refused(&server, &s1(), "switch_browser", json!({ "browser": "shared" })).await;
    refused(&server, &s1(), "keep_signed_in", json!({ "site": "example.org" })).await;
    assert!(done(&api).is_empty());
}

/// lets a session switch its own browser, never a trigger's
#[tokio::test]
async fn switches_its_own_browser() {
    let (api, server) = made();
    assert!(named(&s1(), false).contains(&"switch_browser".to_owned()));
    assert!(![EXTERNAL, bot()].iter().any(|caller| named(caller, false).contains(&"switch_browser".to_owned())));
    assert_eq!(ok(&server, &s1(), "switch_browser", json!({ "browser": "chrome", "reason": "tz-arcade" })).await, said().switching_browser);
    assert_eq!(ok(&server, &s1(), "switch_browser", json!({ "browser": "shared", "reason": "x" })).await, said().same_browser);
    assert_eq!(refused(&server, &s1(), "switch_browser", json!({ "browser": "firefox", "reason": "x" })).await, said().unknown_browser);
    // a call made before the schema was loaded comes without arguments: the user's Chrome
    ok(&server, &s1(), "switch_browser", json!({})).await;
    assert_eq!(done(&api), ["browser s1 chrome", "browser s1 shared", "browser s1 chrome"]);
}
