//! Mods and their stored data.
//!
//! The user's mods (shared/mods.ts), one folder each under OFFICE_DIR/mods, written by sessions that run
//! there. This lists them, makes the folder of a new one, watches their files, and remembers when the user last saw each
//! one's data (OFFICE_DIR/mods-seen.json). The variables the user gives a mod in its settings are kept apart from its
//! folder, which its session reads (in the vault, else OFFICE_DIR/mods-env.json: see `keys`), and go only to its page when
//! it asks. The folder's CLAUDE.md, the rules a session writing a mod reads, is Snowkite's own (the kit's GUIDE.md): written
//! again whenever it differs.

pub mod actions;
mod catalog;
mod files;
pub mod page;
pub mod services;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::{self, DirBuilder};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, SystemTime};

use futures_util::future::LocalBoxFuture;
use notify::{EventKindMask, RecommendedWatcher};
use serde::{Deserialize, Serialize};
use shared::accounts::mods::{MOD_DATA_FOLDER, has_new_data, is_mod_id, is_mod_store_name, mod_id_for, read_manifest, tool_of_mod};
use shared::types::{ModInfo, ModMaking, ModSettings, Num, Record, Secret, SecretEntry};
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, spawn_local};
use tokio::time::{Instant, interval_at, sleep, timeout};

use crate::base::json::{self, Value};
use crate::base::order;
use crate::base::stored_file::{read_stored_json, write_whole};
use crate::files::guard::paths::{real_path, resolve_inside};
use crate::files::guard::was_set_aside;
use crate::keys::vault::{KeyShelf, prune_shelf};
use crate::web::security::mod_key;

const GUIDE: &str = "GUIDE.md";
/// in each mod's folder: the address its page is served at, for its session to test it (never served: it starts with a dot)
const ADDRESS: &str = ".address";
/// in each mod's folder: what its page saved (the kit's OpenSpace.store), one JSON file per name. Hidden, so a save neither
/// reloads the page nor marks new data
const STORE: &str = ".store";
const MAX_STORE_NAMES: usize = 100;
/// the name the kit keeps what a page last showed under (OpenSpace.last): another account must not find it
const LAST_DATA: &str = "last-data";
/// the saves of a burst (a page saving at each key typed) go to disk once
const STORE_FLUSH: Duration = Duration::from_millis(400);
const STARTER: &str = "starter.html";
/// in the folder of a mod asked for: what was asked, then how long its making took
const MAKING: &str = ".making.json";
/// a burst of writes (a session saving several files) is one change
const SETTLE: Duration = Duration::from_millis(250);
/// how deep and how many files are read to tell when a mod last changed
const MAX_DEPTH: usize = 4;
const MAX_FILES: usize = 400;
/// how often the mods in the Trash are looked for: put back, or the Trash emptied
const TRASH_CHECK: Duration = Duration::from_secs(60);

/// Puts a mod's folder in the Trash (files/explorer): where it went in the Trash folder, None when it was deleted or went to
/// the Recycle Bin.
pub type Trash = Box<dyn Fn(PathBuf) -> LocalBoxFuture<'static, io::Result<Option<PathBuf>>>>;

/// The connection a mod uses, by its id.
pub type Uses = Box<dyn Fn(&str) -> Option<String>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModKind {
    Window,
    Banner,
}

/// What hears that the list changed.
pub type OnChange = Box<dyn Fn(&[ModInfo])>;

pub struct ModsOptions {
    /// OFFICE_DIR/mods
    pub folder: PathBuf,
    /// where the kit ships (GUIDE.md, starter.html, served under /mod-kit/)
    pub kit_dir: PathBuf,
    /// OFFICE_DIR/mods-seen.json
    pub seen_file: PathBuf,
    /// the variables given to each mod, by mod id
    pub keys: Rc<dyn KeyShelf>,
    /// OFFICE_DIR/mods-trashed.json: the mods put in the Trash, whose variables stay until the Trash is emptied
    pub trash_file: PathBuf,
    pub trash: Trash,
    /// OFFICE_DIR/mods-files.json: what the user answered for the files outside its folder a mod asks for
    pub files_file: PathBuf,
    /// what "~" stands for in the path of a file a mod asks for
    pub home: String,
    pub secret: Secret,
    /// the port the mods' pages are served on (config.modsPort)
    pub port: u16,
    pub on_change: OnChange,
    pub log: Box<dyn Fn(&str)>,
    /// where the mods Snowkite ships are (one folder each: mod.json, index.html); none without it
    pub catalog_dir: Option<PathBuf>,
    /// the connection of the Tools page the user gave a mod
    pub uses: Uses,
}

