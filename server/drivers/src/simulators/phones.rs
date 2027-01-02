//! The phones of the sessions, iOS and Android: one place to ask, whichever of the two engines holds the device
//! (simulators::manager, simulators::android::emulators). A session may have both side by side.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures_util::FutureExt;

use bytes::Bytes;
use futures_util::Stream;
use futures_util::future::LocalBoxFuture;
use shared::types::{ScreenElement, SimulatorAction, SimulatorDevice, SimulatorFold, SimulatorInput, SimulatorState, SimulatorSupport};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::WebSocketStream;

use super::android::emulators::Emulators;
use super::android::is_android;
use super::devices::{place_of_simulator, session_of_simulator, simulators_of};
use super::manager::{Error, Picture, Quality, Simulators};

/// The system a device runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Ios,
    Android,
}

/// The same call to the engine that holds the session's device: the iOS one when neither does.
macro_rules! holding {
    ($self:ident, $id:ident, $engine:ident => $call:expr) => {
        if $self.android.has($id) {
            let $engine = &$self.android;
            $call
        } else {
            let $engine = &$self.ios;
            $call
        }
    };
}

pub struct Phones {
    pub ios: Rc<Simulators>,
    pub android: Rc<Emulators>,
    /// a session's device left for one that could not take its place
    on_gone: Box<dyn Fn(&str)>,
}

impl Phones {
    pub fn new(ios: Rc<Simulators>, android: Rc<Emulators>, on_gone: Box<dyn Fn(&str)>) -> Self {
        Self { ios, android, on_gone }
    }

    fn has(&self, kind: Kind, id: &str) -> bool {
        match kind {
            Kind::Ios => self.ios.has(id),
            Kind::Android => self.android.has(id),
        }
    }

    /// Whether a session may have a device here at all.
    pub fn ready(&self) -> bool {
        self.ios.support() == SimulatorSupport::Ready || self.android.support() == shared::types::AndroidSupport::Ready
    }

    pub fn states(&self) -> Vec<(String, SimulatorState)> {
        self.ios.states().into_iter().chain(self.android.states()).collect()
    }

    pub async fn devices(&self) -> Result<Vec<SimulatorDevice>, Error> {
        let ios = async { if self.ios.support() == SimulatorSupport::Ready { self.ios.devices().await } else { Ok(Vec::new()) } };
        let (ios, android) = tokio::join!(ios, self.android.devices());
        Ok(ios?.into_iter().chain(android.unwrap_or_default()).collect())
    }

    pub async fn check(&self) {
        self.android.check();
        self.ios.check().await;
    }

    pub async fn act(&self, id: &str, action: SimulatorAction) -> Result<(), Error> {
        use SimulatorAction as A;
        match action {
            A::Start { udid, beside: true } => self.start_beside(id, &udid).await.map(drop),
            A::Start { udid, .. } => self.start(id, &udid).await,
            // a copy in the session's own place takes it from an emulator too
            A::Copy { udid, beside: false } if !is_android(&udid) => {
                let copy = self.ios.act(id, A::Copy { udid, beside: false });
                self.instead(id, Kind::Ios, copy).await
            }
            A::Copy { udid, beside } if is_android(&udid) => self.android.act(id, A::Copy { udid, beside }).await,
            A::Copy { udid, beside } => self.ios.act(id, A::Copy { udid, beside }).await,
            A::Check => {
                self.check().await;
                Ok(())
            }
            A::Devices | A::Elements | A::Point { .. } => Ok(()),
            A::Stop => {
                self.stop(id).await;
                Ok(())
            }
            action => holding!(self, id, engine => engine.act(id, action).await),
        }
    }

    /// The device takes the place of the session's, the other kind's included: only that one goes, those beside stay.
    pub async fn start(&self, id: &str, udid: &str) -> Result<(), Error> {
        let (kind, other) = if is_android(udid) { (Kind::Android, Kind::Ios) } else { (Kind::Ios, Kind::Android) };
        if self.has(other, id) {
            // refused before the one there leaves
            let devices = match kind {
                Kind::Ios => self.ios.devices().await?,
                Kind::Android => self.android.devices().await?,
            };
            let device = devices.into_iter().find(|each| each.udid == udid).filter(|each| each.broken.is_none()).ok_or("unknown device")?;
            if device.session_id.is_some() {
                return Err("this device is used by another session".into());
            }
            if !self.has(other, id) {
                return Ok(());
            }
        }
        match kind {
            Kind::Ios => self.instead(id, kind, self.ios.start(id, udid)).await,
            Kind::Android => self.instead(id, kind, self.android.start(id, udid)).await,
        }
    }

    /// One of the engines takes the session's place from the other, a start still under way there included. The page is
    /// told only once, by the new device: an empty place would call off the launch that waits for it. `take` runs after.
    async fn instead<T>(&self, id: &str, kind: Kind, take: impl Future<Output = T>) -> T {
        let other = if kind == Kind::Ios { Kind::Android } else { Kind::Ios };
        let had = self.has(other, id);
        let leaving = match other {
            Kind::Ios => self.ios.stop_one(id, true),
            Kind::Android => self.android.stop_one(id, true).boxed_local(),
        };
        let taken = take.await;
        if had && !self.has(kind, id) && !self.has(other, id) {
            (self.on_gone)(id);
        }
        leaving.await;
        taken
    }

