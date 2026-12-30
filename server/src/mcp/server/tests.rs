use std::rc::Rc;
use std::time::Duration;

use futures_util::{FutureExt, future::LocalBoxFuture};
use serde_json::{Value, json};
use shared::types::PermissionMode;

use super::fake::{FakeApi, session};
use super::*;

/// The tools of the two folders as the server sees them: `echo` answers, `break` fails as a method that throws.
struct Group;

impl ToolGroup for Group {
    fn call<'a>(&'a self, call: ToolCall<'a>) -> Option<LocalBoxFuture<'a, ToolResult>> {
        match call.name {
            "list_triggers" => Some(async move { Ok(text(format!("echo {} {}", call.name, Value::Object(call.args.clone())))) }.boxed_local()),
            "notify" => Some(async move { call.api.interrupt("s1").and(Err("the chat is gone".to_owned())) }.boxed_local()),
            // a call that runs another, approved (with_approval)
            "with_approval" => Some(async move { call.server.call_tool(call.caller, "list_triggers", call.args, true).await }.boxed_local()),
            _ => None,
        }
    }
}

fn server(api: &Rc<FakeApi>) -> McpServer {
    McpServer::new(api.clone(), vec![Box::new(Group)], "1.0.0".into())
}

fn made() -> (Rc<FakeApi>, McpServer) {
    let api = Rc::new(FakeApi::default());
    let server = server(&api);
    (api, server)
}

fn me() -> Caller {
    Caller::Session("s1".into())
}

fn bot() -> Caller {
    Caller::Messenger("bot00001".into())
}

async fn post(server: &McpServer, caller: &Caller, body: Value) -> McpReply {
    server.handle(caller, &body.to_string()).await
}

async fn rpc(server: &McpServer, caller: &Caller, method: &str, params: Value) -> McpReply {
    post(server, caller, json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })).await
}

async fn result(server: &McpServer, caller: &Caller, method: &str, params: Value) -> Value {
    rpc(server, caller, method, params).await.json.unwrap()["result"].clone()
}

async fn tool(server: &McpServer, caller: &Caller, name: &str, args: Value) -> (String, bool) {
    let given = result(server, caller, "tools/call", json!({ "name": name, "arguments": args })).await;
    (given["content"][0]["text"].as_str().unwrap().to_owned(), given["isError"] == true)
}

async fn listed(server: &McpServer, caller: &Caller) -> Vec<Value> {
    result(server, caller, "tools/list", json!({})).await["tools"].as_array().unwrap().clone()
}

async fn names(server: &McpServer, caller: &Caller) -> Vec<String> {
    listed(server, caller).await.iter().map(|tool| tool["name"].as_str().unwrap().to_owned()).collect()
}

