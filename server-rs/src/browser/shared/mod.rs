//! The shared browser and the key filter.

mod filter;
mod tabs;

pub use filter::{SharedCdpFilter, without_cookies};
pub use tabs::{KEPT_SITES, SITES_FILE, SharedTabs, cookies_to_clear, host_of, is_kept, read_sites, write_sites};

#[cfg(test)]
mod tests;
