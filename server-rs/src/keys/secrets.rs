//! server/secrets.ts: the keys the user gives a session, never logged nor sent to the page, and used by the agent through
//! `os-secret`, a script Atrium writes and puts first in the sessions' PATH. The script talks to
//! /secrets/<session>/<key>/<action> (key: web/security's `secrets_key`, given in the session's environment only). A key
//! given for this session only stays in memory; one kept for a project or every session lives in the vault (vault.rs) and
//! reaches a session only once handed to it: with the user's consent, or without asking in a project they allowed.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use shared::accounts::secrets::{MAX_SECRETS, SECRET_TTL_MS, is_secret_name};
use shared::types::{KeysCard, OfferScope, PasteScope, Record, Secret, SecretEntry, StoredOffer, VaultScope};
use url::{Url, form_urlencoded};

use crate::base::{config, json, text};
use crate::files::guard::paths::{real_path, resolve_allowed_directory};

use super::is_key;
use super::vault::{Found, Vault};

/// Where a session stands for the vault, read whenever a key is used (its folder changes with its worktree): its name,
/// its project (git/worktrees), whether it is a trigger's run (never handed keys of the vault but its trigger's) and
/// whether its folder is not trusted (never handed one without asking).
#[derive(Debug, Clone)]
pub struct KeyPlace {
    pub name: String,
    pub project: String,
    pub trigger: bool,
    pub untrusted: bool,
}

/// An API account connected in Settings > Accounts whose key is offered under its provider's variable.
#[derive(Debug, Clone)]
pub struct AccountKey {
    pub env_name: String,
    pub account: String,
    pub name: String,
}

/// What the user answered in a box: the keys of the vault they hand over, and whether their project may have them without
/// asking from now on.
#[derive(Default)]
pub struct KeyConsent {
    pub stored: Vec<String>,
    pub always: bool,
}

/// Among the keys asked for, those a session does not hold yet.
pub struct Offer {
    /// those of the vault it gets without asking
    pub silent: Vec<String>,
    /// those of the vault to offer it
    pub stored: Vec<StoredOffer>,
    /// those nobody has
    pub missing: Vec<String>,
}

/// Where the session of this id stands, None for one that is gone.
pub type PlaceOf = Box<dyn Fn(&str) -> Option<KeyPlace>>;

/// What the store is given: none of it, and every key stays in memory.
pub struct StoreOptions {
    pub vault: Option<Rc<Vault>>,
    pub place: PlaceOf,
    pub accounts: Box<dyn Fn() -> Vec<AccountKey>>,
}

impl Default for StoreOptions {
    fn default() -> Self {
        Self { vault: None, place: Box::new(|_| None), accounts: Box::new(Vec::new) }
    }
}

struct Kept {
    value: Secret,
    at: i64,
}

/// The keys of every session, by name: those given to it alone (in memory, SECRET_TTL_MS at most) and those of the vault
/// handed to it (`granted`: by name, the vault's entry it was handed, whose value is read at each use, so a key replaced
/// in the settings is replaced everywhere; consent to one entry never opens another of the same name). A key given to the
/// session wins over the vault's. `on_change`: a session's names changed.
pub struct SecretStore {
    kept: RefCell<HashMap<String, BTreeMap<String, Kept>>>,
    granted: RefCell<HashMap<String, BTreeMap<String, String>>>,
    on_change: Box<dyn Fn(&str)>,
    now: Box<dyn Fn() -> i64>,
    options: StoreOptions,
}

fn alive(now: i64, at: i64) -> bool {
    now - at < SECRET_TTL_MS as i64
}

impl SecretStore {
    pub fn new(on_change: Box<dyn Fn(&str)>, now: Box<dyn Fn() -> i64>, options: StoreOptions) -> Self {
        Self { kept: RefCell::default(), granted: RefCell::default(), on_change, now, options }
    }

    pub fn place_of(&self, session_id: &str) -> Option<KeyPlace> {
        (self.options.place)(session_id)
    }

    /// Whether keys can be kept beyond a session (there is a vault).
    pub fn lasting(&self) -> bool {
        self.options.vault.is_some()
    }

    /// Keeps the valid entries for this session only (a later one wins over an earlier one of the same name); returns the
    /// names kept.
    pub fn set(&self, session_id: &str, entries: &[SecretEntry]) -> Vec<String> {
        let mut kept: Vec<String> = Vec::new();
        {
            let mut all = self.kept.borrow_mut();
            let mut keys = all.remove(session_id).unwrap_or_default();
            for SecretEntry { name, value, .. } in entries {
                if !is_key(name, value.expose()) || (!keys.contains_key(name) && keys.len() >= MAX_SECRETS) {
                    continue;
                }
                keys.insert(name.clone(), Kept { value: value.clone(), at: (self.now)() });
                if !kept.contains(name) {
                    kept.push(name.clone());
                }
            }
            if !keys.is_empty() {
                all.insert(session_id.to_owned(), keys);
            }
        }
        if !kept.is_empty() {
            (self.on_change)(session_id);
        }
        kept
    }

