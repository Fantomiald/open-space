//! The user's own Chrome, the Mac apps, Remote Control by default and Claude Code's updates.

use std::rc::Rc;

use serde_json::{Value, json};
use shared::types::{AccountsBrowser, TriggerTag};

use super::*;
use crate::files::guard::attachments::is_attachment_name;
use crate::i18n::st;
use crate::mcp::server::BrowserSwitch;

const OWN: &str = r#"{"mcpServers":{"playwright":{}}}"#;
const BOTH: &str = r#"{"mcpServers":{"playwright":{},"shared-browser":{}}}"#;

/// The launch for the browser of the accounts each session uses, its own choice or the setting's.
fn by_choice(server: &Server) {
    *server.deps.browsers.borrow_mut() = Some(Rc::new(|_: &str, chosen: AccountsBrowser| {
        let chrome = chosen == AccountsBrowser::Chrome;
        BrowserLaunch { chrome, mcp_config: Some(if chrome { OWN } else { BOTH }.to_owned()), agents: None }
    }));
}

fn setting(server: &Server, browser: AccountsBrowser) {
    *server.deps.accounts_browser.borrow_mut() = browser;
}

fn switched(text: &str) -> bool {
    text.contains("claude-in-chrome")
}

/// a new conversation is launched with it and learns its rules from the system prompt
#[tokio::test(start_paused = true)]
async fn a_new_conversation_is_launched_with_chrome() {
    local(async {
        let world = World::new();
        let server = world.server();
        by_choice(&server);
        setting(&server, AccountsBrowser::Chrome);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "bonjour" })).await.id;
        assert!(server.process(0).launch.chrome);
        assert!(!server.process(0).launch.mcp_config.clone().unwrap().contains("shared-browser"));
        assert_eq!(server.process(0).sent(), ["bonjour"]);
        assert!(server.find(&id).told_chrome);
        assert!(!server.find(&id).told_shared_browser);
        assert!(!server.manager.has_shared_browser(&id));
        server.manager.shutdown().await;
    })
    .await;
}

/// a session switched on its own is released while it waits, and keeps its choice when the setting changes
#[tokio::test(start_paused = true)]
async fn a_session_switched_on_its_own_is_released() {
    local(async {
        let world = World::new();
        let server = world.server();
        by_choice(&server);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "bonjour" })).await.id;
        server.turn(0, &id);
        server.manager.set_accounts_browser(&id, AccountsBrowser::Chrome).unwrap();
        assert_eq!(server.find(&id).accounts_browser, Some(AccountsBrowser::Chrome));
        assert_eq!(server.process(0).stop_calls.borrow().len(), 1, "released while it waits");
        server.send(&id, "tu vois GA4 ?");
        assert!(server.process(1).launch.chrome);
        assert!(switched(&server.process(1).last_sent()));
        server.turn(1, &id);
        server.manager.accounts_browser_changed();
        assert_eq!(server.process(1).stop_calls.borrow().len(), 0, "its own choice holds against the setting");
        server.manager.set_accounts_browser(&id, AccountsBrowser::Shared).unwrap();
        assert_eq!(server.find(&id).accounts_browser, None, "the same as the setting: it follows the setting again");
        assert_eq!(server.process(1).stop_calls.borrow().len(), 1);
        server.manager.shutdown().await;
    })
    .await;
}

