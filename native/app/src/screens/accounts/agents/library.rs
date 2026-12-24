//! The page of an agent of the library: its name, its instructions, its model and its skills, saved by themselves.

use atrium_core::help::media;
use atrium_core::protocol::{Agent, ClientMessage, LibraryAgent, Team};
use atrium_core::rules::js;
use atrium_core::state::list::labels::models;
use atrium_core::state::teams::agents::{agent_of, free_agent_name};
use atrium_core::words::t;
use rune::{Cursor, Cx, El, ScrollSpec, TextEdit, TextStyle, Tx, col, row, text};
use rune_kit::headless;

use super::{hold, stack, tell};
use crate::icons::marks::MarkSize;
use crate::kit::autosave::{Autosave, Saving};
use crate::kit::{Button, Field, Opt, Tone, frames, icon_button, over, ring, select, shown};
use crate::screens::shared::marks::session_face;
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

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
    removing: bool,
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
            removing: false,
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

fn stored<'a>(app: &'a Atrium, id: &str) -> Option<&'a LibraryAgent> {
    agent_of(app.state.teams.agents(), Some(id))
}

/// The agent as it is changed here, from the library's the first time.
fn role<'a>(app: &'a mut Atrium, id: &str) -> &'a mut Role {
    if !app.agents.roles.contains_key(id) {
        let fresh = Role::of(&stored(app, id).map(|each| each.agent.clone()).unwrap_or_default());
        app.agents.roles.insert(id.to_owned(), fresh);
    }
    app.agents.roles.get_mut(id).expect("it was just put there")
}

fn edit(app: &mut Atrium, id: &str, tx: &mut Tx, with: impl FnOnce(&mut Agent)) {
    let role = role(app, id);
    with(&mut role.draft);
    role.autosave.changed(&role.draft, tx);
}

