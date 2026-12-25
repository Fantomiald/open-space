//! The list of sessions: those in no section, the user's sections, the runs of the triggers, and at the bottom what
//! rests. Only the lines in sight are built.
//!
//! It is one stop of Tab. In it the arrows go from line to line, Left and Right to the buttons of a line, Enter does
//! what a click does, and the menu key opens the menu of the line.

pub mod card;
mod leaving;
mod lines;
mod menus;
mod naming;
mod rows;
mod runs;
mod view;

pub(crate) use runs::face as run_face;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use atrium_core::protocol::{ClientMessage, ListSections, PermissionPrompt, Preferences, Question, Session};
use atrium_core::rules::js;
use atrium_core::rules::list_sections::{Listed, add_section, place_run, place_session, placement_of};
use atrium_core::state::desk::{NewSessionDraft, ToastKind};
use atrium_core::state::list::labels::background_work;
use atrium_core::state::list::list_groups::{Kept, ListSort, list_rank};
use atrium_core::state::list::queue::is_working;
use atrium_core::state::list::status::RunStatuses;
use atrium_core::state::{Change, desk, store};
use atrium_core::words::t;
use rune::{Cx, El, Key, KeyEvent, Mods, Tx};
use serde_json::{Value, json};

use crate::screens::menus::Leaving;
use crate::screens::notices::ask_switch_off;
use crate::{Atrium, Place};
use lines::{Kind, Line, key_of, lines, sections, sort_of, statuses};
use menus::{list_menu, options_menu, section_menu, session_menu};
use naming::{Named, Naming};
use runs::face as face_of_run;

pub const WIDTH: std::ops::RangeInclusive<f32> = 220.0..=480.0;
/// The times of the lines are told again this often.
const AGES: Duration = Duration::from_secs(15);
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
/// The line that shows or hides what rests, among those the arrows go through.
const REST: &str = "list-rest";

/// What the pointer carries: a session (a run by its agent in front), or a section.
#[derive(Debug, Clone, PartialEq)]
pub enum Carried {
    Session(String),
    Section(String),
}

#[derive(Default)]
pub struct Sessions {
    lines: Vec<Line>,
    /// what rests, the latest first
    resting: Vec<String>,
    /// by line, its place among the sessions and how many they are
    places: HashMap<String, (usize, usize)>,
    statuses: RunStatuses,
    /// where each session is in the store's: made with the lines
    at: HashMap<String, usize>,
    /// the server has said its sessions once
    known: bool,
    /// something changed since the lines were made
    stale: bool,
    /// the time the lines tell theirs from, in milliseconds
    now: f64,

    /// the line the keyboard is on, followed when the list moves, and which of its buttons (0: the line itself)
    cursor: Option<String>,
    part: usize,
    /// the arrows were used since the last click: the cursor is shown
    keys: bool,
    focused: bool,
    /// the keyboard was put on the list once, when it first had something in it
    offered: bool,
    /// the sessions just opened and the rank each had, the latest first: they do not jump away under the pointer
    kept: Vec<(String, u8)>,
    /// until then all of them keep their place, the one in front alone afterwards
    settling: Option<f64>,

    pointed: Option<String>,
    carried: Option<Carried>,
    /// the group under what is carried
    over: Option<String>,
    unfolded: HashSet<String>,
    naming: Naming,
    leaving: Option<(String, Leaving)>,
    /// a session with a branch, to ask about once the keyboard is back on the list: the question gives it back there
    switching: Option<String>,
    /// the line whose menu is open, and the one whose rows were asked for since the last frame
    menu_on: Option<String>,
    menu_asked: RefCell<Option<String>>,
    /// what was picked in the menu opens something: the keyboard goes there
    elsewhere: bool,

    /// by line, how many of its tags do not fit and those cut
    fits: HashMap<String, (usize, Vec<String>)>,
    /// the lines in sight
    seen: Range<usize>,
    seen_resting: Range<usize>,
    /// how far down the list is
    scrolled: f32,
    /// while its edge is dragged
    width: Option<f32>,
}

