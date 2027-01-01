//! Dashboards made of mods (`src/command/Dashboards.tsx`): their tabs, and the grid of the one shown, whose tiles are
//! moved and resized by hand or with the arrows. How it is drawn is in `view`; the pages in the tiles are those of
//! `windows::page`.

mod home;
mod view;

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::{Cx, Drag, El, Key, KeyEvent, Phase, ScrollPos, TextEdit, Tx};
use serde_json::json;
use snowkite_core::protocol::{ClientMessage, Dashboard, DashboardTile, Mod, Preferences};
use snowkite_core::rules::dashboard_grid::{DASHBOARD_GAP, TileBox, add_tile, cells_of, column_width, grid_height, move_tile, remove_tile, resize_tile, stacked, tile_box};
use snowkite_core::rules::dashboards::{DASHBOARD_COLUMNS, DASHBOARD_ROW, MAX_DASHBOARD_NAME, MAX_DASHBOARDS};
use snowkite_core::rules::js;
use snowkite_core::state::desk::{self, View};
use snowkite_core::state::layout::out::MOD_HEAD;
use snowkite_core::state::store::Connection;
use snowkite_core::state::teams::writer::Step;
use snowkite_core::state::teams::{self, NEW_DASHBOARD};
use snowkite_core::state::{Change, store};
use snowkite_core::words::t;

use super::windows;
use crate::screens::shared::marks::can_set;
use crate::{MAIN, Place, Snowkite, keys};

/// Under this width the grid becomes one column, tiles one under the other, not moved by hand.
const NARROW: f64 = 640.0;
/// How far a press on a title goes before it carries the tile.
const CARRY_AFTER: f64 = 4.0;
/// Rows left free under the lowest tile while one is carried, to drop it there.
const SPARE_ROWS: f64 = 6.0;
/// The title of a tile, its line included, and the edges around both.
const HEAD: f64 = 40.0;
const EDGES: f64 = 2.0;
/// `MAX_MOD_REQUEST`, shared/mods.ts.
const MAX_REQUEST: usize = 2000;
/// How often how long ago is written again.
const AGO_EVERY: f64 = 60_000.0;
/// The place of a page in a tile (`windows::page`).
const TILE: &str = "tile";
/// The dashboard shown last, under the page's key.
const CHOSEN: &str = "dashboard";

/// A tile held by its title, or by its corner (`resize`).
struct Held {
    of: String,
    resize: bool,
    start: DashboardTile,
    /// how far the dashboard was scrolled at the press
    scroll: f64,
    dx: f64,
    dy: f64,
    /// false while the press may still be a click
    started: bool,
}

/// What a dialog asks before it is done.
enum Asked {
    Remove(String),
    Trash(String),
}

#[derive(Default)]
pub struct Dashboards {
    /// what was asked of the server and not told back yet, the last one shown
    sent: Vec<Vec<Dashboard>>,
    /// how wide the grid is, once laid out
    width: f64,
    /// how far it is scrolled, and how much of it shows
    scroll: f64,
    tall: f64,
    held: Option<Held>,
    /// the dashboard being named
    naming: Option<String>,
    name: TextEdit,
    /// what is described for a new one, and for the one shown to change
    request: TextEdit,
    change: TextEdit,
    /// its tiles are being put in order: each can be taken off
    arranging: bool,
    /// the tile of the one the pointer or the keyboard is on, among them all: its controls show
    pointed: Option<String>,
    /// it takes the whole window
    full: bool,
    /// the ready-made one that waits for its mods
    starting: Option<String>,
    asked: Option<Asked>,
    /// the mods with something new the pointer has not come over yet
    fresh: BTreeSet<String>,
    now: f64,
}

/// The time, in milliseconds since 1970.
fn clock() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
}

fn all(app: &Snowkite) -> &[Dashboard] {
    let saved = || app.state.store.preferences().and_then(|preferences| preferences.dashboards.as_deref()).unwrap_or_default();
    app.dashboards.sent.last().map_or_else(saved, Vec::as_slice)
}

/// The one open; none shows them all. The one left open is found again, from the rail and at the next start.
fn current(app: &Snowkite) -> Option<&Dashboard> {
    let chosen = app.state.desk.kept(CHOSEN).and_then(|kept| kept.as_str());
    all(app).iter().find(|each| Some(each.id.as_str()) == chosen)
}

