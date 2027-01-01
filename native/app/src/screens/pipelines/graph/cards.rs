//! The cards: what is on each, how tall that makes it, and how it looks (the nodes of `TeamFlow.tsx` and
//! `redesign-pipelines.css`).

use std::time::{SystemTime, UNIX_EPOCH};

use rune::{Color, Cursor, Cx, Drag, El, Shadow, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format::duration;
use snowkite_core::protocol::{Finish, KoPolicy, LibraryAgent, MemberStep, Session, SessionState, TeamInput, TeamMember, TeamRun, TeamRunMember, TeamWait, Verdict};
use snowkite_core::rules::js;
use snowkite_core::state::State;
use snowkite_core::state::list::labels::{Words, models};
use snowkite_core::state::teams::agents::{agent_name, agent_of};
use snowkite_core::state::teams::edit::{self, inviter_of};
use snowkite_core::state::teams::graph::{self, LEAD, NODE_WIDTH, START, Tone};
use snowkite_core::state::teams::live::LiveBack;
use snowkite_core::state::teams::runs::{self, last_sentence, member_span};
use snowkite_core::words::t;

use super::board::{ADD, Board, GHOST, PAUSE};
use super::draft::AddAt;
use super::fields::label_of;
use super::{Go, Run};
use crate::icons::marks::MarkSize;
use crate::icons::{self, fibre::fibre};
use crate::kit::shown::scrolling_name;
use crate::kit::{Button, Tone as Look, icon_button};
use crate::screens::pipelines::live;
use crate::screens::shared::marks::{session_face, team_face};
use crate::theme::{Colors, Theme, sizes};
use crate::{Snowkite, kit};

/// A dot links are pulled from: what the hand takes of it, larger than what is seen.
const HANDLE: f32 = 20.0;
const DOT: f32 = 7.0;
const RING: f32 = 28.0;
/// The words of a card at a size smaller than the page's text.
const TINY: TextStyle = TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR).lh(16.0);
const LINE: TextStyle = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).lh(18.0);
const NAME: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::SEMIBOLD).lh(18.0);
/// What an agent said, under its card in a run: a line of it, and the room round it.
const SAID: TextStyle = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).lh(17.4);
/// The head of a recruited agent's card, and the whole of it with the two lines every one of them keeps.
const RECRUITED_HEAD: f32 = 54.0;
const RECRUITED: f32 = RECRUITED_HEAD + 19.0 + 17.4 * 2.0;

/// An output a link is pulled from.
pub struct Out {
    pub ko: bool,
    /// how far along the card's side, under it and on its right
    pub upright: f32,
    pub sideways: f32,
}

/// What the canvas has to know of a card.
pub struct Spec {
    pub id: String,
    /// what a screen reader says
    pub name: String,
    /// its wait stands before it, not on its link
    pub gate: bool,
    pub input: bool,
    pub outs: Vec<Out>,
    pub height: f32,
    pub selects: bool,
}

/// How far before a card its node begins when a wait stands there: the links end at its ring.
pub fn lead_in(sideways: bool) -> [f32; 2] {
    if sideways { [46.0, 0.0] } else { [0.0, 36.0] }
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
}

pub fn wait_name(wait: &TeamWait) -> String {
    let words = &t().teams.flow;
    if let Some(label) = label_of(wait) {
        return label.to_owned();
    }
    match wait {
        TeamWait::PullRequest { event, all, .. } => {
            let event = words.pr_events.get(event.as_str()).unwrap_or(event.as_str());
            if *all == Some(true) { (words.pr_all_name)(event) } else { (words.pr_name)(event) }
        }
        TeamWait::Delay { minutes, .. } => (words.delay_name)(*minutes as f64),
        TeamWait::Lead { .. } => words.wait_kinds.lead.to_owned(),
        _ => words.wait_kinds.you.to_owned(),
    }
}

pub fn wait_kind(wait: &TeamWait) -> &'static str {
    match wait {
        TeamWait::PullRequest { .. } => "pullRequest",
        TeamWait::Delay { .. } => "delay",
        TeamWait::Lead { .. } => "lead",
        _ => "you",
    }
}

pub fn wait_icon(kind: &str) -> El {
    match kind {
        "pullRequest" => icons::merge(),
        "delay" => icons::clock(),
        "lead" => icons::lead(),
        _ => icons::hand(),
    }
}

pub fn wait_tone(kind: &str, c: &Colors) -> Color {
    match kind {
        "pullRequest" => c.peer,
        "delay" => c.working,
        "lead" => c.compact,
        _ => c.permission,
    }
}

/// A step's job, when its name does not say it already.
pub fn shown_job(member: &TeamMember, agents: &[LibraryAgent]) -> Option<String> {
    let role = agent_of(agents, member.agent.as_deref()).map(|agent| agent.agent.role.as_str()).filter(|role| !role.is_empty());
    let job = js::trim(role.unwrap_or(&member.job)).to_owned();
    (!job.is_empty() && !member.name.to_lowercase().starts_with(&job.to_lowercase())).then_some(job)
}

fn after_any(member: &TeamMember) -> bool {
    member.after_any == Some(true) && member.after.len() > 1
}

fn policy(member: &TeamMember) -> KoPolicy {
    member.on_ko.clone().unwrap_or(KoPolicy::Halt)
}

/// One of the lines under the name of a step: what decides when it starts, or where its KO goes.
enum Route<'a> {
    Any,
    Back(Vec<&'a TeamMember>),
    Policy(KoPolicy),
}

fn routes<'a>(team: &'a TeamInput, shape: &graph::Team, member: &TeamMember) -> Vec<Route<'a>> {
    let (back, _) = graph::sends_to(&shape.members, &member.id);
    let back: Vec<&TeamMember> = back.iter().filter_map(|each| team.members.iter().find(|one| one.id == each.id)).collect();
    let mut routes = Vec::new();
    if after_any(member) {
        routes.push(Route::Any);
    }
    match policy(member) {
        _ if !back.is_empty() => routes.push(Route::Back(back)),
        KoPolicy::Lead | KoPolicy::Continue => routes.push(Route::Policy(policy(member))),
        _ => {}
    }
    routes
}

fn route_words(route: &Route) -> String {
    let words = &t().teams.flow;
    match route {
        Route::Any => words.any.to_owned(),
        Route::Back(back) => (words.ko_returns)(&back.iter().map(|each| each.name.as_str()).collect::<Vec<_>>().join(", ")),
        Route::Policy(KoPolicy::Lead) => words.ko_marks.lead.to_owned(),
        Route::Policy(_) => words.ko_marks.r#continue.to_owned(),
    }
}

fn session_of<'a>(state: &'a State, live: Option<&TeamRunMember>) -> Option<&'a Session> {
    let id = live?.session_id.as_deref()?;
    state.store.sessions().iter().find(|session| session.id == id)
}

/// Whether a KO given is still the last word on this step.
fn is_ko(live: &TeamRunMember) -> bool {
    live.step == MemberStep::Done && live.verdict == Some(Verdict::Ko)
}

