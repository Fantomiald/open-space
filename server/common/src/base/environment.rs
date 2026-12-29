//! The environment handed to `claude` (and therefore to every command its Bash tool runs). Allow-list only: a secret
//! exported in the shell that started the server must not reach the agents. API keys are deliberately absent so the CLI
//! always uses the logged-in subscription.

use std::collections::BTreeMap;

use super::text;

#[rustfmt::skip]
const ALLOWED_NAMES: &[&str] = &[
    "PATH", "HOME", "USER", "LOGNAME", "SHELL", "TMPDIR", "TZ",
    "USERPROFILE", "HOMEDRIVE", "HOMEPATH", "USERNAME", "SystemRoot", "WINDIR", "ComSpec", "PATHEXT",
    "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432",
    "SYSTEMDRIVE", "USERDOMAIN", "LOGONSERVER",
    "CLAUDE_CODE_GIT_BASH_PATH",
    "LANG", "LC_ALL", "LC_CTYPE", "TERM", "COLORTERM",
    // ssh and git over ssh through the user's agent (the socket path, not a key)
    "SSH_AUTH_SOCK",
    "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME",
    // subscription authentication and Claude Code configuration location
    "CLAUDE_CONFIG_DIR", "CLAUDE_CODE_OAUTH_TOKEN",
    // network setup (corporate proxies, custom certificate authorities)
    "HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY", "https_proxy", "http_proxy", "no_proxy", "NODE_EXTRA_CA_CERTS", "SSL_CERT_FILE",
];

pub type Environment = BTreeMap<String, String>;

/// Between the folders of a PATH.
pub const DELIMITER: char = if cfg!(windows) { ';' } else { ':' };

/// The variables of this process, `process.env`.
pub fn current() -> Environment {
    std::env::vars_os().map(|(name, value)| (name.to_string_lossy().into_owned(), value.to_string_lossy().into_owned())).collect()
}

/// Extra variable names the user explicitly lets through (OFFICE_ENV_PASSTHROUGH="GH_TOKEN,AWS_PROFILE").
pub fn parse_passthrough(raw: Option<&str>) -> Vec<String> {
    let is_name = |name: &&str| {
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        // whatever the case: Windows reads a variable so
        && !name.to_ascii_uppercase().starts_with("ANTHROPIC_")
    };
    raw.unwrap_or_default().split(',').map(text::trim).filter(is_name).map(str::to_owned).collect()
}

/// `npm start` puts the server's own tools first in PATH: <dir>/node_modules/.bin for the project and every parent folder,
/// plus npm's node-gyp-bin. Handed to the agents, they would make a bare `tsc` or `vite` in another project run this one's copy.
pub fn without_npm_entries(search_path: &str, delimiter: char) -> String {
    let of_npm = |entry: &str| {
        let folder = entry.to_ascii_lowercase().replace('\\', "/");
        let folder = folder.strip_suffix('/').unwrap_or(&folder);
        folder.ends_with("/node_modules/.bin") || folder.ends_with("/node-gyp-bin")
    };
    search_path.split(delimiter).filter(|entry| !entry.is_empty() && !of_npm(entry)).collect::<Vec<_>>().join(&delimiter.to_string())
}

/// Set for every session whatever the shell has. CLAUDE_CODE_ARTIFACT: `claude -p` leaves out the Artifact tools
/// (Artifact, ArtifactComments, ArtifactData) unless it is 1; undocumented, checked on 2.1.301 (28 tools without it,
/// the same plus those 3 with it), so Anthropic may rename or drop it.
const FIXED: [(&str, &str); 1] = [("CLAUDE_CODE_ARTIFACT", "1")];

/// What `build_claude_environment` adds for Claude Code alone: Snowkite's own switch and the subscription token.
pub const CLAUDE_ONLY_NAMES: [&str; 2] = ["CLAUDE_CODE_ARTIFACT", "CLAUDE_CODE_OAUTH_TOKEN"];

