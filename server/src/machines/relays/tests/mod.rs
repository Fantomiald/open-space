//! The tests of the old `machine-relays.test.ts`, machine-files.test.ts and machine-notices.test.ts, with the stand-in
//! machine of the link's tests.

mod files;
mod notices;
mod relays;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use shared::types::{AttentionKind, MachineState, SessionInfo};

use super::{MachineRelays, RelayOptions};
use crate::machines::link::tests::{StandIn, until};
use crate::machines::link::{Machines, PairOptions, Timing};

/// a silent link is dead after 120 ms here, 20 s for real
const TIMING: Timing = Timing {
    ping: Duration::from_millis(30),
    dead: Duration::from_millis(120),
    min_retry: Duration::from_millis(5),
    max_retry: Duration::from_millis(40),
    stale: Duration::from_secs(300),
};
const POLL: Duration = Duration::from_millis(5);

/// A machine linked to this computer, not watched yet.
struct World {
    machine: StandIn,
    machines: Rc<Machines>,
    id: String,
    changes: Rc<Cell<usize>>,
    told: Rc<RefCell<Vec<(AttentionKind, SessionInfo)>>>,
    _folder: tempfile::TempDir,
}

async fn pair(machine: &StandIn, machines: &Machines) -> String {
    let (offer, dial) = (machine.offer(), machine.dial());
    let on_code = |_: &str| drop(machine.approve(true));
    machines.pair(PairOptions { link: &offer, name: "laptop", on_code: &on_code, dial: &dial, poll: POLL }).await.unwrap().id
}

impl World {
    async fn new(machine: StandIn) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let machines = Rc::new(Machines::new(folder.path().join("machines.json")));
        let id = pair(&machine, &machines).await;
        Self { machine, machines, id, changes: Rc::default(), told: Rc::default(), _folder: folder }
    }

    fn options(&self, timing: Timing) -> RelayOptions {
        let (changes, told) = (self.changes.clone(), self.told.clone());
        RelayOptions {
            machines: self.machines.clone(),
            version: "2.6.2".into(),
            home: "/home/lina".into(),
            name: "laptop".into(),
            on_change: Box::new(move || changes.set(changes.get() + 1)),
            on_attention: Box::new(move |kind, session| told.borrow_mut().push((kind, session))),
            dial: Rc::new(self.machine.dial()),
            timing,
            poll: POLL,
        }
    }

    fn open(&self) -> MachineRelays {
        MachineRelays::new(self.options(TIMING))
    }

    fn own(&self, id: &str) -> String {
        format!("{}_{id}", self.id)
    }
}

fn state(relays: &MachineRelays) -> Option<MachineState> {
    relays.list().first().map(|machine| machine.info.state.clone())
}

async fn online(relays: &MachineRelays) {
    until("online", || state(relays) == Some(MachineState::Online) && !relays.list()[0].sessions.is_empty()).await;
}

async fn pause(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}
