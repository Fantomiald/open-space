//! The agent's tools: the MCP server `computer` a session's agent gets while the Mac apps are on
//! for it, and, in `switch`, what the server needs around Computers. Whether an action is done is not decided here:
//! Computers judges each one against the screen.
//!
//! The key to a session's address is `web::security::computer_key`.

mod switch;
#[cfg(test)]
mod tests;

pub use switch::*;

use std::sync::LazyLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::types::ComputerApp;

use crate::base::text;

use crate::base::json::{self, Json, as_json};
use crate::base::text::trim;
use crate::i18n::st;
use crate::web::http::sides::McpReply;

use super::driver::{Button, Direction};
use super::sessions::{ClickAt, ComputerOutcome, ComputerRequest, Control, WaitingFor};

pub const COMPUTER_SERVER: &str = "computer";
/// The rule that lets the server's tools run without a permission of Claude Code: Snowkite checks each action itself.
pub const COMPUTER_TOOLS: &str = "mcp__computer";
/// The protocol versions known; another asked for gets the newest.
const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_SCROLL: u8 = 50;

pub fn computer_mcp_config(url: &str) -> String {
    json!({ "mcpServers": { COMPUTER_SERVER: { "type": "http", "url": url } } }).to_string()
}

/// The `mcpServers` of a --mcp-config, empty when it is none.
fn servers_of(config: Option<&str>) -> Json {
    let config = config.and_then(json::parse).unwrap_or_default();
    as_json(&config["mcpServers"]).clone()
}

pub fn has_computer_server(config: Option<&str>) -> bool {
    servers_of(config).contains_key(COMPUTER_SERVER)
}

/// The --mcp-config of a launch with the computer server (`computer`, its own config) added to the others.
pub fn with_computer_server(config: Option<&str>, computer: &str) -> String {
    let mut servers = servers_of(config);
    servers.extend(servers_of(Some(computer)));
    json::stringify(&json!({ "mcpServers": servers }))
}

// --- the tools ---

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    let looks = name == "look";
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
        "annotations": { "readOnlyHint": looks, "destructiveHint": !looks },
    })
}

static TOOLS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let number = json!({ "type": "number" });
    let string = json!({ "type": "string" });
    let element = json!({ "type": "integer", "description": "Its number in the last list" });
    let pixels = json!({ "type": "number", "description": "In pixels of the last picture" });
    vec![
        tool(
            "open_app",
            "Opens an app of the Mac in the background, or goes to it when it is open already. The other tools then act in it.",
            json!({ "app": { "type": "string", "description": "Its name, as in the Applications folder" } }),
            &["app"],
        ),
        tool("look", "A picture of the app’s window, and the list of its elements.", json!({}), &[]),
        tool(
            "click",
            "Clicks an element of the last list, or else a point of the last picture. Prefer the element.",
            json!({ "element": element, "x": pixels, "y": pixels, "button": { "type": "string", "enum": ["left", "right", "middle"] }, "double": { "type": "boolean" } }),
            &[],
        ),
        tool(
            "set_value",
            "Gives an element of the last list its value: the option of a menu, a slider, a field.",
            json!({ "element": element, "value": string }),
            &["element", "value"],
        ),
        tool("type", "Types a text where the focus is: click the field first.", json!({ "text": string }), &["text"]),
        tool("press", "Presses one key or chord.", json!({ "keys": { "type": "string", "description": "One at a time, as \"return\", \"escape\" or \"cmd+s\"" } }), &["keys"]),
        tool(
            "scroll",
            "Scrolls the app’s window, or what is at a point of the last picture.",
            json!({
                "direction": { "type": "string", "enum": ["up", "down", "left", "right"] },
                "amount": { "type": "number", "description": format!("1 to {MAX_SCROLL}, 3 by default") },
                "x": number,
                "y": number,
            }),
            &["direction"],
        ),
    ]
});

