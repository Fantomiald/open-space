//! The menus of sessions, folders, people and models: opened by a screen at a point or under a button, drawn over it.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use rune::{Cx, El, Key, KeyEvent, PointerKind, PointerPress, TextEdit, Tx, el};
use rune_kit::{Kit, MenuCheckPlacement, MenuMetrics, MenuState, PopupRowMetrics, Radius};

use crate::kit::over::over;
use crate::theme::{Theme, sizes};
use crate::{Atrium, Place};

mod items;
mod pickers;
mod project;
mod session;
mod tune;
pub use items::{Action, Choose, Entry, Item, MenuItems};
pub use pickers::{
    AUTO, FolderCallback, FolderEdit, FolderMenuProps, FolderPickerProps, PersonPickerProps, SessionFolderCallback, SessionWhoCallback, Who, WhoCallback, folder_menu,
    folder_picker, person_picker, who_picker,
};
pub use project::under as project_menu;
pub use session::{
    LeaveCallback, Leaving, SessionActions, SessionCallback, SessionRows, leave_now, menu_items as session_menu_items, send_leaving, session_context_menu, session_menu_under,
};
pub use tune::{menu_items as tune_menu_items, tune_context_menu, tune_menu_under};

#[cfg(test)]
mod tests;

type Items = Rc<dyn Fn(&Atrium) -> MenuItems>;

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
    queries: BTreeMap<String, TextEdit>,
    committed: BTreeMap<String, String>,
}

enum Open {
    Menu(OpenMenu),
    Picker(Box<pickers::OpenPicker>),
}

/// What is open in the window that asked for it. Screens keep their own drafts; this keeps only the menu machine.
#[derive(Default)]
pub struct Menus {
    open: Option<Open>,
    now: f64,
}

impl Menus {
    pub fn is_open(&self) -> bool {
        match &self.open {
            Some(Open::Menu(open)) => open.state.is_open(),
            Some(Open::Picker(open)) => open.state.is_open(),
            None => false,
        }
    }

    pub(crate) fn now(&self) -> f64 {
        self.now
    }

    pub(crate) fn query(&self, key: &str) -> &str {
        match &self.open {
            Some(Open::Menu(open)) => open.queries.get(key).map(|query| query.text.as_str()).unwrap_or(""),
            _ => "",
        }
    }

    pub(crate) fn query_edit(&self, key: &str) -> TextEdit {
        match &self.open {
            Some(Open::Menu(open)) => open.queries.get(key).cloned().unwrap_or_default(),
            _ => TextEdit::default(),
        }
    }

    pub(crate) fn query_mut(&mut self, key: &str) -> Option<&mut TextEdit> {
        match &mut self.open {
            Some(Open::Menu(open)) => Some(open.queries.entry(key.to_owned()).or_default()),
            _ => None,
        }
    }

    fn same_window(open: &OpenMenu, key: &str, tx: &Tx) -> bool {
        open.key == key && open.window.as_deref() == tx.window_key()
    }

    fn show(app: &mut Atrium, key: String, anchor: Anchor, items: Items, tx: &mut Tx, toggle: bool) {
        let focus = format!("{key}-menu");
        if toggle
            && let Some(Open::Menu(open)) = &mut app.menus.open
            && Self::same_window(open, &key, tx)
            && open.state.is_open()
        {
            open.state.close();
            open.queries.clear();
            open.committed.clear();
            return;
        }
        let mut queries = BTreeMap::new();
        let mut committed = BTreeMap::new();
        for (key, value) in (items)(app).initial_inputs() {
            queries.insert(key.clone(), TextEdit::new(value.clone()));
            committed.insert(key, value);
        }
        let return_to = match anchor {
            Anchor::At(_, _) => key.clone(),
            Anchor::Under => format!("{key}-trigger"),
        };
        let input_keys: Vec<String> = queries.keys().cloned().collect();
        app.menus.open =
            Some(Open::Menu(OpenMenu { key, window: tx.window_key().map(str::to_owned), anchor, return_to, items, state: MenuState::with_open(true), queries, committed }));
        tx.focus_when_shown(focus, false);
        for key in input_keys {
            tx.focus_when_shown(key, false);
        }
    }

    /// Closes a side list but keeps the main tuning panel open, as the web does.
    pub(crate) fn close_submenus(app: &mut Atrium, tx: &mut Tx) {
        let Some(Open::Menu(open)) = &mut app.menus.open else { return };
        let Some(parent) = open.state.open_submenu_path().last().cloned() else { return };
        open.state = MenuState::with_open(true);
        open.queries.clear();
        open.committed.clear();
        tx.focus_when_shown(parent, false);
    }

