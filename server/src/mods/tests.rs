use super::*;
use crate::keys::key_file::KeyFile;
use crate::keys::vault::testing::entry;
use serde_json::json;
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