/// switch_browser relaunches the session once its turn is over, which goes on by itself, Remote Control included
#[tokio::test(start_paused = true)]
async fn switch_browser_relaunches_the_session() {
    local(async {
        let world = World::new();
        let server = world.server();
        by_choice(&server);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "/tz-arcade" })).await.id;
        server.manager.remote_control(&id, true).await.unwrap();
        assert_eq!(server.manager.switch_browser_on_request(&id, AccountsBrowser::Chrome).unwrap(), BrowserSwitch::Switching);
        assert_eq!(server.process(0).stop_calls.borrow().len(), 0, "at work: not yet");
        server.turn(0, &id);
        assert_eq!(server.process(0).stop_calls.borrow().len(), 1, "stopped at the end of its turn, though Remote Control keeps processes");
        assert!(server.process(1).launch.chrome);
        assert!(server.process(1).launch.resume);
        let sent = server.process(1).last_sent();
        assert!(switched(&sent) && sent.contains("relancée sur Mon Chrome"), "{sent}");
        wait(1).await;
        let remote: Vec<Value> =
            server.process(1).controls.borrow().iter().filter(|control| control["subtype"] == "remote_control").map(|control| control["enabled"].clone()).collect();
        assert_eq!(remote, [json!(true)], "Remote Control on again");
        assert_eq!(server.find(&id).accounts_browser, Some(AccountsBrowser::Chrome));
        assert_eq!(server.manager.switch_browser_on_request(&id, AccountsBrowser::Chrome).unwrap(), BrowserSwitch::Same);
        server.manager.shutdown().await;
    })
    .await;
}

/// a release asked while a relaunch stops the process leaves the relaunch be: it still goes on by itself
#[tokio::test(start_paused = true)]
async fn a_release_leaves_the_relaunch_be() {
    local(async {
        let world = World::new();
        let server = world.server();
        by_choice(&server);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "/tz-arcade" })).await.id;
        server.process(0).lingers.set(true);
        assert_eq!(server.manager.switch_browser_on_request(&id, AccountsBrowser::Chrome).unwrap(), BrowserSwitch::Switching);
        server.turn(0, &id);
        assert_eq!(*server.process(0).stop_calls.borrow(), [2000], "stopping, not gone yet");
        server.manager.release(&id);
        assert_eq!(*server.process(0).stop_calls.borrow(), [2000], "no second stop");
        server.process(0).exit(Some(0), None, "");
        assert!(server.process(1).launch.chrome);
        assert!(server.process(1).last_sent().contains("relancée sur Mon Chrome"));
        server.manager.shutdown().await;
    })
    .await;
}

/// a trigger's run starts on the browser its trigger chose
#[tokio::test(start_paused = true)]
async fn a_trigger_run_starts_on_its_browser() {
    local(async {
        let world = World::new();
        let server = world.server();
        by_choice(&server);
        server.init().await;
        let trigger = TriggerTag { id: "t1".into(), name: "Arcade".into(), role: None };
        let started = Started { trigger: Some(trigger), accounts_browser: Some(AccountsBrowser::Chrome), ..Default::default() };
        let id = server.create_as(json!({ "cwd": world.a(), "text": "/tz-arcade" }), started).await.id;
        assert!(server.process(0).launch.chrome);
        assert_eq!(server.find(&id).accounts_browser, Some(AccountsBrowser::Chrome));
        server.manager.shutdown().await;
    })
    .await;
}

