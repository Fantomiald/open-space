//! The menu of a tab: what moves and closes it, then what the list has for its session.

use std::rc::Rc;

use rune::Tx;
use snowkite_core::words::t;

use super::plan::{face, find};
use super::{bar_of, close_one, close_tabs, focus_tab, rename};
use crate::screens::menus::{Item, MenuItems, SessionActions, list_menu_items};
use crate::screens::window::session;
use crate::{Snowkite, icons};

/// The tabs of a window that have nothing to say, but for the one shown.
fn calm(app: &Snowkite, shown: &str) -> Vec<String> {
    let group = app.state.desk.tabs().group_of(shown).unwrap_or_default();
    group.iter().filter(|id| *id != shown && app.state.is_calm(id)).cloned().collect()
}

/// Moves a tab in its window, before the tab `before` (none: last).
fn mover(id: &str, into: &str, before: Option<String>) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    let (id, into) = (id.to_owned(), into.to_owned());
    move |app, tx| {
        app.act(tx, |desk| desk.move_tab(&id, &into, before.as_deref()));
        focus_tab(app, Some(&id), tx);
    }
}

pub fn of(app: &Snowkite, id: &str) -> MenuItems {
    let words = &t().focus.open_tabs;
    let Some(session) = find(app, id) else { return MenuItems::new("") };
    let mut menu = MenuItems::new(face(app, session, None).name);
    let own = || id.to_owned();
    match app.state.desk.tabs().group_of(id) {
        None => {
            let opened = own();
            menu = menu.item(Item::new(words.reopen).key("tab-reopen").icon(icons::history()).on_select(move |app: &mut Snowkite, tx| {
                app.act(tx, |desk| desk.open_tab(&opened, true));
                focus_tab(app, Some(&opened), tx);
            }));
        }
        Some(group) => {
            for item in in_window(app, id, group) {
                menu = menu.item(item);
            }
        }
    }
    let alone = session.team.is_none();
    let actions = SessionActions { on_rename: alone.then(|| Rc::new(rename) as _), on_leave: alone.then(|| Rc::new(session::leave) as _), ..SessionActions::default() };
    menu = menu.separator();
    menu.entries.extend(list_menu_items(app, id, &actions).entries);
    menu
}

/// What a tab does in its window.
fn in_window(app: &Snowkite, id: &str, group: &[String]) -> Vec<Item> {
    let words = &t().focus.open_tabs;
    let own = || id.to_owned();
    let mut items = vec![];
    if app.state.desk.tabs().previews.iter().any(|preview| preview == id) {
        let kept = own();
        items.push(Item::new(words.keep).key("tab-keep").icon(icons::check()).on_select(move |app: &mut Snowkite, tx| app.act(tx, |desk| desk.keep_tab(&kept))));
    }
    let beside = app.state.tab_sections(group).into_iter().map(|section| section.ids).find(|ids| ids.iter().any(|tab| tab == id)).unwrap_or_default();
    if let Some(at) = beside.iter().position(|tab| tab == id) {
        if let Some(before) = at.checked_sub(1).and_then(|at| beside.get(at)) {
            items.push(Item::new(words.move_left).key("tab-left").icon(icons::back()).on_select(mover(id, id, Some(before.clone()))));
        }
        if let Some(after) = beside.get(at + 1) {
            let before = group.iter().skip_while(|tab| *tab != after).nth(1).cloned();
            items.push(Item::new(words.move_right).key("tab-right").icon(icons::send()).on_select(mover(id, id, before)));
        }
    }
    if group.len() > 1 {
        let apart = own();
        let mut item = Item::new(words.other_window).key("tab-window").icon(icons::columns()).on_select(move |app: &mut Snowkite, tx| {
            app.act(tx, |desk| desk.toggle_open(&apart));
            focus_tab(app, Some(&apart), tx);
        });
        if !app.state.has_window_room(id) {
            item = item.disabled(true).help(words.no_window_room);
        }
        items.push(item);
    }
    let windows = app.state.desk.shown().iter().enumerate().filter(|(_, other)| !group.contains(other)).filter_map(|(at, other)| {
        let name = face(app, find(app, other)?, None).name;
        Some(Item::new((words.window_of)((at + 1) as f64, &name)).key(format!("tab-to-{other}")).icon(icons::columns()).on_select(mover(id, other, None)))
    });
    let windows: Vec<Item> = windows.collect();
    if !windows.is_empty() {
        items.push(Item::new(words.move_to).key("tab-move").icon(icons::columns()).submenu(windows));
    }
    let closed = own();
    let this = Item::new(if group.len() > 1 { words.close_this } else { words.close }).key("tab-close");
    let this = this.on_select(move |app: &mut Snowkite, tx| close_one(app, &closed, tx));
    if group.len() == 1 {
        items.push(this.icon(icons::close()));
        return items;
    }
    let closes = |label: &str, key: &str, ids: Vec<String>| Item::new(label).key(key).on_select(move |app: &mut Snowkite, tx| close_tabs(app, &ids, tx));
    let others = group.iter().filter(|tab| *tab != id).cloned().collect();
    let mut choices = vec![this, closes(words.close_others, "tab-close-others", others)];
    let quiet = bar_of(app, id).map(|shown| calm(app, &shown)).unwrap_or_default();
    if !quiet.is_empty() {
        choices.push(closes(words.close_calm, "tab-close-calm", quiet));
    }
    items.push(Item::new(words.close_menu).key("tab-close-menu").icon(icons::close()).submenu(choices));
    items
}
