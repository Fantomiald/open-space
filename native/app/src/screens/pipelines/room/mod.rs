//! The conversation of a pipeline run (`src/command/TeamSalon.tsx`, `TeamBar.tsx`): what its agents say together, what
//! waits for the user, a message box for the group, and the run itself beside.
//!
//! What it knows of a run is worked out when the pipelines change, not in every frame: a room has thousands of lines.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use atrium_core::protocol::{ClientMessage, Session, TeamRun, TimeFormat};
use atrium_core::rules::js;
use atrium_core::state::desk::PanelView;
use atrium_core::state::list::labels::{is_running, locale};
use atrium_core::state::list::machines::{reach_of, window_asks};
use atrium_core::state::teams::Change as Teams;
use atrium_core::state::thread::diff::changes_message;
use atrium_core::state::thread::feed::published_pages;
use atrium_core::state::workspace::lanes::drives_browser;
use atrium_core::state::{Change, desk, store, thread as threads};
use atrium_core::words::t;
use rune::time::LocalTime;
use rune::{Cursor, Cx, El, Key, KeyEvent, LoopSpec, Shadow, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use serde_json::{Value, json};

use crate::kit::frames::ResizeHandle;
use crate::kit::{Button, Tone, digits};
use crate::screens::composer::r#box as message_box;
use crate::screens::pipelines::graph;
use crate::screens::shared::marks::can;
use crate::screens::window::out;
use crate::screens::{browser, changes, pages};
use crate::theme::{Theme, sizes};
use crate::{Atrium, Panel, Place, icons};

mod files;
mod head;
mod keys;
mod people;
mod requests;
mod script;
#[cfg(test)]
mod tests;
mod thread;

/// Narrower, a room shows its conversation or its run, not both.
const ROOMY: f32 = 840.0;
/// The least a conversation and what is beside it are given.
const LEAST: (f32, f32) = (380.0, 360.0);
/// Over the panel beside, narrower than this only the tab shown has its name.
const NAMED: f32 = 480.0;
/// How much of the room what waits for the user may take.
const REQUESTS: f32 = 0.58;
/// `MAX_TEAM_TASK`, shared/teams.ts: longer, the server cuts it.
const MAX_WORDS: usize = 20_000;

#[derive(Default)]
pub struct Room {
    /// by run, for those with a window
    views: HashMap<String, View>,
    /// how wide each was last laid out; kept once closed, since a place that keeps its size is not told again
    widths: HashMap<String, f32>,
    /// what is open under the head of one
    open: Option<Over>,
    /// what is shown over the window
    asked: Option<Over<Asked>>,
    /// the text of a field that is closing: Rune asks for it once more
    blank: TextEdit,
}

/// What a room keeps from one frame to the next.
#[derive(Default)]
struct View {
    people: Vec<people::Person>,
    lines: Vec<people::Line>,
    /// the part of the width the conversation has; none for half
    share: Option<f32>,
    /// its name being written
    rename: Option<TextEdit>,
    /// what is written beside a go, by step
    words: BTreeMap<String, TextEdit>,
    /// the request looked at, among several
    chosen: Option<String>,
    /// the posts shown whole
    unfolded: HashSet<u64>,
    find: Option<thread::Find>,
    /// how many files were changed, and the lines added and removed
    changes: (usize, u64, u64),
    /// the pages published
    pages: usize,
    /// what its changes were last asked for: the computer reached, and how many turns there were
    counted: Option<(Option<u64>, u64)>,
}

/// Something over a window, for a run.
struct Over<T = Opened> {
    run: String,
    window: Option<String>,
    what: T,
}

#[derive(Clone, PartialEq)]
enum Opened {
    Crew,
    /// of this session; `folded`: over the list of the chips there is no room for, which stays open under them
    PullRequests {
        session: String,
        folded: bool,
    },
    /// the chips there is no room for
    Chips,
}

enum Asked {
    /// a script step: its command and how its last run ended
    Script(String),
    Keys(Box<keys::Form>),
    SwitchOff,
}

/// What a frame draws a room from.
struct Shown<'a> {
    run: &'a TeamRun,
    view: &'a View,
    /// the session whose window this is
    from: &'a str,
    lead: &'a Session,
    /// what is shown beside
    side: PanelView,
    /// the panel asked for
    asked: PanelView,
    /// the run takes the place of the conversation
    flow: bool,
    split: bool,
    width: f32,
    detached: bool,
    several: bool,
    active: bool,
}

