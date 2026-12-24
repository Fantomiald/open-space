//! The order of what is on the rail: carried with the pointer, or moved with Alt and an arrow.

use atrium_core::protocol::{Preferences, RailShortcut};
use rune::{Anim, El, Key, KeyEvent, Phase, Tx};

use super::{keep, mods, shortcuts};
use crate::Atrium;
use crate::screens::shared::marks::can_set;

/// From one button of the rail to the next.
const PITCH: f32 = 38.0;
/// How far a press goes before it carries: under it, it is a click.
const CARRY_AFTER: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum List {
    Mods,
    Shortcuts,
}

pub(super) struct Carried {
    list: List,
    key: String,
    dy: f32,
}

impl List {
    /// What is shown of it, by the keys of its buttons.
    fn shown(self, app: &Atrium) -> Vec<String> {
        match self {
            Self::Mods => mods::shown(app).iter().map(|shown| shown.id.clone()).collect(),
            Self::Shortcuts => shortcuts::shown(app).iter().map(|(shortcut, _)| shortcuts::key_of(shortcut)).collect(),
        }
    }

    pub(super) fn may_change(self, app: &Atrium) -> bool {
        can_set(&app.state.store, if self == Self::Mods { "railMods" } else { "railShortcuts" })
    }
}

/// `list` with what is at `from` put where `to` was; what the rail does not show keeps its place.
fn moved<T: Clone>(list: &[T], key: impl Fn(&T) -> String, from: &str, to: &str) -> Option<Vec<T>> {
    let at = |wanted: &str| list.iter().position(|each| key(each) == wanted);
    let (from, to) = (at(from)?, at(to)?);
    let mut list = list.to_vec();
    let one = list.remove(from);
    list.insert(to, one);
    Some(list)
}

fn put(app: &mut Atrium, list: List, from: &str, to: &str, tx: &mut Tx) {
    let Some(preferences) = app.state.store.preferences() else { return };
    let changed = match list {
        List::Mods => {
            moved(preferences.rail_mods.as_deref().unwrap_or_default(), String::clone, from, to).map(|mods| Preferences { rail_mods: Some(mods), ..Preferences::default() })
        }
        List::Shortcuts => moved(preferences.rail_shortcuts.as_deref().unwrap_or_default(), |each: &RailShortcut| shortcuts::key_of(each), from, to)
            .map(|shortcuts| Preferences { rail_shortcuts: Some(shortcuts), ..Preferences::default() }),
    };
    if let Some(changed) = changed {
        keep(app, changed, tx);
    }
}

/// Where what is carried would land among `count`.
fn landing(from: usize, dy: f32, count: usize) -> usize {
    (from as f32 + (dy / PITCH).round()).clamp(0.0, count.saturating_sub(1) as f32) as usize
}

/// How far from its place the button at `index` is drawn while another one passes.
fn aside(index: usize, from: usize, to: usize) -> f32 {
    if from < index && index <= to {
        -PITCH
    } else if to <= index && index < from {
        PITCH
    } else {
        0.0
    }
}

/// `button`, the one of `key` in `list`, may be carried and moved with the keys.
pub(super) fn movable(app: &Atrium, list: List, key: &str, button: El) -> El {
    if !list.may_change(app) {
        return button;
    }
    let shown = list.shown(app);
    let mut button = button;
    if let Some(carried) = app.rail.carried.as_ref().filter(|carried| carried.list == list && carried.dy.abs() > CARRY_AFTER) {
        let at = |wanted: &str| shown.iter().position(|each| each == wanted);
        if let (Some(from), Some(index)) = (at(&carried.key), at(key)) {
            button = if from == index {
                button.offset(0.0, carried.dy).offset_motion(Anim::INSTANT).raise().fill(app.look.theme.colors.panel_selected)
            } else {
                button.offset(0.0, aside(index, from, landing(from, carried.dy, shown.len())))
            };
        }
    }
    let (held, pressed) = (key.to_owned(), key.to_owned());
    button
        .shortcut_hint(if cfg!(target_os = "macos") { "⌥↑ ⌥↓" } else { "Alt+↑ Alt+↓" })
        .click_slop(CARRY_AFTER)
        .on_drag(move |app: &mut Atrium, drag, tx: &mut Tx| match drag.phase {
            Phase::Down => app.rail.carried = Some(Carried { list, key: held.clone(), dy: 0.0 }),
            Phase::Move => {
                if let Some(carried) = &mut app.rail.carried {
                    carried.dy = drag.dy;
                    tx.animated();
                }
            }
            Phase::Up => {
                let Some(carried) = app.rail.carried.take() else { return };
                tx.animated();
                if drag.cancelled() || drag.dy.abs() <= CARRY_AFTER {
                    return;
                }
                let shown = list.shown(app);
                let Some(from) = shown.iter().position(|each| *each == carried.key) else { return };
                let to = landing(from, drag.dy, shown.len());
                if to != from {
                    put(app, list, &carried.key, &shown[to], tx);
                }
            }
        })
        .chain_on_key(move |app: &mut Atrium, event: &KeyEvent, tx: &mut Tx| {
            let down = event.key == Key::Down;
            if !event.mods.alt || !(down || event.key == Key::Up) {
                return false;
            }
            let shown = list.shown(app);
            let from = shown.iter().position(|each| *each == pressed);
            if let Some(to) = from.and_then(|from| if down { Some(from + 1) } else { from.checked_sub(1) }).and_then(|to| shown.get(to)) {
                put(app, list, &pressed, to, tx);
            }
            true
        })
}

/// What was carried is gone from the rail: its release is never heard.
pub(super) fn poll(app: &mut Atrium) -> bool {
    let gone = app.rail.carried.as_ref().is_some_and(|carried| !carried.list.shown(app).contains(&carried.key));
    if gone {
        app.rail.carried = None;
    }
    gone
}
