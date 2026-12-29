//! The install half of main's `computer-driver.test.ts`, and what the download needs on top of it. Nothing here leaves
//! this machine: the download is a stand-in, or a socket of the test's own.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::future::LocalBoxFuture;
#[cfg(unix)]
use serde_json::json;
#[cfg(unix)]
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::net::TcpListener;

#[cfg(unix)]
use crate::base::environment;
use crate::base::environment::Environment;

use super::install::{Fetched, address, fetch, proxy_of, release_for};
#[cfg(unix)]
use super::tests::{FAKE, text};
use super::tests::{Sandbox, fails, replaced, run, sandbox};
use super::*;

/// A download that hands out `answer`, and keeps what it was asked.
struct Fake {
    answer: Result<Vec<u8>, DriverError>,
    asked: RefCell<Vec<String>>,
}

impl Fake {
    fn with(answer: Result<Vec<u8>, DriverError>) -> Rc<Self> {
        Rc::new(Self { answer, asked: RefCell::default() })
    }
}

impl Download for Fake {
    fn download<'a>(&'a self, url: &'a str) -> LocalBoxFuture<'a, Result<Vec<u8>, DriverError>> {
        self.asked.borrow_mut().push(url.to_owned());
        Box::pin(async { self.answer.clone() })
    }
}

