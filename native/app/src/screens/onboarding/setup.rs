//! What the first start knows and does (`src/command/Onboarding.tsx`): the step, what was chosen, what the server says of
//! this computer. What was chosen is remembered as it is, for a window closed in the middle.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use rune::{FileDialogOptions, Key, KeyEvent, TextEdit, Tx};
use serde_json::{Value, json};
use snowkite_core::help::format::without_trailing_separator;
use snowkite_core::protocol::{ClientMessage, Isolate, Language, Message, PermissionMode, Preferences, parse};
use snowkite_core::rules::app_preferences::AppPreferences;
use snowkite_core::rules::paths::{expand_home_path, is_full_path};
use snowkite_core::rules::providers::{AskMode, agent_clis, ask_modes, is_built_in, provider_order};
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::accounts::catalog::{AgentOffer, OfferState, agent_offers, catalog_agent, with_agent};
use snowkite_core::state::accounts::setup::{SetupAgent, SetupState, ask_mode_for, setup_agents, setup_default};
use snowkite_core::state::store::Connection;
use snowkite_core::state::{Change, store};

use super::opening::Opening;
use super::{on_main, version};
use crate::Snowkite;

/// Agent, folders, permissions, notifications, launch.
pub const STEPS: usize = 5;
pub const MODELS: [&str; 3] = ["opus", "sonnet", "haiku"];
/// The key the choices are remembered under, until the end.
const KEPT: &str = "setup";
/// Has the keyboard while no control has.
pub const STAGE: &str = "setup-stage";

/// In seconds: each agent is looked at, then said, then the next comes.
const FIRST: f64 = 0.3;
const REVEAL: f64 = 0.42;
const SETTLE: f64 = 0.08;
/// The screen fades before the settings leave, and comes back when nothing answered them.
pub const LEAVE: f32 = 0.52;
const ANSWER: f64 = 10.0;
/// What the server knew as it started is shown when it does not say what it looked for.
const PATIENCE: f64 = 20.0;
/// The notification of the example: it comes, stays, goes.
const NOTE: (f64, f64, f64) = (0.5, 4.2, 0.9);
/// The agents of the catalogue found here that are offered.
const ALSO_HERE: usize = 4;

/// The settings no step asks for, as the page's first start sends them (`finish` of Onboarding.tsx).
const START: &str = r#"{
    "notifications": true, "agentNote": "", "autoPip": true, "agentCursor": true, "autoTag": false, "autoTagRule": "", "gitSuggest": true,
    "gitStyle": "repo", "gitRule": "", "gitPullRule": "", "gitReview": true, "gitMerge": "", "savedTags": [],
    "autoTagFallback": "suggest", "sectionsByTag": true, "sessionLayout": "windows", "tabsBySection": true,
    "quietTabs": 0, "restoreTabs": true, "nextAfterAnswer": false, "pipelineNews": true, "absenceRecap": true, "journalFolder": "", "favoriteNotes": [],
    "automataFolder": "", "hooksAddress": "", "copyOnSelect": false, "effort": "", "claude": {}, "timeFormat": "auto", "timestamps": false,
    "turnDuration": true, "detailedActions": false, "promptSuggestions": true, "reduceMotion": false, "windowStyle": "classic", "threadFont": "ui",
    "terminalThread": false, "aquarium": true, "remoteByDefault": false, "phoneAccess": false, "tailscaleTrust": false,
    "devicePermissions": { "notes": true, "files": false, "branches": false, "triggers": false, "preferences": false, "full": false },
    "pushDetail": "name", "idleCompact": 0, "accountsBrowser": "shared", "keptSites": [], "defaultAccount": "", "accountFallback": true,
    "automataAccount": "", "automataPaused": false, "runPermissionMinutes": 10, "codexWorker": true, "codexModel": "", "geminiWorker": true,
    "geminiModel": "", "kimiWorker": true, "kimiModel": "", "opencodeWorker": true, "opencodeModel": "", "providerFallback": false,
    "imageAgent": "off", "imageRelay": true, "cacheTimer": false, "cacheTtl": "auto", "cacheLead": 0, "cacheCostLimit": 0.5, "cacheCostStyle": "usd"
}"#;

/// What the user chooses, step after step.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub step: usize,
    pub roots: Vec<String>,
    /// those not suggested
    pub added: Vec<String>,
    pub home: String,
    pub mode: AskMode,
    pub model: String,
    pub agent_models: BTreeMap<String, String>,
    pub picked: Option<String>,
    pub isolate: Isolate,
}

