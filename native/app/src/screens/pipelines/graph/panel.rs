//! The panel beside the canvas: a step (what it does, how it runs), the lead, a script, a wait, or the agent to add
//! (`Inspector`, `RunTab`, `StartsWhen`, `OnKo`, `ScriptStep` and `WaitInspector` of `TeamFlow.tsx`).

use rune::{Cursor, Cx, El, Key, KeyEvent, Mods, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::platform::shortcut;
use snowkite_core::protocol::{
    AccountInfo, ApiProvider, Effort, Finish, KoPolicy, LateAction, PermissionMode, PullRequestEvent, TeamInput, TeamLead, TeamMember, TeamRecruit, TeamWait, WorkerCli,
};
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::rules::scripts::{MAX_SCRIPT_KEYS, parse_script};
use snowkite_core::rules::teams::{DEFAULT_RECRUITS, MAX_MEMBERS, MAX_RECRUITS, is_downstream, places_taken};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::list::labels::{mode_label, models};
use snowkite_core::state::teams::agents::{agent_name, agent_of, crew_agent, run_options, usual_agent};
use snowkite_core::state::teams::edit;
use snowkite_core::state::teams::graph::LEAD;
use snowkite_core::words::t;

use super::board::{Board, PAUSE};
use super::cards::{shown_job, wait_icon, wait_kind, wait_name, wait_tone};
use super::draft::{unlink, with_member};
use super::fields::Text;
use super::{Go, add, change, draft, duplicate, on, open, refusal_words, remove, remove_wait};
use crate::icons::marks::{MarkSize, agent_logo};
use crate::kit::frames::{page_head, page_title};
use crate::kit::{self, Button, Field, Opt, Tone, icon_button, sheet, switch};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::shared::marks::{agent_choices, agent_models, offers_agents, team_face};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// On each side of what the panel holds, and between two of them.
const SIDE: f32 = 16.0;

const WAITS: [&str; 4] = ["you", "pullRequest", "delay", "lead"];
const EVENTS: [&str; 4] = ["opened", "checksPassed", "approved", "merged"];
const POLICIES: [&str; 3] = ["halt", "lead", "continue"];
/// The models a step that may add agents chooses from, until the user says otherwise.
const RECRUIT_MODELS: [&str; 2] = ["opus", "sonnet"];
const MODES: [PermissionMode; 4] = [PermissionMode::Auto, PermissionMode::AcceptEdits, PermissionMode::Manual, PermissionMode::Plan];

pub fn key(id: &str) -> String {
    format!("panel-{id}")
}

/// The key of a text of the panel: what starts so is being typed in.
pub fn field_key(id: &str, name: &str) -> String {
    format!("text-{id}-{name}")
}

/// What the panel is drawn from.
pub struct Panel<'a> {
    pub app: &'a Snowkite,
    pub board: &'a Board,
    pub team: &'a TeamInput,
    pub agent: Option<Go>,
}

/// Asks what a KO of the step just opened does: its panel comes to that choice, which takes the keyboard.
pub fn ask_ko(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(chosen) = on(app, id, |board, _| {
        board.ui.running = false;
        let step = board.ui.open.clone().unwrap_or_default();
        let team = &board.draft.as_ref()?.input;
        let back = team.members.iter().any(|each| each.after_ko.iter().flatten().any(|from| *from == step));
        let own = team.members.iter().find(|member| member.id == step)?;
        Some(if back { "back".to_owned() } else { own.on_ko.clone().unwrap_or(KoPolicy::Halt).as_str().to_owned() })
    })
    .flatten() else {
        return;
    };
    let choice = format!("{}-ko-{chosen}", key(id));
    tx.scroll_into_view(choice.clone());
    tx.focus_when_shown(choice, true);
}

/// Changes one step, in one step back.
fn edited(app: &mut Snowkite, id: &str, step: &str, act: impl FnOnce(&mut TeamMember), tx: &mut Tx) {
    let Some(team) = draft(app, id).map(|team| with_member(team, step, act)) else { return };
    change(app, id, team, None, tx);
}

/// Changes what a step may add, in one step back.
fn recruited(app: &mut Snowkite, id: &str, step: &str, act: impl FnOnce(Option<TeamRecruit>) -> Option<TeamRecruit>, tx: &mut Tx) {
    let Some(team) = draft(app, id) else { return };
    let before = team.members.iter().find(|member| member.id == step).and_then(|member| member.recruit.clone());
    let next = edit::with_recruit(team, step, act(before));
    change(app, id, next, None, tx);
}

/// A model belongs to its agent: one chosen while the default agent works names that agent too.
fn named_with_model(team: &mut TeamInput, step: &str, agent: Option<WorkerCli>) {
    let (model, provider) = match team.members.iter_mut().find(|member| member.id == step) {
        Some(member) => (&member.model, &mut member.provider),
        None => (&team.lead.model, &mut team.lead.provider),
    };
    if !model.is_empty() && provider.is_none() {
        *provider = agent;
    }
}

fn toggled(models: &[String], model: &str) -> Vec<String> {
    let left: Vec<String> = models.iter().filter(|each| *each != model).cloned().collect();
    if left.len() < models.len() { left } else { [left, vec![model.to_owned()]].concat() }
}

fn typed(app: &mut Snowkite, id: &str, step: &str, what: Text, tx: &mut Tx) {
    let next = on(app, id, |board, app| {
        let team = &board.draft.as_ref()?.input;
        let typing = board.ui.texts.get_mut(&what)?;
        let mut next = what.write(team, step, &typing.edit.text);
        if what == Text::Model {
            named_with_model(&mut next, step, crew_agent(&app.state.store, app.state.teams.agents(), team, step));
        }
        typing.typed(what.loose(), &what.read(&next, step));
        (next != *team).then_some(next)
    });
    if let Some(next) = next.flatten() {
        change(app, id, next, Some(&format!("{step}/{}", what.key())), tx);
    }
}

fn edit_of<'a>(app: &'a mut Snowkite, id: &str, step: &str, what: Text) -> &'a mut TextEdit {
    let Board { draft, ui, .. } = app.graph.board(id);
    let typing = ui.texts.entry(what).or_default();
    if let Some(draft) = draft.as_ref().filter(|_| what != Text::Search) {
        typing.follow(&what.read(&draft.input, step));
    }
    &mut typing.edit
}