#[cfg(unix)]
fn sha256(content: &[u8]) -> String {
    Sha256::digest(content).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A release of the test's: the fake driver as its program, in an archive laid out as the real one is.
#[cfg(unix)]
struct Released {
    options: DriverOptions,
    asked: Rc<Fake>,
    archive: Vec<u8>,
    program: String,
}

#[cfg(unix)]
fn released(at: &Sandbox) -> Released {
    let fake = format!("file://{FAKE}");
    let program = format!("#!{}\nprocess.env.FAKE_COMPUTER = {};\nimport({});\n", node(&environment::current()), json!(text(&at.fake)), json!(fake));
    let release = at.fake.join("release");
    let macos = release.join("cua-driver-cli/CuaDriver.app/Contents/MacOS");
    fs::create_dir_all(&macos).unwrap();
    fs::write(macos.join("cua-driver"), &program).unwrap();
    #[cfg(unix)]
    fs::set_permissions(macos.join("cua-driver"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let file = at.fake.join("release.tar.gz");
    let status = std::process::Command::new("tar").arg("-czf").arg(&file).arg("-C").arg(&release).arg("cua-driver-cli").status().unwrap();
    assert!(status.success());
    let archive = fs::read(file).unwrap();
    let asked = Fake::with(Ok(archive.clone()));
    let env = Environment::from([("HOME".into(), text(&at.fake)), ("TMPDIR".into(), "/tmp".into()), ("ANTHROPIC_API_KEY".into(), "sk-test".into())]);
    let pinned = Release { archive: "cua-driver-cli.tar.gz".into(), archive_sha256: sha256(&archive), program_sha256: sha256(program.as_bytes()) };
    Released { options: DriverOptions { release: Some(pinned), download: asked.clone(), ..DriverOptions::new(env) }, asked, archive, program }
}

/// What the driver's folder holds, by name.
fn left(at: &Sandbox) -> Vec<String> {
    let mut names: Vec<String> =
        fs::read_dir(&at.folder).map(|entries| entries.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    names.sort();
    names
}

/// The pinned releases are main's, one for each processor of a Mac.
#[test]
fn pins_a_release_for_each_processor_of_a_mac() {
    let arm = release_for("aarch64").unwrap();
    assert_eq!(arm.archive, "cua-driver-rs-0.85.0-darwin-arm64-cli.tar.gz");
    assert_eq!(arm.program_sha256, "95f900a27f79447684d10549370fae033d1f946fe75e6ed62c1871cebfd2dd11");
    assert_eq!(release_for("x86_64").unwrap().archive, "cua-driver-rs-0.85.0-darwin-x86_64-cli.tar.gz");
    assert_eq!(release_for("riscv64"), None);
}

// The archive is opened by macOS's /usr/bin/tar, and the installed program is a script run by its first line: the driver
// is installed on a Mac only.

/// downloads the pinned release, checks it, and leaves only the program
#[cfg(unix)]
#[test]
fn downloads_the_pinned_release_and_leaves_only_the_program() {
    run(async {
        let at = sandbox();
        let Released { options, asked, .. } = released(&at);
        // what the driver of before left
        fs::create_dir_all(at.folder.join("node_modules/@steipete")).unwrap();
        fs::write(at.folder.join("package.json"), "{}").unwrap();
        assert!(!driver_installed(&at.folder, &options).await);
        install_driver(&at.folder, &options).await.unwrap();
        assert_eq!(*asked.asked.borrow(), ["https://github.com/trycua/cua/releases/download/cua-driver-rs-v0.85.0/cua-driver-cli.tar.gz"]);
        assert!(driver_installed(&at.folder, &options).await);
        assert_eq!(left(&at), ["cua-driver"]);
    });
}

/// refuses another archive than the expected one before opening it
#[cfg(unix)]
#[test]
fn refuses_another_archive_than_the_expected_one() {
    run(async {
        let at = sandbox();
        let Released { options, .. } = released(&at);
        let options = DriverOptions { download: Fake::with(Ok(b"else".to_vec())), ..options };
        fails(install_driver(&at.folder, &options).await, DriverReason::Checksum, "not the expected");
        assert!(!at.folder.exists());
    });
}

/// refuses another program than the expected one, and never puts it where it runs from
#[cfg(unix)]
#[test]
fn refuses_another_program_than_the_expected_one() {
    run(async {
        let at = sandbox();
        let Released { mut options, .. } = released(&at);
        options.release.as_mut().unwrap().program_sha256 = sha256(b"another");
        fails(install_driver(&at.folder, &options).await, DriverReason::Checksum, "not the expected");
        assert!(left(&at).is_empty(), "{:?}", left(&at));
        fails(start_driver(&at.folder, &options).await, DriverReason::Install, "not installed");
    });
}

/// checks the program again at each start
#[cfg(unix)]
#[test]
fn checks_the_program_again_at_each_start() {
    run(async {
        let at = sandbox();
        let Released { options, program, .. } = released(&at);
        install_driver(&at.folder, &options).await.unwrap();
        fs::write(at.folder.join("cua-driver/CuaDriver.app/Contents/MacOS/cua-driver"), format!("{program}// changed\n")).unwrap();
        fails(start_driver(&at.folder, &options).await, DriverReason::Checksum, "not the expected");
        assert!(!at.fake.join("driver.json").exists());
    });
}

/// says so when it is not installed, or could not be downloaded
#[cfg(unix)]
#[test]
fn says_so_when_it_is_not_installed_or_could_not_be_downloaded() {
    run(async {
        let at = sandbox();
        let Released { options, .. } = released(&at);
        fails(start_driver(&at.folder, &options).await, DriverReason::Install, "not installed");
        let down = Fake::with(Err(DriverError::new(DriverReason::Network, "no such host")));
        fails(install_driver(&at.folder, &DriverOptions { download: down, ..options }).await, DriverReason::Network, "no such host");
    });
}

/// says so on a processor it has no program for
#[test]
fn says_so_on_a_processor_it_has_no_program_for() {
    run(async {
        let at = sandbox();
        let options = DriverOptions { release: None, ..DriverOptions::new(Environment::new()) };
        fails(install_driver(&at.folder, &options).await, DriverReason::Install, "no program for");
    });
}

/// is skipped when OFFICE_COMPUTER_DRIVER names another program
#[test]
fn is_skipped_when_another_program_is_named() {
    run(async {
        let at = sandbox();
        let asked = Fake::with(Ok(Vec::new()));
        let options = DriverOptions { download: asked.clone(), ..at.options(replaced(&at)) };
        install_driver(&at.folder, &options).await.unwrap();
        assert!(asked.asked.borrow().is_empty());
        assert!(!at.folder.exists());
        assert!(driver_installed(&at.folder, &options).await);
    });
}

/// is started as an MCP server, with an environment built from nothing of the user's
#[cfg(unix)]
#[test]
fn is_started_as_an_mcp_server_with_an_environment_built_from_nothing() {
    run(async {
        let at = sandbox();
        let Released { mut options, .. } = released(&at);
        install_driver(&at.folder, &options).await.unwrap();
        for (name, value) in [("SHELL", "/bin/zsh"), ("LANG", "fr_FR.UTF-8"), ("GH_TOKEN", "ghp-test")] {
            options.env.insert(name.into(), value.into());
        }
        let driver = start_driver(&at.folder, &options).await.unwrap();
        let started = at.started();
        assert_eq!(started["args"], json!(["mcp", "--embedded", "--direct"]));
        let mut given = started["env"].as_object().unwrap().clone();
        // macOS adds the first by itself, and the fake program sets its folder
        given.remove("__CF_USER_TEXT_ENCODING");
        given.remove("FAKE_COMPUTER");
        let home = text(&at.folder.join("driver-home"));
        assert_eq!(
            serde_json::Value::Object(given),
            json!({
                "HOME": home,
                "CFFIXED_USER_HOME": home,
                "TMPDIR": "/tmp",
                "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
                "CUA_DRIVER_EMBEDDED": "1",
                "CUA_DRIVER_RS_TELEMETRY_ENABLED": "false",
                "CUA_TELEMETRY_ENABLED": "false",
                "CUA_DRIVER_RS_UPDATE_CHECK": "false",
            })
        );
        driver.kill();
    });
}

/// An install cut short (the server stops in the middle) leaves nothing that counts, and the next one removes it.
#[cfg(unix)]
#[test]
fn an_install_cut_short_leaves_nothing_behind() {
    struct Silent;
    impl Download for Silent {
        fn download<'a>(&'a self, _url: &'a str) -> LocalBoxFuture<'a, Result<Vec<u8>, DriverError>> {
            Box::pin(std::future::pending())
        }
    }
    run(async {
        let at = sandbox();
        let Released { options, archive, .. } = released(&at);
        let silent = DriverOptions { release: options.release.clone(), download: Rc::new(Silent), ..DriverOptions::new(Environment::new()) };
        assert!(tokio::time::timeout(Duration::from_millis(50), install_driver(&at.folder, &silent)).await.is_err());
        assert!(left(&at).is_empty(), "{:?}", left(&at));
        // what a server killed while it unpacked would leave
        fs::create_dir_all(at.folder.join(".install-abc123")).unwrap();
        fs::write(at.folder.join(".install-abc123/release.tar.gz"), &archive[..10]).unwrap();
        assert!(!driver_installed(&at.folder, &silent).await);
        install_driver(&at.folder, &options).await.unwrap();
        assert_eq!(left(&at), ["cua-driver"]);
    });
}

/// says so when its folder cannot be used
#[cfg(unix)]
#[test]
fn says_so_when_its_folder_cannot_be_used() {
    run(async {
        let at = sandbox();
        let Released { options, .. } = released(&at);
        fs::write(&at.folder, "a file where the folder goes").unwrap();
        fails(install_driver(&at.folder, &options).await, DriverReason::Install, "could not be installed");
    });
}

/// A server of the test's: reads a request, answers it, hangs up.
async fn answer(mut socket: DuplexStream, reply: Vec<u8>) -> String {
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        request.push(socket.read_u8().await.unwrap());
    }
    socket.write_all(&reply).await.unwrap();
    String::from_utf8(request).unwrap()
}

/// Asks for the file over HTTPS by its name, takes a whole answer only when it is a 200, and says where a redirection
/// points: GitHub serves its releases from another address.
#[test]
fn asks_for_the_file_and_takes_a_200_or_follows_a_redirection() {
    run(async {
        let (client, server) = duplex(1024);
        let served = tokio::task::spawn_local(answer(server, b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc".to_vec()));
        assert_eq!(fetch(client, "github.com", "/trycua/cua/releases/download/x/y.tar.gz").await.unwrap(), Fetched::Body(b"abc".to_vec()));
        let request = served.await.unwrap().to_ascii_lowercase();
        assert!(request.starts_with("get /trycua/cua/releases/download/x/y.tar.gz http/1.1\r\n"), "{request}");
        assert!(request.contains("\r\nhost: github.com\r\n"), "{request}");

        let (client, server) = duplex(1024);
        tokio::task::spawn_local(answer(server, b"HTTP/1.1 302 Found\r\nLocation: https://example.com/p.tgz?sig=1\r\nContent-Length: 0\r\n\r\n".to_vec()));
        assert_eq!(fetch(client, "github.com", "/p.tgz").await.unwrap(), Fetched::Moved("https://example.com/p.tgz?sig=1".into()));
        let (client, server) = duplex(1024);
        tokio::task::spawn_local(answer(server, b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec()));
        fails(fetch(client, "github.com", "/p.tgz").await, DriverReason::Install, "404");
    });
}

/// A redirection is followed to an https address only, with its query.
#[test]
fn takes_an_https_address_only() {
    assert_eq!(address("https://example.com/a/b.tgz?sig=1&x=2").unwrap(), ("example.com".into(), 443, "/a/b.tgz?sig=1&x=2".into()));
    for url in ["http://example.com/a.tgz", "file:///etc/hosts", "/a.tgz", ""] {
        fails(address(url), DriverReason::Install, "not an https one");
    }
}

/// A server that stops answering is given up, not waited for without end.
#[test]
fn gives_up_a_server_that_says_nothing() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
    tokio::task::LocalSet::new().block_on(&runtime, async {
        for head in ["", "HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nshort"] {
            let (client, mut server) = duplex(1024);
            tokio::task::spawn_local(async move {
                server.write_all(head.as_bytes()).await.unwrap();
                tokio::time::sleep(Duration::from_secs(3600)).await;
            });
            let before = tokio::time::Instant::now();
            fails(fetch(client, "github.com", "/p.tgz").await, DriverReason::Network, "check the network");
            assert!(before.elapsed() <= Duration::from_secs(61), "{:?}", before.elapsed());
        }
    });
}

/// A download that stops short says why.
#[test]
fn a_cut_download_says_why() {
    run(async {
        let (client, server) = duplex(1024);
        tokio::task::spawn_local(answer(server, b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nshort".to_vec()));
        fails(fetch(client, "github.com", "/p.tgz").await, DriverReason::Network, "check the network");
    });
}

/// The real download, sent through this proxy.
fn through(proxy: &str) -> DriverOptions {
    let env = Environment::from([("https_proxy".into(), proxy.into())]);
    DriverOptions { release: release_for("aarch64"), ..DriverOptions::new(env) }
}

/// says plainly that there is no network
#[test]
fn says_plainly_that_there_is_no_network() {
    run(async {
        let at = sandbox();
        // a proxy that is not there: nothing answers
        fails(install_driver(&at.folder, &through("http://127.0.0.1:1")).await, DriverReason::Network, "check the network");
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
        fails(install_driver(&at.folder, &through(&format!("http://me:p%40ss@127.0.0.1:{port}"))).await, DriverReason::Network, "the proxy answered 407");
        let head = proxy.await.unwrap();
        assert!(head.starts_with("CONNECT github.com:443 HTTP/1.1\r\n"), "{head}");
        assert!(head.contains(&format!("Proxy-Authorization: Basic {}\r\n", STANDARD.encode("me:p@ss"))), "{head}");
    });
}

/// Which proxy is used: HTTPS_PROXY in either case, unless NO_PROXY covers the host.
#[test]
fn picks_the_proxy_as_npm_does() {
    let of = |pairs: &[(&str, &str)]| proxy_of(&pairs.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect(), "objects.githubusercontent.com");
    let proxy = Some("http://proxy:3128".to_owned());
    assert_eq!(of(&[]), None);
    assert_eq!(of(&[("HTTPS_PROXY", "http://proxy:3128")]), proxy);
    assert_eq!(of(&[("https_proxy", "http://proxy:3128"), ("NO_PROXY", "localhost,.example.com")]), proxy);
    for around in ["*", "objects.githubusercontent.com", ".githubusercontent.com", "localhost, githubusercontent.com", "objects.githubusercontent.com:443"] {
        assert_eq!(of(&[("HTTPS_PROXY", "http://proxy:3128"), ("no_proxy", around)]), None, "{around}");
    }
}
