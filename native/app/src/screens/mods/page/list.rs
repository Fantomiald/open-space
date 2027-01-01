//! The mods of the page (`src/command/ModsTab.tsx`): yours, and those Snowkite ships, ready to install.

use rune::{Cursor, Cx, El, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{CatalogMod, ClientMessage, Mod, ModSort, Preferences};
use snowkite_core::rules::js;
use snowkite_core::rules::mods::{installed_from, is_new_mod, sorted_mods};
use snowkite_core::state::list::labels::is_running;
use snowkite_core::state::tools::matches_tool;
use snowkite_core::state::workspace::mods::is_mod_shown;
use snowkite_core::words::{language, t};

use super::{Making, looks_elsewhere, making, picture};
use crate::icons::tools::{Tile, mod_logo, mod_mark, origin_of};
use crate::kit::frames::{self, TILES, tile, tiles};
use crate::kit::sheet::{self, Around};
use crate::kit::{Field, Opt, Tone, dot, icon_button, select};
use crate::screens::menus::context_menu;
use crate::screens::mods::connect::account_name;
use crate::screens::rail::mod_items;
use crate::screens::shared::marks::{can, can_set};
use crate::screens::shared::place::Room;
use crate::screens::shared::sure::{self, Ask};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const SORTS: [ModSort; 3] = [ModSort::Recent, ModSort::Oldest, ModSort::Name];

/// On each side of what a card shows, and how tall that is.
const INSET: f32 = 7.0;
const SHOWN: f32 = 168.0;

/// How large what a card shows is, in the column of the page.
pub fn shown_size(room: Room) -> (f32, f32) {
    let columns = room.cards() as f32;
    let width = (room.column() - TILES * (columns - 1.0)) / columns - 2.0 * (INSET + 1.0);
    (width, SHOWN)
}

/// A card that shows what it gives, its name under it.
pub fn show(on: bool, opens: El, picture: El, caption: impl IntoIterator<Item = El>, theme: &Theme) -> El {
    let c = &theme.colors;
    let picture = el().radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD).fill(c.work).child(picture).inert();
    let caption = row().w_full().min_h(36.0).px(8.0).pt(11.0).pb(7.0).gap(12.0).items_center().children(caption);
    let card = frames::block(theme).role("listitem").child(opens).child(col().w_full().padding(INSET).child(picture).child(caption));
    if on { card.border(1.0, c.tint_4) } else { card.hover_border(c.tint_4) }
}

/// The field over what a page holds: as high as what is beside it, on the ground of a block.
pub fn looked_for(field: Field, theme: &Theme) -> El {
    field.build(theme).min_h(32.0).fill(theme.block)
}

/// What a card says: its name, and a line under it.
pub fn said(name: El, line: Option<El>) -> El {
    col().grow(1.0).min_w(0.0).gap(2.0).child(name).children(line)
}