impl Room {
    fn width(&self, run: &str) -> f32 {
        self.widths.get(run).copied().unwrap_or(0.0)
    }

    /// A text being typed in the room of a run, or a blank one when it is gone.
    fn edit<'a>(&'a mut self, run: &str, of: impl FnOnce(&'a mut View) -> Option<&'a mut TextEdit>) -> &'a mut TextEdit {
        self.views.get_mut(run).and_then(of).unwrap_or(&mut self.blank)
    }
}

fn allowed(app: &Atrium, kind: &str) -> bool {
    can(&app.state.store, kind, None)
}

fn find_run<'a>(app: &'a Atrium, id: &str) -> Option<&'a TeamRun> {
    app.state.teams.pipelines().runs.iter().find(|run| run.id == id)
}

fn find_session<'a>(app: &'a Atrium, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

fn is_of(session: &Session, run: &str) -> bool {
    session.team.as_ref().is_some_and(|team| team.run_id == run)
}

fn name_of(run: &TeamRun) -> String {
    let told = || run.lead_session_id.as_ref().map(|_| t().teams.list.lead.to_owned()).unwrap_or_default();
    if run.team_name.is_empty() { told() } else { run.team_name.clone() }
}

/// "14:05" or "02:05 PM", on the user's clock and as they want it written.
fn clock(app: &Atrium, at: f64) -> String {
    let time = LocalTime::at(at as i64);
    let format = app.state.store.preferences().and_then(|preferences| preferences.time_format.as_ref());
    let english = locale() == atrium_core::help::format::Locale::En;
    if format == Some(&TimeFormat::H12) || format != Some(&TimeFormat::H24) && english {
        return format!("{:02}:{:02} {}", (time.hour + 11) % 12 + 1, time.minute, if time.hour < 12 { "AM" } else { "PM" });
    }
    format!("{:02}:{:02}", time.hour, time.minute)
}

/// Opens what a step has: the thread of its session in the place of the room, or what its script wrote.
fn open_person(run: &str, person: &str) -> impl Fn(&mut Atrium, &mut Tx) + Clone + 'static {
    let (run, person) = (run.to_owned(), person.to_owned());
    move |app: &mut Atrium, tx: &mut Tx| {
        let Some(found) = app.room.views.get(&run).and_then(|view| view.people.iter().find(|one| one.id == person)) else { return };
        if found.script.is_some() {
            script::open(app, &run, &person, tx);
            return;
        }
        let Some(own) = found.session.clone().filter(|own| find_session(app, own).is_some()) else { return };
        let Some(from) = find_run(app, &run).and_then(|run| seat(app, run, tx.window_key())).map(str::to_owned) else { return };
        let lead = find_run(app, &run).and_then(|run| run.lead_session_id.clone()).unwrap_or_else(|| from.clone());
        out::team_tab(app, &run, &from, Some(&own), &lead, tx);
    }
}

/// Whom "@" names in the box of this run's group: its agents at work, each with its job and its session.
pub fn mentionable(app: &Atrium, run: &str) -> Vec<(String, String, String)> {
    let people = app.room.views.get(run).map(|view| &view.people[..]).unwrap_or_default();
    let at_work = people.iter().filter_map(|one| {
        let session = one.session.as_ref().filter(|own| find_session(app, own).is_some())?;
        Some((one.name.clone(), one.job.clone(), session.clone()))
    });
    at_work.collect()
}

/// The session in whose window a room is drawn: the one taken out, else the one of the run in the main window.
fn seat<'a>(app: &'a Atrium, run: &'a TeamRun, window: Option<&str>) -> Option<&'a str> {
    let of_run = |id: &&str| find_session(app, id).is_some_and(|session| is_of(session, &run.id));
    let lead = run.lead_session_id.as_deref();
    if let Some(out) = out::shown_in(app, window).and_then(|out| find_session(app, out)).filter(|session| is_of(session, &run.id)) {
        return Some(&out.id);
    }
    let shown = || app.state.desk.shown().iter().map(String::as_str).filter(of_run);
    shown().find(|id| Some(*id) == lead).or_else(|| shown().next()).or(lead)
}