fn kept<'a>(app: &'a Atrium, key: &str) -> Option<&'a Value> {
    app.state.desk.kept(key)
}

fn keep(app: &mut Atrium, key: &str, value: Value, tx: &mut Tx) {
    app.act(tx, |desk| desk.keep(key, value));
    app.sessions.stale = true;
}

fn folded(app: &Atrium) -> Vec<String> {
    let folded = kept(app, "listFolded").and_then(Value::as_array);
    folded.into_iter().flatten().filter_map(|key| key.as_str().map(str::to_owned)).collect()
}

fn sort(app: &Atrium) -> ListSort {
    sort_of(kept(app, "listSort").and_then(Value::as_str).unwrap_or_default())
}

fn rest_shown(app: &Atrium) -> bool {
    kept(app, "listRestShown").and_then(Value::as_bool).unwrap_or(false)
}

/// How wide the list is to be, for the window that gives it its place: what the user chose, else the width it is given.
pub fn width(app: &Atrium) -> Option<f32> {
    app.sessions.width.or_else(|| kept(app, "listWidth").and_then(Value::as_f64).map(|width| (width as f32).clamp(*WIDTH.start(), *WIDTH.end())))
}

fn agents_shown(app: &Atrium) -> bool {
    kept(app, "listAgents").and_then(Value::as_bool).unwrap_or(true)
}

impl Sessions {
    /// The lines the arrows go through, in order.
    fn stops(&self, rest_shown: bool) -> Vec<&str> {
        let lines = self.lines.iter().filter(|line| line.kind != Kind::Empty).map(|line| line.key.as_str());
        let rest = (!self.resting.is_empty()).then_some(REST);
        let resting = self.resting.iter().filter(|_| rest_shown).map(String::as_str);
        lines.chain(rest).chain(resting).collect()
    }

    fn line(&self, key: &str) -> Option<&Line> {
        self.lines.iter().find(|line| line.key == key)
    }
}

fn session<'a>(app: &'a Atrium, id: &str) -> Option<&'a Session> {
    let all = app.state.sessions();
    let at = app.sessions.at.get(id).and_then(|at| all.get(*at));
    at.filter(|session| session.id == id).or_else(|| all.iter().find(|session| session.id == id))
}

/// The key of a button of a line, the first being 1.
fn part_key(line: &str, part: usize) -> String {
    format!("{line}-part-{part}")
}

/// The one question a session asks, when its line can answer it.
fn quick_question(session: &Session) -> Option<(&PermissionPrompt, &Question)> {
    let prompt = session.permissions.first()?;
    let [question] = prompt.questions.as_deref()? else { return None };
    (!question.multi_select && !question.options.is_empty()).then_some((prompt, question))
}

/// How many buttons a line has.
fn parts(app: &Atrium, key: &str) -> usize {
    match app.sessions.line(key).map(|line| (&line.kind, &line.section)) {
        Some((Kind::Title { .. }, section)) => usize::from(section.is_some()),
        Some((Kind::Row { session: id, run: Some(run), .. }, _)) => session(app, id).map_or(0, |front| usize::from(!face_of_run(app, run, front).ready.is_empty())),
        Some((Kind::Row { session: id, run: None, .. }, _)) => session(app, id).map_or(0, |session| {
            let answers = quick_question(session).map_or(0, |(_, question)| question.options.len());
            answers + usize::from(agents_shown(app) && session.subagents.len() > rows::AGENTS_SHOWN)
        }),
        _ => 0,
    }
}

/// The pointer was used: the cursor is where it clicked, unseen.
fn point_at(app: &mut Atrium, key: &str) {
    let list = &mut app.sessions;
    (list.cursor, list.part, list.keys) = (Some(key.to_owned()), 0, false);
}

