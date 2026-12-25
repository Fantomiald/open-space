//! The live screen of a device as a video (`src/lib/live-video.ts`), decoded by the system where it can: on macOS. Its
//! pictures one after the other are shown elsewhere.

use atrium_core::net::link::Link;
use atrium_core::net::video::Told;
use atrium_core::state::workspace::picture::Watch;
use rune::NativeSurface;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(all(test, target_os = "macos"))]
mod tests;

/// Whether this system decodes the video by itself.
pub const PLAYS: bool = cfg!(target_os = "macos");

/// Draws the video of the device `id` on `surface`, its newest frame only, until what it returns is dropped.
#[cfg(target_os = "macos")]
pub fn start(link: Link, id: String, surface: NativeSurface, told: impl FnMut(Told) + Send + 'static) -> Option<Watch> {
    Some(atrium_core::net::video::play(link, id, mac::Screen::new(surface), told))
}

#[cfg(not(target_os = "macos"))]
pub fn start(_: Link, _: String, _: NativeSurface, _: impl FnMut(Told) + Send + 'static) -> Option<Watch> {
    None
}