fn shown<'a>(app: &'a Atrium, id: &str, window: Option<&str>) -> Option<Shown<'a>> {
    let run = find_run(app, id)?;
    let view = app.room.views.get(id)?;
    let from = seat(app, run, window)?;
    let lead = run.lead_session_id.as_deref().and_then(|lead| find_session(app, lead)).or_else(|| find_session(app, from))?;
    let detached = out::shown_in(app, window) == Some(from);
    let asked = app.state.desk.ui().panel(from);
    let beside = matches!(asked, PanelView::Changes | PanelView::Browser | PanelView::Pages);
    Some(Shown {
        run,
        view,
        from,
        lead,
        side: if beside { asked.clone() } else { PanelView::Flow },
        flow: asked == PanelView::Flow,
        asked,
        split: app.room.width(id) >= ROOMY,
        width: app.room.width(id),
        detached,
        several: !detached && app.state.desk.shown().len() > 1,
        active: detached || app.state.desk.focused() == Some(from),
    })
}

/// Closes the window a room is in.
fn hide(app: &mut Atrium, from: &str, tx: &mut Tx) {
    if out::shown_in(app, tx.window_key()) == Some(from) { tx.close_window() } else { app.close(from, tx) }
}

/// Shows something over the window of `tx`, for a run.
fn ask(app: &mut Atrium, run: &str, what: Asked, tx: &Tx) {
    app.room.open = None;
    app.room.asked = Some(Over { run: run.to_owned(), window: tx.window_key().map(str::to_owned), what });
}

/// Reads again the runs that have a window, and lets the others go.
fn hold(app: &mut Atrium) {
    let teams = app.state.teams.pipelines();
    let sessions: Vec<&Session> = app.state.desk.held().iter().filter_map(|id| find_session(app, id)).collect();
    let held = teams.runs.iter().filter(|run| sessions.iter().any(|session| is_of(session, &run.id)));
    let read: Vec<_> = held
        .map(|run| {
            let people = people::people_of(run, teams.teams.iter().find(|team| team.id == run.team_id), app.state.teams.agents());
            let lines = people::lines(run.feed.as_deref().unwrap_or_default(), &people);
            (run.id.clone(), people, lines)
        })
        .collect();
    let there: HashSet<String> = teams.runs.iter().map(|run| run.id.clone()).collect();
    let share = app.state.desk.kept("splitShare").and_then(Value::as_f64).map(|share| share as f32);
    let room = &mut app.room;
    // what was written beside a go is kept while its window is only closed: it is lost with its run
    room.views.retain(|id, view| read.iter().any(|(run, ..)| run == id) || (there.contains(id) && view.words.values().any(|word| !word.text.is_empty())));
    // what was over a window goes with its window, as with its run
    let windows = &app.state.desk.ui().out;
    let stays = |run: &str, window: Option<&str>| there.contains(run) && (out::session_of(window).is_none() || windows.iter().any(|out| Some(out.as_str()) == window));
    room.asked = room.asked.take().filter(|asked| stays(&asked.run, asked.window.as_deref()));
    room.open = room.open.take().filter(|open| stays(&open.run, open.window.as_deref()));
    for (id, people, lines) in read {
        let view = room.views.entry(id).or_insert_with(|| View { share, ..View::default() });
        // a step that no longer waits took its word with it
        view.words.retain(|step, _| people.iter().any(|person| person.id == *step && person.asks_go));
        (view.people, view.lines) = (people, lines);
    }
    let searched: Vec<String> = app.room.views.iter().filter(|(_, view)| view.find.is_some()).map(|(id, _)| id.clone()).collect();
    for id in searched {
        thread::reread(app, &id);
    }
}

fn lead_of(app: &Atrium, id: &str) -> Option<String> {
    let run = find_run(app, id)?;
    run.lead_session_id.clone().filter(|lead| find_session(app, lead).is_some()).or_else(|| seat(app, run, None).map(str::to_owned))
}