fn said(state: &State, live: &TeamRunMember) -> Option<String> {
    if is_ko(live) {
        return live.reason.clone().filter(|reason| !reason.is_empty());
    }
    let session = session_of(state, Some(live))?;
    Some(last_sentence(session.last_words.as_deref().unwrap_or(&session.last_message), 160)).filter(|said| !said.is_empty())
}

/// Whether this step waits for the user's own go.
pub fn asks_user(plan: &TeamInput, live: &TeamRunMember) -> bool {
    let wait = plan.members.iter().find(|member| member.id == live.member_id).and_then(|member| member.wait.as_ref());
    live.step == MemberStep::Ready && matches!(wait, None | Some(TeamWait::You { .. }))
}

/// How many lines these words take across a card, two at the most. Rune gives no measure before the card is drawn:
/// counted from the usual width of a letter, on the safe side.
fn lines(words: &str) -> f32 {
    if js::len(words) as f32 * 6.0 > NODE_WIDTH - 24.0 { 2.0 } else { 1.0 }
}

/// What a card says beside the time: the model of a recruited agent, whose group says what they all are, else the job.
fn kind_of(member: &TeamMember, agents: &[LibraryAgent]) -> Option<String> {
    let model = if member.model.is_empty() { agent_of(agents, member.agent.as_deref()).map_or("", |agent| agent.agent.model.as_str()) } else { &member.model };
    let model = (member.recruited_by.is_some() && !model.is_empty()).then(|| model_name(model).to_owned());
    model.or_else(|| shown_job(member, agents))
}

fn model_name(model: &str) -> &str {
    models().into_iter().find(|(value, _)| *value == model).map_or(model, |(_, label)| label)
}

fn facts(state: &State, run: &TeamRun, live: Option<&TeamRunMember>, job: Option<&str>) -> String {
    let session = session_of(state, live);
    let span = live.map(|live| member_span(run, live, session));
    let time = span.and_then(|(from, to)| {
        let end = if live.is_some_and(|live| live.step == MemberStep::Started) { Some(now()) } else { to };
        from.zip(end).filter(|(from, end)| end > from).map(|(from, end)| duration(&Words, (end - from) as i64))
    });
    [job.map(str::to_owned), time].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

struct Standing {
    tone: Tone,
    paused: bool,
    icon: El,
    label: &'static str,
    title: String,
}

impl Standing {
    fn urgent(&self) -> bool {
        matches!(self.tone, Tone::Ask | Tone::Ko) && !self.paused
    }
}

/// What a run says on the card of a step: nothing while it only waits for the steps before.
fn status(state: &State, team: &TeamInput, live: &TeamRunMember, own: &TeamMember, held: &[String]) -> Option<Standing> {
    let words = &t().teams;
    let steps = &words.run.steps;
    let flow = &words.flow;
    let of = |tone, icon, label: &'static str| Some(Standing { tone, paused: false, icon, label, title: label.to_owned() });
    if !held.is_empty() {
        let names: Vec<&str> = held.iter().map(|id| team.members.iter().find(|each| each.id == *id).map_or(id.as_str(), |each| each.name.as_str())).collect();
        return Some(Standing { title: (flow.held_by)(&names.join(", ")), ..of(Tone::Held, icons::lock(), flow.held)? });
    }
    let session = session_of(state, Some(live));
    let idle = own.finish == Some(Finish::Verdict) && session.is_some_and(|session| !matches!(session.state, SessionState::Work | SessionState::Starting | SessionState::Perm));
    match live.step {
        MemberStep::Done if live.skipped == Some(true) => Some(Standing { paused: true, ..of(Tone::Wait, icons::next(), flow.skipped)? }),
        MemberStep::Done if is_ko(live) => of(Tone::Ko, icons::failed(), flow.ko),
        MemberStep::Done => of(Tone::Ok, icons::check(), flow.ok),
        MemberStep::Started if live.late == Some(true) => of(Tone::Ask, icons::alert(), flow.late),
        MemberStep::Started if idle => Some(Standing { paused: true, title: flow.paused_hint.to_owned(), ..of(Tone::Wait, icons::pause(), flow.paused)? }),
        // a script step has no turn: it runs
        MemberStep::Started => of(Tone::Work, icons::starting(), if own.script.is_some() { flow.running } else { steps.started }),
        MemberStep::Ready => match own.wait.as_ref().filter(|wait| wait_kind(wait) != "you") {
            Some(wait) => Some(Standing { title: (flow.waits_on)(&wait_name(wait)), ..of(Tone::Wait, icons::pause(), steps.waiting)? }),
            None => of(Tone::Ask, icons::hand(), steps.ready),
        },
        MemberStep::Blocked => of(Tone::Ask, icons::alert(), steps.blocked),
        MemberStep::Failed => of(Tone::Ko, icons::failed(), steps.failed),
        MemberStep::Interrupted => of(Tone::Ko, icons::pause(), steps.interrupted),
        _ => None,
    }
}

fn held(shape: &graph::Team, run: &TeamRun, id: &str) -> Vec<String> {
    // read on the run's own steps, not on the groups drawn for some of them
    let crew = run.crew.as_ref().map(edit::shape::<graph::Team>);
    graph::held_by_ko(crew.as_ref().unwrap_or(shape), &runs::drawn(run), id)
}

/// What the group of the agents a member added says: how many, of what kind.
fn group_words(state: &State, team: &TeamInput, run: Option<&TeamRun>, id: &str) -> Option<String> {
    let inviter = inviter_of(id)?;
    let recruits: Vec<&TeamMember> = team.members.iter().filter(|member| member.recruited_by.as_deref() == Some(inviter)).collect();
    let agent = recruits.first()?.agent.as_deref();
    let known = agent_of(state.teams.agents(), agent).map(|agent| agent.agent.name.clone());
    let frozen = || run?.crew.as_ref()?.agents.get(agent?)?.name.clone();
    Some((t().teams.flow.recruits_group)(recruits.len() as f64, &known.or_else(frozen).unwrap_or_default()))
}

/// What the card of the agents a member may add says: who, and how many at the most.
fn recruits_words(state: &State, team: &TeamInput, id: &str) -> Option<(String, String)> {
    let inviter = inviter_of(id)?;
    let recruit = team.members.iter().find(|member| member.id == inviter)?.recruit.as_ref()?;
    let kind = agent_of(state.teams.agents(), recruit.agent.as_deref()).map(|agent| agent.agent.name.as_str());
    let words = &t().teams.flow;
    Some(((words.recruits_card)(kind.unwrap_or_default()), (words.recruits_most)(recruit.max as f64)))
}

/// Every card there is, with its size and its dots.
pub fn specs(state: &State, team: &TeamInput, shape: &graph::Team, run: Option<&TeamRun>, manages: bool, adding: Option<&AddAt>) -> Vec<Spec> {
    let words = &t().teams;
    let out = |ko, upright, sideways| Out { ko, upright, sideways };
    let spec = |id: &str, name: String, height, selects| Spec { id: id.to_owned(), name, gate: false, input: false, outs: Vec::new(), height, selects };
    let mut start = spec(START, format!("{}, {}", words.flow.start, words.flow.start_hint), if run.is_some() { 54.0 } else { 47.0 }, false);
    start.outs.push(out(false, 0.5, 0.5));
    let lead = if team.lead.name.is_empty() { format!("{}, {}", words.flow.lead, words.flow.unnamed) } else { format!("{}, {}", team.lead.name, words.flow.lead) };
    let mut specs = vec![start, spec(LEAD, lead, if run.is_some() { 54.0 } else { 60.0 }, true)];
    for member in &team.members {
        if let Some(name) = group_words(state, team, run, &member.id) {
            let mut group = spec(&member.id, name, 60.0, false);
            group.input = true;
            group.outs.push(out(false, 0.5, 0.5));
            specs.push(group);
            continue;
        }
        if let Some((name, most)) = recruits_words(state, team, &member.id) {
            let mut card = spec(&member.id, format!("{name}, {most}"), 60.0, false);
            card.input = true;
            card.outs.push(out(false, 0.5, 0.5));
            specs.push(card);
            continue;
        }
        let live = run.and_then(|run| run.members.iter().find(|live| live.member_id == member.id));
        let job = shown_job(member, state.teams.agents());
        let mut name = vec![member.name.clone()];
        name.extend(job.clone());
        let height = if let Some(run) = run {
            let kind = kind_of(member, state.teams.agents());
            name.extend(kind.clone().filter(|kind| job.as_ref() != Some(kind)));
            let mut height = 20.0 + if facts(state, run, live, kind.as_deref()).is_empty() { 28.0 } else { 34.0 };
            if let Some(live) = live {
                let status = status(state, team, live, member, &held(shape, run, &member.id));
                let standing = status.as_ref().map(Standing::urgent);
                name.extend(status.map(|status| status.title));
                let asks = asks_user(team, live) && run.halted != Some(true);
                let said = said(state, live);
                height += match (standing.filter(|urgent| *urgent && !asks), &said) {
                    (Some(_), said) => 19.0 + 17.4 * if said.is_some() { 2.0 } else { 1.0 },
                    (None, Some(said)) => 19.0 + 17.4 * lines(said),
                    (None, None) => 0.0,
                };
                name.extend(said);
                if asks {
                    height += 42.0;
                }
            }
            if member.recruited_by.is_some() { RECRUITED } else { height }
        } else {
            let routes = routes(team, shape, member);
            name.extend(routes.iter().map(route_words));
            60.0 + routes.iter().enumerate().map(|(at, _)| if at == 0 { 22.0 } else { 20.0 }).sum::<f32>()
        };
        let own = shape.member(&member.id);
        let gated = own.is_some_and(|own| own.wait.is_some() && !graph::gate_on_link(&shape.members, own));
        if let Some(wait) = &member.wait {
            name.push((words.flow.waits_on)(&wait_name(wait)));
        }
        let mut spec = spec(&member.id, name.join(", "), height, true);
        (spec.gate, spec.input) = (gated, true);
        let (_, forward) = graph::sends_to(&shape.members, &member.id);
        // the KO output stands beside the OK one once a KO link leaves it, out of its way until then
        spec.outs.push(if forward { out(false, 0.4, 0.34) } else { out(false, 0.5, 0.5) });
        if manages || forward {
            spec.outs.push(if forward { out(true, 0.6, 0.7) } else { out(true, 0.82, 0.82) });
        }
        specs.push(spec);
    }
    let own = &words.pipes.add;
    if manages && team.members.is_empty() && adding.is_none() {
        let mut add = spec(ADD, format!("{}, {}", words.flow.first_agent, words.flow.empty), 78.0, false);
        add.input = true;
        specs.push(add);
    }
    if manages && adding.is_some() {
        let mut ghost = spec(GHOST, format!("{}, {}", own.ghost, own.ghost_hint), 74.0, false);
        ghost.input = true;
        specs.push(ghost);
    }
    specs
}

/// What the cards are drawn with.
pub struct Scene<'a> {
    pub app: &'a Snowkite,
    pub board: &'a Board,
    pub team: &'a TeamInput,
    pub shape: &'a graph::Team,
    pub run: Option<(&'a TeamRun, &'a Run)>,
    pub sideways: bool,
    pub manages: bool,
}

