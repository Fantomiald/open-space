//! How the dashboards are drawn: the head, the grid and its tiles, the settings of a mod beside them, the questions.

use rune::{Align, Anim, Color, Cursor, Cx, Drag, DragAutoScroll, El, Key, KeyEvent, ScrollPos, ScrollSpec, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format;
use snowkite_core::protocol::Mod;
use snowkite_core::rules::dashboard_grid::TileBox;
use snowkite_core::rules::mods::installed_from;
use snowkite_core::state::desk::AddonsPage;
use snowkite_core::state::list::labels::Words;
use snowkite_core::words::{language, t};

use super::{
    Asked, HEAD, MAX_DASHBOARD_NAME, MAX_DASHBOARDS, Scene, TILE, add, all, choose, create, current, edits, escapes, find, hold, home, known, leave, move_before, named, nudge,
    place_before, remove, rename, scene, scrolled, take_off, windows,
};
use crate::icons::fibre::fibre;
use crate::icons::tools::{mod_mark, origin_of};
use crate::kit::{Button, Dialog, Field, Tone, digits, dot, icon_button, ring};
use crate::kit::{frames, sheet};
use crate::screens::menus::{Item, MenuItems, context_menu, menu_under};
use crate::screens::mods::files;
use crate::screens::rail::pin_item;
use crate::screens::shared::marks::{can, is_limited};
use crate::screens::shared::place;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// A tile carried this close to the top or the bottom scrolls the dashboard, at most this many points a second.
const SCROLL_EDGE: f32 = 64.0;
const SCROLL_SPEED: f32 = 1080.0;
/// The light that runs round what is being made, as in the page (`fibre.css`): where along a turn, and how strong.
const LIGHT: [(f32, f32); 5] = [(0.0, 0.0), (0.72, 0.0), (0.80, 0.15), (0.88, 0.9), (0.92, 0.0)];

fn running(theme: &Theme, radius: f32) -> El {
    fibre(&LIGHT.map(|(at, alpha)| (at, theme.colors.text.alpha(alpha))), 1.0, radius, 3.2)
}

pub(super) fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    if current(app).is_none() {
        return home::page(app, cx);
    }
    let ui = app.state.desk.ui();
    let set = ui.mod_settings.as_deref().and_then(|id| find(app, id)).map(|of| of.id.clone());
    let shown = col().w_full().h_full().min_h(0.0).child(head(app)).child(grid(app, set.is_some(), cx)).children(ask(app));
    let page = frames::page(app, "dashboards").key("dashboards").role("region").label(t().mods.dashboards.label).child(shown);
    let panel = set.map(|id| el().w_full().h_full().on_key_preview(escapes).child(windows::settings(app, &id, cx)));
    place::slide(page, "dashboards", place::PANEL, panel, |app, tx| app.act(tx, |desk| desk.open_mod_settings(None)), &app.look.theme, cx)
}

/// The field that changes the dashboard shown while it is edited: a bar of its own under the tiles, never over one, as
/// the page of a mod is drawn by the system over what the window paints.
fn ask(app: &Snowkite) -> Option<El> {
    let shown = current(app).filter(|_| app.dashboards.arranging && edits(app) && can(&app.state.store, "create", None))?;
    let field = col().w_full().max_w(640.0).child(home::field(app, Some(&shown.id)));
    let bar = row().w_full().px(12.0).py(10.0).justify_center().child(field);
    Some(col().key("dash-ask").w_full().shrink_by(0.0).child(frames::line(&app.look.theme)).child(bar))
}

// ---- the head