fn find<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Mod> {
    app.state.mods().iter().find(|each| each.id == id)
}

/// The tiles of the dashboard shown. A mod deleted since it was put there is left out, the others close up.
fn known(app: &Snowkite) -> Vec<DashboardTile> {
    current(app).map(|shown| shown.tiles.iter().filter(|tile| find(app, &tile.r#mod).is_some()).cloned().collect()).unwrap_or_default()
}

/// A linked device shows the dashboards as they are: making and arranging them is the computer's.
fn edits(app: &Snowkite) -> bool {
    can_set(&app.state.store, "dashboards")
}

fn on_screen(app: &Snowkite) -> bool {
    let ui = app.state.desk.ui();
    ui.view == View::Dashboards && ui.mod_page.is_none() && !ui.settings_open
}

fn narrow(app: &Snowkite) -> bool {
    app.dashboards.width > 0.0 && app.dashboards.width < NARROW
}

// ---- what is changed

/// Asks for these dashboards, shown until the server tells them back. False when it cannot leave: the reason is said,
/// and what there was stays.
fn save(app: &mut Snowkite, next: Vec<Dashboard>, tx: &mut Tx) -> bool {
    let preferences = Box::new(Preferences { dashboards: Some(next.clone()), ..Preferences::default() });
    let left = app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences }));
    if left {
        app.dashboards.sent.push(next);
    }
    left
}

fn choose(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    (app.dashboards.naming, app.dashboards.arranging) = (None, false);
    app.act(tx, |desk| desk.keep(CHOSEN, json!(id)));
}

/// Shows them all.
fn leave(app: &mut Snowkite, tx: &mut Tx) {
    app.dashboards.full = false;
    choose(app, "", tx);
    app.act(tx, |desk| desk.open_mod_settings(None));
}

/// Another dashboard, shown at once.
fn make(app: &mut Snowkite, name: String, tiles: Vec<DashboardTile>, tx: &mut Tx) -> Option<String> {
    let id = format!("d{:x}", clock() as u64);
    let mut next = all(app).to_vec();
    next.push(Dashboard { id: id.clone(), name, tiles });
    save(app, next, tx).then(|| {
        choose(app, &id, tx);
        id
    })
}

/// Changes the dashboard `id` with `edit`.
fn alter(app: &mut Snowkite, id: &str, edit: impl FnOnce(&mut Dashboard), tx: &mut Tx) -> bool {
    let mut next = all(app).to_vec();
    let Some(one) = next.iter_mut().find(|each| each.id == id) else { return false };
    edit(one);
    save(app, next, tx)
}

/// Lays the dashboard shown out so.
fn lay(app: &mut Snowkite, tiles: Vec<DashboardTile>, tx: &mut Tx) -> bool {
    let Some(id) = current(app).map(|shown| shown.id.clone()) else { return false };
    alter(app, &id, |shown| shown.tiles = tiles, tx)
}

fn create(app: &mut Snowkite, tx: &mut Tx) {
    let name = (t().mods.dashboards.new_name)((all(app).len() + 1) as f64);
    if let Some(id) = make(app, name, vec![], tx) {
        rename(app, &id, tx);
    }
}

/// Opens the field of the name of `id`, what it has selected.
fn rename(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(name) = all(app).iter().find(|each| each.id == id).map(|each| each.name.clone()) else { return };
    if !edits(app) {
        return;
    }
    choose(app, id, tx);
    (app.dashboards.naming, app.dashboards.arranging) = (Some(id.to_owned()), true);
    app.dashboards.name = TextEdit::new(&name);
    (app.dashboards.name.anchor, app.dashboards.name.focus) = (0, name.len());
    tx.focus_when_shown("dash-name", false);
}

/// The name typed is kept, unless nothing is left of it.
fn named(app: &mut Snowkite, tx: &mut Tx) {
    let Some(id) = app.dashboards.naming.take() else { return };
    let name = js::trim(&app.dashboards.name.text).to_owned();
    if !name.is_empty() && all(app).iter().any(|each| each.id == id && each.name != name) {
        alter(app, &id, |one| one.name = name, tx);
    }
}

fn remove(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let next = all(app).iter().filter(|each| each.id != id).cloned().collect();
    let shown = current(app).is_some_and(|shown| shown.id == id);
    if save(app, next, tx) && shown {
        leave(app, tx);
    }
}

