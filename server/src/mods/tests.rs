use super::*;
use crate::base::json::Json;
use crate::files::explorer::journal::version_of;
use crate::files::guard::paths::real_path;
use crate::i18n::st;
use crate::keys::key_file::KeyFile;
use crate::keys::vault::testing::entry;
use serde_json::json;
use shared::accounts::mods::is_unshown;
use shared::types::ModFileAsked;
use shared::types::{ModEnvValue, ModIcon};
use std::cell::Cell;
use std::collections::VecDeque;
use std::fs;
use std::time::SystemTime;
use tokio::task::LocalSet;
use tokio::time::{advance, timeout};

async fn local(test: impl Future<Output = ()>) {
    LocalSet::new().run_until(test).await;
}

/// A folder holding the kit and a Trash, and in it one folder per data folder of a test.
struct Base {
    folder: tempfile::TempDir,
    changes: Rc<RefCell<Vec<Vec<ModInfo>>>>,
    logged: Rc<RefCell<Vec<String>>>,
    /// how long the fake Trash takes
    slow: Rc<Cell<Duration>>,
    /// errors the next moves to the Trash fail with
    refusals: Rc<RefCell<VecDeque<io::ErrorKind>>>,
}

impl Base {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let kit = folder.path().join("kit");
        fs::create_dir(&kit).unwrap();
        fs::write(kit.join("GUIDE.md"), "# the rules\n").unwrap();
        fs::write(kit.join("starter.html"), "<!doctype html><os-loading></os-loading>\n").unwrap();
        fs::create_dir(folder.path().join("Trash")).unwrap();
        Self { folder, changes: Rc::default(), logged: Rc::default(), slow: Rc::default(), refusals: Rc::default() }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.folder.path().join(relative)
    }

    fn mods(&self, name: &str) -> Rc<Mods> {
        let trash = self.path("Trash");
        let (slow, refusals) = (self.slow.clone(), self.refusals.clone());
        let move_to_trash: Trash = Box::new(move |folder| {
            let target = trash.join(folder.file_name().unwrap());
            let (wait, refusal) = (slow.get(), refusals.borrow_mut().pop_front());
            Box::pin(async move {
                tokio::time::sleep(wait).await;
                match refusal {
                    Some(kind) => Err(kind.into()),
                    None => fs::rename(folder, &target).map(|()| Some(target)),
                }
            })
        });
        let (changes, logged) = (self.changes.clone(), self.logged.clone());
        Mods::new(ModsOptions {
            folder: self.path(name).join("mods"),
            kit_dir: self.path("kit"),
            seen_file: self.path(name).join("seen.json"),
            keys: Rc::new(KeyFile::new(&self.path(name).join("env.json"), |_| {})),
            trash_file: self.path(name).join("trashed.json"),
            trash: move_to_trash,
            files_file: self.path(name).join("files.json"),
            home: self.path("home").to_string_lossy().into_owned(),
            secret: Secret::from("secret".to_owned()),
            port: 4850,
            on_change: Box::new(move |mods| changes.borrow_mut().push(mods.to_vec())),
            log: Box::new(move |message| logged.borrow_mut().push(message.to_owned())),
            catalog_dir: Some(self.path("catalog")),
            uses: Box::new(|_| None),
        })
    }

    /// A mod of the catalogue, as Snowkite ships one.
    fn ship(&self, id: &str, version: u32, page: &str) {
        let folder = self.path("catalog").join(id);
        fs::create_dir_all(folder.join("icons")).unwrap();
        let manifest = json!({ "version": version, "icon": "list", "width": 900, "height": 600, "refresh": 300, "name": { "fr": "Tâches", "en": "Tasks" }, "description": { "fr": "Par état", "en": "By state" } });
        fs::write(folder.join("mod.json"), manifest.to_string()).unwrap();
        fs::write(folder.join("index.html"), page).unwrap();
        fs::write(folder.join("icons/a.svg"), "<svg/>").unwrap();
        fs::write(folder.join("preview.fr.webp"), "picture").unwrap();
    }

    fn prepared(&self, name: &str) -> Rc<Mods> {
        let mods = self.mods(name);
        mods.prepare().unwrap();
        mods
    }

    fn empty_the_trash(&self) {
        fs::remove_dir_all(self.path("Trash")).unwrap();
        fs::create_dir(self.path("Trash")).unwrap();
    }
}

fn settings(name: &str, env: &[(&str, &str)]) -> ModSettings {
    let env = env.iter().map(|&(name, value)| ModEnvValue { name: name.to_owned(), value: Secret::from(value.to_owned()) }).collect();
    ModSettings { name: name.to_owned(), description: String::new(), icon: ModIcon::List, refresh: Num(0.0), refresh_trigger: None, env, logo: None }
}

fn env(mods: &Mods, id: &str) -> Value {
    serde_json::to_value(mods.env_of(id)).unwrap()
}

fn read(file: PathBuf) -> Value {
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

/// writes the settings in mod.json, keeps the variables apart, and a variable given without a value keeps its own
#[tokio::test]
async fn writes_the_settings_and_keeps_the_variables_apart() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("settings");
        let made = mods.create("settings test", ModKind::Window).unwrap();
        let manifest = Path::new(&made.folder).join("mod.json");
        fs::write(&manifest, r#"{"name":"Old","width":500,"env":[{"name":"TOKEN","label":"Ton token"}]}"#).unwrap();
        let mut given = settings("Tickets", &[("TOKEN", "abc"), ("EMAIL", "me@x.y")]);
        (given.description, given.refresh, given.refresh_trigger) = ("Mes tickets".to_owned(), Num(300.0), Some("916f9cd5fbc90b8c".to_owned()));
        mods.configure(&made.id, &given).unwrap();
        let text = fs::read_to_string(&manifest).unwrap();
        assert_eq!(
            json::parse(&text).unwrap(),
            json!({ "name": "Tickets", "width": 500, "env": [{ "name": "TOKEN", "label": "Ton token" }], "description": "Mes tickets", "icon": "list", "refresh": 300,
                "refreshTrigger": "916f9cd5fbc90b8c" })
        );
        assert!(text.contains("\"refresh\": 300,") && text.ends_with("}\n"), "written as JSON.stringify does: {text}");
        let listed = || mods.list().into_iter().find(|each| each.id == made.id).unwrap();
        assert_eq!(listed().manifest.refresh_trigger.as_deref(), Some("916f9cd5fbc90b8c"));
        assert!(!text.contains("abc"), "no value in the folder its agent reads");
        assert_eq!(listed().env_set, ["EMAIL", "TOKEN"]);
        mods.configure(&made.id, &settings("Tickets", &[("TOKEN", "")])).unwrap();
        assert_eq!(env(&mods, &made.id), json!({ "TOKEN": "abc" }), "kept without a new value, forgotten when left out");
        let again = base.prepared("settings");
        assert_eq!(env(&again, &made.id), json!({ "TOKEN": "abc" }), "read back after a restart");
        again.remove(&made.id).await.unwrap();
        assert_eq!(env(&again, &made.id), json!({ "TOKEN": "abc" }), "kept while it is in the Trash");
        assert_eq!(serde_json::to_value(again.in_trash()).unwrap(), json!({ (made.id.clone()): "Tickets" }));
        base.empty_the_trash();
        again.check_trash();
        assert_eq!(env(&again, &made.id), json!({}), "gone once the Trash is emptied");
        assert!(again.in_trash().is_empty());
    })
    .await;
}

