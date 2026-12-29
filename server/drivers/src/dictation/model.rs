//! The dictation's model, downloaded at the user's click and kept in OFFICE_DIR/dictation/: a fixed revision, each file
//! checked by its SHA-256 before it serves. A download cut short goes on from where it stopped.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::future::LocalBoxFuture;
use http_body_util::{BodyExt, Empty};
use hyper::client::conn::http1;
use hyper::header;
use hyper_util::rt::TokioIo;
use sha2::{Digest, Sha256};
use tokio::time::{sleep, timeout};
use url::Url;

use crate::base::environment::Environment;
use crate::computer::driver::{Https, Pipe};

const REVISION: &str = "4b0343cafa24552cee726dedd0c36d7aaf97d87d";
const SOURCE: &str = "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8/resolve";
const STALLED: Duration = Duration::from_secs(60);
const ATTEMPTS: u32 = 3;
const RETRY: Duration = Duration::from_millis(1500);
const MOVES: u32 = 10;

#[derive(Debug, Clone, Copy)]
pub struct ModelFile {
    pub name: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

pub const MODEL_FILES: [ModelFile; 4] = [
    ModelFile { name: "tokens.txt", size: 93_939, sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d" },
    ModelFile { name: "joiner.int8.onnx", size: 6_355_277, sha256: "8a71aaccfdba3d451775507a889afd2257d2e754463fd81095a8c8f290f924c2" },
    ModelFile { name: "decoder.int8.onnx", size: 11_845_274, sha256: "1fab98fe6c12aded87d2da66272cc9e148d0a0044ce3850a12fe56302ec4a922" },
    ModelFile { name: "encoder.int8.onnx", size: 653_312_951, sha256: "11c856ea0e80397aeff33bdb14ff80e7adf67d331da1797626a9c57b16aa1250" },
];

/// Why the model is not there: the pages say each in their words.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    Network(String),
    Disk(String),
    Damaged(String),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::Network(said) | Self::Disk(said) | Self::Damaged(said)) = self;
        f.write_str(said)
    }
}

fn on_disk(error: io::Error) -> Problem {
    Problem::Disk(error.to_string())
}

/// Told how many bytes of the whole model are there.
pub type Progress = Rc<dyn Fn(u64)>;

/// What the dictation asks of the place its model is kept.
pub trait Store {
    fn ready(&self) -> bool;
    fn total(&self) -> u64;
    fn install(self: Rc<Self>, progress: Progress) -> LocalBoxFuture<'static, Result<(), Problem>>;
}

/// A stream to the server of this address.
pub(crate) type Connect = Rc<dyn Fn(Url) -> LocalBoxFuture<'static, io::Result<Pipe>>>;

/// Over the network, TLS only, through the proxy the environment names.
pub(crate) fn over_https(environment: &Environment) -> Connect {
    let https = Rc::new(Https::new(environment));
    Rc::new(move |url: Url| {
        let https = https.clone();
        Box::pin(async move {
            let refused = || io::Error::other("not an https address");
            let host = url.host_str().filter(|_| url.scheme() == "https").ok_or_else(refused)?.trim_matches(['[', ']']);
            https.connect(host, url.port_or_known_default().ok_or_else(refused)?).await
        })
    })
}

pub struct ModelStore {
    pub folder: PathBuf,
    files: Vec<ModelFile>,
    source: String,
    connect: Connect,
    retry: Duration,
}

fn size_of(file: &Path) -> u64 {
    fs::metadata(file).map_or(0, |found| found.len())
}

fn sha256_of(file: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut file = fs::File::open(file)?;
    let mut piece = vec![0; 64 * 1024];
    loop {
        let read = file.read(&mut piece)?;
        if read == 0 {
            return Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect());
        }
        hash.update(&piece[..read]);
    }
}

fn open_part(part: &Path, resumed: bool) -> io::Result<fs::File> {
    let mut open = fs::OpenOptions::new();
    open.create(true).write(true).append(resumed).truncate(!resumed);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    open.open(part)
}

impl ModelStore {
    /// The model Snowkite uses, in `folder`.
    pub fn new(folder: PathBuf, environment: &Environment) -> Self {
        Self::of(folder, MODEL_FILES.to_vec(), format!("{SOURCE}/{REVISION}"), over_https(environment), RETRY)
    }

    pub(crate) fn of(folder: PathBuf, files: Vec<ModelFile>, source: String, connect: Connect, retry: Duration) -> Self {
        Self { folder, files, source, connect, retry }
    }

    fn has(&self, file: &ModelFile) -> bool {
        size_of(&self.folder.join(file.name)) == file.size
    }

