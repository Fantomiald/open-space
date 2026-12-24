//! The install half of the old `computer-driver.test.ts`, and what npm used to do for it. Nothing here leaves this machine:
//! the registry is a stand-in, or a socket of the test's own.

use std::cell::Cell;
use std::fs;
use std::io::Write;
use std::rc::Rc;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::{Compression, write::GzEncoder};
use futures_util::future::LocalBoxFuture;
use serde_json::json;
use sha2::{Digest, Sha256, Sha512};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::net::TcpListener;

use crate::base::environment::{self, Environment};

use super::install::{fetch, proxy_of};
use super::tests::{FAKE, Sandbox, fails, replaced, run, sandbox, text};
use super::*;

// not carried: asks npm for the pinned version, with no script and none of the user’s keys, and checks the program
// because: npm is not called any more: the server downloads that version itself and runs nothing of it to install it
// not carried: says plainly that npm is missing
// because: npm is not needed any more
// not carried: gives npm’s own words for another failure
// because: npm is not called any more; a registry that refuses is said with its status

/// A registry that hands out `answer`, and counts what it was asked.
struct Fake {
    answer: Result<Vec<u8>, DriverError>,
    asked: Cell<u32>,
}

impl Fake {
    fn with(archive: Vec<u8>) -> Rc<Self> {
        Rc::new(Self { answer: Ok(archive), asked: Cell::new(0) })
    }
}

impl Registry for Fake {
    fn archive(&self) -> LocalBoxFuture<'_, Result<Vec<u8>, DriverError>> {
        self.asked.set(self.asked.get() + 1);
        Box::pin(async { self.answer.clone() })
    }
}

type Entry<'a> = (&'a str, tar::EntryType, &'a [u8]);

