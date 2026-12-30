//! Against a release server of this computer, with made up versions.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::*;

/// What the server does with a request.
#[derive(Clone)]
enum Reply {
    Body(Vec<u8>),
    /// announces the whole length, sends half, closes
    Cut(Vec<u8>),
    /// sends half, then says nothing more
    Stall(Vec<u8>),
}

#[derive(Clone)]
struct Releases {
    url: String,
    files: Arc<Mutex<HashMap<String, Reply>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Releases {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let releases = Self { url, files: Arc::default(), asked: Arc::default() };
        let served = releases.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let served = served.clone();
                std::thread::spawn(move || served.answer(stream));
            }
        });
        releases
    }

    fn answer(&self, mut stream: std::net::TcpStream) {
        let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
        let Some(Ok(first)) = lines.next() else { return };
        for line in lines {
            if line.map_or(true, |line| line.is_empty()) {
                break;
            }
        }
        let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
        self.asked.lock().unwrap().push(path.clone());
        let reply = self.files.lock().unwrap().get(&path).cloned();
        let head = |status: &str, length: usize| format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
        let _ = match reply {
            Some(Reply::Body(body)) => stream.write_all(head("200 OK", body.len()).as_bytes()).and_then(|()| stream.write_all(&body)),
            Some(Reply::Cut(body)) => stream.write_all(head("200 OK", body.len()).as_bytes()).and_then(|()| stream.write_all(&body[..body.len() / 2])),
            Some(Reply::Stall(body)) => {
                let sent = stream.write_all(head("200 OK", body.len()).as_bytes()).and_then(|()| stream.write_all(&body[..body.len() / 2]));
                std::thread::sleep(Duration::from_secs(20));
                sent
            }
            None => stream.write_all(head("404 Not Found", 0).as_bytes()),
        };
    }

    fn put(&self, path: &str, reply: Reply) {
        self.files.lock().unwrap().insert(path.to_owned(), reply);
    }

    /// Publishes `version` for Windows, its installer being `body`.
    fn windows(&self, version: &str, body: &[u8], reply: Reply) {
        let name = format!("Snowkite-Setup-{version}-x64.exe");
        self.put("/latest/download/latest.yml", Reply::Body(yml(version, &[(&name, body)]).into_bytes()));
        self.put(&format!("/download/v{version}/{name}"), reply);
    }

    /// Publishes `version` for macOS, the zip of both chips being `body`.
    #[cfg(target_os = "macos")]
    fn mac(&self, version: &str, body: &[u8]) {
        let (intel, arm) = (format!("Snowkite-{version}-mac.zip"), format!("Snowkite-{version}-arm64-mac.zip"));
        self.put("/latest/download/latest-mac.yml", Reply::Body(yml(version, &[(&intel, body), (&arm, body)]).into_bytes()));
        for name in [intel, arm] {
            self.put(&format!("/download/v{version}/{name}"), Reply::Body(body.to_vec()));
        }
    }
}

fn yml(version: &str, files: &[(&str, &[u8])]) -> String {
    let mut text = format!("version: {version}\nfiles:\n");
    for (name, body) in files {
        text.push_str(&format!("  - url: {name}\n    sha512: {}\n    size: {}\n", sum(body), body.len()));
    }
    text + "releaseDate: '2026-12-23T15:59:25.822Z'\n"
}

