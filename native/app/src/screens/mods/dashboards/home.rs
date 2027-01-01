//! The dashboards before one is open (`src/command/DashboardsHome.tsx`): what an agent is asked to put together, yours
//! and the ready-made ones, each a card with its mods in their places.

use rune::{Cursor, Cx, El, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{Dashboard, DashboardTile, Mod, SessionExtras, SessionOptions};
use snowkite_core::rules::dashboard_templates::{fill_template, template};
use snowkite_core::rules::dashboards::{DASHBOARD_COLUMNS, MAX_DASHBOARDS, has_news, unread_mods};
use snowkite_core::rules::js;
use snowkite_core::rules::mods::installed_from;
use snowkite_core::rules::worktrees::is_inside;
use snowkite_core::state::teams::{NEW_DASHBOARD, dashboard_key};
use snowkite_core::words::{language, t};

use super::{Asked as Question, MAX_REQUEST, add, all, choose, create, current, edits, find, make, rename};
use crate::icons::tools::{Tile, mod_logo, mod_mark, origin_of};
use crate::kit::frames::{self, tiles};
use crate::kit::sheet::{self, Around};
use crate::kit::shown::waiting;
use crate::kit::{Create, dot, icon_button};
use crate::screens::menus::{Item, MenuItems, context_menu};
use crate::screens::mods::page::list::{line, named, said, show, shown_size, title};
use crate::screens::mods::page::{Asked, Describe, DescribeWords, picture};
use crate::screens::shared::marks::can;
use crate::screens::shared::place::{self, Example, Room, Said};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The rows a small one shows, at the least and at the most.
const ROWS: (u64, u64) = (12, 24);
/// Between two of its tiles.
const APART: f32 = 5.0;
const SHOWN: f32 = 190.0;

/// Asks an agent to make a dashboard, or to change the one of this id: it is the one new sessions are started with.
pub(super) fn describe(app: &mut Snowkite, id: Option<&str>, tx: &mut Tx) {
    let me = &app.dashboards;
    let request = js::trim(if id.is_some() { &me.change.text } else { &me.request.text }).to_owned();
    if request.is_empty() {
        return;
    }
    let words = &t().mods.dashboards;
    let prompt = id.map_or_else(|| (words.prompt)(&request), |id| (words.change_prompt)(&request, id));
    let preferences = app.state.store.preferences();
    let chosen = preferences.and_then(|preferences| preferences.default_folder.clone()).unwrap_or_default();
    let roots = &app.state.store.home(None).roots;
    let inside = !chosen.is_empty() && roots.iter().any(|root| is_inside(&chosen, root));
    let cwd = if inside { chosen } else { roots.first().cloned().unwrap_or_default() };
    let extras = SessionExtras { text: Some(prompt), permission_mode: preferences.and_then(|preferences| preferences.permission_mode.clone()), ..SessionExtras::default() };
    let key = id.map_or_else(|| NEW_DASHBOARD.to_owned(), dashboard_key);
    let (asked, effects) = app.state.describe_team(&key, &request, SessionOptions { cwd, extras });
    app.apply(effects, tx);
    // not sent, the words stay
    if asked {
        let me = &mut app.dashboards;
        if id.is_some() { &mut me.change } else { &mut me.request }.replace_text("");
    }
}

fn change(app: &mut Snowkite, tx: &mut Tx) {
    if let Some(id) = current(app).map(|shown| shown.id.clone()) {
        describe(app, Some(&id), tx);
    }
}

/// The field where a dashboard is described, with the state of the agent at it.
pub(super) fn field(app: &Snowkite, id: Option<&str>) -> El {
    let words = &t().mods.dashboards;
    let key = id.map_or_else(|| NEW_DASHBOARD.to_owned(), dashboard_key);
    let writer = app.state.teams.writer(&key).map(|writer| Asked { session_id: writer.session_id.as_deref(), request: &writer.request, step: writer.step });
    let (ask, changed) = (&words.ask, &words.change);
    let common = |title, label, send, busy, follow, asking, see| DescribeWords { title, label: Some(label), send, busy, follow, asking, see };
    let (key, words) = match id {
        None => ("dash-describe", common(ask.title, ask.label, ask.send, ask.busy, ask.follow, ask.asking, ask.see)),
        Some(_) => ("dash-change", common(changed.title, changed.label, changed.send, changed.busy, changed.follow, changed.asking, changed.see)),
    };
    let changes = id.is_some();
    Describe {
        key,
        words,
        writer,
        edit: if changes { |app| &mut app.dashboards.change } else { |app| &mut app.dashboards.request },
        value: if changes { &app.dashboards.change } else { &app.dashboards.request },
        send: if changes { change } else { |app, tx| describe(app, None, tx) },
        named: false,
        most: MAX_REQUEST,
        idea: None,
    }
    .build(app)
}

pub(super) fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().mods.dashboards);
    let room = place::room("dashboards", cx);
    let may = edits(app);
    let can_create = may && all(app).len() < MAX_DASHBOARDS;
    let mut content = col().key("dashboards-home").w_full();
    if can_create && can(&app.state.store, "create", None) {
        let ideas: Vec<Example> = words.examples.iter().map(|each| Example { logo: Some(each.logo), words: each.words }).collect();
        content = content.child(field(app, None).mt(22.0)).child(place::examples("dash-describe", &ideas, |app| &mut app.dashboards.request, theme));
    }
    content = content.children(yours(app, room)).children((can_create || !may && all(app).is_empty()).then(|| ready(app, room, can_create)).flatten());
    let action = can_create.then(|| Create::new("dash-create", words.create).on_press(|app: &mut Snowkite, tx: &mut Tx| create(app, tx), theme));
    let note = if may { words.intro } else { words.from_computer };
    place::page(app, Said { key: "dashboards", title: words.heading, note, action }, None, |_, _| {}, content, cx)
}

