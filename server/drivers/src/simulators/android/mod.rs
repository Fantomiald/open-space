//! An Android emulator per session, shown and touched as an iOS simulator is (crate::simulators), on macOS, Windows and
//! Linux: the same calls, answered with the tools of the Android SDK already on this computer.

use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;

use super::Ran;

pub mod apps;
pub mod control;
pub mod elements;
pub mod emulators;
pub mod sdk;
pub mod settings;
pub mod video;

#[cfg(test)]
pub(crate) mod testing;

/// Whether a device is an emulator: its udid is its name after "avd:".
pub fn is_android(udid: &str) -> bool {
    udid.starts_with("avd:")
}

/// Asks `adb` about one device.
pub type Adb = Rc<dyn Fn(Vec<String>, Option<Duration>) -> LocalBoxFuture<'static, Ran>>;
/// a heavy file sent to the device
pub const SENT: Duration = Duration::from_secs(5 * 60);
