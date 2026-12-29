//! The Git panel of a session (`src/command/GitPanel.tsx`, `GitSteps.tsx`, `GitParts.tsx`): its five steps, from the
//! changes to the merge.
//!
//! What it shows is asked for while it is drawn, and no longer: [`following`]. An action waits for its end, once, with
//! what is done then: [`act`].

mod changes;
mod commit;
pub mod parts;
mod review;
mod steps;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::{Rc, Weak};

use rune::{Cx, El, Key, KeyEvent, KeyHandler, LiveRegion, ScrollSpec, TextEdit, TextStyle, Tx, TxHandler, col, el, row, text};
use snowkite_core::help::format::home_relative;
use snowkite_core::protocol::{ClientMessage, Forge, GitAction, GitOutcome, GitState, PrAction, PullRequestState, Session, SessionState};
use snowkite_core::state::Change;
use snowkite_core::state::git::places::{Place as Where, counts_of, is_ticked, places_of, tone_of};
use snowkite_core::state::git::steps::{Flow, Status, Step, flow_of, live_link};
use snowkite_core::state::git::{self, PrEntry, Source, places};
use snowkite_core::state::list::pending::git_summary;
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::reach_of;
use snowkite_core::words::t;

use crate::kit::{Button, Tone, icon_button, segmented};
use crate::screens::decoration::ground::empty_in_halo;
use crate::screens::git::{code, pull_request};
use crate::screens::shared::marks::{away_note, can};
use crate::theme::{Theme, sizes};
use crate::{Panel, Place, Snowkite, icons, kit};

pub use changes::file_list;
use parts::{Choice, MainAction};

/// Seconds between two readings of the pull request shown.
const READ_EVERY: f64 = 30.0;
/// Seconds the changes rest before a message is proposed for them.
const SUGGEST_AFTER: f64 = 1.2;
/// Seconds a first press waits for the second.
const SURE_FOR: f64 = 4.0;

type Then = Box<dyn FnOnce(&mut Snowkite, GitOutcome, &mut Tx)>;

/// What the panel of each session keeps, by the session's id.
#[derive(Default)]
pub struct GitPanel {
    /// what is asked for as long as an element that shows it is there
    wants: RefCell<Vec<Weak<Want>>>,
    /// the sessions whose number of files was asked for
    counted: RefCell<BTreeSet<String>>,
    asked: Vec<(Want, Stamp)>,
    /// what is done at the end of each action, by its id
    then: BTreeMap<String, Then>,
    /// the place last shown, until the user picks one
    first: BTreeMap<String, String>,
    steps: BTreeMap<String, Opened>,
    /// what the user opened or closed, by its key
    unfolded: BTreeMap<String, bool>,
    sure: Option<Sure>,
    /// the file the pointer is on, and the one the keyboard is in: they show what undoes them
    pointed: Option<String>,
    within: Option<String>,
    /// the file whose changes were undone last in each list, and what brings them back
    undone: BTreeMap<String, (String, String)>,
    /// what taking the base in ran into, by session and root
    updates: BTreeMap<(String, String), changes::Update>,
    commits: BTreeMap<String, commit::Box>,
    messages: BTreeMap<String, Message>,
    /// the changes a message was proposed for: asked once for the same ones
    suggested: HashSet<String>,
    /// the sessions whose review waits for an answer
    reviews: BTreeSet<String>,
    /// the settings of the autopilot open: their session and their window
    pilot: Option<(String, Option<String>)>,
    /// what the step being drawn puts at the foot of the panel, and what Cmd+Enter does there
    foot: RefCell<Vec<El>>,
    main: RefCell<Option<TxHandler>>,
}

/// Something the server is asked for while it is shown.
#[derive(Debug, Clone, PartialEq)]
pub enum Want {
    /// the repositories of a session
    State(String),
    /// the files of a range or of a pull request, in the repository of a session
    Files {
        session: String,
        root: String,
        source: Source,
    },
    PullRequest {
        session: String,
        url: String,
    },
    /// a message for what is ticked
    Message(String),
}

