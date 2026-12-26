//! The old `tailscale.test.ts`, and the CLI itself played by fake-tailscale.sh.

use std::path::Path;

use serde_json::{Value, json};

use crate::base::environment::Environment;
use crate::devices::linked::tailscale::{find_tailscale, serves_bridge, tailscale_name, tailscale_owner};

const NAME: &str = "studio.tail0000aa.ts.net";

fn env(path: &Path) -> Environment {
    [("OFFICE_TAILSCALE".to_owned(), path.to_string_lossy().into_owned())].into()
}

/// runs the program OFFICE_TAILSCALE names, and never the computer's own instead
#[test]
fn runs_the_program_it_is_named() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    assert_eq!(find_tailscale(&env(&folder.join("Cargo.toml"))), Some(folder.join("Cargo.toml")));
    assert_eq!(find_tailscale(&env(&folder.join("not-there"))), None);
}

/// reads the computer name of a running Tailscale
#[test]
fn reads_the_computer_name() {
    let status = json!({ "BackendState": "Running", "Self": { "DNSName": "Juliens-MacBook-Pro.tail875b6e.ts.net." } });
    assert_eq!(tailscale_name(&status).as_deref(), Some("juliens-macbook-pro.tail875b6e.ts.net"));
}

/// has none while Tailscale is stopped, signed out or answers oddly
#[test]
fn has_no_name_while_stopped_or_odd() {
    let status = |state: &str, name: &str| json!({ "BackendState": state, "Self": { "DNSName": name } });
    for refused in [
        status("Stopped", "mac.tail1.ts.net."),
        status("NeedsLogin", ""),
        status("Running", "evil.com/x"),
        status("Running", "nodot"),
        status("Running", "a..b"),
        status("Running", ".b.c"),
        status("Running", "a.b.."),
        json!({ "BackendState": "Running" }),
        json!(null),
        json!([]),
    ] {
        assert_eq!(tailscale_name(&refused), None, "{refused}");
    }
}

fn served(proxy: &str) -> Value {
    json!({ "TCP": { "443": { "HTTPS": true } }, "Web": { format!("{NAME}:443"): { "Handlers": { "/": { "Proxy": proxy } } } } })
}

/// finds the bridge still behind the https address
#[test]
fn finds_the_bridge() {
    for proxy in ["http://127.0.0.1:4848", "https://localhost:4848/", " 127.0.0.1:4848 "] {
        assert!(serves_bridge(&served(proxy), NAME, 4848, 443), "{proxy}");
    }
}

/// sees it gone after a reset, or replaced by another program
#[test]
fn sees_the_bridge_gone() {
    assert!(!serves_bridge(&json!({}), NAME, 4848, 443));
    for proxy in ["http://127.0.0.1:3000", "http://10.0.0.1:4848", "http://127.0.0.1:4848/x", "http://127.0.0.1:+4848", "ftp://127.0.0.1:4848", "http://127.0.0.1:"] {
        assert!(!serves_bridge(&served(proxy), NAME, 4848, 443), "{proxy}");
    }
    let text = json!({ "Web": { format!("{NAME}:443"): { "Handlers": { "/": { "Text": "hello" } } } } });
    assert!(!serves_bridge(&text, NAME, 4848, 443));
}

/// reads the login of the computer's own account, and nothing when Tailscale does not say
#[test]
fn reads_the_owners_login() {
    let status = |user: &str, login: &str| json!({ "Self": { "UserID": 42 }, "User": { user: { "LoginName": login } } });
    assert_eq!(tailscale_owner(&status("42", " Me@Example.com ")).as_deref(), Some("me@example.com"));
    assert_eq!(tailscale_owner(&status("7", "other@example.com")), None);
    assert_eq!(tailscale_owner(&status("42", "  ")), None);
    assert_eq!(tailscale_owner(&json!(null)), None);
}

/// What runs the CLI, played by a shell script.
#[cfg(unix)]
mod cli {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use serde_json::json;

    use super::{NAME, served};
    use crate::devices::linked::tailscale::{bridge_served, read_tailscale, run_within, serve_bridge, serve_mods, stop_serving};

    /// A Tailscale CLI that says what the test wrote for it, under a name of its own.
    struct Cli {
        folder: tempfile::TempDir,
        path: PathBuf,
    }

    impl Cli {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("tailscale");
            // a link, not a copy: a script just written can still be open in another test's fork ("text file busy")
            std::os::unix::fs::symlink(concat!(env!("CARGO_MANIFEST_DIR"), "/src/devices/linked/tests/fake-tailscale.sh"), &path).unwrap();
            Self { folder, path }
        }

