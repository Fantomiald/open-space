//! The sessions side by side: each docked in its place of the grid, or floating where it was placed by hand. What goes
//! where is in `snowkite_core::state::layout`; here, the pointer that carries a window, the handles, and what is drawn.
//!
//! The mods docked in the grid draw themselves (`mods::windows`) over the slot kept for them here, published in
//! `state.layout`: a mod is carried, docked and undocked like a session's window.

mod handles;
mod scene;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::collections::BTreeMap;

use rune::{Anim, Color, Cursor, Cx, Drag, El, Phase, PointerButton, PointerEvent, Tx, col, el, row};
use serde_json::{Value, json};
use snowkite_core::state::desk::{self, PanelView};
use snowkite_core::state::layout::docking::{mod_of_slot, mod_slot, within};
use snowkite_core::state::layout::out::MOD_HEAD;
use snowkite_core::state::layout::stack::{FOCUS_TILING as TILING, max_columns};
use snowkite_core::state::layout::windows::{Axis, Edge, Guide, clamp_box, resize_box, snap_resize};
use snowkite_core::state::layout::{Point, Rect, starts_drag};
use snowkite_core::state::{Change, layout};

pub use self::handles::handles;
use self::scene::{Carry, LAUNCHER, Scene, asking, is_docked, to_fractions, wide};
pub use self::scene::{in_a_tab, movable};
use crate::screens::new_session::NewSession;
use crate::screens::window::session::SessionWindow;
use crate::screens::window::tabs;
use crate::theme::sizes;
use crate::{Panel, Place, Snowkite};

/// A window placed by hand lower than this takes the small layout, so that its thread keeps some height.
const COMPACT_BELOW: f64 = 520.0;
/// What paints over what: the floating windows from here, by the order they were touched, then these.
const FLOATING: i16 = 10;
const ZOOMED: i16 = 50;
const ZONE: i16 = 55;
const CARRIED: i16 = 60;
const GUIDE: i16 = 70;
/// How long before Alt is looked at again: nothing says it was let go while the pointer rests.
const ALT_AGAIN: std::time::Duration = std::time::Duration::from_millis(100);

/// A floating window resized by hand, as it is now.
#[derive(Debug, Clone)]
struct Pull {
    id: String,
    start: Rect,
    rect: Rect,
    guides: Vec<Guide>,
}

/// What had the keyboard before a press: the windows under the one pressed hear the press too.
#[derive(Debug)]
struct Before {
    focused: Option<String>,
    panel: PanelView,
}

#[derive(Default)]
pub struct Stack {
    /// where the stack is in the window, once laid out
    area: Option<Rect>,
    /// how big the window was drawn
    window: Cell<(f32, f32)>,
    /// the width the state was told
    told: Option<f32>,
    carry: Option<Carry>,
    pull: Option<Pull>,
    gutter: Option<handles::Pulled>,
    /// Alt is held: a window is taken from anywhere in it
    alt: bool,
    pressed: Option<Before>,
}

impl Stack {
    fn width(&self) -> f64 {
        f64::from(self.window.get().0)
    }

    fn area(&self) -> Rect {
        let (width, height) = self.window.get();
        self.area.unwrap_or(Rect { left: 0.0, top: 0.0, width: f64::from(width), height: f64::from(height) })
    }

    fn carried(&self) -> Option<&Carry> {
        self.carry.as_ref().filter(|carry| carry.pointer.is_some())
    }
}

/// `el` out of the flow, at `rect` on whole pixels: the edges are rounded, so that gaps stay even.
fn placed(el: El, rect: Rect) -> El {
    let Rect { left, top, width, height } = layout::boxes::whole_pixels(rect);
    el.pin(Some(left as f32), Some(top as f32), None, None).w(width as f32).h(height as f32)
}