/// Asks what each run changed, as its room opens, after each turn of its lead and once its computer is back.
fn count_changes(app: &mut Atrium, tx: &mut Tx) {
    let mut asks = vec![];
    let ids: Vec<String> = app.room.views.keys().cloned().collect();
    for id in ids {
        let Some(lead) = lead_of(app, &id) else { continue };
        let Some(session) = find_session(app, &lead) else { continue };
        let now = (reach_of(&app.state.store, session.machine.as_deref()), session.turns);
        let live = app.state.store.connection() == store::Connection::Live;
        let Some(view) = app.room.views.get_mut(&id) else { continue };
        if !live {
            view.counted = None;
        } else if view.counted != Some(now) {
            view.counted = Some(now);
            asks.extend(window_asks(&lead, now.0, Some(now.1), false));
        }
    }
    if !asks.is_empty() {
        let ((), effects) = app.state.edit(|_, effects| effects.send.extend(asks));
        app.apply(effects, tx);
    }
}

fn count_pages(app: &mut Atrium, session: Option<&str>) {
    let ids: Vec<String> = app.room.views.keys().cloned().collect();
    for id in ids {
        let Some(lead) = lead_of(app, &id).filter(|lead| session.is_none_or(|session| session == lead)) else { continue };
        let pages = published_pages(app.state.items(&lead), &lead).len();
        if let Some(view) = app.room.views.get_mut(&id) {
            view.pages = pages;
        }
    }
}

/// The room that has the keyboard, with the session whose window it is in.
fn with_keyboard(app: &Atrium, window: Option<&str>) -> Option<(String, String)> {
    let session = find_session(app, out::shown_in(app, window).or(app.state.opened())?)?;
    let run = &session.team.as_ref()?.run_id;
    let in_group = app.state.desk.ui().team_view(run) == desk::TeamView::Salon;
    (in_group && app.room.views.contains_key(run)).then(|| (run.clone(), session.id.clone()))
}

/// Opens the search of a room, in the place of its run if that is what is shown.
fn find(app: &mut Atrium, run: &str, from: &str, tx: &mut Tx) {
    if app.room.width(run) < ROOMY {
        app.act(tx, |desk| desk.set_panel(from, PanelView::Thread));
    }
    thread::open_find(app, run, "", tx);
}

fn close_find(app: &mut Atrium, run: &str, tx: &mut Tx) {
    if let Some(view) = app.room.views.get_mut(run) {
        view.find = None;
    }
    if app.state.desk.ui().search_open {
        app.act(tx, |desk| desk.open_search(false, ""));
    }
}

/// Sends what is written to the group.
fn say(app: &mut Atrium, run: &str, tx: &mut Tx) {
    let words = js::trim(app.message_box.text(run)).to_owned();
    if words.is_empty() || app.message_box.preparing(run) {
        return;
    }
    if js::len(&words) > MAX_WORDS {
        app.warn(&(t().common.notices.too_long)(MAX_WORDS as f64), tx);
        return;
    }
    // not sent, and said: what was typed stays, with its files
    let (images, files) = app.message_box.attached(run);
    if app.act(tx, |desk| desk.send(&ClientMessage::TeamSay { run_id: run.to_owned(), text: words, images, files })) {
        app.message_box.clear(run);
        app.message_box.detach(run);
    }
}

