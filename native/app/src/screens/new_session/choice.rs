//! What a session would start with, worked out from what was chosen and what the server said.

use std::time::{SystemTime, UNIX_EPOCH};

use rune::time::LocalTime;
use snowkite_core::protocol::{
    Conversation, FolderRepo, Isolate, LibraryAgent, MachineState, Preferences, ProjectDefaults, Session, SessionExtras, SessionOptions, Team, WorkerSignIn,
};
use snowkite_core::rules::folders::default_folder;
use snowkite_core::rules::providers::{Capability, agent_clis, new_session_provider, provider_can};
use snowkite_core::state::list::labels;
use snowkite_core::state::list::machines::{on_computer, project_folder, reach_of, start_state};
use snowkite_core::state::list::projects::{active_project, projects_of};
use snowkite_core::state::list::queue::agent_on;
use snowkite_core::state::list::starts::{StartFrom, isolation_of};
use snowkite_core::state::list::worktrees::{occupants, starts_isolated};
use snowkite_core::state::store::drafts::LAUNCHER_DRAFT;
use snowkite_core::state::store::machines::{Home, Machine, place_of};
use snowkite_core::state::thread::quotes::with_quotes;
use snowkite_core::words::t;

use super::{MACHINE, NewSession, Settings};
use crate::Snowkite;
use crate::screens::menus::{AUTO, AccountChoice, ProviderChoice, Tuning, Who};
pub(super) use crate::screens::settings::links::last_there;
use crate::screens::shared::marks::{can_now, is_limited};

pub(super) fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
}

/// The launcher as it stands, read anew for each frame and each click.
pub(super) struct Choice<'a> {
    app: &'a Snowkite,
    own: &'a NewSession,
    /// none: this computer
    pub machine: Option<&'a str>,
    /// what keeps a session from starting on that machine
    pub away: Option<MachineState>,
    pub team: Option<&'a Team>,
    pub agent: Option<&'a LibraryAgent>,
    pub start_folder: String,
    pub cwd: String,
    pub query: &'a str,
    pub provider: String,
    pub repo: Option<&'a FolderRepo>,
    /// the sessions that work in its main checkout
    pub taken: Vec<&'a Session>,
    pub can_isolate: bool,
    pub isolated: bool,
}

impl<'a> Choice<'a> {
    pub fn of(app: &'a Snowkite) -> Self {
        let (own, store) = (&app.new_session, &app.state.store);
        let chosen = &own.chosen;
        // one unlinked since: this computer
        let picked = app.state.desk.kept(MACHINE).and_then(|kept| kept.as_str()).and_then(|id| store.machine(id));
        let machine = picked.map(|machine| machine.listed.id.as_str());
        let away = machine.and_then(|machine| start_state(store, machine));
        let teams = if machine.is_none() && can_now(store, "launchTeam", None) { app.state.teams.pipelines().teams.as_slice() } else { &[] };
        let team = match &chosen.who {
            Who::Pipeline(id) => teams.iter().find(|team| &team.id == id),
            _ => None,
        };
        let agent = match &chosen.who {
            Who::Agent(id) if machine.is_none() => app.state.teams.agents().iter().find(|agent| &agent.agent.id == id),
            _ => None,
        };
        let home = store.home(machine);
        let preferences = preferences(app, home);
        let project = project(app);
        let project = project_folder(&project, machine);
        let default = preferences.and_then(|preferences| preferences.default_folder.as_deref()).unwrap_or_default();
        let start_folder = default_folder(&home.roots, if project.is_empty() { default } else { project }).to_owned();
        // a folder typed or picked is one of the computer it was picked on
        let folder = Some(chosen.folder.1.trim()).filter(|folder| !folder.is_empty() && chosen.folder.0.as_deref() == machine);
        let cwd = team.map_or_else(|| folder.map_or_else(|| start_folder.clone(), str::to_owned), |team| team.input.cwd.clone());

        let place = place_of(machine, &cwd);
        let repo = store.folder_repo(&place).flatten();
        let taken = repo.map_or_else(Vec::new, |repo| occupants(on_computer(store.sessions(), machine), &repo.root, None));
        let provider = provider(app, home, preferences, project_of(repo).and_then(|project| project.provider.as_deref()));
        let usual = preferences.and_then(|preferences| preferences.isolate.clone()).unwrap_or_default();
        let isolate = project_of(repo).and_then(|project| project.isolate).map_or(usual, |own| if own { Isolate::Always } else { Isolate::Never });
        let can_isolate = chosen.resume.is_none() && team.is_none() && repo.is_some_and(|repo| !repo.branch.is_empty());
        let isolated =
            can_isolate && chosen.isolated.as_ref().filter(|(of, _)| *of == place).map_or_else(|| starts_isolated(&isolate, repo, taken.len()), |(_, isolated)| *isolated);
        Self { app, own, machine, away, team, agent, start_folder, cwd, query: own.find.text.trim(), provider, repo, taken, can_isolate, isolated }
    }

