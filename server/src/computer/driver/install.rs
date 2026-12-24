//! Downloading the pinned version from the npm registry, checking it and unpacking it. npm did this until now, and what
//! it did without saying is kept: the archive is checked before it is opened, nothing of the package is run, and the
//! proxy and the extra authorities of the environment are used.

use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use bytes::Bytes;
use flate2::read::GzDecoder;
use futures_util::future::LocalBoxFuture;
use http_body_util::{BodyExt, Empty};
use hyper::{client::conn::http1, header};
use hyper_util::rt::TokioIo;
use sha2::{Digest, Sha256, Sha512};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, pem::PemObject};
use tokio_rustls::rustls::{ClientConfig, RootCertStore};
use url::Url;

use crate::base::environment::Environment;

use super::{DriverError, DriverOptions, DriverReason};

const PACKAGE: &str = "@steipete/peekaboo";
const VERSION: &str = "4.11.0";
const HOST: &str = "registry.npmjs.org";
/// of the `peekaboo` program in the package of this version: change it, the next one and VERSION together
pub(super) const SHA256: &str = "20c551b8bb5c7a0d09643143ef94f8a627c0b927646413c07ec236de3f6800e8";
/// of the archive of this version, as `dist.integrity` of the registry says it, without its `sha512-`
pub(super) const INTEGRITY: &str = "y4dZFVdYY03t+WTSmr1mmvbxXjn5DCrUD7UaezayGq62Zw86oxighY7Rx+lnD7S8F87LD2Byux44cQ0GcBoy3g==";

const INSTALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// to reach the registry, the proxy and the handshakes included
const CONNECT: Duration = Duration::from_secs(30);
/// how long the registry may say nothing
const SILENCE: Duration = Duration::from_secs(60);
/// the archive is 36 MB
const LARGEST: usize = 200 * 1024 * 1024;
/// what the folders being unpacked into begin with
const STAGING: &str = ".install-";

pub trait Registry {
    /// The archive of the pinned version.
    fn archive(&self) -> LocalBoxFuture<'_, Result<Vec<u8>, DriverError>>;
}

fn unreachable(why: impl std::fmt::Display) -> DriverError {
    DriverError::new(DriverReason::Network, format!("Peekaboo could not be downloaded: check the network, then try again. ({why})"))
}

fn failed(why: impl std::fmt::Display) -> DriverError {
    DriverError::new(DriverReason::Install, format!("Peekaboo could not be installed. {why}"))
}

/// The proxy to reach the registry through, as npm picks it; None to go straight there.
pub(super) fn proxy_of(environment: &Environment) -> Option<String> {
    let value = |name: &str| environment.get(name).or_else(|| environment.get(&name.to_ascii_uppercase())).filter(|value| !value.is_empty());
    let around = value("no_proxy").is_some_and(|list| list.split([',', ' ']).any(goes_around));
    (!around).then(|| value("https_proxy").cloned()).flatten()
}

/// Whether an entry of NO_PROXY covers the registry: `*`, its name or a domain above it.
fn goes_around(entry: &str) -> bool {
    let name = entry.strip_suffix(":443").unwrap_or(entry);
    let name = name.trim_start_matches('*').trim_start_matches('.').to_ascii_lowercase();
    entry == "*" || (!name.is_empty() && (HOST == name || HOST.ends_with(&format!(".{name}"))))
}

trait Stream: AsyncRead + AsyncWrite + Unpin {}
impl<T: AsyncRead + AsyncWrite + Unpin> Stream for T {}
type Pipe = Box<dyn Stream>;

/// A user name or a password of the proxy's address, its `%xx` read.
fn decoded(part: &str) -> String {
    let form = format!("k={}", part.replace('+', "%2B").replace('&', "%26"));
    url::form_urlencoded::parse(form.as_bytes()).next().map(|(_, value)| value.into_owned()).unwrap_or_default()
}

