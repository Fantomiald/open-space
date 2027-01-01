//! The pipeline editor, and the same canvas showing a run (`src/command/TeamFlow.tsx`).
//!
//! The editor keeps the draft of each pipeline it shows, its steps back, and saves it by itself. What is around it is its
//! page's: the head over the canvas, the panel shown while no step is open, and the field over the canvas ([`Around`]).
//! The page reads and changes the draft with [`draft`], [`change`], [`problem`] and [`saving`], and makes a new pipeline
//! with the id [`NEW`], then [`create`].
//!
//! Where the cards go and which links there are is `snowkite_core::state::teams::graph`; what Rune's node graph gives and what
//! is missing in it: `docs/native/graph.md`.

mod add;
mod board;
mod cards;
mod draft;
mod fields;
mod panel;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{Color, Cx, DragHandler, El, Key, KeyEvent, LineCap, PointerButton, Shape, Tx, WheelEvent, canvas, canvas_live, col, el, row, text};
use rune_kit::headless::node_graph::{GridStyle, NodeGraph, NodeGraphLook, PortStyle, eval_cubic};
use snowkite_core::protocol::TeamInput;
use snowkite_core::state::teams::Change as Teams;
use snowkite_core::state::teams::graph as shapes;
use snowkite_core::state::teams::graph::{LEAD, START};
use snowkite_core::state::teams::{edit, runs};
use snowkite_core::state::{Change, Effects, store};
use snowkite_core::words::t;

use crate::kit::autosave::{Saving, Status};
use crate::kit::{Button, icon_button, over};
use crate::screens::menus::{Item, MenuItems, context_menu};
use crate::screens::pipelines::page;
use crate::screens::shared::marks::can;
use crate::screens::window::out;
use crate::theme::{Theme, sizes};
use crate::{Place, Snowkite, icons};

pub use board::plan;
use board::{ADD, Aim, Board, Did, GHOST, GRID, PAUSE};
use cards::Scene;
pub use cards::{model_badge, wait_name};
use draft::{AddAt, Draft, duplicated, unlink};
pub use draft::{NEW, error_words};

/// The page's zoom limits, and what a press on its buttons does.
const ZOOM: [f32; 2] = [0.3, 1.5];
const STEP: f32 = 1.2;
/// How often the times of a run are read again, in seconds.
const TICK: f64 = 30.0;
/// How wide the panel beside the canvas is.
const PANEL: f32 = 268.0;
/// In a window no wider than this the panel is a sheet over the foot of the canvas, this much of it.
const NARROW: f32 = 960.0;
const SHEET: f32 = 0.72;

/// Told the id of a step, or of an agent.
pub type Go = Rc<dyn Fn(&mut Snowkite, &str, &mut Tx)>;

/// What its page puts around the editor.
#[derive(Default)]
pub struct Around {
    /// over the canvas, beside the panel
    pub head: Option<El>,
    /// the panel while no step is open
    pub side: Option<El>,
    /// the field over the foot of the canvas
    pub prompt: Option<El>,
    /// opens an agent of the library
    pub agent: Option<Go>,
    /// the page draws what is open ([`opened`]) in its own column, not beside the canvas
    pub apart: bool,
}

/// How a run is shown.
#[derive(Clone)]
pub struct Run {
    /// always in a column, not only when it does not fit sideways
    pub upright: bool,
    /// opens a step: an agent's session, a script's result
    pub open: Go,
    /// gives the user's go to a step
    pub go: Option<Go>,
}

/// A pane on a window.
#[derive(Clone)]
struct Pane {
    /// a run's: always in a column, or not
    run: Option<bool>,
    rect: [f32; 4],
    window: Option<String>,
}

#[derive(Default)]
pub struct Graph {
    /// by the id of a pipeline or of a run
    boards: BTreeMap<String, Board>,
    /// the panes drawn before the server spoke of what they show
    waiting: BTreeMap<String, Pane>,
    /// where what is asked of a board that is gone goes
    nowhere: Board,
    ticked: f64,
    /// the pipelines of this connection were heard: the server says it is there a moment before
    heard: bool,
    /// `--part graph`: the pipeline and the run shown
    part: (Option<String>, Option<String>),
}

impl Graph {
    fn board(&mut self, id: &str) -> &mut Board {
        if self.boards.contains_key(id) { self.boards.get_mut(id).expect("just seen") } else { &mut self.nowhere }
    }
}

fn manages(app: &Snowkite) -> bool {
    can(&app.state.store, "saveTeam", None)
}

/// Does something to a board, with the rest of the app at hand. None when it is gone.
fn on<R>(app: &mut Snowkite, id: &str, act: impl FnOnce(&mut Board, &mut Snowkite) -> R) -> Option<R> {
    let mut board = app.graph.boards.remove(id)?;
    let answer = act(&mut board, app);
    app.graph.boards.insert(id.to_owned(), board);
    Some(answer)
}

fn sync(board: &mut Board, app: &Snowkite) {
    board.sync(&app.state, manages(app) && board.draft.is_some(), &app.look.theme.colors);
}

/// The draft of this pipeline as changed in the editor, none while it was never shown.
pub fn draft<'a>(app: &'a Snowkite, team: &str) -> Option<&'a TeamInput> {
    app.graph.boards.get(team)?.draft.as_ref().map(|draft| &draft.input)
}

/// Changes the draft, in one step back. `field`: the one it was typed in, none for a click.
pub fn change(app: &mut Snowkite, team: &str, next: TeamInput, field: Option<&str>, tx: &mut Tx) {
    on(app, team, |board, app| {
        if board.draft.as_mut().is_some_and(|draft| draft.change(next, field, tx)) {
            sync(board, app);
        }
    });
    tell_page(app, team, tx);
}

