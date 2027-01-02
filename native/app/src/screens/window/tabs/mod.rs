//! The sessions open as tabs (`src/command/OpenTabs.tsx`): the bar of a window, and those closed lately.
//!
//! What it shows is worked out in `plan`; the rules of the tabs are `snowkite_core::state::tabs`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use rune::{Cursor, Cx, DragPayload, El, Key, KeyEvent, PayloadDragOutcome, PayloadHover, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use serde_json::json;
use snowkite_core::protocol::ClientMessage;
use snowkite_core::rules::js;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::rules::shortcuts::{KeyNames, ShortcutAction, combo_keys, resolve_shortcuts};
use snowkite_core::state::desk::{self, NewSessionDraft, TeamView, ToastKind};
use snowkite_core::state::list::labels::status_label;
use snowkite_core::state::list::queue::is_working;
use snowkite_core::state::list::status::most_telling;
use snowkite_core::state::store::drafts::run_draft;
use snowkite_core::state::{Change, tabs as rules};
use snowkite_core::words::t;

use self::plan::{Face, Plan, Section, face, find};
use crate::kit::buttons::icon_button;
use crate::kit::digits;
use crate::kit::fields::Field;
use crate::kit::shown::scrolling_name;
use crate::screens::menus::{Item, MenuItems, context_menu, menu_under};
use crate::screens::shared::marks::status_mark;
use crate::screens::window::session::{last_there, machine_words};
use crate::screens::window::stack::asking;
use crate::screens::{notices, questions};
use crate::theme::{Theme, sizes};
use crate::{MAIN, Place, Snowkite, icons};

mod menu;
mod plan;
mod strip;
#[cfg(test)]
mod tests;

pub use self::strip::{STRIP, in_strip, in_window, strip};

/// How high the bar is, and a tab in it.
pub const HEIGHT: f32 = sizes::HEIGHT;
const TAB: f32 = sizes::HEIGHT;
const RADIUS: f32 = sizes::RADIUS_MD;
/// The widest the tab of a page is.
const MAX_PAGE: f32 = 190.0;
/// The bar that has the pages only, among those of the sessions shown.
const PAGES: &str = "pages";
/// How wide the list of the tabs is.
const LIST: f32 = 300.0;
/// How long after the press that showed a tab another one renames it, in milliseconds.
const DOUBLE_CLICK: f64 = 500.0;
/// The most letters of a name.
const NAME_MAX: usize = 40;

/// What the bars keep.
#[derive(Default)]
pub struct TabBar {
    /// how wide each bar is, by the session its window shows
    rooms: HashMap<String, f64>,
    /// how wide one was last: another tab shown has a bar of its own, which starts from there
    last: f64,
    /// where each tab was last laid out, in its window: left and right
    places: RefCell<HashMap<String, (f32, f32)>>,
    /// the tab carried by hand
    carried: Option<String>,
    over: Option<Spot>,
    /// the tab a press just showed, and when: its bar is another one, where Rune counts the presses afresh
    just_shown: Option<(String, f64)>,
    /// the tab being renamed, and what is typed
    rename: Option<Box<(String, TextEdit)>>,
    /// the text of a name field that is closing: Rune asks for it once more
    blank: Box<TextEdit>,
    /// the tab the pointer is on, whose cross is seen
    lit: Option<String>,
}

/// Where the tab carried would land.
#[derive(Clone, PartialEq)]
struct Spot {
    /// the bar under the pointer, by the session its window shows
    bar: String,
    /// beside this tab; none: after them all
    tab: Option<String>,
    after: bool,
}

/// A tab carried: its session, or its page.
struct Carried(String);

impl TabBar {
    fn room(&self, session: &str) -> f64 {
        self.rooms.get(session).copied().unwrap_or(self.last)
    }

    fn light(&mut self, tab: &str, on: bool) {
        if on {
            self.lit = Some(tab.to_owned());
        } else if self.lit.as_deref() == Some(tab) {
            self.lit = None;
        }
    }
}

impl Place for TabBar {
    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::WentOn(id)) => {
                focus_session(app, id, tx);
                notices::went_on(app, id);
            }
            Change::Desk(desk::Change::Shown) => {
                let shown = app.state.desk.shown();
                app.tab_bar.rooms.retain(|id, _| id == PAGES || shown.contains(id));
            }
            Change::Desk(desk::Change::Tabs) => {
                // a tab gone is no longer renamed, nor a place to land
                let (tabs, pages) = (app.state.desk.tabs(), &app.state.desk.ui().page_tabs);
                app.tab_bar.places.borrow_mut().retain(|id, _| tabs.group_of(id).is_some() || pages.contains(id));
                app.tab_bar.rename = app.tab_bar.rename.take().filter(|named| tabs.group_of(&named.0).is_some());
            }
            _ => {}
        }
    }

    /// The next session waiting comes a moment after an answer, when the settings say so.
    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        if tx.window_key().is_some_and(|key| key != MAIN) {
            return false;
        }
        let Some(at) = app.state.desk.go_on_at() else { return false };
        let now = notices::wall_now();
        if now < at {
            tx.wake_after(Duration::from_secs_f64((at - now) / 1000.0));
            return false;
        }
        let effects = app.state.go_on(now, tx.text_focused());
        app.apply(effects, tx);
        true
    }
}

