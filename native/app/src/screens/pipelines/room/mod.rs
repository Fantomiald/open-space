//! The conversation of a pipeline run (`src/command/TeamSalon.tsx`, `TeamBar.tsx`): what its agents say together, what
//! waits for the user, a message box for the group, and the run itself beside.
//!
//! What it knows of a run is worked out when the pipelines change, not in every frame: a room has thousands of lines.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use rune::{Cursor, Cx, El, Key, KeyEvent, TextEdit, Tx, col, el, row, text};
use rune_kit::headless;
use serde_json::{Value, json};
use snowkite_core::protocol::{ClientMessage, Session, TeamRun};
use snowkite_core::rules::js;
use snowkite_core::state::desk::PanelView;
use snowkite_core::state::list::labels::locale;
use snowkite_core::state::list::machines::{reach_of, window_asks};
use snowkite_core::state::store::drafts::run_draft;
use snowkite_core::state::teams::Change as Teams;
use snowkite_core::state::teams::runs::room_pages;
use snowkite_core::state::thread::feed::{PublishedPage, published_pages};
use snowkite_core::state::thread::quotes::with_quotes;
use snowkite_core::state::thread::results::{ResultVersion, result_versions};
use snowkite_core::state::{Change, desk, store, thread as threads};
use snowkite_core::words::t;

use crate::kit::frames::ResizeHandle;
use crate::kit::{Button, Tone};
use crate::screens::composer::{r#box as message_box, dictation};
use crate::screens::menus::MenuItems;
use crate::screens::pipelines::graph;
use crate::screens::shared::marks::can;
use crate::screens::simulator::view as simulator;
use crate::screens::window::{out, session as session_window};
use crate::screens::{browser, files as folder, git, pages as claude_pages};
use crate::theme::sizes;
use crate::{Panel, Place, Snowkite, icons};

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
    /// the parts of posts shown whole, by the id of the post and their place in it
    unfolded: HashSet<(u64, usize)>,
    /// the request told again that was opened
    again: Option<String>,
    find: Option<thread::Find>,
    /// which card of its title each result is, by the id of its post
    cards: HashMap<u64, ResultVersion>,
    /// how its conversation is read, while the room is what shows of its run
    read: Option<thread::Reading>,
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
    /// the tool looked at, or the conversation
    side: PanelView,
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

fn allowed(app: &Snowkite, kind: &str) -> bool {
    can(&app.state.store, kind, None)
}

fn find_run<'a>(app: &'a Snowkite, id: &str) -> Option<&'a TeamRun> {
    app.state.teams.pipelines().runs.iter().find(|run| run.id == id)
}

fn find_session<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

fn is_of(session: &Session, run: &str) -> bool {
    session.team.as_ref().is_some_and(|team| team.run_id == run)
}

fn name_of(run: &TeamRun) -> String {
    let told = || run.lead_session_id.as_ref().map(|_| t().teams.list.lead.to_owned()).unwrap_or_default();
    if run.team_name.is_empty() { told() } else { run.team_name.clone() }
}

pub const NAME_MAX: usize = head::NAME_MAX;

pub fn run_name(app: &Snowkite, id: &str) -> Option<String> {
    find_run(app, id).map(name_of)
}

