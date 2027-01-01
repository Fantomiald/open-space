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
    // and what the look adds are left out until chosen
    let until_chosen =
        ["language", "railMods", "railShortcuts", "railHidden", "modSort", "tagRules", "maxLive", "customStyleId", "wallpaper", "wallpaperVersion", "panelOpacity", "bannerMod"];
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

/// pins mods in the rail, and pauses the automations except from one of their runs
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

fn pink() -> Value {
    json!({ "bg": "#ffd9e8", "surface": "#FFF5F9", "border": "#ffc2d9", "text": "#5a2338", "muted": "#a05a78", "accent": "#e8437f" })
}

/// makes a theme of the user's own, changes it and takes it off again
#[tokio::test]
async fn makes_changes_and_deletes_a_style() {
    let (api, server) = made();
    let id = answer(&server, &s1(), "save_style", json!({ "name": "Kitty", "colors": pink() })).await["id"].as_str().unwrap().to_owned();
    let now = || json!(*api.preferences.borrow());
    assert_eq!((&now()["windowStyle"], &now()["customStyleId"], &now()["customStyles"][0]["colors"]["surface"]), (&json!("custom"), &json!(id), &json!("#fff5f9")));

    ok(&server, &s1(), "save_style", json!({ "id": id, "colors": { "accent": "#ff0066", "more": { "reply": "#117733" } } })).await;
    let style = now()["customStyles"][0].clone();
    assert_eq!(
        (&style["name"], &style["colors"]["accent"], &style["colors"]["bg"], &style["colors"]["more"]["reply"]),
        (&json!("Kitty"), &json!("#ff0066"), &json!("#ffd9e8"), &json!("#117733"))
    );

    let kept = now();
    for wrong in [
        json!({ "colors": pink() }),
        json!({ "name": "Half", "colors": { "bg": "#ffffff" } }),
        json!({ "id": id, "colors": { "accent": "pink" } }),
        json!({ "id": id, "colors": { "more": { "glow": "#ffffff" } } }),
        json!({ "id": "none", "colors": pink() }),
    ] {
        refused(&server, &s1(), "save_style", wrong).await;
    }
    assert_eq!(now(), kept, "nothing changes when one is refused");

    let quiet = answer(&server, &EXTERNAL, "save_style", json!({ "name": "Later", "colors": pink(), "show": false })).await["id"].clone();
    assert_eq!((&now()["customStyleId"], now()["customStyles"].as_array().unwrap().len()), (&json!(id), 2));
    ok(&server, &s1(), "update_settings", json!({ "settings": { "customStyleId": quiet } })).await;
    assert_eq!((&now()["windowStyle"], &now()["customStyleId"]), (&json!("custom"), &quiet));
    ok(&server, &s1(), "delete_style", json!({ "id": quiet })).await;
    assert_eq!((&now()["windowStyle"], now()["customStyles"].as_array().unwrap().len()), (&json!("classic"), 1));
    refused(&server, &s1(), "delete_style", json!({ "id": quiet })).await;
    refused(&server, &s1(), "update_settings", json!({ "settings": { "customStyleId": quiet } })).await;
    assert_eq!(answer(&server, &s1(), "get_settings", json!({})).await["customStyles"][0]["name"], "Kitty");

    ok(&server, &s1(), "save_style", json!({ "id": "nord", "colors": pink() })).await;
    assert_eq!((&now()["windowStyle"], &now()["styleOverrides"]["nord"]["accent"]), (&json!("nord"), &json!("#e8437f")));
    ok(&server, &s1(), "delete_style", json!({ "id": "nord" })).await;
    assert_eq!((&now()["windowStyle"], &now()["styleOverrides"]), (&json!("nord"), &json!({})));
}

/// puts a picture behind the panels, which let it be seen, and takes it off when it is deleted
#[tokio::test]
async fn adds_and_deletes_a_wallpaper() {
    let (api, server) = made();
    let now = || json!(*api.preferences.borrow());
    refused(&server, &s1(), "add_wallpaper", json!({ "path": "/work/app/notes.txt" })).await;
    let id = answer(&server, &s1(), "add_wallpaper", json!({ "path": "/tmp/bows and hearts.png" })).await["id"].clone();
    assert_eq!((&now()["wallpaper"], &now()["panelOpacity"], &now()["wallpapers"]), (&id, &json!(60), &json!([{ "id": id, "name": "bows and hearts" }])));
    ok(&server, &s1(), "update_settings", json!({ "settings": { "panelOpacity": 35, "wallpaper": "halo" } })).await;
    ok(&server, &s1(), "update_settings", json!({ "settings": { "wallpaper": id } })).await;
    assert_eq!((&now()["wallpaper"], &now()["panelOpacity"]), (&id, &json!(35)), "how much they let through is the user's");
    ok(&server, &s1(), "delete_wallpaper", json!({ "id": id })).await;
    assert_eq!((&now()["wallpaper"], &now()["wallpapers"]), (&json!(""), &json!([])));
    refused(&server, &s1(), "delete_wallpaper", json!({ "id": id })).await;
    refused(&server, &s1(), "delete_wallpaper", json!({ "id": "halo" })).await;
}

/// refuses a value of the look it does not know rather than leaving it aside, and shows a banner as soon as it is chosen
#[tokio::test]
async fn changes_the_banner_and_refuses_what_it_does_not_know() {
    let (api, server) = made();
    let now = || json!(*api.preferences.borrow());
    let change = async |settings: Value| ok(&server, &s1(), "update_settings", json!({ "settings": settings })).await;
    change(json!({ "aquarium": false })).await;
    ok(&server, &EXTERNAL, "create_mod", json!({ "request": "costs" })).await;
    change(json!({ "bannerMod": "couts", "bannerPlace": "top" })).await;
    assert_eq!((&now()["aquarium"], &now()["bannerMod"], &now()["bannerPlace"]), (&json!(true), &json!("couts"), &json!("top")));
    change(json!({ "banner": "train" })).await;
    assert_eq!((&now()["banner"], &now()["bannerMod"]), (&json!("train"), &json!("")));
    let kept = now();
    for wrong in [
        json!({ "windowStyle": "hello-kitty" }),
        json!({ "windowStyle": "custom" }),
        json!({ "banner": "chat" }),
        json!({ "bannerMod": "ghost" }),
        json!({ "wallpaper": "0123456789abcdef.png" }),
        json!({ "panelOpacity": 140, "reduceMotion": true }),
    ] {
        refused(&server, &s1(), "update_settings", json!({ "settings": wrong })).await;
    }
    assert_eq!(now(), kept);
}
