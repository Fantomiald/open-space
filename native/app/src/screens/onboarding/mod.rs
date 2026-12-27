//! The first start and what is new (`src/command/Onboarding.tsx`, `Intro.tsx`, `WhatsNewDialog.tsx`).

use std::sync::LazyLock;

use rune::{Cx, El, Key, KeyEvent, Tx, col, el};
use snowkite_core::state::Change;

use crate::{MAIN, Place, Snowkite};

mod logo_dots;
mod look;
mod news;
mod opening;
mod setup;
mod steps;
#[cfg(test)]
mod tests;

use opening::Opening;

#[derive(Default)]
pub struct Onboarding {
    /// a test of this folder
    #[cfg(test)]
    tried: bool,
    setup: setup::Setup,
    news: news::News,
    /// the opening, asked for from the settings
    replay: Option<Opening>,
}

impl Onboarding {
    /// The tests of the other places give a server that says nothing of the first start: nothing opens over them.
    fn quiet(&self) -> bool {
        #[cfg(test)]
        return !self.tried;
        #[cfg(not(test))]
        false
    }
}

/// The version of Snowkite: the one of the project it was built from.
fn version() -> &'static str {
    static VERSION: LazyLock<String> = LazyLock::new(|| {
        let package: serde_json::Value = serde_json::from_str(include_str!("../../../../../package.json")).unwrap_or_default();
        package["version"].as_str().unwrap_or_default().to_owned()
    });
    &VERSION
}

fn on_main(window: Option<&str>) -> bool {
    window.is_none_or(|key| key == MAIN)
}

/// The keys that skip the opening.
fn skips(key: &Key) -> bool {
    matches!(key, Key::Enter | Key::Escape) || matches!(key, Key::Text(text) if text == " ")
}

/// Over the whole window, which neither the keyboard nor the pointer reaches any more.
fn cover(key: &str, name: &str) -> El {
    crate::keys::modal_drawn();
    el().key(key.to_owned()).absolute(0.0, 0.0).w_full().h_full().role("dialog").label(name.to_owned()).no_focus_ring().modal_trap()
}

impl Place for Onboarding {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        if !on_main(cx.window_key()) {
            return None;
        }
        setup::drawn(app, cx.is_reduced_motion());
        if let Some(opening) = &app.onboarding.replay {
            let drawn = opening.draw(skip_replay, look::classic(), cx.window_size());
            return Some(cover("replay", snowkite_core::words::t().onboarding.intro.name).on_key_preview(replay_key).key_layer(replay_key).child(drawn).animated_changes());
        }
        if setup::unknown(app) {
            return Some(col().absolute(0.0, 0.0).w_full().h_full().fill(app.look.theme.colors.floor));
        }
        steps::view(app, cx).map(El::animated_changes).or_else(|| news::view(app, cx))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        setup::changed(app, change, tx);
        news::changed(app, change, tx);
    }

    fn heard(app: &mut Snowkite, message: &str, tx: &mut Tx) {
        setup::heard(app, message, tx);
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        if on_main(tx.window_key())
            && let Some(opening) = &mut app.onboarding.replay
        {
            let sound = !app.state.desk.ui().muted;
            let played = opening.play(sound, tx);
            if played == Some(true) {
                app.onboarding.replay = None;
            }
            return played.is_some();
        }
        setup::poll(app, tx)
    }
}

/// Plays the opening again.
pub fn replay(app: &mut Snowkite, tx: &mut Tx) {
    app.onboarding.replay = Some(Opening::new(setup::is_still(app)));
    tx.wake_after(std::time::Duration::ZERO);
}

fn skip_replay(app: &mut Snowkite, tx: &mut Tx) {
    if let Some(opening) = &mut app.onboarding.replay {
        opening.skip();
        tx.wake_after(std::time::Duration::ZERO);
    }
}

fn replay_key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    if skips(&event.key) {
        skip_replay(app, tx);
    }
    // nothing under it hears a key
    true
}
