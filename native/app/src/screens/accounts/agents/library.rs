//! The page of an agent of the library: its name, its instructions, its model and its skills, saved by themselves.

use rune::{Cursor, Cx, El, TextEdit, TextStyle, Tx, col, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{Agent, ClientMessage, LibraryAgent, Team};
use snowkite_core::rules::js;
use snowkite_core::state::list::labels::models;
use snowkite_core::state::teams::agents::{agent_of, free_agent_name};
use snowkite_core::words::t;

use super::{hold, stack, tell};
use crate::icons::marks::MarkSize;
use crate::kit::autosave::{Autosave, Saving};
use crate::kit::{Button, Field, Opt, Tone, icon_button, over, select, sheet, shown};
use crate::screens::pipelines::page::show_agent;
use crate::screens::shared::marks::session_face;
use crate::screens::shared::place;
use crate::screens::shared::sure::{self, Ask};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// `MAX_AGENT_NAME`, shared/agents.ts.
const MAX_NAME: usize = 40;
/// `MAX_TEAM_PROMPT`, shared/teams.ts.
const MAX_PROMPT: usize = 8000;

/// An agent being changed.
pub(super) struct Role {
    draft: Agent,
    /// what the library had, last it was read
    read: Agent,
    autosave: Autosave<Agent>,
    name: TextEdit,
    prompt: TextEdit,
    skill: TextEdit,
    models: bool,
}

impl Role {
    fn of(stored: &Agent) -> Self {
        let mut role = Self {
            draft: stored.clone(),
            read: stored.clone(),
            autosave: Autosave::new(stored.clone()),
            name: TextEdit::default(),
            prompt: TextEdit::default(),
            skill: TextEdit::default(),
            models: false,
        };
        role.write();
        role
    }

    /// The fields say what the draft does.
    fn write(&mut self) {
        for (edit, words) in [(&mut self.name, &self.draft.name), (&mut self.prompt, &self.draft.prompt)] {
            if edit.text != *words {
                edit.replace_text(words.as_str());
            }
        }
    }
}

fn stored<'a>(app: &'a Snowkite, id: &str) -> Option<&'a LibraryAgent> {
    agent_of(app.state.teams.agents(), Some(id))
}

/// The key of an agent written up and not saved yet: only its button saves it.
pub const PROPOSED: &str = ":proposed";

/// Shows an agent to review, which nothing holds yet.
pub fn propose(app: &mut Snowkite, agent: &Agent) {
    let name = free_agent_name(app.state.teams.agents().iter().map(|each| each.agent.name.as_str()), &agent.name);
    app.agents.roles.insert(PROPOSED.to_owned(), Role::of(&Agent { id: js::random_id(16), name, ..agent.clone() }));
    show_agent(app, Some(PROPOSED.to_owned()));
}

/// Whether there is an agent to show for `id`.
pub fn is_there(app: &Snowkite, id: &str) -> bool {
    if id == PROPOSED { app.agents.roles.contains_key(id) } else { stored(app, id).is_some() }
}

fn give_up(app: &mut Snowkite, _: &mut Tx) {
    app.agents.roles.remove(PROPOSED);
    show_agent(app, None);
}

fn keep(app: &mut Snowkite, tx: &mut Tx) {
    let Some(draft) = app.agents.roles.get(PROPOSED).map(|role| role.draft.clone()) else { return };
    match save(app, &draft) {
        Saving::Sent => {
            app.agents.roles.remove(PROPOSED);
            app.pipelines.saved_agent(draft.id);
        }
        Saving::Refused(why) | Saving::Away(why) => app.warn(&why, tx),
    }
}

/// The agent as it is changed here, from the library's the first time.
fn role<'a>(app: &'a mut Snowkite, id: &str) -> &'a mut Role {
    if !app.agents.roles.contains_key(id) {
        let fresh = Role::of(&stored(app, id).map(|each| each.agent.clone()).unwrap_or_default());
        app.agents.roles.insert(id.to_owned(), fresh);
    }
    app.agents.roles.get_mut(id).expect("it was just put there")
}

