//! The order of what is on the rail: carried with the pointer, moved with Alt and an arrow, or from its menu.

use rune::{Anim, El, Key, KeyEvent, Phase, Tx};
use snowkite_core::protocol::{Preferences, RailShortcut};

use super::rules::{move_onto, pin_at};
use super::{WIDTH, keep, mods, shortcuts};
use crate::Snowkite;
use crate::screens::shared::marks::can_set;
use crate::theme::sizes;

/// How tall a button of the rail is, and from one to the next.
const SIDE: f32 = sizes::HEIGHT_LARGE;
const PITCH: f32 = SIDE + 2.0;
/// The line over a group of buttons, with what is around it.
const HEAD: f32 = 2.0 * sizes::SPACE_2 + 1.0 + 2.0;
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
    /// the key of the one whose place it takes; none out of the rail
    onto: Option<String>,
}

/// An order asked of the server and not answered yet, by keys: shown meanwhile. `was`: the one it had then.
pub(super) struct Asked {
    list: List,
    was: Vec<String>,
    order: Vec<String>,
}

impl List {
    /// What is shown of it as the server has it, by the keys of its buttons.
    fn saved(self, app: &Snowkite) -> Vec<String> {
        match self {
            Self::Mods => mods::shown(app).iter().map(|shown| shown.id.clone()).collect(),
            Self::Shortcuts => shortcuts::shown(app).iter().map(|(shortcut, _)| shortcuts::key_of(shortcut)).collect(),
        }
    }

    /// The keys of its buttons, from top to bottom.
    pub(super) fn shown(self, app: &Snowkite) -> Vec<String> {
        let saved = self.saved(app);
        app.rail.asked.as_ref().filter(|asked| asked.list == self && asked.was == saved).map_or(saved, |asked| asked.order.clone())
    }

    pub(super) fn may_change(self, app: &Snowkite) -> bool {
        can_set(&app.state.store, if self == Self::Mods { "railMods" } else { "railShortcuts" })
    }
}

/// Asks for `key` at the place of `onto`; false when it is there already, or when the server cannot be told, which is said.
pub(super) fn put(app: &mut Snowkite, list: List, key: &str, onto: &str, tx: &mut Tx) -> bool {
    let shown = list.shown(app);
    let order = move_onto(&shown, key, onto);
    if order == shown {
        return false;
    }
    let changed = match list {
        List::Mods => Preferences { rail_mods: Some(order.clone()), ..Preferences::default() },
        List::Shortcuts => {
            // one that is not shown keeps its place
            let placed = shortcuts::placed(app).to_vec();
            let find = |key: &String| placed.iter().find(|each| shortcuts::key_of(each) == *key).cloned();
            let mut next = order.iter().filter_map(find);
            let place = |each: &RailShortcut| if shown.contains(&shortcuts::key_of(each)) { next.next() } else { Some(each.clone()) };
            Preferences { rail_shortcuts: Some(placed.iter().filter_map(place).collect()), ..Preferences::default() }
        }
    };
    let was = list.saved(app);
    let sent = keep(app, changed, tx);
    app.rail.asked = sent.then_some(Asked { list, was, order });
    sent
}

/// Where the button at `from` of `count` lands with the pointer at `x`, `y` from its own corner; none out of the rail.
fn landing(from: usize, count: usize, x: f32, y: f32) -> Option<usize> {
    let left = (super::CARD - SIDE) / 2.0 + WIDTH - super::CARD;
    let top = |index: usize| (index as f32 - from as f32) * PITCH;
    let pins = (0..count).map(|index| (top(index), top(index) + SIDE));
    pin_at((x, y), (-left, WIDTH - left), (top(0) - HEAD, top(count.saturating_sub(1)) + SIDE), pins)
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
pub(super) fn movable(app: &Snowkite, list: List, key: &str, button: El) -> El {
    if !list.may_change(app) {
        return button;
    }
    let shown = list.shown(app);
    let mut button = button;
    if let Some(carried) = app.rail.carried.as_ref().filter(|carried| carried.list == list && carried.dy.abs() > CARRY_AFTER) {
        let at = |wanted: &str| shown.iter().position(|each| each == wanted);
        // out of the rail nothing moves: that is where a drop leaves it
        if let (Some(from), Some(index), Some(to)) = (at(&carried.key), at(key), carried.onto.as_deref().and_then(at)) {
            button = if from == index {
                button.offset(0.0, carried.dy).offset_motion(Anim::INSTANT).raise().fill(app.look.theme.colors.panel_selected)
            } else {
                button.offset(0.0, aside(index, from, to))
            };
        }
    }
    let (held, pressed) = (key.to_owned(), key.to_owned());
    button
        .shortcut_hint(if cfg!(target_os = "macos") { "⌥↑ ⌥↓" } else { "Alt+↑ Alt+↓" })
        .click_slop(CARRY_AFTER)
        .on_drag(move |app: &mut Snowkite, drag, tx: &mut Tx| match drag.phase {
            // a finger scrolls the rail, and its menu moves
            Phase::Down => app.rail.carried = (!drag.touch()).then(|| Carried { list, key: held.clone(), dy: 0.0, onto: Some(held.clone()) }),
            Phase::Move => {
                let mut shown = list.shown(app);
                let Some(from) = shown.iter().position(|each| *each == held) else { return };
                if let Some(carried) = &mut app.rail.carried {
                    carried.dy = drag.dy;
                    carried.onto = landing(from, shown.len(), drag.start_x + drag.dx, drag.start_y + drag.dy).map(|to| shown.swap_remove(to));
                    tx.animated();
                }
            }
            Phase::Up => {
                let Some(carried) = app.rail.carried.take() else { return };
                tx.animated();
                if let Some(onto) = carried.onto.filter(|_| !drag.cancelled() && carried.dy.abs() > CARRY_AFTER) {
                    put(app, list, &carried.key, &onto, tx);
                }
            }
        })
        .chain_on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            let down = event.key == Key::Down;
            if !event.mods.alt || !(down || event.key == Key::Up) {
                return false;
            }
            let shown = list.shown(app);
            let from = shown.iter().position(|each| *each == pressed);
            if let Some(to) = from.and_then(|from| if down { Some(from + 1) } else { from.checked_sub(1) }).and_then(|to| shown.get(to))
                && put(app, list, &pressed, to, tx)
            {
                tell(app, list, &pressed);
            }
            true
        })
}

/// Says the place of the mod just moved, to who does not see it.
pub(super) fn tell(app: &mut Snowkite, list: List, key: &str) {
    if list != List::Mods {
        return;
    }
    let shown = list.shown(app);
    let place = shown.iter().position(|each| each == key).unwrap_or_default() + 1;
    let name = mods::shown(app).into_iter().find(|each| each.id == key).map(|each| each.name.clone()).unwrap_or_default();
    app.rail.placed = (snowkite_core::words::t().mods.rail_place)(&name, place as f64, shown.len() as f64);
}

/// What was carried is gone from the rail: its release is never heard.
pub(super) fn poll(app: &mut Snowkite) -> bool {
    let gone = app.rail.carried.as_ref().is_some_and(|carried| !carried.list.shown(app).contains(&carried.key));
    if gone {
        app.rail.carried = None;
    }
    gone
}
