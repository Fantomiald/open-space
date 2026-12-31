//! The mods' windows over the sessions (`src/command/ModWindows.tsx`): one each, left free, docked in the grid over the
//! slot the stack lays out for it, or on the whole page; and the settings of one (`settings`). They are drawn by the `overlay`, in one tree wherever each one is, so that a page is never loaded again
//! because its window moved. What a page shows and is told is in `page`.

mod look;
mod page;
/// What a headless picture cannot hold, tried on real pages: `examples/mod_hidden.rs`.
#[cfg(all(target_os = "macos", debug_assertions))]
mod proof;
mod settings;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use rune::{Anim, Cursor, Cx, Drag, El, Phase, PointerButton, PointerEvent, Tx, col, el, row, text};
use serde_json::json;
use snowkite_core::protocol::Mod;
use snowkite_core::state::desk::{self, Ui, View};
use snowkite_core::state::layout::docking::{mod_slot, within};
use snowkite_core::state::layout::out::{MOD_HEAD, OutTarget, out_key, parse_out};
use snowkite_core::state::layout::pip::{Surface, place_pip};
use snowkite_core::state::layout::windows::Edge;
use snowkite_core::state::layout::{DRAG_THRESHOLD, Point, Rect, Size};
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::mods::{ModPlacement, WindowSize, mod_box, opening_spots, placement_key, resize_mod};
use snowkite_core::state::{Change, layout, store};
use snowkite_core::words::t;

pub use self::page::{Shown, page, preview, refresh, shown};
pub use self::settings::{cut, picker, settings, takes_escape};
use crate::icons::tools::{Tile, mod_logo};
use crate::kit::shown::skeleton_line;
use crate::kit::{Button, Dialog, Tone, frames, icon_button};
use crate::screens::menus::{Item, MenuItems, context_menu, menu_under};
use crate::screens::mods::{connect, files};
use crate::screens::rail::pin_item;
use crate::screens::shared::marks::can;
use crate::screens::window::{out, stack};
use crate::theme::sizes;
use crate::{MAIN, Place, Snowkite, icons};

/// The place of a page in the window of its mod (`page`).
const WINDOW: &str = "window";
/// What paints over what: the windows left free from here, in the order they were touched, then the one carried.
const FREE: i16 = 10;
const CARRIED: i16 = i16::MAX;

/// A window moved or resized by hand, where the stack does not carry it.
struct Held {
    id: String,
    start: Rect,
    /// none while the press may still be a click
    rect: Option<Rect>,
}

/// A window as last drawn, in its own points, and how large these are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Drawn {
    width: f32,
    height: f32,
    zoom: f32,
}

#[derive(Default)]
pub struct ModWindows {
    pages: page::Pages,
    /// where the mod shown as a page goes, once laid out
    room: Option<Rect>,
    /// each window with mods, by key
    windows: RefCell<BTreeMap<String, Drawn>>,
    held: Option<Held>,
    /// the mods open, in the order they were opened: the state's order is the one they were touched in
    opened: Vec<String>,
    /// the size a window of its own had when it was last asked to be no taller than its content
    fitted: BTreeMap<String, Fitted>,
    /// the height the question about a mod's files takes, by mod: its window grows to show the answers
    asking: BTreeMap<String, f64>,
    form: settings::Form,
    #[cfg(all(target_os = "macos", debug_assertions))]
    proof: Option<proof::Proof>,
}

/// Where a mod is in the main window.
struct Seat<'a> {
    of: &'a Mod,
    rect: Rect,
    how: How,
    order: i16,
    folded: bool,
    /// out of sight, with its page kept
    away: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum How {
    Page,
    Docked,
    Free,
}

fn listed<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Mod> {
    app.state.mods().iter().find(|each| each.id == id)
}

fn placement(app: &Snowkite, id: &str) -> ModPlacement {
    app.state.desk.kept(&placement_key(id)).and_then(|kept| serde_json::from_value(kept.clone()).ok()).unwrap_or_default()
}