/// The registry over the network.
pub struct Https {
    tls: TlsConnector,
    proxy: Option<String>,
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
        Self { tls: TlsConnector::from(Arc::new(config)), proxy: proxy_of(environment) }
    }

    async fn secure(&self, host: &str, pipe: Pipe) -> io::Result<Pipe> {
        let name = ServerName::try_from(host.to_owned()).map_err(|_| io::Error::other("not a host name"))?;
        Ok(Box::new(self.tls.connect(name, pipe).await?))
    }

    /// A stream to the registry, TLS begun: straight, or through a tunnel the proxy opens.
    async fn connect(&self) -> io::Result<Pipe> {
        let Some(proxy) = &self.proxy else {
            return self.secure(HOST, Box::new(TcpStream::connect((HOST, 443)).await?)).await;
        };
        // never around a proxy that was asked for, even one that cannot be read
        let unreadable = || io::Error::other("the address of the proxy (HTTPS_PROXY) is not an http or https one");
        let url = Url::parse(proxy).ok().filter(|url| matches!(url.scheme(), "http" | "https")).ok_or_else(unreadable)?;
        let host = url.host_str().ok_or_else(unreadable)?.trim_matches(['[', ']']);
        let port = url.port_or_known_default().ok_or_else(unreadable)?;
        let mut pipe: Pipe = Box::new(TcpStream::connect((host, port)).await?);
        if url.scheme() == "https" {
            pipe = self.secure(host, pipe).await?;
        }
        let mut ask = format!("CONNECT {HOST}:443 HTTP/1.1\r\nHost: {HOST}:443\r\n");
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
        self.secure(HOST, pipe).await
    }
}

impl Registry for Https {
    fn archive(&self) -> LocalBoxFuture<'_, Result<Vec<u8>, DriverError>> {
        Box::pin(async {
            let stream = timeout(CONNECT, self.connect()).await.map_err(|_| unreachable("no answer"))?.map_err(unreachable)?;
            let name = PACKAGE.split('/').next_back().unwrap_or(PACKAGE);
            fetch(stream, HOST, &format!("/{PACKAGE}/-/{name}-{VERSION}.tgz")).await
        })
    }
}

/// One GET: the body of a 200, whole. No redirection is followed: the registry serves its archives itself.
pub(super) async fn fetch<S: AsyncRead + AsyncWrite + Unpin + 'static>(stream: S, host: &str, path: &str) -> Result<Vec<u8>, DriverError> {
    let silent = |_| unreachable("it stopped answering");
    let (mut sender, connection) = timeout(SILENCE, http1::handshake(TokioIo::new(stream))).await.map_err(silent)?.map_err(unreachable)?;
    // it ends with the answer
    tokio::task::spawn_local(connection);
    let request = hyper::Request::get(path).header(header::HOST, host).header(header::USER_AGENT, "atrium").body(Empty::<Bytes>::new()).map_err(failed)?;
    let mut response = timeout(SILENCE, sender.send_request(request)).await.map_err(silent)?.map_err(unreachable)?;
    if response.status() != hyper::StatusCode::OK {
        return Err(failed(format!("The npm registry answered {}.", response.status().as_u16())));
    }
    let mut body = Vec::new();
    while let Some(frame) = timeout(SILENCE, response.body_mut().frame()).await.map_err(silent)? {
        if let Ok(data) = frame.map_err(unreachable)?.into_data() {
            if body.len() + data.len() > LARGEST {
                return Err(failed("The npm registry sent more than the archive holds."));
            }
            body.extend_from_slice(&data);
        }
    }
    Ok(body)
}

pub(super) fn program_in(folder: &Path) -> PathBuf {
    package_in(folder).join("peekaboo")
}

/// Where npm put the package, and where it still goes.
fn package_in(folder: &Path) -> PathBuf {
    folder.join("node_modules").join("@steipete").join("peekaboo")
}

fn hashed(file: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut file = std::fs::File::open(file)?;
    let mut piece = vec![0; 64 * 1024];
    loop {
        let read = io::Read::read(&mut file, &mut piece)?;
        if read == 0 {
            return Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect());
        }
        hash.update(&piece[..read]);
    }
}