    async fn obtain(&self, file: &ModelFile, progress: impl Fn(u64)) -> Result<(), Problem> {
        let target = self.folder.join(file.name);
        let part = self.folder.join(format!("{}.part", file.name));
        if size_of(&part) > file.size {
            fs::remove_file(&part).map_err(on_disk)?;
        }
        if size_of(&part) < file.size {
            let mut attempt = 1;
            while let Err(problem) = self.download(file, &part, &progress).await {
                if attempt == ATTEMPTS || !matches!(problem, Problem::Network(_)) {
                    return Err(problem);
                }
                sleep(self.retry * attempt).await;
                attempt += 1;
            }
        }
        let read = part.clone();
        let found = tokio::task::spawn_blocking(move || sha256_of(&read)).await.map_err(|error| Problem::Disk(error.to_string()))?.map_err(on_disk)?;
        if found != file.sha256 {
            let _ = fs::remove_file(&part);
            return Err(Problem::Damaged(format!("{} is not the expected file", file.name)));
        }
        fs::rename(&part, &target).map_err(on_disk)
    }

    /// One attempt: what is already in `part` is asked for no more.
    async fn download(&self, file: &ModelFile, part: &Path, progress: &impl Fn(u64)) -> Result<(), Problem> {
        let unreachable = |why: String| Problem::Network(format!("{} could not be downloaded. {why}", file.name));
        let silent = || unreachable("It stopped answering.".to_owned());
        let kept = size_of(part);
        let mut url = Url::parse(&format!("{}/{}", self.source, file.name)).map_err(|error| unreachable(error.to_string()))?;
        for _ in 0..MOVES {
            let stream = timeout(STALLED, (self.connect)(url.clone())).await.map_err(|_| silent())?.map_err(|error| unreachable(error.to_string()))?;
            let (mut sender, connection) = timeout(STALLED, http1::handshake(TokioIo::new(stream))).await.map_err(|_| silent())?.map_err(|error| unreachable(error.to_string()))?;
            tokio::task::spawn_local(connection);
            let host = url[url::Position::BeforeHost..url::Position::AfterPort].to_owned();
            let mut request = hyper::Request::get(&url[url::Position::BeforePath..url::Position::AfterQuery]).header(header::HOST, host).header(header::USER_AGENT, "snowkite");
            if kept > 0 {
                request = request.header(header::RANGE, format!("bytes={kept}-"));
            }
            let request = request.body(Empty::<Bytes>::new()).map_err(|error| unreachable(error.to_string()))?;
            let mut response = timeout(STALLED, sender.send_request(request)).await.map_err(|_| silent())?.map_err(|error| unreachable(error.to_string()))?;
            let status = response.status();
            if status.is_redirection() {
                let to = response.headers().get(header::LOCATION).and_then(|to| to.to_str().ok()).and_then(|to| url.join(to).ok());
                url = to.ok_or_else(|| unreachable(format!("{}", status.as_u16())))?;
                continue;
            }
            if !status.is_success() {
                return Err(unreachable(format!("The server answered {}.", status.as_u16())));
            }
            let resumed = kept > 0 && status == hyper::StatusCode::PARTIAL_CONTENT;
            let mut received = if resumed { kept } else { 0 };
            let mut into = open_part(part, resumed).map_err(on_disk)?;
            progress(received);
            while let Some(frame) = timeout(STALLED, response.body_mut().frame()).await.map_err(|_| silent())? {
                let Ok(data) = frame.map_err(|error| unreachable(error.to_string()))?.into_data() else { continue };
                received += data.len() as u64;
                if received > file.size {
                    drop(into);
                    let _ = fs::remove_file(part);
                    return Err(Problem::Damaged(format!("{} is longer than expected", file.name)));
                }
                into.write_all(&data).map_err(on_disk)?;
                progress(received);
            }
            return if size_of(part) == file.size { Ok(()) } else { Err(unreachable("It ended too soon.".to_owned())) };
        }
        Err(unreachable("It was sent from one address to another without end.".to_owned()))
    }
}

impl Store for ModelStore {
    fn ready(&self) -> bool {
        self.files.iter().all(|file| self.has(file))
    }

    fn total(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    fn install(self: Rc<Self>, progress: Progress) -> LocalBoxFuture<'static, Result<(), Problem>> {
        Box::pin(async move {
            let mut own = fs::DirBuilder::new();
            own.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut own, 0o700);
            own.create(&self.folder).map_err(on_disk)?;
            let mut before = 0;
            for file in &self.files {
                if !self.has(file) {
                    self.obtain(file, |received| progress(before + received)).await?;
                }
                before += file.size;
                progress(before);
            }
            Ok(())
        })
    }
}
