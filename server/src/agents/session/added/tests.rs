//! The old `workers/custom-agent.test.ts`, carried over: an agent the user added, and OpenCode's permission modes.

use std::fs;
use std::path::{Path, PathBuf};

use fancy_regex::Regex;
use serde_json::Value;
use shared::types::{PermissionMode, Secret};

use super::*;
use crate::agents::specs::agents::{LaunchTools, open_code_mode_env, spec_of};

/// A file the user may run.
fn program(folder: &Path, name: &str, content: &str) -> PathBuf {
    let file = folder.join(name);
    fs::write(&file, content).unwrap();
    #[cfg(unix)]
    fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    file
}

/// A folder holding `my-agent`, and an environment whose PATH is that folder.
fn setup() -> (tempfile::TempDir, PathBuf, Environment) {
    let bin = tempfile::tempdir().unwrap();
    let file = if cfg!(windows) { program(bin.path(), "my-agent.cmd", "@echo off\n") } else { program(bin.path(), "my-agent", "#!/bin/sh\n") };
    let here = bin.path().to_string_lossy().into_owned();
    let env = Environment::from([("PATH".to_owned(), here.clone()), ("HOME".to_owned(), here)]);
    (bin, file, env)
}

fn found(line: &str, env: &Environment, node: Option<&str>) -> Option<(PathBuf, Vec<String>)> {
    find_added_agent(line, env, node).map(|launch| (PathBuf::from(launch.file), launch.args))
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// finds its program on the cleaned PATH and passes the arguments and the line’s own environment
#[test]
fn finds_its_program_on_the_cleaned_path_and_passes_its_arguments_and_environment() {
    let (_bin, file, env) = setup();
    let launch = find_added_agent("MODEL_PROVIDER=ollama my-agent --acp \"two words\"", &env, None).unwrap();
    assert_eq!((PathBuf::from(&launch.file), &launch.args), (file, &words(&["--acp", "two words"])));
    let mut expected = env.clone();
    expected.insert("MODEL_PROVIDER".to_owned(), "ollama".to_owned());
    assert_eq!(launch.env, expected);
    assert_eq!(launch.masked.iter().map(Secret::expose).collect::<Vec<_>>(), ["ollama"]);
}

/// runs a Node script on the recent Node found, not on the PATH’s
#[cfg(unix)]
#[test]
fn runs_a_node_script_on_the_recent_node_found() {
    let (bin, file, env) = setup();
    let node = "/opt/node22/bin/node";
    for first in ["#!/usr/bin/env node\n", "#!/usr/local/bin/node\n", "#! node \r\n"] {
        let script = program(bin.path(), "node-agent", &format!("{first}console.log(1);\n"));
        assert_eq!(found("node-agent acp", &env, Some(node)), Some((PathBuf::from(node), words(&[&script.to_string_lossy(), "acp"]))), "{first:?}");
    }
    let other = program(bin.path(), "nodemon-agent", "#!/usr/bin/env nodemon\n");
    assert_eq!(found("nodemon-agent", &env, Some(node)).unwrap().0, other);
    assert_eq!(found("my-agent acp", &env, Some(node)).unwrap().0, file, "another program starts as it is");
}

/// finds the catalog’s agents by their program, without running any
#[cfg(unix)]
#[test]
fn finds_the_catalogs_agents_by_their_program_without_running_any() {
    let folder = tempfile::tempdir().unwrap();
    program(folder.path(), "goose", "#!/bin/sh\ntouch \"$0.ran\"\n");
    let here = folder.path().to_string_lossy().into_owned();
    let env = Environment::from([("PATH".to_owned(), here.clone()), ("HOME".to_owned(), here)]);
    assert!(find_catalog(&env).contains(&"goose".to_owned()));
    assert!(!folder.path().join("goose.ran").exists());
}

/// takes an absolute path as it is
#[test]
fn takes_an_absolute_path_as_it_is() {
    let (_bin, file, env) = setup();
    let line = format!("{} acp", serde_json::to_string(&file.to_string_lossy()).unwrap());
    assert_eq!(found(&line, &env, None).unwrap().0, file);
}

/// is not launched when the line is refused or the program is not there
#[test]
fn is_not_launched_when_the_line_is_refused_or_the_program_is_not_there() {
    let (bin, _, env) = setup();
    let absent = format!("{} acp", bin.path().join("absent").display());
    for line in ["", "my-agent | tee log", "my-agent \"oops", "absent-agent acp", "./my-agent acp", &absent] {
        assert!(found(line, &env, None).is_none(), "{line:?}: no program is looked for relative to a folder");
    }
}

/// runs what a Windows .cmd shim points to, never the shim itself
#[test]
fn runs_what_a_windows_cmd_shim_points_to() {
    let shims = tempfile::tempdir().unwrap();
    let folder = shims.path();
    let launch = |file: &Path| AgentLaunch { file: file.to_string_lossy().into_owned(), args: words(&["acp"]), env: Environment::new(), masked: Vec::new() };
    let run = |file: &Path, windows: bool| {
        let launch = unshimmed(launch(file), windows);
        (launch.file, launch.args)
    };
    let as_is = |file: &Path| (file.to_string_lossy().into_owned(), words(&["acp"]));
    let script = program(
        folder,
        "script.cmd",
        "@ECHO off\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n)\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\node_modules\\opencode-ai\\bin\\opencode\" %*\r\n",
    );
    let target = folder.join("node_modules").join("opencode-ai").join("bin").join("opencode").to_string_lossy().into_owned();
    assert_eq!(run(&script, true), ("node.exe".to_owned(), vec![target, "acp".to_owned()]));
    program(folder, "node.exe", "");
    assert_eq!(run(&script, true).0, folder.join("node.exe").to_string_lossy(), "the node next to the shim first");
    let native = program(folder, "native.cmd", "@ECHO off\r\n\"%~dp0\\node_modules\\kimi\\kimi.exe\"   %*\r\n");
    let exe = folder.join("node_modules").join("kimi").join("kimi.exe").to_string_lossy().into_owned();
    assert_eq!(run(&native, true), (exe, words(&["acp"])));
    let unknown = program(folder, "unknown.cmd", "@echo off\r\nkimi %*\r\n");
    assert_eq!(run(&unknown, true), as_is(&unknown));
    assert_eq!(run(&script, false), as_is(&script));
}

/// is never found by name like the registry’s agents
#[test]
fn is_never_found_by_name_like_the_registrys_agents() {
    assert!(spec_of("acp-goose").launch("x", LaunchTools::default(), &Environment::new()).is_none());
    assert!(spec_of("acp-goose").lenient_modes);
    assert!(!spec_of("opencode").lenient_modes);
}

fn permission(mode: &PermissionMode) -> Value {
    open_code_mode_env(mode).get("OPENCODE_CONFIG_CONTENT").map_or(Value::Null, |content| serde_json::from_str::<Value>(content).unwrap()["permission"].clone())
}

/// What OpenCode decides for a tool and a pattern: its build agent's `* allow`, then the inline rules, the last match
/// winning (seen with `opencode debug agent build`).
fn decides(mode: &PermissionMode, tool: &str, pattern: &str) -> String {
    let glob = |rule: &str, value: &str| Regex::new(&format!("^{}$", fancy_regex::escape(rule).replace(r"\*", ".*"))).unwrap().is_match(value).unwrap();
    let mut decided = "allow".to_owned();
    for (name, value) in permission(mode).as_object().unwrap() {
        let rules: Vec<(String, String)> = match value.as_str() {
            Some(action) => vec![("*".to_owned(), action.to_owned())],
            None => value.as_object().unwrap().iter().map(|(each, action)| (each.clone(), action.as_str().unwrap().to_owned())).collect(),
        };
        for (each, action) in rules {
            if glob(name, tool) && glob(&each, pattern) {
                decided = action;
            }
        }
    }
    decided
}

/// asks for every tool first, MCP tools included, then allows what only reads, in every mode, auto included
#[test]
fn asks_for_every_tool_first_then_allows_what_only_reads() {
    use PermissionMode::{AcceptEdits, Auto, Manual, Plan};
    for mode in [Manual, AcceptEdits, Plan, Auto] {
        assert_eq!(permission(&mode).as_object().unwrap().keys().next().unwrap(), "*", "{mode:?}: \"*\" leads, so the rules after it win");
        for tool in ["bash", "webfetch", "websearch", "task", "open-space_create_session", "open-space_create_trigger", "playwright_browser_click"] {
            assert_eq!(decides(&mode, tool, "*"), "ask", "{mode:?} {tool}");
        }
        for tool in ["read", "glob", "grep", "list", "todowrite", "todoread"] {
            assert_eq!(decides(&mode, tool, "*"), "allow", "{mode:?} {tool}");
        }
        assert_eq!(decides(&mode, "read", "/work/.env"), "ask", "{mode:?}: a .env file is still asked, as OpenCode does");
    }
    assert_eq!(decides(&Manual, "edit", "*"), "ask");
    assert_eq!(decides(&AcceptEdits, "edit", "*"), "allow");
    assert_eq!(decides(&Auto, "edit", "*"), "allow", "auto edits as accept edits does, and puts the rest to Snowkite");
    assert_eq!(decides(&Auto, "bash", "*"), "ask");
}

/// never lets plan write: its plan agent, and edits denied on top
#[test]
fn never_lets_plan_write() {
    assert_eq!(spec_of("opencode").session_modes(&PermissionMode::Plan), ["plan"]);
    assert_eq!(decides(&PermissionMode::Plan, "edit", "*"), "deny");
}

/// is the registry’s modeEnv
#[test]
fn is_the_registrys_mode_env() {
    assert_eq!(spec_of("opencode").mode_env(&PermissionMode::Plan), open_code_mode_env(&PermissionMode::Plan));
    assert!(spec_of("codex").mode_env(&PermissionMode::Plan).is_empty());
}