/// Why the installed program may not be run, if it may not.
pub(super) async fn fit(folder: &Path, sha256: &str) -> Result<(), DriverError> {
    let program = program_in(folder);
    match tokio::task::spawn_blocking(move || hashed(&program)).await {
        Ok(Ok(found)) if found == sha256 => Ok(()),
        Ok(Ok(_)) => Err(DriverError::new(DriverReason::Checksum, format!("The installed program is not the expected one of Peekaboo {VERSION}: it was not started."))),
        _ => Err(DriverError::new(DriverReason::Install, "Peekaboo is not installed.")),
    }
}

pub async fn driver_installed(folder: &Path, options: &DriverOptions) -> bool {
    super::replacement(&options.env, &[]).is_some() || fit(folder, &options.sha256).await.is_ok()
}

/// The archive's files under `to`. Plain files and folders under `package/` only: anything else, and nothing is kept.
fn unpack(archive: &[u8], to: &Path) -> Result<(), DriverError> {
    let refused = || failed("The archive holds what may not be unpacked.");
    let mut entries = tar::Archive::new(GzDecoder::new(archive));
    for entry in entries.entries().map_err(failed)? {
        let mut entry = entry.map_err(failed)?;
        let path = entry.path().map_err(failed)?.into_owned();
        let inner = path.strip_prefix("package").ok().filter(|inner| inner.components().all(|part| matches!(part, Component::Normal(_)))).ok_or_else(refused)?;
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            std::fs::create_dir_all(to.join(inner)).map_err(failed)?;
            continue;
        }
        if !kind.is_file() || inner.as_os_str().is_empty() {
            return Err(refused());
        }
        let file = to.join(inner);
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder).map_err(failed)?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, if entry.header().mode().map_err(failed)? & 0o111 == 0 { 0o644 } else { 0o755 });
        let mut written = options.open(&file).map_err(failed)?;
        io::copy(&mut entry, &mut written).map_err(failed)?;
    }
    Ok(())
}

/// Checks the archive, unpacks it aside, checks the program, and only then puts it where it runs from.
fn put(folder: &Path, archive: &[u8], integrity: &str, sha256: &str) -> Result<(), DriverError> {
    let unexpected = |what| DriverError::new(DriverReason::Checksum, format!("The downloaded {what} is not the expected one of Peekaboo {VERSION}: nothing was installed."));
    if STANDARD.encode(Sha512::digest(archive)) != integrity {
        return Err(unexpected("archive"));
    }
    // removed when dropped, whatever happens
    let aside = tempfile::Builder::new().prefix(STAGING).tempdir_in(folder).map_err(failed)?;
    unpack(archive, aside.path())?;
    if hashed(&aside.path().join("peekaboo")).map_err(failed)? != sha256 {
        return Err(unexpected("program"));
    }
    let old = folder.join("node_modules");
    if old.exists() {
        std::fs::remove_dir_all(&old).map_err(failed)?;
    }
    let to = package_in(folder);
    std::fs::create_dir_all(to.parent().unwrap_or(folder)).map_err(failed)?;
    std::fs::rename(aside.path(), &to).map_err(failed)
}

/// Downloads the pinned version into `folder`, with nothing of it run, and checks it. Only from a click of the user.
pub async fn install_driver(folder: &Path, options: &DriverOptions) -> Result<(), DriverError> {
    if super::replacement(&options.env, &[]).is_some() {
        return Ok(());
    }
    let mut own = std::fs::DirBuilder::new();
    own.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut own, 0o700);
    own.create(folder).map_err(failed)?;
    // what an install cut short by the server stopping left
    for entry in std::fs::read_dir(folder).map_err(failed)?.flatten() {
        if entry.file_name().to_string_lossy().starts_with(STAGING) {
            std::fs::remove_dir_all(entry.path()).map_err(failed)?;
        }
    }
    let archive = timeout(INSTALL_TIMEOUT, options.registry.archive()).await.map_err(|_| unreachable("it took too long"))??;
    let (folder, integrity, sha256) = (folder.to_owned(), options.integrity.clone(), options.sha256.clone());
    tokio::task::spawn_blocking(move || put(&folder, &archive, &integrity, &sha256)).await.map_err(failed)?
}