fn edit(app: &mut Snowkite, id: &str, tx: &mut Tx, with: impl FnOnce(&mut Agent)) {
    let role = role(app, id);
    with(&mut role.draft);
    if id != PROPOSED {
        role.autosave.changed(&role.draft, tx);
    }
}

/// The library changed: what is not being changed here follows it, and what is no longer there goes.
pub(super) fn follow(app: &mut Snowkite) {
    let agents = app.state.teams.agents();
    app.agents.roles.retain(|id, role| {
        if id == PROPOSED {
            return true;
        }
        let Some(now) = agent_of(agents, Some(id)).map(|each| &each.agent) else { return false };
        if role.read != *now {
            role.read = now.clone();
            if *role.autosave.status() == crate::kit::autosave::Status::Saved && role.draft != *now {
                role.draft = now.clone();
                role.autosave.start(now.clone());
                role.write();
            }
        }
        true
    });
}

pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let mut changed = false;
    for id in app.agents.roles.keys().cloned().collect::<Vec<_>>() {
        let Some(mut role) = app.agents.roles.remove(&id) else { continue };
        changed |= role.autosave.poll(&role.draft, tx, |draft| save(app, draft));
        app.agents.roles.insert(id, role);
    }
    changed
}

fn save(app: &Snowkite, draft: &Agent) -> Saving {
    let name = js::trim(&draft.name);
    if name.is_empty() {
        return Saving::Refused(t().teams.agents.no_name.to_owned());
    }
    let agent = Agent { name: name.to_owned(), ..draft.clone() };
    if app.connected && tell(app, &ClientMessage::SaveAgent { agent }) { Saving::Sent } else { Saving::Away(t().teams.no_server.to_owned()) }
}

/// The one of the library again. What was typed and not saved goes with it.
fn reset(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if app.act(tx, |desk| desk.send(&ClientMessage::ResetAgent { id: id.to_owned() })) {
        let role = role(app, id);
        role.autosave.start(role.draft.clone());
    }
}

fn remove(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if app.act(tx, |desk| desk.send(&ClientMessage::RemoveAgent { id: id.to_owned() })) {
        app.agents.roles.remove(id);
        show_agent(app, None);
    }
}

fn duplicate(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let draft = role(app, id).draft.clone();
    let name = free_agent_name(app.state.teams.agents().iter().map(|each| each.agent.name.as_str()), &draft.name);
    let agent = Agent { id: js::random_id(16), name, ..draft };
    let made = agent.id.clone();
    if app.act(tx, |desk| desk.send(&ClientMessage::SaveAgent { agent })) {
        show_agent(app, Some(made));
    }
}

fn add_skill(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let role = role(app, id);
    let typed = js::trim(&role.skill.text);
    let skill = typed.strip_prefix('/').unwrap_or(typed).to_owned();
    role.skill.replace_text("");
    if !skill.is_empty() && !role.draft.skills.contains(&skill) {
        edit(app, id, tx, |agent| agent.skills.push(skill));
    }
}

/// Shows the pipeline. The page takes the one it is given as it opens.
fn mission(app: &mut Snowkite, team: &str, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_teams(false, None));
    app.act(tx, |desk| desk.open_teams(true, Some(team)));
}

/// The agents of a folder, as the pipelines pick from them.
pub fn library(app: &Snowkite, id: &str, _: &mut Cx<Snowkite>) -> El {
    let proposed;
    let stored = match (app.agents.roles.get(PROPOSED), stored(app, id)) {
        (Some(role), _) if id == PROPOSED => {
            proposed = LibraryAgent { agent: role.read.clone(), preset: false, modified: false };
            &proposed
        }
        (_, Some(stored)) => stored,
        _ => return col(),
    };
    let theme = &app.look.theme;
    let fresh;
    let role = match app.agents.roles.get(id) {
        Some(role) => role,
        None => {
            fresh = Role::of(&stored.agent);
            &fresh
        }
    };
    let missions: Vec<&Team> = app.state.teams.pipelines().teams.iter().filter(|team| team.input.members.iter().any(|member| member.agent.as_deref() == Some(id))).collect();
    let mut layer = vec![];
    let form = sheet::rows(form(id, role, theme, &mut layer), theme);
    let used = (!missions.is_empty()).then(|| sheet::group("role-missions", Some(t().teams.agents.missions), used(&missions, theme), theme));
    let body =
        place::panel_body("role", [col().w_full().pt(if id == PROPOSED { 12.0 } else { 16.0 }).children((id == PROPOSED).then(|| review(theme))).child(form).children(used)]);
    over(col().key("role").w_full().h_full().min_h(0.0).children(head(app, id, stored, role, theme)).child(body), layer)
}