/// keeps the variables of a mod put back from the Trash, and forgets those of mods gone for good
#[tokio::test]
async fn keeps_the_variables_of_a_mod_put_back() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("restore");
        let made = mods.create("restore test", ModKind::Window).unwrap();
        mods.configure(&made.id, &settings("Back", &[("TOKEN", "abc")])).unwrap();
        mods.remove(&made.id).await.unwrap();
        fs::rename(base.path("Trash").join(&made.id), &made.folder).unwrap();
        mods.check_trash();
        assert!(mods.in_trash().is_empty());
        assert_eq!(env(&mods, &made.id), json!({ "TOKEN": "abc" }));
        KeyFile::new(&base.path("restore/env.json"), |_| {}).set("long-gone", &[entry("OLD", "old")]).unwrap();
        let again = base.prepared("restore");
        assert_eq!(env(&again, "long-gone"), json!({}), "neither here nor in the Trash");
        assert_eq!(env(&again, &made.id), json!({ "TOKEN": "abc" }));
    })
    .await;
}

/// writes the rules as the folder’s CLAUDE.md, and makes a new mod a draft from the starter
#[tokio::test]
async fn writes_the_rules_and_makes_a_draft() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("new");
        assert_eq!(fs::read_to_string(base.path("new/mods/CLAUDE.md")).unwrap(), "# the rules\n");
        assert_eq!(mods.guide(), "# the rules\n");
        let made = mods.create("Mes ventes du jour", ModKind::Window).unwrap();
        assert_eq!(made.id, "mes-ventes-jour");
        assert!(made.manifest.draft);
        let key = mod_key(&Secret::from("secret".to_owned()), &made.id);
        assert_eq!(made.url.expose(), format!("http://mes-ventes-jour.localhost:4850/mods/{}/mes-ventes-jour/", key.expose()));
        let own = Path::new(&made.folder);
        assert!(fs::read_to_string(own.join("index.html")).unwrap().contains("os-loading"));
        assert_eq!(fs::read_to_string(own.join(".address")).unwrap().trim(), made.url.expose());
        assert_eq!(
            fs::read_to_string(own.join("mod.json")).unwrap(),
            "{\n  \"name\": \"mes-ventes-jour\",\n  \"description\": \"\",\n  \"icon\": \"puzzle\",\n  \"width\": 380,\n  \"height\": 320,\n  \"draft\": true\n}\n"
        );
        assert_eq!(mods.create("Mes ventes du jour", ModKind::Window).unwrap().id, "mes-ventes-jour-2");
        assert_eq!(base.changes.borrow().last().map(Vec::len), Some(2), "the pages are told");
    })
    .await;
}

/// lists the folders with a manifest, by name
#[tokio::test]
async fn lists_the_folders_with_a_manifest() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("list");
        let folder = base.path("list/mods");
        for (id, manifest) in [("zeta", r#"{"name":"Alpha"}"#), ("alpha", r#"{"name":"Zed"}"#), ("broken", "{not json")] {
            fs::create_dir(folder.join(id)).unwrap();
            fs::write(folder.join(id).join("mod.json"), manifest).unwrap();
        }
        fs::create_dir(folder.join("no-manifest")).unwrap();
        fs::create_dir(folder.join("Not-An-Id")).unwrap();
        fs::write(folder.join("Not-An-Id").join("mod.json"), "{}").unwrap();
        let names: Vec<String> = mods.list().into_iter().map(|each| each.manifest.name).collect();
        assert_eq!(names, ["Alpha", "broken", "Zed"]);
    })
    .await;
}

/// serves a mod’s shown files only, never outside its folder
#[tokio::test]
async fn serves_the_shown_files_only() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("files");
        let made = mods.create("files test", ModKind::Window).unwrap();
        mods.create("files test", ModKind::Window).unwrap();
        let own = Path::new(&made.folder);
        fs::write(own.join(".env"), "KEY=1").unwrap();
        fs::create_dir(own.join("data")).unwrap();
        fs::write(own.join("data/sales.json"), "[]").unwrap();
        let outside = base.path("outside.txt");
        fs::write(&outside, "not the mod's").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, own.join("hosts")).unwrap();
        // without the right to make links Windows makes none, and `hosts` is then a missing file
        #[cfg(windows)]
        let _ = std::os::windows::fs::symlink_file(&outside, own.join("hosts"));
        assert!(mods.file(&made.id, "").is_some_and(|file| file.ends_with("index.html")));
        assert!(mods.file(&made.id, "data/sales.json").is_some());
        for refused in [".env", ".address", "../files-test-2/index.html", "hosts", "missing.js", "data", "/etc/hosts"] {
            assert_eq!(mods.file(&made.id, refused), None, "{refused}");
        }
        #[cfg(windows)]
        assert_eq!(mods.file(&made.id, "data\\..\\.env"), None, "a backslash separates too");
        assert_eq!(mods.file("../x", "index.html"), None);
    })
    .await;
}

fn changed_later(file: &Path) {
    let later = SystemTime::now() + Duration::from_secs(60);
    fs::File::options().write(true).open(file).unwrap().set_modified(later).unwrap();
}

/// has news when its data changes, until the user has it open
#[tokio::test]
async fn has_news_until_the_user_has_it_open() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("seen");
        let made = mods.create("seen test", ModKind::Window).unwrap();
        assert!(!mods.list()[0].unread, "no data yet");
        let data = Path::new(&made.folder).join("data");
        fs::create_dir(&data).unwrap();
        fs::write(data.join("today.json"), "{}").unwrap();
        assert!(mods.list()[0].unread);
        mods.mark_seen(&made.id).unwrap();
        assert!(!mods.list()[0].unread);
        changed_later(&data.join("today.json"));
        assert!(mods.list()[0].unread);
        // what was seen is kept across restarts
        mods.mark_seen(&made.id).unwrap();
        let again = base.prepared("seen");
        assert!(!again.list()[0].unread);
    })
    .await;
}

/// keeps what a page saves, out of sight: no news, no new version, read back after a restart
#[tokio::test]
async fn keeps_what_a_page_saves() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("store");
        let made = mods.create("store test", ModKind::Window).unwrap();
        let version = mods.list()[0].version;
        let items = json!([{ "text": "pain", "done": true }]);
        assert_eq!(mods.stored(&made.id, "items"), Value::Null);
        assert!(mods.store(&made.id, "items", items.clone()));
        assert_eq!(mods.stored(&made.id, "items"), items, "before it is written");
        mods.stop();
        assert_eq!(read(Path::new(&made.folder).join(".store/items.json")), items);
        assert!(!mods.list()[0].unread);
        assert_eq!(mods.list()[0].version, version);
        let again = base.prepared("store");
        assert_eq!(again.stored(&made.id, "items"), items);
        assert!(!again.store("gone", "items", json!(1)));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn writes_a_burst_of_saves_once_a_moment_later() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("burst");
        let made = mods.create("burst test", ModKind::Window).unwrap();
        let file = Path::new(&made.folder).join(".store/n.json");
        mods.store(&made.id, "n", json!(1.0));
        tokio::task::yield_now().await;
        advance(Duration::from_millis(399)).await;
        mods.store(&made.id, "n", json!(2.0));
        assert!(!file.exists());
        advance(Duration::from_millis(2)).await;
        tokio::task::yield_now().await;
        assert_eq!(fs::read_to_string(&file).unwrap(), "2", "a whole number without .0");
        // and the next save waits its turn again
        mods.store(&made.id, "n", json!(3));
        tokio::task::yield_now().await;
        advance(Duration::from_millis(401)).await;
        tokio::task::yield_now().await;
        assert_eq!(fs::read_to_string(&file).unwrap(), "3");
    })
    .await;
}