fn own_size(of: &Mod) -> Size {
    Size { width: of.width as f64, height: of.height as f64 }
}

/// The question about a mod's files was laid out, this tall.
pub fn asking(app: &mut Snowkite, id: &str, height: f64) {
    app.mod_windows.asking.insert(id.to_owned(), height);
}

/// The window the free ones stay within.
// ponytail: without the aquarium at its foot, not drawn yet: the window ends where it starts
fn surface(app: &Snowkite) -> Surface {
    let drawn = app.mod_windows.windows.borrow().get(MAIN).copied().unwrap_or_default();
    Surface { width: drawn.width.into(), height: drawn.height.into(), top: None }
}

fn docked(ui: &Ui, id: &str) -> bool {
    let slot = mod_slot(id);
    ui.columns.iter().flatten().any(|each| *each == slot)
}

/// The mods of the main window, in one order whatever is on top.
fn seats(app: &Snowkite) -> Vec<Seat<'_>> {
    let ui = app.state.desk.ui();
    if ui.view == View::Dashboards {
        return vec![];
    }
    let shown: Vec<&Mod> = ui.open_mods.iter().filter(|id| !ui.out.contains(&out_key(&OutTarget::Mod { mod_id: (*id).clone() }))).filter_map(|id| listed(app, id)).collect();
    let surface = surface(app);
    // the ones never placed by hand open side by side, in the order they were opened
    let mut unplaced: Vec<&Mod> = shown.iter().copied().filter(|of| !docked(ui, &of.id) && placement(app, &of.id).left.is_none()).collect();
    unplaced.sort_by_key(|of| app.mod_windows.opened.iter().position(|id| *id == of.id).unwrap_or(usize::MAX));
    let spots = opening_spots(&unplaced.iter().map(|of| own_size(of)).collect::<Vec<_>>(), surface);
    let layout = &app.state.layout;
    let mut seats: Vec<Seat> = shown
        .iter()
        .enumerate()
        .map(|(at, of)| {
            let id = of.id.as_str();
            let as_page = ui.mod_page.as_deref() == Some(id);
            let lifted = layout.carried().filter(|(carried, _)| *carried == id).map(|(_, rect)| rect);
            let how = match (as_page, docked(ui, id)) {
                (true, _) => How::Page,
                (_, true) => How::Docked,
                _ => How::Free,
            };
            let placed = placement(app, id);
            // a page over the sessions covers the grid too
            let slot = layout.slots().get(id).copied().filter(|_| !ui.sessions_covered());
            let rect = match how {
                How::Page => app.mod_windows.room,
                How::Docked => lifted.or(slot),
                How::Free => lifted.or_else(|| {
                    let held = app.mod_windows.held.as_ref().filter(|held| held.id == id).and_then(|held| held.rect);
                    let spot = unplaced.iter().position(|each| each.id == id).and_then(|at| spots.get(at)).copied().unwrap_or(Point { x: 0.0, y: 0.0 });
                    let fit = if files::asks(app, of) { app.mod_windows.asking.get(id).copied() } else { page::shown(app, WINDOW, id, None).fit };
                    Some(held.unwrap_or_else(|| mod_box(own_size(of), &placed, spot, surface, fit)))
                }),
            };
            let away = rect.is_none() || ui.settings_open || !as_page && ui.mod_page.is_some() || how == How::Docked && lifted.is_none() && layout.covered();
            let order = match how {
                _ if lifted.is_some() => CARRIED,
                How::Free => FREE.saturating_add(i16::try_from(at).unwrap_or(i16::MAX)),
                _ => 0,
            };
            Seat { of, rect: rect.unwrap_or_default(), how, order, folded: how == How::Free && placed.folded, away }
        })
        .collect();
    seats.sort_by(|a, b| a.of.id.cmp(&b.of.id));
    seats
}

