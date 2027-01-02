//! A browser for each session, which its Claude drives with Playwright and the user watches and uses in the session's window.
//!
//! Snowkite launches a headless Chrome of its own for the session (a profile under OFFICE_DIR/browsers/<session>), the first
//! time either side needs it. The session's Playwright MCP server is given `--cdp-endpoint` on Snowkite
//! ([`browser_mcp_config`]): Playwright asks /browser/<session>/cdp/<key>/json/version/, which launches the browser if
//! needed and answers with its WebSocket. Snowkite keeps a CDP connection of its own to the same browser: it follows the
//! tabs, streams the shown one as JPEG pictures (Page.startScreencast, only while a page watches) and passes on clicks and
//! keys.
//!
//! One more Chrome is shared by every session: the one the user signs in to their own accounts (browser/shared, which
//! plugs in here as a [`SharedHalf`]). Each session sees its tabs there as the lane SHARED_LANE of its browsers.

mod browsers;
mod cdp;
mod config;
pub mod element;
mod launch;
mod page;
pub mod recovery;
mod relay;

pub use browsers::{Browsers, HELPER_TAB, IDLE, Options, SharedHalf, View, Viewer, version_at};
pub use cdp::Cdp;
pub use config::{
    Npx, TESTERS, accounts_browser_of, browser_mcp_config, has_own_playwright, has_shared_browser, open_user_chrome, playwright_program, run_quietly, tester_agent, tester_agents,
    tester_lane, user_mcp_servers,
};
pub use launch::{Chrome, SHARED_PROFILE, chrome_args, find_chrome, user_agent_of};
pub use page::{AuthAnswer, BOUNDARY, FOCUSED_FIELD, PICTURE_HEAD, auth_answer, key_event, picture_part, short_address, typing_tab};
pub use relay::{CdpFilter, Forward, FromClient, FromUpstream, relay};

#[cfg(all(test, unix))]
mod browsers_tests;
#[cfg(all(test, unix))]
mod real_tests;
#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod tests;
