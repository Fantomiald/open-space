//! The settings of a session's simulator or emulator (an emulator's are android/settings.rs), to test an app (shared/simulator-settings.ts): read from the device each time,
//! since the user changes them in iOS too, and set through simctl. The user and the agent set the same ones.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use shared::lists::simulator::{is_bundle_id, is_route, openable_url, place_of, push_payload};
use shared::types::{Appearance, PermissionAnswer, Record, SimulatorSettings, SimulatorSettingsAction, TextSize};

use super::android::settings::{read_android, set_android};
use super::android::{Adb, is_android};
use super::{Ask, Run, RunOptions, Tell};

const XCRUN: &str = "/usr/bin/xcrun";
const SQLITE: &str = "/usr/bin/sqlite3";
const PLUTIL: &str = "/usr/bin/plutil";
const SET: Duration = Duration::from_secs(60);
/// The permissions simctl can answer for an app; the camera is not among them.
const PERMISSIONS: [&str; 8] = ["photos", "location", "contacts", "calendar", "reminders", "microphone", "motion", "media-library"];

/// iOS's own names of the permissions, in the device's database; the location has a file of its own.
fn permission_of(service: &str) -> Option<&'static str> {
    match service {
        "kTCCServicePhotos" => Some("photos"),
        "kTCCServiceAddressBook" => Some("contacts"),
        "kTCCServiceCalendar" => Some("calendar"),
        "kTCCServiceReminders" => Some("reminders"),
        "kTCCServiceMicrophone" => Some("microphone"),
        "kTCCServiceMotion" => Some("motion"),
        "kTCCServiceMediaLibrary" => Some("media-library"),
        _ => None,
    }
}

/// What iOS answered to an app, as the device's database holds it ("kTCCServicePhotos|2" a line) and its location file.
pub fn answers_of(rows: &str, location: &str) -> Record<PermissionAnswer> {
    let mut answers: Record<PermissionAnswer> = PERMISSIONS.iter().map(|permission| ((*permission).to_owned(), PermissionAnswer::Ask)).collect();
    for row in rows.lines() {
        let mut columns = row.trim().split('|');
        let Some(permission) = columns.next().and_then(permission_of) else { continue };
        let granted = columns.next().and_then(|value| value.parse::<f64>().ok()).is_some_and(|value| value >= 2.0);
        answers.insert(permission.to_owned(), if granted { PermissionAnswer::Granted } else { PermissionAnswer::Denied });
    }
    let allowed = location.trim().parse::<f64>().unwrap_or(f64::NAN);
    if allowed >= 1.0 {
        answers.insert("location".to_owned(), if allowed > 1.0 { PermissionAnswer::Granted } else { PermissionAnswer::Denied });
    }
    answers
}

pub struct SettingsDeps {
    pub run: Run,
    /// where Xcode keeps the devices
    pub devices: PathBuf,
    pub live_device: Ask<Option<String>>,
    /// asks `adb` about an Android emulator live in a session
    pub adb: Ask<Adb>,
    /// the app launched in the session, for whom no other is named
    pub app_of: Ask<Option<String>>,
    /// a file sent by the page, None when it is unknown or no picture, video nor contact
    pub media: Ask<Option<PathBuf>>,
    /// blanks the session's device, and starts it again
    pub erase: Box<dyn Fn(String) -> LocalBoxFuture<'static, Result<(), String>>>,
    pub on_state: Tell<SimulatorSettings>,
}

pub struct SettingsControl {
    deps: SettingsDeps,
    /// where each device was put: simctl does not say it
    places: RefCell<HashMap<String, String>>,
    /// one thing at a time for a session: the last one asked is the last one done and told
    queues: RefCell<HashMap<String, Rc<tokio::sync::Mutex<()>>>>,
}

const NO_DEVICE: &str = "no simulator is live in this session";

/// The app an action is about, when it names one.
fn app_of(action: &SimulatorSettingsAction) -> Option<&str> {
    use SimulatorSettingsAction as A;
    match action {
        A::Read { bundle_id } => bundle_id.as_deref(),
        A::Permission { bundle_id, .. } | A::AskAgain { bundle_id } | A::Notify { bundle_id, .. } => Some(bundle_id),
        _ => None,
    }
}

