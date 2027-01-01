//! One canvas: a pipeline being edited or a run being shown, where its cards are, and what the hand and the keys do to
//! it. Rune pans, zooms, routes the links and takes most keys; a card is moved here, so that a click on it is told from a
//! drag and a wheel turned in the middle of one leaves the card under the pointer.

use std::collections::{BTreeMap, HashMap};

use rune::{Color, Drag, LiveShape, Path, Phase, Tx};
use rune_kit::headless::node_graph::{
    ChangePhase, EdgeStroke, GraphEdge, GraphEdgeId, GraphNode, GraphNodeId, NodeGraphChange, NodeGraphPhase, NodeGraphState, PortEndpoint, PortSide, PortSpec, ViewportSnapshot,
};
use rune_kit::headless::zoom_pan::ZoomPanView;
use snowkite_core::protocol::{MemberStep, TeamInput, TeamRun, TeamRunMember, Verdict};
use snowkite_core::state::State;
use snowkite_core::state::teams::edit;
use snowkite_core::state::teams::graph::{self, LEAD, NODE_HEIGHT, NODE_WIDTH, Refusal, START, Side, Spots};
use snowkite_core::words::t;

use super::cards::{self, Spec};
use super::draft::{AddAt, Draft, dropped, unlink};
use super::fields::Text;
use crate::kit::Typing;
use crate::theme::Colors;

pub const GRID: f32 = 20.0;
/// No dot of the ground this near a card: one on its corner made it look square.
pub const CLEAR: f32 = 7.0;
/// Dots closer than this on the screen are one in two.
const TIGHT: f32 = 10.0;
/// How near a card's input dot a link dropped beside it still takes it.
const REACH: f32 = 28.0;
/// Less than this is a click.
const CLICK: f32 = 3.0;
/// In seconds: how long why a link was refused stays said, and how long a link stays lit once the pointer left it.
const REFUSED: f64 = 5.0;
const LEAVES: f64 = 0.16;

/// The two cards of the page that are neither a step, the lead nor the launch: the place of the first step, and the one
/// a step being added will take.
pub const ADD: &str = "add";
pub const GHOST: &str = "ghost";
/// The panel of a wait is open: this, then the id of its step.
pub const PAUSE: &str = "pause:";

/// A link being pulled from a handle.
pub struct Pull {
    pub from: String,
    pub ko: bool,
    /// the handle it left, in the graph
    pub origin: [f32; 2],
    /// where the handle and the pointer are on the pane: the graph moves under the pointer when it pans or zooms
    grab: [f32; 2],
    pub pointer: [f32; 2],
    moved: bool,
}

/// Cards in hand: where each was, and where the pointer took them, in the graph.
struct Carry {
    from: Vec<(String, [f32; 2])>,
    /// the point of the graph under the pointer when it took them
    grab: [f32; 2],
    /// the pointer on the pane, then and now: the graph moves under it when it pans or zooms
    pressed: [f32; 2],
    pointer: [f32; 2],
    moved: bool,
    adds: bool,
}

/// What a menu was asked on.
#[derive(Debug, Clone, PartialEq)]
pub enum Aim {
    Step(String),
    Wait(String),
    Link { id: String, from: String, to: String },
}

/// What is open and typed around the canvas.
#[derive(Default)]
pub struct Ui {
    pub open: Option<String>,
    pub adding: Option<AddAt>,
    /// the panel shows how the step runs, not what it does
    pub running: bool,
    /// the role, the folder and the rules are unfolded, or folded, by hand
    pub more: Option<bool>,
    /// a KO is to be sent back, and no step is picked yet
    pub sending: bool,
    /// the rows of the KO links: one moved to another step keeps its own
    pub order: Vec<String>,
    /// the list open, by its key
    pub select: Option<String>,
    pub texts: BTreeMap<Text, Typing>,
    pub refused: Option<(Refusal, f64)>,
    pub aimed: Option<Aim>,
    pub hovered: Option<String>,
    /// the pointer is over the canvas
    pub over: bool,
    leaving: Option<f64>,
}

#[derive(Default)]
pub struct Board {
    pub draft: Option<Draft>,
    /// the run shown, when it is not an editor
    pub run: Option<String>,
    /// a run always in a column
    pub upright: bool,
    /// what a step added here works on, none for Claude
    pub canvas: NodeGraphState,
    /// the dots of the ground, which follow the camera without a new view
    pub ground_dots: LiveShape,
    /// how far before its card a node drawn begins, for those with a wait
    waits: HashMap<String, [f32; 2]>,
    /// the pane on the window
    pub rect: Option<[f32; 4]>,
    pub window: Option<String>,
    pub mounted: bool,
    placed: bool,
    /// what is drawn is behind: it waits for the pointer to let go
    pub stale: bool,
    pub pull: Option<Pull>,
    carry: Option<Carry>,
    /// the camera a drag of the ground began with
    ground: Option<ViewportSnapshot>,
    /// the camera what follows the pointer was last drawn with
    drawn: [f32; 3],
    pub ui: Ui,
}

