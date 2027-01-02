//! The iOS simulator or Android emulator of a session (shared/simulator.ts), its app (simulator-app.ts) and its settings
//! (simulator-settings.ts). What each is for is in those files.

use serde::{Deserialize, Serialize};

use super::*;

words! { enum SimulatorSupport { Ready = "ready", NoXcode = "noXcode", NotMac = "notMac", Intel = "intel" } }
words! { enum AndroidSupport { Ready = "ready", NoSdk = "noSdk", NoEmulator = "noEmulator" } }
words! { enum SimulatorOrientation { Portrait = "portrait", LandscapeLeft = "landscape_left" } }
words! { enum SimulatorFold { Closed = "closed", Book = "book", Open = "open" } }
words! { enum SimulatorPlatform { Android = "android" } }
words! { enum SimulatorFamily { Iphone = "iphone", Ipad = "ipad" } }
words! { enum SimulatorFailureReason { Timeout = "timeout", Boot = "boot", Picture = "picture", Off = "off" } }
words! {
    enum SimulatorAct {
        Touch = "touch", Swipe = "swipe", Type = "type", Home = "home", Back = "back", Rotate = "rotate", Fold = "fold", Screenshot = "screenshot",
        Elements = "elements", Wait = "wait",
    }
}
words! { enum SimulatorPhase { Starting = "starting", Live = "live", Failed = "failed" } }
words! { enum SimulatorStep { Erase = "erase", Boot = "boot", Picture = "picture" } }
words! { enum FilmPhase { Starting = "starting", On = "on", Ending = "ending" } }
words! {
    enum SimulatorKey {
        Enter = "Enter", Escape = "Escape", Backspace = "Backspace", Delete = "Delete", Tab = "Tab", ArrowUp = "ArrowUp", ArrowDown = "ArrowDown",
        ArrowLeft = "ArrowLeft", ArrowRight = "ArrowRight",
    }
}
words! { enum TouchType { Begin = "begin", Move = "move", End = "end" } }

words! { enum AppKind { Expo = "expo", ReactNative = "react-native", Xcode = "xcode", Gradle = "gradle" } }
words! { enum AppConfiguration { Debug = "Debug", Release = "Release" } }
words! { enum AppStep { Device = "device", Project = "project", Pods = "pods", Metro = "metro", Compile = "compile", Install = "install", Open = "open" } }
/// An [`AppStep`] that did not go through, or "build", "modules", "packages", "tool".
pub type AppFailure = String;
words! { enum BesideState { Installing = "installing", Running = "running", Stopped = "stopped", Crashed = "crashed", Failed = "failed" } }
words! { enum AppPhase { Idle = "idle", Launching = "launching", Running = "running", Stopped = "stopped", Crashed = "crashed", Failed = "failed" } }
words! { enum MetroOwner { Ours = "ours", Theirs = "theirs" } }
words! { enum AppLogLevel { Info = "info", Warn = "warn", Error = "error" } }