/// a trigger's run starts without what its trigger restricts, after a restart and in a duplicate too
#[tokio::test(start_paused = true)]
async fn a_trigger_run_keeps_its_restrictions() {
    local(async {
        let world = World::new();
        let restrict = json!({ "plugins": ["*"], "mcpServers": ["github"], "claudeMd": ["/tmp/work/CLAUDE.md"], "skills": ["deploy"], "autoMemoryOff": true });
        let started = |id: &str, restrict: Value| Started {
            trigger: Some(TriggerTag { id: id.into(), name: "Lean".into(), role: None }),
            restrict: Some(serde_json::from_value(restrict).unwrap()),
            ..Default::default()
        };
        let launched = |process: Rc<FakeProcess>| process.launch.restrict.clone().map(|restrict| serde_json::to_value(restrict).unwrap());
        let first = world.server();
        first.init().await;
        let id = first.create_as(json!({ "cwd": world.a(), "text": "go" }), started("t1", restrict.clone())).await.id;
        let nothing = json!({ "plugins": [], "mcpServers": [], "claudeMd": [], "skills": [], "autoMemoryOff": false });
        let plain = first.create_as(json!({ "cwd": world.a(), "text": "go" }), started("t2", nothing)).await.id;
        assert_eq!(launched(first.process(0)), Some(restrict.clone()));
        assert_eq!(launched(first.process(1)), None, "nothing restricted, nothing kept");
        assert_eq!(first.find(&plain).restrict, None);
        first.process(0).feed("simple-turn");
        let copy = first.manager.duplicate(&id, None, false).await.unwrap();
        assert_eq!(serde_json::to_value(first.find(&copy.id).restrict).unwrap(), restrict);
        first.manager.shutdown().await;
        let second = world.server();
        second.init().await;
        assert_eq!(serde_json::to_value(second.find(&id).restrict).unwrap(), restrict, "kept in sessions.json");
        second.send(&id, "again");
        assert_eq!(launched(second.process(0)), Some(restrict));
        second.manager.shutdown().await;
    })
    .await;
}

/// the setting switches the sessions without a choice of their own, one at work once its turn is over
#[tokio::test(start_paused = true)]
async fn the_setting_switches_the_sessions_without_a_choice() {
    local(async {
        let world = World::new();
        let server = world.server();
        by_choice(&server);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "bonjour" })).await.id;
        setting(&server, AccountsBrowser::Chrome);
        server.manager.accounts_browser_changed();
        assert_eq!(server.process(0).stop_calls.borrow().len(), 0, "at work: not yet");
        server.turn(0, &id);
        assert_eq!(server.process(0).stop_calls.borrow().len(), 1, "released at the end of its turn");
        server.send(&id, "encore");
        assert!(server.process(1).launch.chrome);
        server.manager.accounts_browser_changed();
        assert_eq!(server.process(1).stop_calls.borrow().len(), 0, "already launched with it: nothing to do");
        server.manager.shutdown().await;
    })
    .await;
}

/// shows the page its agent last had in the user’s Chrome, with the last screenshot it took there
#[tokio::test(start_paused = true)]
async fn shows_the_page_of_the_users_chrome() {
    local(async {
        let world = World::new();
        let server = world.server();
        by_choice(&server);
        setting(&server, AccountsBrowser::Chrome);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "ouvre example.com" })).await.id;
        assert!(server.find(&id).chrome.is_none());
        server.process(0).feed("chrome-turn");
        let seen = server.find(&id).chrome.expect("a page");
        assert_eq!(seen.url, "https://example.com/");
        assert_eq!(seen.title, "Example Domain");
        let picture = seen.picture.expect("a picture");
        assert!(is_attachment_name(&picture.name), "{}", picture.name);
        assert_eq!(picture.url, "https://example.com/");
        server.manager.shutdown().await;
    })
    .await;
}

/// a conversation switched over is told once its process has it, and told again when switched back
#[tokio::test(start_paused = true)]
async fn a_switched_conversation_is_told_once_its_process_has_it() {
    local(async {
        let world = World::new();
        let server = world.server();
        by_choice(&server);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "bonjour" })).await.id;
        server.turn(0, &id);
        setting(&server, AccountsBrowser::Chrome);
        server.send(&id, "encore");
        assert_eq!(server.process(0).last_sent(), "encore", "its process still has the shared browser");
        server.turn(0, &id);
        server.process(0).exit(Some(0), None, "");
        server.send(&id, "tu vois GA4 ?");
        assert!(server.process(1).launch.chrome);
        let sent = server.process(1).last_sent();
        assert!(switched(&sent) && sent.ends_with("tu vois GA4 ?"), "{sent}");
        assert!(server.find(&id).told_chrome);
        assert!(!server.find(&id).told_shared_browser);
        server.turn(1, &id);
        server.process(1).exit(Some(0), None, "");
        setting(&server, AccountsBrowser::Shared);
        server.send(&id, "et GTM ?");
        let sent = server.process(2).last_sent();
        assert!(sent.contains("navigateur partagé") && sent.ends_with("et GTM ?"), "{sent}");
        assert!(!server.find(&id).told_chrome);
        server.manager.shutdown().await;
    })
    .await;
}