fn step(app: &mut Atrium, step: isize, tx: &mut Tx) -> bool {
    let stops = app.sessions.stops(rest_shown(app));
    let Some(last) = stops.len().checked_sub(1) else { return true };
    let at = app.sessions.cursor.as_deref().and_then(|cursor| stops.iter().position(|stop| *stop == cursor));
    // above the first line: the buttons of the list's head
    if at == Some(0) && step < 0 {
        return false;
    }
    let next = stops[at.map_or(0, |at| at.saturating_add_signed(step).min(last))].to_owned();
    if next != REST {
        tx.scroll_into_view(&next);
    }
    let list = &mut app.sessions;
    (list.cursor, list.part, list.keys) = (Some(next), 0, true);
    true
}

/// Enter on the cursor: what a click there does.
fn press(app: &mut Atrium, alone: bool, tx: &mut Tx) {
    let Some(cursor) = app.sessions.cursor.clone() else { return };
    let part = app.sessions.part;
    if cursor == REST {
        toggle_rest(app, tx);
        return;
    }
    let Some(line) = app.sessions.line(&cursor).cloned() else {
        if app.sessions.resting.contains(&cursor) {
            open(app, &cursor, alone, tx);
        }
        return;
    };
    match line.kind {
        Kind::Title { .. } => match line.section {
            Some(section) if part == 1 => new_session_in(app, &cursor, &section, tx),
            _ => fold(app, &cursor, tx),
        },
        Kind::Row { session: id, run: Some(run), .. } => {
            let Some(front) = session(app, &id).cloned() else { return };
            let face = face_of_run(app, &run, &front);
            let (known, target, ready) = (face.known, face.target, face.ready);
            match part {
                1 if !ready.is_empty() => give_go(app, &run, &ready, tx),
                _ if known && !alone => open_run(app, &run, &target, tx),
                _ => open(app, &target, alone, tx),
            }
        }
        Kind::Row { session: id, run: None, .. } => {
            let Some(at) = part.checked_sub(1) else { return open(app, &id, alone, tx) };
            let asked = session(app, &id).and_then(quick_question).and_then(|(prompt, question)| {
                let option = question.options.get(at)?;
                Some((prompt.request_id.clone(), option.label.clone()))
            });
            match asked {
                Some((request, label)) => answer(app, &id, &request, &label, tx),
                None => unfold(app, &id),
            }
        }
        Kind::Empty => {}
    }
}

fn key(app: &mut Atrium, event: &KeyEvent, tx: &mut Tx) -> bool {
    if app.sessions.naming.of.is_some() && !app.sessions.focused {
        return false;
    }
    let shifted = event.mods == Mods { shift: true, ..Mods::default() };
    if event.mods != Mods::default() && !(shifted && event.key == Key::Enter) {
        return false;
    }
    match &event.key {
        Key::Down => return step(app, 1, tx),
        Key::Up => return step(app, -1, tx),
        Key::Left => app.sessions.part = app.sessions.part.saturating_sub(1),
        Key::Right => {
            let most = app.sessions.cursor.as_deref().map_or(0, |cursor| parts(app, cursor));
            app.sessions.part = (app.sessions.part + 1).min(most);
        }
        Key::Enter => press(app, shifted, tx),
        Key::Text(text) if text == " " => press(app, false, tx),
        _ => return false,
    }
    app.sessions.keys = true;
    true
}

/// Those that keep their place: the one left too for the time of a double click, the list would move between the two.
fn kept_now(app: &Atrium) -> Vec<(String, u8)> {
    let (list, opened) = (&app.sessions, app.state.opened());
    list.kept.iter().filter(|(id, _)| list.settling.is_some() || Some(id.as_str()) == opened).cloned().collect()
}

fn open(app: &mut Atrium, id: &str, alone: bool, tx: &mut Tx) {
    if app.state.opened() != Some(id) {
        let rank = session(app, id).map(|session| list_rank(session, app.state.store.seen(), Some(&app.sessions.statuses)));
        if let Some(rank) = rank {
            let mut kept = kept_now(app);
            kept.retain(|(each, _)| each != id);
            kept.insert(0, (id.to_owned(), rank));
            app.sessions.kept = kept;
            app.sessions.settling = Some(now() + DOUBLE_CLICK.as_millis() as f64);
            tx.wake_after(DOUBLE_CLICK);
        }
    }
    if alone {
        app.act(tx, |desk| desk.show_alone(id));
    } else {
        app.show(id, tx);
    }
}

