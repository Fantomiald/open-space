//! A screen nobody sees, where the window the agent uses is put meanwhile: covered by the user's, some apps stop drawing
//! theirs. It has a driver of its own, so that ending the agent's at once still gives the windows back.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use tokio::task::{JoinHandle, spawn_local};
use tokio::time::{sleep, timeout};

use super::super::driver::{Driver, DriverError, Size, Target};
use super::super::rules::gate::Bounds;
use super::{ComputerDriver, ComputerServer};

const SIZE: Size = Size { width: 1920.0, height: 1200.0 };
const MENU_BAR: f64 = 40.0;
/// a window just moved draws itself again before it is looked at
const DRAWN: Duration = Duration::from_millis(300);
/// a driver that does not answer is ended all the same
const CLOSE: Duration = Duration::from_secs(3);
/// past this, the agent goes on with the window where it is
const PLACE: Duration = Duration::from_secs(5);

fn inside(area: &Bounds, point: &Bounds) -> bool {
    point.x >= area.x && point.x < area.x + area.width && point.y >= area.y && point.y < area.y + area.height
}

#[derive(Clone)]
pub(super) struct Stage(Rc<Inner>);

struct Inner {
    drivers: Rc<dyn ComputerDriver>,
    server: Rc<dyn ComputerServer>,
    /// the windows moved, and where the user had them
    taken: RefCell<Vec<(Target, Bounds)>>,
    driver: RefCell<Option<Rc<dyn Driver>>>,
    /// one thing at a time: a window is not given back while it is being moved
    lane: tokio::sync::Mutex<()>,
    /// how many times it was closed: a move asked before the last one does nothing any more
    closed: Cell<u64>,
}

impl Stage {
    pub(super) fn new(drivers: Rc<dyn ComputerDriver>, server: Rc<dyn ComputerServer>) -> Self {
        Self(Rc::new(Inner { drivers, server, taken: RefCell::default(), driver: RefCell::default(), lane: tokio::sync::Mutex::default(), closed: Cell::new(0) }))
    }

    pub(super) fn empty(&self) -> bool {
        self.0.taken.borrow().is_empty()
    }

    /// Puts a window there: whether it moved. One that cannot be moved, or has no place on a screen, stays where it is. A
    /// task of its own: the move goes to its end whether or not the call that asked for it is still waited for.
    pub(super) fn place(&self, target: Target) -> impl Future<Output = bool> + use<> {
        let (inner, asked) = (self.0.clone(), self.0.closed.get());
        let moving = spawn_local(async move {
            let _turn = inner.lane.lock().await;
            inner.move_window(target, asked).await.unwrap_or_else(|error| {
                inner.server.log("cannot move a window out of the way", &error.message);
                false
            })
        });
        async move { matches!(timeout(PLACE, moving).await, Ok(Ok(true))) }
    }

    /// Every window back where the user had it, and the screen gone.
    pub(super) fn give_back(&self) -> JoinHandle<()> {
        let inner = self.0.clone();
        spawn_local(async move {
            let _turn = inner.lane.lock().await;
            inner.give_back().await;
        })
    }

    /// Gives the windows back, then ends its driver.
    pub(super) fn close(&self) -> JoinHandle<()> {
        let inner = self.0.clone();
        inner.closed.set(inner.closed.get() + 1);
        spawn_local(async move {
            let back = async {
                let _turn = inner.lane.lock().await;
                inner.give_back().await;
                inner.end_driver();
            };
            if timeout(CLOSE, back).await.is_err() {
                inner.end_driver();
            }
        })
    }
}

impl Inner {
    async fn ready(&self) -> Result<Rc<dyn Driver>, DriverError> {
        let running = self.driver.borrow().clone().filter(|driver| driver.alive());
        if let Some(driver) = running {
            return Ok(driver);
        }
        let driver = self.drivers.start().await?;
        self.driver.replace(Some(driver.clone()));
        Ok(driver)
    }

    fn end_driver(&self) {
        let driver = self.driver.take();
        if let Some(driver) = driver {
            driver.kill();
        }
    }

    async fn move_window(&self, target: Target, asked: u64) -> Result<bool, DriverError> {
        let driver = self.ready().await?;
        // closed while the driver started: nothing would give this window back
        if self.closed.get() != asked {
            self.end_driver();
            return Ok(false);
        }
        let Some(window) = driver.windows(target.pid).await?.into_iter().find(|each| each.id == target.window_id) else { return Ok(false) };
        let screen = driver.agent_screen().await?;
        if screen.is_some_and(|screen| inside(&screen, &window.bounds)) {
            return Ok(false);
        }
        let area = match screen {
            Some(screen) => screen,
            None => driver.add_agent_screen(SIZE).await?,
        };
        {
            let mut taken = self.taken.borrow_mut();
            if !taken.iter().any(|(each, _)| each.window_id == target.window_id) {
                taken.push((target, window.bounds));
            }
        }
        let width = window.bounds.width.min(area.width);
        let height = window.bounds.height.min(area.height - MENU_BAR);
        driver.set_frame(target, Bounds { x: area.x, y: area.y + MENU_BAR, width, height }).await?;
        sleep(DRAWN).await;
        Ok(true)
    }

    async fn give_back(&self) {
        if self.taken.borrow().is_empty() {
            return;
        }
        let back = async {
            let driver = self.ready().await?;
            let taken = self.taken.take();
            for (target, bounds) in taken {
                if let Err(error) = driver.set_frame(target, bounds).await {
                    self.server.log("cannot give a window back", &error.message);
                }
            }
            driver.remove_agent_screen().await
        };
        if let Err(error) = back.await {
            self.server.log("cannot give the windows back", &error.message);
        }
    }
}
