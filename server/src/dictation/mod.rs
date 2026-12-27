//! What is dictated, heard on this computer: a model installed at the user's click (model.rs), and a process of its own
//! that hears with it (native/package/dictation-host.mjs, sherpa-onnx inside), started when the microphone is opened and stopped
//! once nobody talks.

pub mod model;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use bytes::Bytes;
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, Shared};
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1;
use hyper::header;
use hyper_util::rt::TokioIo;
use shared::lists::dictation::speech_type;
use shared::types::{DictationModel, DictationProblem, Num};
use tokio::task::{AbortHandle, spawn_local};
use tokio::time::timeout;
use url::Url;

use crate::base::json::{self, Value};
use crate::base::{environment::Environment, net};
use crate::i18n::st;
use crate::simulators::host::{Host, NodeHost};
use model::{Problem, Store};

const START: Duration = Duration::from_secs(60);
const HEAR: Duration = Duration::from_secs(120);
pub const IDLE: Duration = Duration::from_secs(5 * 60);
/// what the model variable is named for the process (native/package/dictation-host.mjs)
pub const MODEL_VARIABLE: &str = "DICTATION_MODEL";

/// Why a recording was not heard.
#[derive(Debug, PartialEq)]
pub enum HearError {
    /// the model is not installed
    Missing,
    Failed(String),
}

/// What the HTTP server asks of the dictation.
pub trait Dictates {
    /// `runs_here`: as [`Self::runs_here`] just said. What cannot run is told as such, its model installed or not.
    fn status(&self, can_install: bool, runs_here: bool) -> DictationModel;
    /// Whether this computer can run it at all: there is nothing to install on one that cannot.
    fn runs_here(&self) -> LocalBoxFuture<'static, bool>;
    fn install(&self);
    fn cancel_install(&self);
    fn warm(&self);
    fn hear(&self, speech: Vec<u8>, rate: u32) -> LocalBoxFuture<'static, Result<String, HearError>>;
}

/// What the process gets of the environment: enough for its Node, none of the user's keys.
pub fn host_environment(source: &Environment, model: &Path) -> Vec<(String, String)> {
    let kept = ["PATH", "HOME", "USERPROFILE", "TMPDIR", "TEMP", "TMP", "SystemRoot", "LANG"];
    let mut environment: Vec<(String, String)> = kept.iter().filter_map(|name| Some(((*name).to_owned(), source.get(*name)?.clone()))).collect();
    environment.push((MODEL_VARIABLE.to_owned(), model.to_string_lossy().into_owned()));
    environment
}

/// The helper's script, as it lies beside the program; in the repository, where its sources are.
const HOST_SCRIPT: &str = "dictation-host.mjs";

/// The dictation of this computer: its model under `data`, its process run by the computer's own Node.
pub fn of_this_computer(data: &Path, env: &Environment, home: &str, log: Box<dyn Fn(&str)>) -> Rc<Dictation> {
    let store = Rc::new(model::ModelStore::new(data.join("dictation").join("parakeet-ultra"), env));
    let beside = std::env::current_exe().ok().and_then(|program| Some(program.parent()?.join(HOST_SCRIPT))).filter(|script| script.is_file());
    let script = beside.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../native/package").join(HOST_SCRIPT));
    let system = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from).to_vec();
    let needs_node = || st().dictation_needs_node.to_owned();
    let host: Rc<dyn Host> = Rc::new(NodeHost::new(script, env.clone(), PathBuf::from(home), system, host_environment(env, &store.folder), needs_node));
    Dictation::new(store, host, log, IDLE)
}

type Address = Shared<LocalBoxFuture<'static, Result<String, String>>>;

pub struct Dictation {
    store: Rc<dyn Store>,
    host: Rc<dyn Host>,
    log: Box<dyn Fn(&str)>,
    idle: Duration,
    installing: RefCell<Option<(Rc<Cell<u64>>, AbortHandle)>>,
    problem: Cell<Option<Failure>>,
    /// the process's start, and which one it is
    address: RefCell<Option<(u64, Address)>>,
    starts: Cell<u64>,
    hearing: Cell<u32>,
    resting: RefCell<Option<AbortHandle>>,
    me: RefCell<Weak<Dictation>>,
}

