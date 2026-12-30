//! How the dashboards are drawn: the head, the grid and its tiles, the drawer of a mod's settings, the questions.

use rune::tok::TextStyle;
use rune::{Align, Anim, Color, Cursor, Cx, Drag, DragAutoScroll, El, Key, KeyEvent, ScrollPos, ScrollSpec, Shadow, Transition, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format;
use snowkite_core::protocol::Mod;
use snowkite_core::rules::dashboard_grid::TileBox;
use snowkite_core::rules::js;
use snowkite_core::rules::mods::installed_from;
use snowkite_core::state::desk::AddonsPage;
use snowkite_core::state::list::labels::Words;
use snowkite_core::words::{language, t};

use super::{
    Asked, HEAD, MAX_DASHBOARD_NAME, MAX_DASHBOARDS, MAX_REQUEST, Scene, TILE, add, all, choose, create, current, describe, edits, find, hold, known, named, nudge, remove, rename,
    scene, scrolled, take_off, windows,
};
use crate::icons::fibre::fibre;
use crate::icons::tools::mod_mark;
use crate::kit::over::over;
use crate::kit::{Button, Dialog, Field, Popover, Tone, digits, icon_button, ring};
use crate::screens::menus::{Item, MenuItems, context_menu, menu_under};
use crate::screens::rail::pin_item;
use crate::screens::shared::marks::{can, is_limited};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// Under this width of the window the buttons of the head keep their icon alone.
const SMALL: f32 = 768.0;
/// The drawer of a mod's settings.
const DRAWER: f32 = 496.0;
/// A tile carried this close to the top or the bottom scrolls the dashboard, at most this many points a second.
const SCROLL_EDGE: f32 = 64.0;
const SCROLL_SPEED: f32 = 1080.0;
/// The light that runs round what is being made, as in the page (`fibre.css`): where along a turn, and how strong.
const LIGHT: [(f32, f32); 5] = [(0.0, 0.0), (0.72, 0.0), (0.80, 0.15), (0.88, 0.9), (0.92, 0.0)];

fn running(theme: &Theme, radius: f32) -> El {
    fibre(&LIGHT.map(|(at, alpha)| (at, theme.colors.text.alpha(alpha))), 1.0, radius, 3.2)
}

/// A line inside the edge of what has it, which takes no room.
fn edge(color: rune::Color) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color, inset: true }
}

/// The light on the top of a card.
fn shine(theme: &Theme) -> Shadow {
    Shadow { y: 1.0, spread: 0.0, ..edge(theme.colors.tint_1) }
}

pub(super) fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let mut layer = vec![];
    let ui = app.state.desk.ui();
    let set = ui.mod_settings.as_deref().and_then(|id| find(app, id));
    let main = col().w_full().h_full().gap(sizes::GAP).child(head(app, cx, &mut layer)).child(grid(app, cx));
    let mut page = el().w_full().h_full().role("region").label(t().mods.dashboards.label).child(main);
    if let Some(of) = set {
        let c = &theme.colors;
        let (width, _) = cx.window_size();
        let mut drawer = el().key("dash-drawer").pin(None, Some(0.0), Some(0.0), Some(0.0)).fill(c.field);
        drawer = if width < SMALL { drawer.w_full() } else { drawer.w(DRAWER).max_w_full() };
        drawer = theme.overlay.iter().fold(drawer, |drawer, shadow| drawer.box_shadow(*shadow));
        // what is only painted lets the pointer through
        let back = el().a11y_hidden().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).hit().cursor(Cursor::Default);
        let back = back.on_press(|_: &mut Snowkite, _: &mut Tx| {}).focusable(false);
        let slide = Transition::offset(24.0, 0.0).combined(Transition::opacity());
        let side = el().a11y_hidden().pin(Some(0.0), Some(0.0), None, Some(0.0)).w(1.0).fill(c.border);
        page = page.child(drawer.transition(slide).child(back).child(windows::settings(app, &of.id, cx)).child(side));
    }
    over(page, layer)
}