/// The canvas and the settings of its page show one pipeline: what changed here is told there.
fn tell_page(app: &mut Snowkite, team: &str, tx: &mut Tx) {
    if let Some(next) = draft(app, team).cloned() {
        page::from_canvas(app, team, &next, tx);
    }
}

/// The settings gave this draft to the server: the canvas, which holds the same, has nothing left to send.
pub(super) fn sent_by_page(app: &mut Snowkite, team: &str, sent: &TeamInput, tx: &mut Tx) {
    if let Some(draft) = app.graph.boards.get_mut(team).and_then(|board| board.draft.as_mut()).filter(|draft| draft.input == *sent) {
        // already given: nothing goes, and the note says it is saved
        let _ = draft.save.flush(&draft.input, tx, |_| Saving::Sent);
    }
}

/// Why the last change was not taken, or why the pipeline cannot be created.
pub fn problem<'a>(app: &'a Snowkite, team: &str) -> Option<&'a str> {
    app.graph.boards.get(team)?.draft.as_ref()?.problem.as_deref()
}

/// Where its saving stands, and whether it was saved a moment ago: what `kit::shown::save_note` takes.
pub fn saving<'a>(app: &'a Snowkite, team: &str) -> Option<(&'a Status, bool)> {
    let draft = app.graph.boards.get(team)?.draft.as_ref().filter(|draft| draft.id.is_some())?;
    Some((draft.save.status(), draft.save.just_saved()))
}

/// Asks the server for the new pipeline, the draft [`NEW`]. False when it cannot be made: [`problem`] says why.
pub fn create(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let mut effects = Effects::default();
    let made = on(app, NEW, |board, app| board.draft.as_mut().is_some_and(|draft| draft.create(&mut app.state, &mut effects)));
    app.apply(effects, tx);
    made == Some(true)
}

/// Opens the panel of a step, or of the lead, from around the canvas.
pub fn open_step(app: &mut Snowkite, id: &str, step: &str) {
    open(app, id, Some(step.to_owned()));
}

/// Nothing is open nor being added on the canvas of `id`.
pub fn close_panel(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    start_adding(app, id, None, tx);
    open(app, id, None);
}

/// Opens the panel of a step, of the lead (`lead`), or none.
fn open(app: &mut Snowkite, id: &str, card: Option<String>) {
    let card = card.map(|card| edit::inviter_of(&card).map_or(card.clone(), str::to_owned));
    on(app, id, |board, app| {
        board.show(card);
        sync(board, app);
    });
}

fn start_adding(app: &mut Snowkite, id: &str, at: Option<AddAt>, tx: &mut Tx) {
    let adds = at.is_some();
    on(app, id, |board, app| {
        board.add(at);
        sync(board, app);
        if adds {
            board.center_ghost(tx);
        }
    });
    if adds {
        tx.focus_when_shown(panel::field_key(id, fields::Text::Search.key()), false);
    }
}

/// Keeps what the hand did.
fn did(app: &mut Snowkite, id: &str, did: Did, tx: &mut Tx) {
    match did {
        Did::Nothing => {
            on(app, id, |board, app| sync(board, app));
        }
        Did::Changed(team) => change(app, id, *team, None, tx),
        Did::Added(team, step) => {
            change(app, id, *team, None, tx);
            // not when there was no room for it
            if draft(app, id).is_some_and(|draft| draft.members.iter().any(|member| member.id == step)) {
                open(app, id, Some(step));
            }
        }
        Did::Open { id: card, ko } => {
            on(app, id, |board, app| sync(board, app));
            if [START, ADD, GHOST].contains(&card.as_str()) || !manages(app) {
                return;
            }
            open(app, id, Some(card));
            if ko {
                panel::ask_ko(app, id, tx);
            }
        }
    }
}

fn step_back(app: &mut Snowkite, id: &str, back: bool, tx: &mut Tx) {
    on(app, id, |board, app| {
        if board.draft.as_mut().is_some_and(|draft| draft.step(back, tx)) {
            board.forget_gone();
            sync(board, app);
        }
    });
    tell_page(app, id, tx);
}

/// Another step like this one, open.
fn duplicate(app: &mut Snowkite, id: &str, step: &str, tx: &mut Tx) -> bool {
    let Some((team, copy)) = draft(app, id).and_then(|team| duplicated(team, step)) else { return false };
    did(app, id, Did::Added(Box::new(team), copy), tx);
    true
}

fn remove(app: &mut Snowkite, id: &str, step: &str, tx: &mut Tx) {
    let Some(team) = draft(app, id).map(|team| edit::without_member(team, step)) else { return };
    change(app, id, team, None, tx);
    open(app, id, None);
}

fn remove_wait(app: &mut Snowkite, id: &str, step: &str, tx: &mut Tx) {
    let Some(team) = draft(app, id).map(|team| edit::with_wait(team, step, None)) else { return };
    change(app, id, team, None, tx);
    open(app, id, None);
}

/// The letter pressed with Cmd or Ctrl.
fn command(event: &KeyEvent) -> Option<char> {
    if event.mods.alt {
        return None;
    }
    match &event.key {
        Key::Command(letter) => Some(letter.to_ascii_lowercase()),
        Key::Text(text) if event.mods.cmd || event.mods.ctrl => text.chars().next().map(|letter| letter.to_ascii_lowercase()),
        _ => None,
    }
}