/// The columns and rows a mod takes at its own size.
fn cells_for(app: &Snowkite, of: &Mod) -> (f64, f64) {
    let width = if app.dashboards.width > 0.0 { app.dashboards.width.max(NARROW) } else { 1200.0 };
    (cells_of(of.width as f64, column_width(width)), cells_of(of.height as f64 + MOD_HEAD, DASHBOARD_ROW as f64))
}

fn add(app: &mut Snowkite, id: &str, tx: &mut Tx) -> bool {
    let tiles = known(app);
    let Some((w, h)) = find(app, id).map(|of| cells_for(app, of)) else { return false };
    tiles.iter().any(|tile| tile.r#mod == id) || lay(app, add_tile(&tiles, id, w, h), tx)
}

fn take_off(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let tiles = remove_tile(&known(app), id);
    lay(app, tiles, tx);
}

/// Where the tile before this one is, in reading order; none for the first.
fn place_before(app: &Snowkite, id: &str) -> Option<(u64, u64)> {
    let mut tiles = known(app);
    tiles.sort_by_key(|tile| (tile.y, tile.x));
    let at = tiles.iter().position(|tile| tile.r#mod == id)?;
    tiles.get(at.checked_sub(1)?).map(|tile| (tile.x, tile.y))
}

fn move_before(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if let Some((x, y)) = place_before(app, id) {
        let tiles = move_tile(&known(app), id, x as f64, y as f64);
        lay(app, tiles, tx);
    }
}

/// The mod asked for here is there: it takes its place.
fn place_made(app: &mut Snowkite, tx: &mut Tx) {
    let Some(id) = app.state.desk.ui().made_here.clone().filter(|id| on_screen(app) && find(app, id).is_some()) else { return };
    if current(app).is_none() || add(app, &id, tx) {
        app.act(tx, |desk| desk.placed_here());
    }
}

/// What an agent was asked to make here is opened once it is there.
fn open_made(app: &mut Snowkite, tx: &mut Tx) {
    let writer = app.state.teams.writer(NEW_DASHBOARD).filter(|writer| writer.step == Step::Done);
    if let Some(id) = writer.and_then(|writer| writer.made.clone()).filter(|_| on_screen(app) && current(app).is_none()) {
        choose(app, &id, tx);
    }
}

/// Whether a dashboard takes the whole window.
pub fn fills(app: &Snowkite) -> bool {
    app.dashboards.full && on_screen(app) && current(app).is_some()
}

// ---- a tile moved or resized

/// The grid as it is drawn.
struct Scene {
    narrow: bool,
    /// in one order whatever the layout, with where each is drawn
    tiles: Vec<(String, TileBox)>,
    /// the tile that follows the pointer, and where it would land
    carried: Option<(String, TileBox)>,
    height: f64,
}

/// Where the tile held would land, once it is carried.
fn landing(app: &Snowkite, known: &[DashboardTile]) -> Option<Vec<DashboardTile>> {
    let held = app.dashboards.held.as_ref().filter(|held| held.started && !narrow(app) && known.iter().any(|tile| tile.r#mod == held.of))?;
    let column = column_width(app.dashboards.width);
    let (dx, dy) = held.travel(app.dashboards.scroll);
    let row = DASHBOARD_ROW as f64;
    if held.resize {
        let from = tile_box(&held.start, column);
        return Some(resize_tile(known, &held.of, cells_of(from.width + dx, column), cells_of(from.height + dy, row)));
    }
    let to = |start: u64, by: f64, step: f64| start as f64 + js::round(by / (step + DASHBOARD_GAP));
    Some(move_tile(known, &held.of, to(held.start.x, dx, column), to(held.start.y, dy, row)))
}

impl Held {
    /// The pointer's travel since the press, the dashboard's scroll since then counted in.
    fn travel(&self, scroll: f64) -> (f64, f64) {
        (self.dx, self.dy + scroll - self.scroll)
    }

    /// Where the tile is drawn: moved by the pointer from where it was, or stretched by it from its corner.
    fn drawn(&self, scroll: f64, column: f64) -> TileBox {
        let from = tile_box(&self.start, column);
        let (dx, dy) = self.travel(scroll);
        if !self.resize {
            return TileBox { left: from.left + dx, top: from.top + dy, ..from };
        }
        let sized = |w, h| tile_box(&DashboardTile { w, h, ..DashboardTile::default() }, column);
        let (least, most) = (sized(2, 3), sized(DASHBOARD_COLUMNS - self.start.x.min(DASHBOARD_COLUMNS - 1), 1));
        TileBox { width: (from.width + dx).min(most.width).max(least.width), height: (from.height + dy).max(least.height), ..from }
    }
}

fn scene(app: &Snowkite) -> Scene {
    let me = &app.dashboards;
    let (known, narrow) = (known(app), narrow(app));
    let column = column_width(me.width);
    let landing = landing(app, &known);
    let layout = landing.as_ref().unwrap_or(&known);
    let mut tiles: Vec<(String, TileBox)> = vec![];
    let mut height = grid_height(layout, if landing.is_some() { SPARE_ROWS } else { 0.0 });
    if narrow {
        let mut stack = stacked(&known);
        stack.sort_by_key(|tile| tile.y);
        let mut top = 0.0;
        for tile in stack {
            // as tall as its content, for a swipe over it to scroll the dashboard
            let fit = find(app, &tile.r#mod).filter(|of| !of.draft).and_then(|of| windows::shown(app, TILE, &of.id, None).fit);
            let own = tile_box(&tile, column);
            let height = fit.map_or(own.height, |fit| fit + HEAD + EDGES);
            tiles.push((tile.r#mod, TileBox { left: 0.0, top, width: me.width, height }));
            top += height + DASHBOARD_GAP;
        }
        height = (top - DASHBOARD_GAP).max(0.0);
    } else {
        tiles.extend(layout.iter().map(|tile| (tile.r#mod.clone(), tile_box(tile, column))));
    }
    let mut carried = None;
    if let Some(held) = me.held.as_ref().filter(|_| landing.is_some())
        && let Some((id, at)) = tiles.iter_mut().find(|(id, _)| *id == held.of)
    {
        carried = Some((id.clone(), *at));
        *at = held.drawn(me.scroll, column);
    }
    tiles.sort_by(|a, b| a.0.cmp(&b.0));
    Scene { narrow, tiles, carried, height }
}

impl Scene {
    /// Whether this tile is in the part of the grid that shows.
    fn shows(&self, app: &Snowkite, id: &str) -> bool {
        let (from, to) = (app.dashboards.scroll, app.dashboards.scroll + app.dashboards.tall);
        self.tiles.iter().any(|(of, at)| of == id && at.top < to && at.top + at.height > from)
    }
}

/// A title held, or a corner.
fn hold(app: &mut Snowkite, id: &str, resize: bool, drag: &Drag, tx: &mut Tx) {
    if drag.phase == Phase::Down {
        let start = known(app).into_iter().find(|tile| tile.r#mod == id).filter(|_| !narrow(app) && edits(app));
        let scroll = app.dashboards.scroll;
        app.dashboards.held = start.map(|start| Held { of: id.to_owned(), resize, start, scroll, dx: 0.0, dy: 0.0, started: resize });
        return;
    }
    let scroll = app.dashboards.scroll;
    let Some(held) = app.dashboards.held.as_mut().filter(|held| held.of == id) else { return };
    (held.dx, held.dy) = (drag.dx.into(), drag.dy.into());
    let (dx, dy) = held.travel(scroll);
    held.started |= dx.hypot(dy) >= CARRY_AFTER;
    if drag.phase != Phase::Up {
        return;
    }
    let known = known(app);
    let next = landing(app, &known).filter(|next| !drag.cancelled() && *next != known);
    app.dashboards.held = None;
    if let Some(next) = next {
        lay(app, next, tx);
    }
}

/// The arrows on a title move the tile, with Shift they resize it: to the next place that changes something, since what
/// has nothing over it falls back up. True for a key that is one of them.
fn nudge(app: &mut Snowkite, id: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    let (dx, dy) = match event.key {
        Key::Left => (-1.0, 0.0),
        Key::Right => (1.0, 0.0),
        Key::Up => (0.0, -1.0),
        Key::Down => (0.0, 1.0),
        _ => return false,
    };
    let known = known(app);
    let Some(tile) = known.iter().find(|tile| tile.r#mod == id).filter(|_| !narrow(app) && edits(app) && app.dashboards.held.is_none()) else { return false };
    let (x, y, w, h) = (tile.x as f64, tile.y as f64, tile.w as f64, tile.h as f64);
    let lowest = known.iter().map(|tile| tile.y + tile.h).max().unwrap_or(0);
    let next = if event.mods.shift {
        Some(resize_tile(&known, id, w + dx, h + dy)).filter(|next| *next != known)
    } else {
        let mut tried = (1..=lowest.max(1)).map(|by| move_tile(&known, id, x + dx * by as f64, y + dy * by as f64));
        tried.find(|next| *next != known)
    };
    if let Some(next) = next {
        lay(app, next, tx);
        tx.scroll_into_view(format!("tile-{id}-head"));
    }
    true
}

/// The dashboard scrolled, or changed size. It is drawn again only when that shows: a tile is held, or one came into
/// sight, whose page then asks for its place in the window.
fn scrolled(app: &mut Snowkite, at: ScrollPos, tx: &mut Tx) {
    let scene = scene(app);
    let shown = |app: &Snowkite| scene.tiles.iter().map(|(id, _)| scene.shows(app, id)).collect::<Vec<_>>();
    let before = shown(app);
    (app.dashboards.scroll, app.dashboards.tall) = (at.offset[1].into(), at.viewport[1].into());
    if before == shown(app) && app.dashboards.held.is_none() {
        tx.live_only();
    }
}

/// Escape closes the settings of a mod, then gives the window back.
fn escapes(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key != Key::Escape || tx.window_key().is_some_and(|key| key != MAIN) || !on_screen(app) || app.menus.is_open() || keys::dialog(app) {
        return false;
    }
    if app.state.desk.ui().mod_settings.is_none() {
        return std::mem::take(&mut app.dashboards.full);
    }
    let closes = !windows::takes_escape(app);
    if closes {
        app.act(tx, |desk| desk.open_mod_settings(None));
    }
    closes
}

impl Place for Dashboards {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        view::page(app, cx)
    }

    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let main = cx.window_key().is_none_or(|key| key == MAIN);
        if main && on_screen(app) { view::question(app, cx) } else { None }
    }

    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        escapes(app, event, tx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Store(store::Change::Preferences) => {
                let saved = app.state.store.preferences().and_then(|preferences| preferences.dashboards.as_ref());
                let sent = &mut app.dashboards.sent;
                // an answer to what was asked before the last one: what is shown is ahead of it
                match sent.iter().rposition(|each| Some(each) == saved) {
                    Some(at) if at + 1 < sent.len() => drop(sent.drain(..=at)),
                    _ => sent.clear(),
                }
            }
            // what left just before the link broke may never have arrived: what the server has is shown
            Change::Store(store::Change::Server) if app.state.store.connection() == Connection::Live => app.dashboards.sent.clear(),
            _ => {}
        }
        if matches!(change, Change::Store(store::Change::Mods) | Change::Desk(desk::Change::Mods | desk::Change::Pages)) {
            place_made(app, tx);
            home::started(app, tx);
        }
        if matches!(change, Change::Teams(teams::Change::Writer(key)) if key == NEW_DASHBOARD) {
            open_made(app, tx);
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        if tx.window_key().is_some_and(|key| key != MAIN) {
            return false;
        }
        if !on_screen(app) {
            let me = &mut app.dashboards;
            // what was described stays
            (me.held, me.naming, me.asked, me.arranging, me.full) = (None, None, None, false, false);
            me.fresh.clear();
            return false;
        }
        let tiles = known(app);
        let mods: Vec<&Mod> = tiles.iter().filter_map(|tile| find(app, &tile.r#mod)).collect();
        // shown, a mod counts as seen at once: its dot stays until the pointer comes over it
        let mut fresh = app.dashboards.fresh.clone();
        fresh.retain(|id| tiles.iter().any(|tile| tile.r#mod == *id));
        fresh.extend(mods.iter().filter(|of| of.unread).map(|of| of.id.clone()));
        let dated = mods.iter().any(|of| of.data_at.is_some());
        let me = &mut app.dashboards;
        let mut changed = fresh != me.fresh;
        me.fresh = fresh;
        if dated {
            let now = clock();
            if now - me.now >= AGO_EVERY {
                (me.now, changed) = (now, true);
            }
            tx.wake_after(Duration::from_secs_f64((me.now + AGO_EVERY - now).clamp(0.0, AGO_EVERY) / 1000.0));
        }
        changed
    }
}