impl Scene<'_> {
    fn theme(&self) -> &Theme {
        &self.app.look.theme
    }

    fn face(&self, id: &str, name: &str, agent: Option<&str>, size: MarkSize) -> El {
        team_face(&format!("face-{id}"), name, &self.team.members, self.app.state.teams.agents(), agent, size, None, self.theme())
    }

    /// The card `spec` in its node, with the wait before it and the dots round it.
    pub fn card(&self, spec: &Spec, selected: bool, cx: &Cx<Snowkite>) -> El {
        let c = &self.theme().colors;
        let id = spec.id.as_str();
        let [left, top] = if spec.gate { lead_in(self.sideways) } else { [0.0, 0.0] };
        let member = self.team.members.iter().find(|member| member.id == id);
        let chosen = selected || self.board.ui.open.as_deref() == Some(id);
        let mut face = match (id, member) {
            (START, _) => self.start(),
            (LEAD, _) => self.lead(chosen, cx),
            (ADD, _) => return self.first(),
            (GHOST, _) => return self.ghost(),
            (_, Some(member)) if !graph::recruits_in(&self.shape.members, &member.id).is_empty() => return self.group(spec),
            (_, Some(member)) if inviter_of(&member.id).is_some() => return self.recruits(member, spec),
            (_, Some(member)) => self.step(member, chosen, cx),
            _ => return el(),
        };
        face = face.absolute(left, top).size(NODE_WIDTH, spec.height);
        face = self.held_by_the_hand(face, id);
        let mut body = el().size(NODE_WIDTH + left, spec.height + top).paint_order(1).hover_group().child(face);
        if let Some(member) = member {
            body = body.children(self.gate(member, spec));
        }
        let at = |out: &Out| if self.sideways { [NODE_WIDTH, spec.height * out.sideways] } else { [NODE_WIDTH * out.upright, spec.height] };
        if self.run.is_none() && spec.input && !spec.gate {
            let [x, y] = if self.sideways { [0.0, spec.height / 2.0] } else { [NODE_WIDTH / 2.0, 0.0] };
            let dot = el().absolute(left + x - HANDLE / 2.0, top + y - HANDLE / 2.0).size(HANDLE, HANDLE).center().a11y_hidden().child(dot(c.text_faint, None, c));
            body = body.child(if self.manages { dot.help(t().teams.flow.link_to) } else { dot.inert() });
        }
        if self.run.is_none() {
            for out in &spec.outs {
                body = body.child(self.handle(id, out, at(out), [left, top], chosen));
            }
        }
        if let Some(member) = member {
            body = body.children(self.beside(member, spec, [left, top]));
        }
        body.children(self.grow(id, spec, [left, top]))
    }

    /// What the hand does to a card: a click, a drag.
    fn held_by_the_hand(&self, face: El, id: &str) -> El {
        let (key, card) = (self.board.id().to_owned(), id.to_owned());
        if let Some((_, run)) = &self.run {
            let open = run.open.clone();
            let clicks = id != START;
            return face.cursor(if clicks { Cursor::Pointer } else { Cursor::Default }).on_drag(move |app: &mut Snowkite, drag: &mut Drag, tx: &mut Tx| {
                let mut opens = false;
                super::on(app, &key, |board, _| opens = matches!(board.carried(&card, false, drag, tx), super::board::Did::Open { .. }));
                if opens && clicks {
                    open(app, &card, tx);
                }
            });
        }
        let moves = self.manages;
        face.cursor(if moves { Cursor::Grab } else { Cursor::Default }).on_drag(move |app: &mut Snowkite, drag: &mut Drag, tx: &mut Tx| {
            let Some(did) = super::on(app, &key, |board, _| board.carried(&card, moves, drag, tx)) else { return };
            super::did(app, &key, did, tx);
        })
    }

    fn handle(&self, id: &str, out: &Out, [x, y]: [f32; 2], [left, top]: [f32; 2], chosen: bool) -> El {
        let c = &self.theme().colors;
        let (key, from, ko) = (self.board.id().to_owned(), id.to_owned(), out.ko);
        let (color, lit) = match (ko, id) {
            (true, _) => (c.error, None),
            (false, START) => (c.text_faint, None),
            (false, _) => (if chosen { c.reply } else { c.text_faint }, Some(c.reply)),
        };
        let mut dot = dot(color, lit, c);
        if ko && out.upright > 0.7 && !chosen {
            // out of the way until a KO link leaves it
            dot = dot.group_opacity(0.55, 1.0);
        }
        let handle = el()
            .key(format!("pull:{}:{id}", if ko { "ko" } else { "ok" }))
            .absolute(left + x - HANDLE / 2.0, top + y - HANDLE / 2.0)
            .size(HANDLE, HANDLE)
            .center()
            .child(dot)
            .a11y_hidden();
        if !self.manages {
            return handle.inert();
        }
        let words = &t().teams.flow;
        let handle = if id == START { handle } else { handle.help(if ko { words.ko_handle } else { words.ok_handle }) };
        handle.cursor(Cursor::Grab).on_drag(move |app: &mut Snowkite, drag: &mut Drag, tx: &mut Tx| {
            let Some(did) = super::on(app, &key, |board, _| board.pulled(&from, ko, drag, tx)) else { return };
            super::did(app, &key, did, tx);
        })
    }

    /// The button under a card nothing follows, to add a step after it.
    fn grow(&self, id: &str, spec: &Spec, [left, top]: [f32; 2]) -> Option<El> {
        let followed = self.team.members.iter().any(|member| if id == START { member.after.is_empty() } else { member.after.iter().any(|other| other == id) });
        if !self.manages || followed || id == LEAD {
            return None;
        }
        let c = &self.theme().colors;
        let words = t().teams.flow.add_after;
        let (key, from) = (self.board.id().to_owned(), inviter_of(id).unwrap_or(id).to_owned());
        let button = small_round(icons::plus(), c)
            .key(format!("grow:{id}"))
            .absolute(left + NODE_WIDTH / 2.0 - 12.0, top + spec.height + 14.0)
            .role("button")
            .label(words)
            .help(words)
            .focusable(true)
            .press_on_return()
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| super::start_adding(app, &key, Some(AddAt::after(&from)), tx));
        Some(kit::ring(button, self.theme()))
    }

    fn ground(&self, chosen: bool) -> El {
        let c = &self.theme().colors;
        let ground = col().radius(sizes::RADIUS_MD).fill(self.theme().step());
        lit(ground, chosen, c)
    }

    fn start(&self) -> El {
        let c = &self.theme().colors;
        let words = &t().teams.flow;
        let tile = el().size(28.0, 28.0).center().radius(sizes::RADIUS_MD).fill(c.tint_2).child(icons::sized(icons::play(), 12.0).color(c.text));
        let tile = if self.run.is_some() { tile } else { el().px(4.0).child(tile) };
        let line = if self.run.is_some() { 17.0 } else { 16.0 };
        let said = col()
            .child(text(words.start).font(TextStyle::new(sizes::TEXT_SM, if self.run.is_some() { sizes::MEDIUM } else { sizes::SEMIBOLD }).lh(line)).color(c.text))
            .child(text(words.start_hint).font(TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).lh(line - 1.0)).color(c.text_muted));
        self.ground(false).justify_center().child(row().px(12.0).gap(if self.run.is_some() { 10.0 } else { 12.0 }).items_center().child(tile).child(said)).a11y_hidden()
    }

    fn lead(&self, chosen: bool, cx: &Cx<Snowkite>) -> El {
        let c = &self.theme().colors;
        let words = &t().teams.flow;
        let lead = &self.team.lead;
        let named = !lead.name.is_empty();
        let name = if named { lead.name.as_str() } else { words.lead };
        let run = self.run.is_some();
        let body = self.line(LEAD, name, c.text, cx).child(text(if named { words.lead } else { words.unnamed }).font(LINE).color(c.text_muted).truncate());
        let face = if run {
            // in a run it is known for what it does
            session_face("face-lead", &lead.name, &[t().teams.list.lead], MarkSize::Md, false, None, self.theme())
        } else {
            self.face(LEAD, &lead.name, None, MarkSize::Lg)
        };
        let line = self.head(face, body);
        let ground = if run || chosen {
            self.ground(chosen)
        } else {
            // the lead is not a step: its card is an outline
            col().radius(sizes::RADIUS_MD).fill(c.canvas).border(1.0, c.line).border_dash(4.0, 4.0)
        };
        let ground = ground.child(line);
        let ground = if run { ground.help((words.open_of)(&lead.name)) } else { ground };
        ground.a11y_hidden()
    }

    fn head(&self, face: El, words: El) -> El {
        let line = row().w_full().child(face).child(words);
        if self.run.is_some() { line.px(12.0).py(10.0).gap(10.0).items_center() } else { line.padding(12.0).gap(12.0).items_start() }
    }

    /// The name of a card, in the column of its words.
    fn line(&self, id: &str, name: &str, ink: Color, cx: &Cx<Snowkite>) -> El {
        let font = if self.run.is_some() { TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(17.6) } else { NAME };
        let words = col().grow(1.0).min_w(0.0).justify_center().min_h(if self.run.is_some() { 28.0 } else { 36.0 });
        words.child(scrolling_name(&format!("{}-name-{id}", self.board.key()), name, font, ink, false, cx))
    }

    fn step(&self, member: &TeamMember, chosen: bool, cx: &Cx<Snowkite>) -> El {
        match self.run {
            Some((run, how)) => self.live_step(member, run, how, cx),
            None => self.edited_step(member, chosen, cx),
        }
    }

    fn edited_step(&self, member: &TeamMember, chosen: bool, cx: &Cx<Snowkite>) -> El {
        let c = &self.theme().colors;
        let state = &self.app.state;
        let words = &t().teams;
        let job = shown_job(member, state.teams.agents());
        let model = Some(member.model.as_str())
            .filter(|model| !model.is_empty())
            .or_else(|| agent_of(state.teams.agents(), member.agent.as_deref()).map(|agent| agent.agent.model.as_str()));
        let model = model.unwrap_or_default();
        let mono = |words: &str| text(words.to_owned()).font(TINY.lh(18.0).mono()).color(c.text_muted).truncate().shrink().min_w(0.0);
        let mut role = row().w_full().min_h(18.0).gap(8.0).items_center();
        let mut says = true;
        if let Some(script) = &member.script {
            let first = js::trim(&script.command).lines().next().unwrap_or_default();
            role = role.child(if first.is_empty() { text(words.flow.no_command).font(LINE).color(c.text_muted).truncate().shrink() } else { mono(first) });
        } else {
            if !member.command.is_empty() {
                role = role.child(mono(&format!("/{}", member.command)));
            } else if let Some(job) = &job {
                role = role.child(text(job.clone()).font(LINE).color(c.text_muted).truncate().shrink().min_w(0.0));
            }
            let mut marks = Vec::new();
            if member.ultracode == Some(true) {
                marks.push(icons::sized(icons::ultracode(), 14.0).color(c.permission));
            }
            if member.fast_mode == Some(true) {
                marks.push(icons::sized(icons::fast(), 14.0).color(c.working));
            }
            match &member.provider {
                Some(provider) => marks.push(provider_badge(self.app, provider, &member.model)),
                None if !model.is_empty() => marks.push(model_badge(model, true, self.theme())),
                None => {}
            }
            says = !member.command.is_empty() || job.is_some() || !marks.is_empty();
            if !marks.is_empty() {
                let alone = member.command.is_empty() && job.is_none();
                let marks = row().gap(6.0).items_center().min_w(0.0).children(marks);
                role = if alone { role.child(marks) } else { role.child(el().grow(1.0)).child(marks) };
            }
        }
        let mut body = self.line(&member.id, &member.name, c.text, cx);
        if says {
            body = body.child(role);
        }
        for (at, route) in routes(self.team, self.shape, member).iter().enumerate() {
            body = body.child(el().w_full().pt(if at == 0 { 6.0 } else { 4.0 }).child(self.route(&member.id, route)));
        }
        let head = self.head(self.face(&member.id, &member.name, member.agent.as_deref(), MarkSize::Lg), body);
        let ground = self.ground(chosen).group_border(if chosen { c.accent.alpha(0.7) } else { c.tint_4 }).child(head).a11y_hidden();
        if member.ultracode == Some(true) { ground.child(rainbow(c)) } else { ground }
    }

    fn route(&self, id: &str, route: &Route) -> El {
        let c = &self.theme().colors;
        let words = &t().teams.flow;
        let said = |words: &str| text(words.to_owned()).font(TINY).color(c.text_muted).truncate().shrink();
        let icon = |icon: El, color| icons::sized(icon, 12.0).color(color);
        let line = row().w_full().h(16.0).gap(5.0).items_center();
        match route {
            Route::Any => line.child(icon(icons::merge(), c.text_muted)).child(said(words.any)),
            Route::Policy(KoPolicy::Lead) => line.child(icon(icons::lead(), c.error)).child(said(words.ko_marks.lead)),
            Route::Policy(_) => line.child(icon(icons::next(), c.error)).child(said(words.ko_marks.r#continue)),
            Route::Back(back) => {
                let faces = back.iter().map(|each| self.face(&format!("{id}-back-{}", each.id), &each.name, each.agent.as_deref(), MarkSize::Xs));
                let line = line.child(icon(icons::turn_left(), c.error)).child(text(words.if_ko).font(TINY).color(c.text_muted)).children(faces);
                match back[..] {
                    [only] => line.child(text(only.name.clone()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM).lh(16.0)).color(c.text_secondary).truncate().shrink()),
                    _ => line,
                }
            }
        }
    }

    fn live_step(&self, member: &TeamMember, run: &TeamRun, how: &Run, cx: &Cx<Snowkite>) -> El {
        let c = &self.theme().colors;
        let state = &self.app.state;
        let words = &t().teams;
        let live = run.members.iter().find(|live| live.member_id == member.id);
        let held = held(self.shape, run, &member.id);
        let kind = kind_of(member, state.teams.agents());
        let facts = facts(state, run, live, kind.as_deref());
        let status = live.and_then(|live| status(state, self.team, live, member, &held));
        let step = live.map(|live| &live.step);
        let ko = live.is_some_and(is_ko);
        let started = step == Some(&MemberStep::Started) && !ko && held.is_empty();
        // it waits, or a KO holds it back: its name steps back, its face and its mark are dimmed
        let back = !held.is_empty() || step == Some(&MemberStep::Waiting);
        let mut body = self.line(&member.id, &member.name, if back { c.text_muted } else { c.text }, cx);
        if !facts.is_empty() {
            body = body.child(text(facts).font(LINE.lh(16.2)).color(c.text_muted).truncate());
        }
        let dimmed = |el: El| if back { el.opacity(0.6) } else { el };
        let head = self.head(dimmed(self.face(&member.id, &member.name, member.agent.as_deref(), MarkSize::Md)), body);
        let recruited = member.recruited_by.is_some();
        let standing = status.as_ref().map(|status| (status.label, ink(status, c), status.urgent()));
        let head = head.children(status.map(|status| dimmed(status_icon(status, c))));
        let head = if recruited { head.h(RECRUITED_HEAD) } else { head };
        let asks = live.is_some_and(|live| how.go.is_some() && asks_user(self.team, live) && run.halted != Some(true));
        let shadow = if ko {
            Some(c.error.alpha(0.6))
        } else if asks {
            Some(c.permission.alpha(0.6))
        } else {
            started.then(|| c.working.alpha(0.32))
        };
        let mut ground = col().radius(sizes::RADIUS_LG).fill(if held.is_empty() { self.theme().step() } else { c.nav });
        ground = match shadow {
            _ if !held.is_empty() => ground.border(1.0, c.error.alpha(0.45)).border_dash(4.0, 4.0),
            Some(color) => ground.border(1.0, color),
            None => ground.border(1.0, c.tint_2),
        };
        let help = if member.script.is_some() { (words.flow.open_script)(&member.name) } else { (words.flow.open_of)(&member.name) };
        ground = ground.help(help).child(head.a11y_hidden());
        if let Some(live) = live {
            let go = how.go.as_ref().filter(|_| asks_user(self.team, live) && run.halted != Some(true));
            if !recruited || go.is_none() {
                ground = ground.children(self.foot(live, standing.filter(|_| go.is_none()), started, recruited));
            }
            ground = ground.children(go.map(|go| self.go(live, go, how)));
        }
        if after_any(member) {
            let mark = text(words.flow.any_mark).font(TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD)).color(c.accent);
            let mark = row().absolute(10.0, -10.0).h(20.0).px(6.0).items_center().radius(10.0).fill(self.theme().step()).border(1.0, c.accent).help(words.flow.any).child(mark);
            ground = ground.child(mark.a11y_hidden());
        }
        if member.ultracode == Some(true) {
            ground.child(rainbow(c))
        } else if started {
            ground.child(live::at_work(sizes::RADIUS_LG, self.theme()))
        } else {
            ground
        }
    }

    /// Under a step: where it stands when the user has to act, and what it said. A recruited agent always has one.
    fn foot(&self, live: &TeamRunMember, standing: Option<(&'static str, Color, bool)>, started: bool, recruited: bool) -> Option<El> {
        let c = &self.theme().colors;
        let said = said(&self.app.state, live);
        let (label, color, urgent) = standing.unwrap_or((t().teams.run.steps.waiting, c.text_muted, false));
        let label = if urgent {
            Some(text(label).font(TextStyle::new(sizes::TEXT_XS, sizes::MEDIUM).lh(17.4)).color(color).truncate())
        } else {
            (recruited && said.is_none()).then(|| text(label).font(SAID).color(c.text_muted).truncate())
        };
        if label.is_none() && said.is_none() {
            return None;
        }
        let said = said.map(|said| text(said).font(SAID).color(if started { c.text_secondary } else { c.text_muted }).max_lines(if urgent { 1 } else { 2 }));
        let words = col().w_full().pt(8.0).children(label).children(said);
        Some(col().px(12.0).pb(10.0).a11y_hidden().child(el().w_full().h(1.0).fill(c.tint_2)).child(words))
    }

    /// The user's go, on the card itself.
    fn go(&self, live: &TeamRunMember, go: &Go, how: &Run) -> El {
        let words = &t().teams.pipes;
        let id = live.member_id.clone();
        let (go, pressed) = (go.clone(), id.clone());
        let start = Button::new(format!("go:{id}"), words.go)
            .tone(Look::Primary)
            .icon(icons::play())
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| go(app, &pressed, tx))
            .build(self.theme());
        let mut line = row().w_full().pl(12.0).pr(10.0).pb(10.0).gap(4.0).items_center().child(start.grow(1.0));
        if live.session_id.is_some() {
            let open = how.open.clone();
            line = line.child(
                icon_button(format!("open:{id}"), words.open_session, icons::message()).on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &id, tx)).build(self.theme()),
            );
        }
        line
    }

    /// The place of the first step, to press.
    fn first(&self) -> El {
        let c = &self.theme().colors;
        let words = &t().teams.flow;
        let key = self.board.id().to_owned();
        let tile = el().size(36.0, 36.0).center().radius(sizes::RADIUS_MD).fill(c.node).child(icons::sized(icons::plus(), 16.0).color(c.accent));
        let said = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text(words.first_agent).font(NAME).color(c.text).truncate())
            .child(text(words.empty).font(LINE).color(c.text_muted).truncate());
        row()
            .key("first-step")
            .paint_order(1)
            .px(14.0)
            .gap(12.0)
            .items_center()
            .radius(sizes::RADIUS_LG)
            .border(1.0, c.line)
            .hover_border(c.accent)
            .hover_fill(c.accent.alpha(0.08))
            .cursor(Cursor::Pointer)
            .child(tile)
            .child(said)
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| super::start_adding(app, &key, Some(AddAt::after(START)), tx))
            .a11y_hidden()
    }

    /// The agents one member added, at work together: one link reaches them all, one leaves them.
    fn group(&self, spec: &Spec) -> El {
        let c = &self.theme().colors;
        let Some([width, height]) = self.board.canvas.node(&spec.id.as_str().into()).map(|node| node.size) else { return el() };
        let said = text(spec.name.clone()).font(LINE).color(c.text_muted).truncate();
        let ground = col().size(width, height).pt(9.0).px(12.0).items_center().radius(sizes::RADIUS_LG).fill(c.tint_1).border(1.0, c.tint_2).child(said);
        el().size(width, height).radius(sizes::RADIUS_LG).fill(c.canvas).child(ground).inert().a11y_hidden()
    }

    /// The agents a member may add once it has split the work: their card holds the place they will take.
    fn recruits(&self, member: &TeamMember, spec: &Spec) -> El {
        let c = &self.theme().colors;
        let Some((name, most)) = recruits_words(&self.app.state, self.team, &member.id) else { return el() };
        let tile = el().size(36.0, 36.0).center().radius(sizes::RADIUS_MD).fill(c.node).child(icons::sized(icons::crew(), 16.0).color(c.text_muted));
        let said =
            col().grow(1.0).min_w(0.0).child(text(name.clone()).key("words").font(NAME).color(c.text).truncate()).child(text(most).font(LINE).color(c.text_muted).truncate());
        let chosen = self.board.ui.open.as_deref() == inviter_of(&member.id);
        let card = row().absolute(0.0, 0.0).size(NODE_WIDTH, spec.height).px(12.0).gap(12.0).items_center().radius(sizes::RADIUS_MD);
        let card = card.fill(c.canvas).border(1.0, if chosen { c.accent.alpha(0.7) } else { c.line }).border_dash(4.0, 4.0).child(tile).child(said).a11y_hidden();
        let card = card.help_when_descendant_truncated("words", name, None);
        let body = el().size(NODE_WIDTH, spec.height).paint_order(1).hover_group();
        if !self.manages {
            return body.child(card);
        }
        let (key, id) = (self.board.id().to_owned(), member.id.clone());
        let card = card.cursor(Cursor::Pointer).on_press(move |app: &mut Snowkite, _: &mut Tx| super::open(app, &key, Some(id.clone())));
        body.child(card).children(self.grow(&member.id, spec, [0.0, 0.0]))
    }

    fn ghost(&self) -> El {
        let c = &self.theme().colors;
        let words = &t().teams.pipes.add;
        col()
            .paint_order(1)
            .items_center()
            .justify_center()
            .gap(2.0)
            .radius(sizes::RADIUS_MD)
            .fill(c.accent.alpha(0.07))
            .border(1.5, c.accent)
            .border_dash(5.0, 4.0)
            .child(icons::sized(icons::crew(), 20.0).color(c.accent))
            .child(text(words.ghost).font(NAME).color(c.accent))
            .child(text(words.ghost_hint).font(LINE).color(c.text_muted))
            .a11y_hidden()
    }

    /// The wait before a step: on its link, or before its card where its links end.
    fn gate(&self, member: &TeamMember, spec: &Spec) -> Option<El> {
        let wait = member.wait.as_ref()?;
        let c = &self.theme().colors;
        let words = &t().teams.flow;
        let kind = wait_kind(wait);
        let name = wait_name(wait);
        let live = self.run.and_then(|(run, _)| run.members.iter().find(|live| live.member_id == member.id));
        let (passed, asks, waits) = match live {
            None => (false, false, false),
            Some(live) if live.step == MemberStep::Ready => (false, kind == "you", false),
            Some(live) => (live.approved == Some(true) || live.step != MemberStep::Waiting, false, live.approved != Some(true) && live.step == MemberStep::Waiting),
        };
        let tone = if passed {
            c.reply
        } else if waits {
            c.text_muted
        } else {
            wait_tone(kind, c)
        };
        let open = self.board.ui.open.as_deref().and_then(|open| open.strip_prefix(PAUSE)) == Some(member.id.as_str());
        let icon = if passed { icons::ready() } else { wait_icon(kind) };
        let edge = if waits {
            c.line
        } else if self.run.is_some() || open {
            tone
        } else {
            tone.alpha(0.45)
        };
        let mut ring = el().key(format!("gate:{}", member.id)).size(RING, RING).center().radius(RING / 2.0).fill(c.nav).border(1.0, edge);
        if !waits {
            ring = ring.child(el().absolute(0.0, 0.0).size(RING, RING).radius(RING / 2.0).fill(tone.alpha(0.16)).inert());
        }
        // links stop short of it
        let halo = if open {
            c.accent.alpha(0.55)
        } else if asks {
            tone.alpha(0.22)
        } else {
            c.canvas
        };
        ring = ring.box_shadow(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 3.0, color: halo, inset: false }).child(icons::sized(icon, 14.0).color(tone));
        if waits {
            ring = ring.opacity(0.55);
        }
        if self.manages {
            let (key, id) = (self.board.id().to_owned(), member.id.clone());
            ring = ring
                .role("button")
                .label((words.pause_of)(&name))
                .help(words.pause_edit)
                .focusable(true)
                .press_on_return()
                .cursor(Cursor::Pointer)
                .hover_scale(1.08)
                .on_press(move |app: &mut Snowkite, _: &mut Tx| super::open(app, &key, Some(format!("{PAUSE}{id}"))));
            ring = kit::ring(ring, self.theme());
        } else {
            ring = ring.help(name.clone()).a11y_hidden();
        }
        let [x, y] = if spec.gate { if self.sideways { [0.0, spec.height / 2.0] } else { [NODE_WIDTH / 2.0, 0.0] } } else { self.on_link(member, 0.55)? };
        let mut all = el().key("gate").absolute(0.0, 0.0).size(0.0, 0.0);
        if spec.gate {
            let line = el().fill(c.text_faint).a11y_hidden();
            all = all.child(if self.sideways { line.absolute(x, y - 0.75).size(46.0, 1.5) } else { line.absolute(x - 0.75, y).size(1.5, 36.0) });
        }
        all = all.child(ring.absolute(x - RING / 2.0, y - RING / 2.0));
        if !asks {
            let color = if passed || waits { c.text_muted } else { wait_tone(kind, c) };
            let words = text(name).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM).lh(13.75)).color(color).max_lines(2);
            // a column, so that the name is measured against its width and wraps
            let name = col().key(format!("wait:{}", member.id)).a11y_hidden().inert();
            all = all.child(if self.sideways {
                let name = name.max_w(88.0).items_center().child(words);
                row().absolute(x - 44.0, y + RING / 2.0 + 5.0).size(88.0, 28.0).justify_center().items_start().child(name)
            } else {
                let name = name.max_w(160.0).px(4.0).radius(sizes::RADIUS_XS).fill(c.canvas).child(words);
                col().absolute(x + RING / 2.0 + 4.0, y - 14.0).size(160.0, 28.0).justify_center().items_start().child(name)
            });
        }
        Some(all)
    }

    /// A point of the one link that leads to this step, from the corner of its node.
    fn on_link(&self, member: &TeamMember, at: f32) -> Option<[f32; 2]> {
        let from = member.after.first().map_or(START, String::as_str);
        self.point(&format!("{from}>{}", member.id), at, &member.id)
    }

    fn point(&self, link: &str, at: f32, node: &str) -> Option<[f32; 2]> {
        let canvas = &self.board.canvas;
        let edge = canvas.edge(&link.into())?;
        let (from, to) = (canvas.port_world_position(&edge.from)?, canvas.port_world_position(&edge.to)?);
        let (out, into) = if self.sideways { (graph::Side::Right, graph::Side::Left) } else { (graph::Side::Bottom, graph::Side::Top) };
        let (one, two) = graph::controls(from, out, to, into);
        let [x, y] = rune_kit::headless::node_graph::eval_cubic(from, one, two, to, at);
        let [left, top] = canvas.node(&node.into())?.position;
        Some([x - left, y - top])
    }

    /// The buttons that put a step on each link to this card: faint, lit with their link. Drawn with the card.
    pub fn inserts(&self, id: &str) -> Vec<El> {
        if !self.manages || self.run.is_some() || id == GHOST || id == ADD {
            return Vec::new();
        }
        let gated = self.shape.member(id).is_some_and(|own| graph::gate_on_link(&self.shape.members, own));
        let links = self.board.canvas.edges().iter().filter(|edge| edge.to.node.as_str() == id && !edge.id.as_str().starts_with("ko:"));
        let links = links.filter(|edge| inviter_of(edge.from.node.as_str()).is_none() && inviter_of(id).is_none());
        // out of the way of a wait until its link is lit
        let links = links.filter(|edge| self.board.ui.hovered.as_deref() == Some(edge.id.as_str()) || (self.board.ui.over && !gated));
        links.filter_map(|edge| self.insert(edge.id.as_str(), edge.from.node.as_str(), id, if gated { 0.2 } else { 0.5 })).collect()
    }

    fn insert(&self, link: &str, from: &str, id: &str, at: f32) -> Option<El> {
        let [x, y] = self.point(link, at, id)?;
        let words = t().teams.flow.insert;
        let (key, held, of) = (self.board.id().to_owned(), self.board.id().to_owned(), link.to_owned());
        let at = AddAt::between(from, id);
        let button = self.add_button(words, self.board.ui.hovered.as_deref() == Some(link)).key(format!("insert:{link}")).absolute(x - 11.0, y - 11.0);
        let button = button.on_hover_change(move |app: &mut Snowkite, on, _: &mut Tx| {
            super::on(app, &held, |board, _| {
                if on {
                    board.ui.hovered = Some(of.clone());
                }
                board.holds_link(on);
            });
        });
        Some(button.on_press(move |app: &mut Snowkite, tx: &mut Tx| super::start_adding(app, &key, Some(at.clone()), tx)))
    }

    /// The button at the left of a step, to add one that works at the same time.
    fn beside(&self, member: &TeamMember, spec: &Spec, [left, top]: [f32; 2]) -> Option<El> {
        if !self.manages || self.run.is_some() || member.recruited_by.is_some() || self.sideways || !self.board.ui.over {
            return None;
        }
        let (key, at) = (self.board.id().to_owned(), AddAt::beside(&member.id));
        let button = self.add_button(t().teams.page.beside, false).key(format!("beside:{}", member.id)).absolute(left - 30.0, top + spec.height / 2.0 - 11.0);
        Some(button.on_press(move |app: &mut Snowkite, tx: &mut Tx| super::start_adding(app, &key, Some(at.clone()), tx)))
    }

    fn add_button(&self, words: &'static str, lit: bool) -> El {
        let c = &self.theme().colors;
        let round = el().size(22.0, 22.0).center().radius(11.0).fill(c.accent).child(icons::sized(icons::plus(), 13.0).color(c.accent_text));
        let round = if lit { round } else { round.group_opacity(0.28, 1.0) };
        let button = el().size(22.0, 22.0).radius(11.0).hover_group().cursor(Cursor::Pointer).paint_order(3).child(round);
        kit::ring(button.role("button").label(words).help(words).focusable(true).press_on_return(), self.theme())
    }

    /// The lights that run to this card in a run, drawn with it.
    pub fn lights(&self, id: &str, state: &State, reduced: bool) -> Vec<El> {
        if self.run.is_none() {
            return Vec::new();
        }
        let beam = live::beam(self.theme().colors.working, self.theme());
        let links = self.board.canvas.edges().iter().filter(|edge| edge.to.node.as_str() == id && !edge.id.as_str().starts_with("ko:"));
        let links = links.filter(|edge| self.board.runs(state, self.shape, edge.from.node.as_str(), id));
        let line = |edge: &rune_kit::headless::node_graph::GraphEdge| (0..=28_u8).map(|step| self.point(edge.id.as_str(), f32::from(step) / 28.0, id)).collect::<Option<Vec<_>>>();
        links.filter_map(|edge| live::light(&line(edge)?, beam, self.sideways, false, reduced)).collect()
    }

    /// The way back of the KO of this step, beside the cards: lit while it is its last word.
    pub fn backs(&self, id: &str, specs: &[Spec], reduced: bool) -> Vec<El> {
        let Some(own) = self.shape.member(id).filter(|_| !self.sideways) else { return Vec::new() };
        let (back, _) = graph::sends_to(&self.shape.members, &own.id);
        let run = self.run.map(|(run, _)| run);
        let judge = run.and_then(|run| run.members.iter().find(|live| live.member_id == id));
        let refused = judge.is_some_and(is_ko);
        let node = |id: &str| {
            let spec = specs.iter().find(|spec| spec.id == id)?;
            let [x, y] = self.board.canvas.node(&id.into())?.position;
            let [left, top] = if spec.gate { lead_in(false) } else { [0.0, 0.0] };
            Some([x + left, y + top, spec.height])
        };
        let Some([x, y, height]) = node(id) else { return Vec::new() };
        let [left, top] = self.board.canvas.node(&id.into()).map_or([0.0, 0.0], |node| node.position);
        let before = self.team.members.iter().take_while(|member| member.id != id).filter(|member| !graph::sends_to(&self.shape.members, &member.id).0.is_empty()).count();
        let level = |one: f32, other: f32| (one - other).abs() < NODE_WIDTH / 4.0;
        let drawn = back.iter().filter_map(|taker| {
            let [to_x, to_y, tall] = node(&taker.id)?;
            // one way back for those side by side: the card that gives the KO names them all
            if back.iter().filter_map(|other| node(&other.id)).any(|[x, y, _]| x > to_x && level(y, to_y)) {
                return None;
            }
            let (high, low) = (to_y.min(y), to_y.max(y));
            let between = specs.iter().filter(|spec| spec.id != LEAD).filter_map(|spec| node(&spec.id)).filter(|[_, at, _]| (high..=low).contains(at));
            let side = between.map(|[x, ..]| x + NODE_WIDTH).fold(0.0_f32.min(x), f32::max) + 36.0 + before as f32 * 16.0;
            let again =
                run.is_some_and(|run| run.members.iter().any(|live| live.member_id == taker.id && live.step == MemberStep::Started && live.return_to.as_deref() == Some(id)));
            let back = LiveBack {
                from: id.to_owned(),
                lit: refused || again,
                side: side - left,
                start: [x + NODE_WIDTH - left, y + height / 2.0 - top],
                end: [to_x + NODE_WIDTH - left, to_y + tall / 2.0 - top],
            };
            Some(live::back(&back, reduced, self.theme()))
        });
        drawn.flatten().collect()
    }
}

