//! The MCP servers the agents of this computer have in their own settings, to give one to every agent. Their files are read
//! here and never written; the page only learns their names, never their addresses, commands nor keys.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};
use serde_json::{Value, json};
use shared::accounts::tools::{is_server_name, server_url};
use shared::automation::triggers::is_own_server;
use shared::types::{FoundServer, Secret, ToolServerKind};

use super::catalog::{known_logo, tool_of_url};
use crate::base::environment::Environment;
use crate::base::json::{self, as_array, as_json};
use crate::i18n::st;

/// A server as its agent's settings define it.
#[derive(Clone)]
pub enum Definition {
    Remote { url: String, headers: Vec<(String, Secret)> },
    Command { program: String, args: Vec<String>, variables: Vec<(String, Secret)> },
}

struct Source {
    agent: &'static str,
    files: Vec<PathBuf>,
}

/// Where each agent keeps its own, the first file that is there read.
fn sources(env: &Environment, home: &Path, claude: &Path) -> Vec<Source> {
    let folder = |variable: &str, own: &str| env.get(variable).filter(|folder| !folder.is_empty()).map_or_else(|| home.join(own), PathBuf::from);
    let source = |agent, files| Source { agent, files };
    let opencode = folder("XDG_CONFIG_HOME", ".config").join("opencode");
    vec![
        source("claude", vec![claude.to_owned()]),
        source("codex", vec![folder("CODEX_HOME", ".codex").join("config.toml")]),
        source("gemini", vec![home.join(".gemini/config/mcp_config.json"), home.join(".gemini/antigravity/mcp_config.json"), home.join(".gemini/settings.json")]),
        source("kimi", vec![folder("KIMI_CODE_HOME", ".kimi-code").join("mcp.json")]),
        source("opencode", vec![opencode.join("opencode.json"), opencode.join("opencode.jsonc")]),
        source("acp-cursor", vec![home.join(".cursor/mcp.json")]),
        source("acp-github-copilot-cli", vec![folder("COPILOT_HOME", ".copilot").join("mcp-config.json")]),
        source("acp-grok-build", vec![folder("GROK_HOME", ".grok").join("config.toml")]),
    ]
}

/// The table of servers of a settings file, by name.
fn table(file: &Path) -> Option<json::Json> {
    let text = std::fs::read_to_string(file).ok()?;
    if file.extension().is_some_and(|extension| extension == "toml") {
        let read: toml::Table = text.parse().ok()?;
        return Some(as_json(&serde_json::to_value(read.get("mcp_servers")?).ok()?).clone());
    }
    let read = json::parse(&text)?;
    let own = &read["mcp"];
    let found = [&read["mcpServers"], &own["servers"], own].into_iter().find(|found| found.is_object())?;
    Some(as_json(found).clone())
}

/// A value with the variables it names (`${KEY}`, `${KEY:-else}`, `${env:KEY}`) filled in. Err: the one that is not set.
fn filled(value: &str, env: &Environment) -> Result<String, String> {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$\{(?:env:)?([A-Za-z_][A-Za-z0-9_]*)(?::-([^}]*))?\}").expect("a fixed pattern"));
    let mut missing = None;
    let filled = NAMED.replace_all(value, |found: &Captures<str>| {
        let name = &found[1];
        env.get(name).cloned().or_else(|| found.get(2).map(|other| other.as_str().to_owned())).unwrap_or_else(|| {
            missing.get_or_insert_with(|| name.to_owned());
            String::new()
        })
    });
    let filled = filled.into_owned();
    missing.map_or(Ok(filled), Err)
}

fn texts(value: &Value) -> impl Iterator<Item = (&String, &str)> {
    as_json(value).iter().filter_map(|(name, value)| Some((name, value.as_str()?)))
}