/// When something was last asked for: again once one of these moved.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Stamp {
    reach: u64,
    turns: u64,
    stale: u64,
    at: f64,
}

struct Sure {
    key: String,
    /// none until the clock is known
    until: Option<f64>,
}

/// The step the user opened, or none, while the work was `at` a step of a place.
struct Opened {
    place: String,
    at: Step,
    step: Option<Step>,
}

/// A message being typed, and the text it was last given or gave.
#[derive(Default)]
struct Message {
    edit: TextEdit,
    synced: String,
}

/// What a session's panel is about.
struct On<'a> {
    session: &'a Session,
    state: &'a GitState,
    places: Vec<Where<'a>>,
    place: Where<'a>,
    link: Option<&'a snowkite_core::protocol::PullRequestLink>,
    entry: Option<&'a PrEntry>,
    flow: Flow,
    can_act: bool,
}

impl On<'_> {
    fn working(&self) -> bool {
        matches!(self.session.state, SessionState::Work | SessionState::Perm)
    }

    fn theirs(&self) -> bool {
        self.entry.and_then(|entry| entry.detail.as_ref()).is_some_and(|detail| !detail.mine)
    }
}

/// The keys of the panel of a session: several are open side by side.
pub fn panel(session: &str) -> String {
    format!("git-{session}")
}

fn find<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

/// The place shown: the one picked, else the one shown before, else the first with work of this session.
fn current<'a>(app: &Snowkite, id: &str, places: &[Where<'a>]) -> Option<Where<'a>> {
    let view = app.state.git.view(id);
    let key = view.root.as_ref().or(view.url.as_ref()).or(app.git_panel.first.get(id));
    let picked = key.and_then(|key| places.iter().find(|place| place.key == *key));
    let written = || places.iter().find(|place| place.repo.is_some_and(|repo| repo.files.iter().any(|file| file.mine)));
    picked.or_else(written).or(places.first()).cloned()
}

fn places<'a>(session: &'a Session, state: &'a GitState) -> Vec<Where<'a>> {
    places_of(&state.repos, session.pull_requests.as_deref().unwrap_or_default())
}

/// None until its repositories are known, and when it has none.
fn on<'a>(app: &'a Snowkite, id: &str) -> Option<On<'a>> {
    let session = find(app, id)?;
    let state = app.state.git.state(id)?;
    let places = places(session, state);
    let place = current(app, id, &places)?;
    let link = live_link(&place);
    let entry = link.and_then(|link| app.state.git.pull_request(id, &link.url));
    let flow = flow_of(state, &place, entry);
    Some(On { session, state, places, link, entry, flow, place, can_act: can(&app.state.store, "gitAct", session.machine.as_deref()) })
}

/// Asks for something as long as `el` is there: at once, and again when it may have changed.
pub fn following(app: &Snowkite, want: Want, el: El) -> El {
    // the clock is asked for by `poll`, which has run for this frame
    if !app.git_panel.asked.iter().any(|(asked, _)| *asked == want)
        && let Some(wake) = &app.waker
    {
        wake();
    }
    let want = Rc::new(want);
    app.git_panel.wants.borrow_mut().push(Rc::downgrade(&want));
    // held by the element: gone with it
    el.on_layout_any(move |_, tx| {
        let _ = &want;
        tx.live_only();
    })
}

/// Asks the server for an action on a session's repositories; `then` is told how it ended, once: at once when it could
/// not leave, and as failed when the connection was lost meanwhile.
pub fn act(app: &mut Snowkite, session: &str, action: GitAction, tx: &mut Tx, then: impl FnOnce(&mut Snowkite, GitOutcome, &mut Tx) + 'static) {
    let session_id = session.to_owned();
    ask(app, session, move |id| ClientMessage::GitAct { session_id, id, action }, tx, Box::new(then));
}

