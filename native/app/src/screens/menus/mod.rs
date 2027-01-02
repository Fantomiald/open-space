//! The menus of sessions, folders, people and models: opened by a screen at a point or under a button, drawn over it.

use std::rc::Rc;
use std::time::Duration;

use rune::{Color, Cx, El, Key, KeyEvent, Live, PointerEvent, PointerKind, PointerPress, Tx, el};
use rune_kit::{Kit, MenuMetrics, MenuState, PopupRowMetrics, Radius};

use crate::kit::over::over;
use crate::theme::{Theme, sizes};
use crate::{Place, Snowkite};

mod editors;
mod items;
mod pickers;
mod place;
mod session;
mod tune;
pub use editors::{FileOf, editor_button, editor_items};
pub use items::{Action, Entry, Item, MenuItems};
pub use pickers::{
    AUTO, FolderCallback, FolderEdit, FolderMenuProps, FolderPickerProps, PersonPickerProps, SessionFolderCallback, SessionWhoCallback, StartMenuProps, Who, WhoCallback,
    folder_menu, folder_picker, open_start_menu, person_picker, who_picker,
};
pub use place::{PlaceProps, place_menu};
pub use session::{
    LeaveCallback, Leaving, SessionActions, SessionCallback, SessionRows, list_menu_items, menu_items as session_menu_items, send_leaving, session_context_menu,
    session_menu_under, turn_pin,
};
pub use tune::{AccountChoice, ProviderChoice, TuneChange, Tuned, Tuning, cli_badge, session_tune_menu, tune_menu};

#[cfg(test)]
mod tests;

type Items = Rc<dyn Fn(&Snowkite) -> MenuItems>;

#[derive(Clone, Copy)]
enum Anchor {
    At(f32, f32),
    Under,
}

struct OpenMenu {
    key: String,
    window: Option<String>,
    anchor: Anchor,
    return_to: String,
    items: Items,
    state: MenuState,
}

enum Open {
    Menu(OpenMenu),
    Picker(Box<pickers::OpenPicker>),
    Place(Box<place::OpenPlace>),
    Tune(Box<tune::OpenTune>),
}

/// What is open in the window that asked for it. Screens keep their own drafts; this keeps only the menu machine.
#[derive(Default)]
pub struct Menus {
    open: Option<Open>,
    typed: tune::Typed,
}

impl Menus {
    pub fn is_open(&self) -> bool {
        match &self.open {
            Some(Open::Menu(open)) => open.state.is_open(),
            Some(Open::Picker(open)) => open.state.is_open(),
            Some(Open::Tune(_) | Open::Place(_)) => true,
            None => false,
        }
    }

    fn same_window(open: &OpenMenu, key: &str, tx: &Tx) -> bool {
        open.key == key && open.window.as_deref() == tx.window_key()
    }

    fn show(app: &mut Snowkite, key: String, anchor: Anchor, items: Items, tx: &mut Tx, toggle: bool) {
        if toggle
            && let Some(Open::Menu(open)) = &mut app.menus.open
            && Self::same_window(open, &key, tx)
            && open.state.is_open()
        {
            open.state.close();
            return;
        }
        let return_to = match anchor {
            Anchor::At(_, _) => key.clone(),
            Anchor::Under => format!("{key}-trigger"),
        };
        Self::set(app, key, anchor, return_to, items, tx);
    }

    /// The menu of a row, in the place of the menu the row is in.
    fn open_from_row(app: &mut Snowkite, at: PointerPress, return_to: String, items: Items, tx: &mut Tx) {
        Self::set(app, "row-context".to_owned(), Anchor::At(at.x, at.y), return_to, items, tx);
    }

    fn set(app: &mut Snowkite, key: String, anchor: Anchor, return_to: String, items: Items, tx: &mut Tx) {
        let focus = format!("{key}-menu");
        app.menus.open = Some(Open::Menu(OpenMenu { key, window: tx.window_key().map(str::to_owned), anchor, return_to, items, state: MenuState::with_open(true) }));
        // from the keyboard Enter picks the first row at once; from the pointer no row is chosen yet
        let keys = tx.by_keys();
        tx.focus_when_shown(focus, keys);
    }
}