impl SettingsControl {
    pub fn new(deps: SettingsDeps) -> Self {
        Self { deps, places: RefCell::default(), queues: RefCell::default() }
    }

    /// Does what is asked, then tells the settings as they are, refused or not: the page shows nothing the device did not
    /// take.
    pub async fn act(&self, session_id: &str, action: SimulatorSettingsAction) -> Result<SimulatorSettings, String> {
        let queue = self.queues.borrow_mut().entry(session_id.to_owned()).or_default().clone();
        let done = {
            let _turn = queue.lock().await;
            self.apply(session_id, action).await
        };
        // the last one out takes the queue with it
        let mut queues = self.queues.borrow_mut();
        if Rc::strong_count(&queue) == 2 {
            queues.remove(session_id);
        }
        done
    }

    async fn apply(&self, session_id: &str, action: SimulatorSettingsAction) -> Result<SimulatorSettings, String> {
        let udid = self.device(session_id)?;
        let done = if action == SimulatorSettingsAction::Erase {
            (self.deps.erase)(session_id.to_owned()).await.inspect(|()| drop(self.places.borrow_mut().remove(&udid)))
        } else {
            self.set(&udid, &action).await
        };
        if let Err(failed) = &done
            && (self.deps.live_device)(session_id).is_none()
        {
            return Err(failed.clone());
        }
        let settings = self.read(session_id, app_of(&action)).await?;
        (self.deps.on_state)(session_id, settings.clone());
        done.map(|()| settings)
    }

    async fn set(&self, udid: &str, action: &SimulatorSettingsAction) -> Result<(), String> {
        use SimulatorSettingsAction as A;
        // an app's identifier is never an option of a command
        if app_of(action).is_some_and(|id| !is_bundle_id(id)) {
            return Err("this is no app".to_owned());
        }
        if is_android(udid) {
            set_android(&(self.deps.adb)(udid), action, &|upload| (self.deps.media)(upload)).await?;
            // the device does not say where it was put either
            if let A::Place { place: Some(place) } = action {
                self.places.borrow_mut().insert(udid.to_owned(), place.clone());
            }
            return Ok(());
        }
        let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>();
        let args = match action {
            A::Read { .. } | A::Erase => return Ok(()),
            A::Appearance { value } => words(&["ui", udid, "appearance", value.as_str()]),
            A::Contrast { on } => words(&["ui", udid, "increase_contrast", if *on { "enabled" } else { "disabled" }]),
            A::TextSize { value } => words(&["ui", udid, "content_size", value.as_str()]),
            A::Place { place } => return self.go_to(udid, place.as_deref()).await,
            A::Permission { bundle_id, permission, answer } => {
                let verb = match answer {
                    PermissionAnswer::Ask => "reset",
                    PermissionAnswer::Granted => "grant",
                    PermissionAnswer::Denied => "revoke",
                    PermissionAnswer::Other(_) => return Err("unknown answer".to_owned()),
                };
                words(&["privacy", udid, verb, permission.as_str(), bundle_id])
            }
            A::AskAgain { bundle_id } => words(&["privacy", udid, "reset", "all", bundle_id]),
            A::Notify { bundle_id, payload } => {
                let payload = push_payload(payload).ok_or("this is no notification")?;
                return self.simctl(words(&["push", udid, bundle_id, "-"]), Some(payload)).await;
            }
            A::Open { url } => words(&["openurl", udid, &openable_url(url).ok_or("this link cannot be opened")?]),
            A::Media { uploads } => {
                let files: Option<Vec<PathBuf>> = uploads.iter().map(|upload| (self.deps.media)(upload)).collect();
                let files = files.filter(|files| !files.is_empty()).ok_or("no picture, video nor contact")?;
                let mut args = words(&["addmedia", udid]);
                args.extend(files.iter().map(|file| file.to_string_lossy().into_owned()));
                args
            }
        };
        self.simctl(args, None).await
    }

