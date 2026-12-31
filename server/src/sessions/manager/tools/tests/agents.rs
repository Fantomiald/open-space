//! Sessions on another agent than Claude Code.

use std::rc::Rc;

use serde_json::{Value, json};
use shared::types::{AccountsBrowser, InspectView, McpAction, SlashCommand, TriggerTag};

use super::*;
use crate::i18n::st;

const OPEN_SPACE: &str = r#"{"mcpServers":{"open-space":{"url":"https://h/mcp/s/k"}}}"#;
const BOTH: &str = r#"{"mcpServers":{"playwright":{},"shared-browser":{}}}"#;

fn done() -> Value {
    json!({ "type": "result", "subtype": "success", "is_error": false, "result": "ok", "duration_ms": 5 })
}

fn run() -> Started {
    Started { trigger: Some(TriggerTag { id: "abcdef1234".into(), name: "Review".into(), role: None }), ..Default::default() }
}

/// a turn on an agent lands in the usage ledger with the cost it reported; a Claude turn does not
#[tokio::test(start_paused = true)]
async fn a_turn_on_an_agent_lands_in_the_ledger() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.agents(&["codex"]);
        server.init().await;
        let claude = server.create(json!({ "cwd": world.a(), "text": "Hello" })).await.id;
        server.turn(0, &claude);
        assert!(server.deps.turns.borrow().is_empty(), "Claude Code's turns are read from its transcripts");
        server.create(json!({ "cwd": world.a(), "text": "Fix the login form", "provider": "codex" })).await;
        wait(1).await;
        server.agent(0).emit(json!({ "type": "agent_usage", "used": 5000, "size": 200_000, "cost_usd": 0.4, "model": "gpt-x" }));
        server.agent(0).emit(done());
        server.agent(0).emit(done());
        let turns = server.deps.turns.borrow().clone();
        assert_eq!(turns.len(), 2);
        assert_eq!((turns[0].provider.as_str(), turns[0].project.as_str(), turns[0].cost_usd.map(|cost| cost.0)), ("codex", world.a().as_str(), Some(0.4)));
        assert_eq!(turns[1].cost_usd, None, "the cost is counted once");
        assert_eq!(turns[0].tokens, None, "no tokens when the agent said none");
        server.manager.shutdown().await;
    })
    .await;
}

/// the tokens an agent says for a turn go to the ledger with that turn only
#[tokio::test(start_paused = true)]
async fn the_tokens_of_a_turn_go_with_that_turn_only() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.agents(&["codex"]);
        server.init().await;
        server.create(json!({ "cwd": world.a(), "text": "Fix the login form", "provider": "codex" })).await;
        wait(1).await;
        server.agent(0).emit(json!({ "type": "agent_usage", "turn_input": 900, "turn_output": 100 }));
        server.agent(0).emit(done());
        server.agent(0).emit(done());
        let tokens: Vec<Option<f64>> = server.deps.turns.borrow().iter().map(|turn| turn.tokens.map(|tokens| tokens.0)).collect();
        assert_eq!(tokens, [Some(1000.0), None]);
        server.manager.shutdown().await;
    })
    .await;
}

/// without Claude Code, a session on a ready agent starts, and any other says Claude Code is missing
#[tokio::test(start_paused = true)]
async fn without_claude_code_only_a_ready_agent_starts() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.agents(&["opencode"]);
        server.deps.claude.set(false);
        server.init().await;
        let session = server.create(json!({ "cwd": world.a(), "text": "hello", "provider": "opencode" })).await;
        assert_eq!(session.provider.as_deref(), Some("opencode"));
        wait(1).await;
        assert_eq!((server.deps.agents.borrow().len(), server.processes()), (1, 0));
        for options in [
            json!({ "cwd": world.a(), "text": "hello" }),
            json!({ "cwd": world.a(), "text": "hello", "provider": "claude" }),
            json!({ "cwd": world.a(), "text": "hello", "provider": "codex" }),
            json!({ "cwd": world.a(), "text": "again", "provider": "opencode", "resumeId": "11111111-1111-4111-8111-111111111111" }),
        ] {
            let refused = server.try_create(options, Started::default()).await.unwrap_err();
            assert!(refused.contains("Claude Code"), "{refused}");
        }
        server.manager.shutdown().await;
    })
    .await;
}