    /// Keys the user gave in a box or the session's menu, each where they chose (this session when there is no vault, or
    /// for a trigger's run), and the keys of the vault they handed over. A key saved from a session counts as allowed in
    /// its project, unless its folder is not trusted. Returns the names now held.
    pub fn give(&self, session_id: &str, entries: &[SecretEntry], consent: &KeyConsent) -> Vec<String> {
        let place = self.place_of(session_id);
        let vault = self.options.vault.as_ref().zip(place.as_ref().filter(|place| !place.trigger));
        let mut kept: Vec<String> = Vec::new();
        let mut own: Vec<SecretEntry> = Vec::new();
        for entry in entries {
            let saved = vault.and_then(|(vault, place)| match entry.scope {
                Some(PasteScope::Project) => Some((vault, place, VaultScope::Project { path: place.project.clone() })),
                Some(PasteScope::All) => Some((vault, place, VaultScope::All)),
                _ => None,
            });
            let Some((vault, place, scope)) = saved else {
                own.push(entry.clone());
                continue;
            };
            let Some(id) = vault.set(&entry.name, scope, &entry.value) else { continue };
            if !place.untrusted {
                vault.allow(&id, &place.project);
            }
            // the session's own copy would hide the key just saved
            if let Some(keys) = self.kept.borrow_mut().get_mut(session_id) {
                keys.remove(&entry.name);
            }
            self.grant_one(session_id, &entry.name, id);
            kept.push(entry.name.clone());
        }
        kept.extend(self.set(session_id, &own));
        for name in &consent.stored {
            let Some((found, _)) = self.offered(session_id, name) else { continue };
            if consent.always
                && let Some((vault, place)) = vault
                && !place.untrusted
            {
                vault.allow(&found.id, &place.project);
            }
            self.grant_one(session_id, name, found.id);
            kept.push(name.clone());
        }
        if !kept.is_empty() {
            (self.on_change)(session_id);
        }
        let mut seen = BTreeSet::new();
        kept.retain(|name| seen.insert(name.clone()));
        kept
    }

    /// Hands keys of the vault to a session: the entries it would be offered under these names (its project allowed them).
    pub fn grant(&self, session_id: &str, names: &[String]) {
        let mut granted = false;
        for name in names {
            if let Some((found, _)) = self.offered(session_id, name) {
                self.grant_one(session_id, name, found.id);
                granted = true;
            }
        }
        if granted {
            (self.on_change)(session_id);
        }
    }

    /// Among `names`, the keys the session does not hold yet.
    pub fn offer(&self, session_id: &str, names: &[String]) -> Offer {
        let held = self.names(session_id);
        let untrusted = self.place_of(session_id).is_some_and(|place| place.untrusted);
        let mut offer = Offer { silent: vec![], stored: vec![], missing: vec![] };
        for name in names.iter().filter(|name| !held.contains(name)) {
            match self.offered(session_id, name) {
                None => offer.missing.push(name.clone()),
                Some((found, _)) if found.allowed && !untrusted => offer.silent.push(name.clone()),
                Some((found, account)) => offer.stored.push(StoredOffer { name: name.clone(), scope: found.scope, account }),
            }
        }
        offer
    }

    /// The value of a key for a session. `used`: the agent uses it now (written down as the key's last use).
    pub fn get(&self, session_id: &str, name: &str, used: bool) -> Option<Secret> {
        if let Some(own) = self.own(session_id, name) {
            return Some(own);
        }
        let found = self.stored(session_id, name)?;
        if used && let (Some(vault), Some(place)) = (&self.options.vault, self.place_of(session_id)) {
            vault.touch(&found.id, &place.name, Some(&place.project));
        }
        Some(found.value)
    }

    /// Where a key the session holds is kept: given to it alone, or in the vault (for its project, or every session).
    pub fn scope_of(&self, session_id: &str, name: &str) -> Option<PasteScope> {
        if self.own(session_id, name).is_some() {
            return Some(PasteScope::Session);
        }
        match self.stored(session_id, name)?.scope {
            OfferScope::Project => Some(PasteScope::Project),
            OfferScope::All => Some(PasteScope::All),
            // an account's key is replaced in Settings > Accounts, not where a pasted one is kept
            _ => None,
        }
    }

