//! server/tailscale.ts: the phone's access. `tailscale serve` gives this computer an https address on the user's tailnet
//! (https://<computer>.<tailnet>.ts.net, a real certificate) and hands its requests to the bridge on 127.0.0.1, keeping
//! that name as the Host. Https makes the page a secure context on the phone (copy buttons, notifications), and the bridge
//! never listens beyond the loopback. Only the user's own Tailscale devices reach that address.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use shared::accounts::mods::PHONE_MODS_PORT;
use tokio::io::AsyncReadExt as _;
use tokio::process::Command;

use crate::base::environment::Environment;
use crate::base::{json, text};

const TIMEOUT: Duration = Duration::from_secs(15);
const HTTPS_PORT: u16 = 443;

/// The CLI of the Mac app (App Store or standalone), else Homebrew's or the open-source package's.
#[cfg(not(windows))]
fn candidates(_: &Environment) -> Vec<PathBuf> {
    ["/Applications/Tailscale.app/Contents/MacOS/Tailscale", "/opt/homebrew/bin/tailscale", "/usr/local/bin/tailscale", "/usr/bin/tailscale"].map(PathBuf::from).into()
}

/// The Windows installer's.
#[cfg(windows)]
fn candidates(env: &Environment) -> Vec<PathBuf> {
    // Windows reads the name of a variable whatever its case
    let program_files = env.iter().find(|(name, _)| name.eq_ignore_ascii_case("ProgramFiles")).map_or("C:/Program Files", |(_, value)| value);
    vec![Path::new(program_files).join("Tailscale").join("tailscale.exe")]
}

/// OFFICE_TAILSCALE names another program to run in its place, as CLAUDE_BIN does: the computer's own is then never run.
pub fn find_tailscale(env: &Environment) -> Option<PathBuf> {
    let named = env.get("OFFICE_TAILSCALE").filter(|file| !file.is_empty()).map(|file| vec![PathBuf::from(file)]);
    named.unwrap_or_else(|| candidates(env)).into_iter().find(|file| file.exists())
}

/// This computer's name on the tailnet, from `tailscale status --json`; None when Tailscale is stopped or signed out.
pub fn tailscale_name(status: &Value) -> Option<String> {
    let dns = status["Self"]["DNSName"].as_str().filter(|_| status["BackendState"] == "Running")?;
    let name = dns.strip_suffix('.').unwrap_or(dns).to_lowercase();
    let label = |label: &str| !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    (name.contains('.') && name.split('.').all(label)).then_some(name)
}

/// The login of this computer's owner on the tailnet (Self.UserID in User), lowercased; None when Tailscale does not say.
pub fn tailscale_owner(status: &Value) -> Option<String> {
    let id = &status["Self"]["UserID"];
    let id = id.as_str().map_or_else(|| id.to_string(), str::to_owned);
    let login = text::trim(status["User"][&id]["LoginName"].as_str()?).to_lowercase();
    (!login.is_empty()).then_some(login)
}

/// What the CLI prints; an error says what it said on the way out.
async fn run(cli: &Path, args: &[&str]) -> Result<String, String> {
    run_within(cli, args, TIMEOUT).await
}

/// `run` with its time limit given: the CLI is stopped past it, and what it had said by then is the error.
pub(super) async fn run_within(cli: &Path, args: &[&str], limit: Duration) -> Result<String, String> {
    let mut command = Command::new(cli);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    // the Mac app's binary only acts as the CLI when it sees a terminal (TERM): launched from the Dock, Atrium has none
    if std::env::var_os("TERM").is_none_or(|term| term.is_empty()) {
        command.env("TERM", "dumb");
    }
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let (mut printed, mut complained) = (Vec::new(), Vec::new());
    let (mut stdout, mut stderr) = (child.stdout.take().expect("piped"), child.stderr.take().expect("piped"));
    let done = tokio::time::timeout(limit, async { tokio::join!(child.wait(), stdout.read_to_end(&mut printed), stderr.read_to_end(&mut complained)).0 }).await;
    if let Ok(Ok(status)) = &done
        && status.success()
    {
        return Ok(String::from_utf8_lossy(&printed).into_owned());
    }
    let said = text::trim(&String::from_utf8_lossy(&complained)).to_owned();
    Err(if said.is_empty() { format!("Command failed: tailscale {}", args.join(" ")) } else { said })
}