fn new_canvas() -> NodeGraphState {
    let mut canvas = NodeGraphState::new();
    // a KO sends work back: that is a loop, and `refusal` is what says which loops are not allowed
    canvas.set_allow_cycles(true);
    canvas.set_edge_hit_tolerance(10.0);
    // the page's own curve, not Rune's
    canvas.set_edge_router(|from, from_side, to, to_side, _| {
        let (one, two) = graph::controls(from, side(from_side), to, side(to_side));
        Some(Path::new().move_to(from).cubic_to(one, two, to))
    });
    canvas
}

pub fn side(of: PortSide) -> Side {
    match of {
        PortSide::Left => Side::Left,
        PortSide::Right => Side::Right,
        PortSide::Top => Side::Top,
        PortSide::Bottom => Side::Bottom,
    }
}

/// A run's pipeline: as the run keeps it, or as it is now.
pub fn plan(state: &State, run: &TeamRun) -> TeamInput {
    let team = state.teams.pipelines().teams.iter().find(|team| team.id == run.team_id).map(|team| &team.input);
    let mut plan = team.cloned().unwrap_or_default();
    if let Some(crew) = &run.crew {
        plan.lead.clone_from(&crew.lead);
        plan.members.clone_from(&crew.members);
        plan.cwd.clone_from(&crew.cwd);
    } else if team.is_none() {
        plan.lead.name = run.lead_name.clone().unwrap_or_default();
    }
    plan.name.clone_from(&run.team_name);
    plan
}

/// Where a step being added will stand.
pub fn ghost_spot(team: &TeamInput, adding: &AddAt, heights: &HashMap<String, f32>) -> [f32; 2] {
    if let Some(spot) = adding.spot {
        return spot;
    }
    let probe = edit::new_member(team, "");
    let id = probe.id.clone();
    let shape: graph::Team = edit::shape(&edit::with_recruit_places(&adding.put(team, probe), None));
    graph::edit_spots(&shape, heights).get(&id).copied().unwrap_or_default()
}

/// Whether the work went through this link: handed in before it, and after it.
fn passed(run: &graph::Run, from: &str, to: impl Fn(&str) -> bool) -> bool {
    let handed = |member: &graph::RunMember| member.step == "done" && member.verdict.as_deref() != Some("ko");
    let mut next = run.members.iter().filter(|member| to(&member.member_id)).peekable();
    (from == START || run.member(from).is_none_or(handed)) && next.peek().is_some() && next.all(|member| member.step == "done")
}

fn round([x, y]: [f32; 2]) -> [f32; 2] {
    [(x / GRID).round() * GRID, (y / GRID).round() * GRID]
}

impl Board {
    pub fn editor(draft: Draft) -> Self {
        Self { draft: Some(draft), canvas: new_canvas(), ..Self::default() }
    }

    pub fn of_run(run: &str, upright: bool) -> Self {
        Self { run: Some(run.to_owned()), upright, canvas: new_canvas(), ..Self::default() }
    }

    /// The editor is opened again: as new, but for a draft that could not be saved.
    pub fn renew(&mut self) {
        self.canvas = new_canvas();
        (self.placed, self.pull, self.carry, self.ground, self.ui) = (false, None, None, None, Ui::default());
        if let Some(draft) = &mut self.draft {
            draft.undo = crate::kit::undo::Undo::default();
        }
    }