pub fn list_rows(app: &Snowkite, menu: MenuItems, id: &str, on_rename: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> MenuItems {
    match find_run(app, id) {
        Some(run) => head::list_rows(app, menu, run, on_rename),
        None => menu,
    }
}

/// Opens what a step has: the thread of its session in the place of the room, or what its script wrote.
fn open_person(run: &str, person: &str) -> impl Fn(&mut Snowkite, &mut Tx) + Clone + 'static {
    let (run, person) = (run.to_owned(), person.to_owned());
    move |app: &mut Snowkite, tx: &mut Tx| {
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

/// Whether the room is what shows of this run.
fn together(app: &Snowkite, run: &str) -> bool {
    app.state.desk.ui().team_view(run) == desk::TeamView::Salon
}

/// The pages published in the room that this session leads, while that is what shows of it.
pub fn pages(app: &Snowkite, session: &str) -> Vec<PublishedPage> {
    let run = app.state.teams.pipelines().runs.iter().find(|run| run.lead_session_id.as_deref() == Some(session) && together(app, &run.id));
    run.and_then(|run| run.feed.as_deref()).map(room_pages).unwrap_or_default()
}

/// How many pages the room of this run and the session that leads it published.
pub fn page_count(app: &Snowkite, run: &str) -> usize {
    app.room.views.get(run).map_or(0, |view| view.pages)
}

pub struct Mentionable {
    pub name: String,
    pub job: String,
    pub standing: String,
    pub session: String,
}

/// Whom "@" names in the box of this run's group: its agents at work, each with its job, where it stands and its session.
pub fn mentionable(app: &Snowkite, run: &str) -> Vec<Mentionable> {
    let people = app.room.views.get(run).map(|view| &view.people[..]).unwrap_or_default();
    let at_work = people.iter().filter_map(|one| {
        let own = find_session(app, one.session.as_ref()?)?;
        let standing = people::standing_words(one, Some(own), app.state.store.seen());
        Some(Mentionable { name: one.name.clone(), job: one.job.clone(), standing, session: own.id.clone() })
    });
    at_work.collect()
}

/// The session in whose window a room is drawn: the one taken out, else the one of the run in the main window.
fn seat<'a>(app: &'a Snowkite, run: &'a TeamRun, window: Option<&str>) -> Option<&'a str> {
    let of_run = |id: &&str| find_session(app, id).is_some_and(|session| is_of(session, &run.id));
    let lead = run.lead_session_id.as_deref();
    if let Some(out) = out::shown_in(app, window).and_then(|out| find_session(app, out)).filter(|session| is_of(session, &run.id)) {
        return Some(&out.id);
    }
    let shown = || app.state.desk.shown().iter().map(String::as_str).filter(of_run);
    shown().find(|id| Some(*id) == lead).or_else(|| shown().next()).or(lead)
}

fn shown<'a>(app: &'a Snowkite, id: &str, window: Option<&str>) -> Option<Shown<'a>> {
    let run = find_run(app, id)?;
    let view = app.room.views.get(id)?;
    let from = seat(app, run, window)?;
    let lead = run.lead_session_id.as_deref().and_then(|lead| find_session(app, lead)).or_else(|| find_session(app, from))?;
    let detached = out::shown_in(app, window) == Some(from);
    Some(Shown {
        run,
        view,
        from,
        lead,
        side: session_window::room_view(app, lead),
        split: app.room.width(id) >= ROOMY,
        width: app.room.width(id),
        detached,
        several: !detached && app.state.desk.shown().len() > 1,
        active: detached || app.state.desk.focused() == Some(from),
    })
}

/// Closes the window a room is in.
fn hide(app: &mut Snowkite, from: &str, tx: &mut Tx) {
    if out::shown_in(app, tx.window_key()) == Some(from) { tx.close_window() } else { app.close(from, tx) }
}

/// Shows something over the window of `tx`, for a run.
fn ask(app: &mut Snowkite, run: &str, what: Asked, tx: &Tx) {
    app.room.open = None;
    app.room.asked = Some(Over { run: run.to_owned(), window: tx.window_key().map(str::to_owned), what });
}