impl Place for Room {
    fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
        let here = cx.window_key().map(str::to_owned);
        if let Some(asked) = app.room.asked.as_ref().filter(|asked| asked.window == here) {
            let run = find_run(app, &asked.run)?;
            return match &asked.what {
                Asked::Script(step) => script::dialog(app, run, step, cx),
                Asked::SwitchOff => Some(head::switch_off(app, run, seat(app, run, here.as_deref())?, cx)),
                Asked::Keys(form) => {
                    let lead = lead_of(app, &run.id)?;
                    Some(keys::dialog(app, run, find_session(app, &lead)?, form, &name_of(run), cx))
                }
            };
        }
        let open = app.room.open.as_ref().filter(|open| open.window == here)?;
        Some(head::overlay(app, &shown(app, &open.run, here.as_deref())?, cx))
    }

    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Shown | desk::Change::Out) => {
                hold(app);
                count_pages(app, None);
                count_changes(app, tx);
            }
            Change::Teams(Teams::Pipelines | Teams::Agents) | Change::Store(store::Change::Preferences) => {
                hold(app);
                count_changes(app, tx);
            }
            Change::Store(store::Change::Server | store::Change::Sessions | store::Change::Session(_) | store::Change::Machines) => {
                if matches!(change, Change::Store(store::Change::Sessions)) {
                    hold(app);
                }
                count_changes(app, tx);
            }
            Change::Thread(threads::Change::Rows(session, _)) => count_pages(app, Some(session)),
            Change::Desk(desk::Change::Search) if app.state.desk.ui().search_open => {
                let seed = app.state.desk.ui().search_seed.clone();
                if let Some((run, _)) = with_keyboard(app, tx.window_key()).filter(|(run, _)| app.room.views.get(run).is_some_and(|view| view.find.is_none())) {
                    thread::open_find(app, &run, &seed, tx);
                }
            }
            _ => {}
        }
    }

    fn heard(app: &mut Atrium, message: &str, _: &mut Tx) {
        if app.room.views.is_empty() {
            return;
        }
        let Some((session, changes)) = changes_message(message) else { return };
        let ids: Vec<String> = app.room.views.keys().filter(|id| lead_of(app, id).as_ref() == Some(&session)).cloned().collect();
        for id in ids {
            if let Some(view) = app.room.views.get_mut(&id) {
                view.changes = (changes.files.len(), changes.added, changes.removed);
            }
        }
    }

    /// The search shortcut, and Escape to close its bar, for the room that has the keyboard.
    fn key(app: &mut Atrium, event: &KeyEvent, tx: &mut Tx) -> bool {
        // a dialog has the keys of its own window alone
        if app.part.is_some() || app.room.asked.as_ref().is_some_and(|asked| asked.window.as_deref() == tx.window_key()) {
            return false;
        }
        let Some((run, from)) = with_keyboard(app, tx.window_key()) else { return false };
        match event.key {
            Key::Command('f') => find(app, &run, &from, tx),
            Key::Escape if app.room.views.get(&run).is_some_and(|view| view.find.is_some()) => close_find(app, &run, tx),
            _ => return false,
        }
        true
    }
}

impl Panel for Room {
    /// The room of this run.
    fn of(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
        let window = cx.window_key().map(str::to_owned);
        let sized = id.to_owned();
        let whole = col().key(format!("s-{id}")).w_full().h_full().min_h(0.0).fill(app.look.theme.colors.work).on_layout_tx(
            move |app: &mut Atrium, [_, _, width, _]: [f32; 4], _: &mut Tx| {
                // a width of 0 is a window out of sight, not a narrow one: its panel stays beside
                if width > 0.0 {
                    app.room.widths.insert(sized.clone(), width);
                }
            },
        );
        let Some(shown) = shown(app, id, window.as_deref()) else { return whole };
        let whole = whole.role("region").label((t().teams.salon.label)(&name_of(shown.run))).child(head::head(app, &shown, cx));
        if shown.split {
            return whole.child(split(app, &shown, cx));
        }
        let content = if shown.flow { flow(app, &shown, false, cx) } else { thread::thread(app, shown.run, shown.view, cx) };
        whole.child(col().key(format!("content-{id}")).w_full().grow(1.0).min_h(0.0).child(content)).child(foot(app, &shown, cx))
    }
}