/// What the window of a mod takes on screen: folded, its title bar alone.
fn taken(seat: &Seat) -> Rect {
    if seat.folded { Rect { height: MOD_HEAD + 2.0, ..seat.rect } } else { seat.rect }
}

/// The mod whose window is in front at this point of the main window.
fn front(app: &Snowkite, point: Point) -> Option<String> {
    let under = seats(app).into_iter().filter(|seat| !seat.away && within(taken(seat), point, 0.0));
    under.max_by_key(|seat| seat.order).map(|seat| seat.of.id.clone())
}

fn keep(app: &mut Snowkite, id: &str, placed: &ModPlacement, tx: &mut Tx) {
    app.act(tx, |desk| desk.keep(&placement_key(id), json!(placed)));
}

fn fold(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let mut placed = placement(app, id);
    placed.folded = !placed.folded;
    keep(app, id, &placed, tx);
}

fn close(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let as_page = app.state.desk.ui().mod_page.as_deref() == Some(id);
    app.act(tx, |desk| if as_page { desk.open_mod_page(None) } else { desk.close_mod(id) });
}

/// The window pressed comes over the others. Those it covers hear the press too.
fn raise(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let ui = app.state.desk.ui();
    if ui.mod_page.is_none() && ui.open_mods.last().is_some_and(|last| last != id) {
        app.act(tx, |desk| desk.open_mod(id));
    }
}

/// A side or a corner pulled, or the title bar (no `edge`) where the stack does not carry windows.
fn pull(app: &mut Snowkite, id: &str, edge: Option<Edge>, drag: &Drag, tx: &mut Tx) {
    if drag.phase == Phase::Down {
        let start = seats(app).into_iter().find(|seat| seat.of.id == id && seat.how == How::Free).map(|seat| seat.rect);
        app.mod_windows.held = start.map(|start| Held { id: id.to_owned(), start, rect: None });
        return;
    }
    let (surface, fit) = (surface(app), page::shown(app, WINDOW, id, None).fit);
    let Some(held) = app.mod_windows.held.as_mut().filter(|held| held.id == id) else { return };
    tx.instant();
    let (dx, dy) = (f64::from(drag.dx), f64::from(drag.dy));
    // a press on the title bar goes a little way before it carries the window
    if held.rect.is_some() || (dx, dy) != (0.0, 0.0) && (edge.is_some() || dx.hypot(dy) >= DRAG_THRESHOLD) {
        held.rect = Some(match edge {
            Some(edge) => resize_mod(held.start, edge, dx, dy, surface, fit),
            None => place_pip(Rect { left: held.start.left + dx, top: held.start.top + dy, ..held.start }, surface),
        });
    }
    if drag.phase != Phase::Up {
        return;
    }
    let Some(rect) = app.mod_windows.held.take().and_then(|held| held.rect).filter(|_| !drag.cancelled()) else { return };
    let mut placed = placement(app, id);
    (placed.left, placed.top) = (Some(rect.left), Some(rect.top));
    if edge.is_some() {
        placed.size = Some(WindowSize { width: rect.width, height: rect.height - MOD_HEAD });
    }
    keep(app, id, &placed, tx);
}

/// What the menu of a window offers: its settings, folding it, its place in the rail, taking it out.
fn items(app: &Snowkite, id: &str) -> MenuItems {
    let Some(of) = listed(app, id) else { return MenuItems::new("") };
    let (words, ui) = (&t().mods, app.state.desk.ui());
    let mut menu = MenuItems::new(of.name.clone());
    if can(&app.state.store, "configureMod", None) {
        let id = id.to_owned();
        let open = move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_mod_settings(Some(&id)));
        menu = menu.item(Item::new(words.settings).key("mod-settings").icon(icons::settings()).on_select(open));
    }
    let target = OutTarget::Mod { mod_id: id.to_owned() };
    let is_out = ui.out.contains(&out_key(&target));
    if !is_out && !docked(ui, id) && ui.mod_page.as_deref() != Some(id) {
        let folded = placement(app, id).folded;
        let (name, icon) = if folded { (words.unfold, icons::chevron_down()) } else { (words.fold, icons::chevron_up()) };
        let id = id.to_owned();
        menu = menu.item(Item::new(name).key("mod-fold").icon(icon).on_select(move |app: &mut Snowkite, tx| fold(app, &id, tx)));
    }
    if let Some(pin) = pin_item(app, id) {
        menu = menu.item(pin);
    }
    if !is_out {
        let pop_out = move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.pop_out(&target));
        menu = menu.item(Item::new(t().common.out.pop_out).key("mod-pop-out").icon(icons::pop_out()).on_select(pop_out));
    }
    menu
}