/// Reads again the runs that have a window, and lets the others go.
fn hold(app: &mut Snowkite, tx: &mut Tx) {
    let drawn: HashSet<String> = app.state.desk.held().iter().filter_map(|id| find_session(app, id)?.team.as_ref()).map(|team| team.run_id.clone()).collect();
    let drawn = |app: &Snowkite, id: &str| drawn.contains(id) && together(app, id);
    let left: Vec<String> = app.room.views.iter().filter(|(id, view)| view.read.is_some() && !drawn(app, id)).map(|(id, _)| id.clone()).collect();
    for id in left {
        thread::leave(app, &id, tx);
    }
    let teams = app.state.teams.pipelines();
    let sessions: Vec<&Session> = app.state.desk.held().iter().filter_map(|id| find_session(app, id)).collect();
    let held = teams.runs.iter().filter(|run| sessions.iter().any(|session| is_of(session, &run.id)));
    let read: Vec<_> = held
        .map(|run| {
            let people = people::people_of(run, teams.teams.iter().find(|team| team.id == run.team_id), app.state.teams.agents());
            let lines = people::lines(run.feed.as_deref().unwrap_or_default(), &people);
            let cards: Vec<(u64, String)> =
                run.feed.iter().flatten().filter_map(|post| Some((post.id, format!("{}:{}", post.from.as_deref().unwrap_or_default(), post.result.as_ref()?.title)))).collect();
            let versions = result_versions(cards.iter().map(|(_, subject)| subject.as_str()));
            (run.id.clone(), people, lines, cards.into_iter().map(|(id, _)| id).zip(versions).collect())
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
    let held: Vec<String> = read.iter().map(|(id, ..)| id.clone()).collect();
    for (id, people, lines, cards) in read {
        let view = room.views.entry(id).or_insert_with(|| View { share, ..View::default() });
        // a step that no longer waits took its word with it
        view.words.retain(|step, _| people.iter().any(|person| person.id == *step && person.asks_go));
        (view.people, view.lines, view.cards) = (people, lines, cards);
    }
    for id in held {
        message_box::open(app, &run_draft(&id));
        if drawn(app, &id) {
            thread::follow(app, &id, tx);
        }
    }
    let searched: Vec<String> = app.room.views.iter().filter(|(_, view)| view.find.is_some()).map(|(id, _)| id.clone()).collect();
    for id in searched {
        thread::reread(app, &id);
    }
}

fn lead_of(app: &Snowkite, id: &str) -> Option<String> {
    let run = find_run(app, id)?;
    run.lead_session_id.clone().filter(|lead| find_session(app, lead).is_some()).or_else(|| seat(app, run, None).map(str::to_owned))
}

/// Asks what each run changed, as its room opens, after each turn of its lead and once its computer is back.
fn count_changes(app: &mut Snowkite, tx: &mut Tx) {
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

fn count_pages(app: &mut Snowkite, session: Option<&str>) {
    let ids: Vec<String> = app.room.views.keys().cloned().collect();
    for id in ids {
        let Some(lead) = lead_of(app, &id).filter(|lead| session.is_none_or(|session| session == lead)) else { continue };
        let mut pages: HashSet<String> = published_pages(app.state.items(&lead), &lead).into_iter().map(|page| page.url).collect();
        pages.extend(find_run(app, &id).and_then(|run| run.feed.as_deref()).map(room_pages).unwrap_or_default().into_iter().map(|page| page.url));
        let pages = pages.len();
        if let Some(view) = app.room.views.get_mut(&id) {
            view.pages = pages;
        }
    }
}

/// The room that has the keyboard, with the session whose window it is in.
fn with_keyboard(app: &Snowkite, window: Option<&str>) -> Option<(String, String)> {
    let session = find_session(app, out::shown_in(app, window).or(app.state.opened())?)?;
    let run = &session.team.as_ref()?.run_id;
    (together(app, run) && app.room.views.contains_key(run)).then(|| (run.clone(), session.id.clone()))
}

/// Opens the search of a room, in the place of its run if that is what is shown.
fn find(app: &mut Snowkite, run: &str, from: &str, tx: &mut Tx) {
    if app.room.width(run) < ROOMY {
        let lead = lead_of(app, run).unwrap_or_else(|| from.to_owned());
        app.act(tx, |desk| desk.set_panel(&lead, PanelView::Thread));
    }
    thread::open_find(app, run, "", tx);
}

fn close_find(app: &mut Snowkite, run: &str, tx: &mut Tx) {
    if let Some(view) = app.room.views.get_mut(run) {
        view.find = None;
    }
    if app.state.desk.ui().search_open {
        app.act(tx, |desk| desk.open_search(false, ""));
    }
}

/// Whether there is something to send to the group, all of it there.
fn ready(app: &Snowkite, draft: &str) -> bool {
    let boxes = &app.message_box;
    (!js::trim(boxes.text(draft)).is_empty() || !app.state.thread.quotes.of(draft).is_empty() || boxes.has_files(draft)) && !boxes.preparing(draft)
}

/// Sends what is written to the group, with what it quotes and its files.
pub fn say(app: &mut Snowkite, draft: &str, tx: &mut Tx) {
    let Some(run) = message_box::run_of(app, draft).filter(|_| ready(app, draft)).map(|run| run.id.clone()) else { return };
    let words = with_quotes(js::trim(app.message_box.text(draft)), app.state.thread.quotes.of(draft), false, &app.message_box.pictures(draft));
    if js::len(&words) > MAX_WORDS {
        let most = if locale() == snowkite_core::help::format::Locale::En { "20,000" } else { "20\u{202f}000" };
        app.act(tx, |desk| desk.toast(desk::ToastKind::Error, &(t().teams.salon.too_long)(most)));
        return;
    }
    // not sent, and said: what was typed stays, with its files
    let (images, files) = app.message_box.attached(draft);
    if app.act(tx, |desk| desk.send(&ClientMessage::TeamSay { run_id: run, text: words, images, files })) {
        app.message_box.clear(draft);
        app.message_box.detach(draft);
        let effects = app.state.write_draft(draft, "");
        app.apply(effects, tx);
        let ((), effects) = app.state.edit(|state, effects| state.thread.quotes.clear(draft, effects));
        app.apply(effects, tx);
    }
}

impl Place for Room {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let here = cx.window_key().map(str::to_owned);
        if let Some(asked) = app.room.asked.as_ref().filter(|asked| asked.window == here) {
            let run = find_run(app, &asked.run)?;
            return match &asked.what {
                Asked::Script(step) => script::dialog(app, run, step, cx),
                Asked::SwitchOff => Some(head::switch_off(app, run, seat(app, run, here.as_deref()).unwrap_or_default(), cx)),
                Asked::Keys(form) => {
                    let lead = lead_of(app, &run.id)?;
                    Some(keys::dialog(app, run, find_session(app, &lead)?, form, &name_of(run), cx))
                }
            };
        }
        let open = app.room.open.as_ref().filter(|open| open.window == here)?;
        Some(head::overlay(app, &shown(app, &open.run, here.as_deref())?, cx))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Shown | desk::Change::Out) => {
                hold(app, tx);
                count_pages(app, None);
                count_changes(app, tx);
            }
            Change::Teams(Teams::Pipelines | Teams::Agents) | Change::Store(store::Change::Preferences) => {
                hold(app, tx);
                count_pages(app, None);
                count_changes(app, tx);
            }
            Change::Store(store::Change::Server | store::Change::Sessions | store::Change::Session(_) | store::Change::Machines) => {
                if matches!(change, Change::Store(store::Change::Sessions)) {
                    hold(app, tx);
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

    /// The search shortcut, and Escape to close its bar, for the room that has the keyboard.
    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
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
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        let window = cx.window_key().map(str::to_owned);
        let sized = id.to_owned();
        // as the window of a session, by the key of its field: what is quoted there is given the keyboard
        let whole = col().key(format!("s-{}", run_draft(id))).w_full().h_full().min_h(0.0).fill(app.look.theme.colors.work).on_layout_tx(
            move |app: &mut Snowkite, [_, _, width, _]: [f32; 4], _: &mut Tx| {
                // a width of 0 is a window out of sight, not a narrow one: its panel stays beside
                if width > 0.0 {
                    app.room.widths.insert(sized.clone(), width);
                }
            },
        );
        let Some(shown) = shown(app, id, window.as_deref()) else { return whole };
        let whole = whole.role("region").label((t().teams.salon.label)(&name_of(shown.run))).child(head::head(app, &shown, cx));
        let whole = body(app, &shown, whole, cx).children(session_window::terminal_of(app, shown.lead, cx));
        // files are dropped anywhere in it
        if writes(app, shown.run) { whole.child(message_box::drop_overlay(app, &run_draft(id), cx)) } else { whole }
    }
}

/// Whether the group can be written to.
fn writes(app: &Snowkite, run: &TeamRun) -> bool {
    run.ended != Some(true) && allowed(app, "teamSay")
}

fn body(app: &Snowkite, shown: &Shown, whole: El, cx: &mut Cx<Snowkite>) -> El {
    let id = &shown.run.id;
    if shown.split {
        return whole.child(split(app, shown, cx));
    }
    let content = if shown.side == PanelView::Thread { thread::thread(app, shown, cx) } else { work(app, shown, shown.width, cx).w_full() };
    whole.child(col().key(format!("content-{id}")).w_full().grow(1.0).min_h(0.0).child(content)).child(foot(app, shown, cx))
}

/// What waits for the user, then the message box, in one card; or that the group has ended.
fn foot(app: &Snowkite, shown: &Shown, cx: &mut Cx<Snowkite>) -> El {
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
                    .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                        app.act(tx, |desk| desk.send(&ClientMessage::ReopenTeamRun { run_id: run_id.clone() }));
                    })
                    .build(theme),
            );
        }
        return col().key("foot").w_full().child(el().w_full().h(1.0).fill(c.panel_divider)).child(line);
    }
    let asked = requests::draw(app, shown, cx);
    let waits = asked.is_some();
    let most = cx.layout_size(&format!("s-{}", run_draft(id))).map_or(f32::INFINITY, |[_, height]| height * REQUESTS);
    let lit = [(0.0, c.permission.alpha(0.045)), (1.0, c.permission.alpha(0.0))];
    let asked = asked.map(|asked| {
        let light = el().absolute(0.0, 0.0).w_full().h(64.0).linear_gradient(std::f32::consts::PI, lit).inert().a11y_hidden();
        col().key("asked").w_full().min_h(0.0).max_h(most).child(light).child(asked)
    });
    let writes = writes(app, shown.run);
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
    col().key("foot").w_full().min_h(0.0).px(16.0).pb(16.0).items_center().child(card.max_w(app.look.choice().thread_width))
}

