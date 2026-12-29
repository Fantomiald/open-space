//! The browser a session drives (`shared/browser.ts`).

use serde::{Deserialize, Serialize};

use super::Secret;

/// Where the sessions reach the user's signed-in accounts.
pub use shared::types::AccountsBrowser;
pub use shared::types::{BrowserFormat, MouseButton, MouseEvent};
words!(KeyStroke { Down = "keyDown", Up = "keyUp" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserTab {
    pub id: String,
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageSize {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserPointer {
    pub x: f64,
    pub y: f64,
    pub clicks: u64,
}

/// Where an element is in the picture of its page, as fractions of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ElementBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// An element of a page the user points at; once picked, `text` for the agent (the page's words as data) and its picture
/// (JPEG, base64).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageElement {
    pub label: String,
    #[serde(rename = "box")]
    pub at: ElementBox,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserState {
    pub tabs: Vec<BrowserTab>,
    pub active: Option<String>,
    pub format: BrowserFormat,
    pub size: Option<PageSize>,
    pub pointer: Option<BrowserPointer>,
    pub typing: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BrowserAction {
    Open,
    Navigate { url: String },
    Back,
    Forward,
    Reload,
    Stop,
    Tab { id: String },
    CloseTab { id: String },
    Format { format: BrowserFormat },
}

/// What the user does over the picture of the page: x and y are fractions of it. What is typed may be a password.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BrowserInput {
    Mouse { r#type: MouseEvent, x: f64, y: f64, button: MouseButton, clicks: u64, modifiers: u64 },
    Wheel { x: f64, y: f64, dx: f64, dy: f64 },
    Key { r#type: KeyStroke, key: Secret, code: Secret, modifiers: u64 },
    Text { text: Secret },
}