fn review(theme: &Theme) -> El {
    text(t().teams.agents.review).font(sizes::BODY).color(theme.colors.text_muted).wrap().w_full().pb(14.0)
}

fn head(app: &Snowkite, id: &str, stored: &LibraryAgent, role: &Role, theme: &Theme) -> [El; 2] {
    let words = &t().teams.agents;
    let name = js::trim(&role.draft.name);
    let name = if name.is_empty() { words.new_name } else { name };
    let about = if role.draft.role == role.draft.name { "" } else { role.draft.role.as_str() };
    let face = session_face("role-face", &role.draft.name, &[&role.draft.role], MarkSize::Lg, false, None, theme);
    let press = |act: fn(&mut Snowkite, &str, &mut Tx)| {
        let id = id.to_owned();
        move |app: &mut Snowkite, tx: &mut Tx| act(app, &id, tx)
    };
    if id == PROPOSED {
        let buttons = [
            Button::new("role-give-up", t().teams.cancel).tone(Tone::Quiet).on_press(give_up).build(theme),
            Button::new("role-keep", words.save).tone(Tone::Primary).on_press(keep).build(theme),
        ];
        return [place::panel_head("role", give_up, buttons, theme), place::panel_title(Some(face), name, about, theme).key("role-title")];
    }
    let mut buttons = vec![
        shown::save_note("role-saved", role.autosave.status(), role.autosave.just_saved(), theme),
        Button::new("role-duplicate", words.duplicate).icon(icons::duplicate()).on_press(press(duplicate)).build(theme),
    ];
    if stored.preset && stored.modified {
        buttons.push(Button::new("role-reset", words.reset).icon(icons::reset()).tone(Tone::Quiet).help(words.reset_hint).on_press(press(reset)).build(theme));
    }
    if !stored.preset {
        let used: Vec<&str> = app
            .state
            .teams
            .pipelines()
            .teams
            .iter()
            .filter(|team| team.input.members.iter().any(|each| each.agent.as_deref() == Some(id)))
            .map(|team| team.input.name.as_str())
            .collect();
        let said = if used.is_empty() { t().common.sure.role.to_owned() } else { (words.used_in)(&used.join(", ")) };
        let ask = Ask::new((t().common.sure.delete)(name), t().common.sure.delete_yes).said(said);
        let id = id.to_owned();
        buttons.push(sure::bin("role-remove", words.remove, ask, move |app, tx| remove(app, &id, tx), theme));
    }
    [place::panel_head("role", |app, _| show_agent(app, None), buttons, theme), place::panel_title(Some(face), name, about, theme).key("role-title")]
}