/// An area that opens `items` at a secondary press, at Shift+F10, or after a touch held for 450 ms.
pub fn context_menu(key: impl Into<String>, area: El, items: impl Fn(&Snowkite) -> MenuItems + 'static) -> El {
    let key = key.into();
    let area = area.key(key.clone());
    let items: Items = Rc::new(items);
    let open = Rc::new(move |app: &mut Snowkite, point: PointerPress, tx: &mut Tx| {
        Menus::show(app, key.clone(), Anchor::At(point.x, point.y), items.clone(), tx, false);
    });
    let secondary = open.clone();
    held(area.on_secondary_press(move |app: &mut Snowkite, point, tx: &mut Tx| secondary(app, point, tx)), move |app, point, tx| open(app, point.window(), tx))
}

/// Where the menu of [`context_menu_beside`] opens.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    /// At the right of its area, whatever opens it.
    Always,
    /// At the right of the button that has the keyboard, for an area that holds several; at the pointer otherwise.
    FromKeys,
}

const BESIDE_GAP: f32 = 8.0;

/// A [`context_menu`] that opens beside a button instead of over it.
pub fn context_menu_beside(key: impl Into<String>, area: El, beside: Beside, items: impl Fn(&Snowkite) -> MenuItems + 'static) -> El {
    let key = key.into();
    let area = area.key(key.clone());
    let items: Items = Rc::new(items);
    let open = Rc::new(move |app: &mut Snowkite, point: PointerEvent, tx: &mut Tx| {
        let (key, items) = (key.clone(), items.clone());
        if beside == Beside::Always {
            let (right, top) = (point.window_x - point.x + point.w, point.window_y - point.y);
            Menus::show(app, key, Anchor::At(right + BESIDE_GAP, top), items, tx, false);
        } else if let Some(focused) = tx.focused().filter(|_| tx.by_keys()).map(str::to_owned) {
            let window = tx.window_key().map(str::to_owned);
            tx.read_layout(focused.clone(), move |app: &mut Snowkite, rect, tx| {
                let at = rect.map_or(Anchor::At(point.window_x, point.window_y), |[x, y, w, _]| Anchor::At(x + w + BESIDE_GAP, y));
                let focus = format!("{key}-menu");
                Menus::set(app, key, at, focused, items, tx);
                // what is given to a read of the layout knows neither its window nor that the keyboard asked
                if let Some(Open::Menu(open)) = &mut app.menus.open {
                    open.window = window;
                }
                tx.focus_when_shown(focus, true);
            });
        } else {
            Menus::show(app, key, Anchor::At(point.window_x, point.window_y), items, tx, false);
        }
    });
    let secondary = open.clone();
    held(area.on_secondary_press_local(move |app: &mut Snowkite, point, tx: &mut Tx| secondary(app, point, tx)), move |app, point, tx| open(app, point, tx))
}

/// What a touch held still does.
fn held(area: El, open: impl Fn(&mut Snowkite, PointerEvent, &mut Tx) + 'static) -> El {
    area.on_long_press(open).long_press_delay(Duration::from_millis(450)).long_press_pointer_kinds([PointerKind::Touch])
}

/// A button, keyed `button`, that opens `items` at its right; `key` is the one of the menu.
pub fn menu_beside(key: impl Into<String>, button: &str, trigger: El, items: impl Fn(&Snowkite) -> MenuItems + 'static) -> El {
    let (key, button) = (key.into(), button.to_owned());
    let items: Items = Rc::new(items);
    trigger.chain_on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        if let Some(Open::Menu(open)) = &mut app.menus.open
            && Menus::same_window(open, &key, tx)
            && open.state.is_open()
        {
            open.state.close();
            return;
        }
        let (key, button, items) = (key.clone(), button.clone(), items.clone());
        let window = tx.window_key().map(str::to_owned);
        let keys = tx.by_keys();
        tx.read_layout(button.clone(), move |app: &mut Snowkite, rect, tx| {
            let Some([x, y, w, _]) = rect else { return };
            let focus = format!("{key}-menu");
            Menus::set(app, key, Anchor::At(x + w + BESIDE_GAP, y), button, items, tx);
            if let Some(Open::Menu(open)) = &mut app.menus.open {
                open.window = window;
            }
            tx.focus_when_shown(focus, keys);
        });
    })
}