/// The keys of the editor, wherever the keyboard is in its window but in a text. `ahead`: before the element that has it.
fn keys(app: &mut Snowkite, id: &str, event: &KeyEvent, ahead: bool, tx: &mut Tx) -> bool {
    if !manages(app) || app.menus.is_open() {
        return false;
    }
    let Some(board) = app.graph.boards.get(id).filter(|board| board.draft.is_some()) else { return false };
    // in any text, those of the page around the canvas too
    let typing = tx.focused().is_some_and(|key| tx.input_caret(key).is_some());
    let own_text = tx.focused().is_some_and(|key| key.starts_with(&panel::field_key(id, "")));
    let graph = board.key();
    let own = |rest: &str| tx.focused().and_then(|key| key.strip_prefix(&format!("{graph}:{rest}:"))).map(str::to_owned);
    let (card, link) = (own("node"), own("edge").or_else(|| own("edge-label")));
    if let Some(letter) = command(event) {
        if typing {
            return false;
        }
        match letter {
            'z' => step_back(app, id, !event.mods.shift, tx),
            'y' => step_back(app, id, false, tx),
            'd' => {
                let Some(step) = board.ui.open.clone().filter(|open| open != LEAD && !open.starts_with(PAUSE)) else { return false };
                return duplicate(app, id, &step, tx);
            }
            _ => return false,
        }
        return true;
    }
    match event.key {
        Key::Escape if board.idle() && board.ui.select.is_none() => {
            // what the page puts around has its own use of it first
            if ahead && card.is_none() && link.is_none() && !own_text && tx.focused().is_some_and(|key| key != graph) && !tx.focus_within(&panel::key(id)) {
                return false;
            }
            escaped(app, id, typing, tx)
        }
        Key::Left | Key::Right | Key::Up | Key::Down
            if ahead && (card.is_some() || tx.focused() == Some(graph.as_str())) && !event.mods.cmd && !event.mods.ctrl && !event.mods.alt =>
        {
            let far = if event.mods.shift { GRID * 4.0 } else { GRID };
            let by = match event.key {
                Key::Left => [-far, 0.0],
                Key::Right => [far, 0.0],
                Key::Up => [0.0, -far],
                _ => [0.0, far],
            };
            let moved = on(app, id, |board, _| board.nudged(card.as_deref(), by)).flatten();
            if let Some(team) = moved {
                // a card walked along the grid is one step back
                change(app, id, team, Some("arrows"), tx);
            }
            true
        }
        // the menu of what has the keyboard: opened by the area around the canvas, which only has to know on what
        Key::Function(10) if ahead && event.mods.shift => {
            on(app, id, |board, _| {
                board.ui.aimed = match (&card, &link) {
                    (Some(card), _) if ![START, ADD, GHOST].contains(&card.as_str()) => Some(Aim::Step(card.clone())),
                    (_, Some(link)) => board.aim_link(link),
                    _ => tx.focused().and_then(|key| key.strip_prefix("gate:")).map(|id| Aim::Wait(id.to_owned())),
                };
            });
            false
        }
        _ => false,
    }
}

/// Escape closes one thing at a time, as the page: what is being added, a wait, the link picked, the panel, the cards
/// picked.
fn escaped(app: &mut Snowkite, id: &str, typing: bool, tx: &mut Tx) -> bool {
    if typing {
        tx.blur();
        return true;
    }
    on(app, id, |board, app| {
        let picked = !board.canvas.selected_edges().is_empty();
        if board.ui.adding.is_some() {
            board.add(None);
        } else if board.ui.open.as_ref().is_some_and(|open| open.starts_with(PAUSE)) || (board.ui.open.is_some() && !picked) {
            board.show(None);
        } else if picked || !board.canvas.selected_nodes().is_empty() {
            board.canvas.clear_selection();
        } else {
            return false;
        }
        sync(board, app);
        true
    })
    .unwrap_or_default()
}

impl Place for Graph {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        alone(app, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        let ids: Vec<String> = app.graph.boards.keys().cloned().collect();
        match change {
            Change::Store(store::Change::Server) => app.graph.heard = false,
            Change::Teams(Teams::Rewritten(team)) => {
                let lost = on(app, team, |board, app| {
                    let lost = board.draft.as_mut().is_some_and(|draft| draft.follow(&app.state.teams, tx));
                    board.forget_gone();
                    sync(board, app);
                    lost.then(|| board.draft.as_ref().map(|draft| draft.input.name.clone()).unwrap_or_default())
                });
                if let Some(name) = lost.flatten() {
                    app.warn(&format!("{name}: {}", t().session.explorer.unsaved), tx);
                }
            }
            Change::Teams(Teams::Pipelines) => {
                app.graph.heard = true;
                for id in ids {
                    let state = &app.state.teams.pipelines();
                    if id != NEW && !state.teams.iter().any(|team| team.id == id) && !state.runs.iter().any(|run| run.id == id) {
                        // removed: what was changed here goes with it, and it is said
                        let Some(board) = app.graph.boards.remove(&id) else { continue };
                        if let Some(rect) = board.rect.filter(|_| board.mounted) {
                            app.graph.waiting.insert(id, Pane { run: board.run.map(|_| board.upright), rect, window: board.window });
                        }
                        let lost = board.draft.filter(|draft| *draft.save.status() != Status::Saved);
                        if let Some(draft) = lost {
                            app.warn(&format!("{}: {}", draft.input.name, t().session.explorer.unsaved), tx);
                        }
                        continue;
                    }
                    on(app, &id, |board, app| sync(board, app));
                }
                for (id, pane) in std::mem::take(&mut app.graph.waiting) {
                    mounted(app, &id, pane, tx);
                }
            }
            Change::Teams(Teams::Agents) | Change::Store(_) => app.graph.boards.values_mut().filter(|board| board.mounted).for_each(|board| board.stale = true),
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        let ids: Vec<String> = app.graph.boards.keys().cloned().collect();
        let (mut effects, mut sent) = (Effects::default(), Vec::new());
        for id in ids {
            changed |= on(app, &id, |board, app| {
                let mut changed = board.draft.as_mut().is_some_and(|draft| send(draft, app, false, &mut effects, &mut sent, tx));
                if !board.mounted || board.window.as_deref() != tx.window_key() {
                    return changed;
                }
                changed |= board.poll(now, tx);
                if board.stale && board.idle() {
                    sync(board, app);
                    changed = true;
                }
                changed
            })
            .unwrap_or_default();
        }
        for (id, input) in sent {
            page::sent_by_canvas(app, &id, &input, tx);
        }
        app.apply(effects, tx);
        // the times of a run go on
        if now >= app.graph.ticked + TICK && app.graph.boards.values().any(|board| board.mounted && board.run.is_some()) {
            app.graph.ticked = now;
            tx.wake_at(now + TICK);
            changed = true;
        }
        changed
    }

    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        let window = tx.window_key().map(str::to_owned);
        let shown = app.graph.boards.iter().find(|(_, board)| board.mounted && board.draft.is_some() && board.window == window).map(|(id, _)| id.clone());
        shown.is_some_and(|id| keys(app, &id, event, false, tx))
    }
}