#[derive(Clone, Copy)]
enum Failure {
    Network,
    Disk,
    Damaged,
}

impl From<Failure> for DictationProblem {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Network => Self::Network,
            Failure::Disk => Self::Disk,
            Failure::Damaged => Self::Damaged,
        }
    }
}

/// One recording being heard, until it is dropped.
struct Hearing(Rc<Dictation>);

impl Drop for Hearing {
    fn drop(&mut self) {
        self.0.hearing.set(self.0.hearing.get() - 1);
        self.0.rest_later();
    }
}

/// The text the process heard in this speech.
async fn ask(address: &str, speech: Vec<u8>, rate: u32) -> Result<String, String> {
    let url = Url::parse(address).map_err(|error| error.to_string())?;
    let (Some(host), Some(port)) = (url.host_str(), url.port()) else { return Err("the dictation host has no address".to_owned()) };
    let stream = net::connect(host, port).await.map_err(|error| error.to_string())?;
    let (mut sender, connection) = http1::handshake(TokioIo::new(stream)).await.map_err(|error| error.to_string())?;
    spawn_local(connection);
    let request = hyper::Request::post(url.path())
        .header(header::HOST, format!("{host}:{port}"))
        .header(header::CONTENT_TYPE, speech_type(rate))
        .body(Full::new(Bytes::from(speech)))
        .map_err(|error| error.to_string())?;
    let response = sender.send_request(request).await.map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("the dictation host answered {}", response.status().as_u16()));
    }
    let body = response.into_body().collect().await.map_err(|error| error.to_string())?.to_bytes();
    let said = json::parse(&String::from_utf8_lossy(&body));
    let text = said.as_ref().and_then(Value::as_object).and_then(|said| said.get("text")).and_then(Value::as_str);
    text.map(str::to_owned).ok_or_else(|| "the dictation host gave no text".to_owned())
}

impl Dictation {
    pub fn new(store: Rc<dyn Store>, host: Rc<dyn Host>, log: Box<dyn Fn(&str)>, idle: Duration) -> Rc<Self> {
        let dictation = Rc::new(Self {
            store,
            host,
            log,
            idle,
            installing: RefCell::default(),
            problem: Cell::new(None),
            address: RefCell::default(),
            starts: Cell::new(0),
            hearing: Cell::new(0),
            resting: RefCell::default(),
            me: RefCell::default(),
        });
        *dictation.me.borrow_mut() = Rc::downgrade(&dictation);
        dictation
    }

    fn rc(&self) -> Option<Rc<Self>> {
        self.me.borrow().upgrade()
    }

    fn forget(&self, start: u64) {
        let mut address = self.address.borrow_mut();
        if address.as_ref().is_some_and(|(own, _)| *own == start) {
            *address = None;
        }
    }

    /// The process's address, started when there is none.
    fn listen(&self) -> Address {
        self.rest_later();
        if let Some((_, address)) = self.address.borrow().as_ref() {
            return address.clone();
        }
        let start = self.starts.replace(self.starts.get() + 1);
        let gone = self.me.borrow().clone();
        let started = self.host.start(Box::new(move || {
            if let Some(dictation) = gone.upgrade() {
                dictation.forget(start);
            }
        }));
        let (host, me) = (self.host.clone(), self.me.borrow().clone());
        let starting = spawn_local(async move {
            let address = match timeout(START, started).await {
                Ok(address) => address,
                Err(_) => {
                    host.stop();
                    Err("the dictation host did not start".to_owned())
                }
            };
            if address.is_err()
                && let Some(dictation) = me.upgrade()
            {
                dictation.forget(start);
            }
            address
        });
        let address: Address = async move { starting.await.unwrap_or_else(|error| Err(error.to_string())) }.boxed_local().shared();
        *self.address.borrow_mut() = Some((start, address.clone()));
        address
    }

    fn rest(&self) {
        if self.address.borrow_mut().take().is_some() {
            self.host.stop();
        }
    }

