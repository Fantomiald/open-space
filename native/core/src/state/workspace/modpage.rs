//! A mod's page wherever it is shown, its window or a dashboard's tile (`src/command/useModPage.tsx`): what Atrium says
//! to it and hears from it through the kit (public/mod-kit/kit.js), its refresh (the button, and the pace of its
//! settings while shown), and the trigger or pipeline it asks to start. A mod reaches only what is here: the data it
//! watches, its own variables and values, and what its mod.json names, after the user's yes.
//!
//! What is to be told to the page waits in [`Page::take_posts`]; the window hands each to it with [`modview::answer`].

use std::collections::{BTreeMap, BTreeSet};

pub use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::mod_data::{costs_for_mods, pipeline_for_mods, quota_for_mods};
use super::modview::{self, ModData, Said, sessions_for_mods};
use super::{Change, quiet_send, send};
use crate::protocol::{ClientMessage, CostReport, Message, Mod, RunOutcome, RunSource, SessionState, TeamsState, TriggersState};
use crate::rules::js;
use crate::state::Effects;
use crate::state::store::{Store, scope};

/// what a mod watching the costs gets again, at most this often
const COSTS_EVERY_MS: f64 = 60_000.0;
const COSTS_DAYS: u32 = 30;
/// the refresh button turns at least this long, so a quick refresh is still seen, and at most this long
const REFRESH_SHOWN_MS: f64 = 600.0;
const REFRESH_CAP_MS: f64 = 10_000.0;
/// a refresh that runs a trigger turns while its run works, at most this long
const RUN_CAP_MS: f64 = 30.0 * 60_000.0;
/// `MAX_TEAM_TASK`, shared/teams.ts
const MAX_TASK: usize = 20_000;

/// What the other pieces know, given for one call.
pub struct Around<'a> {
    pub store: &'a Store,
    pub teams: &'a TeamsState,
    pub triggers: &'a TriggersState,
    pub costs: Option<&'a CostReport>,
    pub zone: &'a TimeZone,
    /// in milliseconds since 1970
    pub now: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum QuestionKind {
    Trigger,
    Pipeline,
}

/// The trigger or the pipeline a page asked to start, until the user says yes or no.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub kind: QuestionKind,
    pub id: String,
    pub name: String,
    /// read by the user before saying yes; empty for a trigger
    pub task: String,
}

/// The refresh asked by the button.
enum Refreshing {
    /// until the page loaded again or said it refreshed itself
    Button { since: f64, done_at: Option<f64> },
    /// until the run of the refresh trigger no longer works
    Run { since: f64, trigger: String, run: Option<String> },
}

/// One page of a mod. No `Debug`: what waits to be told to it may hold its variables.
pub struct Page {
    key: u64,
    manifest: Mod,
    loads: u64,
    ready: bool,
    watched: BTreeSet<ModData>,
    theme: Option<Value>,
    env_waiting: bool,
    /// set while the page refreshes itself (the kit's `onRefresh`), to whether it says when it is done
    replies: Option<bool>,
    fit: Option<f64>,
    question: Option<Question>,
    refreshing: Option<Refreshing>,
    costs_asked: Option<f64>,
    paced_at: Option<f64>,
    posts: Vec<Value>,
}

impl Page {
    fn new(key: u64, manifest: Mod) -> Self {
        Self {
            key,
            manifest,
            loads: 0,
            ready: false,
            watched: BTreeSet::new(),
            theme: None,
            env_waiting: false,
            replies: None,
            fit: None,
            question: None,
            refreshing: None,
            costs_asked: None,
            paced_at: None,
            posts: Vec::new(),
        }
    }

    /// Where the page is: its own address, at the version of its files.
    pub fn address(&self) -> String {
        format!("{}?v={}", self.manifest.url.0, self.manifest.version)
    }

    /// The web view is made again when this changes.
    pub fn load(&self) -> (u64, u64) {
        (self.manifest.version, self.loads)
    }

    /// The height its page says its content needs.
    pub fn fit(&self) -> Option<f64> {
        self.fit
    }

    pub fn question(&self) -> Option<&Question> {
        self.question.as_ref()
    }

