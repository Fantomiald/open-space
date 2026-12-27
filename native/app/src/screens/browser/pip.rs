//! A session's browser, or its simulator, floating over the windows, picture in picture: carried by its title bar, resized by its edges and
//! corners (the page keeps its proportions), folded to its title bar. The names above it switch to another browser, of
//! any session with one running. `src/command/BrowserPip.tsx`; where it sits is `snowkite_core::state::layout::pip`.

use std::cell::Cell;

use rune::{Cursor, Cx, Drag, El, Phase, Tx, col, el, row, text};
use serde_json::json;
use snowkite_core::Part;
use snowkite_core::protocol::{BrowserFormat, SimulatorOrientation};
use snowkite_core::rules::simulator::SIMULATOR_LANE;
use snowkite_core::state::desk::{PanelView, PipTarget};
use snowkite_core::state::layout::out::OutTarget;
use snowkite_core::state::layout::pip::{PIP_HEAD, Surface, fit_pip, place_pip, resize_pip, shows_page};
use snowkite_core::state::layout::windows::Edge;
use snowkite_core::state::layout::{DRAG_THRESHOLD, Rect};
use snowkite_core::words::t;

use super::pane::{Lane, format_switch, lane_button, lanes, shown_format};
use super::screen::{Seat, Spot, browser_of, name_of, screen, session_of};
use crate::icons;
use crate::kit::icon_button;
use crate::screens::simulator::view as simulator;
use crate::screens::window::out;
use crate::theme::sizes;
use crate::{MAIN, Snowkite};

/// Under the page's name for it.
const PLACEMENT: &str = "pip-placement";

/// Where the user left it, and folded or not.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Placement {
    rect: Option<Rect>,
    folded: bool,
}

#[derive(Default)]
pub(super) struct Pip {
    /// where it is while it is carried or resized; what is remembered otherwise
    moving: Option<Placement>,
    /// where it was when it was grabbed, and whether it has moved since
    from: Option<(Rect, bool)>,
    /// the name last brought into sight
    named: Option<PipTarget>,
    /// the format its box was made for, while it floats
    fitted: Option<BrowserFormat>,
    /// the session with the keyboard, while its window showed its browser
    left: Option<String>,
    /// the window's size, as last drawn
    window: Cell<(f64, f64)>,
}

/// Whether a session's window shows its browser, with the keyboard or not.
fn shows_browser(app: &Snowkite, session: &str) -> bool {
    // shown alone (`--part picture`), it is the only thing there
    let alone = app.part == Some(Part::Picture) && app.state.opened() == Some(session);
    alone || (app.state.desk.shown().iter().any(|shown| shown == session) && app.state.desk.ui().panel(session) == PanelView::Browser)
}

/// The browser that floats, not the one its session's window shows already, or the simulator.
fn floating(app: &Snowkite) -> Option<&PipTarget> {
    let pip = app.state.desk.ui().pip.as_ref()?;
    (session_of(app, &pip.session_id).is_some() && (is_simulator(pip) || !shows_browser(app, &pip.session_id))).then_some(pip)
}

fn is_simulator(pip: &PipTarget) -> bool {
    pip.lane == SIMULATOR_LANE
}

/// The proportions of what floats: a phone turned is as wide as a computer's page.
fn format_of(app: &Snowkite, pip: &PipTarget) -> BrowserFormat {
    if is_simulator(pip) {
        let turned = app.state.simulators.all().get(&pip.session_id).is_some_and(|simulator| simulator.orientation == SimulatorOrientation::LandscapeLeft);
        return if turned { BrowserFormat::Desktop } else { BrowserFormat::Mobile };
    }
    browser_of(app, &pip.session_id, pip.lane).map_or(BrowserFormat::Desktop, shown_format)
}

fn placement(app: &Snowkite) -> Placement {
    let kept = || {
        let kept = app.state.desk.kept(PLACEMENT)?;
        Some(Placement { rect: serde_json::from_value(kept["box"].clone()).ok(), folded: kept["folded"] == true })
    };
    app.browser.pip.moving.clone().or_else(kept).unwrap_or_default()
}