/// Whether the window of this session is small, several being open or this one placed by hand at a small size: a
/// message field of one line, a tighter head.
pub fn compact(app: &Snowkite, id: &str) -> bool {
    let scene = Scene::of(app);
    if scene.zoomed.as_deref() == Some(id) {
        return false;
    }
    match scene.floating.get(id) {
        Some(rect) => rect.height < COMPACT_BELOW,
        None => scene.count() > 1,
    }
}

/// A window that shares the frame of the grid: the sides it has an edge on, and its rounded corners.
#[derive(Clone, Copy)]
pub struct Joint {
    pub sides: [f32; 4],
    pub corners: [f32; 4],
}

impl Joint {
    fn of([top, right, bottom, left]: [bool; 4]) -> Self {
        let side = |there: bool| if there { sizes::BORDER } else { 0.0 };
        let corner = |a: bool, b: bool| if a && b { sizes::RADIUS_LG } else { 0.0 };
        Self { sides: [side(top), side(right), side(bottom), side(left)], corners: [corner(top, left), corner(top, right), corner(bottom, right), corner(bottom, left)] }
    }

    pub fn dress(self, window: El, edge: Color) -> El {
        window.corners(self.corners).clip_corners(self.corners).border_sides(self.sides, edge)
    }
}

/// How this window (a session's id, or a mod's slot) joins the others in the frame of the grid; none when it is a card of
/// its own, floating or carried.
pub fn joint(app: &Snowkite, id: &str) -> Option<Joint> {
    let scene = Scene::of(app);
    if app.stack.carried().is_some_and(|carry| carry.id == id) || scene.floating.contains_key(id) && scene.zoomed.as_deref() != Some(id) && wide(app) {
        return None;
    }
    let alone = !wide(app) || scene.zoomed.as_deref() == Some(id);
    let edges = if alone { [true; 4] } else { scene.grid.get(id).map_or([true; 4], |rect| scene.edges(*rect)) };
    Some(Joint::of(edges))
}

/// The title bar of a window: held, it carries the window. `id` is a session's, or a mod's slot (`mod_slot`). The
/// buttons and fields in it keep their click.
pub fn title_bar(bar: El, id: &str) -> El {
    let id = id.to_owned();
    bar.on_drag(move |app: &mut Snowkite, held: &mut Drag, tx| carry(app, &id, held, tx))
}

/// The handles around a session's window left free, keyed `key`: the session's id. What else floats has its own rules
/// for its size: `handles`.
pub fn free_handles(key: &str, _: &mut Cx<Snowkite>) -> El {
    let id = key.to_owned();
    handles(&format!("free-{key}"), move |app, edge, held, tx| pull(app, &id, edge, held, tx))
}

/// Where a window is, in the stack: a floating mod says itself where it is.
fn box_of(app: &Snowkite, scene: &Scene, id: &str) -> Option<Rect> {
    scene.rect(id).or_else(|| {
        let rect = app.state.layout.floating().get(mod_of_slot(id)?)?;
        Some(Rect { left: rect.left - scene.area.left, top: rect.top - scene.area.top, ..*rect })
    })
}

fn carry(app: &mut Snowkite, id: &str, drag: &mut Drag, tx: &mut Tx) {
    let hold = match drag.phase {
        Phase::Down => Hold::Taken,
        Phase::Up if drag.cancelled() => Hold::GivenUp,
        Phase::Move => Hold::Moved,
        Phase::Up => Hold::LetGo,
    };
    let [x, y] = drag.window_point().map(f64::from);
    held(app, id, hold, (x, y), tx);
}

/// What the pointer does with a window.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hold {
    Taken,
    Moved,
    LetGo,
    /// Escape, the window behind another, the pointer taken away
    GivenUp,
}