fn composer(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.composer;
    let draft = run_draft(id);
    let empty = !ready(app, &draft);
    let sent = draft.clone();
    let (fill, ink) = if empty { (c.text.alpha(0.08), c.text_faint) } else { (c.accent, c.accent_text) };
    let send = row().key(format!("send-{draft}")).size(sizes::HEIGHT, sizes::HEIGHT).center().radius(sizes::RADIUS_MD).fill(fill).focus_ring(2.0, 2.0, c.focus).help(words.send);
    let send = if empty { send } else { send.cursor(Cursor::Pointer) }.child(icons::sized(icons::send_up(), sizes::ICON_MD).color(ink));
    let send = headless::Button::new(send).label(words.send).disabled(empty).on_press(move |app: &mut Snowkite, tx: &mut Tx| say(app, &sent, tx)).build();
    let line = row().w_full().px(8.0).pt(6.0).pb(8.0).items_center().child(message_box::tools(app, &draft, vec![], cx));
    // the wave takes the room of the others
    let line = if dictation::busy(app, &draft) { line } else { line.child(send) };
    // what comes and goes over the field does not move it
    let over = col().key("box-top").w_full().children(message_box::over(app, &draft, cx));
    col().key(format!("write-{id}")).w_full().child(over).child(message_box::field(app, &draft, say, cx)).child(line)
}