    pub fn run_of<'a>(&self, state: &'a State) -> Option<&'a TeamRun> {
        let id = self.run.as_deref()?;
        state.teams.pipelines().runs.iter().find(|run| run.id == id)
    }

    /// The pipeline drawn, with the cards of the agents that may come.
    pub fn team(&self, state: &State) -> Option<TeamInput> {
        match &self.draft {
            Some(draft) => Some(edit::with_recruit_places(&draft.input, None)),
            None => self.run_of(state).map(|run| {
                let team = edit::with_recruit_places(&plan(state, run), Some(run));
                if self.sideways(&edit::shape(&team)) { team } else { edit::with_recruit_groups(&team) }
            }),
        }
    }

    pub fn size(&self) -> Option<[f32; 2]> {
        self.rect.map(|[_, _, width, height]| [width, height])
    }

    /// A run lies sideways when the whole of it can still be read that way.
    pub fn sideways(&self, shape: &graph::Team) -> bool {
        let grouped = shape.members.iter().any(|member| !graph::recruits_in(&shape.members, &member.id).is_empty());
        self.run.is_some() && !self.upright && !grouped && self.size().is_none_or(|size| graph::fit_zoom(graph::bounds(&graph::flow_spots(shape)), size) >= graph::RUN_ZOOM[0])
    }

    fn spots(&self, shape: &graph::Team, specs: &[Spec], manages: bool) -> Spots {
        let heights: HashMap<String, f32> = specs.iter().map(|spec| (spec.id.clone(), spec.height)).collect();
        if self.run.is_some() {
            return if self.sideways(shape) { graph::flow_spots(shape) } else { graph::run_upright_spots(shape, &heights) };
        }
        let mut spots = graph::edit_spots(shape, &heights);
        let [x, y] = spots[START];
        spots.insert(ADD.to_owned(), [x, y + graph::START_HEIGHT + 28.0]);
        if let Some((adding, draft)) = self.ui.adding.as_ref().filter(|_| manages).zip(self.draft.as_ref()) {
            spots.insert(GHOST.to_owned(), ghost_spot(&draft.input, adding, &heights));
        }
        spots
    }

    /// Makes the canvas say what is shown, keeping its camera, its selection and the keyboard where they are. Not while
    /// the pointer holds a card or a link: that would let go of it.
    pub fn sync(&mut self, state: &State, manages: bool, c: &Colors) {
        if *self.canvas.phase() != NodeGraphPhase::Idle || self.pull.is_some() || self.carry.is_some() {
            self.stale = true;
            return;
        }
        self.stale = false;
        let Some(team) = self.team(state) else { return };
        let run = self.run_of(state);
        let shape: graph::Team = edit::shape(&team);
        let specs = cards::specs(state, &team, &shape, run, manages, self.ui.adding.as_ref());
        let sideways = self.sideways(&shape);
        let spots = self.spots(&shape, &specs, manages);

        let gone: Vec<GraphNodeId> = self.canvas.nodes().iter().filter(|node| !specs.iter().any(|spec| spec.id == node.id.as_str())).map(|node| node.id.clone()).collect();
        self.canvas.remove_nodes(&gone);
        let heights: HashMap<String, f32> = specs.iter().map(|spec| (spec.id.clone(), spec.height)).collect();
        for spec in &specs {
            let mut node = node(spec, spots.get(&spec.id).copied().unwrap_or_default(), sideways);
            if let Some([width, height]) = graph::group_size(&shape, &spots, &heights, &spec.id) {
                node = node.size(width, height);
            }
            match self.canvas.node_mut(&node.id) {
                Some(old) => *old = node,
                None => self.canvas.add_node(node),
            }
        }
        self.waits = specs.iter().filter(|spec| spec.gate).map(|spec| (spec.id.clone(), cards::lead_in(sideways))).collect();
        self.sync_links(state, &team, &shape, manages, c);
        self.canvas.sync_live_shapes();
    }

    fn sync_links(&mut self, state: &State, team: &TeamInput, shape: &graph::Team, manages: bool, c: &Colors) {
        let run = self.run_of(state);
        let mut links = Vec::new();
        // a run's own steps, not the groups drawn for some of them
        let crew = run.and_then(|run| run.crew.as_ref()).map(edit::shape::<graph::Team>);
        let one_of = |id: &str, other: &str| id == other || graph::recruits_in(&shape.members, id).iter().any(|member| member.id == other);
        for link in graph::links(shape) {
            let start = link.from == START;
            let live = run.map(snowkite_core::state::teams::runs::drawn);
            let held = live.as_ref().is_some_and(|run| !link.ko && graph::held_by_ko(crew.as_ref().unwrap_or(shape), run, &link.to).iter().any(|held| one_of(&link.from, held)));
            let at_work = !link.ko && self.runs(state, shape, &link.from, &link.to);
            let grouped = |id: &str| !graph::recruits_in(&shape.members, id).is_empty();
            let recruits = [&link.from, &link.to].into_iter().any(|id| edit::inviter_of(id).is_some() && !grouped(id));
            let passed = live.as_ref().is_some_and(|run| !link.ko && passed(run, &link.from, |id| one_of(&link.to, id)));
            let (color, dash): (_, &[f32]) = if held {
                (Some(c.error), &[5.0, 4.0])
            } else if link.ko {
                (Some(c.error.alpha(0.8)), &[6.0, 4.0])
            } else if at_work {
                (Some(c.working.alpha(0.55)), &[])
            } else if passed {
                (Some(c.reply.alpha(0.55)), &[])
            } else {
                (None, if start || recruits { &[4.0, 4.0] } else { &[] })
            };
            links.push((link.id(), link.from.clone(), link.to.clone(), link.ko, color, dash, manages && !start && !recruits, link_name(team, &link.from, &link.to, link.ko)));
        }
        let words = &t().teams;
        if manages && team.members.is_empty() && self.ui.adding.is_none() {
            links.push((format!("{START}>{ADD}"), START.to_owned(), ADD.to_owned(), false, None, &[4.0, 4.0], false, words.flow.first_agent.to_owned()));
        }
        if let Some(adding) = self.ui.adding.as_ref().filter(|_| manages) {
            let beside = adding.beside.as_ref().and_then(|beside| team.members.iter().find(|member| member.id == *beside)).and_then(|member| member.after.first());
            let from = beside.or(adding.from.as_ref()).map_or(START, String::as_str);
            let card = team.members.iter().map(|member| member.id.as_str()).find(|id| edit::inviter_of(id) == Some(from));
            let from = card.unwrap_or(from);
            links.push((format!("{from}>{GHOST}"), from.to_owned(), GHOST.to_owned(), false, Some(c.accent), &[5.0, 4.0], false, words.pipes.add.ghost.to_owned()));
        }
        let gone: Vec<GraphEdgeId> = self.canvas.edges().iter().filter(|edge| !links.iter().any(|link| link.0 == edge.id.as_str())).map(|edge| edge.id.clone()).collect();
        self.canvas.remove_edges(&gone);
        for (id, from, to, ko, color, dash, selectable, name) in links {
            let out = if ko { "ko" } else { "ok" };
            let mut edge = GraphEdge::new(id.as_str(), PortEndpoint::new(from.as_str(), out), PortEndpoint::new(to.as_str(), "in")).label(name).selectable(selectable);
            if let Some(color) = color {
                edge = edge.color(color);
            }
            self.canvas.add_edge(edge);
            self.canvas.set_edge_stroke(id.as_str(), EdgeStroke::new().with_dash(dash.iter().copied()));
        }
    }

    /// Whether a light runs on this link of a run: what it leads to just took over.
    pub fn runs(&self, state: &State, shape: &graph::Team, from: &str, to: &str) -> bool {
        let Some(run) = self.run_of(state) else { return false };
        let of = |id: &str| run.members.iter().find(|member| member.member_id == id);
        let handed = |member: &TeamRunMember| member.step == MemberStep::Done && member.verdict != Some(Verdict::Ko);
        let recruits = graph::recruits_in(&shape.members, to);
        let next = of(to).into_iter().chain(recruits.iter().filter_map(|member| of(&member.id)));
        let asks = |member: &TeamRunMember| cards::asks_user(&plan(state, run), member);
        (from == START || of(from).is_none_or(handed)) && next.into_iter().any(|member| member.step == MemberStep::Started || asks(member))
    }

    fn look_at(&mut self, zoom: f32, pan: [f32; 2], tx: &mut Tx) {
        self.canvas.restore_viewport(ViewportSnapshot { view: ZoomPanView::Held { scale: zoom, pan } }, tx);
        self.canvas.sync_live_shapes();
    }

    /// Shows the whole of it as the page first does.
    pub fn frame(&mut self, state: &State, manages: bool, tx: &mut Tx) {
        let (Some(size), Some(team)) = (self.size(), self.team(state)) else { return };
        let shape: graph::Team = edit::shape(&team);
        let run = self.run_of(state);
        let specs = cards::specs(state, &team, &shape, run, manages, self.ui.adding.as_ref());
        let bounds = graph::bounds(&self.spots(&shape, &specs, manages));
        let view = if run.is_some() { graph::run_view(bounds, size) } else { graph::edit_view(bounds, size) };
        // Rune keeps the view as how far the middle of its content is from the middle of the pane
        self.look_at(view.zoom, [view.x - size[0] / 2.0 + view.zoom / 2.0, view.y - size[1] / 2.0 + view.zoom / 2.0], tx);
        self.placed = true;
    }

    /// The step being added comes to the middle.
    pub fn center_ghost(&mut self, tx: &mut Tx) {
        let Some([x, y]) = self.canvas.node(&GHOST.into()).map(|node| node.position) else { return };
        let zoom = self.canvas.scale();
        self.look_at(zoom, [(0.5 - x - NODE_WIDTH / 2.0) * zoom, (0.5 - y - NODE_HEIGHT / 2.0) * zoom], tx);
    }

    /// The pane is here, this large.
    pub fn laid_out(&mut self, rect: [f32; 4], state: &State, manages: bool, c: &Colors, tx: &mut Tx) {
        let before = self.size();
        self.rect = Some(rect);
        if before == self.size() && self.placed {
            return;
        }
        // a run lies as its panel allows; the pipeline being edited stays where the user left it, about the middle
        if self.run.is_some() || !self.placed {
            self.sync(state, manages, c);
            self.frame(state, manages, tx);
        }
    }

    pub fn zoom(&mut self, factor: f32, tx: &mut Tx) {
        self.canvas.camera_mut().zoom_by(factor, tx);
        self.canvas.sync_live_shapes();
    }

    /// Opens the panel of a card, of a wait, or none.
    pub fn show(&mut self, id: Option<String>) {
        if self.ui.open != id {
            let ui = std::mem::take(&mut self.ui);
            // what was typed and unfolded was the other one's
            self.ui = Ui { adding: ui.adding, refused: ui.refused, aimed: ui.aimed, hovered: ui.hovered, over: ui.over, leaving: ui.leaving, ..Ui::default() };
        }
        if id.is_some() {
            self.ui.adding = None;
        }
        self.ui.open = id;
    }

    /// Closes the panel of a step that is no longer there.
    pub fn forget_gone(&mut self) {
        let Some(open) = self.ui.open.as_deref().map(|open| open.strip_prefix(PAUSE).unwrap_or(open)) else { return };
        if open != LEAD && !self.draft.as_ref().is_some_and(|draft| draft.input.members.iter().any(|member| member.id == open)) {
            self.show(None);
        }
    }

    pub fn add(&mut self, at: Option<AddAt>) {
        if at.is_some() {
            self.show(None);
        }
        self.ui.texts.remove(&Text::Search);
        self.ui.adding = at;
        self.ui.hovered = None;
    }

    /// The step a link dropped here goes to: the one whose input dot is near, else the card under the pointer.
    fn under(&self, [x, y]: [f32; 2]) -> Option<String> {
        let near = self.canvas.nodes().iter().filter_map(|node| {
            let [px, py] = self.canvas.port_world_position(&PortEndpoint::new(node.id.clone(), "in"))?;
            let far = (px - x).hypot(py - y);
            (far <= REACH).then_some((far, node))
        });
        let near = near.min_by(|one, other| one.0.total_cmp(&other.0)).map(|(_, node)| node);
        let inside = || {
            self.canvas.nodes().iter().find(|node| {
                let [left, top] = node.position;
                (left..left + node.size[0]).contains(&x) && (top..top + node.size[1]).contains(&y)
            })
        };
        near.or_else(inside).map(|node| node.id.as_str().to_owned()).filter(|id| id != ADD && id != GHOST)
    }

    /// What moves the graph on the pane: where its origin is, and the zoom.
    fn camera(&self) -> [f32; 3] {
        let [x, y] = self.canvas.world_to_screen([0.0, 0.0]);
        [x, y, self.canvas.scale()]
    }

    /// Where the dots of the ground are on the pane.
    pub fn dots(&self) -> Vec<[f32; 2]> {
        let Some([width, height]) = self.size() else { return vec![] };
        let [left, top, zoom] = self.camera();
        let mut step = GRID;
        while step * zoom < TIGHT {
            step *= 2.0;
        }
        let card = |node: &GraphNode| {
            let [x, y] = self.waits.get(node.id.as_str()).copied().unwrap_or_default();
            [node.position[0] + x, node.position[1] + y, node.size[0] - x, node.size[1] - y]
        };
        let cards: Vec<[f32; 4]> = self.canvas.nodes().iter().map(card).collect();
        let along = |origin: f32, room: f32| ((-origin / zoom / step).ceil() as i32..=((room - origin) / zoom / step).floor() as i32).map(move |at| at as f32 * step);
        let near = |x: f32, y: f32| cards.iter().any(|[left, top, width, height]| x > left - CLEAR && x < left + width + CLEAR && y > top - CLEAR && y < top + height + CLEAR);
        along(top, height).flat_map(|y| along(left, width).map(move |x| [x, y])).filter(|[x, y]| !near(*x, *y)).map(|[x, y]| [left + x * zoom, top + y * zoom]).collect()
    }

    pub fn sync_dots(&self, ink: Color) {
        let size = (1.5 * self.canvas.scale().sqrt()).clamp(1.25, 2.5);
        self.ground_dots.update(|shape| self.dots().into_iter().fold(shape, |shape, [x, y]| shape.rounded_rect([x - size / 2.0, y - size / 2.0, size, size], size / 2.0, ink)));
    }

    /// Links two steps, or keeps why not. The pipeline with the link.
    pub fn link(&mut self, from: &str, to: &str, ko: bool, tx: &mut Tx) -> Option<TeamInput> {
        let team = &self.draft.as_ref()?.input;
        match edit::link_refusal(team, from, to, ko) {
            Some(why) => {
                self.ui.refused = Some((why, tx.clock() + REFUSED));
                tx.wake_at(tx.clock() + REFUSED);
                None
            }
            None => if ko { edit::link_ko(team, from, to) } else { edit::link_after(team, from, to) }.filter(|next| next != team),
        }
    }

    pub fn pulled(&mut self, id: &str, ko: bool, drag: &Drag, tx: &mut Tx) -> Did {
        match drag.phase {
            Phase::Down => {
                if let Some(origin) = self.canvas.port_world_position(&PortEndpoint::new(id, if ko { "ko" } else { "ok" })) {
                    self.ui.refused = None;
                    let grab = self.canvas.world_to_screen(origin);
                    self.drawn = self.camera();
                    self.pull = Some(Pull { from: id.to_owned(), ko, origin, grab, pointer: grab, moved: false });
                }
            }
            Phase::Move => {
                if let Some(pull) = &mut self.pull {
                    pull.moved |= drag.dx.hypot(drag.dy) >= CLICK;
                    pull.pointer = [pull.grab[0] + drag.dx, pull.grab[1] + drag.dy];
                }
            }
            Phase::Up => {
                let Some(pull) = self.pull.take() else { return Did::Nothing };
                if drag.cancelled() {
                    return Did::Nothing;
                }
                if !pull.moved {
                    return if id == START { Did::Nothing } else { Did::Open { id: id.to_owned(), ko } };
                }
                let at = self.canvas.screen_to_world(pull.pointer);
                return match self.under(at) {
                    Some(over) if over == pull.from => Did::Nothing,
                    Some(over) => self.link(&pull.from, &over, pull.ko, tx).map_or(Did::Nothing, |team| Did::Changed(Box::new(team))),
                    None => {
                        let Some(draft) = &self.draft else { return Did::Nothing };
                        let (team, id) = dropped(&draft.input, &pull.from, pull.ko, at);
                        Did::Added(Box::new(team), id)
                    }
                };
            }
        }
        Did::Nothing
    }

    /// A card pressed, moved and let go. A click opens it; `moves`: it can be carried.
    pub fn carried(&mut self, id: &str, moves: bool, drag: &Drag, tx: &mut Tx) -> Did {
        let mods = drag.press_mods();
        let adds = mods.shift || mods.cmd || mods.ctrl;
        match drag.phase {
            Phase::Down => {
                let node: GraphNodeId = id.into();
                tx.focus(rune_kit::headless::node_graph::node_el_key(&self.key(), &node), false);
                if id != START && (adds || !self.canvas.is_node_selected(&node)) {
                    self.canvas.select_node(&node, adds);
                }
                let along = |each: &str| each == id || (id != START && self.canvas.is_node_selected(&each.into()));
                let from = self.canvas.nodes().iter().filter(|each| moves && along(each.id.as_str())).map(|each| (each.id.as_str().to_owned(), each.position)).collect();
                let [x, y] = self.canvas.node(&node).map_or([0.0, 0.0], |node| node.position);
                let grab = [x + drag.start_x, y + drag.start_y];
                let pressed = self.canvas.world_to_screen(grab);
                self.drawn = self.camera();
                self.carry = Some(Carry { from, grab, pressed, pointer: pressed, moved: false, adds });
            }
            Phase::Move => {
                if let Some(carry) = &mut self.carry {
                    carry.moved |= drag.dx.hypot(drag.dy) >= CLICK;
                    carry.pointer = [carry.pressed[0] + drag.dx, carry.pressed[1] + drag.dy];
                }
                self.carry_on();
            }
            Phase::Up => {
                let Some(carry) = self.carry.take() else { return Did::Nothing };
                if drag.cancelled() || !carry.moved || carry.from.is_empty() {
                    self.put_back(&carry.from);
                    let clicked = !drag.cancelled() && !carry.moved && !carry.adds;
                    return if clicked { Did::Open { id: id.to_owned(), ko: false } } else { Did::Nothing };
                }
                let moved: Vec<(String, [f32; 2])> = carry.from.iter().filter_map(|(id, _)| Some((id.clone(), self.canvas.node(&id.as_str().into())?.position))).collect();
                return self.put(&moved).map_or(Did::Nothing, |team| Did::Changed(Box::new(team)));
            }
        }
        Did::Nothing
    }

    /// The cards in hand go under the pointer.
    fn carry_on(&mut self) {
        let Some(carry) = self.carry.as_ref().filter(|carry| carry.moved && !carry.from.is_empty()) else { return };
        let at = self.canvas.screen_to_world(carry.pointer);
        let travel = [at[0] - carry.grab[0], at[1] - carry.grab[1]];
        let from = carry.from.clone();
        let lead_in = self.lead_ins();
        for (id, [x, y]) in from {
            let [left, top] = lead_in.get(&id).copied().unwrap_or_default();
            // it lands on the grid, the card and not the wait before it
            let [x, y] = round([x + left + travel[0], y + top + travel[1]]);
            if let Some(node) = self.canvas.node_mut(&id.as_str().into()) {
                node.position = [x - left, y - top];
            }
        }
        self.canvas.sync_live_shapes();
    }

    fn put_back(&mut self, from: &[(String, [f32; 2])]) {
        for (id, position) in from {
            if let Some(node) = self.canvas.node_mut(&id.as_str().into()) {
                node.position = *position;
            }
        }
        self.canvas.sync_live_shapes();
    }

    /// How far before its card each node begins.
    fn lead_ins(&self) -> HashMap<String, [f32; 2]> {
        let Some(draft) = &self.draft else { return HashMap::new() };
        let shape: graph::Team = edit::shape(&draft.input);
        let gated = |member: &&graph::Member| member.wait.is_some() && !graph::gate_on_link(&shape.members, member);
        shape.members.iter().filter(gated).map(|member| (member.id.clone(), cards::lead_in(false))).collect()
    }

    /// The pipeline with these nodes where they are now.
    fn put(&self, moved: &[(String, [f32; 2])]) -> Option<TeamInput> {
        let team = &self.draft.as_ref()?.input;
        let lead_in = self.lead_ins();
        let next = moved.iter().fold(team.clone(), |team, (id, [x, y])| {
            let [left, top] = lead_in.get(id).copied().unwrap_or_default();
            edit::place_upright(&team, id, super::draft::spot([x + left, y + top]))
        });
        (next != *team).then_some(next)
    }

    /// The arrows: the cards selected, else the one that has the keyboard, by a step of the grid.
    pub fn nudged(&mut self, focused: Option<&str>, by: [f32; 2]) -> Option<TeamInput> {
        let mut ids: Vec<String> = self.canvas.selected_nodes().iter().map(|id| id.as_str().to_owned()).collect();
        if ids.is_empty() {
            ids.extend(focused.map(str::to_owned));
        }
        let lead_in = self.lead_ins();
        let moved: Vec<(String, [f32; 2])> = ids
            .into_iter()
            .filter(|id| id != ADD && id != GHOST)
            .filter_map(|id| {
                let [x, y] = self.canvas.node(&id.as_str().into())?.position;
                let [left, top] = lead_in.get(&id).copied().unwrap_or_default();
                let [x, y] = round([x + left + by[0], y + top + by[1]]);
                Some((id, [x - left, y - top]))
            })
            .collect();
        self.put(&moved)
    }

    /// The ground pressed: a click on it closes what is open. Rune fits the whole of it at a double click, the page
    /// does not.
    pub fn grounded(&mut self, drag: &Drag, tx: &mut Tx) -> bool {
        match drag.phase {
            Phase::Down => self.ground = Some(self.canvas.viewport_snapshot()),
            Phase::Move => {}
            Phase::Up => {
                let before = self.ground.take();
                if drag.cancelled() || drag.dx.hypot(drag.dy) >= CLICK {
                    return false;
                }
                if let Some(before) = before.filter(|_| drag.clicks == 2) {
                    self.canvas.restore_viewport(before, tx);
                    self.canvas.sync_live_shapes();
                }
                let at = self.canvas.screen_to_world([drag.start_x, drag.start_y]);
                return self.canvas.hit_test_edge(at).is_none();
            }
        }
        false
    }

    /// What Rune changed by itself. The pipeline to keep, if any.
    pub fn changed_on_canvas(&mut self, change: NodeGraphChange, tx: &mut Tx) -> Option<TeamInput> {
        let team = self.draft.as_ref()?.input.clone();
        let next = match change {
            NodeGraphChange::MoveNodes { phase: ChangePhase::Commit, moves } => {
                self.put(&moves.iter().map(|moved| (moved.id.as_str().to_owned(), moved.to)).collect::<Vec<_>>())?
            }
            NodeGraphChange::RemoveEdges { ids } => unlink(&team, ids.iter().map(GraphEdgeId::as_str).filter(|id| !id.starts_with("start>"))),
            NodeGraphChange::RemoveNodes { ids, .. } => {
                let ids: Vec<&str> = ids.iter().map(GraphNodeId::as_str).filter(|id| *id != LEAD && *id != START).collect();
                if self.ui.open.as_deref().is_some_and(|open| ids.iter().any(|id| open.strip_prefix(PAUSE).unwrap_or(open) == *id)) {
                    self.show(None);
                }
                ids.iter().fold(team.clone(), |team, id| edit::without_member(&team, id))
            }
            // by the keys, on Rune's own ports
            NodeGraphChange::Connect { edge } => self.link(edge.from.node.as_str(), edge.to.node.as_str(), edge.from.port.as_str() == "ko", tx).unwrap_or_else(|| team.clone()),
            _ => return None,
        };
        // Rune has changed the canvas already: what is not taken goes back as it was
        self.stale |= next == team;
        (next != team).then_some(next)
    }

    /// What is under the pointer, for a menu; `keys`: those of the elements there, topmost first.
    pub fn aim(&mut self, keys: &[String], at: [f32; 2]) {
        let node = format!("{}:node:", self.key());
        let own = |start: &str| keys.iter().find_map(|key| key.strip_prefix(start)).map(str::to_owned);
        self.ui.aimed = if let Some(id) = own("gate:") {
            Some(Aim::Wait(id))
        } else if let Some(id) = own(&node).filter(|id| ![START, ADD, GHOST].contains(&id.as_str())) {
            Some(Aim::Step(edit::inviter_of(&id).map_or(id.clone(), str::to_owned)))
        } else {
            let [left, top, ..] = self.rect.unwrap_or_default();
            let link = self.canvas.hit_test_edge(self.canvas.screen_to_world([at[0] - left, at[1] - top]));
            link.and_then(|id| self.aim_link(id.as_str()))
        };
    }

    pub fn aim_link(&self, id: &str) -> Option<Aim> {
        let edge = self.canvas.edge(&id.into()).filter(|edge| edge.selectable)?;
        Some(Aim::Link { id: id.to_owned(), from: edge.from.node.as_str().to_owned(), to: edge.to.node.as_str().to_owned() })
    }

    /// Follows the pointer from frame to frame: true when something is to be drawn again.
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        if self.ui.refused.is_some_and(|(_, until)| now >= until) {
            self.ui.refused = None;
            changed = true;
        }
        let camera = self.camera();
        // a pan by the wheel moves the graph without building it again
        if (self.pull.is_some() || self.carry.is_some()) && self.drawn != camera {
            self.drawn = camera;
            self.carry_on();
            changed = true;
        }
        if self.draft.is_none() {
            return changed;
        }
        match self.canvas.hovered_edge().filter(|id| {
            self.canvas.edge(id).is_some_and(|edge| edge.selectable || edge.from.node.as_str() == START) && !id.as_str().ends_with(ADD) && !id.as_str().ends_with(GHOST)
        }) {
            Some(id) => {
                self.ui.leaving = None;
                if self.ui.hovered.as_deref() != Some(id.as_str()) {
                    self.ui.hovered = Some(id.as_str().to_owned());
                    changed = true;
                }
            }
            None if self.ui.hovered.is_some() => match self.ui.leaving {
                // the pointer is on the button of the link
                Some(until) if until.is_infinite() => {}
                Some(until) if now >= until => {
                    (self.ui.hovered, self.ui.leaving) = (None, None);
                    changed = true;
                }
                Some(_) => {}
                None => {
                    self.ui.leaving = Some(now + LEAVES);
                    tx.wake_at(now + LEAVES);
                }
            },
            None => {}
        }
        changed
    }

    /// The pointer is on the button of the link lit, which stays lit.
    pub fn holds_link(&mut self, on: bool) {
        self.ui.leaving = on.then_some(f64::INFINITY);
    }

    /// Whether the canvas may be made again now.
    pub fn idle(&self) -> bool {
        self.pull.is_none() && self.carry.is_none() && *self.canvas.phase() == NodeGraphPhase::Idle
    }

    /// The id of its team or its run, as the keys of what it draws begin.
    pub fn id(&self) -> &str {
        match (&self.draft, &self.run) {
            (Some(draft), _) => draft.id.as_deref().unwrap_or(super::draft::NEW),
            (None, run) => run.as_deref().unwrap_or_default(),
        }
    }

    /// The key of its graph: a card is `<key>:node:<id>`.
    pub fn key(&self) -> String {
        format!("flow-{}", self.id())
    }
}