/// turns it on for a new session when the setting is on, and only then
#[tokio::test(start_paused = true)]
async fn remote_control_by_default_only_when_set() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let off = server.create(json!({ "cwd": world.a(), "text": "bonjour" })).await.id;
        assert!(server.find(&off).remote.is_none());
        server.deps.remote_by_default.set(true);
        let asked = server.create(json!({ "cwd": world.a(), "text": "bonjour" })).await.id;
        wait(1).await;
        assert_eq!(server.find(&asked).remote.map(|remote| remote.url).as_deref(), Some("https://claude.ai/code/session_test"));
        let asked = server.process(1).controls.borrow().iter().filter(|control| control["subtype"] == "remote_control").count();
        assert_eq!(asked, 1);
        server.manager.shutdown().await;
    })
    .await;
}

/// leaves two live slots for the sessions without it
#[tokio::test(start_paused = true)]
async fn remote_control_leaves_two_slots() {
    local(async {
        let world = World::new();
        let server = world.server_with(4);
        server.deps.remote_by_default.set(true);
        server.init().await;
        let mut ids = Vec::new();
        for _ in 0..3 {
            ids.push(server.create(json!({ "cwd": world.a() })).await.id);
            wait(1).await;
        }
        assert_eq!(ids.iter().map(|id| server.find(id).remote.is_some()).collect::<Vec<_>>(), [true, true, false]);
        server.manager.shutdown().await;
    })
    .await;
}

/// releases the waiting sessions on an older Claude Code, so that their next message starts the one installed
#[tokio::test(start_paused = true)]
async fn releases_the_sessions_on_an_older_claude_code() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let waiting = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        let working = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        for (index, id) in [&waiting, &working].into_iter().enumerate() {
            let mut line = init(id);
            line["claude_code_version"] = json!("2.1.304");
            server.process(index).emit(line);
        }
        server.process(0).emit(result("Hello"));
        assert_eq!(server.find(&waiting).claude_version.as_deref(), Some("2.1.304"));
        assert_eq!(server.manager.release_outdated("2.1.304"), 0, "already on it");
        assert_eq!(server.manager.release_outdated("2.1.305"), 1, "the one at work keeps going");
        assert_eq!(*server.process(0).stop_calls.borrow(), [2000]);
        assert!(server.process(1).stop_calls.borrow().is_empty());
        server.manager.shutdown().await;
    })
    .await;
}

/// Compacts the long conversations left alone, one at a time, the one left alone the longest first.
#[tokio::test(start_paused = true)]
async fn compacts_one_long_conversation_at_a_time() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let first = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        let second = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        for (index, id) in [&first, &second].into_iter().enumerate() {
            server.turn(index, id);
            let session = server.manager.session(id).unwrap();
            session.recall_context(shared::types::ContextFill { used: shared::types::Num(150_000.0), max: shared::types::Num(200_000.0) });
        }
        let sent = |index: usize| server.process(index).sent().len();
        server.manager.compact_idle(0.0);
        server.manager.compact_idle(60.0);
        assert_eq!((sent(0), sent(1)), (1, 1), "never when off, nor before its time");
        server.manager.compact_idle(0.000_001);
        wait(10).await;
        server.manager.compact_idle(0.000_001);
        assert_eq!((sent(0), sent(1)), (2, 1), "one at a time");
        assert_eq!(server.process(0).last_sent(), st().prompt.idle_compact);
        server.manager.shutdown().await;
    })
    .await;
}