#[tokio::test]
async fn takes_no_more_than_a_hundred_names_nor_one_that_leaves_the_store() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("names");
        let made = mods.create("names test", ModKind::Window).unwrap();
        assert!(!mods.store(&made.id, "../mod", json!(1)));
        assert_eq!(mods.stored(&made.id, "../mod"), Value::Null);
        for n in 0..50 {
            assert!(mods.store(&made.id, &format!("written-{n}"), json!(n)));
        }
        mods.flush_store();
        for n in 0..50 {
            assert!(mods.store(&made.id, &format!("waiting-{n}"), json!(n)));
        }
        assert!(!mods.store(&made.id, "one-more", json!(1)));
        assert!(mods.store(&made.id, "written-0", json!("again")), "a name it has already");
        assert!(mods.store(&made.id, "waiting-0", json!("again")));
    })
    .await;
}

#[tokio::test]
async fn says_when_what_a_page_saved_cannot_be_written() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("unsaved");
        let made = mods.create("unsaved test", ModKind::Window).unwrap();
        fs::write(Path::new(&made.folder).join(".store"), "in the way").unwrap();
        assert!(mods.store(&made.id, "items", json!("kept")));
        mods.flush_store();
        assert!(base.logged.borrow().iter().any(|line| line.starts_with(&format!("cannot save the data of mod {}: ", made.id))), "{:?}", base.logged);
    })
    .await;
}

#[tokio::test]
async fn takes_what_a_page_just_saved_to_the_trash_with_the_mod() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("last");
        let made = mods.create("last test", ModKind::Window).unwrap();
        mods.store(&made.id, "items", json!("just typed"));
        mods.remove(&made.id).await.unwrap();
        assert_eq!(read(base.path("Trash").join(&made.id).join(".store/items.json")), json!("just typed"));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn finishes_a_removal_nobody_waits_for_any_more() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("cut");
        let made = mods.create("cut test", ModKind::Window).unwrap();
        mods.configure(&made.id, &settings("Cut", &[("TOKEN", "abc")])).unwrap();
        base.slow.set(Duration::from_secs(5));
        assert!(timeout(Duration::from_secs(1), mods.remove(&made.id)).await.is_err());
        advance(Duration::from_secs(5)).await;
        tokio::task::yield_now().await;
        assert!(!Path::new(&made.folder).exists());
        assert_eq!(serde_json::to_value(mods.in_trash()).unwrap(), json!({ (made.id.clone()): "Cut" }));
        assert_eq!(env(&base.prepared("cut"), &made.id), json!({ "TOKEN": "abc" }));
    })
    .await;
}

#[tokio::test]
async fn keeps_a_mod_the_trash_refuses_and_what_it_holds() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("refused");
        let made = mods.create("refused test", ModKind::Window).unwrap();
        mods.configure(&made.id, &settings("Stays", &[("TOKEN", "abc")])).unwrap();
        base.refusals.borrow_mut().push_back(io::ErrorKind::PermissionDenied);
        assert_eq!(mods.remove(&made.id).await.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(mods.list().len(), 1);
        assert!(mods.in_trash().is_empty());
        assert_eq!(env(&mods, &made.id), json!({ "TOKEN": "abc" }));
    })
    .await;
}

/// Where the system only deletes (no Trash) or does not say where (the Recycle Bin).
#[tokio::test]
async fn forgets_the_variables_at_once_when_the_mod_is_deleted() {
    local(async {
        let base = Base::new();
        let keys = Rc::new(KeyFile::new(&base.path("keys.json"), |_| {}));
        let mods = Mods::new(ModsOptions {
            folder: base.path("mods"),
            kit_dir: base.path("kit"),
            seen_file: base.path("seen.json"),
            keys: keys.clone(),
            trash_file: base.path("trashed.json"),
            trash: Box::new(|folder| Box::pin(async move { fs::remove_dir_all(folder).map(|()| None) })),
            files_file: base.path("files.json"),
            home: base.path("home").to_string_lossy().into_owned(),
            secret: Secret::from("secret".to_owned()),
            port: 4850,
            on_change: Box::new(|_| {}),
            log: Box::new(|_| {}),
            catalog_dir: None,
            uses: Box::new(|_| None),
        });
        mods.prepare().unwrap();
        let made = mods.create("deleted test", ModKind::Window).unwrap();
        mods.configure(&made.id, &settings("Gone", &[("TOKEN", "abc")])).unwrap();
        mods.remove(&made.id).await.unwrap();
        assert!(keys.all().is_empty());
        assert!(mods.in_trash().is_empty() && mods.list().is_empty());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn looks_at_the_trash_every_minute_until_stopped() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("minute");
        let made = mods.create("minute test", ModKind::Window).unwrap();
        mods.configure(&made.id, &settings("Minute", &[("TOKEN", "abc")])).unwrap();
        mods.remove(&made.id).await.unwrap();
        tokio::task::yield_now().await;
        base.empty_the_trash();
        advance(Duration::from_secs(61)).await;
        tokio::task::yield_now().await;
        assert!(mods.in_trash().is_empty());
        assert_eq!(env(&mods, &made.id), json!({}));
    })
    .await;
}