/// What `tailscale status --json` tells of this computer.
#[derive(Debug, Default, PartialEq)]
pub struct Seen {
    pub name: Option<String>,
    pub owner: Option<String>,
}

pub async fn read_tailscale(cli: &Path) -> Seen {
    let status = run(cli, &["status", "--json"]).await.ok().and_then(|out| json::parse(&out));
    status.map_or_else(Seen::default, |status| Seen { name: tailscale_name(&status), owner: tailscale_owner(&status) })
}

/// Whether `tailscale serve status --json` (its ServeConfig) still hands https://<name> (`https_port`) to the bridge on
/// this port: someone may have run `tailscale serve reset`, or another program may have put its own server there.
pub fn serves_bridge(config: &Value, name: &str, port: u16, https_port: u16) -> bool {
    let Some(proxy) = config["Web"][format!("{name}:{https_port}")]["Handlers"]["/"]["Proxy"].as_str() else { return false };
    let target = text::trim(proxy);
    let target = target.strip_prefix("http://").or_else(|| target.strip_prefix("https://")).unwrap_or(target);
    let number = target.strip_prefix("127.0.0.1:").or_else(|| target.strip_prefix("localhost:"));
    let number = number.map(|number| number.strip_suffix('/').unwrap_or(number));
    number.filter(|number| number.bytes().all(|byte| byte.is_ascii_digit())).and_then(|number| number.parse::<u16>().ok()) == Some(port)
}

/// What `tailscale serve status --json` says; None when Tailscale did not say (its CLI failed).
async fn serve_config(cli: &Path) -> Option<Value> {
    let out = run(cli, &["serve", "status", "--json"]).await.ok()?;
    // nothing served: an empty config, or no output at all
    let out = text::trim(&out);
    if out.is_empty() { Some(json!({})) } else { json::parse(out) }
}

/// Whether the bridge is still what https://<name> serves; None when Tailscale did not say (its CLI failed).
pub async fn bridge_served(cli: &Path, name: &str, port: u16) -> Option<bool> {
    Some(serves_bridge(&serve_config(cli).await?, name, port, HTTPS_PORT))
}

/// Serves the bridge on https://<name> (port 443). It fails while HTTPS certificates are off in the tailnet's DNS
/// settings.
pub async fn serve_bridge(cli: &Path, port: u16) -> Result<(), String> {
    run(cli, &["serve", "--bg", &format!("--https={HTTPS_PORT}"), &format!("http://127.0.0.1:{port}")]).await.map(drop)
}

/// The mods on https://<name>:8443: each under its own name on the Mac (<mod>.localhost), which the phone cannot reach.
pub async fn serve_mods(cli: &Path, mods_port: u16) -> Result<(), String> {
    run(cli, &["serve", "--bg", &format!("--https={PHONE_MODS_PORT}"), &format!("http://127.0.0.1:{mods_port}")]).await.map(drop)
}

/// Switches off what is served under `name`: 443 and the mods port, each only if it still points at our own ports
/// (another program may hold it now). The https ports left alone; nothing is switched off when Tailscale does not say.
pub async fn stop_serving(cli: &Path, name: &str, port: u16, mods_port: u16) -> Result<Vec<u16>, String> {
    let Some(config) = serve_config(cli).await else { return Ok(vec![HTTPS_PORT, PHONE_MODS_PORT]) };
    let mut left = Vec::new();
    for (https_port, ours) in [(HTTPS_PORT, port), (PHONE_MODS_PORT, mods_port)] {
        if serves_bridge(&config, name, ours, https_port) {
            run(cli, &["serve", &format!("--https={https_port}"), "off"]).await?;
        } else {
            left.push(https_port);
        }
    }
    Ok(left)
}