fn keep(app: &mut Snowkite, placement: &Placement, tx: &mut Tx) {
    app.browser.pip.moving = None;
    let value = json!({ "box": placement.rect, "folded": placement.folded });
    app.act(tx, |desk| desk.keep(PLACEMENT, value));
}

fn surface(app: &Snowkite) -> Surface {
    let (width, height) = app.browser.pip.window.get();
    Surface { width, height, top: None }
}

/// Its box, whole within the window whatever became of it.
fn rect(app: &Snowkite, placement: &Placement, format: &BrowserFormat) -> Rect {
    let surface = surface(app);
    match placement.rect {
        Some(rect) => place_pip(resize_pip(rect, Edge::Se, 0.0, 0.0, format, surface), surface),
        None => fit_pip(None, format, surface),
    }
}

/// After a change: a page of another format changes its box, and the
/// browser of a view just left floats on.
pub(super) fn follow(app: &mut Snowkite, tx: &mut Tx) {
    let focused = app.state.desk.focused().map(str::to_owned);
    let shown = focused.filter(|id| shows_browser(app, id));
    let left = std::mem::replace(&mut app.browser.pip.left, shown);
    if let Some(left) = left {
        float_on(app, &left, tx);
    }
    // the names scroll in a narrow window: the one shown comes into sight
    let pip = floating(app).cloned();
    if app.browser.pip.named != pip {
        if let Some(pip) = &pip {
            tx.scroll_into_view(name_key(&pip.session_id, pip.lane));
        }
        app.browser.pip.named = pip;
    }
    let format = floating(app).map(|pip| format_of(app, pip));
    let fitted = std::mem::replace(&mut app.browser.pip.fitted, format.clone());
    if let (Some(fitted), Some(format)) = (fitted, format)
        && fitted != format
    {
        let mut placement = placement(app);
        placement.rect = Some(fit_pip(Some(rect(app, &placement, &fitted)), &format, surface(app)));
        keep(app, &placement, tx);
    }
}

/// Leaving a session's browser view (for its conversation, another view or another session), its browser floats on.
fn float_on(app: &mut Snowkite, left: &str, tx: &mut Tx) {
    let floats = app.state.store.preferences().and_then(|preferences| preferences.auto_pip).unwrap_or(true);
    let already = app.state.desk.ui().pip.as_ref().is_some_and(|pip| pip.session_id == left);
    if !floats || already || app.state.desk.pip_dismissed(left) || shows_browser(app, left) || session_of(app, left).is_none() {
        return;
    }
    // a browser on a blank page has nothing to show
    let lanes: Vec<u64> = app.state.workspace.browsers.lanes_of(left).into_iter().filter(|lane| shows_page(browser_of(app, left, *lane))).collect();
    let Some(first) = lanes.first().copied() else { return };
    let chosen = app.state.desk.ui().lanes.get(left).copied().unwrap_or(0);
    app.act(tx, |desk| desk.open_pip(left, if lanes.contains(&chosen) { chosen } else { first }));
}

fn fold(app: &mut Snowkite, tx: &mut Tx) {
    let mut placement = placement(app);
    placement.folded = !placement.folded;
    keep(app, &placement, tx);
}

/// Its title bar, or one of its edges, under the pointer.
fn pull(app: &mut Snowkite, edge: Option<Edge>, drag: &mut Drag, tx: &mut Tx) {
    let Some(format) = floating(app).map(|pip| format_of(app, pip)) else { return };
    match drag.phase {
        Phase::Down => app.browser.pip.from = Some((rect(app, &placement(app), &format), false)),
        Phase::Move => {
            let (dx, dy) = (f64::from(drag.dx), f64::from(drag.dy));
            let Some((from, moved)) = app.browser.pip.from else { return };
            if !moved && edge.is_none() && dx.hypot(dy) < DRAG_THRESHOLD {
                return;
            }
            app.browser.pip.from = Some((from, true));
            let surface = surface(app);
            let to = match edge {
                Some(edge) => resize_pip(from, edge, dx, dy, &format, surface),
                None => place_pip(Rect { left: from.left + dx, top: from.top + dy, ..from }, surface),
            };
            app.browser.pip.moving = Some(Placement { rect: Some(to), ..placement(app) });
            tx.instant();
        }
        Phase::Up => {
            let moved = app.browser.pip.from.take().is_some_and(|(_, moved)| moved);
            let placed = app.browser.pip.moving.take();
            // cut short, it goes back to where it was
            if let Some(placed) = placed.filter(|_| moved && !drag.cancelled()) {
                keep(app, &placed, tx);
            }
        }
    }
}