/// A Trash the server may not look into (macOS privacy rules) is not an empty one.
#[cfg(unix)]
#[tokio::test]
async fn keeps_the_variables_when_the_trash_cannot_be_looked_at() {
    use std::os::unix::fs::PermissionsExt;
    local(async {
        let base = Base::new();
        let mods = base.prepared("hidden");
        let made = mods.create("hidden test", ModKind::Window).unwrap();
        mods.configure(&made.id, &settings("Hidden", &[("TOKEN", "abc")])).unwrap();
        mods.remove(&made.id).await.unwrap();
        fs::set_permissions(base.path("Trash"), fs::Permissions::from_mode(0o000)).unwrap();
        mods.check_trash();
        fs::set_permissions(base.path("Trash"), fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(env(&mods, &made.id), json!({ "TOKEN": "abc" }));
        assert!(!mods.in_trash().is_empty());
    })
    .await;
}

async fn until(mut what: impl FnMut() -> bool) {
    timeout(Duration::from_secs(60), async {
        while !what() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("it happens");
}

#[tokio::test]
async fn tells_the_pages_when_a_session_writes_in_a_mod() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("watched");
        let made = mods.create("watched test", ModKind::Window).unwrap();
        let told = || base.changes.borrow().last().is_some_and(|list| list[0].manifest.name == "Written by its agent");
        // a Mac where much is written tells of a write late or never: written again while it waits
        let mut waits = 0;
        until(|| {
            if waits % 100 == 0 {
                fs::write(Path::new(&made.folder).join("mod.json"), r#"{"name":"Written by its agent"}"#).unwrap();
            }
            waits += 1;
            told()
        })
        .await;
        // stopped, it says no more
        mods.stop();
        let told = base.changes.borrow().len();
        fs::write(Path::new(&made.folder).join("mod.json"), r#"{"name":"After the stop"}"#).unwrap();
        tokio::time::sleep(SETTLE * 3).await;
        assert_eq!(base.changes.borrow().len(), told);
    })
    .await;
}

/// Linux tells of each file opened: the list would read the mods again after each reading of them, without end.
#[test]
fn reading_a_mod_is_no_change_to_it() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("mod.json");
    fs::write(&file, "{}").unwrap();
    let (told, heard) = std::sync::mpsc::channel();
    let _watcher = watcher(folder.path(), move |event| drop(told.send(event))).unwrap();
    // a Mac may tell what happened just before it started to watch
    while heard.recv_timeout(Duration::from_millis(500)).is_ok() {}
    fs::read(&file).unwrap();
    fs::read_dir(folder.path()).unwrap().count();
    // or tell it later still: what made the folder and its file is no reading
    let late = |event: &notify::Result<notify::Event>| event.as_ref().is_ok_and(|event| event.kind.is_create() || event.kind.is_modify());
    let after: Vec<_> = std::iter::from_fn(|| heard.recv_timeout(Duration::from_millis(500)).ok()).filter(|event| !late(event)).collect();
    assert!(after.is_empty(), "{after:?}");
}

fn info(mods: &Mods, id: &str) -> ModInfo {
    mods.list().into_iter().find(|each| each.id == id).unwrap()
}

/// installs a mod of the catalogue once, in the language asked, and updates its page without touching what the user set or saved
#[tokio::test]
async fn installs_a_mod_of_the_catalogue_and_updates_its_page_alone() {
    local(async {
        let base = Base::new();
        base.ship("kanban", 1, "<!doctype html>one");
        fs::create_dir(base.path("catalog/broken")).unwrap();
        fs::write(base.path("catalog/broken/mod.json"), "{").unwrap();
        let mods = base.prepared("catalog");
        assert_eq!(mods.catalog().into_iter().map(|entry| entry.id).collect::<Vec<_>>(), ["kanban"], "one that does not read is left out");
        assert_eq!(mods.install("nope", "en", None).unwrap(), None);
        assert_eq!(mods.install("../kanban", "en", None).unwrap(), None);
        let made = mods.install("kanban", "en", None).unwrap().unwrap();
        let manifest = &made.manifest;
        assert_eq!((made.id.as_str(), manifest.name.as_str(), manifest.description.as_str(), manifest.draft, manifest.refresh.0), ("kanban", "Tasks", "By state", false, 300.0));
        assert_eq!(serde_json::to_value(&manifest.catalog).unwrap(), json!({ "id": "kanban", "version": 1 }));
        let own = Path::new(&made.folder);
        assert_eq!(fs::read_to_string(own.join("index.html")).unwrap(), "<!doctype html>one");
        assert_eq!(fs::read_to_string(own.join("icons/a.svg")).unwrap(), "<svg/>");
        assert!(!own.join("preview.fr.webp").exists(), "the picture the Mods page shows stays in the catalogue");
        assert_eq!(fs::read_to_string(own.join(".address")).unwrap().trim(), made.url.expose());
        assert_eq!(mods.install("kanban", "fr", None).unwrap().unwrap().id, made.id, "already installed: the same one");
        assert_eq!(base.changes.borrow().last().unwrap().len(), 1);

        let second = mods.install("kanban", "en", Some("Nova")).unwrap().unwrap();
        let third = mods.install("kanban", "en", Some("")).unwrap().unwrap();
        assert_eq!(
            [(second.id.as_str(), second.manifest.name.as_str()), (third.id.as_str(), third.manifest.name.as_str())],
            [("kanban-2", "Tasks Nova"), ("kanban-3", "Tasks 3")],
            "one more, for another account"
        );
        fs::remove_dir_all(&second.folder).unwrap();
        fs::remove_dir_all(&third.folder).unwrap();
        assert!(!mods.update(&made.id, "en").unwrap(), "nothing newer");

        let mut chosen = settings("Mon tableau", &[]);
        chosen.icon = ModIcon::Star;
        mods.configure(&made.id, &chosen).unwrap();
        mods.store(&made.id, "tasks", json!([1]));
        mods.flush_store();
        base.ship("kanban", 2, "<!doctype html>two");
        assert!(mods.update(&made.id, "en").unwrap());
        let updated = info(&mods, &made.id);
        assert_eq!((updated.manifest.name.as_str(), updated.manifest.icon.as_str()), ("Mon tableau", "star"));
        assert_eq!(updated.manifest.catalog.unwrap().version.0, 2.0);
        assert_eq!(fs::read_to_string(own.join("index.html")).unwrap(), "<!doctype html>two");
        assert_eq!(mods.stored(&made.id, "tasks"), json!([1]));

        let own = mods.create("Mes ventes", ModKind::Window).unwrap();
        assert!(!mods.update(&own.id, "en").unwrap(), "not from the catalogue");
        fs::create_dir_all(base.path("taken/mods/kanban")).unwrap();
        assert_eq!(base.prepared("taken").install("kanban", "fr", None).unwrap().unwrap().id, "kanban-2", "a folder of that name is left alone");
    })
    .await;
}

#[tokio::test]
async fn updates_by_itself_a_mod_left_as_installed_never_one_whose_page_was_edited() {
    local(async {
        let base = Base::new();
        base.ship("kanban", 1, "<!doctype html>one");
        let mods = base.prepared("untouched");
        let kept = mods.install("kanban", "en", None).unwrap().unwrap();
        let edited = mods.install("kanban", "en", Some("Mine")).unwrap().unwrap();
        mods.configure(&kept.id, &settings("Mon tableau", &[])).unwrap();
        fs::write(Path::new(&edited.folder).join("index.html"), "my own page").unwrap();
        base.ship("kanban", 2, "<!doctype html>two");
        mods.update_untouched("en");
        assert_eq!(fs::read_to_string(Path::new(&kept.folder).join("index.html")).unwrap(), "<!doctype html>two");
        assert_eq!(fs::read_to_string(Path::new(&edited.folder).join("index.html")).unwrap(), "my own page");
        let version = |id: &str| info(&mods, id).manifest.catalog.unwrap().version.0;
        assert_eq!((version(&kept.id), version(&edited.id), info(&mods, &kept.id).manifest.name.as_str()), (2.0, 1.0, "Mon tableau"));
    })
    .await;
}

/// the print of a page is the one the old server wrote: a copy it installed is known as untouched
#[test]
fn prints_a_page_as_the_old_server_did() {
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(folder.path().join(name), text).unwrap();
    fs::create_dir(folder.path().join("icons")).unwrap();
    fs::create_dir(folder.path().join("data")).unwrap();
    write("index.html", "page");
    write("icons/a.svg", "<svg/>");
    let print = page::page_print(folder.path()).unwrap();
    // pagePrint of server/mods.ts over the same two files
    assert_eq!(print, "6a4741ae2b534a19");
    for (name, text) in [("mod.json", "{}"), ("logo.png", "x"), ("preview.fr.webp", "x"), (".address", "x"), ("data/a.json", "1")] {
        write(name, text);
    }
    assert_eq!(page::page_print(folder.path()).unwrap(), print, "what the user and the mod itself write does not count");
}

#[tokio::test]
async fn wears_the_logo_chosen_in_its_settings() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("logos");
        let made = mods.create("logo test", ModKind::Window).unwrap();
        let manifest = Path::new(&made.folder).join("mod.json");
        let picture = "data:image/png;base64,YSBwbmc=";
        let configure = |logo: Option<Option<String>>| {
            let mut given = settings("Logo", &[]);
            given.logo = logo;
            mods.configure(&made.id, &given).unwrap();
        };
        let written = || read(manifest.clone()).get("logo").cloned();
        let shown = || info(&mods, &made.id).manifest.logo;
        configure(Some(Some("github".to_owned())));
        assert_eq!((written(), shown().as_deref()), (Some(json!("github")), Some("github")));
        configure(Some(Some(picture.to_owned())));
        assert_eq!((written(), shown().as_deref()), (Some(json!("logo.png")), Some(picture)));
        configure(None);
        assert_eq!((written(), shown().as_deref()), (Some(json!("logo.png")), Some(picture)), "left out: unchanged");
        fs::create_dir(Path::new(&made.folder).join("icons")).unwrap();
        fs::write(Path::new(&made.folder).join("icons/own.png"), "own").unwrap();
        fs::write(&manifest, r#"{"name":"Logo","logo":"icons/own.png"}"#).unwrap();
        configure(Some(shown()));
        assert_eq!(written(), Some(json!("icons/own.png")), "the picture it had: its file stays");
        configure(Some(None));
        assert_eq!((written(), shown()), (None, None));
    })
    .await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_logo_out_of_the_mods_folder_is_not_read() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("outside");
        let made = mods.create("outside", ModKind::Window).unwrap();
        fs::write(base.path("secret.png"), "secret").unwrap();
        std::os::unix::fs::symlink(base.path("secret.png"), Path::new(&made.folder).join("logo.png")).unwrap();
        fs::write(Path::new(&made.folder).join("mod.json"), r#"{"logo":"logo.png"}"#).unwrap();
        assert_eq!(info(&mods, &made.id).manifest.logo, None);
    })
    .await;
}

