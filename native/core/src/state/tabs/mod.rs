//! The sessions open as tabs (`src/state/tabs.ts`): each window of the stack holds a group of them and shows one. The
//! server says nothing of them: the desk keeps them, moves the windows, and remembers them under the page's key.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// What is remembered under `tabs`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tabs {
    /// the settings say tabs, not windows
    pub on: bool,
    /// one group per window, in the order the tabs were opened; exactly one tab of each is shown
    pub groups: Vec<Vec<String>>,
    /// the tabs opened by a click only, one per window at most: the next one opened takes its place
    pub previews: Vec<String>,
    /// the last ones closed, the latest first
    pub closed: Vec<String>,
    /// the tab that stayed each closed one was after, to open it again there (none: it was the first)
    pub after: BTreeMap<String, Option<String>>,
    /// the sections folded in the bar
    pub folded: Vec<String>,
    /// when each was last shown: gone to, or left
    pub visited: BTreeMap<String, f64>,
}