// ---- the head

fn head(app: &Snowkite, cx: &mut Cx<Snowkite>, layer: &mut Vec<El>) -> El {
    let (theme, words, me) = (&app.look.theme, &t().mods.dashboards, &app.dashboards);
    let c = &theme.colors;
    let small = cx.window_size().0 < SMALL;
    let shown = current(app);
    let several = all(app).len() > 1;
    let can_create = edits(app) && all(app).len() < MAX_DASHBOARDS;
    let naming = me.naming.is_some() && shown.is_some();

    let mut head = row().key("dash-head").w_full().h(48.0).pl(10.0).pr(8.0).gap(sizes::SPACE_1).items_center();
    head = head.radius(sizes::RADIUS_LG).fill(c.head).border(1.0, c.border);
    head = if naming {
        head.child(name_field(app))
    } else if several {
        head.child(tabs(app))
    } else {
        let id = shown.map(|shown| shown.id.clone());
        let name = shown.map_or(words.heading, |shown| if shown.name.is_empty() { words.first_name } else { &shown.name });
        let title = text(name.to_owned()).key("dash-title").font(TextStyle::new(15.0, sizes::SEMIBOLD)).color(c.text).truncate().role("heading");
        let title = title.cursor(Cursor::Default).on_double_press(move |app: &mut Snowkite, tx: &mut Tx| {
            if let Some(id) = &id {
                rename(app, id, tx);
            }
        });
        head.child(row().pl(sizes::SPACE_2).min_w(0.0).shrink().child(title))
    };
    if can_create && !naming && !small {
        head = head.child(icon_button("dash-create", words.create, icons::plus()).on_press(create).build(theme));
    }
    head = head.child(el().grow(1.0).min_w(8.0)).children(new_mod(app, small, layer));
    if edits(app) && !known(app).is_empty() {
        head = head.child(add_mod(app, "dash-add", false, small));
    }
    if edits(app) && (can_create || shown.is_some()) {
        let more = icon_button("dash-more-trigger", words.more, icons::more()).build(theme).box_shadow(edge(c.tint_2));
        head = head.child(menu_under("dash-more", more, |app| manage(app, None)));
    }
    head
}

/// What is done with a dashboard: from the head with the one shown, from a tab with its own (`of`).
fn manage(app: &Snowkite, of: Option<&str>) -> MenuItems {
    let words = &t().mods.dashboards;
    let mut menu = MenuItems::new(if of.is_some() { words.label } else { words.more });
    let make = (all(app).len() < MAX_DASHBOARDS).then(|| Item::new(words.create).key("dash-make").icon(icons::plus()).on_select(create));
    let target = of.map(str::to_owned).or_else(|| current(app).map(|shown| shown.id.clone()));
    let Some(id) = target else { return make.into_iter().fold(menu, MenuItems::item) };
    let (renamed, removed) = (id.clone(), id);
    let name = Item::new(words.rename).key("dash-rename").icon(icons::pencil()).on_select(move |app: &mut Snowkite, tx: &mut Tx| rename(app, &renamed, tx));
    let away = Item::new(words.remove).key("dash-remove").icon(icons::remove()).danger(true).on_select(move |app: &mut Snowkite, tx: &mut Tx| {
        choose(app, &removed, tx);
        app.dashboards.asked = Some(Asked::Remove(removed.clone()));
    });
    if of.is_some() {
        menu = menu.item(name);
        menu = make.into_iter().fold(menu, MenuItems::item);
    } else {
        menu = make.into_iter().fold(menu, MenuItems::item).item(name);
        let list = Item::new(words.all_mods).key("dash-mods").icon(icons::mods()).apart(true);
        menu = menu.item(list.on_select(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_addons(Some(AddonsPage::Mods)))));
    }
    menu.item(away)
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
            body = body.child(el().size(6.0, 6.0).radius(3.0).fill(c.permission));
        }
        if news && !on {
            body = body.help((words.tab_news)(name));
        }
        body = body.focus_ring(2.0, -2.0, c.focus);
        let key = format!("dash-tab-{}", each.id);
        let body = if edits(app) {
            let (id, of) = (each.id.clone(), each.id.clone());
            context_menu(key, body.on_double_press(move |app: &mut Snowkite, tx: &mut Tx| rename(app, &id, tx)), move |app| manage(app, Some(&of)))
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
    let theme = &app.look.theme;
    let c = &theme.colors;
    let field = headless::text_field::TextField::input(&app.dashboards.name, sizes::HEADING)
        .key("dash-name")
        .label(t().mods.dashboards.name_label)
        .on_edit(|app: &mut Snowkite| &mut app.dashboards.name)
        .on_change(|app: &mut Snowkite, _: &mut Tx| windows::cut(&mut app.dashboards.name, MAX_DASHBOARD_NAME))
        .on_submit(named)
        .on_blur(named)
        .on_key(|app: &mut Snowkite, event: &KeyEvent, _: &mut Tx| {
            let given_up = event.key == Key::Escape;
            if given_up {
                app.dashboards.naming = None;
            }
            given_up
        });
    let field = field.build().color(c.text).no_focus_ring().grow(1.0).min_w(0.0);
    row().h(sizes::HEIGHT_LARGE).w(256.0).shrink().px(sizes::SPACE_3).items_center().radius(sizes::RADIUS_MD).fill(c.panel_raised).border(1.0, c.focus).child(field)
}