/// The run as its canvas shows it, and the way to change the pipeline.
fn flow(app: &Snowkite, shown: &Shown, upright: bool, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let own = &t().teams.pipes;
    let run = shown.run;
    let id = run.id.clone();
    let open: graph::Go = Rc::new(move |app: &mut Snowkite, step: &str, tx: &mut Tx| open_person(&id, step)(app, tx));
    let approved = run.id.clone();
    let go: graph::Go = Rc::new(move |app: &mut Snowkite, step: &str, tx: &mut Tx| {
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
        let edit = headless::Button::new(edit).label(own.edit).on_press(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_teams(true, Some(&team))));
        foot = foot.child(edit.build());
    }
    let canvas = col().w_full().grow(1.0).min_h(0.0).child(canvas);
    let whole = col().key(format!("flow-of-{}", run.id)).role("region").label((t().teams.salon.flow_label)(&run.team_name)).w_full().grow(1.0).min_h(0.0);
    whole.child(canvas).child(el().w_full().h(1.0).fill(c.tint_2)).child(foot)
}

/// The tool looked at, under the tabs of those open, `width` wide: the run, or what the session that leads it has.
fn work(app: &Snowkite, shown: &Shown, width: f32, cx: &mut Cx<Snowkite>) -> El {
    let lead = &shown.lead.id;
    let panel = match shown.side {
        PanelView::Changes => git::panel::GitPanel::of(app, lead, cx),
        PanelView::Files => folder::Files::of(app, lead, cx),
        PanelView::Browser => {
            let draft = writes(app, shown.run).then(|| run_draft(&shown.run.id));
            browser::panel(app, lead, draft.as_deref(), cx)
        }
        PanelView::Pages => claude_pages::Pages::of(app, lead, cx),
        PanelView::Simulator => {
            // the pictures taken go to the message of the group
            let draft = writes(app, shown.run).then(|| run_draft(&shown.run.id));
            simulator::panel(app, lead, draft.as_deref(), cx)
        }
        _ => flow(app, shown, shown.split, cx),
    };
    let whole = col().key(format!("work-{lead}")).role("region").label(t().focus.panel_tabs).h_full().fill(app.look.theme.colors.canvas);
    let tabs = session_window::room_tabs(app, shown.lead, shown.split, shown.several, width);
    whole.child(tabs).child(col().w_full().grow(1.0).min_h(0.0).child(panel))
}