    async fn go_to(&self, udid: &str, place: Option<&str>) -> Result<(), String> {
        let point = match place {
            Some(place) if is_route(place) => Some(place.to_owned()),
            Some(place) => Some(place_of(place).ok_or("unknown place")?),
            None => None,
        };
        let mut args = vec!["location".to_owned(), udid.to_owned()];
        match &point {
            None => args.push("clear".to_owned()),
            Some(point) => args.extend([if is_route(point) { "run" } else { "set" }.to_owned(), point.clone()]),
        }
        self.simctl(args, None).await?;
        match point {
            Some(point) => drop(self.places.borrow_mut().insert(udid.to_owned(), point)),
            None => drop(self.places.borrow_mut().remove(udid)),
        }
        Ok(())
    }

    pub async fn read(&self, session_id: &str, app: Option<&str>) -> Result<SimulatorSettings, String> {
        let udid = self.device(session_id)?;
        let bundle_id = app.map(str::to_owned).or_else(|| (self.deps.app_of)(session_id)).filter(|id| is_bundle_id(id));
        if is_android(&udid) {
            let place = self.places.borrow().get(&udid).cloned();
            return Ok(read_android(&(self.deps.adb)(&udid), bundle_id.as_deref(), place).await);
        }
        let option = async |name: &str| {
            let args = ["simctl", "ui", &udid, name].map(str::to_owned);
            (self.deps.run)(XCRUN, &args, RunOptions::default()).await.stdout.trim().to_owned()
        };
        let answers = async {
            match &bundle_id {
                Some(bundle_id) => self.answers(&udid, bundle_id).await,
                None => None,
            }
        };
        let (appearance, contrast, size, permissions) = tokio::join!(option("appearance"), option("increase_contrast"), option("content_size"), answers);
        Ok(SimulatorSettings {
            appearance: ["light", "dark"].contains(&appearance.as_str()).then(|| if appearance == "light" { Appearance::Light } else { Appearance::Dark }),
            contrast: match contrast.as_str() {
                "enabled" => Some(true),
                "disabled" => Some(false),
                _ => None,
            },
            text_size: serde_json::from_value::<TextSize>(size.into()).ok().filter(|size| !matches!(size, TextSize::Other(_))),
            sizes: None,
            place: self.places.borrow().get(&udid).cloned(),
            bundle_id,
            permissions,
        })
    }

    /// An app's identifier holds letters, digits, dots, underscores and dashes only: it goes in the query as it is.
    async fn answers(&self, udid: &str, bundle_id: &str) -> Option<Record<PermissionAnswer>> {
        let library = self.deps.devices.join(udid).join("data").join("Library");
        let file = |folder: &str, name: &str| library.join(folder).join(name).to_string_lossy().into_owned();
        let query = format!("select service, auth_value from access where client = '{bundle_id}'");
        let database = ["-readonly".to_owned(), file("TCC", "TCC.db"), query];
        let key = format!("i{}:.Authorization", bundle_id.replace('.', "\\."));
        let clients = ["-extract".to_owned(), key, "raw".to_owned(), "-o".to_owned(), "-".to_owned(), file("Caches/locationd", "clients.plist")];
        let (rows, location) = tokio::join!((self.deps.run)(SQLITE, &database, RunOptions::default()), (self.deps.run)(PLUTIL, &clients, RunOptions::default()));
        (rows.code == 0).then(|| answers_of(&rows.stdout, if location.code == 0 { &location.stdout } else { "" }))
    }

    fn device(&self, session_id: &str) -> Result<String, String> {
        (self.deps.live_device)(session_id).ok_or_else(|| NO_DEVICE.to_owned())
    }

    async fn simctl(&self, args: Vec<String>, input: Option<String>) -> Result<(), String> {
        let verb = args.first().cloned().unwrap_or_default();
        let all: Vec<String> = std::iter::once("simctl".to_owned()).chain(args).collect();
        let done = (self.deps.run)(XCRUN, &all, RunOptions { input, timeout: Some(SET), env: &[] }).await;
        match done.code {
            0 => Ok(()),
            _ if done.stderr.is_empty() => Err(format!("simctl {verb}")),
            _ => Err(done.stderr),
        }
    }
}