impl Panel<'_> {
    pub fn id(&self) -> String {
        self.board.id().to_owned()
    }

    pub fn theme(&self) -> &Theme {
        &self.app.look.theme
    }

    fn face(&self, key: &str, name: &str, agent: Option<&str>, size: MarkSize) -> El {
        team_face(&format!("{}-face-{key}", key_of(self)), name, &self.team.members, self.app.state.teams.agents(), agent, size, None, self.theme())
    }

    /// A field of the draft, dressed as asked.
    pub fn text(&self, step: &str, what: Text, label: &str, dress: impl FnOnce(Field) -> Field) -> El {
        let mut typing = self.board.ui.texts.get(&what).cloned().unwrap_or_default();
        if what != Text::Search {
            typing.follow(&what.read(self.team, step));
        }
        let own = || (self.id(), step.to_owned());
        let ((id, at), (told, from), (left, _)) = (own(), own(), own());
        let mut field = Field::new(field_key(&self.id(), what.key()), label, &typing.edit)
            .on_edit(move |app: &mut Snowkite| edit_of(app, &id, &at, what))
            .on_change(move |app: &mut Snowkite, tx| typed(app, &told, &from, what, tx))
            .on_blur(move |app: &mut Snowkite, _| {
                if let Some(typing) = app.graph.board(&left).ui.texts.get_mut(&what).filter(|_| what.number()) {
                    typing.left();
                }
            });
        if what.number() {
            let (id, step) = own();
            field = field.on_key(move |app: &mut Snowkite, event: &KeyEvent, tx| counted(app, &id, &step, what, event, tx));
        }
        dress(field).build(self.theme())
    }

    /// The title of a field, and the field.
    pub fn labelled(&self, label: &str, field: El) -> El {
        // keyed: what comes or goes above it must not take the keyboard from it
        col().key(format!("of-{label}")).w_full().gap(4.0).child(title(label, self.theme())).child(field)
    }

    fn field(&self, step: &str, what: Text, label: &str, dress: impl FnOnce(Field) -> Field) -> El {
        self.labelled(label, self.text(step, what, label, dress))
    }

    #[allow(clippy::too_many_arguments)]
    fn select(
        &self,
        name: &str,
        label: &str,
        options: Vec<Opt>,
        chosen: Option<&str>,
        off: bool,
        layer: &mut Vec<El>,
        choose: impl Fn(&mut Snowkite, &str, &mut Tx) + 'static,
    ) -> El {
        let (id, list) = (self.id(), name.to_owned());
        kit::select(&format!("{}-{name}", key_of(self)), label, options, chosen, self.board.ui.select.as_deref() == Some(name))
            .disabled(off)
            .on_open(move |app: &mut Snowkite, open, _| app.graph.board(&id).ui.select = open.then(|| list.clone()))
            .on_choose(choose)
            .build(self.theme(), layer)
    }

    /// Choices side by side, `across` in a row, each a button that stays on.
    fn choices(
        &self,
        name: &str,
        label: &str,
        items: Vec<(String, String, Option<String>)>,
        chosen: Option<&str>,
        across: usize,
        choose: impl Fn(&mut Snowkite, &str, &mut Tx) + Clone + 'static,
    ) -> El {
        self.toggles(name, label, items, |id| (chosen == Some(id), false), across, choose)
    }

    /// The same, any of them on together. `state`: whether one is on, and whether it cannot be picked.
    fn toggles(
        &self,
        name: &str,
        label: &str,
        items: Vec<(String, String, Option<String>)>,
        state: impl Fn(&str) -> (bool, bool),
        across: usize,
        choose: impl Fn(&mut Snowkite, &str, &mut Tx) + Clone + 'static,
    ) -> El {
        let c = &self.theme().colors;
        let key = format!("{}-{name}", key_of(self));
        let mut ground = col().key(key.clone()).role("group").label(label.to_owned()).w_full().padding(2.0).gap(1.0).radius(sizes::RADIUS_MD).fill(c.shade_2);
        // the page writes the efforts in the font of code, so that the six fit
        let font = if name == "effort" { TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR).mono() } else { sizes::LABEL };
        let mut items = items.into_iter().peekable();
        while items.peek().is_some() {
            let mut line = row().w_full().gap(1.0);
            for at in 0..across {
                let Some((id, words, help)) = items.next() else {
                    if at > 0 {
                        line = line.child(el().grow(1.0).flex_basis(0.0));
                    }
                    continue;
                };
                let (on, off) = state(id.as_str());
                let choose = choose.clone();
                let mut button = row().key(format!("{key}-{id}")).role("button").label(words.clone()).a11y_selected(on);
                button = if off { button.opacity(0.4).disabled(true) } else { button.focusable(true).press_on_return().cursor(Cursor::Pointer).hover_group() };
                button = button.grow(1.0).flex_basis(0.0).min_w(0.0).h(sizes::HEIGHT_SMALL).items_center().justify_center().radius(sizes::RADIUS_SM);
                if on {
                    button = button.fill(c.tint_2);
                }
                button = button.child(text(words.clone()).key("words").font(font).color(if on { c.text } else { c.text_muted }).group_color(c.text).truncate().a11y_hidden());
                button = match help {
                    Some(help) => button.help(help),
                    None => button.help_when_descendant_truncated("words", words, None),
                };
                if !off {
                    button = button.focus_ring(2.0, -2.0, c.focus).on_press(move |app: &mut Snowkite, tx: &mut Tx| choose(app, &id, tx));
                }
                line = line.child(button);
            }
            ground = ground.child(line);
        }
        ground
    }

    /// The head: the way back, what it is about, and what can be done with it.
    pub fn head(&self, mark: El, name: &str, about: Option<&str>, actions: Vec<El>) -> El {
        let c = &self.theme().colors;
        let id = self.id();
        let back = icon_button(format!("{}-back", key_of(self)), t().teams.flow.back, icons::back())
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                let adding = app.graph.boards.get(&id).is_some_and(|board| board.ui.adding.is_some());
                if adding { super::start_adding(app, &id, None, tx) } else { open(app, &id, None) }
            })
            .build(self.theme());
        let about = about.map(|about| text(about.to_owned()).font(sizes::SMALL).color(c.text_muted).truncate().shrink());
        let words = row().grow(1.0).min_w(0.0).gap(8.0).items_baseline().child(page_title(name, self.theme()).shrink_by(0.0).max_w_full()).children(about);
        page_head("head", self.theme()).pl(8.0).gap(8.0).child(back).child(mark).child(words).child(row().gap(2.0).children(actions))
    }

    fn note(&self, words: &str) -> El {
        text(words.to_owned()).font(sizes::SMALL).color(self.theme().colors.text_muted).wrap()
    }

    /// From side to side of the panel, whatever is left on each side of what it holds.
    fn edge(&self) -> El {
        row().w_full().child(el().grow(1.0).mx(-SIDE).h(1.0).fill(self.theme().colors.tint_2))
    }

    /// What goes together, under a line and a title.
    fn group(&self, title: &str, body: Vec<El>) -> El {
        let c = &self.theme().colors;
        let shown = text(title.to_owned()).font(sizes::STRONG).color(c.text).a11y_hidden();
        col().key(format!("group-{title}")).role("group").label(title.to_owned()).w_full().gap(8.0).child(self.edge()).child(el().pt(12.0).child(shown)).children(body)
    }

    /// A line of words that opens something.
    fn link(&self, name: &str, words: String, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
        let c = &self.theme().colors;
        let line = row().key(format!("{}-{name}", key_of(self))).role("button").label(words.clone()).w_fit().shrink().focusable(true).press_on_return().cursor(Cursor::Pointer);
        kit::ring(line, self.theme()).child(text(words).font(sizes::SMALL).color(c.accent).truncate().a11y_hidden()).on_press(press)
    }

    /// The steps a link comes from, each with its cross.
    fn sources(&self, name: &str, step: &str, from: &[String], ko: bool) -> El {
        let c = &self.theme().colors;
        let mut list = row().role("list").w_full().flex_wrap().gap(6.0);
        for other in from {
            let waited = self.team.members.iter().find(|each| each.id == *other);
            let shown = waited.map_or(other.as_str(), |each| each.name.as_str());
            let (id, link) = (self.id(), format!("{}{other}>{step}", if ko { "ko:" } else { "" }));
            let cross = icon_button(format!("{}-{name}-{other}", key_of(self)), t().teams.flow.unlink, icons::close()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                let Some(team) = draft(app, &id).map(|team| unlink(team, [link.as_str()])) else { return };
                change(app, &id, team, None, tx);
            });
            let line = row()
                .role("listitem")
                .label(shown.to_owned())
                .max_w_full()
                .shrink()
                .pl(4.0)
                .pr(2.0)
                .py(2.0)
                .gap(6.0)
                .items_center()
                .radius(sizes::RADIUS_MD)
                .fill(c.nav)
                .border(1.0, c.panel_line);
            list = list.child(
                line.child(self.face(&format!("{name}-{other}"), shown, waited.and_then(|each| each.agent.as_deref()), MarkSize::Sm))
                    .child(text(shown.to_owned()).font(sizes::SMALL).color(if ko { c.error } else { c.text }).truncate().shrink().a11y_hidden())
                    .child(cross.build(self.theme())),
            );
        }
        list
    }

    /// What a step waits for before it starts, an agent's or a script's.
    fn starts_when(&self, member: &TeamMember, layer: &mut Vec<El>) -> El {
        let words = &t().teams.flow;
        let step = member.id.clone();
        let mut body = Vec::new();
        body.push(if member.after.is_empty() { self.note(words.at_launch) } else { self.sources("after", &step, &member.after, false) });
        if member.after.len() > 1 {
            let (id, step) = (self.id(), step.clone());
            let any = member.after_any == Some(true);
            let items = [("all", words.all), ("any", words.any)].map(|(id, words)| (id.to_owned(), words.to_owned(), None)).to_vec();
            body.push(self.choices("any", words.starts_when, items, Some(if any { "any" } else { "all" }), 2, move |app, chosen, tx| {
                let any = chosen == "any";
                edited(app, &id, &step, |member| member.after_any = Some(any), tx);
            }));
        }
        if let Some(from) = member.after_ko.as_ref().filter(|from| !from.is_empty()) {
            body.push(self.note(words.ko_in));
            body.push(self.sources("after-ko", &step, from, true));
        }
        let kinds = &words.wait_kinds;
        let mut options = vec![Opt::new("", words.wait_none)];
        options.extend(WAITS.map(|kind| Opt::new(kind, kinds.get(kind).unwrap_or(kind))));
        let (id, at) = (self.id(), step.clone());
        let select = self.select("wait", words.wait_field, options, Some(member.wait.as_ref().map_or("", wait_kind)), false, layer, move |app, kind, tx| {
            let Some(team) = draft(app, &id).map(|team| edit::with_wait(team, &at, (!kind.is_empty()).then(|| edit::new_wait(team, &at, kind)))) else { return };
            change(app, &id, team, None, tx);
        });
        let mut wait = self.labelled(words.wait_field, select);
        if let Some(own) = &member.wait {
            let id = self.id();
            wait = wait.child(self.link("wait-open", (words.waits_on)(&wait_name(own)), move |app, _| open(app, &id, Some(format!("{PAUSE}{step}")))));
        }
        body.push(wait);
        self.group(words.starts_when, body)
    }

    /// Where a KO of this step goes.
    fn on_ko(&self, member: &TeamMember, layer: &mut Vec<El>) -> El {
        let words = &t().teams.flow;
        let rank = |id: &str| self.board.ui.order.iter().position(|each| each == id).unwrap_or(self.board.ui.order.len());
        let mut targets: Vec<&TeamMember> = self.team.members.iter().filter(|each| each.after_ko.iter().flatten().any(|from| *from == member.id)).collect();
        targets.sort_by_key(|each| rank(&each.id));
        let back = self.board.ui.sending || !targets.is_empty();
        let policy = member.on_ko.clone().unwrap_or(KoPolicy::Halt);
        let mut items: Vec<(String, String, Option<String>)> = POLICIES.map(|each| (each.to_owned(), words.ko_choices.get(each).unwrap_or(each).to_owned(), None)).to_vec();
        items.push(("back".to_owned(), words.ko_back.to_owned(), None));
        let (id, step) = (self.id(), member.id.clone());
        let held: Vec<String> = targets.iter().map(|each| each.id.clone()).collect();
        let first = format!("{}-ko-to-0-trigger", key_of(self));
        let choose = move |app: &mut Snowkite, chosen: &str, tx: &mut Tx| {
            if chosen == "back" {
                app.graph.board(&id).ui.sending = true;
                // under what was in sight, maybe
                tx.focus_when_shown(first.clone(), false);
                tx.scroll_into_view(first.clone());
                return;
            }
            app.graph.board(&id).ui.sending = false;
            // the four choices are one: taking another drops the links, and one Undo brings them back
            let Some(team) = draft(app, &id).map(|team| held.iter().fold(team.clone(), |team, to| edit::unlink_ko(&team, &step, to))) else { return };
            let next = with_member(&team, &step, |member| member.on_ko = Some(KoPolicy::from(chosen)).filter(|policy| *policy != KoPolicy::Halt));
            change(app, &id, next, None, tx);
        };
        let mut body = vec![self.choices("ko", words.on_ko, items, Some(if back { "back" } else { policy.as_str() }), 2, choose)];
        if back {
            let rows: Vec<Option<&TeamMember>> = if targets.is_empty() { vec![None] } else { targets.iter().copied().map(Some).collect() };
            body.extend(rows.into_iter().enumerate().map(|(at, target)| self.ko_link(member, at, target, &targets, layer)));
        }
        body.push(self.note(if back { words.ko_back_note } else { words.ko_notes.get(policy.as_str()).unwrap_or_default() }));
        self.group(words.on_ko, body)
    }

    /// One step that gets this one's KO, or the place to pick it.
    fn ko_link(&self, member: &TeamMember, at: usize, target: Option<&TeamMember>, taken: &[&TeamMember], layer: &mut Vec<El>) -> El {
        let words = &t().teams.flow;
        // what may be picked is read without the link this row holds
        let free = target.map_or_else(|| self.team.clone(), |target| edit::unlink_ko(self.team, &member.id, &target.id));
        let offered = self
            .team
            .members
            .iter()
            .filter(|each| each.id != member.id && (Some(each.id.as_str()) == target.map(|target| target.id.as_str()) || !taken.iter().any(|one| one.id == each.id)));
        let mut options: Vec<Opt> = Vec::new();
        if target.is_none() {
            options.push(Opt::new("", words.ko_pick).disabled(true));
        }
        options.extend(offered.map(|each| match edit::link_refusal(&free, &member.id, &each.id, true) {
            Some(why) => Opt::new(&each.id, (words.ko_option)(&each.name, refusal_words(why))).disabled(true),
            None => Opt::new(&each.id, &each.name),
        }));
        let (id, step, old) = (self.id(), member.id.clone(), target.map(|target| target.id.clone()));
        let rows: Vec<String> = taken.iter().map(|each| each.id.clone()).collect();
        let give = move |app: &mut Snowkite, to: &str, tx: &mut Tx| {
            let Some(next) = draft(app, &id).and_then(|team| edit::move_ko(team, &step, old.as_deref(), to)) else { return };
            app.graph.board(&id).ui.order = match &old {
                Some(old) => rows.iter().map(|each| if each == old { to.to_owned() } else { each.clone() }).collect(),
                None => vec![to.to_owned()],
            };
            change(app, &id, next, None, tx);
        };
        let select = self.select(&format!("ko-to-{at}"), words.ko_target, options, Some(target.map_or("", |target| target.id.as_str())), false, layer, give);
        let mut line = row().key(format!("ko-row-{at}")).w_full().gap(6.0).items_center().child(col().grow(1.0).min_w(0.0).child(select));
        if let Some(target) = target {
            let (id, step, to) = (self.id(), member.id.clone(), target.id.clone());
            let cross =
                icon_button(format!("{}-ko-unlink-{at}", key_of(self)), (words.ko_unlink)(&target.name), icons::close()).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                    app.graph.board(&id).ui.sending = false;
                    let Some(team) = draft(app, &id).map(|team| edit::unlink_ko(team, &step, &to)) else { return };
                    change(app, &id, team, None, tx);
                    ask_ko(app, &id, tx);
                });
            line = line.child(cross.build(self.theme()));
        }
        line
    }

    /// A script step has no session: its command, its folder and its place in the flow.
    fn script(&self, member: &TeamMember, layer: &mut Vec<El>) -> Vec<El> {
        let Some(script) = &member.script else { return Vec::new() };
        let words = &t().common.script;
        let step = member.id.as_str();
        let error = |words: String| text(words).font(sizes::SMALL).color(self.theme().colors.error).wrap().role("alert");
        let mut body = vec![
            self.field(step, Text::Name, t().teams.agent_name, |field| field),
            self.field(step, Text::ScriptCommand, words.command, |field| field.placeholder("npm test").rows(3, 12).code()),
            self.note(words.note),
            col().w(140.0).child(self.field(step, Text::ScriptMinutes, words.minutes, |field| field)),
            self.field(step, Text::ScriptKeys, words.keys, |field| field.placeholder("GITHUB_TOKEN").rows(2, 12).code()),
        ];
        if let Some(bad) = script.keys.iter().find(|name| !is_key(name)) {
            body.push(error((words.bad_key)(bad)));
        }
        let once: std::collections::BTreeSet<&String> = script.keys.iter().collect();
        if once.len() > MAX_SCRIPT_KEYS {
            body.push(error((words.too_many_keys)(MAX_SCRIPT_KEYS as f64)));
        }
        body.push(self.field(step, Text::Folder, t().teams.flow.folder, |field| field.placeholder(self.team.cwd.clone())));
        body.push(self.starts_when(member, layer));
        body.push(self.on_ko(member, layer));
        body
    }

    /// What an agent does.
    fn does(&self, member: &TeamMember, layer: &mut Vec<El>) -> Vec<El> {
        let words = &t().teams;
        let agents = self.app.state.teams.agents();
        let step = member.id.as_str();
        let chosen = agent_of(agents, member.agent.as_deref());
        let options = self.agent_options(member.agent.as_deref());
        let (id, at) = (self.id(), member.id.clone());
        let select = self.select("agent", words.flow.agent, options, Some(member.agent.as_deref().unwrap_or_default()), false, layer, move |app, picked, tx| {
            let Some(name) = agent_of(app.state.teams.agents(), Some(picked)).map(|agent| agent.agent.name.clone()) else {
                edited(app, &id, &at, |member| member.agent = None, tx);
                return;
            };
            let Some(mut others) = draft(app, &id).cloned() else { return };
            others.members.retain(|each| each.id != at);
            let name = edit::free_name(&others, &name);
            edited(app, &id, &at, |member| (member.agent, member.name, member.job) = (Some(picked.to_owned()), name, String::new()), tx);
        });
        let mut agent = self.labelled(words.flow.agent, select);
        if let (Some(chosen), Some(go)) = (chosen, self.agent.clone()) {
            let id = chosen.agent.id.clone();
            agent = agent.child(self.link("agent-open", (words.flow.edit_agent)(&chosen.agent.name), move |app, tx| go(app, &id, tx)));
        }
        let name = self.field(step, Text::Name, words.agent_name, |field| field);
        let who = if chosen.is_some() { name } else { pair(name, self.field(step, Text::Job, words.agent_job, |field| field.placeholder(words.agent_job_placeholder))) };
        let hint = chosen.and_then(|chosen| Some((words.flow.command_of)(&chosen.agent.name, chosen.agent.skills.first()?)));
        let mut body = vec![
            agent,
            who,
            self.field(step, Text::Prompt, words.agent_prompt, |field| field.placeholder(words.agent_prompt_placeholder).rows(5, 14)),
            self.field(step, Text::Command, words.agent_command, |field| field.placeholder(hint.unwrap_or_else(|| words.agent_command_placeholder.to_owned()))),
            self.starts_when(member, layer),
        ];
        body.push(self.finish(member, layer));
        body.push(self.on_ko(member, layer));
        body.push(self.recruiting(member, layer));
        body
    }

    /// Whether an agent may add others to a run, how many, on what models and what each of them is.
    fn recruiting(&self, member: &TeamMember, layer: &mut Vec<El>) -> El {
        let c = &self.theme().colors;
        let words = &t().teams.flow;
        let agents = self.app.state.teams.agents();
        let recruit = member.recruit.as_ref();
        let room = (MAX_MEMBERS as u64 + recruit.map_or(0, |recruit| recruit.max)).saturating_sub(places_taken(&self.team.members) as u64);
        let account = member.account.as_deref().and_then(|id| self.app.state.accounts.accounts().iter().find(|account| stored(account) == id));
        let mut models = model_names(account);
        let on_claude = self.works_on(Some(member)).is_none();
        let usual: Vec<String> = RECRUIT_MODELS.iter().filter(|model| on_claude && models.iter().any(|(each, _)| each == *model)).map(|model| (*model).to_owned()).collect();
        let first = TeamRecruit { max: DEFAULT_RECRUITS.min(room), models: usual, agent: agents.first().map(|agent| agent.agent.id.clone()) };
        let (id, step) = (self.id(), member.id.clone());
        let control = switch(format!("{}-recruit", key_of(self)), words.recruit, recruit.is_some())
            .disabled(recruit.is_none() && room == 0)
            .on_change(move |app: &mut Snowkite, on, tx| recruited(app, &id, &step, |_| on.then(|| first.clone()), tx));
        let title = text(words.recruit).font(sizes::STRONG).color(c.text).grow(1.0).a11y_hidden();
        let head = row().w_full().pt(12.0).gap(8.0).items_center().child(title).child(control.build(self.theme()));
        let whole = col().key("group-recruit").role("group").label(words.recruit).w_full().gap(8.0).child(self.edge()).child(head);
        let whole = whole.child(self.note(if recruit.is_none() && room == 0 { words.recruit_full } else { words.recruit_hint }));
        let Some(recruit) = recruit else { return whole };
        let (id, step) = (self.id(), member.id.clone());
        let counts = (1..=MAX_RECRUITS).map(|count| (count.to_string(), count.to_string(), (count > room).then(|| words.recruit_full.to_owned()))).collect();
        let on = |count: &str| (count == recruit.max.to_string(), count.parse::<u64>().is_ok_and(|count| count > room));
        let most = self.toggles("recruit-max", words.recruit_most, counts, on, MAX_RECRUITS as usize, move |app, count, tx| {
            let Ok(max) = count.parse() else { return };
            recruited(app, &id, &step, |recruit| recruit.map(|recruit| TeamRecruit { max, ..recruit }), tx);
        });
        let mut whole = whole.child(self.labelled(words.recruit_most, most));
        if on_claude {
            models.extend(recruit.models.iter().filter(|model| !models.iter().any(|(each, _)| each == *model)).map(|model| (model.clone(), model.clone())).collect::<Vec<_>>());
            let (id, step) = (self.id(), member.id.clone());
            let across = across(models.len());
            let items = models.into_iter().map(|(model, label)| (model, label.clone(), Some(label))).collect();
            let pick = self.toggles(
                "recruit-models",
                words.recruit_models,
                items,
                |model| (recruit.models.iter().any(|each| each == model), false),
                across,
                move |app, model, tx| {
                    recruited(app, &id, &step, |recruit| recruit.map(|recruit| TeamRecruit { models: toggled(&recruit.models, model), ..recruit }), tx);
                },
            );
            let note = if recruit.models.is_empty() { words.recruit_models_none } else { words.recruit_models_hint };
            whole = whole.child(self.labelled(words.recruit_models, pick).child(self.note(note)));
        }
        let (id, step) = (self.id(), member.id.clone());
        let chosen = recruit.agent.as_deref();
        let pick = self.select("recruit-agent", words.recruit_agent, self.agent_options(chosen), Some(chosen.unwrap_or_default()), false, layer, move |app, picked, tx| {
            let agent = Some(picked.to_owned()).filter(|picked| !picked.is_empty());
            recruited(app, &id, &step, |recruit| recruit.map(|recruit| TeamRecruit { agent, ..recruit }), tx);
        });
        whole.child(self.labelled(words.recruit_agent, pick)).child(self.note(words.recruit_note))
    }

    /// The agents of the library, after none of them; the one chosen, even deleted.
    fn agent_options(&self, chosen: Option<&str>) -> Vec<Opt> {
        let words = &t().teams.flow;
        let agents = self.app.state.teams.agents();
        let mut options = vec![Opt::new("", words.no_agent)];
        options.extend(agents.iter().map(|each| {
            let (name, role) = (&each.agent.name, &each.agent.role);
            Opt::new(&each.agent.id, if role.is_empty() || role == name { name.clone() } else { (words.agent_option)(name, role) })
        }));
        if let Some(gone) = chosen.filter(|chosen| agent_of(agents, Some(chosen)).is_none()) {
            options.push(Opt::new(gone, words.missing_agent));
        }
        options
    }

    /// When an agent's part is done, and how long it may take.
    fn finish(&self, member: &TeamMember, layer: &mut Vec<El>) -> El {
        let words = &t().teams.flow;
        let finish = member.finish.clone().unwrap_or(Finish::Turn);
        let verdict = finish == Finish::Verdict;
        let (id, step) = (self.id(), member.id.clone());
        let items = [("turn", words.finish_choices.turn), ("verdict", words.finish_choices.verdict)].map(|(id, words)| (id.to_owned(), words.to_owned(), None)).to_vec();
        let choice = self.choices("finish", words.finish, items, Some(finish.as_str()), 2, move |app, chosen, tx| {
            let finish = (chosen == "verdict").then_some(Finish::Verdict);
            edited(app, &id, &step, |member| member.finish = finish, tx);
        });
        let limit = self.field(&member.id, Text::Limit, words.limit, |field| field.placeholder(words.limit_none));
        let action = member.limit.as_ref().map_or("notify", |limit| limit.action.as_str());
        let options = vec![Opt::new("notify", words.limit_then.notify), Opt::new("halt", words.limit_then.halt)];
        let (id, step) = (self.id(), member.id.clone());
        let after = self.select("limit-then", words.limit_after, options, Some(action), member.limit.is_none(), layer, move |app, action, tx| {
            let action = LateAction::from(action);
            edited(
                app,
                &id,
                &step,
                |member| {
                    if let Some(limit) = &mut member.limit {
                        limit.action = action;
                    }
                },
                tx,
            );
        });
        let note = self.note(if verdict { words.finish_notes.verdict } else { words.finish_notes.turn });
        self.group(words.finish, vec![choice, note, pair(limit, self.labelled(words.limit_after, after))])
    }

    /// How an agent runs, or the lead (`member` none).
    fn runs(&self, member: Option<&TeamMember>, layer: &mut Vec<El>) -> Vec<El> {
        let store = &self.app.state.store;
        let words = &t().teams.pipes;
        let tune = &t().composer.tune;
        let on = self.works_on(member);
        let provider = on.as_deref();
        let (model, effort) = member.map_or((&self.team.lead.model, &self.team.lead.effort), |member| (&member.model, &member.effort));
        let mut body = Vec::new();
        if offers_agents(store, None, provider) {
            body.push(self.labelled(tune.provider, self.agent(member, provider, layer)));
        }
        let accounts = self.app.state.accounts.accounts();
        if let Some(member) = member.filter(|_| accounts.len() > 1 && provider_can(provider, Capability::Account)) {
            body.push(self.labelled(words.account_field, self.account(member, accounts)));
        }
        body.push(self.labelled(words.model, self.model(member, model, layer)));
        let (efforts, fast) = run_options(store, provider);
        if !efforts.is_empty() {
            let mut items = vec![(String::new(), tune.default_effort.to_owned(), None)];
            items.extend(efforts.iter().map(|effort| {
                let name = tune.efforts.get(effort.as_str()).unwrap_or(effort.as_str());
                (effort.as_str().to_owned(), name.split(' ').next().unwrap_or(name).to_owned(), None)
            }));
            let across = items.len();
            let (id, step) = (self.id(), member.map(|member| member.id.clone()));
            let choice = self.choices("effort", words.effort, items, Some(effort.as_str()), across, move |app, chosen, tx| {
                let effort = Effort::from(chosen);
                match &step {
                    Some(step) => edited(app, &id, step, |member| member.effort = effort, tx),
                    None => lead(app, &id, |lead| lead.effort = effort, tx),
                }
            });
            body.push(self.labelled(words.effort, choice));
        }
        let Some(member) = member else {
            if provider_can(provider, Capability::Restrict) {
                body.push(self.lead_off());
            }
            body.push(self.told(words.lead_note));
            return body;
        };
        body.push(self.permissions(member));
        let toggle = |name: &'static str, words: &str, icon: El, on: bool, set: fn(&mut TeamMember, Option<bool>)| {
            let (id, step) = (self.id(), member.id.clone());
            let c = &self.theme().colors;
            let control = switch(format!("{}-{name}", key_of(self)), words, on)
                .on_change(move |app: &mut Snowkite, on, tx| edited(app, &id, &step, |member| set(member, on.then_some(true)), tx));
            let line = row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(icon)
                .child(text(words.to_owned()).font(sizes::STRONG).color(c.text).grow(1.0).a11y_hidden())
                .child(control.build(self.theme()));
            col().w_full().gap(SIDE).child(self.edge()).child(line)
        };
        let c = &self.theme().colors;
        let lit = |icon: El, on: bool, color| icons::sized(icon, sizes::ICON_SM).color(if on { color } else { c.text_muted });
        if fast {
            let on = member.fast_mode == Some(true);
            body.push(toggle("fast", words.fast, lit(icons::fast(), on, c.working), on, |member, on| member.fast_mode = on));
        }
        if provider_can(provider, Capability::Ultracode) {
            let on = member.ultracode == Some(true);
            body.push(toggle("ultracode", words.ultracode, lit(icons::ultracode(), on, c.permission), on, |member, on| member.ultracode = on));
        }
        body.push(self.own_settings(member));
        body.push(self.told(words.launch_note));
        body
    }

    /// The agent a step, or the lead, works on; none for Claude.
    fn works_on(&self, member: Option<&TeamMember>) -> Option<WorkerCli> {
        crew_agent(&self.app.state.store, self.app.state.teams.agents(), self.team, member.map_or(LEAD, |member| &member.id))
    }

    /// Which agent works: the default one (nothing saved), Claude or another. `on`: the one it works on now.
    fn agent(&self, member: Option<&TeamMember>, on: Option<&str>, layer: &mut Vec<El>) -> El {
        let store = &self.app.state.store;
        let tune = &t().composer.tune;
        let (usual, on) = (usual_agent(store), on.unwrap_or("claude"));
        let usual = usual.as_deref().unwrap_or("claude");
        let named = member.map_or(&self.team.lead.provider, |member| &member.provider).as_deref();
        let chosen = named.or_else(|| (on != usual).then_some(on)).unwrap_or_default();
        let name = |cli: &str| agent_name(cli, store.preferences());
        let mut options = vec![Opt::new("", (tune.usual_agent)(&name(usual)))];
        if chosen == "claude" || store.home(None).claude.as_ref().is_none_or(|claude| claude.found) {
            options.push(Opt::new("claude", name("claude")));
        }
        options.extend(agent_choices(store, None, Some(chosen)).iter().map(|cli| Opt::new(cli.clone(), name(cli))));
        let (id, step) = (self.id(), member.map(|member| member.id.clone()));
        self.select("provider", tune.provider, options, Some(chosen), false, layer, move |app, chosen, tx| {
            let provider = Some(chosen.to_owned()).filter(|chosen| !chosen.is_empty());
            match &step {
                Some(step) => edited(app, &id, step, |member| on_provider(member, provider), tx),
                None => lead(app, &id, |lead| lead_on_provider(lead, provider), tx),
            }
        })
    }

    fn told(&self, words: &str) -> El {
        let c = &self.theme().colors;
        let icon = el().pt(1.0).child(icons::sized(icons::info(), 14.0).color(c.text_muted));
        row().w_full().padding(12.0).gap(8.0).items_start().radius(sizes::RADIUS_MD).fill(c.canvas).child(icon).child(col().grow(1.0).min_w(0.0).child(self.note(words)))
    }

    fn permissions(&self, member: &TeamMember) -> El {
        let words = &t().teams.pipes;
        let own = &self.team.permission_mode;
        let mode = member.permission_mode.as_ref().unwrap_or(own);
        let names = [words.modes.auto, words.modes.accept_edits, words.modes.manual, words.modes.plan];
        let items = MODES.iter().zip(names).map(|(mode, name)| (mode.as_str().to_owned(), name.to_owned(), Some(mode_label(mode.clone(), false).to_owned()))).collect();
        let (id, step, usual) = (self.id(), member.id.clone(), own.clone());
        let choice = self.choices("mode", words.permissions, items, Some(mode.as_str()), 4, move |app, chosen, tx| {
            let mode = Some(PermissionMode::from(chosen)).filter(|mode| *mode != usual);
            edited(app, &id, &step, |member| member.permission_mode = mode, tx);
        });
        let field = self.labelled(words.permissions, choice);
        if member.permission_mode.is_some() { field } else { field.child(self.note(&(words.mode_of_pipeline)(mode_label(own.clone(), true)))) }
    }

    fn model(&self, member: Option<&TeamMember>, value: &str, layer: &mut Vec<El>) -> El {
        let words = &t().teams.pipes;
        let at = member.map_or(LEAD, |member| &member.id);
        let agent = self.works_on(member);
        let (id, step, on) = (self.id(), at.to_owned(), agent.clone());
        let choose = move |app: &mut Snowkite, model: &str, tx: &mut Tx| {
            let Some(mut next) = draft(app, &id).map(|team| Text::Model.write(team, &step, model)) else { return };
            named_with_model(&mut next, &step, on.clone());
            change(app, &id, next, None, tx);
        };
        if let Some(provider) = &agent {
            let named = agent_models(&self.app.state.store, None, provider);
            let tune = &t().composer.tune;
            if named.is_empty() {
                return self.text(at, Text::Model, tune.model, |field| field.placeholder(tune.agent_default));
            }
            let mut options = vec![Opt::new("", tune.agent_default)];
            options.extend(named.iter().map(|model| Opt::new(&model.id, if model.name.is_empty() { &model.id } else { &model.name })));
            if !value.is_empty() && !named.iter().any(|model| model.id == value) {
                options.push(Opt::new(value, value));
            }
            return self.select("model", tune.model, options, Some(value), false, layer, choose);
        }
        let own = member.and_then(|member| member.account.as_deref()).map(|id| if id == "main" { "" } else { id });
        let account = own.and_then(|id| self.app.state.accounts.accounts().iter().find(|account| account.id == id));
        let empty = member.and_then(|member| agent_of(self.app.state.teams.agents(), member.agent.as_deref())).map(|agent| (t().teams.flow.model_of)(&agent.agent.name));
        let mut items = vec![(String::new(), words.model_default.to_owned(), Some(empty.unwrap_or_else(|| t().session.models.default.to_owned())))];
        items.extend(model_names(account).into_iter().map(|(model, label)| (model, label.clone(), Some(label))));
        if !value.is_empty() && !items.iter().any(|(model, ..)| model == value) {
            items.push((value.to_owned(), value.to_owned(), None));
        }
        let across = across(items.len());
        self.choices("model", words.model, items, Some(value), across, choose)
    }

    /// The account this agent runs on: its pipeline's unless one is picked.
    fn account(&self, member: &TeamMember, accounts: &[AccountInfo]) -> El {
        let c = &self.theme().colors;
        let words = &t().teams.flow;
        let picked = member.account.as_deref().unwrap_or_default();
        let shown = accounts.iter().find(|account| !picked.is_empty() && stored(account) == picked);
        let name = shown.map_or(words.runs_on_pipeline.to_owned(), account_name);
        let mark = match shown {
            Some(account) if account.api.is_none() => agent_logo("claude", 16.0),
            Some(_) => icons::sized(icons::globe(), 16.0).color(c.text_secondary),
            None => icons::sized(icons::its_me(), 16.0).color(c.text_muted),
        };
        let trigger = kit::chosen(&name, Some(mark), self.theme()).role("button").label(format!("{}: {name}", words.runs_on)).focusable(true).press_on_return();
        let (id, step) = (self.id(), member.id.clone());
        menu_under(format!("{}-account", key_of(self)), trigger, move |app: &Snowkite| {
            let words = &t().teams.flow;
            let picked = draft(app, &id).and_then(|team| team.members.iter().find(|member| member.id == step)?.account.clone()).unwrap_or_default();
            let row = |name: String, value: String| {
                let (id, step) = (id.clone(), step.clone());
                Item::new(name).radio(value == picked).on_select(move |app, tx| {
                    let account = Some(value.clone()).filter(|value| !value.is_empty());
                    edited(app, &id, &step, |member| member.account = account, tx);
                })
            };
            let mut menu = MenuItems::new(words.runs_on).group_label(words.runs_on).item(row(words.runs_on_pipeline.to_owned(), String::new()));
            for account in app.state.accounts.accounts() {
                let about = if account.expired {
                    t().common.accounts.expired.to_owned()
                } else if account.claude.logged_in {
                    account.claude.email.clone().unwrap_or_default()
                } else {
                    t().common.accounts.signed_out.to_owned()
                };
                let mut item = row(account_name(account), stored(account)).disabled(account.needs_sign_in());
                if !about.is_empty() {
                    item = item.description(about);
                }
                menu = menu.item(item);
            }
            menu.separator().item(Item::new(t().common.accounts.manage).on_select(|app, tx| app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Accounts), None))))
        })
    }

    /// Its Claude Code role, its folder, its rules and what it starts without.
    fn own_settings(&self, member: &TeamMember) -> El {
        let words = &t().teams.flow;
        let fields = &t().automata.triggers.fields;
        let step = member.id.as_str();
        let set = member.role.is_some() || member.cwd.is_some() || member.allowed_tools.as_ref().is_some_and(|rules| !rules.is_empty()) || member.restrict.is_some();
        let (mut all, unfolded) = self.fold(words.run_settings, set);
        if !unfolded {
            return all;
        }
        all = all.child(self.field(step, Text::Role, fields.role, |field| field.placeholder("reviewer")));
        let on = self.works_on(Some(member));
        let provider = on.as_deref();
        if !provider_can(provider, Capability::Roles) {
            all = all.child(self.note(fields.role_agent_note));
        }
        all = all.child(self.field(step, Text::Folder, words.folder, |field| field.placeholder(self.team.cwd.clone())));
        all = all.child(self.field(step, Text::Rules, fields.rules, |field| field.placeholder(fields.rules_placeholder).rows(2, 12).code()));
        if provider_can(provider, Capability::Restrict) {
            all = all.children(self.off_lists(step));
        }
        all
    }

    /// What the lead starts without: it has no role, folder nor rules of its own.
    fn lead_off(&self) -> El {
        let (all, unfolded) = self.fold(t().automata.triggers.groups.restrict, self.team.lead.restrict.is_some());
        if unfolded { all.children(self.off_lists(LEAD)) } else { all }
    }

    /// What a session of the pipeline starts without, one list a kind.
    fn off_lists(&self, step: &str) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let lists = [
            (Text::Plugins, fields.plugins_off, "*"),
            (Text::Servers, fields.servers_off, "github"),
            (Text::Skills, fields.skills_off, "deploy"),
            (Text::Tools, fields.tools_off, "Workflow"),
        ];
        lists.map(|(what, label, hint)| self.field(step, what, label, |field| field.placeholder(hint).rows(2, 12).code())).into()
    }

    /// The line that shows or hides the rest, unfolded from the start when something in it is set.
    fn fold(&self, words: &str, set: bool) -> (El, bool) {
        let c = &self.theme().colors;
        let unfolded = self.board.ui.more.unwrap_or(set);
        let id = self.id();
        let fold = row()
            .key(format!("{}-more", key_of(self)))
            .role("button")
            .label(words.to_owned())
            .expanded(unfolded)
            .w_full()
            .gap(8.0)
            .items_center()
            .focusable(true)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .hover_group()
            .child(icons::sized(if unfolded { icons::chevron_down() } else { icons::chevron_right() }, 14.0).color(c.text_secondary))
            .child(
                text(words.to_owned())
                    .font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(18.0))
                    .color(c.text_secondary)
                    .group_color(c.text)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0)
                    .a11y_hidden(),
            )
            .on_press(move |app: &mut Snowkite, _: &mut Tx| app.graph.board(&id).ui.more = Some(!unfolded));
        (col().w_full().gap(8.0).child(kit::ring(fold, self.theme())), unfolded)
    }

    fn step(&self, member: Option<&TeamMember>, layer: &mut Vec<El>) -> El {
        let words = &t().teams;
        let id = member.map_or(LEAD, |member| member.id.as_str());
        let name = member.map_or(if self.team.lead.name.is_empty() { words.lead_name } else { &self.team.lead.name }, |member| &member.name);
        let about = match member {
            None => Some(words.flow.lead.to_owned()),
            Some(member) if member.script.is_some() && !member.name.starts_with(words.flow.script) => Some(words.flow.script.to_owned()),
            Some(member) => shown_job(member, self.app.state.teams.agents()),
        };
        let mut actions = Vec::new();
        if member.is_some() {
            let (own, step, gone, going) = (self.id(), id.to_owned(), self.id(), id.to_owned());
            let help = format!("{} ({})", words.flow.duplicate, shortcut(cfg!(target_os = "macos"), "D"));
            let copy = icon_button(format!("{}-duplicate", key_of(self)), words.flow.duplicate, icons::duplicate()).help(help);
            actions.push(
                copy.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                    duplicate(app, &own, &step, tx);
                })
                .build(self.theme()),
            );
            let gone = icon_button(format!("{}-remove", key_of(self)), words.flow.remove, icons::remove())
                .tone(Tone::Danger)
                .on_press(move |app: &mut Snowkite, tx: &mut Tx| remove(app, &gone, &going, tx));
            actions.push(gone.build(self.theme()));
        }
        let head = self.head(self.face(id, name, member.and_then(|member| member.agent.as_deref()), MarkSize::Md), name, about.as_deref(), actions);
        if let Some(member) = member.filter(|member| member.script.is_some()) {
            return self.scrolled(head, None, self.script(member, layer));
        }
        let running = self.board.ui.running;
        let own = self.id();
        let items = [("step", words.pipes.tabs.step), ("run", words.pipes.tabs.run)].map(|(id, words)| (id.to_owned(), words.to_owned(), None)).to_vec();
        let tabs = self.choices("tabs", name, items, Some(if running { "run" } else { "step" }), 2, move |app, chosen, _| {
            let ui = &mut app.graph.board(&own).ui;
            (ui.running, ui.select) = (chosen == "run", None);
        });
        let body = if running {
            self.runs(member, layer)
        } else if let Some(member) = member {
            self.does(member, layer)
        } else {
            vec![
                self.field(LEAD, Text::Name, words.lead_name, |field| field),
                self.field(LEAD, Text::Prompt, words.lead_prompt, |field| field.placeholder(words.lead_prompt_placeholder).rows(5, 14)),
            ]
        };
        self.scrolled(head, Some(tabs), body)
    }

    /// The head, then what scrolls under it.
    pub fn scrolled(&self, head: El, tabs: Option<El>, body: Vec<El>) -> El {
        let open = self.board.ui.open.as_deref().unwrap_or("add");
        let scrolled = col()
            .key(format!("{}-body-{open}-{}", key_of(self), self.board.ui.running))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .padding(SIDE)
            .gap(SIDE)
            .scroll(ScrollSpec::default())
            .children(body);
        col().key(key_of(self)).w_full().h_full().min_h(0.0).child(head).children(tabs.map(|tabs| row().key("tabs").w_full().px(SIDE).pt(12.0).child(tabs))).child(scrolled)
    }

    fn wait(&self, member: &TeamMember, wait: &TeamWait, layer: &mut Vec<El>) -> El {
        let words = &t().teams.flow;
        let kind = wait_kind(wait);
        let step = member.id.as_str();
        let (id, own) = (self.id(), member.id.clone());
        let gone = icon_button(format!("{}-remove", key_of(self)), words.wait_remove, icons::remove()).tone(Tone::Danger);
        let gone = gone.on_press(move |app: &mut Snowkite, tx: &mut Tx| remove_wait(app, &id, &own, tx)).build(self.theme());
        let head = self.head(self.wait_mark(kind), words.wait_title, Some(&(words.pause_before)(&member.name)), vec![gone]);
        let (id, own, now) = (self.id(), member.id.clone(), kind);
        let items = WAITS.map(|kind| (kind.to_owned(), words.wait_short.get(kind).unwrap_or(kind).to_owned(), None)).to_vec();
        let mut body = vec![self.choices("kinds", words.wait_title, items, Some(kind), 4, move |app, chosen, tx| {
            let Some(team) = draft(app, &id).filter(|_| chosen != now).map(|team| edit::with_wait(team, &own, Some(edit::new_wait(team, &own, chosen)))) else { return };
            change(app, &id, team, None, tx);
        })];
        let set = |act: fn(&mut TeamWait, &str)| {
            let (id, own) = (self.id(), member.id.clone());
            move |app: &mut Snowkite, chosen: &str, tx: &mut Tx| {
                edited(
                    app,
                    &id,
                    &own,
                    |member| {
                        if let Some(wait) = &mut member.wait {
                            act(wait, chosen);
                        }
                    },
                    tx,
                );
            }
        };
        if let TeamWait::PullRequest { event, from, all, .. } = wait {
            let others = self.team.members.iter().filter(|each| each.script.is_none() && is_downstream(&self.team.members, &each.id, step));
            let options = others.map(|each| Opt::new(&each.id, &each.name)).collect();
            let whose = self.select(
                "pr-from",
                words.pr_from,
                options,
                Some(from),
                false,
                layer,
                set(|wait, chosen| {
                    if let TeamWait::PullRequest { from, .. } = wait {
                        chosen.clone_into(from);
                    }
                }),
            );
            let options = EVENTS.map(|event| Opt::new(event, words.pr_events.get(event).unwrap_or(event))).into();
            let what = self.select(
                "pr-event",
                words.pr_event,
                options,
                Some(event.as_str()),
                false,
                layer,
                set(|wait, chosen| {
                    if let TeamWait::PullRequest { event, .. } = wait {
                        *event = PullRequestEvent::from(chosen);
                    }
                }),
            );
            body.push(pair(self.labelled(words.pr_from, whose), self.labelled(words.pr_event, what)));
            let items = [("first", words.pr_first), ("all", words.pr_all)].map(|(id, words)| (id.to_owned(), words.to_owned(), None)).to_vec();
            let which = self.choices(
                "pr-which",
                words.pr_which,
                items,
                Some(if *all == Some(true) { "all" } else { "first" }),
                2,
                set(|wait, chosen| {
                    if let TeamWait::PullRequest { all, .. } = wait {
                        *all = (chosen == "all").then_some(true);
                    }
                }),
            );
            body.push(self.labelled(words.pr_which, which));
            body.push(self.field(step, Text::WaitRepo, words.pr_repo, |field| field.placeholder(words.pr_repo_placeholder)));
        }
        if matches!(wait, TeamWait::Delay { .. }) {
            body.push(self.field(step, Text::WaitMinutes, words.minutes, |field| field));
        }
        let mut unnamed = wait.clone();
        if let TeamWait::You { label } | TeamWait::Lead { label } | TeamWait::Delay { label, .. } | TeamWait::PullRequest { label, .. } = &mut unnamed {
            *label = None;
        }
        body.push(self.field(step, Text::WaitLabel, if kind == "you" { words.pause_name } else { words.wait_label }, |field| field.placeholder(wait_name(&unnamed))));
        let notes = &words.wait_notes;
        let note = match kind {
            "pullRequest" => notes.pull_request,
            "delay" => notes.delay,
            "lead" => notes.lead,
            _ => notes.you,
        };
        body.push(self.note(&note(&member.name)));
        let then = text((words.pause_then)(&member.name)).font(sizes::SMALL).color(self.theme().colors.text_muted).wrap().shrink();
        body.push(row().w_full().gap(6.0).items_center().child(self.face("then", &member.name, member.agent.as_deref(), MarkSize::Sm)).child(then));
        self.scrolled(head, None, body)
    }

    fn wait_mark(&self, kind: &str) -> El {
        let c = &self.theme().colors;
        let tone = wait_tone(kind, c);
        el().size(28.0, 28.0).center().radius(14.0).fill(tone.alpha(0.16)).border(1.5, tone).child(icons::sized(wait_icon(kind), 14.0).color(tone)).a11y_hidden()
    }
}