#[tokio::test]
async fn a_banner_is_one_from_the_start() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("banner");
        let banner = mods.create("un phare", ModKind::Banner).unwrap().manifest;
        assert!(banner.banner && banner.draft);
        assert!(!mods.create("mes ventes", ModKind::Window).unwrap().manifest.banner);
    })
    .await;
}

#[tokio::test]
async fn tells_what_a_mod_being_made_was_asked_and_how_long_it_took() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("making");
        let made = mods.create("Mes ventes du jour", ModKind::Window).unwrap();
        let making = made.making.clone().unwrap();
        assert_eq!((making.request.as_str(), making.written), ("Mes ventes du jour", false));
        assert!(made.added_at.0 > 0.0 && !made.opened);
        fs::write(Path::new(&made.folder).join("index.html"), "<p>12</p>").unwrap();
        assert!(info(&mods, &made.id).making.unwrap().written, "its page is no longer the starter");
        let manifest = Path::new(&made.folder).join("mod.json");
        fs::write(&manifest, r#"{"name":"Ventes"}"#).unwrap();
        let ready = info(&mods, &made.id);
        assert_eq!(ready.making, None);
        let took = ready.made_in.unwrap();
        changed_later(&manifest);
        assert_eq!(info(&mods, &made.id).made_in, Some(took), "its settings do not change how long it took");
        mods.mark_seen(&made.id).unwrap();
        assert!(info(&mods, &made.id).opened, "no longer new once opened, even without data");
    })
    .await;
}

#[cfg(unix)]
#[tokio::test]
async fn leaves_no_empty_folder_when_a_mod_cannot_be_copied() {
    use std::os::unix::fs::PermissionsExt;
    local(async {
        let base = Base::new();
        base.ship("unreadable", 1, "page");
        fs::set_permissions(base.path("catalog/unreadable/index.html"), fs::Permissions::from_mode(0o000)).unwrap();
        let mods = base.prepared("half");
        assert!(mods.install("unreadable", "fr", None).is_err());
        assert!(!base.path("half/mods/unreadable").exists());
    })
    .await;
}

#[tokio::test]
async fn connects_a_mod_with_the_keys_it_asks_for_and_forgets_them() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("connected");
        let make = |id: &str, manifest: Value| {
            fs::create_dir(base.path("connected/mods").join(id)).unwrap();
            fs::write(base.path("connected/mods").join(id).join("mod.json"), manifest.to_string()).unwrap();
        };
        make("tickets", json!({ "connection": "jira", "env": [{ "name": "SITE", "plain": true }, { "name": "TOKEN" }] }));
        make("plain", json!({}));
        let connected = |id: &str| info(&mods, id).connected;
        assert_eq!([connected("tickets"), connected("plain")], [false, false]);
        let given = |env: &[(&str, &str)]| settings("", env).env;
        mods.connect("tickets", &given(&[("SITE", "acme"), ("OTHER", "x"), ("TOKEN", "")])).unwrap();
        assert!(!connected("tickets"), "one key is missing");
        assert_eq!(env(&mods, "tickets"), json!({ "SITE": "acme" }), "only what it asks for");
        mods.connect("tickets", &given(&[("TOKEN", "abc")])).unwrap();
        assert!(connected("tickets"));
        for change in [&(|| mods.connect("tickets", &given(&[("TOKEN", "def")]))) as &dyn Fn() -> std::io::Result<()>, &|| mods.disconnect("tickets"), &|| {
            mods.connect("tickets", &given(&[("SITE", "acme"), ("TOKEN", "abc")]))
        }] {
            mods.store("tickets", "last-data", json!({ "value": 1 }));
            mods.store("tickets", "view", json!("list"));
            change().unwrap();
            assert!(mods.stored("tickets", "last-data").is_null(), "another account may come next");
            assert_eq!(mods.stored("tickets", "view"), json!("list"));
        }
        mods.connect("plain", &[]).unwrap();
        assert!(!connected("plain"), "nothing to connect without a service");
        mods.disconnect("tickets").unwrap();
        assert!(!connected("tickets"));
        assert_eq!(env(&mods, "tickets"), json!({}));
    })
    .await;
}

#[tokio::test]
async fn names_what_a_page_saved_written_or_waiting() {
    local(async {
        let base = Base::new();
        let mods = base.prepared("names");
        let made = mods.create("names", ModKind::Window).unwrap();
        assert_eq!(mods.stored_names(&made.id), Vec::<String>::new());
        mods.store(&made.id, "b", json!(1));
        mods.flush_store();
        mods.store(&made.id, "a", json!(2));
        mods.store(&made.id, "b", json!(3));
        assert_eq!(mods.stored_names(&made.id), ["a", "b"]);
    })
    .await;
}

#[cfg(unix)]
#[tokio::test]
async fn an_update_writes_through_no_link_left_in_the_mod() {
    local(async {
        let base = Base::new();
        base.ship("kanban", 1, "one");
        let mods = base.prepared("links");
        let made = mods.install("kanban", "en", None).unwrap().unwrap();
        let own = Path::new(&made.folder);
        fs::write(base.path("kept.txt"), "mine").unwrap();
        fs::create_dir(base.path("elsewhere")).unwrap();
        fs::remove_file(own.join("index.html")).unwrap();
        std::os::unix::fs::symlink(base.path("kept.txt"), own.join("index.html")).unwrap();
        fs::remove_dir_all(own.join("icons")).unwrap();
        std::os::unix::fs::symlink(base.path("elsewhere"), own.join("icons")).unwrap();
        base.ship("kanban", 2, "two");
        assert!(mods.update(&made.id, "en").unwrap());
        assert_eq!(fs::read_to_string(base.path("kept.txt")).unwrap(), "mine");
        assert!(!base.path("elsewhere/a.svg").exists());
        assert_eq!(fs::read_to_string(own.join("index.html")).unwrap(), "two");
    })
    .await;
}

