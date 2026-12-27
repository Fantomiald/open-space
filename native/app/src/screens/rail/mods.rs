//! The mods pinned in the rail, and the menu of a mod.

use rune::{Color, El, LiveRegion, Tx, el};
use snowkite_core::protocol::{ClientMessage, Mod, Preferences};
use snowkite_core::rules::js;
use snowkite_core::state::layout::out::OutTarget;
use snowkite_core::state::workspace::mods::{ModOpening, is_mod_shown, mod_opening, opening_key};
use snowkite_core::words::t;

use super::keep;
use super::order::{List, movable, put, tell};
use super::pages::{Tab, nav};
use crate::icons::tools::mod_mark;
use crate::screens::menus::{Beside, Item, MenuItems, context_menu_beside};
use crate::screens::shared::marks::{can, can_set};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// `MAX_RAIL_MODS` of shared/mods.ts.
pub(super) const MOST: usize = 6;

fn find<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Mod> {
    app.state.mods().iter().find(|each| each.id == id)
}

/// The mods of the rail that are still there, in its order.
pub(super) fn shown(app: &Snowkite) -> Vec<&Mod> {
    let pins = app.state.store.preferences().and_then(|preferences| preferences.rail_mods.as_deref()).unwrap_or_default();
    pins.iter().filter_map(|id| find(app, id)).collect()
}

/// As they are in the rail now, a new order still being asked included.
fn in_order(app: &Snowkite) -> Vec<&Mod> {
    List::Mods.shown(app).iter().filter_map(|id| find(app, id)).collect()
}

/// A mod's logo, else its picture, in the place of an icon.
pub fn mark(each: &Mod, size: f32, ink: Color) -> El {
    mod_mark(each.catalog.as_ref().map(|origin| origin.id.as_str()), each.icon.as_str(), each.logo.as_deref(), size, ink)
}

/// Asks for these mods in the rail, in this order.
pub(super) fn pin(app: &mut Snowkite, mods: Vec<String>, tx: &mut Tx) {
    keep(app, Preferences { rail_mods: Some(mods), ..Preferences::default() }, tx);
}

pub(super) fn known(app: &Snowkite) -> Vec<String> {
    List::Mods.shown(app)
}

/// Pins a mod in the rail or takes it off: for every menu a mod has. None where the rail may not be changed.
pub fn pin_item(app: &Snowkite, id: &str) -> Option<Item> {
    if !can_set(&app.state.store, "railMods") {
        return None;
    }
    let words = &t().mods;
    let known = known(app);
    let pinned = known.iter().any(|each| each == id);
    let full = !pinned && known.len() >= MOST;
    let (name, key, icon) = if pinned { (words.unpin, "mod-unpin", icons::unpin()) } else { (words.pin, "mod-pin", icons::pin()) };
    let id = id.to_owned();
    let item = Item::new(name).key(key).icon(icon).disabled(full).on_select(move |app: &mut Snowkite, tx| {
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
pub fn mod_items(app: &Snowkite, id: &str) -> MenuItems {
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
        menu = menu.item(Item::new(name).key(format!("mod-open-{}", how.as_str())).icon(icon).on_select(move |app: &mut Snowkite, tx| {
            let width = app.rail.width.get();
            app.act(tx, |desk| desk.open_mod_as(&id, how, width));
        }));
    }
    let target = OutTarget::Mod { mod_id: id.to_owned() };
    menu =
        menu.item(Item::new(t().common.out.pop_out).key("mod-pop-out").icon(icons::pop_out()).on_select(move |app: &mut Snowkite, tx| app.act(tx, |desk| desk.pop_out(&target))));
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
                    .on_select(move |app: &mut Snowkite, tx| app.act(tx, |desk| desk.open_mod_settings(Some(&settings)))),
            )
            .item(
                Item::new(words.settings_view.edit_with_agent)
                    .key("mod-edit")
                    .icon(icons::pencil())
                    .on_select(move |app: &mut Snowkite, tx| app.act(tx, |desk| desk.edit_mod(&edit))),
            );
    }
    if let (true, Some(origin), Some(service)) = (can(&app.state.store, "installMod", None), &shown.catalog, &shown.connection) {
        let entry = origin.id.clone();
        let service = words.connect.services.get(service.as_str()).unwrap_or(service.as_str());
        menu = menu.item(Item::new(words.catalog.another).key("mod-another").icon(icons::plus()).apart(true).help((words.catalog.another_title)(service)).on_select(
            move |app: &mut Snowkite, tx| {
                app.act(tx, |desk| desk.send(&ClientMessage::InstallMod { entry: entry.clone(), another: true }));
            },
        ));
    }
    menu
}

/// The menu of a mod in the rail: its place there too, for the keyboard and what cannot drag.
fn pinned_items(app: &Snowkite, id: &str) -> MenuItems {
    let mut menu = mod_items(app, id);
    let shown = List::Mods.shown(app);
    let Some(at) = shown.iter().position(|each| each == id).filter(|_| shown.len() > 1 && List::Mods.may_change(app)) else { return menu };
    let words = &t().mods;
    let ways = [(words.rail_up, "mod-up", icons::chevron_up(), at.checked_sub(1)), (words.rail_down, "mod-down", icons::chevron_down(), Some(at + 1))];
    for (name, key, icon, to) in ways {
        let onto = to.and_then(|to| shown.get(to)).cloned();
        let id = id.to_owned();
        menu = menu.item(Item::new(name).key(key).icon(icon).apart(key == "mod-up").disabled(onto.is_none()).on_select(move |app: &mut Snowkite, tx| {
            if onto.as_ref().is_some_and(|onto| put(app, List::Mods, &id, onto, tx)) {
                tell(app, List::Mods, &id);
            }
        }));
    }
    menu
}

pub(super) fn buttons(app: &Snowkite) -> Option<El> {
    let shown = in_order(app);
    if shown.is_empty() {
        return None;
    }
    let ui = app.state.desk.ui();
    let theme = &app.look.theme;
    let buttons = shown.into_iter().map(|each| {
        let open = is_mod_shown(&ui.open_mods, ui.mod_page.as_deref(), &each.id);
        let key = format!("rail-mod-{}-tab", each.id);
        let ink = if open { theme.colors.text } else { theme.colors.text_muted };
        let mut tab = Tab::new(key.clone(), js::trim(&each.name), mark(each, sizes::ICON_MD, ink), open);
        tab.news = each.unread && !open;
        let (id, of) = (each.id.clone(), each.id.clone());
        let button = tab.build(theme, move |app, tx| {
            let width = app.rail.width.get();
            app.act(tx, |desk| desk.toggle_mod(&id, width));
        });
        context_menu_beside(key, movable(app, List::Mods, &each.id, button), Beside::Always, move |app| pinned_items(app, &of))
    });
    let placed = el().key("rail-placed").size(0.0, 0.0).role("status").label(app.rail.placed.clone()).live_region(LiveRegion::Polite);
    Some(nav(t().mods.rail, buttons, theme).child(placed.absolute(0.0, 0.0)))
}