/// What waits for the user, then the message box, in one card; or that the group has ended.
fn foot(app: &Atrium, shown: &Shown, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let id = &shown.run.id;
    if shown.run.ended == Some(true) {
        let words = text(t().composer.composer.group_ended).font(sizes::SMALL).color(c.text_faint);
        let mut line = row().w_full().px(16.0).py(12.0).gap(12.0).items_center().justify_center().child(words);
        if allowed(app, "reopenTeamRun") {
            let run_id = id.clone();
            let reopen = Button::new(format!("reopen-{id}"), t().teams.salon.reopen).small().icon(icons::reset());
            line = line.child(
                reopen
                    .on_press(move |app: &mut Atrium, tx: &mut Tx| {
                        app.act(tx, |desk| desk.send(&ClientMessage::ReopenTeamRun { run_id: run_id.clone() }));
                    })
                    .build(theme),
            );
        }
        return col().key("foot").w_full().child(el().w_full().h(1.0).fill(c.panel_divider)).child(line);
    }
    let asked = requests::draw(app, shown.run, shown.view, cx);
    let waits = asked.is_some();
    let most = cx.layout_size(&format!("s-{id}")).map_or(f32::INFINITY, |[_, height]| height * REQUESTS);
    let lit = [(0.0, c.permission.alpha(0.045)), (1.0, c.permission.alpha(0.0))];
    let asked = asked.map(|asked| {
        let light = el().absolute(0.0, 0.0).w_full().h(64.0).linear_gradient(std::f32::consts::PI, lit).inert().a11y_hidden();
        col().key("asked").w_full().min_h(0.0).max_h(most).child(light).child(asked)
    });
    let writes = allowed(app, "teamSay");
    let mut card =
        col().w_full().min_h(0.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.field).border(1.0, if waits { c.line } else { c.tint_3 }).children(asked);
    if writes {
        if waits {
            card = card.child(el().key("edge").w_full().h(1.0).fill(c.tint_2));
        }
        card = card.child(composer(app, id, cx));
    } else if !waits {
        return el();
    }
    col().key("foot").w_full().min_h(0.0).px(16.0).pb(16.0).child(card)
}

fn composer(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.composer;
    let empty = app.message_box.text(id).trim().is_empty() || app.message_box.preparing(id);
    let sent = id.to_owned();
    let (fill, ink) = if empty { (c.text.alpha(0.08), c.text_faint) } else { (c.accent, c.accent_text) };
    let send = row().key(format!("send-{id}")).size(sizes::HEIGHT, sizes::HEIGHT).center().radius(sizes::RADIUS_MD).fill(fill).focus_ring(2.0, 2.0, c.focus).help(words.send);
    let send = if empty { send } else { send.cursor(Cursor::Pointer) }.child(icons::sized(icons::send_up(), sizes::ICON_MD).color(ink));
    let send = headless::Button::new(send).label(words.send).disabled(empty).on_press(move |app: &mut Atrium, tx: &mut Tx| say(app, &sent, tx)).build();
    let line = row().w_full().px(8.0).pt(6.0).pb(8.0).items_center().child(message_box::add_menu(app, id)).child(el().grow(1.0)).child(send);
    let write = col().key(format!("write-{id}")).w_full().children(message_box::strip(app, id)).child(message_box::field(app, id, say, cx)).child(line);
    write.child(message_box::drop_overlay(app, id, cx))
}

/// The run as its canvas shows it, and the way to change the pipeline.
fn flow(app: &Atrium, shown: &Shown, upright: bool, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let own = &t().teams.pipes;
    let run = shown.run;
    let id = run.id.clone();
    let open: graph::Go = Rc::new(move |app: &mut Atrium, step: &str, tx: &mut Tx| open_person(&id, step)(app, tx));
    let approved = run.id.clone();
    let go: graph::Go = Rc::new(move |app: &mut Atrium, step: &str, tx: &mut Tx| {
        let message = ClientMessage::ApproveTeamMember { run_id: approved.clone(), member_id: step.to_owned(), go: None, words: None };
        app.act(tx, |desk| desk.send(&message));
    });
    let canvas = graph::run_in(app, &run.id, graph::Run { upright, open, go: Some(go) }, cx);
    let icon = icons::sized(icons::pipeline(), sizes::ICON_SM).color(c.text_muted);
    let name = text((own.pipeline)(&run.team_name)).font(sizes::SMALL).color(c.text_muted).truncate().grow(1.0).min_w(0.0);
    let mut foot = row().w_full().h(39.0).px(if upright { 12.0 } else { 16.0 }).gap(8.0).items_center().child(icon).child(name);
    let team = run.team_id.clone();
    if app.state.teams.pipelines().teams.iter().any(|each| each.id == team) {
        let edit = row().key(format!("edit-flow-{}", run.id)).radius(sizes::RADIUS_XS).cursor(Cursor::Pointer).hover_group().focus_ring(2.0, 2.0, c.focus);
        let edit = edit.child(text(own.edit).font(sizes::SMALL).color(c.text_muted).group_color(c.accent));
        let edit = headless::Button::new(edit).label(own.edit).on_press(move |app: &mut Atrium, tx: &mut Tx| app.act(tx, |desk| desk.open_teams(true, Some(&team))));
        foot = foot.child(edit.build());
    }
    let canvas = col().w_full().grow(1.0).min_h(0.0).child(canvas);
    let whole = col().key(format!("flow-of-{}", run.id)).role("region").label((t().teams.salon.flow_label)(&run.team_name)).w_full().grow(1.0).min_h(0.0);
    whole.child(canvas).child(el().w_full().h(1.0).fill(c.tint_2)).child(foot)
}