    fn home(&self) -> &'a Home {
        self.app.state.store.home(self.machine)
    }

    pub fn preferences(&self) -> Option<&'a Preferences> {
        preferences(self.app, self.home())
    }

    pub fn settings(&self) -> Settings {
        let Some(preferences) = self.preferences() else { return Settings::default() };
        let project = project_of(self.repo);
        let claude = |project: &&ProjectDefaults| project.provider.as_deref().is_none_or(|provider| provider == "claude");
        Settings {
            model: project.filter(claude).and_then(|project| project.model.clone()).or(preferences.model.clone()).unwrap_or_default(),
            effort: preferences.effort.clone().filter(|effort| !effort.as_str().is_empty()),
            mode: project.and_then(|project| project.permission_mode.clone()).or(preferences.permission_mode.clone()).unwrap_or_default(),
        }
    }

    /// The folder as it is keyed: the same path on two computers is two folders.
    pub fn place(&self) -> String {
        place_of(self.machine, &self.cwd)
    }

    pub fn reach(&self) -> u64 {
        // this computer's is always 0: one more tells it from none
        reach_of(&self.app.state.store, self.machine).map_or(0, |reach| reach + 1)
    }

    pub fn on(&self) -> Option<&'a Machine> {
        self.app.state.store.machine(self.machine?)
    }

    pub fn on_agent(&self) -> bool {
        self.provider != "claude"
    }

    pub fn can(&self, capability: Capability) -> bool {
        provider_can(Some(&self.provider), capability)
    }

    pub fn lists_conversations(&self) -> bool {
        self.team.is_none() && self.can(Capability::ResumeList)
    }

    /// The folder's conversations, none until the server gave those asked for.
    pub fn conversations(&self) -> Option<&'a [Conversation]> {
        let found = self.app.state.store.conversations()?;
        (found.cwd == self.place() && found.query == self.query && found.everywhere == self.everywhere()).then_some(found.list.as_slice())
    }

    pub fn everywhere(&self) -> bool {
        self.own.chosen.everywhere
    }

    fn resumed(&self) -> Option<&'a Conversation> {
        let id = self.own.chosen.resume.as_ref()?;
        self.app.state.store.conversations()?.list.iter().find(|conversation| conversation.id == *id)
    }

    /// What is typed then what it quotes, as it is sent: a session is named after its first words.
    pub fn message(&self) -> String {
        with_quotes(self.own.edit.text.trim(), self.app.state.thread.quotes.of(LAUNCHER_DRAFT), true, &self.app.message_box.pictures(LAUNCHER_DRAFT))
    }

    pub fn resuming(&self) -> bool {
        self.own.chosen.resume.is_some()
    }

    /// Asked of the machine and not there yet: the words stay, and are not asked twice.
    pub fn waiting(&self) -> bool {
        self.machine.is_some() && self.app.state.desk.ui().machine_start.as_ref().map(|start| start.machine.as_str()) == self.machine
    }

    pub fn ready(&self) -> bool {
        let words = !self.message().is_empty();
        let boxes = &self.app.message_box;
        // a pipeline is told its task in words; a session takes files alone too, once they are all there
        let session = || !boxes.preparing(LAUNCHER_DRAFT) && (words || boxes.has_files(LAUNCHER_DRAFT) || self.resuming());
        !self.waiting() && if self.team.is_some() { words } else { session() }
    }

    /// Why no session can start on that machine for now.
    pub fn why_away(&self) -> String {
        let (Some(machine), Some(state)) = (self.on(), &self.away) else { return String::new() };
        let (words, name) = (&t().composer.launcher, &machine.listed.name);
        match state {
            MachineState::Offline => {
                let format = self.app.state.store.preferences().and_then(|preferences| preferences.time_format.clone()).unwrap_or_default();
                let since = machine.listed.seen_at.map(|at| last_there(LocalTime::at(at as i64), LocalTime::at(now()), labels::locale(), &format));
                (words.offline)(name, &since.unwrap_or_default())
            }
            MachineState::Older => (words.older)(name),
            MachineState::Newer => (words.newer)(name),
            MachineState::Revoked => (words.revoked)(name),
            _ => (words.connecting)(name),
        }
    }

    /// What is said under the box.
    pub fn note(&self) -> String {
        match self.on().filter(|_| self.waiting()) {
            Some(machine) if self.away.is_some() => (t().composer.launcher.starting_away)(&machine.listed.name),
            Some(machine) => (t().composer.launcher.starting_on)(&machine.listed.name),
            None => self.why_away(),
        }
    }

    /// What a session of its own starts from, when something was picked for this folder.
    pub fn from(&self) -> Option<&'a StartFrom> {
        self.own.chosen.from.as_ref().filter(|(of, _)| *of == self.place()).map(|(_, from)| from)
    }

    /// The branch a session of its own starts from.
    pub fn base(&self) -> &'a str {
        match self.from() {
            Some(StartFrom::Branch(branch)) => branch,
            _ => self.repo.map_or("", |repo| repo.branch.as_str()),
        }
    }

    pub fn account(&self) -> String {
        let default = self.app.state.store.preferences().and_then(|preferences| preferences.default_account.clone()).unwrap_or_default();
        // "" is the main one
        let default = if self.app.state.accounts.accounts().iter().any(|account| account.id == default) { default } else { String::new() };
        self.own.chosen.account.clone().unwrap_or(default)
    }

    fn agent_model(&self) -> &'a str {
        let project = project_of(self.repo).filter(|project| project.provider.as_ref() == Some(&self.provider)).and_then(|project| project.model.as_deref());
        self.own.chosen.agent_model.as_ref().filter(|(of, _)| *of == self.provider).map_or(project.unwrap_or_default(), |(_, model)| model.as_str())
    }

    /// What the button of the settings shows, none for a pipeline: it has its own.
    pub fn tuning(&self) -> Option<Tuning> {
        if self.team.is_some() {
            return None;
        }
        let chosen = &self.own.chosen;
        let shown = Tuning {
            permission_mode: chosen.settings.mode.clone(),
            cwd: self.cwd.clone(),
            machine: self.machine.map(str::to_owned),
            account: self.machine.is_none().then(|| AccountChoice { id: self.account(), started: false }),
            provider: (!self.resuming() && !is_limited(&self.app.state.store)).then(|| ProviderChoice { value: self.provider.clone(), ..ProviderChoice::default() }),
            ..Tuning::default()
        };
        Some(if self.on_agent() {
            Tuning { model: self.agent_model().to_owned(), chosen: chosen.agent_options.get(&self.provider).cloned().unwrap_or_default(), ..shown }
        } else {
            Tuning { model: chosen.settings.model.clone(), effort: chosen.settings.effort.clone(), ultracode: chosen.ultracode, fast_mode: chosen.fast, ..shown }
        })
    }

    /// What the server is asked, as the page asks it.
    pub fn options(&self) -> SessionOptions {
        let chosen = &self.own.chosen;
        let text = self.message();
        let branch = self.repo.map_or("", |repo| repo.branch.as_str());
        let isolate = self.isolated.then(|| isolation_of(self.from(), branch));
        let mut extras = SessionExtras {
            model: Some(chosen.settings.model.clone()),
            effort: chosen.settings.effort.clone().filter(|_| self.can(Capability::Effort)),
            ultracode: (chosen.ultracode && self.can(Capability::Ultracode)).then_some(true),
            fast_mode: (chosen.fast && self.can(Capability::FastMode)).then_some(true),
            permission_mode: Some(chosen.settings.mode.clone()),
            agent: self.agent.map(|agent| agent.agent.id.clone()),
            text: (!text.is_empty()).then_some(text),
            resume_id: chosen.resume.clone(),
            ticket: chosen.ticket.clone(),
            isolate,
            account: self.machine.is_none().then(|| self.account()),
            ..SessionExtras::default()
        };
        if !self.resuming() || self.on_agent() {
            extras.provider = Some(self.provider.clone());
            extras.provider_model = Some(self.agent_model().to_owned()).filter(|model| self.on_agent() && !model.is_empty());
            extras.provider_options = chosen.agent_options.get(&self.provider).cloned();
        }
        let cwd = self.resumed().and_then(|conversation| conversation.cwd.clone()).unwrap_or_else(|| self.cwd.clone());
        SessionOptions { cwd, extras }
    }
}