/// `x`, `y`: where the pointer is in the window.
fn held(app: &mut Snowkite, id: &str, hold: Hold, (x, y): (f64, f64), tx: &mut Tx) {
    if hold == Hold::Taken {
        let scene = Scene::of(app);
        let start = box_of(app, &scene, id).filter(|_| movable(app));
        app.stack.carry = start.map(|start| {
            let grab = Point { x: x - scene.area.left - start.left, y: y - scene.area.top - start.top };
            Carry { id: id.to_owned(), start, grab, from: Point { x, y }, pointer: None, loose: false }
        });
        return;
    }
    if hold == Hold::GivenUp {
        app.stack.carry = None;
    }
    let (area, mods) = (app.stack.area(), tx.mods());
    let docked_at = Scene::of(app).docking;
    // none: it was closed, or put away, while it was held
    let Some(carry) = &mut app.stack.carry else {
        tx.animated();
        publish(app, tx);
        return;
    };
    if carry.pointer.is_some() || starts_drag(carry.from, Point { x, y }) {
        carry.pointer = Some(Point { x: x - area.left, y: y - area.top });
        carry.loose = mods.cmd || mods.ctrl;
    }
    // the others glide to the place they would take; the one carried is under the pointer at once
    if hold == Hold::LetGo || Scene::of(app).docking != docked_at {
        tx.animated();
    }
    if hold == Hold::LetGo {
        drop_carried(app, tx);
    }
    publish(app, tx);
}

/// The window carried is let go: docked in a place of the grid, or left floating where it is.
fn drop_carried(app: &mut Snowkite, tx: &mut Tx) {
    let scene = Scene::of(app);
    let Some(Carry { id, start, .. }) = app.stack.carry.take().filter(|carry| carry.pointer.is_some()) else { return };
    let docked = is_docked(app.state.desk.ui(), &id);
    if let Some(to) = scene.docking {
        if docked {
            app.act(tx, |desk| desk.move_window(&id, to));
            return;
        }
        // over a full grid it stays floating where it was let go
        if app.act(tx, |desk| desk.dock_window(&id, Some(to))) {
            return;
        }
    }
    let Some(afloat) = &scene.afloat else { return };
    let Some(of_mod) = mod_of_slot(&id) else {
        let place = to_fractions(afloat.zone.unwrap_or(afloat.rect), scene.size());
        app.act(tx, |desk| desk.place_window(&id, place));
        return;
    };
    // a mod floats on the window, at its size (its title bar aside)
    let key = format!("mod-placement:{of_mod}");
    let mut kept = app.state.desk.kept(&key).filter(|kept| kept.is_object()).cloned().unwrap_or_else(|| json!({ "size": Value::Null, "folded": false }));
    let place = scene.in_window(afloat.rect);
    (kept["left"], kept["top"]) = (json!(place.left.round()), json!(place.top.round()));
    if docked {
        kept["size"] = json!({ "width": start.width, "height": start.height - MOD_HEAD });
    }
    app.act(tx, |desk| {
        desk.keep(&key, kept);
        desk.undock_mod(of_mod);
    });
    let ((), effects) = app.state.edit(|state, effects| state.layout.note_mod_placed(effects));
    app.apply(effects, tx);
}

/// A side or a corner of a floating session's window, pulled.
fn pull(app: &mut Snowkite, id: &str, edge: Edge, held: &mut Drag, tx: &mut Tx) {
    let scene = Scene::of(app);
    if held.phase == Phase::Down {
        app.stack.pull = scene.floating.get(id).filter(|_| movable(app)).map(|&start| Pull { id: id.to_owned(), start, rect: start, guides: vec![] });
        return;
    }
    let Some(pull) = &mut app.stack.pull else { return };
    if (held.dx, held.dy) == (0.0, 0.0) {
        // back where it was taken, or never moved: the magnets have no say
        (pull.rect, pull.guides) = (pull.start, vec![]);
    } else {
        let size = scene.size();
        let pulled = clamp_box(resize_box(pull.start, edge, f64::from(held.dx), f64::from(held.dy)), size);
        let mods = tx.mods();
        (pull.rect, pull.guides) = if mods.cmd || mods.ctrl {
            (pulled, vec![])
        } else {
            let others: Vec<Rect> = scene.grid.iter().chain(&scene.floating).filter(|(other, _)| *other != id).map(|(_, rect)| *rect).collect();
            let snapped = snap_resize(pulled, edge, &others, size);
            (snapped.rect, snapped.guides)
        };
    }
    if held.phase == Phase::Up
        && let Some(pull) = app.stack.pull.take()
    {
        tx.instant();
        if !held.cancelled() && pull.rect != pull.start {
            app.act(tx, |desk| desk.place_window(id, to_fractions(pull.rect, scene.size())));
        }
    }
}

