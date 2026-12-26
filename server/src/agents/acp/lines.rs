//! What an ACP agent says, in the shape of the lines of `claude -p` the normalizer reads (server/fixtures/*.jsonl): a
//! tool's input and result as Claude's own tools give them, a plan as a TodoWrite call, the commands of a session.

use agent_client_protocol_schema::v1::{
    AvailableCommand, AvailableCommandInput, EnvVariable, HttpHeader, McpServer, McpServerHttp, McpServerStdio, PermissionOption, PermissionOptionKind, PlanEntry,
    RequestPermissionOutcome, RequestPermissionResponse, SelectedPermissionOutcome, ToolCallContent, ToolCallUpdateFields, ToolKind,
};
use serde_json::{Value, json};
use shared::accounts::usage::total_tokens;
use shared::types::{DiffHunk, Num, SlashCommand, Tokens};

use super::calls::{call_paths, command_of, is_mcp_call, mcp_arguments, unwrap_shell};
use crate::base::environment::Environment;
use crate::base::json::{as_array, as_json, parse};
use crate::base::text;

/// A change of a file a call carries: its path, the text before (None for a new file) and after.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub path: String,
    pub old_text: Option<String>,
    pub new_text: String,
}

/// The changes of files a call carries (ACP's `diff` content).
pub fn changes_of(content: Option<&[ToolCallContent]>) -> Vec<Change> {
    let diffs = content.unwrap_or_default().iter().filter_map(|each| match each {
        ToolCallContent::Diff(diff) => Some(diff),
        _ => None,
    });
    diffs.map(|diff| Change { path: diff.path.to_string_lossy().into_owned(), old_text: diff.old_text.clone(), new_text: diff.new_text.clone() }).collect()
}

/// The tool asked for an edit, as Claude names it: Write for a new file, so its permission shows the file whole.
pub fn asked_tool<'a>(tool: &'a str, content: Option<&[ToolCallContent]>) -> &'a str {
    let new_file = tool == "Edit" && changes_of(content).first().is_some_and(|first| first.old_text.is_none());
    if new_file { "Write" } else { tool }
}

/// A change as the input of Claude's Write (a new file) or Edit.
fn change_input(change: &Change) -> Value {
    match &change.old_text {
        None => json!({ "file_path": change.path, "content": change.new_text }),
        Some(old) => json!({ "file_path": change.path, "old_string": old, "new_string": change.new_text }),
    }
}

/// A call's input as Claude's tool of that name takes it: an MCP tool's arguments, a command, a file and its change.
pub fn input_of(call: &ToolCallUpdateFields, tool: &str) -> Value {
    let raw_input = call.raw_input.as_ref();
    if tool.starts_with("mcp__") || is_mcp_call(raw_input) {
        return mcp_arguments(raw_input);
    }
    if call.kind == Some(ToolKind::Execute) {
        let mut command = command_of(raw_input);
        if command.is_empty() {
            command = raw_input.and_then(|input| input.get("CommandLine")).and_then(Value::as_str).unwrap_or_default().to_owned();
        }
        let command = if command.is_empty() { call.title.as_deref().unwrap_or_default() } else { &command };
        return json!({ "command": unwrap_shell(command) });
    }
    let changes = changes_of(call.content.as_deref());
    if let Some((first, others)) = changes.split_first() {
        // the page shows the first change; the others are told so that a request's whole text has them all
        let mut input = change_input(first);
        if !others.is_empty() {
            input["others"] = others.iter().map(change_input).collect();
        }
        return input;
    }
    match call_paths(call).first().filter(|file| !file.is_empty()) {
        Some(file) => json!({ "file_path": file }),
        None => json!({ "description": call.title.as_deref().unwrap_or_default() }),
    }
}