fn mode_of(mode: &str) -> Option<AskMode> {
    [AskMode::Manual, AskMode::AcceptEdits, AskMode::Auto].into_iter().find(|one| mode_name(*one) == mode)
}

pub fn mode_name(mode: AskMode) -> &'static str {
    match mode {
        AskMode::Manual => "manual",
        AskMode::AcceptEdits => "acceptEdits",
        AskMode::Auto => "auto",
    }
}

fn model_of(cli: &str, preferences: &Preferences) -> String {
    let model = match cli {
        "codex" => &preferences.codex_model,
        "gemini" => &preferences.gemini_model,
        "kimi" => &preferences.kimi_model,
        "opencode" => &preferences.opencode_model,
        _ => return preferences.agents.iter().flatten().find(|agent| agent.id == cli).map(|agent| agent.model.clone()).unwrap_or_default(),
    };
    model.clone().unwrap_or_default()
}

impl Draft {
    /// From the settings there are: those of a user who went through an older first start, or the server's own.
    fn of(saved: &Preferences) -> Self {
        let roots = saved.roots.clone().unwrap_or_default();
        let returning = !roots.is_empty();
        let mode = saved.permission_mode.as_ref().filter(|mode| returning && **mode != PermissionMode::Plan).and_then(|mode| mode_of(mode.as_str()));
        let model = saved.model.clone().filter(|model| returning && MODELS.contains(&model.as_str()));
        Self {
            step: 0,
            added: roots.clone(),
            roots,
            home: saved.default_folder.clone().unwrap_or_default(),
            mode: mode.unwrap_or(AskMode::Auto),
            model: model.unwrap_or_else(|| MODELS[0].to_owned()),
            agent_models: agent_clis(saved.agents.as_deref().unwrap_or_default()).into_iter().map(|cli| (cli.clone(), model_of(&cli, saved))).collect(),
            picked: None,
            isolate: saved.isolate.clone().filter(|_| returning).unwrap_or(Isolate::Busy),
        }
    }

    fn kept(&self) -> Value {
        json!({
            "step": self.step, "roots": self.roots, "added": self.added, "home": self.home, "mode": mode_name(self.mode), "model": self.model,
            "agentModels": self.agent_models, "picked": self.picked, "isolate": self.isolate,
        })
    }

    /// As it was left; what cannot be read is as it starts.
    fn back(self, kept: &Value) -> Self {
        let word = |key: &str| kept[key].as_str().map(str::to_owned);
        let list = |key: &str| kept[key].as_array().map(|all| all.iter().filter_map(Value::as_str).map(str::to_owned).collect());
        let models = kept["agentModels"].as_object().map(|all| all.iter().filter_map(|(cli, model)| Some((cli.clone(), model.as_str()?.to_owned()))).collect());
        Self {
            step: kept["step"].as_u64().map_or(0, |step| usize::try_from(step).unwrap_or(0).min(STEPS - 1)),
            roots: list("roots").unwrap_or(self.roots),
            added: list("added").unwrap_or(self.added),
            home: word("home").unwrap_or(self.home),
            mode: word("mode").and_then(|mode| mode_of(&mode)).unwrap_or(self.mode),
            model: word("model").filter(|model| MODELS.contains(&model.as_str())).unwrap_or(self.model),
            agent_models: models.unwrap_or(self.agent_models),
            picked: word("picked"),
            isolate: word("isolate").map_or(self.isolate, |isolate| Isolate::from(isolate.as_str())),
        }
    }
}

#[derive(Default)]
enum Shown {
    /// before the first frame, which tells whether the user reduces motion
    #[default]
    Nothing,
    Opening(Opening),
    Steps,
}

/// The list that is open.
#[derive(Clone, Copy, PartialEq)]
pub enum List {
    Language,
    Model,
}

