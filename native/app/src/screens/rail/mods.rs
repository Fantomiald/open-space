//! The mods pinned in the rail, and the menu of a mod.

use atrium_core::protocol::{Mod, Preferences};
use atrium_core::rules::js;
use atrium_core::state::layout::out::OutTarget;
use atrium_core::state::workspace::mods::{ModOpening, is_mod_shown, mod_opening, opening_key};
use atrium_core::words::t;
use rune::{Cx, El, Tx};

use super::keep;
use super::order::{List, movable};
use super::pages::{Tab, nav};
use crate::kit::icon_button;
use crate::screens::menus::{Item, MenuItems, context_menu, menu_under};
use crate::screens::shared::marks::{can, can_set};
use crate::{Atrium, icons};

/// `MAX_RAIL_MODS` of shared/mods.ts.
pub(super) const MOST: usize = 6;

fn find<'a>(app: &'a Atrium, id: &str) -> Option<&'a Mod> {
    app.state.mods().iter().find(|each| each.id == id)
}

/// The mods of the rail that are still there, in its order.
pub(super) fn shown(app: &Atrium) -> Vec<&Mod> {
    let pins = app.state.store.preferences().and_then(|preferences| preferences.rail_mods.as_deref()).unwrap_or_default();
    pins.iter().filter_map(|id| find(app, id)).collect()
}

/// Asks for these mods in the rail, in this order.
pub(super) fn pin(app: &mut Atrium, mods: Vec<String>, tx: &mut Tx) {
    keep(app, Preferences { rail_mods: Some(mods), ..Preferences::default() }, tx);
}

fn known(app: &Atrium) -> Vec<String> {
    shown(app).iter().map(|each| each.id.clone()).collect()
}

/// Pins a mod in the rail or takes it off: for every menu a mod has. None where the rail may not be changed.
pub fn pin_item(app: &Atrium, id: &str) -> Option<Item> {
    if !can_set(&app.state.store, "railMods") {
        return None;
    }
    let words = &t().mods;
    let known = known(app);
    let pinned = known.iter().any(|each| each == id);
    let full = !pinned && known.len() >= MOST;
    let (name, key, icon) = if pinned { (words.unpin, "mod-unpin", icons::unpin()) } else { (words.pin, "mod-pin", icons::pin()) };
    let id = id.to_owned();
    let item = Item::new(name).key(key).icon(icon).disabled(full).on_select(move |app: &mut Atrium, tx| {
        let mut mods = self::known(app);
        if pinned {
            mods.retain(|each| *each != id);
        } else {
            mods.push(id.clone());
        }
        pin(app, mods, tx);
    });
    Some(if full { item.help((words.rail_full)(MOST as f64)) } else { item })
}

/// What a mod's menu offers: how it opens, its place in the rail, its settings.
pub fn mod_items(app: &Atrium, id: &str) -> MenuItems {
    let Some(shown) = find(app, id) else { return MenuItems::new("") };
    let words = &t().mods;
    let mut menu = MenuItems::new((words.menu)(&shown.name));
    let usual = mod_opening(app.state.desk.kept(&opening_key(id)).and_then(|kept| kept.as_str()));
    for (how, name, icon) in [
        (ModOpening::Page, words.openings.page, icons::maximize()),
        (ModOpening::Beside, words.openings.beside, icons::columns()),
        (ModOpening::Floating, words.openings.floating, icons::pip()),
    ] {
        let id = id.to_owned();
        let icon = if how == usual { icons::check() } else { icon };
        menu = menu.item(Item::new(name).key(format!("mod-open-{}", how.as_str())).icon(icon).on_select(move |app: &mut Atrium, tx| {
            let width = app.rail.width.get();
            app.act(tx, |desk| desk.open_mod_as(&id, how, width));
        }));
    }
    let target = OutTarget::Mod { mod_id: id.to_owned() };
    menu = menu.item(Item::new(t().common.out.pop_out).key("mod-pop-out").icon(icons::pop_out()).on_select(move |app: &mut Atrium, tx| app.act(tx, |desk| desk.pop_out(&target))));
    if let Some(item) = pin_item(app, id) {
        menu = menu.item(item.apart(true));
    }
    if can(&app.state.store, "configureMod", None) {
        let (settings, edit) = (id.to_owned(), id.to_owned());
        menu = menu
            .item(
                Item::new(words.settings)
                    .key("mod-settings")
                    .icon(icons::settings())
                    .apart(true)
                    .on_select(move |app: &mut Atrium, tx| app.act(tx, |desk| desk.open_mod_settings(Some(&settings)))),
            )
            .item(
                Item::new(words.settings_view.edit_with_agent)
                    .key("mod-edit")
                    .icon(icons::pencil())
                    .on_select(move |app: &mut Atrium, tx| app.act(tx, |desk| desk.edit_mod(&edit))),
            );
    }
    menu
}

/// The menu of a mod, under its "⋯". A screen with rows of its own to add takes [`mod_items`].
pub fn mod_menu(app: &Atrium, id: &str, _: &mut Cx<Atrium>) -> El {
    let name = find(app, id).map(|shown| (t().mods.menu)(&shown.name)).unwrap_or_default();
    let key = format!("mod-{id}-more");
    let button = icon_button(format!("{key}-trigger"), name, icons::more()).build(&app.look.theme);
    let id = id.to_owned();
    menu_under(key, button, move |app| mod_items(app, &id))
}

pub(super) fn buttons(app: &Atrium) -> Option<El> {
    let shown = shown(app);
    if shown.is_empty() {
        return None;
    }
    let ui = app.state.desk.ui();
    let buttons = shown.into_iter().map(|each| {
        let open = is_mod_shown(&ui.open_mods, ui.mod_page.as_deref(), &each.id);
        let key = format!("rail-mod-{}-tab", each.id);
        let mut tab = Tab::new(key.clone(), js::trim(&each.name), icons::mod_icon(each.icon.as_str()), open);
        tab.news = each.unread && !open;
        let (id, of) = (each.id.clone(), each.id.clone());
        let button = tab.build(&app.look.theme, move |app, tx| {
            let width = app.rail.width.get();
            app.act(tx, |desk| desk.toggle_mod(&id, width));
        });
        context_menu(key, movable(app, List::Mods, &each.id, button), move |app| mod_items(app, &of))
    });
    Some(nav(t().mods.rail, buttons, &app.look.theme))
}
