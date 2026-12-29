//! The keys the user keeps beyond a session (for a project, for every session, for a trigger or a mod),
//! in a file of the desktop app's own folder. Each value is sealed by the operating system (Electron's safeStorage), which
//! only the app's main process reaches: the server asks it through the app's channel ([`Cipher`], app_port.rs). Without
//! the app, or with no real keyring behind it, there is no vault and the keys stay in memory (secrets.rs).
//! The names, scopes, consents and uses are written in clear (the page sees the names anyway); a value that cannot be
//! opened (another keychain, a key denied) counts as missing, but its sealed form stays in the file.

use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures_util::future::LocalBoxFuture;
use ring::rand::{SecureRandom, SystemRandom};
use shared::accounts::secrets::{MAX_SECRETS, is_secret_name};
use shared::types::{
    KeyLink, KeyLinkProblem, KeyLinkScope, KeysStorage, LastUsed, Num, OfferScope, Record, Secret, SecretEntry, StoredKey, Unreachable, VaultScope, VaultScopeKind,
};
use tokio::sync::watch;
use tokio::task::spawn_local;

use crate::base::json::{self, Json, Value};
use crate::base::order;
use crate::base::stored_file::{read_stored_json, write_whole};

use super::is_key;

/// Seals and opens values: the app's safeStorage, or a fake one in the tests.
pub trait Cipher {
    fn seal(&self, text: Secret) -> LocalBoxFuture<'static, Result<String, String>>;
    /// None for a value it cannot open.
    fn open(&self, sealed: Vec<String>) -> LocalBoxFuture<'static, Vec<Option<Secret>>>;
}

const MAX_KEYS: usize = 500;
const MAX_LINKS: usize = 2500;
const MAX_PROJECTS: usize = 50;
/// a use is written down at most this often per key: the filter around Playwright reads keys at every answer
const TOUCH_WRITE_MS: i64 = 60_000;
/// The name an API account's key is kept under (scope `account`, its id).
pub const ACCOUNT_KEY: &str = "API_KEY";

struct Entry {
    id: String,
    name: String,
    scope: VaultScope,
    /// as written in the file; None until sealed (or when sealing failed: kept in memory only)
    sealed: Option<String>,
    refused: bool,
    /// None when it could not be opened
    value: Option<Secret>,
    /// the projects where it is handed to a session without asking ("always for this project")
    allowed: Vec<String>,
    /// the projects whose sessions used it, most recent first
    used_in: Vec<String>,
    last_used: Option<LastUsed>,
    /// the fields of the file this server does not know
    rest: Json,
}

/// A saved key linked to a trigger, by its name and scope (every session's or a project's): one deleted then saved
/// again there works again.
struct Link {
    trigger: String,
    name: String,
    scope: VaultScope,
}

/// A key of the vault, with its value.
pub struct Found {
    pub id: String,
    pub value: Secret,
    pub scope: OfferScope,
    /// whether the project gets it without asking
    pub allowed: bool,
}

type Refusal = Rc<dyn Fn(&str)>;

pub struct Vault {
    storage: KeysStorage,
    file: PathBuf,
    cipher: Rc<dyn Cipher>,
    now: Box<dyn Fn() -> i64>,
    log: Box<dyn Fn(&str)>,
    entries: RefCell<Vec<Entry>>,
    links: RefCell<Vec<Link>>,
    /// the fields of the file, beside its keys, that this server does not know
    rest: Json,
    /// how many seals are waiting for their answer
    sealing: watch::Sender<usize>,
    failure: RefCell<Option<String>>,
    on_change: RefCell<Option<Rc<dyn Fn()>>>,
    on_refusal: RefCell<Option<Refusal>>,
}

fn strings(raw: Option<&Value>) -> Vec<String> {
    raw.and_then(Value::as_array).map(|list| list.iter().filter_map(|each| each.as_str().map(str::to_owned)).collect()).unwrap_or_default()
}

fn filled(raw: Option<&Value>) -> Option<&str> {
    raw.and_then(Value::as_str).filter(|text| !text.is_empty())
}