/// The sides and corners, pulled to resize it: invisible, the pointer's shape shows them.
fn handles(width: f32, height: f32) -> Vec<El> {
    let (right, bottom) = (width - 3.0, height - 3.0);
    let edges = [
        ("n", Edge::N, Cursor::ResizeNs, [12.0, -3.0, width - 24.0, 6.0]),
        ("s", Edge::S, Cursor::ResizeNs, [12.0, bottom, width - 24.0, 6.0]),
        ("e", Edge::E, Cursor::ResizeEw, [right, 12.0, 6.0, height - 24.0]),
        ("w", Edge::W, Cursor::ResizeEw, [-3.0, 12.0, 6.0, height - 24.0]),
        ("ne", Edge::Ne, Cursor::ResizeNesw, [width - 11.0, -3.0, 14.0, 14.0]),
        ("nw", Edge::Nw, Cursor::ResizeNwse, [-3.0, -3.0, 14.0, 14.0]),
        ("se", Edge::Se, Cursor::ResizeNwse, [width - 11.0, height - 11.0, 14.0, 14.0]),
        ("sw", Edge::Sw, Cursor::ResizeNesw, [-3.0, height - 11.0, 14.0, 14.0]),
    ];
    let handle = |(name, edge, cursor, [x, y, w, h]): (&str, Edge, Cursor, [f32; 4])| {
        let pulled = move |app: &mut Snowkite, drag: &mut Drag, tx: &mut Tx| pull(app, Some(edge), drag, tx);
        el().key(format!("pip-{name}")).absolute(x, y).size(w, h).cursor(cursor).on_drag(pulled).a11y_hidden()
    };
    edges.into_iter().map(handle).collect()
}

fn name_key(session: &str, lane: u64) -> String {
    format!("pip-lane-{session}-{lane}")
}

/// The names of the browsers there are to show, a session's after a line but for the first.
fn names(app: &Snowkite, pip: &PipTarget) -> El {
    let c = &app.look.theme.colors;
    let mut names = row().key("pip-lanes").role("tablist").label(t().session.browser.pip_lanes).grow(1.0).min_w(0.0).gap(4.0).items_center().scroll_x();
    // those with a browser or a simulator running and the one shown, in the order of the sessions: the names stay in place
    let simulators = app.state.simulators.all();
    let runs = |id: &str| simulators.contains_key(id) || !app.state.workspace.browsers.lanes_of(id).is_empty();
    let sessions = app.state.sessions().iter().filter(|session| session.id == pip.session_id || runs(&session.id));
    for (at, session) in sessions.enumerate() {
        if at > 0 {
            names = names.child(el().key(format!("pip-line-{}", session.id)).size(1.0, 16.0).fill(c.line).a11y_hidden());
        }
        let phone = simulators.get(&session.id).map(|simulator| Lane::of_simulator(t().focus.tabs.simulator, &simulator.name, simulator.act.is_some()));
        for lane in lanes(app, session, true).into_iter().chain(phone) {
            let (id, picked) = (session.id.clone(), lane.lane);
            let shown = session.id == pip.session_id && lane.lane == pip.lane;
            let button = lane_button(app, name_key(&session.id, lane.lane), &lane, shown, move |app, tx| app.act(tx, |desk| desk.open_pip(&id, picked)));
            // a name is pressed, or carries the window once the pointer has gone a little way
            names = names.child(button.on_drag(|app: &mut Snowkite, drag: &mut Drag, tx: &mut Tx| pull(app, None, drag, tx)));
        }
    }
    names
}

fn title_bar() -> El {
    row().w_full().h(PIP_HEAD as f32).px(4.0).gap(4.0).items_center()
}

