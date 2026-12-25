//! Downloading the pinned release from GitHub, checking it and unpacking it: the archive is checked before it is opened,
//! the program before it is put where it runs from, nothing of it is run, and the proxy and the extra authorities of the
//! environment are used.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use bytes::Bytes;
use futures_util::future::LocalBoxFuture;
use http_body_util::{BodyExt, Empty};
use hyper::{client::conn::http1, header};
use hyper_util::rt::TokioIo;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::process::Command;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, pem::PemObject};
use tokio_rustls::rustls::{ClientConfig, RootCertStore};
use url::Url;

use crate::base::environment::Environment;

use super::{DriverError, DriverOptions, DriverReason, app_in, replacement};

const VERSION: &str = "0.85.0";
const DOWNLOADS: &str = "https://github.com/trycua/cua/releases/download/cua-driver-rs-v0.85.0";
/// GitHub sends a download elsewhere once or twice
const MOVES: usize = 5;

/// The archive of the pinned version for a processor, what it and the program in it hash to. Change them with VERSION.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub archive: String,
    pub archive_sha256: String,
    pub program_sha256: String,
}

/// `arch`: `std::env::consts::ARCH`.
pub(super) fn release_for(arch: &str) -> Option<Release> {
    let (name, archive_sha256, program_sha256) = match arch {
        "aarch64" => ("arm64", "88d4c8f6171045948f8a67896ba61e52db949a586f45d9952456d53639704d9b", "95f900a27f79447684d10549370fae033d1f946fe75e6ed62c1871cebfd2dd11"),
        "x86_64" => ("x86_64", "995b04cb00c815bcf3b117065d49263c107fb0cef78aca9344df31aa250022ac", "34bc85d4466c70d23762182138d2b6eddbb8a749ce704c39a25f2a0011d42483"),
        _ => return None,
    };
    let archive = format!("cua-driver-rs-{VERSION}-darwin-{name}-cli.tar.gz");
    Some(Release { archive, archive_sha256: archive_sha256.to_owned(), program_sha256: program_sha256.to_owned() })
}

const INSTALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// to reach the server, the proxy and the handshakes included
const CONNECT: Duration = Duration::from_secs(30);
/// how long the server may say nothing
const SILENCE: Duration = Duration::from_secs(60);
/// far more than the archive holds
const LARGEST: usize = 200 * 1024 * 1024;
/// what the folders being unpacked into begin with
const STAGING: &str = ".install-";
/// what the driver of before left in the same folder
const LEFT_BY_PEEKABOO: [&str; 6] = ["node_modules", "package.json", "package-lock.json", "home", "config", "pictures"];

pub trait Download {
    /// The whole file at this https address.
    fn download<'a>(&'a self, url: &'a str) -> LocalBoxFuture<'a, Result<Vec<u8>, DriverError>>;
}

fn unreachable(why: impl std::fmt::Display) -> DriverError {
    DriverError::new(DriverReason::Network, format!("Cua Driver could not be downloaded: check the network, then try again. ({why})"))
}

fn failed(why: impl std::fmt::Display) -> DriverError {
    DriverError::new(DriverReason::Install, format!("Cua Driver could not be installed. {why}"))
}

/// The proxy to reach `host` through, as npm picks it; None to go straight there.
pub(super) fn proxy_of(environment: &Environment, host: &str) -> Option<String> {
    let value = |name: &str| environment.get(name).or_else(|| environment.get(&name.to_ascii_uppercase())).filter(|value| !value.is_empty());
    let around = value("no_proxy").is_some_and(|list| list.split([',', ' ']).any(|entry| goes_around(entry, host)));
    (!around).then(|| value("https_proxy").cloned()).flatten()
}

/// Whether an entry of NO_PROXY covers the host: `*`, its name or a domain above it.
fn goes_around(entry: &str, host: &str) -> bool {
    let name = entry.strip_suffix(":443").unwrap_or(entry);
    let name = name.trim_start_matches('*').trim_start_matches('.').to_ascii_lowercase();
    entry == "*" || (!name.is_empty() && (host == name || host.ends_with(&format!(".{name}"))))
}

pub(crate) trait Stream: AsyncRead + AsyncWrite + Unpin {}
impl<T: AsyncRead + AsyncWrite + Unpin> Stream for T {}
pub(crate) type Pipe = Box<dyn Stream>;

/// A user name or a password of the proxy's address, its `%xx` read.
fn decoded(part: &str) -> String {
    let form = format!("k={}", part.replace('+', "%2B").replace('&', "%26"));
    url::form_urlencoded::parse(form.as_bytes()).next().map(|(_, value)| value.into_owned()).unwrap_or_default()
}

/// Over the network.
pub struct Https {
    tls: TlsConnector,
    environment: Environment,
}