fn parse_scope(raw: Option<&Value>) -> Option<VaultScope> {
    let raw = raw?.as_object()?;
    let id = || filled(raw.get("id")).map(str::to_owned);
    match raw.get("kind").and_then(Value::as_str)? {
        "all" => Some(VaultScope::All),
        "project" => filled(raw.get("path")).filter(|path| Path::new(path).has_root()).map(|path| VaultScope::Project { path: path.to_owned() }),
        "trigger" => id().map(|id| VaultScope::Trigger { id }),
        "mod" => id().map(|id| VaultScope::Mod { id }),
        "account" => id().map(|id| VaultScope::Account { id }),
        "tool" => id().map(|id| VaultScope::Tool { id }),
        _ => None,
    }
}

fn is_shared(scope: &VaultScope) -> bool {
    matches!(scope, VaultScope::All | VaultScope::Project { .. })
}

/// The links of the file, one per trigger and name.
fn parse_links(raw: Option<Value>) -> Vec<Link> {
    let mut links: Vec<Link> = Vec::new();
    for each in raw.as_ref().and_then(Value::as_array).into_iter().flatten().take(MAX_LINKS) {
        let trigger = filled(each.get("trigger"));
        let name = each.get("name").and_then(Value::as_str).filter(|name| is_secret_name(name));
        let (Some(trigger), Some(name), Some(scope)) = (trigger, name, parse_scope(each.get("scope")).filter(is_shared)) else { continue };
        if !links.iter().any(|link| link.trigger == trigger && link.name == name) {
            links.push(Link { trigger: trigger.to_owned(), name: name.to_owned(), scope });
        }
    }
    links
}