// ── the files outside its folder a mod's page reads and saves ──

const LIMITS: &str = "~/team/limits.json";

/// The data folder `data` with the mod `form`, which asks for these files, and a home with ~/team/limits.json.
struct Form {
    base: Base,
    mods: Rc<Mods>,
}

impl Form {
    fn new(files: &[(&str, &str)]) -> Self {
        let base = Base::new();
        fs::create_dir_all(base.path("home/team")).unwrap();
        fs::write(base.path("home/team/limits.json"), "old").unwrap();
        let mods = base.prepared("data");
        fs::create_dir_all(base.path("data/mods/form")).unwrap();
        let form = Self { base, mods };
        form.asks(files);
        form
    }

    fn asks(&self, files: &[(&str, &str)]) {
        let files: Vec<_> = files.iter().map(|(name, path)| json!({ "name": name, "path": path })).collect();
        fs::write(self.base.path("data/mods/form/mod.json"), json!({ "name": "Form", "files": files }).to_string()).unwrap();
    }

    fn home(&self, relative: &str) -> PathBuf {
        self.base.path("home").join(relative)
    }

    fn content(&self, relative: &str) -> String {
        fs::read_to_string(self.home(relative)).unwrap()
    }

    /// Where `name` leads and what may be done with it, as the pages are told.
    fn state(&self, name: &str) -> (String, String) {
        let states = info(&self.mods, "form").file_states;
        let found = states.into_iter().find(|each| each.name == name).unwrap();
        (found.real, found.state.as_str().to_owned())
    }

    fn answer(&self, name: &str, allow: bool) -> Result<(), String> {
        self.mods.allow_files("form", &[ModFileAsked { name: name.to_owned(), real: self.state(name).0 }], allow)
    }

    fn call(&self, operation: &str, args: serde_json::Value) -> serde_json::Value {
        let args: Json = serde_json::from_value(args).unwrap();
        serde_json::to_value(self.mods.file_call("form", operation, &args)).unwrap()
    }

    fn read(&self, name: &str) -> serde_json::Value {
        self.call("file-read", json!({ "name": name }))
    }

    fn write(&self, name: &str, text: &str, version: &str) -> serde_json::Value {
        self.call("file-write", json!({ "name": name, "text": text, "version": version }))
    }

    /// The version a page would save from, were it allowed: that of the content as it is.
    fn version(&self, relative: &str) -> String {
        version_of(&self.content(relative))
    }

    /// Both calls answer that nothing is allowed, and the file is as it was.
    fn refused(&self, name: &str) {
        let before = self.content("team/limits.json");
        for answer in [self.read(name), self.write(name, "new", &self.version("team/limits.json"))] {
            assert_eq!((&answer["ok"], &answer["reason"], answer.get("value")), (&json!(false), &json!("disconnected"), None), "{answer}");
        }
        assert_eq!(self.content("team/limits.json"), before);
    }
}

/// As the app spells where a name leads: on Windows, `canonicalize` adds a `\\?\` prefix.
fn real(path: &Path) -> String {
    real_path(path).unwrap().to_string_lossy().into_owned()
}

#[tokio::test]
async fn opens_no_file_before_the_user_allowed_it_then_reads_and_saves_it() {
    local(async {
        let form = Form::new(&[("limits", LIMITS)]);
        assert_eq!(form.state("limits"), (real(&form.home("team/limits.json")), "ask".to_owned()));
        form.refused("limits");

        form.answer("limits", true).unwrap();
        assert_eq!(form.state("limits").1, "allowed");
        assert_eq!(form.base.changes.borrow().last().unwrap()[0].file_states[0].state.as_str(), "allowed", "the pages are told");
        let read = form.read("limits");
        assert_eq!(read, json!({ "ok": true, "value": { "text": "old", "version": form.version("team/limits.json") } }));
        let saved = form.write("limits", "new", read["value"]["version"].as_str().unwrap());
        assert_eq!(saved, json!({ "ok": true, "value": { "saved": true, "version": version_of("new") } }));
        assert_eq!(form.content("team/limits.json"), "new");

        // and after a restart
        form.mods.stop();
        let mods = form.base.prepared("data");
        assert_eq!(info(&mods, "form").file_states[0].state.as_str(), "allowed");
    })
    .await;
}

#[tokio::test]
async fn opens_nothing_once_the_user_said_no_or_took_the_yes_back() {
    local(async {
        let form = Form::new(&[("limits", LIMITS)]);
        form.answer("limits", false).unwrap();
        assert_eq!(form.state("limits").1, "denied");
        form.refused("limits");
        form.answer("limits", true).unwrap();
        form.answer("limits", false).unwrap();
        form.refused("limits");
    })
    .await;
}

#[tokio::test]
async fn asks_again_when_the_name_leads_elsewhere() {
    local(async {
        let form = Form::new(&[("limits", LIMITS)]);
        fs::write(form.home("team/other.json"), "other").unwrap();
        form.answer("limits", true).unwrap();
        // mod.json now names another file
        form.asks(&[("limits", "~/team/other.json")]);
        assert_eq!(form.state("limits"), (real(&form.home("team/other.json")), "ask".to_owned()));
        form.refused("limits");
        assert_eq!(form.content("team/other.json"), "other");
        form.asks(&[("limits", LIMITS)]);
        assert_eq!(form.state("limits").1, "allowed", "the yes is for the file");
    })
    .await;
}

#[cfg(unix)]
#[tokio::test]
async fn asks_again_and_tells_the_pages_when_a_link_is_moved() {
    local(async {
        let form = Form::new(&[("limits", "~/link.json")]);
        fs::write(form.home("team/other.json"), "other").unwrap();
        std::os::unix::fs::symlink(form.home("team/limits.json"), form.home("link.json")).unwrap();
        assert_eq!(form.state("limits").0, real(&form.home("team/limits.json")), "where the link leads is what is shown");
        form.answer("limits", true).unwrap();
        assert_eq!(form.read("limits")["value"]["text"], "old");

        fs::remove_file(form.home("link.json")).unwrap();
        std::os::unix::fs::symlink(form.home("team/other.json"), form.home("link.json")).unwrap();
        let told = form.base.changes.borrow().len();
        form.refused("limits");
        assert_eq!(form.content("team/other.json"), "other");
        assert_eq!(form.base.changes.borrow().len(), told + 1, "the pages ask again");
        assert_eq!(form.state("limits"), (real(&form.home("team/other.json")), "ask".to_owned()));
    })
    .await;
}

