//! What is shown over and beside the sessions: panels, pages, dialogs, mods, the floating browser, windows taken out.

use serde::Deserialize;
use serde_json::{Value, json};

use super::super::layout::docking::mod_slot;
use super::super::layout::out::{OutTarget, out_key, parse_out};
use super::super::layout::stack::{self, FOCUS_TILING as TILING};
use super::{
    AddonsPage, BannerChange, Beside, Change, Click, ModKind, NewSessionDraft, PanelView, PipTarget, ProjectSearch, RuleDraft, SettingsSection, Studio, SwarmPanel, UnderRecap,
    View,
};
use crate::protocol::{ClientMessage, ModEnvValue, Preferences, Session, SessionExtras, SessionOptions};
use crate::rules::simulator::SIMULATOR_LANE;
use crate::state::store::scope;
use crate::state::workspace::mods::{self, ModOpening, ModPlacement, ModStep};

/// The panel a floating picture comes from and goes back to.
fn view_of_lane(lane: u64) -> PanelView {
    if lane == SIMULATOR_LANE { PanelView::Simulator } else { PanelView::Browser }
}

impl Click<'_> {
    pub(super) fn session(&self, id: &str) -> Option<&Session> {
        self.store.sessions().iter().find(|session| session.id == id)
    }

    /// The tab of a session's window, in the main one or in its own.
    pub fn set_panel(&mut self, session: &str, view: PanelView) {
        if self.desk.ui.panel(session) == view {
            return;
        }
        match view {
            PanelView::Thread => self.desk.ui.views.remove(session),
            view => self.desk.ui.views.insert(session.to_owned(), view),
        };
        self.changed(Change::Views);
    }

    /// The tab of the session that has the keyboard; a view of Claude Code is asked for at once.
    pub fn show_panel(&mut self, view: PanelView) {
        let Some(focused) = self.desk.focused.clone() else { return };
        if let PanelView::Inspect(asked) = &view {
            self.inspect(&focused, asked.clone());
        }
        self.set_panel(&focused, view);
    }

    pub fn show_lane(&mut self, session: &str, lane: u64) {
        self.desk.ui.lanes.insert(session.to_owned(), lane);
        self.changed(Change::Views);
    }

    pub fn show_page(&mut self, session: &str, url: &str) {
        self.desk.ui.pages.insert(session.to_owned(), url.to_owned());
        self.changed(Change::Views);
        if self.desk.focused.as_deref() == Some(session) {
            self.show_panel(PanelView::Pages);
        }
    }

    /// The keys window of a session (none closes it).
    pub fn open_secrets(&mut self, session: Option<&str>, name: &str) {
        self.desk.ui.secrets = session.map(|session| (session.to_owned(), name.to_owned()));
        self.changed(Change::Dialogs);
    }

    /// The browser, or the simulator, floating over the sessions.
    pub fn open_pip(&mut self, session: &str, lane: u64) {
        // out in a window of its own already, where it shows
        if self.is_out(&format!("browser:{session}:{lane}")) {
            return;
        }
        // the browser leaves the panel that showed it; the one with the keyboard keeps its other tabs
        if self.desk.focused.as_deref() != Some(session) || self.desk.ui.panel(session) == view_of_lane(lane) {
            self.set_panel(session, PanelView::Thread);
        }
        self.desk.pip_dismissed.retain(|dismissed| dismissed != session);
        self.desk.ui.pip = Some(PipTarget { session_id: session.to_owned(), lane });
        self.changed(Change::Pip);
    }

    pub fn close_pip(&mut self) {
        if self.desk.ui.pip.take().is_some() {
            self.changed(Change::Pip);
        }
    }

    /// Closed by the user: it does not come back by itself while that session's turn goes on.
    pub fn dismiss_pip(&mut self) {
        // a simulator never comes by itself
        if let Some(pip) = self.desk.ui.pip.as_ref().filter(|pip| pip.lane != SIMULATOR_LANE) {
            self.desk.pip_dismissed.retain(|dismissed| *dismissed != pip.session_id);
            self.desk.pip_dismissed.push(pip.session_id.clone());
        }
        self.close_pip();
    }

    /// Puts the floating picture back in its session's window.
    pub fn dock_pip(&mut self) {
        let Some(PipTarget { session_id, lane }) = self.desk.ui.pip.clone() else { return };
        self.close_pip();
        if self.session(&session_id).is_none() {
            return;
        }
        self.show(&session_id);
        if lane != SIMULATOR_LANE {
            self.show_lane(&session_id, lane);
        }
        self.set_panel(&session_id, view_of_lane(lane));
    }

    /// Takes a window out into one of its own, or brings that one forward. It leaves here once it says it is out.
    pub fn pop_out(&mut self, target: &OutTarget) {
        self.changed(Change::PopOut(out_key(target)));
    }

    /// A window says it is out, or gone: out, it leaves the main window.
    pub fn note_out(&mut self, key: &str, out: bool) {
        self.desk.ui.out.retain(|other| other != key);
        if out {
            self.desk.ui.out.push(key.to_owned());
        } else if let Some(OutTarget::Session { session_id }) = parse_out(key) {
            self.desk.ui.alone.remove(&session_id);
        }
        self.changed(Change::Out);
        match parse_out(key).filter(|_| out) {
            Some(OutTarget::Session { session_id }) => self.close(&session_id),
            Some(OutTarget::Mod { mod_id }) if self.desk.ui.open_mods.contains(&mod_id) => self.close_mod(&mod_id),
            Some(OutTarget::Browser { session_id, lane }) if self.desk.ui.pip == Some(PipTarget { session_id: session_id.clone(), lane: lane.into() }) => self.close_pip(),
            _ => {}
        }
        self.desk.hold();
    }

    /// A window out goes back into the main one.
    pub fn put_back(&mut self, target: &OutTarget) {
        let key = out_key(target);
        self.desk.ui.out.retain(|other| *other != key);
        self.desk.hold();
        self.changed(Change::Out);
        match target {
            OutTarget::Session { session_id } if self.session(session_id).is_some() => self.show(session_id),
            OutTarget::Mod { mod_id } => self.open_mod(mod_id),
            OutTarget::Browser { session_id, lane } if self.session(session_id).is_some() => self.open_pip(session_id, (*lane).into()),
            _ => {}
        }
    }

    pub fn set_view(&mut self, view: View) {
        self.close_recap_page();
        self.desk.ui.automata_open = false;
        self.desk.ui.teams_open = false;
        self.close_addons();
        if self.desk.ui.mod_page.is_some() {
            self.open_mod_page(None);
        }
        self.desk.ui.launcher_open &= view == View::Focus;
        self.desk.ui.view = view;
        self.desk.ui.swarm_panel = None;
        self.changed(Change::Pages);
    }

    /// Opens a panel over the Swarm page, or closes it; the sessions stay open in theirs.
    pub fn open_swarm_panel(&mut self, panel: Option<SwarmPanel>) {
        if self.desk.ui.view == View::Swarm && self.desk.ui.swarm_panel != panel {
            self.desk.ui.swarm_panel = panel;
            self.changed(Change::Pages);
        }
    }

    /// The same session, in its page.
    pub fn leave_swarm_for_session(&mut self) {
        self.set_view(View::Focus);
    }

    /// Opens a session over the Swarm page. `together`: one of a pipeline opens on what its agents say together.
    pub fn show_in_swarm(&mut self, id: &str, together: bool) {
        let team = self.session(id).and_then(|session| session.team.as_ref()).map(|team| team.run_id.clone());
        let Some(run) = team else {
            self.show(id);
            self.follow_in_swarm(id);
            return;
        };
        let lead = self.store.sessions().iter().find(|session| session.team.as_ref().is_some_and(|team| team.run_id == run && team.member == "lead"));
        let lead = lead.map_or_else(|| id.to_owned(), |lead| lead.id.clone());
        self.show(&lead);
        let from = self.desk.focused.clone().unwrap_or_else(|| lead.clone());
        self.team_tab(&run, &from, (!together).then_some(id), &lead);
        self.follow_in_swarm(id);
    }

    /// A session the user goes to from the Swarm page opens over it, unless it is in a window of its own.
    pub(super) fn follow_in_swarm(&mut self, id: &str) {
        if !self.is_out(&out_key(&OutTarget::Session { session_id: id.to_owned() })) {
            self.open_swarm_panel(Some(SwarmPanel::Session));
        }
    }

    pub fn set_project(&mut self, project: &str) {
        if self.desk.ui.project != project {
            project.clone_into(&mut self.desk.ui.project);
            self.changed(Change::Project);
        }
    }

    pub fn toggle_sound(&mut self) {
        self.desk.ui.muted = !self.desk.ui.muted;
        // a sample of what was turned on
        if !self.desk.ui.muted {
            self.changed(Change::Chime { blocked: false });
        }
    }

    /// The server keeps the setting and tells every window.
    pub fn toggle_notifications(&mut self) {
        let on = self.store.preferences().and_then(|preferences| preferences.notifications).unwrap_or(true);
        self.send(&ClientMessage::Preferences { preferences: Box::new(Preferences { notifications: Some(!on), ..Preferences::default() }) });
    }

    /// The search palette, its field starting with `query` ("/" for the commands); none closes it.
    pub fn open_palette(&mut self, query: Option<&str>) {
        self.desk.ui.palette = query.map(str::to_owned);
        self.changed(Change::Dialogs);
    }

    /// The search in the files of the open session; none closes it.
    pub fn open_project_search(&mut self, mode: Option<ProjectSearch>) {
        self.desk.ui.project_search = mode;
        self.changed(Change::Dialogs);
    }

    pub fn open_usage(&mut self, open: bool) {
        self.desk.ui.usage_open = open;
        self.changed(Change::Dialogs);
    }

    pub fn open_whats_new(&mut self, open: bool) {
        self.desk.ui.whats_new_open = open;
        self.changed(Change::Dialogs);
    }

    /// The search bar of the thread, starting with `seed`.
    pub fn open_search(&mut self, open: bool, seed: &str) {
        self.desk.ui.search_open = open;
        seed.clone_into(&mut self.desk.ui.search_seed);
        self.changed(Change::Search);
    }

    /// The settings on a section and a row. Opened without a section: from the top, not where they were left.
    pub fn open_settings(&mut self, open: bool, section: Option<SettingsSection>, row: Option<&str>) {
        let ui = &mut self.desk.ui;
        ui.settings_section = section.unwrap_or(if open && !ui.settings_open { SettingsSection::General } else { ui.settings_section });
        ui.settings_open = open;
        if !open {
            ui.studio = None;
        }
        ui.settings_row = row.map(str::to_owned);
        self.changed(Change::Dialogs);
    }

    /// The tagging rules, on a new one made from what this session works on.
    pub fn make_rule(&mut self, session: &str) {
        let Some(session) = self.session(session) else { return };
        let written = |branch: Option<&String>| branch.filter(|branch| !branch.is_empty()).cloned();
        let branch = written(session.repo.as_ref().and_then(|repo| repo.branch.as_ref()))
            .or_else(|| written(session.pull_requests.iter().flatten().last().and_then(|request| request.head.as_ref())))
            .or_else(|| session.worktree.as_ref().map(|worktree| worktree.branch.clone()));
        let draft = RuleDraft { repo: session.repo.as_ref().map(|repo| repo.main.clone()), branch, tags: session.tags.clone().unwrap_or_default() };
        self.open_settings(true, Some(SettingsSection::Tags), Some("tagRules"));
        self.desk.ui.rule_draft = Some(draft);
    }

    /// The rule asked for from a session, once: none is left for the next time the rules are opened.
    pub fn take_rule_draft(&mut self) -> Option<RuleDraft> {
        self.desk.ui.rule_draft.take()
    }

    pub fn open_board(&mut self, open: bool) {
        self.desk.ui.board_open = open;
        self.changed(Change::Dialogs);
    }

    /// The automations' page, on a run (its thread is asked for) or one of its sub-agents; `fresh`: a new trigger.
    pub fn open_automata(&mut self, open: bool, run: Option<&str>, agent: Option<&str>, fresh: bool) {
        if open {
            self.leave_mod_page_and_dashboards();
            self.desk.ui.teams_open = false;
            self.desk.ui.addons = None;
            self.close_recap_page();
        }
        let run = run.filter(|_| open);
        let ui = &mut self.desk.ui;
        ui.automata_open = open;
        ui.automata_fresh = open && fresh;
        ui.automaton_id = run.map(str::to_owned);
        ui.automaton_agent = agent.filter(|_| run.is_some()).map(str::to_owned);
        self.changed(Change::Pages);
        if let Some(run) = run
            && scope::can(self.store.scope(), "automatonLog", None)
        {
            self.send(&ClientMessage::AutomatonLog { run_id: run.to_owned() });
        }
    }

    fn leave_mod_page_and_dashboards(&mut self) {
        if self.desk.ui.mod_page.is_some() {
            self.open_mod_page(None);
        }
        if self.desk.ui.view != View::Focus {
            self.set_view(View::Focus);
        }
    }

    fn close_recap_page(&mut self) {
        self.desk.ui.recap_open = false;
        self.desk.under_recap = None;
    }

    /// The recap of what happened while away; closed, what was under it comes back.
    pub fn open_recap(&mut self, open: bool) {
        if open && self.desk.ui.mod_page.is_some() {
            self.open_mod_page(None);
        }
        let ui = &mut self.desk.ui;
        if open == ui.recap_open {
            return;
        }
        ui.recap_open = open;
        if open {
            self.desk.under_recap = Some(UnderRecap { view: ui.view, automata: ui.automata_open, teams: ui.teams_open, addons: ui.addons });
            (ui.view, ui.automata_open, ui.teams_open, ui.addons) = (View::Focus, false, false, None);
        } else if let Some(under) = self.desk.under_recap.take() {
            (ui.view, ui.automata_open, ui.teams_open, ui.addons) = (under.view, under.automata, under.teams, under.addons);
        }
        self.changed(Change::Pages);
        if !open && let Some(focused) = self.desk.focused.clone() {
            self.mark_seen(&focused);
        }
    }

    /// The pipelines' page, on this one ("new" for a new one, none for none picked).
    pub fn open_teams(&mut self, open: bool, team: Option<&str>) {
        if open {
            self.leave_mod_page_and_dashboards();
            self.desk.ui.automata_open = false;
            self.desk.ui.addons = None;
            self.close_recap_page();
        }
        self.desk.ui.teams_open = open;
        self.desk.ui.team_id = team.filter(|_| open).map(str::to_owned);
        self.changed(Change::Pages);
    }

    /// The pipelines' page on this one, asking what to launch it on.
    pub fn ask_team_launch(&mut self, team: &str, now: f64) {
        self.open_teams(true, Some(team));
        self.desk.ui.team_ask = Some((team.to_owned(), now));
    }

    /// The page of the tools or of the mods, in the place of any other (none closes it).
    pub fn open_addons(&mut self, page: Option<AddonsPage>) {
        if page.is_some() {
            self.leave_mod_page_and_dashboards();
            self.desk.ui.automata_open = false;
            self.desk.ui.teams_open = false;
            self.close_recap_page();
        }
        self.desk.ui.addons = page;
        self.desk.ui.mod_settings = None;
        self.changed(Change::Pages);
    }

    fn close_addons(&mut self) {
        self.desk.ui.addons = None;
        self.desk.ui.mod_settings = None;
    }

    /// Hides the list of sessions, or shows it again.
    pub fn hide_list(&mut self, hidden: bool) {
        if self.desk.ui.list_hidden != hidden {
            self.desk.ui.list_hidden = hidden;
            self.changed(Change::List);
        }
    }

    /// The dialog that connects a mod to its service (none closes it).
    pub fn open_mod_connect(&mut self, id: Option<&str>) {
        self.desk.ui.mod_connecting = id.map(str::to_owned);
        self.changed(Change::Dialogs);
    }

    /// Connects a mod with the values it asks for.
    pub fn connect_mod(&mut self, id: &str, env: Vec<ModEnvValue>) -> bool {
        self.connected(&ClientMessage::ConnectMod { id: id.to_owned(), env: Some(env), connection: None })
    }

    /// Connects a mod with an account of the Tools page.
    pub fn give_connection(&mut self, id: &str, connection: &str) -> bool {
        self.connected(&ClientMessage::ConnectMod { id: id.to_owned(), env: None, connection: Some(connection.to_owned()) })
    }

    fn connected(&mut self, message: &ClientMessage) -> bool {
        let sent = self.send(message);
        if sent {
            self.desk.ui.mod_connections += 1;
            self.changed(Change::Mods);
        }
        sent
    }

    /// A mod's settings, beside the page of the mods, or in a drawer of the dashboards when these are shown (none closes
    /// them).
    pub fn open_mod_settings(&mut self, id: Option<&str>) {
        if id.is_some() && self.desk.ui.view != View::Dashboards {
            self.open_addons(Some(AddonsPage::Mods));
        }
        self.desk.ui.mod_settings = id.map(str::to_owned);
        self.changed(Change::Dialogs);
    }

    /// The mod last touched is on top.
    fn raise_mod(&mut self, id: &str) {
        self.desk.ui.open_mods.retain(|other| other != id);
        self.desk.ui.open_mods.push(id.to_owned());
        self.changed(Change::Mods);
    }

    /// Opens a mod's window, or brings it to the front.
    pub fn open_mod(&mut self, id: &str) {
        let key = format!("mod:{id}");
        if self.is_out(&key) {
            self.changed(Change::PopOut(key));
            return;
        }
        if self.desk.ui.mod_page.as_ref().is_some_and(|page| page != id) {
            self.open_mod_page(None);
        }
        let opening = !self.desk.ui.open_mods.iter().any(|other| other == id);
        self.raise_mod(id);
        let slot = mod_slot(id);
        if !opening || self.desk.ui.columns.iter().flatten().any(|other| *other == slot) {
            return;
        }
        let Some(columns) = stack::add_to(&self.desk.ui.columns, &slot, self.max_columns(), TILING) else { return };
        if self.desk.ui.view != View::Focus {
            self.set_view(View::Focus);
        }
        self.desk.ui.zoomed = None;
        self.arrange(columns, None);
    }

    pub fn close_mod(&mut self, id: &str) {
        if self.desk.ui.mod_page.as_deref() == Some(id) {
            self.desk.ui.mod_page = None;
            self.changed(Change::Pages);
        }
        self.desk.ui.open_mods.retain(|other| other != id);
        self.changed(Change::Mods);
        self.undock_mod(id);
    }

    /// A mod on the whole page (none: back to the sessions).
    pub fn open_mod_page(&mut self, id: Option<&str>) {
        let Some(id) = id else {
            let Some(was) = self.desk.ui.mod_page.take() else { return };
            self.changed(Change::Pages);
            let slot = mod_slot(&was);
            if !self.desk.ui.columns.iter().flatten().any(|other| *other == slot) {
                self.close_mod(&was);
            }
            return;
        };
        let key = format!("mod:{id}");
        if self.is_out(&key) {
            self.changed(Change::PopOut(key));
            return;
        }
        if self.desk.ui.mod_page.as_deref() == Some(id) {
            return;
        }
        self.set_view(View::Focus);
        self.raise_mod(id);
        self.desk.ui.mod_page = Some(id.to_owned());
        self.desk.ui.search_open = false;
    }

    /// Asks for a new mod: a session starts writing it, opened here. `here`: the mod is placed where it was asked
    /// for, and its session stays in the background.
    pub fn create_mod(&mut self, text: &str, here: bool) -> bool {
        if !self.send(&ClientMessage::CreateMod { text: text.to_owned(), background: here, banner: false }) {
            return false;
        }
        self.desk.awaited_on = None;
        if here {
            self.desk.mod_here = true;
        } else {
            self.desk.ui.awaiting_new = true;
        }
        true
    }

    /// Asks for a new mod from the page of the mods, where it shows as it is made.
    pub fn describe_mod(&mut self, request: &str, kind: ModKind) -> bool {
        let banner = kind == ModKind::Banner;
        let sent = self.send(&ClientMessage::CreateMod { text: request.to_owned(), background: true, banner });
        if sent {
            if banner {
                self.desk.ui.studio = Some(Studio::Sent);
            }
            self.desk.ui.mods_asked += 1;
            self.changed(Change::Mods);
        }
        sent
    }

    pub fn open_studio(&mut self, studio: Option<Studio>) {
        let ui = &mut self.desk.ui;
        if matches!(&studio, Some(Studio::On(id)) if ui.banner_ready.as_ref() == Some(id)) {
            ui.banner_ready = None;
        }
        ui.studio = studio;
        self.changed(Change::Mods);
    }

    pub fn put_off_banner(&mut self) {
        self.desk.ui.banner_ready = None;
        self.changed(Change::Mods);
    }

    pub fn change_banner(&mut self, id: &str, text: &str, at: f64) -> bool {
        let sent = self.send(&ClientMessage::ChangeMod { id: id.to_owned(), text: text.to_owned() });
        if sent {
            self.desk.ui.banner_change = Some(BannerChange { id: id.to_owned(), text: text.to_owned(), at });
            self.changed(Change::Mods);
        }
        sent
    }

    /// Installs a mod of the catalogue; `here`: the dashboard shown takes it once it is there.
    pub fn install_mod(&mut self, entry: &str, here: bool) {
        if !self.send(&ClientMessage::InstallMod { entry: entry.to_owned(), another: false }) {
            return;
        }
        self.desk.ui.mods_installing.push(entry.to_owned());
        if here {
            self.desk.install_here = Some(entry.to_owned());
        }
        self.changed(Change::Mods);
    }

    /// One more copy of an installed mod, for another account; once it is there it opens beside `id`.
    pub fn install_beside(&mut self, id: &str) {
        let mods = self.store.mods();
        let Some(entry) = mods.iter().find(|found| found.id == id).and_then(|found| found.catalog.as_ref()).map(|origin| origin.id.clone()) else { return };
        let known = mods.iter().map(|found| found.id.clone()).collect();
        if self.send(&ClientMessage::InstallMod { entry: entry.clone(), another: true }) {
            self.desk.beside_of = Some(Beside { id: id.to_owned(), entry, known });
        }
    }

    /// The mod made for a place has been put there.
    pub fn placed_here(&mut self) {
        self.desk.ui.made_here = None;
    }

    pub fn delete_mod(&mut self, id: &str) {
        self.close_mod(id);
        self.send(&ClientMessage::DeleteMod { id: id.to_owned() });
    }

    /// Opens a mod the way the user chose for it, and keeps the choice.
    pub fn open_mod_as(&mut self, id: &str, how: ModOpening, window_width: f64) {
        self.keep(&mods::opening_key(id), json!(how.as_str()));
        let kept = self.desk.kept(&mods::placement_key(id)).and_then(|kept| ModPlacement::deserialize(kept).ok()).unwrap_or_default();
        let width = self.store.mods().iter().find(|found| found.id == id).map_or(0, |found| found.width);
        let out = self.is_out(&format!("mod:{id}"));
        for step in mods::open_as(id, how, out, kept, width as f64, window_width) {
            self.mod_step(id, step);
        }
    }

    /// The mod's button: closed when it is shown, else opened as usual.
    pub fn toggle_mod(&mut self, id: &str, window_width: f64) {
        match mods::toggle_mod(&self.desk.ui.open_mods, self.desk.ui.mod_page.as_deref(), id) {
            Some(step) => self.mod_step(id, step),
            None => self.open_mod_as_usual(id, window_width),
        }
    }

    /// Opens a mod the way the user chose for it before.
    pub fn open_mod_as_usual(&mut self, id: &str, window_width: f64) {
        let kept = self.desk.kept(&mods::opening_key(id)).and_then(Value::as_str);
        self.open_mod_as(id, mods::mod_opening(kept), window_width);
    }

    /// One step of what opening or closing the mod `id` does.
    fn mod_step(&mut self, id: &str, step: ModStep) {
        match step {
            ModStep::Page(page) => self.open_mod_page(page.as_deref()),
            ModStep::Close(id) => self.close_mod(&id),
            ModStep::Open(id) => self.open_mod(&id),
            ModStep::Place(placement) => self.keep(&mods::placement_key(id), json!(placement)),
            ModStep::Undock(id) => self.undock_mod(&id),
        }
    }

    /// Shows the session that works in a mod's folder, or starts one there.
    pub fn edit_mod(&mut self, id: &str) {
        let Some(folder) = self.store.mods().iter().find(|found| found.id == id).map(|found| found.folder.clone()) else { return };
        self.set_view(View::Focus);
        let working = self.store.sessions().iter().find(|session| session.machine.is_none() && session.cwd == folder).map(|session| session.id.clone());
        if let Some(session) = working {
            self.show(&session);
            return;
        }
        let preferences = self.store.preferences();
        let extras = SessionExtras {
            model: preferences
                .filter(|preferences| preferences.default_provider.as_deref().is_none_or(|agent| agent == "claude"))
                .and_then(|preferences| preferences.model.clone())
                .filter(|model| !model.is_empty()),
            permission_mode: preferences.and_then(|preferences| preferences.permission_mode.clone()),
            ..SessionExtras::default()
        };
        self.create(SessionOptions { cwd: folder, extras }, None);
    }

    /// The launcher shows when no session is open: a draft closes the open one and goes to the launcher's field. In
    /// focus mode the open ones stay, and the launcher opens beside them.
    pub fn open_new_session(&mut self, draft: Option<NewSessionDraft>) {
        if draft.is_some() && self.desk.ui.view == View::Swarm && self.desk.ui.mod_page.is_none() {
            self.open_swarm_panel(Some(SwarmPanel::New));
            self.desk.ui.new_session_section = draft.as_ref().and_then(|draft| draft.section.clone());
            self.desk.ui.new_session = draft;
            self.changed(Change::Dialogs);
            return;
        }
        let ui = &self.desk.ui;
        if draft.is_some() && (ui.recap_open || ui.mod_page.is_some() || ui.addons.is_some() || ui.view != View::Focus) {
            self.set_view(View::Focus);
        }
        if draft.is_some() {
            if self.desk.ui.view == View::Focus && (!self.desk.open.is_empty() || !self.desk.ui.columns.is_empty()) {
                self.desk.ui.launcher_open = true;
                self.desk.ui.zoomed = None;
            } else {
                self.select(None);
            }
            self.desk.ui.new_session_section = draft.as_ref().and_then(|draft| draft.section.clone());
        }
        self.desk.ui.new_session = draft;
        self.changed(Change::Dialogs);
    }

    pub fn close_launcher(&mut self) {
        self.desk.ui.launcher_open = false;
        self.changed(Change::Dialogs);
    }

    /// The name of a section of the list being written (none: done).
    pub fn name_section(&mut self, section: Option<&str>) {
        self.desk.ui.naming_section = section.map(str::to_owned);
        self.changed(Change::Dialogs);
    }

    /// The branches panel of a folder's repository (none closes it).
    pub fn open_branches(&mut self, folder: Option<&str>, machine: Option<&str>) {
        self.desk.ui.branches_for = folder.map(|folder| (folder.to_owned(), machine.map(str::to_owned)));
        self.changed(Change::Dialogs);
        if let Some(folder) = folder {
            self.send(&ClientMessage::Branches { cwd: folder.to_owned(), machine: machine.map(str::to_owned) });
        }
    }

    /// Puts a branch card off, until the branch is no longer as `signature` says.
    pub fn snooze_branch(&mut self, session: &str, signature: &str) {
        self.desk.ui.branch_snoozes.insert(session.to_owned(), signature.to_owned());
        self.changed(Change::Dialogs);
    }
}