    /// Every key the session holds.
    pub fn names(&self, session_id: &str) -> Vec<String> {
        let names: BTreeSet<String> = self.given(session_id).into_iter().chain(self.inherited(session_id)).collect();
        names.into_iter().collect()
    }

    /// The keys of the vault the session may ask for but does not hold yet (none for a trigger's run).
    pub fn saved(&self, session_id: &str) -> Vec<String> {
        let (Some(vault), Some(place)) = (&self.options.vault, self.place_of(session_id).filter(|place| !place.trigger)) else { return vec![] };
        let held = self.names(session_id);
        let accounts = (self.options.accounts)().into_iter().filter(|each| vault.account_key(&each.account, &place.project).is_some());
        let names: BTreeSet<String> = vault.names_for(&place.project).into_iter().chain(accounts.map(|each| each.env_name)).collect();
        names.into_iter().filter(|name| !held.contains(name)).collect()
    }

    /// The keys given to the session alone.
    pub fn given(&self, session_id: &str) -> Vec<String> {
        let now = (self.now)();
        let kept = self.kept.borrow();
        kept.get(session_id).map(|keys| keys.iter().filter(|(_, kept)| alive(now, kept.at)).map(|(name, _)| name.clone()).collect()).unwrap_or_default()
    }

    /// The keys of the vault handed to the session, but those it holds a copy of its own.
    pub fn inherited(&self, session_id: &str) -> Vec<String> {
        let own = self.given(session_id);
        let handed: Vec<String> = self.granted.borrow().get(session_id).map(|names| names.keys().cloned().collect()).unwrap_or_default();
        handed.into_iter().filter(|name| !own.contains(name) && self.stored(session_id, name).is_some()).collect()
    }

    /// Forgets one key, or all the keys of the session: its own copy and what it was handed, never the vault's entry.
    pub fn drop_keys(&self, session_id: &str, name: Option<&str>) {
        let dropped = {
            let (mut kept, mut granted) = (self.kept.borrow_mut(), self.granted.borrow_mut());
            match name {
                None => {
                    let own = kept.remove(session_id).is_some();
                    granted.remove(session_id).is_some() || own
                }
                Some(name) => {
                    let own = kept.get_mut(session_id).is_some_and(|keys| keys.remove(name).is_some());
                    let handed = granted.get_mut(session_id).is_some_and(|names| names.remove(name).is_some());
                    kept.retain(|_, keys| !keys.is_empty());
                    granted.retain(|_, names| !names.is_empty());
                    own || handed
                }
            }
        };
        if dropped {
            (self.on_change)(session_id);
        }
    }

    /// Every value held, the sessions' own and the vault's, for nothing but masking them in Settings > Logs.
    pub fn values(&self) -> Vec<Secret> {
        let mut values: Vec<Secret> = self.kept.borrow().values().flat_map(|keys| keys.values().map(|kept| kept.value.clone())).collect();
        values.extend(self.options.vault.iter().flat_map(|vault| vault.values()));
        values
    }

    /// Forgets the keys given more than SECRET_TTL_MS ago (those of the vault do not expire).
    pub fn sweep(&self) {
        let now = (self.now)();
        let mut changed = Vec::new();
        self.kept.borrow_mut().retain(|session_id, keys| {
            let before = keys.len();
            keys.retain(|_, kept| alive(now, kept.at));
            if keys.len() != before {
                changed.push(session_id.clone());
            }
            !keys.is_empty()
        });
        for session_id in changed {
            (self.on_change)(&session_id);
        }
    }

    /// A key of the vault changed (replaced, removed): the sessions it was handed to are told.
    pub fn vault_changed(&self) {
        let sessions: Vec<String> = self.granted.borrow().keys().cloned().collect();
        for session_id in sessions {
            (self.on_change)(&session_id);
        }
    }

    fn own(&self, session_id: &str, name: &str) -> Option<Secret> {
        let now = (self.now)();
        self.kept.borrow().get(session_id)?.get(name).filter(|kept| alive(now, kept.at)).map(|kept| kept.value.clone())
    }

    fn grant_one(&self, session_id: &str, name: &str, id: String) {
        self.granted.borrow_mut().entry(session_id.to_owned()).or_default().insert(name.to_owned(), id);
    }

    /// The vault's key a session would be offered under `name`: its project's, else every session's, else the key of an
    /// API account of the provider that reads it, with that account's name (none for a trigger's run).
    fn offered(&self, session_id: &str, name: &str) -> Option<(Found, Option<String>)> {
        let vault = self.options.vault.as_ref()?;
        let place = self.place_of(session_id).filter(|place| !place.trigger)?;
        if let Some(saved) = vault.lookup(name, &place.project) {
            return Some((saved, None));
        }
        let connected = (self.options.accounts)().into_iter().find(|each| each.env_name == name)?;
        Some((vault.account_key(&connected.account, &place.project)?, Some(connected.name)))
    }

