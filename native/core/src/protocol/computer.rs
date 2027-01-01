//! Computer use: a session's agent on the apps of the Mac (`shared/computer.ts`).

use serde::{Deserialize, Serialize};

use super::Secret;

pub use shared::types::{ComputerAnswer, ComputerCommand, ComputerMissing, ComputerPhase, ComputerReason, ComputerSupport};
words!(ClickButton { Left = "left", Right = "right", Middle = "middle" });
words!(ScrollDirection { Up = "up", Down = "down", Left = "left", Right = "right" });

/// Where a click lands, in the pixels of a picture of this size.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClickSpot {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What the agent wants to do, as its card says it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ComputerAsked {
    Open,
    Look,
    Type {
        #[serde(default)]
        text: Secret,
    },
    Press {
        #[serde(default)]
        keys: String,
    },
    Click {
        #[serde(default)]
        button: ClickButton,
        #[serde(default)]
        double: bool,
        at: Option<ClickSpot>,
    },
    Scroll {
        #[serde(default)]
        direction: ScrollDirection,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComputerApp {
    pub bundle_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ComputerCard {
    pub id: String,
    pub app: ComputerApp,
    pub once: bool,
    pub reason: ComputerReason,
    /// it may be agreed to for good
    pub always: bool,
    /// with `once`: it may be agreed to for the session instead
    pub session: bool,
    /// none from an older server
    pub asked: Option<ComputerAsked>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ComputerState {
    pub on: bool,
    pub phase: ComputerPhase,
    pub app: Option<ComputerApp>,
    pub card: Option<ComputerCard>,
    pub holder: Option<String>,
    pub hidden: Option<String>,
    pub missing: Vec<ComputerMissing>,
    pub host: String,
    pub failure: Option<String>,
}