/// The keyboard goes to a session just shown: to the question it asks, else to its message box.
pub fn focus_session(app: &Snowkite, id: &str, tx: &mut Tx) {
    let Some(session) = find(app, id) else { return };
    let asks = |session: &&snowkite_core::protocol::Session| session.permissions.first().is_some_and(|prompt| prompt.questions.is_some());
    let runs = &app.state.teams.pipelines().runs;
    let room = session.team.as_ref().filter(|team| app.state.desk.ui().team_view(&team.run_id) == TeamView::Salon && runs.iter().any(|run| run.id == team.run_id));
    let of_room = |each: &&snowkite_core::protocol::Session| match room {
        Some(room) => each.team.as_ref().is_some_and(|team| team.run_id == room.run_id),
        None => each.id == id,
    };
    let scope = format!("s-{}", room.map_or_else(|| id.to_owned(), |room| run_draft(&room.run_id)));
    let field = app.state.sessions().iter().filter(of_room).find(asks).map_or_else(|| "message".to_owned(), |session| questions::key(&session.id));
    tx.focus_when_shown_in(scope, field, false);
}

/// The key of the button of a tab.
fn key_of(id: &str) -> String {
    format!("open-tab-{id}-name")
}

/// The keyboard goes on from a tab, the one shown by default: the bar is another one once another session shows.
fn focus_tab(app: &Snowkite, id: Option<&str>, tx: &mut Tx) {
    if let Some(id) = id.or(app.state.opened()) {
        let page = app.state.desk.ui().page_tabs.iter().any(|page| page == id);
        tx.focus_when_shown(if page { format!("page-tab-{id}-name") } else { key_of(id) }, tx.by_keys());
    }
}

/// The first time a tab of a session at work closes, the user learns that it goes on.
fn close_tabs(app: &mut Snowkite, ids: &[String], tx: &mut Tx) {
    let running = ids.iter().filter_map(|id| find(app, id)).find(|session| is_working(session));
    let told = running.map(|session| (t().focus.open_tabs.goes_on)(display_name(&session.name, session.title.as_deref())));
    let told = told.filter(|_| app.state.desk.kept("tab-close-told").and_then(serde_json::Value::as_bool) != Some(true));
    app.act(tx, |desk| {
        desk.close_tabs(ids);
        if let Some(told) = told {
            desk.keep("tab-close-told", json!(true));
            desk.toast(ToastKind::Info, &told);
        }
    });
}

/// Closes a tab, and the keyboard goes on from the one beside it.
fn close_one(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let order = bar_of(app, id).map(|session| Plan::of(app, &session, false, app.tab_bar.room(&session)).order).unwrap_or_default();
    let next = rules::neighbour(&order, id).filter(|_| !app.state.desk.shown().iter().any(|shown| shown == id));
    close_tabs(app, &[id.to_owned()], tx);
    focus_tab(app, next.as_deref(), tx);
}

/// Closes what is in front: the request being written, the page, else the session. False: nothing but the window is left.
pub fn close_current(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let ui = app.state.desk.ui();
    if ui.sessions_covered() {
        let Some(page) = ui.page_shown().filter(|page| app.state.desk.tabbed() && ui.page_tabs.contains(page)) else { return false };
        app.act(tx, |desk| desk.close_page_tab(&page));
        return true;
    }
    let Some(id) = app.state.opened().map(str::to_owned) else { return false };
    if ui.launcher_open {
        app.act(tx, |desk| desk.close_launcher());
    } else if app.state.desk.tabbed() {
        close_tabs(app, &[id], tx);
    } else {
        app.close(&id, tx);
    }
    if let Some(next) = app.state.opened() {
        focus_session(app, next, tx);
    }
    true
}

/// What a key goes to: the tab of a session or of a page, or a window when the sessions are side by side.
enum Seat {
    Session(String),
    Page(String),
}

/// The sessions then the pages, as they are seen.
fn seats(app: &Snowkite) -> Vec<Seat> {
    let desk = &app.state.desk;
    if !desk.tabbed() {
        return desk.shown().iter().cloned().map(Seat::Session).collect();
    }
    let adding = asking(app).is_some() && !desk.ui().sessions_covered();
    let pages = strip::pages(app);
    let seat = |tab: String| if pages.iter().any(|(page, _)| *page == tab) { Seat::Page(tab) } else { Seat::Session(tab) };
    let line = app.state.opened().map(|bar| line_in_sight(app, bar, &Plan::of(app, bar, adding, app.tab_bar.room(bar)).order)).unwrap_or_default();
    let rest: Vec<String> = pages.iter().map(|(page, _)| page).filter(|page| !line.contains(page)).cloned().collect();
    line.into_iter().chain(rest).map(seat).collect()
}

fn sit(app: &mut Snowkite, seat: &Seat, tx: &mut Tx) {
    match seat {
        Seat::Session(id) => {
            app.show(id, tx);
            app.act(tx, |desk| desk.show_sessions());
            focus_session(app, id, tx);
        }
        Seat::Page(page) => app.act(tx, |desk| desk.show_page_tab(page)),
    }
}

