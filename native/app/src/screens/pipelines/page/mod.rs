//! The pipelines, their runs and the launch of one (`src/command/TeamsDialog.tsx`).
//!
//! The draft of the pipeline shown is kept here, with its undo and its saving by itself. The canvas keeps the draft of
//! a saved one; of the one being made it has the page's ([`from_canvas`] and back). What is open on the canvas, or its
//! settings, slides beside it.

use std::collections::{BTreeMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx};
use snowkite_core::protocol::{Agent, ClientMessage, PermissionMode, SessionExtras, SessionOptions, Team, TeamInput};
use snowkite_core::rules::js;
use snowkite_core::rules::teams::{MAX_MEMBERS, places_taken};
use snowkite_core::rules::worktrees::is_inside;
use snowkite_core::state::teams::agents::{free_agent_name, usual_agent};
use snowkite_core::state::teams::edit::new_team_input;
use snowkite_core::state::teams::templates::{self, Base};
use snowkite_core::state::teams::writer::Step;
use snowkite_core::state::teams::{self, NotSaved};
use snowkite_core::state::{Change, Effects, desk, store};
use snowkite_core::words::t;

use crate::kit::autosave::{Autosave, Saving};
use crate::screens::accounts::agents;
use crate::screens::pipelines::graph;
use crate::screens::shared::marks::can;
use crate::{MAIN, Place, Snowkite, keys};

mod detail;
mod list;
mod runs;
#[cfg(test)]
mod tests;

/// The id a pipeline being made has here.
const NEW: &str = "";
/// `MAX_TEAM_TASK`, shared/teams.ts: longer, the server cuts it.
const MAX_TASK: usize = 20_000;
const MAX_NAME: usize = 60;
const MAX_NOTE: usize = 120;
/// How often the ages are written again, in milliseconds.
const EVERY: f64 = 30_000.0;

/// What is shown of a pipeline.
#[derive(Clone, Copy, Default, PartialEq)]
enum View {
    #[default]
    Flow,
    Runs,
}

/// A pipeline being looked at or changed.
struct Detail {
    id: String,
    /// what `save_team` must be told the draft was read at
    read_at: u32,
    draft: TeamInput,
    /// what it was first: one being made and left as it was is not kept
    first: TeamInput,
    autosave: Autosave<TeamInput>,
    name: TextEdit,
    note: TextEdit,
    folder: TextEdit,
    describe: TextEdit,
    /// why what was last done was refused
    problem: Option<String>,
    view: View,
    /// its settings are over the canvas, where there is no room for both
    settings: bool,
    mode_open: bool,
    removing: bool,
    /// a new one was sent, and is not there yet
    created: bool,
    launching: bool,
    task: TextEdit,
    /// of this launch alone
    account: Option<String>,
    /// a launch was asked, when these runs were there: its task is kept until there is another one
    launched: Option<HashSet<String>>,
}

impl Detail {
    fn new(id: &str, draft: TeamInput, read_at: u32) -> Self {
        let mut detail = Self {
            id: id.to_owned(),
            read_at,
            autosave: Autosave::new(draft.clone()),
            first: draft.clone(),
            draft,
            name: TextEdit::default(),
            note: TextEdit::default(),
            folder: TextEdit::default(),
            describe: TextEdit::default(),
            problem: None,
            view: View::default(),
            settings: false,
            mode_open: false,
            removing: false,
            created: false,
            launching: false,
            task: TextEdit::default(),
            account: None,
            launched: None,
        };
        detail.write();
        detail
    }

    /// The fields say what the draft does.
    fn write(&mut self) {
        for (edit, words) in [(&mut self.name, &self.draft.name), (&mut self.note, &self.draft.note)] {
            if edit.text != *words {
                edit.replace_text(words.as_str());
            }
        }
    }

    fn settle(&mut self, tx: &mut Tx) {
        self.problem = None;
        // a new one is only sent by its button
        if self.id != NEW {
            self.autosave.changed(&self.draft, tx);
        }
    }
}

/// What the page shows.
#[derive(Clone, Copy, Default, PartialEq)]
enum Tab {
    #[default]
    Pipelines,
    Runs,
    Agents,
}

