//! What Claude Code offers in a folder: its slash commands (the folder's own included) and the models.

use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use shared::types::{Effort, ModelChoice, SlashCommand};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::task::spawn_local;
use tokio::time::timeout;

use crate::base::environment::Environment;
use crate::base::json::{self, Json, Value};
use crate::base::lines::Lines;
use crate::base::process_tree::{self, Signal, Tree};
use crate::base::text;

use super::{ClaudeBinary, claude_command};

const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
const KILL_AFTER_TERM: Duration = Duration::from_secs(3);
const MAX_DESCRIPTION: i64 = 200;

#[derive(Debug, Clone, PartialEq)]
pub struct Catalog {
    pub commands: Vec<SlashCommand>,
    pub models: Vec<ModelChoice>,
}

/// Given a folder, and whether it is one without its own settings.
pub type CatalogProbe = Rc<dyn Fn(String, bool) -> LocalBoxFuture<'static, Result<Catalog, String>>>;

/// Kills the probe's processes when the asking is given up.
struct Probe(Option<Tree>);

impl Drop for Probe {
    fn drop(&mut self) {
        if let Some(tree) = &self.0 {
            tree.signal(Signal::Kill);
        }
    }
}

async fn ask(file: String, environment: Environment, cwd: String, untrusted: bool) -> Result<Catalog, String> {
    let mut args = vec!["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--permission-prompt-tool", "stdio", "--strict-mcp-config"];
    if untrusted {
        args.extend(["--setting-sources", "user"]);
    }
    let (program, args) = claude_command(&file, args.into_iter().map(str::to_owned).collect());
    let mut command = Command::new(&program);
    command.args(args).current_dir(cwd).env_clear().envs(environment).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let (mut child, tree) = process_tree::spawn(command).map_err(|error| format!("spawn {program}: {error}"))?;
    let mut running = Probe(Some(tree));
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let mut lines = Lines::new(BufReader::new(child.stdout.take().expect("stdout is piped")));
    let answered = timeout(PROBE_TIMEOUT, async {
        // gone: the end of its output tells
        let _ = stdin.write_all(b"{\"type\":\"control_request\",\"request_id\":\"catalog\",\"request\":{\"subtype\":\"initialize\"}}\n").await;
        while let Ok(Some(line)) = lines.next().await {
            let message = json::parse(&line).unwrap_or_default();
            if message["type"] == "control_response" {
                return Some(parse_catalog(json::as_json(&message["response"]["response"])));
            }
        }
        None
    })
    .await;
    // asked to end, killed if it stays
    if let Some(tree) = running.0.take() {
        tree.signal(Signal::Term);
        spawn_local(async move {
            if timeout(KILL_AFTER_TERM, child.wait()).await.is_err() {
                tree.signal(Signal::Kill);
                let _ = child.wait().await;
            }
        });
    }
    match answered {
        Err(_) => Err("no answer to initialize".to_owned()),
        Ok(answer) => answer.ok_or_else(|| "claude ended before answering initialize".to_owned()),
    }
}

/// Asks Claude Code for a folder's commands and models before any message is sent: a process that only gets the
/// `initialize` control request, then stops (checked with 2.1.303: about 0.6 s, no API call, no conversation written).
/// Without MCP servers (--strict-mcp-config): their prompts are not offered anyway, and starting them is slow.
pub fn create_catalog_probe(binary: ClaudeBinary, environment: Environment) -> CatalogProbe {
    Rc::new(move |cwd, untrusted| Box::pin(ask(binary.path.clone(), environment.clone(), cwd, untrusted)))
}