#[derive(Default)]
pub struct Setup {
    pub draft: Option<Draft>,
    /// the settings as the first start found them
    saved: Preferences,
    shown: Shown,
    /// what the last frame drew: whether motion is reduced
    reduced: Cell<Option<bool>>,
    /// the last move went to a later step
    pub forward: bool,
    /// git's version, none inside when it is not there; none while the server has not said
    pub git: Option<Option<String>>,
    /// the agents of the catalogue whose program is here
    found: Vec<String>,
    /// the server answered the last look
    known: bool,
    asked: Option<f64>,
    /// how many agents are on screen, then said, and since when
    pub revealed: usize,
    pub settled: usize,
    since: f64,
    /// the agent whose help is open, when it is not the first one that needs some
    pub opened: Option<String>,
    pub copied: bool,
    pub list: Option<List>,
    pub catalog: bool,
    pub typing: bool,
    pub failed: bool,
    /// what was typed is no folder of this computer
    pub missing: bool,
    pub path: TextEdit,
    pub allowed: bool,
    /// the last button was pressed, then its settings sent
    pub leaving: Option<f64>,
    sent: Option<f64>,
    /// the example of a notification: since when it plays, whether it is in
    note_since: Option<f64>,
    pub note: bool,
}

/// What the steps are drawn from and what the keys do, worked out from the state.
pub struct Facts {
    pub agents: Vec<SetupAgent>,
    pub ready: Vec<String>,
    /// the default agent, when one is ready
    pub chosen: Option<String>,
    /// the server has looked, and every agent was said
    pub checked: bool,
    pub roots: Vec<String>,
    pub home: String,
    pub modes: &'static [AskMode],
    pub mode: AskMode,
}

impl Facts {
    /// Nothing can start a session yet.
    pub fn blocked(&self) -> bool {
        self.checked && self.chosen.is_none()
    }

    pub fn agent(&self) -> &str {
        self.chosen.as_deref().unwrap_or("claude")
    }

    pub fn signed_out(&self) -> Option<&SetupAgent> {
        self.agents.iter().find(|agent| agent.state == SetupState::SignedOut)
    }

    /// Whether the step lets go to the next.
    pub fn goes_on(&self, step: usize) -> bool {
        match step {
            0 => self.checked && self.chosen.is_some(),
            1 => !self.roots.is_empty(),
            _ => true,
        }
    }
}

/// The first start is to be done: the server said so, and the window is Snowkite's own.
fn due(app: &Snowkite) -> bool {
    !app.onboarding.quiet() && app.part.is_none() && app.state.store.preferences().is_some() && !app.state.store.onboarded()
}

/// Nobody knows yet whether it is: the window that never went through one shows nothing, not an empty Snowkite.
pub fn unknown(app: &Snowkite) -> bool {
    let store = &app.state.store;
    let before = app.state.desk.kept("onboarded-2") == Some(&Value::Bool(true));
    !app.onboarding.quiet() && app.part.is_none() && app.memory.is_some() && !before && store.preferences().is_none() && store.connection() == Connection::Connecting
}

pub fn facts(app: &Snowkite, draft: &Draft) -> Facts {
    let setup = &app.onboarding.setup;
    let store = &app.state.store;
    let here = store.home(None);
    let agents = store.preferences().map(|now| setup_agents(here.claude.as_ref(), app.state.accounts.claude(), &here.worker_status, now)).unwrap_or_default();
    let ready = agents.iter().filter(|agent| agent.state == SetupState::Ready).map(|agent| agent.cli.clone()).collect();
    let chosen = setup_default(&agents, draft.picked.as_deref(), &setup.saved);
    let roots = if store.roots_locked() { here.roots.clone() } else { draft.roots.clone() };
    let home = if roots.contains(&draft.home) { draft.home.clone() } else { roots.first().cloned().unwrap_or_default() };
    let modes = ask_modes(chosen.as_deref().unwrap_or("claude"));
    Facts { checked: setup.known && setup.settled >= agents.len(), agents, ready, chosen, roots, home, modes, mode: ask_mode_for(modes, draft.mode) }
}

pub fn name_of(app: &Snowkite, cli: &str) -> String {
    match app.state.store.preferences() {
        Some(preferences) if cli != "claude" => agent_name(cli, preferences),
        _ => "Claude Code".to_owned(),
    }
}

/// The agents of the catalogue found on this computer and not added.
pub fn also_here(app: &Snowkite) -> Vec<AgentOffer> {
    let Some(preferences) = app.state.store.preferences() else { return vec![] };
    let offers = agent_offers(preferences, &app.state.store.home(None).worker_status, &app.onboarding.setup.found, "");
    offers.into_iter().filter(|offer| offer.state == OfferState::Here).take(ALSO_HERE).collect()
}

pub fn send(app: &mut Snowkite, message: &ClientMessage, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(message))
}

