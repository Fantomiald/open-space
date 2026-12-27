//! The sessions that use them: which have the apps of the Mac, what the user agreed to, who acts, Stop, the last picture.
//! An action goes: its turn, no card and the user out of that app, a new reading of the screen, the rules (`rules::gate`),
//! the driver, then a look. One session acts at a time. Only the apps agreed to for good are kept on disk.
//!
//! Whatever can end a call (Stop, off, the end of the turn, a watcher that died) goes through `cancel`: the call is
//! dropped where it waits, so nothing left of it goes on, and what the driver was asked is ended with the driver, never
//! waited for.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::future::LocalBoxFuture;
use shared::types::{ComputerApp, ComputerHidden, ComputerMissing, ComputerState, ComputerSupport};

use crate::base::environment::Environment;

use super::driver::{self, Button, Direction, Driver, DriverError, DriverOptions, Permission, Size};
use super::rules::gate::{Reading, Refusal};
use super::rules::watch::ComputerWatch;

mod action;
mod agreed;
mod apps;
mod computers;
mod pictures;
mod stage;
#[cfg(test)]
mod tests;

pub use agreed::AgreedApps;
pub use apps::{app_places, find_app};
pub use computers::Computers;
pub use pictures::Viewer;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// how long a call waits for the mouse, the user or a card before it answers that it still waits
    pub wait: Duration,
    /// without an action, the mouse goes to the next one
    pub mouse_idle: Duration,
    pub driver_idle: Duration,
    /// between two looks while someone watches
    pub look: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self { wait: Duration::from_secs(50), mouse_idle: Duration::from_secs(60), driver_idle: Duration::from_secs(600), look: Duration::from_secs(1) }
    }
}

/// Where a click goes: a point, in the pixels of the last picture, or an element of its list by its number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClickAt {
    Point { x: f64, y: f64 },
    Element(usize),
}

/// What the agent asks. Points are in the pixels of the last picture it was given, elements are numbered as in its list.
#[derive(Debug, Clone, PartialEq)]
pub enum ComputerRequest {
    Open { app: String },
    Look,
    Click { at: ClickAt, button: Button, double: bool },
    Set { element: usize, text: String },
    Type { text: String },
    Press { keys: Vec<String> },
    Scroll { direction: Direction, amount: Option<f64>, x: Option<f64>, y: Option<f64> },
}

/// Something of the window the agent can use, under the number it gives back.
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    pub element: usize,
    pub role: String,
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub data: Bytes,
    /// its media type
    pub kind: String,
    /// in pixels
    pub size: Size,
}

/// Why an action was not done: the rules, or a click that means nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    Rules(Refusal),
    NoPicture,
    StalePicture,
    NoWindow,
    Outside,
    NoElement,
}

