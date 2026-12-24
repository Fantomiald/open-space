//! The lightweight rows a screen gives a menu. Rune's rows are built from them for each frame.

use std::rc::Rc;

use rune::{El, Tx};
use rune_kit::{Menu, MenuEntry, MenuItem as RuneItem, Placement};

use crate::Atrium;

/// What picking a row does.
pub type Action = Rc<dyn Fn(&mut Atrium, &mut Tx)>;
/// What choosing a picker row does, with the row's id.
pub type Choose = Rc<dyn Fn(&mut Atrium, &str, &mut Tx)>;

/// One action or choice in a menu.
pub struct Item {
    pub(crate) key: Option<String>,
    pub(crate) label: String,
    pub(crate) lead: Option<El>,
    pub(crate) shortcut: Option<String>,
    pub(crate) badge: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) help: Option<String>,
    pub(crate) danger: bool,
    pub(crate) apart: Option<bool>,
    pub(crate) disabled: bool,
    pub(crate) aria_disabled: bool,
    pub(crate) checked: Option<bool>,
    pub(crate) radio: bool,
    pub(crate) selected: bool,
    pub(crate) wrap: bool,
    pub(crate) close: bool,
    pub(crate) action: Option<Action>,
    pub(crate) children: Option<Vec<Item>>,
    pub(crate) custom: Option<El>,
    pub(crate) input_value: Option<String>,
    pub(crate) submenu_action: Option<Action>,
}

impl Item {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            key: None,
            label: label.into(),
            lead: None,
            shortcut: None,
            badge: None,
            description: None,
            help: None,
            danger: false,
            apart: None,
            disabled: false,
            aria_disabled: false,
            checked: None,
            radio: false,
            selected: false,
            wrap: false,
            close: true,
            action: None,
            children: None,
            custom: None,
            input_value: None,
            submenu_action: None,
        }
    }

    /// A row drawn by the calling screen, such as a search field.
    pub fn custom(custom: El) -> Self {
        Self { custom: Some(custom), ..Self::new("") }
    }

    /// A free-text row and the value its draft starts with.
    pub fn input(custom: El, initial: impl Into<String>) -> Self {
        Self { custom: Some(custom), input_value: Some(initial.into()), ..Self::new("") }
    }

    fn initial_inputs(&self, out: &mut Vec<(String, String)>) {
        if let (Some(key), Some(value)) = (&self.key, &self.input_value) {
            out.push((key.clone(), value.clone()));
        }
        for child in self.children.as_deref().into_iter().flatten() {
            child.initial_inputs(out);
        }
    }

    /// A stable key, also used by Rune to remember an open submenu.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// An icon or mark before the label.
    pub fn icon(mut self, icon: El) -> Self {
        self.lead = Some(icon);
        self
    }

    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    pub fn badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    /// A faint second line.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The full name or the reason a row cannot act.
    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    /// A separator before this row, unless it is first. Danger rows get one by default; false suppresses it.
    pub fn apart(mut self, apart: bool) -> Self {
        self.apart = Some(apart);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Disabled to activation, but still readable and reachable with the arrows.
    pub fn aria_disabled(mut self, disabled: bool) -> Self {
        self.aria_disabled = disabled;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self.radio = false;
        self
    }

    pub fn radio(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self.radio = true;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }

    /// Whether picking closes the menu. Checkboxes and multi-step choices can stay open.
    pub fn close_on_select(mut self, close: bool) -> Self {
        self.close = close;
        self
    }

    pub fn on_select(mut self, action: impl Fn(&mut Atrium, &mut Tx) + 'static) -> Self {
        self.action = Some(Rc::new(action));
        self
    }

    pub fn submenu(mut self, children: Vec<Item>) -> Self {
        self.children = Some(children);
        self
    }

    /// Runs when this row's submenu opens, for example to focus its search field.
    pub fn on_submenu(mut self, action: impl Fn(&mut Atrium, &mut Tx) + 'static) -> Self {
        self.submenu_action = Some(Rc::new(action));
        self
    }
}

/// A row that is not an action.
pub enum Entry {
    Item(Box<Item>),
    Separator,
    Label(String),
    Custom(El),
}

/// The localized rows and placement of one open menu.
pub struct MenuItems {
    pub(crate) label: String,
    pub(crate) entries: Vec<Entry>,
    pub(crate) min_width: f32,
    pub(crate) max_width: Option<f32>,
    pub(crate) placement: Placement,
    pub(crate) gutter: f32,
}