    /// The vault's entry the session was handed under `name`, while it still is one for its project or every session.
    fn stored(&self, session_id: &str, name: &str) -> Option<Found> {
        let id = self.granted.borrow().get(session_id)?.get(name)?.clone();
        let place = self.place_of(session_id).filter(|place| !place.trigger)?;
        self.options.vault.as_ref()?.handed(&id, &place.project)
    }
}

/// A value as a .env line takes it: bare when it is plain, otherwise in double quotes (what dotenv and Laravel read back).
pub fn env_value(value: &str) -> String {
    if value.chars().all(|c| c.is_ascii_alphanumeric() || "_./:@+,-".contains(c)) {
        return value.to_owned();
    }
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"))
}

/// The text of a .env file with `name` set to `value`: its line replaced where it was (an `export` kept), else added at
/// the end. An error when the line could not be looked for: taken for "no such line", it would leave the old value first.
pub fn with_env_line(text: &str, name: &str, value: &str) -> Result<String, fancy_regex::Error> {
    // JavaScript's `\s` and its line ends, which `^` and `.` go by: not those of Rust's regex
    const SPACE: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";
    const NOT_END: &str = r"[^\n\r\x{2028}\x{2029}]";
    const START: &str = r"\A|[\n\r\x{2028}\x{2029}]";
    let name_of_line = fancy_regex::escape(name);
    // the line end before is taken, not looked behind for: a look-behind backtracks, and gives up on a large file
    let line = format!(r"((?:{START}){SPACE}*(?:export{SPACE}+)?){name_of_line}{SPACE}*={NOT_END}*");
    let line = fancy_regex::Regex::new(&line).expect("a pattern around an escaped name");
    let value = env_value(value);
    if let Some(found) = line.captures(text)? {
        let (whole, start) = (found.get(0).expect("the match"), found.get(1).expect("its start"));
        return Ok(format!("{}{}{name}={value}{}", &text[..whole.start()], start.as_str(), &text[whole.end()..]));
    }
    let end = if !text.is_empty() && !text.ends_with('\n') { "\n" } else { "" };
    Ok(format!("{text}{end}{name}={value}\n"))
}

/// Where an env file asked by the agent (relative to the folder it runs in) really is, if inside a folder the sessions may
/// work in; a link is followed and checked too. Its folder must exist.
pub fn env_file_at(cwd: &str, file: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    if file.is_empty() || file.contains('\0') || !Path::new(cwd).has_root() {
        return None;
    }
    let wanted = config::resolve(Path::new(cwd).join(file).to_str()?);
    let allowed = |folder: Option<&Path>| resolve_allowed_directory(folder?.to_str()?, roots, "");
    let target = allowed(wanted.parent())?.join(wanted.file_name()?);
    if fs::metadata(&target).is_err() {
        // nothing there, not even a link to nothing, which the write would follow out of the folder
        return fs::symlink_metadata(&target).is_err().then_some(target);
    }
    let real = real_path(&target).ok()?;
    (fs::symlink_metadata(&real).ok()?.is_file() && allowed(real.parent()).is_some()).then_some(real)
}

pub fn write_env_file(file: &Path, name: &str, value: &Secret) -> io::Result<()> {
    let before = match fs::read(file) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    // worked out before the file is opened: an error leaves it as it was
    let after = with_env_line(&before, name, value.expose()).map_err(io::Error::other)?;
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // the path is real: a link there now was put since it was checked
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    options.open(file)?.write_all(after.as_bytes())
}

/// Whether git ignores a file: None when its folder is not in a git repository (or git cannot tell).
pub async fn git_ignores(file: PathBuf) -> Option<bool> {
    let mut command = tokio::process::Command::new("git");
    command.arg("-C").arg(file.parent()?).args(["check-ignore", "-q", "--"]).arg(file.file_name()?);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let status = tokio::time::timeout(Duration::from_secs(10), command.status()).await.ok()?.ok()?;
    match status.code() {
        Some(0) => Some(true),
        Some(1) => Some(false),
        _ => None,
    }
}

/// The cookie of an `os-secret cookie`.
#[derive(Debug)]
pub struct Cookie {
    pub name: String,
    pub value: Secret,
    pub url: String,
}

/// The sign-in of an `os-secret auth`.
#[derive(Debug)]
pub struct Login {
    pub url: String,
    pub username: Secret,
    pub password: Secret,
}

/// What an `os-secret type` types: into the field that has focus in the tab on the site of `url` (empty: the only tab).
#[derive(Debug)]
pub struct TypeInput {
    pub value: Secret,
    pub url: String,
    pub shared: bool,
    /// another field than a password's too
    pub any_field: bool,
}