impl Https {
    /// `environment`: the server's, for the proxy and the extra authorities it names to Node and npm.
    pub fn new(environment: &Environment) -> Self {
        let mut roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        if let Some(file) = environment.get("NODE_EXTRA_CA_CERTS").filter(|file| !file.is_empty()) {
            // as Node does: a file that cannot be read is said and left aside
            match CertificateDer::pem_file_iter(file) {
                Ok(certificates) => {
                    roots.add_parsable_certificates(certificates.flatten());
                }
                Err(error) => eprintln!("Ignoring the extra certificates of {file}: {error}"),
            }
        }
        // ring, the one provider rustls is built with here, which it calls deprecated for having no post-quantum exchange
        #[allow(deprecated)]
        let config = ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
        Self { tls: TlsConnector::from(Arc::new(config)), environment: environment.clone() }
    }

    async fn secure(&self, host: &str, pipe: Pipe) -> io::Result<Pipe> {
        let name = ServerName::try_from(host.to_owned()).map_err(|_| io::Error::other("not a host name"))?;
        Ok(Box::new(self.tls.connect(name, pipe).await?))
    }

    /// A stream to `host`, TLS begun: straight, or through a tunnel the proxy opens.
    pub(crate) async fn connect(&self, host: &str, port: u16) -> io::Result<Pipe> {
        let Some(proxy) = proxy_of(&self.environment, host) else {
            return self.secure(host, Box::new(TcpStream::connect((host, port)).await?)).await;
        };
        let to = (host, port);
        // never around a proxy that was asked for, even one that cannot be read
        let unreadable = || io::Error::other("the address of the proxy (HTTPS_PROXY) is not an http or https one");
        let url = Url::parse(&proxy).ok().filter(|url| matches!(url.scheme(), "http" | "https")).ok_or_else(unreadable)?;
        let host = url.host_str().ok_or_else(unreadable)?.trim_matches(['[', ']']);
        let port = url.port_or_known_default().ok_or_else(unreadable)?;
        let mut pipe: Pipe = Box::new(TcpStream::connect((host, port)).await?);
        if url.scheme() == "https" {
            pipe = self.secure(host, pipe).await?;
        }
        let mut ask = format!("CONNECT {0}:{1} HTTP/1.1\r\nHost: {0}:{1}\r\n", to.0, to.1);
        if !url.username().is_empty() || url.password().is_some() {
            let credentials = format!("{}:{}", decoded(url.username()), decoded(url.password().unwrap_or_default()));
            ask += &format!("Proxy-Authorization: Basic {}\r\n", STANDARD.encode(credentials));
        }
        ask += "\r\n";
        pipe.write_all(ask.as_bytes()).await?;
        pipe.flush().await?;
        // byte by byte: what follows the head belongs to TLS
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") && head.len() < 8192 {
            head.push(pipe.read_u8().await?);
        }
        let head = String::from_utf8_lossy(&head);
        let status = head.split_whitespace().nth(1).unwrap_or_default();
        if status != "200" {
            return Err(io::Error::other(format!("the proxy answered {status}")));
        }
        self.secure(to.0, pipe).await
    }
}

/// What a server answered: the file, or where it is now.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Fetched {
    Body(Vec<u8>),
    Moved(String),
}

/// An https address, taken apart.
pub(super) fn address(url: &str) -> Result<(String, u16, String), DriverError> {
    let refused = || failed("The download was sent to an address that is not an https one.");
    let url = Url::parse(url).ok().filter(|url| url.scheme() == "https").ok_or_else(refused)?;
    let host = url.host_str().ok_or_else(refused)?.trim_matches(['[', ']']).to_owned();
    let path = url[url::Position::BeforePath..url::Position::AfterQuery].to_owned();
    Ok((host, url.port_or_known_default().ok_or_else(refused)?, path))
}

impl Download for Https {
    fn download<'a>(&'a self, url: &'a str) -> LocalBoxFuture<'a, Result<Vec<u8>, DriverError>> {
        Box::pin(async move {
            let mut url = url.to_owned();
            for _ in 0..MOVES {
                let (host, port, path) = address(&url)?;
                let stream = timeout(CONNECT, self.connect(&host, port)).await.map_err(|_| unreachable("no answer"))?.map_err(unreachable)?;
                match fetch(stream, &host, &path).await? {
                    Fetched::Body(body) => return Ok(body),
                    Fetched::Moved(to) => url = to,
                }
            }
            Err(failed("The download was sent from one address to another without end."))
        })
    }
}

/// One GET: the body of a 200, whole, or where a redirection points.
pub(super) async fn fetch<S: AsyncRead + AsyncWrite + Unpin + 'static>(stream: S, host: &str, path: &str) -> Result<Fetched, DriverError> {
    let silent = |_| unreachable("it stopped answering");
    let (mut sender, connection) = timeout(SILENCE, http1::handshake(TokioIo::new(stream))).await.map_err(silent)?.map_err(unreachable)?;
    // it ends with the answer
    tokio::task::spawn_local(connection);
    let request = hyper::Request::get(path).header(header::HOST, host).header(header::USER_AGENT, "atrium").body(Empty::<Bytes>::new()).map_err(failed)?;
    let mut response = timeout(SILENCE, sender.send_request(request)).await.map_err(silent)?.map_err(unreachable)?;
    let status = response.status();
    if status.is_redirection()
        && let Some(to) = response.headers().get(header::LOCATION).and_then(|to| to.to_str().ok())
    {
        return Ok(Fetched::Moved(to.to_owned()));
    }
    if status != hyper::StatusCode::OK {
        return Err(failed(format!("The server answered {}.", status.as_u16())));
    }
    let mut body = Vec::new();
    while let Some(frame) = timeout(SILENCE, response.body_mut().frame()).await.map_err(silent)? {
        if let Ok(data) = frame.map_err(unreachable)?.into_data() {
            if body.len() + data.len() > LARGEST {
                return Err(failed("The server sent more than the archive holds."));
            }
            body.extend_from_slice(&data);
        }
    }
    Ok(Fetched::Body(body))
}

