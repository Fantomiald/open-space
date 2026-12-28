//! The computer while sessions work: kept awake, its lid closed too when the user allowed it, and the desktop app told
//! what it needs of the sessions. The old worktrees and the caches left are cleaned on the same kind of timer.

use std::cell::{Cell, OnceCell, RefCell};
use std::io;
use std::rc::{Rc, Weak};
use std::time::Duration;

use shared::types::{Num, PartialPreferences, SessionState};
use tokio::task::{AbortHandle, spawn_local};
use tokio::time::{MissedTickBehavior, interval, sleep};

use super::Area;
use crate::app::hub::Hub;
use crate::base::now_ms;
use crate::i18n::st;
use crate::keys::app_port::AppMessage;
use crate::power::awake::Awake;
use crate::power::lid::{Lid, LidSystem, MacLid};

const TELL_EVERY: Duration = Duration::from_secs(2);
const FIRST_CLEANING: Duration = Duration::from_secs(5 * 60);
const CLEAN_EVERY: Duration = Duration::from_secs(3 * 60 * 60);

pub struct Power {
    hub: Rc<Hub>,
    awake: RefCell<Awake>,
    lid: OnceCell<Rc<Lid>>,
    /// what the desktop app was last told
    told: Cell<Option<(usize, bool)>>,
    /// macOS's password dialog is open
    asking: Cell<bool>,
    timers: RefCell<Vec<AbortHandle>>,
}

impl Power {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone(), awake: RefCell::new(Awake::of_this_computer()), lid: OnceCell::new(), told: Cell::default(), asking: Cell::default(), timers: RefCell::default() }
    }

    /// Keeps the computer awake while a session works, and tells the desktop app what it needs of the sessions.
    pub fn tell(&self) {
        let Some(app) = self.hub.app().filter(|app| app.ready() && !self.hub.stopping()) else { return };
        let working = app.sessions.manager.list().iter().filter(|session| matches!(session.state, SessionState::Work | SessionState::Starting)).count();
        let (keep, lid_wanted) = {
            let preferences = &self.hub.settings.borrow().preferences;
            (preferences.keep_awake, preferences.lid_awake)
        };
        let awake = keep && working > 0;
        if let Some(lid) = self.lid.get() {
            // the change goes on by itself
            drop(lid.keep(awake && lid_wanted));
        }
        match &self.hub.app_port {
            None => self.awake.borrow_mut().keep(awake),
            Some(port) => {
                if self.told.replace(Some((working, awake))) != Some((working, awake)) {
                    port.post(AppMessage::Host { working, awake });
                }
            }
        }
    }

    /// Turns the lid's setting on once the user typed their password: the other settings do not wait for it.
    pub fn allow_lid(&self) {
        let Some(lid) = self.lid.get().cloned() else { return };
        if self.asking.replace(true) {
            return;
        }
        let hub = self.hub.clone();
        spawn_local(async move {
            let allowed = lid.allow(st().lid_password).await;
            let Some(app) = hub.app() else { return };
            app.power.asking.set(false);
            if !allowed || hub.stopping() {
                return;
            }
            let changes = PartialPreferences { lid_awake: Some(true), ..PartialPreferences::default() };
            let saved = hub.settings.borrow_mut().update(changes, None).map(drop);
            if let Err(error) = saved {
                hub.log("cannot keep the computer awake with its lid closed", Some(&error.to_string()));
                return;
            }
            app.power.tell();
            app.accounts.preferences_changed();
        });
    }

    /// The setting is off: the sleep given back and the rule removed.
    pub fn forget_lid(&self) {
        if let Some(lid) = self.lid.get().cloned() {
            spawn_local(async move { lid.forget().await });
        }
    }

    /// Keeps what the last cleaning freed, for the settings to say.
    fn tell_freed(&self, bytes: u64) {
        let changes = PartialPreferences { caches_freed: Some(Num(bytes as f64)), ..PartialPreferences::default() };
        let saved = self.hub.settings.borrow_mut().update(changes, None).map(drop);
        if let Err(error) = saved {
            self.hub.log("cannot keep what the cleaning freed", Some(&error.to_string()));
            return;
        }
        if let Some(app) = self.hub.app() {
            app.accounts.preferences_changed();
        }
    }

    fn every(&self, first: Duration, period: Duration, run: impl AsyncFn(Rc<Hub>) + 'static) {
        let hub: Weak<Hub> = Rc::downgrade(&self.hub);
        let timer = spawn_local(async move {
            sleep(first).await;
            let mut ticks = interval(period);
            ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                ticks.tick().await;
                let Some(hub) = hub.upgrade().filter(|hub| !hub.stopping()) else { return };
                run(hub).await;
            }
        });
        self.timers.borrow_mut().push(timer.abort_handle());
    }
}

impl Area for Power {
    async fn start(&self) -> io::Result<()> {
        let data = self.hub.config().data_dir.clone();
        let system = cfg!(target_os = "macos").then(|| Box::new(MacLid::new(&data)) as Box<dyn LidSystem>);
        self.lid.get_or_init(|| Lid::new(system, Box::new(|| now_ms() as f64)));
        Ok(())
    }

    fn listening(&self) {
        self.every(Duration::ZERO, TELL_EVERY, async |hub| {
            if let Some(app) = hub.app() {
                app.power.tell();
            }
        });
        self.every(FIRST_CLEANING, CLEAN_EVERY, async |hub| {
            if let Some(app) = hub.app() {
                let now = now_ms() as f64;
                app.sessions.manager.clean_old_worktrees(now).await;
                let freed = app.sessions.manager.clean_caches(now).await;
                if freed > 0 {
                    app.power.tell_freed(freed);
                }
            }
        });
    }

    async fn shutdown(&self) {
        self.timers.borrow_mut().drain(..).for_each(|timer| timer.abort());
        self.awake.borrow_mut().keep(false);
        // the process that holds the lid's sleep gives it back as its input closes with this one
        if let Some(lid) = self.lid.get() {
            lid.keep(false).await;
        }
    }
}