#[derive(Default)]
pub struct PipelinesPage {
    open: bool,
    tab: Tab,
    /// the run open over the page
    watched: Option<String>,
    runs_query: TextEdit,
    /// the one open over the page
    shown: Option<String>,
    agent: Option<String>,
    /// one just saved, until the library has it
    awaited: Option<String>,
    /// what an agent is asked to make: a pipeline, then an agent
    request: TextEdit,
    agent_request: TextEdit,
    query: TextEdit,
    /// the templates shown, by the place of their kind, 0 for all
    kind: usize,
    /// those with something not saved, or not sent, stay when another one is shown and when the page closes
    details: BTreeMap<String, Detail>,
    /// the launch last asked from elsewhere
    asked: Option<f64>,
    known: HashSet<String>,
    /// what the ages are written from, in milliseconds
    now: f64,
}

impl PipelinesPage {
    /// An agent just left for the library: it is shown once it is there.
    pub fn saved_agent(&mut self, id: String) {
        (self.agent, self.awaited) = (None, Some(id));
    }
}

/// What a row's menu asks of its pipeline.
#[derive(Clone, Copy)]
enum Asked {
    Launch,
    Remove,
}

fn clock() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
}

fn pipelines(app: &Snowkite) -> &[Team] {
    &app.state.teams.pipelines().teams
}

fn allowed(app: &Snowkite, kind: &str) -> bool {
    can(&app.state.store, kind, None)
}

/// The folder a pipeline works in when none is chosen (`defaultFolder`, shared/folders.ts).
fn default_folder(app: &Snowkite) -> String {
    let roots = &app.state.store.home(None).roots;
    let chosen = app.state.store.preferences().and_then(|preferences| preferences.default_folder.clone()).unwrap_or_default();
    if !chosen.is_empty() && roots.iter().any(|root| is_inside(&chosen, root)) { chosen } else { roots.first().cloned().unwrap_or_default() }
}

/// The model of the settings, which is one of Claude's: none for another agent, which has its own.
fn default_model(app: &Snowkite) -> String {
    if usual_agent(&app.state.store).is_some() {
        return String::new();
    }
    app.state.store.preferences().and_then(|preferences| preferences.model.clone()).unwrap_or_default()
}

fn default_mode(app: &Snowkite) -> PermissionMode {
    app.state.store.preferences().and_then(|preferences| preferences.permission_mode.clone()).unwrap_or(PermissionMode::Auto)
}

fn blank(app: &Snowkite) -> TeamInput {
    new_team_input(&default_folder(app), default_mode(app))
}

/// The pipeline open over the page.
fn current(app: &Snowkite) -> Option<String> {
    app.pipelines.shown.clone()
}

fn detail(app: &mut Snowkite) -> Option<&mut Detail> {
    let id = current(app)?;
    app.pipelines.details.get_mut(&id)
}

/// The pipeline shown has its draft.
fn ensure(app: &mut Snowkite) {
    let Some(id) = current(app).filter(|id| app.pipelines.open && !app.pipelines.details.contains_key(id)) else { return };
    let input = if id == NEW { Some(blank(app)) } else { pipelines(app).iter().find(|team| team.id == id).map(|team| team.input.clone()) };
    if let Some(input) = input {
        let detail = Detail::new(&id, input, app.state.teams.revision(&id));
        app.pipelines.details.insert(id, detail);
    }
}

/// Gives a draft to the server: what became of it, and what is left to tell the places.
fn save(app: &mut Snowkite, id: &str, read_at: u32, draft: &TeamInput) -> (Saving, Effects) {
    let id = (id != NEW).then_some(id);
    let (saved, effects) = app.state.edit(|state, effects| state.teams.save_team(&state.store, id, read_at, draft, effects));
    let words = &t().teams;
    let saving = match saved {
        Ok(()) => Saving::Sent,
        Err(NotSaved::NoServer) => Saving::Away(words.no_server.to_owned()),
        Err(NotSaved::Pipeline(error)) => Saving::Refused(words.errors.get(error.as_str()).unwrap_or(words.errors.invalid).to_owned()),
        Err(_) => Saving::Refused(words.errors.unknown.to_owned()),
    };
    (saving, effects)
}

/// Runs the saving of a pipeline's draft: at once, or only when its time has come.
fn autosave(app: &mut Snowkite, id: &str, now: bool, tx: &mut Tx) -> bool {
    let Some(mut detail) = app.pipelines.details.remove(id) else { return false };
    let (read_at, mut told, mut sent) = (detail.read_at, Effects::default(), None);
    let give = |draft: &TeamInput| {
        let (saving, effects) = save(app, id, read_at, draft);
        told = effects;
        if matches!(saving, Saving::Sent) {
            sent = Some(draft.clone());
        }
        saving
    };
    let answer = if now { detail.autosave.flush(&detail.draft, tx, give) } else { detail.autosave.poll(&detail.draft, tx, give) };
    app.pipelines.details.insert(id.to_owned(), detail);
    if let Some(sent) = sent {
        graph::sent_by_page(app, id, &sent, tx);
    }
    app.apply(told, tx);
    answer
}