/// Goes to a tab by its place; 9 is the last one, as in a browser.
pub fn go_to(app: &mut Snowkite, place: usize, tx: &mut Tx) {
    let seats = seats(app);
    let seat = if place == 9 { seats.last() } else { seats.get(place - 1) };
    if let Some(seat) = seat {
        sit(app, seat, tx);
    }
}

/// Goes to the tab after the one shown, or before it, and round at the ends. False without another.
pub fn go_beside(app: &mut Snowkite, next: bool, tx: &mut Tx) -> bool {
    let seats = seats(app);
    let (page, opened) = (app.state.desk.ui().page_shown(), app.state.opened());
    let at = seats.iter().position(|seat| match seat {
        Seat::Session(id) => page.is_none() && opened == Some(id),
        Seat::Page(tab) => page.as_ref() == Some(tab),
    });
    let to = match (at, next) {
        (Some(_), _) if seats.len() < 2 => return false,
        (Some(at), true) => (at + 1) % seats.len(),
        (Some(at), false) => (at + seats.len() - 1) % seats.len(),
        (None, _) => 0,
    };
    let Some(seat) = seats.get(to) else { return false };
    sit(app, seat, tx);
    true
}

/// Opens the tab closed last again. False when there is none.
pub fn reopen_last(app: &mut Snowkite, tx: &mut Tx) -> bool {
    if !app.state.desk.tabbed() {
        return false;
    }
    let Some(id) = plan::closed(app).into_iter().next() else { return false };
    app.act(tx, |desk| {
        desk.show_sessions();
        desk.open_tab(&id, true);
    });
    focus_session(app, &id, tx);
    true
}

/// The session shown by the window a tab is in.
fn bar_of(app: &Snowkite, id: &str) -> Option<String> {
    let group = app.state.desk.tabs().group_of(id)?;
    group.iter().find(|tab| app.state.desk.shown().contains(tab)).cloned()
}

/// Goes to a tab. Pressed with the pointer, it hands the keyboard to its session; with the keys, it keeps it.
fn show(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    app.show(id, tx);
    app.act(tx, |desk| desk.show_sessions());
    follow_press(app, id, tx);
}

fn follow_press(app: &Snowkite, id: &str, tx: &mut Tx) {
    if tx.by_keys() { focus_tab(app, Some(id), tx) } else { focus_session(app, id, tx) }
}

/// Its name in a field, in its place; a tab with no room in the bar is shown first.
fn rename(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(session) = find(app, id) else { return };
    let mut edit = TextEdit::new(js::head(display_name(&session.name, session.title.as_deref()), NAME_MAX));
    let end = edit.text.len();
    edit.set_selection(0, end);
    let shown = bar_of(app, id);
    if shown.is_none_or(|bar| !Plan::of(app, &bar, false, app.tab_bar.room(&bar)).order.iter().any(|tab| tab == id)) {
        app.act(tx, |desk| desk.open_tab(id, true));
    }
    app.tab_bar.rename = Some(Box::new((id.to_owned(), edit)));
    tx.focus_when_shown(format!("open-tab-{id}-rename"), false);
}

fn press(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let now = notices::wall_now();
    let again = app.tab_bar.just_shown.take().is_some_and(|(shown, at)| shown == id && now - at < DOUBLE_CLICK);
    if again && !tx.by_keys() {
        press_twice(app, id, tx);
        return;
    }
    if !tx.by_keys() && !app.state.desk.shown().iter().any(|shown| shown == id) {
        app.tab_bar.just_shown = Some((id.to_owned(), now));
    }
    show(app, id, tx);
}

/// A temporary tab pressed twice stays; any other is renamed, but for a pipeline, named in its room.
fn press_twice(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if app.state.desk.tabs().previews.iter().any(|preview| preview == id) {
        app.act(tx, |desk| desk.keep_tab(id));
    } else if !tx.mods().cmd && !tx.mods().ctrl && find(app, id).is_some_and(|session| session.team.is_none()) {
        rename(app, id, tx);
    }
}

/// Sends the name typed; not sent, it is said, and what was typed stays.
fn send_name(app: &mut Snowkite, id: &str, tx: &mut Tx) -> bool {
    let Some(typed) = app.tab_bar.rename.as_ref().filter(|named| named.0 == id).map(|named| js::head(js::trim(&named.1.text), NAME_MAX)) else { return false };
    let same = typed.is_empty() || find(app, id).is_none_or(|session| js::head(display_name(&session.name, session.title.as_deref()), NAME_MAX) == typed);
    let done = same || app.act(tx, |desk| desk.send(&ClientMessage::Rename { session_id: id.to_owned(), name: typed }));
    if done {
        app.tab_bar.rename = None;
    }
    done
}