/// A .tar.gz whose entries bear these names as they are, `..` included.
fn tarball(entries: &[Entry]) -> Vec<u8> {
    let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for (name, kind, content) in entries {
        let mut header = tar::Header::new_gnu();
        header.as_gnu_mut().unwrap().name[..name.len()].copy_from_slice(name.as_bytes());
        header.set_entry_type(*kind);
        if *kind == tar::EntryType::Symlink {
            header.set_link_name("/etc/hosts").unwrap();
        }
        header.set_mode(if name.ends_with("LICENSE") { 0o644 } else { 0o755 });
        header.set_size(content.len() as u64);
        header.set_cksum();
        builder.append(&header, *content).unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap()
}

/// What the package holds: the program and what sits beside it.
fn package(program: &str) -> Vec<u8> {
    use tar::EntryType::Regular;
    tarball(&[("package/LICENSE", Regular, b"MIT"), ("package/peekaboo", Regular, program.as_bytes()), ("package/libswiftCompatibilitySpan.dylib", Regular, b"beside it")])
}

/// What is installed as Peekaboo: the fake program, which finds its folder by itself.
fn program(at: &Sandbox) -> String {
    let fake = format!("file://{}", if cfg!(windows) { format!("/{}", FAKE.replace('\\', "/")) } else { FAKE.to_owned() });
    format!("#!{}\nprocess.env.FAKE_COMPUTER = {};\nimport({});\n", node(&environment::current()), json!(text(&at.fake)), json!(fake))
}

fn sha256(content: &str) -> String {
    Sha256::digest(content).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn integrity(archive: &[u8]) -> String {
    STANDARD.encode(Sha512::digest(archive))
}

fn environment_without_driver(at: &Sandbox) -> Environment {
    Environment::from([("PATH".into(), text(&at.bin)), ("HOME".into(), text(&at.fake))])
}

/// Options whose registry hands out `archive`, which is the expected one, as `program` is the expected program.
fn options(at: &Sandbox, archive: Vec<u8>, program: &str) -> DriverOptions {
    let env = environment_without_driver(at);
    DriverOptions { sha256: sha256(program), integrity: integrity(&archive), registry: Fake::with(archive), ..at.options(env) }
}

fn installed_in(at: &Sandbox) -> std::path::PathBuf {
    at.folder.join("node_modules/@steipete/peekaboo")
}

/// What the driver's folder holds, by name.
fn left(at: &Sandbox) -> Vec<String> {
    let mut names: Vec<String> =
        fs::read_dir(&at.folder).map(|entries| entries.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    names.sort();
    names
}

/// Downloads the pinned version and puts the whole package where today's install has it, its programs runnable.
#[test]
fn installs_the_whole_package_where_todays_install_has_it() {
    run(async {
        let at = sandbox();
        let options = options(&at, package(&program(&at)), &program(&at));
        assert!(!driver_installed(&at.folder, &options).await);
        install_driver(&at.folder, &options).await.unwrap();
        assert!(driver_installed(&at.folder, &options).await);
        let to = installed_in(&at);
        assert_eq!(fs::read(to.join("libswiftCompatibilitySpan.dylib")).unwrap(), b"beside it");
        assert_eq!(fs::read(to.join("LICENSE")).unwrap(), b"MIT");
        assert_eq!(left(&at), ["node_modules"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: std::path::PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(to.join("peekaboo")), mode(to.join("LICENSE")), mode(at.folder.clone())), (0o755, 0o644, 0o700));
        }
    });
}

/// An install made by npm, as today's version does it, is recognised.
#[test]
fn recognises_an_install_made_by_npm() {
    run(async {
        let at = sandbox();
        let options = options(&at, Vec::new(), "the program");
        fs::create_dir_all(installed_in(&at)).unwrap();
        fs::write(installed_in(&at).join("peekaboo"), "the program").unwrap();
        fs::write(at.folder.join("package.json"), "{}").unwrap();
        assert!(driver_installed(&at.folder, &options).await);
    });
}

/// refuses another program than the expected one, and never starts it
#[test]
fn refuses_another_program_than_the_expected_one() {
    run(async {
        let at = sandbox();
        // the real constant: what the archive holds is not Peekaboo
        let archive = package(&program(&at));
        let options = DriverOptions { integrity: integrity(&archive), registry: Fake::with(archive), ..DriverOptions::new(environment_without_driver(&at)) };
        fails(install_driver(&at.folder, &options).await, DriverReason::Checksum, "not the expected");
        assert!(!driver_installed(&at.folder, &options).await);
        assert!(left(&at).is_empty(), "{:?}", left(&at));
        fails(start_driver(&at.folder, &options).await, DriverReason::Install, "not installed");
        assert!(!at.fake.join("driver.json").exists());
    });
}

/// An archive that is not the one of the pinned version installs nothing, and is not even opened.
#[test]
fn another_archive_than_the_expected_one_installs_nothing() {
    run(async {
        let at = sandbox();
        let options = DriverOptions { integrity: integrity(b"another"), ..options(&at, package("the program"), "the program") };
        fails(install_driver(&at.folder, &options).await, DriverReason::Checksum, "not the expected");
        assert!(left(&at).is_empty(), "{:?}", left(&at));
    });
}

/// An archive with a path that leaves its folder, or a link, installs nothing and says why.
#[test]
fn an_archive_that_would_write_elsewhere_installs_nothing() {
    use tar::EntryType::{Link, Regular, Symlink};
    run(async {
        for (name, kind) in [
            ("package/../../escaped", Regular),
            ("package/sub/../../../escaped", Regular),
            ("../escaped", Regular),
            ("/tmp/escaped", Regular),
            ("elsewhere/escaped", Regular),
            ("package/escaped", Symlink),
            ("package/escaped", Link),
            ("package", Regular),
        ] {
            let at = sandbox();
            let archive = tarball(&[("package/peekaboo", Regular, b"the program"), (name, kind, b"")]);
            let options = options(&at, archive, "the program");
            fails(install_driver(&at.folder, &options).await, DriverReason::Install, "holds what may not be unpacked");
            assert!(left(&at).is_empty(), "{name}: {:?}", left(&at));
            assert!(!at.folder.parent().unwrap().join("escaped").exists(), "{name}");
        }
    });
}

/// A download that stops short installs nothing and says why.
#[test]
fn a_cut_download_installs_nothing() {
    struct Cut;
    impl Registry for Cut {
        fn archive(&self) -> LocalBoxFuture<'_, Result<Vec<u8>, DriverError>> {
            let (client, server) = duplex(1024);
            tokio::task::spawn_local(answer(server, b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nshort".to_vec()));
            Box::pin(fetch(client, "registry.npmjs.org", "/p.tgz"))
        }
    }
    run(async {
        let at = sandbox();
        let options = DriverOptions { registry: Rc::new(Cut), ..options(&at, Vec::new(), "the program") };
        fails(install_driver(&at.folder, &options).await, DriverReason::Network, "check the network");
        assert!(left(&at).is_empty(), "{:?}", left(&at));
        fails(start_driver(&at.folder, &options).await, DriverReason::Install, "not installed");
    });
}

/// A registry of the test's: reads a request, answers it, hangs up.
async fn answer(mut socket: DuplexStream, reply: Vec<u8>) -> String {
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        request.push(socket.read_u8().await.unwrap());
    }
    socket.write_all(&reply).await.unwrap();
    String::from_utf8(request).unwrap()
}

/// Asks for the file over HTTPS by its name, and takes a whole answer only when it is a 200.
#[test]
fn asks_the_registry_for_the_file_and_takes_only_a_200() {
    run(async {
        let (client, server) = duplex(1024);
        let served = tokio::task::spawn_local(answer(server, b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc".to_vec()));
        assert_eq!(fetch(client, "registry.npmjs.org", "/@steipete/peekaboo/-/peekaboo-4.11.0.tgz").await.unwrap(), b"abc");
        let request = served.await.unwrap().to_ascii_lowercase();
        assert!(request.starts_with("get /@steipete/peekaboo/-/peekaboo-4.11.0.tgz http/1.1\r\n"), "{request}");
        assert!(request.contains("\r\nhost: registry.npmjs.org\r\n"), "{request}");

        for (status, line) in [("404", "404 Not Found"), ("302", "302 Found\r\nLocation: https://example.com/p.tgz")] {
            let (client, server) = duplex(1024);
            tokio::task::spawn_local(answer(server, format!("HTTP/1.1 {line}\r\nContent-Length: 0\r\n\r\n").into_bytes()));
            fails(fetch(client, "registry.npmjs.org", "/p.tgz").await, DriverReason::Install, status);
        }
    });
}

/// A registry that stops answering is given up, not waited for without end.
#[test]
fn gives_up_a_registry_that_says_nothing() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
    tokio::task::LocalSet::new().block_on(&runtime, async {
        for head in ["", "HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nshort"] {
            let (client, mut server) = duplex(1024);
            tokio::task::spawn_local(async move {
                server.write_all(head.as_bytes()).await.unwrap();
                tokio::time::sleep(Duration::from_secs(3600)).await;
            });
            let before = tokio::time::Instant::now();
            fails(fetch(client, "registry.npmjs.org", "/p.tgz").await, DriverReason::Network, "check the network");
            assert!(before.elapsed() <= Duration::from_secs(61), "{:?}", before.elapsed());
        }
    });
}

/// says plainly that there is no network
#[test]
fn says_plainly_that_there_is_no_network() {
    run(async {
        let at = sandbox();
        // the real download, sent to a proxy that is not there: nothing answers
        let mut env = environment_without_driver(&at);
        env.insert("HTTPS_PROXY".into(), "http://127.0.0.1:1".into());
        fails(install_driver(&at.folder, &at.options(env)).await, DriverReason::Network, "check the network");
        assert!(left(&at).is_empty(), "{:?}", left(&at));
    });
}

/// Goes through the proxy npm would have used, with its name and password, and never around it.
#[test]
fn goes_through_the_proxy_of_the_environment() {
    run(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let proxy = tokio::task::spawn_local(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                head.push(socket.read_u8().await.unwrap());
            }
            socket.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n").await.unwrap();
            String::from_utf8(head).unwrap()
        });
        let at = sandbox();
        let mut env = environment_without_driver(&at);
        env.insert("https_proxy".into(), format!("http://me:p%40ss@127.0.0.1:{port}"));
        fails(install_driver(&at.folder, &at.options(env)).await, DriverReason::Network, "the proxy answered 407");
        let head = proxy.await.unwrap();
        assert!(head.starts_with("CONNECT registry.npmjs.org:443 HTTP/1.1\r\n"), "{head}");
        assert!(head.contains(&format!("Proxy-Authorization: Basic {}\r\n", STANDARD.encode("me:p@ss"))), "{head}");
    });
}