/// What the hand did.
pub enum Did {
    Nothing,
    Changed(Box<TeamInput>),
    /// a step made, to be opened
    Added(Box<TeamInput>, String),
    /// a card clicked, or its KO handle: the choice of what a KO does is then asked
    Open {
        id: String,
        ko: bool,
    },
}

fn node(spec: &Spec, at: [f32; 2], sideways: bool) -> GraphNode {
    let (input, output) = if sideways { (PortSide::Left, PortSide::Right) } else { (PortSide::Top, PortSide::Bottom) };
    let [x, y] = if spec.gate { cards::lead_in(sideways) } else { [0.0, 0.0] };
    let words = &t().teams.flow;
    // carried by `carried`, not by Rune
    let mut node = GraphNode::new(spec.id.as_str(), spec.name.clone(), [at[0] - x, at[1] - y]).size(NODE_WIDTH + x, spec.height + y).draggable(false).selectable(spec.selects);
    if spec.input {
        node = node.port(PortSpec::input("in", words.starts_when).side(input).offset(0.5));
    }
    for out in &spec.outs {
        let (id, label) = if out.ko { ("ko", words.ko) } else { ("ok", words.ok) };
        node = node.port(PortSpec::output(id, label).side(output).offset(if sideways { out.sideways } else { out.upright }));
    }
    node
}

/// What a link is called: between which two, on what, and what it waits for.
fn link_name(team: &TeamInput, from: &str, to: &str, ko: bool) -> String {
    let words = &t().teams;
    let name = |id: &str| {
        if id == START { words.flow.start.to_owned() } else { team.members.iter().find(|member| member.id == id).map_or_else(|| id.to_owned(), |member| member.name.clone()) }
    };
    let between = (words.pipes.add.between)(&name(from), &name(to));
    let mut said = if ko { format!("{}, {between}", words.flow.if_ko) } else { between };
    if let Some(wait) = team.members.iter().find(|member| member.id == to && !ko).and_then(|member| member.wait.as_ref()) {
        said = format!("{said}, {}", (words.flow.waits_on)(&cards::wait_name(wait)));
    }
    said
}