/// A server's definition, whichever agent wrote it. None: nothing Snowkite can start. Some(Err): the variable of its key is
/// not set here.
fn definition(raw: &Value, env: &Environment) -> Option<Result<Definition, String>> {
    let url = ["url", "serverUrl", "httpUrl"].iter().find_map(|name| raw[*name].as_str()).filter(|url| !url.is_empty());
    if raw["headersHelper"].is_string() {
        return None;
    }
    let pairs = |fields: &[&str]| -> Result<Vec<(String, Secret)>, String> {
        let named = fields.iter().flat_map(|field| texts(&raw[*field]));
        named.map(|(name, value)| Ok((name.clone(), Secret::from(filled(value, env)?)))).collect()
    };
    if let Some(url) = url {
        let read = || {
            let mut headers = pairs(&["headers", "http_headers"])?;
            for (name, variable) in texts(&raw["env_http_headers"]) {
                headers.push((name.clone(), Secret::from(env.get(variable).cloned().ok_or_else(|| variable.to_owned())?)));
            }
            if let Some(variable) = ["bearer_token_env_var", "bearerTokenEnvVar"].iter().find_map(|name| raw[*name].as_str()) {
                let key = env.get(variable).ok_or_else(|| variable.to_owned())?;
                headers.push(("Authorization".to_owned(), Secret::from(format!("Bearer {key}"))));
            }
            Ok(Definition::Remote { url: filled(url, env)?, headers })
        };
        return Some(read());
    }
    let words: Vec<&str> = match &raw["command"] {
        Value::String(program) => vec![program.as_str()],
        Value::Array(words) => words.iter().filter_map(Value::as_str).collect(),
        _ => return None,
    };
    let (program, first) = words.split_first().filter(|(program, _)| !program.is_empty())?;
    let args = first.iter().copied().chain(as_array(&raw["args"]).iter().filter_map(Value::as_str));
    let read = || {
        let args = args.map(|arg| filled(arg, env)).collect::<Result<_, _>>()?;
        let mut variables = pairs(&["env", "environment"])?;
        // Codex names those it takes from the terminal
        variables.extend(as_array(&raw["env_vars"]).iter().filter_map(Value::as_str).filter_map(|name| Some((name.to_owned(), Secret::from(env.get(name)?.clone())))));
        Ok(Definition::Command { program: filled(program, env)?, args, variables })
    };
    Some(read())
}

fn on(raw: &Value) -> bool {
    raw.is_object() && raw["enabled"] != json!(false) && raw["disabled"] != json!(true)
}

pub struct Imports {
    env: Environment,
    home: PathBuf,
    claude: PathBuf,
}

impl Imports {
    /// `claude`: the main account's .claude.json.
    pub fn new(env: Environment, home: PathBuf, claude: PathBuf) -> Self {
        Self { env, home, claude }
    }

    /// Each agent's servers, but those of a name Snowkite has already (`known`): the first agent that has one names it.
    pub fn found(&self, known: impl Fn(&str) -> bool) -> Vec<FoundServer> {
        let mut found: Vec<FoundServer> = Vec::new();
        for source in sources(&self.env, &self.home, &self.claude) {
            let Some(servers) = source.files.iter().find_map(|file| table(file)) else { continue };
            for (name, raw) in &servers {
                let there = known(name) || found.iter().any(|other| other.name == *name);
                if there || !is_server_name(name) || is_own_server(name) || !on(raw) {
                    continue;
                }
                let Some(read) = definition(raw, &self.env) else { continue };
                let url = match &read {
                    Ok(Definition::Remote { url, .. }) => server_url(&json!(url)),
                    _ => None,
                };
                let remote = raw.get("command").is_none();
                let tool = url.as_deref().and_then(tool_of_url).map(str::to_owned);
                let logo = tool.is_none().then(|| known_logo(name, url.as_deref())).flatten().map(str::to_owned);
                let kind = if remote { ToolServerKind::Remote } else { ToolServerKind::Local };
                found.push(FoundServer { from: source.agent.to_owned(), name: name.clone(), kind, tool, logo });
            }
        }
        found
    }

    /// One of them, whole. Err: why it cannot be taken, for the user.
    pub fn read(&self, from: &str, name: &str) -> Result<Definition, String> {
        let words = &st().tools;
        let source = sources(&self.env, &self.home, &self.claude).into_iter().find(|source| source.agent == from);
        let raw = source.and_then(|source| source.files.iter().find_map(|file| table(file))).and_then(|servers| servers.get(name).cloned());
        let raw = raw.filter(|raw| on(raw) && !is_own_server(name)).ok_or_else(|| (words.import_gone)(name))?;
        definition(&raw, &self.env).ok_or_else(|| (words.import_gone)(name))?.map_err(|variable| (words.no_variable)(&variable))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn home(files: &[(&str, &str)]) -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let file = home.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        home
    }