/// Another pipeline is shown, or none: what was changed is saved, and what cannot be is kept.
fn leave(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let saved = if id == NEW { app.pipelines.details.get(NEW).is_none_or(|detail| detail.draft == detail.first) } else { autosave(app, id, true, tx) };
    let Some(detail) = app.pipelines.details.get_mut(id) else { return };
    (detail.launching, detail.removing, detail.mode_open) = (false, false, false);
    if saved && detail.task.text.is_empty() && detail.describe.text.is_empty() {
        app.pipelines.details.remove(id);
    }
}

fn pick(app: &mut Snowkite, id: Option<&str>, tx: &mut Tx) {
    let before = current(app);
    app.pipelines.shown = id.map(str::to_owned);
    app.pipelines.watched = None;
    if let Some(before) = before.filter(|before| id != Some(before)) {
        leave(app, &before, tx);
    }
    ensure(app);
}

fn switch_to(app: &mut Snowkite, tab: Tab) {
    (app.pipelines.tab, app.pipelines.agent) = (tab, None);
}

/// Opens a draft of the template `id`: nothing is created until it is asked for.
fn start_from(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let base = Base { cwd: default_folder(app), permission_mode: default_mode(app) };
    if let Some(draft) = templates::team_of(id, base) {
        app.pipelines.details.insert(NEW.to_owned(), Detail::new(NEW, draft, 0));
        pick(app, Some(NEW), tx);
    }
}

/// A new one, empty, or as it was left.
fn start(app: &mut Snowkite, tx: &mut Tx) {
    pick(app, Some(NEW), tx);
}

/// Makes an agent of one's own and shows it.
fn add_agent(app: &mut Snowkite, tx: &mut Tx) {
    let name = free_agent_name(app.state.teams.agents().iter().map(|each| each.agent.name.as_str()), t().teams.agents.new_name);
    let agent = Agent { id: js::random_id(16), name, ..Agent::default() };
    let id = agent.id.clone();
    if app.act(tx, |desk| desk.send(&ClientMessage::SaveAgent { agent })) {
        show_agent(app, Some(id));
    }
}

/// Shows an agent of the library beside them, or none.
pub fn show_agent(app: &mut Snowkite, id: Option<String>) {
    (app.pipelines.shown, app.pipelines.watched) = (None, None);
    (app.pipelines.tab, app.pipelines.agent) = (Tab::Agents, id);
}

fn ask(app: &mut Snowkite, id: &str, what: Asked, tx: &mut Tx) {
    pick(app, Some(id), tx);
    match what {
        Asked::Launch => open_launch(app, true, tx),
        Asked::Remove => {
            if let Some(detail) = detail(app) {
                detail.removing = true;
            }
        }
    }
}

fn open_launch(app: &mut Snowkite, open: bool, tx: &mut Tx) {
    if let Some(detail) = detail(app) {
        detail.launching = open;
        if open {
            tx.focus_when_shown("pipe-task", false);
        }
    }
}

fn launch(app: &mut Snowkite, tx: &mut Tx) {
    let Some(id) = current(app).filter(|id| id != NEW) else { return };
    // the steps just changed are those that start
    autosave(app, &id, true, tx);
    let runs = app.state.teams.pipelines().runs.iter().filter(|run| run.team_id == id).map(|run| run.id.clone()).collect();
    let Some(detail) = app.pipelines.details.get_mut(&id) else { return };
    if js::len(&detail.task.text) > MAX_TASK {
        detail.problem = Some((t().common.notices.too_long)(MAX_TASK as f64));
        return;
    }
    let task = detail.task.text.clone();
    let account = detail.account.clone().or_else(|| detail.draft.account.clone()).unwrap_or_default();
    (detail.problem, detail.launched) = (None, Some(runs));
    let (sent, effects) = app.state.edit(|state, effects| state.teams.launch_from_page(&state.store, &id, &task, Some(&account), effects));
    if !sent && let Some(detail) = app.pipelines.details.get_mut(&id) {
        (detail.problem, detail.launched) = (Some(t().teams.no_server.to_owned()), None);
    }
    app.apply(effects, tx);
}

