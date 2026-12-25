//! The app of each session's folder on its device, its log, and the apps the device holds.

use std::collections::BTreeMap;

use super::Change;
use crate::protocol::{AppLog, InstalledApp, Message, SimulatorApp};
use crate::rules::simulator_app::MAX_APP_LOGS;
use crate::state::Effects;

#[derive(Default)]
pub struct Apps {
    all: BTreeMap<String, SimulatorApp>,
    logs: BTreeMap<String, Vec<AppLog>>,
    installed: BTreeMap<String, Vec<InstalledApp>>,
    folders: Vec<String>,
}

impl Apps {
    pub fn of(&self, id: &str) -> Option<&SimulatorApp> {
        self.all.get(id)
    }

    pub fn log(&self, id: &str) -> &[AppLog] {
        self.logs.get(id).map_or(&[], Vec::as_slice)
    }

    /// None until asked for, with `SimulatorAppAction::Installed`.
    pub fn installed(&self, id: &str) -> Option<&[InstalledApp]> {
        self.installed.get(id).map(Vec::as_slice)
    }

    /// The sessions' folders that hold an iOS app.
    pub fn folders(&self) -> &[String] {
        &self.folders
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::Hello { simulator_apps, ios_folders, .. } => {
                let told = simulator_apps.clone().unwrap_or_default();
                for id in self.all.keys().chain(told.keys()) {
                    effects.changed(Change::App(id.clone()));
                }
                *self = Self { all: told, folders: ios_folders.clone().unwrap_or_default(), ..Self::default() };
                effects.changed(Change::Folders);
            }
            Message::SimulatorApp { session_id, app } => {
                if let Some(app) = app {
                    self.all.insert(session_id.clone(), (**app).clone());
                } else {
                    self.all.remove(session_id);
                    self.installed.remove(session_id);
                    if self.logs.remove(session_id).is_some() {
                        effects.changed(Change::Log(session_id.clone()));
                    }
                }
                effects.changed(Change::App(session_id.clone()));
            }
            Message::SimulatorLog { session_id, entries, cleared } => {
                let known = self.logs.entry(session_id.clone()).or_default();
                if *cleared {
                    known.clear();
                }
                merge(known, entries);
                effects.changed(Change::Log(session_id.clone()));
            }
            Message::InstalledApps { session_id, apps } => {
                self.installed.insert(session_id.clone(), apps.clone());
                effects.changed(Change::App(session_id.clone()));
            }
            Message::IosFolders { folders } => {
                self.folders.clone_from(folders);
                effects.changed(Change::Folders);
            }
            _ => {}
        }
    }
}

/// Adds the lines just told: one sent again (its level known better) takes its own place (`mergeLogs`,
/// src/state/simulator-app.ts).
fn merge(known: &mut Vec<AppLog>, told: &[AppLog]) {
    for entry in told {
        match known.iter_mut().rfind(|line| line.n == entry.n) {
            Some(line) => line.clone_from(entry),
            None => known.push(entry.clone()),
        }
    }
    known.drain(..known.len().saturating_sub(MAX_APP_LOGS));
}