/// Tells the mods where their slots are, and where the one carried is.
fn publish(app: &mut Snowkite, tx: &mut Tx) {
    let scene = Scene::of(app);
    let slots = scene.grid.iter().filter(|_| wide(app)).filter_map(|(id, rect)| Some((mod_of_slot(id)?.to_owned(), scene.in_window(*rect))));
    let slots: BTreeMap<String, Rect> = slots.collect();
    let carried = app.stack.carried().and_then(|carry| {
        let (id, pointer) = (mod_of_slot(&carry.id)?, carry.pointer?);
        let rect = match &scene.afloat {
            Some(afloat) => afloat.rect,
            None => Rect { left: pointer.x - carry.grab.x, top: pointer.y - carry.grab.y, ..*scene.grid.get(&carry.id)? },
        };
        Some((id.to_owned(), scene.in_window(rect)))
    });
    let covered = scene.zoomed.is_some();
    let layout = &app.state.layout;
    if *layout.slots() == slots && layout.carried() == carried.as_ref().map(|(id, rect)| (id.as_str(), *rect)) && layout.covered() == covered {
        return;
    }
    let ((), effects) = app.state.edit(|state, effects| {
        state.layout.publish_slots(slots, effects);
        state.layout.carry(carried, effects);
        state.layout.cover(covered, effects);
    });
    app.apply(effects, tx);
}

/// The window of a session under this point of the stack, the front one; none under a mod's.
fn session_at(app: &Snowkite, point: Point) -> Option<String> {
    let scene = Scene::of(app);
    let ui = app.state.desk.ui();
    let under = |rect: Rect| within(rect, point, 0.0);
    if !wide(app) {
        return app.state.opened().map(str::to_owned);
    }
    if let Some(zoomed) = scene.zoomed {
        return Some(zoomed).filter(|zoomed| zoomed != LAUNCHER);
    }
    let over = Point { x: point.x + scene.area.left, y: point.y + scene.area.top };
    if app.state.layout.floating().iter().any(|(id, rect)| within(*rect, over, 0.0) && !is_docked(ui, &mod_slot(id))) {
        return None;
    }
    let front = ui.free.order.iter().rev().find(|id| scene.floating.get(*id).is_some_and(|rect| under(*rect)));
    let docked = || scene.grid.iter().find(|(_, rect)| under(**rect)).map(|(id, _)| id);
    front.or_else(docked).filter(|id| mod_of_slot(id).is_none() && *id != LAUNCHER).cloned()
}

/// Heard before the windows hear the press.
fn press_starts(app: &mut Snowkite, _: PointerButton, _: PointerEvent, _: &mut Tx) {
    let focused = app.state.opened().map(str::to_owned);
    let panel = focused.as_deref().map(|id| app.state.desk.ui().panel(id)).unwrap_or_default();
    app.stack.pressed = Some(Before { focused, panel });
}

/// Heard after them: only the window in front has the keyboard, and a floating one comes over the others. A window
/// under it heard the press too, and may have taken the keyboard for a moment.
fn press_ends(app: &mut Snowkite, _: PointerButton, at: PointerEvent, tx: &mut Tx) {
    let Some(before) = app.stack.pressed.take() else { return };
    if at.x < 0.0 || at.y < 0.0 || at.x >= at.w || at.y >= at.h {
        return;
    }
    let front = session_at(app, Point { x: f64::from(at.x), y: f64::from(at.y) });
    let Some(id) = front.clone().or_else(|| before.focused.clone()) else { return };
    app.act(tx, |desk| {
        desk.focus(&id);
        if before.focused.as_ref() == Some(&id) {
            desk.set_panel(&id, before.panel);
        }
        if front.is_some() {
            desk.raise_window(&id);
        }
    });
}

