//! PowerShell, for what Windows has no other door to.

use std::path::Path;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use tokio::process::Command;

use super::text;

/// How long a script of ours has, unless it says otherwise.
pub const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OUTPUT: usize = 2 * 1024 * 1024;

/// Runs static PowerShell source and gives what it wrote. User data travels through `values`, environment variables, never
/// through the source. Err: what it wrote on its error output, or why it did not run.
pub async fn script(script: &str, values: &[(&str, &str)], timeout: Duration) -> Result<String, String> {
    let system_root = std::env::var("SystemRoot").ok().filter(|root| !root.is_empty());
    run(Path::new(system_root.as_deref().unwrap_or("C:\\Windows")), script, values, timeout).await
}

/// Sends a file or a folder to the Recycle Bin. On a drive without one (network share, some USB keys), Windows deletes it,
/// as the Mac does without a Trash.
pub async fn recycle(target: &Path, folder: bool) -> Result<(), String> {
    let target = target.to_str().ok_or("the path is no text")?;
    script(&recycle_source(folder), &[("OPEN_SPACE_RECYCLE_FILE", target)], TIMEOUT).await.map(drop)
}

async fn run(system_root: &Path, script: &str, values: &[(&str, &str)], timeout: Duration) -> Result<String, String> {
    let executable = system_root.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    let source = format!("$ErrorActionPreference = 'Stop'; [Console]::OutputEncoding = [Text.UTF8Encoding]::new(); {script}");
    let mut command = Command::new(executable);
    command.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded(&source)]).envs(values.iter().copied()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let done = tokio::time::timeout(timeout, command.output()).await.map_err(|_| format!("PowerShell did not answer in {} s", timeout.as_secs()))?;
    let done = done.map_err(|error| error.to_string())?;
    // ponytail: checked once it has all been read, a script of ours writes a few lines
    if done.stdout.len().max(done.stderr.len()) > MAX_OUTPUT {
        return Err("PowerShell wrote too much".to_owned());
    }
    let said = |bytes: &[u8]| text::trim(&String::from_utf8_lossy(bytes)).to_owned();
    if done.status.success() {
        return Ok(said(&done.stdout));
    }
    let why = said(&done.stderr);
    Err(if why.is_empty() { format!("PowerShell failed ({})", done.status) } else { why })
}

/// What -EncodedCommand takes: base64 of UTF-16LE.
fn encoded(source: &str) -> String {
    STANDARD.encode(source.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>())
}

fn recycle_source(folder: bool) -> String {
    let method = if folder { "DeleteDirectory" } else { "DeleteFile" };
    format!(
        "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::{method}($env:OPEN_SPACE_RECYCLE_FILE, 'OnlyErrorDialogs', 'SendToRecycleBin', 'ThrowException')"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_command_as_node_did() {
        // Buffer.from('a é 😀', 'utf16le').toString('base64')
        assert_eq!(encoded("a é 😀"), "YQAgAOkAIAA92ADe");
    }

    #[test]
    fn never_writes_the_path_into_the_source() {
        for (folder, method) in [(true, "::DeleteDirectory($env:OPEN_SPACE_RECYCLE_FILE, "), (false, "::DeleteFile($env:OPEN_SPACE_RECYCLE_FILE, ")] {
            let source = recycle_source(folder);
            assert!(source.contains(method) && source.contains("'SendToRecycleBin', 'ThrowException'"), "{source}");
        }
    }

    /// A SystemRoot whose PowerShell is a shell script.
    #[cfg(unix)]
    fn stand_in(body: &str) -> tempfile::TempDir {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("System32/WindowsPowerShell/v1.0");
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("powershell.exe");
        std::fs::write(&program, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        root
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn gives_what_the_script_wrote() {
        let root = stand_in("printf ' \\n%s\\n%s\\n\\n' \"$*\" \"$A_VALUE\"");
        let said = run(root.path(), "Get-Date", &[("A_VALUE", "it's $here")], Duration::from_secs(5)).await.unwrap();
        let source = "$ErrorActionPreference = 'Stop'; [Console]::OutputEncoding = [Text.UTF8Encoding]::new(); Get-Date";
        assert_eq!(said, format!("-NoLogo -NoProfile -NonInteractive -EncodedCommand {}\nit's $here", encoded(source)));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn says_why_it_failed() {
        let root = stand_in("echo ' Access is denied. ' >&2; exit 1");
        assert_eq!(run(root.path(), "x", &[], Duration::from_secs(5)).await, Err("Access is denied.".to_owned()));
        let silent = stand_in("exit 3");
        assert!(run(silent.path(), "x", &[], Duration::from_secs(5)).await.unwrap_err().contains('3'));
        let slow = stand_in("sleep 30");
        assert!(run(slow.path(), "x", &[], Duration::from_millis(200)).await.unwrap_err().contains("did not answer"));
        assert!(run(Path::new("/nowhere"), "x", &[], Duration::from_secs(5)).await.is_err());
        let talkative = stand_in("head -c 3000000 /dev/zero");
        assert!(run(talkative.path(), "x", &[], Duration::from_secs(5)).await.unwrap_err().contains("too much"));
    }
}