    fn imports(home: &tempfile::TempDir, env: &[(&str, &str)]) -> Imports {
        let env = env.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect();
        Imports::new(env, home.path().to_owned(), home.path().join(".claude.json"))
    }

    fn shown(definition: Definition) -> Value {
        let pairs = |list: Vec<(String, Secret)>| list.into_iter().map(|(name, value)| json!([name, value.expose()])).collect::<Vec<_>>();
        match definition {
            Definition::Remote { url, headers } => json!({ "url": url, "headers": pairs(headers) }),
            Definition::Command { program, args, variables } => json!({ "program": program, "args": args, "variables": pairs(variables) }),
        }
    }

    const CLAUDE: &str = r#"{ "mcpServers": {
        "notes": { "command": "npx", "args": ["-y", "notes", "${ROOT:-/tmp}"], "env": { "KEY": "${NOTES_KEY}" } },
        "sentry": { "type": "http", "url": "https://mcp.sentry.dev/mcp" },
        "open-space": { "url": "http://127.0.0.1:1/mcp" },
        "helped": { "url": "https://a.example.com", "headersHelper": "token.sh" },
        "bad name": { "command": "x" }
    } }"#;
    const CODEX: &str = "model = \"a\"\n[mcp_servers.notes]\ncommand = \"other\"\n[mcp_servers.docs]\nurl = \"https://docs.example.com/mcp\"\nbearer_token_env_var = \"DOCS_KEY\"\nhttp_headers = { X-Team = \"one\" }\n[mcp_servers.off]\ncommand = \"x\"\nenabled = false\n";
    const OPENCODE: &str = r#"{ "mcp": { "tests": { "type": "local", "command": ["bun", "x", "tests"], "environment": { "A": "1" } } } }"#;

    #[test]
    fn lists_the_servers_of_each_agent_by_name_alone() {
        let home = home(&[(".claude.json", CLAUDE), (".codex/config.toml", CODEX), (".config/opencode/opencode.json", OPENCODE), (".kimi-code/mcp.json", "{ broken")]);
        let found = imports(&home, &[]).found(|name| name == "sentry");
        let listed: Vec<_> = found.iter().map(|each| (each.from.as_str(), each.name.as_str(), each.kind.as_str())).collect();
        assert_eq!(listed, [("claude", "notes", "local"), ("codex", "docs", "remote"), ("opencode", "tests", "local")]);
        let told = serde_json::to_string(&found).unwrap();
        assert!(!told.contains("example.com") && !told.contains("npx") && !told.contains("KEY"), "{told}");
    }

    #[test]
    fn reads_one_with_its_keys_whichever_agent_wrote_it() {
        let home = home(&[(".claude.json", CLAUDE), (".codex/config.toml", CODEX), (".config/opencode/opencode.json", OPENCODE)]);
        let imports = imports(&home, &[("NOTES_KEY", "k1"), ("DOCS_KEY", "k2")]);
        let read = |from, name| imports.read(from, name).map(shown);
        assert_eq!(read("claude", "notes"), Ok(json!({ "program": "npx", "args": ["-y", "notes", "/tmp"], "variables": [["KEY", "k1"]] })));
        assert_eq!(read("codex", "docs"), Ok(json!({ "url": "https://docs.example.com/mcp", "headers": [["X-Team", "one"], ["Authorization", "Bearer k2"]] })));
        assert_eq!(read("opencode", "tests"), Ok(json!({ "program": "bun", "args": ["x", "tests"], "variables": [["A", "1"]] })));
        for (from, name) in [("claude", "gone"), ("claude", "open-space"), ("claude", "helped"), ("codex", "off"), ("nobody", "notes")] {
            assert_eq!(read(from, name), Err((st().tools.import_gone)(name)));
        }
    }

    #[test]
    fn says_which_variable_holds_a_key_it_cannot_see() {
        let home = home(&[(".claude.json", CLAUDE), (".codex/config.toml", CODEX)]);
        let imports = imports(&home, &[]);
        assert_eq!(imports.read("claude", "notes").map(shown), Err((st().tools.no_variable)("NOTES_KEY")));
        assert_eq!(imports.read("codex", "docs").map(shown), Err((st().tools.no_variable)("DOCS_KEY")));
    }
}
