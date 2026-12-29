//! What the session panel's own views show (/mcp, /context, /usage), from Claude Code's answers to the control requests
//! mcp_status, get_context_usage and get_usage.

use shared::lists::js;
use shared::types::{
    ContextCategory, ContextKind, ContextUsage, McpServer, McpSource, McpState, MemoryFile, Num, Quota, QuotaWindow, UsageLimit, UsageLimitKind, UsageReport, UsageSession,
    UsageShare, UsageWeek,
};

use crate::base::json::{Value, as_array, as_json, as_number, as_string};
use crate::usage::record::parse_time;

fn string(value: &Value) -> String {
    as_string(value, "").to_owned()
}

fn number(value: &Value) -> Num {
    Num(as_number(value, 0.0))
}

pub fn parse_mcp_servers(response: &Value) -> Vec<McpServer> {
    as_array(&response["mcpServers"])
        .iter()
        .filter(|server| !as_string(&server["name"], "").is_empty())
        .map(|server| {
            // a plugin's server says so in its source, its scope is "dynamic"
            let source = as_string(&server["source"], "");
            let source = if source.is_empty() { as_string(&server["scope"], "") } else { source };
            let error = js::head(as_string(&server["error"], ""), 500);
            McpServer {
                name: string(&server["name"]),
                state: match McpState::from(as_string(&server["status"], "")) {
                    McpState::Other(_) => McpState::Failed,
                    state => state,
                },
                source: match McpSource::from(source) {
                    McpSource::Other(_) => McpSource::Unsorted,
                    source => source,
                },
                transport: string(&server["config"]["type"]),
                tools: Num(as_array(&server["tools"]).len() as f64),
                error: (!error.is_empty()).then_some(error),
            }
        })
        .collect()
}

pub fn parse_context_usage(response: &Value) -> ContextUsage {
    let categories = as_array(&response["categories"])
        .iter()
        .map(|category| ContextCategory {
            name: string(&category["name"]),
            tokens: number(&category["tokens"]),
            kind: match ContextKind::from(as_string(&category["kind"], "")) {
                ContextKind::Other(_) => ContextKind::Used,
                kind => kind,
            },
        })
        .filter(|category| !category.name.is_empty())
        .collect();
    let memory_files = as_array(&response["memoryFiles"])
        .iter()
        .map(|file| MemoryFile { path: string(&file["path"]), kind: string(&file["type"]), tokens: number(&file["tokens"]) })
        .filter(|file| !file.path.is_empty())
        .collect();
    let threshold = as_number(&response["autoCompactThreshold"], 0.0);
    ContextUsage {
        model: string(&response["model"]),
        used: number(&response["totalTokens"]),
        max: number(&response["maxTokens"]),
        categories,
        memory_files,
        auto_compact_at: (response["isAutoCompactEnabled"] != false && threshold != 0.0).then_some(Num(threshold)),
    }
}

fn shares(items: &Value) -> Vec<UsageShare> {
    as_array(items)
        .iter()
        .map(|item| UsageShare { name: string(&item["name"]), percent: number(&item["pct"]) })
        .filter(|item| !item.name.is_empty() && item.percent.0 > 0.0)
        .collect()
}

pub fn parse_usage_report(response: &Value) -> UsageReport {
    // the limits as Claude Code's /usage lists them (rate_limits also holds each raw window, under internal names)
    let limits = as_array(&response["rate_limits"]["limits"])
        .iter()
        .map(|limit| {
            let model = string(&limit["scope"]["model"]["display_name"]);
            UsageLimit {
                kind: match as_string(&limit["kind"], "") {
                    "session" => UsageLimitKind::Session,
                    "weekly_all" => UsageLimitKind::Weekly,
                    "weekly_scoped" => UsageLimitKind::WeeklyModel,
                    _ => UsageLimitKind::Unsorted,
                },
                model: (!model.is_empty()).then_some(model),
                percent: Num(as_number(&limit["percent"], 0.0).clamp(0.0, 100.0)),
                resets_at: parse_time(as_string(&limit["resets_at"], "")).map(|at| Num(at as f64)),
            }
        })
        .collect();
    let session = &response["session"];
    let week = &response["behaviors"]["week"];
    UsageReport {
        plan: string(&response["subscription_type"]),
        limits,
        session: UsageSession {
            cost_usd: number(&session["total_cost_usd"]),
            duration_ms: number(&session["total_duration_ms"]),
            api_ms: number(&session["total_api_duration_ms"]),
            lines_added: number(&session["total_lines_added"]),
            lines_removed: number(&session["total_lines_removed"]),
        },
        week: (!as_json(week).is_empty()).then(|| UsageWeek {
            requests: number(&week["request_count"]),
            sessions: number(&week["session_count"]),
            skills: shares(&week["skills"]),
            agents: shares(&week["agents"]),
            mcp_servers: shares(&week["mcp_servers"]),
        }),
    }
}

/// The header's usage windows, the five-hour one apart; None without any (shared/protocol.ts).
pub fn quota_of(windows: Vec<QuotaWindow>) -> Option<Quota> {
    if windows.is_empty() {
        return None;
    }
    let five_hour = windows.iter().find(|window| window.name == "five_hour");
    Some(Quota { five_hour: five_hour.map(|window| window.utilization), resets_at: five_hour.and_then(|window| window.resets_at), windows, seen_at: None })
}

/// `name.toLowerCase().replace(/\W+/g, '_')`.
fn window_name(model: &str) -> String {
    let words: String = model.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { ' ' }).collect();
    let mut name = String::from("seven_day_");
    let mut gap = false;
    for c in words.chars() {
        if c != ' ' {
            name.push(c);
        } else if !gap {
            name.push('_');
        }
        gap = c == ' ';
    }
    name
}

/// The header's usage windows from a /usage report: the session and weekly limits, and each model's own weekly limit
/// (Fable) as "seven_day_<model>".
pub fn quota_from_usage(report: &UsageReport) -> Option<Quota> {
    let windows = report
        .limits
        .iter()
        .filter_map(|limit| {
            let name = match (&limit.kind, &limit.model) {
                (UsageLimitKind::WeeklyModel, Some(model)) => window_name(model),
                (UsageLimitKind::Session, _) => "five_hour".to_owned(),
                (UsageLimitKind::Weekly, _) => "seven_day".to_owned(),
                _ => return None,
            };
            Some(QuotaWindow { name, utilization: Num(limit.percent.0 / 100.0), resets_at: limit.resets_at.map(|at| Num(js::round(at.0 / 1000.0))) })
        })
        .collect();
    quota_of(windows)
}

#[cfg(test)]
mod tests;