/// `randomUUID()`.
fn new_id() -> String {
    let mut bytes = [0u8; 16];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// An entry of the file, without its value yet; None for one that is no key.
fn parse_entry(raw: Value) -> Option<Entry> {
    let Value::Object(mut rest) = raw else { return None };
    let name = rest.get("name").and_then(Value::as_str).filter(|name| is_secret_name(name))?.to_owned();
    let sealed = rest.get("sealed").and_then(Value::as_str)?.to_owned();
    let scope = parse_scope(rest.get("scope"))?;
    let last_used = rest.get("lastUsed").and_then(|used| Some(LastUsed { at: Num(used.get("at")?.as_f64()?), by: used.get("by")?.as_str()?.to_owned() }));
    let id = filled(rest.get("id")).map_or_else(new_id, str::to_owned);
    let mut allowed = strings(rest.get("allowed"));
    let mut used_in = strings(rest.get("usedIn"));
    allowed.truncate(MAX_PROJECTS);
    used_in.truncate(MAX_PROJECTS);
    for known in ["id", "name", "scope", "sealed", "allowed", "usedIn", "lastUsed"] {
        rest.shift_remove(known);
    }
    Some(Entry { id, name, scope, sealed: Some(sealed), refused: false, value: None, allowed, used_in, last_used, rest })
}

impl Entry {
    /// As the file holds it; None while it has never been sealed.
    fn stored(&self) -> Option<Value> {
        let sealed = self.sealed.as_ref()?;
        let mut stored = Json::new();
        stored.insert("id".to_owned(), self.id.clone().into());
        stored.insert("name".to_owned(), self.name.clone().into());
        stored.insert("scope".to_owned(), serde_json::to_value(&self.scope).ok()?);
        stored.insert("sealed".to_owned(), sealed.clone().into());
        stored.insert("allowed".to_owned(), self.allowed.clone().into());
        stored.insert("usedIn".to_owned(), self.used_in.clone().into());
        if let Some(used) = &self.last_used {
            stored.insert("lastUsed".to_owned(), serde_json::to_value(used).ok()?);
        }
        stored.extend(self.rest.clone());
        Some(Value::Object(stored))
    }
}

impl Vault {
    /// Reads the file and opens its values. An unreadable file is moved aside, and `log` told where.
    pub async fn open(file: &Path, cipher: Rc<dyn Cipher>, storage: KeysStorage, now: Box<dyn Fn() -> i64>, log: Box<dyn Fn(&str)>) -> Rc<Self> {
        let raw = read_stored_json(file, |raw| raw.get("keys").is_some_and(Value::is_array), |message| log(message));
        let mut rest = match raw {
            Some(Value::Object(rest)) => rest,
            _ => Json::new(),
        };
        let listed = match rest.shift_remove("keys") {
            Some(Value::Array(listed)) => listed,
            _ => Vec::new(),
        };
        rest.shift_remove("version");
        let links = parse_links(rest.shift_remove("links"));
        let mut read: Vec<Entry> = Vec::new();
        for entry in listed.into_iter().take(MAX_KEYS).filter_map(parse_entry) {
            if !read.iter().any(|other| other.name == entry.name && other.scope == entry.scope) {
                read.push(entry);
            }
        }
        let mut opened = cipher.open(read.iter().filter_map(|entry| entry.sealed.clone()).collect()).await.into_iter();
        for entry in &mut read {
            entry.value = opened.next().flatten().filter(|value| !value.expose().is_empty());
        }
        Rc::new(Self {
            storage,
            file: file.to_owned(),
            cipher,
            now,
            log,
            entries: RefCell::new(read),
            links: RefCell::new(links),
            rest,
            sealing: watch::Sender::new(0),
            failure: RefCell::default(),
            on_change: RefCell::default(),
            on_refusal: RefCell::default(),
        })
    }

    pub fn storage(&self) -> KeysStorage {
        self.storage.clone()
    }

    /// Called whenever a key is added, replaced, removed, or consented to.
    pub fn watch(&self, on_change: Box<dyn Fn()>) {
        *self.on_change.borrow_mut() = Some(on_change.into());
    }

    pub fn watch_refusals(&self, on_refusal: Box<dyn Fn(&str)>) {
        *self.on_refusal.borrow_mut() = Some(on_refusal.into());
    }

    /// The keys, for the page: never their values.
    pub fn list(&self) -> Vec<StoredKey> {
        let entries = self.entries.borrow();
        let links = self.links.borrow();
        let listed = entries.iter().filter_map(|entry| {
            let (scope, owner) = match &entry.scope {
                VaultScope::All => (VaultScopeKind::All, None),
                VaultScope::Project { path } => (VaultScopeKind::Project, Some(path.clone())),
                VaultScope::Trigger { id } => (VaultScopeKind::Trigger, Some(id.clone())),
                VaultScope::Mod { id } => (VaultScopeKind::Mod, Some(id.clone())),
                VaultScope::Account { .. } | VaultScope::Tool { .. } => return None,
            };
            let triggers: Vec<String> = links.iter().filter(|link| link.name == entry.name && link.scope == entry.scope).map(|link| link.trigger.clone()).collect();
            Some(StoredKey {
                id: entry.id.clone(),
                name: entry.name.clone(),
                scope,
                owner,
                used_in: entry.used_in.clone(),
                last_used: entry.last_used.clone(),
                triggers: Some(triggers).filter(|triggers| !triggers.is_empty()),
                unreadable: entry.value.is_none(),
                unsaved: entry.refused,
            })
        });
        listed.collect()
    }

    pub fn has(&self, id: &str) -> bool {
        self.entries.borrow().iter().any(|entry| entry.id == id)
    }

    /// Every value it holds, for nothing but masking them in Settings > Logs.
    pub fn values(&self) -> Vec<Secret> {
        self.entries.borrow().iter().filter_map(|entry| entry.value.clone()).collect()
    }

    /// The first entry with a value that `wanted` says yes to.
    fn find(&self, project: &str, scope: OfferScope, wanted: impl Fn(&Entry) -> bool) -> Option<Found> {
        let entries = self.entries.borrow();
        let (entry, value) = entries.iter().filter(|entry| wanted(entry)).find_map(|entry| Some((entry, entry.value.clone()?)))?;
        Some(Found { id: entry.id.clone(), value, scope, allowed: entry.allowed.iter().any(|allowed| allowed == project) })
    }

    /// The key a session of `project` gets under `name`: the project's own first, else the one for every session.
    pub fn lookup(&self, name: &str, project: &str) -> Option<Found> {
        self.find(project, OfferScope::Project, |entry| entry.name == name && matches!(&entry.scope, VaultScope::Project { path } if path == project))
            .or_else(|| self.find(project, OfferScope::All, |entry| entry.name == name && entry.scope == VaultScope::All))
    }

    /// The names a session of `project` can ask for: its project's keys and those for every session, with a value.
    pub fn names_for(&self, project: &str) -> Vec<String> {
        let entries = self.entries.borrow();
        let usable = entries.iter().filter(|entry| {
            entry.value.is_some()
                && match &entry.scope {
                    VaultScope::All => true,
                    VaultScope::Project { path } => path == project,
                    _ => false,
                }
        });
        let mut names: Vec<String> = usable.map(|entry| entry.name.clone()).collect();
        names.sort();
        names.dedup();
        names
    }

    /// An API account's key a session of `project` may be handed, and whether the project gets it without asking.
    pub fn account_key(&self, account: &str, project: &str) -> Option<Found> {
        self.find(project, OfferScope::Account, |entry| entry.name == ACCOUNT_KEY && matches!(&entry.scope, VaultScope::Account { id } if id == account))
    }

    /// An entry handed to a session of `project`, while it holds a value and is still for that project or every session,
    /// or an account's key.
    pub fn handed(&self, id: &str, project: &str) -> Option<Found> {
        let scope = match &self.entries.borrow().iter().find(|entry| entry.id == id)? {
            Entry { scope: VaultScope::All, .. } => OfferScope::All,
            Entry { scope: VaultScope::Account { .. }, name, .. } if name == ACCOUNT_KEY => OfferScope::Account,
            Entry { scope: VaultScope::Project { path }, .. } if path == project => OfferScope::Project,
            _ => return None,
        };
        self.find(project, scope, |entry| entry.id == id)
    }

    /// The keys of one owner (a trigger, a mod), with their values.
    pub fn entries_of(&self, scope: &VaultScope) -> Vec<SecretEntry> {
        let entries = self.entries.borrow();
        let owned = entries.iter().filter(|entry| entry.scope == *scope);
        owned.filter_map(|entry| Some(SecretEntry { name: entry.name.clone(), value: entry.value.clone()?, scope: None })).collect()
    }

    /// The names of a kind of owner's keys, by owner (a trigger's or a mod's, for the page).
    pub fn names_by(&self, kind: ShelfKind) -> Record<Vec<String>> {
        let mut names: Record<Vec<String>> = Record::default();
        for entry in self.entries.borrow().iter().filter(|entry| entry.value.is_some()) {
            let Some(owner) = kind.owner(&entry.scope) else { continue };
            let mut owned = names.get(owner).cloned().unwrap_or_default();
            owned.push(entry.name.clone());
            owned.sort();
            names.insert(owner.to_owned(), owned);
        }
        names
    }

    /// Keeps `value` under `name` there, replacing what was (an unreadable one too); returns its id, or None when it is
    /// not a valid key or the owner has too many. Usable at once; sealed and written in the background (see `flush`).
    pub fn set(self: &Rc<Self>, name: &str, scope: VaultScope, value: &Secret) -> Option<String> {
        if !is_key(name, value.expose()) {
            return None;
        }
        let id = {
            let mut entries = self.entries.borrow_mut();
            match entries.iter_mut().find(|entry| entry.name == name && entry.scope == scope) {
                // the file keeps the value before until this one is sealed
                Some(entry) => {
                    entry.value = Some(value.clone());
                    entry.id.clone()
                }
                None => {
                    let owned = entries.iter().filter(|entry| entry.scope == scope).count();
                    let most = if matches!(scope, VaultScope::All | VaultScope::Project { .. }) { MAX_KEYS } else { MAX_SECRETS };
                    if owned >= most || entries.len() >= MAX_KEYS {
                        return None;
                    }
                    let id = new_id();
                    entries.push(Entry {
                        id: id.clone(),
                        name: name.to_owned(),
                        scope,
                        sealed: None,
                        refused: false,
                        value: Some(value.clone()),
                        allowed: vec![],
                        used_in: vec![],
                        last_used: None,
                        rest: Json::new(),
                    });
                    id
                }
            }
        };
        self.seal(id.clone(), name.to_owned(), value.clone());
        self.changed();
        Some(id)
    }

    /// Each seal in a task of its own: a keychain slow to answer for one key holds up neither the others nor a removal.
    fn seal(self: &Rc<Self>, id: String, name: String, value: Secret) {
        self.sealing.send_modify(|waiting| *waiting += 1);
        let answer = self.cipher.seal(value.clone());
        let vault = self.clone();
        spawn_local(async move {
            match answer.await {
                Ok(sealed) => {
                    // replaced again meanwhile: the later value is sealed by its own turn
                    if let Some(entry) = vault.entries.borrow_mut().iter_mut().find(|entry| entry.id == id && entry.value.as_ref() == Some(&value)) {
                        entry.sealed = Some(sealed);
                        entry.refused = false;
                    }
                    vault.write();
                }
                Err(why) => {
                    vault.failed(format!("the key {name} is kept in memory only: {why}"));
                    vault.refuse(&id, &name, &value);
                }
            }
            vault.sealing.send_modify(|waiting| *waiting -= 1);
        });
    }

    fn refuse(&self, id: &str, name: &str, value: &Secret) {
        {
            let mut entries = self.entries.borrow_mut();
            let Some(entry) = entries.iter_mut().find(|entry| entry.id == id && entry.value.as_ref() == Some(value)) else { return };
            entry.sealed = None;
            entry.refused = true;
        }
        self.write();
        self.changed();
        let on_refusal = self.on_refusal.borrow().clone();
        if let Some(on_refusal) = on_refusal {
            on_refusal(name);
        }
    }

    /// Replaces the value of a key, wherever it is kept.
    pub fn replace(self: &Rc<Self>, id: &str, value: &Secret) -> bool {
        let found = self.entries.borrow().iter().find(|entry| entry.id == id).map(|entry| (entry.name.clone(), entry.scope.clone()));
        found.is_some_and(|(name, scope)| self.set(&name, scope, value).is_some())
    }

    pub fn remove(&self, id: &str) -> bool {
        let removed = {
            let mut entries = self.entries.borrow_mut();
            let before = entries.len();
            entries.retain(|entry| entry.id != id);
            entries.len() != before
        };
        if removed {
            self.write();
            self.changed();
        }
        removed
    }

    /// Forgets one key of an owner, or all of them (a trigger or a mod removed).
    pub fn forget(&self, scope: &VaultScope, name: Option<&str>) {
        let gone: Vec<String> =
            self.entries.borrow().iter().filter(|entry| entry.scope == *scope && name.is_none_or(|name| entry.name == name)).map(|entry| entry.id.clone()).collect();
        for id in gone {
            self.remove(&id);
        }
    }

    /// "Always for this project": the key goes to the project's sessions without asking.
    pub fn allow(&self, id: &str, project: &str) {
        {
            let mut entries = self.entries.borrow_mut();
            let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) else { return };
            if entry.allowed.iter().any(|allowed| allowed == project) {
                return;
            }
            entry.allowed.insert(0, project.to_owned());
            entry.allowed.truncate(MAX_PROJECTS);
        }
        self.write();
        self.changed();
    }

    /// A key was used by `by` (a session's name, a trigger's, a mod's), in `project` when it is a session's.
    pub fn touch(&self, id: &str, by: &str, project: Option<&str>) {
        let fresh = {
            let mut entries = self.entries.borrow_mut();
            let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) else { return };
            let at = (self.now)();
            let fresh = entry.last_used.as_ref().is_none_or(|used| at - used.at.0 as i64 >= TOUCH_WRITE_MS || used.by != by)
                || project.is_some_and(|project| entry.used_in.first().is_none_or(|first| first != project));
            entry.last_used = Some(LastUsed { at: Num(at as f64), by: by.to_owned() });
            if let Some(project) = project {
                entry.used_in.retain(|used| used != project);
                entry.used_in.insert(0, project.to_owned());
                entry.used_in.truncate(MAX_PROJECTS);
            }
            fresh
        };
        if fresh {
            self.write();
            self.changed();
        }
    }

    /// The keys of an owner (a trigger, a mod) were used by it.
    pub fn touch_owner(&self, scope: &VaultScope, by: &str) {
        let owned: Vec<String> = self.entries.borrow().iter().filter(|entry| entry.scope == *scope).map(|entry| entry.id.clone()).collect();
        for id in owned {
            self.touch(&id, by, None);
        }
    }

    /// Links a saved key, kept for every session or for `project`, to a trigger, in place of the one it had under that
    /// name. Returns that name, None when the key is not one it may have.
    pub fn link(&self, trigger: &str, id: &str, project: &str) -> Option<String> {
        let (name, scope) = {
            let entries = self.entries.borrow();
            let entry = entries.iter().find(|entry| entry.id == id && entry.value.is_some())?;
            let may = match &entry.scope {
                VaultScope::All => true,
                VaultScope::Project { path } => path == project,
                _ => false,
            };
            may.then(|| (entry.name.clone(), entry.scope.clone()))?
        };
        {
            let mut links = self.links.borrow_mut();
            let others = || links.iter().filter(|link| link.trigger != trigger || link.name != name);
            if others().count() >= MAX_LINKS || others().filter(|link| link.trigger == trigger).count() >= MAX_SECRETS {
                return None;
            }
            links.retain(|link| link.trigger != trigger || link.name != name);
            links.push(Link { trigger: trigger.to_owned(), name: name.clone(), scope });
        }
        self.write();
        self.changed();
        Some(name)
    }

    /// Takes a saved key back from a trigger, or all of them; the key itself stays.
    pub fn unlink(&self, trigger: &str, name: Option<&str>) {
        let removed = {
            let mut links = self.links.borrow_mut();
            let before = links.len();
            links.retain(|link| link.trigger != trigger || name.is_some_and(|name| link.name != name));
            links.len() != before
        };
        if removed {
            self.write();
            self.changed();
        }
    }

    /// The entry a link leads to now, and why it cannot be given to a trigger of `project`.
    fn linked(entries: &[Entry], link: &Link, project: &str) -> (Option<usize>, Option<KeyLinkProblem>) {
        let Some(at) = entries.iter().position(|entry| entry.name == link.name && entry.scope == link.scope) else { return (None, Some(KeyLinkProblem::Gone)) };
        let problem = match &link.scope {
            VaultScope::Project { path } if path != project => Some(KeyLinkProblem::OtherProject),
            _ => entries[at].value.is_none().then_some(KeyLinkProblem::Unreadable),
        };
        (Some(at), problem)
    }

    /// The keys linked to a trigger of `project`, and why one cannot be given.
    pub fn links_of(&self, trigger: &str, project: &str) -> Vec<KeyLink> {
        let entries = self.entries.borrow();
        let mut found: Vec<KeyLink> = self
            .links
            .borrow()
            .iter()
            .filter(|link| link.trigger == trigger)
            .map(|link| {
                let (scope, path) = match &link.scope {
                    VaultScope::Project { path } => (KeyLinkScope::Project, Some(path.clone())),
                    _ => (KeyLinkScope::All, None),
                };
                KeyLink { name: link.name.clone(), scope, project: path, problem: Self::linked(&entries, link, project).1 }
            })
            .collect();
        found.sort_by(|a, b| order::compare(&a.name, &b.name));
        found
    }

    /// The id, name and value of each key linked to a trigger of `project` that can be given.
    pub fn linked_entries(&self, trigger: &str, project: &str) -> Vec<(String, SecretEntry)> {
        let entries = self.entries.borrow();
        let links = self.links.borrow();
        let given = links.iter().filter(|link| link.trigger == trigger).filter_map(|link| match Self::linked(&entries, link, project) {
            (Some(at), None) => Some(&entries[at]),
            _ => None,
        });
        given.filter_map(|entry| Some((entry.id.clone(), SecretEntry { name: entry.name.clone(), value: entry.value.clone()?, scope: None }))).collect()
    }

    /// The names linked to each trigger, whatever became of the keys.
    pub fn linked_names(&self) -> Record<Vec<String>> {
        let mut names: Record<Vec<String>> = Record::default();
        for link in self.links.borrow().iter() {
            let mut owned = names.get(&link.trigger).cloned().unwrap_or_default();
            owned.push(link.name.clone());
            names.insert(link.trigger.clone(), owned);
        }
        names
    }

    /// Waits for the seals asked so far; an error when one of them or a write failed since the last flush.
    pub async fn flush(&self) -> Result<(), String> {
        // the sender lives as long as the vault: this wait ends only by the count
        let _ = self.sealing.subscribe().wait_for(|waiting| *waiting == 0).await;
        self.failure.borrow_mut().take().map_or(Ok(()), Err)
    }

    fn failed(&self, message: String) {
        (self.log)(&message);
        *self.failure.borrow_mut() = Some(message);
    }

    /// Outside any borrow: who watches reads the vault again.
    fn changed(&self) {
        let on_change = self.on_change.borrow().clone();
        if let Some(on_change) = on_change {
            on_change();
        }
    }

    /// The file, written whole and atomically (0600): the sealed values only, a value not sealed yet waits for its own write.
    fn write(&self) {
        let keys: Vec<Value> = self.entries.borrow().iter().filter_map(Entry::stored).collect();
        let mut file = Json::new();
        file.insert("version".to_owned(), 1.into());
        file.insert("keys".to_owned(), keys.into());
        let links: Vec<Value> = self
            .links
            .borrow()
            .iter()
            .filter_map(|link| Some(serde_json::json!({ "trigger": link.trigger, "name": link.name, "scope": serde_json::to_value(&link.scope).ok()? })))
            .collect();
        if !links.is_empty() {
            file.insert("links".to_owned(), links.into());
        }
        file.extend(self.rest.clone());
        if let Err(error) = write_whole(&self.file, &format!("{}\n", json::stringify_pretty(&file))) {
            self.failed(format!("the keys vault cannot be written: {error}"));
        }
    }
}

