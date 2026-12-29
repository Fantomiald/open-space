//! What the tests of this folder share.

use std::path::Path;
use std::sync::LazyLock;

/// `process.execPath`: the node the tests of the old server ran their commands with, the same under sh and cmd.
pub fn node_path() -> &'static str {
    static PATH: LazyLock<String> = LazyLock::new(|| {
        let said = std::process::Command::new("node").args(["-p", "process.execPath"]).output().expect("node is installed");
        String::from_utf8(said.stdout).expect("a path").trim().to_owned()
    });
    &PATH
}

/// A command that runs `code` with node.
pub fn node(folder: &Path, name: &str, code: &str) -> String {
    let file = folder.join(format!("{name}.cjs"));
    std::fs::write(&file, code).expect("a script written");
    format!("\"{}\" \"{}\"", node_path(), file.display())
}

/// False once the process is gone. One that just ended stays a moment until it is reaped: it has a little time.
#[cfg(unix)]
pub async fn alive_after_a_while(pid: i32) -> bool {
    for _ in 0..100 {
        // SAFETY: kill with signal 0 only looks, and touches no memory
        if unsafe { libc::kill(pid, 0) } != 0 {
            return false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    true
}