/// Changes what is chosen, and remembers it.
pub fn edit(app: &mut Snowkite, tx: &mut Tx, change: impl FnOnce(&mut Draft)) {
    let Some(draft) = &mut app.onboarding.setup.draft else { return };
    change(draft);
    let kept = draft.kept();
    app.act(tx, |desk| desk.keep(KEPT, kept));
}

pub fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
    if !matches!(change, Change::Store(store::Change::Server | store::Change::Preferences)) {
        return;
    }
    let live = app.state.store.connection() == Connection::Live;
    if live && !app.onboarding.quiet() && app.state.store.onboarded() {
        app.act(tx, |desk| desk.keep("onboarded-2", json!(true)));
        if app.onboarding.setup.draft.is_some() {
            app.onboarding.setup = Setup::default();
            app.act(tx, |desk| desk.keep(KEPT, Value::Null));
        }
        return;
    }
    if !due(app) {
        return;
    }
    if app.onboarding.setup.draft.is_none()
        && let Some(saved) = app.state.store.preferences().cloned()
    {
        let kept = app.state.desk.kept(KEPT).filter(|kept| kept.is_object());
        let draft = Draft::of(&saved);
        let draft = kept.map_or_else(|| draft.clone(), |kept| draft.clone().back(kept));
        // who was past the opening does not see it again
        let shown = if kept.is_some() { Shown::Steps } else { Shown::Nothing };
        app.onboarding.setup = Setup { draft: Some(draft), saved, shown, since: tx.clock(), ..Setup::default() };
    } else if *change == Change::Store(store::Change::Preferences) {
        return;
    }
    // what was on its way went with the connection
    if app.onboarding.setup.sent.take().is_some() {
        app.onboarding.setup.leaving = None;
    }
    if live {
        send(app, &ClientMessage::SuggestRoots, tx);
        look(app, tx);
    }
}

/// Asks the server what is on this computer.
fn look(app: &mut Snowkite, tx: &mut Tx) {
    send(app, &ClientMessage::CheckSetup, tx);
    app.onboarding.setup.asked = Some(tx.clock());
    tx.wake_after(Duration::from_secs_f64(PATIENCE));
}

pub fn look_again(app: &mut Snowkite, tx: &mut Tx) {
    let setup = &mut app.onboarding.setup;
    (setup.known, setup.revealed, setup.settled, setup.since) = (false, 0, 0, tx.clock());
    open(app, None);
    look(app, tx);
}

/// Shows how to get an agent, or closes it.
pub fn open(app: &mut Snowkite, cli: Option<String>) {
    app.onboarding.setup.opened = cli;
    app.onboarding.setup.copied = false;
}

fn answered(setup: &mut Setup, now: f64) {
    if !std::mem::replace(&mut setup.known, true) {
        setup.since = now;
    }
    setup.asked = None;
}

pub fn heard(app: &mut Snowkite, message: &str, tx: &mut Tx) {
    if app.onboarding.setup.draft.is_none() || !["\"setup\"", "\"workerStatus\"", "\"rootSuggestions\""].iter().any(|kind| message.contains(kind)) {
        return;
    }
    match parse(message) {
        Some(Message::Setup { git, .. }) => {
            app.onboarding.setup.git = Some(git);
            answered(&mut app.onboarding.setup, tx.clock());
        }
        Some(Message::WorkerStatus { catalog_found: Some(found), machine: None, .. }) => app.onboarding.setup.found = found,
        Some(Message::RootSuggestions { suggestions }) => {
            // the ones with projects, unless something was chosen
            let first = suggestions.into_iter().filter(|folder| folder.projects > 0).take(3).map(|folder| folder.path).collect();
            if app.onboarding.setup.draft.as_ref().is_some_and(|draft| draft.roots.is_empty()) {
                edit(app, tx, |draft| draft.roots = first);
            }
        }
        _ => {}
    }
}

/// Tells whether the frame being drawn reduces motion.
pub fn drawn(app: &Snowkite, reduced: bool) {
    if app.onboarding.setup.reduced.replace(Some(reduced)).is_none()
        && let Some(wake) = &app.waker
    {
        wake();
    }
}

pub fn is_still(app: &Snowkite) -> bool {
    app.onboarding.setup.reduced.get() == Some(true)
}

pub fn opening(app: &Snowkite) -> Option<&Opening> {
    match &app.onboarding.setup.shown {
        Shown::Opening(opening) => Some(opening),
        _ => None,
    }
}