/// The same on a pull request.
pub fn act_pr(app: &mut Snowkite, session: &str, url: &str, action: PrAction, tx: &mut Tx, then: impl FnOnce(&mut Snowkite, GitOutcome, &mut Tx) + 'static) {
    let (session_id, url) = (session.to_owned(), url.to_owned());
    ask(app, session, move |id| ClientMessage::PrAct { session_id, url, id, action }, tx, Box::new(then));
}

fn ask(app: &mut Snowkite, session: &str, message: impl FnOnce(String) -> ClientMessage, tx: &mut Tx, then: Then) {
    let (id, _) = app.state.edit(|state, _| state.git.ask(session, &state.store));
    app.git_panel.then.insert(id.clone(), then);
    let message = message(id.clone());
    if !app.act(tx, |desk| desk.send(&message)) {
        app.state.git.unask(&id);
        if let Some(then) = app.git_panel.then.remove(&id) {
            then(app, GitOutcome { why: Some(t().git.offline.to_owned()), ..GitOutcome::default() }, tx);
        }
    }
}

/// Reads again all that the panel shows.
fn refresh(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let url = on(app, id).and_then(|on| on.link).map(|link| link.url.clone());
    let session_id = id.to_owned();
    app.act(tx, |desk| {
        desk.send(&ClientMessage::Git { session_id: session_id.clone() });
        if let Some(url) = url {
            desk.send(&ClientMessage::Pr { session_id, url, known: false });
        }
    });
}

impl Want {
    fn session(&self) -> &str {
        match self {
            Self::State(session) | Self::Message(session) | Self::Files { session, .. } | Self::PullRequest { session, .. } => session,
        }
    }

    fn message(&self) -> Option<ClientMessage> {
        let session_id = self.session().to_owned();
        match self {
            Self::State(_) => Some(ClientMessage::Git { session_id }),
            Self::Files { root, source: Source::Range(range), .. } => Some(ClientMessage::GitFiles { session_id, root: root.clone(), range: range.clone() }),
            Self::Files { source: Source::Pr(url), .. } => Some(ClientMessage::PrFiles { session_id, url: url.clone() }),
            Self::PullRequest { url, .. } => Some(ClientMessage::Pr { session_id, url: url.clone(), known: true }),
            Self::Files { source: Source::Work, .. } | Self::Message(_) => None,
        }
    }

    /// Whether it is time to ask again. `now`: what it would be asked under.
    fn is_due(&self, before: &Stamp, now: &Stamp) -> bool {
        before.reach != now.reach
            || match self {
                Self::State(_) => (before.turns, before.stale) != (now.turns, now.stale),
                Self::Files { .. } => before.stale != now.stale,
                Self::PullRequest { .. } => now.at - before.at >= READ_EVERY,
                Self::Message(_) => false,
            }
    }
}

