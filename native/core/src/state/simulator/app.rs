//! The app of each session's folder on its device, its log, and the apps the device holds; what is shown of them
//! (`src/state/simulator-app.ts`), in pure functions.

use std::collections::BTreeMap;
use std::path::Path;

use super::Change;
use crate::protocol::{AppLog, AppLogLevel, AppPhase, BuildError, FoundApp, InstalledApp, Message, SimulatorApp};
use crate::rules::js::slice;
use crate::rules::simulator_app::{MAX_APP_LOGS, launch_progress};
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
        // numbered as they come: a new one is after all the others, and nothing is looked for
        let newer = known.last().is_none_or(|last| last.n < entry.n);
        match known.iter_mut().rfind(|line| !newer && line.n == entry.n) {
            Some(line) => line.clone_from(entry),
            None => known.push(entry.clone()),
        }
    }
    known.drain(..known.len().saturating_sub(MAX_APP_LOGS));
}

/// The app the button launches.
pub fn chosen(app: &SimulatorApp) -> Option<&FoundApp> {
    app.apps.iter().find(|each| Some(&each.id) == app.chosen.as_ref())
}

/// The lines of a level (all without one) that hold what is searched, whatever its case.
pub fn shown_logs(entries: &[AppLog], level: Option<&AppLogLevel>, query: &str) -> Vec<AppLog> {
    let wanted = query.trim().to_lowercase();
    let shown = |entry: &&AppLog| level.is_none_or(|level| entry.level == *level) && (wanted.is_empty() || entry.text.to_lowercase().contains(&wanted));
    entries.iter().filter(shown).cloned().collect()
}

/// The time left as an estimate deserves, in seconds: to the half minute, to ten seconds under a minute, and counted
/// down over the last ten.
pub fn round_left(ms: f64) -> f64 {
    let seconds = ms / 1000.0;
    if seconds <= 10.0 {
        seconds.ceil().max(1.0)
    } else if seconds < 55.0 {
        (seconds / 10.0).ceil() * 10.0
    } else {
        // half a minute more is rounded up, as `Math.round`
        (seconds / 30.0 + 0.5).floor().max(2.0) * 30.0
    }
}

/// How far a launch was last shown to be.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Shown {
    since: f64,
    share: f64,
}

impl Shown {
    /// How far the launch under way is now, from 0 to 1; none while no past launch tells. Never less than before: the past
    /// launch it is measured on changes as more is compiled.
    pub fn next(&mut self, app: &SimulatorApp, now: f64) -> Option<f64> {
        if self.since != app.since {
            *self = Self { since: app.since, share: 0.0 };
        }
        let share = launch_progress(app.since, app.usual.as_ref(), now).share?;
        self.share = self.share.max(share);
        Some(self.share)
    }
}

const MAX_TOLD: usize = 10;
const MAX_TEXT: usize = 4000;

/// Where an error is: its file, and its line when it is known.
pub fn place_of(error: &BuildError) -> String {
    if error.line > 0 { format!("{}:{}", error.file, error.line) } else { error.file.clone() }
}

/// What went wrong, for the session to read: the compiler's errors, else the end of what the step printed, else the
/// log's errors.
pub fn trouble_of(app: &SimulatorApp, logs: &[AppLog]) -> String {
    let failed = app.phase == AppPhase::Failed;
    if failed && !app.errors.is_empty() {
        let told = app.errors.iter().take(MAX_TOLD).map(|error| match error.file.as_str() {
            "" => error.message.clone(),
            _ => format!("{} {}", place_of(error), error.message),
        });
        return slice(&told.collect::<Vec<_>>().join("\n"), 0, MAX_TEXT);
    }
    let wrong: Vec<&str> = logs.iter().filter(|entry| entry.level == AppLogLevel::Error).map(|entry| entry.text.as_str()).collect();
    let errors = wrong[wrong.len().saturating_sub(MAX_TOLD)..].join("\n");
    let text = if failed || errors.is_empty() { app.output.trim() } else { errors.trim() };
    let length = text.encode_utf16().count();
    slice(text, length.saturating_sub(MAX_TEXT), length)
}

/// Whether what is dragged over a device may be an app, rather than a picture for the message: an app of the Mac is a
/// folder, an Android one a file.
pub fn may_hold_app(path: &Path, folder: bool) -> bool {
    folder || ends(path, "app") || ends(path, "apk")
}

/// Whether it is an app for this device.
pub fn is_app(path: &Path, folder: bool, android: bool) -> bool {
    folder != android && ends(path, if android { "apk" } else { "app" })
}