pub fn on_steps(app: &Snowkite) -> bool {
    matches!(app.onboarding.setup.shown, Shown::Steps)
}

pub fn skip(app: &mut Snowkite, tx: &mut Tx) {
    if let Shown::Opening(opening) = &mut app.onboarding.setup.shown {
        opening.skip();
        tx.wake_after(Duration::ZERO);
    }
}

/// Moves on what is timed; true when something shown changed.
pub fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    if !on_main(tx.window_key()) || app.onboarding.setup.draft.is_none() {
        return false;
    }
    let now = tx.clock();
    let sound = !app.state.desk.ui().muted;
    match (&mut app.onboarding.setup.shown, app.onboarding.setup.reduced.get()) {
        (Shown::Nothing, None) => return false,
        (Shown::Nothing, Some(true)) => steps(app, now, tx),
        (Shown::Nothing, Some(false)) => {
            let mut opening = Opening::new(false);
            opening.play(sound, tx);
            app.onboarding.setup.shown = Shown::Opening(opening);
            return true;
        }
        (Shown::Opening(opening), _) => match opening.play(sound, tx) {
            Some(true) => steps(app, now, tx),
            drawn => return drawn.is_some(),
        },
        (Shown::Steps, _) => {}
    }
    let step = app.onboarding.setup.draft.as_ref().map_or(0, |draft| draft.step);
    let mut changed = if step == 0 { reveal(app, now, tx) } else { false };
    changed |= note(&mut app.onboarding.setup, step == 3, now, tx);
    changed | leave(app, now, tx)
}

fn steps(app: &mut Snowkite, now: f64, tx: &mut Tx) {
    app.onboarding.setup.shown = Shown::Steps;
    app.onboarding.setup.since = now;
    tx.focus_when_shown(STAGE, false);
}

fn wait(until: f64, now: f64, tx: &mut Tx) {
    tx.wake_after(Duration::from_secs_f64((until - now).max(0.0)));
}

/// One agent after the other: it comes, it is looked at, it is said.
fn reveal(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
    let count = app.onboarding.setup.draft.as_ref().map_or(0, |draft| facts(app, draft).agents.len());
    let setup = &mut app.onboarding.setup;
    if let Some(asked) = setup.asked {
        if now >= asked + PATIENCE {
            answered(setup, now);
        } else {
            wait(asked + PATIENCE, now, tx);
        }
    }
    let due = if setup.settled < setup.revealed {
        if !setup.known {
            return false;
        }
        REVEAL
    } else if setup.revealed < count {
        if setup.revealed > 0 { SETTLE } else { FIRST }
    } else {
        return false;
    };
    let over = now >= setup.since + due;
    if over {
        if setup.settled < setup.revealed {
            setup.settled += 1
        } else {
            setup.revealed += 1
        }
        setup.since = now;
    }
    wait(if over { now } else { setup.since + due }, now, tx);
    over
}

/// The notification of the example comes and goes while its step is shown.
fn note(setup: &mut Setup, plays: bool, now: f64, tx: &mut Tx) -> bool {
    let (first, turn, away) = NOTE;
    setup.note_since = plays.then(|| setup.note_since.unwrap_or(now));
    let shown = setup.note_since.is_some_and(|since| {
        let played = now - since;
        let within = played % turn;
        let (shown, next) = if played < turn { (played >= first, if played < first { first } else { turn }) } else { (within >= away, if within < away { away } else { turn }) };
        tx.wake_after(Duration::from_secs_f64((next - within).max(0.01)));
        shown
    });
    std::mem::replace(&mut setup.note, shown) != shown
}

/// The settings leave once the screen has faded. It comes back when they could not, or when nothing answers.
fn leave(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
    let Some(leaving) = app.onboarding.setup.leaving else { return false };
    if let Some(sent) = app.onboarding.setup.sent {
        let over = now >= sent + ANSWER;
        if over {
            (app.onboarding.setup.leaving, app.onboarding.setup.sent) = (None, None);
        } else {
            wait(sent + ANSWER, now, tx);
        }
        return over;
    }
    let due = leaving + f64::from(LEAVE);
    if now < due {
        wait(due, now, tx);
        return false;
    }
    let Some(preferences) = app.onboarding.setup.draft.as_ref().and_then(|draft| wishes(app, draft)) else { return false };
    if send(app, &ClientMessage::Onboard { preferences: Box::new(preferences) }, tx) {
        app.onboarding.setup.sent = Some(now);
        app.act(tx, |desk| desk.keep(super::news::SEEN, json!(version())));
        wait(now + ANSWER, now, tx);
        return false;
    }
    app.onboarding.setup.leaving = None;
    true
}