fn name_field(id: &str, edit: &TextEdit, theme: &Theme) -> El {
    let [edited, sent, left, keys] = [(); 4].map(|()| id.to_owned());
    let field = Field::new(format!("open-tab-{id}-rename"), t().session.detail.new_name, edit)
        .on_edit(move |app: &mut Snowkite| {
            let me = &mut app.tab_bar;
            me.rename.as_mut().filter(|named| named.0 == edited).map_or(&mut *me.blank, |named| &mut named.1)
        })
        .on_submit(move |app: &mut Snowkite, tx: &mut Tx| {
            if send_name(app, &sent, tx) {
                focus_tab(app, Some(&sent), tx);
            }
        })
        .on_blur(move |app: &mut Snowkite, tx: &mut Tx| {
            send_name(app, &left, tx);
        })
        .on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            // during a composition, Escape is its own
            let composing = app.tab_bar.rename.as_ref().is_some_and(|named| named.1.preedit().is_some());
            let leaves = event.key == Key::Escape && !composing;
            if leaves {
                app.tab_bar.rename = None;
                focus_tab(app, Some(&keys), tx);
            }
            leaves
        });
    col().w_full().h(TAB).justify_center().child(field.build(theme))
}

/// The tabs drawn in the bar of `bar`, those of the pages among them: `order`, the sessions there is room for.
fn line_in_sight(app: &Snowkite, bar: &str, order: &[String]) -> Vec<String> {
    let pages = strip::pages(app);
    let drawn = |tab: &String| order.contains(tab) || pages.iter().any(|(page, _)| page == tab);
    app.state.tab_line(shows(bar)).into_iter().filter(drawn).collect()
}

/// The session whose window has this bar; none for the one of the pages.
fn shows(bar: &str) -> Option<&str> {
    Some(bar).filter(|bar| *bar != PAGES)
}

/// Before which tab what is let go at this spot goes; none: last.
fn before_at(app: &Snowkite, spot: &Spot) -> Option<String> {
    let tab = spot.tab.as_ref()?;
    if !spot.after {
        return Some(tab.clone());
    }
    app.state.tab_line(shows(&spot.bar)).into_iter().skip_while(|each| each != tab).nth(1)
}

/// Whether the tab carried can land there. In its own window a session keeps to its section: beside none of another.
fn lands(app: &Snowkite, carried: &str, spot: &Spot) -> bool {
    let sections = app.state.tab_sections(app.state.desk.tabs().group_of(&spot.bar).unwrap_or_default());
    let of = |id: &str| sections.iter().position(|section| section.ids.iter().any(|each| each == id));
    let strays = of(carried).zip(spot.tab.as_deref().and_then(of)).is_some_and(|(own, other)| own != other);
    !strays && app.state.tab_lands(carried, shows(&spot.bar), before_at(app, spot).as_deref())
}

/// Where a tab carried over a bar would land: beside the tab under the pointer, or the nearest one from a gap; last past
/// them all.
fn spot_at(app: &Snowkite, bar: &str, x: f32) -> Spot {
    let places = app.tab_bar.places.borrow();
    let order = if bar == PAGES { vec![] } else { Plan::of(app, bar, false, app.tab_bar.room(bar)).order };
    let order = line_in_sight(app, bar, &order);
    let tabs: Vec<_> = order.iter().filter_map(|id| Some((id, *places.get(id)?))).collect();
    let away = |(left, right): (f32, f32)| (left - x).max(x - right).max(0.0);
    let nearest = tabs.iter().filter(|_| tabs.iter().any(|(_, (_, right))| x <= *right)).min_by(|(_, a), (_, b)| away(*a).total_cmp(&away(*b)));
    let (tab, after) = nearest.map_or((None, false), |(id, (left, right))| (Some((*id).clone()), x > f32::midpoint(*left, *right)));
    Spot { bar: bar.to_owned(), tab, after }
}

fn carry_over(app: &mut Snowkite, bar: &str, hover: &PayloadHover) {
    let spot = hover.point().map(|at| spot_at(app, bar, at.window_x));
    let spot = spot.filter(|spot| hover.downcast_ref::<Carried>().is_some_and(|Carried(id)| lands(app, id, spot)));
    if spot.is_some() || app.tab_bar.over.as_ref().is_some_and(|over| over.bar == bar) {
        app.tab_bar.over = spot;
    }
}

fn let_go(app: &mut Snowkite, bar: &str, carried: &str, x: f32, tx: &mut Tx) {
    let spot = spot_at(app, bar, x);
    if !lands(app, carried, &spot) {
        return;
    }
    let before = before_at(app, &spot);
    app.act(tx, |desk| desk.carry_tab(carried, shows(bar), before.as_deref()));
}

/// Whether what is carried would land after every tab of this bar.
fn past_all(app: &Snowkite, bar: &str) -> bool {
    app.tab_bar.over.as_ref().is_some_and(|over| over.bar == bar && over.tab.is_none())
}

/// The button of a tab, which the pointer carries.
fn carriable(button: El, id: &str) -> El {
    let start = id.to_owned();
    button
        .drag_payload(Carried(id.to_owned()))
        .on_payload_drag_start(move |app: &mut Snowkite, _, _: &mut Tx| app.tab_bar.carried = Some(start.clone()))
        .on_payload_drag_end(|app: &mut Snowkite, _: PayloadDragOutcome, _: &mut Tx| (app.tab_bar.carried, app.tab_bar.over) = (None, None))
}