/// The result Claude Code gives an Edit or a Write (fixtures/edit-turn.jsonl), from which the thread shows its diff.
/// `hunk` is the part of a diff between two texts given as lines, starting at a line number (`changeHunk` of diffs.ts).
pub fn edit_result(change: &Change, hunk: fn(&[&str], &[&str], usize) -> DiffHunk) -> Value {
    let Some(old_text) = &change.old_text else {
        return json!({ "type": "create", "filePath": change.path, "content": change.new_text, "structuredPatch": [] });
    };
    fn lines(text: &str) -> Vec<&str> {
        text.strip_suffix('\n').unwrap_or(text).split('\n').collect()
    }
    json!({ "filePath": change.path, "structuredPatch": [hunk(&lines(old_text), &lines(&change.new_text), 1)] })
}

/// A plan as the input of Claude's TodoWrite, the thread's plan.
pub fn plan_input(entries: &[PlanEntry]) -> Value {
    let todos: Vec<Value> = entries.iter().map(|entry| json!({ "content": entry.content, "status": entry.status })).collect();
    json!({ "todos": todos })
}

/// The commands of a session on an agent, as Claude Code's commands_changed gives them.
pub fn commands_of(commands: &[AvailableCommand]) -> Vec<SlashCommand> {
    let said = |command: &AvailableCommand| {
        let name = command.name.strip_prefix('/').unwrap_or(&command.name).to_owned();
        let description = (!command.description.is_empty()).then(|| text::slice(&command.description, 0, Some(200)));
        let argument_hint = match &command.input {
            Some(AvailableCommandInput::Unstructured(input)) if !input.hint.is_empty() => Some(input.hint.clone()),
            _ => None,
        };
        SlashCommand { name, description, argument_hint, aliases: None }
    };
    commands.iter().filter(|command| !command.name.is_empty()).map(said).collect()
}

/// The option of the kinds wanted, the first one the agent offers; cancelled when it offers none of them.
pub fn choose(options: &[PermissionOption], kinds: &[PermissionOptionKind]) -> RequestPermissionResponse {
    let option = kinds.iter().find_map(|kind| options.iter().find(|each| each.kind == *kind));
    RequestPermissionResponse::new(
        option.map_or(RequestPermissionOutcome::Cancelled, |option| RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(option.option_id.clone()))),
    )
}

/// The servers of a Claude Code --mcp-config (JSON text) in ACP's form: a command with its arguments and its environment as
/// name/value pairs, `env` added to each (an agent may start them with nothing else), or an http server by its address.
pub fn acp_mcp_servers(config: Option<&str>, env: &Environment) -> Vec<McpServer> {
    let config = config.filter(|config| !config.is_empty()).and_then(parse).unwrap_or_default();
    let servers = as_json(config.get("mcpServers").unwrap_or(&Value::Null));
    let pairs = |values: Option<&Value>| {
        let texts = as_json(values.unwrap_or(&Value::Null)).iter().filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())));
        texts.collect::<Vec<_>>()
    };
    let server = |(name, server): (&String, &Value)| {
        let text = |key: &str| server.get(key).and_then(Value::as_str).filter(|said| !said.is_empty());
        if let Some(url) = text("url") {
            let headers = pairs(server.get("headers")).into_iter().map(|(name, value)| HttpHeader::new(name, value)).collect();
            return Some(McpServer::Http(McpServerHttp::new(name.clone(), url).headers(headers)));
        }
        let command = text("command")?;
        let args = server.get("args").map_or(&[][..], as_array).iter().filter_map(|arg| arg.as_str().map(str::to_owned)).collect();
        let own = as_json(server.get("env").unwrap_or(&Value::Null));
        let mut variables: Vec<EnvVariable> = pairs(server.get("env")).into_iter().map(|(name, value)| EnvVariable::new(name, value)).collect();
        variables.extend(env.iter().filter(|(name, _)| !own.contains_key(name.as_str())).map(|(name, value)| EnvVariable::new(name.clone(), value.clone())));
        Some(McpServer::Stdio(McpServerStdio::new(name.clone(), command).args(args).env(variables)))
    };
    servers.iter().filter_map(server).collect()
}