/// The same for a button a camera moves: `drawn` is where it is seen.
pub fn menu_beside_drawn(key: impl Into<String>, button: &str, trigger: El, drawn: &Live<[f32; 4]>, items: impl Fn(&Snowkite) -> MenuItems + 'static) -> El {
    let (key, button, rect) = (key.into(), button.to_owned(), drawn.clone());
    let items: Items = Rc::new(items);
    trigger.drawn_rect_into(drawn).chain_on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        let [x, y, w, _] = rect.get();
        Menus::set(app, key.clone(), Anchor::At(x + w + BESIDE_GAP, y), button.clone(), items.clone(), tx);
    })
}

/// A button that opens `items` below it. Its key is `<key>-trigger`; the overlay is drawn by `Menus` at the window root.
pub fn menu_under(key: impl Into<String>, trigger: El, items: impl Fn(&Snowkite) -> MenuItems + 'static) -> El {
    let key = key.into();
    let items: Items = Rc::new(items);
    let open = items.clone();
    let toggle_key = key.clone();
    trigger
        .key(format!("{key}-trigger"))
        .chain_on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            Menus::show(app, toggle_key.clone(), Anchor::Under, open.clone(), tx, true);
        })
        .chain_on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            if event.key == Key::Function(10) && event.mods.shift {
                Menus::show(app, key.clone(), Anchor::Under, items.clone(), tx, false);
                true
            } else {
                false
            }
        })
}

impl Place for Menus {
    fn heard(app: &mut Snowkite, message: &str, tx: &mut Tx) {
        if message != r#"{"openSpace":"pressed"}"# {
            return;
        }
        match &mut app.menus.open {
            Some(Open::Menu(open)) => open.state.close(),
            Some(Open::Picker(open)) => open.state.close(),
            Some(Open::Tune(_)) => tune::leave(app, tx),
            Some(Open::Place(_)) => place::leave(app, tx),
            None => {}
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let changed = pickers::poll(app, tx) | tune::poll(app, tx) | place::poll(app, tx);
        let empty = match &app.menus.open {
            Some(Open::Menu(open)) if open.state.is_open() => (open.items)(app).entries.is_empty(),
            _ => false,
        };
        if empty && let Some(Open::Menu(open)) = &mut app.menus.open {
            open.state.close();
        }
        changed || empty
    }

    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.key != Key::Tab {
            return false;
        }
        match &mut app.menus.open {
            Some(Open::Menu(open)) if open.state.is_open() && open.window.as_deref() == tx.window_key() => {
                open.state.close();
                tx.return_focus(open.return_to.clone(), true);
                true
            }
            Some(Open::Picker(open)) if open.state.is_open() && open.window.as_deref() == tx.window_key() => {
                open.state.close();
                tx.return_focus(open.return_to.clone(), true);
                true
            }
            _ => false,
        }
    }

    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        match &app.menus.open {
            Some(Open::Menu(open)) => {
                if open.window.as_deref() != cx.window_key() {
                    return None;
                }
                let content = (open.items)(app);
                let least = if matches!(open.anchor, Anchor::At(..)) { 212.0 } else { 240.0 };
                let mut menu = content.build(&open.key, least, &app.look.theme, cx).modal(false).open_state(&open.state, |app: &mut Snowkite| {
                    let Some(Open::Menu(open)) = &mut app.menus.open else { unreachable!() };
                    &mut open.state
                });
                if let Anchor::At(x, y) = open.anchor {
                    menu = menu.at(x, y).gutter(8.0);
                }
                menu = menu.focus_return(open.return_to.clone());
                let mut layer = vec![];
                let mut kit = kit(&app.look.theme);
                // its chevrons: `items` draws the page's
                kit.c.text_faint = Color::TRANSPARENT;
                menu.build_overlay(&kit, &mut layer);
                Some(over(el(), layer).absolute(0.0, 0.0).w_full().h_full())
            }
            Some(Open::Picker(open)) => pickers::overlay(app, open, cx),
            Some(Open::Tune(open)) => tune::overlay(app, open, cx),
            Some(Open::Place(open)) => place::overlay(app, open, cx),
            None => None,
        }
    }
}