/// The panel of what is open: a step to add, a wait, a step or the lead. None when nothing is.
pub fn panel(app: &Snowkite, board: &Board, agent: Option<Go>, layer: &mut Vec<El>, _: &mut Cx<Snowkite>) -> Option<El> {
    let team = &board.draft.as_ref()?.input;
    let panel = Panel { app, board, team, agent };
    if let Some(adding) = &board.ui.adding {
        return Some(add::panel(&panel, adding).role("complementary").label(t().teams.pipes.add.title));
    }
    let open = board.ui.open.as_deref()?;
    let member = |id: &str| team.members.iter().find(|member| member.id == id);
    if let Some(id) = open.strip_prefix(PAUSE) {
        let member = member(id)?;
        return Some(panel.wait(member, member.wait.as_ref()?, layer).role("complementary").label(t().teams.flow.wait_title));
    }
    let member = member(open);
    if member.is_none() && open != LEAD {
        return None;
    }
    let name = member.map_or(t().teams.flow.lead, |member| &member.name).to_owned();
    Some(panel.step(member, layer).role("complementary").label(name))
}

fn key_of(panel: &Panel) -> String {
    key(panel.board.id())
}

pub fn title(words: &str, theme: &Theme) -> El {
    sheet::label(words, theme).a11y_hidden()
}

