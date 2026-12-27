//! The sessions' simulators and phones, as the server told them (the `simulator...` of `src/state/sessions.ts`): the
//! devices here, and in a file each what is on their screen, how they are set, their apps, and what Android needs.
//! A device is named by its session, or `<session>.<place>` for one beside it (`rules::simulator::simulator_id`).

mod android;
pub mod app;
mod elements;
pub mod pick;
mod settings;

use std::collections::BTreeMap;

use super::Effects;
use crate::protocol::{Message, SimulatorDevice, SimulatorPhase, SimulatorState, SimulatorSupport};

pub use android::Android;
pub use app::Apps;
pub use elements::Elements;
pub use settings::Settings;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// a device started, changed or went
    Device(String),
    /// the devices to pick from
    Devices,
    /// whether this computer runs simulators, or emulators
    Support,
    Elements(String),
    Settings(String),
    /// the app of a session's folder, or those its device holds
    App(String),
    Log(String),
    /// the folders that hold an iOS app
    Folders,
}

#[derive(Default)]
pub struct Simulators {
    all: BTreeMap<String, SimulatorState>,
    support: Option<SimulatorSupport>,
    devices: Option<Vec<SimulatorDevice>>,
    pub elements: Elements,
    pub settings: Settings,
    pub apps: Apps,
    pub android: Android,
}

impl Simulators {
    /// The devices running, by id.
    pub fn all(&self) -> &BTreeMap<String, SimulatorState> {
        &self.all
    }

    pub fn support(&self) -> SimulatorSupport {
        self.support.clone().unwrap_or(SimulatorSupport::NotMac)
    }

    /// The devices to pick from, none until asked for with `SimulatorAction::Devices`.
    pub fn devices(&self) -> Option<&[SimulatorDevice]> {
        self.devices.as_deref()
    }

    pub fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::Hello { simulators, simulator_support, .. } => {
                let told = simulators.clone().unwrap_or_default();
                for id in self.all.keys().chain(told.keys()) {
                    effects.changed(Change::Device(id.clone()));
                }
                self.all = told;
                self.support.clone_from(simulator_support);
                effects.changed(Change::Support);
            }
            Message::Simulator { session_id, simulator } => {
                match simulator {
                    Some(simulator) => self.all.insert(session_id.clone(), (**simulator).clone()),
                    None => self.all.remove(session_id),
                };
                effects.changed(Change::Device(session_id.clone()));
                // another device, or the same one made blank: its settings are asked again
                if self.all.get(session_id).is_none_or(|simulator| simulator.phase != SimulatorPhase::Live) {
                    self.settings.forget(session_id, effects);
                }
            }
            Message::SimulatorDevices { devices } => {
                self.devices = Some(devices.clone());
                effects.changed(Change::Devices);
            }
            Message::SimulatorSupport { support } => {
                self.support = Some(support.clone());
                effects.changed(Change::Support);
            }
            _ => {}
        }
        self.elements.hear(message, effects);
        self.settings.hear(message, effects);
        self.apps.hear(message, effects);
        self.android.hear(message, effects);
    }
}
