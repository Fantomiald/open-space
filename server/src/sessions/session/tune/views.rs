//! The panel's own views, asked to Claude Code, and its MCP servers.

use serde_json::{Value, json};
use shared::types::{InspectView, Inspection, McpAction, Num};

use super::{request, text_of};
use crate::claude::stream::inspect::{parse_context_usage, parse_mcp_servers, parse_usage_report};
use crate::sessions::session::Session;

impl Session {
    /// What one of the panel's own views shows, asked to Claude Code.
    pub async fn inspect(&self, view: InspectView) -> Result<Inspection, String> {
        let process = self.live_process()?;
        let ask = async |fields: Value| process.control(request(fields)).await.map(Value::Object);
        Ok(match view {
            InspectView::Context => {
                // 'summary': from the last answer's usage and estimates, without a token-count call per category
                Inspection::Context { usage: parse_context_usage(&ask(json!({ "subtype": "get_context_usage", "detail": "summary" })).await?) }
            }
            InspectView::Usage => {
                let mut report = parse_usage_report(&ask(json!({ "subtype": "get_usage" })).await?);
                self.report_usage(&report);
                // Claude Code's total_cost_usd prices every answer as a Claude model: another provider's is Snowkite's own sum
                let inner = self.get();
                if inner.other_provider {
                    report.session.cost_usd = Num(inner.spent);
                }
                Inspection::Usage { report }
            }
            // InspectView is a word of the page's: any other one shows the servers
            _ => Inspection::Mcp { servers: parse_mcp_servers(&ask(json!({ "subtype": "mcp_status" })).await?) },
        })
    }

    /// Acts on one of the session's MCP servers. Turning one on or off is kept for the session's folder, like /mcp in the
    /// terminal. Signing in answers the page to open: Claude Code waits for the sign-in's return on localhost, then
    /// reconnects the server (checked with 2.1.302).
    pub async fn mcp_action(&self, server: &str, action: McpAction) -> Result<Option<String>, String> {
        let process = self.live_process()?;
        let fields = match action {
            McpAction::Reconnect => json!({ "subtype": "mcp_reconnect", "serverName": server }),
            McpAction::Enable | McpAction::Disable => json!({ "subtype": "mcp_toggle", "serverName": server, "enabled": action == McpAction::Enable }),
            _ => json!({ "subtype": "mcp_authenticate", "serverName": server }),
        };
        let answer = process.control(request(fields)).await?;
        Ok(Some(text_of(&answer, "authUrl")).filter(|url| action == McpAction::Authenticate && !url.is_empty()))
    }
}