fn pair(one: El, other: El) -> El {
    let half = |field: El| col().grow(1.0).flex_basis(0.0).min_w(0.0).child(field);
    row().key("pair").w_full().gap(10.0).items_end().child(half(one)).child(half(other))
}

/// How many choices go side by side, by how many there are: the grid of the page.
fn across(count: usize) -> usize {
    match count {
        2..=5 => count,
        _ => 3,
    }
}

/// Whether a script may ask for a key of this name, as the server checks it.
fn is_key(name: &str) -> bool {
    parse_script(&serde_json::json!({ "command": "x", "keys": [name] })).is_some()
}

fn stored(account: &AccountInfo) -> String {
    if account.id.is_empty() { "main".to_owned() } else { account.id.clone() }
}

fn account_name(account: &AccountInfo) -> String {
    if account.name.is_empty() { t().common.accounts.main.to_owned() } else { account.name.clone() }
}

/// The models offered: those the account's key names, else Claude's.
fn model_names(account: Option<&AccountInfo>) -> Vec<(String, String)> {
    let api = account.and_then(|account| account.api.as_ref()).filter(|api| !matches!(api.provider, ApiProvider::Anthropic | ApiProvider::Bedrock));
    let Some(api) = api else { return models().into_iter().filter(|(model, _)| !model.is_empty()).map(|(model, label)| (model.to_owned(), label.to_owned())).collect() };
    let mut named: Vec<(String, String)> = Vec::new();
    for (alias, name) in [("opus", &api.models.opus), ("sonnet", &api.models.sonnet), ("haiku", &api.models.haiku)] {
        if !name.is_empty() && !named.iter().any(|(_, known)| known == name) {
            named.push((alias.to_owned(), name.clone()));
        }
    }
    named
}