pub(super) fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    if cx.window_key().is_some_and(|key| key != MAIN) {
        return None;
    }
    let (width, height) = cx.window_size();
    app.browser.pip.window.set((f64::from(width), f64::from(height)));
    let pip = floating(app)?;
    let (theme, words) = (&app.look.theme, &t().session.browser);
    let c = &theme.colors;
    let placement = placement(app);
    let at = rect(app, &placement, &format_of(app, pip));
    let folded = placement.folded;
    let (width, height) = (at.width as f32, if folded { PIP_HEAD as f32 } else { at.height as f32 });

    let button = |key: &str, name: &'static str, icon: El| icon_button(key, name, icon);
    let target = OutTarget::Browser { session_id: pip.session_id.clone(), lane: u8::try_from(pip.lane).unwrap_or_default() };
    let (fold_name, fold_icon) = if folded { (words.unfold, icons::chevron_down()) } else { (words.fold, icons::chevron_up()) };
    let head = title_bar()
        .key("pip-head")
        .cursor(if app.browser.pip.moving.is_some() { Cursor::Grabbing } else { Cursor::Grab })
        .on_drag(|app: &mut Snowkite, drag: &mut Drag, tx: &mut Tx| {
            let still = drag.phase == Phase::Up && !drag.cancelled() && app.browser.pip.from.is_some_and(|(_, moved)| !moved);
            pull(app, None, drag, tx);
            if still && drag.clicks == 2 {
                fold(app, tx);
            }
        })
        .child(names(app, pip))
        .children((!folded && !is_simulator(pip)).then(|| format_switch(app, "pip", &pip.session_id, pip.lane)))
        .child(button("pip-fold", fold_name, fold_icon).on_press(fold).build(theme))
        .child(button("pip-out", t().common.out.pop_out, icons::pop_out()).on_press(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.pop_out(&target))).build(theme))
        .child(button("pip-dock", words.dock, icons::put_back()).on_press(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.dock_pip())).build(theme))
        .child(button("pip-close", words.pip_close, icons::close()).on_press(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.dismiss_pip())).build(theme));
    let radius = sizes::RADIUS_LG;
    let mut window = col().key("pip-window").w_full().h_full().radius(radius).clip_rounded(radius).fill(c.field).child(head);
    if !folded {
        window = window.child(if is_simulator(pip) {
            simulator::stage(app, &pip.session_id, cx)
        } else {
            screen(app, &Spot::new(Seat::Pip, &pip.session_id, pip.lane), [0.0, 0.0, radius, radius], cx)
        });
    }
    let mut floating = el()
        .key("pip")
        .absolute(at.left as f32, at.top as f32)
        .size(width, height)
        .instant_changes()
        .role("region")
        .label(label_of(pip.lane)(name_of(app, &pip.session_id)))
        .radius(radius)
        .child(window)
        // over what it holds: the edge of a window
        .child(el().absolute(0.0, 0.0).w_full().h_full().radius(radius).border(1.0, c.border).a11y_hidden());
    for shadow in &theme.glass {
        floating = floating.box_shadow(*shadow);
    }
    if !folded {
        floating = floating.children(handles(width, height));
    }
    Some(floating)
}

/// What a window that shows this lane is called.
fn label_of(lane: u64) -> fn(&str) -> String {
    if lane == SIMULATOR_LANE { t().session.simulator.pip_label } else { t().session.browser.pip_label }
}

/// A session's browser, or its simulator, alone in a window of its own, which the system carries and resizes.
pub(super) fn alone(app: &Snowkite, session: &str, lane: u64, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let name = name_of(app, session).to_owned();
    let title = text(name.clone()).key("pip-name").font(sizes::STRONG).color(theme.colors.text).truncate().grow(1.0).min_w(0.0).pl(8.0);
    let head = title_bar().window_drag().child(title);
    let phone = lane == SIMULATOR_LANE;
    let head = head.children((!phone).then(|| format_switch(app, "out", session, lane))).child(out::controls(app, cx));
    let page = if phone { simulator::stage(app, session, cx) } else { screen(app, &Spot::new(Seat::Out, session, lane), [0.0; 4], cx) };
    col().key("browser-out").w_full().h_full().role("region").label(label_of(lane)(&name)).fill(theme.colors.field).child(head).child(page)
}