/// The initialize answer as the page takes it.
pub fn parse_catalog(response: &Json) -> Catalog {
    let list = |key: &str| response.get(key).map_or(&[][..], json::as_array).iter();
    let word = |entry: &Value, key: &str| entry[key].as_str().unwrap_or_default().to_owned();
    let given = |text: String| Some(text).filter(|text| !text.is_empty());
    let commands = list("commands").filter_map(|command| {
        let aliases: Vec<String> = json::as_array(&command["aliases"]).iter().filter_map(Value::as_str).filter(|alias| !alias.is_empty()).map(str::to_owned).collect();
        Some(SlashCommand {
            name: given(word(command, "name"))?,
            description: given(word(command, "description")).map(|description| text::slice(&description, 0, Some(MAX_DESCRIPTION))),
            argument_hint: given(word(command, "argumentHint")),
            aliases: Some(aliases).filter(|aliases| !aliases.is_empty()),
        })
    });
    let models = list("models").filter_map(|model| {
        let value = given(word(model, "value"))?;
        let levels = if model["supportsEffort"] == false { &[] } else { json::as_array(&model["supportedEffortLevels"]) };
        Some(ModelChoice {
            label: given(word(model, "displayName")).unwrap_or_else(|| value.clone()),
            value,
            description: given(word(model, "description")),
            efforts: levels.iter().filter_map(Value::as_str).map(Effort::from).filter(|effort| !matches!(effort, Effort::Other(_))).collect(),
            fast: (model["supportsFastMode"] == true).then_some(true),
        })
    });
    Catalog { commands: commands.collect(), models: models.collect() }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// reads the commands and the models of the initialize answer (shape of Claude Code 2.1.303)
    #[test]
    fn reads_the_commands_and_the_models() {
        let response = json!({
            "commands": [
                { "name": "impeccable:impeccable", "description": "Design work", "argumentHint": "[shape · polish] [target]", "aliases": ["impeccable"] },
                { "name": "compact", "description": "Free up context", "argumentHint": "", "builtin": true },
                { "description": "no name" },
            ],
            "models": [
                { "value": "default", "displayName": "Default (recommended)", "description": "Opus 5.5", "supportsEffort": true, "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max", "turbo"] },
                { "value": "haiku", "displayName": "Haiku 5.5", "supportsEffort": false },
                { "value": "opus", "displayName": "Opus", "supportsEffort": false, "supportsFastMode": true },
            ],
        });
        let catalog = parse_catalog(response.as_object().unwrap());
        assert_eq!(
            serde_json::to_value(&catalog.commands).unwrap(),
            json!([
                { "name": "impeccable:impeccable", "description": "Design work", "argumentHint": "[shape · polish] [target]", "aliases": ["impeccable"] },
                { "name": "compact", "description": "Free up context" },
            ])
        );
        assert_eq!(
            serde_json::to_value(&catalog.models).unwrap(),
            json!([
                { "value": "default", "label": "Default (recommended)", "description": "Opus 5.5", "efforts": ["low", "medium", "high", "xhigh", "max"] },
                { "value": "haiku", "label": "Haiku 5.5", "efforts": [] },
                { "value": "opus", "label": "Opus", "efforts": [], "fast": true },
            ])
        );
    }

    #[test]
    fn cuts_a_long_description_and_takes_a_value_for_a_missing_name() {
        let response = json!({ "commands": [{ "name": "a", "description": "é".repeat(201), "aliases": ["", 1] }], "models": [{ "value": "x" }] });
        let catalog = parse_catalog(response.as_object().unwrap());
        assert_eq!(catalog.commands[0].description.as_ref().map(|text| text.chars().count()), Some(200));
        assert_eq!(catalog.commands[0].aliases, None);
        assert_eq!((catalog.models[0].label.as_str(), catalog.models[0].efforts.len()), ("x", 0));
        assert_eq!(parse_catalog(&Json::new()), Catalog { commands: Vec::new(), models: Vec::new() });
    }

    #[cfg(unix)]
    mod probe {
        use std::path::Path;

        use tokio::task::{LocalSet, yield_now};
        use tokio::time::timeout;

        use super::super::super::cli::tests::script;
        use super::*;

        fn probe(folder: &Path, body: &str) -> CatalogProbe {
            let path = script(folder, "claude", body);
            create_catalog_probe(ClaudeBinary { path, version: "0".into() }, Environment::from([("PATH".into(), "/usr/bin:/bin".into())]))
        }

        async fn gone(pid_file: &Path) -> bool {
            let pid: i32 = std::fs::read_to_string(pid_file).unwrap().trim().parse().unwrap();
            for _ in 0..200 {
                // SAFETY: signal 0 only asks whether there is such a process
                if unsafe { libc::kill(pid, 0) } != 0 {
                    return true;
                }
                // real time: a paused clock would go through every wait at once
                std::thread::sleep(Duration::from_millis(25));
                yield_now().await;
            }
            false
        }

        #[tokio::test]
        async fn asks_once_and_stops_it() {
            let folder = tempfile::tempdir().unwrap();
            let answer = r#"{"type":"control_response","response":{"subtype":"success","request_id":"catalog","response":{"commands":[{"name":"compact"}]}}}"#;
            let body = format!("echo \"$@\" > args; echo $$ > pid; read -r line; echo \"$line\" > got; echo '{{\"type\":\"system\"}}'; echo junk; echo '{answer}'; exec sleep 60");
            LocalSet::new()
                .run_until(async {
                    let ask = probe(folder.path(), &body);
                    let cwd = folder.path().to_string_lossy().into_owned();
                    let catalog = timeout(Duration::from_secs(10), ask(cwd.clone(), false)).await.unwrap().unwrap();
                    assert_eq!(catalog.commands.iter().map(|command| command.name.as_str()).collect::<Vec<_>>(), ["compact"]);
                    let read = |name: &str| std::fs::read_to_string(folder.path().join(name)).unwrap();
                    let args = "-p --input-format stream-json --output-format stream-json --verbose --permission-prompt-tool stdio --strict-mcp-config";
                    assert_eq!(read("args").trim(), args);
                    assert_eq!(read("got").trim(), r#"{"type":"control_request","request_id":"catalog","request":{"subtype":"initialize"}}"#);
                    assert!(gone(&folder.path().join("pid")).await);
                    ask(cwd, true).await.unwrap();
                    assert_eq!(read("args").trim(), format!("{args} --setting-sources user"));
                })
                .await;
        }

        #[tokio::test]
        async fn says_why_there_is_no_answer() {
            let folder = tempfile::tempdir().unwrap();
            LocalSet::new()
                .run_until(async {
                    let ask = probe(folder.path(), "exit 0");
                    let cwd = folder.path().to_string_lossy().into_owned();
                    assert_eq!(ask(cwd, false).await, Err("claude ended before answering initialize".to_owned()));
                    assert!(ask("/nowhere/at/all".into(), false).await.unwrap_err().starts_with("spawn "));
                })
                .await;
        }

        #[tokio::test(start_paused = true)]
        async fn gives_up_after_twenty_seconds_and_leaves_no_process() {
            let folder = tempfile::tempdir().unwrap();
            LocalSet::new()
                .run_until(async {
                    let ask = probe(folder.path(), "echo $$ > pid; exec sleep 60");
                    let asked = tokio::time::Instant::now();
                    let pid = folder.path().join("pid");
                    let waiting = tokio::task::spawn_local(ask(folder.path().to_string_lossy().into_owned(), false));
                    // the clock is held while the script writes its pid
                    while std::fs::read_to_string(&pid).unwrap_or_default().is_empty() {
                        std::thread::sleep(Duration::from_millis(5));
                        yield_now().await;
                    }
                    assert_eq!(waiting.await.unwrap(), Err("no answer to initialize".to_owned()));
                    assert!(asked.elapsed() >= PROBE_TIMEOUT);
                    assert!(gone(&pid).await);
                })
                .await;
        }

        #[tokio::test]
        async fn kills_it_when_the_asking_is_given_up() {
            let folder = tempfile::tempdir().unwrap();
            LocalSet::new()
                .run_until(async {
                    let ask = probe(folder.path(), "echo $$ > pid; exec sleep 60");
                    let pid = folder.path().join("pid");
                    assert!(timeout(Duration::from_millis(500), ask(folder.path().to_string_lossy().into_owned(), false)).await.is_err());
                    assert!(gone(&pid).await);
                })
                .await;
        }
    }
}
