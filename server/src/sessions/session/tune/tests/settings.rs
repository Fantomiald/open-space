use serde_json::json;
use shared::types::{Effort, InspectView, Inspection, McpAction, PermissionMode, TuneChange};

use super::*;
use crate::agents::specs::labels::agent_label;
use crate::i18n::st;

fn change(value: serde_json::Value) -> TuneChange {
    serde_json::from_value(value).unwrap()
}

fn opus() -> Context {
    let context = Context::new();
    context.session.set().info.model = "opus".to_owned();
    context
}

/// changes the model and the effort at once, and launches with them afterwards
#[tokio::test(start_paused = true)]
async fn changes_the_model_and_the_effort_at_once() {
    local(async {
        let context = opus();
        context.send("hello");
        context.session.tune(change(json!({ "model": "sonnet", "effort": "high" }))).await.unwrap();
        let process = context.process(0);
        assert_eq!(controls(&process), [json!({ "subtype": "set_model", "model": "sonnet" }), json!({ "subtype": "apply_flag_settings", "settings": { "effortLevel": "high" } })]);
        assert_eq!((context.info().model.as_str(), context.info().effort), ("sonnet", Some(Effort::High)));
        context.session.tune(change(json!({ "model": "", "effort": "" }))).await.unwrap();
        assert_eq!(
            controls(&process)[2..],
            [json!({ "subtype": "set_model", "model": "default" }), json!({ "subtype": "apply_flag_settings", "settings": { "effortLevel": null } })]
        );
        context.session.tune(change(json!({ "effort": "max" }))).await.unwrap();
        context.session.clone().close(None).await;
        context.send("again");
        assert_eq!((context.process(1).launch.effort.clone(), context.process(1).launch.model.as_str()), (Some(Effort::Max), ""));
    })
    .await;
}

/// starts a session with the effort and ultracode chosen in the launcher
#[tokio::test(start_paused = true)]
async fn starts_with_the_effort_and_ultracode_chosen() {
    local(async {
        let context = opus();
        context.session.set().info.effort = Some(Effort::Xhigh);
        context.session.set().info.ultracode = Some(true);
        context.send("hello");
        let process = context.process(0);
        assert_eq!((process.launch.effort.clone(), process.launch.ultracode, context.info().ultracode), (Some(Effort::Xhigh), true, Some(true)));
    })
    .await;
}

/// starts in fast mode, turns it off and on at once, says why Claude Code does not serve it, and stays as it was when refused
#[tokio::test(start_paused = true)]
async fn turns_fast_mode_off_and_on() {
    local(async {
        let context = opus();
        context.session.set().info.fast_mode = Some(true);
        context.send("hello");
        let process = context.process(0);
        assert!(process.launch.fast_mode);
        let turn = |state: &str, reason: Option<&str>| {
            let mut line = result("ok");
            line["fast_mode_state"] = json!(state);
            if let Some(reason) = reason {
                line["fast_mode_disabled_reason"] = json!(reason);
            }
            process.emit(line);
        };
        let blocked = || context.info().fast_mode_blocked;
        let mut first = init("s1");
        first["fast_mode_state"] = json!("off");
        first["fast_mode_disabled_reason"] = json!("extra_usage_disabled");
        process.emit(first);
        assert_eq!(blocked().as_deref(), Some("extra_usage_disabled"));
        turn("on", None);
        assert_eq!(blocked(), None);
        turn("cooldown", None);
        assert_eq!(blocked().as_deref(), Some("cooldown"));
        context.session.tune(change(json!({ "fastMode": false }))).await.unwrap();
        assert_eq!(controls(&process).last().unwrap(), &json!({ "subtype": "apply_flag_settings", "settings": { "fastMode": false } }));
        assert_eq!((context.info().fast_mode, blocked()), (None, None), "off: nothing to explain");
        turn("off", Some("sdk_opt_in_required"));
        assert_eq!(blocked(), None);
        context.session.tune(change(json!({ "fastMode": true }))).await.unwrap();
        assert_eq!(controls(&process).last().unwrap(), &json!({ "subtype": "apply_flag_settings", "settings": { "fastMode": true } }));
        context.deps.claude.refuse("apply_flag_settings");
        assert!(context.session.tune(change(json!({ "fastMode": false }))).await.is_err());
        assert_eq!(context.info().fast_mode, Some(true));
    })
    .await;
}

