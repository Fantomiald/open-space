//! Linked phones and computers, and what goes to them (shared/access.ts, devices.ts, machines.ts, push.ts, pwa.ts,
//! glance.ts). What each field is for is in those files.

use serde::{Deserialize, Serialize};

use super::*;

// ── Reaching this computer ──────────────────────────────────────────────────

words! {
    /// Why an access that is switched on does not work yet.
    enum AccessWait { NoTailscale = "noTailscale", SignedOut = "signedOut", HttpsOff = "httpsOff", Taken = "taken", Starting = "starting", Failed = "failed" }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum AccessState {
    Off,
    Waiting {
        reason: AccessWait,
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    Ready {
        address: String,
    },
}

/// What `tailscale serve` answered for a name: `ok`, or the `error` it gave.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServeOutcome {
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TailscaleSeen {
    pub checked: bool,
    pub installed: bool,
    pub name: Option<String>,
    pub serve: Option<ServeOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TailscaleFacts {
    #[serde(flatten)]
    pub seen: TailscaleSeen,
    pub enabled: bool,
}

words! { enum AccessKnown { Ready = "ready", Down = "down" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccessWatch {
    pub known: Option<AccessKnown>,
    pub since: Num,
}

// ── Linked devices ──────────────────────────────────────────────────────────

words! { enum DeviceVia { Tailscale = "tailscale" } }
words! { enum DeviceKind { Mobile = "mobile", Computer = "computer" } }

/// A device as the desktop's page sees it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub via: DeviceVia,
    pub created_at: Num,
    pub last_seen_at: Num,
    pub last_address: String,
    pub notifications: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairingRequest {
    pub id: String,
    pub name: String,
    pub code: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub approved: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingState {
    pub via: DeviceVia,
    pub kind: DeviceKind,
    /// the link behind the QR code, the offer's code in it
    pub url: Secret,
    pub expires_at: Num,
    pub request: Option<PairingRequest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DevicesState {
    pub devices: Vec<DeviceInfo>,
    pub pairing: Option<PairingState>,
    pub max: Num,
    /// by [`DeviceVia`]
    pub access: Record<AccessState>,
}

words! { enum DevicePermission { Notes = "notes", Files = "files", Branches = "branches", Triggers = "triggers", Preferences = "preferences", Full = "full" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DevicePermissions {
    pub notes: bool,
    pub files: bool,
    pub branches: bool,
    pub triggers: bool,
    pub preferences: bool,
    pub full: bool,
}

/// What a linked device may send now: message types and settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceScope {
    pub messages: Vec<String>,
    pub preferences: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub full: bool,
}

// ── Machines this computer drives ───────────────────────────────────────────

words! { enum MachineState { Connecting = "connecting", Online = "online", Offline = "offline", Older = "older", Newer = "newer", Revoked = "revoked" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineInfo {
    pub id: String,
    pub name: String,
    /// left out of what a phone gets
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub state: MachineState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen_at: Option<Num>,
}

/// A machine as `hello` tells it: with the last sessions known of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineKnown {
    #[serde(flatten)]
    pub info: MachineInfo,
    pub sessions: Vec<SessionInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineLinking {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineDevice {
    pub scope: DeviceScope,
}

/// What a machine says of itself at each connection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineHello {
    pub models: Vec<ModelChoice>,
    pub commands: Vec<SlashCommand>,
    pub folder_commands: Record<Vec<SlashCommand>>,
    pub roots: Vec<String>,
    pub quota: Option<Quota>,
    pub claude: ClaudeInfo,
    pub preferences: Box<Preferences>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_status: Option<Record<WorkerSignIn>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_details: Option<Record<WorkerDetails>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_node: Option<Vec<String>>,
    pub browser_available: bool,
    pub browsers: Record<BrowserState>,
    pub device: MachineDevice,
}

/// A machine's sessions, told anew at each connection to it (the message `machine`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineSnapshot {
    pub id: String,
    pub sessions: Vec<SessionInfo>,
    pub hello: MachineHello,
}

// ── Notifications, the installed app, the native app's glance ───────────────

words! { enum PushDetail { Discreet = "discreet", Name = "name", Full = "full" } }

/// The words of a notification's buttons.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushLabels {
    pub allow: String,
    pub deny: String,
    pub denied: String,
}

/// What a notification carries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PushPayload {
    pub title: String,
    pub body: String,
    pub session_id: String,
    pub kind: AttentionKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    pub labels: PushLabels,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushKeys {
    pub p256dh: Secret,
    pub auth: Secret,
}

/// A browser's `PushSubscription.toJSON()`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushSubscription {
    pub endpoint: Secret,
    pub keys: PushKeys,
}

words! { enum CacheRule { Pass = "pass", Shell = "shell", Asset = "asset", Static = "static" } }

words! { enum GlanceTone { Permission = "permission", Work = "work", Reply = "reply", Error = "error" } }
words! { enum FocusTone { Permission = "permission", Work = "work" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlanceLine {
    pub id: String,
    pub name: String,
    pub line: String,
    pub tone: GlanceTone,
    pub time: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlanceFocus {
    pub name: String,
    pub what: String,
    pub detail: String,
    pub tone: FocusTone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Glance {
    pub waiting: Num,
    pub asking: Num,
    pub working: Num,
    pub lines: Vec<GlanceLine>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<GlanceFocus>,
    pub at: Num,
}