/// What a session's `os-secret` needs of the server, beside the store.
pub trait SecretsDeps {
    /// the folders the sessions may work in
    fn roots(&self) -> Vec<PathBuf>;
    /// opens a box asking the user for the keys `names` and those of the vault in `card` (false: refused, or the
    /// session's turn ended meanwhile); an error when the session cannot ask now
    fn ask<'a>(&'a self, session_id: &'a str, names: Vec<String>, why: &'a str, card: KeysCard) -> LocalBoxFuture<'a, Result<bool, String>>;
    /// nobody can answer a box of this session now: a trigger's run that no chat bot follows
    fn unattended(&self, _session_id: &str) -> bool {
        false
    }
    /// whether git ignores a file (None: not in a git repository)
    fn ignored(&self, file: PathBuf) -> LocalBoxFuture<'_, Option<bool>> {
        Box::pin(git_ignores(file))
    }
    /// puts a cookie in the session's own browser, or the shared one
    fn set_cookie(&self, session_id: &str, cookie: Cookie, shared: bool) -> LocalBoxFuture<'_, Result<(), String>>;
    /// signs the session's own browser in to a site with basic auth
    fn sign_in(&self, session_id: &str, login: Login) -> LocalBoxFuture<'_, Result<(), String>>;
    /// types a value into a field of one of the session's tabs; answers that tab's address
    fn type_value(&self, session_id: &str, input: TypeInput) -> LocalBoxFuture<'_, Result<String, String>>;
}

/// The answer to an `os-secret`: it may be a value, so `Debug` shows none of it.
#[derive(Debug)]
pub struct SecretsReply {
    pub status: u16,
    pub text: Secret,
}

fn reply(status: u16, text: impl Into<String>) -> SecretsReply {
    SecretsReply { status, text: Secret::from(text.into()) }
}

/// The login of an `os-secret auth` key, user then password: the password alone with `user`, else "user:password" (None
/// when it is not one).
pub fn login_of(value: &str, user: Option<&str>) -> Option<(Secret, Secret)> {
    let (username, password) = match user {
        Some(user) => (!user.contains(':')).then_some((user, value))?,
        None => value.split_once(':')?,
    };
    Some((Secret::from(username.to_owned()), Secret::from(password.to_owned())))
}

fn is_site(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://")) && Url::parse(url).is_ok()
}

const SITE_WANTED: &str = "Give the address of the site (https://…).";

/// What the browser said, without the values it may echo back.
fn without(why: &str, values: &[&Secret]) -> String {
    let mut values: Vec<&str> = values.iter().map(|value| value.expose()).filter(|value| text::len(value) >= 4).collect();
    values.sort_by_key(|value| std::cmp::Reverse(value.len()));
    values.iter().fold(why.to_owned(), |why, value| why.replace(value, "[secret]"))
}

/// The fields of a form, as URLSearchParams reads them: the first of a name.
struct Form(Vec<(String, String)>);

impl Form {
    fn read(body: &str) -> Self {
        Self(form_urlencoded::parse(body.as_bytes()).into_owned().collect())
    }

    fn get(&self, name: &str) -> &str {
        self.0.iter().find(|(field, _)| field == name).map_or("", |(_, value)| value)
    }
}

fn missing(name: &str) -> SecretsReply {
    reply(404, format!("No key named {name}: ask the user for it with `os-secret ask {name}`."))
}