/// The title bar of a mod's window; `ends` are its last buttons.
fn head(app: &Snowkite, of: &Mod, refreshing: bool, ends: El, cx: &mut Cx<Snowkite>) -> El {
    let (words, theme) = (&t().mods, &app.look.theme);
    let (id, key) = (of.id.as_str(), format!("mod-{}", of.id));
    let mut controls = row().gap(sizes::SPACE_1).items_center();
    if !of.draft {
        let named = app.state.teams.automations().triggers.iter().find(|each| Some(&each.id) == of.refresh_trigger.as_ref());
        let help = named.map_or_else(|| (words.reload_title)(of.refresh as f64), |trigger| (words.rerun_title)(&trigger.input.name));
        let again = id.to_owned();
        let reload = icon_button(format!("{key}-reload"), words.reload, icons::refresh()).help(help).busy(refreshing);
        controls = controls.child(reload.on_press(move |app: &mut Snowkite, tx: &mut Tx| page::refresh(app, WINDOW, &again, tx)).build(theme));
    }
    let more = icon_button(format!("{key}-more-trigger"), t().session.detail.more, icons::more()).build(theme);
    let listed = id.to_owned();
    controls = controls.child(menu_under(format!("{key}-more"), more, move |app| items(app, &listed))).child(ends);
    let account = connect::account(app, id, cx);
    let title = frames::page_title(&of.name, theme).min_w(0.0);
    let logo = mod_logo(of.catalog.as_ref().map(|origin| origin.id.as_str()), of.icon.as_str(), of.logo.as_deref(), Tile::Small, theme);
    // its hairline is drawn under it
    let bar = row().w_full().h(MOD_HEAD as f32 - 1.0).pl(sizes::SPACE_3).pr(10.0).gap(10.0).items_center().child(logo);
    let bar = bar.child(if account.is_some() { title.shrink() } else { title.grow(1.0) }).children(account).child(controls);
    let listed = id.to_owned();
    context_menu(format!("{key}-head"), bar, move |app| items(app, &listed))
}

/// What is under the title bar: the page, the choice of its account or of its files before it, or who is writing it.
fn body(app: &Snowkite, of: &Mod, shown: bool, cx: &mut Cx<Snowkite>) -> El {
    if let Some(tool) = connect::lacks(app, of) {
        return connect::choice(app, of, tool);
    }
    if files::asks(app, of) {
        return files::choice(app, of);
    }
    if !of.draft {
        return page::page(app, WINDOW, &of.id, shown, cx);
    }
    let (words, theme) = (&t().mods, &app.look.theme);
    let c = &theme.colors;
    let writer = app.state.sessions().iter().find(|session| session.machine.is_none() && session.cwd == of.folder);
    let title = (words.building)(writer.map(|session| if session.hidden { "Claude" } else { session.name.as_str() }));
    let mut body = col().w_full().px(sizes::SPACE_3).pt(sizes::SPACE_2).pb(sizes::SPACE_3).gap(sizes::SPACE_2).busy(true);
    body = body.child(text(title).font(sizes::STRONG).color(c.text).wrap()).child(text(words.building_text).font(sizes::BODY).color(c.text_muted).wrap());
    body = body.children([0.9, 0.65, 0.78].map(|width| skeleton_line(width, theme)));
    if let Some(session) = writer {
        let id = session.id.clone();
        let show = Button::new(format!("mod-{}-session", of.id), words.show_session).on_press(move |app: &mut Snowkite, tx: &mut Tx| app.show(&id, tx));
        body = body.child(row().pt(sizes::SPACE_1).child(show.build(theme)));
    }
    body
}