/// Asks for what is shown and was not asked for, or may have changed since.
fn ask_wanted(app: &mut Snowkite, now: f64, tx: &mut Tx) {
    let mut wanted: Vec<Want> = vec![];
    let held = app.state.desk.held();
    let counted = app.git_panel.counted.get_mut();
    counted.retain(|id| held.contains(id));
    let counted: Vec<Want> = counted.iter().cloned().map(Want::State).collect();
    let wants = app.git_panel.wants.get_mut();
    wants.retain(|want| want.strong_count() > 0);
    for want in wants.iter().filter_map(Weak::upgrade).map(|want| (*want).clone()).chain(counted) {
        if !wanted.contains(&want) {
            wanted.push(want);
        }
    }
    let live = app.state.store.connection() == Connection::Live;
    let mut asked = std::mem::take(&mut app.git_panel.asked);
    let mut due = vec![];
    // gone, or its computer is: asked again when it is back
    asked.retain(|(want, _)| wanted.contains(want));
    for want in wanted {
        let session = find(app, want.session());
        let reach = session.filter(|_| live).and_then(|session| Some((reach_of(&app.state.store, session.machine.as_deref())?, session.turns)));
        let Some((reach, turns)) = reach else {
            asked.retain(|(other, _)| *other != want);
            continue;
        };
        let stamp = Stamp { reach, turns, stale: app.state.git.stale(want.session()), at: now };
        let repeats = matches!(want, Want::PullRequest { .. });
        match asked.iter_mut().find(|(other, _)| *other == want) {
            Some((_, before)) if want == Want::Message(want.session().to_owned()) => {
                if now - before.at >= SUGGEST_AFTER {
                    due.push(want);
                } else {
                    tx.wake_at(before.at + SUGGEST_AFTER);
                }
                continue;
            }
            // nobody sees it: read when somebody does
            Some((_, before)) if !want.is_due(before, &stamp) || (repeats && before.reach == reach && !tx.window_visible()) => {
                if repeats && tx.window_visible() {
                    tx.wake_at(before.at + READ_EVERY);
                }
                continue;
            }
            Some((_, before)) => *before = stamp,
            None => asked.push((want.clone(), stamp)),
        }
        match want {
            Want::Message(_) => tx.wake_at(now + SUGGEST_AFTER),
            _ if repeats => {
                tx.wake_at(now + READ_EVERY);
                due.push(want);
            }
            _ => due.push(want),
        }
    }
    app.git_panel.asked = asked;
    for want in due {
        match want.message() {
            Some(message) => drop(app.act(tx, |desk| desk.send(&message))),
            None => commit::propose(app, want.session(), tx),
        }
    }
}

impl Place for GitPanel {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let (session, _) = app.git_panel.pilot.as_ref().filter(|(_, window)| window.as_deref() == cx.window_key())?;
        let on = on(app, session).filter(has_autopilot)?;
        // the head draws the button, and what it opens is drawn here, over the whole window
        let mut layer = vec![];
        steps::autopilot(app, &on, &mut layer);
        Some(el().absolute(0.0, 0.0).w_full().h_full().children(layer))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Git(git::Change::Done(id)) => {
                if let Some(then) = app.git_panel.then.remove(id)
                    && let Some(outcome) = app.state.git.take_done(id)
                {
                    then(app, outcome, tx);
                }
            }
            Change::Git(git::Change::State(id)) => {
                let shown = on(app, id).map(|on| on.place.key.to_owned());
                if let Some(shown) = shown {
                    app.git_panel.first.insert(id.clone(), shown);
                }
            }
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        let sure = app.git_panel.sure.as_mut().map(|sure| *sure.until.get_or_insert(now + SURE_FOR));
        let forgotten = sure.is_some_and(|until| now >= until);
        match sure {
            Some(_) if forgotten => app.git_panel.sure = None,
            Some(until) => tx.wake_at(until),
            None => {}
        }
        ask_wanted(app, now, tx);
        forgotten
    }
}

impl Panel for GitPanel {
    /// The panel in the place of the conversation: the file open is read in it.
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        if app.state.git.opened(id).is_some() && app.state.git.state(id).is_some() {
            let shown = code::GitCode::of(app, id, cx);
            return following(app, Want::State(id.to_owned()), col().w_full().grow(1.0).min_h(0.0).child(shown));
        }
        beside(app, id, cx)
    }
}

