//! The mods of the page (`src/command/ModsTab.tsx`): yours, and those Atrium ships, ready to install.

use atrium_core::protocol::{CatalogMod, ClientMessage, Mod, ModSort, Preferences};
use atrium_core::rules::js;
use atrium_core::rules::mods::{installed_from, is_new_mod, sorted_mods, tool_of_mod};
use atrium_core::state::list::labels::is_running;
use atrium_core::state::workspace::mods::is_mod_shown;
use atrium_core::words::{language, t};
use rune::{Cursor, Cx, El, SurfaceFit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;

use super::{Making, ask, asked, looks_elsewhere, making};
use crate::icons::tools::mod_logo;
use crate::kit::{Button, Opt, Tone, digits, frames, icon_button, select};
use crate::screens::menus::context_menu;
use crate::screens::rail::mod_items;
use crate::screens::shared::marks::{can, can_set};
use crate::screens::shared::media::picture;
use crate::screens::tools::Room;
use crate::theme::sizes;
use crate::{Atrium, icons};

const GAP: f32 = 12.0;
const SORTS: [ModSort; 3] = [ModSort::Recent, ModSort::Oldest, ModSort::Name];

/// How many cards are side by side.
fn columns(room: Room) -> usize {
    match room.width {
        width if width <= 432.0 => 1,
        width if width <= 960.0 => 2,
        _ => 3,
    }
}

fn group(app: &Atrium, key: &str, title: &str, count: Option<usize>, end: Option<El>, cards: El) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let count = count.map(|count| digits(text(count.to_string()).font(sizes::SMALL)).color(c.text_muted));
    let head = row().w_full().h(28.0).pb(8.0).gap(8.0).items_center().child(text(title.to_owned()).font(sizes::STRONG).color(c.text).role("heading")).children(count);
    let head = head.child(el().grow(1.0)).children(end);
    let list = cards.w_full().mt(GAP).gap(GAP).role("list").label(title.to_owned());
    col().key(key.to_owned()).w_full().mt(32.0).role("region").label(title.to_owned()).child(head).child(frames::line(theme)).child(list)
}

/// The cards, as many side by side as there is room for.
fn lines(cards: Vec<El>, columns: usize) -> Vec<El> {
    let mut lines = vec![];
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        let mut line: Vec<El> = cards.by_ref().take(columns).map(|card| card.grow(1.0).flex_basis(0.0).min_w(0.0)).collect();
        // the last line keeps the width of the others
        line.resize_with(columns, || el().grow(1.0).flex_basis(0.0));
        lines.push(row().w_full().gap(GAP).items_stretch().children(line));
    }
    lines
}

pub(super) fn yours(app: &Atrium, being: &[Making], room: Room, now: f64, layer: &mut Vec<El>, cx: &mut Cx<Atrium>) -> Option<El> {
    let (mods, words) = (app.state.mods(), &t().addons.mods);
    if mods.is_empty() {
        return None;
    }
    let sort = app.state.store.preferences().and_then(|preferences| preferences.mod_sort.clone()).unwrap_or(ModSort::Recent);
    let end = (can_set(&app.state.store, "modSort") && mods.len() > 1).then(|| {
        let options = SORTS.iter().map(|each| Opt::new(each.as_str(), words.sorts.get(each.as_str()).unwrap_or_default())).collect();
        let pick = select("mods-sort", words.sort, options, Some(sort.as_str()), app.mods_page.sorting).list_width(160.0);
        let pick = pick.on_open(|app: &mut Atrium, open, _| app.mods_page.sorting = open).on_choose(|app: &mut Atrium, chosen, tx| {
            let preferences = Box::new(Preferences { mod_sort: Some(ModSort::from(chosen)), ..Preferences::default() });
            app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences }));
        });
        row().w(112.0).mt(-4.0).child(pick.build(&app.look.theme, layer))
    });
    let usual = atrium_core::state::workspace::making::usual_time(mods);
    let made: Vec<El> = being.iter().map(|(of, made)| making::card(app, of, *made, usual, now, room.narrow(), cx)).collect();
    let rest = sorted_mods(mods, &sort, now).into_iter().filter(|of| !being.iter().any(|(each, _)| each.id == of.id));
    let rest = rest.map(|of| own(app, of, now, cx)).collect();
    Some(group(app, "mods-yours", words.mine, Some(mods.len()), end, col().children(made).children(lines(rest, columns(room)))))
}

pub(super) fn ready(app: &Atrium, room: Room) -> Option<El> {
    if !can(&app.state.store, "installMod", None) {
        return None;
    }
    let left: Vec<El> = app.state.workspace.making.catalog().iter().filter(|entry| installed_from(app.state.mods(), entry).is_none()).map(|entry| offered(app, entry)).collect();
    (!left.is_empty()).then(|| group(app, "mods-ready", t().addons.mods.ready, None, None, col().children(lines(left, columns(room)))))
}

/// The ground of a card.
fn card(app: &Atrium) -> El {
    let c = &app.look.theme.colors;
    el().padding(1.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.node).border(1.0, c.tint_2).role("listitem")
}