/// The conversation, and beside it the run, or what its lead changed, browses or published.
fn split(app: &Snowkite, shown: &Shown, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let id = &shown.run.id;
    let width = shown.width;
    let most = width - LEAST.1;
    let taken = (width * shown.view.share.unwrap_or(0.5)).clamp(LEAST.0, most);
    let content = thread::thread(app, shown, cx);
    let talk = col().w(taken).h_full().child(col().key(format!("content-{id}")).w_full().grow(1.0).min_h(0.0).child(content)).child(foot(app, shown, cx));

    let beside = work(app, shown, width - taken - 1.0, cx).grow(1.0).min_w(0.0);
    let (moved, ended, reset) = (id.clone(), id.clone(), id.clone());
    let share = |app: &mut Snowkite, run: &str, share: Option<f32>| {
        if let Some(view) = app.room.views.get_mut(run) {
            view.share = share;
        }
    };
    let handle = ResizeHandle::new(&format!("split-{id}"), t().session.detail.resize_split, taken, LEAST.0..=most)
        .on_move(move |app: &mut Snowkite, size, _| {
            let whole = app.room.width(&moved);
            share(app, &moved, (whole > 0.0).then_some(size / whole));
        })
        .on_end(move |app: &mut Snowkite, tx| {
            let share = app.room.views.get(&ended).and_then(|view| view.share);
            app.act(tx, |desk| desk.keep("splitShare", json!(share)));
        })
        .on_reset(move |app: &mut Snowkite, tx| {
            share(app, &reset, None);
            app.act(tx, |desk| desk.keep("splitShare", Value::Null));
        });
    let whole = row().key(format!("split-of-{id}")).w_full().grow(1.0).min_h(0.0).child(talk).child(el().w(1.0).h_full().fill(c.tint_2)).child(beside);
    whole.child(handle.build(theme).absolute(taken - 4.5, 0.0))
}

/// Who does what in the run a session belongs to, above its conversation: the way back to its group.
pub fn bar(app: &Snowkite, session: &str, cx: &mut Cx<Snowkite>) -> El {
    let found = find_session(app, session).and_then(|session| Some((session, find_run(app, &session.team.as_ref()?.run_id)?)));
    let Some((session, run)) = found else { return el() };
    let halt = halt(app, &run.id, cx);
    head::bar(app, run, session, halt)
}

/// The button that holds this run or lets it go on.
pub fn halt(app: &Snowkite, run: &str, _: &mut Cx<Snowkite>) -> El {
    let Some(run) = find_run(app, run).filter(|run| run.ended != Some(true) && allowed(app, "haltTeamRun")) else { return el() };
    let words = &t().teams.run;
    let halted = run.halted == Some(true);
    let button = Button::new(format!("halt-{}", run.id), if halted { words.r#continue } else { words.stop }).small();
    let button = if halted { button.icon(icons::play()).tone(Tone::Primary) } else { button.icon(icons::stop()).tone(Tone::Danger).help(words.stop_hint) };
    button.on_press(head::hold(&run.id, halted)).build(&app.look.theme)
}