/// The editor of one pipeline ([`NEW`]: one being made), on its page.
pub fn editor(app: &Snowkite, team: &str, cx: &mut Cx<Snowkite>) -> El {
    editor_in(app, team, Around::default(), cx)
}

/// The editor with what its page puts around it.
pub fn editor_in(app: &Snowkite, team: &str, around: Around, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let board = app.graph.boards.get(team).filter(|board| board.mounted);
    let mut layer = Vec::new();
    let foot = around.prompt.is_some();
    let mut pane = flow(app, team, board, None, foot, cx);
    if let Some(prompt) = around.prompt {
        pane = pane.child(
            row().key("flow-prompt").absolute_frac(0.0, 1.0).w_full().h(0.0).justify_center().items_end().child(col().w_full().max_w(624.0).px(24.0).pb(12.0).child(prompt)),
        );
    }
    // its page has the frame round it
    let canvas = col().key("flow-canvas").grow(1.0).min_w(0.0).min_h(0.0).h_full().clip_rounded(0.0);
    let mut canvas = canvas.children(around.head).child(pane);
    let narrow = cx.window_width() <= NARROW;
    let opened = board.filter(|_| !around.apart && manages(app)).and_then(|board| panel::panel(app, board, around.agent, &mut layer, cx));
    // what the page shows beside has its own tabs there
    let beside = if narrow { opened } else { opened.or(around.side) };
    let framed = |body: El| {
        let frame = col().key("flow-beside").h_full().radius(sizes::RADIUS_LG).border(1.0, c.border).clip_rounded(sizes::RADIUS_LG);
        app.look.flat_pane(frame, "flow-beside", c.work).child(body)
    };
    let mut beside = beside.map(framed);
    if narrow && let Some(sheet) = beside.take() {
        let height = board.and_then(Board::size).map_or(0.0, |[_, height]| height * SHEET);
        canvas = canvas.child(sheet.pin(Some(0.0), None, Some(0.0), Some(0.0)).h(height));
    }
    let all = row().w_full().h_full().min_h(0.0).child(canvas).children(beside.map(|panel| panel.w(PANEL)));
    let (ahead, closed) = (team.to_owned(), team.to_owned());
    let all = all
        .key(format!("editor-{team}"))
        .role("region")
        .label(t().teams.flow.label)
        .on_key_preview(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| keys(app, &ahead, event, true, tx))
        .on_unmount(move |app: &mut Snowkite, tx: &mut Tx| close(app, &closed, tx));
    over(all, layer)
}

/// What is open on the canvas of `team`, for a page that puts it in a column of its own. The keys of the canvas
/// (Escape) work in it too.
pub fn opened(app: &Snowkite, team: &str, layer: &mut Vec<El>, cx: &mut Cx<Snowkite>) -> Option<El> {
    let board = app.graph.boards.get(team).filter(|board| board.mounted && manages(app))?;
    let panel = panel::panel(app, board, None, layer, cx)?;
    let id = team.to_owned();
    let all = col().key("pipe-opened").w_full().h_full().min_h(0.0).child(panel);
    Some(all.on_key_preview(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| keys(app, &id, event, true, tx)))
}

/// The editor is closed: what waited is saved now. What cannot be is kept, and sent once it can.
fn close(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    app.graph.waiting.remove(id);
    if id == NEW {
        app.graph.boards.remove(id);
        return;
    }
    let (mut effects, mut sent) = (Effects::default(), Vec::new());
    on(app, id, |board, app| {
        board.mounted = false;
        if let Some(draft) = &mut board.draft {
            send(draft, app, true, &mut effects, &mut sent, tx);
        }
    });
    for (id, input) in sent {
        page::sent_by_canvas(app, &id, &input, tx);
    }
    app.apply(effects, tx);
}

/// [`Draft::send`], with what left added to `sent`: the settings of its page hold the same.
fn send(draft: &mut Draft, app: &mut Snowkite, now: bool, effects: &mut Effects, sent: &mut Vec<(String, TeamInput)>, tx: &mut Tx) -> bool {
    let waited = *draft.save.status() != Status::Saved;
    let shown = draft.send(&mut app.state, app.graph.heard, now, effects, tx);
    if waited
        && *draft.save.status() == Status::Saved
        && let Some(id) = &draft.id
    {
        sent.push((id.clone(), draft.input.clone()));
    }
    shown
}

