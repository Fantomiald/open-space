//! The process that shows the devices (desktop/simulator-host.mjs, serve-sim inside). serve-sim is a Node package: in the
//! desktop app Electron runs it and the server asks for it, the server alone runs it with the computer's own Node.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, Shared};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::oneshot;
use tokio::task::{AbortHandle, spawn_local};

use crate::agents::tasks::run::find_node;
use crate::base::environment::Environment;
use crate::keys::app_port::AppPort;

const START: Duration = Duration::from_secs(20);
/// how long it stays once nobody watches: a page that comes back does not wait for it again
const LINGER: Duration = Duration::from_secs(10);
/// The cap of the light picture, in Mb/s: a map being dragged weighs 0.2 MB/s instead of 2.1 (measured on iOS 27.3).
const LIGHT_MBPS: &str = "2";
const STOPPED: &str = "the simulator host stopped";

/// Called once when the process stops on its own.
pub type Gone = Box<dyn FnOnce()>;

/// The one interface of the process: its address once it listens; `on_gone` when it stops on its own.
pub trait Host {
    fn start(&self, on_gone: Gone) -> LocalBoxFuture<'static, Result<String, String>>;
    fn stop(&self);
    /// What this computer is missing to run the process, when it is missing something.
    fn lacks(&self) -> LocalBoxFuture<'static, Option<String>> {
        async { None }.boxed_local()
    }
}

/// `host.start`, given up after a while.
pub async fn started(host: Rc<dyn Host>, on_gone: Gone) -> Result<String, String> {
    match tokio::time::timeout(START, host.start(on_gone)).await {
        Ok(address) => address,
        Err(_) => {
            host.stop();
            Err("the simulator host did not start".to_owned())
        }
    }
}

/// What the process gets of the environment: enough for `xcrun`, none of the user's keys; `light`: serve-sim's cap on its
/// video.
pub fn host_environment(source: &Environment, light: bool) -> Vec<(String, String)> {
    let kept = ["PATH", "HOME", "USER", "TMPDIR", "LANG", "DEVELOPER_DIR"];
    let mut environment: Vec<(String, String)> = kept.iter().filter_map(|name| Some(((*name).to_owned(), source.get(*name)?.clone()))).collect();
    if light {
        environment.push(("SERVE_SIM_MAX_BITRATE".to_owned(), LIGHT_MBPS.to_owned()));
    }
    environment
}

/// Which process the desktop app is asked for: a simulator's picture (`light`: the capped one), or the one that hears
/// what is dictated, with its model's folder.
pub enum HostKind {
    Simulator { light: bool },
    Dictation { model: PathBuf },
}

/// Run by the app's main process.
pub struct AppHost {
    port: Rc<AppPort>,
    kind: HostKind,
    current: Cell<Option<u64>>,
}

impl AppHost {
    pub fn new(port: Rc<AppPort>, light: bool) -> Self {
        Self::of(port, HostKind::Simulator { light })
    }

    pub fn of(port: Rc<AppPort>, kind: HostKind) -> Self {
        Self { port, kind, current: Cell::new(None) }
    }
}

impl Host for AppHost {
    fn start(&self, on_gone: Gone) -> LocalBoxFuture<'static, Result<String, String>> {
        self.stop();
        let (id, mut news) = match &self.kind {
            HostKind::Simulator { light } => self.port.start_simulator_host(*light),
            HostKind::Dictation { model } => self.port.start_dictation_host(model.to_string_lossy().into_owned()),
        };
        self.current.set(Some(id));
        async move {
            match news.recv().await {
                Some(Some(address)) => {
                    spawn_local(async move {
                        // nothing more once it is stopped: a stop asked for is no crash
                        if let Some(None) = news.recv().await {
                            on_gone();
                        }
                    });
                    Ok(address.expose().to_owned())
                }
                Some(None) => {
                    on_gone();
                    Err(STOPPED.to_owned())
                }
                None => Err(STOPPED.to_owned()),
            }
        }
        .boxed_local()
    }

    fn stop(&self) {
        if let Some(id) = self.current.take() {
            match &self.kind {
                HostKind::Simulator { light } => self.port.stop_simulator_host(id, *light),
                HostKind::Dictation { model } => self.port.stop_dictation_host(id, model.to_string_lossy().into_owned()),
            }
        }
    }
}

/// Run by the computer's own Node, told to end by the end of its standard input.
pub struct NodeHost {
    /// desktop/simulator-host.mjs or dictation-host.mjs, beside which (or above which) its Node package is installed
    pub script: PathBuf,
    pub env: Environment,
    pub home: PathBuf,
    /// where Node is looked for after the PATH
    pub system: Vec<PathBuf>,
    /// what the process gets of the environment, none of the user's keys
    pub given: Vec<(String, String)>,
    /// said when this computer has no Node
    pub needs_node: fn() -> String,
    /// dropped to end the process started last
    running: RefCell<Option<oneshot::Sender<()>>>,
}

impl NodeHost {
    pub fn new(script: PathBuf, env: Environment, home: PathBuf, system: Vec<PathBuf>, given: Vec<(String, String)>, needs_node: fn() -> String) -> Self {
        Self { script, env, home, system, given, needs_node, running: RefCell::default() }
    }
}

/// The address of the line the process says once it listens.
fn address_of(line: &str) -> Option<String> {
    let said: Value = serde_json::from_str(line).ok()?;
    said["address"].as_str().filter(|address| address.starts_with("http://127.0.0.1:")).map(str::to_owned)
}