/// Those of the computer, never this one's in their place once it said its own.
fn preferences<'a>(app: &'a Snowkite, home: &'a Home) -> Option<&'a Preferences> {
    home.preferences.as_deref().or(app.state.store.preferences())
}

/// What the project of the folder has its sessions start on.
fn project_of(repo: Option<&FolderRepo>) -> Option<&ProjectDefaults> {
    repo?.project.as_ref()
}

/// What it runs on: `claude`, or an agent found, signed in and on.
fn provider(app: &Snowkite, home: &Home, preferences: Option<&Preferences>, project: Option<&str>) -> String {
    let none = Preferences::default();
    let preferences = preferences.unwrap_or(&none);
    let added = preferences.agents.as_deref().unwrap_or_default();
    let on = |cli: &String| home.worker_status.get(cli) == Some(&WorkerSignIn::Ready) && agent_on(cli, preferences);
    let ready: Vec<String> = if is_limited(&app.state.store) { vec![] } else { agent_clis(added).into_iter().filter(on).collect() };
    match &app.new_session.chosen.provider {
        Some(chosen) if chosen == "claude" || ready.contains(chosen) => chosen.clone(),
        _ => {
            let claude = home.claude.as_ref().is_none_or(|claude| claude.found);
            if let Some(wished) = project.filter(|wished| if *wished == "claude" { claude } else { ready.iter().any(|cli| cli == wished) }) {
                return wished.to_owned();
            }
            new_session_provider(preferences.default_provider.as_deref(), added, preferences.provider_fallback_order.as_deref().unwrap_or_default(), &ready, claude)
        }
    }
}

/// The project picked in the header, where a new session goes; "" for all.
fn project(app: &Snowkite) -> String {
    let picked = app.state.desk.ui().project.as_str();
    if picked.is_empty() {
        return String::new();
    }
    let store = &app.state.store;
    let projects = projects_of(store.sessions(), store.seen(), &app.state.teams.pipelines().runs, |id| store.machine(id).map(|machine| machine.listed.name.as_str()));
    active_project(&projects, picked).to_owned()
}

/// Who takes it, as long as they are still there.
pub(super) fn who(choice: &Choice) -> Who {
    if choice.team.is_some() || choice.agent.is_some() { choice.own.chosen.who.clone() } else { AUTO }
}