fn small_round(icon: El, c: &Colors) -> El {
    el().size(24.0, 24.0)
        .center()
        .radius(12.0)
        .fill(c.node)
        .border(1.0, c.line)
        .shadow(1.0, 4.0, c.shade_2)
        .hover_fill(c.accent)
        .cursor(Cursor::Pointer)
        .child(icons::sized(icon, 12.0).color(c.text_secondary))
}

fn dot(color: Color, hovered: Option<Color>, c: &Colors) -> El {
    let dot = el().size(DOT + 4.0, DOT + 4.0).radius((DOT + 4.0) / 2.0).fill(color).border(2.0, c.canvas);
    match hovered {
        Some(hovered) => dot.group_fill(hovered),
        None => dot,
    }
}

/// A card's edge, and what says it is chosen.
fn lit(ground: El, chosen: bool, c: &Colors) -> El {
    if chosen {
        let halo = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 3.0, color: c.accent.alpha(0.12), inset: false };
        ground.border(1.0, c.accent.alpha(0.7)).box_shadow(halo)
    } else {
        ground.border(1.0, c.tint_2)
    }
}

fn rainbow(c: &Colors) -> El {
    let turn = [c.working, c.reply, c.permission, c.error, c.peer, c.accent, c.working];
    let stops: Vec<(f32, Color)> = turn.iter().enumerate().map(|(at, color)| (at as f32 / 6.0, *color)).collect();
    fibre(&stops, 1.5, sizes::RADIUS_MD, 3.6)
}