fn head(app: &Snowkite) -> El {
    let (theme, words, me) = (&app.look.theme, &t().mods.dashboards, &app.dashboards);
    let Some(shown) = current(app) else { return el() };
    let back = icon_button("dash-back", words.back, icons::back()).on_press(leave).build(theme);
    let mut head = frames::page_head("dash-head", theme).pl(10.0).gap(sizes::SPACE_1).child(back);
    head = if me.naming.is_some() {
        head.child(name_field(app))
    } else if all(app).len() > 1 {
        head.child(tabs(app))
    } else {
        let id = shown.id.clone();
        let name = if shown.name.is_empty() { words.first_name } else { &shown.name };
        let title = frames::page_title(name, theme).key("dash-title").cursor(Cursor::Default);
        head.child(row().min_w(0.0).shrink().child(title.on_double_press(move |app: &mut Snowkite, tx: &mut Tx| rename(app, &id, tx))))
    };
    if me.arranging && me.naming.is_none() {
        let id = shown.id.clone();
        head = head.child(icon_button("dash-name-it", words.rename, icons::pencil()).on_press(move |app: &mut Snowkite, tx: &mut Tx| rename(app, &id, tx)).build(theme));
    }
    head = head.child(el().grow(1.0).min_w(8.0));
    if me.arranging {
        let id = shown.id.clone();
        let away = icon_button("dash-delete", words.remove, icons::remove());
        head = head.child(away.on_press(move |app: &mut Snowkite, _: &mut Tx| app.dashboards.asked = Some(Asked::Remove(id.clone()))).build(theme));
    }
    let (name, icon) = if me.full { (words.leave_full_screen, icons::minimize()) } else { (words.full_screen, icons::maximize()) };
    head = head.child(icon_button("dash-full", name, icon).on_press(|app: &mut Snowkite, _: &mut Tx| app.dashboards.full = !app.dashboards.full).build(theme));
    if edits(app) {
        let (name, tone) = if me.arranging { (words.done, Tone::Primary) } else { (words.edit, Tone::Secondary) };
        let turn = |app: &mut Snowkite, _: &mut Tx| (app.dashboards.arranging, app.dashboards.naming) = (!app.dashboards.arranging, None);
        head = head.child(el().pl(4.0).shrink_by(0.0).child(Button::new("dash-edit", name).tone(tone).on_press(turn).build(theme)));
    }
    head
}

/// What is done with the dashboard of a tab.
fn manage(app: &Snowkite, of: &str) -> MenuItems {
    let words = &t().mods.dashboards;
    let (renamed, removed) = (of.to_owned(), of.to_owned());
    let name = Item::new(words.rename).key("dash-rename").icon(icons::pencil()).on_select(move |app: &mut Snowkite, tx: &mut Tx| rename(app, &renamed, tx));
    let away = Item::new(words.remove).key("dash-remove").icon(icons::remove()).danger(true);
    let away = away.on_select(move |app: &mut Snowkite, _: &mut Tx| app.dashboards.asked = Some(Asked::Remove(removed.clone())));
    let make = (all(app).len() < MAX_DASHBOARDS).then(|| Item::new(words.create).key("dash-make").icon(icons::plus()).on_select(create));
    make.into_iter().fold(MenuItems::new(words.label).item(name), MenuItems::item).item(away)
}

/// One tab a dashboard. Not the kit's: a tab has a dot, a menu and a double click of its own.
fn tabs(app: &Snowkite) -> El {
    let (theme, words) = (&app.look.theme, &t().mods.dashboards);
    let c = &theme.colors;
    let unread = snowkite_core::rules::dashboards::unread_mods(app.state.mods().iter().map(|of| (of.id.as_str(), of.unread)));
    let shown = current(app).map(|shown| shown.id.as_str());
    let items = all(app).iter().map(|each| {
        let on = shown == Some(each.id.as_str());
        let name = if each.name.is_empty() { words.first_name } else { each.name.as_str() };
        let news = snowkite_core::rules::dashboards::has_news(each, &unread);
        let mut body = row().h(sizes::HEIGHT_SMALL).px(sizes::SPACE_2).gap(sizes::SPACE_2).items_center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer).hover_group();
        if on {
            body = body.fill(c.tint_2);
        }
        body = body.child(text(name.to_owned()).font(sizes::LABEL).color(if on { c.text } else { c.text_muted }).group_color(c.text).nowrap().a11y_hidden());
        if news {
            body = body.child(dot(c.permission));
        }
        if news && !on {
            body = body.help((words.tab_news)(name));
        }
        body = body.focus_ring(2.0, -2.0, c.focus);
        let key = format!("dash-tab-{}", each.id);
        let body = if edits(app) {
            let (id, of) = (each.id.clone(), each.id.clone());
            context_menu(key, body.on_double_press(move |app: &mut Snowkite, tx: &mut Tx| rename(app, &id, tx)), move |app| manage(app, &of))
        } else {
            body.key(key)
        };
        headless::SegmentedItem::new(each.id.clone(), name).visual(body)
    });
    let control = headless::Segmented::new("dash-tabs").label(words.label).selected_opt(all(app).iter().position(|each| shown == Some(each.id.as_str()))).wrap(true).as_tabs();
    let control = items.fold(control, headless::Segmented::item).on_select_tx(|app: &mut Snowkite, _: usize, id: &str, tx: &mut Tx| choose(app, id, tx));
    let ground = row().key("dash-tabs").w_fit().padding(2.0).gap(1.0).radius(sizes::RADIUS_MD).fill(c.shade_2);
    el().shrink().min_w(0.0).scroll_x().child(control.container(ground).build())
}