/// Its name, its model, what it is told and its skills.
fn form(id: &str, role: &Role, theme: &Theme, layer: &mut Vec<El>) -> [El; 4] {
    let c = &theme.colors;
    let words = &t().teams.agents;
    let [a, b, d, e] = [(); 4].map(|()| id.to_owned());
    let name = Field::new("role-name", words.name, &role.name).placeholder(words.role_placeholder).on_edit(move |app: &mut Snowkite| &mut self::role(app, &a).name).on_change(
        move |app: &mut Snowkite, tx| {
            let role = self::role(app, &b);
            hold(&mut role.name, MAX_NAME);
            let typed = role.name.text.clone();
            edit(app, &b, tx, |agent| (agent.role, agent.name) = (typed.clone(), typed));
        },
    );
    let prompt = Field::new("role-prompt", words.prompt, &role.prompt)
        .placeholder(words.prompt_placeholder)
        .rows(9, 400)
        .on_edit(move |app: &mut Snowkite| &mut self::role(app, &d).prompt)
        .on_change(move |app: &mut Snowkite, tx| {
            let role = self::role(app, &e);
            hold(&mut role.prompt, MAX_PROMPT);
            let typed = role.prompt.text.clone();
            edit(app, &e, tx, |agent| agent.prompt = typed);
        });

    let mut options: Vec<Opt> = models().into_iter().map(|(model, name)| Opt::new(model, name)).collect();
    let model = &role.draft.model;
    if !model.is_empty() && !models().iter().any(|(each, _)| each == model) {
        options.push(Opt::new(model, model));
    }
    let [opens, picks, a, b, d, e] = [(); 6].map(|()| id.to_owned());
    let model = select("role-model", t().teams.model, options, Some(model), role.models)
        .on_open(move |app: &mut Snowkite, open, _| self::role(app, &opens).models = open)
        .on_choose(move |app: &mut Snowkite, model, tx| edit(app, &picks, tx, |agent| model.clone_into(&mut agent.model)))
        .build(theme, layer);

    let chips = role.draft.skills.iter().map(|skill| {
        let (id, gone) = (id.to_owned(), skill.clone());
        let take = move |app: &mut Snowkite, tx: &mut Tx| edit(app, &id, tx, |agent| agent.skills.retain(|each| *each != gone));
        let cross = icon_button(format!("role-skill-{skill}"), (words.remove_skill)(skill), icons::close()).small().on_press(take).build(theme);
        let said = text(format!("/{skill}")).font(sizes::SMALL.mono()).color(c.text).truncate().shrink();
        row().max_w_full().shrink().pl(8.0).pr(2.0).gap(2.0).items_center().radius(sizes::RADIUS_SM).fill(c.tint_2).child(said).child(cross)
    });
    let chips = (!role.draft.skills.is_empty()).then(|| row().w_full().flex_wrap().gap(4.0).children(chips));
    let skill = Field::new("role-skill", words.skills, &role.skill)
        .placeholder(words.skill_placeholder)
        .on_edit(move |app: &mut Snowkite| &mut self::role(app, &a).skill)
        .on_change(move |app: &mut Snowkite, _| hold(&mut self::role(app, &b).skill, 100))
        .on_submit(move |app: &mut Snowkite, tx| add_skill(app, &d, tx))
        .on_blur(move |app: &mut Snowkite, tx| add_skill(app, &e, tx));

    let line = |key: &str, title: &str, hint: &str| sheet::Row::new(key, title).hint(hint, theme);
    let beside = |control: El| col().w(sheet::CONTROL).child(control);
    [
        line("role-name", words.name, words.name_hint).control(beside(name.build(theme))),
        line("role-model", words.model, words.model_hint).control(beside(model)),
        line("role-prompt", words.prompt, words.prompt_hint).wide().control(prompt.build(theme).w_full()),
        line("role-skill", words.skills, words.skills_hint).wide().control(stack(8.0).children(chips).child(skill.build(theme))),
    ]
    .map(|line| line.build(theme, false, false))
}

/// The pipelines it is in.
fn used(missions: &[&Team], theme: &Theme) -> El {
    let c = &theme.colors;
    let rows = missions.iter().map(|team| {
        let (id, name, note) = (team.id.clone(), &team.input.name, &team.input.note);
        let said = col().grow(1.0).min_w(0.0).gap(2.0).child(text(name.clone()).font(TextStyle { weight: sizes::MEDIUM, ..sizes::BODY }).color(c.text).truncate().w_full());
        let said = said.children((!note.is_empty()).then(|| text(note.clone()).font(sizes::SMALL).color(c.text_muted).wrap().w_full()));
        let body = row().key(format!("role-mission-{id}")).w_full().px(sheet::BLOCK_SIDE).py(12.0).gap(12.0).items_center().hover_fill(c.tint_1).cursor(Cursor::Pointer);
        let body = body.focus_ring(2.0, -2.0, c.focus).child(said.a11y_hidden()).child(icons::sized(icons::chevron_right(), sizes::ICON_SM).color(c.text_muted));
        let button = headless::Button::new(body).label(name.clone()).on_press(move |app: &mut Snowkite, tx: &mut Tx| mission(app, &id, tx));
        row().w_full().role("listitem").child(if note.is_empty() { button } else { button.description(note.clone()) }.build())
    });
    sheet::rows(rows, theme).role("list")
}
