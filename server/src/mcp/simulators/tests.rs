//! The simulator tools on a made-up device and app, the tests of the old `mcp.test.ts` about them carried over.

use std::rc::Rc;

use serde_json::{Value, json};
use shared::types::{AppPhase, PermissionMode};

use super::SimulatorTools;
use crate::i18n::st;
use crate::mcp::server::fake::FakeApi;
use crate::mcp::server::{Caller, McpServer};

fn made() -> (Rc<FakeApi>, McpServer) {
    let api = Rc::new(FakeApi::default());
    api.simulator_offered.borrow_mut().push("s1".to_owned());
    let server = McpServer::new(api.clone(), vec![Box::new(SimulatorTools)], "1.0.0".into());
    (api, server)
}

async fn answer(server: &McpServer, name: &str, args: Value) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    server.handle(&Caller::Session("s1".into()), &body.to_string()).await.json.expect("an answer")["result"].clone()
}

async fn told(server: &McpServer, name: &str, args: Value) -> (String, bool) {
    let given = answer(server, name, args).await;
    (given["content"][0]["text"].as_str().unwrap_or_default().to_owned(), given["isError"] == true)
}

async fn ok(server: &McpServer, name: &str, args: Value) -> String {
    let (text, error) = told(server, name, args.clone()).await;
    assert!(!error, "{name} {args}: {text}");
    text
}

async fn refused(server: &McpServer, name: &str, args: Value) -> String {
    let (text, error) = told(server, name, args.clone()).await;
    assert!(error, "{name} {args} was not refused: {text}");
    text
}

fn asked(api: &FakeApi) -> Vec<String> {
    api.simulator.asked.borrow().clone()
}