fn duplicate(app: &mut Snowkite, input: &TeamInput, tx: &mut Tx) {
    let copy = TeamInput { name: js::slice(&(t().teams.pipes.copy_name)(&input.name), 0, MAX_NAME), ..input.clone() };
    let (saving, effects) = save(app, NEW, 0, &copy);
    app.apply(effects, tx);
    if let (Saving::Refused(why) | Saving::Away(why), Some(detail)) = (saving, detail(app)) {
        detail.problem = Some(why);
    }
}

fn create(app: &mut Snowkite, tx: &mut Tx) {
    let Some(draft) = app.pipelines.details.get(NEW).filter(|detail| !detail.created).map(|detail| detail.draft.clone()) else { return };
    let (saving, effects) = save(app, NEW, 0, &draft);
    if let Some(detail) = app.pipelines.details.get_mut(NEW) {
        detail.problem = match saving {
            Saving::Sent => None,
            Saving::Refused(why) | Saving::Away(why) => Some(why),
        };
        detail.created = detail.problem.is_none();
    }
    app.apply(effects, tx);
}

/// Gives up the pipeline being made.
fn cancel(app: &mut Snowkite, tx: &mut Tx) {
    app.pipelines.details.remove(NEW);
    pick(app, None, tx);
}

/// Asks an agent to make a pipeline ("") or to change one: the one the user works with, on its own model.
fn ask_agent(app: &mut Snowkite, id: &str, cwd: &str, words: &str, tx: &mut Tx) -> bool {
    let text = js::trim(words);
    if text.is_empty() {
        return false;
    }
    let (model, mode) = (default_model(app), default_mode(app));
    let cwd = if cwd.is_empty() { default_folder(app) } else { cwd.to_owned() };
    let prompt = (t().teams.describe.prompt)(text, (id != NEW).then_some(id));
    let extras = SessionExtras { text: Some(prompt), permission_mode: Some(mode), model: (!model.is_empty()).then_some(model), ..SessionExtras::default() };
    let (asked, effects) = app.state.describe_team(id, text, SessionOptions { cwd, extras });
    app.apply(effects, tx);
    asked
}

/// What is described under the canvas of the pipeline shown.
fn describe(app: &mut Snowkite, tx: &mut Tx) {
    let Some((id, cwd, words)) = detail(app).map(|detail| (detail.id.clone(), detail.draft.cwd.clone(), detail.describe.text.clone())) else { return };
    let asked = ask_agent(app, &id, &cwd, &words, tx);
    if let Some(detail) = app.pipelines.details.get_mut(&id) {
        if asked {
            detail.describe.replace_text("");
        } else if !js::trim(&words).is_empty() {
            detail.problem = Some(t().teams.no_server.to_owned());
        }
    }
}

/// What is described at the top of the page.
fn describe_new(app: &mut Snowkite, tx: &mut Tx) {
    let words = app.pipelines.request.text.clone();
    if ask_agent(app, NEW, "", &words, tx) {
        app.pipelines.request.replace_text("");
    } else if !js::trim(&words).is_empty() {
        app.warn(t().teams.no_server, tx);
    }
}

/// What is described at the top of the agents: nothing is saved before it is reviewed.
fn describe_agent(app: &mut Snowkite, tx: &mut Tx) {
    let words = js::trim(&app.pipelines.agent_request.text).to_owned();
    if words.is_empty() {
        return;
    }
    let (model, mode, cwd) = (default_model(app), default_mode(app), default_folder(app));
    let prompt = (t().teams.agents.describe.prompt)(&words);
    let extras = SessionExtras { text: Some(prompt), permission_mode: Some(mode), model: (!model.is_empty()).then_some(model), ..SessionExtras::default() };
    let (asked, effects) = app.state.describe_team(teams::NEW_AGENT, &words, SessionOptions { cwd, extras });
    app.apply(effects, tx);
    if asked {
        app.pipelines.agent_request.replace_text("");
    } else {
        app.warn(t().teams.no_server, tx);
    }
}

/// Gives the user's go to a step of a run, from its canvas.
fn approve(app: &mut Snowkite, run: &str, step: &str, tx: &mut Tx) {
    let (_, effects) = app.state.edit(|state, effects| state.teams.approve_member(&state.store, run, step, "", true, effects));
    app.apply(effects, tx);
}