impl Host for NodeHost {
    fn lacks(&self) -> LocalBoxFuture<'static, Option<String>> {
        let (env, home, system, needs_node) = (self.env.clone(), self.home.clone(), self.system.clone(), self.needs_node);
        async move { find_node(&env, &home, &system).await.is_none().then(needs_node) }.boxed_local()
    }

    fn start(&self, on_gone: Gone) -> LocalBoxFuture<'static, Result<String, String>> {
        let (stop, mut stopped) = oneshot::channel();
        *self.running.borrow_mut() = Some(stop);
        let (listening, address) = oneshot::channel();
        let (script, env, home, system, given, needs_node) = (self.script.clone(), self.env.clone(), self.home.clone(), self.system.clone(), self.given.clone(), self.needs_node);
        spawn_local(async move {
            let mut listening = Some(listening);
            let ran = async {
                let Some(node) = find_node(&env, &home, &system).await else {
                    return Err(needs_node());
                };
                let mut command = Command::new(node);
                command.arg(&script).env_clear().envs(given);
                command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
                #[cfg(windows)]
                command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
                let mut child = command.spawn().map_err(|error| error.to_string())?;
                // held for as long as the process is wanted
                let _stdin = child.stdin.take();
                let mut lines = child.stdout.take().map(|stdout| BufReader::new(stdout).lines()).ok_or(STOPPED)?;
                loop {
                    let line = lines.next_line().await.ok().flatten().ok_or(STOPPED)?;
                    if let Some(address) = address_of(&line) {
                        let Some(listening) = listening.take() else { continue };
                        let _ = listening.send(Ok(address));
                        break;
                    }
                }
                // what it prints is read so that it never blocks on a full pipe
                spawn_local(async move { while let Ok(Some(_)) = lines.next_line().await {} });
                let _ = child.wait().await;
                Ok(())
            };
            let ended = tokio::select! {
                // asked to end: the child is dropped, so killed
                _ = &mut stopped => return,
                ended = ran => ended,
            };
            if let Some(listening) = listening {
                let _ = listening.send(Err(ended.err().unwrap_or_else(|| STOPPED.to_owned())));
            }
            on_gone();
        });
        async move { address.await.unwrap_or_else(|_| Err(STOPPED.to_owned())) }.boxed_local()
    }

    fn stop(&self) {
        self.running.borrow_mut().take();
    }
}

/// A start under way or done, waited for by all who ask.
pub type Address = Shared<LocalBoxFuture<'static, Result<String, String>>>;

/// The process of the light picture, for a page that watches from far (a linked phone): serve-sim's bitrate holds for its
/// whole process, so a second one, capped, runs only while such a page watches.
pub struct LightHost {
    host: Rc<dyn Host>,
    /// the start, and which one it is
    current: RefCell<Option<(u64, Address)>>,
    starts: Cell<u64>,
    watching: Cell<u32>,
    end: RefCell<Option<AbortHandle>>,
}

/// A page watching the light picture, until it is dropped.
pub struct Watching {
    light: Rc<LightHost>,
    pub address: Address,
}

impl Drop for Watching {
    fn drop(&mut self) {
        let light = self.light.clone();
        light.watching.set(light.watching.get() - 1);
        if light.watching.get() > 0 {
            return;
        }
        let ending = light.clone();
        let end = spawn_local(async move {
            tokio::time::sleep(LINGER).await;
            ending.stop();
        });
        *light.end.borrow_mut() = Some(end.abort_handle());
    }
}

impl LightHost {
    pub fn new(host: Rc<dyn Host>) -> Rc<Self> {
        Rc::new(Self { host, current: RefCell::default(), starts: Cell::default(), watching: Cell::default(), end: RefCell::default() })
    }

    fn forget(&self, start: u64) {
        let mut current = self.current.borrow_mut();
        if current.as_ref().is_some_and(|(own, _)| *own == start) {
            *current = None;
        }
    }

    /// Its address while the page watches.
    pub fn enter(self: &Rc<Self>) -> Watching {
        if let Some(end) = self.end.borrow_mut().take() {
            end.abort();
        }
        self.watching.set(self.watching.get() + 1);
        let current = self.current.borrow().as_ref().map(|(_, address)| address.clone());
        let address = current.unwrap_or_else(|| {
            let start = self.starts.replace(self.starts.get() + 1);
            let gone = Rc::downgrade(self);
            let starting = started(
                self.host.clone(),
                Box::new(move || {
                    if let Some(light) = gone.upgrade() {
                        light.forget(start);
                    }
                }),
            );
            let light = self.clone();
            let starting = spawn_local(async move {
                let address = starting.await;
                if address.is_err() {
                    light.forget(start);
                }
                address
            });
            let address = async move { starting.await.unwrap_or_else(|_| Err(STOPPED.to_owned())) }.boxed_local().shared();
            *self.current.borrow_mut() = Some((start, address.clone()));
            address
        });
        Watching { light: self.clone(), address }
    }

    pub fn stop(&self) {
        if let Some(end) = self.end.borrow_mut().take() {
            end.abort();
        }
        if self.current.borrow_mut().take().is_some() {
            self.host.stop();
        }
    }
}

/// how long a page may be late for, out of the last while, before it is given the light picture
const LATE_MS: i64 = 1500;
const WINDOW_MS: i64 = 10_000;

/// Whether a page falls behind: told when its video stops and goes on again.
#[derive(Default)]
pub struct Lateness {
    from: i64,
    since: i64,
    late: i64,
}

impl Lateness {
    pub fn stopped(&mut self, now: i64) {
        self.since = now;
        if self.since - self.from > WINDOW_MS {
            self.from = self.since;
            self.late = 0;
        }
    }

    /// True once it waited too much lately.
    pub fn resumed(&mut self, now: i64) -> bool {
        self.late += now - self.since;
        self.late >= LATE_MS
    }
}

#[cfg(test)]
mod tests;