/// The answers of /secrets/…: plain text, read by the agent (in English, like the script's own messages). `body`: the
/// form `os-secret` sent.
pub async fn answer_secrets(store: &SecretStore, deps: &dyn SecretsDeps, session_id: &str, action: &str, body: &str) -> SecretsReply {
    let form = Form::read(body);
    let name = form.get("name");
    // a key the agent uses now
    let used = || store.get(session_id, name, true);
    match action {
        "list" => {
            let mut lines = store.names(session_id);
            let saved = store.saved(session_id);
            if !saved.is_empty() {
                lines.push("Saved, yours with `os-secret ask NAME`:".to_owned());
                lines.extend(saved);
            }
            reply(200, if lines.is_empty() { "No key yet.".to_owned() } else { lines.join("\n") })
        }
        "ask" => ask(store, deps, session_id, &form).await,
        "value" => used().map_or_else(|| missing(name), |value| reply(200, value.expose())),
        // every key, for the filter around the session's Playwright server, which hides them in its answers
        "values" => {
            let values: Record<Option<Secret>> = store.names(session_id).into_iter().map(|each| (each.clone(), store.get(session_id, &each, false))).collect();
            reply(200, json::stringify(&values))
        }
        "env" => {
            let Some(value) = used() else { return missing(name) };
            let variable = Some(form.get("as")).filter(|given| !given.is_empty()).unwrap_or(name);
            if !is_secret_name(variable) {
                return reply(400, format!("{variable} is not a valid variable name."));
            }
            let file = Some(form.get("file")).filter(|given| !given.is_empty()).unwrap_or(".env");
            let Some(file) = env_file_at(form.get("cwd"), file, &deps.roots()) else {
                return reply(400, "That file is outside the folders Atrium works in, or its folder does not exist.");
            };
            let shown = file.display();
            if deps.ignored(file.clone()).await == Some(false) {
                return reply(409, format!("{shown} is not ignored by git: add it to .gitignore first (a key must never be committed), then run this again."));
            }
            match write_env_file(&file, variable, &value) {
                Ok(()) => reply(200, format!("{variable} written in {shown}.")),
                Err(error) => reply(500, format!("Cannot write {shown}: {error}")),
            }
        }
        "cookie" => {
            let Some(value) = used() else { return missing(name) };
            let url = form.get("url");
            if !is_site(url) {
                return reply(400, SITE_WANTED);
            }
            let cookie = Some(form.get("as")).filter(|given| !given.is_empty()).unwrap_or(name);
            let shared = form.get("shared") == "1";
            match deps.set_cookie(session_id, Cookie { name: cookie.to_owned(), value: value.clone(), url: url.to_owned() }, shared).await {
                Ok(()) => reply(200, format!("Cookie {cookie} set for {url} in your {}browser.", if shared { "shared " } else { "" })),
                Err(why) => reply(409, format!("Cannot set the cookie: {}", without(&why, &[&value]))),
            }
        }
        "auth" => {
            let Some(value) = used() else { return missing(name) };
            let url = form.get("url");
            let Some(site) = Url::parse(url).ok().filter(|_| is_site(url)) else { return reply(400, SITE_WANTED) };
            let user = Some(form.get("user")).filter(|given| !given.is_empty());
            let Some((username, password)) = login_of(value.expose(), user) else {
                return reply(
                    400,
                    if user.is_some() { "A user name has no colon.".to_owned() } else { format!("{name} is not a login: give it as user:password, or give the user with --user.") },
                );
            };
            // Chrome keeps the login until it closes: in the shared browser, it would stay after the session
            if form.get("shared") == "1" {
                return reply(400, "auth signs in your own browser only: the shared one would keep the login after you.");
            }
            match deps.sign_in(session_id, Login { url: url.to_owned(), username: username.clone(), password: password.clone() }).await {
                Ok(()) => {
                    reply(200, format!("Signed in to {} in your browser: its pages send the login by themselves until that browser closes.", site.origin().ascii_serialization()))
                }
                Err(why) => reply(409, format!("Cannot sign in: {}", without(&why, &[&value, &username, &password]))),
            }
        }
        "type" => {
            let Some(value) = used() else { return missing(name) };
            let url = form.get("url");
            if !url.is_empty() && !is_site(url) {
                return reply(400, "Give the address of the tab (https://…), or none when you have one tab only.");
            }
            let input = TypeInput { value: value.clone(), url: url.to_owned(), shared: form.get("shared") == "1", any_field: form.get("any") == "1" };
            match deps.type_value(session_id, input).await {
                Ok(tab) => reply(200, format!("{name} typed into the field that has focus in {tab}.")),
                Err(why) => reply(409, format!("Cannot type it: {}", without(&why, &[&value]))),
            }
        }
        "forget" => {
            if store.get(session_id, name, false).is_none() {
                return missing(name);
            }
            // only this session's copy: a key of the vault is removed by the user alone, in the settings
            store.drop_keys(session_id, Some(name));
            reply(200, format!("{name} forgotten by this session."))
        }
        _ => reply(404, "Unknown action."),
    }
}