/// turns ultracode on at once, launches with it afterwards, changes the permission mode, and stays off when Claude Code refuses ultracode
#[tokio::test(start_paused = true)]
async fn turns_ultracode_on_and_changes_the_mode() {
    local(async {
        let context = opus();
        context.send("hello");
        context.session.tune(change(json!({ "ultracode": true }))).await.unwrap();
        assert_eq!(controls(&context.process(0)), [json!({ "subtype": "apply_flag_settings", "settings": { "ultracode": true } })]);
        assert_eq!(context.info().ultracode, Some(true));
        context.session.clone().close(None).await;
        context.send("again");
        assert!(context.process(1).launch.ultracode);
        context.session.tune(change(json!({ "ultracode": false }))).await.unwrap();
        assert_eq!(context.info().ultracode, None);
        context.session.tune(change(json!({ "permissionMode": "plan" }))).await.unwrap();
        assert_eq!(controls(&context.process(1)).last().unwrap(), &json!({ "subtype": "set_permission_mode", "mode": "plan" }));
        assert_eq!(context.info().permission_mode, PermissionMode::Plan);
        context.deps.claude.refuse("apply_flag_settings");
        assert!(context.session.tune(change(json!({ "ultracode": true }))).await.is_err());
        assert_eq!(context.info().ultracode, None);
    })
    .await;
}

/// Claude Code settings changed in Snowkite reach a running process at once, and start none.
#[tokio::test(start_paused = true)]
async fn hands_changed_settings_to_a_running_process_only() {
    local(async {
        let context = Context::new();
        let settings = json!({ "verbose": true });
        let changes = settings.as_object().unwrap().clone();
        context.session.apply_settings(changes.clone()).await.unwrap();
        assert_eq!(context.processes(), 0);
        context.send("hello");
        context.session.apply_settings(changes).await.unwrap();
        assert_eq!(controls(&context.process(0)), [json!({ "subtype": "apply_flag_settings", "settings": settings })]);
    })
    .await;
}

/// asks a sleeping session’s Claude Code about its MCP servers, without a message, then lets the process go
#[tokio::test(start_paused = true)]
async fn asks_a_sleeping_session_about_its_mcp_servers() {
    local(async {
        let context = Context::new();
        context.deps.idle_ms.set(30);
        let view = context.session.inspect(InspectView::Mcp).await.unwrap();
        let servers = json!([{ "name": "docs", "state": "connected", "source": "project", "transport": "stdio", "tools": 1 }]);
        assert_eq!(serde_json::to_value(view).unwrap(), json!({ "view": "mcp", "servers": servers }));
        assert_eq!(context.processes(), 1);
        assert!(context.process(0).sent().is_empty());
        assert_eq!(context.session.mcp_action("docs", McpAction::Authenticate).await.unwrap().as_deref(), Some("https://auth.example.com/sign-in"));
        assert_eq!(context.session.mcp_action("docs", McpAction::Disable).await.unwrap(), None);
        assert_eq!(context.session.mcp_action("docs", McpAction::Reconnect).await.unwrap(), None);
        assert_eq!(subtypes(&context.process(0)), ["mcp_status", "mcp_authenticate", "mcp_toggle", "mcp_reconnect"]);
        assert_eq!(context.process(0).controls.borrow()[2]["enabled"], json!(false));
        wait(150).await;
        assert!(!context.process(0).alive.get(), "released once idle");
    })
    .await;
}

/// shows another provider's run at Snowkite's own list price, as Claude Code prices every answer as Claude
#[tokio::test(start_paused = true)]
async fn shows_another_providers_run_at_our_own_price() {
    local(async {
        let context = Context::sent("ping");
        context.deps.claude.reply("get_usage", json!({ "session": { "total_cost_usd": 37 } }));
        let cost = async || match context.session.inspect(InspectView::Usage).await.unwrap() {
            Inspection::Usage { report } => report.session.cost_usd.0,
            other => panic!("{other:?}"),
        };
        context.process(0).emit(answer("claude-opus-5-5", 1_000_000, 1_000_000));
        assert_eq!(cost().await, 37.0, "Claude Code's own total for Claude models");
        context.process(0).emit(answer("deepseek-flash", 1_000_000, 1_000_000));
        let peak = if shared::accounts::usage::is_deep_seek_peak(crate::base::now_ms() as f64) { 2.0 } else { 1.0 };
        assert!((cost().await - (4.0 + 20.0 + (0.15 + 0.6) * peak)).abs() < 1e-9);
    })
    .await;
}

/// a session on an agent offers that agent's commands, takes its model and mode at once, and relaunches for a mode it takes at start
#[tokio::test(start_paused = true)]
async fn a_session_on_an_agent_takes_its_model_and_mode() {
    local(async {
        let context = Context::new();
        on_codex(&context);
        context.send("Fix the login form");
        let agent = context.process(0);
        agent.emit(json!({ "type": "system", "subtype": "commands_changed", "commands": [{ "name": "review", "description": "Review the changes" }] }));
        assert_eq!(serde_json::to_value(context.info().commands).unwrap(), json!([{ "name": "review", "description": "Review the changes" }]));
        agent.emit(init("s1"));
        agent.emit(result("done"));
        context.session.tune(change(json!({ "model": "gpt-6.2-astra" }))).await.unwrap();
        assert!(context.session.tune(change(json!({ "effort": "high" }))).await.is_err(), "the effort is Claude Code's: refused");
        assert_eq!(context.info().provider_models.unwrap().get("codex").map(String::as_str), Some("gpt-6.2-astra"));
        assert_eq!(context.info().model, "", "Claude's model stays");
        assert_eq!(subtypes(&agent), ["set_model"], "nothing of the effort reached the agent");
        context.deps.claude.refuse("set_permission_mode");
        context.session.tune(change(json!({ "permissionMode": "manual" }))).await.unwrap();
        assert_eq!(context.info().permission_mode, PermissionMode::Manual);
        wait(1).await;
        assert!(!agent.alive.get());
        assert_eq!(agent.stop_calls.borrow().len(), 1, "released: the next message starts it in that mode");
    })
    .await;
}