fn open_field(app: &mut Snowkite, tx: &mut Tx) {
    app.dashboards.describing = true;
    tx.focus_when_shown("dash-describe", false);
}

/// The button that asks for a new mod, and its field.
fn new_mod(app: &Snowkite, small: bool, layer: &mut Vec<El>) -> Option<El> {
    if !can(&app.state.store, "createMod", None) {
        return None;
    }
    let (theme, words, me) = (&app.look.theme, &t().mods, &app.dashboards);
    let c = &theme.colors;
    let building = app.state.mods().iter().any(|of| of.draft);
    let mut body = row().h(sizes::HEIGHT).items_center().gap(6.0).radius(sizes::RADIUS_MD).cursor(Cursor::Pointer);
    let turning = || icons::sized(icons::starting(), sizes::ICON_SM);
    body = if small {
        let icon = if building { turning() } else { icons::sized(icons::plus(), sizes::ICON_MD) };
        body.w(sizes::HEIGHT).justify_center().fill(c.accent).child(icon.color(c.accent_text)).help(words.dashboards.new_mod)
    } else {
        let cross = row().size(16.0, 16.0).center().radius(sizes::RADIUS_XS).fill(c.accent).child(icons::sized(icons::plus(), 10.0).color(c.accent_text));
        let icon = if building { turning().color(c.text_secondary) } else { cross };
        let ink = if me.describing { c.text } else { c.text_secondary };
        let body = body.pl(6.0).pr(10.0).border(1.0, c.line).hover_fill(c.panel_raised);
        let body = if me.describing { body.fill(c.tint_2) } else { body };
        body.child(icon).child(text(words.dashboards.new_mod).font(sizes::LABEL).color(ink).nowrap().a11y_hidden())
    };
    if building {
        body = body.help((words.building)(None)).child(running(theme, sizes::RADIUS_MD));
    }
    let toggle = |app: &mut Snowkite, tx: &mut Tx| if app.dashboards.describing { app.dashboards.describing = false } else { open_field(app, tx) };
    let button = headless::Button::new(ring(body, theme).key("dash-new")).label(words.dashboards.new_mod).on_press(toggle).build();
    let content = || {
        let mut field = Field::new("dash-describe", words.new_heading, &me.request).placeholder(words.dashboards.describe).icon(icons::sparkles()).tall();
        field = field.on_edit(|app: &mut Snowkite| &mut app.dashboards.request).on_submit(describe);
        field = field.on_change(|app: &mut Snowkite, _| windows::cut(&mut app.dashboards.request, MAX_REQUEST));
        if !js::trim(&me.request.text).is_empty() {
            field = field.after(icon_button("dash-describe-send", words.create, icons::send_up()).tone(Tone::Primary).small().on_press(describe).build(theme));
        }
        let note = text(words.dashboards.new_mod_note).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(c.text_muted).wrap();
        col().w(400.0).max_w_full().gap(10.0).child(field.build(theme)).child(row().w_full().px(sizes::SPACE_3).pb(2.0).child(note))
    };
    let pop = Popover::new("dash-pop", words.new_heading, button, me.describing).padding(sizes::SPACE_2).content(content);
    Some(pop.on_close(|app: &mut Snowkite, _: &mut Tx| app.dashboards.describing = false).build(theme, layer))
}