pub fn title(name: &str, theme: &Theme) -> El {
    text(name.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(theme.colors.text).truncate().shrink().min_w(0.0)
}

/// The name of a mod to install, after the logo of its brand, or the picture it wears.
pub fn named(entry: &CatalogMod, title: El, theme: &Theme) -> El {
    let mark = mod_mark(Some(&entry.id), entry.icon.as_str(), None, sizes::ICON_MD, theme.colors.text_secondary);
    row().w_full().gap(7.0).items_center().child(mark).child(title)
}

pub fn line(said: &str, theme: &Theme) -> El {
    text(said.to_owned()).font(sizes::SMALL).color(theme.colors.text_muted).truncate().w_full().help_when_truncated(said.to_owned())
}

fn wanted(app: &Snowkite, name: &str, description: &str) -> bool {
    matches_tool(&app.mods_page.query.text, &[name, description])
}

pub(super) fn is_wanted(app: &Snowkite, of: &Mod) -> bool {
    wanted(app, of.making.as_ref().map_or(&of.name, |making| &making.request), &of.description)
}

/// What looks for a mod and sorts them, then yours.
pub(super) fn yours(app: &Snowkite, being: &[Making], room: Room, now: f64, layer: &mut Vec<El>, cx: &mut Cx<Snowkite>) -> Option<El> {
    let (mods, words) = (app.state.mods(), &t().addons.mods);
    if mods.is_empty() {
        return None;
    }
    let sort = app.state.store.preferences().and_then(|preferences| preferences.mod_sort.clone()).unwrap_or(ModSort::Recent);
    let end = (can_set(&app.state.store, "modSort") && mods.len() > 1).then(|| {
        let options = SORTS.iter().map(|each| Opt::new(each.as_str(), words.sorts.get(each.as_str()).unwrap_or_default())).collect();
        let pick = select("mods-sort", words.sort, options, Some(sort.as_str()), app.mods_page.sorting).list_width(160.0).from_right();
        let pick = pick.on_open(|app: &mut Snowkite, open, _| app.mods_page.sorting = open).on_choose(|app: &mut Snowkite, chosen, tx| {
            let preferences = Box::new(Preferences { mod_sort: Some(ModSort::from(chosen)), ..Preferences::default() });
            app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences }));
        });
        row().w(144.0).shrink_by(0.0).child(pick.build(&app.look.theme, layer))
    });
    let search = Field::new("mods-search", words.search, &app.mods_page.query).search().placeholder(words.search).on_edit(|app: &mut Snowkite| &mut app.mods_page.query);
    let bar = row().w_full().gap(12.0).items_center().justify_between().child(row().w(320.0).shrink().min_w(0.0).child(looked_for(search, &app.look.theme))).children(end);
    let usual = snowkite_core::state::workspace::making::usual_time(mods);
    let made: Vec<El> = being.iter().filter(|(of, _)| is_wanted(app, of)).map(|(of, made)| making::card(app, of, *made, usual, now, room.narrow(), cx)).collect();
    let rest = sorted_mods(mods, &sort, now).into_iter().filter(|of| is_wanted(app, of) && !being.iter().any(|(each, _)| each.id == of.id));
    let rest: Vec<El> = rest.map(|of| own(app, of, now, cx)).collect();
    let none = made.is_empty() && rest.is_empty();
    let cards = (!none).then(|| col().key("mods-yours").w_full().role("list").label(words.mine).gap(TILES).children(made).child(tiles(rest, room.tiles())));
    Some(col().w_full().pt(22.0).gap(10.0).child(bar).children(cards))
}

/// The entries of the catalogue not installed yet, those looked for: a linked device sees them too, the computer
/// installs them.
pub(super) fn offers(app: &Snowkite) -> Vec<&CatalogMod> {
    let said = |words: &std::collections::BTreeMap<String, String>| words.get(language()).cloned().unwrap_or_default();
    let left = app.state.workspace.making.catalog().iter().filter(|entry| installed_from(app.state.mods(), entry).is_none());
    left.filter(|entry| wanted(app, &said(&entry.name), &said(&entry.description))).collect()
}

pub(super) fn ready(app: &Snowkite, room: Room) -> Option<El> {
    let left: Vec<El> = offers(app).into_iter().map(|entry| offered(app, entry, room)).collect();
    let title = t().addons.mods.ready;
    (!left.is_empty()).then(|| {
        let list = tiles(left, room.cards()).key("mods-ready").w_full().role("list").label(title);
        sheet::group_with("mods-ready", Some(title), Around::default(), list, &app.look.theme).pt(4.0)
    })
}

fn offered(app: &Snowkite, entry: &CatalogMod, room: Room) -> El {
    let theme = &app.look.theme;
    let of_words = |words: &std::collections::BTreeMap<String, String>| words.get(language()).cloned().unwrap_or_default();
    let (name, description) = (of_words(&entry.name), of_words(&entry.description));
    let key = format!("mod-offered-{}", entry.id);
    let id = entry.id.clone();
    let install = icon_button(format!("{key}-install"), (t().mods.catalog.install_title)(&name), icons::plus()).tone(Tone::Secondary);
    let install =
        install.busy(app.state.desk.ui().mods_installing.contains(&entry.id)).on_press(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.install_mod(&id, false)));
    let words = said(named(entry, title(&name, theme), theme), Some(line(&description, theme)));
    let install = can(&app.state.store, "installMod", None).then(|| install.build(theme));
    show(false, el(), picture::of_catalog(app, entry, shown_size(room)), [words].into_iter().chain(install), theme).key(key)
}