/// A mod in the Trash: its name, and where its folder went.
#[derive(Clone, Serialize, Deserialize)]
struct Trashed {
    name: String,
    path: String,
}

#[derive(Default)]
struct State {
    seen: Record<Num>,
    /// the list the pages last got
    last: Vec<ModInfo>,
    /// the values saved and not written yet, by mod then name
    unwritten: HashMap<String, Record<Value>>,
    trashed: Record<Trashed>,
    watcher: Option<RecommendedWatcher>,
    /// what listens to the watcher, and what looks at the Trash
    tasks: Vec<JoinHandle<()>>,
    flushing: Option<JoinHandle<()>>,
}

pub struct Mods {
    /// itself, for the tasks it starts
    me: Weak<Mods>,
    options: ModsOptions,
    state: RefCell<State>,
}

/// The folder the mods live in; sessions may run in it, beside the user's own folders.
pub fn mods_folder(data_dir: &Path) -> PathBuf {
    data_dir.join("mods")
}

/// Where a mod's page is served: under a name of its own, so with an origin of its own (see web/http). The key lets it in
/// without a cookie.
pub fn mod_url(secret: &Secret, id: &str, port: u16) -> Secret {
    Secret::from(format!("http://{id}.localhost:{port}/mods/{}/{id}/", mod_key(secret, id).expose()))
}

fn is_shown(name: &str) -> bool {
    !name.starts_with('.') && name != "node_modules"
}

/// The latest change time (ms) among the files under `folder`, None when it holds none.
fn changed_at(folder: &Path) -> Option<f64> {
    fn walk(directory: &Path, depth: usize, seen: &mut usize, latest: &mut Option<f64>) {
        let Ok(entries) = fs::read_dir(directory) else { return };
        let mut names: Vec<_> = entries.filter_map(Result::ok).map(|entry| entry.file_name()).filter(|name| is_shown(&name.to_string_lossy())).collect();
        names.sort();
        for name in names {
            *seen += 1;
            if *seen > MAX_FILES {
                return;
            }
            let path = directory.join(name);
            let Ok(info) = fs::metadata(&path) else { continue };
            if info.is_dir() {
                if depth < MAX_DEPTH {
                    walk(&path, depth + 1, seen, latest);
                }
            } else {
                let at = millis(info.modified());
                *latest = Some(latest.map_or(at, |latest| latest.max(at)));
            }
        }
    }
    let (mut seen, mut latest) = (0, None);
    walk(folder, 0, &mut seen, &mut latest);
    latest.map(f64::round)
}

