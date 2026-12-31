//! The icon of the app in the Dock, while it runs: macOS puts back the one of its package once it has quit.

use rune::Tx;
use snowkite_core::protocol::AppIcon;
use snowkite_core::rules::app_preferences::AppPreferences;
use snowkite_core::state::{Change, store};

use crate::{Place, Snowkite};

pub const ICONS: [AppIcon; 5] = [AppIcon::Dark, AppIcon::Light, AppIcon::Graphite, AppIcon::Midnight, AppIcon::Ember];

/// The picture of an icon, as a PNG.
pub fn picture(icon: &AppIcon) -> &'static [u8] {
    match icon {
        AppIcon::Light => include_bytes!("../../assets/app-icons/light.png"),
        AppIcon::Graphite => include_bytes!("../../assets/app-icons/graphite.png"),
        AppIcon::Ember => include_bytes!("../../assets/app-icons/ember.png"),
        AppIcon::Midnight => include_bytes!("../../assets/app-icons/midnight.png"),
        AppIcon::Dark | AppIcon::Other(_) => include_bytes!("../../../package/icon.png"),
    }
}

pub struct Dock {
    shown: AppIcon,
    show: fn(&AppIcon),
}

impl Default for Dock {
    fn default() -> Self {
        Self { shown: AppIcon::Dark, show: if cfg!(test) { |_| {} } else { show } }
    }
}

impl Place for Dock {
    fn changed(app: &mut Snowkite, change: &Change, _: &mut Tx) {
        if *change != Change::Store(store::Change::Preferences) {
            return;
        }
        let Some(icon) = app.state.store.preferences().map(|said| AppPreferences::of(said).app_icon) else { return };
        if icon != app.dock.shown {
            (app.dock.show)(&icon);
            app.dock.shown = icon;
        }
    }
}

#[cfg(target_os = "macos")]
fn show(icon: &AppIcon) {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(main) = MainThreadMarker::new().filter(|_| !super::background::headless()) else { return };
    // none: the package's own
    let image = (*icon != AppIcon::Dark).then(|| NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(picture(icon)))).flatten();
    // SAFETY: the image is a valid one, or none, and this is the main thread
    unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(image.as_deref()) };
}

#[cfg(not(target_os = "macos"))]
fn show(_: &AppIcon) {}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::testing::{Window, nowhere};

    static SHOWN: Mutex<Vec<AppIcon>> = Mutex::new(vec![]);

    #[test]
    fn the_icon_follows_the_settings_and_is_set_only_when_it_changes() {
        let mut window = Window::new(nowhere().0);
        window.rt.update(|app, _| app.dock.show = |icon| SHOWN.lock().unwrap().push(icon.clone()));
        for said in [json!({}), json!({ "appIcon": "graphite" }), json!({ "appIcon": "graphite", "timestamps": true }), json!({ "appIcon": "plaid" })] {
            window.hears(&json!({ "t": "preferences", "preferences": said, "roots": [], "onboarded": true }));
        }
        assert_eq!(*SHOWN.lock().unwrap(), [AppIcon::Graphite, AppIcon::Dark]);
    }

    #[test]
    fn every_icon_has_its_own_picture() {
        let pictures: std::collections::HashSet<_> = ICONS.iter().map(picture).collect();
        assert_eq!(pictures.len(), ICONS.len());
        assert!(pictures.iter().all(|bytes| bytes.starts_with(b"\x89PNG")));
    }
}