/// The panel beside the conversation, in whose place the file open is read.
pub fn beside(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().git;
    let all = col().key(panel(id)).w_full().grow(1.0).min_h(0.0).role("region").label(words.title);
    let Some(session) = find(app, id) else { return all };
    let all = following(app, Want::State(id.to_owned()), all);
    let away = |words| away_note("git-away", session.machine.as_deref(), words, &app.state.store, theme).map(|note| col().w_full().px(16.0).pb(8.0).child(note));
    let Some(state) = app.state.git.state(id) else {
        if let Some(away) = away(None) {
            return all.child(away.pt(8.0));
        }
        return all.child(body().child(centered(empty_in_halo(app, &format!("git-reading-{id}"), icons::branch(), words.reading, None, true, cx))));
    };
    let Some(on) = on(app, id) else {
        let none = empty_in_halo(app, &format!("git-none-{id}"), icons::branch(), words.work.no_repository, Some(words.work.no_repository_text), false, cx);
        return all.children(away(None)).child(body().child(centered(none)).children(changes::outside(app, &state.outside)));
    };
    app.git_panel.foot.borrow_mut().clear();
    app.git_panel.main.borrow_mut().take();
    let mut all = all.child(head(app, &on)).children(away(None)).children((on.places.len() > 1).then(|| picker(app, &on)));
    if let Some(link) = on.link.filter(|link| link.forge == Forge::Github) {
        all = following(app, Want::PullRequest { session: id.to_owned(), url: link.url.clone() }, all.child(shown(app, &on, cx)));
    } else {
        all = all.child(shown(app, &on, cx));
    }
    let main = app.git_panel.main.borrow_mut().take();
    let Some(main) = main else { return all };
    all.on_key_handler(KeyHandler::from_erased(move |state, event: &KeyEvent, tx| {
        let does = event.key == Key::Enter && (event.mods.cmd || event.mods.ctrl);
        if does {
            main.call(state, tx);
        }
        does
    }))
}

/// How many files of this session's repositories are not committed, for its button and its tab; none until known. They
/// are asked for while this is drawn.
pub fn count(app: &Snowkite, session: &str) -> Option<usize> {
    if app.git_panel.counted.borrow_mut().insert(session.to_owned())
        && let Some(wake) = &app.waker
    {
        wake();
    }
    let state = app.state.git.state(session)?;
    Some(state.repos.iter().flat_map(|repo| &repo.files).filter(|file| file.mine).count())
}

fn body() -> El {
    col().key("git-body").w_full().grow(1.0).min_h(0.0).px(16.0).pt(16.0).pb(24.0).scroll(ScrollSpec::default())
}

/// In the middle of the room left.
fn centered(empty: El) -> El {
    col().w_full().grow(1.0).justify_center().child(empty)
}

fn has_autopilot(on: &On) -> bool {
    let there = match on.link {
        Some(link) => link.forge == Forge::Github && link.state != PullRequestState::Closed,
        None => on.place.repo.and_then(|repo| repo.remote.as_ref()).is_some_and(|remote| remote.forge.is_none()),
    };
    there && on.can_act && !on.flow.over && !on.theirs()
}

/// The repository, its branch and where it goes, and the autopilot.
fn head(app: &Snowkite, on: &On) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git;
    let repo = on.place.repo;
    let whole = repo.map(|repo| home_relative(&repo.root)).or(on.link.map(|link| link.repo.clone())).unwrap_or_default();
    let name = text(on.place.repo_name().to_owned()).font(sizes::BODY).color(c.text_secondary).truncate().shrink().min_w(48.0).max_w(176.0).help(whole);
    let branch = match repo {
        Some(repo) => repo.branch.clone().unwrap_or_else(|| words.detached.to_owned()),
        None => on.link.and_then(|link| link.head.clone()).unwrap_or_default(),
    };
    let branch_name = text(branch.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).truncate().shrink().min_w(0.0).help(branch);
    let base = on.link.and_then(|link| link.base.as_ref()).or(repo.and_then(|repo| repo.base.as_ref())).filter(|_| !repo.is_some_and(|repo| repo.on_base));
    let into = base.map(|base| text((words.into)(base)).font(sizes::BODY).color(c.text_muted).truncate().shrink_by(4.0).min_w(0.0));
    let pilot = has_autopilot(on).then(|| steps::autopilot(app, on, &mut vec![]));
    row()
        .w_full()
        .min_h(44.0)
        .px(12.0)
        .gap(sizes::SPACE_2)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(name)
        .child(icons::sized(icons::branch(), sizes::ICON_SM).color(c.text_secondary))
        .child(branch_name)
        .children(into)
        .child(el().grow(1.0))
        .children(pilot)
}