fn ink(status: &Standing, c: &Colors) -> Color {
    match status.tone {
        _ if status.paused => c.idle,
        Tone::Held | Tone::Ko => c.error,
        Tone::Ok => c.reply,
        Tone::Ask => c.permission,
        Tone::Work => c.working,
        Tone::Wait => c.peer,
    }
}

fn status_icon(status: Standing, c: &Colors) -> El {
    let color = ink(&status, c);
    icons::sized(status.icon, 16.0).color(color).help(status.title)
}

/// A model's name in its colour. `small`: on a card.
pub fn model_badge(model: &str, small: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let label = if model.is_empty() { t().teams.pipes.model_default } else { model_name(model) };
    let color = match model {
        "opus" => Some(c.peer),
        "sonnet" => Some(c.working),
        "haiku" => Some(c.reply),
        "fable" => Some(c.accent),
        _ => None,
    };
    badge(label, color.map(|color| (color, 0.16)), small, c)
}

/// `tone`: its colour, and how much of it is under the words.
fn badge(label: &str, tone: Option<(Color, f32)>, small: bool, c: &Colors) -> El {
    let (font, pad) = if small { (TINY.lh(18.0), 6.0) } else { (LINE, 8.0) };
    let plain = if small { (c.tint_2, c.text_secondary) } else { (c.canvas, c.text_muted) };
    let (ground, ink) = tone.map_or(plain, |(color, share)| (color.alpha(share), color));
    row()
        .px(pad)
        .radius(sizes::RADIUS_SM)
        .fill(ground)
        .shrink()
        .min_w(0.0)
        .child(text(label.to_owned()).key("words").font(font).color(ink).truncate())
        .help_when_descendant_truncated("words", label.to_owned(), None)
}

/// A member on another agent: the agent, then its model when one is chosen.
fn provider_badge(app: &Snowkite, provider: &str, model: &str) -> El {
    let c = &app.look.theme.colors;
    let name = agent_name(provider, app.state.store.preferences());
    let color = match snowkite_core::rules::providers::base_of(provider).as_str() {
        "codex" => c.codex,
        "gemini" => c.gemini,
        "kimi" => c.kimi,
        "opencode" => c.opencode,
        _ => c.custom_agent,
    };
    badge(&if model.is_empty() { name } else { format!("{name} · {model}") }, Some((color, 0.12)), true, c)
}