/// a run named on an agent works there, its role as text, without Remote Control; missing or signed out it never starts on Claude
#[tokio::test(start_paused = true)]
async fn a_run_named_on_an_agent_works_there() {
    local(async {
        let world = World::new();
        world.write("home/.claude/agents/reviewer.md", "---\nname: reviewer\ndescription: Reviews.\n---\nYou review pull requests, nothing else.\n");
        let server = world.server();
        server.agents(&["codex"]);
        *server.deps.found.borrow_mut() = vec!["codex".into(), "gemini".into()];
        *server.deps.open_space.borrow_mut() = Some(OPEN_SPACE.to_owned());
        server.init().await;
        let started = Started { role: Some("reviewer".into()), remote: true, allowed_tools: vec!["Bash(gh pr *)".into()], provider: Some("codex".into()), ..run() };
        let session = server.create_as(json!({ "cwd": world.a(), "text": "Review the last PR", "agent": "reviewer" }), started).await;
        assert_eq!(session.provider.as_deref(), Some("codex"));
        wait(1).await;
        assert_eq!(server.processes(), 0, "never on Claude");
        let launch = server.agent_launch(0);
        assert!(launch.system_prompt.starts_with("You review pull requests, nothing else.\n\n"), "{}", launch.system_prompt);
        assert!(launch.system_prompt.contains("finish_run"), "told it is a run");
        assert_eq!(launch.open_space_url.as_deref(), Some("https://h/mcp/s/k"));
        assert_eq!(launch.session.allowed_tools, ["Bash(gh pr *)"]);
        assert!(server.agent(0).controls.borrow().is_empty(), "no Remote Control on an agent");
        for (provider, said) in [("gemini", "Gemini"), ("kimi", "installé")] {
            let refused = server.try_create(json!({ "cwd": world.a(), "text": "go" }), Started { provider: Some(provider.into()), ..run() }).await.unwrap_err();
            assert!(refused.contains(said), "{refused}");
        }
        assert_eq!(server.processes(), 0);
        server.manager.shutdown().await;
    })
    .await;
}

/// the rules and the notes go from an agent to the others only when the user shares them; Claude Code writes where the others read
#[tokio::test(start_paused = true)]
async fn the_agents_share_the_rules_and_the_notes_once_the_user_says_so() {
    local(async {
        let world = World::new();
        world.write("home/.claude/CLAUDE.md", "Speak French.");
        world.write("home/.codex/AGENTS.md", "Short answers.");
        let server = world.server();
        let notes = crate::sessions::store::conversations::project_memory(&server.deps.home.join(".claude/projects"), std::path::Path::new(&world.a()));
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(notes.join("MEMORY.md"), "- [Stop a program](stop.md)").unwrap();
        server.agents(&["codex"]);
        server.init().await;
        let kept = server.create(json!({ "cwd": world.a(), "text": "go", "provider": "codex" })).await;
        wait(1).await;
        assert!(!server.agent_launch(0).system_prompt.contains("Speak French."), "off until the user shares them");
        assert_eq!(server.manager.shared_notes(&kept.id), None);

        server.deps.share_memory.set(true);
        let told = server.create(json!({ "cwd": world.a(), "text": "go", "provider": "codex" })).await;
        wait(1).await;
        let prompt = server.agent_launch(1).system_prompt;
        assert!(prompt.contains("Speak French.") && prompt.contains("[Stop a program](stop.md)"), "{prompt}");
        assert_eq!(server.manager.shared_notes(&told.id).map(|notes| notes.folder), Some(notes.canonicalize().unwrap()));
        server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        wait(1).await;
        let claude = server.last_process().launch.clone();
        assert!(claude.shared_rules.contains("Short answers.") && !claude.shared_rules.contains("Speak French."), "{}", claude.shared_rules);
        assert_eq!(claude.memory, None, "it finds its own notes by itself");
        std::fs::remove_dir_all(&notes).unwrap();
        server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        wait(1).await;
        let own = server.last_process().launch.memory.clone().expect("told where the notes are");
        assert!(own.is_dir() && own.starts_with(server.deps.config.data_dir.join("memory")), "{}", own.display());
        assert_eq!(server.manager.shared_notes(&kept.id), None, "launched without them");
        server.deps.share_memory.set(false);
        assert_eq!(server.manager.shared_notes(&told.id), None, "taken back at once");
        server.manager.shutdown().await;
    })
    .await;
}