fn own(app: &Snowkite, of: &Mod, now: f64, cx: &Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let (words, page) = (&t().mods, &t().addons.mods);
    let (store, ui, id) = (&app.state.store, app.state.desk.ui(), of.id.as_str());
    let key = format!("mod-own-{id}");
    let lit = ui.mod_settings.as_deref() == Some(id);
    let shown = is_mod_shown(&ui.open_mods, ui.mod_page.as_deref(), id);
    let at_work = of.draft && app.state.sessions().iter().any(|session| session.machine.is_none() && session.cwd == of.folder && is_running(session));
    let entry = of.catalog.as_ref().and_then(|origin| app.state.workspace.making.catalog().iter().find(|entry| entry.id == origin.id));

    let (opened, width) = (id.to_owned(), f64::from(cx.window_width()));
    let cover = el().key(key.clone()).absolute(0.0, 0.0).w_full().h_full().radius(sizes::RADIUS_LG).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
    let cover = headless::Button::new(cover).label(format!("{} {}", page.open, of.name)).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.open_mod_as_usual(&opened, width));
    });

    let request = of.making.as_ref().map_or(&of.name, |making| &making.request);
    let mut name = row().w_full().min_h(18.0).gap(8.0).items_center();
    name = name.child(text(request.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).truncate().shrink().min_w(0.0).a11y_hidden());
    if of.catalog.is_some() {
        let official = words.catalog.official_title;
        name = name.child(row().shrink_by(0.0).role("img").label(official).help(official).child(icons::sized(icons::official(), sizes::ICON_SM).color(c.text_muted)));
    }
    let fresh = !of.draft && !of.opened && is_new_mod(of, now);
    if (fresh || of.unread) && !shown {
        let news = if fresh { page.fresh } else { words.unread };
        name = name.child(dot(c.permission).role("img").label(news).help(news));
    }
    let twin = of.catalog.as_ref().is_some_and(|origin| app.state.mods().iter().any(|each| each.id != of.id && each.catalog.as_ref().is_some_and(|one| one.id == origin.id)));
    let line = match of.draft {
        true if at_work => page.building.to_owned(),
        true => page.unfinished.to_owned(),
        false => {
            let account = account_name(app, of).filter(|account| twin && !of.name.contains(account.as_str()));
            account.into_iter().chain(Some(of.description.clone()).filter(|said| !js::trim(said).is_empty())).collect::<Vec<_>>().join(" · ")
        }
    };
    let line = (!line.is_empty()).then(|| text(line.clone()).font(sizes::SMALL).color(c.text_muted).truncate().w_full().help_when_truncated(line));

    let logo = mod_logo(origin_of(of), of.icon.as_str(), of.logo.as_deref(), Tile::Normal, theme);
    let mut body = vec![logo, col().grow(1.0).min_w(0.0).gap(2.0).child(name).children(line)];
    let page = &app.mods_page;
    if lit || page.pointed.as_deref() == Some(id) || page.focused.as_deref() == Some(id) {
        let on = |act: fn(&mut Snowkite, &str, &mut Tx)| {
            let id = id.to_owned();
            move |app: &mut Snowkite, tx: &mut Tx| act(app, &id, tx)
        };
        let mut actions = row().shrink_by(0.0).my(-4.0).items_center();
        if can(store, "updateMod", None) && entry.zip(of.catalog.as_ref()).is_some_and(|(entry, origin)| entry.version > origin.version) {
            let update = icon_button(format!("{key}-update"), format!("{} {}", words.catalog.update, of.name), icons::download()).help(words.catalog.update_title);
            let act = on(|app, id, tx| {
                app.act(tx, |desk| desk.send(&ClientMessage::UpdateMod { id: id.to_owned() }));
            });
            actions = actions.child(update.on_press(act).build(theme));
        }
        if can(store, "configureMod", None) {
            let set = icon_button(format!("{key}-settings"), (words.settings_title)(&of.name), icons::settings()).help(words.settings);
            actions = actions.child(set.on_press(on(|app, id, tx| app.act(tx, |desk| desk.open_mod_settings(Some(id))))).build(theme));
        }
        if can(store, "deleteMod", None) {
            let asks = &words.dashboards;
            let ask = Ask::new((asks.remove_mod_question)(&of.name), asks.remove_mod).said(asks.remove_mod_text);
            let act = on(|app, id, tx| app.act(tx, |desk| desk.delete_mod(id)));
            actions = actions.child(sure::bin(format!("{key}-remove"), &(words.remove_title)(&of.name), ask, act, theme));
        }
        body.push(actions);
    }
    if at_work {
        body.push(icons::sized(icons::starting(), sizes::ICON_SM).color(c.text_muted));
    }

    let held = id.to_owned();
    let card = tile(lit, cover.build(), body, theme).on_focus_within_change(move |app: &mut Snowkite, within, _: &mut Tx| {
        let focused = &mut app.mods_page.focused;
        if within {
            *focused = Some(held.clone());
        } else if focused.as_ref() == Some(&held) {
            *focused = None;
        }
    });
    let listed = id.to_owned();
    context_menu(format!("{key}-card"), looks_elsewhere(card, id), move |app| mod_items(app, &listed))
}