/// The step runs on another agent: what only the one before took goes.
fn on_provider(member: &mut TeamMember, provider: Option<String>) {
    member.model = String::new();
    // the models of one are not those of another
    if let Some(recruit) = &mut member.recruit {
        recruit.models.clear();
    }
    if provider.as_deref() != Some("claude") {
        member.effort = Effort::default();
        (member.account, member.fast_mode, member.ultracode, member.restrict) = (None, None, None, None);
    }
    member.provider = provider;
}

fn lead_on_provider(lead: &mut TeamLead, provider: Option<String>) {
    lead.model = String::new();
    if provider.as_deref() != Some("claude") {
        (lead.effort, lead.account, lead.restrict) = (Effort::default(), None, None);
    }
    lead.provider = provider;
}

fn lead(app: &mut Snowkite, id: &str, act: impl FnOnce(&mut TeamLead), tx: &mut Tx) {
    let Some(mut team) = draft(app, id).cloned() else { return };
    act(&mut team.lead);
    change(app, id, team, None, tx);
}

/// The arrows of a number field.
fn counted(app: &mut Snowkite, id: &str, step: &str, what: Text, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default() || !matches!(event.key, Key::Up | Key::Down) {
        return false;
    }
    let edit = edit_of(app, id, step, what);
    let from: u64 = edit.text.trim().parse().unwrap_or_default();
    let to = if event.key == Key::Up { from + 1 } else { from.saturating_sub(1).max(1) };
    edit.replace_text(to.to_string());
    typed(app, id, step, what, tx);
    true
}

/// A row that adds something.
pub fn adds(panel: &Panel, key: &str, mark: El, name: &str, about: Option<&str>, after: Vec<El>, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    let c = &panel.theme().colors;
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(name.to_owned()).font(sizes::STRONG).color(c.text).truncate())
        .children(about.map(|about| text(about.to_owned()).font(sizes::SMALL).color(c.text_muted).truncate()))
        .a11y_hidden();
    let label = about.map_or_else(|| name.to_owned(), |about| format!("{name}, {about}"));
    let line = row().key(format!("{}-{key}", key_of(panel))).role("menuitem").label(label).w_full().px(8.0).py(6.0).gap(8.0).items_center().radius(sizes::RADIUS_MD);
    line.hover_fill(c.tint_1).focusable(true).press_on_return().cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus).child(mark).child(words).children(after).on_press(press)
}

pub fn wide_button(button: Button, theme: &Theme) -> El {
    button.build(theme).w_full()
}