impl Stack {
    /// The window of a session, or the launcher, at its place. `alone`: over the whole stack.
    fn slot(app: &Snowkite, scene: &Scene, id: &str, alone: bool, cx: &mut Cx<Snowkite>) -> El {
        let theme = &app.look.theme;
        let (c, me) = (&theme.colors, &app.stack);
        let ui = app.state.desk.ui();
        let carried = me.carried().filter(|carry| carry.id == id);
        let pulled = me.pull.as_ref().filter(|pull| pull.id == id);
        let afloat = scene.afloat.as_ref().filter(|_| carried.is_some());
        let floating = scene.floating.contains_key(id);
        let rect = match (alone, afloat, pulled) {
            (true, ..) => Rect::default(),
            (_, Some(afloat), _) => afloat.rect,
            (_, _, Some(pull)) => pull.rect,
            _ => scene.rect(id).unwrap_or_default(),
        };
        let order = if carried.is_some() {
            CARRIED
        } else if alone {
            ZOOMED
        } else if floating {
            let at = ui.free.order.iter().position(|other| other == id).unwrap_or_default();
            // the zoomed one, the zones and the guides stay over them
            (FLOATING + 1).saturating_add(i16::try_from(at).unwrap_or(i16::MAX)).min(ZOOMED - 1)
        } else {
            0
        };

        let several = scene.count() > 1;
        let active = several && id != LAUNCHER && app.state.opened() == Some(id);
        let inside = if id == LAUNCHER { NewSession::view(app, cx) } else { SessionWindow::of(app, id, cx) };
        let window = col().key("window").w_full().h_full();
        let mut window = if let Some(joint) = if alone { Some(Joint::of([true; 4])) } else { joint(app, id) } {
            joint.dress(window, c.border).child(crate::theme::wallpaper::no_ground())
        } else {
            // over others, its edge shows even when no panel does
            let edge = if active { c.tint_4 } else { c.line };
            let window = window.radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).border(sizes::BORDER, edge);
            theme.raised.iter().fold(app.look.flat_pane(window, &format!("slot-{id}"), theme.page), |window, shadow| window.box_shadow(*shadow))
        };
        window = window.child(inside);
        let slot = if alone { el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)) } else { placed(el(), rect) };
        let mut slot = slot.key(format!("slot-{id}")).paint_order(order).frame_motion(Anim::INSTANT);
        if let Some(carry) = carried {
            window = theme.overlay.iter().fold(window, |window, shadow| window.box_shadow(*shadow)).scale(1.02).scale_motion(Anim::INSTANT);
            if let (None, Some(pointer)) = (afloat, carry.pointer) {
                // docked, it is lifted over the place it would land in
                window = window.offset((pointer.x - carry.grab.x - rect.left) as f32, (pointer.y - carry.grab.y - rect.top) as f32).offset_motion(Anim::INSTANT);
                let place = el().key("place").a11y_hidden().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
                slot = slot.child(place.radius(sizes::RADIUS_LG).border(sizes::BORDER, c.border).border_dash(3.0, 3.0).fill(c.tint_1));
            }
        }
        if floating {
            // what is only painted lets the pointer through: behind what the window holds, this keeps it from the ones under
            let back = el().key("back").a11y_hidden().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).hit().cursor(Cursor::Default);
            slot = slot.child(back.on_press(|_: &mut Snowkite, _: &mut Tx| {}).focusable(false));
        }
        slot = slot.child(window);
        if id == LAUNCHER || id.is_empty() || !movable(app) {
            return slot;
        }
        if floating {
            slot = slot.child(free_handles(id, cx));
        }
        // kept to the end of a drag, even once Alt is let go
        if me.alt || me.carry.as_ref().is_some_and(|carry| carry.id == id) {
            let cover = el().key("take").a11y_hidden().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).paint_order(3);
            slot = slot.child(title_bar(cover, id).cursor(if carried.is_some() { Cursor::Grabbing } else { Cursor::Grab }));
        }
        slot
    }
}