/// a session another one starts on an agent is strict about its modes until the user moves it, and keeps where it comes from
#[tokio::test(start_paused = true)]
async fn a_spawned_session_on_an_agent_is_strict_about_its_modes() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.agents(&["codex", "gemini"]);
        server.init().await;
        let started = Started { provider: Some("codex".into()), spawned: true, spawned_by: Some("parent".into()), ..Default::default() };
        let id = server.create_as(json!({ "cwd": world.a(), "text": "go" }), started).await.id;
        wait(1).await;
        assert!(server.agent_launch(0).strict_modes);
        server.manager.session(&id).unwrap().switch_provider("gemini", shared::types::SwitchReason::User, true);
        assert!(!server.find(&id).strict_modes, "the user chose the agent");
        let on_claude = server.create_as(json!({ "cwd": world.a() }), Started { spawned: true, spawned_by: Some("run".into()), from_run: true, ..Default::default() }).await;
        assert_eq!((on_claude.strict_modes, on_claude.from_run), (false, true));
        let by_program = server.create_as(json!({ "cwd": world.a() }), Started { provider: Some("codex".into()), spawned: true, ..Default::default() }).await;
        assert!(!by_program.strict_modes, "no caller to stay within");
        server.manager.shutdown().await;
    })
    .await;
}

/// a run on an agent the user turned off fails with that reason, never on Claude
#[tokio::test(start_paused = true)]
async fn a_run_on_an_agent_turned_off_fails() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.agents(&["codex"]);
        *server.deps.found.borrow_mut() = vec!["codex".into(), "gemini".into()];
        *server.deps.off.borrow_mut() = vec!["gemini".into()];
        server.init().await;
        let refused = server.try_create(json!({ "cwd": world.a(), "text": "go" }), Started { provider: Some("gemini".into()), ..run() }).await.unwrap_err();
        assert!(refused.contains("coupé"), "{refused}");
        assert_eq!(server.processes(), 0);
        server.manager.shutdown().await;
    })
    .await;
}

/// a session on an agent gets its browsers as under Claude, never the user's Chrome nor the testers
#[tokio::test(start_paused = true)]
async fn a_session_on_an_agent_gets_its_browsers() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.agents(&["codex"]);
        *server.deps.browsers.borrow_mut() =
            Some(Rc::new(|_: &str, _: AccountsBrowser| BrowserLaunch { chrome: true, mcp_config: Some(BOTH.to_owned()), agents: Some("{}".to_owned()) }));
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "Test the login page", "provider": "codex" })).await.id;
        wait(1).await;
        let launch = server.agent_launch(0);
        assert_eq!(launch.session.mcp_config.as_deref(), Some(BOTH));
        assert!(!launch.session.chrome);
        assert_eq!(launch.session.agents, None);
        assert!(launch.system_prompt.contains("shared-browser"));
        assert!(server.manager.has_shared_browser(&id), "the shared browser lets it in");
        server.manager.shutdown().await;
    })
    .await;
}

/// never go to a session on another agent
#[tokio::test(start_paused = true)]
async fn the_mac_apps_never_go_to_another_agent() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.agents(&["codex"]);
        *server.deps.browsers.borrow_mut() =
            Some(Rc::new(|_: &str, _: AccountsBrowser| BrowserLaunch { mcp_config: Some(r#"{"mcpServers":{"playwright":{}}}"#.to_owned()), ..Default::default() }));
        server.deps.computer.borrow_mut().1 = Some(r#"{"mcpServers":{"computer":{}}}"#.to_owned());
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "bonjour", "provider": "codex" })).await.id;
        server.deps.computer.borrow_mut().0.insert(id);
        wait(1).await;
        assert_eq!(server.agent_launch(0).session.mcp_config.as_deref(), Some(r#"{"mcpServers":{"playwright":{}}}"#));
        assert_eq!(server.manager.browser_launch(&server.manager.list()[0].id).mcp_config.as_deref(), Some(r#"{"mcpServers":{"playwright":{}}}"#), "nor once they are on");
        server.manager.shutdown().await;
    })
    .await;
}

/// an agent's commands are kept through a restart, so the "/" menu offers them before its process starts again
#[tokio::test(start_paused = true)]
async fn an_agents_commands_are_kept_through_a_restart() {
    local(async {
        let world = World::new();
        let commands = json!([{ "name": "review", "description": "Review the changes", "argumentHint": "[file]" }]);
        let session = |id: &str, provider: Value| json!({ "id": id, "name": id, "cwd": world.a(), "state": "wait", "model": "", "turns": 1, "resumable": false, "provider": provider, "commands": commands.clone() });
        world.write("data/sessions.json", &json!({ "version": 1, "commands": [], "sessions": [session("agent-1", json!("codex")), session("claude-1", Value::Null)] }).to_string());
        let server = world.server();
        server.init().await;
        let expected: Vec<SlashCommand> = serde_json::from_value(commands).unwrap();
        assert_eq!(server.find("agent-1").commands, Some(expected));
        assert_eq!(server.find("claude-1").commands, None, "a session on Claude has the folder's catalog");
        server.manager.shutdown().await;
    })
    .await;
}

/// starts on the model chosen for it, its effort and fast mode handed to the agent for its own options
#[tokio::test(start_paused = true)]
async fn starts_on_the_model_chosen_for_it() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.agents(&["codex"]);
        server.init().await;
        let session = server.create(json!({ "cwd": world.a(), "text": "go", "provider": "codex", "effort": "high", "fastMode": true, "providerModel": "gpt-own" })).await;
        assert_eq!(session.provider.as_deref(), Some("codex"));
        wait(1).await;
        let launch = server.agent_launch(0);
        assert_eq!(launch.session.model, "gpt-own");
        assert_eq!((launch.session.effort.map(|effort| effort.as_str().to_owned()), launch.session.fast_mode), (Some("high".to_owned()), true));
        assert!(launch.options.is_empty());
        server.manager.shutdown().await;
    })
    .await;
}