/// The keys of one kind of owner (each trigger's, each mod's): what the triggers and the mods keep, whether in the vault
/// or in a file. An error when the change could not be saved.
pub trait KeyShelf {
    fn names(&self, owner: &str) -> Vec<String>;
    fn all(&self) -> Record<Vec<String>>;
    fn entries(&self, owner: &str) -> Vec<SecretEntry>;
    fn set(&self, owner: &str, entries: &[SecretEntry]) -> io::Result<Vec<String>>;
    fn drop_keys(&self, owner: &str, name: Option<&str>) -> io::Result<()>;
}

/// Whose keys a shelf of the vault holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShelfKind {
    Trigger,
    Mod,
    Account,
    /// a tool's sign-in, by its connection
    Tool,
}

impl ShelfKind {
    fn scope(self, owner: &str) -> VaultScope {
        let id = owner.to_owned();
        match self {
            Self::Trigger => VaultScope::Trigger { id },
            Self::Mod => VaultScope::Mod { id },
            Self::Account => VaultScope::Account { id },
            Self::Tool => VaultScope::Tool { id },
        }
    }

    fn owner(self, scope: &VaultScope) -> Option<&str> {
        match (self, scope) {
            (Self::Trigger, VaultScope::Trigger { id })
            | (Self::Mod, VaultScope::Mod { id })
            | (Self::Account, VaultScope::Account { id })
            | (Self::Tool, VaultScope::Tool { id }) => Some(id),
            _ => None,
        }
    }
}

