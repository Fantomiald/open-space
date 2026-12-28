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

/// `COPYENGINE_E_RECYCLE_FORCE_NUKE`: the drive has no Recycle Bin.
const NO_RECYCLE_BIN: i32 = 0x8027_0036_u32 as i32;

/// `COPYENGINE_E_SHARING_VIOLATION_SRC`: a process still has it, or works in it.
const STILL_HELD: i32 = 0x8027_0027_u32 as i32;

/// Sends a file or a folder to the Recycle Bin, by the shell itself (a PowerShell started for it did not always answer
/// in time). On a drive without one (network share, some USB keys) it is deleted, as the Mac does without a Trash. What
/// the Recycle Bin refuses for another reason (too large, in use) stays where it is.
pub async fn recycle(target: &Path, folder: bool) -> Result<(), String> {
    let target = target.to_owned();
    // on a thread of its own: the shell takes its time with a large folder or a slow share
    tokio::task::spawn_blocking(move || recycled(once_let_go(|| trash::delete(&target)), &target, folder)).await.map_err(|error| error.to_string())?
}

/// Tried again for a moment while it is held: a program just ended, or an antivirus reading a new file, lets go late.
fn once_let_go(mut delete: impl FnMut() -> Result<(), trash::Error>) -> Result<(), trash::Error> {
    let mut attempt = 1;
    loop {
        match delete() {
            Err(trash::Error::Os { code: STILL_HELD, .. }) if attempt < 10 => std::thread::sleep(Duration::from_millis(attempt * 50)),
            done => return done,
        }
        attempt += 1;
    }
}

/// What the Recycle Bin answered.
fn recycled(done: Result<(), trash::Error>, target: &Path, folder: bool) -> Result<(), String> {
    match done {
        Err(trash::Error::Os { code: NO_RECYCLE_BIN, .. }) => {
            let removed = if folder { std::fs::remove_dir_all(target) } else { std::fs::remove_file(target) };
            removed.map_err(|error| error.to_string())
        }
        Err(trash::Error::Os { description, .. }) => Err(description),
        done => done.map_err(|error| error.to_string()),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_command_as_node_did() {
        // Buffer.from('a é 😀', 'utf16le').toString('base64')
        assert_eq!(encoded("a é 😀"), "YQAgAOkAIAA92ADe");
    }

    #[test]
    fn tries_again_while_something_still_holds_it() {
        let refused = |code: u32| Err(trash::Error::Os { code: code as i32, description: "refused".to_owned() });
        let mut calls = 0;
        // a process just ended: Windows lets go of the folder it worked in a moment later
        let done = once_let_go(|| {
            calls += 1;
            if calls < 3 { refused(0x8027_0027) } else { Ok(()) }
        });
        assert!(done.is_ok() && calls == 3, "{calls}");
        for (code, tries) in [(0x8027_0027, 10), (0x8027_0021, 1)] {
            let mut calls = 0;
            let done = once_let_go(|| {
                calls += 1;
                refused(code)
            });
            assert!(done.is_err() && calls == tries, "{calls}");
        }
    }

    #[test]
    fn deletes_only_where_there_is_no_recycle_bin() {
        let base = tempfile::tempdir().unwrap();
        let (file, folder) = (base.path().join("a.txt"), base.path().join("docs"));
        std::fs::write(&file, "made up").unwrap();
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("b.txt"), "made up").unwrap();
        let refused = |code: u32| Err(trash::Error::Os { code: code as i32, description: "refused".to_owned() });
        // access denied, too large for the Recycle Bin, the Recycle Bin not found: all of it stays
        for code in [0x8027_0021, 0x8027_0037, 0x8027_003a] {
            assert!(recycled(refused(code), &file, false).unwrap_err().contains("refused"));
            assert!(recycled(refused(code), &folder, true).is_err());
        }
        assert_eq!(recycled(Ok(()), &file, false), Ok(()));
        assert!(file.exists() && folder.join("b.txt").exists());
        // a drive without one: a network share, some USB keys
        assert_eq!(recycled(refused(0x8027_0036), &file, false), Ok(()));
        assert_eq!(recycled(refused(0x8027_0036), &folder, true), Ok(()));
        assert!(!file.exists() && !folder.exists());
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