/// Rune's menu rows in the style of the page, not its neutral colors.
fn kit(theme: &Theme) -> Kit {
    let c = &theme.colors;
    let mut kit = Kit::neutral(!theme.light);
    kit.dark = !theme.light;
    kit.c.page = c.floor;
    kit.c.bg_base = c.work;
    kit.c.bg_deep = c.floor;
    kit.c.layer_01 = c.field;
    kit.c.layer_02 = c.tint_1;
    kit.c.layer_03 = c.tint_2;
    kit.c.layer_04 = c.tint_3;
    kit.c.text_base = c.text;
    kit.c.text_muted = c.text_secondary;
    kit.c.text_faint = c.text_muted;
    kit.c.text_accent = c.accent;
    kit.c.icon_base = c.text;
    kit.c.icon_muted = c.text_secondary;
    kit.c.icon_faint = c.text_muted;
    kit.c.icon_accent = c.accent;
    kit.c.border_muted = c.tint_2;
    kit.c.border_base = c.line;
    kit.c.border_strong = c.line;
    kit.c.border_focus = c.focus;
    kit.c.hover = c.tint_2;
    kit.c.pressed = c.tint_2;
    kit.c.scrim = c.overlay;
    kit.c.surface_raised = c.field;
    kit.c.surface_raised_base = c.field;
    kit.c.surface_raised_hover = c.tint_2;
    kit.c.surface_float = c.field;
    kit.c.border_weak = c.border;
    kit.c.border_hover = c.line;
    kit.c.border_active = c.accent;
    kit.c.text_strong = c.text;
    kit.c.text_weak = c.text_secondary;
    kit.c.std_border = c.line;
    kit.c.std_icon = c.text_secondary;
    kit.c.std_icon_strong = c.text;
    kit.c.std_text = c.text;
    kit.c.danger.fg = c.error;
    kit.c.danger.icon = c.error;
    kit.c.danger.border = c.error;
    kit.elevation.raised = theme.raised.clone();
    kit.elevation.floating = theme.menu.clone();
    kit.elevation.overlay = theme.menu.clone();
    kit.elevation.md = theme.menu.clone();
    kit.radius = Radius { xs: sizes::RADIUS_XS, sm: sizes::RADIUS_SM, md: sizes::RADIUS_LG, lg: sizes::RADIUS_LG, xl: sizes::RADIUS_XL };
    kit.motion.overlay = rune::Spring::new(sizes::DURATION, 0.0);
    kit.ty.ui_compact = sizes::SMALL;
    kit.ty.small = sizes::CAPTION;
    kit.ty.small_medium = sizes::LABEL;
    kit.metrics.popup_row = Some(PopupRowMetrics { height: sizes::HEIGHT, radius: sizes::RADIUS_SM, selected_fill: None });
    let menu = MenuMetrics::kit(&kit);
    kit.metrics.menu = Some(MenuMetrics {
        padding: 4.0,
        separator_above: 4.0,
        separator_below: 4.0,
        border_width: 1.0,
        border_color: Some(c.line),
        fill: Some(c.field),
        check_color: Some(Color::TRANSPARENT),
        selected_fill: Some(c.tint_2),
        ..menu
    });
    kit
}