#[tokio::test(flavor = "local")]
async fn launches_the_app_tells_why_it_does_not_run_and_reads_its_log() {
    let (api, server) = made();
    assert!(ok(&server, "simulator_app", json!({ "action": "launch" })).await.contains("\"state\": \"running\""));
    let log = ok(&server, "simulator_app_state", json!({ "action": "log" })).await;
    assert!(log.contains("info ready\n") && log.contains("error no rando"), "{log}");
    assert!(!ok(&server, "simulator_app_state", json!({ "action": "log", "level": "error" })).await.contains("ready"));
    ok(&server, "simulator_app", json!({ "action": "close" })).await;
    refused(&server, "simulator_app", json!({ "action": "exec" })).await;
    refused(&server, "simulator", json!({ "action": "launch" })).await;
    for action in ["log", "state"] {
        refused(&server, "simulator_app", json!({ "action": action })).await;
    }
    for action in ["launch", "reload", "close"] {
        refused(&server, "simulator_app_state", json!({ "action": action })).await;
    }
    assert_eq!(asked(&api), ["launch", "close"]);
    refused(&server, "simulator_app", json!({ "action": "launch", "app": "Other" })).await;
    ok(&server, "simulator_app", json!({ "action": "launch", "app": "randos" })).await;
    assert_eq!(asked(&api)[2..], ["choose .:expo", "launch"]);
    api.simulator.broken.set(true);
    assert!(refused(&server, "simulator_app", json!({ "action": "launch" })).await.contains("Cannot find x"));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn answers_in_the_time_a_client_waits_and_lets_the_build_go_on() {
    let (api, server) = made();
    api.simulator.building.send_replace(true);
    for told in [ok(&server, "simulator_app", json!({ "action": "launch" })).await, ok(&server, "simulator_app_state", json!({ "action": "wait" })).await] {
        assert_eq!(told, st().simulator.still_building);
    }
    let over = ok(&server, "simulator_app_state", json!({ "action": "wait" }));
    let (over, ()) = tokio::join!(over, async {
        let _ = api.simulator.building.send_replace(false);
    });
    assert!(over.contains("\"state\": \"launching\""), "{over}");
    // nothing looked at the screen for an answer nobody waited for
    assert_eq!(api.simulator.settled.get(), 0);
}

#[tokio::test(flavor = "local")]
async fn says_what_is_on_the_screen_once_the_app_runs_as_data_and_nothing_of_it_when_it_does_not() {
    let (api, server) = made();
    for action in ["launch", "reload"] {
        let told = ok(&server, "simulator_app", json!({ "action": action })).await;
        assert!(told.ends_with(&format!("{}\nscreen: stable", st().simulator.screen_is_data)), "{action}: {told}");
    }
    api.simulator.broken.set(true);
    assert!(!refused(&server, "simulator_app", json!({ "action": "launch" })).await.contains("screen"));
}

#[tokio::test(flavor = "local")]
async fn does_not_pass_an_app_it_did_not_launch_off_as_closed_and_says_how_far_a_launch_is() {
    let (api, server) = made();
    for phase in [AppPhase::Idle, AppPhase::Stopped] {
        api.simulator.app.borrow_mut().phase = phase;
        assert!(ok(&server, "simulator_app_state", json!({ "action": "state" })).await.contains(st().simulator.only_launched_here));
    }
    api.simulator.app.borrow_mut().phase = AppPhase::Running;
    assert!(!ok(&server, "simulator_app_state", json!({ "action": "state" })).await.contains(st().simulator.only_launched_here));
    {
        let mut app = api.simulator.app.borrow_mut();
        app.phase = AppPhase::Launching;
        app.since.0 = (crate::base::now_ms() - 60_000) as f64;
        app.built = Some(shared::types::Num(12.0));
        app.usual = Some(Some(serde_json::from_value(json!({ "ms": 90_000, "built": 40, "whole": false })).expect("a launch")));
    }
    let state: Value = serde_json::from_str(&ok(&server, "simulator_app_state", json!({ "action": "state" })).await).expect("JSON");
    assert_eq!([&state["elapsedSeconds"], &state["filesCompiled"], &state["usuallySeconds"], &state["aboutSecondsLeft"]], [&json!(60), &json!(12), &json!(90), &json!(30)]);
}

#[tokio::test(flavor = "local")]
async fn drives_the_device_in_pixels_of_its_picture_and_by_name() {
    let (api, server) = made();
    refused(&server, "simulator", json!({ "action": "screenshot" })).await;
    refused(&server, "simulator", json!({ "action": "start", "device": "iPhone 17" })).await;
    let devices: Value = serde_json::from_str(&ok(&server, "simulator", json!({ "action": "devices" })).await).expect("JSON");
    assert_eq!((&devices[0]["usedBy"], &devices[1]["last"]), (&json!("another session"), &json!(true)));
    let started: Value = serde_json::from_str(&ok(&server, "simulator", json!({ "action": "start" })).await).expect("JSON");
    assert_eq!((&started["udid"], &started["picture"]["height"]), (&json!("U1"), &json!(1000)));
    let picture = answer(&server, "simulator", json!({ "action": "screenshot" })).await;
    assert_eq!((&picture["content"][0]["mimeType"], &picture["content"][1]["text"]), (&json!("image/jpeg"), &json!("460 x 1000")));
    ok(&server, "simulator", json!({ "action": "touch", "x": 230, "y": 500 })).await;
    ok(&server, "simulator", json!({ "action": "swipe", "x": 0, "y": 0, "toX": 460, "toY": 1000, "ms": 9000 })).await;
    refused(&server, "simulator", json!({ "action": "touch", "x": 461, "y": 0 })).await;
    ok(&server, "simulator", json!({ "action": "type", "text": "rando" })).await;
    assert_eq!(ok(&server, "simulator", json!({ "action": "elements" })).await, "@e2 Button \"Add\"");
    ok(&server, "simulator", json!({ "action": "touch", "ref": "@e2", "ms": 600 })).await;
    assert_eq!(refused(&server, "simulator", json!({ "action": "touch", "ref": "@e9" })).await, st().simulator.element_gone);
    refused(&server, "simulator", json!({ "action": "touch", "ref": "e2; rm" })).await;
    refused(&server, "simulator", json!({ "action": "back" })).await;
    refused(&server, "simulator", json!({ "action": "fold", "fold": "open" })).await;
    refused(&server, "simulator", json!({ "action": "home", "device": "iPad" })).await;
    assert_eq!(
        asked(&api),
        ["start s1 U1", "touch s1 0.5 0.5 60", "swipe s1 (0.0, 0.0) (1.0, 1.0) 5000", "write s1 rando", "touchElement s1 @e2 true", "touchElement s1 @e9 false"]
    );
}

#[tokio::test(flavor = "local")]
async fn sets_the_device_for_a_test_all_at_once_and_nothing_when_one_value_is_wrong() {
    let (api, server) = made();
    refused(&server, "simulator_settings", json!({})).await;
    ok(&server, "simulator", json!({ "action": "start" })).await;
    assert!(ok(&server, "simulator_settings", json!({})).await.contains("\"textSize\": \"large\""));
    let all = json!({ "appearance": "dark", "textSize": "accessibility-large", "place": "45.18, 5.72", "permissions": { "photos": "denied" }, "url": "randos://1", "notification": { "title": "a", "body": "b" } });
    ok(&server, "simulator_settings", all).await;
    assert_eq!(asked(&api)[1..], ["appearance", "textSize", "place", "permission", "open", "notify"]);
    api.simulator.asked.borrow_mut().clear();
    for wrong in [
        json!({ "appearance": "dark", "textSize": "huge" }),
        json!({ "place": "nowhere" }),
        json!({ "permissions": { "photos": "maybe" } }),
        json!({ "permissions": { "camera": "granted" } }),
        json!({ "url": "file:///etc/passwd" }),
        json!({ "notification": {} }),
        json!({ "volume": 3 }),
    ] {
        refused(&server, "simulator_settings", wrong).await;
    }
    assert!(asked(&api).is_empty());
    // refused by the device: what was set before is said
    api.simulator.broken.set(true);
    let half = refused(&server, "simulator_settings", json!({ "appearance": "dark", "notification": { "title": "a" } })).await;
    assert_eq!(half, (st().simulator.half_set)(&["appearance".to_owned()], "notify", st().simulator.push_refused));
}

#[tokio::test(flavor = "local")]
async fn looks_and_reads_in_plan_mode_and_runs_nothing() {
    let (api, server) = made();
    ok(&server, "simulator", json!({ "action": "start" })).await;
    api.sessions.borrow_mut()[0].permission_mode = PermissionMode::Plan;
    api.simulator.asked.borrow_mut().clear();
    for (name, args) in [
        ("simulator", json!({ "action": "touch", "x": 1, "y": 1 })),
        ("simulator", json!({ "action": "stop" })),
        ("simulator", json!({ "action": "start" })),
        ("simulator_app", json!({ "action": "launch" })),
        ("simulator_app", json!({ "action": "close" })),
        ("simulator_settings", json!({ "appearance": "dark" })),
    ] {
        assert_eq!(refused(&server, name, args).await, st().simulator.planning, "{name}");
    }
    for (name, args) in [
        ("simulator", json!({ "action": "screenshot" })),
        ("simulator", json!({ "action": "elements" })),
        ("simulator_app_state", json!({ "action": "state" })),
        ("simulator_settings", json!({})),
    ] {
        ok(&server, name, args).await;
    }
    assert!(asked(&api).is_empty());
}

#[tokio::test(flavor = "local")]
async fn offers_the_tools_only_where_there_is_an_app_or_a_device() {
    let (api, server) = made();
    api.simulator_offered.borrow_mut().clear();
    for name in ["simulator", "simulator_app", "simulator_app_state", "simulator_settings"] {
        assert_eq!(refused(&server, name, json!({ "action": "devices" })).await, (st().triggers.mcp.unknown_tool)(name));
    }
}