fn name_field(app: &Snowkite) -> El {
    let field = Field::new("dash-name", t().mods.dashboards.name_label, &app.dashboards.name).on_edit(|app: &mut Snowkite| &mut app.dashboards.name);
    let field = field.on_change(|app: &mut Snowkite, _: &mut Tx| windows::cut(&mut app.dashboards.name, MAX_DASHBOARD_NAME)).on_submit(named).on_blur(named);
    let field = field.on_key(|app: &mut Snowkite, event: &KeyEvent, _: &mut Tx| {
        let given_up = event.key == Key::Escape;
        if given_up {
            app.dashboards.naming = None;
        }
        given_up
    });
    col().w(256.0).shrink().child(field.build(&app.look.theme))
}

/// The button that puts a mod on the dashboard: those not on it yet, then those to install.
fn add_mod(app: &Snowkite, key: &str) -> El {
    let name = t().mods.dashboards.add;
    let trigger = format!("{key}-trigger");
    let button = Button::new(trigger, name).icon(icons::plus());
    menu_under(key, button.build(&app.look.theme), move |app| {
        let words = &t().mods.dashboards;
        let placed = known(app);
        let mut menu = MenuItems::new(words.add);
        let mut left = app.state.mods().iter().filter(|of| !placed.iter().any(|tile| tile.r#mod == of.id)).peekable();
        if left.peek().is_none() && !app.state.mods().is_empty() {
            menu = menu.item(Item::new(words.all_placed).key("dash-add-none").icon(icons::check()));
        }
        for of in left {
            let id = of.id.clone();
            let mut item = Item::new(of.name.clone()).key(format!("dash-add-{id}")).icon(worn(of, sizes::ICON_SM, app.look.theme.colors.text_secondary));
            if !of.description.is_empty() {
                item = item.help(of.description.clone());
            }
            menu = menu.item(item.on_select(move |app: &mut Snowkite, tx: &mut Tx| {
                add(app, &id, tx);
            }));
        }
        // those Snowkite ships and that are not there yet: installed, then put here
        let catalog = app.state.workspace.making.catalog().iter().filter(|entry| can(&app.state.store, "installMod", None) && installed_from(app.state.mods(), entry).is_none());
        for (at, entry) in catalog.enumerate() {
            let said = |words: &std::collections::BTreeMap<String, String>| words.get(language()).cloned().unwrap_or_default();
            let id = entry.id.clone();
            let install = Item::new((t().mods.catalog.install_named)(&said(&entry.name))).key(format!("dash-install-{id}")).icon(icons::download()).apart(at == 0);
            let description = said(&entry.description);
            let install = if description.is_empty() { install } else { install.help(description) };
            menu = menu.item(install.on_select(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.install_mod(&id, true))));
        }
        let list = Item::new(words.all_mods).key("dash-mods").icon(icons::mods()).apart(true);
        menu = menu.item(list.on_select(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_addons(Some(AddonsPage::Mods)))));
        menu
    })
}

// ---- the grid

/// `covered`: the panel is over it, which a page that is a window of its own would hide.
fn grid(app: &Snowkite, covered: bool, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let scene = scene(app);
    let mut grid = el().key("dash-grid").w_full().on_layout_tx(|app: &mut Snowkite, [_, _, width, _], tx| {
        app.dashboards.width = width.into();
        tx.instant();
    });
    if scene.tiles.is_empty() {
        return empty(app, cx);
    }
    if app.dashboards.width > 0.0 {
        grid = grid.h(scene.height as f32);
        if let Some((_, at)) = &scene.carried {
            let spot = placed(at).key("dash-spot").a11y_hidden().radius(sizes::RADIUS_LG).fill(theme.colors.accent_soft);
            grid = grid.child(spot.border(1.0, theme.colors.accent).border_dash(3.0, 3.0).frame_motion(sizes::ease(0.12)).inert());
        }
        let tiles: Vec<El> = scene.tiles.iter().filter_map(|(id, at)| Some(tile(app, &scene, find(app, id)?, at, covered && !on_mac(), cx))).collect();
        grid = grid.children(tiles);
    }
    let add = (app.dashboards.arranging && edits(app)).then(|| {
        let place = row().w_full().h(80.0).mt(12.0).center().radius(sizes::RADIUS_LG).border(1.0, theme.colors.tint_4).border_dash(4.0, 4.0);
        place.child(add_mod(app, "dash-add"))
    });
    let edges = DragAutoScroll::new(SCROLL_EDGE, SCROLL_SPEED).on_pointer_drag(app.dashboards.held.as_ref().is_some_and(|held| held.started));
    let key = format!("dash-scroll-{}", current(app).map_or("none", |shown| shown.id.as_str()));
    // each dashboard starts at its top
    let area = col().key(key).w_full().h_full().py(12.0).scroll(ScrollSpec::default()).scroll_drag_auto_scroll(edges);
    let area = area.on_scroll_offset_state(|app: &mut Snowkite, at: ScrollPos, tx: &mut Tx| scrolled(app, at, tx)).child(grid).children(add);
    el().key("dash-scroll").w_full().grow(1.0).min_h(0.0).px(12.0).child(area)
}