/// The pane is drawn, this large: its board is made, or taken up again.
fn mounted(app: &mut Snowkite, id: &str, pane: Pane, tx: &mut Tx) {
    if !app.graph.boards.contains_key(id) {
        let runs = &app.state.teams.pipelines().runs;
        let made = match pane.run {
            Some(upright) => runs.iter().any(|run| run.id == id).then(|| Board::of_run(id, upright)),
            None if id == NEW => {
                let mut draft = Draft::blank(&app.state);
                // what the page already has of it: a canvas closed and opened again starts from there
                if let Some(input) = page::draft(app, "") {
                    draft.input = input.clone();
                }
                Some(Board::editor(draft))
            }
            None => Draft::of(&app.state.teams, id).map(|mut draft| {
                // changed in the settings before the canvas was ever shown, and not saved yet
                if let Some(input) = page::draft(app, id) {
                    draft.input = input.clone();
                    draft.save.changed(&draft.input, tx);
                }
                Board::editor(draft)
            }),
        };
        let Some(made) = made else {
            app.graph.waiting.insert(id.to_owned(), pane);
            return;
        };
        app.graph.boards.insert(id.to_owned(), made);
    }
    on(app, id, |board, app| {
        if !board.mounted {
            board.renew();
            board.mounted = true;
            board.window = pane.window;
        }
        board.upright = pane.run.unwrap_or_default();
        board.laid_out(pane.rect, &app.state, manages(app) && board.draft.is_some(), &app.look.theme.colors, tx);
    });
}

/// The canvas showing a run, in a column: a step opens its session.
pub fn run(app: &Snowkite, run: &str, cx: &mut Cx<Snowkite>) -> El {
    let (open, go) = (run.to_owned(), run.to_owned());
    let open: Go = Rc::new(move |app: &mut Snowkite, step: &str, tx: &mut Tx| {
        let run = app.state.teams.pipelines().runs.iter().find(|run| run.id == open);
        let lead = run.and_then(|run| run.lead_session_id.clone()).unwrap_or_default();
        let own = if step == LEAD { Some(lead.clone()) } else { run.and_then(|run| run.members.iter().find(|member| member.member_id == step)?.session_id.clone()) };
        if let Some(own) = own.filter(|own| app.state.sessions().iter().any(|session| session.id == *own)) {
            let from = app.state.opened().unwrap_or(&lead).to_owned();
            out::team_tab(app, &open, &from, Some(&own), &lead, tx);
        }
    });
    let go: Go = Rc::new(move |app: &mut Snowkite, step: &str, tx: &mut Tx| {
        let (_, effects) = app.state.edit(|state, effects| state.teams.approve_member(&state.store, &go, step, "", true, effects));
        app.apply(effects, tx);
    });
    run_in(app, run, Run { upright: true, open, go: Some(go) }, cx)
}

/// The canvas showing a run as its room asks.
pub fn run_in(app: &Snowkite, run: &str, how: Run, cx: &mut Cx<Snowkite>) -> El {
    let board = app.graph.boards.get(run).filter(|board| board.mounted && board.upright == how.upright);
    let closed = run.to_owned();
    col().key(format!("run-{run}")).role("region").label(t().teams.flow.label).w_full().h_full().min_h(0.0).child(flow(app, run, board, Some(&how), false, cx)).on_unmount(
        move |app: &mut Snowkite, _: &mut Tx| {
            app.graph.waiting.remove(&closed);
            app.graph.boards.remove(&closed);
        },
    )
}