/// The library changed: what is not being changed here follows it, and what is no longer there goes.
pub(super) fn follow(app: &mut Atrium) {
    let agents = app.state.teams.agents();
    app.agents.roles.retain(|id, role| {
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

pub(super) fn poll(app: &mut Atrium, tx: &mut Tx) -> bool {
    let mut changed = false;
    for id in app.agents.roles.keys().cloned().collect::<Vec<_>>() {
        let Some(mut role) = app.agents.roles.remove(&id) else { continue };
        changed |= role.autosave.poll(&role.draft, tx, |draft| save(app, draft));
        app.agents.roles.insert(id, role);
    }
    changed
}

fn save(app: &Atrium, draft: &Agent) -> Saving {
    let name = js::trim(&draft.name);
    if name.is_empty() {
        return Saving::Refused(t().teams.agents.no_name.to_owned());
    }
    let agent = Agent { name: name.to_owned(), ..draft.clone() };
    if app.connected && tell(app, &ClientMessage::SaveAgent { agent }) { Saving::Sent } else { Saving::Away(t().teams.no_server.to_owned()) }
}

/// The one of the library again. What was typed and not saved goes with it.
fn reset(app: &mut Atrium, id: &str, tx: &mut Tx) {
    if app.act(tx, |desk| desk.send(&ClientMessage::ResetAgent { id: id.to_owned() })) {
        let role = role(app, id);
        role.autosave.start(role.draft.clone());
    }
}

fn remove(app: &mut Atrium, id: &str, tx: &mut Tx) {
    if !role(app, id).removing {
        role(app, id).removing = true;
        return;
    }
    if app.act(tx, |desk| desk.send(&ClientMessage::RemoveAgent { id: id.to_owned() })) {
        app.agents.roles.remove(id);
        let next = app.state.teams.agents().iter().map(|each| &each.agent.id).find(|each| *each != id).cloned();
        show(app, next, tx);
    }
}

fn duplicate(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let draft = role(app, id).draft.clone();
    let name = free_agent_name(app.state.teams.agents().iter().map(|each| each.agent.name.as_str()), &draft.name);
    let agent = Agent { id: js::random_id(16), name, ..draft };
    let made = agent.id.clone();
    if app.act(tx, |desk| desk.send(&ClientMessage::SaveAgent { agent })) {
        show(app, Some(made), tx);
    }
}

fn add_skill(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let role = role(app, id);
    let typed = js::trim(&role.skill.text);
    let skill = typed.strip_prefix('/').unwrap_or(typed).to_owned();
    role.skill.replace_text("");
    if !skill.is_empty() && !role.draft.skills.contains(&skill) {
        edit(app, id, tx, |agent| agent.skills.push(skill));
    }
}

/// Shows another agent of the library, or their list where there is room for one thing at a time.
fn show(_app: &mut Atrium, _id: Option<String>, _tx: &mut Tx) {}

/// Shows the pipeline. The page takes the one it is given as it opens.
fn mission(app: &mut Atrium, team: &str, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_teams(false, None));
    app.act(tx, |desk| desk.open_teams(true, Some(team)));
}

/// The agents of a folder, as the pipelines pick from them.
pub fn library(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
    let Some(stored) = stored(app, id) else { return col() };
    let theme = &app.look.theme;
    let small = !media::is_wide(cx.window_width());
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
    let work = words_of(id, role, theme);
    let side = side(id, role, &missions, theme, &mut layer);
    let sheet = if small {
        col().w_full().gap(sizes::GAP).child(work).child(side)
    } else {
        // a third of the room, within bounds, as the page's grid
        row().w_full().gap(sizes::GAP).items_start().child(work.grow(1.0).flex_basis(0.0).min_w(0.0)).child(side.w(304.0))
    };
    let body = col().key("role-body").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(sheet);
    over(col().key("role").w_full().h_full().min_h(0.0).gap(sizes::GAP).child(head(id, stored, role, small, theme)).child(body), layer)
}

fn head(id: &str, stored: &LibraryAgent, role: &Role, small: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().teams.agents;
    let name = js::trim(&role.draft.name);
    let name = if name.is_empty() { words.new_name } else { name };
    let title = text(name.to_owned()).font(sizes::HEADING).color(c.text).truncate().w_full().role("heading").help_when_truncated(name.to_owned());
    let about =
        (role.draft.role != role.draft.name && !role.draft.role.is_empty()).then(|| text(role.draft.role.clone()).font(sizes::BODY).color(c.text_muted).truncate().w_full());
    let face = session_face("role-face", &role.draft.name, &[&role.draft.role], MarkSize::Lg, false, None, theme);
    let press = |act: fn(&mut Atrium, &str, &mut Tx)| {
        let id = id.to_owned();
        move |app: &mut Atrium, tx: &mut Tx| act(app, &id, tx)
    };
    let mut buttons = vec![
        shown::save_note("role-saved", role.autosave.status(), role.autosave.just_saved(), theme),
        Button::new("role-duplicate", words.duplicate).icon(icons::duplicate()).on_press(press(duplicate)).build(theme),
    ];
    if stored.preset && stored.modified {
        buttons.push(Button::new("role-reset", words.reset).icon(icons::reset()).tone(Tone::Quiet).help(words.reset_hint).on_press(press(reset)).build(theme));
    }
    if !stored.preset {
        // one key for both: the keyboard stays on it
        let button = if role.removing { Button::new("role-remove", words.confirm_remove).icon(icons::remove()) } else { icon_button("role-remove", words.remove, icons::remove()) };
        let id = id.to_owned();
        buttons.push(button.tone(Tone::Danger).on_press(press(remove)).build(theme).on_focus_change(move |app: &mut Atrium, on, _: &mut Tx| {
            if let Some(role) = app.agents.roles.get_mut(&id).filter(|_| !on) {
                role.removing = false;
            }
        }));
    }
    let back = small.then(|| icon_button("role-back", t().settings.close, icons::chevron_left()).on_press(|app: &mut Atrium, tx: &mut Tx| show(app, None, tx)).build(theme));
    let head = row().key("role-head").w_full().min_h(48.0).pl(16.0).pr(12.0).py(6.0).gap(12.0).items_center().radius(sizes::RADIUS_LG).fill(c.head).border(1.0, c.border);
    let head = head.children(back).children((!small).then_some(face)).child(col().grow(1.0).flex_basis(0.0).min_w(0.0).gap(2.0).child(title).children(about));
    head.child(row().gap(8.0).items_center().children(buttons))
}

fn label(words: &str, theme: &Theme) -> El {
    text(words.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(19.5)).color(theme.colors.text_secondary)
}

/// The name and the instructions.
fn words_of(id: &str, role: &Role, theme: &Theme) -> El {
    let words = &t().teams.agents;
    let [a, b, d, e] = [(); 4].map(|()| id.to_owned());
    let name = Field::new("role-name", words.name, &role.name).placeholder(words.role_placeholder).tall().on_edit(move |app: &mut Atrium| &mut self::role(app, &a).name).on_change(
        move |app: &mut Atrium, tx| {
            let role = self::role(app, &b);
            hold(&mut role.name, MAX_NAME);
            let typed = role.name.text.clone();
            edit(app, &b, tx, |agent| (agent.role, agent.name) = (typed.clone(), typed));
        },
    );
    let prompt = Field::new("role-prompt", words.prompt, &role.prompt)
        .placeholder(words.prompt_placeholder)
        .rows(9, 400)
        .on_edit(move |app: &mut Atrium| &mut self::role(app, &d).prompt)
        .on_change(move |app: &mut Atrium, tx| {
            let role = self::role(app, &e);
            hold(&mut role.prompt, MAX_PROMPT);
            let typed = role.prompt.text.clone();
            edit(app, &e, tx, |agent| agent.prompt = typed);
        });
    let field = |words: &str, field: Field| stack(4.0).child(label(words, theme).a11y_hidden()).child(field.build(theme));
    frames::card(theme).padding(12.0).gap(10.0).child(field(words.name, name)).child(field(words.prompt, prompt))
}

/// The model, the skills, and the pipelines it is in.
fn side(id: &str, role: &Role, missions: &[&Team], theme: &Theme, layer: &mut Vec<El>) -> El {
    let c = &theme.colors;
    let words = &t().teams.agents;
    let boxed = |title: &str| frames::card(theme).padding(12.0).gap(8.0).role("region").label(title.to_owned()).child(label(title, theme).role("heading"));

    let mut options: Vec<Opt> = models().into_iter().map(|(model, name)| Opt::new(model, name)).collect();
    let model = &role.draft.model;
    if !model.is_empty() && !models().iter().any(|(each, _)| each == model) {
        options.push(Opt::new(model, model));
    }
    let [opens, picks, a, b, d, e] = [(); 6].map(|()| id.to_owned());
    let model = select("role-model", t().teams.model, options, Some(model), role.models)
        .tall()
        .on_open(move |app: &mut Atrium, open, _| self::role(app, &opens).models = open)
        .on_choose(move |app: &mut Atrium, model, tx| edit(app, &picks, tx, |agent| model.clone_into(&mut agent.model)))
        .build(theme, layer);

    let chips = role.draft.skills.iter().map(|skill| {
        let (id, gone) = (id.to_owned(), skill.clone());
        let take = move |app: &mut Atrium, tx: &mut Tx| edit(app, &id, tx, |agent| agent.skills.retain(|each| *each != gone));
        let cross = icon_button(format!("role-skill-{skill}"), (words.remove_skill)(skill), icons::close()).small().on_press(take).build(theme);
        let said = text(format!("/{skill}")).font(sizes::SMALL.mono()).color(c.text).truncate().shrink();
        row().max_w_full().shrink().pl(8.0).pr(2.0).gap(2.0).items_center().radius(12.0).fill(c.panel_raised).child(said).child(cross)
    });
    let chips = (!role.draft.skills.is_empty()).then(|| row().w_full().flex_wrap().gap(4.0).children(chips));
    let skill = Field::new("role-skill", words.skills, &role.skill)
        .placeholder(words.skill_placeholder)
        .tall()
        .on_edit(move |app: &mut Atrium| &mut self::role(app, &a).skill)
        .on_change(move |app: &mut Atrium, _| hold(&mut self::role(app, &b).skill, 100))
        .on_submit(move |app: &mut Atrium, tx| add_skill(app, &d, tx))
        .on_blur(move |app: &mut Atrium, tx| add_skill(app, &e, tx));

    let inside = if missions.is_empty() {
        let none = &t().common.empty.missions;
        frames::empty(icons::pipeline(), none.title, Some(none.text), theme).key("role-unused")
    } else {
        col().key("role-missions").w_full().role("list").children(missions.iter().map(|team| {
            let (id, name, note) = (team.id.clone(), &team.input.name, &team.input.note);
            let body = col().key(format!("role-mission-{id}")).w_full().px(8.0).py(8.0).gap(2.0).radius(sizes::RADIUS_MD).hover_fill(c.panel_raised).cursor(Cursor::Pointer);
            let body = body.child(text(name.clone()).font(sizes::BODY).color(c.text).truncate().w_full().a11y_hidden());
            let body = body.children((!note.is_empty()).then(|| text(note.clone()).font(sizes::SMALL).color(c.text_muted).wrap().w_full().a11y_hidden()));
            let button = headless::Button::new(ring(body, theme)).label(name.clone()).on_press(move |app: &mut Atrium, tx: &mut Tx| mission(app, &id, tx));
            row().w_full().role("listitem").child(if note.is_empty() { button } else { button.description(note.clone()) }.build())
        }))
    };
    let warning = (role.removing && !missions.is_empty()).then(|| {
        let names = missions.iter().map(|team| team.input.name.as_str()).collect::<Vec<_>>().join(", ");
        text((words.used_in)(&names)).font(sizes::SMALL).color(c.error).wrap().w_full().role("alert")
    });
    stack(sizes::GAP)
        .child(boxed(words.model).child(model))
        .child(boxed(words.skills).children(chips).child(skill.build(theme)))
        .child(boxed(words.missions).child(inside))
        .children(warning)
}