/// A tool's arguments as what Computers is asked: None when they are wrong. An argument given as `null` is given.
fn request_of(name: &str, args: &Json) -> Option<ComputerRequest> {
    let number = |key: &str| args.get(key).and_then(Value::as_f64);
    let text = |key: &str| args.get(key).and_then(Value::as_str);
    // as Number.isInteger: 3.0 is a whole number too
    let element = || number("element").filter(|element| *element >= 0.0 && element.fract() == 0.0 && *element <= f64::from(u32::MAX));
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "checked to be a whole number of a u32")]
    let element = || element().map(|element| element as usize);
    Some(match name {
        "open_app" => ComputerRequest::Open { app: text("app").filter(|app| !trim(app).is_empty())?.to_owned() },
        "look" => ComputerRequest::Look,
        "click" => ComputerRequest::Click {
            button: match args.get("button").map(Value::as_str) {
                None | Some(Some("left")) => Button::Left,
                Some(Some("right")) => Button::Right,
                Some(Some("middle")) => Button::Middle,
                Some(_) => return None,
            },
            double: args.get("double").map_or(Some(false), Value::as_bool)?,
            at: match element() {
                Some(element) => ClickAt::Element(element),
                None => ClickAt::Point { x: number("x")?, y: number("y")? },
            },
        },
        "set_value" => ComputerRequest::Set { element: element()?, text: text("value")?.to_owned() },
        "type" => ComputerRequest::Type { text: text("text")?.to_owned() },
        "press" => ComputerRequest::Press { keys: vec![text("keys").filter(|keys| !keys.is_empty())?.to_owned()] },
        "scroll" => {
            let direction = match text("direction")? {
                "up" => Direction::Up,
                "down" => Direction::Down,
                "left" => Direction::Left,
                "right" => Direction::Right,
                _ => return None,
            };
            let amount = match args.get("amount") {
                None => None,
                Some(amount) => Some(amount.as_f64().filter(|amount| (1.0..=f64::from(MAX_SCROLL)).contains(amount))?),
            };
            // a point, or none: never half of one
            let (x, y) = if args.contains_key("x") || args.contains_key("y") { (Some(number("x")?), Some(number("y")?)) } else { (None, None) };
            ComputerRequest::Scroll { direction, amount, x, y }
        }
        _ => return None,
    })
}

// --- the answers ---

fn said(lines: &[Option<&str>]) -> Value {
    let lines: Vec<&str> = lines.iter().flatten().copied().filter(|line| !line.is_empty()).collect();
    json!({ "type": "text", "text": lines.join("\n") })
}

fn failure(line: &str) -> Value {
    json!({ "content": [said(&[Some(line)])], "isError": true })
}

fn name_of(app: Option<&ComputerApp>) -> &str {
    app.map_or("", |app| &app.name)
}

const LABEL_LENGTH: i64 = 80;

/// One line of it, short.
fn cut(label: &str) -> String {
    let line = label.split(|c: char| c.is_whitespace() || c == '\u{feff}').filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    let short = text::slice(&line, 0, Some(LABEL_LENGTH));
    if short.len() < line.len() { format!("{short}…") } else { line }
}

fn row_of(Control { element, role, label, value }: &Control) -> String {
    let quoted = |said: &str| json::stringify(&Value::from(cut(said)));
    let value = if value.is_empty() { String::new() } else { format!(" = {}", quoted(value)) };
    format!("[{element}] {role} {}{value}", quoted(label))
}