/// The canvas and what floats on it. `how`: a run's.
fn flow(app: &Snowkite, id: &str, board: Option<&Board>, how: Option<&Run>, foot: bool, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let (key, run) = (id.to_owned(), how.map(|how| how.upright));
    let pane = col().key(format!("pane-{id}")).w_full().grow(1.0).min_h(0.0).fill(if theme.panes.see_through() { Color::TRANSPARENT } else { c.canvas }).clip_soft(0.0);
    let hovered = id.to_owned();
    let pane = pane.on_hover_change(move |app: &mut Snowkite, over, _: &mut Tx| {
        on(app, &hovered, |board, _| board.ui.over = over);
    });
    let pane = pane.on_layout_tx(move |app: &mut Snowkite, rect, tx| {
        let window = tx.window_key().map(str::to_owned);
        mounted(app, &key, Pane { run, rect, window }, tx);
    });
    let Some(((board, size), team)) = board.and_then(|board| board.size().map(|size| (board, size))).and_then(|board| Some((board, board.0.team(&app.state)?))) else {
        return pane;
    };
    let shape: shapes::Team = edit::shape(&team);
    let live = board.run_of(&app.state);
    let manages = manages(app) && board.draft.is_some();
    let sideways = board.sideways(&shape);
    let specs = cards::specs(&app.state, &team, &shape, live, manages, board.ui.adding.as_ref());
    let scene = Scene { app, board, team: &team, shape: &shape, run: live.zip(how), sideways, manages };

    let mut look = if theme.light { NodeGraphLook::light() } else { NodeGraphLook::dark() };
    look.pane_fill = Color::TRANSPARENT;
    look.edge = c.text_faint;
    look.edge_hover = c.accent;
    look.edge_selected = c.accent;
    look.focus_ring = c.focus;
    look.port_hit_size = 14.0;
    look.edge_width = 1.5;
    let (lens, changes, pressed) = (id.to_owned(), id.to_owned(), id.to_owned());
    let opens = how.map(|how| how.open.clone());
    let graph = NodeGraph::new(move |app: &mut Snowkite| &mut app.graph.board(&lens).canvas)
        .key(board.key())
        .label(t().teams.flow.label)
        .grid(GridStyle::None)
        .look(look)
        .min_scale(ZOOM[0])
        .max_scale(ZOOM[1])
        // every card is built, on screen or not: the keyboard and a screen reader reach it
        .overscan(100_000.0)
        .focusable_edges(manages)
        .read_only(!manages)
        .port_style_for(|_, _| PortStyle::new().with_hit_size(14.0))
        .on_change(move |app: &mut Snowkite, moved, tx| {
            if let Some(team) = on(app, &changes, |board, _| board.changed_on_canvas(moved, tx)).flatten() {
                change(app, &changes, team, None, tx);
            }
        })
        .on_node_activate(move |app: &mut Snowkite, card, tx| match (card.as_str(), &opens) {
            (START | GHOST, _) => {}
            (ADD, _) => start_adding(app, &pressed, Some(AddAt::after(START)), tx),
            (card, Some(opens)) => opens(app, card, tx),
            (card, None) if self::manages(app) => open(app, &pressed, Some(card.to_owned())),
            _ => {}
        })
        .build_with_ports(
            &board.canvas,
            size,
            |node, ctx, _, _| {
                let Some(spec) = specs.iter().find(|spec| spec.id == node.id.as_str()) else { return el() };
                let card = scene.card(spec, ctx.selected && manages, cx);
                let reduced = cx.is_reduced_motion();
                card.children(scene.backs(&spec.id, &specs, reduced)).children(scene.lights(&spec.id, &app.state, reduced)).children(scene.inserts(&spec.id))
            },
            |_, _| el(),
            |_, _| el(),
        );
    let ink = c.text.alpha(0.3);
    board.sync_dots(ink);
    let dots = canvas_live(&board.ground_dots).key("ground-dots").absolute(0.0, 0.0).size(size[0], size[1]).inert().a11y_hidden();
    let (ground, wheeled) = (id.to_owned(), id.to_owned());
    let graph = graph.on_wheel(move |app: &mut Snowkite, event: WheelEvent, tx: &mut Tx| {
        let board = app.graph.board(&wheeled);
        let mode = board.canvas.camera().wheel_mode();
        let handled = board.canvas.camera_mut().handle_wheel_with_mode(event, mode, tx);
        if handled {
            board.canvas.sync_live_shapes();
            board.sync_dots(ink);
        }
        handled
    });
    let graph = graph.chain_on_drag_handler(DragHandler::new(move |app: &mut Snowkite, drag: &mut rune::Drag, tx: &mut Tx| {
        app.graph.board(&ground).sync_dots(ink);
        let clicked = on(app, &ground, |board, _| board.grounded(drag, tx)).unwrap_or_default();
        if clicked && app.graph.boards.get(&ground).is_some_and(|board| board.ui.open.is_some() || board.ui.adding.is_some()) {
            on(app, &ground, |board, app| {
                board.show(None);
                board.add(None);
                sync(board, app);
            });
        }
    }));
    let mut pane = pane.child(dots).child(if manages { menu(id, graph) } else { graph });
    if let Some(wire) = wire(board, size, theme) {
        pane = pane.child(wire);
    }
    pane = pane.child(tools(app, id, board, manages, foot));
    if let Some(live) = live {
        pane = pane.child(standing(app, live, &team));
    }
    if manages {
        pane = pane.child(hint(board, foot, size, theme));
    }
    pane
}

/// The canvas with the menu of what is under the pointer; on the ground, a step is added there.
fn menu(id: &str, graph: El) -> El {
    let (key, aimed) = (id.to_owned(), id.to_owned());
    let area = col().w_full().h_full().child(graph).on_any_press(move |app: &mut Snowkite, button, point, tx: &mut Tx| {
        let shown = app.graph.boards.get(&aimed).is_some_and(|board| {
            board.mounted && board.rect.is_some_and(|[x, y, width, height]| (x..x + width).contains(&point.window_x) && (y..y + height).contains(&point.window_y))
        });
        if button != PointerButton::Secondary || !shown || app.menus.is_open() {
            return;
        }
        let id = aimed.clone();
        tx.elements_at(point.window_x, point.window_y, move |app: &mut Snowkite, stack, tx| {
            let keys: Vec<String> = stack.iter().filter_map(|one| one.key().map(str::to_owned)).collect();
            let graph = format!("flow-{id}");
            let over = |key: &String| ["tools-", "flow-prompt", "flow-beside"].iter().any(|start| key.starts_with(start));
            let on_canvas = keys.contains(&graph) && !keys.iter().any(over);
            let spot = on(app, &id, |board, _| {
                board.aim(&keys, [point.window_x, point.window_y]);
                let [x, y, ..] = board.rect?;
                (on_canvas && board.ui.aimed.is_none()).then(|| board.canvas.screen_to_world([point.window_x - x, point.window_y - y]))
            });
            if let Some([x, y]) = spot.flatten() {
                start_adding(app, &id, Some(AddAt { spot: Some([x.round(), y.round()]), ..AddAt::default() }), tx);
            }
        });
    });
    context_menu(format!("flow-menu-{id}"), area, move |app| rows(app, &key))
}

