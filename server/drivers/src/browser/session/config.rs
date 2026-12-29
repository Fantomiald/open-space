//! What a session's claude is told about its browsers: the --mcp-config of its Playwright server, the --agents of its
//! testers.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::SystemTime;

use serde_json::{Value, json};
use shared::accounts::browser::{CHROME_SERVER, PLAYWRIGHT_SERVER, SHARED_SERVER};
use shared::types::AccountsBrowser;

use crate::base::json::{self, Json, as_json};
use crate::i18n::PromptTester;

/// The package the default server runs, at the version it was tried with: a new one goes through the ignored test of
/// real_tests.rs, and must stay on a Playwright the shared browser's filter was read against (`ALLOWED`, shared/filter.rs).
const PLAYWRIGHT_MCP: &str = "@playwright/mcp@0.0.88";

/// Testers a session can run at once, each with a browser of its own (lanes 1 to TESTERS).
pub const TESTERS: u32 = 4;

/// The name the session's Claude launches the nth tester by (the Agent tool's subagent_type).
pub fn tester_agent(lane: u32) -> String {
    format!("browser-tester-{lane}")
}

/// The lane of a tester from its subagent_type, 0 for any other sub-agent.
pub fn tester_lane(kind: &str) -> u32 {
    let lane = kind.strip_prefix("browser-tester-").filter(|lane| lane.bytes().all(|digit| digit.is_ascii_digit()));
    lane.and_then(|lane| lane.parse().ok()).unwrap_or(0)
}

/// Options of the Playwright MCP server that pick another browser than the one given by --cdp-endpoint, with how many
/// values follow each.
const BROWSER_FLAGS: [(&str, usize); 10] = [
    ("--cdp-endpoint", 1),
    ("--cdp-header", 1),
    ("--browser", 1),
    ("--executable-path", 1),
    ("--user-data-dir", 1),
    ("--device", 1),
    ("--viewport-size", 1),
    ("--headless", 0),
    ("--isolated", 0),
    ("--extension", 0),
];

/// The user's own Playwright server in ~/.claude.json, if there is one.
fn own_playwright(user_servers: &Json) -> Option<(&String, &Value)> {
    user_servers.iter().find(|(name, server)| {
        let args = as_json(server).get("args").and_then(Value::as_array);
        *name == PLAYWRIGHT_SERVER || args.is_some_and(|args| args.iter().any(|arg| arg.as_str().is_some_and(|arg| arg.contains("@playwright/mcp"))))
    })
}

/// The program Playwright is started with, to be looked for before a session is given it: `npx`, which comes with
/// Node.js, or the one the user's own server names. None when only the start itself can say: a path from a folder, or a
/// server with a PATH of its own.
pub fn playwright_program(user_servers: &Json) -> Option<String> {
    let Some((_, server)) = own_playwright(user_servers) else { return Some("npx".to_owned()) };
    let server = as_json(server);
    let command = server.get("command")?.as_str()?;
    let relative = command.contains(['/', '\\']) && !std::path::Path::new(command).has_root();
    let own_path = server.get("env").and_then(|env| env.get("PATH")).is_some();
    (!relative && !own_path).then(|| command.to_owned())
}

/// Whether the user has a Playwright server of their own in ~/.claude.json.
pub fn has_own_playwright(user_servers: &Json) -> bool {
    own_playwright(user_servers).is_some()
}

/// The `npx` to start the default server with when it is not the one the PATH gives first, and the PATH it needs to find
/// its `node` there.
pub struct Npx {
    pub file: String,
    pub path: String,
}

/// The user's own Playwright server (from ~/.claude.json), else `npx @playwright/mcp`, pointed at `endpoint`, and run
/// through `filter` (the path of this program, as `playwright-filter`), which hides the session's keys in what it answers.
fn playwright_server(endpoint: &str, user_servers: &Json, filter: Option<&str>, npx: Option<&Npx>) -> (String, Value) {
    let found = own_playwright(user_servers);
    let program = npx.map_or("npx", |npx| npx.file.as_str());
    let mut server = match found {
        Some((_, server)) => as_json(server).clone(),
        None if cfg!(windows) => as_json(&json!({ "type": "stdio", "command": "cmd.exe", "args": ["/d", "/c", program, "-y", PLAYWRIGHT_MCP] })).clone(),
        None => as_json(&json!({ "type": "stdio", "command": program, "args": ["-y", PLAYWRIGHT_MCP] })).clone(),
    };
    if let (None, Some(npx)) = (found, npx) {
        server.insert("env".to_owned(), json!({ "PATH": npx.path }));
    }
    let mut args: Vec<Value> = Vec::new();
    let mut given = server.get("args").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
    while let Some(arg) = given.next() {
        let (flag, inline) = arg.split_once('=').map_or((arg, false), |(flag, _)| (flag, true));
        match BROWSER_FLAGS.iter().find(|(own, _)| *own == flag) {
            Some(&(_, values)) if !inline => {
                for _ in 0..values {
                    given.next();
                }
            }
            Some(_) => {}
            None => args.push(arg.into()),
        }
    }
    args.extend(["--cdp-endpoint".into(), endpoint.into()]);
    let command = server.get("command").and_then(Value::as_str).map(str::to_owned);
    if let (Some(filter), Some(command)) = (filter, command) {
        args.splice(0..0, ["playwright-filter".into(), command.into()]);
        server.insert("command".to_owned(), filter.into());
    }
    server.insert("args".to_owned(), args.into());
    (found.map_or_else(|| PLAYWRIGHT_SERVER.to_owned(), |(name, _)| name.clone()), server.into())
}