/// What a mod wears, in the place of an icon.
fn worn(of: &Mod, size: f32, ink: Color) -> El {
    mod_mark(origin_of(of), of.icon.as_str(), of.logo.as_deref(), size, ink)
}

fn placed(at: &TileBox) -> El {
    el().absolute(at.left as f32, at.top as f32).size(at.width as f32, at.height as f32)
}

/// Nothing on it yet: what it may take, ready to be put there.
fn empty(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().mods.dashboards);
    let c = &theme.colors;
    let may = edits(app);
    let said = if is_limited(&app.state.store) { words.placed_from_computer } else { words.empty_text };
    let head = col().w_full().gap(2.0).child(text(words.empty).font(sheet::GROUP).color(c.text).role("heading")).child(text(said).font(sizes::BODY).color(c.text_muted).wrap());
    let room = place::room("dashboards", cx);
    let inside = col().w_full().max_w(place::COLUMN).pt(28.0).pb(40.0).child(head).children(if may { home::first(app, room) } else { vec![] });
    col().key("dash-none").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(col().w_full().px(24.0).items_center().child(inside))
}

/// What the menu of a tile offers.
fn items(app: &Snowkite, id: &str) -> MenuItems {
    let Some(of) = find(app, id) else { return MenuItems::new("") };
    let (words, store) = (&t().mods, &app.state.store);
    let open = app.state.desk.ui().open_mods.iter().any(|each| each == id);
    let on = |act: fn(&mut Snowkite, &str, &mut Tx)| {
        let id = id.to_owned();
        move |app: &mut Snowkite, tx: &mut Tx| act(app, &id, tx)
    };
    let mut menu = MenuItems::new((words.dashboards.mod_actions)(&of.name));
    if can(store, "configureMod", None) {
        let set = on(|app, id, tx| app.act(tx, |desk| desk.open_mod_settings(Some(id))));
        menu = menu.item(Item::new(words.settings).key("mod-settings").icon(icons::settings()).on_select(set));
    }
    menu = menu.item(if open {
        let close = on(|app, id, tx| app.act(tx, |desk| desk.close_mod(id)));
        Item::new(words.dashboards.close_window).key("tile-close").icon(icons::close()).on_select(close)
    } else {
        let open = on(|app, id, tx| app.act(tx, |desk| desk.open_mod(id)));
        Item::new(words.dashboards.open_window).key("tile-open").icon(icons::pop_out()).on_select(open)
    });
    menu = pin_item(app, id).into_iter().fold(menu, MenuItems::item);
    if edits(app) {
        menu = menu.item(Item::new(words.dashboards.take_off).key("tile-off").icon(icons::close()).on_select(on(take_off)));
    }
    if can(store, "deleteMod", None) {
        let ask = on(|app, id, _| app.dashboards.asked = Some(Asked::Trash(id.to_owned())));
        menu = menu.item(Item::new(words.dashboards.remove_mod).key("tile-trash").icon(icons::remove()).danger(true).on_select(ask));
    }
    menu
}

#[cfg(test)]
thread_local!(pub(super) static MAC: std::cell::Cell<bool> = const { std::cell::Cell::new(cfg!(target_os = "macos")) });

fn on_mac() -> bool {
    #[cfg(test)]
    return MAC.get();
    #[cfg(not(test))]
    cfg!(target_os = "macos")
}

/// How much of a tile's corner shows while the tile is not pointed at. Outside macOS the page's view is a window of
/// its own that keeps the pointer, so the tile is never told: the corner is always there.
fn corner_rest(mac: bool) -> f32 {
    if mac { 0.0 } else { 1.0 }
}