/// A [`KeyShelf`] in the vault: the keys of each trigger, or each mod, under a scope of its own.
pub struct VaultShelf {
    vault: Rc<Vault>,
    kind: ShelfKind,
}

impl VaultShelf {
    pub fn new(vault: Rc<Vault>, kind: ShelfKind) -> Self {
        Self { vault, kind }
    }
}

impl KeyShelf for VaultShelf {
    fn names(&self, owner: &str) -> Vec<String> {
        self.all().remove(owner).unwrap_or_default()
    }

    fn all(&self) -> Record<Vec<String>> {
        self.vault.names_by(self.kind)
    }

    fn entries(&self, owner: &str) -> Vec<SecretEntry> {
        self.vault.entries_of(&self.kind.scope(owner))
    }

    fn set(&self, owner: &str, entries: &[SecretEntry]) -> io::Result<Vec<String>> {
        let mut kept: Vec<String> = Vec::new();
        for SecretEntry { name, value, .. } in entries {
            if self.vault.set(name, self.kind.scope(owner), value).is_some() && !kept.contains(name) {
                kept.push(name.clone());
            }
        }
        Ok(kept)
    }

    fn drop_keys(&self, owner: &str, name: Option<&str>) -> io::Result<()> {
        self.vault.forget(&self.kind.scope(owner), name);
        Ok(())
    }
}

