//! A session's iOS simulator or Android emulator, its app and its settings (`shared/simulator.ts`,
//! `shared/simulator-app.ts`, `shared/simulator-settings.ts`). Their rules are in [`crate::rules`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Secret, is_false};

words!(SimulatorSupport { Ready = "ready", NoXcode = "noXcode", NotMac = "notMac", Intel = "intel" });
words!(AndroidSupport { Ready = "ready", NoSdk = "noSdk", NoEmulator = "noEmulator" });
words!(SimulatorOrientation { Portrait = "portrait", LandscapeLeft = "landscape_left" });
words!(SimulatorFold { Closed = "closed", Book = "book", Open = "open" });
words!(DevicePlatform { Android = "android" });
words!(DeviceFamily { Iphone = "iphone", Ipad = "ipad" });
words!(SimulatorPhase { Starting = "starting", Live = "live", Failed = "failed" });
words!(SimulatorStep { Erase = "erase", Boot = "boot", Picture = "picture" });
words!(SimulatorFailure { Timeout = "timeout", Boot = "boot", Picture = "picture", Off = "off" });
words!(SimulatorAct {
    Touch = "touch",
    Swipe = "swipe",
    Type = "type",
    Home = "home",
    Back = "back",
    Rotate = "rotate",
    Fold = "fold",
    Screenshot = "screenshot",
    Elements = "elements",
    Wait = "wait",
});
words!(FilmPhase { Starting = "starting", On = "on", Ending = "ending" });
words!(TouchType { Begin = "begin", Move = "move", End = "end" });
words!(SimulatorKey {
    Enter = "Enter",
    Escape = "Escape",
    Backspace = "Backspace",
    Delete = "Delete",
    Tab = "Tab",
    ArrowUp = "ArrowUp",
    ArrowDown = "ArrowDown",
    ArrowLeft = "ArrowLeft",
    ArrowRight = "ArrowRight",
});
words!(AppKind { Expo = "expo", ReactNative = "react-native", Xcode = "xcode", Gradle = "gradle" });
words!(AppConfiguration { Debug = "Debug", Release = "Release" });
words!(AppStep { Device = "device", Project = "project", Pods = "pods", Metro = "metro", Compile = "compile", Install = "install", Open = "open" });
words!(
    /// The compiler's errors, or the step that did not go through.
    AppFailure { Build = "build", Modules = "modules", Packages = "packages", Tool = "tool", Device = "device", Project = "project", Pods = "pods", Metro = "metro", Compile = "compile", Install = "install", Open = "open" }
);
words!(BesideState { Installing = "installing", Running = "running", Stopped = "stopped", Crashed = "crashed", Failed = "failed" });
words!(AppPhase { Idle = "idle", Launching = "launching", Running = "running", Stopped = "stopped", Crashed = "crashed", Failed = "failed" });
words!(Metro { Ours = "ours", Theirs = "theirs" });
words!(AppLogLevel { Info = "info", Warn = "warn", Error = "error" });
words!(Appearance { Light = "light", Dark = "dark" });
words!(TextSize {
    ExtraSmall = "extra-small",
    Small = "small",
    Medium = "medium",
    Large = "large",
    ExtraLarge = "extra-large",
    ExtraExtraLarge = "extra-extra-large",
    ExtraExtraExtraLarge = "extra-extra-extra-large",
    AccessibilityMedium = "accessibility-medium",
    AccessibilityLarge = "accessibility-large",
    AccessibilityExtraLarge = "accessibility-extra-large",
    AccessibilityExtraExtraLarge = "accessibility-extra-extra-large",
    AccessibilityExtraExtraExtraLarge = "accessibility-extra-extra-extra-large",
});
words!(Permission {
    Photos = "photos",
    Location = "location",
    Contacts = "contacts",
    Calendar = "calendar",
    Reminders = "reminders",
    Microphone = "microphone",
    Motion = "motion",
    MediaLibrary = "media-library",
    Camera = "camera",
    Notifications = "notifications",
});
words!(PermissionAnswer { Ask = "ask", Granted = "granted", Denied = "denied" });

/// A device to pick from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SimulatorDevice {
    pub udid: String,
    pub name: String,
    pub version: String,
    /// none for an iOS device
    pub platform: Option<DevicePlatform>,
    pub family: DeviceFamily,
    /// why it cannot start
    pub broken: Option<String>,
    pub booted: bool,
    /// the session it belongs to, when one holds it
    pub session_id: Option<String>,
    /// the last one a session started
    pub last: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SimulatorProblem {
    pub reason: SimulatorFailure,
    pub detail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SimulatorSize {
    pub width: u64,
    pub height: u64,
}

/// Where the agent last touched, as fractions of the screen; `touches` counts them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SimulatorPointer {
    pub x: f64,
    pub y: f64,
    pub touches: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SimulatorFilm {
    pub phase: FilmPhase,
    pub since: f64,
}

/// The last film, kept until it is thrown away.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SimulatorVideo {
    pub id: String,
    pub ms: f64,
    pub size: u64,
}