/// Opens the settings of the pipeline shown, or closes them.
fn open_settings(app: &mut Snowkite, open: bool, tx: &mut Tx) {
    let Some(detail) = detail(app) else { return };
    detail.settings = open;
    if open {
        detail.view = View::Flow;
        let id = detail.id.clone();
        graph::close_panel(app, on_the_canvas(&id), tx);
    }
}

/// Shows a session in place of the page.
fn follow(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_teams(false, None));
    app.show(session, tx);
}

/// The draft of the pipeline `id`, "" for the one being made.
pub fn draft<'a>(app: &'a Snowkite, id: &str) -> Option<&'a TeamInput> {
    app.pipelines.details.get(id).map(|detail| &detail.draft)
}

/// Changes a draft: it is saved by itself. `field`: the one it was typed in, none for a click.
pub fn change(app: &mut Snowkite, id: &str, next: TeamInput, field: Option<&str>, tx: &mut Tx) {
    let Some(detail) = app.pipelines.details.get_mut(id) else { return };
    if places_taken(&next.members) > MAX_MEMBERS.max(places_taken(&detail.draft.members)) {
        detail.problem = Some(t().teams.errors.too_many.to_owned());
        return;
    }
    detail.draft = next;
    detail.write();
    detail.settle(tx);
    on_canvas(app, id, field, tx);
}

/// The id of the canvas of the pipeline `id`, and back: only the one being made is not called the same.
fn on_the_canvas(id: &str) -> &str {
    if id == NEW { graph::NEW } else { id }
}

/// The canvas and the settings show one pipeline: what changed here is told there.
fn on_canvas(app: &mut Snowkite, id: &str, field: Option<&str>, tx: &mut Tx) {
    let Some(next) = app.pipelines.details.get(id).map(|detail| detail.draft.clone()) else { return };
    if graph::draft(app, on_the_canvas(id)).is_some_and(|there| *there != next) {
        graph::change(app, on_the_canvas(id), next, field, tx);
    }
}

/// And it tells what was changed on it.
pub(super) fn from_canvas(app: &mut Snowkite, canvas: &str, next: &TeamInput, tx: &mut Tx) {
    let id = if canvas == graph::NEW { NEW } else { canvas };
    let Some(detail) = app.pipelines.details.get_mut(id).filter(|detail| detail.draft != *next) else { return };
    detail.draft = next.clone();
    detail.write();
    detail.settle(tx);
}

/// The canvas gave this draft to the server: the settings, which hold the same, have nothing left to send.
pub(super) fn sent_by_canvas(app: &mut Snowkite, id: &str, sent: &TeamInput, tx: &mut Tx) {
    if let Some(detail) = app.pipelines.details.get_mut(id).filter(|detail| detail.draft == *sent) {
        // already given: nothing goes, and the note says it is saved
        let _ = detail.autosave.flush(&detail.draft, tx, |_| Saving::Sent);
    }
}

/// The page opened, closed, or was asked for a launch.
fn moved(app: &mut Snowkite, tx: &mut Tx) {
    let ui = app.state.desk.ui();
    let (open, team, asked) = (ui.teams_open, ui.team_id.clone(), ui.team_ask.clone());
    if open && !app.pipelines.open {
        app.pipelines.open = true;
        app.pipelines.now = clock();
        pick(app, team.as_deref().map(|id| if id == "new" { NEW } else { id }), tx);
        // the folders a pipeline may work in: nothing is said when they cannot be asked for
        let (_, effects) = app.state.edit(|state, effects| state.teams.tell(&state.store, ClientMessage::Directories { machine: None }, effects));
        app.apply(effects, tx);
    } else if !open && app.pipelines.open {
        app.pipelines.open = false;
        for id in app.pipelines.details.keys().cloned().collect::<Vec<_>>() {
            leave(app, &id, tx);
        }
    }
    if let Some((id, at)) = asked.filter(|(_, at)| open && app.pipelines.asked != Some(*at)) {
        app.pipelines.asked = Some(at);
        ask(app, &id, Asked::Launch, tx);
    }
}