/// What the agent is told of a call that ended this way.
fn result_of(name: &str, outcome: ComputerOutcome) -> Value {
    let words = &st().computer;
    // why it could not go on, and what is already typed of its text
    let (why, typed, is_error) = match outcome {
        ComputerOutcome::Ok { app, confirmed, picture, controls, hidden, unread } => {
            let seen = match &picture {
                _ if hidden.is_some() => words.hidden.to_owned(),
                Some(picture) => (words.picture)(picture.size.width, picture.size.height),
                None => if unread { words.unread } else { words.no_picture }.to_owned(),
            };
            let done = (words.done)(name, name_of(app.as_ref()));
            let elements = (!controls.is_empty()).then(|| format!("{}\n{}", words.elements, controls.iter().map(row_of).collect::<Vec<_>>().join("\n")));
            let mut content = vec![said(&[Some(&done), (!confirmed).then_some(words.unconfirmed), Some(&seen), Some(words.data), elements.as_deref()])];
            if let Some(picture) = picture {
                content.push(json!({ "type": "image", "data": BASE64.encode(&picture.data), "mimeType": picture.kind }));
            }
            return json!({ "content": content });
        }
        ComputerOutcome::UnknownApp { close } => return failure(&(words.unknown_app)(&close)),
        ComputerOutcome::Missing { missing } => {
            let missing: Vec<String> = missing.iter().map(|each| each.as_str().to_owned()).collect();
            return failure(&(words.missing)(&missing));
        }
        ComputerOutcome::Off => return failure(words.off),
        ComputerOutcome::Stopped => return failure(words.stopped),
        // still waiting is not a failure: the same call goes on
        ComputerOutcome::Waiting { on, app, typed, .. } => {
            let why = match on {
                WaitingFor::Mouse => words.waiting.mouse.to_owned(),
                WaitingFor::User => words.waiting.user.to_owned(),
                WaitingFor::Card => (words.waiting.card)(name_of(app.as_ref())),
            };
            (why, typed, false)
        }
        ComputerOutcome::Refused { app, typed } => ((words.refused)(&app.name), typed, true),
        ComputerOutcome::Blocked { why, typed } => (words.blocked.get(why.key()).unwrap_or_default().to_owned(), typed, true),
        ComputerOutcome::Failed { why, typed } => {
            let why = match why.as_str() {
                "turnEnded" => words.failed.turn_ended.to_owned(),
                "idle" => words.failed.idle.to_owned(),
                "noReading" => words.failed.no_reading.to_owned(),
                other => (words.failed.other)(other),
            };
            (why, typed, true)
        }
    };
    #[expect(clippy::cast_precision_loss, reason = "the length of a text a tool call holds is far below 2^52")]
    let typed = (typed > 0).then(|| (words.typed)(typed as f64));
    let mut result = json!({ "content": [said(&[Some(&why), typed.as_deref()])] });
    if is_error {
        result["isError"] = Value::Bool(true);
    }
    result
}

// --- JSON-RPC (as mcp::server) ---

/// What a session's address reaches of Computers.
pub trait ComputerCaller {
    fn act(&self, request: ComputerRequest) -> LocalBoxFuture<'static, ComputerOutcome>;
    /// the session's mode, asked at each call
    fn plan_mode(&self) -> bool;
}

async fn call_tool(caller: &dyn ComputerCaller, name: &str, args: &Json) -> Value {
    let words = &st().computer;
    if !TOOLS.iter().any(|tool| tool["name"] == name) {
        return failure(&(words.unknown_tool)(name));
    }
    if name != "look" && caller.plan_mode() {
        return failure(words.blocked.plan_mode);
    }
    let Some(request) = request_of(name, args) else { return failure(&(words.bad_arguments)(name)) };
    result_of(name, caller.act(request).await)
}

fn reply(status: u16, json: Option<Value>) -> McpReply {
    McpReply { status, json, notification: None, ready: None, sent: None }
}

fn error(id: Option<&Value>, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// A POST to a session's address: the JSON-RPC answer, or 202 when there is nothing to answer.
pub async fn handle_computer(caller: &dyn ComputerCaller, body: &str, version: &str) -> McpReply {
    let Some(message) = json::parse(body) else { return reply(400, Some(error(None, -32700, "Parse error"))) };
    // no batches: the protocol's latest version has none
    let request = message.as_object().filter(|message| message.get("jsonrpc").is_some_and(|version| version == "2.0"));
    let Some((request, method)) = request.and_then(|request| Some((request, request.get("method")?.as_str()?))) else {
        return reply(200, Some(error(message.get("id"), -32600, "Invalid request")));
    };
    let Some(id) = request.get("id") else { return reply(202, None) };
    let params = request.get("params").map(as_json);
    let param = |key: &str| params.and_then(|params| params.get(key)).unwrap_or(&Value::Null);
    let result = match method {
        "initialize" => {
            let asked = param("protocolVersion").as_str().unwrap_or_default();
            let words = &st().computer;
            json!({
                "protocolVersion": if PROTOCOL_VERSIONS.contains(&asked) { asked } else { PROTOCOL_VERSIONS[0] },
                "capabilities": { "tools": {} },
                "serverInfo": { "name": COMPUTER_SERVER, "version": version },
                "instructions": format!("{} {}", words.instructions, words.data),
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": *TOOLS }),
        "tools/call" => call_tool(caller, param("name").as_str().unwrap_or_default(), as_json(param("arguments"))).await,
        _ => return reply(200, Some(error(Some(id), -32601, &format!("Method not found: {method}")))),
    };
    reply(200, Some(json!({ "jsonrpc": "2.0", "id": id, "result": result })))
}