/// a mode taken only at start, asked during a turn: a message queued meanwhile waits for the release and runs in the new mode
#[tokio::test(start_paused = true)]
async fn a_mode_taken_at_start_asked_during_a_turn() {
    local(async {
        let context = Context::new();
        context.session.set().info.permission_mode = PermissionMode::AcceptEdits;
        on_codex(&context);
        context.send("Fix the login form");
        context.process(0).emit(init("s1"));
        context.deps.claude.refuse("set_permission_mode");
        context.session.tune(change(json!({ "permissionMode": "plan" }))).await.unwrap();
        assert!(context.process(0).stop_calls.borrow().is_empty(), "at work: released at the end of its turn");
        context.send("Now the signup form");
        assert_eq!(context.queued().len(), 1);
        context.process(0).emit(result("ok"));
        wait(1).await;
        assert_eq!((context.processes(), context.process(0).stop_calls.borrow().len()), (2, 1));
        assert!(!context.process(0).sent().iter().any(|text| text.contains("signup")), "never sent to the process still in the old mode");
        assert_eq!(context.process(1).launch.permission_mode, PermissionMode::Plan);
        assert!(context.process(1).sent().iter().any(|text| text.contains("Now the signup form")));
    })
    .await;
}

/// keeps a model tuned for it apart from Claude’s, and refuses effort, fast mode and ultracode
#[tokio::test(start_paused = true)]
async fn keeps_an_agents_model_apart_from_claudes() {
    local(async {
        let context = Context::new();
        on_codex(&context);
        context.send("go");
        context.session.tune(change(json!({ "model": "gpt-next" }))).await.unwrap();
        assert_eq!(context.info().provider_models.unwrap().get("codex").map(String::as_str), Some("gpt-next"));
        assert_eq!(context.info().model, "");
        let refused = Err((st().sessions.claude_only)(&agent_label("codex")));
        for asked in [json!({ "effort": "low" }), json!({ "fastMode": true }), json!({ "ultracode": true })] {
            assert_eq!(context.session.tune(change(asked)).await, refused, "it said no effort option yet");
        }
        context.session.tune(change(json!({ "options": { "reasoning_effort": "high", "speed": "fast" } }))).await.unwrap();
        context.session.tune(change(json!({ "options": { "speed": "" } }))).await.unwrap();
        assert_eq!(
            serde_json::to_value(context.info().provider_options).unwrap(),
            json!({ "codex": { "reasoning_effort": "high" } }),
            "kept by agent; an empty value forgets the choice"
        );
    })
    .await;
}

/// An effort and fast mode are the agent's own options of those kinds when it says it has them; options are an agent's alone.
#[tokio::test(start_paused = true)]
async fn hands_an_effort_to_an_agents_own_option() {
    local(async {
        let context = Context::new();
        assert_eq!(context.session.tune(change(json!({ "options": { "speed": "fast" } }))).await, Err(st().sessions.agent_only.to_owned()));
        on_codex(&context);
        context.session.set().info.agent_options = Some(
            serde_json::from_value(json!([
                { "id": "reasoning_effort", "name": "Effort", "category": "thought_level", "current": "low", "values": [{ "id": "low", "name": "Low" }, { "id": "high", "name": "High" }] },
                { "id": "speed", "name": "Speed", "category": "speed", "current": "standard", "values": [{ "id": "standard", "name": "Standard" }, { "id": "fast", "name": "Fast" }] },
            ]))
            .unwrap(),
        );
        context.send("go");
        context.session.tune(change(json!({ "effort": "high", "fastMode": true }))).await.unwrap();
        let options = json!({ "reasoning_effort": "high", "speed": "fast" });
        assert_eq!(controls(&context.process(0)), [json!({ "subtype": "set_options", "options": options })]);
        let shown: Vec<_> = context.info().agent_options.unwrap().into_iter().map(|option| option.current).collect();
        assert_eq!(shown, ["high", "fast"], "shown at once");
        assert!(context.session.tune(change(json!({ "effort": "max" }))).await.is_err(), "a value it does not offer");
        assert_eq!(context.info().effort, None, "nothing of Claude Code's");
    })
    .await;
}