/// The button that puts a mod on the dashboard: the mods not on it yet; `makes`, the way to ask for one too.
fn add_mod(app: &Snowkite, key: &str, makes: bool, small: bool) -> El {
    let name = t().mods.dashboards.add;
    let trigger = format!("{key}-trigger");
    let button = if small { icon_button(trigger, name, icons::mods()).tone(Tone::Secondary) } else { Button::new(trigger, name).icon(icons::mods()) };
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
        if makes && can(&app.state.store, "createMod", None) {
            menu = menu.item(Item::new(words.new_mod).key("dash-add-new").icon(icons::sparkles()).apart(true).on_select(open_field));
        }
        menu
    })
}

// ---- the grid

fn grid(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let scene = scene(app);
    let mut grid = el().key("dash-grid").w_full().on_layout_tx(|app: &mut Snowkite, [_, _, width, _], tx| {
        app.dashboards.width = width.into();
        tx.instant();
    });
    if scene.tiles.is_empty() {
        grid = grid.child(empty(app));
    } else if app.dashboards.width > 0.0 {
        grid = grid.h(scene.height as f32);
        if let Some((_, at)) = &scene.carried {
            let spot = placed(at).key("dash-spot").a11y_hidden().radius(sizes::RADIUS_LG).fill(theme.colors.accent_soft);
            grid = grid.child(spot.border(1.0, theme.colors.accent).border_dash(3.0, 3.0).frame_motion(sizes::ease(0.12)).inert());
        }
        let tiles: Vec<El> = scene.tiles.iter().filter_map(|(id, at)| Some(tile(app, &scene, find(app, id)?, at, cx))).collect();
        grid = grid.children(tiles);
    }
    let edges = DragAutoScroll::new(SCROLL_EDGE, SCROLL_SPEED).on_pointer_drag(app.dashboards.held.as_ref().is_some_and(|held| held.started));
    let key = format!("dash-scroll-{}", current(app).map_or("none", |shown| shown.id.as_str()));
    // each dashboard starts at its top
    let area = col().key(key).w_full().h_full().scroll(ScrollSpec::default()).scroll_drag_auto_scroll(edges);
    let area = area.on_scroll_offset_state(|app: &mut Snowkite, at: ScrollPos, tx: &mut Tx| scrolled(app, at, tx)).child(grid);
    el().key("dash-scroll").w_full().grow(1.0).min_h(0.0).child(area)
}

/// What a mod wears, in the place of an icon.
fn worn(of: &Mod, size: f32, ink: Color) -> El {
    mod_mark(of.catalog.as_ref().map(|origin| origin.id.as_str()), of.icon.as_str(), of.logo.as_deref(), size, ink)
}

fn placed(at: &TileBox) -> El {
    el().absolute(at.left as f32, at.top as f32).size(at.width as f32, at.height as f32)
}