/// The conversation, and beside it the run, or what its lead changed, browses or published.
fn split(app: &Atrium, shown: &Shown, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let id = &shown.run.id;
    let width = shown.width;
    let most = width - LEAST.1;
    let taken = (width * shown.view.share.unwrap_or(0.5)).clamp(LEAST.0, most);
    let content = thread::thread(app, shown.run, shown.view, cx);
    let talk = col().w(taken).h_full().child(col().key(format!("content-{id}")).w_full().grow(1.0).min_h(0.0).child(content)).child(foot(app, shown, cx));

    let lead = &shown.lead.id;
    let short = &t().focus.tabs;
    let tab = |name, label: &str, icon, count, live| Tab { name, label: label.to_owned(), icon, count, live };
    let mut views = vec![
        (PanelView::Flow, tab("flow", t().session.feed.flow_tab, icons::pipeline(), 0, false)),
        (PanelView::Changes, tab("changes", short.changes, icons::diff(), shown.view.changes.0, false)),
    ];
    if app.state.store.home(None).browser_available {
        let driving = is_running(shown.lead) && app.state.store.log(lead).is_some_and(|log| drives_browser(log.events()));
        views.push((PanelView::Browser, tab("browser", short.browser, icons::globe(), 0, driving)));
    }
    // the app shows a page of claude.ai itself, so there is always something to do there
    views.push((PanelView::Pages, tab("pages", short.pages, icons::pages(), shown.view.pages, false)));
    let chosen = views.iter().position(|(view, _)| *view == shown.side).unwrap_or(0);
    let (views, faces): (Vec<PanelView>, Vec<Tab>) = views.into_iter().unzip();
    let session = shown.from.to_owned();
    let named = width - taken - 17.0 > NAMED;
    let list =
        tabs(&format!("room-work-{id}"), t().focus.panel_tabs, faces, chosen, named, theme, move |app, at, tx| app.act(tx, |desk| desk.set_panel(&session, views[at].clone())));
    let panel = match shown.side {
        PanelView::Changes => changes::Changes::of(app, lead, cx),
        PanelView::Browser => browser::Browser::of(app, lead, cx),
        PanelView::Pages => pages::Pages::of(app, lead, cx),
        _ => flow(app, shown, true, cx),
    };
    let line = || el().w_full().h(1.0).fill(c.tint_2);
    let beside = col().role("region").label(t().focus.panel_tabs).grow(1.0).min_w(0.0).h_full().fill(c.canvas);
    let beside = beside.child(row().w_full().h(43.0).px(8.0).items_center().child(list)).child(line()).child(col().w_full().grow(1.0).min_h(0.0).child(panel));

    let (moved, ended, reset) = (id.clone(), id.clone(), id.clone());
    let share = |app: &mut Atrium, run: &str, share: Option<f32>| {
        if let Some(view) = app.room.views.get_mut(run) {
            view.share = share;
        }
    };
    let handle = ResizeHandle::new(&format!("split-{id}"), t().session.detail.resize_split, taken, LEAST.0..=most)
        .on_move(move |app: &mut Atrium, size, _| {
            let whole = app.room.width(&moved);
            share(app, &moved, (whole > 0.0).then(|| size / whole));
        })
        .on_end(move |app: &mut Atrium, tx| {
            let share = app.room.views.get(&ended).and_then(|view| view.share);
            app.act(tx, |desk| desk.keep("splitShare", json!(share)));
        })
        .on_reset(move |app: &mut Atrium, tx| {
            share(app, &reset, None);
            app.act(tx, |desk| desk.keep("splitShare", Value::Null));
        });
    let whole = row().key(format!("split-of-{id}")).w_full().grow(1.0).min_h(0.0).child(talk).child(el().w(1.0).h_full().fill(c.tint_2)).child(beside);
    whole.child(handle.build(theme).absolute(taken - 4.5, 0.0))
}

