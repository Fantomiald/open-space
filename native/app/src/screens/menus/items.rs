//! The lightweight rows a screen gives a menu. Rune's rows are built from them for each frame.

use std::rc::Rc;

use rune::{Cx, El, PointerPress, Side, TextStyle, Tx, col, el, row, text};
use rune_kit::{Menu, MenuEntry, MenuItem as RuneItem, Placement};

use super::{Items, Menus};
use crate::kit::shown::kbd;
use crate::kit::{digits, switch};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// What picking a row does.
pub type Action = Rc<dyn Fn(&mut Snowkite, &mut Tx)>;

/// One action or choice in a menu.
pub struct Item {
    pub(crate) key: Option<String>,
    pub(crate) label: String,
    pub(crate) lead: Option<El>,
    /// the lead keeps its own colours
    pub(crate) marked: bool,
    /// read out in place of the label
    pub(crate) said: Option<String>,
    pub(crate) context: Option<(String, Items)>,
    pub(crate) shortcut: Option<String>,
    pub(crate) badge: Option<String>,
    pub(crate) waits: bool,
    pub(crate) description: Option<String>,
    pub(crate) help: Option<String>,
    pub(crate) danger: bool,
    pub(crate) apart: Option<bool>,
    pub(crate) disabled: bool,
    pub(crate) aria_disabled: bool,
    pub(crate) checked: Option<bool>,
    pub(crate) radio: bool,
    pub(crate) many: bool,
    pub(crate) selected: bool,
    pub(crate) wrap: bool,
    pub(crate) close: bool,
    pub(crate) action: Option<Action>,
    pub(crate) children: Option<Vec<Item>>,
}

impl Item {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            key: None,
            label: label.into(),
            lead: None,
            marked: false,
            said: None,
            context: None,
            shortcut: None,
            badge: None,
            waits: false,
            description: None,
            help: None,
            danger: false,
            apart: None,
            disabled: false,
            aria_disabled: false,
            checked: None,
            radio: false,
            many: false,
            selected: false,
            wrap: false,
            close: true,
            action: None,
            children: None,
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

    /// A mark before the label, in its own colours.
    pub fn mark(mut self, mark: El) -> Self {
        self.marked = true;
        self.icon(mark)
    }

    /// What is read out, where the label does not say it all.
    pub fn said(mut self, said: impl Into<String>) -> Self {
        self.said = Some(said.into());
        self
    }