pub(super) fn program_in(folder: &Path) -> PathBuf {
    program_of(&app_in(folder))
}

fn program_of(app: &Path) -> PathBuf {
    app.join("CuaDriver.app").join("Contents").join("MacOS").join("cua-driver")
}

fn hex(hash: &[u8]) -> String {
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hashed(file: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut file = std::fs::File::open(file)?;
    let mut piece = vec![0; 64 * 1024];
    loop {
        let read = io::Read::read(&mut file, &mut piece)?;
        if read == 0 {
            return Ok(hex(&hash.finalize()));
        }
        hash.update(&piece[..read]);
    }
}

async fn program_sha256(program: PathBuf) -> Option<String> {
    tokio::task::spawn_blocking(move || hashed(&program).ok()).await.ok().flatten()
}

fn not_expected(said: &str) -> DriverError {
    DriverError::new(DriverReason::Checksum, said)
}

/// Why the installed program may not be run, if it may not.
pub(super) async fn fit(folder: &Path, release: Option<&Release>) -> Result<(), DriverError> {
    let Some(found) = program_sha256(program_in(folder)).await else { return Err(DriverError::new(DriverReason::Install, "Cua Driver is not installed.")) };
    if release.is_some_and(|release| release.program_sha256 == found) {
        return Ok(());
    }
    Err(not_expected(&format!("The installed program is not the expected one of Cua Driver {VERSION}: it was not started.")))
}

pub async fn driver_installed(folder: &Path, options: &DriverOptions) -> bool {
    replacement(&options.env, &[]).is_some() || fit(folder, options.release.as_ref()).await.is_ok()
}

/// Unpacks the archive aside, checks the program, and only then puts it where it runs from.
async fn put(folder: &Path, archive: &[u8], release: &Release) -> Result<(), DriverError> {
    let mut own = std::fs::DirBuilder::new();
    own.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut own, 0o700);
    own.create(folder).map_err(failed)?;
    // what an install cut short by the server stopping left, and what the driver of before did
    for entry in std::fs::read_dir(folder).map_err(failed)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(STAGING) || LEFT_BY_PEEKABOO.contains(&name.as_str()) {
            let _ = std::fs::remove_dir_all(entry.path()).or_else(|_| std::fs::remove_file(entry.path()));
        }
    }
    // removed when dropped, whatever happens
    let aside = tempfile::Builder::new().prefix(STAGING).tempdir_in(folder).map_err(failed)?;
    let (file, app) = (aside.path().join("release.tar.gz"), aside.path().join("app"));
    std::fs::write(&file, archive).map_err(failed)?;
    own.create(&app).map_err(failed)?;
    // macOS's own tar keeps what a signed app holds
    let mut tar = Command::new("/usr/bin/tar");
    tar.arg("-xzf").arg(&file).arg("-C").arg(&app).args(["--strip-components", "1"]).stdin(Stdio::null()).kill_on_drop(true);
    let output = tar.output().await.map_err(failed)?;
    if !output.status.success() {
        return Err(failed(String::from_utf8_lossy(&output.stderr).trim()));
    }
    if program_sha256(program_of(&app)).await.as_deref() != Some(release.program_sha256.as_str()) {
        return Err(not_expected(&format!("The downloaded program is not the expected one of Cua Driver {VERSION}: it was not installed.")));
    }
    let to = app_in(folder);
    if to.exists() {
        std::fs::remove_dir_all(&to).map_err(failed)?;
    }
    std::fs::rename(&app, &to).map_err(failed)
}

/// Downloads the pinned release into `folder`, with nothing of it run, and checks it. Only from a click of the user.
pub async fn install_driver(folder: &Path, options: &DriverOptions) -> Result<(), DriverError> {
    if replacement(&options.env, &[]).is_some() {
        return Ok(());
    }
    let Some(release) = &options.release else { return Err(failed(format!("Cua Driver has no program for {}.", std::env::consts::ARCH))) };
    let url = format!("{DOWNLOADS}/{}", release.archive);
    let archive = timeout(INSTALL_TIMEOUT, options.download.download(&url)).await.map_err(|_| unreachable("it took too long"))??;
    if hex(&Sha256::digest(&archive)) != release.archive_sha256 {
        return Err(not_expected(&format!("The download is not the expected one of Cua Driver {VERSION}: it was not installed.")));
    }
    put(folder, &archive, release).await
}