/// Every setting, as the page sends them: those chosen, and the others as Snowkite starts with them.
fn wishes(app: &Snowkite, draft: &Draft) -> Option<Preferences> {
    let now = app.state.store.preferences()?;
    let facts = facts(app, draft);
    let agent = facts.agent();
    let agents = now.agents.as_deref().unwrap_or_default();
    // the settings of the app start as main starts them
    let mut start: serde_json::Value = serde_json::from_str(START).ok()?;
    start.as_object_mut()?.extend(serde_json::to_value(AppPreferences::default()).ok()?.as_object()?.clone());
    let mut wishes: Preferences = serde_json::from_value(start).ok()?;
    wishes.default_folder = Some(facts.home.clone());
    wishes.model = Some(draft.model.clone());
    wishes.permission_mode = Some(PermissionMode::from(mode_name(facts.mode)));
    wishes.isolate = Some(draft.isolate.clone());
    wishes.default_provider = Some(agent.to_owned());
    wishes.provider_fallback_order = Some(provider_order(agents, now.provider_fallback_order.as_deref().unwrap_or_default()));
    wishes.roots = Some(facts.roots.clone());
    wishes.language.clone_from(&now.language);
    wishes.agents.clone_from(&now.agents);
    let model = draft.agent_models.get(agent).cloned().unwrap_or_default();
    match agent {
        "claude" => {}
        "codex" => wishes.codex_model = Some(model),
        "gemini" => wishes.gemini_model = Some(model),
        "kimi" => wishes.kimi_model = Some(model),
        "opencode" => wishes.opencode_model = Some(model),
        added => {
            if let Some(added) = wishes.agents.iter_mut().flatten().find(|one| one.id == added) {
                added.model = model;
            }
        }
    }
    Some(wishes)
}

pub fn go(app: &mut Snowkite, step: usize, tx: &mut Tx) {
    let Some(before) = app.onboarding.setup.draft.as_ref().map(|draft| draft.step) else { return };
    let stays = match tx.focused() {
        Some("setup-next") => true,
        Some("setup-back") => step > 0,
        _ => false,
    };
    app.onboarding.setup.forward = step > before;
    app.onboarding.setup.list = None;
    edit(app, tx, |draft| draft.step = step);
    if !stays {
        tx.focus(STAGE, false);
    }
}

pub fn next(app: &mut Snowkite, tx: &mut Tx) {
    let Some(draft) = &app.onboarding.setup.draft else { return };
    let (step, facts) = (draft.step, facts(app, draft));
    if step == STEPS - 1 {
        if app.onboarding.setup.leaving.is_none() {
            app.onboarding.setup.leaving = Some(tx.clock());
            tx.wake_after(Duration::ZERO);
        }
    } else if step == 0 && facts.blocked() {
        look_again(app, tx);
    } else if facts.goes_on(step) {
        go(app, step + 1, tx);
    }
}

pub fn back(app: &mut Snowkite, tx: &mut Tx) {
    if let Some(step) = app.onboarding.setup.draft.as_ref().and_then(|draft| draft.step.checked_sub(1)) {
        go(app, step, tx);
    }
}

/// Before any control hears it: Enter goes on, the arrows choose an agent or go back. The rest is for what has the
/// keyboard, never for the window under this one.
pub fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    if opening(app).is_some() {
        let skips = super::skips(&event.key);
        if skips {
            skip(app, tx);
        }
        return skips;
    }
    let setup = &app.onboarding.setup;
    let focused = tx.focused().unwrap_or_default();
    // a field and a list have their own keys
    if setup.list.is_some() || setup.catalog || focused == "setup-path" || focused.ends_with("-trigger") {
        return false;
    }
    let Some(draft) = setup.draft.as_ref().filter(|_| on_steps(app) && setup.leaving.is_none()) else { return true };
    if event.mods.cmd || event.mods.ctrl || event.mods.alt {
        return true;
    }
    match event.key {
        // the page lets Enter go on wherever the keyboard is; here a control reached with Tab has it
        Key::Enter if tx.focus_visible() && focused != STAGE => return false,
        Key::Enter => next(app, tx),
        Key::Left | Key::Right => {
            let facts = facts(app, draft);
            if draft.step == 0 && facts.checked && facts.ready.len() > 1 {
                let count = facts.ready.len();
                let at = facts.ready.iter().position(|cli| cli == facts.agent()).unwrap_or(0);
                let to = facts.ready[(at + if event.key == Key::Right { 1 } else { count - 1 }) % count].clone();
                pick(app, to, tx);
            } else if event.key == Key::Left {
                back(app, tx);
            }
        }
        _ => return false,
    }
    true
}