/// A list of contract/mcp/, as contract/mcp.test.ts compares it.
fn reference(name: &str) -> Value {
    let file = format!("{}/../contract/mcp/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

#[tokio::test]
async fn lists_each_caller_the_tools_of_the_contract_word_for_word() {
    let (api, server) = made();
    api.workers.borrow_mut().push("opencode".into());
    // recorded on a Mac, where the session may have its apps
    api.mac_offered.borrow_mut().push("s1".into());
    for (caller, name) in [(me(), "tools-session"), (Caller::External, "tools-external"), (bot(), "tools-messenger")] {
        assert_eq!(result(&server, &caller, "tools/list", json!({})).await, reference(name), "{name}");
    }
    *api.sessions.borrow_mut() = vec![session(json!({ "provider": "opencode" }))];
    assert_eq!(result(&server, &me(), "tools/list", json!({})).await, reference("tools-short"));
}

/// speaks MCP: initialize, tools/list, notifications without an answer, unknown methods
#[tokio::test]
async fn speaks_mcp() {
    let (_, server) = made();
    let instructions = "Drives Snowkite, the app the sessions run in: triggers (sessions started on a schedule or by a webhook), new sessions, here or on a linked computer, messages between sessions, forks and rewinds, the crew, the mods and their dashboards, the Mac's apps and the tools to connect, the pull requests a session links, and how Snowkite looks (themes, wallpaper, banner) with a few settings.";
    for (wanted, given) in
        [(json!("2025-03-26"), "2025-03-26"), (json!("2024-11-05"), "2024-11-05"), (json!("2099-01-01"), "2025-06-18"), (Value::Null, "2025-06-18"), (json!(3), "2025-06-18")]
    {
        let answer = result(&server, &me(), "initialize", json!({ "protocolVersion": wanted })).await;
        assert_eq!(
            answer,
            json!({ "protocolVersion": given, "capabilities": { "tools": { "listChanged": false } }, "serverInfo": { "name": "open-space", "version": "1.0.0" }, "instructions": instructions })
        );
    }
    assert_eq!(result(&server, &me(), "ping", Value::Null).await, json!({}));

    let answered = |reply: McpReply| (reply.status, reply.json);
    let error = |id: Value, code: i32, message: &str| Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }));
    let notification = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let ping = json!({ "jsonrpc": "2.0", "id": "a", "method": "ping" });
    let pong = json!({ "jsonrpc": "2.0", "id": "a", "result": {} });
    assert_eq!(answered(post(&server, &me(), notification.clone()).await), (202, None));
    let batch = json!([ping, notification, { "jsonrpc": "2.0", "id": "b", "method": "resources/list" }]);
    let both = json!([pong, error(json!("b"), -32601, "Method not found: resources/list")]);
    assert_eq!(answered(post(&server, &me(), batch).await), (200, Some(both)));
    assert_eq!(answered(post(&server, &me(), json!([notification, notification])).await), (202, None));
    assert_eq!(answered(post(&server, &me(), json!([])).await), (202, None));
    for broken in [r#"{"jsonrpc":"#, ""] {
        assert_eq!(answered(server.handle(&me(), broken).await), (400, error(Value::Null, -32700, "Parse error")));
    }
    for (body, id) in [(json!("ping"), Value::Null), (json!({ "id": 3, "method": "ping" }), json!(3)), (json!({ "jsonrpc": "2.0", "id": 4 }), json!(4))] {
        assert_eq!(answered(post(&server, &me(), body).await), (200, error(id, -32600, "Invalid request")));
    }
    // an id of null is an id: it is answered
    let null = json!({ "jsonrpc": "2.0", "id": null, "method": "ping" });
    assert_eq!(answered(post(&server, &me(), null).await), (200, Some(json!({ "jsonrpc": "2.0", "id": null, "result": {} }))));
}