/// A tab as the one carried sees it: where it is, pale when it is the one, with the line of the drop beside it.
fn with_drop(app: &Snowkite, whole: El, id: &str) -> El {
    let laid = id.to_owned();
    let whole = whole.on_layout_tx(move |app: &mut Snowkite, [left, _, width, _]: [f32; 4], tx: &mut Tx| {
        app.tab_bar.places.borrow_mut().insert(laid.clone(), (left, left + width));
        tx.live_only();
    });
    let whole = if app.tab_bar.carried.as_deref() == Some(id) { whole.opacity(0.35) } else { whole };
    let Some(over) = app.tab_bar.over.as_ref().filter(|over| over.tab.as_deref() == Some(id)) else { return whole };
    let line = drop_line(&app.look.theme);
    whole.child(if over.after { line.pin(None, Some(3.0), Some(-2.0), None) } else { line.pin(Some(-2.0), Some(3.0), None, None) })
}

/// The pages of this part of a line, with their names.
fn among<'a>(line: &'a [String], pages: &'a [(String, String)]) -> impl Iterator<Item = &'a (String, String)> {
    line.iter().filter_map(|tab| pages.iter().find(|(page, _)| page == tab))
}

/// The bar of the window that shows `session`, in the place of its title. `adding`: a new session is being asked for in
/// that window, and has a tab of its own. Drawn only while the sessions are in tabs.
pub fn bar(app: &Snowkite, session: &str, adding: bool, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().focus.open_tabs;
    let plan = Plan::of(app, session, adding, app.tab_bar.room(session));
    let sized = session.to_owned();
    let stop = plan.current.as_ref().or(plan.order.first()).map(|id| key_of(id)).unwrap_or_default();
    let mut bar = row()
        .key(format!("open-tabs-{session}"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(HEIGHT)
        .gap(2.0)
        .items_center()
        .focus_group()
        // showing a tab reads it, which would take it out of what waits: Enter does
        .no_focus_follows()
        .focus_group_active(stop)
        .on_layout(move |app: &mut Snowkite, [_, _, width, _]: [f32; 4]| {
            // a width of 0 is a window out of sight
            if width > 0.0 {
                app.tab_bar.last = f64::from(width);
                app.tab_bar.rooms.insert(sized.clone(), f64::from(width));
            }
        });
    let line = line_in_sight(app, session, &plan.order);
    let pages = strip::pages(app);
    let mut gap: f32 = 0.0;
    for section in &plan.sections {
        let Some(tray) = tray(app, &plan, section, &line, &pages, cx) else { continue };
        bar = bar.child(tray.ml(gap));
        gap = 2.0;
    }
    if !plan.hidden.is_empty() {
        bar = bar.child(more(session, &plan, theme));
    }
    if strip::in_strip(app) {
        let last = line.iter().rposition(|tab| plan.order.contains(tab)).map_or(0, |at| at + 1);
        bar = bar.children(among(&line[last..], &pages).map(|(tab, name)| strip::page_tab(app, tab, name, cx)).collect::<Vec<_>>());
    }
    if past_all(app, session) {
        bar = bar.child(drop_line(theme));
    }
    if adding {
        bar = bar.child(new_tab(theme));
    } else {
        let plus = icon_button(format!("open-tabs-add-{session}"), t().focus.new_session, icons::plus()).help((words.add)(&shortcut(app, ShortcutAction::NewSession)));
        let plus = plus.on_press(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_new_session(Some(NewSessionDraft::default()))));
        bar = bar.child(plus.build(theme).focus_group_item(false));
    }
    bar.children(closed_button(app, session))
}

/// Over a window while a tab is carried: where its bar takes it. It is drawn last, over what takes the files dropped
/// anywhere in the window. `left`: what the bar leaves before it.
pub fn landing(app: &Snowkite, session: &str, left: f32) -> Option<El> {
    app.tab_bar.carried.as_ref().filter(|_| app.state.desk.tabbed())?;
    let (hovered, dropped) = (session.to_owned(), session.to_owned());
    let place = el().key(format!("tab-landing-{session}")).absolute(0.0, 0.0).w(left + app.tab_bar.room(session) as f32 + 8.0).h(HEIGHT + 20.0).a11y_hidden();
    let place = place.accepts_payload(|_: &Snowkite, payload: &DragPayload| payload.downcast_ref::<Carried>().is_some());
    let place = place.on_payload_hover(move |app: &mut Snowkite, hover: &PayloadHover, _: &mut Tx| carry_over(app, &hovered, hover));
    Some(place.on_payload_drop(move |app: &mut Snowkite, payload: &DragPayload, at, tx: &mut Tx| {
        if let Some(Carried(id)) = payload.downcast_ref::<Carried>() {
            let_go(app, &dropped, id, at.window_x, tx);
        }
    }))
}

/// The tabs closed lately, under the new session when none is open; none while the sessions are in windows.
pub fn closed(app: &Snowkite, _: &mut Cx<Snowkite>) -> Option<El> {
    closed_button(app, "none").filter(|_| app.state.desk.tabbed())
}

/// The keys of an action, as the user set them.
fn shortcut(app: &Snowkite, action: ShortcutAction) -> String {
    let own = app.state.store.preferences().and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default();
    let mac = cfg!(target_os = "macos");
    let platform = snowkite_core::help::platform::modifier;
    let names = KeyNames { r#mod: platform(mac).into(), alt: snowkite_core::help::platform::option(mac).into(), shift: snowkite_core::help::platform::shift(mac).into(), mac };
    let keys = resolve_shortcuts(&own).get(action.as_str()).map(|combo| combo_keys(combo, &names)).unwrap_or_default();
    keys.join(if mac { "" } else { "+" })
}

/// The state of several tabs that says the most.
fn together(key: &str, tabs: &[&Face], theme: &Theme) -> Option<El> {
    let status = most_telling(tabs.iter().map(|tab| tab.status))?;
    Some(status_mark(key, Some(status), status_label(status), theme))
}

fn drop_line(theme: &Theme) -> El {
    el().w(2.0).h(20.0).radius(1.0).fill(theme.colors.text).inert().a11y_hidden()
}

fn tray_ground() -> El {
    row().h(HEIGHT).gap(2.0).items_center()
}

fn tab_ground(theme: &Theme, shown: bool) -> El {
    let c = &theme.colors;
    let ground = row().h(TAB).items_center().radius(RADIUS).hover_group();
    if shown { ground.fill(c.tint_2) } else { ground.hover_fill(c.tint_1) }
}

/// The name of a tab, keyed `key`: too long for its room, it fades at its end, and runs to it while `lit`.
fn running_name(key: &str, words: &str, shown: bool, lit: bool, slanted: bool, theme: &Theme, cx: &Cx<Snowkite>) -> El {
    let c = &theme.colors;
    let font = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(20.0);
    let ink = if shown {
        c.text
    } else if lit {
        c.text_secondary
    } else {
        c.text_muted
    };
    scrolling_name(key, words, if slanted { font.italic() } else { font }, ink, lit, cx).w_fit().grow(1.0).min_w(0.0)
}

/// The tabs of a section, and its name, which folds them.
fn tray(app: &Snowkite, plan: &Plan, section: &Section, line: &[String], pages: &[(String, String)], cx: &mut Cx<Snowkite>) -> Option<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().focus.open_tabs;
    let inside = plan.in_bar(section);
    if inside.is_empty() && !section.folded {
        return None;
    }
    let own = |tab: &String| pages.iter().any(|(page, _)| page == tab);
    let led = |id: &str| {
        let at = line.iter().position(|tab| tab == id).unwrap_or_default();
        let first = line[..at].iter().rposition(|tab| !own(tab)).map_or(0, |last| last + 1);
        among(&line[first..at], pages)
    };
    let of_pages: f64 = inside.iter().flat_map(|face| led(&face.id)).map(|(_, name)| strip::page_width(name)).sum();
    let mut tray = tray_ground().key(format!("tab-tray-{}", section.key)).shrink().min_w((plan.least(section) + of_pages) as f32);
    if let Some(called) = &section.name {
        let away: Vec<&Face> = section.tabs.iter().filter(|tab| !plan.order.contains(&tab.id)).collect();
        let chevron = if section.folded { icons::chevron_right() } else { icons::chevron_down() };
        let small = |size: f32, words: String| text(words).font(TextStyle::new(size, sizes::MEDIUM)).color(c.text_muted).group_color(c.text);
        let mut face = row()
            .key(format!("tab-section-{}", section.key))
            .h(TAB)
            .min_w(40.0)
            .shrink()
            .px(6.0)
            .gap(4.0)
            .items_center()
            .radius(RADIUS)
            .hover_group()
            .hover_fill(c.tint_1)
            .cursor(Cursor::Pointer)
            .focus_ring(2.0, -2.0, c.focus)
            .help(if section.folded { (words.unfold)(called) } else { (words.fold)(called) })
            .child(icons::sized(chevron, sizes::ICON_XS).color(c.text_muted).group_color(c.text))
            .child(small(sizes::TEXT_XS, called.clone()).truncate().shrink().min_w(0.0).max_w(140.0));
        let mut said = called.clone();
        if section.folded && !away.is_empty() {
            face = face.child(digits(small(sizes::TEXT_2XS, away.len().to_string()))).children(together(&format!("tab-section-{}-state", section.key), &away, theme));
            said = format!("{said}, {}", away.len());
        }
        let folded = section.key.clone();
        let button = headless::Button::new(face).label(said).on_press(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.fold_tabs(&folded)));
        tray = tray.child(button.build().expanded(!section.folded).focus_group_item(false).on_double_press(|_: &mut Snowkite, _: &mut Tx| {}));
    }
    if inside.is_empty() {
        return Some(tray);
    }
    let list = row()
        .role("tablist")
        .label(section.name.clone().unwrap_or_else(|| words.label.to_owned()))
        .shrink_by(40_000.0)
        .min_w((plan.least_tabs(section) + of_pages) as f32)
        .gap(2.0)
        .items_center();
    let mut tabs = vec![];
    for face in inside {
        tabs.extend(led(&face.id).map(|(page, name)| strip::page_tab(app, page, name, cx)));
        tabs.push(tab(app, plan, face, cx));
    }
    Some(tray.child(list.children(tabs)))
}