fn ends(path: &Path, with: &str) -> bool {
    path.extension().is_some_and(|extension| extension == with)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PastLaunch;

    fn line(n: u64, text: &str, level: AppLogLevel) -> AppLog {
        AppLog { n, at: n as f64, level, text: text.to_owned().into() }
    }

    fn info(n: u64) -> AppLog {
        line(n, &format!("line {n}"), AppLogLevel::Info)
    }

    fn numbers(entries: &[AppLog]) -> Vec<u64> {
        entries.iter().map(|entry| entry.n).collect()
    }

    /// puts a line sent again in its own place, and keeps the last ones
    #[test]
    fn puts_a_line_sent_again_in_its_own_place() {
        let mut known = vec![info(1), info(2)];
        merge(&mut known, &[line(1, "no picture", AppLogLevel::Warn), info(3)]);
        assert_eq!(numbers(&known), [1, 2, 3]);
        assert_eq!((&known[0].level, &known[1].level), (&AppLogLevel::Warn, &AppLogLevel::Info));
        let mut many = vec![info(0)];
        merge(&mut many, &(1..=MAX_APP_LOGS as u64).map(info).collect::<Vec<_>>());
        assert_eq!((many.len(), many[0].n), (MAX_APP_LOGS, 1));
    }

    /// narrows to a level and to what is searched
    #[test]
    fn narrows_to_a_level_and_to_what_is_searched() {
        let logs = [line(1, "GET /hikes", AppLogLevel::Info), line(2, "Hike not found", AppLogLevel::Error), line(3, "picture", AppLogLevel::Warn)];
        assert_eq!(numbers(&shown_logs(&logs, None, " HIKE ")), [1, 2]);
        assert_eq!(numbers(&shown_logs(&logs, Some(&AppLogLevel::Error), "")), [2]);
    }

    /// tells the time left no closer than an estimate can
    #[test]
    fn tells_the_time_left_no_closer_than_an_estimate_can() {
        let left = [0.0, 2400.0, 9900.0, 10_000.0, 12_000.0, 54_000.0, 56_000.0, 80_000.0, 108_000.0, 290_000.0].map(round_left);
        assert_eq!(left, [1.0, 3.0, 10.0, 10.0, 20.0, 60.0, 60.0, 90.0, 120.0, 300.0]);
    }

    #[test]
    fn what_is_shown_of_a_launch_never_goes_back() {
        let usual = |ms| Some(PastLaunch { ms, built: 1, whole: false });
        let mut app = SimulatorApp { since: 1000.0, usual: None, ..SimulatorApp::default() };
        let mut shown = Shown::default();
        assert_eq!(shown.next(&app, 2000.0), None);
        app.usual = usual(10_000.0);
        assert_eq!(shown.next(&app, 6000.0), Some(0.5));
        // more is compiled than the last time: it is measured on a longer launch
        app.usual = usual(50_000.0);
        assert_eq!(shown.next(&app, 7000.0), Some(0.5));
        assert_eq!(shown.next(&app, 41_000.0), Some(0.8));
        // the clock of the computer was put back
        assert_eq!(shown.next(&app, 0.0), Some(0.8));
        app.since = 90_000.0;
        assert_eq!(shown.next(&app, 95_000.0), Some(0.1), "another launch starts over");
    }

    /// gives the compiler’s errors, else the output, else the log’s errors
    #[test]
    fn gives_the_errors_else_the_output_else_the_log() {
        let error = |file: &str, line, message: &str| BuildError { file: file.into(), line, message: message.into(), code: String::new() };
        let of = |phase, errors, output: &str, logs: &[AppLog]| trouble_of(&SimulatorApp { phase, errors, output: output.into(), ..SimulatorApp::default() }, logs);
        let errors = vec![error("App.swift", 15, "Cannot find x"), error("", 0, "No profile")];
        assert_eq!(of(AppPhase::Failed, errors, "long", &[]), "App.swift:15 Cannot find x\nNo profile");
        assert_eq!(of(AppPhase::Failed, vec![], " pod: not found\n", &[line(1, "old", AppLogLevel::Error)]), "pod: not found");
        assert_eq!(of(AppPhase::Crashed, vec![], "printed", &[info(1), line(2, "Fatal error", AppLogLevel::Error)]), "Fatal error");
        assert_eq!(of(AppPhase::Crashed, vec![], "printed", &[]), "printed");
        let long = of(AppPhase::Failed, vec![], &format!("é{}", "x".repeat(MAX_TEXT)), &[]);
        assert_eq!((long.len(), long.starts_with('x')), (MAX_TEXT, true), "its end");
    }

    /// is told from a picture
    #[test]
    fn is_told_from_a_picture() {
        let may = |name: &str, folder| may_hold_app(Path::new(name), folder);
        assert!(may("Hikes.app", true) && may("some folder", true) && may("hikes.apk", false));
        assert!(!may("picture.png", false) && !may("notes.txt", false));
        let is = |name: &str, folder, android| is_app(Path::new(name), folder, android);
        assert!(is("Hikes.app", true, false) && is("hikes.apk", false, true));
        assert!(!is("some folder", true, false) && !is("Hikes.app", false, false) && !is("Hikes.app", true, true) && !is("hikes.apk", false, false));
    }
}