/// Which repository, when there are several: side by side up to three, else in a list.
fn picker(app: &Snowkite, on: &On) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git;
    let id = &on.session.id;
    let mark = |place: &Where| place.link.map(|link| tone_of(link, app.state.git.pull_request(id, &link.url)));
    let picker = if on.places.len() <= 3 {
        let choices = on.places.iter().map(|place| {
            let help = place.repo.map(|repo| home_relative(&repo.root)).or(place.link.map(|link| link.title.clone())).unwrap_or_default();
            let choice = kit::Choice::new(place.key, place.name.clone()).help(help);
            match mark(place) {
                Some(tone) => choice.mark(parts::dot(tone, theme)),
                None => choice,
            }
        });
        let keys: Vec<(String, bool)> = on.places.iter().map(|place| (place.key.to_owned(), place.repo.is_none())).collect();
        let whose = id.clone();
        let chosen = on.places.iter().position(|place| place.key == on.place.key);
        segmented("git-places", words.places, choices.collect(), chosen)
            .on_choose(move |app: &mut Snowkite, at, _| {
                if let Some((key, alone)) = keys.get(at) {
                    app.state.git.show_place(&whose, key, *alone);
                }
            })
            .build(theme)
    } else {
        let look = row().h(sizes::HEIGHT).px(sizes::SPACE_2).gap(6.0).max_w(208.0).items_center().radius(sizes::RADIUS_SM).fill(c.tint_2).hover_fill(c.tint_3);
        let look = look.focus_ring(2.0, 2.0, c.focus).help(words.places).children(mark(&on.place).map(|tone| parts::dot(tone, theme)));
        let look = look.child(text(on.place.name.clone()).font(sizes::LABEL).color(c.text).truncate().shrink().min_w(0.0));
        let look = look.child(icons::sized(icons::chevron_down(), sizes::ICON_XS).color(c.text_muted));
        let button = rune_kit::headless::Button::new(look).label(format!("{}, {}", words.places, on.place.name)).build();
        let id = id.clone();
        let list = move |app: &Snowkite| {
            let Some(on) = self::on(app, &id) else { return vec![] };
            let choices = on.places.iter().map(|place| {
                let (whose, key, alone) = (id.clone(), place.key.to_owned(), place.repo.is_none());
                let said = place.repo.map(|repo| repo.branch.clone().unwrap_or_default()).or(place.link.map(|link| link.title.clone())).unwrap_or_default();
                Choice::new(place.name.clone(), move |app, _| app.state.git.show_place(&whose, &key, alone)).text(said).checked(place.key == on.place.key)
            });
            choices.collect()
        };
        parts::choice_menu(format!("git-places-{}", on.session.id), words.places, button, false, list)
    };
    row().w_full().px(16.0).py(8.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], c.border).child(picker)
}