/// Forgets the keys of the owners gone (a trigger deleted before its keys went with it): those `kept` says no to.
pub fn prune_shelf(shelf: &dyn KeyShelf, kept: impl Fn(&str) -> bool) -> io::Result<()> {
    for (owner, _) in shelf.all().iter() {
        if !kept(owner) {
            shelf.drop_keys(owner, None)?;
        }
    }
    Ok(())
}

/// Moves the keys of a file shelf (trigger-keys.json, mods-env.json) into the vault, then removes the file, only once
/// the vault holds and has written every one of them: a failure leaves it for the next start. A name the vault already
/// holds keeps the vault's value: the file may be older (a start that failed, or keys typed while Snowkite ran without its
/// app).
pub async fn migrate_shelf(file: &Path, from: &dyn KeyShelf, to: &dyn KeyShelf, vault: &Vault) -> Result<(), String> {
    if !file.exists() {
        return Ok(());
    }
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    for (owner, _) in from.all().iter() {
        let held = to.names(owner);
        let mut moved = from.entries(owner);
        moved.retain(|entry| !held.contains(&entry.name));
        if to.set(owner, &moved).map_err(|error| error.to_string())?.len() < moved.len() {
            return Err(format!("the keys vault has no room for every key of {name}"));
        }
    }
    vault.flush().await?;
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(format!("{name} cannot be removed: {error}")),
        _ => Ok(()),
    }
}