fn sum(body: &[u8]) -> String {
    STANDARD.encode(Sha512::digest(body))
}

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("snowkite-update-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// A Windows install of version 1.0.0.
fn config(releases: &Releases, name: &str) -> Config {
    Config {
        version: "1.0.0".into(),
        feed: releases.url.clone(),
        cache: scratch(name),
        app: None,
        on: System::Windows,
        stall: 1,
        settings: None,
        system: "10.0.19045".into(),
        looked: Arc::default(),
    }
}

/// One round, and every state it went through.
fn round(config: &Config, asked: bool) -> (Option<Staged>, Vec<Option<News>>) {
    let news = Shared::default();
    let seen = Arc::new(Mutex::new(vec![]));
    let (read, write) = (news.clone(), seen.clone());
    let staged = look(config, asked, &news, &move || write.lock().unwrap().push(read.lock().unwrap().clone()));
    let seen = seen.lock().unwrap().clone();
    (staged, seen)
}

fn failure(seen: &[Option<News>]) -> &str {
    match seen.last() {
        Some(Some(News::Failed(why))) => why,
        other => panic!("not a failure: {other:?}"),
    }
}

fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

const BODY: &[u8] = &[7; 300_000];

#[test]
fn reads_the_release_files_published_today() {
    let mac = "version: 2.13.0\nfiles:\n  - url: Snowkite-2.13.0-mac.zip\n    sha512: aaaa==\n    size: 141020761\n  - url: Snowkite-2.13.0-arm64-mac.zip\n    sha512: bbbb==\n    size: 134059294\n  - url: Snowkite-2.13.0-x64.dmg\n    sha512: cccc==\n    size: 141973141\n  - url: Snowkite-2.13.0-arm64.dmg\n    sha512: dddd==\n    size: 135054813\npath: Snowkite-2.13.0-mac.zip\nsha512: aaaa==\nreleaseDate: '2026-12-23T15:59:25.822Z'\n";
    let found = |arm| release(mac, System::Mac, arm).unwrap();
    assert_eq!(found(true), Release { version: "2.13.0".into(), name: "Snowkite-2.13.0-arm64-mac.zip".into(), sha512: "bbbb==".into(), size: 134_059_294, minimum: String::new() });
    assert_eq!(found(false).name, "Snowkite-2.13.0-mac.zip");
    let windows = "version: 2.13.0\r\nfiles:\r\n  - url: Snowkite-Setup-2.13.0-x64.exe\r\n    sha512: eeee==\r\n    size: 129036622\r\npath: Snowkite-Setup-2.13.0-x64.exe\r\n";
    // one installer for every chip
    assert_eq!(release(windows, System::Windows, true).unwrap().name, "Snowkite-Setup-2.13.0-x64.exe");
    assert!(release("version: 2.13.0\nfiles:\n", System::Windows, false).is_err());
    assert!(release("<html>not found</html>", System::Mac, false).is_err());
}

#[test]
fn refuses_a_release_file_that_could_write_elsewhere() {
    let with = |version: &str, name: &str| release(&format!("version: {version}\nfiles:\n  - url: {name}\n    sha512: a==\n    size: 1\n"), System::Windows, false);
    assert!(with("2.0.0", "Snowkite.exe").is_ok());
    for name in ["../Snowkite.exe", "a/b.exe", "..\\b.exe", "https://example.com/a.exe", "-o.exe", ".exe", "a b.exe"] {
        assert!(with("2.0.0", name).is_err(), "{name}");
    }
    for version in ["2.0", "2.0.0/..", "v2.0.0", ""] {
        assert!(with(version, "Snowkite.exe").is_err(), "{version}");
    }
}

#[test]
fn only_a_newer_version_counts() {
    for (found, ours) in [("2.0.0", "1.9.9"), ("1.10.0", "1.9.0"), ("1.0.1", "1.0.0"), ("1.0.0", "1.0.0-beta.1")] {
        assert!(newer(found, ours), "{found} over {ours}");
    }
    for (found, ours) in [("1.0.0", "1.0.0"), ("1.9.9", "2.0.0"), ("1.0.0-beta.1", "1.0.0"), ("nonsense", "1.0.0")] {
        assert!(!newer(found, ours), "{found} over {ours}");
    }
}

#[test]
fn the_feed_is_github_unless_a_server_of_this_computer_is_given() {
    let github = "https://github.com/Fantomiald/snowkite/releases";
    assert_eq!(feed(None), github);
    assert_eq!(feed(Some("http://127.0.0.1:4999/rel/")), "http://127.0.0.1:4999/rel");
    assert_eq!(feed(Some("http://localhost:4999")), "http://localhost:4999");
    for elsewhere in ["http://example.com", "https://example.com", "http://127.0.0.1.example.com", "http://127.0.0.1:1@example.com", "file:///tmp"] {
        assert_eq!(feed(Some(elsewhere)), github, "{elsewhere}");
    }
}

#[test]
fn a_newer_release_is_downloaded_with_its_progress_then_ready() {
    let releases = Releases::start();
    releases.windows("9.0.0", BODY, Reply::Body(BODY.to_vec()));
    let config = config(&releases, "found");
    let (staged, seen) = round(&config, false);
    assert_eq!(seen.first(), Some(&Some(News::Downloading { version: "9.0.0".into(), percent: 0 })));
    assert_eq!(seen.last(), Some(&Some(News::Ready { version: "9.0.0".into() })));
    let installer = config.cache.join("Snowkite-Setup-9.0.0-x64.exe");
    assert_eq!(staged, Some(Staged::Windows { installer: installer.clone(), sha512: sum(BODY) }));
    assert_eq!(std::fs::read(installer).unwrap(), BODY);
    assert_eq!(files(&config.cache), ["Snowkite-Setup-9.0.0-x64.exe"]);
}

#[test]
fn the_same_version_is_said_only_when_asked_and_nothing_is_fetched() {
    let releases = Releases::start();
    releases.windows("1.0.0", BODY, Reply::Body(BODY.to_vec()));
    let config = config(&releases, "none");
    std::fs::write(config.cache.join("Snowkite-Setup-1.0.0-x64.exe"), b"installed since").unwrap();
    assert_eq!(round(&config, false), (None, vec![]));
    assert_eq!(round(&config, true), (None, vec![Some(News::UpToDate)]));
    assert!(config.looked.load(Ordering::Relaxed) > 0, "the settings say when");
    assert_eq!(*releases.asked.lock().unwrap(), ["/latest/download/latest.yml"; 2]);
    assert_eq!(files(&config.cache), [""; 0]);
}

/// `minimumSystemVersion`, as the packager writes it: the system's own number (Darwin's on a Mac).
#[test]
fn a_release_that_needs_a_newer_system_is_not_taken() {
    let releases = Releases::start();
    releases.windows("9.0.0", BODY, Reply::Body(BODY.to_vec()));
    let name = "Snowkite-Setup-9.0.0-x64.exe";
    let asks = yml("9.0.0", &[(name, BODY)]) + "minimumSystemVersion: 22.6.0\n";
    releases.put("/latest/download/latest.yml", Reply::Body(asks.into_bytes()));
    let older = |system: &str, name: &str| Config { system: system.into(), ..config(&releases, name) };
    assert_eq!(round(&older("21.6.0", "older"), false), (None, vec![]));
    assert_eq!(round(&older("22.5.9", "older-asked"), true), (None, vec![Some(News::UpToDate)]));
    assert_eq!(*releases.asked.lock().unwrap(), ["/latest/download/latest.yml"; 2], "nothing is downloaded");
    for (system, name) in [("22.6.0", "same"), ("23.0", "newer"), ("", "unknown")] {
        assert!(round(&older(system, name), false).0.is_some(), "{system}");
    }
}

#[test]
fn the_version_of_the_system_is_read_from_what_it_prints() {
    assert_eq!(system_numbers("23.1.0\n"), [23, 1, 0]);
    assert_eq!(system_numbers("\r\nMicrosoft Windows [version 10.0.19045.3803]\r\n"), [10, 0, 19045]);
    assert_eq!(system_numbers("Microsoft Windows"), [0, 0, 0]);
}

#[test]
fn a_download_cut_short_fails_and_leaves_no_file() {
    let releases = Releases::start();
    releases.windows("9.0.0", BODY, Reply::Cut(BODY.to_vec()));
    let config = config(&releases, "cut");
    let (staged, seen) = round(&config, false);
    assert_eq!(staged, None);
    assert!(failure(&seen).contains("download"), "{seen:?}");
    assert_eq!(files(&config.cache), [""; 0]);
}

#[test]
fn a_server_that_stops_answering_fails() {
    let releases = Releases::start();
    releases.windows("9.0.0", BODY, Reply::Stall(BODY.to_vec()));
    let config = config(&releases, "stall");
    let started = std::time::Instant::now();
    let (staged, seen) = round(&config, false);
    assert_eq!(staged, None);
    assert!(failure(&seen).contains("download"), "{seen:?}");
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(files(&config.cache), [""; 0]);
}

#[test]
fn a_wrong_sum_fails_and_leaves_no_file() {
    let releases = Releases::start();
    releases.windows("9.0.0", BODY, Reply::Body(vec![8; BODY.len()]));
    let config = config(&releases, "sum");
    let (staged, seen) = round(&config, false);
    assert_eq!(staged, None);
    assert!(failure(&seen).contains("checksum"), "{seen:?}");
    assert_eq!(files(&config.cache), [""; 0]);
}

#[test]
fn no_network_is_said_only_when_asked() {
    let releases = Releases::start();
    let mut config = config(&releases, "offline");
    // nothing listens there
    config.feed = "http://127.0.0.1:1".into();
    assert_eq!(round(&config, false), (None, vec![]));
    let (staged, seen) = round(&config, true);
    assert_eq!(staged, None);
    assert!(!failure(&seen).is_empty());
}

#[test]
fn a_download_that_cannot_be_written_fails() {
    let releases = Releases::start();
    releases.windows("9.0.0", BODY, Reply::Body(BODY.to_vec()));
    let mut config = config(&releases, "disk");
    let not_a_folder = config.cache.join("taken");
    std::fs::write(&not_a_folder, b"").unwrap();
    config.cache = not_a_folder;
    let (staged, seen) = round(&config, false);
    assert_eq!(staged, None);
    assert!(!failure(&seen).is_empty());
}

#[test]
fn a_download_already_there_is_not_fetched_again() {
    let releases = Releases::start();
    releases.windows("9.0.0", BODY, Reply::Body(BODY.to_vec()));
    let config = config(&releases, "kept");
    assert!(round(&config, false).0.is_some());
    assert!(round(&config, false).0.is_some());
    assert_eq!(releases.asked.lock().unwrap().iter().filter(|path| path.ends_with(".exe")).count(), 1);
}

#[test]
fn it_looks_at_launch_then_when_asked_and_stops_once_a_version_is_ready() {
    let releases = Releases::start();
    releases.windows("1.0.0", BODY, Reply::Body(BODY.to_vec()));
    let config = config(&releases, "watch");
    let (ask, asked) = channel();
    let news = Shared::default();
    let seen = news.clone();
    let thread = std::thread::spawn(move || watch(&config, &asked, &news, &(Arc::new(|| ()) as Waker)));
    let wait_for = |requests: usize| {
        let started = std::time::Instant::now();
        while releases.asked.lock().unwrap().len() < requests {
            assert!(started.elapsed() < Duration::from_secs(10), "no look");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    wait_for(1);
    releases.windows("9.0.0", BODY, Reply::Body(BODY.to_vec()));
    ask.send(()).unwrap();
    thread.join().unwrap();
    assert_eq!(*seen.lock().unwrap(), Some(News::Ready { version: "9.0.0".into() }));
}

#[test]
fn with_auto_update_off_it_looks_only_when_asked() {
    let releases = Releases::start();
    releases.windows("9.0.0", BODY, Reply::Body(BODY.to_vec()));
    let settings = scratch("off-settings").join("settings.json");
    std::fs::write(&settings, r#"{"autoUpdate":false}"#).unwrap();
    let config = Config { settings: Some(settings.clone()), ..config(&releases, "off") };
    let (ask, asked) = channel();
    let news = Shared::default();
    let seen = news.clone();
    let thread = std::thread::spawn(move || watch(&config, &asked, &news, &(Arc::new(|| ()) as Waker)));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(*releases.asked.lock().unwrap(), Vec::<String>::new(), "no request at launch");
    ask.send(()).unwrap();
    thread.join().unwrap();
    assert_eq!(*seen.lock().unwrap(), Some(News::Ready { version: "9.0.0".into() }));
}

/// The same at launch and every hour: the settings are read at each look.
#[test]
fn a_look_nobody_asked_for_follows_the_settings_of_the_moment() {
    let releases = Releases::start();
    let settings = scratch("moment-settings").join("settings.json");
    let config = Config { settings: Some(settings.clone()), ..config(&releases, "moment") };
    assert!(config.automatic(), "on before the settings are written");
    for (written, automatic) in [(r#"{"autoUpdate":false}"#, false), (r#"{"autoUpdate":true}"#, true), ("{}", true), ("{not json", true)] {
        std::fs::write(&settings, written).unwrap();
        assert_eq!(config.automatic(), automatic, "{written}");
    }
}

#[test]
fn the_installer_gets_the_options_it_knows() {
    assert_eq!(installer_args(true), ["--updated", "/S", "--force-run"]);
    assert_eq!(installer_args(false), ["--updated", "/S"]);
}

#[test]
fn an_installer_changed_since_its_download_is_not_started() {
    let folder = scratch("changed");
    let installer = folder.join("Snowkite-Setup-9.0.0-x64.exe");
    std::fs::write(&installer, b"something else").unwrap();
    let why = apply(&Staged::Windows { installer, sha512: sum(BODY) }, false).unwrap_err();
    assert!(why.contains("checksum"), "{why}");
}

#[test]
fn a_build_with_no_version_never_looks_and_says_so_when_asked() {
    let (outbox, _, _sent) = snowkite_core::net::link::Outbox::kept();
    let mut window = crate::testing::Window::new(outbox);
    window.rt.update(|app, _| {
        assert_eq!(status(app), None);
        assert_eq!(told(app), None);
        check(app);
        assert_eq!(told(app), Some(serde_json::json!({ "state": "failed", "text": "dev build" })));
        assert_eq!(status(app), None);
    });
}

#[test]
fn an_answer_that_comes_before_the_request_returns_is_kept() {
    let news = Shared::default();
    ask(&news, || {
        assert_eq!(*news.lock().unwrap(), Some(News::Checking));
        *news.lock().unwrap() = Some(News::UpToDate);
        true
    });
    assert_eq!(*news.lock().unwrap(), Some(News::UpToDate));
}

#[test]
fn installing_quits_only_once_a_version_is_ready() {
    let (outbox, _, _sent) = snowkite_core::net::link::Outbox::kept();
    let mut window = crate::testing::Window::new(outbox);
    let mut asked_to_quit = |news: News| {
        window.rt.update(|app, tx| {
            *app.updater.news.lock().unwrap() = Some(news);
            install(app, tx);
        });
        window.rt.take_shell_request().is_some()
    };
    assert!(!asked_to_quit(News::Downloading { version: "9.0.0".into(), percent: 99 }));
    assert!(asked_to_quit(News::Ready { version: "9.0.0".into() }));
}

#[test]
fn the_window_and_the_server_are_told_what_the_page_reads() {
    let updater = Updater::default();
    let told_of = |news: News| {
        *updater.news.lock().unwrap() = Some(news);
        (updater.status(), updater.told().unwrap())
    };
    assert_eq!(
        told_of(News::Downloading { version: "9.0.0".into(), percent: 40 }),
        (Some(Status::Downloading(0.4)), serde_json::json!({ "state": "downloading", "version": "9.0.0", "percent": 40 }))
    );
    assert_eq!(told_of(News::Ready { version: "9.0.0".into() }), (Some(Status::Ready("9.0.0".into())), serde_json::json!({ "state": "ready", "version": "9.0.0" })));
    assert_eq!(told_of(News::Checking), (None, serde_json::json!({ "state": "checking" })));
    assert_eq!(told_of(News::UpToDate), (None, serde_json::json!({ "state": "upToDate" })));
}

#[cfg(unix)]
mod appimage {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    const PUBLISHED: &str = "version: 3.1.0\nfiles:\n  - url: Snowkite-3.1.0-x86_64.AppImage\n    sha512: aaaa==\n    size: 75754935\n    blockMapSize: 78779\n  - url: Snowkite-3.1.0-amd64.deb\n    sha512: bbbb==\n    size: 63020948\npath: Snowkite-3.1.0-x86_64.AppImage\nsha512: aaaa==\nreleaseDate: '2026-12-30T03:39:05.685Z'\n";

    fn installed(name: &str) -> (Releases, Config, PathBuf) {
        let releases = Releases::start();
        let folder = scratch(name);
        let app = folder.join("Snowkite-1.0.0-x86_64.AppImage");
        std::fs::write(&app, b"the old one").unwrap();
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (list, file) = if arm() { ("latest-linux-arm64.yml", "Snowkite-9.0.0-arm64.AppImage") } else { ("latest-linux.yml", "Snowkite-9.0.0-x86_64.AppImage") };
        releases.put(&format!("/latest/download/{list}"), Reply::Body(yml("9.0.0", &[(file, BODY)]).into_bytes()));
        releases.put(&format!("/download/v9.0.0/{file}"), Reply::Body(BODY.to_vec()));
        let config = Config { app: Some(app.clone()), on: System::Linux, system: String::new(), cache: folder.join("cache"), ..config(&releases, &format!("{name}-cache")) };
        (releases, config, app)
    }

    #[test]
    fn the_file_published_for_linux_is_read_and_never_an_intel_one_for_an_arm_chip() {
        let found = release(PUBLISHED, System::Linux, false).unwrap();
        assert_eq!((found.name.as_str(), found.sha512.as_str(), found.size), ("Snowkite-3.1.0-x86_64.AppImage", "aaaa==", 75_754_935));
        assert!(release(PUBLISHED, System::Linux, true).is_err());
    }

    #[test]
    fn a_newer_one_takes_the_place_of_the_file_only_when_applied_and_can_be_run() {
        let (_releases, config, app) = installed("appimage");
        let (staged, seen) = round(&config, false);
        assert_eq!(seen.last(), Some(&Some(News::Ready { version: "9.0.0".into() })), "{seen:?}");
        assert_eq!(std::fs::read(&app).unwrap(), b"the old one");
        apply(&staged.unwrap(), true).unwrap();
        assert_eq!(std::fs::read(&app).unwrap(), BODY);
        assert_eq!(std::fs::metadata(&app).unwrap().permissions().mode() & 0o777, 0o755);
        assert!(!staging(&app).exists());
    }

    #[test]
    fn one_changed_since_its_download_is_not_put_in_place() {
        let (_releases, config, app) = installed("appimage-changed");
        let staged = round(&config, false).0.unwrap();
        std::fs::write(staging(&app), b"something else").unwrap();
        assert!(apply(&staged, false).unwrap_err().contains("checksum"));
        assert_eq!(std::fs::read(&app).unwrap(), b"the old one");
    }

    #[test]
    fn one_put_there_by_hand_meanwhile_is_kept() {
        let (_releases, config, app) = installed("appimage-meanwhile");
        let staged = round(&config, false).0.unwrap();
        std::fs::write(&app, b"installed by hand").unwrap();
        assert!(apply(&staged, false).is_err());
        assert_eq!(std::fs::read(&app).unwrap(), b"installed by hand");
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_told_before_the_quit() {
        let (_releases, config, app) = installed("appimage-locked");
        std::fs::create_dir_all(&config.cache).unwrap();
        let folder = app.parent().unwrap();
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o555)).unwrap();
        let (staged, seen) = round(&config, false);
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(staged, None);
        assert!(failure(&seen).contains("write in its folder"), "{seen:?}");
    }

    #[test]
    fn only_the_file_this_program_came_from_is_replaced() {
        let folder = scratch("appimage-own").canonicalize().unwrap();
        let (mounted, deb, file) = (folder.join("mount"), folder.join("opt"), folder.join("Snowkite.AppImage"));
        for place in [&mounted, &deb] {
            std::fs::create_dir_all(place.join("resources")).unwrap();
            std::fs::write(place.join("resources/snowkite-server"), b"").unwrap();
        }
        std::fs::write(&file, b"").unwrap();
        let var = |name: &str| match name {
            "APPDIR" => Some(mounted.clone()),
            "APPIMAGE" => Some(file.clone()),
            _ => None,
        };
        assert_eq!(super::super::appimage(&mounted.join("snowkite"), &var), Some(file.clone()));
        assert_eq!(super::super::appimage(&deb.join("snowkite"), &var), None, "a deb started from another AppImage");
        assert_eq!(super::super::appimage(&mounted.join("snowkite"), &|_| None), None);
        assert!(no_updates(true).contains("releases"));
    }
}

/// The macOS side: a real bundle, a real zip and the system's own `codesign`.
#[cfg(target_os = "macos")]
mod mac {
    use std::process::Command;

    use super::*;

    const ID: &str = "io.example.snowkite-test";

    fn run(program: &str, args: &[&str]) {
        let done = Command::new(program).args(args).output().unwrap();
        assert!(done.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&done.stderr));
    }

    /// A signed `Snowkite.app` in `folder`, its requirement being its identifier: `id`.
    fn bundle(folder: &Path, version: &str, id: &str) -> PathBuf {
        let app = folder.join("Snowkite.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::create_dir_all(app.join("Contents/Resources")).unwrap();
        std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/Snowkite")).unwrap();
        std::fs::write(app.join("Contents/Resources/version.txt"), version).unwrap();
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundleExecutable</key><string>Snowkite</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>\n"
        );
        std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
        run("/usr/bin/codesign", &["--force", "--sign", "-", &format!("-r=designated => identifier \"{id}\""), app.to_str().unwrap()]);
        app
    }

    fn zip(app: &Path) -> Vec<u8> {
        let file = app.with_extension("zip");
        run("/usr/bin/ditto", &["-c", "-k", "--keepParent", app.to_str().unwrap(), file.to_str().unwrap()]);
        std::fs::read(file).unwrap()
    }

    fn version(app: &Path) -> String {
        std::fs::read_to_string(app.join("Contents/Resources/version.txt")).unwrap()
    }

    /// Version 1.0.0 installed, and `update` published as 9.0.0.
    fn installed(name: &str, update: impl FnOnce(&Path) -> PathBuf) -> (Config, PathBuf) {
        let releases = Releases::start();
        let folder = scratch(name);
        let app = bundle(&folder.join("Applications"), "1.0.0", ID);
        releases.mac("9.0.0", &zip(&update(&folder.join("published"))));
        (
            Config {
                version: "1.0.0".into(),
                feed: releases.url.clone(),
                cache: folder.join("cache"),
                app: Some(app.clone()),
                on: System::Mac,
                stall: 5,
                settings: None,
                system: "23.1.0".into(),
                looked: Arc::default(),
            },
            app,
        )
    }

    #[test]
    fn a_newer_app_signed_alike_takes_the_place_of_this_one_only_when_applied() {
        let (config, app) = installed("alike", |folder| bundle(folder, "9.0.0", ID));
        let (staged, seen) = round(&config, false);
        assert_eq!(seen.last(), Some(&Some(News::Ready { version: "9.0.0".into() })), "{seen:?}");
        // nothing is replaced until the user restarts or quits
        assert_eq!(version(&app), "1.0.0");
        apply(&staged.unwrap(), false).unwrap();
        assert_eq!(version(&app), "9.0.0");
        run("/usr/bin/codesign", &["--verify", "--deep", "--strict", app.to_str().unwrap()]);
    }

    #[test]
    fn an_app_signed_otherwise_is_refused_and_nothing_moves() {
        let (config, app) = installed("otherwise", |folder| bundle(folder, "9.0.0", "io.example.someone-else"));
        let (staged, seen) = round(&config, false);
        assert_eq!(staged, None);
        assert!(failure(&seen).contains("signature"), "{seen:?}");
        assert_eq!(version(&app), "1.0.0");
    }

    #[test]
    fn an_app_changed_after_its_signature_is_refused() {
        let (config, app) = installed("tampered", |folder| {
            let app = bundle(folder, "9.0.0", ID);
            std::fs::write(app.join("Contents/Resources/version.txt"), "6.6.6").unwrap();
            app
        });
        let (staged, seen) = round(&config, false);
        assert_eq!(staged, None);
        assert!(failure(&seen).contains("signature"), "{seen:?}");
        assert_eq!(version(&app), "1.0.0");
    }

    #[test]
    fn what_was_changed_after_the_download_is_checked_again_before_the_swap() {
        let (config, app) = installed("later", |folder| bundle(folder, "9.0.0", ID));
        let staged = round(&config, false).0.unwrap();
        let Staged::Mac { new, .. } = &staged else { panic!("{staged:?}") };
        std::fs::write(new.join("Contents/Resources/version.txt"), "6.6.6").unwrap();
        assert!(apply(&staged, false).unwrap_err().contains("signature"));
        assert_eq!(version(&app), "1.0.0");
    }

    #[test]
    fn a_newer_app_put_there_meanwhile_is_kept() {
        let (config, app) = installed("meanwhile", |folder| bundle(folder, "9.0.0", ID));
        let staged = round(&config, false).0.unwrap();
        std::fs::remove_dir_all(&app).unwrap();
        bundle(app.parent().unwrap(), "10.0.0", ID);
        assert!(apply(&staged, false).is_err());
        assert_eq!(version(&app), "10.0.0");
    }

    #[test]
    fn an_app_in_a_folder_that_cannot_be_written_says_so() {
        use std::os::unix::fs::PermissionsExt;
        let (config, app) = installed("locked", |folder| bundle(folder, "9.0.0", ID));
        let folder = app.parent().unwrap();
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o555)).unwrap();
        let (staged, seen) = round(&config, false);
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(staged, None);
        assert!(failure(&seen).contains("Applications"), "{seen:?}");
        assert_eq!(version(&app), "1.0.0");
    }

    /// An app another account installed, in an Applications folder this one can write in: the swap at quit would be
    /// refused, so the update must not be said to be ready.
    #[test]
    fn an_app_of_another_account_is_told_before_the_quit_not_after_it() {
        use std::os::unix::fs::PermissionsExt;
        let (config, app) = installed("theirs", |folder| bundle(folder, "9.0.0", ID));
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o555)).unwrap();
        let (staged, seen) = round(&config, false);
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(staged, None);
        assert!(failure(&seen).contains("another account"), "{seen:?}");
        assert_eq!(version(&app), "1.0.0");
    }
}