words! { enum Appearance { Light = "light", Dark = "dark" } }
words! {
    enum TextSize {
        ExtraSmall = "extra-small", Small = "small", Medium = "medium", Large = "large", ExtraLarge = "extra-large", ExtraExtraLarge = "extra-extra-large",
        ExtraExtraExtraLarge = "extra-extra-extra-large", AccessibilityMedium = "accessibility-medium", AccessibilityLarge = "accessibility-large",
        AccessibilityExtraLarge = "accessibility-extra-large", AccessibilityExtraExtraLarge = "accessibility-extra-extra-large",
        AccessibilityExtraExtraExtraLarge = "accessibility-extra-extra-extra-large",
    }
}
words! {
    enum SimulatorPermission {
        Photos = "photos", Location = "location", Contacts = "contacts", Calendar = "calendar", Reminders = "reminders", Microphone = "microphone",
        Motion = "motion", MediaLibrary = "media-library", Camera = "camera", Notifications = "notifications",
    }
}
words! { enum PermissionAnswer { Ask = "ask", Granted = "granted", Denied = "denied" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulatorDevice {
    pub udid: String,
    pub name: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<SimulatorPlatform>,
    pub family: SimulatorFamily,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub broken: Option<String>,
    pub booted: bool,
    pub session_id: Option<String>,
    pub last: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulatorFailure {
    pub reason: SimulatorFailureReason,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScreenSize {
    pub width: Num,
    pub height: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulatorPointer {
    pub x: Num,
    pub y: Num,
    pub touches: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulatorFilm {
    pub phase: FilmPhase,
    pub since: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulatorVideo {
    pub id: String,
    pub ms: Num,
    pub size: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulatorState {
    pub udid: String,
    pub name: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<SimulatorPlatform>,
    pub family: SimulatorFamily,
    pub phase: SimulatorPhase,
    pub step: SimulatorStep,
    pub since: Num,
    pub owned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<SimulatorFailure>,
    pub orientation: SimulatorOrientation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fold: Option<SimulatorFold>,
    pub size: Option<ScreenSize>,
    pub pointer: Option<SimulatorPointer>,
    pub act: Option<SimulatorAct>,
    pub film: Option<SimulatorFilm>,
    pub video: Option<SimulatorVideo>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScreenElement {
    pub r#type: String,
    pub role: String,
    pub label: String,
    pub value: String,
    pub named: bool,
    pub enabled: bool,
    pub x: Num,
    pub y: Num,
    pub width: Num,
    pub height: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimulatorAction {
    Start {
        udid: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        beside: bool,
    },
    Copy {
        udid: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        beside: bool,
    },
    Rotate {
        #[serde(skip_serializing_if = "Option::is_none")]
        to: Option<SimulatorOrientation>,
    },
    Fold {
        to: SimulatorFold,
    },
    Stop,
    Home,
    Back,
    Devices,
    Check,
    Elements,
    Point {
        x: Num,
        y: Num,
        pick: bool,
    },
    Film,
    Cut,
    DropVideo,
    Lock,
    AppSwitcher,
    VolumeUp,
    VolumeDown,
}

/// What the user does over the picture: `x` and `y` as fractions of the screen as shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimulatorInput {
    Touch { r#type: TouchType, x: Num, y: Num },
    Pinch { r#type: TouchType, x: Num, y: Num },
    Wheel { x: Num, y: Num, dx: Num, dy: Num },
    Key { key: SimulatorKey },
    Shortcut { letter: String },
    Text { text: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundApp {
    pub id: String,
    pub name: String,
    pub kind: AppKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildError {
    pub file: String,
    pub line: Num,
    pub message: String,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PastLaunch {
    pub ms: Num,
    pub built: Num,
    pub whole: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulatorApp {
    pub apps: Vec<FoundApp>,
    pub chosen: Option<String>,
    pub configuration: AppConfiguration,
    pub bundle_id: Option<String>,
    pub relaunch: bool,
    pub outdated: bool,
    pub phase: AppPhase,
    pub step: Option<AppStep>,
    pub file: String,
    pub since: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub built: Option<Num>,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub usual: Option<Option<PastLaunch>>,
    pub took: Num,
    pub failure: Option<AppFailure>,
    pub errors: Vec<BuildError>,
    pub output: String,
    pub metro: Option<MetroOwner>,
    pub beside: Record<BesideState>,
    pub warned: Num,
    pub failed: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppLog {
    pub n: Num,
    pub at: Num,
    pub level: AppLogLevel,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulatorSettings {
    pub appearance: Option<Appearance>,
    pub contrast: Option<bool>,
    pub text_size: Option<TextSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sizes: Option<Vec<TextSize>>,
    pub place: Option<String>,
    pub bundle_id: Option<String>,
    /// by [`SimulatorPermission`]
    pub permissions: Option<Record<PermissionAnswer>>,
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
        permission: SimulatorPermission,
        answer: PermissionAnswer,
    },
    AskAgain {
        bundle_id: String,
    },
    Notify {
        bundle_id: String,
        payload: String,
    },
    Open {
        url: String,
    },
    Media {
        uploads: Vec<String>,
    },
    Erase,
}