/// Which proxy is used: HTTPS_PROXY in either case, unless NO_PROXY covers the registry.
#[test]
fn picks_the_proxy_as_npm_does() {
    let of = |pairs: &[(&str, &str)]| proxy_of(&pairs.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect());
    let proxy = Some("http://proxy:3128".to_owned());
    assert_eq!(of(&[]), None);
    assert_eq!(of(&[("HTTPS_PROXY", "http://proxy:3128")]), proxy);
    assert_eq!(of(&[("https_proxy", "http://proxy:3128"), ("NO_PROXY", "localhost,.example.com")]), proxy);
    for around in ["*", "registry.npmjs.org", ".npmjs.org", "localhost, npmjs.org", "registry.npmjs.org:443"] {
        assert_eq!(of(&[("HTTPS_PROXY", "http://proxy:3128"), ("no_proxy", around)]), None, "{around}");
    }
}

/// says so when its folder cannot be used
#[test]
fn says_so_when_its_folder_cannot_be_used() {
    run(async {
        let at = sandbox();
        fs::write(&at.folder, "a file where the folder goes").unwrap();
        fails(install_driver(&at.folder, &options(&at, package("the program"), "the program")).await, DriverReason::Install, "could not be installed");
    });
}

/// An install cut short (the server stops in the middle) leaves nothing that counts, and the next one removes it.
#[test]
fn an_install_cut_short_leaves_nothing_behind() {
    struct Silent;
    impl Registry for Silent {
        fn archive(&self) -> LocalBoxFuture<'_, Result<Vec<u8>, DriverError>> {
            Box::pin(std::future::pending())
        }
    }
    run(async {
        let at = sandbox();
        let silent = DriverOptions { registry: Rc::new(Silent), ..options(&at, Vec::new(), "the program") };
        assert!(tokio::time::timeout(Duration::from_millis(50), install_driver(&at.folder, &silent)).await.is_err());
        assert!(left(&at).is_empty(), "{:?}", left(&at));
        // what a server killed while it unpacked would leave
        fs::create_dir_all(at.folder.join(".install-abc123")).unwrap();
        fs::write(at.folder.join(".install-abc123/peekaboo"), "half").unwrap();
        assert!(!driver_installed(&at.folder, &silent).await);
        install_driver(&at.folder, &options(&at, package("the program"), "the program")).await.unwrap();
        assert_eq!(left(&at), ["node_modules"]);
    });
}