/// What a tab says to who does not see it: its name, its state, its computer, what is left in it.
fn said(app: &Snowkite, face: &Face, now: i64) -> (Vec<String>, Option<String>) {
    let words = &t().focus.open_tabs;
    let session = find(app, &face.id);
    let format = app.state.store.preferences().and_then(|preferences| preferences.time_format.as_ref());
    let machine =
        session.and_then(|session| app.state.store.machine(session.machine.as_deref()?)).map(|machine| machine_words(&machine.listed, last_there(&machine.listed, now, format)));
    let parts = [Some(face.name.clone()), face.status.map(|_| face.state.clone()), machine, face.draft.then(|| words.draft.to_owned())];
    (parts.into_iter().flatten().collect(), face.preview.then(|| words.preview.to_owned()))
}

fn tab(app: &Snowkite, plan: &Plan, face: &Face, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().focus.open_tabs;
    let id = &face.id;
    let shown = plan.current.as_ref() == Some(id);
    let ground = tab_ground(theme, shown)
        .min_w(plan.needed(face) as f32)
        .max_w(plan::MAX_TAB as f32)
        // the one shown gives way last, and the names of the sections after every tab
        .shrink_by(if shown { 1000.0 } else { 40_000.0 });
    if let Some(named) = app.tab_bar.rename.as_ref().filter(|named| named.0 == *id) {
        return ground.key(format!("open-tab-{id}")).child(name_field(id, &named.1, theme));
    }
    let lit = app.tab_bar.lit.as_ref() == Some(id);
    let (parts, preview) = said(app, face, cx.unix_ms());
    let label: Vec<String> = parts.into_iter().chain(preview).collect();
    let mut body = row().key(key_of(id)).w_full().h_full().min_w(0.0).pl(10.0).pr(if shown || lit { 27.0 } else { 10.0 }).gap(7.0).items_center().radius(RADIUS);
    body = body.cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
    body = body.children(face.status.map(|status| status_mark(&format!("open-tab-{id}-state"), Some(status), &face.state, theme)));
    body = body.child(running_name(&format!("open-tab-{id}-words"), &face.name, shown, lit, face.preview, theme, cx));
    if face.draft {
        let pencil = icons::sized(icons::pencil(), sizes::ICON_XS).color(c.text_muted);
        body = body.child(el().key(format!("open-tab-{id}-draft")).ml(4.0).role("img").label(words.draft).child(pencil));
    }
    let [pressed, twice, keys] = [(); 3].map(|()| id.clone());
    let button = headless::Button::new(body).label(label.join(", ")).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        if tx.mods().cmd || tx.mods().ctrl {
            app.act(tx, |desk| desk.toggle_open(&pressed));
        } else {
            press(app, &pressed, tx);
        }
    });
    let button =
        button.build().role("tab").a11y_selected(shown).shortcut_hint("Delete").on_double_press(move |app: &mut Snowkite, tx: &mut Tx| press_twice(app, &twice, tx)).chain_on_key(
            move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
                let closes = event.key == Key::Delete && event.mods == rune::Mods::default();
                if closes {
                    close_one(app, &keys, tx);
                }
                closes
            },
        );

    let wheel = id.clone();
    let whole = ground
        .child(carriable(button, id))
        .child(cross(id, &face.name, shown || lit, theme))
        .on_middle_press(move |app: &mut Snowkite, tx: &mut Tx| close_tabs(app, std::slice::from_ref(&wheel), tx));
    let whole = with_drop(app, whole, id);
    let pointed = id.clone();
    let whole = whole.on_hover_change(move |app: &mut Snowkite, on, _| app.tab_bar.light(&pointed, on));
    let menu = id.clone();
    context_menu(format!("open-tab-{id}"), whole, move |app| menu::of(app, &menu))
}