/// A shell of the user's (the integrated terminal) must look like their own, not like one of an agent: a `claude` started
/// there logs in as the user does. ANTHROPIC_* never gets in (the allow-list and the passthrough both leave it out).
pub fn without_claude_only(environment: &Environment) -> Environment {
    environment
        .iter()
        .filter(|(name, _)| !CLAUDE_ONLY_NAMES.iter().any(|left| name.eq_ignore_ascii_case(left)) && !name.to_ascii_uppercase().starts_with("ANTHROPIC_"))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

pub fn build_claude_environment(source: &Environment, passthrough: &[String]) -> Environment {
    let mut result = Environment::from(FIXED.map(|(name, value)| (name.to_owned(), value.to_owned())));
    for name in ALLOWED_NAMES.iter().copied().chain(passthrough.iter().map(String::as_str)) {
        let value = if cfg!(windows) { source.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value) } else { source.get(name) };
        if let Some(value) = value {
            result.insert(name.to_owned(), value.clone());
        }
    }
    if let Some(path) = result.get_mut("PATH") {
        *path = without_npm_entries(path, DELIMITER);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn environment(pairs: &[(&str, &str)]) -> Environment {
        pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect()
    }

    fn source() -> Environment {
        environment(&[
            ("PATH", "/usr/bin"),
            ("HOME", "/home/user"),
            ("LANG", "fr_FR.UTF-8"),
            ("TERM", "xterm"),
            ("ANTHROPIC_API_KEY", "sk-key"),
            ("ANTHROPIC_AUTH_TOKEN", "token"),
            ("AWS_SECRET_ACCESS_KEY", "aws"),
            ("GITHUB_TOKEN", "gh"),
            ("SSH_AUTH_SOCK", "/tmp/agent"),
            ("CLAUDE_CODE_OAUTH_TOKEN", "oauth"),
        ])
    }

    /// Node gave these to every child on Windows, asked for or not
    #[test]
    fn keeps_what_windows_programs_expect() {
        let given = [("SYSTEMDRIVE", "C:"), ("USERDOMAIN", "acme"), ("LOGONSERVER", "server")];
        let kept = build_claude_environment(&environment(&given), &[]);
        assert!(given.iter().all(|(name, value)| kept.get(*name).map(String::as_str) == Some(*value)), "{kept:?}");
    }

    /// keeps the basics, the ssh agent socket and the subscription token, drops everything else, turns the Artifact tools on
    #[test]
    fn keeps_only_what_is_allowed() {
        let kept = environment(&[
            ("CLAUDE_CODE_ARTIFACT", "1"),
            ("PATH", "/usr/bin"),
            ("HOME", "/home/user"),
            ("LANG", "fr_FR.UTF-8"),
            ("TERM", "xterm"),
            ("SSH_AUTH_SOCK", "/tmp/agent"),
            ("CLAUDE_CODE_OAUTH_TOKEN", "oauth"),
        ]);
        assert_eq!(build_claude_environment(&source(), &[]), kept);
        // whatever the shell has
        assert_eq!(build_claude_environment(&environment(&[("CLAUDE_CODE_ARTIFACT", "0")]), &[])["CLAUDE_CODE_ARTIFACT"], "1");
    }

    /// lets explicit passthrough names through
    #[test]
    fn lets_passthrough_names_through() {
        let built = build_claude_environment(&source(), &["GITHUB_TOKEN".to_string()]);
        assert_eq!(built["GITHUB_TOKEN"], "gh");
        assert_eq!(built.get("AWS_SECRET_ACCESS_KEY"), None);
    }

    /// removes the PATH entries npm adds when it runs the bridge
    #[test]
    fn removes_the_entries_of_npm() {
        let delimiter = DELIMITER.to_string();
        let path = [
            "/Users/me/code/office/node_modules/.bin",
            "/Users/me/code/node_modules/.bin",
            "/node_modules/.bin",
            "/Users/me/.nvm/versions/node/v22/lib/node_modules/npm/node_modules/@npmcli/run-script/lib/node-gyp-bin",
            "/Users/me/.nvm/versions/node/v22/bin",
            "/opt/homebrew/bin",
            "/usr/bin",
        ]
        .join(&delimiter);
        let built = build_claude_environment(&environment(&[("PATH", &path)]), &[]);
        assert_eq!(built["PATH"], ["/Users/me/.nvm/versions/node/v22/bin", "/opt/homebrew/bin", "/usr/bin"].join(&delimiter));
    }

    /// never lets API keys through, even when asked
    #[test]
    fn never_lets_api_keys_through() {
        assert_eq!(parse_passthrough(Some("SSH_AUTH_SOCK, ANTHROPIC_API_KEY ,bad name,GH_TOKEN")), ["SSH_AUTH_SOCK", "GH_TOKEN"]);
        assert!(parse_passthrough(None).is_empty());
        // Windows reads a variable whatever its case
        assert_eq!(parse_passthrough(Some("anthropic_api_key,_x1,1x,é")), ["_x1"]);
    }

    /// preserves Windows drive letters and filters npm directories with either separator
    #[test]
    fn filters_windows_paths() {
        assert_eq!(
            without_npm_entries("C:\\code\\node_modules\\.bin;C:\\Program Files\\nodejs;C:/code/NODE_MODULES/.bin/;C:\\Windows;", ';'),
            "C:\\Program Files\\nodejs;C:\\Windows"
        );
        if !cfg!(windows) {
            return;
        }
        let built = build_claude_environment(
            &environment(&[
                ("Path", "C:\\Windows"),
                ("SYSTEMROOT", "C:\\Windows"),
                ("USERPROFILE", "C:\\Users\\Test"),
                ("TEMP", "C:\\Temp"),
                ("SECRET", "private"),
                ("CLAUDE_CODE_GIT_BASH_PATH", "C:\\Git\\bin\\bash.exe"),
            ]),
            &[],
        );
        assert_eq!((built["PATH"].as_str(), built["SystemRoot"].as_str(), built["USERPROFILE"].as_str()), ("C:\\Windows", "C:\\Windows", "C:\\Users\\Test"));
        assert_eq!((built["TEMP"].as_str(), built["CLAUDE_CODE_GIT_BASH_PATH"].as_str(), built.get("SECRET")), ("C:\\Temp", "C:\\Git\\bin\\bash.exe", None));
    }

    #[test]
    fn gives_a_shell_of_the_user_nothing_meant_for_claude_alone() {
        let left = without_claude_only(&environment(&[("claude_code_artifact", "1"), ("CLAUDE_CODE_OAUTH_TOKEN", "t"), ("Anthropic_Api_Key", "k"), ("PATH", "/bin")]));
        assert_eq!(left, environment(&[("PATH", "/bin")]));
    }

    #[test]
    fn reads_the_variables_of_this_process() {
        assert_eq!(current().get("CARGO_MANIFEST_DIR").map(String::as_str), Some(env!("CARGO_MANIFEST_DIR")));
    }
}