/// The steps, and what is at the foot.
fn shown(app: &Snowkite, on: &On, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().git;
    let id = &on.session.id;
    let all = col().w_full().grow(1.0).min_h(0.0);
    if let Some(link) = on.link.filter(|_| on.theirs()) {
        let theirs = pull_request::other(app, id, &link.url, cx);
        let foot = std::mem::take(&mut *app.git_panel.foot.borrow_mut());
        return all.child(col().w_full().grow(1.0).min_h(0.0).child(theirs)).children((!foot.is_empty()).then(|| footer(foot, theme)));
    }
    let On { flow, link, .. } = on;
    let repo = on.place.repo;
    let now = flow.steps.iter().position(|step| *step == flow.step).unwrap_or_default();
    let open = match app.git_panel.steps.get(id) {
        Some(opened) if opened.at == flow.step && opened.place == on.place.key => opened.step,
        _ => (!flow.over).then_some(flow.step),
    };
    let detail = on.entry.and_then(|entry| entry.detail.as_ref());
    let steps = flow.steps.iter().enumerate().map(|(at, step)| {
        let passed = at > now && link.is_some() && matches!(step, Step::Review | Step::Pull);
        let reachable = match step {
            Step::Changes => repo.is_some(),
            Step::Review => repo.is_some() && (at <= now || link.is_some()),
            _ => at <= now || (link.is_some() && *step != Step::Merge),
        };
        let note = match step {
            Step::Changes => repo.and_then(|repo| {
                let ticks = app.state.git.ticks(id);
                if flow.step == Step::Changes && !repo.files.is_empty() {
                    let picked = repo.files.iter().filter(|file| is_ticked(ticks, &repo.root, file)).count();
                    Some((words.steps.picked)(picked as f64, repo.files.len() as f64))
                } else {
                    (!repo.commits.is_empty()).then(|| (words.steps.sent)(repo.commits.len() as f64))
                }
            }),
            Step::Review => repo.and_then(|repo| repo.reviewed.as_ref()).and_then(|end| words.steps.reviewed.get(end.as_str())).map(str::to_owned),
            Step::Pull => link.map(|link| format!("#{}", link.number)),
            Step::Feedback => (flow.step == Step::Merge).then(|| words.steps.green.to_owned()),
            Step::Merge => None,
        };
        let content = (open == Some(*step) && reachable).then(|| match (step, repo, link) {
            (Step::Changes, Some(repo), _) => changes::view(app, on, repo),
            (Step::Review, Some(repo), _) => review::view(app, on, repo),
            (Step::Pull, _, Some(link)) => pull_request::step(app, id, &link.url, cx),
            (Step::Pull, Some(repo), None) => pull_request::create(app, id, &repo.root, cx),
            (Step::Feedback, _, Some(link)) => pull_request::feedback(app, id, &link.url, cx),
            (Step::Merge, _, Some(link)) if detail.is_some() => pull_request::merge(app, id, &link.url, cx),
            _ => el(),
        });
        steps::Drawn { step: *step, note, done: flow.over || at < now || passed, reachable, content }
    });
    let steps: Vec<steps::Drawn> = steps.collect();
    let over = link.filter(|_| flow.over && detail.is_some()).map(|link| pull_request::ended(app, id, &link.url, cx));
    let (title, more) = flow.status.words();
    let timeline = steps::timeline(app, on, status(app, on, &title, &more), steps, cx);
    let all = all
        .child(body().pt(0.0).child(timeline).children(over).children(to_finish(app, on.session)))
        .children(code::pending_comments(app, id, cx).filter(|_| app.state.git.opened(id).is_none()));

    let foot = std::mem::take(&mut *app.git_panel.foot.borrow_mut());
    if !on.can_act {
        app.git_panel.main.borrow_mut().take();
        return all;
    }
    let turns = |on: bool| {
        let id = id.clone();
        move |app: &mut Snowkite, tx: &mut Tx| steps::turn(app, &id, on, tx)
    };
    if flow.driving {
        // nothing is asked of the user, by the keyboard either
        app.git_panel.main.borrow_mut().take();
        let watches = matches!(flow.status, Status::Nothing | Status::Checking { .. } | Status::Waiting { .. } | Status::Elsewhere(_) | Status::Ready { .. } | Status::Reading);
        let said = text(if watches { words.autopilot.watching } else { words.autopilot.driving }).font(sizes::BODY).color(theme.colors.text_muted).truncate().grow(1.0).min_w(0.0);
        let take = Button::new("git-take-over", words.autopilot.take_over).on_press(turns(false)).build(theme);
        return all.child(footer(vec![row().w_full().gap(sizes::SPACE_2).items_center().child(said).child(take)], theme));
    }
    if let Status::Stopped { problem, .. } = &flow.status {
        app.git_panel.main.borrow_mut().take();
        let log = problem.clone().filter(|problem| problem.contains('\n')).map(|problem| parts::notice(places::Tone::Warn, &title, None, Some(problem), vec![], theme));
        let again = MainAction::new(words.autopilot.again, turns(true)).left(words.autopilot.take_over, turns(false)).build(app);
        return all.child(footer(log.into_iter().chain([again]).collect(), theme));
    }
    all.children((!foot.is_empty()).then(|| footer(foot, theme)))
}