fn cross(id: &str, called: &str, seen: bool, theme: &Theme) -> El {
    let closed = id.to_owned();
    cross_button(&format!("open-tab-{id}"), called, seen, theme, move |app: &mut Snowkite, tx: &mut Tx| close_one(app, &closed, tx))
}

/// What closes the tab keyed `tab`, at its end: whole when it is `seen`, its name having left it the room.
fn cross_button(tab: &str, called: &str, seen: bool, theme: &Theme, close: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    let c = &theme.colors;
    let words = &t().focus.open_tabs;
    let icon = icons::sized(icons::close(), sizes::ICON_XS).color(c.text_secondary).group_color(c.text);
    let body = row().key(format!("{tab}-close")).size(18.0, 18.0).center().radius(5.0).hover_group().cursor(Cursor::Pointer).hover_fill(c.tint_4).help(words.close);
    let body = if seen { body.child(icon) } else { body.child(icon).opacity(0.0) };
    // Delete does it from the keyboard
    let button = headless::Button::new(body).label((words.close_one)(called)).on_press(close).build();
    button.focusable(false).pin(None, Some((TAB - 18.0) / 2.0), Some(5.0), None)
}

/// The tab of the session being asked for.
fn new_tab(theme: &Theme) -> El {
    let words = &t().focus.open_tabs;
    let called = t().focus.new_session;
    let icon = icons::sized(icons::close(), sizes::ICON_XS).color(theme.colors.text_muted);
    let cross = row().key("open-tab-new-close").size(18.0, 18.0).center().radius(5.0).cursor(Cursor::Pointer).hover_fill(theme.colors.tint_4);
    let cross = cross.focus_ring(2.0, 0.0, theme.colors.focus).help(words.close).child(icon);
    let cross = headless::Button::new(cross).label((words.close_one)(called)).on_press(|app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.close_launcher());
        focus_tab(app, None, tx);
    });
    let tab = tab_ground(theme, true)
        .key("open-tab-new")
        .pl(10.0)
        .pr(5.0)
        .gap(7.0)
        .child(icons::sized(icons::pencil(), sizes::ICON_SM).color(theme.colors.text))
        .child(text(called).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(20.0)).color(theme.colors.text).nowrap())
        .child(cross.build().focus_group_item(false));
    tray_ground().shrink_by(0.0).child(tab)
}

