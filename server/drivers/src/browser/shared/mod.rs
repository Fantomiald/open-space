//! The shared browser and the key filter.

mod chrome;
mod filter;
mod keys;
mod tabs;

pub use chrome::SharedBrowser;
pub use filter::{SharedCdpFilter, without_cookies};
pub use key_filter::{asked_to_stop, playwright_filter};
pub use tabs::{KEPT_SITES, SITES_FILE, SharedTabs, cookies_to_clear, host_of, is_kept, read_sites, write_sites};

#[cfg(all(test, unix))]
mod half_tests;
mod key_filter;
#[cfg(all(test, unix))]
mod key_filter_tests;
#[cfg(test)]
mod tests;