/// A session's simulator.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SimulatorState {
    pub udid: String,
    pub name: String,
    pub version: String,
    pub platform: Option<DevicePlatform>,
    pub family: DeviceFamily,
    pub phase: SimulatorPhase,
    pub step: SimulatorStep,
    pub since: f64,
    /// booted by the app, which shuts it down when the session rests
    pub owned: bool,
    pub failure: Option<SimulatorProblem>,
    pub orientation: SimulatorOrientation,
    /// how a folding device is folded
    pub fold: Option<SimulatorFold>,
    /// the pixels of the screen shown; none before its first picture
    pub size: Option<SimulatorSize>,
    pub pointer: Option<SimulatorPointer>,
    pub act: Option<SimulatorAct>,
    pub film: Option<SimulatorFilm>,
    pub video: Option<SimulatorVideo>,
}

/// Something on the screen, its place in fractions of the screen as shown.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenElement {
    pub r#type: String,
    pub role: String,
    pub label: String,
    pub value: Secret,
    pub named: bool,
    pub enabled: bool,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimulatorAction {
    /// `beside`: next to the session's own device rather than in its place
    Start {
        udid: String,
        #[serde(default, skip_serializing_if = "is_false")]
        beside: bool,
    },
    Copy {
        udid: String,
        #[serde(default, skip_serializing_if = "is_false")]
        beside: bool,
    },
    /// a quarter turn: the server takes no orientation from a window
    Rotate,
    Fold {
        to: SimulatorFold,
    },
    Stop,
    Home,
    Back,
    Devices,
    Check,
    Elements,
    Film,
    Cut,
    DropVideo,
    Lock,
    AppSwitcher,
    VolumeUp,
    VolumeDown,
}

/// What the user does over the picture: x and y as fractions of the screen as shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimulatorInput {
    Touch {
        r#type: TouchType,
        x: f64,
        y: f64,
    },
    /// two fingers, the second one mirrored about the middle of the screen
    Pinch {
        r#type: TouchType,
        x: f64,
        y: f64,
    },
    Wheel {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    Key {
        key: SimulatorKey,
    },
    Shortcut {
        letter: String,
    },
    Text {
        text: Secret,
    },
}

/// An app found in the session's folder.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FoundApp {
    pub id: String,
    pub name: String,
    pub kind: AppKind,
}

/// An error of the compiler; `file` from the session's folder, empty when it names none.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BuildError {
    pub file: String,
    pub line: u64,
    pub message: String,
    pub code: String,
}

/// A launch that went through.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PastLaunch {
    pub ms: f64,
    pub built: u64,
    pub whole: bool,
}

/// The app of a session's folder, built and run on its simulator.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SimulatorApp {
    pub apps: Vec<FoundApp>,
    /// the one the button launches, none when the folder has none
    pub chosen: Option<String>,
    pub configuration: AppConfiguration,
    /// its identifier, once built
    pub bundle_id: Option<String>,
    pub relaunch: bool,
    /// the app open is not the one chosen, or not in this version
    pub outdated: bool,
    pub phase: AppPhase,
    pub step: Option<AppStep>,
    /// the file being compiled, empty between two
    pub file: String,
    pub since: f64,
    /// none from an older server
    pub built: Option<u64>,
    pub usual: Option<PastLaunch>,
    /// how long the launch that failed ran, in ms
    pub took: f64,
    pub failure: Option<AppFailure>,
    pub errors: Vec<BuildError>,
    pub output: String,
    pub metro: Option<Metro>,
    /// the same app on the devices put beside the session's own, by their udid
    pub beside: BTreeMap<String, BesideState>,
    pub warned: u64,
    pub failed: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppLog {
    pub n: u64,
    pub at: f64,
    pub level: AppLogLevel,
    pub text: Secret,
}

/// An app on the device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstalledApp {
    pub bundle_id: String,
    pub name: String,
    pub version: String,
    pub own: bool,
    pub running: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SimulatorAppAction {
    Look,
    Launch,
    Reload,
    Stop,
    Installed,
    Pick,
    ClearLog,
    ReadLog,
    Choose {
        #[serde(skip_serializing_if = "Option::is_none")]
        app: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        configuration: Option<AppConfiguration>,
        #[serde(skip_serializing_if = "Option::is_none")]
        relaunch: Option<bool>,
    },
    Open {
        bundle_id: String,
    },
    Close {
        bundle_id: String,
    },
    Uninstall {
        bundle_id: String,
    },
    Install {
        upload: String,
    },
}

/// How a session's device is set to test an app; none for what it has no setting for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SimulatorSettings {
    pub appearance: Option<Appearance>,
    pub contrast: Option<bool>,
    pub text_size: Option<TextSize>,
    /// the sizes this device has, all of them when none is told
    pub sizes: Option<Vec<TextSize>>,
    /// "lat,lon" or a route, none when none was set from here
    pub place: Option<String>,
    /// the app the permissions and the notifications are for
    pub bundle_id: Option<String>,
    /// by permission
    pub permissions: Option<BTreeMap<String, PermissionAnswer>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SimulatorSettingsAction {
    Read {
        #[serde(skip_serializing_if = "Option::is_none")]
        bundle_id: Option<String>,
    },
    Appearance {
        value: Appearance,
    },
    Contrast {
        on: bool,
    },
    TextSize {
        value: TextSize,
    },
    Place {
        place: Option<String>,
    },
    Permission {
        bundle_id: String,
        permission: Permission,
        answer: PermissionAnswer,
    },
    AskAgain {
        bundle_id: String,
    },
    Notify {
        bundle_id: String,
        payload: Secret,
    },
    Open {
        url: Secret,
    },
    Media {
        uploads: Vec<String>,
    },
    Erase,
}
