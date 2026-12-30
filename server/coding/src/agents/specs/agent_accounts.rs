//! The other accounts of an agent: each one runs the agent's own program, in a config folder of its own (which keeps its
//! sign-in apart) or with a key of its own.

use std::fs::{self, DirBuilder};
use std::io;
use std::path::{Path, PathBuf};

use shared::accounts::providers::{account_base, account_kind};
use shared::types::AccountKind;

use super::codex_info::home_dir;
use crate::base::environment::Environment;
use crate::settings::accounts::{link_to, unlink};

/// How the accounts of an agent are told apart.
#[derive(Debug, Clone, Copy)]
pub struct AccountWay {
    /// the variable of its config folder, or of its key
    pub variable: &'static str,
    /// its main config folder, under the home
    main: &'static str,
    /// what signs in to the account of the folder; none for a key
    pub login: Option<&'static str>,
    /// what of its main folder an account shares: its settings, never its sign-in
    shares: &'static [&'static str],
    /// what its folder holds once signed in, for an agent that does not say it itself
    signed_in: Option<&'static str>,
    /// the keys of the environment that would take over its own sign-in
    clears: &'static [&'static str],
}

pub fn account_way(base: &str) -> Option<AccountWay> {
    let folder = |variable, main, login, shares, signed_in, clears| AccountWay { variable, main, login: Some(login), shares, signed_in, clears };
    let key = |variable, clears| AccountWay { variable, main: "", login: None, shares: &[], signed_in: None, clears };
    Some(match base {
        "codex" => folder("CODEX_HOME", ".codex", "codex login", &["config.toml", "AGENTS.md", "skills", "prompts", "rules"], None, &["OPENAI_API_KEY", "CODEX_API_KEY"]),
        "kimi" => folder("KIMI_CODE_HOME", ".kimi-code", "kimi login", &["config.toml", "mcp.json", "AGENTS.md", "skills"], Some("credentials"), &["KIMI_API_KEY"]),
        "acp-grok-build" => folder("GROK_HOME", ".grok", "grok login", &["config.toml", "AGENTS.md", "skills"], Some("auth.json"), &["XAI_API_KEY"]),
        "gemini" => key("GEMINI_API_KEY", &["GOOGLE_API_KEY"]),
        "acp-github-copilot-cli" => key("COPILOT_GITHUB_TOKEN", &["GH_TOKEN", "GITHUB_TOKEN"]),
        _ => return None,
    })
}

/// The way of an added account, by its id; none for an agent that is not one.
pub fn way_of(cli: &str) -> Option<AccountWay> {
    account_way(&account_base(cli)?)
}

impl AccountWay {
    pub fn main_folder(&self, env: &Environment) -> PathBuf {
        let set = env.get(self.variable).filter(|folder| !folder.is_empty());
        set.map_or_else(|| home_dir().join(self.main), PathBuf::from)
    }

    /// The environment of a process on the account, over the agent's.
    pub fn env(&self, env: &Environment, value: &str) -> Environment {
        let mut env = env.clone();
        env.retain(|name, _| !self.clears.contains(&name.as_str()));
        env.insert(self.variable.to_owned(), value.to_owned());
        env
    }

    /// Whether the folder of an account holds a sign-in; none when only the agent knows.
    pub fn signed_in(&self, folder: &Path) -> Option<bool> {
        let kept = folder.join(self.signed_in?);
        Some(if kept.is_dir() { fs::read_dir(&kept).is_ok_and(|mut entries| entries.next().is_some()) } else { kept.is_file() })
    }

    /// What the user runs in a terminal to sign in to the account of `folder`.
    pub fn login_line(&self, folder: &Path, windows: bool) -> Option<String> {
        let (login, folder) = (self.login?, folder.to_string_lossy());
        Some(if windows {
            format!("$env:{}='{}'; {login}", self.variable, folder.replace('\'', "''"))
        } else {
            format!("{}='{}' {login}", self.variable, folder.replace('\'', r"'\''"))
        })
    }

    /// The folder of an account, made ready: links to what it shares of the main one.
    pub fn prepare(&self, folder: &Path, main: &Path) -> io::Result<()> {
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.recursive(true).create(folder)?;
        for name in self.shares {
            let (target, link) = (main.join(name), folder.join(name));
            if link.symlink_metadata().is_ok() || !target.exists() {
                continue;
            }
            link_to(&target, &link).or_else(|error| if target.is_dir() { Err(error) } else { fs::copy(&target, &link).map(drop) })?;
        }
        Ok(())
    }
}

/// Where the accounts keep their folders, one each.
pub fn account_folder(data_dir: &Path, cli: &str) -> PathBuf {
    data_dir.join("agent-accounts").join(cli)
}