fn rows(app: &Snowkite, id: &str) -> MenuItems {
    let words = &t().teams.flow;
    let menu = MenuItems::new(words.label);
    let Some((board, aim)) = app.graph.boards.get(id).and_then(|board| Some((board, board.ui.aimed.clone()?))) else { return menu };
    let item = |label: &str, icon: El, act: fn(&mut Snowkite, &str, &str, &mut Tx), what: &str| {
        let (id, what) = (id.to_owned(), what.to_owned());
        Item::new(label).icon(icon).on_select(move |app, tx| act(app, &id, &what, tx))
    };
    match aim {
        Aim::Wait(step) => menu
            .item(item(words.pause_edit, icons::pencil(), |app, id, step, _| open(app, id, Some(format!("{PAUSE}{step}"))), &step))
            .item(item(words.wait_remove, icons::remove(), remove_wait, &step).danger(true)),
        Aim::Link { id: link, from, to } => {
            let mut menu = menu;
            if !link.starts_with("ko:") && from != START {
                let (id, at) = (id.to_owned(), AddAt::between(&from, &to));
                menu = menu.item(Item::new(words.insert).icon(icons::plus()).on_select(move |app, tx| start_adding(app, &id, Some(at.clone()), tx)));
            }
            menu.item(
                item(
                    words.remove_link,
                    icons::remove(),
                    |app, id, link, tx| {
                        if let Some(team) = draft(app, id).map(|team| unlink(team, [link])) {
                            change(app, id, team, None, tx);
                        }
                    },
                    &link,
                )
                .danger(true),
            )
        }
        Aim::Step(step) => {
            let menu = menu.item(item(words.edit_step, icons::pencil(), |app, id, step, _| open(app, id, Some(step.to_owned())), &step));
            if !board.draft.as_ref().is_some_and(|draft| draft.input.members.iter().any(|member| member.id == step)) {
                return menu;
            }
            menu.item(item(
                words.duplicate,
                icons::duplicate(),
                |app, id, step, tx| {
                    duplicate(app, id, step, tx);
                },
                &step,
            ))
            .item(item(words.add_after, icons::plus(), |app, id, step, tx| start_adding(app, id, Some(AddAt::after(step)), tx), &step))
            .item(item(t().teams.page.beside, icons::plus(), |app, id, step, tx| start_adding(app, id, Some(AddAt::beside(step)), tx), &step))
            .item(item(words.remove, icons::remove(), remove, &step).danger(true))
        }
    }
}

/// The wire that follows the pointer while a link is pulled.
fn wire(board: &Board, size: [f32; 2], theme: &Theme) -> Option<El> {
    let pull = board.pull.as_ref()?;
    let at = board.canvas.screen_to_world(pull.pointer);
    let (one, two) = shapes::controls(pull.origin, shapes::Side::Bottom, at, shapes::Side::Top);
    let points: Vec<[f32; 2]> = (0..=24).map(|step| board.canvas.world_to_screen(eval_cubic(pull.origin, one, two, at, step as f32 / 24.0))).collect();
    Some(canvas(Shape::new().stroke_with(points, false, 1.5, LineCap::Round, theme.colors.text_faint)).key("wire").absolute(0.0, 0.0).size(size[0], size[1]).inert().a11y_hidden())
}

/// What floats on the canvas: a line of its own ground.
fn floating(theme: &Theme) -> El {
    let c = &theme.colors;
    row().items_center().gap(2.0).padding(4.0).radius(sizes::RADIUS_LG).border(1.0, c.line).fill(c.field).shadow(16.0, 40.0, c.shade_3)
}

fn tools(app: &Snowkite, id: &str, board: &Board, manages: bool, foot: bool) -> El {
    let theme = &app.look.theme;
    let words = &t().teams.flow;
    let mac = cfg!(target_os = "macos");
    let mut line = floating(theme).key(format!("tools-{id}"));
    let button = |name: &str, label: &str, icon: El, act: fn(&mut Snowkite, &str, &mut Tx)| {
        let id = id.to_owned();
        icon_button(format!("{name}-{id}"), label, icon).on_press(move |app: &mut Snowkite, tx: &mut Tx| act(app, &id, tx))
    };
    if let Some(draft) = board.draft.as_ref().filter(|_| manages) {
        let help = |words: &str, key: &str| format!("{words} ({})", snowkite_core::help::platform::shortcut(mac, key));
        let undo = button("undo", words.undo, icons::undo(), |app, id, tx| step_back(app, id, true, tx)).disabled(!draft.undo.can_undo()).help(help(words.undo, "Z"));
        let redo = button("redo", words.redo, icons::redo(), |app, id, tx| step_back(app, id, false, tx)).disabled(!draft.undo.can_redo()).help(help(words.redo, "⇧Z"));
        line = line.child(undo.build(theme)).child(redo.build(theme)).child(el().px(2.0).child(el().w(1.0).h(20.0).fill(theme.colors.tint_2)));
    }
    line = line
        .child(
            button("zoom-out", words.zoom_out, icons::minus(), |app, id, tx| {
                on(app, id, |board, _| board.zoom(1.0 / STEP, tx));
            })
            .build(theme),
        )
        .child(
            button("zoom-in", words.zoom_in, icons::plus(), |app, id, tx| {
                on(app, id, |board, _| board.zoom(STEP, tx));
            })
            .build(theme),
        )
        .child(
            button("fit", words.fit, icons::fit(), |app, id, tx| {
                on(app, id, |board, app| board.frame(&app.state, self::manages(app) && board.draft.is_some(), tx));
            })
            .build(theme),
        );
    // out of the way of the field at the foot
    if foot { line.pin(Some(12.0), Some(12.0), None, None) } else { line.pin(None, None, Some(12.0), Some(12.0)) }
}

/// Why the last link was not made.
fn hint(board: &Board, foot: bool, [width, _]: [f32; 2], theme: &Theme) -> El {
    let c = &theme.colors;
    let refused = board.ui.refused.map(|(why, _)| refusal_words(why));
    let line = el().key("flow-hint").role("status").live_region(rune::LiveRegion::Polite).pin(Some(12.0), None, None, Some(if foot { 80.0 } else { 12.0 }));
    match refused {
        Some(said) => {
            let ground = el().max_w((width - 24.0).min(352.0)).px(10.0).py(6.0).radius(sizes::RADIUS_MD).fill(c.nav).border(1.0, c.panel_line);
            line.label(said).child(ground.child(text(said).font(sizes::SMALL).color(c.text_muted).wrap().a11y_hidden()))
        }
        None => line,
    }
}

