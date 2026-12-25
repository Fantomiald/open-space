//! The page of the tools (`src/command/AddonsPage.tsx`, `ToolsTab.tsx`, `ToolPanel.tsx`): the MCP servers the agents may
//! use, their catalogue, the connections of each.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct ToolsPage {}

impl Place for ToolsPage {
    /// The whole page, in the place of the sessions (`AddonsPage::Tools`).
    fn view(_: &Atrium, _: &mut Cx<Atrium>) -> El {
        el()
    }
}

/// The frame of the page of the tools and of that of the mods: the title and the button at its right, the content that
/// scrolls, and the panel of what is picked, beside it, which Escape closes.
pub fn shell(_: &Atrium, title: &str, action: Option<El>, panel: Option<El>, content: El, _: &mut Cx<Atrium>) -> El {
    el().w_full().h_full().role("region").label(title).children(action).child(content).children(panel)
}