/// A press on a session: held with Cmd or Ctrl in tabs, it goes to a window of its own.
fn pressed(app: &mut Atrium, id: &str, alone: bool, tx: &mut Tx) {
    if app.state.desk.tabbed() && (tx.mods().cmd || tx.mods().ctrl) {
        app.act(tx, |desk| desk.toggle_open(id));
    } else {
        open(app, id, alone, tx);
    }
}

/// A double press keeps the tab the first one opened.
fn keep_tab(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let tab = app.state.desk.tabs().tab_for(app.state.sessions(), id);
    app.act(tx, |desk| desk.keep_tab(&tab));
}

fn open_run(app: &mut Atrium, run: &str, target: &str, tx: &mut Tx) {
    app.act(tx, |desk| desk.team_tab(run, target, None, target));
}

fn give_go(app: &mut Atrium, run: &str, members: &[String], tx: &mut Tx) {
    for member in members {
        let (_, effects) = app.state.edit(|state, effects| state.teams.approve_member(&state.store, run, member, "", true, effects));
        app.apply(effects, tx);
    }
}

fn answer(app: &mut Atrium, id: &str, request: &str, label: &str, tx: &mut Tx) {
    // the question may have changed since its buttons were drawn
    let question = session(app, id).and_then(quick_question).filter(|(prompt, _)| prompt.request_id == request);
    let Some(question) = question.map(|(_, question)| question.question.clone()) else { return };
    app.act(tx, |desk| desk.answer_questions(id, request, [(question, label.to_owned())].into(), now()));
    app.sessions.part = 0;
}

fn unfold(app: &mut Atrium, id: &str) {
    if !app.sessions.unfolded.remove(id) {
        app.sessions.unfolded.insert(id.to_owned());
    }
}

fn fold(app: &mut Atrium, group: &str, tx: &mut Tx) {
    let mut folded = folded(app);
    let before = folded.len();
    folded.retain(|key| key != group);
    if folded.len() == before {
        folded.push(group.to_owned());
    }
    keep(app, "listFolded", json!(folded), tx);
}

fn toggle_rest(app: &mut Atrium, tx: &mut Tx) {
    let shown = !rest_shown(app);
    keep(app, "listRestShown", json!(shown), tx);
}

/// Asks for the sections to become `next`. True when there was nothing to change; false when it could not be sent,
/// which was said.
fn send_sections(app: &mut Atrium, current: &ListSections, next: ListSections, tx: &mut Tx) -> bool {
    if &next == current {
        return true;
    }
    let preferences = Preferences { list_sections: Some(next), ..Preferences::default() };
    app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences: Box::new(preferences) }))
}

/// Puts a session, or the whole run it is in, in a section (none: in no section).
fn file(app: &mut Atrium, id: &str, section: Option<&str>, tx: &mut Tx) {
    let current = sections(app);
    let Some(moved) = session(app, id) else { return };
    let (next, held) = if let Some(team) = &moved.team {
        let members: Vec<String> =
            app.state.sessions().iter().filter(|each| each.team.as_ref().is_some_and(|each| each.run_id == team.run_id)).map(|each| each.id.clone()).collect();
        (place_run(&current, &team.run_id, &members, section), None)
    } else {
        let next = place_session(&current, id, section);
        let by_tag = app.state.store.preferences().and_then(|preferences| preferences.sections_by_tag).unwrap_or(true);
        let holder = placement_of(&next, Listed { id, run_id: None, tags: moved.tags.as_deref().unwrap_or_default() }, by_tag)
            .and_then(|holder| next.sections.iter().find(|each| each.id == holder))
            .filter(|holder| Some(holder.id.as_str()) != section)
            .map(|holder| (t().session.list.held_by_tag)(&holder.name));
        (next, holder)
    };
    if send_sections(app, &current, next, tx)
        && let Some(held) = held
    {
        app.act(tx, |desk| desk.toast(ToastKind::Info, &held));
    }
}