/// Writes the names of the triggers' and the mods' keys kept in the vault beside the other data (OFFICE_DIR): Snowkite
/// started without its app cannot reach the vault, and says so rather than running without them.
pub fn write_vault_owners(file: &Path, vault: &Vault) -> io::Result<()> {
    let mut triggers = vault.names_by(ShelfKind::Trigger);
    for (id, linked) in vault.linked_names().iter() {
        let mut names = triggers.get(id).cloned().unwrap_or_default();
        names.extend(linked.iter().cloned());
        names.sort();
        names.dedup();
        triggers.insert(id.to_owned(), names);
    }
    let owners = Unreachable { triggers, mods: vault.names_by(ShelfKind::Mod) };
    write_whole(file, &format!("{}\n", json::stringify(&owners)))
}

pub fn read_vault_owners(file: &Path) -> Option<Unreachable> {
    let raw = json::parse(&String::from_utf8_lossy(&fs::read(file).ok()?))?;
    let raw = raw.as_object()?;
    let names = |kind: &str| -> Record<Vec<String>> {
        let owners = raw.get(kind).and_then(Value::as_object).into_iter().flatten();
        owners.map(|(owner, list)| (owner.clone(), strings(Some(list)))).filter(|(_, list)| !list.is_empty()).collect()
    };
    Some(Unreachable { triggers: names("triggers"), mods: names("mods") })
}

#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
pub(crate) mod tests;