    /// The refresh button turns.
    pub fn refreshing(&self) -> bool {
        self.refreshing.is_some()
    }

    /// What is to be told to the page, once.
    pub fn take_posts(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.posts)
    }

    fn changed(&self, effects: &mut Effects) {
        effects.changed(Change::ModPage(self.key));
    }

    fn post(&mut self, message: Value, effects: &mut Effects) {
        self.posts.push(message);
        self.changed(effects);
    }

    /// A new page: what the one before asked for is not told to it.
    fn reset(&mut self) {
        self.ready = false;
        self.watched.clear();
        self.env_waiting = false;
        self.replies = None;
        self.costs_asked = None;
        self.posts.clear();
    }

    /// The mod as the server lists it again.
    fn follow(&mut self, listed: &Mod, effects: &mut Effects) {
        let now = &self.manifest;
        if now == listed {
            return;
        }
        let again = (now.version, &now.url, &now.trigger, &now.pipeline) != (listed.version, &listed.url, &listed.trigger, &listed.pipeline);
        // it asked for what its mod.json named then
        let renamed = (&now.trigger, &now.pipeline) != (&listed.trigger, &listed.pipeline);
        self.manifest = listed.clone();
        if again {
            self.reset();
        }
        if renamed {
            self.question = None;
        }
        self.changed(effects);
    }

    /// What the kit of this page says.
    pub fn heard(&mut self, message: &str, around: &Around, effects: &mut Effects) {
        let Some(said) = modview::heard(message) else { return };
        let id = self.manifest.id.clone();
        match said {
            Said::Ready => {
                self.ready = true;
                if let Some(theme) = self.theme.clone() {
                    self.post(theme, effects);
                }
            }
            Said::Size(height) => {
                if self.fit != Some(height.into()) {
                    self.fit = Some(height.into());
                    self.changed(effects);
                }
            }
            Said::Escape => {}
            Said::Watch(data) => {
                if self.watched.insert(data) {
                    if data == ModData::Costs {
                        self.ask_costs(around, effects);
                    }
                    self.tell(data, around, effects);
                }
            }
            Said::Unwatch(data) => {
                self.watched.remove(&data);
            }
            Said::RunTrigger => {
                let named = self.manifest.trigger.as_ref();
                if let Some(trigger) = around.triggers.triggers.iter().find(|trigger| Some(&trigger.id) == named && trigger.input.enabled) {
                    self.question = Some(Question { kind: QuestionKind::Trigger, id: trigger.id.clone(), name: trigger.input.name.clone(), task: String::new() });
                    self.changed(effects);
                }
            }
            Said::LaunchPipeline(task) => {
                let task = js::slice(js::trim(&task), 0, MAX_TASK);
                let named = self.manifest.pipeline.as_ref();
                let team = around.teams.teams.iter().find(|team| Some(&team.id) == named);
                if let Some(team) = team.filter(|_| !task.is_empty() && scope::can(around.store.scope(), "launchTeam", None)) {
                    self.question = Some(Question { kind: QuestionKind::Pipeline, id: team.id.clone(), name: team.input.name.clone(), task });
                    self.changed(effects);
                }
            }
            Said::Env => {
                if quiet_send(&ClientMessage::ModEnv { id }, around.store, effects) {
                    self.env_waiting = true;
                }
            }
            Said::StoreGet(name) => {
                quiet_send(&ClientMessage::ModStoreGet { id, name }, around.store, effects);
            }
            Said::StoreSet(name, value) => {
                quiet_send(&ClientMessage::ModStoreSet { id, name, value: value.into() }, around.store, effects);
            }
            Said::Refreshable { on, replies } => self.replies = on.then_some(replies),
            Said::Refreshed => self.finish(around.now),
        }
    }

    fn tell(&mut self, data: ModData, around: &Around, effects: &mut Effects) {
        let value = match data {
            ModData::Sessions => sessions_for_mods(around.store.sessions()),
            ModData::Quota => quota_for_mods(around.store.home(None).quota.as_ref()),
            ModData::Costs => costs_for_mods(around.costs, around.now, COSTS_DAYS, around.zone),
            ModData::Pipeline => pipeline_for_mods(around.teams, self.manifest.pipeline.as_deref()),
        };
        self.post(json!({ "openSpace": "data", "name": data.name(), "value": value }), effects);
    }

    /// This data changed: told again to a page that watches it.
    pub fn changed_data(&mut self, data: ModData, around: &Around, effects: &mut Effects) {
        if self.watched.contains(&data) {
            self.tell(data, around, effects);
        }
    }

    /// The theme as the window wears it now ([`modview::theme_for`]): told once the kit listens, and when it changes.
    pub fn set_theme(&mut self, theme: Value, effects: &mut Effects) {
        if self.theme.as_ref() == Some(&theme) {
            return;
        }
        self.theme = Some(theme.clone());
        if self.ready {
            self.post(theme, effects);
        }
    }

    fn ask_costs(&mut self, around: &Around, effects: &mut Effects) {
        if self.costs_asked.is_none_or(|at| around.now - at > COSTS_EVERY_MS) && send(&ClientMessage::Costs { fresh: None }, around.store, effects) {
            self.costs_asked = Some(around.now);
        }
    }

    /// The page refreshes itself when it can, else it is loaded again.
    fn refresh(&mut self, effects: &mut Effects) {
        if self.replies.is_some() {
            self.post(json!({ "openSpace": "refresh" }), effects);
        } else {
            self.loads += 1;
            self.reset();
            self.changed(effects);
        }
    }

    /// The refresh button: runs the mod's refresh trigger when its settings name one, and turns while the run works.
    pub fn refresh_now(&mut self, around: &Around, effects: &mut Effects) {
        if self.refreshing.is_some() {
            return;
        }
        let since = around.now;
        let named = self.manifest.refresh_trigger.as_ref();
        if let Some(trigger) = around.triggers.triggers.iter().find(|trigger| Some(&trigger.id) == named) {
            if send(&ClientMessage::RunTrigger { id: trigger.id.clone(), test: None, body: None }, around.store, effects) {
                self.refreshing = Some(Refreshing::Run { since, trigger: trigger.id.clone(), run: None });
                self.changed(effects);
            }
            return;
        }
        self.refreshing = Some(Refreshing::Button { since, done_at: None });
        // a page refreshing itself without saying when it is done: the button turns a moment
        let replies = self.replies.unwrap_or(true);
        self.refresh(effects);
        if !replies {
            self.finish(since);
        }
        self.changed(effects);
    }

    /// The page asked by the button is done.
    fn finish(&mut self, now: f64) {
        if let Some(Refreshing::Button { since, done_at: done_at @ None }) = &mut self.refreshing {
            *done_at = Some(now.max(*since + REFRESH_SHOWN_MS));
        }
    }

    /// The web view finished loading.
    pub fn loaded(&mut self, now: f64, effects: &mut Effects) {
        self.finish(now);
        self.changed(effects);
    }

    /// Whether the run of the refresh trigger is over: the firing asked for, then the session it started, until that
    /// session no longer works.
    fn run_over(&mut self, around: &Around) -> bool {
        let Some(Refreshing::Run { since, trigger, run }) = &mut self.refreshing else { return false };
        if around.now >= *since + RUN_CAP_MS {
            return true;
        }
        let found = around.triggers.runs.iter().find(|each| match run {
            Some(id) => each.id == *id,
            None => each.trigger_id == *trigger && each.source == RunSource::Manual && each.at >= *since - 1000.0,
        });
        let Some(found) = found else { return false };
        *run = Some(found.id.clone());
        if matches!(found.outcome, RunOutcome::Queued | RunOutcome::Script) {
            return false;
        }
        let Some(session) = found.session_id.as_ref().filter(|_| found.outcome == RunOutcome::Started) else { return true };
        let state = around.store.sessions().iter().find(|each| each.id == *session).map(|each| &each.state);
        state.is_some_and(|state| !matches!(state, SessionState::Starting | SessionState::Work | SessionState::Perm))
    }

    /// Time passed, or triggers, sessions changed. `shown`: the page is in sight and its pace applies. To be called
    /// then, and at [`Page::due_at`].
    pub fn tick(&mut self, around: &Around, shown: bool, effects: &mut Effects) {
        let now = around.now;
        if let Some(Refreshing::Button { since, done_at }) = &mut self.refreshing {
            if done_at.is_none() && now >= *since + REFRESH_CAP_MS {
                *done_at = Some(now);
            }
            if done_at.is_some_and(|at| now >= at) {
                self.refreshing = None;
                self.changed(effects);
            }
        } else if self.run_over(around) {
            self.refreshing = None;
            self.refresh(effects);
            self.changed(effects);
        }
        // the pace set in its settings, while it is shown
        let every = self.manifest.refresh as f64 * 1000.0;
        if every == 0.0 || self.manifest.draft || !shown {
            self.paced_at = None;
        } else if now - *self.paced_at.get_or_insert(now) >= every {
            self.paced_at = Some(now);
            self.refresh(effects);
        }
        if self.watched.contains(&ModData::Costs) {
            self.ask_costs(around, effects);
        }
    }

    /// When [`Page::tick`] next has something to do by itself.
    pub fn due_at(&self) -> Option<f64> {
        let button = self.refreshing.as_ref().map(|refreshing| match refreshing {
            Refreshing::Button { since, done_at } => done_at.unwrap_or(since + REFRESH_CAP_MS),
            Refreshing::Run { since, .. } => since + RUN_CAP_MS,
        });
        let pace = self.paced_at.map(|at| at + self.manifest.refresh as f64 * 1000.0);
        let costs = self.costs_asked.filter(|_| self.watched.contains(&ModData::Costs)).map(|at| at + COSTS_EVERY_MS + 1.0);
        [button, pace, costs].into_iter().flatten().min_by(f64::total_cmp)
    }

    /// The user's answer to [`Page::question`].
    pub fn answer(&mut self, yes: bool, store: &Store, effects: &mut Effects) {
        let Some(question) = self.question.take() else { return };
        self.changed(effects);
        if !yes {
            return;
        }
        let message = match question.kind {
            QuestionKind::Trigger => ClientMessage::RunTrigger { id: question.id, test: None, body: None },
            QuestionKind::Pipeline => ClientMessage::LaunchTeam { id: question.id, task: question.task, account: None },
        };
        send(&message, store, effects);
    }

    /// The page is in sight: its data that changed while it was not is now seen.
    pub fn see(&self, store: &Store, effects: &mut Effects) {
        if self.manifest.unread {
            quiet_send(&ClientMessage::ModSeen { id: self.manifest.id.clone() }, store, effects);
        }
    }
}