/// The --mcp-config of a session: its Playwright server (same name as the user's, so it takes its place) on its browser,
/// and with `shared_endpoint` a second one on the shared browser.
pub fn browser_mcp_config(endpoint: &str, user_servers: &Json, shared_endpoint: Option<&str>, filter: Option<&str>, npx: Option<&Npx>) -> String {
    let mut servers = Json::new();
    let (name, server) = playwright_server(endpoint, user_servers, filter, npx);
    servers.insert(name, server);
    if let Some(shared) = shared_endpoint {
        servers.insert(SHARED_SERVER.to_owned(), playwright_server(shared, user_servers, filter, npx).1);
    }
    json::stringify(&json!({ "mcpServers": servers }))
}

/// The --agents of a session: its testers, sub-agents whose Playwright server drives a browser of their own
/// (`<endpoint>/lane/<n>`), so that several test flows at once, each shown in Snowkite. One agent per lane: Claude Code runs
/// a single server for every run of a same agent, which would have them share a tab. The server has a name of its own, and
/// the session's Playwright tools are kept from it, like the user's own Chrome when the session has it (`chrome`).
pub fn tester_agents(endpoint: &str, user_servers: &Json, words: &PromptTester, shared_endpoint: Option<&str>, chrome: bool, filter: Option<&str>, npx: Option<&Npx>) -> String {
    let agents: Json = (1..=TESTERS)
        .map(|lane| {
            let (name, server) = playwright_server(&format!("{endpoint}/lane/{lane}"), user_servers, filter, npx);
            let own = format!("tester-browser-{lane}");
            let Some(shared_endpoint) = shared_endpoint else {
                let mut kept = vec![format!("mcp__{name}")];
                kept.extend(chrome.then(|| format!("mcp__{CHROME_SERVER}")));
                let prompt = words.prompt.replace("tester-browser", &own);
                return (tester_agent(lane), json!({ "description": words.description, "prompt": prompt, "mcpServers": [{ own: server }], "disallowedTools": kept }));
            };
            // its tabs of the shared browser are its own too, apart from the session's
            let shared = format!("tester-shared-{lane}");
            let prompt = format!("{}{}", words.prompt, words.shared).replace("tester-browser", &own).replace(SHARED_SERVER, &shared);
            let shared_server = playwright_server(&format!("{shared_endpoint}/lane/{lane}"), user_servers, filter, npx).1;
            let kept = [format!("mcp__{name}"), format!("mcp__{SHARED_SERVER}")];
            (tester_agent(lane), json!({ "description": words.description, "prompt": prompt, "mcpServers": [{ own: server }, { shared: shared_server }], "disallowedTools": kept }))
        })
        .collect();
    json::stringify(&agents)
}

/// The user's MCP servers in ~/.claude.json, read again only when the file changes (it can weigh a few MB).
pub fn user_mcp_servers(file: PathBuf) -> impl Fn() -> Json {
    let cache: RefCell<(Option<SystemTime>, Json)> = RefCell::default();
    move || {
        let mut cache = cache.borrow_mut();
        let Ok(changed) = std::fs::metadata(&file).and_then(|metadata| metadata.modified()) else {
            return Json::new();
        };
        if cache.0 != Some(changed) {
            let read = std::fs::read_to_string(&file).ok().and_then(|text| json::parse(&text));
            *cache = (Some(changed), read.map_or_else(Json::new, |read| as_json(&read["mcpServers"]).clone()));
        }
        cache.1.clone()
    }
}

/// Whether a session's --mcp-config gives it the shared browser.
pub fn has_shared_browser(mcp_config: Option<&str>) -> bool {
    mcp_config.and_then(json::parse).is_some_and(|config| as_json(&config["mcpServers"]).contains_key(SHARED_SERVER))
}

/// The browser through which a session reaches the user's signed-in accounts, the one chosen in the settings: none for a
/// session whose folder was not trusted, since both reach those accounts.
pub fn accounts_browser_of(chosen: AccountsBrowser, untrusted: bool) -> Option<AccountsBrowser> {
    (!untrusted).then_some(chosen)
}

/// Opens the user's own Chrome in the background when it is not running: Claude in Chrome only reaches an open Chrome (an
/// automaton's run at 8 am). macOS only; elsewhere the user keeps it open. `run` says whether the command succeeded.
pub async fn open_user_chrome<Done: Future<Output = bool>>(mac: bool, run: impl Fn(&'static str, &'static [&'static str]) -> Done) {
    // pgrep fails when no process has that name
    if mac && !run("pgrep", &["-x", "Google Chrome"]).await {
        run("open", &["-g", "-a", "Google Chrome"]).await;
    }
}

/// The `run` of [`open_user_chrome`] on this computer.
pub async fn run_quietly(command: &'static str, args: &'static [&'static str]) -> bool {
    let quiet = tokio::process::Command::new(command).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().await;
    quiet.is_ok_and(|status| status.success())
}
