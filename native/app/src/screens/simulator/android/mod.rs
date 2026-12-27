//! What Android alone has in the panel of the simulator: what is missing to run one, and its own buttons.

use rune::{Cx, El, Tx};
use snowkite_core::protocol::{AndroidSupport, SimulatorAction};
use snowkite_core::words::t;

use super::view::{self, check, note};
use crate::kit::{Button, Tone, icon_button};
use crate::screens::decoration::ground::empty_in_halo;
use crate::{Place, Snowkite, desktop, icons};

#[cfg(test)]
mod tests;

const ANDROID_STUDIO: &str = "https://developer.android.com/studio";

#[derive(Default)]
pub struct Android {}

impl Place for Android {}

/// What to install before an emulator shows here: the whole of Android Studio, or the emulator it lacks.
pub(super) fn missing(app: &Snowkite, id: &str, support: &AndroidSupport, cx: &mut Cx<Snowkite>) -> El {
    let words = &t().session.simulator.android;
    let studio = *support != AndroidSupport::NoEmulator;
    let (title, text) = if studio { (words.no_sdk.title, words.no_sdk.text) } else { (words.no_emulator.title, words.no_emulator.text) };
    let site = studio.then(|| {
        let site = Button::new("simulator-android-studio", words.site).tone(Tone::Primary);
        let site = site.on_press(|_: &mut Snowkite, tx: &mut Tx| {
            desktop::files::open_link(ANDROID_STUDIO, tx);
        });
        site.build(&app.look.theme)
    });
    let key = "simulator-android-missing";
    let said = empty_in_halo(app, key, icons::download(), title, Some(text), false, cx);
    note(key, said, None, site.into_iter().chain([check(app, id, SimulatorAction::Check)]).collect())
}

fn button(app: &Snowkite, id: &str, key: &str, name: &str, icon: El, action: SimulatorAction) -> El {
    let of = id.to_owned();
    icon_button(key, name, icon).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| view::press(app, &of, action.clone(), tx)).build(&app.look.theme)
}

/// Goes back, as the triangle at the bottom of a phone.
pub(super) fn back(app: &Snowkite, id: &str) -> El {
    let icon = icons::android_back().rotate(-std::f32::consts::FRAC_PI_2);
    button(app, id, "simulator-android-back", t().session.simulator.go_back, icon, SimulatorAction::Back)
}

/// The list of open apps, which an iOS device has in its menu.
pub(super) fn recents(app: &Snowkite, id: &str) -> El {
    button(app, id, "simulator-recents", t().session.simulator.settings.buttons.app_switcher, icons::open_apps(), SimulatorAction::AppSwitcher)
}