#[tokio::test]
async fn refuses_an_answer_about_a_file_the_user_was_not_shown() {
    local(async {
        let form = Form::new(&[("limits", LIMITS)]);
        let shown = ModFileAsked { name: "limits".to_owned(), real: form.state("limits").0 };
        let wrong = ModFileAsked { name: "limits".to_owned(), real: form.home("team/other.json").to_string_lossy().into_owned() };
        let unknown = ModFileAsked { name: "other".to_owned(), real: shown.real.clone() };
        for asked in [vec![wrong.clone()], vec![unknown], vec![shown.clone(), wrong]] {
            assert_eq!(form.mods.allow_files("form", &asked, true), Err(st().mods.files_changed.to_owned()), "{asked:?}");
        }
        assert_eq!(form.mods.allow_files("gone", std::slice::from_ref(&shown), true), Err(st().mods.files_changed.to_owned()));
        assert_eq!(form.state("limits").1, "ask", "nothing is kept of a refused answer");
        // moved since it was shown
        form.asks(&[("limits", "~/team/other.json")]);
        assert!(form.mods.allow_files("form", &[shown], true).is_err());
    })
    .await;
}

#[tokio::test]
async fn never_opens_snowkites_folder_keys_start_files_or_programs() {
    local(async {
        let form = Form::new(&[]);
        let data = form.base.path("data");
        fs::write(data.join("settings.json"), "kept").unwrap();
        fs::write(data.join("mods/form/index.html"), "kept").unwrap();
        let mut paths: Vec<PathBuf> = ["settings.json", "mods-files.json", "mods/form/mod.json", "mods/form/index.html", "mods/other/mod.json"].map(|name| data.join(name)).into();
        paths.extend(
            [
                ".ssh/config",
                ".SSH/config",
                ".gnupg/gpg.conf",
                ".aws/credentials",
                "team/.git/config",
                "team/.git",
                ".claude/settings.json",
                ".codex/config.toml",
                "Library/LaunchAgents/a.plist",
                "Library/launchdaemons/a.plist",
                "team/.env",
                "team/.ENV",
                "team/.env.local",
                ".claude.json",
                "team/.mcp.json",
                "team/snowkite.json",
                ".gitconfig",
                ".zshrc",
                ".zshenv",
                ".zprofile",
                ".zlogin",
                ".zlogout",
                ".bashrc",
                ".bash_profile",
                ".bash_login",
                ".bash_logout",
                ".profile",
                ".z\u{17f}hrc",
                // what git, systemd, the desktop and the shells of Linux run by themselves
                ".config/git/config",
                ".config/systemd/user/a.service",
                ".config/autostart/a.desktop",
                ".config/fish/config.fish",
                ".config/environment.d/a.conf",
                ".config/powershell/profile.ps1",
                ".local/share/systemd/user/a.service",
                // Windows drops a last dot: ".bashrc." would make ".bashrc"
                "team/limits.json.",
                "team",
                "team/trailing ",
                "team/\u{202e}nosj.json",
                // the keys the app keeps outside its folder
                "Library/Application Support/open-space/keys-vault.json",
            ]
            .map(|name| form.home(name)),
        );
        for path in &paths {
            // some are there, some would be made by the first save
            let _ = path.parent().filter(|parent| !parent.ends_with("nowhere")).map(fs::create_dir_all);
            never_opened(&form, path);
            if fs::metadata(path).is_err() && path.parent().is_some_and(Path::is_dir) && fs::write(path, "kept").is_ok() {
                never_opened(&form, path);
            }
        }
    })
    .await;
}

/// The mod asks for this path: it is shown as closed, no answer opens it, and no call reads, writes nor makes it.
fn never_opened(form: &Form, path: &Path) {
    // asking may itself write it: the mod.json of this mod is one of the paths
    form.asks(&[("it", path.to_str().unwrap())]);
    let before = fs::read(path).ok();
    let states = info(&form.mods, "form").file_states;
    if states.is_empty() {
        // not even read from mod.json
        assert!(path.to_string_lossy().chars().any(is_unshown), "{path:?}");
        return;
    }
    assert_eq!(states[0].state.as_str(), "closed", "{path:?}");
    assert!(form.answer("it", true).is_err(), "{path:?}");
    // as if a yes had been kept for it: still closed
    fs::write(form.base.path("data/files.json"), json!({ "form": { states[0].real.clone(): true } }).to_string()).unwrap();
    for answer in [form.read("it"), form.write("it", "new", ""), form.write("it", "new", &version_of("kept"))] {
        assert_eq!(answer["ok"], false, "{path:?}: {answer}");
    }
    assert_eq!(fs::read(path).ok(), before, "{path:?}");
}

#[cfg(unix)]
#[tokio::test]
async fn never_opens_an_executable_a_second_name_of_a_file_or_a_link_to_what_is_closed() {
    local(async {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let form = Form::new(&[]);
        fs::create_dir(form.home(".ssh")).unwrap();
        fs::write(form.home(".ssh/config"), "kept").unwrap();
        fs::write(form.home("team/run"), "kept").unwrap();
        fs::set_permissions(form.home("team/run"), fs::Permissions::from_mode(0o700)).unwrap();
        // the closed file under an innocent name
        fs::hard_link(form.home(".ssh/config"), form.home("team/hard.json")).unwrap();
        symlink(form.home(".ssh/config"), form.home("team/soft.json")).unwrap();
        symlink(form.home(".ssh"), form.home("team/folder")).unwrap();
        symlink(form.home("team/nothing"), form.home("team/dangling.json")).unwrap();
        symlink(form.base.path("data"), form.home("team/data")).unwrap();
        for name in ["team/run", "team/hard.json", "team/soft.json", "team/folder/new.json", "team/dangling.json", "team/data/settings.json"] {
            never_opened(&form, &form.home(name));
        }
        assert_eq!(form.content(".ssh/config"), "kept");
    })
    .await;
}

/// A Mac reads its data volume under a second path, which neither a link nor `canonicalize` turns into the first.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn never_opens_snowkites_folder_under_the_other_path_a_mac_gives_it() {
    local(async {
        let form = Form::new(&[]);
        let data = format!("/System/Volumes/Data{}", real(&form.base.path("data")));
        fs::write(form.base.path("data/settings.json"), "kept").unwrap();
        assert_eq!(fs::read_to_string(format!("{data}/settings.json")).unwrap(), "kept", "the same file");
        for name in ["settings.json", "mods-files.json", "mods-env.json", "mods/form/mod.json", "not-there-yet.json"] {
            never_opened(&form, Path::new(&format!("{data}/{name}")));
        }
    })
    .await;
}

/// Dotfiles are often links to a folder of their own: what is closed stays so under both of its paths.
#[cfg(unix)]
#[tokio::test]
async fn never_opens_what_a_closed_file_links_to_under_either_path() {
    local(async {
        use std::os::unix::fs::symlink;
        let form = Form::new(&[]);
        fs::create_dir_all(form.home("dotfiles/ssh")).unwrap();
        fs::create_dir_all(form.home("dotfiles/git")).unwrap();
        fs::create_dir_all(form.home(".config")).unwrap();
        symlink(form.home("dotfiles/git"), form.home(".config/git")).unwrap();
        for name in ["dotfiles/zshrc", "dotfiles/env", "dotfiles/ssh/config", "dotfiles/settings.json", "dotfiles/git/config"] {
            fs::write(form.home(name), "kept").unwrap();
        }
        symlink(form.home("dotfiles/zshrc"), form.home(".zshrc")).unwrap();
        symlink(form.home("dotfiles/ssh"), form.home(".ssh")).unwrap();
        symlink(form.home("dotfiles/env"), form.home("team/.env")).unwrap();
        symlink(form.home("dotfiles/settings.json"), form.base.path("data/settings.json")).unwrap();
        for name in [".zshrc", "dotfiles/zshrc", ".ssh/config", "dotfiles/ssh/config", "dotfiles/ssh/new", "team/.env", "dotfiles/settings.json", "dotfiles/git/config"] {
            never_opened(&form, &form.home(name));
        }
    })
    .await;
}