/// The server said what the pipelines are, or why it refused one.
fn told(app: &mut Snowkite, tx: &mut Tx) {
    let state = app.state.teams.pipelines();
    let ids: HashSet<String> = state.teams.iter().map(|team| team.id.clone()).collect();
    let refused = app.state.teams.team_error().is_some();
    let said = app.state.teams.team_error().map(|error| t().teams.errors.get(error).unwrap_or(error).to_owned());
    let writing = app.state.teams.writer(NEW).is_some_and(|writer| writer.step == Step::Writing);
    let page = &mut app.pipelines;
    let added = state.teams.iter().find(|team| !page.known.contains(&team.id)).map(|team| team.id.clone());
    page.known = ids;
    page.details.retain(|id, _| id == NEW || page.known.contains(id));
    if page.shown.as_ref().is_some_and(|id| id != NEW && !page.known.contains(id)) {
        page.shown = None;
    }
    let mut done = vec![];
    for (id, detail) in &mut page.details {
        if refused {
            // the launch that is open says it
            detail.problem = detail.launched.as_ref().and(said.clone());
            (detail.created, detail.launched) = (false, None);
        }
        let new = detail.launched.as_ref().and_then(|before| state.runs.iter().find(|run| run.team_id == *id && !before.contains(&run.id)));
        if let Some(new) = new {
            if page.shown.as_ref() == Some(id) {
                page.watched = Some(new.id.clone());
            }
            detail.launched = None;
            detail.account = None;
            detail.task.replace_text("");
            (detail.launching, detail.settings, detail.view) = (false, false, View::Runs);
            done.push(id.clone());
        }
    }
    let made = page.details.get(NEW).is_some_and(|detail| detail.created);
    if let Some(added) = added {
        if made {
            page.details.remove(NEW);
        }
        let waits = page.shown.is_none() && page.tab != Tab::Agents && writing && page.open;
        if waits || (page.shown.as_deref() == Some(NEW) && (made || writing)) {
            pick(app, Some(&added), tx);
        }
    }
    if !app.pipelines.open {
        done.iter().for_each(|id| leave(app, id, tx));
    }
    ensure(app);
}

/// Saved elsewhere: what is there takes the place of the draft.
fn read_again(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(input) = pipelines(app).iter().find(|team| team.id == id).map(|team| team.input.clone()) else { return };
    let read_at = app.state.teams.revision(id);
    let Some(detail) = app.pipelines.details.get_mut(id) else { return };
    detail.read_at = read_at;
    detail.autosave.start(input.clone());
    detail.draft = input;
    detail.write();
    detail.settle(tx);
}

impl Place for PipelinesPage {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        list::page(app, cx)
    }

    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        detail::question(app, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Pages) => moved(app, tx),
            Change::Teams(teams::Change::Pipelines) => told(app, tx),
            Change::Teams(teams::Change::Rewritten(id)) => read_again(app, id, tx),
            Change::Teams(teams::Change::AgentWritten) => {
                if let Some(agent) = app.state.teams.written_agent().cloned() {
                    agents::propose(app, &agent);
                }
            }
            Change::Teams(teams::Change::Agents) => {
                let there = app.pipelines.awaited.take_if(|id| app.state.teams.agents().iter().any(|each| each.agent.id == *id));
                if there.is_some() && app.pipelines.tab == Tab::Agents && app.pipelines.agent.is_none() {
                    app.pipelines.agent = there;
                }
            }
            // filed elsewhere, the first one is another
            Change::Store(store::Change::Preferences) => ensure(app),
            _ => {}
        }
    }

    /// Escape closes what slides over the page, unless something in it or over it has its own.
    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        let page = &app.pipelines;
        let here = event.key == Key::Escape && page.open && tx.window_key().is_none_or(|key| key == MAIN) && !app.menus.is_open() && !keys::dialog(app);
        if !here {
            return false;
        }
        if page.watched.is_some() {
            app.pipelines.watched = None;
            return true;
        }
        if page.tab == Tab::Agents && page.shown.is_none() && page.agent.is_some() {
            app.pipelines.agent = None;
            return true;
        }
        let closes = detail(app).is_some_and(|detail| detail.settings && !detail.mode_open && !detail.launching && !detail.removing);
        if closes {
            open_settings(app, false, tx);
        }
        closes
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        if tx.window_key().unwrap_or(MAIN) != MAIN {
            return false;
        }
        let mut changed = false;
        for id in app.pipelines.details.keys().filter(|id| *id != NEW).cloned().collect::<Vec<_>>() {
            changed |= autosave(app, &id, false, tx);
        }
        if app.pipelines.open {
            let now = clock();
            if now - app.pipelines.now >= EVERY {
                app.pipelines.now = now;
                changed = true;
            }
            tx.wake_at(tx.clock() + EVERY / 1000.0);
        }
        changed
    }
}