pub fn pick(app: &mut Snowkite, cli: String, tx: &mut Tx) {
    open(app, None);
    edit(app, tx, |draft| draft.picked = Some(cli));
}

/// A press on an agent: the default one when it is ready, else how to get it.
pub fn press_agent(app: &mut Snowkite, cli: &str, tx: &mut Tx) {
    let Some(facts) = app.onboarding.setup.draft.as_ref().map(|draft| facts(app, draft)).filter(|facts| facts.checked) else { return };
    if facts.ready.iter().any(|ready| ready == cli) {
        pick(app, cli.to_owned(), tx);
    } else {
        let closes = app.onboarding.setup.opened.as_deref() == Some(cli);
        open(app, (!closes).then(|| cli.to_owned()));
    }
}

/// One more agent, from those found on this computer.
pub fn add_agent(app: &mut Snowkite, cli: &str, tx: &mut Tx) {
    if is_built_in(cli) {
        return;
    }
    let change = app.state.store.preferences().zip(catalog_agent(cli)).map(|(now, entry)| with_agent(now, cli, &entry.name, &entry.command));
    if let Some(preferences) = change {
        send(app, &ClientMessage::Preferences { preferences: Box::new(preferences) }, tx);
    }
}

pub fn speak(app: &mut Snowkite, language: Language, tx: &mut Tx) {
    let preferences = Preferences { language: Some(language), ..Preferences::default() };
    send(app, &ClientMessage::Preferences { preferences: Box::new(preferences) }, tx);
}

fn with(folders: &mut Vec<String>, folder: &str) {
    if !folders.iter().any(|one| one == folder) {
        folders.push(folder.to_owned());
    }
}

pub fn toggle_folder(app: &mut Snowkite, folder: &str, tx: &mut Tx) {
    edit(app, tx, |draft| if draft.roots.iter().any(|root| root == folder) { draft.roots.retain(|root| root != folder) } else { draft.roots.push(folder.to_owned()) });
}

pub fn default_folder(app: &mut Snowkite, folder: &str, tx: &mut Tx) {
    edit(app, tx, |draft| {
        folder.clone_into(&mut draft.home);
        with(&mut draft.roots, folder);
    });
}

fn add_folder(app: &mut Snowkite, folder: &str, tx: &mut Tx) {
    edit(app, tx, |draft| {
        with(&mut draft.added, folder);
        with(&mut draft.roots, folder);
    });
}

pub fn ask_folder(app: &mut Snowkite, tx: &mut Tx) {
    app.onboarding.setup.failed = false;
    tx.open_folder(FileDialogOptions::default(), |app: &mut Snowkite, answer, tx| match answer {
        Ok(Some(path)) if Path::is_dir(&path) => add_folder(app, &path.display().to_string(), tx),
        Ok(None) => {}
        _ => unpicked(app, tx),
    });
}

/// The system's picker did not open: the path is typed.
pub fn unpicked(app: &mut Snowkite, tx: &mut Tx) {
    (app.onboarding.setup.failed, app.onboarding.setup.typing) = (true, true);
    tx.focus_when_shown("setup-path", false);
}

pub fn add_typed(app: &mut Snowkite, tx: &mut Tx) {
    let typed = app.onboarding.setup.path.text.trim().to_owned();
    if typed.is_empty() {
        return;
    }
    let folder = without_trailing_separator(&typed);
    let home = std::env::home_dir().unwrap_or_default();
    if is_full_path(folder) && Path::new(&expand_home_path(folder, &home.to_string_lossy())).is_dir() {
        add_folder(app, folder, tx);
        stop_typing(app, tx);
    } else {
        app.onboarding.setup.missing = true;
    }
}

pub fn stop_typing(app: &mut Snowkite, tx: &mut Tx) {
    (app.onboarding.setup.typing, app.onboarding.setup.missing) = (false, false);
    app.onboarding.setup.path.clear();
    tx.focus(STAGE, false);
}