fn empty(app: &Snowkite) -> El {
    let (theme, words) = (&app.look.theme, &t().mods);
    let c = &theme.colors;
    let some = !app.state.mods().is_empty();
    let said = match (is_limited(&app.state.store), some) {
        (true, true) => words.dashboards.placed_from_computer,
        (true, false) => words.from_computer,
        (false, true) => words.dashboards.empty_text,
        (false, false) => words.dashboards.no_mods,
    };
    let icon = icons::sized(icons::dashboard(), sizes::ICON_LG).color(c.text_secondary);
    let icon = row().size(40.0, 40.0).center().radius(sizes::RADIUS_MD).fill(c.node).box_shadow(edge(c.line)).child(icon);
    let said = text(said).font(sizes::SMALL).color(c.text_muted).wrap().max_w(384.0).align(Align::Center);
    let card = col().w_full().px(25.0).py(57.0).gap(sizes::SPACE_2).items_center().radius(sizes::RADIUS_LG).border(1.0, c.border).box_shadow(shine(theme));
    let card = app.look.pane(card, "dash-empty", theme.work_fill());
    let card = card
        .child(el().pb(sizes::SPACE_1).child(icon))
        .child(text(if current(app).is_some() { words.dashboards.empty } else { words.dashboards.none }).font(sizes::STRONG).color(c.text).role("heading"))
        .child(said);
    if edits(app) { card.child(el().pt(sizes::SPACE_2).child(add_mod(app, "dash-add-empty", true, false))) } else { card }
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

fn tile(app: &Snowkite, scene: &Scene, of: &Mod, at: &TileBox, cx: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().mods);
    let c = &theme.colors;
    let id = of.id.as_str();
    let carried = scene.carried.as_ref().is_some_and(|(each, _)| each == id);
    let moves = !scene.narrow && edits(app);
    let inside = if of.draft { building(app, of) } else { windows::page(app, TILE, id, scene.shows(app, id), cx) };
    let mut panel = col().w_full().h_full().padding(1.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).box_shadow(shine(theme));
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
        let corner =
            corner.group_opacity(if carried { 1.0 } else { corner_rest(on_mac()) }, 1.0).cursor(Cursor::ResizeNwse).help(words.dashboards.resize).a11y_hidden().child(grip);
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

    let badge = row().size(24.0, 24.0).center().radius(sizes::RADIUS_SM).fill(c.tint_1).box_shadow(edge(c.tint_2)).child(worn(of, sizes::ICON_SM, c.text_muted));
    let mut bar = row().w_full().h((HEAD - 1.0) as f32).pl(sizes::SPACE_3).pr(sizes::SPACE_2).gap(sizes::SPACE_2).items_center().fill(c.head);
    bar = bar.child(badge).child(text(of.name.clone()).font(sizes::STRONG).color(c.text).truncate().shrink().min_w(0.0));
    if fresh {
        bar = bar.child(el().key(format!("{key}-news")).size(6.0, 6.0).radius(3.0).fill(c.accent).role("img").label(words.unread).help(words.unread));
    }
    let meta = digits(text(meta.join(" · ")).font(sizes::CAPTION)).color(c.text_muted).truncate().align(Align::End);
    bar = bar.child(row().grow(1.0).min_w(0.0).justify_end().child(meta));

    let mut controls = row().items_center();
    if !of.draft {
        let named = app.state.teams.automations().triggers.iter().find(|each| Some(&each.id) == of.refresh_trigger.as_ref());
        let help = named.map_or_else(|| (words.reload_title)(of.refresh as f64), |trigger| (words.rerun_title)(&trigger.input.name));
        let again = id.to_owned();
        let reload = icon_button(format!("{key}-reload"), words.reload, icons::refresh()).help(help).busy(windows::shown(app, TILE, id, None).refreshing);
        controls = controls.child(reload.on_press(move |app: &mut Snowkite, tx: &mut Tx| windows::refresh(app, TILE, &again, tx)).build(theme));
    }
    let more = icon_button(format!("{key}-more-trigger"), (words.dashboards.mod_actions)(&of.name), icons::more()).build(theme);
    let listed = id.to_owned();
    bar = bar.child(controls.child(menu_under(format!("{key}-more"), more, move |app| items(app, &listed))));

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
    let title = (words.building)(writer.map(|session| if session.hidden { "Claude" } else { session.name.as_str() }));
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
