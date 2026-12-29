//! A headless Chrome of ours left on its profile, on Windows (the Unix lock file is read in launch.rs).

use std::path::Path;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use crate::base::{json, windows};

/// Windows argv quoting: quotes group spaces; only backslashes before a quote are escapes.
pub fn windows_arguments(command: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    let mut characters = command.chars().peekable();
    while let Some(character) = characters.next() {
        // JavaScript's \s: the byte order mark is one, U+0085 is not
        if !quoted && (character == '\u{feff}' || character.is_whitespace() && character != '\u{85}') {
            if started {
                args.push(std::mem::take(&mut word));
                started = false;
            }
            continue;
        }
        started = true;
        match character {
            '\\' => {
                let mut count = 1;
                while characters.next_if_eq(&'\\').is_some() {
                    count += 1;
                }
                if characters.next_if_eq(&'"').is_some() {
                    word.extend(std::iter::repeat_n('\\', count / 2));
                    if count % 2 == 1 {
                        word.push('"');
                    } else {
                        quoted = !quoted;
                    }
                } else {
                    word.extend(std::iter::repeat_n('\\', count));
                }
            }
            '"' => quoted = !quoted,
            other => word.push(other),
        }
    }
    if started {
        args.push(word);
    }
    args
}

/// `path.win32.resolve` of an absolute path, in lower case.
fn windows_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split(['\\', '/']) {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    parts.join("\\").to_lowercase()
}

fn same_path(one: &str, other: &str) -> bool {
    windows_path(one) == windows_path(other)
}

pub fn owns_browser(command: &str, executable: &str, profile: &str, chrome: &str) -> bool {
    same_path(executable, chrome) && owns_arguments(&windows_arguments(command), profile)
}

fn owns_arguments(args: &[String], profile: &str) -> bool {
    let folder = args.iter().find_map(|arg| arg.strip_prefix("--user-data-dir="));
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    folder.is_some_and(|folder| !folder.is_empty() && same_path(folder, profile)) && has("--headless=new") && has("--remote-debugging-port=0")
}

fn port_file(profile: &Path) -> String {
    std::fs::read_to_string(profile.join("DevToolsActivePort")).unwrap_or_default()
}

/// Close through Chrome's own protocol: no administrator rights or Windows process command-line access needed.
pub async fn close_browser_profile(profile: &Path, chrome: &str) -> bool {
    let written = port_file(profile);
    let mut lines = written.trim().lines();
    let port = lines.next().and_then(|port| port.parse::<u16>().ok()).filter(|port| *port > 0);
    let path = lines.next().unwrap_or_default();
    let id = path.strip_prefix("/devtools/browser/").unwrap_or_default();
    let Some(port) = port.filter(|_| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')) else {
        return false;
    };
    let profile = profile.to_string_lossy();
    let closing = async {
        let (mut socket, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}{path}")).await.ok()?;
        socket.send(Message::text(json!({ "id": 1, "method": "Browser.getBrowserCommandLine" }).to_string())).await.ok()?;
        loop {
            let message = socket.next().await?.ok()?;
            let answer = json::parse(message.to_text().ok()?)?;
            if answer["id"] != 1 {
                continue;
            }
            let args: Vec<String> = answer["result"]["arguments"].as_array()?.iter().map(|arg| arg.as_str().map(str::to_owned)).collect::<Option<_>>()?;
            if !same_path(args.first()?, chrome) || !owns_arguments(&args, &profile) {
                return None;
            }
            break;
        }
        socket.send(Message::text(json!({ "id": 2, "method": "Browser.close" }).to_string())).await.ok()?;
        while let Some(Ok(_)) = socket.next().await {}
        // Give Chrome time to release the profile's filesystem lock after its debug socket closes.
        tokio::time::sleep(Duration::from_millis(150)).await;
        Some(())
    };
    tokio::time::timeout(Duration::from_secs(4), closing).await.ok().flatten().is_some()
}

const LIST: &str = r#"ConvertTo-Json -Compress -InputObject @(Get-CimInstance Win32_Process -Filter "Name = 'chrome.exe' OR Name = 'msedge.exe' OR Name = 'brave.exe' OR Name = 'chromium.exe'" | Select-Object ProcessId, ExecutablePath, CommandLine, @{n='Created';e={$_.CreationDate.ToUniversalTime().Ticks.ToString()}})"#;

const STOP: &str = r"
      $browser = Get-CimInstance Win32_Process -Filter ('ProcessId = ' + $env:OPEN_SPACE_BROWSER_PID)
      if ($browser -and $browser.ExecutablePath -eq $env:OPEN_SPACE_BROWSER_EXE -and $browser.CommandLine -ceq $env:OPEN_SPACE_BROWSER_COMMAND -and $browser.CreationDate.ToUniversalTime().Ticks.ToString() -eq $env:OPEN_SPACE_BROWSER_CREATED) {
        & $env:SystemRoot\System32\taskkill.exe /PID $browser.ProcessId /T /F | Out-Null
        if ($LASTEXITCODE -ne 0 -and (Get-Process -Id $browser.ProcessId -ErrorAction SilentlyContinue)) { throw 'Cannot stop previous Snowkite browser' }
      }";

/// Only our headless browser on this exact profile; recheck identity immediately before stopping its tree.
pub async fn recover_windows_browser(profile: &Path, chrome: &str) -> Result<(), String> {
    if port_file(profile).is_empty() || close_browser_profile(profile, chrome).await {
        return Ok(());
    }
    let listed = windows::script(LIST, &[], windows::TIMEOUT).await?;
    let candidates = json::parse(&listed).ok_or("PowerShell listed no processes")?;
    for candidate in json::as_array(&candidates) {
        let text = |name: &str| candidate[name].as_str();
        let pid = candidate["ProcessId"].as_u64().filter(|pid| *pid > 0);
        let (Some(pid), Some(executable), Some(command), Some(created)) = (pid, text("ExecutablePath"), text("CommandLine"), text("Created")) else {
            continue;
        };
        if !owns_browser(command, executable, &profile.to_string_lossy(), chrome) {
            continue;
        }
        let pid = Value::from(pid).to_string();
        let values =
            [("OPEN_SPACE_BROWSER_PID", pid.as_str()), ("OPEN_SPACE_BROWSER_EXE", executable), ("OPEN_SPACE_BROWSER_COMMAND", command), ("OPEN_SPACE_BROWSER_CREATED", created)];
        windows::script(STOP, &values, windows::TIMEOUT).await?;
    }
    Ok(())
}