fn line(app: &Snowkite) -> El {
    frames::line(&app.look.theme)
}

/// The window of a mod over the main one.
fn seated(app: &Snowkite, seat: &Seat, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let id = seat.of.id.as_str();
    let key = format!("mod-{id}");
    let carried = seat.order == CARRIED || app.mod_windows.held.as_ref().is_some_and(|held| held.id == id && held.rect.is_some());

    let closed = id.to_owned();
    let cross = icon_button(format!("{key}-close"), t().mods.close, icons::close()).on_press(move |app: &mut Snowkite, tx: &mut Tx| close(app, &closed, tx)).build(theme);
    let mut bar = head(app, seat.of, page::shown(app, WINDOW, id, None).refreshing, cross, cx);
    if seat.how != How::Page {
        bar = if stack::movable(app) {
            stack::title_bar(bar, &mod_slot(id))
        } else {
            let id = id.to_owned();
            bar.on_drag(move |app: &mut Snowkite, drag: &mut Drag, tx| pull(app, &id, None, drag, tx))
        };
        bar = bar.cursor(if carried { Cursor::Grabbing } else { Cursor::Grab });
    }
    if seat.how == How::Free {
        let id = id.to_owned();
        bar = bar.on_double_press(move |app: &mut Snowkite, tx: &mut Tx| fold(app, &id, tx));
    }
    let panel = col().key("panel").w_full().padding(1.0);
    // docked, it shares the frame of the sessions
    let joint = (seat.how == How::Docked && !carried).then(|| stack::joint(app, &mod_slot(id))).flatten();
    let mut panel = match joint {
        Some(joint) => joint.dress(panel, c.border),
        None => panel.radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).border(1.0, if seat.how == How::Page { c.border } else { c.line }),
    };
    panel = app.look.flat_pane(panel, &format!("mod-{id}"), theme.page).child(bar);
    if !seat.folded {
        // what is being built is as tall as what is said of it
        panel = if seat.of.draft { panel } else { panel.h_full() };
        panel = panel.child(line(app)).child(body(app, seat.of, !seat.away, cx));
    }
    let shadows = match seat.how {
        _ if carried => theme.overlay.as_slice(),
        How::Free => &theme.glass,
        _ => &[],
    };
    let panel = shadows.iter().fold(panel, |panel, shadow| panel.box_shadow(*shadow));

    let Rect { left, top, width, height } = layout::boxes::whole_pixels(seat.rect);
    let raised = id.to_owned();
    let mut window = el().key(key.clone()).role("region").label((t().mods.window_label)(&seat.of.name)).pin(Some(left as f32), Some(top as f32), None, None).w(width as f32);
    if !seat.folded && !seat.of.draft {
        window = window.h(height as f32);
    }
    // what is only painted lets the pointer through: this keeps it from what is under the window
    let back = el().key("back").a11y_hidden().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).hit().cursor(Cursor::Default);
    window = window
        .paint_order(seat.order)
        .frame_motion(Anim::INSTANT)
        .on_any_press(move |app: &mut Snowkite, _: PointerButton, at: PointerEvent, tx: &mut Tx| {
            let at = at.window();
            if front(app, Point { x: at.x.into(), y: at.y.into() }).as_deref() == Some(&*raised) {
                raise(app, &raised, tx);
            }
        })
        .child(back.on_press(|_: &mut Snowkite, _: &mut Tx| {}).focusable(false))
        .child(panel);
    if seat.how == How::Free && !seat.folded {
        let id = id.to_owned();
        window = window.child(stack::handles(&format!("{key}-edge"), move |app, edge, drag, tx| pull(app, &id, Some(edge), drag, tx)));
    }
    window.hidden(seat.away)
}