fn tile(app: &Snowkite, scene: &Scene, of: &Mod, at: &TileBox, away: bool, cx: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().mods);
    let c = &theme.colors;
    let id = of.id.as_str();
    let carried = scene.carried.as_ref().is_some_and(|(each, _)| each == id);
    let moves = !scene.narrow && edits(app);
    let inside = match of {
        _ if of.draft => building(app, of),
        _ if files::asks(app, of) => files::choice(app, of),
        _ => windows::page(app, TILE, id, scene.shows(app, id) && !away, cx).hidden(away),
    };
    let mut panel = col().w_full().h_full().padding(1.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG);
    panel = app.look.flat_pane(panel, &format!("tile-{id}"), c.work);
    panel = panel.border(1.0, c.border).child(title(app, of, moves, carried)).child(inside);

    let mut tile = placed(at).key(format!("tile-{id}")).role("region").label((words.dashboards.tile_label)(&of.name)).hover_group();
    tile = tile.frame_motion(if carried || scene.narrow { Anim::INSTANT } else { sizes::ease(0.2) }).paint_order(i16::from(carried));
    let pointed = id.to_owned();
    tile = tile.on_hover_change(move |app: &mut Snowkite, over, tx| {
        if !(over && app.dashboards.fresh.remove(&pointed)) {
            tx.live_only();
        }
    });
    tile = tile.child(panel);
    if moves {
        // filled, for the page under it to leave it the pointer
        let grip = icons::sized(icons::grip(), sizes::ICON_MD).color(c.text_muted).rotate(-std::f32::consts::FRAC_PI_4);
        let held = id.to_owned();
        let corner = row().key(format!("tile-{id}-corner")).pin(None, None, Some(3.0), Some(3.0)).size(20.0, 20.0).center().radius(sizes::RADIUS_SM).fill(c.work);
        let corner = corner
            .group_opacity(if carried || app.dashboards.arranging { 1.0 } else { corner_rest(on_mac()) }, 1.0)
            .cursor(Cursor::ResizeNwse)
            .help(words.dashboards.resize)
            .a11y_hidden()
            .child(grip);
        tile = tile.child(corner.on_drag(move |app: &mut Snowkite, drag: &mut Drag, tx| hold(app, &held, true, drag, tx)));
    }
    if of.draft {
        tile = tile.child(running(theme, sizes::RADIUS_LG));
    }
    tile
}

/// The title of a tile: held, it carries it.
fn title(app: &Snowkite, of: &Mod, moves: bool, carried: bool) -> El {
    let (theme, words, me) = (&app.look.theme, &t().mods, &app.dashboards);
    let c = &theme.colors;
    let (id, key) = (of.id.as_str(), format!("tile-{}", of.id));
    let fresh = of.unread || me.fresh.contains(id);
    let ago = of.data_at.map(|at| format::ago(&Words, (me.now - at).max(0.0) as i64));
    let meta: Vec<String> = [fresh.then(|| words.unread.to_owned()), ago].into_iter().flatten().collect();

    let badge = worn(of, sizes::ICON_SM, c.text_muted);
    let mut bar = row().w_full().h((HEAD - 1.0) as f32).pl(sizes::SPACE_3).pr(sizes::SPACE_2).gap(sizes::SPACE_2).items_center();
    bar = bar.child(badge).child(text(of.name.clone()).font(sizes::STRONG).color(c.text).truncate().shrink().min_w(0.0));
    if fresh {
        bar = bar.child(dot(c.permission).key(format!("{key}-news")).role("img").label(words.unread).help(words.unread));
    }
    let meta = digits(text(meta.join(" · ")).font(sizes::CAPTION)).color(c.text_muted).truncate().align(Align::End);
    bar = bar.child(row().grow(1.0).min_w(0.0).justify_end().child(meta));

    let mut controls = row().items_center();
    if me.arranging && moves {
        if place_before(app, id).is_some() {
            let moved = id.to_owned();
            let before = icon_button(format!("{key}-before"), (words.dashboards.move_before)(&of.name), icons::back());
            controls = controls.child(before.on_press(move |app: &mut Snowkite, tx: &mut Tx| move_before(app, &moved, tx)).build(theme));
        }
        let off = id.to_owned();
        let away = icon_button(format!("{key}-off"), (words.dashboards.take_off_named)(&of.name), icons::close()).help(words.dashboards.take_off);
        controls = controls.child(away.on_press(move |app: &mut Snowkite, tx: &mut Tx| take_off(app, &off, tx)).build(theme));
    } else {
        if !of.draft {
            let named = app.state.teams.automations().triggers.iter().find(|each| Some(&each.id) == of.refresh_trigger.as_ref());
            let help = named.map_or_else(|| (words.reload_title)(of.refresh as f64), |trigger| (words.rerun_title)(&trigger.input.name));
            let again = id.to_owned();
            let reload = icon_button(format!("{key}-reload"), words.reload, icons::refresh()).help(help).busy(windows::shown(app, TILE, id, None).refreshing);
            controls = controls.child(reload.on_press(move |app: &mut Snowkite, tx: &mut Tx| windows::refresh(app, TILE, &again, tx)).build(theme));
        }
        let more = icon_button(format!("{key}-more-trigger"), (words.dashboards.mod_actions)(&of.name), icons::more()).build(theme);
        let listed = id.to_owned();
        controls = controls.child(menu_under(format!("{key}-more"), more, move |app| items(app, &listed)));
    }
    bar = bar.child(controls);

    if moves {
        let (held, moved) = (id.to_owned(), id.to_owned());
        let keys = if language() == "fr" { "Flèches : déplacer. Maj et flèches : redimensionner." } else { "Arrows: move. Shift and arrows: resize." };
        bar = ring(bar, theme).focus_ring(2.0, -2.0, c.focus).focusable(true).role("group").label(of.name.clone()).description(keys);
        bar = bar.on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| nudge(app, &moved, event, tx));
        bar = bar.on_drag(move |app: &mut Snowkite, drag: &mut Drag, tx| hold(app, &held, false, drag, tx)).cursor(if carried { Cursor::Grabbing } else { Cursor::Grab });
    }
    let listed = id.to_owned();
    let bar = context_menu(format!("{key}-head"), bar, move |app| items(app, &listed));
    col().w_full().child(bar).child(el().w_full().h(1.0).fill(c.tint_2))
}

