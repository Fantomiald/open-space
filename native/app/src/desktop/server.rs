//! The server the window speaks to: joined, or started and watched.

use atrium_core::net::link::Link;

use crate::Place;

#[derive(Default)]
pub struct Server;

impl Place for Server {}

/// The pair link of the server: how the window reaches it.
pub fn link() -> Result<Link, String> {
    Link::pair()
}

/// Ends the server this app started, as it quits.
pub fn stop() {}
