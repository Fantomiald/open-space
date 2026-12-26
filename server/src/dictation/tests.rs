//! The tests of main's `dictation.test.ts`: the model's download, then when the process is started and stopped.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::spawn_local;
use tokio::time::sleep;

use super::model::{Connect, ModelFile, ModelStore, Problem, Progress, Store};
use super::*;
use crate::computer::driver::Pipe;
use crate::sessions::session::core::tests::local;
use crate::simulators::host::Gone;

fn content() -> Vec<u8> {
    "0123456789".repeat(100).into_bytes()
}

#[derive(Default)]
struct Served {
    body: RefCell<Vec<u8>>,
    failures: Cell<u32>,
    ranges: RefCell<Vec<Option<String>>>,
}

/// A server of files on this computer, answering one request per connection; its address.
async fn serve(served: Rc<Served>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    spawn_local(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let served = served.clone();
            spawn_local(async move {
                let mut asked = Vec::new();
                while !asked.windows(4).any(|end| end == b"\r\n\r\n") {
                    let mut piece = [0; 1024];
                    let Ok(read @ 1..) = stream.read(&mut piece).await else { return };
                    asked.extend_from_slice(&piece[..read]);
                }
                let asked = String::from_utf8_lossy(&asked).into_owned();
                let range = asked.lines().find_map(|line| line.strip_prefix("range: ")).map(str::to_owned);
                served.ranges.borrow_mut().push(range.clone());
                if asked.starts_with("POST ") {
                    let said = served.body.borrow().clone();
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", said.len());
                    let _ = stream.write_all(&[head.as_bytes(), &said].concat()).await;
                    let _ = stream.shutdown().await;
                    return;
                }
                if served.failures.get() > 0 {
                    served.failures.set(served.failures.get() - 1);
                    let _ = stream.write_all(b"HTTP/1.1 500 Oh\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                    return;
                }
                let from: usize = range.as_deref().and_then(|range| range.strip_prefix("bytes=")?.strip_suffix('-')?.parse().ok()).unwrap_or(0);
                let body = served.body.borrow()[from..].to_vec();
                let status = if from > 0 { "206 Partial Content" } else { "200 OK" };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(&[head.as_bytes(), &body].concat()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    address
}

fn plain() -> Connect {
    Rc::new(|url| {
        async move {
            let stream = TcpStream::connect((url.host_str().unwrap(), url.port().unwrap())).await?;
            Ok(Box::new(stream) as Pipe)
        }
        .boxed_local()
    })
}

struct Models {
    folder: tempfile::TempDir,
    served: Rc<Served>,
    source: String,
    made: Cell<u32>,
}

async fn models() -> Models {
    let served = Rc::new(Served { body: RefCell::new(content()), ..Served::default() });
    let source = serve(served.clone()).await;
    Models { folder: tempfile::tempdir().unwrap(), served, source, made: Cell::new(0) }
}

impl Models {
    fn store(&self) -> Rc<ModelStore> {
        let sha256: String = Sha256::digest(content()).iter().map(|byte| format!("{byte:02x}")).collect();
        let file = ModelFile { name: "encoder.onnx", size: content().len() as u64, sha256: sha256.leak() };
        self.made.set(self.made.get() + 1);
        let folder = self.folder.path().join(format!("model-{}", self.made.get()));
        Rc::new(ModelStore::of(folder, vec![file], self.source.clone(), plain(), Duration::from_millis(1)))
    }
}

async fn install(store: &Rc<ModelStore>) -> Result<(), Problem> {
    store.clone().install(Rc::new(|_| {})).await
}

#[tokio::test]
async fn the_model_is_downloaded_once_and_told_as_it_comes() {
    local(async {
        let models = models().await;
        let store = models.store();
        assert!(!store.ready());
        let told: Rc<RefCell<Vec<u64>>> = Rc::default();
        let heard = told.clone();
        store.clone().install(Rc::new(move |received| heard.borrow_mut().push(received))).await.unwrap();
        assert!(store.ready());
        assert_eq!(told.borrow().last(), Some(&store.total()));
        assert_eq!(std::fs::read(store.folder.join("encoder.onnx")).unwrap(), content());
        install(&store).await.unwrap();
        assert_eq!(models.served.ranges.borrow().len(), 1);
    })
    .await;
}

#[tokio::test]
async fn a_download_goes_on_from_where_it_stopped() {
    local(async {
        let models = models().await;
        let store = models.store();
        std::fs::create_dir_all(&store.folder).unwrap();
        std::fs::write(store.folder.join("encoder.onnx.part"), &content()[..400]).unwrap();
        install(&store).await.unwrap();
        assert_eq!(models.served.ranges.borrow().last(), Some(&Some("bytes=400-".to_owned())));
        assert!(store.ready());
    })
    .await;
}

#[tokio::test]
async fn tries_again_after_a_passing_failure_and_says_it_is_the_network_when_it_lasts() {
    local(async {
        let models = models().await;
        models.served.failures.set(2);
        let store = models.store();
        install(&store).await.unwrap();
        assert!(store.ready());
        models.served.failures.set(3);
        assert!(matches!(install(&models.store()).await, Err(Problem::Network(_))));
    })
    .await;
}

#[tokio::test]
async fn refuses_a_file_that_is_not_the_expected_one_and_keeps_none_of_it() {
    local(async {
        let models = models().await;
        for other in [vec![b'x'; content().len()], [content(), content()].concat()] {
            *models.served.body.borrow_mut() = other;
            let store = models.store();
            assert!(matches!(install(&store).await, Err(Problem::Damaged(_))));
            assert!(!store.ready());
            assert!(!store.folder.join("encoder.onnx.part").exists());
        }
    })
    .await;
}

struct FakeHost {
    address: String,
    started: Cell<u32>,
    stopped: Cell<u32>,
    gone: RefCell<Option<Gone>>,
}

impl Host for FakeHost {
    fn start(&self, on_gone: Gone) -> LocalBoxFuture<'static, Result<String, String>> {
        self.started.set(self.started.get() + 1);
        *self.gone.borrow_mut() = Some(on_gone);
        let address = self.address.clone();
        async move { Ok(address) }.boxed_local()
    }
    fn stop(&self) {
        self.stopped.set(self.stopped.get() + 1);
    }
}

struct FakeStore {
    ready: Cell<bool>,
    fails: RefCell<Option<tokio::sync::oneshot::Receiver<Problem>>>,
}

impl Store for FakeStore {
    fn ready(&self) -> bool {
        self.ready.get()
    }
    fn total(&self) -> u64 {
        10
    }
    fn install(self: Rc<Self>, progress: Progress) -> LocalBoxFuture<'static, Result<(), Problem>> {
        progress(4);
        let fails = self.fails.borrow_mut().take().expect("installed once");
        async move { Err(fails.await.expect("told why")) }.boxed_local()
    }
}

fn dictation(store: Rc<FakeStore>, address: &str, idle: Duration) -> (Rc<FakeHost>, Rc<Dictation>) {
    let host = Rc::new(FakeHost { address: format!("{address}/hear"), started: Cell::new(0), stopped: Cell::new(0), gone: RefCell::default() });
    (host.clone(), Dictation::new(store, host, Box::new(|_| {}), idle))
}

#[tokio::test]
async fn starts_its_process_once_again_after_a_crash_and_stops_it_when_nobody_talks() {
    local(async {
        let models = models().await;
        *models.served.body.borrow_mut() = br#"{"text":"bonjour"}"#.to_vec();
        let store = Rc::new(FakeStore { ready: Cell::new(true), fails: RefCell::default() });
        let (host, dictation) = dictation(store, &models.source, Duration::from_millis(40));
        assert_eq!(dictation.hear(b"ab".to_vec(), 16_000).await, Ok("bonjour".to_owned()));
        dictation.hear(b"ab".to_vec(), 16_000).await.unwrap();
        assert_eq!(host.started.get(), 1);
        let gone = host.gone.borrow_mut().take().unwrap();
        gone();
        dictation.hear(b"ab".to_vec(), 16_000).await.unwrap();
        assert_eq!(host.started.get(), 2);
        for _ in 0..200 {
            if host.stopped.get() == 1 {
                break;
            }
            sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(host.stopped.get(), 1);
        dictation.stop();
    })
    .await;
}

#[tokio::test]
async fn hears_nothing_without_its_model_and_says_how_its_installation_goes() {
    local(async {
        let (fail, fails) = tokio::sync::oneshot::channel();
        let store = Rc::new(FakeStore { ready: Cell::new(false), fails: RefCell::new(Some(fails)) });
        let (host, dictation) = dictation(store, "http://127.0.0.1:1", IDLE);
        assert_eq!(dictation.hear(b"ab".to_vec(), 16_000).await, Err(HearError::Missing));
        dictation.warm();
        assert_eq!(host.started.get(), 0);
        dictation.install();
        assert_eq!(dictation.status(true, true), DictationModel::Installing { total: Num(10.0), can_install: true, received: Num(4.0) });
        fail.send(Problem::Disk("full".to_owned())).unwrap();
        for _ in 0..200 {
            if matches!(dictation.status(true, true), DictationModel::Missing { .. }) {
                break;
            }
            sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(dictation.status(false, true), DictationModel::Missing { total: Num(10.0), can_install: false, problem: Some(DictationProblem::Disk) });
    })
    .await;
}

#[test]
fn gives_its_process_none_of_the_users_keys() {
    let source = [("PATH", "/bin"), ("GH_TOKEN", "x"), ("NODE_OPTIONS", "--import x")].map(|(name, value)| (name.to_owned(), value.to_owned()));
    let given = host_environment(&source.into_iter().collect(), std::path::Path::new("/model"));
    assert_eq!(given, [("PATH".to_owned(), "/bin".to_owned()), ("DICTATION_MODEL".to_owned(), "/model".to_owned())]);
}

#[tokio::test]
async fn cannot_run_on_a_computer_with_no_node_and_no_app() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let env = Environment::from([("PATH".to_owned(), folder.path().to_string_lossy().into_owned())]);
        let needs_node = || "needs Node".to_owned();
        let host = Rc::new(NodeHost::new(folder.path().join("host.mjs"), env, folder.path().to_owned(), Vec::new(), Vec::new(), needs_node));
        let said = Rc::new(RefCell::new(Vec::new()));
        let told = said.clone();
        // with its model installed: it still hears nothing, and says why rather than that it failed
        let store = Rc::new(FakeStore { ready: Cell::new(true), fails: RefCell::default() });
        let dictation = Dictation::new(store, host, Box::new(move |why| told.borrow_mut().push(why.to_owned())), IDLE);
        assert!(!dictation.runs_here().await);
        assert_eq!(dictation.status(false, false), DictationModel::Missing { total: Num(10.0), can_install: false, problem: Some(DictationProblem::Node) });
        assert_eq!(*said.borrow(), ["dictation: needs Node"]);
    })
    .await;
}