/// In place of the page of a mod not made yet: who is at it.
fn building(app: &Snowkite, of: &Mod) -> El {
    let (theme, words) = (&app.look.theme, &t().mods);
    let c = &theme.colors;
    let writer = app.state.sessions().iter().find(|session| session.machine.is_none() && session.cwd == of.folder);
    let title = (words.building)(writer.filter(|session| !session.hidden).map(|session| session.name.as_str()));
    let mut body = col().w_full().px(sizes::SPACE_3).pt(sizes::SPACE_2).pb(sizes::SPACE_3).gap(sizes::SPACE_2).busy(true);
    body = body.child(text(title).font(sizes::STRONG).color(c.text).wrap()).child(text(words.building_text).font(sizes::BODY).color(c.text_muted).wrap());
    if let Some(session) = writer {
        let id = session.id.clone();
        let show = Button::new(format!("tile-{}-session", of.id), words.show_session).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            app.show(&id, tx);
            // the button goes away with the keyboard, which would fall on the first session beside it
            tx.focus_when_shown_in(format!("s-{id}"), "message", false);
        });
        body = body.child(row().pt(sizes::SPACE_1).child(show.build(theme)));
    }
    body
}

// ---- what is asked first

pub(super) fn question(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let (theme, words) = (&app.look.theme, &t().mods.dashboards);
    let close = |app: &mut Snowkite, _: &mut Tx| app.dashboards.asked = None;
    let (key, title, said, does) = match app.dashboards.asked.as_ref()? {
        Asked::Remove(id) => {
            let name = all(app).iter().find(|each| each.id == *id).map(|each| each.name.as_str())?;
            ("dash-remove", (words.remove_question)(name), words.remove_text, words.remove)
        }
        Asked::Trash(id) => ("tile-trash", (words.remove_mod_question)(&find(app, id)?.name), words.remove_mod_text, words.remove_mod),
    };
    let act = |app: &mut Snowkite, tx: &mut Tx| match app.dashboards.asked.take() {
        Some(Asked::Remove(id)) => remove(app, &id, tx),
        Some(Asked::Trash(id)) => app.act(tx, |desk| desk.delete_mod(&id)),
        None => {}
    };
    let no = Button::new(format!("{key}-no"), words.cancel).on_press(close).build(theme);
    let yes = Button::new(format!("{key}-yes"), does).tone(Tone::Destroy).on_press(act).build(theme).autofocus();
    let said = text(said).font(sizes::BODY).color(theme.colors.text_muted).wrap().w_full();
    Some(Dialog::new(key, &title).question().child(said).actions([no, yes]).on_close(close).build(theme, cx.window_size()))
}