/// Removes the folder of an account, its links first: never what they lead to.
pub fn remove_account_folder(data_dir: &Path, cli: &str) -> io::Result<()> {
    if account_base(cli).as_deref().and_then(account_kind) != Some(AccountKind::SignIn) {
        return Ok(());
    }
    let folder = account_folder(data_dir, cli);
    match folder.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
        Ok(found) if found.file_type().is_symlink() => return unlink(&folder),
        Ok(_) => {}
    }
    for entry in fs::read_dir(&folder)? {
        let entry = entry?;
        if entry.file_type()?.is_symlink() {
            unlink(&entry.path())?;
        }
    }
    fs::remove_dir_all(&folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_sign_in_apart_and_shares_the_settings() {
        let base = tempfile::tempdir().unwrap();
        let (main, data) = (base.path().join("main"), base.path().join("data"));
        fs::create_dir_all(main.join("skills/deploy")).unwrap();
        fs::write(main.join("config.toml"), "model = \"a\"").unwrap();
        fs::write(main.join("auth.json"), "made-up").unwrap();
        let way = way_of("acp-codex--work").unwrap();
        let folder = account_folder(&data, "acp-codex--work");
        way.prepare(&folder, &main).unwrap();
        way.prepare(&folder, &main).unwrap();
        assert!(folder.join("skills/deploy").is_dir() && folder.join("config.toml").is_file());
        assert!(!folder.join("auth.json").exists());
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&folder).unwrap().permissions()) & 0o777, 0o700);
    }

    #[test]
    fn removes_an_account_and_nothing_it_leads_to() {
        let base = tempfile::tempdir().unwrap();
        let (main, data) = (base.path().join("main"), base.path().join("data"));
        fs::create_dir_all(main.join("skills/deploy")).unwrap();
        fs::write(main.join("skills/deploy/SKILL.md"), "kept").unwrap();
        fs::write(main.join("config.toml"), "kept").unwrap();
        for cli in ["acp-codex--work", "acp-codex--home"] {
            way_of(cli).unwrap().prepare(&account_folder(&data, cli), &main).unwrap();
        }
        fs::write(account_folder(&data, "acp-codex--work").join("auth.json"), "made-up").unwrap();
        fs::write(data.join("settings.json"), "kept").unwrap();
        for never in ["codex", "acp-goose", "acp-own-1", "acp-gemini--work", "", "..", "acp-codex--../x", "acp-codex--gone"] {
            remove_account_folder(&data, never).unwrap();
        }
        remove_account_folder(&data, "acp-codex--work").unwrap();
        assert!(!account_folder(&data, "acp-codex--work").exists());
        assert!(account_folder(&data, "acp-codex--home").join("config.toml").is_file(), "the other account stays");
        assert_eq!(fs::read_to_string(main.join("skills/deploy/SKILL.md")).unwrap(), "kept");
        assert_eq!(fs::read_to_string(main.join("config.toml")).unwrap(), "kept");
        assert_eq!(fs::read_to_string(data.join("settings.json")).unwrap(), "kept");
    }

    #[test]
    fn runs_an_account_on_its_own_folder_or_key() {
        let env: Environment = [("PATH", "/bin"), ("OPENAI_API_KEY", "made-up"), ("CODEX_HOME", "/theirs")].map(|(name, value)| (name.to_owned(), value.to_owned())).into();
        let codex = way_of("acp-codex--work").unwrap();
        assert_eq!(codex.main_folder(&env), PathBuf::from("/theirs"));
        assert_eq!(codex.env(&env, "/a"), [("PATH", "/bin"), ("CODEX_HOME", "/a")].map(|(name, value)| (name.to_owned(), value.to_owned())).into());
        assert_eq!(codex.login_line(Path::new("/it's"), false).as_deref(), Some(r"CODEX_HOME='/it'\''s' codex login"));
        assert_eq!(codex.login_line(Path::new("C:\\a"), true).as_deref(), Some("$env:CODEX_HOME='C:\\a'; codex login"));
        assert_eq!(way_of("acp-gemini--work").unwrap().login_line(Path::new("/a"), false), None);
        assert!(way_of("codex").is_none() && way_of("acp-opencode--work").is_none());
    }

    #[test]
    fn knows_an_account_signed_in_by_what_its_folder_holds() {
        let base = tempfile::tempdir().unwrap();
        let (kimi, grok) = (way_of("acp-kimi--b").unwrap(), way_of("acp-grok-build--b").unwrap());
        fs::create_dir(base.path().join("credentials")).unwrap();
        assert_eq!((kimi.signed_in(base.path()), grok.signed_in(base.path())), (Some(false), Some(false)));
        fs::write(base.path().join("credentials/kimi-code.json"), "{}").unwrap();
        fs::write(base.path().join("auth.json"), "{}").unwrap();
        assert_eq!((kimi.signed_in(base.path()), grok.signed_in(base.path())), (Some(true), Some(true)));
        assert_eq!(way_of("acp-codex--b").unwrap().signed_in(base.path()), None, "it says it itself");
    }
}
