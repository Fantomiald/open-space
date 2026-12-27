//! The Claude accounts the sessions can run on. The main one is Claude Code's own sign-in; each added one is signed in in a
//! Claude Code config folder of its own (CLAUDE_CONFIG_DIR, which keys its credentials apart, Keychain included), whose
//! other entries are links to the main folder's: the settings, plugins, skills, hooks, memory and conversations stay the
//! same whatever the account, and a conversation goes on from one account to the other.

use std::ffi::OsStr;
use std::fs::{self, DirBuilder};
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, json};
use shared::accounts::api::{api_env, color_accounts, is_account_color, is_free_api, month_of, parse_account_api};
use unicode_normalization::UnicodeNormalization;

use super::crew::{read_json, read_stored_object};
use crate::base::config::resolve;
use crate::base::environment::Environment;
use crate::base::json::{self, Json, as_array, as_json};
use crate::base::stored_file::write_whole;
use crate::base::text;
use shared::types::{AccountApi, AccountColor, Num, Record, Secret};

/// The id of Claude Code's own sign-in.
const MAIN_ACCOUNT: &str = "";
pub const MAX_ACCOUNT_NAME: usize = 40;
const MAX_ACCOUNTS: usize = 10;
const MAX_UNCOUNTED: usize = 10;

/// What an added account's folder keeps of its own: its sign-in (outside the Keychain, on Linux and Windows) and its
/// .claude.json.
const OWN_ENTRIES: [&str; 2] = [".credentials.json", ".claude.json"];
/// A lock Claude Code holds a moment: linked, it outlives the main one's and nothing is saved in the account's folder any
/// more, its renewed sign-in included.
fn is_lock(name: &OsStr) -> bool {
    name.to_string_lossy().ends_with(".lock")
}
/// What its .claude.json does not take from the main one: who is signed in there.
const OWN_KEYS: [&str; 4] = ["oauthAccount", "primaryApiKey", "customApiKeyResponses", "userID"];
/// What its .claude.json follows from the main one at every launch: the user's MCP servers.
const SHARED_KEYS: [&str; 1] = ["mcpServers"];

/// A month's spending on an account with a key; `uncounted`: the models it misses, for want of a price.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Spent {
    pub month: String,
    pub dollars: Num,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub uncounted: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StoredAccount {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api: Option<AccountApi>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spent: Option<Spent>,
}

/// The main Claude Code config folder and its .claude.json.
pub struct MainConfig {
    pub dir: PathBuf,
    pub global_file: PathBuf,
}

/// Where Claude Code finds them.
pub fn main_config(env: &Environment, home: &str) -> MainConfig {
    match env.get("CLAUDE_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => {
            let dir = resolve(dir);
            MainConfig { global_file: dir.join(".claude.json"), dir }
        }
        None => MainConfig { dir: Path::new(home).join(".claude"), global_file: Path::new(home).join(".claude.json") },
    }
}

/// `^[a-z0-9-]{0,24}$`: `ACCOUNT_ID` of shared/protocol.ts.
pub(super) fn is_account_id(id: &str) -> bool {
    id.len() <= 24 && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// An id for a new account named `name`: its letters, unique among `taken`.
pub fn account_id(name: &str, taken: &[&str]) -> String {
    let letters: String = name.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect::<String>().to_lowercase();
    let words: Vec<&str> = letters.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit())).filter(|word| !word.is_empty()).collect();
    let mut base: String = words.join("-").chars().take(16).collect();
    if base.is_empty() {
        base = "compte".to_owned();
    }
    (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|id| !taken.contains(&id.as_str()) && is_account_id(id)).expect("a free id")
}

fn parse_spent(raw: &Value) -> Option<Spent> {
    let (month, dollars) = (raw["month"].as_str()?, raw["dollars"].as_f64()?);
    let mut uncounted: Vec<String> = Vec::new();
    for name in as_array(&raw["uncounted"]).iter().filter_map(Value::as_str) {
        if !name.is_empty() && !uncounted.iter().any(|kept| kept == name) && uncounted.len() < MAX_UNCOUNTED {
            uncounted.push(name.to_owned());
        }
    }
    Some(Spent { month: month.to_owned(), dollars: Num(dollars.max(0.0)), uncounted })
}

fn trimmed_name(name: &str) -> String {
    text::slice(text::trim(name), 0, Some(MAX_ACCOUNT_NAME as i64))
}