/// A tab of a room.
struct Tab {
    name: &'static str,
    label: String,
    icon: El,
    count: usize,
    /// the agent is at work there
    live: bool,
}

/// Tabs of one family: `named`, each with its name; else the one shown over a panel, and none in the head.
fn tabs(key: &str, label: &str, tabs: Vec<Tab>, chosen: usize, named: bool, theme: &Theme, choose: impl Fn(&mut Atrium, usize, &mut Tx) + 'static) -> El {
    let c = &theme.colors;
    let in_head = key.starts_with("room-tabs");
    let mut control = headless::Segmented::new(key).label(label.to_owned()).selected_opt(Some(chosen)).wrap(true).as_tabs();
    for (at, tab) in tabs.into_iter().enumerate() {
        let on = at == chosen;
        let ink = if on { c.text } else { c.text_muted };
        let icon = icons::sized(tab.icon, sizes::ICON_SM);
        let icon = if tab.live { row().looping(LoopSpec::opacity(1.4, 0.0, 0.4, 1.0)).child(icon.color(c.working)) } else { icon.color(ink).group_color(c.text) };
        let mut body = row().h(sizes::HEIGHT_SMALL).px(8.0).gap(6.0).items_center().justify_center().radius(sizes::RADIUS_SM).hover_group().cursor(Cursor::Pointer);
        body = body.focus_ring(2.0, -2.0, c.focus).child(icon);
        if named || (on && !in_head) {
            body = body.child(text(tab.label.clone()).font(sizes::LABEL).color(ink).group_color(c.text));
        }
        if tab.count > 0 {
            body = body.child(digits(text(tab.count.to_string()).font(TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD))).color(c.text_muted));
        }
        if on {
            body = body.fill(c.tint_2);
        }
        control = control.item(headless::SegmentedItem::new(tab.name, tab.label.clone()).visual(body.key(format!("{key}-{}", tab.name)).help(tab.label)));
    }
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_1, inset: true };
    let ground = row().padding(2.0).gap(1.0).radius(sizes::RADIUS_MD).fill(c.shade_2).w_fit();
    let ground = if in_head { ground.box_shadow(edge) } else { ground };
    let list = control.on_select_tx(move |app: &mut Atrium, at, _: &str, tx| choose(app, at, tx)).container(ground).build();
    row().key(key.to_owned()).child(list)
}

/// Who does what in the run a session belongs to, above its conversation: the way back to its group.
pub fn bar(app: &Atrium, session: &str, cx: &mut Cx<Atrium>) -> El {
    let found = find_session(app, session).and_then(|session| Some((session, find_run(app, &session.team.as_ref()?.run_id)?)));
    let Some((session, run)) = found else { return el() };
    let halt = halt(app, &run.id, cx);
    head::bar(app, run, session, halt)
}

/// The button that holds this run or lets it go on.
pub fn halt(app: &Atrium, run: &str, _: &mut Cx<Atrium>) -> El {
    let Some(run) = find_run(app, run).filter(|run| run.ended != Some(true) && allowed(app, "haltTeamRun")) else { return el() };
    let words = &t().teams.run;
    let halted = run.halted == Some(true);
    let button = Button::new(format!("halt-{}", run.id), if halted { words.r#continue } else { words.stop }).small();
    let button = if halted { button.icon(icons::play()).tone(Tone::Primary) } else { button.icon(icons::stop()).tone(Tone::Danger).help(words.stop_hint) };
    button.on_press(head::hold(&run.id, halted)).build(&app.look.theme)
}