pub fn refusal_words(why: shapes::Refusal) -> &'static str {
    let words = &t().teams.flow.link_refused;
    match why {
        shapes::Refusal::Own => words.self_,
        shapes::Refusal::Place => words.place,
        shapes::Refusal::Linked => words.linked,
        shapes::Refusal::Next => words.next,
        shapes::Refusal::Swap => words.swap,
        shapes::Refusal::Loop => words.r#loop,
        shapes::Refusal::Ko => words.ko,
    }
}

/// Where the whole run stands, over the canvas.
fn standing(app: &Snowkite, run: &snowkite_core::protocol::TeamRun, team: &TeamInput) -> El {
    use snowkite_core::protocol::{MemberStep, PostKind, Verdict};
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams.flow;
    let name = |id: &str| team.members.iter().find(|member| member.id == id).map_or_else(|| id.to_owned(), |member| member.name.clone());
    let store = &app.state.store;
    let finished = !run.members.is_empty() && run.members.iter().all(|member| matches!(member.step, MemberStep::Done | MemberStep::Failed));
    let failed = runs::failed_member(run).filter(|_| !finished && runs::run_state(Some(run), store.sessions(), store.seen()) == runs::RunState::Failed);
    let states = &words.live_states;
    let (label, icon, color) = if run.ended == Some(true) {
        (states.ended.to_owned(), icons::check(), c.reply)
    } else if run.halted == Some(true) {
        (states.halted.to_owned(), icons::stop(), c.error)
    } else if finished {
        (states.done.to_owned(), icons::check(), c.reply)
    } else if let Some(failed) = failed {
        ((t().teams.run.waits_failed)(&name(&failed.member_id)), icons::failed(), c.error)
    } else {
        (states.live.to_owned(), icons::starting(), c.working)
    };
    // the last KO given, while nobody is on it
    let last = run.feed.iter().flatten().rfind(|post| post.kind == PostKind::Ko).and_then(|post| post.from.as_deref());
    let holding = last.filter(|from| {
        let own = run.members.iter().find(|member| member.member_id == *from);
        let taken = run.members.iter().any(|each| {
            let takes = team.members.iter().any(|member| member.id == each.member_id && member.after_ko.iter().flatten().any(|id| id == from));
            each.member_id != *from
                && matches!(each.step, MemberStep::Started | MemberStep::Blocked | MemberStep::Interrupted)
                && (each.return_to.as_deref() == Some(*from) || takes)
        });
        own.is_some_and(|own| own.verdict == Some(Verdict::Ko) && own.takes_back.as_ref().is_none_or(Vec::is_empty)) && !taken
    });
    let said = |words: String, color| text(words).font(sizes::BODY).color(color).nowrap();
    let line = floating(theme).gap(6.0).px(12.0).py(6.0).pin(Some(12.0), Some(12.0), None, None).child(icons::sized(icon, 14.0).color(color));
    let holding = holding.map(|from| (words.live_ko)(&name(from)));
    let all = [Some(label.clone()), holding.clone()].into_iter().flatten().collect::<Vec<_>>().join(", ");
    let line = line.child(said(label, if failed.is_some() { c.error } else { c.text }).a11y_hidden());
    let line = line.children(
        holding.map(|holding| row().pl(6.0).gap(4.0).items_center().child(icons::sized(icons::failed(), 14.0).color(c.error)).child(said(holding, c.error)).a11y_hidden()),
    );
    line.key("run-line").role("status").label(all)
}

/// `--part graph`: the pipelines and their runs, one shown.
fn alone(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let state = app.state.teams.pipelines();
    let (team, run) = &app.graph.part;
    let team = team.clone().filter(|id| state.teams.iter().any(|team| team.id == *id)).or_else(|| state.teams.first().map(|team| team.id.clone()));
    let Some(team) = team else {
        let words = t().teams.none;
        return el().key("graph").role("status").label(words).padding(16.0).child(text(words).font(sizes::BODY).color(theme.colors.text_secondary).a11y_hidden());
    };
    let to = |key: String, name: &str, on: bool, team: String, run: Option<String>| {
        Button::new(key, name).pressed(on).on_press(move |app: &mut Snowkite, _: &mut Tx| app.graph.part = (Some(team.clone()), run.clone())).build(theme)
    };
    let mut bar = row().w_full().px(8.0).py(6.0).gap(6.0);
    for each in &state.teams {
        bar = bar.child(to(format!("team:{}", each.id), &each.input.name, each.id == team, each.id.clone(), None));
    }
    bar = bar.child(el().grow(1.0)).child(to("edit".into(), t().teams.pipes.views.flow, run.is_none(), team.clone(), None));
    for each in state.runs.iter().filter(|run| run.team_id == team && run.ended != Some(true)) {
        bar = bar.child(to(format!("run:{}", each.id), t().teams.pipes.views.runs, run.as_ref() == Some(&each.id), team.clone(), Some(each.id.clone())));
    }
    let shown = match run.as_ref().filter(|id| state.runs.iter().any(|run| run.id == **id)) {
        Some(run) => self::run(app, run, cx),
        None => editor(app, &team, cx),
    };
    col().key("graph").w_full().grow(1.0).min_h(0.0).child(bar).child(col().w_full().grow(1.0).min_h(0.0).padding(sizes::GAP).child(shown))
}