fn new_section(app: &mut Atrium, tx: &mut Tx) {
    let current = sections(app);
    let id = js::random_id(16);
    let next = add_section(&current, &id, t().session.list.new_section);
    if next != current && send_sections(app, &current, next, tx) {
        app.act(tx, |desk| desk.name_section(Some(&id)));
    }
}

fn new_session(app: &mut Atrium, section: Option<&str>, tx: &mut Tx) {
    let draft = NewSessionDraft { section: section.map(str::to_owned), ..NewSessionDraft::default() };
    app.act(tx, |desk| desk.open_new_session(Some(draft)));
}

fn new_session_in(app: &mut Atrium, group: &str, section: &str, tx: &mut Tx) {
    if folded(app).iter().any(|key| key == group) {
        fold(app, group, tx);
    }
    new_session(app, Some(section), tx);
}

/// Puts to sleep every session of a section but those at work or waiting for the user.
fn rest_all(app: &mut Atrium, group: &str, tx: &mut Tx) {
    // the lines of a folded section are not made: its sessions are asked for again
    let statuses = statuses(app);
    let ids: Vec<String> = lines(app, &statuses, &[], sort(app), &[])
        .0
        .into_iter()
        .filter(|line| line.group == group)
        .filter_map(|line| match line.kind {
            Kind::Row { session, run: None, .. } => Some(session),
            _ => None,
        })
        .collect();
    for id in ids {
        let Some(session) = session(app, &id) else { continue };
        if !session.permissions.is_empty() || is_working(session) || !background_work(session).is_empty() {
            continue;
        }
        if !app.act(tx, |desk| desk.send(&ClientMessage::Rest { session_id: id.clone() })) {
            return;
        }
        if app.state.desk.shown().contains(&id) {
            app.close(&id, tx);
        }
    }
}

fn now() -> f64 {
    #[cfg(test)]
    if let Some(held) = tests::HELD.get() {
        return held;
    }
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
}

/// The lines are made here and not in `changed`: a backlog changes thousands of sessions before one frame.
fn make(app: &mut Atrium, tx: &mut Tx) {
    app.sessions.now = now();
    app.sessions.at = app.state.sessions().iter().enumerate().map(|(at, session)| (session.id.clone(), at)).collect();
    app.sessions.statuses = statuses(app);
    let kept = kept_now(app);
    let held: Vec<Kept> = kept.iter().map(|(id, rank)| Kept { id, rank: *rank }).collect();
    let (lines, resting) = lines(app, &app.sessions.statuses, &folded(app), sort(app), &held);
    let rows: Vec<&str> = lines.iter().filter(|line| matches!(line.kind, Kind::Row { .. })).map(|line| line.key.as_str()).collect();
    let places = rows.iter().enumerate().map(|(at, key)| ((*key).to_owned(), (at + 1, rows.len()))).collect();
    // a run is one line, whichever of its agents is opened
    let cursor = app.sessions.cursor.as_deref().and_then(|id| session(app, id)).map(key_of);
    let list = &mut app.sessions;
    // what a new first line pushes down is held still where it is read, but not at the top: the line would come unseen
    if list.scrolled <= 0.0 && list.lines.first().map(|line| &line.key) != lines.first().map(|line| &line.key) {
        tx.scroll_to_instant("list-body", 0.0, 0.0);
    }
    (list.lines, list.resting, list.places) = (lines, resting, places);
    if let Some(cursor) = cursor {
        list.cursor = Some(cursor);
    }
    let there = &list.at;
    list.unfolded.retain(|id| there.contains_key(id));
    // the arrows work before anything is clicked
    if !list.offered && !list.lines.is_empty() {
        list.offered = true;
        tx.focus_when_shown("list", false);
    }
}

/// The name of what is no longer there is not written on: its field is gone, and would keep the keys of the window.
fn drop_naming(app: &mut Atrium, tx: &mut Tx) {
    let gone = match &app.sessions.naming.of {
        Some(Named::Session(id)) => session(app, id).is_none(),
        Some(Named::Section(id)) => !sections(app).sections.iter().any(|section| &section.id == id),
        // asked of a server that left before it answered
        None => app.state.gone() && app.state.desk.ui().naming_section.is_some(),
    };
    if gone {
        app.sessions.naming.of = None;
        app.act(tx, |desk| desk.name_section(None));
    }
}

