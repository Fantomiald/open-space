//! Around Computers: who may turn the Mac apps on, what each message of the page does, what follows the session.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use shared::types::{ComputerCommand, ComputerSupport, SessionInfo, SessionState};

use crate::base::environment::Environment;
use crate::i18n::st;

use super::super::driver::{Driver, DriverError, Permission};
use super::super::sessions::{ComputerDriver, Computers};

/// macOS 15, the oldest the driver runs on
const OLDEST_DARWIN: u32 = 24;

/// Only a session the user opened, on Claude, in a trusted folder: never one of a trigger, a pipeline or another agent.
/// The page shows the switch by the same rule (src/state/computer.ts).
pub fn may_use_computer(info: &SessionInfo) -> bool {
    info.trigger.is_none()
        && info.team.is_none()
        && !info.spawned
        && info.spawned_by.as_deref().is_none_or(str::is_empty)
        && !info.from_run
        && info.untrusted != Some(true)
        && info.provider.as_ref().is_none_or(|provider| provider.as_str().is_empty())
}

/// `system`: `std::env::consts::OS`; `release`: the kernel's, as `os.release()` gives it.
pub fn computer_support(system: &str, release: &str) -> ComputerSupport {
    if system != "macos" {
        return ComputerSupport::NotMac;
    }
    let major = release.split(|c: char| !c.is_ascii_digit()).next().and_then(|major| major.parse::<u32>().ok());
    if major.is_some_and(|major| major >= OLDEST_DARWIN) { ComputerSupport::Yes } else { ComputerSupport::OldMac }
}

/// The program macOS gives the permissions to: the app, or the terminal the server was started from.
pub fn computer_host(in_app: bool, env: &Environment) -> String {
    if in_app {
        return "Atrium".to_owned();
    }
    match env.get("TERM_PROGRAM").map(String::as_str) {
        Some("Apple_Terminal") => "Terminal",
        Some("iTerm.app") => "iTerm",
        None | Some("") => st().computer.terminal,
        Some(other) => other,
    }
    .to_owned()
}

type Answer<'a, T> = LocalBoxFuture<'a, Result<T, DriverError>>;
type Log = Box<dyn Fn(&str, &DriverError)>;

struct Translated {
    driver: Rc<dyn ComputerDriver>,
    log: Log,
}

impl Translated {
    fn said<'a, T: 'a>(&'a self, call: Answer<'a, T>) -> Answer<'a, T> {
        call.map(|answer| {
            answer.map_err(|error| {
                // what the driver answered itself ('refused') has no text of ours: it stays in its words
                let Some(words) = st().computer.driver.get(error.reason.key()) else { return error };
                (self.log)("computer use driver", &error);
                DriverError::new(error.reason, words)
            })
        })
        .boxed_local()
    }
}

impl ComputerDriver for Translated {
    fn installed(&self) -> LocalBoxFuture<'_, bool> {
        self.driver.installed()
    }

    fn install(&self) -> Answer<'_, ()> {
        self.said(self.driver.install())
    }

    fn start(&self) -> Answer<'_, Rc<dyn Driver>> {
        self.said(self.driver.start())
    }

    fn ask(&self, permission: Permission) -> Answer<'_, ()> {
        self.said(self.driver.ask(permission))
    }

    fn open_pane(&self, permission: Permission) -> Answer<'_, ()> {
        self.said(self.driver.open_pane(permission))
    }
}

/// The driver, its failures to install, start or ask said in the user's language, for the page.
pub fn translated_driver(driver: Rc<dyn ComputerDriver>, log: impl Fn(&str, &DriverError) + 'static) -> Rc<dyn ComputerDriver> {
    Rc::new(Translated { driver, log: Box::new(log) })
}