/// What a turn used, from the `usage` of its answer: what its total holds beyond the parts is its input when that is not
/// said, else its thoughts, which some agents count apart from their output.
pub fn turn_tokens(usage: &Value) -> Tokens {
    let number = |name: &str| usage.get(name).and_then(Value::as_f64).unwrap_or_default();
    let mut known = Tokens {
        input: Num(number("inputTokens")),
        output: Num(number("outputTokens")),
        cache_read: Num(number("cachedReadTokens")),
        cache_write_5m: Num(number("cachedWriteTokens")),
        cache_write_1h: Num(0.0),
    };
    let missing = (number("totalTokens") - total_tokens(&known)).max(0.0);
    if usage.get("inputTokens").and_then(Value::as_f64).is_none() {
        known.input = Num(missing);
    } else {
        known.output = Num(known.output.0 + missing.min(number("thoughtTokens")));
    }
    known
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(value: Value) -> ToolCallUpdateFields {
        serde_json::from_value(value).expect("the fields of a call")
    }

    fn hunk(before: &[&str], after: &[&str], at: usize) -> DiffHunk {
        DiffHunk { old_start: Num(at as f64), new_start: Num(at as f64), lines: vec![before.join("|"), after.join("|")] }
    }

    #[test]
    fn gives_a_calls_input_as_claudes_tool_takes_it() {
        let diffs = call(
            json!({ "kind": "edit", "content": [{ "type": "diff", "path": "/w/a", "oldText": "1\n", "newText": "2\n" }, { "type": "diff", "path": "/w/b", "newText": "n" }] }),
        );
        assert_eq!(input_of(&diffs, "Edit"), json!({ "file_path": "/w/a", "old_string": "1\n", "new_string": "2\n", "others": [{ "file_path": "/w/b", "content": "n" }] }));
        assert_eq!(asked_tool("Edit", diffs.content.as_deref()), "Edit");
        let new = call(json!({ "content": [{ "type": "diff", "path": "/w/b", "newText": "n" }] }));
        assert_eq!((asked_tool("Edit", new.content.as_deref()), asked_tool("Bash", new.content.as_deref())), ("Write", "Bash"));
        assert_eq!(changes_of(new.content.as_deref()), [Change { path: "/w/b".into(), old_text: None, new_text: "n".into() }]);
        let run = |input: Value| input_of(&call(json!({ "kind": "execute", "title": "t", "rawInput": input })), "Bash");
        assert_eq!(run(json!({ "command": "/bin/zsh -lc 'ls -a'" })), json!({ "command": "ls -a" }));
        assert_eq!(run(json!({ "command": ["ls", "-a"] })), json!({ "command": "ls -a" }));
        assert_eq!(run(json!({ "CommandLine": "pwd" })), json!({ "command": "pwd" }));
        assert_eq!(run(json!({})), json!({ "command": "t" }));
        // an MCP tool's arguments, whatever the call's kind
        let mcp = call(json!({ "kind": "execute", "rawInput": { "server": "s", "tool": "t", "arguments": { "a": 1 } } }));
        assert_eq!(input_of(&mcp, "Bash"), json!({ "a": 1 }));
        assert_eq!(input_of(&call(json!({ "rawInput": { "x": 1 } })), "mcp__s__t"), json!({ "x": 1 }));
        assert_eq!(input_of(&call(json!({ "kind": "read", "locations": [{ "path": "/w/c" }] })), "Read"), json!({ "file_path": "/w/c" }));
        assert_eq!(input_of(&call(json!({ "title": "Look" })), "Tool"), json!({ "description": "Look" }));
        assert_eq!(input_of(&call(json!({})), "Tool"), json!({ "description": "" }));
    }

    #[test]
    fn gives_an_edits_result_and_a_plan_as_claude_code_does() {
        let change = Change { path: "/w/a".into(), old_text: Some("a\nb\n".into()), new_text: "a\nc\n".into() };
        assert_eq!(edit_result(&change, hunk), json!({ "filePath": "/w/a", "structuredPatch": [{ "oldStart": 1, "newStart": 1, "lines": ["a|b", "a|c"] }] }));
        let new = Change { path: "/w/b".into(), old_text: None, new_text: "n".into() };
        assert_eq!(edit_result(&new, hunk), json!({ "type": "create", "filePath": "/w/b", "content": "n", "structuredPatch": [] }));
        let entries: Vec<PlanEntry> =
            serde_json::from_value(json!([{ "content": "one", "priority": "high", "status": "completed" }, { "content": "two", "priority": "low", "status": "in_progress" }]))
                .unwrap();
        assert_eq!(plan_input(&entries), json!({ "todos": [{ "content": "one", "status": "completed" }, { "content": "two", "status": "in_progress" }] }));
    }

    #[test]
    fn lists_a_sessions_commands() {
        let commands: Vec<AvailableCommand> = serde_json::from_value(json!([
            { "name": "/review", "description": "d".repeat(201), "input": { "hint": "[file]" } },
            { "name": "", "description": "no name" },
            { "name": "plan", "description": "" },
        ]))
        .unwrap();
        let listed = serde_json::to_value(commands_of(&commands)).unwrap();
        assert_eq!(listed, json!([{ "name": "review", "description": "d".repeat(200), "argumentHint": "[file]" }, { "name": "plan" }]));
    }

    #[test]
    fn chooses_the_first_option_of_the_kinds_wanted() {
        let options: Vec<PermissionOption> =
            serde_json::from_value(json!([{ "optionId": "once", "name": "", "kind": "allow_once" }, { "optionId": "no", "name": "", "kind": "reject_once" }])).unwrap();
        let chosen = |kinds: &[PermissionOptionKind]| serde_json::to_value(choose(&options, kinds)).unwrap();
        assert_eq!(chosen(&[PermissionOptionKind::AllowAlways, PermissionOptionKind::AllowOnce]), json!({ "outcome": { "outcome": "selected", "optionId": "once" } }));
        assert_eq!(chosen(&[PermissionOptionKind::RejectAlways]), json!({ "outcome": { "outcome": "cancelled" } }));
    }

    #[test]
    fn puts_claudes_mcp_servers_in_acps_form() {
        let config = json!({ "mcpServers": {
            "web": { "url": "http://127.0.0.1:1/mcp", "headers": { "A": "1", "B": 2 } },
            "run": { "command": "npx", "args": ["-y", 1, "pw"], "env": { "PATH": "/mine", "N": 1 } },
            "nothing": { "args": ["x"] },
        } });
        let env = Environment::from([("HOME".to_owned(), "/h".to_owned()), ("PATH".to_owned(), "/theirs".to_owned()), ("N".to_owned(), "given".to_owned())]);
        let servers = serde_json::to_value(acp_mcp_servers(Some(&config.to_string()), &env)).unwrap();
        assert_eq!(
            servers,
            json!([
                { "type": "http", "name": "web", "url": "http://127.0.0.1:1/mcp", "headers": [{ "name": "A", "value": "1" }] },
                { "name": "run", "command": "npx", "args": ["-y", "pw"], "env": [{ "name": "PATH", "value": "/mine" }, { "name": "HOME", "value": "/h" }] },
            ])
        );
        for none in [None, Some(""), Some("{"), Some("[]")] {
            assert!(acp_mcp_servers(none, &env).is_empty(), "{none:?}");
        }
    }

    #[test]
    fn counts_the_tokens_of_a_turn() {
        let counted = |usage: Value| {
            let tokens = turn_tokens(&usage);
            [tokens.input.0, tokens.output.0, tokens.cache_read.0, tokens.cache_write_5m.0, tokens.cache_write_1h.0]
        };
        assert_eq!(counted(json!({ "inputTokens": 10, "outputTokens": 5, "cachedReadTokens": 3, "totalTokens": 18 })), [10.0, 5.0, 3.0, 0.0, 0.0]);
        assert_eq!(
            counted(json!({ "inputTokens": 10, "outputTokens": 5, "thoughtTokens": 4, "totalTokens": 25 })),
            [10.0, 9.0, 0.0, 0.0, 0.0],
            "thoughts counted apart are output"
        );
        assert_eq!(counted(json!({ "outputTokens": 5, "totalTokens": 25 })), [20.0, 5.0, 0.0, 0.0, 0.0], "what the total has beyond the parts is input when it is not said");
        assert_eq!(counted(json!({})), [0.0; 5]);
    }
}