pub fn parse_accounts(raw: &Value) -> Vec<StoredAccount> {
    let list = if raw.is_object() { &raw["accounts"] } else { raw };
    let mut accounts: Vec<StoredAccount> = Vec::new();
    for entry in as_array(list) {
        let Some(id) = entry["id"].as_str().filter(|id| !id.is_empty() && is_account_id(id)) else { continue };
        let Some(name) = entry["name"].as_str().filter(|name| !text::trim(name).is_empty()) else { continue };
        if accounts.iter().any(|account| account.id == id) {
            continue;
        }
        let api = entry.get("api").and_then(|api| parse_account_api(api).ok());
        let spent = api.as_ref().and_then(|_| parse_spent(&entry["spent"]));
        accounts.push(StoredAccount { id: id.to_owned(), name: trimmed_name(name), api, spent });
    }
    accounts.truncate(MAX_ACCOUNTS);
    accounts
}

/// An added account's .claude.json from the main one: without who is signed in there, with the shared keys of now.
pub fn account_global(main: &Json, own: Option<Json>) -> Json {
    let mut base = own.unwrap_or_else(|| main.iter().filter(|(key, _)| !OWN_KEYS.contains(&key.as_str())).map(|(key, value)| (key.clone(), value.clone())).collect());
    base.extend(SHARED_KEYS.iter().filter_map(|key| main.get(*key).map(|value| ((*key).to_owned(), value.clone()))));
    base
}