/// is skipped when OFFICE_COMPUTER_DRIVER names another program
#[test]
fn is_skipped_when_another_program_is_named() {
    run(async {
        let at = sandbox();
        let registry = Fake::with(Vec::new());
        let options = DriverOptions { registry: registry.clone(), ..at.options(replaced(&at)) };
        install_driver(&at.folder, &options).await.unwrap();
        assert_eq!(registry.asked.get(), 0);
        assert!(!at.folder.exists());
        assert!(driver_installed(&at.folder, &options).await);
    });
}

/// checks the program again at each start
#[test]
fn checks_the_program_again_at_each_start() {
    run(async {
        let at = sandbox();
        let options = options(&at, package(&program(&at)), &program(&at));
        install_driver(&at.folder, &options).await.unwrap();
        let mut file = fs::OpenOptions::new().append(true).open(installed_in(&at).join("peekaboo")).unwrap();
        file.write_all(b"// changed\n").unwrap();
        fails(start_driver(&at.folder, &options).await, DriverReason::Checksum, "not the expected");
        assert!(!at.fake.join("driver.json").exists());
    });
}

/// says so when it is not installed
#[test]
fn says_so_when_it_is_not_installed() {
    run(async {
        let at = sandbox();
        let options = at.options(environment_without_driver(&at));
        fails(start_driver(&at.folder, &options).await, DriverReason::Install, "not installed");
    });
}

// The installed program is a script run by its first line, which Windows cannot do. Peekaboo is installed on a Mac only.

/// is started as an MCP server, with an environment built from nothing of the user’s
#[cfg(unix)]
#[test]
fn is_started_as_an_mcp_server_with_an_environment_built_from_nothing() {
    run(async {
        let at = sandbox();
        let mut options = options(&at, package(&program(&at)), &program(&at));
        install_driver(&at.folder, &options).await.unwrap();
        for (name, value) in [("TMPDIR", "/tmp/of-the-test"), ("SHELL", "/bin/zsh"), ("LANG", "fr_FR.UTF-8"), ("ANTHROPIC_API_KEY", "sk-test"), ("GH_TOKEN", "ghp-test")] {
            options.env.insert(name.into(), value.into());
        }
        let driver = start_driver(&at.folder, &options).await.unwrap();
        let started = at.started();
        assert_eq!(started["args"], json!(["mcp", "serve", "--allow-foreground"]));
        let mut given = started["env"].as_object().unwrap().clone();
        // macOS adds the first by itself, and the fake program sets its folder
        given.remove("__CF_USER_TEXT_ENCODING");
        given.remove("FAKE_COMPUTER");
        let home = text(&at.folder.join("home"));
        assert_eq!(
            serde_json::Value::Object(given),
            json!({
                // its captures and settings stay in Atrium's folder
                "HOME": home,
                "CFFIXED_USER_HOME": home,
                "TMPDIR": "/tmp/of-the-test",
                "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
                "PEEKABOO_ALLOW_TOOLS": "see,click,type,press,scroll,move,permissions",
                "PEEKABOO_NO_REMOTE": "1",
                "PEEKABOO_AI_PROVIDERS": "",
                "PEEKABOO_CONFIG_DIR": text(&at.folder.join("config")),
                "PEEKABOO_CONFIG_DISABLE_MIGRATION": "1",
            })
        );
        driver.kill();
    });
}