fn offered(app: &Atrium, entry: &CatalogMod) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let language = language();
    let said = |words: &std::collections::BTreeMap<String, String>| words.get(language).cloned().unwrap_or_default();
    let (name, description) = (said(&entry.name), said(&entry.description));
    let key = format!("mod-offered-{}", entry.id);
    let shot = picture(app, &format!("/mod-catalog/{}/preview.{language}.webp", entry.id), &name, SurfaceFit::Fill);
    let shot = el().w_full().aspect_ratio(1.6).fill(c.tint_1).children(shot).inert().a11y_hidden();

    let title = text(name.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).truncate().w_full();
    let line = text(description.clone()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(c.text_muted).max_lines(2).w_full().help_when_truncated(description);
    let id = entry.id.clone();
    let install = icon_button(format!("{key}-install"), (t().mods.catalog.install_title)(&name), icons::plus()).tone(Tone::Secondary);
    let install =
        install.busy(app.state.desk.ui().mods_installing.contains(&entry.id)).on_press(move |app: &mut Atrium, tx: &mut Tx| app.act(tx, |desk| desk.install_mod(&id, false)));
    let caption = row().w_full().padding(12.0).gap(12.0).items_start().child(mod_logo(Some(&entry.id), entry.icon.as_str(), None, theme));
    let caption = caption.child(col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(line)).child(row().my(6.0).child(install.build(theme)));
    card(app).key(key).child(col().w_full().child(shot).child(frames::line(theme)).child(caption))
}

/// The account of the Tools page a mod works with, when it has a name or is one of several.
fn account(app: &Atrium, of: &Mod) -> Option<String> {
    let tool = of.connection.as_ref().and_then(tool_of_mod)?;
    let connections = &app.state.tools.state()?.connected.iter().find(|each| each.name == tool)?.connections;
    let at = connections.iter().position(|each| Some(&each.id) == of.uses.as_ref())?;
    let unnamed = || (connections.len() > 1).then(|| (t().addons.panel.unnamed)((at + 1) as f64));
    Some(connections[at].label.clone()).filter(|label| !label.is_empty()).or_else(unnamed)
}

fn own(app: &Atrium, of: &Mod, now: f64, cx: &Cx<Atrium>) -> El {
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
    let cover = headless::Button::new(cover).label(format!("{} {}", page.open, of.name)).on_press(move |app: &mut Atrium, tx: &mut Tx| {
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
        name = name.child(el().size(6.0, 6.0).radius(3.0).shrink_by(0.0).fill(c.permission).role("img").label(news).help(news));
    }
    let twin = of.catalog.as_ref().is_some_and(|origin| app.state.mods().iter().any(|each| each.id != of.id && each.catalog.as_ref().is_some_and(|one| one.id == origin.id)));
    let line = match of.draft {
        true if at_work => page.building.to_owned(),
        true => page.unfinished.to_owned(),
        false => {
            let account = account(app, of).filter(|account| twin && !of.name.contains(account.as_str()));
            account.into_iter().chain(Some(of.description.clone()).filter(|said| !js::trim(said).is_empty())).collect::<Vec<_>>().join(" · ")
        }
    };
    let line = text(line.clone()).font(sizes::SMALL).color(c.text_muted).truncate().w_full().help_when_truncated(line);

    let mut body = row().w_full().padding(12.0).gap(12.0).items_center();
    body = body.child(mod_logo(of.catalog.as_ref().map(|origin| origin.id.as_str()), of.icon.as_str(), of.logo.as_deref(), theme));
    body = body.child(col().grow(1.0).min_w(0.0).gap(2.0).child(name).child(line));
    let page = &app.mods_page;
    if lit || page.pointed.as_deref() == Some(id) || page.focused.as_deref() == Some(id) {
        let on = |act: fn(&mut Atrium, &str, &mut Tx)| {
            let id = id.to_owned();
            move |app: &mut Atrium, tx: &mut Tx| act(app, &id, tx)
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
            actions = actions.child(if asked(app, id) {
                let sure = Button::new(format!("{key}-sure"), words.confirm_remove).tone(Tone::Danger);
                sure.on_press(on(|app, id, tx| app.act(tx, |desk| desk.delete_mod(id)))).build(theme)
            } else {
                let remove = icon_button(format!("{key}-remove"), (words.remove_title)(&of.name), icons::remove());
                remove.on_press(on(|app, id, tx| ask(app, id, &format!("mod-own-{id}-sure"), tx))).build(theme)
            });
        }
        body = body.child(actions);
    }
    if at_work {
        body = body.child(icons::sized(icons::starting(), sizes::ICON_XS).color(c.text_muted));
    }

    let held = id.to_owned();
    let mut card = card(app).child(cover.build()).child(body).on_focus_within_change(move |app: &mut Atrium, within, _: &mut Tx| {
        let focused = &mut app.mods_page.focused;
        if within {
            *focused = Some(held.clone());
        } else if focused.as_ref() == Some(&held) {
            *focused = None;
        }
    });
    card = if lit { card.border(1.0, c.tint_4) } else { card.hover_border(c.tint_4) };
    let listed = id.to_owned();
    context_menu(format!("{key}-card"), looks_elsewhere(card, id), move |app| mod_items(app, &listed))
}