impl MenuItems {
    pub fn new(label: impl Into<String>) -> Self {
        Self { label: label.into(), entries: vec![], min_width: 200.0, max_width: None, placement: Placement::BottomStart, gutter: 6.0 }
    }

    pub fn item(mut self, item: Item) -> Self {
        if !self.entries.is_empty() && item.apart.unwrap_or(item.danger) {
            self.entries.push(Entry::Separator);
        }
        self.entries.push(Entry::Item(Box::new(item)));
        self
    }

    pub fn separator(mut self) -> Self {
        self.entries.push(Entry::Separator);
        self
    }

    pub fn group_label(mut self, label: impl Into<String>) -> Self {
        self.entries.push(Entry::Label(label.into()));
        self
    }

    pub fn custom(mut self, row: El) -> Self {
        self.entries.push(Entry::Custom(row));
        self
    }

    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = Some(width);
        self
    }

    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }

    pub fn gutter(mut self, gutter: f32) -> Self {
        self.gutter = gutter;
        self
    }

    pub(crate) fn initial_inputs(&self) -> Vec<(String, String)> {
        let mut out = vec![];
        for entry in &self.entries {
            if let Entry::Item(item) = entry {
                item.initial_inputs(&mut out);
            }
        }
        out
    }

    pub(crate) fn build(self, key: &str) -> Menu {
        let label = if self.label.is_empty() { atrium_core::words::t().session.detail.more } else { &self.label };
        let mut menu = Menu::new(key).label(label).min_width(self.min_width).placement(self.placement).gutter(self.gutter);
        if let Some(width) = self.max_width {
            menu = menu.max_width(width);
        }
        for entry in self.entries {
            menu = match entry {
                Entry::Item(item) => match rune_entry(*item) {
                    MenuEntry::Item(item) => menu.item(*item),
                    MenuEntry::Custom(row) => menu.custom(row),
                    _ => unreachable!(),
                },
                Entry::Separator => menu.separator(),
                Entry::Label(label) => menu.group_label(label),
                Entry::Custom(row) => menu.custom(row),
            };
        }
        menu
    }
}

fn rune_item(item: Item) -> RuneItem {
    let Item {
        key,
        label,
        lead,
        shortcut,
        badge,
        description,
        help,
        danger,
        apart: _,
        disabled,
        aria_disabled,
        checked,
        radio,
        selected,
        wrap,
        close,
        action,
        children,
        custom: _,
        input_value: _,
        submenu_action,
    } = item;
    let mut row = RuneItem::new(label).danger(danger).disabled(disabled).aria_disabled(aria_disabled).selected(selected).wrap(wrap).close_on_select(close);
    if let Some(key) = key {
        row = row.key(key);
    }
    if let Some(lead) = lead {
        row = row.lead(lead);
    }
    if let Some(shortcut) = shortcut {
        row = row.shortcut(shortcut);
    }
    if let Some(badge) = badge {
        row = row.badge(badge);
    }
    if let Some(description) = description {
        row = row.description(description);
    }
    if let Some(help) = help {
        row = row.help(help);
    }
    if let Some(checked) = checked {
        row = if radio { row.radio(checked) } else { row.checked(checked) };
    }
    if let Some(children) = children {
        row = row.submenu_entries(rune_entries(children)).submenu_gutter(8.0);
    }
    if let Some(action) = submenu_action {
        row = row.on_submenu_tx(move |app: &mut Atrium, open: bool, tx: &mut Tx| {
            if open {
                action(app, tx);
            }
        });
    }
    if let Some(action) = action {
        row = row.on_select_tx(move |app: &mut Atrium, tx: &mut Tx| action(app, tx));
    }
    row
}

fn rune_entries(items: Vec<Item>) -> Vec<MenuEntry> {
    let mut entries = vec![];
    for item in items {
        if !entries.is_empty() && item.apart.unwrap_or(item.danger) {
            entries.push(MenuEntry::Separator);
        }
        entries.push(rune_entry(item));
    }
    entries
}

fn rune_entry(item: Item) -> MenuEntry {
    if item.custom.is_some() {
        let Item { custom, .. } = item;
        return MenuEntry::Custom(custom.expect("a custom row"));
    }
    MenuEntry::item(rune_item(item))
}