    fn rest_later(&self) {
        if let Some(resting) = self.resting.borrow_mut().take() {
            resting.abort();
        }
        let (me, idle) = (self.me.borrow().clone(), self.idle);
        let resting = spawn_local(async move {
            tokio::time::sleep(idle).await;
            let Some(dictation) = me.upgrade() else { return };
            // forgotten first, so that putting it off again does not end this very task
            dictation.resting.borrow_mut().take();
            if dictation.hearing.get() > 0 { dictation.rest_later() } else { dictation.rest() }
        });
        *self.resting.borrow_mut() = Some(resting.abort_handle());
    }

    pub fn stop(&self) {
        if let Some(resting) = self.resting.borrow_mut().take() {
            resting.abort();
        }
        self.cancel_install();
        self.rest();
    }
}

impl Dictates for Dictation {
    fn status(&self, can_install: bool, runs_here: bool) -> DictationModel {
        let total = Num(self.store.total() as f64);
        // all it can lack is a Node: nothing is heard or installed until there is one
        if !runs_here {
            return DictationModel::Missing { total, can_install: false, problem: Some(DictationProblem::Node) };
        }
        if let Some((received, _)) = self.installing.borrow().as_ref() {
            return DictationModel::Installing { total, can_install, received: Num(received.get() as f64) };
        }
        if self.store.ready() {
            return DictationModel::Ready;
        }
        DictationModel::Missing { total, can_install, problem: self.problem.get().map(DictationProblem::from) }
    }

    fn runs_here(&self) -> LocalBoxFuture<'static, bool> {
        let (lacks, me) = (self.host.lacks(), self.me.borrow().clone());
        async move {
            let Some(why) = lacks.await else { return true };
            if let Some(dictation) = me.upgrade() {
                (dictation.log)(&format!("dictation: {why}"));
            }
            false
        }
        .boxed_local()
    }

    fn install(&self) {
        if self.installing.borrow().is_some() || self.store.ready() {
            return;
        }
        let Some(dictation) = self.rc() else { return };
        self.problem.set(None);
        let received = Rc::new(Cell::new(0));
        let told = received.clone();
        let installing = self.store.clone().install(Rc::new(move |bytes| told.set(bytes)));
        let task = spawn_local(async move {
            let installed = installing.await;
            dictation.installing.borrow_mut().take();
            match installed {
                Ok(()) => dictation.warm(),
                Err(problem) => {
                    dictation.problem.set(Some(match problem {
                        Problem::Network(_) => Failure::Network,
                        Problem::Disk(_) => Failure::Disk,
                        Problem::Damaged(_) => Failure::Damaged,
                    }));
                    (dictation.log)(&format!("dictation: cannot install the model: {problem}"));
                }
            }
        });
        *self.installing.borrow_mut() = Some((received, task.abort_handle()));
    }

    fn cancel_install(&self) {
        // what was received stays, for the next time
        if let Some((_, task)) = self.installing.borrow_mut().take() {
            task.abort();
        }
    }

    fn warm(&self) {
        if self.installing.borrow().is_some() || !self.store.ready() {
            return;
        }
        let (address, me) = (self.listen(), self.me.borrow().clone());
        spawn_local(async move {
            if let Err(error) = address.await
                && let Some(dictation) = me.upgrade()
            {
                (dictation.log)(&format!("dictation: cannot start: {error}"));
            }
        });
    }

    fn hear(&self, speech: Vec<u8>, rate: u32) -> LocalBoxFuture<'static, Result<String, HearError>> {
        let ready = self.installing.borrow().is_none() && self.store.ready();
        let Some(dictation) = self.rc().filter(|_| ready) else { return async { Err(HearError::Missing) }.boxed_local() };
        dictation.hearing.set(dictation.hearing.get() + 1);
        let hearing = Hearing(dictation);
        async move {
            let address = hearing.0.listen().await.map_err(HearError::Failed)?;
            let heard = timeout(HEAR, ask(&address, speech, rate)).await.map_err(|_| HearError::Failed("the dictation host did not answer".to_owned()))?;
            heard.map_err(HearError::Failed)
        }
        .boxed_local()
    }
}

#[cfg(test)]
mod tests;