impl Stack {
    /// In tabs, a new session is asked for in the window in use, in a tab of its own: over that window, with its bar.
    fn asked_in(app: &Snowkite, scene: &Scene, id: &str, cx: &mut Cx<Snowkite>) -> El {
        let c = &app.look.theme.colors;
        let bar = row().w_full().h(48.0).pl(8.0).pr(10.0).items_center().child(tabs::bar(app, id, true, cx));
        let bar = col().key("asked-in-bar").w_full().h(49.0).fill(app.look.theme.page).child(bar).child(el().w_full().h(1.0).fill(c.tint_2));
        // the launcher is a card of its own: its top corners and its edge are under the bar
        let launcher = el().pin(Some(-1.0), Some(32.0), Some(-1.0), Some(-1.0)).child(NewSession::view(app, cx));
        let page = el().w_full().h_full().child(launcher).child(bar);
        let joint = joint(app, id).unwrap_or(Joint::of([true; 4]));
        let window = joint.dress(page.fill(app.look.theme.page), c.border);
        placed(el(), scene.rect(id).unwrap_or(Rect { left: 0.0, top: 0.0, ..scene.area })).key(format!("asked-in-{id}")).paint_order(ZOOMED).child(window)
    }
}

impl Place for Stack {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        let me = &app.stack;
        let size = cx.window_size();
        // the state is told by `poll`, which ran before this frame
        if me.window.replace(size) != size
            && let Some(wake) = &app.waker
        {
            wake();
        }
        let scene = Scene::of(app);
        let launcher = scene.zoomed.as_deref() == Some(LAUNCHER) || scene.grid.contains_key(LAUNCHER);
        let mut ids: Vec<&str> = app.state.desk.shown().iter().map(String::as_str).collect();
        // one order whatever the layout: what paints over what is said apart
        ids.sort_unstable();
        if ids.is_empty() && scene.columns.is_empty() && !launcher {
            // with no session shown, an empty one keeps its place
            ids.push("");
        }
        let wide = wide(app);
        let front = if wide { scene.zoomed.as_deref() } else { launcher.then_some(LAUNCHER).or(app.state.opened()) };
        let mut stack = el().key("stack").grow(1.0).min_w(0.0).h_full().on_layout_tx(|app: &mut Snowkite, [left, top, width, height], tx| {
            let [left, top, width, height] = [left, top, width, height].map(f64::from);
            app.stack.area = Some(Rect { left, top, width, height }).filter(|area| area.width > 0.0 && area.height > 0.0);
            tx.instant();
            publish(app, tx);
        });
        let ground = el().key("frame").a11y_hidden().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG);
        stack = stack.child(app.look.flat_pane(ground, "stack-frame", app.look.theme.page).inert());
        for id in ids.into_iter().chain(launcher.then_some(LAUNCHER)) {
            let alone = id.is_empty() || front == Some(id);
            // the others stay as they were left, out of sight
            // (so is what needs a place until the stack has one, at the very first frame)
            let hidden = !alone && (front.is_some() || !wide || me.area.is_none());
            stack = stack.child(Self::slot(app, &scene, id, alone, cx).hidden(hidden || asking(app) == Some(id)));
        }
        if let Some(id) = asking(app) {
            stack = stack.child(Self::asked_in(app, &scene, id, cx));
        }
        if wide && front.is_none() {
            stack = stack.children(handles::hairlines(&scene, app.look.theme.colors.border));
        }
        let carried = me.carried();
        if carried.is_none() && movable(app) {
            stack = stack.children(handles::gutters(app, &scene));
        }

        let theme = &app.look.theme;
        let c = &theme.colors;
        // where the window carried docks: a docked session shows its own place, lifted
        let dock = carried.filter(|carry| scene.docking.is_some() && (mod_of_slot(&carry.id).is_some() || scene.floating.contains_key(&carry.id)));
        let dock = dock.and_then(|carry| scene.grid.get(&carry.id).copied());
        if let Some(zone) = scene.afloat.as_ref().and_then(|afloat| afloat.zone).or(dock) {
            let zone = placed(el(), zone).key("zone").a11y_hidden().paint_order(ZONE).frame_motion(Anim::INSTANT);
            let zone = zone.radius(sizes::RADIUS_LG).border(sizes::BORDER, c.border).fill(c.tint_2);
            stack = stack.child(theme.glass.iter().fold(zone, |zone, shadow| zone.box_shadow(*shadow)).inert());
        }
        let guides = scene.afloat.as_ref().map(|afloat| &afloat.guides).or(me.pull.as_ref().map(|pull| &pull.guides));
        for guide in guides.into_iter().flatten() {
            let along = guide.to - guide.from;
            let (name, rect) = match guide.axis {
                Axis::X => ("x", Rect { left: guide.at, top: guide.from, width: 1.0, height: along }),
                Axis::Y => ("y", Rect { left: guide.from, top: guide.at, width: along, height: 1.0 }),
            };
            stack = stack.child(placed(el(), rect).key(format!("guide-{name}")).a11y_hidden().paint_order(GUIDE).fill(c.accent).frame_motion(Anim::INSTANT).inert());
        }
        // a press is told to the last of the tree first
        stack.on_any_press(press_ends).child(el().key("press").a11y_hidden().size(0.0, 0.0).pin(Some(0.0), Some(0.0), None, None).on_any_press(press_starts))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        if !matches!(change, Change::Desk(desk::Change::Shown | desk::Change::Grid | desk::Change::Dialogs | desk::Change::Mods | desk::Change::Out)) {
            return;
        }
        // what was held was closed, taken out or covered meanwhile: nothing is let go in its name
        let gone = |id: &str| !movable(app) || box_of(app, &Scene::of(app), id).is_none();
        let (carry, pull) = (app.stack.carry.as_ref().is_some_and(|carry| gone(&carry.id)), app.stack.pull.as_ref().is_some_and(|pull| gone(&pull.id)));
        let gutter = app.stack.gutter.as_ref().is_some_and(|gutter| gutter.columns != Scene::of(app).columns || !movable(app));
        if carry {
            app.stack.carry = None;
        }
        if pull {
            app.stack.pull = None;
        }
        if gutter {
            app.stack.gutter = None;
        }
        publish(app, tx);
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        // the windows side by side are in the main one
        if tx.window_key().is_some_and(|key| key != crate::MAIN) {
            return false;
        }
        let width = app.stack.window.get().0;
        let mut changed = false;
        if width > 0.0 && app.stack.told != Some(width) {
            let first = app.stack.told.replace(width).is_none();
            fit(app, f64::from(width), first, tx);
            changed = true;
        }
        let alt = tx.mods().alt;
        if alt {
            tx.wake_after(ALT_AGAIN);
        }
        changed | (std::mem::replace(&mut app.stack.alt, alt) != alt)
    }
}

/// The window is this wide: what no longer fits closes. At the start, what fits stays as it was left.
fn fit(app: &mut Snowkite, width: f64, first: bool, tx: &mut Tx) {
    let ui = app.state.desk.ui();
    let (columns, free, sizes) = (ui.columns.clone(), ui.free.clone(), ui.grid_sizes.clone());
    let fits = columns.len() <= max_columns(width, TILING) && columns.iter().all(|column| column.len() <= TILING.per_column);
    app.act(tx, |desk| {
        desk.resized(width);
        // (before the server speaks there is nothing to put back, and what was left waits for it)
        if first && fits && !columns.is_empty() {
            desk.arrange(columns, Some(free));
            desk.resize_grid(sizes);
        }
    });
}