/// The time of `at` in ms since 1970, 0 when the system does not say.
fn millis(at: io::Result<SystemTime>) -> f64 {
    at.ok().and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

/// Makes a folder for this account only.
fn make_private(folder: &Path, recursive: bool) -> io::Result<()> {
    let mut made = DirBuilder::new();
    made.recursive(recursive);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
    made.create(folder)
}

/// A JSON object read from a file, None when there is none. One that cannot be read is moved aside and `log` told: what is
/// saved next replaces nothing.
fn read_object(file: &Path, log: impl FnOnce(&str)) -> Option<json::Json> {
    match read_stored_json(file, Value::is_object, log)? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

/// Tells of the changes under `folder`. Changes only: Linux would otherwise tell of each file opened, those the list itself
/// reads included. No link is followed out of the folder.
fn watcher(folder: &Path, heard: impl Fn(notify::Result<notify::Event>) + Send + 'static) -> notify::Result<RecommendedWatcher> {
    use notify::Watcher;
    let config = notify::Config::default().with_follow_symlinks(false).with_event_kinds(EventKindMask::CORE);
    let mut watcher = RecommendedWatcher::new(heard, config)?;
    watcher.watch(folder, notify::RecursiveMode::Recursive)?;
    Ok(watcher)
}

impl Mods {
    pub fn new(options: ModsOptions) -> Rc<Self> {
        Rc::new_cyclic(|me| Self { me: me.clone(), options, state: RefCell::default() })
    }

    /// Makes the folder, writes the guide, reads what was seen, and starts watching. Called once, inside the `LocalSet`.
    pub fn prepare(&self) -> io::Result<()> {
        let ModsOptions { folder, kit_dir, seen_file, trash_file, .. } = &self.options;
        make_private(folder, true)?;
        if let Err(error) = self.write_guide(&kit_dir.join(GUIDE), &folder.join("CLAUDE.md")) {
            self.log(&format!("cannot write the mods guide: {error}"));
        }
        {
            let mut state = self.state.borrow_mut();
            for (id, at) in read_object(seen_file, |message| self.log(message)).unwrap_or_default() {
                if let Some(at) = at.as_f64().filter(|_| is_mod_id(&id)) {
                    state.seen.insert(id, Num(at));
                }
            }
            for (id, entry) in read_object(trash_file, |message| self.log(message)).unwrap_or_default() {
                if let Ok(entry) = serde_json::from_value(entry)
                    && is_mod_id(&id)
                {
                    state.trashed.insert(id, entry);
                }
            }
        }
        let mods = self.list();
        for each in &mods {
            self.write_address(each);
        }
        self.forget_gone(&mods);
        self.state.borrow_mut().last = mods;
        self.look_at_the_trash_now_and_then();
        if let Err(error) = self.watch() {
            self.log(&format!("cannot watch the mods folder: {error}"));
        }
        Ok(())
    }

    fn write_guide(&self, guide: &Path, target: &Path) -> io::Result<()> {
        let guide = fs::read(guide)?;
        if fs::read(target).is_ok_and(|written| written == guide) {
            return Ok(());
        }
        fs::write(target, guide)
    }

    fn look_at_the_trash_now_and_then(&self) {
        let me = self.me.clone();
        let task = spawn_local(async move {
            let mut minutes = interval_at(Instant::now() + TRASH_CHECK, TRASH_CHECK);
            loop {
                minutes.tick().await;
                let Some(mods) = me.upgrade() else { return };
                mods.check_trash();
            }
        });
        self.state.borrow_mut().tasks.push(task);
    }

    fn watch(&self) -> notify::Result<()> {
        let (told, mut heard) = mpsc::unbounded_channel();
        // the watcher calls from a thread of its own
        let watcher = watcher(&self.options.folder, move |event| drop(told.send(event.map(drop))))?;
        let me = self.me.clone();
        let task = spawn_local(async move {
            while let Some(mut event) = heard.recv().await {
                loop {
                    if let Err(error) = event
                        && let Some(mods) = me.upgrade()
                    {
                        mods.log(&format!("the mods folder is not watched any more: {error}"));
                    }
                    let Ok(Some(next)) = timeout(SETTLE, heard.recv()).await else { break };
                    event = next;
                }
                let Some(mods) = me.upgrade() else { return };
                mods.announce();
            }
        });
        let mut state = self.state.borrow_mut();
        state.watcher = Some(watcher);
        state.tasks.push(task);
        Ok(())
    }

    /// Watches no more, and writes what is still waiting.
    pub fn stop(&self) {
        let (watcher, tasks) = {
            let mut state = self.state.borrow_mut();
            (state.watcher.take(), std::mem::take(&mut state.tasks))
        };
        drop(watcher);
        for task in tasks {
            task.abort();
        }
        self.flush_store();
    }

    fn log(&self, message: &str) {
        (self.options.log)(message);
    }

    fn folder_of(&self, id: &str) -> Option<PathBuf> {
        is_mod_id(id).then(|| resolve_inside(&self.options.folder, id)).flatten()
    }

    /// The folder and the mod.json of a mod that is there.
    fn manifest_of(&self, id: &str) -> Option<(PathBuf, PathBuf)> {
        let own = self.folder_of(id)?;
        let manifest = own.join("mod.json");
        manifest.exists().then_some((own, manifest))
    }

    /// What a mod's page saved under `name`, null when nothing.
    pub fn stored(&self, id: &str, name: &str) -> Value {
        if let Some(waiting) = self.state.borrow().unwritten.get(id).and_then(|waiting| waiting.get(name)) {
            return waiting.clone();
        }
        let read = || {
            let file = self.folder_of(id).filter(|_| is_mod_store_name(name))?.join(STORE).join(format!("{name}.json"));
            json::parse(&String::from_utf8_lossy(&fs::read(file).ok()?))
        };
        read().unwrap_or(Value::Null)
    }

    /// Keeps what a mod's page saved, written a little later; false when the mod is gone or has too many names already.
    pub fn store(&self, id: &str, name: &str, value: Value) -> bool {
        let Some((own, _)) = self.manifest_of(id).filter(|_| is_mod_store_name(name)) else { return false };
        let mut state = self.state.borrow_mut();
        let waiting = state.unwritten.entry(id.to_owned()).or_default();
        if waiting.get(name).is_none() && !own.join(STORE).join(format!("{name}.json")).exists() {
            let written = fs::read_dir(own.join(STORE)).map_or(0, Iterator::count);
            if written + waiting.len() >= MAX_STORE_NAMES {
                return false;
            }
        }
        waiting.insert(name.to_owned(), value);
        if state.flushing.is_none() {
            let me = self.me.clone();
            state.flushing = Some(spawn_local(async move {
                sleep(STORE_FLUSH).await;
                if let Some(mods) = me.upgrade() {
                    mods.flush_store();
                }
            }));
        }
        true
    }

    pub(super) fn forget_last(&self, id: &str) {
        if !self.stored(id, LAST_DATA).is_null() {
            self.store(id, LAST_DATA, Value::Null);
            self.flush_store();
        }
    }

    /// Writes the values waiting, each whole or not at all (a temporary file renamed).
    pub fn flush_store(&self) {
        let (timer, unwritten) = {
            let mut state = self.state.borrow_mut();
            (state.flushing.take(), std::mem::take(&mut state.unwritten))
        };
        if let Some(timer) = timer {
            timer.abort();
        }
        for (id, waiting) in unwritten {
            let Some(own) = self.folder_of(&id) else { continue };
            let written = waiting.iter().try_for_each(|(name, value)| {
                let file = own.join(STORE).join(format!("{name}.json"));
                // what cannot be read is set aside first, not written over
                read_stored_json(&file, |_| true, |message| self.log(message));
                write_whole(&file, &json::stringify(value))
            });
            if let Err(error) = written {
                self.log(&format!("cannot save the data of mod {id}: {error}"));
            }
        }
    }

    /// The names a mod's page saved something under.
    pub fn stored_names(&self, id: &str) -> Vec<String> {
        let written = self.folder_of(id).and_then(|own| fs::read_dir(own.join(STORE)).ok()).into_iter().flatten();
        let mut names: Vec<String> = written.filter_map(|entry| entry.ok()?.file_name().to_str()?.strip_suffix(".json").map(str::to_owned)).collect();
        names.extend(self.state.borrow().unwritten.get(id).into_iter().flat_map(|waiting| waiting.iter().map(|(name, _)| name.to_string())));
        names.sort();
        names.dedup();
        names
    }

    /// Tells the pages when the list is not what they last got.
    pub fn announce(&self) {
        let mods = self.list();
        if mods == self.state.borrow().last {
            return;
        }
        self.state.borrow_mut().last.clone_from(&mods);
        (self.options.on_change)(&mods);
    }

    /// The mods, by name: every folder with a mod.json (one that cannot be read yet still shows, under its folder's name).
    pub fn list(&self) -> Vec<ModInfo> {
        // the real path: what a session running there has as its folder
        let Ok(folder) = real_path(&self.options.folder) else { return Vec::new() };
        let Ok(entries) = fs::read_dir(&folder) else { return Vec::new() };
        let mut ids: Vec<String> = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok()).filter(|name| is_mod_id(name)).collect();
        ids.sort();
        let mut mods: Vec<ModInfo> = ids.into_iter().filter_map(|id| self.info(&folder, id)).collect();
        mods.sort_by(|a, b| order::compare(&a.manifest.name, &b.manifest.name));
        mods
    }

    fn info(&self, folder: &Path, id: String) -> Option<ModInfo> {
        let own = folder.join(&id);
        let manifest = own.join("mod.json");
        if !manifest.exists() {
            return None;
        }
        // null while it is being written
        let raw = fs::read(manifest).ok().and_then(|bytes| json::parse(&String::from_utf8_lossy(&bytes))).unwrap_or(Value::Null);
        let data_at = changed_at(&own.join(MOD_DATA_FOLDER));
        let seen_at = self.state.borrow().seen.get(&id).map(|at| at.0);
        let mut read = read_manifest(&raw, &id);
        read.logo = catalog::logo_in(&own, read.logo);
        let env_set = self.options.keys.names(&id);
        let uses = tool_of_mod(read.connection.as_ref()).and_then(|_| (self.options.uses)(&id));
        let connected = read.connection.is_some() && (uses.is_some() || (!read.env.is_empty() && read.env.iter().all(|need| env_set.contains(&need.name))));
        let (making, made_in) = self.making_of(&own, read.draft);
        let file_states = self.file_states(&id, &read.files);
        let made = fs::metadata(&own);
        Some(ModInfo {
            manifest: read,
            url: mod_url(&self.options.secret, &id, self.options.port),
            version: Num(changed_at(&own).unwrap_or(0.0)),
            unread: has_new_data(data_at, seen_at),
            data_at: data_at.map(Num),
            // where the system keeps no birth time, its last change stands for it
            added_at: Num(made.map_or(0.0, |info| millis(info.created().or_else(|_| info.modified())))),
            opened: seen_at.is_some(),
            env_set,
            uses,
            connected,
            file_states,
            making,
            made_in,
            folder: own.to_string_lossy().into_owned(),
            id,
        })
    }

    /// What a mod asked for is at: still being written, or how long that took once it is done.
    fn making_of(&self, own: &Path, draft: bool) -> (Option<ModMaking>, Option<Num>) {
        let file = own.join(MAKING);
        let Some(kept) = fs::read(&file).ok().and_then(|bytes| json::parse(&String::from_utf8_lossy(&bytes))) else { return (None, None) };
        if let Some(took) = kept["madeIn"].as_f64() {
            return (None, Some(Num(took)));
        }
        let (Some(request), Some(at)) = (kept["request"].as_str(), kept["at"].as_f64()) else { return (None, None) };
        if draft {
            let (Ok(page), Ok(starter)) = (fs::read(own.join("index.html")), fs::read(self.options.kit_dir.join(STARTER))) else { return (None, None) };
            return (Some(ModMaking { request: request.to_owned(), at: Num(at), written: page != starter }), None);
        }
        let Ok(done) = fs::metadata(own.join("mod.json")).and_then(|info| info.modified()) else { return (None, None) };
        let took = Num((millis(Ok(done)) - at).round().max(0.0));
        let written = write_whole(&file, &json::stringify(&serde_json::json!({ "request": request, "at": Num(at), "madeIn": took })));
        (None, written.is_ok().then_some(took))
    }

    /// The folder of a new mod asked for with `request`, with a manifest and the starter page: its session fills it.
    pub fn create(&self, request: &str, kind: ModKind) -> io::Result<ModInfo> {
        let ModsOptions { folder, kit_dir, .. } = &self.options;
        // read first: without it no half made mod is left behind
        let starter = fs::read(kit_dir.join(STARTER))?;
        let taken = fs::read_dir(folder)?.map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned())).collect::<io::Result<Vec<_>>>()?;
        let id = mod_id_for(request, &taken);
        // before anything is made: what was answered for a mod of this id is not this one's
        self.forget_files(|known| known != id)?;
        let own = folder.join(&id);
        make_private(&own, false)?;
        let mut manifest = serde_json::json!({ "name": id, "description": "", "icon": "puzzle", "width": 380, "height": 320, "draft": true });
        if kind == ModKind::Banner {
            manifest["banner"] = Value::Bool(true);
        }
        fs::write(own.join("mod.json"), format!("{}\n", json::stringify_pretty(&manifest)))?;
        fs::write(own.join("index.html"), starter)?;
        let asked = serde_json::json!({ "request": request, "at": Num(millis(Ok(SystemTime::now())).floor()) });
        fs::write(own.join(MAKING), json::stringify(&asked))?;
        self.announce();
        let made = self.list().into_iter().find(|each| each.id == id).ok_or_else(|| io::Error::other(format!("mod {id} was not made")))?;
        self.write_address(&made);
        Ok(made)
    }

    /// The rules for writing a mod: the folder's CLAUDE.md.
    pub fn guide(&self) -> String {
        fs::read(self.options.folder.join("CLAUDE.md")).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
    }

    /// Puts a mod's folder in the Trash. Its variables stay while it can be put back (`check_trash`), and go at once when it
    /// was deleted or sent to the Recycle Bin, where Snowkite cannot tell when it goes. Runs to its end even when nobody waits
    /// for it any more: a folder moved is always recorded.
    pub async fn remove(&self, id: &str) -> io::Result<()> {
        let Some(mods) = self.me.upgrade() else { return Ok(()) };
        let id = id.to_owned();
        spawn_local(async move { mods.removed(&id).await }).await.map_err(io::Error::other)?
    }

    async fn removed(&self, id: &str) -> io::Result<()> {
        let Some(own) = self.folder_of(id) else { return Ok(()) };
        let name = self.list().into_iter().find(|each| each.id == id).map_or_else(|| id.to_owned(), |each| each.manifest.name);
        // what its page just saved goes with it, to be there when it is put back
        self.flush_store();
        let kept = match (self.options.trash)(own).await? {
            Some(gone_to) => {
                self.state.borrow_mut().trashed.insert(id.to_owned(), Trashed { name, path: gone_to.to_string_lossy().into_owned() });
                self.save_trashed()
            }
            None => self.options.keys.drop_keys(id, None),
        };
        self.state.borrow_mut().seen.remove(id);
        let seen = self.save_seen();
        // one put back from the Trash is asked about again
        let forgot = self.forget_files(|known| known != id);
        self.announce();
        kept.and(seen).and(forgot)
    }

    /// The mods in the Trash, by id, with their name: their variables are still kept.
    pub fn in_trash(&self) -> Record<String> {
        self.state.borrow().trashed.iter().map(|(id, each)| (id.to_owned(), each.name.clone())).collect()
    }

    /// A mod put back from the Trash is no longer in it; one whose folder left the Trash (emptied) loses its variables.
    pub fn check_trash(&self) {
        let trashed: Vec<(String, String)> = self.state.borrow().trashed.iter().map(|(id, each)| (id.to_owned(), each.path.clone())).collect();
        let mut changed = false;
        for (id, gone_to) in trashed {
            let back = self.manifest_of(&id).is_some();
            if !back {
                // a Trash that cannot be looked into is not an empty one
                if !matches!(Path::new(&gone_to).try_exists(), Ok(false)) {
                    continue;
                }
                if let Err(error) = self.options.keys.drop_keys(&id, None) {
                    self.log(&format!("cannot forget the variables of mod {id}: {error}"));
                    continue;
                }
            }
            self.state.borrow_mut().trashed.remove(&id);
            changed = true;
        }
        if changed && let Err(error) = self.save_trashed() {
            self.log(&format!("cannot save the mods in the Trash: {error}"));
        }
    }

    /// The variables of mods that are neither here nor in the Trash (removed before this was kept), when the folder could be
    /// read.
    fn forget_gone(&self, mods: &[ModInfo]) {
        // nor once the list of the Trash was set aside: the mods it named keep their variables
        if fs::read_dir(&self.options.folder).is_err() || was_set_aside(&self.options.trash_file) {
            return;
        }
        let trashed = self.in_trash();
        let pruned = prune_shelf(self.options.keys.as_ref(), |id| mods.iter().any(|each| each.id == id) || trashed.get(id).is_some());
        if let Err(error) = pruned {
            self.log(&format!("cannot forget the variables of mods gone: {error}"));
        }
        if let Err(error) = self.forget_files(|id| mods.iter().any(|each| each.id == id)) {
            self.log(&format!("cannot forget the files allowed to mods gone: {error}"));
        }
    }

    /// What the user set in a mod's settings: its name, description, icon, pace and refresh trigger in its mod.json (the rest
    /// of the file as its agent wrote it), its variables here. A variable left out is forgotten; one given without a value
    /// keeps its own.
    pub fn configure(&self, id: &str, settings: &ModSettings) -> io::Result<()> {
        let Some((own, manifest)) = self.manifest_of(id) else { return Ok(()) };
        // one that cannot be read is set aside, and rewritten whole
        let mut raw = read_object(&manifest, |message| self.log(message)).unwrap_or_default();
        let ModSettings { name, description, icon, logo, refresh, refresh_trigger, env } = settings;
        let logo = catalog::keep_logo(&own, read_manifest(&Value::Object(raw.clone()), id).logo, logo.as_ref())?;
        match logo {
            Some(logo) => raw.insert("logo".to_owned(), logo.into()),
            None => raw.shift_remove("logo"),
        };
        for (key, value) in [
            ("name", Value::from(name.as_str())),
            ("description", Value::from(description.as_str())),
            ("icon", Value::from(icon.as_str())),
            ("refresh", serde_json::to_value(refresh)?),
            ("refreshTrigger", serde_json::to_value(refresh_trigger)?),
        ] {
            raw.insert(key.to_owned(), value);
        }
        write_whole(&manifest, &format!("{}\n", json::stringify_pretty(&raw)))?;
        let keys = &self.options.keys;
        for before in keys.names(id) {
            if !env.iter().any(|each| each.name == before) {
                keys.drop_keys(id, Some(&before))?;
            }
        }
        let given = env.iter().filter(|each| !each.value.expose().is_empty());
        let given: Vec<SecretEntry> = given.map(|each| SecretEntry { name: each.name.clone(), value: each.value.clone(), scope: None }).collect();
        keys.set(id, &given)?;
        self.announce();
        Ok(())
    }

    /// The variables the user gave a mod, for its page.
    pub fn env_of(&self, id: &str) -> Record<Secret> {
        self.options.keys.entries(id).into_iter().map(|each| (each.name, each.value)).collect()
    }

    /// The user has the mod in sight: its data as it is now counts as seen.
    pub fn mark_seen(&self, id: &str) -> io::Result<()> {
        let Some(own) = self.folder_of(id) else { return Ok(()) };
        // one without data is seen too: it is no longer new
        let at = changed_at(&own.join(MOD_DATA_FOLDER)).unwrap_or(0.0);
        if at <= self.state.borrow().seen.get(id).map_or(-1.0, |seen| seen.0) {
            return Ok(());
        }
        self.state.borrow_mut().seen.insert(id.to_owned(), Num(at));
        self.save_seen()?;
        self.announce();
        Ok(())
    }

    fn write_address(&self, each: &ModInfo) {
        let file = Path::new(&each.folder).join(ADDRESS);
        if let Err(error) = write_whole(&file, &format!("{}\n", each.url.expose())) {
            self.log(&format!("cannot write the address of mod {}: {error}", each.id));
        }
    }

    fn save_trashed(&self) -> io::Result<()> {
        let text = json::stringify(&self.state.borrow().trashed);
        write_whole(&self.options.trash_file, &format!("{text}\n"))
    }

    fn save_seen(&self) -> io::Result<()> {
        let text = json::stringify(&self.state.borrow().seen);
        write_whole(&self.options.seen_file, &format!("{text}\n"))
    }

    /// The real path of a file of a mod, served to its page: None unless it is a shown file of its folder.
    pub fn file(&self, id: &str, relative: &str) -> Option<PathBuf> {
        let own = self.folder_of(id)?;
        // on Windows a backslash separates too
        if !relative.split(std::path::is_separator).all(is_shown) {
            return None;
        }
        resolve_inside(&own, if relative.is_empty() { "index.html" } else { relative }).filter(|real| real.is_file())
    }
}

/// What a page saved just before the server ends is not lost.
impl Drop for Mods {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests;