fn read_object(file: &Path) -> Option<Json> {
    match read_json(file)? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

/// Makes `link` lead to `target`.
#[cfg(unix)]
fn link_to(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// A junction for a folder, which needs no right, unlike a link. A link for a file.
#[cfg(windows)]
fn link_to(target: &Path, link: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;

    if !target.is_dir() {
        return std::os::windows::fs::symlink_file(target, link);
    }
    // std makes no junction. The paths go through variables, so that cmd reads no `&` nor `%` of theirs as its own.
    let done = std::process::Command::new("cmd")
        .raw_arg(r#"/d /c mklink /J "%SNOWKITE_LINK%" "%SNOWKITE_TARGET%""#)
        .env("SNOWKITE_LINK", link)
        .env("SNOWKITE_TARGET", target)
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .output()?;
    if done.status.success() { Ok(()) } else { Err(io::Error::other(text::trim(&String::from_utf8_lossy(&done.stderr)).to_owned())) }
}

/// Removes a link, never what it points to.
fn unlink(link: &Path) -> io::Result<()> {
    let removed = fs::remove_file(link);
    // a junction is a folder to Windows: remove_dir takes the junction alone
    #[cfg(windows)]
    let removed = removed.or_else(|_| fs::remove_dir(link));
    removed
}

pub struct Accounts {
    stored: Vec<StoredAccount>,
    main: String,
    emails: Record<String>,
    colors: Record<AccountColor>,
    file: PathBuf,
    folder: PathBuf,
    env: Environment,
    home: String,
    key_of: Box<dyn Fn(&str) -> Secret>,
}

impl Accounts {
    /// `env`, `home`: where Claude Code's own folder is. `key_of`: the key of an account, from the vault.
    pub fn new(data_dir: PathBuf, env: Environment, home: String, key_of: Box<dyn Fn(&str) -> Secret>) -> Self {
        let (file, folder) = (data_dir.join("accounts.json"), data_dir.join("accounts"));
        Self { stored: Vec::new(), main: String::new(), emails: Record::default(), colors: Record::default(), file, folder, env, home, key_of }
    }

    pub fn load(&mut self) {
        let raw = read_stored_object(&self.file).unwrap_or_default();
        self.stored = parse_accounts(&raw);
        self.main = raw["main"].as_str().map(trimmed_name).unwrap_or_default();
        self.emails =
            as_json(&raw["emails"]).iter().filter_map(|(id, email)| Some((id.clone(), email.as_str().filter(|email| !email.is_empty() && self.has(id))?.to_owned()))).collect();
        self.colors =
            as_json(&raw["colors"]).iter().filter_map(|(id, color)| Some((id.clone(), AccountColor::from(color.as_str().filter(|color| is_account_color(color))?)))).collect();
        self.give_colors();
    }

    fn give_colors(&mut self) {
        let signed_in = self.stored.iter().filter(|account| account.api.is_none()).map(|account| account.id.clone());
        let ids: Vec<String> = [MAIN_ACCOUNT.to_owned()].into_iter().chain(signed_in).collect();
        self.colors = color_accounts(&ids, &self.colors);
    }

    pub fn color_of(&self, id: &str) -> Option<AccountColor> {
        self.colors.get(id).cloned()
    }

    pub fn set_color(&mut self, id: &str, color: AccountColor) -> io::Result<()> {
        match self.colors.get_mut(id) {
            Some(worn) if *worn != color => *worn = color,
            _ => return Ok(()),
        }
        self.save()
    }

    pub fn pinned_email(&self, id: &str) -> Option<&str> {
        self.emails.get(id).map(String::as_str)
    }

    pub fn pin(&mut self, id: &str, email: &str) -> io::Result<()> {
        if email.is_empty() || !self.has(id) || self.pinned_email(id) == Some(email) {
            return Ok(());
        }
        self.emails.insert(id.to_owned(), email.to_owned());
        self.save()
    }

    pub fn main_name(&self) -> &str {
        &self.main
    }

    pub fn rename(&mut self, id: &str, name: &str) -> io::Result<()> {
        let name = trimmed_name(name);
        if id == MAIN_ACCOUNT {
            self.main = name;
        } else {
            match self.account_mut(id) {
                Some(account) if !name.is_empty() => account.name = name,
                _ => return Ok(()),
            }
        }
        self.save()
    }

    pub fn list(&self) -> &[StoredAccount] {
        &self.stored
    }

    pub fn has(&self, id: &str) -> bool {
        id == MAIN_ACCOUNT || self.account(id).is_some()
    }

    fn account(&self, id: &str) -> Option<&StoredAccount> {
        self.stored.iter().find(|account| account.id == id)
    }

    fn account_mut(&mut self, id: &str) -> Option<&mut StoredAccount> {
        self.stored.iter_mut().find(|account| account.id == id)
    }

    pub fn dir_of(&self, id: &str) -> PathBuf {
        self.folder.join(id)
    }

    /// The variables a process on this account gets: its config folder, made ready (nothing for the main one, or an account
    /// gone). Err: the folder could not be made ready, and no process is started on it.
    pub fn env(&self, id: &str) -> io::Result<Record<Secret>> {
        let mut env = Record::default();
        if id == MAIN_ACCOUNT || !self.has(id) {
            return Ok(env);
        }
        self.prepare(id)?;
        env.insert("CLAUDE_CONFIG_DIR".to_owned(), Secret::from(self.dir_of(id).to_string_lossy().into_owned()));
        if let Some(api) = self.api_of(id) {
            for (name, value) in api_env(api, &(self.key_of)(id)).iter() {
                env.insert(name.to_owned(), value.clone());
            }
        }
        Ok(env)
    }

    pub fn api_of(&self, id: &str) -> Option<&AccountApi> {
        self.account(id)?.api.as_ref()
    }

    /// What it spent in the month of `at`.
    fn spent_in(&self, id: &str, at: f64) -> Option<&Spent> {
        self.account(id)?.spent.as_ref().filter(|spent| spent.month == month_of(at))
    }

    pub fn spent_of(&self, id: &str, at: f64) -> f64 {
        self.spent_in(id, at).map_or(0.0, |spent| spent.dollars.0)
    }

    pub fn over_budget(&self, id: &str, at: f64) -> bool {
        self.api_of(id).is_some_and(|api| api.budget.0 > 0.0 && self.spent_of(id, at) >= api.budget.0)
    }

    pub fn uncounted_of(&self, id: &str, at: f64) -> Vec<String> {
        self.spent_in(id, at).map(|spent| spent.uncounted.clone()).unwrap_or_default()
    }

    /// `uncounted`: a model these dollars miss, for want of a price.
    pub fn spend(&mut self, id: &str, dollars: f64, at: f64, uncounted: Option<&str>) -> io::Result<()> {
        // a local model preset costs nothing, whatever price its name matches
        if self.api_of(id).is_none_or(|api| is_free_api(Some(&api.provider))) {
            return Ok(());
        }
        let added = if dollars > 0.0 { dollars } else { 0.0 };
        let mut names = self.uncounted_of(id, at);
        let new = uncounted.filter(|name| !name.is_empty() && names.len() < MAX_UNCOUNTED && !names.iter().any(|kept| kept == name));
        if added == 0.0 && new.is_none() {
            return Ok(());
        }
        names.extend(new.map(str::to_owned));
        let spent = Spent { month: month_of(at), dollars: Num(self.spent_of(id, at) + added), uncounted: names };
        if let Some(account) = self.account_mut(id) {
            account.spent = Some(spent);
        }
        self.save()
    }

    pub fn set_api(&mut self, id: &str, api: AccountApi) -> io::Result<()> {
        match self.account_mut(id) {
            Some(account) if account.api.is_some() => account.api = Some(api),
            _ => return Ok(()),
        }
        self.save()
    }

    /// Remembers a new account; signing it in is run with its env.
    pub fn add(&mut self, name: &str, api: Option<AccountApi>) -> io::Result<StoredAccount> {
        if self.stored.len() >= MAX_ACCOUNTS {
            return Err(io::Error::other("too many accounts"));
        }
        let taken: Vec<&str> = self.stored.iter().map(|each| each.id.as_str()).collect();
        let account = StoredAccount { id: account_id(name, &taken), name: trimmed_name(name), api, spent: None };
        self.stored.push(account.clone());
        self.give_colors();
        self.save()?;
        self.prepare(&account.id)?;
        Ok(account)
    }

    /// Forgets an account and removes its folder: its links first (never what they point to), then its own files.
    pub fn remove(&mut self, id: &str) -> io::Result<()> {
        if id == MAIN_ACCOUNT || !self.has(id) {
            return Ok(());
        }
        self.stored.retain(|account| account.id != id);
        self.emails.remove(id);
        self.give_colors();
        self.save()?;
        let dir = self.dir_of(id);
        if dir.parent() != Some(&self.folder) {
            return Ok(());
        }
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            if entry.file_type()?.is_symlink() {
                unlink(&entry.path())?;
            }
        }
        match fs::remove_dir_all(&dir) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Its folder: a link to each entry of the main folder it has not got (a skill or plugins added since), and its
    /// .claude.json with the user's MCP servers of now.
    fn prepare(&self, id: &str) -> io::Result<()> {
        let dir = self.dir_of(id);
        let main = main_config(&self.env, &self.home);
        let mut folder = DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.recursive(true).create(&dir)?;
        for entry in fs::read_dir(&dir)?.flatten() {
            if is_lock(&entry.file_name()) && entry.file_type()?.is_symlink() {
                unlink(&entry.path())?;
            }
        }
        // no main folder yet: nothing to link
        for entry in fs::read_dir(&main.dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let link = dir.join(&name);
            if OWN_ENTRIES.iter().any(|own| name == *own) || is_lock(&name) || link.symlink_metadata().is_ok() {
                continue;
            }
            let target = entry.path();
            // where a file link cannot be made (Windows without the right to): a copy, taken again only if missing
            link_to(&target, &link).or_else(|error| if target.is_dir() { Err(error) } else { fs::copy(&target, &link).map(drop) })?;
        }
        let global_file = dir.join(".claude.json");
        let own = read_stored_object(&global_file).and_then(|own| own.as_object().cloned());
        let next = account_global(&read_object(&main.global_file).unwrap_or_default(), own);
        let text = format!("{}\n", json::stringify_pretty(&next));
        if fs::read(&global_file).is_ok_and(|current| current == text.as_bytes()) {
            return Ok(());
        }
        write_whole(&global_file, &text)
    }

    fn save(&self) -> io::Result<()> {
        let saved = json!({ "main": self.main, "accounts": self.stored, "emails": self.emails, "colors": self.colors });
        write_whole(&self.file, &format!("{}\n", json::stringify_pretty(&saved)))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;
    use std::path::Path;
    use std::rc::Rc;

    use serde_json::{Value, json};
    use shared::accounts::api::parse_account_api;
    use shared::automation::triggers::{default_trigger, parse_trigger_input};

    use super::*;
    use crate::settings::preferences::parse_preferences;

    // Date.UTC of the days used
    const DEC_16: f64 = 1_797_379_200_000.0;
    const DEC_18: f64 = 1_797_552_000_000.0;
    const JAN_1: f64 = 1_798_761_600_000.0;
    const JAN_2: f64 = 1_798_848_000_000.0;

    /// A home with a main Claude Code folder (a skill, settings, conversations) and its .claude.json, and a data folder.
    fn fake_home() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let base = tempfile::tempdir().unwrap();
        // as the app is given its folders: canonicalize answers `\\?\` paths on Windows, a Mac's temporary folder is a link
        let base_path = if cfg!(windows) { base.path().to_owned() } else { fs::canonicalize(base.path()).unwrap() };
        let home = base_path.join("home");
        fs::create_dir_all(home.join(".claude/skills/deploy")).unwrap();
        fs::create_dir_all(home.join(".claude/projects")).unwrap();
        fs::write(home.join(".claude/settings.json"), r#"{"model":"opus"}"#).unwrap();
        let global =
            json!({ "oauthAccount": { "emailAddress": "main@example.com" }, "userID": "u1", "mcpServers": { "posthog": { "command": "npx" } }, "hasCompletedOnboarding": true });
        fs::write(home.join(".claude.json"), global.to_string()).unwrap();
        let data = home.parent().unwrap().join("data");
        (base, home, data)
    }

    fn accounts(data: &Path, home: &Path, key: &str) -> Accounts {
        let key = key.to_owned();
        let mut accounts = Accounts::new(data.to_owned(), Environment::new(), home.to_str().unwrap().to_owned(), Box::new(move |_| Secret::from(key.clone())));
        accounts.load();
        accounts
    }

    fn api(raw: Value) -> AccountApi {
        parse_account_api(&raw).unwrap()
    }

    fn read(file: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
    }

    fn env_of(accounts: &Accounts, id: &str) -> Value {
        Value::Object(accounts.env(id).unwrap().iter().map(|(name, value)| (name.to_owned(), value.expose().into())).collect())
    }

    fn is_link(path: &Path) -> bool {
        fs::symlink_metadata(path).unwrap().file_type().is_symlink()
    }

    /// takes the letters of the name, unique among the others
    #[test]
    fn takes_an_id_from_the_name() {
        assert_eq!(account_id("Taf", &[]), "taf");
        assert_eq!(account_id("Pote à Léo", &[]), "pote-a-leo");
        assert_eq!(account_id("Taf", &["taf"]), "taf-2");
        assert_eq!(account_id("!!!", &[]), "compte");
        assert_eq!(account_id("  A very long name, truly  ", &[]), "a-very-long-name");
        assert_eq!(account_id("abcdefghijklmno p", &[]), "abcdefghijklmno-");
    }

    /// keeps the valid accounts, once each
    #[test]
    fn keeps_the_valid_accounts_once() {
        let raw = json!({ "accounts": [{ "id": "taf", "name": " Taf " }, { "id": "taf", "name": "Again" }, { "id": "../x", "name": "Bad" }, { "id": "perso", "name": "" }, "junk", { "id": "", "name": "Main" }] });
        assert_eq!(serde_json::to_value(parse_accounts(&raw)).unwrap(), json!([{ "id": "taf", "name": "Taf" }]));
        assert_eq!(parse_accounts(&Value::Null), []);
        let many: Vec<Value> = (0..14).map(|n| json!({ "id": format!("a{n}"), "name": "x".repeat(60) })).collect();
        let kept = parse_accounts(&Value::Array(many));
        assert_eq!((kept.len(), kept[0].name.len()), (10, 40));
    }

    /// starts from the main file without who is signed in, and follows its MCP servers
    #[test]
    fn starts_an_account_file_from_the_main_one() {
        let main = json!({ "oauthAccount": { "emailAddress": "a" }, "userID": "u", "mcpServers": { "a": {} }, "theme": "dark" });
        let main = main.as_object().unwrap();
        assert_eq!(Value::Object(account_global(main, None)), json!({ "mcpServers": { "a": {} }, "theme": "dark" }));
        let mut changed = main.clone();
        changed.insert("mcpServers".into(), json!({ "b": {} }));
        let own = json!({ "oauthAccount": { "emailAddress": "b" }, "mcpServers": { "a": {} } });
        assert_eq!(Value::Object(account_global(&changed, own.as_object().cloned())), json!({ "oauthAccount": { "emailAddress": "b" }, "mcpServers": { "b": {} } }));
    }

    /// is ~/.claude, or the CLAUDE_CONFIG_DIR of the shell
    #[test]
    fn finds_the_main_config() {
        let found = main_config(&Environment::new(), "/h");
        assert_eq!((found.dir, found.global_file), (Path::new("/h").join(".claude"), Path::new("/h").join(".claude.json")));
        let env = Environment::from([("CLAUDE_CONFIG_DIR".to_owned(), "/c".to_owned())]);
        let found = main_config(&env, "/h");
        assert_eq!((found.dir, found.global_file), (resolve("/c"), resolve("/c").join(".claude.json")));
    }

    /// gives an added account a folder of links to the main one, with its own .claude.json
    #[test]
    fn gives_an_added_account_a_folder_of_links() {
        let (_base, home, data) = fake_home();
        let mut all = accounts(&data, &home, "");
        assert_eq!(all.add("Taf", None).unwrap().id, "taf");
        let dir = data.join("accounts").join("taf");
        assert_eq!(env_of(&all, "taf"), json!({ "CLAUDE_CONFIG_DIR": dir.to_str().unwrap() }));
        assert!(is_link(&dir.join("skills")));
        assert_eq!(fs::canonicalize(dir.join("projects")).unwrap(), fs::canonicalize(home.join(".claude/projects")).unwrap());
        #[cfg(unix)]
        assert_eq!(fs::read_link(dir.join("projects")).unwrap(), home.join(".claude/projects"));
        let global = read(&dir.join(".claude.json"));
        assert_eq!((global.get("oauthAccount"), &global["mcpServers"]), (None, &json!({ "posthog": { "command": "npx" } })));
        assert_eq!((env_of(&all, ""), env_of(&all, "gone")), (json!({}), json!({})));

        // a skill added later is linked at the next launch, and the MCP servers follow
        fs::create_dir(home.join(".claude/agents")).unwrap();
        fs::write(home.join(".claude.json"), json!({ "mcpServers": { "sentry": {} } }).to_string()).unwrap();
        fs::write(dir.join(".claude.json"), json!({ "oauthAccount": { "emailAddress": "work@example.com" }, "mcpServers": {} }).to_string()).unwrap();
        all.env("taf").unwrap();
        assert!(is_link(&dir.join("agents")));
        assert_eq!(read(&dir.join(".claude.json")), json!({ "oauthAccount": { "emailAddress": "work@example.com" }, "mcpServers": { "sentry": {} } }));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&dir), mode(&dir.join(".claude.json"))), (0o700, 0o600));
        }

        assert_eq!(serde_json::to_value(accounts(&data, &home, "").list()).unwrap(), json!([{ "id": "taf", "name": "Taf" }]));
    }

    #[test]
    fn never_links_nor_writes_what_is_the_accounts_own() {
        let (_base, home, data) = fake_home();
        fs::write(home.join(".claude/.credentials.json"), "secret").unwrap();
        fs::write(home.join(".claude/.claude.json"), "{}").unwrap();
        let mut all = accounts(&data, &home, "");
        all.add("Taf", None).unwrap();
        let dir = all.dir_of("taf");
        assert!(!dir.join(".credentials.json").exists());
        assert!(!is_link(&dir.join(".claude.json")));
        // unchanged: not written again
        let before = fs::metadata(dir.join(".claude.json")).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        all.env("taf").unwrap();
        assert_eq!(fs::metadata(dir.join(".claude.json")).unwrap().modified().unwrap(), before);
    }

    /// never links a lock of the main folder, and frees an account from one linked before: its sign-in could not be saved
    #[cfg(unix)]
    #[test]
    fn never_links_a_lock_of_the_main_folder() {
        let (_base, home, data) = fake_home();
        let main = home.join(".claude/.storage-write.lock");
        fs::create_dir(&main).unwrap();
        let mut all = accounts(&data, &home, "");
        all.add("Taf", None).unwrap();
        let own = all.dir_of("taf").join(".storage-write.lock");
        let held = || own.symlink_metadata().is_ok();
        all.env("taf").unwrap();
        assert!(!held());
        fs::remove_dir(&main).unwrap();
        std::os::unix::fs::symlink(&main, &own).unwrap();
        all.env("taf").unwrap();
        assert!(!held());
        fs::create_dir(&own).unwrap();
        all.env("taf").unwrap();
        assert!(held(), "a lock the account holds itself stays");
    }

    /// removes an account without touching what its links point to
    #[test]
    fn removes_an_account_without_following_its_links() {
        let (_base, home, data) = fake_home();
        let mut all = accounts(&data, &home, "");
        all.add("Perso", None).unwrap();
        let dir = all.dir_of("perso");
        fs::write(dir.join(".credentials.json"), "its own").unwrap();
        all.remove("perso").unwrap();
        assert!(!dir.exists());
        assert!(home.join(".claude/skills/deploy").exists() && home.join(".claude/settings.json").exists());
        assert!(!all.has("perso") && all.has(""));
        all.remove("").unwrap();
        all.remove("..").unwrap();
        assert!(home.join(".claude/settings.json").exists() && data.join("accounts.json").exists());
    }

    /// keeps it until the user confirms another, and forgets it with the account
    #[test]
    fn keeps_the_email_an_account_was_first_seen_with() {
        let (_base, home, data) = fake_home();
        let mut all = accounts(&data, &home, "");
        all.add("Perso", None).unwrap();
        all.pin("", "work@example.com").unwrap();
        all.pin("perso", "me@example.com").unwrap();
        all.pin("gone", "x@example.com").unwrap();
        let mut again = accounts(&data, &home, "");
        assert_eq!((again.pinned_email(""), again.pinned_email("perso"), again.pinned_email("gone")), (Some("work@example.com"), Some("me@example.com"), None));
        again.remove("perso").unwrap();
        assert_eq!(again.pinned_email("perso"), None);
    }

    /// renames the main account and an added one, and keeps the names
    #[test]
    fn renames_accounts() {
        let (_base, home, data) = fake_home();
        let mut all = accounts(&data, &home, "");
        all.add("Taf", None).unwrap();
        for (id, name) in [("", "Perso"), ("taf", "Boulot"), ("taf", " "), ("nope", "X")] {
            all.rename(id, name).unwrap();
        }
        let mut again = accounts(&data, &home, "");
        assert_eq!(again.main_name(), "Perso");
        assert_eq!(serde_json::to_value(again.list()).unwrap(), json!([{ "id": "taf", "name": "Boulot" }]));
        again.rename("", "").unwrap();
        assert_eq!(again.main_name(), "");
    }

    /// gives one to each subscription, keeps the one chosen, and none to a key
    #[test]
    fn gives_each_subscription_a_colour() {
        let (_base, home, data) = fake_home();
        let mut all = accounts(&data, &home, "");
        all.add("Taf", None).unwrap();
        all.add("Client", None).unwrap();
        all.set_color("client", AccountColor::Pink).unwrap();
        all.set_color("nope", AccountColor::Pink).unwrap();
        all.remove("taf").unwrap();
        all.add("Key", Some(api(json!({ "provider": "deepseek" })))).unwrap();
        let again = accounts(&data, &home, "");
        let colors = ["", "client", "taf", "nope", "key"].map(|id| again.color_of(id));
        assert_eq!(colors, [Some(AccountColor::Orange), Some(AccountColor::Pink), None, None, None]);
    }

    // not carried: checks the colour the page sends
    // because: it tests the reading of a page's messages, which is carried over with the other messages
    // not carried: checks what the page sends
    // because: it tests the reading of a page's messages, which is carried over with the other messages

    /// runs Claude Code on the provider with the key of the vault, and counts what it spends against its budget
    #[test]
    fn runs_claude_on_a_key_and_counts_the_spend() {
        let (_base, home, data) = fake_home();
        let keys = Rc::new(RefCell::new(String::new()));
        let kept = keys.clone();
        let mut all = Accounts::new(data.clone(), Environment::new(), home.to_str().unwrap().to_owned(), Box::new(move |_| Secret::from(kept.borrow().clone())));
        all.load();
        let added = all.add("DeepSeek", Some(api(json!({ "provider": "deepseek", "budget": 10 })))).unwrap();
        *keys.borrow_mut() = "sk-1".into();
        let env = env_of(&all, &added.id);
        assert_eq!(
            (&env["CLAUDE_CONFIG_DIR"], &env["ANTHROPIC_BASE_URL"], &env["ANTHROPIC_AUTH_TOKEN"]),
            (&json!(all.dir_of(&added.id).to_str().unwrap()), &json!("https://api.deepseek.com/anthropic"), &json!("sk-1"))
        );
        assert!(!format!("{:?}", all.env(&added.id).unwrap()).contains("sk-1"));
        all.spend(&added.id, 6.0, DEC_16, None).unwrap();
        all.spend(&added.id, 3.0, DEC_16, None).unwrap();
        assert_eq!((all.spent_of(&added.id, DEC_16), all.over_budget(&added.id, DEC_16)), (9.0, false));
        all.spend(&added.id, 1.0, DEC_16, None).unwrap();
        assert!(all.over_budget(&added.id, DEC_16));
        assert_eq!(all.spent_of(&added.id, JAN_1), 0.0, "a new month starts again");
        let again = accounts(&data, &home, "");
        assert_eq!((again.api_of(&added.id).unwrap().provider.as_str(), again.spent_of(&added.id, DEC_16)), ("deepseek", 10.0));
        assert!(!fs::read_to_string(data.join("accounts.json")).unwrap().contains("sk-1"), "the key stays out of the file");
        let plain = all.add("Perso", None).unwrap();
        assert_eq!(env_of(&all, &plain.id).get("ANTHROPIC_AUTH_TOKEN"), None);
        all.spend(&plain.id, 5.0, DEC_16, None).unwrap();
        assert_eq!(all.spent_of(&plain.id, DEC_16), 0.0);
    }

    /// costs nothing, whatever its model name would cost on a price list
    #[test]
    fn counts_nothing_for_a_local_model() {
        let (_base, home, data) = fake_home();
        let mut all = accounts(&data, &home, "ollama");
        let added = all.add("Ollama", Some(api(json!({ "provider": "ollama", "models": { "opus": "qwen3-coder" } })))).unwrap();
        all.spend(&added.id, 12.0, DEC_18, None).unwrap();
        assert_eq!((all.spent_of(&added.id, DEC_18), all.over_budget(&added.id, DEC_18)), (0.0, false));
        assert_eq!(env_of(&all, &added.id)["ANTHROPIC_BASE_URL"], "http://localhost:11434");
    }

    /// a custom endpoint on this computer (a proxy to a paid API) keeps its budget and counts its spend, saved and loaded again
    #[test]
    fn counts_the_spend_of_a_local_proxy() {
        let (_base, home, data) = fake_home();
        let mut all = accounts(&data, &home, "local");
        let added = all.add("Proxy", Some(api(json!({ "provider": "custom", "url": "http://localhost:4000", "budget": 10 })))).unwrap();
        all.spend(&added.id, 12.0, DEC_18, None).unwrap();
        assert_eq!((all.spent_of(&added.id, DEC_18), all.over_budget(&added.id, DEC_18)), (12.0, true));
        let again = accounts(&data, &home, "local");
        assert_eq!((again.api_of(&added.id).unwrap().budget.0, again.over_budget(&added.id, DEC_18)), (10.0, true));
    }

    /// keeps their names with the month, once each, ten at most
    #[test]
    fn keeps_the_models_without_a_price() {
        let (_base, home, data) = fake_home();
        let mut all = accounts(&data, &home, "sk-1");
        let id = all.add("OpenRouter", Some(api(json!({ "provider": "openrouter", "budget": 10 })))).unwrap().id;
        all.spend(&id, 0.0, DEC_18, Some("acme/unknown")).unwrap();
        all.spend(&id, 2.0, DEC_18, Some("acme/unknown")).unwrap();
        assert_eq!((all.uncounted_of(&id, DEC_18), all.spent_of(&id, DEC_18)), (vec!["acme/unknown".to_owned()], 2.0));
        let file = data.join("accounts.json");
        fs::remove_file(&file).unwrap();
        all.spend(&id, 0.0, DEC_18, Some("acme/unknown")).unwrap();
        all.spend(&id, 0.0, DEC_18, None).unwrap();
        all.spend(&id, -3.0, DEC_18, Some("")).unwrap();
        assert!(!file.exists(), "nothing new, nothing written");
        for n in 0..12 {
            all.spend(&id, 0.0, DEC_18, Some(&format!("acme/model-{n}"))).unwrap();
        }
        assert_eq!(all.uncounted_of(&id, DEC_18).len(), 10);
        let mut again = accounts(&data, &home, "");
        assert_eq!(again.uncounted_of(&id, DEC_18), all.uncounted_of(&id, DEC_18));
        assert_eq!(again.spent_of(&id, DEC_18), 2.0);
        assert!(again.uncounted_of(&id, JAN_2).is_empty());
        again.spend(&id, 1.0, JAN_2, None).unwrap();
        assert!(!fs::read_to_string(&file).unwrap().contains("uncounted"), "gone with its month");
    }

    /// reads an old file, and drops what is not a name
    #[test]
    fn reads_the_spend_of_an_old_file() {
        let spent = |spent: Value| {
            let raw = json!({ "accounts": [{ "id": "a", "name": "A", "api": { "provider": "openrouter" }, "spent": spent }] });
            serde_json::to_value(&parse_accounts(&raw)[0].spent).unwrap()
        };
        assert_eq!(spent(json!({ "month": "2026-12", "dollars": 1 })), json!({ "month": "2026-12", "dollars": 1 }));
        assert_eq!(spent(json!({ "month": "2026-12", "dollars": 1, "uncounted": ["x", "x", 3, ""] }))["uncounted"], json!(["x"]));
        assert_eq!(spent(json!({ "month": "2026-12", "dollars": -2 }))["dollars"], json!(0));
        assert_eq!(spent(json!({ "month": "2026-12", "dollars": "2" })), Value::Null);
    }

    /// never names one on a local model
    #[test]
    fn names_no_model_of_a_local_account() {
        let (_base, home, data) = fake_home();
        let mut all = accounts(&data, &home, "ollama");
        let id = all.add("Ollama", Some(api(json!({ "provider": "ollama", "models": { "opus": "qwen3-coder" } })))).unwrap().id;
        all.spend(&id, 0.0, DEC_18, Some("qwen3-coder")).unwrap();
        assert!(all.uncounted_of(&id, DEC_18).is_empty());
    }

    /// keeps a trigger's account and the automatons' one only when valid
    #[test]
    fn keeps_valid_account_settings() {
        let account = |account: &str| {
            let raw = json!({ "name": "Daily", "cwd": "/x", "prompt": "go", "kind": "cron", "cron": "0 8 * * *", "account": account });
            parse_trigger_input(&raw, &default_trigger()).unwrap().account
        };
        assert_eq!((account("taf"), account("../x")), ("taf".to_owned(), String::new()));
        let parsed = |raw: Value| serde_json::to_value(parse_preferences(&raw, "/h")).unwrap();
        let kept = json!({ "automataAccount": "main", "defaultAccount": "taf", "accountFallback": false });
        assert_eq!(parsed(kept.clone()), kept);
        assert_eq!(parsed(json!({ "automataAccount": "Bad Id", "defaultAccount": "../x" })), json!({}));
    }

    #[test]
    fn takes_ten_accounts_and_keeps_an_api_it_is_told() {
        let (_base, home, data) = fake_home();
        let mut all = accounts(&data, &home, "");
        let id = all.add("Key", Some(api(json!({ "provider": "deepseek" })))).unwrap().id;
        all.set_api(&id, api(json!({ "provider": "openrouter" }))).unwrap();
        assert_eq!(accounts(&data, &home, "").api_of(&id).unwrap().provider.as_str(), "openrouter");
        for n in 1..10 {
            all.add(&format!("a{n}"), None).unwrap();
        }
        // one that signs in takes no key
        all.set_api("a1", api(json!({ "provider": "openrouter" }))).unwrap();
        assert_eq!(all.api_of("a1"), None);
        assert_eq!(all.add("one more", None).unwrap_err().to_string(), "too many accounts");
        assert_eq!(all.list().len(), 10);
    }

    #[test]
    fn reads_no_account_from_a_file_that_is_not_json() {
        let (_base, home, data) = fake_home();
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("accounts.json"), "{ nope").unwrap();
        let all = accounts(&data, &home, "");
        assert!(all.list().is_empty() && all.main_name().is_empty());
    }

    #[test]
    fn says_when_the_main_folder_is_not_there_yet() {
        let (_base, home, data) = fake_home();
        fs::remove_dir_all(home.join(".claude")).unwrap();
        fs::remove_file(home.join(".claude.json")).unwrap();
        let mut all = accounts(&data, &home, "");
        all.add("Taf", None).unwrap();
        assert_eq!(read(&all.dir_of("taf").join(".claude.json")), json!({}));
    }
}