/// What the switch tells Computers. Each takes effect when it is called; what is returned waits for its end.
pub trait ComputerSwitches {
    fn turn_on(&self, session_id: &str) -> LocalBoxFuture<'static, ()>;
    fn turn_off(&self, session_id: &str);
    fn rest(&self, session_id: &str);
    fn resume(&self);
    fn install(&self) -> LocalBoxFuture<'static, ()>;
    fn check(&self) -> LocalBoxFuture<'static, ()>;
    fn ask(&self, permission: Permission) -> LocalBoxFuture<'static, ()>;
    fn open_pane(&self, permission: Permission) -> LocalBoxFuture<'static, ()>;
}

impl ComputerSwitches for Computers {
    fn turn_on(&self, session_id: &str) -> LocalBoxFuture<'static, ()> {
        Computers::turn_on(self, session_id).boxed_local()
    }

    fn turn_off(&self, session_id: &str) {
        Computers::turn_off(self, session_id);
    }

    fn rest(&self, session_id: &str) {
        Computers::rest(self, session_id);
    }

    fn resume(&self) {
        Computers::resume(self);
    }

    fn install(&self) -> LocalBoxFuture<'static, ()> {
        Computers::install(self).boxed_local()
    }

    fn check(&self) -> LocalBoxFuture<'static, ()> {
        Computers::check(self).boxed_local()
    }

    fn ask(&self, permission: Permission) -> LocalBoxFuture<'static, ()> {
        Computers::ask(self, permission).boxed_local()
    }

    fn open_pane(&self, permission: Permission) -> LocalBoxFuture<'static, ()> {
        Computers::open_pane(self, permission).boxed_local()
    }
}

/// The Mac apps of the sessions, as the page switches them and as they follow their session.
pub struct Switch {
    computers: Rc<dyn ComputerSwitches>,
    /// the sessions seen at rest or closed, told to Computers once
    asleep: RefCell<HashSet<String>>,
}

impl Switch {
    pub fn new(computers: Rc<dyn ComputerSwitches>) -> Self {
        Self { computers, asleep: RefCell::default() }
    }

    /// At each change of a session: off when it rests or closes, or once it may not have the Mac apps any more.
    pub fn follow(&self, info: &SessionInfo) {
        let gone = info.resting == Some(true) || info.state == SessionState::Closed;
        if gone && !self.asleep.borrow().contains(&info.id) {
            self.computers.rest(&info.id);
        }
        if gone {
            self.asleep.borrow_mut().insert(info.id.clone());
        } else {
            self.asleep.borrow_mut().remove(&info.id);
        }
        if !may_use_computer(info) {
            self.computers.turn_off(&info.id);
        }
    }

    /// What the page asks for a session (`devices` keeps it to the computer's own browsers). Done when this returns; what
    /// it returns waits for the end of the check, the install or the click. Err: why not, in the user's language.
    pub fn command(&self, support: ComputerSupport, session: &SessionInfo, action: ComputerCommand) -> Result<LocalBoxFuture<'static, ()>, &'static str> {
        let done = || ready(()).boxed_local();
        if action == ComputerCommand::Off {
            self.computers.turn_off(&session.id);
            return Ok(done());
        }
        if support != ComputerSupport::Yes {
            return Err(st().computer.unsupported);
        }
        if !may_use_computer(session) {
            return Err(st().computer.not_here);
        }
        Ok(match action {
            ComputerCommand::On => {
                // a session already closed or at rest is not taken for one that closes now
                self.follow(session);
                self.computers.turn_on(&session.id)
            }
            ComputerCommand::Resume => {
                self.computers.resume();
                done()
            }
            ComputerCommand::Install => self.computers.install(),
            ComputerCommand::Check => self.computers.check(),
            ComputerCommand::AskScreen => self.computers.ask(Permission::Screen),
            ComputerCommand::AskAccessibility => self.computers.ask(Permission::Accessibility),
            ComputerCommand::OpenScreen => self.computers.open_pane(Permission::Screen),
            ComputerCommand::OpenAccessibility => self.computers.open_pane(Permission::Accessibility),
            // Off is done above; a word this server does not know asks for nothing
            ComputerCommand::Off | ComputerCommand::Other(_) => done(),
        })
    }
}