/// A section named from elsewhere (a session's menu, the section just made) opens its field, once it is there.
fn follow_naming(app: &mut Atrium, tx: &mut Tx) -> bool {
    let asked = app.state.desk.ui().naming_section.clone();
    let of = app.sessions.naming.of.clone();
    match asked {
        Some(id) if of != Some(Named::Section(id.clone())) => {
            let there = app.sessions.line(&format!("section:{id}")).is_some();
            if there {
                tx.scroll_into_view(format!("section:{id}"));
                naming::start(app, Named::Section(id), tx);
            }
            there
        }
        None if matches!(of, Some(Named::Section(_))) => {
            app.sessions.naming.of = None;
            true
        }
        _ => false,
    }
}

impl Place for Sessions {
    fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        view::view(app, cx)
    }

    fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
        leaving::dialog(app, cx)
    }

    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Shown) => {
                if let Some(opened) = app.state.opened().and_then(|id| session(app, id)) {
                    let key = key_of(opened);
                    tx.scroll_into_view(&key);
                    app.sessions.cursor = Some(key);
                    app.sessions.part = 0;
                }
            }
            Change::Desk(desk::Change::Dialogs | desk::Change::Pages) | Change::Workspace(_) => {
                app.sessions.elsewhere = true;
                return;
            }
            Change::Store(store::Change::Sessions) => app.sessions.known = true,
            Change::Store(store::Change::Session(_) | store::Change::Server | store::Change::Preferences | store::Change::Seen | store::Change::Machines) | Change::Teams(_) => {}
            _ => return,
        }
        app.sessions.stale = true;
    }

    fn poll(app: &mut Atrium, _: f64, tx: &mut Tx) -> bool {
        if tx.window_key().is_some_and(|key| key != crate::MAIN) {
            return false;
        }
        let mut changed = std::mem::take(&mut app.sessions.stale);
        if let Some(until) = app.sessions.settling {
            let left = until - now();
            if left <= 0.0 {
                app.sessions.settling = None;
                changed = true;
            } else {
                tx.wake_after(Duration::from_millis(left.ceil() as u64));
            }
        }
        if app.sessions.known && now() - app.sessions.now >= AGES.as_millis() as f64 {
            changed = true;
        }
        if changed {
            make(app, tx);
            drop_naming(app, tx);
            // with nobody to tell the age of, the window rests
            if !app.sessions.lines.is_empty() || !app.sessions.resting.is_empty() {
                tx.wake_after(AGES);
            }
        }
        // a menu that closes still asks for its rows while it fades
        let menu = app.sessions.menu_asked.take().filter(|_| app.menus.is_open());
        if menu != app.sessions.menu_on {
            let elsewhere = std::mem::take(&mut app.sessions.elsewhere);
            // the menu gives the keyboard back to its line, which does not take it: the list does
            if menu.is_none() && !elsewhere && app.sessions.naming.of.is_none() && app.sessions.leaving.is_none() {
                tx.focus("list", app.sessions.keys);
            }
            app.sessions.menu_on = menu;
            changed = true;
            tx.wake_after(Duration::ZERO);
        } else if app.sessions.menu_on.is_none() {
            app.sessions.elsewhere = false;
            if let Some(id) = app.sessions.switching.take() {
                ask_switch_off(app, &id);
                changed = true;
            }
        }
        changed | follow_naming(app, tx)
    }
}

fn rename(app: &mut Atrium, id: &str, tx: &mut Tx) {
    naming::start(app, Named::Session(id.to_owned()), tx);
}

/// What the menus of a session call back.
fn actions() -> crate::screens::menus::SessionActions {
    crate::screens::menus::SessionActions { on_rename: Some(Rc::new(rename)), on_leave: Some(Rc::new(leaving::leave)), ..Default::default() }
}