/// `os-secret ask`: the keys saved and allowed come at once, a box asks the user for the others.
async fn ask(store: &SecretStore, deps: &dyn SecretsDeps, session_id: &str, form: &Form) -> SecretsReply {
    // cut at JavaScript's white space and commas
    let separates = |c: char| c == ',' || text::trim(c.encode_utf8(&mut [0; 4])).is_empty();
    let mut seen = BTreeSet::new();
    let names: Vec<String> = form.get("names").split(separates).filter(|name| !name.is_empty() && seen.insert(*name)).map(str::to_owned).collect();
    if names.is_empty() || !names.iter().all(|name| is_secret_name(name)) {
        return reply(400, "Give the names of the keys, as environment variables (GEMINI_API_KEY).");
    }
    let place = store.place_of(session_id);
    let can_save = store.lasting() && place.as_ref().is_some_and(|place| !place.trigger);
    let project = place.as_ref().map(|place| place.project.clone());
    let (card, paste, asked) = if form.get("again") == "1" {
        // the agent says a key it was given does not work: the box replaces it where it is kept
        let scopes = names.iter().map(|each| (each.clone(), store.scope_of(session_id, each).unwrap_or(PasteScope::Session))).collect();
        let card = KeysCard { stored: vec![], again: true, scopes: Some(scopes), can_always: false, can_save, project };
        (Some(card), names.clone(), names.clone())
    } else {
        let Offer { silent, stored, missing } = store.offer(session_id, &names);
        store.grant(session_id, &silent);
        let asked: Vec<String> = stored.iter().map(|each| each.name.clone()).chain(missing.iter().cloned()).collect();
        let can_always = missing.is_empty() && place.as_ref().is_some_and(|place| !place.untrusted);
        let card = (!asked.is_empty()).then_some(KeysCard { stored, again: false, scopes: None, can_always, can_save, project });
        (card, missing, asked)
    };
    if let Some(card) = card {
        if deps.unattended(session_id) {
            return reply(
                409,
                format!(
                    "Nobody can answer now: this is an automatic run and no chat bot follows it. Missing: {}. The user can give them to its trigger, in its settings (Keys).",
                    asked.join(", ")
                ),
            );
        }
        match deps.ask(session_id, paste, form.get("why"), card).await {
            Ok(true) => {}
            Ok(false) => return reply(409, "The user did not give the keys."),
            Err(why) => return reply(409, why),
        }
    }
    let now = store.names(session_id);
    let origin = |each: &String| format!("{each} ({})", if store.scope_of(session_id, each) == Some(PasteScope::Session) { "pasted" } else { "saved" });
    let list = |found: Vec<String>| if found.is_empty() { "none".to_owned() } else { found.join(", ") };
    let ready = names.iter().filter(|each| now.contains(each)).map(origin).collect();
    let others = now.iter().filter(|each| !names.contains(each)).cloned().collect();
    reply(200, format!("Ready: {}. Other keys given: {}.", list(ready), list(others)))
}

/// Writes the script under OFFICE_DIR/bin (put first in the sessions' PATH): rewritten at each start, so it follows
/// Atrium's version. Returns that folder.
pub fn install_script(data_dir: &Path) -> io::Result<PathBuf> {
    let folder = data_dir.join("bin");
    DirBuilder::new().recursive(true).create(&folder)?;
    let file = folder.join("os-secret");
    fs::write(&file, SCRIPT)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755))?;
    }
    Ok(folder)
}