/// The launches of a session that has the Mac apps on, or off.
fn with_computer(server: &Server) {
    *server.deps.browsers.borrow_mut() = Some(Rc::new(|_: &str, _: AccountsBrowser| BrowserLaunch { mcp_config: Some(OWN.to_owned()), ..Default::default() }));
    server.deps.computer.borrow_mut().1 = Some(r#"{"mcpServers":{"computer":{}}}"#.to_owned());
}

fn switch(server: &Server, id: &str, on: bool) {
    let mut computer = server.deps.computer.borrow_mut();
    if on {
        computer.0.insert(id.to_owned());
    } else {
        computer.0.remove(id);
    }
}

fn servers(process: &FakeProcess) -> Vec<String> {
    let config: Value = serde_json::from_str(process.launch.mcp_config.as_deref().unwrap_or("{}")).unwrap();
    config["mcpServers"].as_object().map(|servers| servers.keys().cloned().collect()).unwrap_or_default()
}

fn asks_nothing(process: &FakeProcess) -> bool {
    process.launch.allowed_tools.iter().any(|tool| tool == "mcp__computer")
}

/// are not in the launch of a session that has them off
#[tokio::test(start_paused = true)]
async fn the_mac_apps_are_not_in_a_launch_that_has_them_off() {
    local(async {
        let world = World::new();
        let server = world.server();
        with_computer(&server);
        server.init().await;
        server.create(json!({ "cwd": world.a(), "text": "bonjour" })).await;
        assert_eq!(servers(&server.process(0)), ["playwright"]);
        assert!(!asks_nothing(&server.process(0)));
        server.manager.shutdown().await;
    })
    .await;
}

/// turned on while it waits, release its process: the next message launches with them, their tools asking nothing
#[tokio::test(start_paused = true)]
async fn the_mac_apps_turned_on_while_it_waits() {
    local(async {
        let world = World::new();
        let server = world.server();
        with_computer(&server);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "bonjour" })).await.id;
        server.turn(0, &id);
        switch(&server, &id, true);
        server.manager.computer_changed(&id);
        assert_eq!(server.process(0).stop_calls.borrow().len(), 1);
        server.send(&id, "ouvre TextEdit");
        assert_eq!(servers(&server.process(1)), ["computer", "playwright"].map(str::to_owned).into_iter().rev().collect::<Vec<_>>());
        assert!(asks_nothing(&server.process(1)));
        server.turn(1, &id);
        server.manager.computer_changed(&id);
        assert_eq!(server.process(1).stop_calls.borrow().len(), 0, "nothing changed");
        switch(&server, &id, false);
        server.manager.computer_changed(&id);
        assert_eq!(server.process(1).stop_calls.borrow().len(), 1);
        server.manager.shutdown().await;
    })
    .await;
}

/// turned on during a turn, wait for its end
#[tokio::test(start_paused = true)]
async fn the_mac_apps_wait_for_the_end_of_a_turn() {
    local(async {
        let world = World::new();
        let server = world.server();
        with_computer(&server);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "bonjour" })).await.id;
        switch(&server, &id, true);
        server.manager.computer_changed(&id);
        assert_eq!(server.process(0).stop_calls.borrow().len(), 0);
        server.turn(0, &id);
        assert_eq!(server.process(0).stop_calls.borrow().len(), 1);
        server.manager.shutdown().await;
    })
    .await;
}

/// do not go to a duplicate
#[tokio::test(start_paused = true)]
async fn the_mac_apps_do_not_go_to_a_duplicate() {
    local(async {
        let world = World::new();
        let server = world.server();
        with_computer(&server);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "bonjour" })).await.id;
        server.turn(0, &id);
        switch(&server, &id, true);
        let copy = server.manager.duplicate(&id, Some("Bob"), false).await.unwrap();
        server.send(&copy.id, "encore");
        assert_eq!(servers(&server.last_process()), ["playwright"]);
        server.manager.shutdown().await;
    })
    .await;
}