/// Refuses a copy, a side question, Remote Control, the inspected views and the MCP actions. The old test also moves the
/// account: that half comes with the accounts.
#[tokio::test(start_paused = true)]
async fn refuses_what_only_claude_code_does() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.agents(&["codex"]);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go", "provider": "codex" })).await.id;
        let manager = &server.manager;
        let refused = [
            manager.aside(&id, "why?", false),
            manager.remote_control(&id, true).await,
            manager.inspect(&id, InspectView::Context).await.map(|_| ()),
            manager.mcp_action(&id, "acme", McpAction::Reconnect).await.map(|_| ()),
        ];
        for refused in refused {
            assert!(refused.unwrap_err().contains("Codex ne peut pas"));
        }
        manager.shutdown().await;
    })
    .await;
}

/// refuses an aside, Remote Control, the inspected views and the MCP actions, and leaves its account alone
#[tokio::test(start_paused = true)]
async fn an_agent_has_none_of_claudes_own_actions() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.agents(&["codex"]);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "provider": "codex" })).await.id;
        let manager = &server.manager;
        let refusals = [
            manager.aside(&id, "why?", false),
            manager.remote_control(&id, true).await,
            manager.inspect(&id, InspectView::Context).await.map(drop),
            manager.mcp_action(&id, "acme", McpAction::Reconnect).await.map(drop),
        ];
        for refused in refusals {
            let said = refused.expect_err("only Claude Code does it");
            assert!(said.contains("Codex"), "{said}");
        }
        assert_eq!(manager.set_account(&id, "main", false), Ok(false));
        assert_eq!(server.processes(), 0, "nothing of it starts Claude Code");
        manager.shutdown().await;
    })
    .await;
}

/// an agent turned off takes no session: a switch waiting for it is called off, and a session on it does not start again
#[tokio::test(start_paused = true)]
async fn an_agent_turned_off_takes_no_session() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.agents(&["codex", "gemini"]);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        assert_eq!(server.manager.switch_provider(&id, "codex", shared::types::SwitchReason::User, false), Ok(true));
        assert_eq!(server.find(&id).pending_switch.map(|pending| pending.to), Some("codex".to_owned()));
        server.deps.off.borrow_mut().push("codex".to_owned());
        server.turn(0, &id);
        wait(1).await;
        let session = server.find(&id);
        assert_eq!((session.pending_switch, session.provider), (None, None));
        let told = format!("{:?}", server.messages());
        assert!(told.contains(&(st().sessions.provider_off)("Codex")), "{told}");
        let other = server.create(json!({ "cwd": world.a(), "text": "hello", "provider": "gemini" })).await.id;
        wait(1).await;
        server.agent(0).emit(done());
        server.agent(0).exit(Some(0), None, "");
        server.deps.off.borrow_mut().push("gemini".to_owned());
        let refused = server.manager.send(&other, "again", Vec::new(), Vec::new(), false);
        assert_eq!(refused, Err((st().sessions.provider_off)("Gemini")));
        assert_eq!(server.deps.agents.borrow().len(), 1);
        server.manager.shutdown().await;
    })
    .await;
}