/// The pages open now.
#[derive(Default)]
pub struct Pages {
    open: BTreeMap<u64, Page>,
    opened: u64,
}

impl Pages {
    /// A page of this mod is shown: its number.
    pub fn open(&mut self, listed: &Mod) -> u64 {
        self.opened += 1;
        self.open.insert(self.opened, Page::new(self.opened, listed.clone()));
        self.opened
    }

    /// It is shown no more: it is told nothing from now on.
    pub fn close(&mut self, key: u64) {
        self.open.remove(&key);
    }

    pub fn get(&self, key: u64) -> Option<&Page> {
        self.open.get(&key)
    }

    pub fn get_mut(&mut self, key: u64) -> Option<&mut Page> {
        self.open.get_mut(&key)
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::Mods { mods } | Message::Hello { mods, .. } => {
                for page in self.open.values_mut() {
                    if let Some(listed) = mods.iter().find(|listed| listed.id == page.manifest.id) {
                        page.follow(listed, effects);
                    }
                }
            }
            // to the pages of that mod that asked, and to no other
            Message::ModEnv { id, env } => {
                for page in self.open.values_mut().filter(|page| page.manifest.id == *id) {
                    if std::mem::take(&mut page.env_waiting) {
                        page.post(json!({ "openSpace": "env", "env": env.0 }), effects);
                    }
                }
            }
            Message::ModStore { id, name, value } => {
                for page in self.open.values_mut().filter(|page| page.manifest.id == *id) {
                    page.post(json!({ "openSpace": "store", "name": name, "value": value.0 }), effects);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