/// A tab in a list: its state, its name, its computer and its folder. Its own menu opens over it.
fn listed(app: &Snowkite, face: &Face, key: String, return_to: &str) -> Item {
    let theme = &app.look.theme;
    let session = find(app, &face.id);
    let machine = session.and_then(|session| app.state.store.machine(session.machine.as_deref()?)).map(|machine| &machine.listed);
    let away = machine.is_some_and(|machine| machine.state == snowkite_core::protocol::MachineState::Offline);
    let folder = session.filter(|_| !away).and_then(|session| session.cwd.split(['/', '\\']).rfind(|part| !part.is_empty()));
    let beside: Vec<&str> = machine.map(|machine| machine.name.as_str()).into_iter().chain(folder).collect();
    let mark = status_mark(&format!("{key}-state"), face.status, &face.state, theme);
    let menu = face.id.clone();
    let state = face.status.map(|_| face.state.clone());
    let said: Vec<String> = [Some(face.name.clone()), state].into_iter().flatten().chain(beside.iter().map(|part| (*part).to_owned())).collect();
    Item::new(face.name.clone()).key(key).mark(mark).said(said.join(", ")).badge(beside.join(" · ")).context(return_to.to_owned(), move |app| menu::of(app, &menu))
}

/// What there is no room for in the bar, behind how many they are.
fn more(session: &str, plan: &Plan, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().focus.open_tabs;
    let hidden: Vec<&Face> = plan.sections.iter().flat_map(|section| &section.tabs).filter(|tab| plan.hidden.contains(&tab.id)).collect();
    let count = hidden.len();
    let label = (words.more)(count as f64);
    let count = digits(text(format!("+{count}")).font(sizes::LABEL)).color(c.text_muted).group_color(c.text);
    let face = row().h(sizes::HEIGHT).px(8.0).gap(6.0).items_center().radius(sizes::RADIUS_MD).hover_group().hover_fill(c.tint_1).cursor(Cursor::Pointer);
    let face = face.focus_ring(2.0, 0.0, c.focus).help(label.clone()).child(count).children(together(&format!("more-tabs-{session}-state"), &hidden, theme));
    let (key, of) = (format!("more-tabs-{session}"), session.to_owned());
    let adding = plan.current.is_none();
    menu_under(key.clone(), headless::Button::new(face).label(label).build().focus_group_item(false), move |app| {
        let words = &t().focus.open_tabs;
        let plan = Plan::of(app, &of, adding, app.tab_bar.room(&of));
        let mut menu = MenuItems::new((words.more)(plan.hidden.len() as f64)).min_width(LIST).max_width(LIST);
        if plan.hidden.is_empty() {
            return menu;
        }
        menu = menu.group_label(words.no_room);
        for section in &plan.sections {
            let tabs: Vec<&Face> = section.tabs.iter().filter(|tab| plan.hidden.contains(&tab.id)).collect();
            if let Some(name) = section.name.as_ref().filter(|_| !tabs.is_empty()) {
                menu = menu.group_label(name.clone());
            }
            for tab in tabs {
                let id = tab.id.clone();
                menu = menu.item(listed(app, tab, format!("more-{id}"), &format!("{key}-trigger")).on_select(move |app: &mut Snowkite, tx| show(app, &id, tx)));
            }
        }
        menu
    })
}

fn closed_button(app: &Snowkite, session: &str) -> Option<El> {
    if plan::closed(app).is_empty() {
        return None;
    }
    let key = format!("closed-tabs-{session}");
    let button = icon_button(key.clone(), t().focus.open_tabs.closed, icons::history()).build(&app.look.theme);
    let list = move |app: &Snowkite| {
        let words = &t().focus.open_tabs;
        let menu = MenuItems::new(words.closed).min_width(LIST).max_width(LIST);
        let ids = plan::closed(app);
        if ids.is_empty() {
            return menu;
        }
        ids.into_iter().fold(menu.group_label(words.closed), |menu, id| {
            let Some(session) = find(app, &id) else { return menu };
            let row = listed(app, &face(app, session, None), format!("closed-{id}"), &format!("{key}-trigger"));
            menu.item(row.on_select(move |app: &mut Snowkite, tx| {
                app.act(tx, |desk| desk.open_tab(&id, true));
                follow_press(app, &id, tx);
            }))
        })
    };
    Some(menu_under(format!("closed-tabs-{session}"), button.focus_group_item(false), list))
}