/// A mod alone in a window of its own, which it fills: that window carries and resizes it.
pub fn window(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    let Some(of) = listed(app, id) else { return el() };
    let refreshing = page::shown(app, WINDOW, id, cx.window_key()).refreshing;
    let controls = out::controls(app, cx);
    let bar = head(app, of, refreshing, controls, cx).window_drag();
    col().key(format!("mod-{id}")).role("region").label((t().mods.window_label)(&of.name)).w_full().h_full().child(bar).child(line(app)).child(body(app, of, true, cx))
}

/// What a page asked to start, until the user says yes or no.
fn question(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    use snowkite_core::state::workspace::modpage::QuestionKind;

    let (number, name, asked) = page::question(app, cx.window_key())?;
    let (words, theme) = (&t().mods, &app.look.theme);
    let c = &theme.colors;
    let answer = move |yes: bool| move |app: &mut Snowkite, tx: &mut Tx| page::answer_question(app, number, yes, tx);
    let said = if asked.kind == QuestionKind::Trigger { (words.run_text)(name) } else { (words.launch_text)(name) };
    let mut dialog = Dialog::new("mod-ask", &(words.run_question)(&asked.name)).child(text(said).font(sizes::BODY).color(c.text_muted).wrap());
    if !asked.task.is_empty() {
        let task = text(asked.task.clone()).font(sizes::BODY).color(c.text).wrap_anywhere();
        let task = col().key("task").w_full().max_h(192.0).padding(sizes::SPACE_3).radius(sizes::RADIUS_MD).fill(c.tint_1).scroll(rune::ScrollSpec::default()).child(task);
        dialog = dialog.child(task);
    }
    let no = Button::new("mod-ask-no", words.cancel).on_press(answer(false)).build(theme);
    let yes = Button::new("mod-ask-yes", words.run).tone(Tone::Primary).on_press(answer(true)).build(theme).autofocus();
    Some(dialog.actions([no, yes]).on_close(answer(false)).build(theme, cx.window_size()))
}

impl Place for ModWindows {
    /// The room of the mod shown as a page: its window is drawn over it with the others.
    fn view(_: &Snowkite, _: &mut Cx<Snowkite>) -> El {
        el().key("mod-room").w_full().h_full().on_layout_tx(|app: &mut Snowkite, [left, top, width, height], tx| {
            let [left, top, width, height] = [left, top, width, height].map(f64::from);
            app.mod_windows.room = Some(Rect { left, top, width, height }).filter(|room| room.width > 0.0 && room.height > 0.0);
            tx.instant();
        })
    }

    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let (width, height) = cx.window_size();
        let drawn = Drawn { width, height, zoom: app.look.zoom() * cx.system_text_scale() };
        let key = cx.window_key().unwrap_or(MAIN).to_owned();
        app.mod_windows.windows.borrow_mut().insert(key.clone(), drawn);
        let mut over = el().absolute(0.0, 0.0).w_full().h_full();
        if key == MAIN && app.part.is_none() {
            let seats = seats(app);
            over = over.child(el().key("mods").absolute(0.0, 0.0).w_full().h_full().children(seats.iter().map(|seat| seated(app, seat, cx)).collect::<Vec<_>>()));
        }
        page::window_drawn(app, cx.window_key());
        Some(over.children(question(app, cx)))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        page::changed(app, change);
        match change {
            // a mod deleted elsewhere: its window goes
            Change::Store(store::Change::Mods) if app.state.store.connection() == Connection::Live => {
                let gone: Vec<String> = app.state.desk.ui().open_mods.iter().filter(|id| listed(app, id).is_none()).cloned().collect();
                for id in gone {
                    app.act(tx, |desk| desk.close_mod(&id));
                }
            }
            Change::Desk(desk::Change::Dialogs | desk::Change::Pages) => settings::follow(app, tx),
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        #[cfg(all(target_os = "macos", debug_assertions))]
        let driven = proof::step(app, tx);
        #[cfg(not(all(target_os = "macos", debug_assertions)))]
        let driven = false;
        let changed = page::poll(app, tx);
        match tx.window_key().map(str::to_owned) {
            Some(key) if key != MAIN => fit(app, &key, tx),
            _ => note(app, tx),
        }
        driven | changed | app.mod_windows.form.poll(tx)
    }
}