        fn says(self, command: &str, answer: &str) -> Self {
            std::fs::write(self.folder.path().join(format!("tailscale.{command}")), answer).unwrap();
            self
        }

        fn asked(&self) -> Vec<String> {
            std::fs::read_to_string(self.folder.path().join("tailscale.asked")).unwrap_or_default().lines().map(str::to_owned).collect()
        }
    }

    #[tokio::test]
    async fn reads_the_name_and_the_owner_from_the_cli() {
        let status = json!({ "BackendState": "Running", "Self": { "DNSName": format!("{NAME}."), "UserID": 1 }, "User": { "1": { "LoginName": "Dev@Example.com" } } });
        let cli = Cli::new().says("status", &status.to_string());
        let read = read_tailscale(&cli.path).await;
        assert_eq!((read.name.as_deref(), read.owner.as_deref()), (Some(NAME), Some("dev@example.com")));
        assert_eq!(cli.asked(), ["status --json"]);
    }

    /// A CLI that fails, that says no JSON, or that is not there says nothing: nobody is trusted, no address is given.
    #[tokio::test]
    async fn says_nothing_when_the_cli_fails() {
        for cli in [Cli::new(), Cli::new().says("status", "Tailscale is stopped.")] {
            let read = read_tailscale(&cli.path).await;
            assert_eq!((read.name, read.owner), (None, None));
        }
        assert_eq!(read_tailscale(Path::new("/no/such/tailscale")).await.name, None);
        assert_eq!(bridge_served(&Cli::new().path, NAME, 4848).await, None);
        assert!(serve_bridge(&Cli::new().path, 4848).await.unwrap_err().contains("serve refused"));
    }

    /// What it said before hanging is the error: `serve` prints where to turn HTTPS on, then waits for it.
    #[tokio::test]
    async fn keeps_what_a_hung_cli_had_said() {
        let said = "Serve is not enabled on your tailnet. To enable, visit: https://login.tailscale.com/f/serve?node=x";
        let cli = Cli::new().says("hang", said);
        assert_eq!(run_within(&cli.path, &["serve"], Duration::from_secs(3)).await, Err(said.to_owned()));
        // and with nothing said, the command it was
        let silent = Cli::new().says("hang", "");
        assert_eq!(run_within(&silent.path, &["serve", "--bg"], Duration::from_millis(200)).await, Err("Command failed: tailscale serve --bg".to_owned()));
    }

    /// A CLI that never answers is given up on, not waited for.
    #[tokio::test(start_paused = true)]
    async fn gives_up_on_a_cli_that_never_answers() {
        let cli = Cli::new().says("hang", "");
        assert_eq!(read_tailscale(&cli.path).await.name, None);
        assert_eq!(bridge_served(&cli.path, NAME, 4848).await, None);
    }

    #[tokio::test]
    async fn serves_the_bridge_and_the_mods() {
        let cli = Cli::new().says("serve", "");
        serve_bridge(&cli.path, 4848).await.unwrap();
        serve_mods(&cli.path, 4850).await.unwrap();
        assert_eq!(cli.asked(), ["serve --bg --https=443 http://127.0.0.1:4848", "serve --bg --https=8443 http://127.0.0.1:4850"]);
        // nothing served: no output at all
        assert_eq!(bridge_served(&cli.path, NAME, 4848).await, Some(false));
    }

    #[tokio::test]
    async fn switches_off_only_what_still_points_here() {
        let mut config = served("http://127.0.0.1:4848");
        config["Web"][format!("{NAME}:8443")] = json!({ "Handlers": { "/": { "Proxy": "http://127.0.0.1:3000" } } });
        let cli = Cli::new().says("serve", &config.to_string());
        assert_eq!(stop_serving(&cli.path, NAME, 4848, 4850).await.unwrap(), [8443]);
        assert_eq!(cli.asked(), ["serve status --json", "serve --https=443 off"]);
        // Tailscale does not say: nothing is switched off
        let silent = Cli::new();
        assert_eq!(stop_serving(&silent.path, NAME, 4848, 4850).await.unwrap(), [443, 8443]);
        assert_eq!(silent.asked(), ["serve status --json"]);
    }

    /// the Tailscale stood in for in scripts/machines-lab says what the server reads
    #[tokio::test]
    async fn the_stand_in_of_the_lab_says_what_the_server_reads() {
        let cli = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/machines-lab/tailscale"));
        let read = read_tailscale(cli).await;
        assert_eq!(read.name.as_deref(), Some("box.example.ts.net"));
        assert_eq!(bridge_served(cli, "box.example.ts.net", 4848).await, Some(true));
    }
}