    pub async fn start_beside(&self, id: &str, udid: &str) -> Result<Option<String>, Error> {
        if is_android(udid) { self.android.start_beside(id, udid).await } else { self.ios.start_beside(id, udid, false).await }
    }

    /// The session's device, started if it has none: of the kind asked for, whatever it has.
    pub async fn ensure(&self, id: &str, kind: Option<Kind>) -> Result<String, Error> {
        let kind = kind.unwrap_or_else(|| if self.android.has(id) || self.ios.support() != SimulatorSupport::Ready { Kind::Android } else { Kind::Ios });
        match kind {
            Kind::Ios => self.instead(id, kind, self.ios.ensure(id)).await,
            Kind::Android => self.instead(id, kind, self.android.ensure(id)).await,
        }
    }

    pub fn live_of(&self, session_id: &str) -> Vec<String> {
        let live: Vec<String> = self.ios.live_of(session_id).into_iter().chain(self.android.live_of(session_id)).collect();
        simulators_of(live.iter(), session_id)
    }

    pub async fn stop_all(&self, session_id: &str) {
        tokio::join!(self.ios.stop_all(session_id), self.android.stop_all(session_id));
    }

    pub async fn stop(&self, id: &str) {
        if place_of_simulator(id) == Some(0) {
            return self.stop_all(session_of_simulator(id)).await;
        }
        holding!(self, id, engine => engine.stop(id).await);
    }

    pub async fn erase(&self, id: &str) -> Result<(), Error> {
        holding!(self, id, engine => engine.erase(id).await)
    }

    pub async fn stream<S: AsyncRead + AsyncWrite + Unpin>(&self, id: &str, socket: WebSocketStream<S>, quality: Quality) {
        holding!(self, id, engine => engine.stream(id, socket, quality).await);
    }

    pub async fn watch(&self, id: &str) -> Result<Option<(String, LocalBoxFuture<'static, ()>, std::pin::Pin<Box<dyn Stream<Item = Bytes>>>)>, Error> {
        holding!(self, id, engine => engine.watch(id).await)
    }

    pub async fn input(&self, id: &str, input: SimulatorInput) -> Result<(), Error> {
        holding!(self, id, engine => engine.input(id, input).await)
    }

    pub async fn capture(&self, id: &str) -> Result<Vec<u8>, Error> {
        holding!(self, id, engine => engine.capture(id).await)
    }

    pub fn film(&self, id: &str) -> Option<PathBuf> {
        holding!(self, id, engine => engine.film(id))
    }

    pub async fn elements(&self, id: &str) -> Result<(String, Option<Vec<ScreenElement>>), Error> {
        holding!(self, id, engine => engine.elements(id).await)
    }

    // what the sessions' agent does in it

    pub async fn touch(&self, id: &str, x: f64, y: f64, held: Duration) -> Result<(), Error> {
        holding!(self, id, engine => engine.touch(id, x, y, held).await)
    }

    pub async fn swipe(&self, id: &str, from: (f64, f64), to: (f64, f64), over: Duration) -> Result<(), Error> {
        holding!(self, id, engine => engine.swipe(id, from, to, over).await)
    }

    pub async fn write(&self, id: &str, text: &str) -> Result<(), Error> {
        holding!(self, id, engine => engine.write(id, text).await)
    }

    pub fn home(&self, id: &str) -> Result<(), Error> {
        holding!(self, id, engine => engine.agent_home(id))
    }

    /// Android's own button.
    pub fn back(&self, id: &str) -> Result<(), Error> {
        self.android.agent_back(id)
    }

    pub async fn rotate(&self, id: &str) -> Result<(), Error> {
        if self.android.has(id) { self.android.agent_rotate(id).await } else { self.ios.agent_rotate(id) }
    }

    pub async fn fold_and_wait(&self, id: &str, to: SimulatorFold) -> Result<(), Error> {
        if self.android.has(id) {
            return Err("this device does not fold".into());
        }
        self.ios.fold_and_wait(id, to).await
    }

    pub async fn look(&self, id: &str) -> Result<Picture, Error> {
        holding!(self, id, engine => engine.look(id).await)
    }

    pub fn agent_size(&self, id: &str) -> Result<(u32, u32), Error> {
        holding!(self, id, engine => engine.agent_size(id))
    }

    pub async fn list_elements(&self, id: &str) -> Result<String, Error> {
        holding!(self, id, engine => engine.list_elements(id).await)
    }

    pub async fn touch_element(&self, id: &str, element: &str, long: bool) -> Result<String, Error> {
        holding!(self, id, engine => engine.touch_element(id, element, long).await)
    }

    pub async fn settle(&self, id: &str) -> Result<String, Error> {
        holding!(self, id, engine => engine.settle(id).await)
    }

    pub fn shutdown(&self) {
        self.ios.shutdown();
        self.android.shutdown();
    }
}