    /// Commits a free-text row once, when Enter or blur gives it a new value.
    pub(crate) fn commit_input(app: &mut Atrium, tx: &mut Tx, key: &str, action: items::Choose) {
        let Some(Open::Menu(open)) = &mut app.menus.open else { return };
        let value = open.queries.get(key).map(|query| query.text.trim().to_owned()).unwrap_or_default();
        if open.committed.get(key) == Some(&value) {
            return;
        }
        open.committed.insert(key.to_owned(), value.clone());
        action(app, &value, tx);
    }
}

/// An area that opens `items` at a secondary press, at Shift+F10, or after a touch held for 450 ms.
pub fn context_menu(key: impl Into<String>, area: El, items: impl Fn(&Atrium) -> MenuItems + 'static) -> El {
    let key = key.into();
    let area = area.key(key.clone());
    let items: Items = Rc::new(items);
    let open = Rc::new(move |app: &mut Atrium, point: PointerPress, tx: &mut Tx| {
        Menus::show(app, key.clone(), Anchor::At(point.x, point.y), items.clone(), tx, false);
    });
    let secondary = open.clone();
    area.on_secondary_press(move |app: &mut Atrium, point, tx: &mut Tx| secondary(app, point, tx))
        .on_long_press(move |app: &mut Atrium, point: rune::PointerEvent, tx: &mut Tx| open(app, point.window(), tx))
        .long_press_delay(Duration::from_millis(450))
        .long_press_pointer_kinds([PointerKind::Touch])
}

/// A button that opens `items` below it. Its key is `<key>-trigger`; the overlay is drawn by `Menus` at the window root.
pub fn menu_under(key: impl Into<String>, trigger: El, items: impl Fn(&Atrium) -> MenuItems + 'static) -> El {
    let key = key.into();
    let items: Items = Rc::new(items);
    let open = items.clone();
    let toggle_key = key.clone();
    trigger
        .key(format!("{key}-trigger"))
        .chain_on_press(move |app: &mut Atrium, tx: &mut Tx| {
            Menus::show(app, toggle_key.clone(), Anchor::Under, open.clone(), tx, true);
        })
        .chain_on_key(move |app: &mut Atrium, event: &KeyEvent, tx: &mut Tx| {
            if event.key == Key::Function(10) && event.mods.shift {
                Menus::show(app, key.clone(), Anchor::Under, items.clone(), tx, false);
                true
            } else {
                false
            }
        })
}

impl Place for Menus {
    fn heard(app: &mut Atrium, message: &str, _: &mut Tx) {
        if message != r#"{"openSpace":"pressed"}"# {
            return;
        }
        match &mut app.menus.open {
            Some(Open::Menu(open)) => open.state.close(),
            Some(Open::Picker(open)) => open.state.close(),
            None => {}
        }
    }

    fn poll(app: &mut Atrium, now: f64, tx: &mut Tx) -> bool {
        app.menus.now = now;
        let picker = pickers::poll(app, tx);
        let empty = match &app.menus.open {
            Some(Open::Menu(open)) if open.state.is_open() => (open.items)(app).entries.is_empty(),
            _ => false,
        };
        if empty && let Some(Open::Menu(open)) = &mut app.menus.open {
            open.state.close();
        }
        picker || empty
    }

    fn key(app: &mut Atrium, event: &KeyEvent, tx: &mut Tx) -> bool {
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

    fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
        match &app.menus.open {
            Some(Open::Menu(open)) => {
                if open.window.as_deref() != cx.window_key() {
                    return None;
                }
                let content = (open.items)(app);
                let mut menu = content.build(&open.key).modal(false).open_state(&open.state, |app: &mut Atrium| {
                    let Some(Open::Menu(open)) = &mut app.menus.open else { unreachable!() };
                    &mut open.state
                });
                if let Anchor::At(x, y) = open.anchor {
                    menu = menu.at(x, y).gutter(8.0);
                }
                menu = menu.focus_return(open.return_to.clone());
                let mut layer = vec![];
                menu.build_overlay(&kit(&app.look.theme), &mut layer);
                Some(over(el(), layer).absolute(0.0, 0.0).w_full().h_full())
            }
            Some(Open::Picker(open)) => pickers::overlay(app, open, cx),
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
    kit.c.border_muted = c.border;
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
        standard_padding: 4.0,
        border_width: 1.0,
        border_color: Some(c.line),
        fill: Some(c.field),
        check_placement: MenuCheckPlacement::Leading,
        check_color: Some(c.text),
        selected_fill: Some(c.tint_2),
        ..menu
    });
    kit
}