    /// The menu this row has of its own, which takes the place of the one it is in. `return_to`: what has the keyboard then.
    pub fn context(mut self, return_to: String, items: impl Fn(&Snowkite) -> MenuItems + 'static) -> Self {
        self.context = Some((return_to, Rc::new(items)));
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

    /// Its badge asks for attention.
    pub fn waits(mut self, waits: bool) -> Self {
        self.waits = waits;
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

    /// On or off, with a switch at its end.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self.radio = false;
        self
    }

    /// One of several, with a tick at its end; one with an icon shows its choice there.
    pub fn radio(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self.radio = true;
        self
    }

    /// One of several that can be on at once, ticked at its end: picking it leaves the menu open.
    pub fn many(mut self, checked: bool) -> Self {
        self.many = true;
        self.checked(checked).close_on_select(false)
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

    pub fn on_select(mut self, action: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> Self {
        self.action = Some(Rc::new(action));
        self
    }

    pub fn submenu(mut self, children: Vec<Item>) -> Self {
        self.children = Some(children);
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
    pub(crate) min_width: Option<f32>,
    pub(crate) max_width: Option<f32>,
    pub(crate) placement: Placement,
    pub(crate) gutter: f32,
}

impl MenuItems {
    pub fn new(label: impl Into<String>) -> Self {
        Self { label: label.into(), entries: vec![], min_width: None, max_width: None, placement: Placement::BottomEnd, gutter: 4.0 }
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
        self.min_width = Some(width);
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

    /// `least`: how wide it is at least, unless it says so itself.
    pub(crate) fn build(self, key: &str, least: f32, theme: &Theme, cx: &Cx<Snowkite>) -> Menu {
        let label = if self.label.is_empty() { snowkite_core::words::t().session.detail.more } else { &self.label };
        let mut menu = Menu::new(key).label(label).min_width(self.min_width.unwrap_or(least)).placement(self.placement).gutter(self.gutter);
        if let Some(width) = self.max_width {
            menu = menu.max_width(width);
        }
        let slots = slots(self.entries.iter().filter_map(|entry| if let Entry::Item(item) = entry { Some(item.as_ref()) } else { None }));
        let rows = Rows { width: width(&format!("{key}-menu"), cx), slots, theme };
        for entry in self.entries {
            menu = match entry {
                Entry::Item(item) => menu.item(rows.item(*item, cx)),
                Entry::Separator => menu.separator(),
                // Rune's own is in the colour of its chevrons, which are not drawn
                Entry::Label(label) => {
                    let words = text(label.clone()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(theme.colors.text_muted);
                    menu.custom(row().role("heading").label(label).h(28.0).px(10.0).items_center().child(words.a11y_hidden()))
                }
                Entry::Custom(row) => menu.custom(row),
            };
        }
        menu
    }
}

/// How wide a menu is laid out, its padding left out (a border takes no room): what its rows reach across.
fn width(key: &str, cx: &Cx<Snowkite>) -> f32 {
    cx.layout_size(key).map_or(0.0, |[width, _]| width - 2.0 * 4.0)
}

/// The marks Rune keeps room for at the end of every row, when one of them has some.
fn slots<'a>(items: impl Iterator<Item = &'a Item>) -> u8 {
    items.map(|item| u8::from(item.checked.is_some()) + u8::from(item.children.is_some())).max().unwrap_or(0)
}

/// The rows of one menu. Rune's have the roles, the keys and the submenus; what is seen of a row is drawn here, over all
/// of it, as the mark that comes before Rune's own label, which is left empty.
struct Rows<'a> {
    width: f32,
    slots: u8,
    theme: &'a Theme,
}

impl Rows<'_> {
    fn item(&self, item: Item, cx: &Cx<Snowkite>) -> RuneItem {
        let looks = self.looks(&item, cx);
        let Item { key, label, said, description, help, disabled, aria_disabled, checked, radio, selected, close, action, children, .. } = item;
        let tall = description.is_some();
        let mut row =
            RuneItem::new("").a11y_label(said.unwrap_or(label)).lead(looks).disabled(disabled).aria_disabled(aria_disabled).selected(selected).wrap(tall).close_on_select(close);
        if let Some(checked) = checked {
            row = if radio { row.radio(checked) } else { row.checked(checked) };
        }
        if let Some(description) = description {
            row = row.a11y_description(description);
        }
        if let Some(help) = help {
            row = row.help(help);
        }
        if let Some(children) = children {
            // beside the whole menu, not just its row
            let sub = key.as_ref().map(|key| format!("{key}-sub-menu"));
            let rows = Rows { width: sub.map_or(0.0, |sub| width(&sub, cx)), slots: slots(children.iter()), theme: self.theme };
            let mut entries = vec![];
            for item in children {
                if !entries.is_empty() && item.apart.unwrap_or(item.danger) {
                    entries.push(MenuEntry::Separator);
                }
                entries.push(MenuEntry::item(rows.item(item, cx)));
            }
            row = row.submenu_entries(entries).submenu_min_width(176.0).submenu_gutter(8.0 + 4.0);
        }
        if let Some(key) = key {
            row = row.key(key);
        }
        if let Some(action) = action {
            row = row.on_select_tx(move |app: &mut Snowkite, tx: &mut Tx| action(app, tx));
        }
        row
    }

    fn looks(&self, item: &Item, cx: &Cx<Snowkite>) -> El {
        let c = &self.theme.colors;
        let ink = if item.danger {
            c.error
        } else if item.aria_disabled {
            c.text_muted
        } else {
            c.text
        };
        let quiet = if item.danger { c.error } else { c.text_muted };
        let small = |icon: El| icons::sized(icon, sizes::ICON_SM).color(quiet);
        let name = text(item.label.clone()).font(sizes::SMALL).color(ink).truncate();
        let note = item.description.clone().map(|note| text(note).font(sizes::CAPTION).color(c.text_faint).max_w(240.0).wrap());
        let mut end = vec![];
        end.extend(item.shortcut.as_ref().map(|keys| kbd(keys, false, self.theme)));
        end.extend(item.badge.clone().map(|badge| digits(text(badge).font(sizes::SMALL)).color(if item.waits { c.permission } else { c.text_muted })));
        end.extend(match item.checked {
            Some(on) if !item.radio && !item.many => Some(switch("switch", "", on).build(self.theme).inert()),
            Some(true) if item.many || item.lead.is_none() => Some(small(icons::check())),
            _ => None,
        });
        if item.children.is_some() {
            let left = item.key.as_ref().and_then(|key| cx.anchor_placement(&format!("{key}-sub-menu"))).is_some_and(|(side, _)| side == Side::Left);
            end.push(small(if left { icons::chevron_left() } else { icons::chevron_right() }));
        }
        let lead = item.lead.clone().map(|icon| {
            if item.marked {
                icon
            } else if item.aria_disabled {
                small(icon).opacity(0.45)
            } else {
                small(icon)
            }
        });
        let mut looks = row().gap(8.0).items_center().min_h(20.0).children(lead).child(col().child(name).children(note)).child(el().grow(1.0));
        looks = looks.children((!end.is_empty()).then(|| row().pl(4.0).gap(8.0).items_center().children(end)));
        // Rune's own padding is 12 and 6 points, then come its empty label and its marks, unseen: 8 points on both sides
        let after = if self.slots > 0 { 8.0 + 8.0 + 24.0 * f32::from(self.slots) } else { 8.0 };
        let looks = looks.min_w(self.width - 16.0).ml(-4.0).mr(2.0 - after);
        let Some((return_to, items)) = item.context.clone() else { return looks };
        looks.on_secondary_press(move |app: &mut Snowkite, point: PointerPress, tx: &mut Tx| Menus::open_from_row(app, point, return_to.clone(), items.clone(), tx))
    }
}