fn footer(children: Vec<El>, theme: &Theme) -> El {
    col().w_full().px(16.0).pt(12.0).pb(16.0).gap(sizes::SPACE_2).border_sides([1.0, 0.0, 0.0, 0.0], theme.colors.border).children(children)
}

/// What is said of the work, how much was written, and reading it all again.
fn status(app: &Snowkite, on: &On, title: &str, more: &str) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let ink = if on.flow.tone == places::Tone::Idle { c.text } else { parts::tone_color(on.flow.tone, theme).mix(c.text, 0.45) };
    let title = text(title.to_owned()).font(sizes::STRONG).color(ink).truncate().shrink().min_w(0.0).help_when_truncated(title.to_owned());
    let more = (!more.is_empty()).then(|| parts::quiet(more, theme).truncate().shrink().min_w(0.0).help(more.to_owned()));
    let said = row().grow(1.0).min_w(0.0).gap(sizes::SPACE_2).items_center().role("status").live_region(LiveRegion::Polite).child(title).children(more);
    let (added, removed) = counts_of(on.place.repo.iter().flat_map(|repo| &repo.files).filter(|file| file.mine));
    let counts = (on.flow.step == Step::Changes && added + removed > 0).then(|| parts::line_counts(added, removed, false, &theme.colors));
    let id = on.session.id.clone();
    let again = icon_button("git-refresh", t().git.refresh, icons::refresh()).on_press(move |app: &mut Snowkite, tx: &mut Tx| refresh(app, &id, tx)).build(theme);
    row().w_full().min_h(52.0).pt(sizes::SPACE_2).pl(32.0).gap(sizes::SPACE_2).items_center().child(said).children(counts).child(again)
}

/// What the session leaves to do: its lines, and what git says of its folder.
fn to_finish(app: &Snowkite, session: &Session) -> Option<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let mut items: Vec<String> = session.pending.iter().flatten().map(|item| item.text.clone()).collect();
    if items.is_empty() {
        return None;
    }
    items.extend(session.git.as_ref().and_then(git_summary));
    let words = &t().focus;
    let whose = session.id.clone();
    let later = Button::new("git-later", words.to_finish_later).tone(Tone::Quiet).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        let Some(session) = find(app, &whose).cloned() else { return };
        let (_, effects) = app.state.edit(|state, effects| state.list.put_off(&session, effects));
        app.apply(effects, tx);
    });
    let title = text(words.to_finish).font(sizes::STRONG).color(c.text).grow(1.0);
    let head = row().w_full().gap(8.0).items_center().child(icons::sized(icons::plan(), sizes::ICON_SM).color(c.accent)).child(title).child(later.build(theme));
    let lines = items.into_iter().map(|item| {
        let words = |words: String| text(words).font(sizes::SMALL).color(c.text_secondary);
        row().w_full().role("listitem").pl(4.0).gap(6.0).items_start().child(words("•".into()).a11y_hidden()).child(words(item).wrap().grow(1.0).min_w(0.0))
    });
    let all = col().key("git-finish").w_full().mt(12.0).role("region").label(words.to_finish).padding(12.0).gap(6.0).border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2);
    Some(all.child(head).child(col().w_full().role("list").gap(4.0).children(lines.collect::<Vec<_>>())))
}