fn cards(key: &'static str, name: &str, held: Vec<El>, room: Room, app: &Snowkite) -> El {
    let list = tiles(held, room.cards()).key(key).w_full().role("list").label(name.to_owned());
    sheet::group_with(key, Some(name), Around::default(), list, &app.look.theme).pt(4.0)
}

fn opens(key: String, name: String, app: &Snowkite, off: bool, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    let cover = el().key(key).absolute(0.0, 0.0).w_full().h_full().radius(sizes::RADIUS_LG).focus_ring(2.0, -2.0, app.look.theme.colors.focus);
    let cover = if off { cover } else { cover.cursor(Cursor::Pointer).help(name.clone()) };
    headless::Button::new(cover).label(name).disabled(off).on_press(press).build()
}

/// How many of its mods a dashboard shows the marks of.
const MARKS: usize = 4;

/// The tile of a dashboard, its controls with the pointer or the keyboard.
fn own(app: &Snowkite, each: &Dashboard, news: bool) -> El {
    let (theme, words) = (&app.look.theme, &t().mods.dashboards);
    let c = &theme.colors;
    let name = if each.name.is_empty() { words.first_name } else { each.name.as_str() };
    let held: Vec<&Mod> = each.tiles.iter().filter_map(|tile| find(app, &tile.r#mod)).collect();
    let news = news.then(|| dot(c.permission).role("img").label((words.tab_news)(name)).help((words.tab_news)(name)));
    let shown = row().w_full().min_h(18.0).gap(8.0).items_center().child(title(name, theme).a11y_hidden()).children(news);
    let small = |said: String| text(said).font(sizes::SMALL).color(c.text_muted).nowrap();
    let marks = held.iter().take(MARKS).map(|of| mod_mark(origin_of(of), of.icon.as_str(), of.logo.as_deref(), 13.0, c.text_muted));
    let about = row().gap(5.0).items_center().child(small((words.mod_count)(held.len() as f64)).mr(4.0)).children(marks);
    let about = about.children((held.len() > MARKS).then(|| small(format!("+{}", held.len() - MARKS))));

    let id = each.id.clone();
    let cover = opens(format!("dash-open-{id}"), (words.open)(name), app, false, move |app, tx| choose(app, &id, tx));
    let mark = icons::sized(icons::dashboard(), 18.0).color(c.text_secondary);
    let mark = el().size(40.0, 40.0).center().radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2).child(mark).a11y_hidden();
    let may = edits(app);
    let actions = (may && app.dashboards.pointed.as_ref() == Some(&each.id)).then(|| {
        let (renamed, removed) = (each.id.clone(), each.id.clone());
        let name_it = icon_button(format!("dash-own-{}-rename", each.id), (words.rename_named)(name), icons::pencil()).help(words.rename);
        let name_it = name_it.on_press(move |app: &mut Snowkite, tx: &mut Tx| rename(app, &renamed, tx)).build(theme);
        let away = icon_button(format!("dash-own-{}-remove", each.id), (words.remove_named)(name), icons::remove()).help(words.remove);
        let away = away.on_press(move |app: &mut Snowkite, _: &mut Tx| app.dashboards.asked = Some(Question::Remove(removed.clone()))).build(theme);
        row().shrink_by(0.0).my(-4.0).items_center().child(name_it).child(away)
    });
    let tile = frames::tile(false, cover, [mark, said(shown, Some(about))].into_iter().chain(actions), theme);
    if !may {
        return tile;
    }
    let follow = |id: String| {
        move |app: &mut Snowkite, within: bool, _: &mut Tx| {
            let pointed = &mut app.dashboards.pointed;
            if within {
                *pointed = Some(id.clone());
            } else if pointed.as_ref() == Some(&id) {
                *pointed = None;
            }
        }
    };
    let tile = tile.on_hover_change(follow(each.id.clone())).on_focus_within_change(follow(each.id.clone()));
    let id = each.id.clone();
    context_menu(format!("dash-card-{id}"), tile, move |_| {
        let (renamed, removed) = (id.clone(), id.clone());
        let name = Item::new(words.rename).key("dash-rename").icon(icons::pencil()).on_select(move |app: &mut Snowkite, tx: &mut Tx| rename(app, &renamed, tx));
        let away = Item::new(words.remove).key("dash-remove").icon(icons::remove()).danger(true);
        let away = away.on_select(move |app: &mut Snowkite, _: &mut Tx| app.dashboards.asked = Some(Question::Remove(removed.clone())));
        MenuItems::new(words.label).item(name).item(away)
    })
}

fn yours(app: &Snowkite, room: Room) -> Option<El> {
    let (theme, name) = (&app.look.theme, t().mods.dashboards.mine);
    let unread = unread_mods(app.state.mods().iter().map(|of| (of.id.as_str(), of.unread)));
    let held: Vec<El> = all(app).iter().map(|each| own(app, each, has_news(each, &unread))).collect();
    (!held.is_empty()).then(|| {
        let list = tiles(held, room.tiles()).key("dashboards-yours").w_full().role("list").label(name);
        sheet::group_with("dashboards-yours", Some(name), Around::default(), list, theme).pt(4.0)
    })
}

/// The ready-made ones: what is missing is installed first, then the dashboard is made and opened. `may`: from here.
fn ready(app: &Snowkite, room: Room, may: bool) -> Option<El> {
    let (theme, words) = (&app.look.theme, &t().mods.dashboards);
    let catalog = app.state.workspace.making.catalog();
    let installs = can(&app.state.store, "installMod", None);
    let held: Vec<El> = words
        .templates
        .iter()
        .filter_map(|each| {
            let places = template(each.id);
            let (filled, missing) = fill_template(&places, app.state.mods(), catalog);
            if filled.len() + missing.len() != places.len() || may && !installs && !missing.is_empty() {
                return None;
            }
            let named = |entry: &String| catalog.iter().find(|one| one.id == *entry).and_then(|one| one.name.get(language()).cloned()).unwrap_or_else(|| entry.clone());
            let names = missing.iter().map(named).collect::<Vec<_>>().join(", ");
            let label = if missing.is_empty() { (words.start_named)(each.name) } else { (words.start_installing)(each.name, &names) };
            let plan = plan(app, &places, room, |entry, size| {
                app.state.workspace.making.catalog().iter().find(|each| each.id == entry).map(|entry| picture::of_catalog(app, entry, size))
            });
            let count = if missing.is_empty() || !may { (words.mod_count)(places.len() as f64) } else { (words.to_install)(missing.len() as f64) };
            let c = &theme.colors;
            let end = if app.dashboards.starting.as_deref() == Some(each.id) {
                waiting(&count, theme)
            } else {
                let count = text(count).font(sizes::SMALL).color(c.text_muted).nowrap();
                row().gap(10.0).shrink_by(0.0).items_center().child(count).children(may.then(|| icons::sized(icons::plus(), sizes::ICON_MD).color(c.text_secondary)))
            };
            let cover = if may { opens(format!("dash-start-{}", each.id), label, app, app.dashboards.starting.is_some(), move |app, tx| start(app, each.id, tx)) } else { el() };
            Some(show(false, cover, plan, [said(title(each.name, theme).a11y_hidden(), Some(line(each.note, theme))), end], theme))
        })
        .collect();
    (!held.is_empty()).then(|| cards("dashboards-ready", words.start, held, room, app))
}

fn start(app: &mut Snowkite, id: &'static str, tx: &mut Tx) {
    let (_, missing) = fill_template(&template(id), app.state.mods(), app.state.workspace.making.catalog());
    for entry in &missing {
        app.act(tx, |desk| desk.install_mod(entry, false));
    }
    app.dashboards.starting = Some(id.to_owned());
    started(app, tx);
}

/// Makes the dashboard that waited for its mods once they are there; given up when they no longer come.
pub(super) fn started(app: &mut Snowkite, tx: &mut Tx) {
    let Some(id) = app.dashboards.starting.clone() else { return };
    let (tiles, missing) = fill_template(&template(&id), app.state.mods(), app.state.workspace.making.catalog());
    if missing.is_empty() {
        app.dashboards.starting = None;
        let name = t().mods.dashboards.templates.iter().find(|each| each.id == id).map_or("", |each| each.name);
        make(app, name.to_owned(), tiles, tx);
    } else if app.state.desk.ui().mods_installing.is_empty() {
        app.dashboards.starting = None;
    }
}

/// A dashboard made small: each mod in its place, as it looks.
fn plan(app: &Snowkite, places: &[DashboardTile], room: Room, mut picture: impl FnMut(&str, (f32, f32)) -> Option<El>) -> El {
    let c = &app.look.theme.colors;
    let (width, height) = (shown_size(room).0, SHOWN);
    let rows = places.iter().map(|tile| tile.y + tile.h).max().unwrap_or(0).clamp(ROWS.0, ROWS.1);
    let (across, down) = ((width - APART) / DASHBOARD_COLUMNS as f32, (height - APART) / rows as f32);
    let small = places.iter().filter(|tile| tile.y < rows).map(|tile| {
        let size = (tile.w as f32 * across - APART, tile.h.min(rows - tile.y) as f32 * down - APART);
        let place = el().absolute(APART + tile.x as f32 * across, APART + tile.y as f32 * down).size(size.0, size.1);
        let place = place.radius(sizes::RADIUS_SM).clip_rounded(sizes::RADIUS_SM).fill(app.look.theme.block).border(1.0, c.tint_2).padding(1.0);
        place.children(picture(&tile.r#mod, (size.0 - 2.0, size.1 - 2.0)))
    });
    el().size(width, height).children(small.collect::<Vec<_>>()).a11y_hidden()
}

/// What an empty dashboard may take: the mods at hand, then those to install, each put there by a press.
pub(super) fn first(app: &Snowkite, room: Room) -> Vec<El> {
    let (theme, words) = (&app.look.theme, &t().mods.dashboards);
    let plus = || icons::sized(icons::plus(), sizes::ICON_MD).color(theme.colors.text_secondary);
    let mut groups = vec![];
    if !app.state.mods().is_empty() {
        let held = app.state.mods().iter().map(|of| {
            let id = of.id.clone();
            let cover = opens(format!("dash-first-{id}"), (words.add_named)(&of.name), app, false, move |app, tx| {
                add(app, &id, tx);
            });
            let logo = mod_logo(origin_of(of), of.icon.as_str(), of.logo.as_deref(), Tile::Normal, theme);
            let about = (!of.description.is_empty()).then(|| line(&of.description, theme));
            frames::tile(false, cover, [logo, said(title(&of.name, theme).a11y_hidden(), about), plus()], theme)
        });
        let list = tiles(held.collect(), room.tiles()).key("dash-first").w_full().role("list").label(t().addons.mods_title);
        groups.push(sheet::group_with("dash-first", Some(t().addons.mods_title), Around::default(), list, theme));
    }
    let may = can(&app.state.store, "installMod", None);
    let catalog = app.state.workspace.making.catalog().iter().filter(|entry| may && installed_from(app.state.mods(), entry).is_none());
    let held: Vec<El> = catalog
        .map(|entry| {
            let of_words = |words: &std::collections::BTreeMap<String, String>| words.get(language()).cloned().unwrap_or_default();
            let (name, about, id) = (of_words(&entry.name), of_words(&entry.description), entry.id.clone());
            let busy = app.state.desk.ui().mods_installing.contains(&entry.id);
            let label = (t().mods.catalog.install_named)(&name);
            let cover = opens(format!("dash-first-install-{id}"), label, app, busy, move |app, tx| app.act(tx, |desk| desk.install_mod(&id, true)));
            let end = if busy { icons::sized(icons::starting(), sizes::ICON_SM).color(theme.colors.text_muted) } else { plus() };
            show(
                false,
                cover,
                picture::of_catalog(app, entry, shown_size(room)),
                [said(named(entry, title(&name, theme).a11y_hidden(), theme), Some(line(&about, theme))), end],
                theme,
            )
        })
        .collect();
    if !held.is_empty() {
        groups.push(cards("dash-first-ready", t().addons.mods.ready, held, room, app));
    }
    groups
}