#[tokio::test]
async fn takes_a_name_of_its_mod_json_never_a_path() {
    local(async {
        let form = Form::new(&[("limits", LIMITS)]);
        form.answer("limits", true).unwrap();
        let version = form.version("team/limits.json");
        for name in ["other", LIMITS, "../limits", ""] {
            form.refused(name);
        }
        form.refused(&form.state("limits").0);
        for args in [json!({}), json!({ "name": 1 }), json!({ "path": LIMITS })] {
            assert_eq!(form.call("file-read", args)["ok"], false);
        }
        for args in [json!({ "name": "limits", "version": version }), json!({ "name": "limits", "text": 1, "version": version }), json!({ "name": "limits", "text": "new" })] {
            let answer = form.call("file-write", args);
            assert_eq!((&answer["reason"], &answer["message"]), (&json!("failed"), &json!(st().mods.file_bad_call)), "{answer}");
        }
        assert_eq!(form.content("team/limits.json"), "old");
    })
    .await;
}

#[tokio::test]
async fn does_not_write_over_a_file_changed_since_it_was_read() {
    local(async {
        let form = Form::new(&[("limits", LIMITS)]);
        form.answer("limits", true).unwrap();
        let version = form.read("limits")["value"]["version"].as_str().unwrap().to_owned();
        fs::write(form.home("team/limits.json"), "by hand").unwrap();
        for version in [version.as_str(), ""] {
            let answer = form.write("limits", "new", version);
            assert_eq!(answer, json!({ "ok": true, "value": { "saved": false, "text": "by hand", "version": version_of("by hand") } }));
        }
        assert_eq!(form.content("team/limits.json"), "by hand");
    })
    .await;
}

#[tokio::test]
async fn makes_a_file_not_there_yet_in_a_folder_that_is() {
    local(async {
        let form = Form::new(&[("new", "~/team/new.json"), ("lost", "~/nowhere/new.json")]);
        assert_eq!(form.state("new"), (Path::new(&real(&form.home("team"))).join("new.json").to_string_lossy().into_owned(), "ask".to_owned()));
        form.answer("new", true).unwrap();
        assert_eq!(form.read("new"), json!({ "ok": true, "value": { "text": null, "version": "" } }));
        assert_eq!(form.write("new", "made", "")["value"], json!({ "saved": true, "version": version_of("made") }));
        assert_eq!(form.content("team/new.json"), "made");
        assert_eq!(form.state("new").1, "allowed", "the file made is the one allowed");
        assert_eq!(form.state("lost"), (format!("{}/nowhere/new.json", form.base.path("home").display()), "missing".to_owned()));
        assert!(form.answer("lost", true).is_err());
        let answer = form.read("lost");
        assert_eq!((&answer["reason"], &answer["message"]), (&json!("failed"), &json!(st().mods.file_folder_missing)), "{answer}");
        assert!(!form.home("nowhere").exists());
        // asked once the folder is there
        fs::create_dir(form.home("nowhere")).unwrap();
        assert_eq!(form.state("lost").1, "ask");
        // what is never opened stays said so, folder or not
        form.asks(&[("keys", "~/.ssh/nowhere/config")]);
        assert_eq!(form.state("keys").1, "closed");
    })
    .await;
}

#[tokio::test]
async fn neither_shows_nor_replaces_what_is_too_large_or_no_text() {
    local(async {
        let form = Form::new(&[("limits", LIMITS)]);
        form.answer("limits", true).unwrap();
        let large = "x".repeat(100 * 1024 + 1);
        for content in [large.as_bytes(), b"a\0b", b"caf\xe9"] {
            fs::write(form.home("team/limits.json"), content).unwrap();
            for answer in [form.read("limits"), form.write("limits", "new", ""), form.write("limits", "new", &version_of(&String::from_utf8_lossy(content)))] {
                assert_eq!((&answer["ok"], &answer["reason"], &answer["message"]), (&json!(false), &json!("failed"), &json!(st().mods.file_not_text)));
            }
            assert_eq!(fs::read(form.home("team/limits.json")).unwrap(), content);
        }
        // nor does a save make such a file
        fs::write(form.home("team/limits.json"), "old").unwrap();
        for text in [large.as_str(), "a\0b"] {
            assert_eq!(form.write("limits", text, &version_of("old"))["message"], st().mods.file_not_text);
        }
        assert_eq!(form.content("team/limits.json"), "old");
        assert_eq!(form.write("limits", &large[1..], &version_of("old"))["value"]["saved"], true, "100 KB is taken");
    })
    .await;
}

#[tokio::test]
async fn forgets_the_answers_of_a_mod_removed_or_made_again_under_the_same_id() {
    local(async {
        let base = Base::new();
        fs::create_dir_all(base.path("home/team")).unwrap();
        base.ship("kanban", 1, "<!doctype html>one");
        let mods = base.prepared("data");
        let asks =
            |id: &str| fs::write(base.path("data/mods").join(id).join("mod.json"), json!({ "files": [{ "name": "limits", "path": "~/team/limits.json" }] }).to_string()).unwrap();
        let state = |mods: &Mods, id: &str| info(mods, id).file_states[0].state.as_str().to_owned();
        let allow = |mods: &Mods, id: &str| {
            let real = info(mods, id).file_states[0].real.clone();
            mods.allow_files(id, &[ModFileAsked { name: "limits".to_owned(), real }], true).unwrap();
        };

        let made = mods.create("form test", ModKind::Window).unwrap().id;
        asks(&made);
        allow(&mods, &made);
        mods.remove(&made).await.unwrap();
        assert_eq!(mods.create("form test", ModKind::Window).unwrap().id, made);
        asks(&made);
        assert_eq!(state(&mods, &made), "ask", "made again");

        // deleted then put back from the Trash
        fs::remove_dir_all(base.path("Trash").join(&made)).unwrap();
        allow(&mods, &made);
        mods.remove(&made).await.unwrap();
        fs::rename(base.path("Trash").join(&made), base.path("data/mods").join(&made)).unwrap();
        assert_eq!(state(&mods, &made), "ask", "put back");

        // deleted by hand: gone at the next start, or when a mod takes its id
        allow(&mods, &made);
        fs::remove_dir_all(base.path("data/mods").join(&made)).unwrap();
        mods.stop();
        let mods = base.prepared("data");
        fs::create_dir(base.path("data/mods").join(&made)).unwrap();
        asks(&made);
        assert_eq!(state(&mods, &made), "ask", "gone meanwhile");

        allow(&mods, &made);
        fs::remove_dir_all(base.path("data/mods").join(&made)).unwrap();
        assert_eq!(mods.create("form test", ModKind::Window).unwrap().id, made);
        asks(&made);
        assert_eq!(state(&mods, &made), "ask", "its id taken again");

        let installed = mods.install("kanban", "en", None).unwrap().unwrap().id;
        asks(&installed);
        allow(&mods, &installed);
        fs::remove_dir_all(base.path("data/mods").join(&installed)).unwrap();
        mods.install("kanban", "en", None).unwrap();
        asks(&installed);
        assert_eq!(state(&mods, &installed), "ask", "installed again");
    })
    .await;
}