/// Says where the free windows are, for the stack to carry them from there.
fn note(app: &mut Snowkite, tx: &mut Tx) {
    let (open, opened) = (&app.state.desk.ui().open_mods, &mut app.mod_windows.opened);
    opened.retain(|id| open.contains(id));
    opened.extend(open.iter().filter(|id| !opened.contains(id)).cloned().collect::<Vec<_>>());
    let free: BTreeMap<String, Rect> = seats(app).iter().filter(|seat| seat.how == How::Free && !seat.away).map(|seat| (seat.of.id.clone(), taken(seat))).collect();
    if app.mod_windows.held.as_ref().is_some_and(|held| !free.contains_key(&held.id)) {
        app.mod_windows.held = None;
    }
    // the one carried by the stack is told by the stack
    let carried = app.state.layout.carried().map(|(id, _)| id.to_owned());
    let ids: BTreeSet<String> = app.state.layout.floating().keys().chain(free.keys()).filter(|id| Some(*id) != carried.as_ref()).cloned().collect();
    let moved: Vec<String> = ids.into_iter().filter(|id| app.state.layout.floating().get(id) != free.get(id)).collect();
    if moved.is_empty() {
        return;
    }
    let ((), effects) = app.state.edit(|state, effects| moved.iter().for_each(|id| state.layout.note_floating(id, free.get(id).copied(), effects)));
    app.apply(effects, tx);
}

/// The last height asked of a window of its own, from what it was drawn at, and the height it may grow back to.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fitted {
    from: Drawn,
    asked: f32,
    full: f32,
}

/// What to ask of a window of its own drawn as `drawn`, whose content needs `need`: it is never taller than that, and
/// grows back with it while it is at the height asked here, up to `own` (the mod's) or what it was before shrinking.
fn fitting(need: f32, drawn: Drawn, own: f32, last: Option<Fitted>) -> Option<Fitted> {
    let full = match last {
        None => drawn.height.max(own),
        Some(last) if (drawn.height - last.asked).abs() <= 1.0 || drawn == last.from => last.full,
        // the user resized it
        Some(_) => drawn.height,
    };
    let asked = need.min(full);
    let ours = last.is_some_and(|last| (drawn.height - last.asked).abs() <= 1.0);
    let wanted = drawn.height - asked > 1.0 || (ours && asked - drawn.height > 1.0);
    // asked once for each size: the system may refuse to make it so
    (wanted && last.is_none_or(|last| (last.from, last.asked) != (drawn, asked))).then_some(Fitted { from: drawn, asked, full })
}

/// A window of its own is as tall as what the mod has to show, no taller than it opened.
fn fit(app: &mut Snowkite, key: &str, tx: &mut Tx) {
    let Some(OutTarget::Mod { mod_id }) = parse_out(key) else { return };
    let Some(drawn) = app.mod_windows.windows.borrow().get(key).copied() else { return };
    let Some(fit) = page::shown(app, WINDOW, &mod_id, Some(key)).fit else { return };
    let Some(own) = listed(app, &mod_id).map(|of| (of.height as f64 + MOD_HEAD) as f32) else { return };
    let last = app.mod_windows.fitted.get(key).copied();
    if let Some(next) = fitting((MOD_HEAD + fit) as f32, drawn, own, last) {
        app.mod_windows.fitted.insert(key.to_owned(), next);
        tx.resize_window_instant((drawn.width * drawn.zoom, next.asked * drawn.zoom));
    }
}