#[tokio::test]
async fn runs_the_tool_of_a_group_and_answers_what_it_throws_as_an_error() {
    let (api, server) = made();
    assert_eq!(tool(&server, &me(), "list_triggers", json!({ "name": "x" })).await, (r#"echo list_triggers {"name":"x"}"#.to_owned(), false));
    assert_eq!(tool(&server, &me(), "with_approval", json!({})).await, ("echo list_triggers {}".to_owned(), false));
    assert_eq!(tool(&server, &me(), "notify", json!({})).await, ("the chat is gone".to_owned(), true));
    assert_eq!(*api.done.borrow(), ["stop s1"]);
    // no arguments, or ones that are no object, are no arguments
    for params in [json!({ "name": "list_triggers" }), json!({ "name": "list_triggers", "arguments": [1] })] {
        assert_eq!(result(&server, &me(), "tools/call", params).await["content"][0]["text"], "echo list_triggers {}");
    }
}

#[tokio::test]
async fn never_runs_a_tool_the_caller_is_not_given() {
    let (api, server) = made();
    let unknown = |name: &str| (format!("Outil inconnu: {name}"), true);
    for (caller, name) in
        [(me(), "answer_permission"), (me(), "send_message"), (bot(), "notify"), (Caller::External, "with_approval"), (me(), "delegate"), (me(), "nope"), (me(), "find_tools")]
    {
        assert_eq!(tool(&server, &caller, name, json!({})).await, unknown(name), "{name}");
    }
    // given, but no group answers it
    assert_eq!(tool(&server, &me(), "list_roles", json!({})).await, unknown("list_roles"));
    assert!(api.done.borrow().is_empty());
}

/// gives a messenger's agent only the tools it needs
#[test]
fn gives_a_messengers_agent_only_the_tools_it_needs() {
    let names: Vec<String> = tools_for(&bot(), &[], false, &[], Offered::default()).iter().map(|tool| tool["name"].as_str().unwrap().to_owned()).collect();
    let expected = [
        "list_triggers",
        "run_trigger",
        "create_session",
        "list_accounts",
        "switch_account",
        "list_sessions",
        "send_message",
        "stop_session",
        "rest_session",
        "set_remote",
        "send_file",
        "follow_session",
        "set_model",
        "list_pipelines",
        "launch_pipeline",
    ];
    assert_eq!(names, expected);
}

/// gives the worker tools to a session only, and only when a worker is there
#[test]
fn gives_the_worker_tools_to_a_session_only() {
    let workers = |caller: &Caller, clis: &[&str]| {
        let clis: Vec<String> = clis.iter().map(|cli| (*cli).to_owned()).collect();
        tools_for(caller, &clis, false, &[], Offered::default())
            .into_iter()
            .filter(|tool| ["delegate", "list_workers", "stop_worker"].contains(&tool["name"].as_str().unwrap()))
            .collect::<Vec<_>>()
    };
    assert!(workers(&me(), &[]).is_empty());
    let given = workers(&me(), &["codex"]);
    assert_eq!(given.iter().map(|tool| tool["name"].as_str().unwrap()).collect::<Vec<_>>(), ["delegate", "list_workers", "stop_worker"]);
    let description = given[0]["description"].as_str().unwrap();
    assert!(description.ends_with(" External agents available: Codex (codex)."), "{description}");
    // stopping one kills a process
    assert_eq!(given.iter().map(|tool| tool["annotations"]["readOnlyHint"].clone()).collect::<Vec<_>>(), [false, true, false]);
    assert!(workers(&Caller::External, &["codex"]).is_empty());
    assert!(workers(&bot(), &["codex", "gemini"]).is_empty());
}

/// lists the worker tools over MCP from what is available
#[tokio::test]
async fn lists_the_worker_tools_from_what_is_available() {
    let (api, server) = made();
    assert!(!names(&server, &me()).await.contains(&"delegate".to_owned()));
    api.workers.borrow_mut().push("gemini".into());
    assert!(names(&server, &me()).await.contains(&"delegate".to_owned()));
    assert!(tool(&server, &Caller::External, "list_workers", json!({})).await.1);
}

/// is given to a session only, and only while the settings have an agent draw
#[test]
fn gives_generate_image_to_a_session_only_while_an_agent_draws() {
    let has = |caller: &Caller, images: &[String]| tools_for(caller, &["codex".into()], false, images, Offered::default()).iter().any(|tool| tool["name"] == "generate_image");
    let images = ["codex".to_owned()];
    assert!(has(&me(), &images));
    assert!(!has(&me(), &[]));
    assert!(!has(&Caller::External, &images));
    assert!(!has(&bot(), &images));
}

// the refusals are the sessions tools' (mcp/sessions), which carry the old test's title
#[test]
fn offers_no_tool_claude_code_alone_asks_about_to_another_agent() {
    let names = |on_agent| tools_for(&me(), &[], on_agent, &[], Offered::default()).iter().map(|tool| tool["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    for asked in ["switch_browser", "keep_signed_in", "with_approval"] {
        assert!(names(false).contains(&asked.to_owned()), "{asked}");
        assert!(!names(true).contains(&asked.to_owned()), "{asked}");
    }
}

// ── the short list ──

fn short_api(provider_fields: Value) -> (Rc<FakeApi>, McpServer) {
    let (api, server) = made();
    *api.sessions.borrow_mut() = vec![session(provider_fields), session(json!({ "id": "s2", "provider": "opencode" }))];
    (api, server)
}

fn opencode() -> (Rc<FakeApi>, McpServer) {
    short_api(json!({ "provider": "opencode" }))
}

async fn find(server: &McpServer, caller: &Caller, names: Value) -> McpReply {
    let args = if names.is_null() { json!({}) } else { json!({ "names": names }) };
    rpc(server, caller, "tools/call", json!({ "name": "find_tools", "arguments": args })).await
}

fn answer_of(reply: &McpReply) -> &Value {
    &reply.json.as_ref().unwrap()["result"]
}

async fn capabilities(server: &McpServer, caller: &Caller) -> Value {
    result(server, caller, "initialize", json!({})).await["capabilities"].clone()
}

/// Whether the answer may go: polled without moving the clock.
fn settled(ready: &mut LocalBoxFuture<'static, ()>) -> bool {
    ready.now_or_never().is_some()
}

async fn pass(millis: u64) {
    tokio::time::advance(Duration::from_millis(millis)).await;
}

/// leaves every other caller the whole list, and no find_tools
#[tokio::test]
async fn leaves_every_other_caller_the_whole_list() {
    let callers = [
        ("Claude", me(), None),
        ("Codex", me(), Some("codex")),
        ("Gemini", me(), Some("gemini")),
        ("Kimi", me(), Some("kimi")),
        ("custom", me(), Some("custom")),
        ("external", Caller::External, None),
        ("bot", bot(), None),
    ];
    for (label, caller, provider) in callers {
        let (_, server) = short_api(provider.map_or_else(|| json!({}), |provider| json!({ "provider": provider })));
        let session = matches!(caller, Caller::Session(_));
        assert_eq!(listed(&server, &caller).await, tools_for(&caller, &[], session && provider.is_some(), &[], Offered::default()), "{label}");
        assert_eq!(capabilities(&server, &caller).await, json!({ "tools": { "listChanged": false } }), "{label}");
        let refused = find(&server, &caller, json!(["notify"])).await;
        assert_eq!(answer_of(&refused)["isError"], true, "{label}");
        assert!(answer_of(&refused)["content"][0]["text"].as_str().unwrap().contains("find_tools"), "{label}: find_tools is unknown");
    }
}

/// lists the tools every session uses and find_tools to OpenCode, under a fifth of the whole list
#[tokio::test]
async fn lists_the_tools_every_session_uses_and_find_tools() {
    let (_, server) = opencode();
    let short = listed(&server, &me()).await;
    let everything = tools_for(&me(), &[], true, &[], Offered::default());
    let used = [
        "rename_session",
        "tag_session",
        "move_to_section",
        "list_section",
        "set_pending",
        "show_result",
        "finish_run",
        "link_pull_request",
        "watch_pull_request",
        "unwatch_pull_request",
        "pull_request_points",
        "review_points",
    ];
    assert_eq!(short.iter().map(|tool| tool["name"].as_str().unwrap()).collect::<Vec<_>>(), [&used[..], &["find_tools"]].concat());
    assert!(json!(short).to_string().len() < json!(everything).to_string().len() / 5);
    let loader = short.last().unwrap();
    assert_eq!(loader["inputSchema"]["required"], json!(["names"]));
    assert_eq!(loader["annotations"]["readOnlyHint"], true);
    let words: Vec<&str> = loader["description"].as_str().unwrap().split(|c: char| !(c.is_alphanumeric() || c == '_')).collect();
    for tool in &everything {
        let name = tool["name"].as_str().unwrap();
        assert_eq!(words.contains(&name), !used.contains(&name), "{name}");
    }
    for never in ["switch_browser", "keep_signed_in", "use_mac_apps", "connect_tool", "answer_permission", "delegate"] {
        assert!(!words.contains(&never), "{never}");
    }
    assert_eq!(capabilities(&server, &me()).await, json!({ "tools": { "listChanged": true } }));
}

/// lists from the start what the session's trigger or pipeline allows, by its full name only
#[tokio::test]
async fn lists_from_the_start_what_the_trigger_or_pipeline_allows() {
    let allowed = ["mcp__open-space__pipeline_say", "mcp__open-space__create_session", "mcp__other__notify", "Bash(notify)"];
    let (_, server) = short_api(json!({ "provider": "opencode", "allowedTools": allowed }));
    let names = names(&server, &me()).await;
    assert!(names.contains(&"pipeline_say".to_owned()) && names.contains(&"create_session".to_owned()), "{names:?}");
    assert!(!names.contains(&"notify".to_owned()));
}

/// adds what find_tools is given, and answers once the agent has read the new list
#[tokio::test(start_paused = true)]
async fn adds_what_find_tools_is_given_and_answers_once_the_list_is_read() {
    let (_, server) = opencode();
    let reply = find(&server, &me(), json!(["delete_trigger", "list_triggers"])).await;
    assert_eq!(reply.notification, Some(json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" })));
    assert!(answer_of(&reply)["content"][0]["text"].as_str().unwrap().contains("delete_trigger, list_triggers"));
    assert_eq!(answer_of(&reply)["isError"], Value::Null);
    let mut ready = reply.ready.unwrap();
    assert!(!settled(&mut ready), "not before the list is read");
    let again = rpc(&server, &me(), "tools/list", json!({})).await;
    let tools = answer_of(&again)["tools"].as_array().unwrap();
    let whole = tools_for(&me(), &[], true, &[], Offered::default());
    for name in ["delete_trigger", "list_triggers"] {
        assert_eq!(tools.iter().find(|tool| tool["name"] == name), whole.iter().find(|tool| tool["name"] == name), "{name}");
    }
    assert!(!tools.last().unwrap()["description"].as_str().unwrap().contains("delete_trigger"));
    assert!(!settled(&mut ready), "nor before that answer is sent");
    (again.sent.unwrap())();
    // the list is on its way, not yet the agent's: it takes it in after reading it, and an answer arriving first wins
    assert!(!settled(&mut ready), "nor the moment it is sent");
    pass(499).await;
    assert!(!settled(&mut ready));
    pass(1).await;
    assert!(settled(&mut ready));
}

/// does not take a list read before the tools were added for the new one
#[tokio::test(start_paused = true)]
async fn does_not_take_a_list_read_before_for_the_new_one() {
    let (_, server) = opencode();
    let before = rpc(&server, &me(), "tools/list", json!({})).await;
    let mut ready = find(&server, &me(), json!(["notify"])).await.ready.unwrap();
    assert!(before.sent.is_none());
    pass(600).await;
    assert!(!settled(&mut ready));
}

/// answers all the same after 2 seconds when the agent does not read the list again
#[tokio::test(start_paused = true)]
async fn answers_all_the_same_after_two_seconds() {
    let (_, server) = opencode();
    let mut ready = find(&server, &me(), json!(["notify"])).await.ready.unwrap();
    // counted from the call, not from when the answer is waited for
    pass(1999).await;
    assert!(!settled(&mut ready));
    pass(1).await;
    assert!(settled(&mut ready));
}

// the connection closed before the list went out: today's callback is then never called, and only the wait ends it
#[tokio::test(start_paused = true)]
async fn waits_the_two_seconds_when_the_list_is_never_sent() {
    let (_, server) = opencode();
    let mut ready = find(&server, &me(), json!(["notify"])).await.ready.unwrap();
    drop(rpc(&server, &me(), "tools/list", json!({})).await);
    pass(1999).await;
    assert!(!settled(&mut ready));
    pass(1).await;
    assert!(settled(&mut ready));
}

/// adds nothing when nothing is new: listed already, unknown or never given to it, or no name
#[tokio::test]
async fn adds_nothing_when_nothing_is_new() {
    let (api, server) = opencode();
    let before = listed(&server, &me()).await;
    for (names, told) in [
        (json!(["set_pending"]), "set_pending"),
        (json!(["nope", "answer_permission", "switch_browser", "delegate", "find_tools"]), "nope, answer_permission, switch_browser, delegate, find_tools"),
    ] {
        let reply = find(&server, &me(), names).await;
        assert!(reply.notification.is_none() && reply.ready.is_none());
        assert!(answer_of(&reply)["content"][0]["text"].as_str().unwrap().contains(told), "{told}");
    }
    for names in [Value::Null, json!([]), json!("notify"), json!([42])] {
        let reply = find(&server, &me(), names.clone()).await;
        assert_eq!(answer_of(&reply)["isError"], true, "{names}");
        assert!(reply.notification.is_none());
    }
    assert_eq!(listed(&server, &me()).await, before);
    assert!(api.done.borrow().is_empty());
}

// as server/src/mcp/: what the session is allowed is said to be there already, listed or not
#[tokio::test]
async fn says_an_allowed_tool_is_already_there() {
    let (_, server) = short_api(json!({ "provider": "opencode", "allowedTools": ["mcp__open-space__delegate"] }));
    let reply = find(&server, &me(), json!(["delegate"])).await;
    let told = (crate::i18n::st().triggers.mcp.tools_found)(&[], &["delegate".to_owned()], &[]);
    assert_eq!(answer_of(&reply)["content"][0]["text"], told);
}

/// keeps what one session loaded out of another's list
#[tokio::test]
async fn keeps_what_one_session_loaded_out_of_anothers_list() {
    let (_, server) = opencode();
    find(&server, &me(), json!(["notify"])).await;
    assert!(names(&server, &me()).await.contains(&"notify".to_owned()));
    assert!(!names(&server, &Caller::Session("s2".into())).await.contains(&"notify".to_owned()));
}

/// offers delegate once a worker is there, naming them
#[tokio::test]
async fn offers_delegate_once_a_worker_is_there() {
    let (api, server) = opencode();
    api.workers.borrow_mut().push("codex".into());
    assert!(find(&server, &me(), json!(["delegate"])).await.notification.is_some());
    let delegate = listed(&server, &me()).await.into_iter().find(|tool| tool["name"] == "delegate").unwrap();
    assert!(delegate["description"].as_str().unwrap().contains("External agents available: Codex (codex)"));
}

#[tokio::test]
async fn runs_a_tool_not_listed_with_the_same_refusals() {
    let (api, server) = opencode();
    assert!(!tool(&server, &me(), "list_triggers", json!({})).await.1);
    assert!(tool(&server, &me(), "answer_permission", json!({ "sessionId": "s1", "requestId": "r1", "decision": "allow" })).await.1);
    assert!(api.done.borrow().is_empty());
}

// ── what the two folders of tools share ──

#[test]
fn finds_an_account_by_id_name_or_email_and_only_a_signed_in_one() {
    let accounts: Vec<shared::types::AccountInfo> = serde_json::from_value(json!([
        { "id": "", "name": "", "email": "main@example.com", "loggedIn": true, "quota": null },
        { "id": "work", "name": "Work", "email": "work@example.com", "loggedIn": true, "quota": null },
        { "id": "twin", "name": "work", "loggedIn": true, "quota": null },
    ]))
    .unwrap();
    let found = |query: Value| find_account(&accounts, Some(&query)).map(|found| (found.id, found.label));
    assert_eq!(found(json!(" Main ")), Ok((String::new(), "main@example.com".into())));
    assert_eq!(found(json!("WORK@example.com")), Ok(("work".into(), "Work".into())));
    let listed = "Accounts: main@example.com, Work (work@example.com), work";
    assert_eq!(found(json!("work")), Err(format!("Several accounts match \"work\". {listed}")));
    assert_eq!(found(json!(3)), Err(format!("No such account \"3\". {listed}")));
    assert_eq!(find_account(&accounts, None).unwrap_err(), format!("No such account \"undefined\". {listed}"));
    assert_eq!(found(json!("")), Err(format!("No such account \"\". {listed}")));
}

#[test]
fn never_gives_a_session_another_starts_a_freer_mode_than_its_own() {
    let calling = session(json!({ "permissionMode": "manual" }));
    let mode = |asked: &str, calling| spawned_mode(asked, calling, &PermissionMode::Auto);
    assert_eq!(mode("auto", Some(&calling)), "manual");
    assert_eq!(mode("plan", Some(&calling)), "plan");
    // left to the default, which is above it
    assert_eq!(mode("", Some(&calling)), "manual");
    assert_eq!(spawned_mode("", Some(&calling), &PermissionMode::Plan), "");
    // an unknown word is left for what follows to refuse, and nobody is capped from outside a session
    assert_eq!(mode("yolo", Some(&calling)), "yolo");
    assert_eq!(mode("auto", None), "auto");
}

#[test]
fn keeps_the_places_to_the_user_and_the_program() {
    let from = |fields| places_refusal(Some(&session(fields)));
    let refused = Some(crate::i18n::st().triggers.mcp.places_from_user);
    assert_eq!(from(json!({})), None);
    assert_eq!(places_refusal(None), None);
    assert_eq!(from(json!({ "trigger": { "id": "t1", "name": "Push" } })), refused);
    assert_eq!(from(json!({ "fromRun": true })), refused);
    assert_eq!(from(json!({ "team": { "runId": "r1", "teamId": "p1", "name": "App", "member": "lead" } })), refused);
}

#[test]
fn names_a_bot_by_id_name_or_username() {
    let api = FakeApi::default();
    let ids = |names: Value| bot_ids(&api, &names);
    assert_eq!(ids(json!(["bot00001", " work ", "@Work_Team_Bot"])), Ok(json!(["bot00001", "bot00001", "bot00001"])));
    assert_eq!(ids(json!("not a list")), Ok(json!("not a list")));
    assert_eq!(ids(json!(["ghost"])), Err("ghost".into()));
    assert_eq!(ids(json!([7])), Err("7".into()));
    assert_eq!(chosen_bot(&api, None), Ok("bot00001".into()));
    assert_eq!(chosen_bot(&api, Some(&json!("Work"))), Ok("bot00001".into()));
    assert!(chosen_bot(&api, Some(&json!("ghost"))).unwrap_err().contains("ghost"));
    api.bots.borrow_mut().push(Bot { id: "bot00002".into(), name: "Home".into(), username: None });
    let which = chosen_bot(&api, None).unwrap_err();
    assert!(which.contains("Work, Home"), "{which}");
    api.bots.borrow_mut().clear();
    assert_eq!(chosen_bot(&api, None), Err(crate::i18n::st().triggers.mcp.no_bot.into()));
}

// ── the keys ──

/// gives each session a key of its own, and keeps the external key private and revocable
#[test]
fn keeps_the_external_key_private_and_revocable() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("data").join("mcp-key");
    let mut key = ExternalKey::new(&file);
    assert!(key.current().is_none() && !file.exists());
    let first = key.renew().unwrap();
    assert_eq!(first.expose().len(), 43);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{}\n", first.expose()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&file), mode(file.parent().unwrap())), (0o600, 0o700));
    }
    assert_eq!(ExternalKey::new(&file).current(), Some(&first));
    let second = key.renew().unwrap();
    assert_ne!(first, second);
    assert_eq!(ExternalKey::new(&file).current(), Some(&second));
    key.disable().unwrap();
    assert!(key.current().is_none() && !file.exists());
    // already off
    key.disable().unwrap();
    for short in ["abc", "", &"a".repeat(42), &format!("{} !", "a".repeat(43))] {
        std::fs::write(&file, short).unwrap();
        assert!(ExternalKey::new(&file).current().is_none(), "{short}");
    }
    let secret = shared::types::Secret::from("secret".to_owned());
    let of = |id| crate::web::security::session_mcp_key(&secret, id);
    assert_ne!(of("s1"), of("s2"));
}

#[test]
fn gives_a_session_the_server_under_its_name() {
    let config = open_space_mcp_config("http://127.0.0.1:4848/mcp/s1/key");
    assert_eq!(serde_json::from_str::<Value>(&config).unwrap(), json!({ "mcpServers": { "open-space": { "type": "http", "url": "http://127.0.0.1:4848/mcp/s1/key" } } }));
}

/// the list is written out in tools.json: it names every logo the server takes
#[test]
fn configure_mod_offers_every_logo() {
    let catalog: Value = serde_json::from_str(include_str!("tools.json")).unwrap();
    let tool = catalog["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == "configure_mod").unwrap();
    let offered: Vec<&str> = tool["inputSchema"]["properties"]["logo"]["enum"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert_eq!(offered, [&[""][..], &shared::accounts::tools::TOOL_LOGOS[..]].concat());
}
