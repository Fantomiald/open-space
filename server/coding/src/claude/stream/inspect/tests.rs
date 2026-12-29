use serde_json::json;
use shared::types::{McpSource, McpState, Num, QuotaWindow, UsageLimit, UsageLimitKind};

use super::*;
use crate::base::fixture;
use crate::base::json::{Value, parse, stringify};
use crate::usage::record::parse_time;

fn inspected() -> Value {
    parse(&std::fs::read_to_string(fixture("inspect.json")).unwrap()).unwrap()
}

fn written(value: &impl serde::Serialize) -> Value {
    parse(&stringify(value)).unwrap()
}

/// reads the MCP servers: state, where they are set up, transport, tools, error; a server without a name is left out
#[test]
fn reads_the_mcp_servers() {
    let servers = parse_mcp_servers(&inspected()["mcp_status"]);
    assert_eq!(servers.len(), 7);
    assert_eq!(written(&servers[0]), json!({ "name": "plugin:context7:context7", "state": "needs-auth", "source": "plugin", "transport": "http", "tools": 0 }));
    assert_eq!(written(&servers[1]), json!({ "name": "billing", "state": "connected", "source": "user", "transport": "http", "tools": 2 }));
    assert_eq!(servers[3].error.as_deref(), Some("Server rejected the configured Authorization header (HTTP 401)."));
    let states: Vec<&str> = servers.iter().map(|server| server.state.as_str()).collect();
    assert_eq!(states, ["needs-auth", "connected", "connected", "failed", "disabled", "pending", "needs-auth"]);
    assert_eq!(servers[6].source, McpSource::Claudeai);
    let odd = parse_mcp_servers(&json!({ "mcpServers": [{ "name": "a", "status": "odd", "source": "odd" }] }));
    assert_eq!((&odd[0].state, &odd[0].source), (&McpState::Failed, &McpSource::Unsorted));
}

/// reads the context window: what fills it, the memory files and when it is summarized
#[test]
fn reads_the_context_window() {
    let mut fixture = inspected();
    let usage = parse_context_usage(&fixture["get_context_usage"]);
    assert_eq!((usage.used.0, usage.max.0, usage.model.as_str()), (24373.0, 1_000_000.0, "claude-haiku-5-5"));
    let deferred = usage.categories.iter().find(|category| category.name == "MCP tools (deferred)").unwrap();
    assert_eq!(written(deferred), json!({ "name": "MCP tools (deferred)", "tokens": 226071, "kind": "deferred" }));
    assert_eq!(written(&usage.memory_files[1]), json!({ "path": "/Users/me/projects/app/CLAUDE.md", "kind": "Project", "tokens": 964 }));
    assert_eq!(usage.auto_compact_at, Some(Num(967_000.0)));
    fixture["get_context_usage"]["isAutoCompactEnabled"] = json!(false);
    assert_eq!(parse_context_usage(&fixture["get_context_usage"]).auto_compact_at, None);
}

/// reads the plan usage: its limits, this session, and what weighed on them this week
#[test]
fn reads_the_plan_usage() {
    let report = parse_usage_report(&inspected()["get_usage"]);
    assert_eq!(report.plan, "max");
    let limits: Vec<_> = report.limits.iter().map(|limit| (limit.kind.as_str(), limit.model.as_deref(), limit.percent.0)).collect();
    assert_eq!(limits, [("session", None, 33.0), ("weekly", None, 48.0), ("weeklyModel", Some("Fable"), 0.0)]);
    assert_eq!(report.limits[0].resets_at, parse_time("2026-10-17T18:20:00.210222+00:00").map(|at| Num(at as f64)));
    assert_eq!(written(&report.session), json!({ "costUsd": 0.4213, "durationMs": 9_253_000, "apiMs": 61000, "linesAdded": 120, "linesRemoved": 31 }));
    assert_eq!(written(&report.week.unwrap().agents), json!([{ "name": "general-purpose", "percent": 10 }]), "nothing at 0 %");
    assert!(parse_usage_report(&json!({})).week.is_none());
}

/// gives the header's windows from the plan usage, a model's own weekly limit (Fable) included
#[test]
fn gives_the_headers_windows() {
    let quota = quota_from_usage(&parse_usage_report(&inspected()["get_usage"])).unwrap();
    let windows: Vec<_> = quota.windows.iter().map(|window| (window.name.as_str(), window.utilization.0)).collect();
    assert_eq!(windows, [("five_hour", 0.33), ("seven_day", 0.48), ("seven_day_fable", 0.0)]);
    assert_eq!(quota.five_hour, Some(Num(0.33)));
    let resets = parse_time("2026-10-17T18:20:00.210222+00:00").unwrap() as f64;
    assert_eq!(quota.resets_at, Some(Num((resets / 1000.0).round())), "in seconds, like rate_limit_event");
    assert_eq!(quota_from_usage(&parse_usage_report(&json!({}))), None, "no limits (an API key): nothing to show");
    let mut week_only = parse_usage_report(&json!({}));
    week_only.limits = vec![UsageLimit { kind: UsageLimitKind::Weekly, model: None, percent: Num(4.0), resets_at: Some(Num(1_797_840_000_000.0)) }];
    let only = quota_from_usage(&week_only).unwrap();
    let window = QuotaWindow { name: "seven_day".into(), utilization: Num(0.04), resets_at: Some(Num(1_797_840_000.0)) };
    assert_eq!((only.five_hour, only.resets_at, only.windows), (None, None, vec![window]), "a plan with only the week");
}
