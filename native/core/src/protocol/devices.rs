//! The phones and computers linked to this one (`shared/devices.ts`, `shared/access.ts`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Secret, is_false};

words!(DeviceKind { Mobile = "mobile", Computer = "computer" });
words!(DeviceVia { Tailscale = "tailscale" });
words!(AccessWait { NoTailscale = "noTailscale", SignedOut = "signedOut", HttpsOff = "httpsOff", Taken = "taken", Failed = "failed", Starting = "starting" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub via: DeviceVia,
    pub created_at: f64,
    pub last_seen_at: f64,
    pub last_address: String,
    pub notifications: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PairingRequest {
    pub id: String,
    pub name: String,
    pub code: Secret,
    #[serde(skip_serializing_if = "is_false")]
    pub approved: bool,
}

/// The pairing under way: the link behind the QR code holds the offer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PairingState {
    pub via: DeviceVia,
    pub kind: DeviceKind,
    pub url: Secret,
    pub expires_at: f64,
    pub request: Option<PairingRequest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum AccessState {
    Off,
    Waiting {
        #[serde(default)]
        reason: AccessWait,
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    Ready {
        #[serde(default)]
        address: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DevicesState {
    pub devices: Vec<DeviceInfo>,
    pub pairing: Option<PairingState>,
    pub max: u64,
    pub access: BTreeMap<String, AccessState>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DevicePermissions {
    pub notes: bool,
    pub files: bool,
    pub branches: bool,
    pub triggers: bool,
    pub preferences: bool,
    pub full: bool,
}

/// What a linked device may send now.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceScope {
    pub messages: Vec<String>,
    pub preferences: Vec<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub full: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DevicePush {
    pub key: String,
    pub on: bool,
}

/// This window is a linked device's, as `hello` tells it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnDevice {
    pub id: String,
    pub name: String,
    pub scope: DeviceScope,
    pub push: Option<DevicePush>,
}