/// The `os-secret` command (bash: macOS, Linux, and Git Bash under Windows, which Claude Code's Bash tool runs). Written
/// here rather than read from a file: the compiler turns a Windows checkout's line ends back into bash's.
const SCRIPT: &str = r#"#!/usr/bin/env bash
# os-secret: the keys the user gave this session in Atrium, used without ever printing them.
base=$OPEN_SPACE_SECRETS
if [ -z "$base" ]; then echo "os-secret only works in an Atrium session." >&2; exit 2; fi
wait=30
# the body, then the status on a line of its own
call() { local action=$1; shift; curl -sS --max-time "$wait" -w '\n%{http_code}' "$base/$action" --data-urlencode "cwd=$PWD" "$@"; }
# prints the body, fails unless the status is 200
reply() { local out; out=$(call "$@") || return 1; printf '%s\n' "$out" | sed '$d'; [ "$(printf '%s\n' "$out" | tail -n 1)" = 200 ]; }
# hides, in what goes through, the values of the variables named in OS_SECRET_NAMES: a value of one line from 4
# characters, and each line of a value of several (a .p8 or .pem key) from 8 characters, but its -----BEGIN/END----- lines
mask() {
  perl -pe 'BEGIN { for my $n (split " ", $ENV{OS_SECRET_NAMES}) { my $v = $ENV{$n}; next unless defined $v; if ($v =~ /\n/) { for my $l (split /\r?\n/, $v) { $l =~ s/^\s+|\s+$//g; push @v, $l if length($l) >= 8 && $l !~ /^-----(BEGIN|END) [^-]*-----$/ } } elsif (length($v) >= 4) { push @v, $v } } @v = sort { length($b) <=> length($a) } @v } for my $v (@v) { s/\Q$v\E/[secret]/g }'
}
# the value of a key, or its error on stderr
value_of() {
  local out; out=$(call value --data-urlencode "name=$1") || return 1
  value=$(printf '%s\n' "$out" | sed '$d')
  if [ "$(printf '%s\n' "$out" | tail -n 1)" != 200 ]; then printf '%s\n' "$value" >&2; return 1; fi
}
usage() {
  cat <<'EOF'
os-secret ask NAME... [--why "what it is for"]   takes the keys the user saved, or asks for them (a box in Atrium, waits up to 10 min)
os-secret ask NAME --again --why "what failed"    the key you were given does not work: asks the user to replace it
os-secret list                                    the names of the keys given, then those saved you can ask for (never their values)
os-secret env NAME [FILE] [--as VAR]              writes NAME into a .env file (default .env here), replacing its line
os-secret run NAME... -- COMMAND...               runs COMMAND with the keys as environment variables, output masked
os-secret file NAME -- COMMAND...                 writes the key in a temporary file (600) whose path is in $NAME_FILE, runs COMMAND, then deletes it; output masked
os-secret cookie NAME URL [--as COOKIE]           puts the key as a cookie for URL in your Atrium browser
os-secret auth NAME URL [--user USER]             signs your Atrium browser in to the site of URL (basic auth): the key is user:password, or the password with --user
os-secret type NAME [URL] [--any-field]           types the key into the password field that has focus in your browser's tab (the one on the site of URL, needed with several tabs); --any-field: another field too
  cookie and type take --shared: your tabs of the shared browser instead of your own browser
os-secret forget NAME                             forgets a key in this session (a saved one stays saved)
keys are kept for this session, this project or every session, as the user chose: you only ever see their names
EOF
}
command=$1
[ $# -gt 0 ] && shift
case "$command" in
  ask)
    why=""; names=""; again=""
    while [ $# -gt 0 ]; do
      case "$1" in --why) why=$2; shift; shift ;; --again) again=1; shift ;; *) names="$names $1"; shift ;; esac
    done
    wait=610
    reply ask --data-urlencode "names=$names" --data-urlencode "why=$why" --data-urlencode "again=$again" ;;
  list) reply list ;;
  env)
    name=$1; [ $# -gt 0 ] && shift; file=""; as=""
    while [ $# -gt 0 ]; do
      case "$1" in --as) as=$2; shift; shift ;; *) file=$1; shift ;; esac
    done
    reply env --data-urlencode "name=$name" --data-urlencode "file=$file" --data-urlencode "as=$as" ;;
  cookie|auth|type)
    name=""; url=""; as=""; user=""; shared=""; any=""
    while [ $# -gt 0 ]; do
      case "$1" in
        --as) as=$2; shift; shift ;;
        --user) user=$2; shift; shift ;;
        --shared) shared=1; shift ;;
        --any-field) any=1; shift ;;
        *) if [ -z "$name" ]; then name=$1; else url=$1; fi; shift ;;
      esac
    done
    reply "$command" --data-urlencode "name=$name" --data-urlencode "url=$url" --data-urlencode "as=$as" --data-urlencode "user=$user" --data-urlencode "shared=$shared" --data-urlencode "any=$any" ;;
  forget) reply forget --data-urlencode "name=$1" ;;
  run)
    # names are environment variable names (checked by Atrium), so a plain list splits safely
    names=""
    while [ $# -gt 0 ] && [ "$1" != -- ]; do names="$names $1"; shift; done
    if [ $# -eq 0 ] || [ -z "$names" ]; then usage >&2; exit 2; fi
    shift
    for name in $names; do
      value_of "$name" || exit 1
      export "$name=$value"
    done
    # whatever the command prints goes through a filter that hides the values (stderr joins stdout)
    if command -v perl >/dev/null 2>&1; then
      "$@" 2>&1 | OS_SECRET_NAMES="$names" mask
      exit "$PIPESTATUS"
    fi
    exec "$@" ;;
  file)
    name=$1; [ $# -gt 0 ] && shift
    if [ "$1" != -- ] || [ $# -lt 2 ] || [ -z "$name" ]; then usage >&2; exit 2; fi
    shift
    value_of "$name" || exit 1
    file=$(mktemp -t os-secret.XXXXXX) || exit 1
    # deleted however the command ends: an error, Ctrl-C, a stop
    trap 'rm -f "$file"' EXIT
    trap 'exit 129' HUP; trap 'exit 130' INT; trap 'exit 143' TERM
    chmod 600 "$file"
    case "$value" in *"
"*) printf '%s\n' "$value" > "$file" ;; *) printf '%s' "$value" > "$file" ;; esac
    export "$name"_FILE="$file"
    if command -v perl >/dev/null 2>&1; then
      "$@" 2>&1 | OS_SECRET_NAMES=OS_SECRET_VALUE OS_SECRET_VALUE="$value" mask
      exit "$PIPESTATUS"
    fi
    "$@" ;;
  *) usage; [ -z "$command" ] || [ "$command" = help ] || exit 2 ;;
esac
"#;

#[cfg(test)]
pub(crate) mod tests;