impl Blocked {
    /// The word for it, and the key of its text in the user's language.
    pub fn key(self) -> &'static str {
        match self {
            Self::NoPicture => "noPicture",
            Self::StalePicture => "stalePicture",
            Self::NoWindow => "noWindow",
            Self::Outside => "outside",
            Self::NoElement => "noElement",
            Self::Rules(why) => match why {
                Refusal::Stale => "stale",
                Refusal::CardWaiting => "cardWaiting",
                Refusal::NoApp => "noApp",
                Refusal::SystemWindow => "systemWindow",
                Refusal::PlanMode => "planMode",
                Refusal::Password => "password",
                Refusal::Shortcut => "shortcut",
                Refusal::Sequence => "sequence",
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitingFor {
    Mouse,
    User,
    Card,
}

/// How a call ended. `typed`: the characters of a text already typed when it could not go on.
#[derive(Debug, Clone, PartialEq)]
pub enum ComputerOutcome {
    /// `unread`: it was done, but the driver could give no picture after it
    Ok {
        app: Option<ComputerApp>,
        confirmed: bool,
        picture: Option<Rc<Picture>>,
        controls: Vec<Control>,
        hidden: Option<ComputerHidden>,
        unread: bool,
    },
    Waiting {
        on: WaitingFor,
        holder: Option<String>,
        app: Option<ComputerApp>,
        typed: usize,
    },
    Refused {
        app: ComputerApp,
        typed: usize,
    },
    Blocked {
        why: Blocked,
        typed: usize,
    },
    /// `why`: `turnEnded`, `idle`, `noReading`, or what the driver said
    Failed {
        why: String,
        typed: usize,
    },
    UnknownApp {
        close: Vec<String>,
    },
    Missing {
        missing: Vec<ComputerMissing>,
    },
    Off,
    Stopped,
}

impl ComputerOutcome {
    fn failed(why: impl Into<String>) -> Self {
        Self::Failed { why: why.into(), typed: 0 }
    }

    fn blocked(why: Blocked) -> Self {
        Self::Blocked { why, typed: 0 }
    }

    fn with_typed(mut self, count: usize) -> Self {
        if let Self::Waiting { typed, .. } | Self::Refused { typed, .. } | Self::Blocked { typed, .. } | Self::Failed { typed, .. } = &mut self {
            *typed = count;
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AppSearch {
    App(ComputerApp),
    /// none, or more than one could be meant: these names are near
    Close(Vec<String>),
}

type Answer<'a, T> = LocalBoxFuture<'a, Result<T, DriverError>>;

/// What Computers asks of the driver: `computer::driver`, through [`MacDriver`].
pub trait ComputerDriver {
    fn installed(&self) -> LocalBoxFuture<'_, bool>;
    fn install(&self) -> Answer<'_, ()>;
    fn start(&self) -> Answer<'_, Rc<dyn Driver>>;
    fn ask(&self, permission: Permission) -> Answer<'_, ()>;
    fn open_pane(&self, permission: Permission) -> Answer<'_, ()>;
}

pub struct MacDriver {
    /// OFFICE_DIR/computer
    pub folder: PathBuf,
    pub options: DriverOptions,
}

impl MacDriver {
    pub fn new(folder: &Path, env: Environment) -> Self {
        Self { folder: folder.to_owned(), options: DriverOptions::new(env) }
    }
}

impl ComputerDriver for MacDriver {
    fn installed(&self) -> LocalBoxFuture<'_, bool> {
        Box::pin(driver::driver_installed(&self.folder, &self.options))
    }

    fn install(&self) -> Answer<'_, ()> {
        Box::pin(driver::install_driver(&self.folder, &self.options))
    }

    fn start(&self) -> Answer<'_, Rc<dyn Driver>> {
        Box::pin(driver::start_driver(&self.folder, &self.options))
    }

    fn ask(&self, permission: Permission) -> Answer<'_, ()> {
        Box::pin(driver::ask_permission(permission, &self.options))
    }

    fn open_pane(&self, permission: Permission) -> Answer<'_, ()> {
        Box::pin(driver::open_pane(permission, &self.options))
    }
}

/// What Computers asks of the watcher.
pub trait Watcher {
    fn start(&self);
    fn stop(&self);
    fn last(&self) -> Option<Reading>;
}

impl Watcher for ComputerWatch {
    fn start(&self) {
        ComputerWatch::start(self);
    }

    fn stop(&self) {
        ComputerWatch::stop(self);
    }

    fn last(&self) -> Option<Reading> {
        ComputerWatch::last(self)
    }
}

/// What Computers asks of the server around it.
pub trait ComputerServer {
    fn plan_mode(&self, session_id: &str) -> bool;
    /// a page of Snowkite is open in a web browser of this computer, on screen or not
    fn snowkite_in_browser(&self) -> bool;
    /// this address is Snowkite's
    fn is_snowkite_page(&self, url: &str) -> bool;
    /// the session's turn is under way: nothing left behind by an earlier one acts
    fn in_turn(&self, session_id: &str) -> bool;
    /// the apps macOS knows under a bundle id, for the card: the name each shows, then its file's
    fn app_names<'a>(&'a self, bundle_id: &'a str) -> LocalBoxFuture<'a, Vec<(String, String)>>;
    /// the icon macOS shows for a bundle id
    fn app_icon<'a>(&'a self, bundle_id: &'a str) -> LocalBoxFuture<'a, Option<Vec<u8>>>;
    /// the apps agreed to for good changed
    fn on_apps(&self, apps: Vec<ComputerApp>);
    /// ends the session's turn, for Stop: never waited for
    fn interrupt(&self, session_id: &str) -> LocalBoxFuture<'static, Result<(), String>>;
    fn on_state(&self, session_id: &str, state: Option<&ComputerState>);
    /// the program macOS gives the permissions to
    fn host(&self) -> String;

    fn find_app<'a>(&'a self, name: &'a str) -> LocalBoxFuture<'a, AppSearch> {
        Box::pin(async move { find_app(name, &app_places(), apps::bundle_id).await })
    }

    /// `Date.now()`
    fn now(&self) -> f64 {
        #[expect(clippy::cast_precision_loss, reason = "a time in ms is far below 2^52")]
        let now = crate::base::now_ms() as f64;
        now
    }

    fn log(&self, message: &str, error: &str) {
        eprintln!("{message}: {error}");
    }
}

pub type OnReading = Box<dyn Fn(Option<&Reading>)>;

pub struct ComputersDeps {
    pub driver: Rc<dyn ComputerDriver>,
    pub watch: Box<dyn FnOnce(OnReading) -> Box<dyn Watcher>>,
    pub support: ComputerSupport,
    pub server: Rc<dyn ComputerServer>,
    /// the apps agreed to for good
    pub always: AgreedApps,
    pub limits: Limits,
}
