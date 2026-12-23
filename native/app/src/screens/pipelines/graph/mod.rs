//! The pipeline graph, on Rune's node graph: the canvas of the page (`src/command/TeamFlow.tsx`), tried in Rune. What
//! it says and where it puts it is `atrium_core::state::teams::graph`; Rune pans, zooms, moves cards, routes links and takes the
//! keys; the cards and the handles one pulls a link from are drawn here. What Rune gave and what is missing:
//! `docs/native/graph.md`.

use std::borrow::Cow;
use std::collections::HashMap;

use atrium_core::state::teams::graph::{self, LEAD, NODE_WIDTH, START, Side, Spots, Team, Teams, Tone};
use rune::tok::{self, type_};
use rune::{Color, Cursor, Cx, Drag, El, LineCap, Path, Phase, Shape, Tx, canvas, col, el, row, text};
use rune_kit::headless::node_graph::{
    ChangePhase, EdgeStroke, GraphEdge, GraphNode, GraphNodeId, GridStyle, NodeGraph, NodeGraphChange, NodeGraphLook, NodeGraphPhase, NodeGraphState, PortEndpoint, PortSide,
    PortSpec, PortStyle, ViewportSnapshot, eval_cubic,
};
use rune_kit::headless::zoom_pan::ZoomPanView;

use crate::{Atrium, Place};

/// The graph's key: its cards are `flow:node:<id>`.
pub const KEY: &str = "flow";
const PANE: &str = "graph-pane";
/// The page's zoom limits.
const ZOOM: [f32; 2] = [0.3, 1.5];
const GRID: f32 = 20.0;
/// How near a card's input dot a link dropped beside it still takes it.
const REACH: f32 = 28.0;
const HANDLE: f32 = 20.0;
/// The room a wait takes before its card, where the links end: a step of the grid.
const WAIT: f32 = 40.0;

/// A link being pulled from a handle.
struct Pull {
    from: String,
    ko: bool,
    /// the handle it left, in the graph
    origin: [f32; 2],
    /// where the handle and the pointer are on the pane: the graph moves under the pointer when it pans or zooms
    grab: [f32; 2],
    pointer: [f32; 2],
    /// the camera the wire was last drawn with
    drawn: [f32; 3],
}

#[derive(Default)]
pub struct Graph {
    server: Teams,
    /// the server has said what the pipelines are
    told: bool,
    /// the pipelines changed here: nothing is saved yet
    edited: HashMap<String, Team>,
    team: Option<String>,
    /// the run shown, instead of the pipeline being edited
    run: Option<String>,
    canvas: NodeGraphState,
    size: Option<[f32; 2]>,
    placed: bool,
    /// what is drawn is behind: it waits for the pointer to let go
    stale: bool,
    pull: Option<Pull>,
    /// why the last link pulled was not made
    note: Option<&'static str>,
    /// the pipelines where the server's took the place of what was changed here, with their names: said on each,
    /// until it is left
    lost: HashMap<String, String>,
}

fn new_canvas(edit: bool) -> NodeGraphState {
    let mut canvas = NodeGraphState::new();
    if edit {
        canvas.set_snap_grid(Some(GRID));
    }
    // a KO sends work back: that is a loop, and `refusal` is what says which loops are not allowed
    canvas.set_allow_cycles(true);
    // the page's own curve, not Rune's
    canvas.set_edge_router(|from, from_side, to, to_side, _| {
        let (one, two) = graph::controls(from, side(from_side), to, side(to_side));
        Some(Path::new().move_to(from).cubic_to(one, two, to))
    });
    canvas
}

fn side(of: PortSide) -> Side {
    match of {
        PortSide::Left => Side::Left,
        PortSide::Right => Side::Right,
        PortSide::Top => Side::Top,
        PortSide::Bottom => Side::Bottom,
    }
}

/// An output a link is pulled from.
struct Out {
    ko: bool,
    /// how far along the card's side, under it and on its right
    upright: f32,
    sideways: f32,
}

/// One card, with all that is on it.
struct Card {
    id: String,
    /// what a screen reader says
    name: String,
    title: String,
    line: String,
    routes: Vec<String>,
    status: Option<(Tone, &'static str)>,
    reason: Option<String>,
    /// its wait, when it is not drawn on a link
    gate: Option<String>,
    input: bool,
    outs: Vec<Out>,
    height: f32,
}

impl Card {
    /// How far before the card its node begins: the wait stands there.
    fn lead_in(&self, sideways: bool) -> [f32; 2] {
        match (&self.gate, sideways) {
            (None, _) => [0.0, 0.0],
            (Some(_), false) => [0.0, WAIT],
            (Some(_), true) => [WAIT, 0.0],
        }
    }
}

fn wait_name(wait: &graph::Wait) -> String {
    if let Some(label) = wait.label.as_deref().filter(|label| !label.is_empty()) {
        return label.to_owned();
    }
    match wait.kind.as_str() {
        "lead" => "The lead".to_owned(),
        "delay" => format!("After {} min", wait.minutes.unwrap_or(0)),
        "pullRequest" => format!("PR {}", wait.event.as_deref().unwrap_or("")),
        _ => "Your go".to_owned(),
    }
}

impl Graph {
    /// The pipeline on the canvas: as changed here, or as the run shown keeps it.
    pub fn shown(&self) -> Option<Cow<'_, Team>> {
        let id = self.team.as_deref()?;
        let team = self.edited.get(id).or_else(|| self.server.teams.iter().find(|team| team.id == id))?;
        let Some(crew) = self.run().and_then(|run| run.crew.as_ref()) else { return Some(Cow::Borrowed(team)) };
        Some(Cow::Owned(Team { lead: crew.lead.clone(), members: crew.members.clone(), ..team.clone() }))
    }

    fn run(&self) -> Option<&graph::Run> {
        let id = self.run.as_deref()?;
        self.server.runs.iter().find(|run| run.id == id)
    }

    /// A run lies sideways when the whole of it can still be read that way.
    fn sideways(&self, team: &Team) -> bool {
        self.run().is_some() && self.size.is_none_or(|size| graph::fit_zoom(graph::bounds(&graph::flow_spots(team)), size) >= graph::RUN_ZOOM[0])
    }

    /// Where each card goes.
    pub fn spots(&self) -> Spots {
        let Some(team) = self.shown() else { return Spots::new() };
        let heights: HashMap<String, f32> = self.cards(&team).into_iter().map(|card| (card.id, card.height)).collect();
        if self.run().is_none() {
            graph::edit_spots(&team, &heights)
        } else if self.sideways(&team) {
            graph::flow_spots(&team)
        } else {
            graph::run_upright_spots(&team, &heights)
        }
    }

    fn cards(&self, team: &Team) -> Vec<Card> {
        let run = self.run();
        let edit = run.is_none();
        let card = |id: &str, title: &str, line: &str| Card {
            id: id.to_owned(),
            name: title.to_owned(),
            title: title.to_owned(),
            line: line.to_owned(),
            routes: Vec::new(),
            status: None,
            reason: None,
            gate: None,
            input: false,
            outs: Vec::new(),
            height: 60.0,
        };
        let mut start = card(START, "Launch", "Your request");
        start.name = "Launch, your request".into();
        start.outs.push(Out { ko: false, upright: 0.5, sideways: 0.5 });
        start.height = 44.0;
        let lead_name = if team.lead.name.is_empty() { "No name" } else { &team.lead.name };
        let mut lead = card(LEAD, lead_name, "Coordinates the agents");
        lead.name = format!("{lead_name}, coordinates the agents");
        lead.height = 64.0;
        let mut cards = vec![start, lead];
        for member in &team.members {
            let line = match &member.script {
                Some(script) => script.command.lines().next().unwrap_or("").to_owned(),
                None if !member.command.is_empty() => format!("/{}", member.command),
                None => [member.job.as_str(), member.model.as_str()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · "),
            };
            let mut card = card(&member.id, &member.name, &line);
            card.input = true;
            let (back, forward) = graph::sends_to(&team.members, &member.id);
            if edit && member.after_any && member.after.len() > 1 {
                card.routes.push("Once any is done".into());
            }
            if edit && !back.is_empty() {
                let names: Vec<&str> = back.iter().map(|target| target.name.as_str()).collect();
                card.routes.push(format!("If KO, back to {}", names.join(", ")));
            } else if edit {
                match member.on_ko.as_deref() {
                    Some("lead") => card.routes.push("If KO, the lead decides".into()),
                    Some("continue") => card.routes.push("If KO, the next steps start anyway".into()),
                    _ => {}
                }
            }
            for route in &card.routes {
                let route = format!("{}{}", route[..1].to_lowercase(), &route[1..]);
                card.name = format!("{}, {route}", card.name);
            }
            if let Some(wait) = &member.wait {
                let wait = wait_name(wait);
                card.name = format!("{}, waits: {wait}", card.name);
                if !graph::gate_on_link(&team.members, member) {
                    card.gate = Some(wait);
                }
            }
            if let Some(run) = run {
                card.status = graph::state_of(team, run, &member.id);
                card.reason = run.member(&member.id).filter(|live| live.verdict.as_deref() == Some("ko")).and_then(|live| live.reason.clone());
                if let Some((_, said)) = card.status {
                    card.name = format!("{}, {said}", card.name);
                }
                if let Some(reason) = &card.reason {
                    card.name = format!("{}: {reason}", card.name);
                }
            }
            // the KO output stands beside the OK one once a KO link leaves it, out of its way until then
            card.outs.push(if forward { Out { ko: false, upright: 0.4, sideways: 0.34 } } else { Out { ko: false, upright: 0.5, sideways: 0.5 } });
            if edit || forward {
                card.outs.push(if forward { Out { ko: true, upright: 0.6, sideways: 0.7 } } else { Out { ko: true, upright: 0.82, sideways: 0.82 } });
            }
            card.height = 60.0 + 22.0 * card.routes.len() as f32 + if card.reason.is_some() { 36.0 } else { 0.0 };
            cards.push(card);
        }
        cards
    }

    fn node(card: &Card, at: [f32; 2], sideways: bool, edit: bool) -> GraphNode {
        let (input, output) = if sideways { (PortSide::Left, PortSide::Right) } else { (PortSide::Top, PortSide::Bottom) };
        let [x, y] = card.lead_in(sideways);
        let mut node = GraphNode::new(card.id.as_str(), card.name.clone(), [at[0] - x, at[1] - y]).size(NODE_WIDTH + x, card.height + y).draggable(edit);
        if card.input {
            node = node.port(PortSpec::input("in", "Link").side(input).offset(0.5));
        }
        for out in &card.outs {
            let (id, label) = if out.ko { ("ko", "KO") } else { ("ok", "OK") };
            let offset = if sideways { out.sideways } else { out.upright };
            node = node.port(PortSpec::output(id, label).side(output).offset(offset));
        }
        node
    }

    /// Makes the canvas say what is shown, keeping its camera, its selection and the keyboard where they are. Not while
    /// the pointer holds a card or a link: that would let go of it.
    fn sync(&mut self) {
        if *self.canvas.phase() != NodeGraphPhase::Idle || self.pull.is_some() {
            self.stale = true;
            return;
        }
        self.stale = false;
        let (cards, links, team, run) = match self.shown() {
            Some(team) => (self.cards(&team), graph::links(&team), Some(team.into_owned()), self.run().cloned()),
            None => (Vec::new(), Vec::new(), None, None),
        };
        let spots = self.spots();
        let sideways = team.as_ref().is_some_and(|team| self.sideways(team));

        let gone: Vec<GraphNodeId> = self.canvas.nodes().iter().filter(|node| !cards.iter().any(|card| card.id == node.id.as_str())).map(|node| node.id.clone()).collect();
        self.canvas.remove_nodes(&gone);
        for card in &cards {
            let node = Self::node(card, spots[&card.id], sideways, run.is_none());
            match self.canvas.node_mut(&node.id) {
                Some(old) => *old = node,
                None => self.canvas.add_node(node),
            }
        }

        let ids: Vec<String> = links.iter().map(graph::Link::id).collect();
        let gone: Vec<_> = self.canvas.edges().iter().filter(|edge| !ids.iter().any(|id| id == edge.id.as_str())).map(|edge| edge.id.clone()).collect();
        self.canvas.remove_edges(&gone);
        let Some(team) = team else { return };
        let name = |id: &str| if id == START { "Launch".to_owned() } else { team.member(id).map_or_else(|| id.to_owned(), |member| member.name.clone()) };
        for link in &links {
            let start = link.from == START;
            let mut label = format!("{}rom {} to {}", if link.ko { "If KO, f" } else { "F" }, name(&link.from), name(&link.to));
            let gate = team.member(&link.to).filter(|member| !link.ko && graph::gate_on_link(&team.members, member)).and_then(|member| member.wait.as_ref());
            if let Some(wait) = gate {
                label = format!("{label}, waits: {}", wait_name(wait));
            }
            let held = run.as_ref().is_some_and(|run| !link.ko && graph::held_by_ko(&team, run, &link.to).contains(&link.from));
            let at_work = run.as_ref().and_then(|run| run.member(&link.to)).is_some_and(|live| live.step == "started");
            let (color, dash): (Option<Color>, &[f32]) = if held {
                (Some(tone(Tone::Ko)), &[5.0, 4.0])
            } else if link.ko {
                (Some(tone(Tone::Ko).alpha(0.8)), &[6.0, 4.0])
            } else if at_work {
                (Some(tone(Tone::Work)), &[5.0, 5.0])
            } else if start {
                (None, &[4.0, 4.0])
            } else {
                (None, &[])
            };
            let out = if link.ko { "ko" } else { "ok" };
            let mut edge =
                GraphEdge::new(link.id(), PortEndpoint::new(link.from.as_str(), out), PortEndpoint::new(link.to.as_str(), "in")).label(label).selectable(!start && run.is_none());
            if let Some(color) = color {
                edge = edge.color(color);
            }
            let id = edge.id.clone();
            self.canvas.add_edge(edge);
            self.canvas.set_edge_stroke(id, EdgeStroke::new().with_dash(dash.iter().copied()));
        }
        self.canvas.sync_live_shapes();
    }

    /// Shows the whole of it as the page first does.
    fn frame(&mut self, tx: &mut Tx) {
        let Some(size) = self.size else { return };
        if self.shown().is_none() {
            return;
        }
        let bounds = graph::bounds(&self.spots());
        let view = if self.run().is_some() { graph::run_view(bounds, size) } else { graph::edit_view(bounds, size) };
        // Rune keeps the view as how far the middle of its content is from the middle of the pane
        let pan = [view.x - size[0] / 2.0 + view.zoom / 2.0, view.y - size[1] / 2.0 + view.zoom / 2.0];
        self.canvas.restore_viewport(ViewportSnapshot { view: ZoomPanView::Held { scale: view.zoom, pan } }, tx);
        self.placed = true;
    }

    /// Another pipeline, or a run of it: a new canvas.
    fn show(&mut self, team: Option<String>, run: Option<String>, tx: &mut Tx) {
        // the user leaving a pipeline has seen what was said on it; one the server removed is left by no choice of theirs
        let there = |id: &str| self.server.teams.iter().any(|team| team.id == id);
        if let Some(left) = self.team.as_deref().filter(|left| there(left) && Some(*left) != team.as_deref()) {
            self.lost.retain(|id, _| id != left && there(id));
        }
        self.team = team;
        self.run = run;
        self.canvas = new_canvas(self.run.is_none());
        self.placed = false;
        self.pull = None;
        self.note = None;
        self.sync();
        self.frame(tx);
    }

    fn resize(&mut self, size: [f32; 2], tx: &mut Tx) {
        if self.size == Some(size) {
            return;
        }
        self.size = Some(size);
        // a run lies as its panel allows; the pipeline being edited stays where the user left it, about the middle
        if self.run.is_some() {
            self.sync();
            self.frame(tx);
        } else if !self.placed {
            self.frame(tx);
        }
    }

    fn zoom(&mut self, factor: f32, tx: &mut Tx) {
        self.canvas.camera_mut().zoom_by(factor, tx);
        self.canvas.sync_live_shapes();
    }

    /// The pipeline as changed here.
    fn edit(&mut self, team: Team) {
        self.edited.insert(team.id.clone(), team);
        self.note = None;
        self.sync();
    }

    fn draft(&self) -> Option<Team> {
        self.shown().filter(|_| self.run.is_none()).map(Cow::into_owned)
    }

    fn connect(&mut self, from: &str, to: &str, ko: bool) {
        let Some(team) = self.draft() else { return };
        match graph::link(&team, from, to, ko) {
            // the launch onto a step it already starts: nothing to keep
            Ok(next) if next == team => {}
            Ok(next) => self.edit(next),
            Err(why) => self.note = Some(why.words()),
        }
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
        near.or_else(inside).map(|node| node.id.as_str().to_owned())
    }

    /// What moves the graph on the pane: where its origin is, and the zoom.
    fn camera(&self) -> [f32; 3] {
        let [x, y] = self.canvas.world_to_screen([0.0, 0.0]);
        [x, y, self.canvas.scale()]
    }

    fn pull(&mut self, id: &str, ko: bool, drag: &Drag) {
        match drag.phase {
            Phase::Down => {
                if let Some(origin) = self.canvas.port_world_position(&PortEndpoint::new(id, if ko { "ko" } else { "ok" })) {
                    self.note = None;
                    let grab = self.canvas.world_to_screen(origin);
                    self.pull = Some(Pull { from: id.to_owned(), ko, origin, grab, pointer: grab, drawn: self.camera() });
                }
            }
            Phase::Move => {
                if let Some(pull) = &mut self.pull {
                    pull.pointer = [pull.grab[0] + drag.dx, pull.grab[1] + drag.dy];
                }
            }
            Phase::Up => {
                let Some(pull) = self.pull.take() else { return };
                // in the void, on itself, or given up with Escape: nothing
                if !drag.cancelled()
                    && let Some(over) = self.under(self.canvas.screen_to_world(pull.pointer)).filter(|over| *over != pull.from)
                {
                    self.connect(&pull.from, &over, pull.ko);
                }
                self.sync();
            }
        }
    }

    fn changed_on_canvas(&mut self, change: NodeGraphChange) {
        match change {
            NodeGraphChange::MoveNodes { phase: ChangePhase::Commit, moves } => {
                let Some(mut team) = self.draft() else { return };
                let cards = self.cards(&team);
                for moved in moves {
                    let [x, y] = cards.iter().find(|card| card.id == moved.id.as_str()).map_or([0.0, 0.0], |card| card.lead_in(false));
                    graph::place(&mut team, moved.id.as_str(), [moved.to[0] + x, moved.to[1] + y]);
                }
                self.edit(team);
            }
            NodeGraphChange::RemoveEdges { ids } => {
                let Some(team) = self.draft() else { return };
                let next = ids.iter().filter(|id| !id.as_str().starts_with("start>")).fold(team.clone(), |team, id| graph::unlink(&team, id.as_str()));
                if next == team { self.sync() } else { self.edit(next) }
            }
            NodeGraphChange::RemoveNodes { ids, .. } => {
                let Some(team) = self.draft() else { return };
                let next = ids.iter().filter(|id| id.as_str() != LEAD && id.as_str() != START).fold(team.clone(), |team, id| graph::without_member(&team, id.as_str()));
                // Rune has taken them off the canvas already: the lead and the launch come back
                if next == team { self.sync() } else { self.edit(next) }
            }
            // by the keys, on Rune's own ports
            NodeGraphChange::Connect { edge } => {
                self.connect(edge.from.node.as_str(), edge.to.node.as_str(), edge.from.port.as_str() == "ko");
                self.sync();
            }
            _ => {}
        }
    }
}

impl Place for Graph {
    fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        view(&app.graph, cx)
    }

    fn heard(app: &mut Atrium, message: &str, tx: &mut Tx) {
        let Some(teams) = graph::parse(message) else { return };
        let graph = &mut app.graph;
        graph.edited.retain(|id, edited| {
            let was = graph.server.teams.iter().find(|team| &team.id == id);
            let is = teams.teams.iter().find(|team| &team.id == id);
            let kept = was == is;
            if !kept {
                graph.lost.insert(id.clone(), edited.name.clone());
            }
            kept
        });
        graph.server = teams;
        graph.told = true;
        let team = graph.team.clone().filter(|id| graph.server.teams.iter().any(|team| &team.id == id));
        let run = graph.run.clone().filter(|id| graph.server.runs.iter().any(|run| &run.id == id && Some(&run.team_id) == team.as_ref()));
        if team.is_none() || team != graph.team || run != graph.run {
            let team = team.or_else(|| graph.server.teams.first().map(|team| team.id.clone()));
            graph.show(team, run, tx);
        } else {
            graph.sync();
        }
    }

    fn poll(app: &mut Atrium, _: f64, _: &mut Tx) -> bool {
        let graph = &mut app.graph;
        let camera = graph.camera();
        // a pan by the wheel moves the graph without building it again
        if let Some(pull) = graph.pull.as_mut().filter(|pull| pull.drawn != camera) {
            pull.drawn = camera;
            return true;
        }
        if !graph.stale || graph.pull.is_some() || *graph.canvas.phase() != NodeGraphPhase::Idle {
            return false;
        }
        graph.sync();
        true
    }
}

/// The editor of one pipeline, on its page.
pub fn editor(_: &Atrium, _team: &str, _: &mut Cx<Atrium>) -> El {
    col()
}

/// The canvas showing a run.
pub fn run(_: &Atrium, _run: &str, _: &mut Cx<Atrium>) -> El {
    col()
}

/// A menu of models with `picked` shown; `pick` is told the one chosen.
pub fn model_select(_: &Atrium, _picked: &str, _pick: fn(&mut Atrium, &str, &mut Tx), _: &mut Cx<Atrium>) -> El {
    col()
}

/// The page's state colours.
fn tone(tone: Tone) -> Color {
    Color::srgb(match tone {
        Tone::Held | Tone::Ko => 0xff8f8a,
        Tone::Ok => 0x6fdc9b,
        Tone::Ask => 0xffb866,
        Tone::Work => 0x8cc2ff,
        Tone::Wait => 0xf29bd2,
    })
}

fn soft(tone: Tone) -> Color {
    Color::srgb(match tone {
        Tone::Held | Tone::Ko => 0x3a1614,
        Tone::Ok => 0x12301f,
        Tone::Ask => 0x3a2812,
        Tone::Work => 0x12263d,
        Tone::Wait => 0x2c1626,
    })
}

fn pill(words: &str, ink: Color, ground: Color) -> El {
    el().px(8.0).py(2.0).radius(8.0).fill(ground).child(text(words.to_owned()).font(type_::LABEL).color(ink).nowrap().unselectable())
}

/// How wide the page lets a wait's name be: under the ring in a run laid sideways, beside it otherwise.
fn wait_width(sideways: bool) -> f32 {
    if sideways { 88.0 } else { 160.0 }
}

/// A wait's name before the step `to`, on two lines at most.
fn wait_pill(to: &str, words: &str, sideways: bool) -> El {
    // a column, so that the name is measured against the pill's width and wraps
    col()
        .key(format!("wait:{to}"))
        .max_w(wait_width(sideways))
        .px(8.0)
        .py(2.0)
        .radius(8.0)
        .fill(soft(Tone::Ask))
        .child(text(words.to_owned()).font(type_::LABEL).color(tone(Tone::Ask)).max_lines(2).unselectable())
}

fn button(key: String, label: &str, pressed: bool, cx: &mut Cx<Atrium>, on_press: impl Fn(&mut Graph, &mut Tx) + 'static) -> El {
    let t = tok::theme(cx.system_dark());
    let line =
        row().key(key).role("button").label(label.to_owned()).focusable(true).press_on_return().px(10.0).py(4.0).radius(6.0).border(1.0, t.separator).cursor(Cursor::Pointer);
    let line = if pressed { line.fill(t.hover).a11y_selected(true) } else { line.fill(t.card) };
    line.child(text(label.to_owned()).font(type_::LABEL).color(t.text).nowrap().unselectable().a11y_hidden())
        .on_press(move |app: &mut Atrium, tx: &mut Tx| on_press(&mut app.graph, tx))
}

/// The pipelines, and the runs of the one shown.
fn bar(graph: &Graph, cx: &mut Cx<Atrium>) -> El {
    let mut bar = row().w_full().px(8.0).py(6.0).gap(6.0);
    for team in &graph.server.teams {
        let id = team.id.clone();
        bar = bar.child(button(format!("team:{id}"), &team.name, graph.team.as_ref() == Some(&team.id), cx, move |graph, tx| graph.show(Some(id.clone()), None, tx)));
    }
    bar = bar.child(el().grow(1.0));
    let Some(team) = graph.team.clone() else { return bar };
    let own = team.clone();
    bar = bar.child(button("edit".into(), "Edit", graph.run.is_none(), cx, move |graph, tx| graph.show(Some(own.clone()), None, tx)));
    for (index, run) in graph.server.runs.iter().filter(|run| run.team_id == team && !run.ended).enumerate() {
        let (id, team) = (run.id.clone(), team.clone());
        bar = bar.child(button(format!("run:{id}"), &format!("Run {}", index + 1), graph.run.as_ref() == Some(&run.id), cx, move |graph, tx| {
            graph.show(Some(team.clone()), Some(id.clone()), tx)
        }));
    }
    bar
}

fn card_body(card: &Card, selected: bool, sideways: bool, edit: bool, t: tok::Theme) -> El {
    let status = card.status.map(|(tone, _)| tone);
    let border = if selected {
        (1.5, t.indicator)
    } else {
        match status {
            Some(Tone::Ko) => (1.5, tone(Tone::Ko)),
            Some(Tone::Work) => (1.5, tone(Tone::Work)),
            Some(Tone::Held) => (1.5, tone(Tone::Held).alpha(0.6)),
            _ => (1.0, t.card_border),
        }
    };
    let (radius, ground) = match card.id.as_str() {
        START => (card.height / 2.0, t.card),
        // the lead is not a step: its card is an outline
        LEAD => (12.0, t.bg),
        _ => (12.0, t.card),
    };
    let [left, top] = card.lead_in(sideways);
    let mut head = row().w_full().gap(6.0).child(text(card.title.clone()).font(type_::TITLE).color(t.text).grow(1.0).shrink().truncate().unselectable());
    if let Some((of, said)) = card.status {
        head = head.child(pill(said, tone(of), soft(of)));
    }
    let start = card.id == START;
    let mut face = col()
        .absolute(left, top)
        .size(NODE_WIDTH, card.height)
        .radius(radius)
        .fill(ground)
        .border(border.0, border.1)
        .px(if start { 20.0 } else { 12.0 })
        .py(if start { 4.0 } else { 9.0 })
        .gap(if start { 0.0 } else { 3.0 })
        .child(head);
    if !card.line.is_empty() {
        face = face.child(text(card.line.clone()).font(type_::LABEL).color(t.text_secondary).truncate().unselectable());
    }
    for route in &card.routes {
        face = face.child(el().pt(3.0).child(text(route.clone()).font(type_::LABEL).color(t.text_secondary).truncate().unselectable()));
    }
    if let Some(reason) = &card.reason {
        face = face.child(el().pt(4.0).child(text(reason.clone()).font(type_::LABEL).color(tone(Tone::Ko)).truncate().unselectable()));
    }
    let mut body = el().size(NODE_WIDTH + left, card.height + top).paint_order(1).a11y_hidden().child(face);
    let dot = |color: Color| el().size(9.0, 9.0).radius(4.5).fill(color).border(2.0, t.bg);
    if let Some(wait) = &card.gate {
        // the links end on a ring before the card, and one line goes on to it
        let ring = el().size(16.0, 16.0).radius(8.0).fill(soft(Tone::Ask)).border(1.5, tone(Tone::Ask));
        let line = el().fill(t.text_secondary.alpha(0.6));
        body = if sideways {
            let y = card.height / 2.0;
            // under the ring, ending where the card begins
            let name = row().absolute(WAIT - wait_width(true), y + 12.0).size(wait_width(true), 40.0).justify_center().child(wait_pill(&card.id, wait, true));
            body.child(line.absolute(0.0, y).size(WAIT, 1.5)).child(ring.absolute(-8.0, y - 8.0)).child(name)
        } else {
            let x = NODE_WIDTH / 2.0;
            // beside the ring, level with it on one line or two
            let name = col().absolute(x + 14.0, -20.0).size(wait_width(false), 40.0).justify_center().items_start().child(wait_pill(&card.id, wait, false));
            body.child(line.absolute(x, 0.0).size(1.5, WAIT)).child(ring.absolute(x - 8.0, -8.0)).child(name)
        };
    }
    // the dots links are pulled from, and those they reach
    if edit {
        if card.input && card.gate.is_none() {
            body = body.child(dot(t.text_secondary).absolute(NODE_WIDTH / 2.0 - 4.5, -4.5));
        }
        for out in &card.outs {
            let (x, y) = if sideways { (NODE_WIDTH, card.height * out.sideways) } else { (NODE_WIDTH * out.upright, card.height) };
            let (id, ko) = (card.id.clone(), out.ko);
            let color = match (ko, out.upright > 0.7) {
                (false, _) => t.text_secondary,
                // out of the way until a KO link leaves it
                (true, true) => tone(Tone::Ko).alpha(0.55),
                (true, false) => tone(Tone::Ko),
            };
            body = body.child(
                el().key(format!("pull:{}:{id}", if ko { "ko" } else { "ok" }))
                    .absolute(left + x - HANDLE / 2.0, top + y - HANDLE / 2.0)
                    .size(HANDLE, HANDLE)
                    .center()
                    .cursor(Cursor::Crosshair)
                    .on_drag(move |app: &mut Atrium, drag: &mut Drag, _: &mut Tx| app.graph.pull(&id, ko, drag))
                    .child(dot(color)),
            );
        }
    }
    body
}

/// The wire that follows the pointer while a link is pulled.
fn wire(graph: &Graph, size: [f32; 2], color: Color) -> Option<El> {
    let pull = graph.pull.as_ref()?;
    let port = PortEndpoint::new(pull.from.as_str(), if pull.ko { "ko" } else { "ok" });
    let out = graph.canvas.nodes().iter().find(|node| node.id == port.node)?.ports.iter().find(|spec| spec.id == port.port)?.side;
    let into = if out == PortSide::Right { Side::Left } else { Side::Top };
    let at = graph.canvas.screen_to_world(pull.pointer);
    let (one, two) = graph::controls(pull.origin, side(out), at, into);
    let points: Vec<[f32; 2]> = (0..=24).map(|step| graph.canvas.world_to_screen(eval_cubic(pull.origin, one, two, at, step as f32 / 24.0))).collect();
    Some(canvas(Shape::new().stroke_with(points, false, 1.5, LineCap::Round, color)).key("wire").absolute(0.0, 0.0).size(size[0], size[1]).inert().a11y_hidden())
}

fn view(graph: &Graph, cx: &mut Cx<Atrium>) -> El {
    let t = tok::theme(cx.system_dark());
    let all = col().key("graph").role("region").label("Graph").w_full().grow(1.0).min_h(0.0);
    if graph.team.is_none() {
        let words = if graph.told { "No pipeline yet" } else { "Waiting for the pipelines" };
        return all.child(el().role("status").label(words).padding(16.0).child(text(words).font(type_::BODY).color(t.text_secondary).a11y_hidden()));
    }
    let size = graph.size.unwrap_or([1200.0, 700.0]);
    let team = graph.shown();
    let cards: HashMap<String, Card> = team.as_ref().map(|team| graph.cards(team).into_iter().map(|card| (card.id.clone(), card)).collect()).unwrap_or_default();
    let sideways = team.as_ref().is_some_and(|team| graph.sideways(team));
    let edit = graph.run.is_none();

    let mut look = if cx.system_dark() { NodeGraphLook::dark() } else { NodeGraphLook::light() };
    look.pane_fill = t.bg;
    look.grid = t.separator;
    look.edge = t.text_secondary.alpha(0.7);
    look.edge_hover = t.text;
    look.edge_selected = t.indicator;
    look.focus_ring = t.indicator;
    look.port_hit_size = 14.0;
    look.edge_width = 1.5;

    let flow = NodeGraph::new(|app: &mut Atrium| &mut app.graph.canvas)
        .key(KEY)
        .label("Pipeline flow")
        .grid(GridStyle::Dots { spacing: GRID })
        .look(look)
        .min_scale(ZOOM[0])
        .max_scale(ZOOM[1])
        // every card is built, on screen or not: the keyboard and a screen reader reach it
        .overscan(100_000.0)
        .focusable_edges(true)
        .read_only(!edit)
        .nudge_step(GRID)
        .port_style_for(|_, _| PortStyle::new().with_hit_size(14.0))
        .on_change(|app: &mut Atrium, change, _| app.graph.changed_on_canvas(change))
        .connection_validator(|app: &Atrium, request| {
            app.graph.shown().is_some_and(|team| graph::refusal(&team, request.from.node.as_str(), request.to.node.as_str(), request.from.port.as_str() == "ko").is_none())
        })
        .build_with_ports(
            &graph.canvas,
            size,
            |node, ctx, _, _| cards.get(node.id.as_str()).map_or_else(el, |card| card_body(card, ctx.selected, sideways, edit, t)),
            |edge, _| {
                // the name of the link, as a place to stop on; drawn only when a wait is set on it
                match edge.label.as_deref().and_then(|label| label.split_once(", waits: ")) {
                    // Rune gives a label one line of height: the name takes the two it may need, about the same middle
                    Some((_, wait)) => el().center().child(col().size(wait_width(sideways), 40.0).min_h(40.0).center().child(wait_pill(edge.to.node.as_str(), wait, sideways))),
                    None => el(),
                }
            },
            |_, _| el(),
        );

    let mut pane =
        col().key(PANE).w_full().grow(1.0).min_h(0.0).clip_soft(0.0).on_layout_tx(|app: &mut Atrium, [_, _, width, height], tx| app.graph.resize([width, height], tx)).child(flow);
    if let Some(wire) = wire(graph, size, t.text) {
        pane = pane.child(wire);
    }
    // the links from the launch are not stops for the keys, as in the page: named here
    let mut launch = col().key("launch").role("list").label("Links from the launch").absolute(0.0, 0.0).size(1.0, 1.0);
    for edge in graph.canvas.edges().iter().filter(|edge| edge.from.node.as_str() == START) {
        let name = edge.label.clone().unwrap_or_default();
        launch = launch.child(el().role("listitem").label(name).size(1.0, 1.0));
    }
    pane = pane.child(launch);
    if let (Some(run), Some(team)) = (graph.run(), team.as_ref()) {
        let (line, holding) = graph::run_line(team, run);
        let line = match holding.as_deref().and_then(|id| team.member(id)) {
            Some(member) => format!("{line}, KO from {}", member.name),
            None => line.to_owned(),
        };
        pane = pane.child(el().key("run-line").role("status").label(line.clone()).absolute(12.0, 12.0).child(pill(&line, t.text, t.card).a11y_hidden()));
    }
    let unsaved = graph.team.as_ref().is_some_and(|id| graph.edited.contains_key(id)).then_some("Changes stay in this window: nothing is saved yet.");
    // one that is gone from the server cannot be shown to say it: it is named here
    let removed = graph
        .lost
        .iter()
        .find(|(id, _)| !graph.server.teams.iter().any(|team| team.id == **id))
        .map(|(_, name)| format!("{name} was removed on the server: what was changed here is gone."));
    let changed = graph.team.as_ref().is_some_and(|id| graph.lost.contains_key(id)).then_some("The pipeline changed on the server: what was changed here before is gone.");
    if let Some(note) = graph.note.map(str::to_owned).or(removed).or_else(|| changed.or(unsaved).map(str::to_owned)) {
        pane = pane.child(el().key("note").role("status").label(note.clone()).absolute(12.0, size[1] - 40.0).child(pill(&note, t.text_secondary, t.card).a11y_hidden()));
    }
    let tools = row()
        .key("tools")
        .absolute(size[0] - 216.0, size[1] - 44.0)
        .gap(4.0)
        .child(button("zoom-out".into(), "Zoom out", false, cx, |graph, tx| graph.zoom(1.0 / 1.2, tx)))
        .child(button("zoom-in".into(), "Zoom in", false, cx, |graph, tx| graph.zoom(1.2, tx)))
        .child(button("fit".into(), "Fit", false, cx, Graph::frame));
    all.child(bar(graph, cx)).child(pane.child(tools))
}

#[cfg(test)]
mod tests {
    use super::{Graph, KEY};
    use crate::{Atrium, Place, app};
    use atrium_core::Part;
    use atrium_core::net::link::{self, Link, News};
    use atrium_core::state::teams::graph::{LEAD, START};
    use futures::channel::mpsc::{UnboundedSender, unbounded};
    use rune::{Env, Key, KeyEvent, MagnifyEvent, Mods, Runtime, WheelEvent};
    use rune_kit::headless::node_graph::PortEndpoint;
    use rune_kit::headless::node_graph::node_el_key;
    use serde_json::{Value, json};
    use std::time::Duration;

    const SIZE: (f32, f32) = (1200.0, 800.0);

    struct Window {
        rt: Runtime<Atrium>,
        send: UnboundedSender<News>,
    }

    fn member(id: &str, after: &[&str]) -> Value {
        json!({ "id": id, "name": format!("Agent {id}"), "job": "", "after": after })
    }

    fn message(members: &[Value], runs: &[Value]) -> String {
        let team = json!({ "id": "t", "name": "Release", "lead": { "name": "Lena" }, "members": members });
        json!({ "t": "teams", "state": { "teams": [team], "runs": runs } }).to_string()
    }

    fn three() -> Vec<Value> {
        vec![member("a", &[]), member("b", &["a"]), member("c", &[])]
    }

    impl Window {
        fn new(members: &[Value], runs: &[Value]) -> Self {
            let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
            let (send, news) = unbounded();
            let rt = app(Atrium::new(outbox, news, None, Some(Part::Graph))).headless_runtime(SIZE, Env { system_dark: true, scale: 1.0 });
            let mut window = Self { rt, send };
            window.tell(message(members, runs));
            window
        }

        fn frames(&mut self) {
            for _ in 0..4 {
                self.rt.frame(1.0 / 60.0);
            }
        }

        /// The server's message about the pipelines, handed to the graph as the window hands it.
        fn tell(&mut self, text: String) {
            self.rt.update(|app, tx| Graph::heard(app, &text, tx));
            self.frames();
        }

        fn graph(&self) -> &Graph {
            &self.rt.state.graph
        }

        /// The middle of an element on the window.
        fn middle(&self, key: &str) -> [f32; 2] {
            let [x, y, w, h] = self.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0;
            [x + w / 2.0, y + h / 2.0]
        }

        fn card(&self, id: &str) -> [f32; 2] {
            self.middle(&node_el_key(KEY, &id.into()))
        }

        fn drag(&mut self, from: [f32; 2], to: [f32; 2]) {
            self.rt.pointer_down(from[0], from[1]);
            self.frames();
            self.rt.pointer_move((from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0);
            self.frames();
            self.rt.pointer_move(to[0], to[1]);
            self.frames();
            self.rt.pointer_up(to[0], to[1]);
            self.frames();
        }

        fn click(&mut self, at: [f32; 2]) {
            self.rt.pointer_down(at[0], at[1]);
            self.rt.pointer_up(at[0], at[1]);
            self.frames();
        }

        fn key(&mut self, key: Key) {
            self.rt.key(KeyEvent { key, mods: Mods::default() });
            self.frames();
        }

        fn zoom(&mut self, scale: f32) {
            self.rt.update(|app, tx| {
                app.graph.canvas.camera_mut().zoom_at(scale, [600.0, 400.0], tx);
                app.graph.canvas.sync_live_shapes();
            });
            self.frames();
            assert!((self.graph().canvas.scale() - scale).abs() < 0.001, "{}", self.graph().canvas.scale());
        }

        /// Where the pipeline as it is shown has the card.
        fn spot(&self, id: &str) -> [f32; 2] {
            self.graph().canvas.node(&id.into()).unwrap().position
        }

        fn after(&self, id: &str) -> Vec<String> {
            self.graph().shown().unwrap().member(id).unwrap().after.clone()
        }

        /// The name of what has the keyboard.
        fn focused(&self) -> Option<String> {
            fn find(node: &Value) -> Option<String> {
                if node["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "focused")) {
                    return node["name"].as_str().map(str::to_owned);
                }
                match node {
                    Value::Array(all) => all.iter().find_map(find),
                    Value::Object(all) => all.values().find_map(find),
                    _ => None,
                }
            }
            find(&serde_json::from_str(&self.tree()).expect("a tree"))
        }

        fn tree(&self) -> String {
            self.rt.accessibility_json().to_string()
        }

        fn handle(&self, out: &str, id: &str) -> [f32; 2] {
            self.middle(&format!("pull:{out}:{id}"))
        }
    }

    fn forty() -> Vec<Value> {
        (0..40).map(|n| if n < 8 { member(&format!("m{n}"), &[]) } else { member(&format!("m{n}"), &[&format!("m{}", n - 8)]) }).collect()
    }

    #[test]
    fn forty_cards_and_their_links_are_drawn_and_named() {
        let window = Window::new(&forty(), &[]);
        let graph = window.graph();
        assert_eq!(graph.canvas.nodes().len(), 42, "the steps, the lead and the launch");
        assert_eq!(graph.canvas.edges().len(), 40);
        let tree = window.tree();
        for n in 0..40 {
            assert!(window.rt.find(&node_el_key(KEY, &format!("m{n}").into())).is_some(), "card {n}");
            assert!(tree.contains(&format!("\"Agent m{n}\"")), "card {n} is named");
            let link = if n < 8 { format!("From Launch to Agent m{n}") } else { format!("From Agent m{} to Agent m{n}", n - 8) };
            assert!(tree.contains(&link), "{link}");
        }
        assert!(tree.contains("\"Lena, coordinates the agents\"") && tree.contains("\"Launch, your request\""));
    }

    #[test]
    fn the_first_view_is_the_pages() {
        let window = Window::new(&three(), &[]);
        let graph = window.graph();
        let [x, y, w, h] = window.rt.presented("graph-pane").unwrap().0;
        let view = atrium_core::state::teams::graph::edit_view(atrium_core::state::teams::graph::bounds(&graph.spots()), [w, h]);
        let at = graph.spots()["a"];
        let expected = [x + view.x + at[0] * view.zoom, y + view.y + at[1] * view.zoom];
        let drawn = window.rt.presented(&node_el_key(KEY, &"a".into())).unwrap().0;
        assert!((drawn[0] - expected[0]).abs() < 1.0 && (drawn[1] - expected[1]).abs() < 1.0, "{drawn:?} {expected:?}");
        assert!((graph.canvas.scale() - view.zoom).abs() < 0.001);
    }

    #[test]
    fn a_drag_moves_one_card_by_the_pointers_distance_at_any_zoom() {
        for scale in [0.5, 1.0, 1.5] {
            let mut window = Window::new(&three(), &[]);
            window.zoom(scale);
            let (from, a, b) = (window.card("c"), window.spot("c"), window.spot("a"));
            window.drag(from, [from[0] + 90.0, from[1] + 60.0]);
            let moved = window.spot("c");
            // the grid is 20 wide: the card lands on the point nearest to where the pointer left it
            assert!((moved[0] - a[0] - 90.0 / scale).abs() <= 10.0 && (moved[1] - a[1] - 60.0 / scale).abs() <= 10.0, "{scale}: {a:?} {moved:?}");
            assert_eq!((moved[0] % 20.0, moved[1] % 20.0), (0.0, 0.0));
            assert_eq!(window.spot("a"), b, "the others stay");
            let kept = window.graph().shown().unwrap().member("c").unwrap().upright_spot.expect("kept");
            assert_eq!([kept.x, kept.y], moved);
            let drawn = window.card("c");
            assert!((drawn[0] - from[0] - 90.0).abs() <= 10.0 * scale + 1.0, "{scale}: drawn under the pointer: {from:?} {drawn:?}");
        }
    }

    #[test]
    fn a_link_pulled_from_a_handle_to_anywhere_on_a_card_is_kept() {
        for dot in [false, true] {
            let mut window = Window::new(&three(), &[]);
            let (from, source) = (window.handle("ok", "c"), window.spot("c"));
            let [x, y, w, h] = window.rt.presented(&node_el_key(KEY, &"b".into())).unwrap().0;
            let to = if dot { [x + w / 2.0, y - 6.0] } else { [x + w - 12.0, y + h - 8.0] };
            window.drag(from, to);
            assert_eq!(window.after("b"), ["a", "c"], "dot {dot}");
            assert!(window.graph().canvas.edges().iter().any(|edge| edge.id.as_str() == "c>b"));
            assert!(window.tree().contains("From Agent c to Agent b"));
            assert_eq!(window.graph().shown().unwrap().member("c").unwrap().upright_spot, None, "pulling a dot moves no card: {source:?}");
        }
    }

    #[test]
    fn a_link_dropped_in_the_void_or_given_up_is_not_kept() {
        let mut window = Window::new(&three(), &[]);
        let before = window.graph().shown().unwrap().into_owned();
        let from = window.handle("ok", "c");
        window.drag(from, [from[0] + 300.0, from[1] + 200.0]);
        assert_eq!(window.graph().shown().unwrap().into_owned(), before);
        assert_eq!(window.graph().canvas.edges().len(), 3);
        // given up with Escape, over a card
        let to = window.card("b");
        window.rt.pointer_down(from[0], from[1]);
        window.frames();
        window.rt.pointer_move(to[0], to[1]);
        window.frames();
        window.key(Key::Escape);
        window.rt.pointer_up(to[0], to[1]);
        window.frames();
        assert_eq!(window.graph().shown().unwrap().into_owned(), before);
    }

    #[test]
    fn a_link_that_cannot_be_made_says_why() {
        let mut window = Window::new(&three(), &[]);
        let (from, to) = (window.handle("ok", "b"), window.card("a"));
        window.drag(from, to);
        assert!(window.after("a").is_empty());
        assert!(window.tree().contains("They would wait for each other"), "{}", window.tree());
        let (from, to) = (window.handle("ok", "c"), window.card(LEAD));
        window.drag(from, to);
        assert!(window.tree().contains("Only a step can take this link"));
    }

    #[test]
    fn the_ko_handle_sends_work_back_or_on() {
        let mut window = Window::new(&three(), &[]);
        let (from, to) = (window.handle("ko", "b"), window.card("a"));
        window.drag(from, to);
        assert_eq!(window.graph().shown().unwrap().member("a").unwrap().after_ko, ["b"]);
        assert!(window.tree().contains("Agent b, if KO, back to Agent a"), "said on the card, as the page: {}", window.tree());
        let (from, to) = (window.handle("ko", "c"), window.card("b"));
        window.drag(from, to);
        assert!(window.graph().canvas.edges().iter().any(|edge| edge.id.as_str() == "ko:c>b"));
        assert!(window.tree().contains("If KO, from Agent c to Agent b"));
    }

    #[test]
    fn a_selected_link_is_removed_and_launch_keeps_its_own() {
        let mut window = Window::new(&three(), &[]);
        let stop = rune_kit::headless::node_graph::edge_label_el_key(KEY, &"a>b".into());
        let at = window.middle(&stop);
        window.click(at);
        window.key(Key::Delete);
        assert!(window.after("b").is_empty());
        let mut ids: Vec<&str> = window.graph().canvas.edges().iter().map(|edge| edge.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(ids, ["start>a", "start>b", "start>c"]);
    }

    #[test]
    fn a_selected_card_is_removed_but_never_the_lead_or_the_launch() {
        let mut window = Window::new(&three(), &[]);
        for id in [LEAD, START] {
            let at = window.card(id);
            window.click(at);
            window.key(Key::Delete);
            assert!(window.graph().canvas.node(&id.into()).is_some(), "{id}");
        }
        let at = window.card("b");
        window.click(at);
        window.key(Key::Delete);
        assert!(window.graph().shown().unwrap().member("b").is_none());
        assert!(window.graph().canvas.node(&"b".into()).is_none());
    }

    #[test]
    fn the_point_under_the_pointer_stays_still_while_zooming() {
        let mut window = Window::new(&forty(), &[]);
        let [x, y, ..] = window.rt.presented("graph-pane").unwrap().0;
        let at = [x + 300.0, y + 200.0];
        for step in 0..3 {
            let under = window.graph().canvas.screen_to_world([300.0, 200.0]);
            let scale = window.graph().canvas.scale();
            match step {
                0 => window.rt.magnify_event(MagnifyEvent::new(0.3).at(at[0], at[1])),
                1 => window.rt.wheel_event(WheelEvent::new(0.0, -40.0).at(at[0], at[1]).mods(Mods { cmd: true, ..Mods::default() })),
                _ => window.rt.magnify_event(MagnifyEvent::new(-0.4).at(at[0], at[1])),
            };
            window.frames();
            assert_ne!(window.graph().canvas.scale(), scale, "step {step} zooms");
            let now = window.graph().canvas.screen_to_world([300.0, 200.0]);
            assert!((now[0] - under[0]).abs() < 0.1 && (now[1] - under[1]).abs() < 0.1, "step {step}: {under:?} {now:?}");
        }
        // the page's limits
        for _ in 0..20 {
            window.rt.magnify_event(MagnifyEvent::new(1.0).at(at[0], at[1]));
        }
        window.frames();
        assert!((window.graph().canvas.scale() - 1.5).abs() < 0.001);
    }

    #[test]
    fn the_wheel_and_a_drag_of_the_ground_pan() {
        let mut window = Window::new(&three(), &[]);
        let before = window.card("a");
        window.rt.wheel_event(WheelEvent::new(0.0, 30.0).at(1000.0, 500.0));
        window.frames();
        assert!((window.card("a")[1] - before[1]).abs() > 20.0);
        let before = window.card("a");
        window.drag([1000.0, 500.0], [950.0, 470.0]);
        let now = window.card("a");
        assert!((now[0] - before[0] + 50.0).abs() < 1.0 && (now[1] - before[1] + 30.0).abs() < 1.0, "{before:?} {now:?}");
    }

    #[test]
    fn keys_reach_every_card_and_move_it() {
        let mut window = Window::new(&forty(), &[]);
        let mut reached = std::collections::HashSet::new();
        let cards: std::collections::HashSet<String> = window.graph().canvas.nodes().iter().map(|node| node.title.clone()).collect();
        for _ in 0..400 {
            // one frame is enough to move the keyboard: a debug build draws 40 cards slowly
            window.rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
            window.rt.frame(1.0 / 60.0);
            if let Some(name) = window.focused().filter(|name| cards.contains(name)) {
                reached.insert(name);
                if reached.len() == cards.len() {
                    break;
                }
            }
        }
        assert_eq!(reached.len(), 42, "{reached:?}");
        let mut window = Window::new(&three(), &[]);
        let at = window.card("c");
        window.click(at);
        let before = window.spot("c");
        window.key(Key::Right);
        let after = window.spot("c");
        assert!((after[0] - before[0] - 20.0).abs() <= 10.0 && after[0] % 20.0 == 0.0, "one step of the grid: {before:?} {after:?}");
        assert_eq!(window.graph().shown().unwrap().member("c").unwrap().upright_spot.unwrap().x, after[0]);
    }

    #[test]
    fn brackets_go_from_card_to_card_and_several_cards_move_together() {
        let mut window = Window::new(&three(), &[]);
        let at = window.card(LEAD);
        window.click(at);
        window.key(Key::Text("]".into()));
        assert!(window.focused().is_some_and(|name| name != "Lena, coordinates the agents"), "{:?}", window.focused());
        // Cmd+A takes all of them, and one drag moves them together
        let [a, b, c] = ["a", "b", "c"].map(|id| window.spot(id));
        window.rt.key(KeyEvent { key: Key::Text("a".into()), mods: Mods { cmd: true, ..Mods::default() } });
        window.frames();
        let at = window.card("c");
        window.drag(at, [at[0] + 100.0, at[1]]);
        for (id, was) in [("a", a), ("b", b), ("c", c)] {
            assert!(window.spot(id)[0] > was[0] + 60.0, "{id} came along: {was:?} {:?}", window.spot(id));
        }
    }

    fn run() -> Value {
        json!({ "id": "r1", "teamId": "t", "teamName": "Release", "members": [
            { "memberId": "a", "step": "done", "verdict": "ko", "reason": "Two tests are red" },
            { "memberId": "b", "step": "waiting" },
            { "memberId": "c", "step": "started" },
        ] })
    }

    #[test]
    fn a_run_says_its_states_on_the_cards_lies_sideways_and_is_read_only() {
        let mut members = three();
        members[0]["onKo"] = json!("lead");
        let mut window = Window::new(&members, &[run()]);
        let at = window.middle("run:r1");
        window.click(at);
        let tree = window.tree();
        for said in ["Agent a, KO: Two tests are red", "Agent b, Held by a KO", "Agent c, At work", "Under way, KO from Agent a"] {
            assert!(tree.contains(said), "{said}: {tree}");
        }
        assert!(window.card("a")[0] < window.card("b")[0], "a column after the other");
        assert!(!tree.contains("if KO"), "a run says what happened, not what would: {tree}");
        assert!(window.rt.find("pull:ok:c").is_none(), "no handle to pull");
        let (from, before) = (window.card("c"), window.spot("c"));
        window.drag(from, [from[0] + 100.0, from[1] + 100.0]);
        assert_eq!(window.spot("c"), before);
        let at = window.middle("edit");
        window.click(at);
        assert!(window.rt.find("pull:ok:c").is_some());
    }

    #[test]
    fn what_was_done_here_stays_when_the_server_speaks_of_something_else() {
        let mut window = Window::new(&three(), &[]);
        let from = window.card("c");
        window.drag(from, [from[0] + 100.0, from[1]]);
        let moved = window.spot("c");
        assert!(window.tree().contains("Changes stay in this window"), "said, since nothing is saved yet");
        window.tell(message(&three(), &[run()]));
        assert_eq!(window.spot("c"), moved);
        // the pipeline itself changed: the server's one is shown, and it is said
        let mut changed = three();
        changed.push(member("d", &[]));
        window.tell(message(&changed, &[]));
        assert!(window.graph().shown().unwrap().member("d").is_some());
        assert!(window.tree().contains("changed on the server"), "{}", window.tree());
    }

    #[test]
    fn news_in_the_middle_of_a_drag_does_not_cut_it() {
        let mut window = Window::new(&three(), &[]);
        let (from, before) = (window.card("c"), window.spot("c"));
        window.rt.pointer_down(from[0], from[1]);
        window.frames();
        window.rt.pointer_move(from[0] + 40.0, from[1]);
        window.frames();
        window.tell(message(&three(), &[run()]));
        window.send.unbounded_send(News::Gone).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        window.frames();
        window.rt.pointer_move(from[0] + 100.0, from[1]);
        window.frames();
        window.rt.pointer_up(from[0] + 100.0, from[1]);
        window.frames();
        assert!(window.spot("c")[0] > before[0] + 80.0, "{before:?} {:?}", window.spot("c"));
    }

    #[test]
    fn a_wait_before_a_step_with_two_links_stands_above_its_card_where_the_links_end() {
        let mut gated = member("c", &["a", "b"]);
        gated["wait"] = json!({ "kind": "you" });
        let mut window = Window::new(&[member("a", &[]), member("b", &[]), gated], &[]);
        let spot = window.graph().spots()["c"];
        let input = window.graph().canvas.port_world_position(&PortEndpoint::new("c", "in")).unwrap();
        assert_eq!(input[1], spot[1] - 40.0, "the links end at the wait, above the card");
        assert!(window.tree().contains("Agent c, waits: Your go"));
        let from = window.card("c");
        window.drag(from, [from[0], from[1] + 80.0]);
        let kept = window.graph().shown().unwrap().member("c").unwrap().upright_spot.expect("kept");
        assert_eq!(kept.y % 20.0, 0.0);
        assert!((kept.y - spot[1] - 80.0 / window.graph().canvas.scale()).abs() <= 10.0, "{spot:?} {}", kept.y);
        assert_eq!(window.graph().spots()["c"], [kept.x, kept.y], "the card is where it was put");
    }

    /// Frames drawn on the GPU, without a window: `cargo test --release -p atrium-rune --features tooling pan_over`.
    #[cfg(all(feature = "tooling", not(debug_assertions)))]
    #[test]
    fn a_pan_over_forty_cards_stays_under_16_ms_a_frame() {
        let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (_send, news) = unbounded();
        let atrium = app(Atrium::new(outbox, news, None, Some(Part::Graph)));
        let mut stepper = atrium.headless_stepper(rune::tooling::HeadlessStepperConfig { size: Some(SIZE), scale: 2.0, ..Default::default() }).expect("a GPU");
        let teams = message(&forty(), &[]);
        stepper.update(|app, tx| Graph::heard(app, &teams, tx));
        for scale in [0.3, 1.0] {
            stepper.update(|app, tx| {
                app.graph.canvas.camera_mut().zoom_at(scale, [600.0, 400.0], tx);
                app.graph.canvas.sync_live_shapes();
            });
            stepper.step_frames(10).expect("frames");
            let before = stepper.state().graph.canvas.screen_to_world([0.0, 0.0]);
            let mut frames: Vec<f64> = (0..300)
                .map(|step| {
                    let way = if (step / 50) % 2 == 0 { 1.0 } else { -1.0 };
                    let started = std::time::Instant::now();
                    stepper.runtime_mut().wheel_event(WheelEvent::new(12.0 * way, 7.0 * way).at(600.0, 400.0));
                    stepper.step_frame().expect("a frame");
                    started.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            stepper.runtime_mut().wheel_event(WheelEvent::new(30.0, 0.0).at(600.0, 400.0));
            stepper.step_frame().expect("a frame");
            assert_ne!(stepper.state().graph.canvas.screen_to_world([0.0, 0.0]), before, "it pans");
            frames.sort_by(f64::total_cmp);
            let [middle, high, worst] = [frames[150], frames[284], frames[299]];
            println!("pan over 40 cards at zoom {scale}: p50 {middle:.2} ms, p95 {high:.2} ms, worst {worst:.2} ms");
            assert!(high < 16.0, "p95 {high} ms at zoom {scale}");
        }
    }

    #[test]
    fn that_the_server_won_stays_said_when_the_card_in_hand_is_let_go() {
        let mut window = Window::new(&three(), &[]);
        let from = window.card("a");
        window.drag(from, [from[0] + 100.0, from[1]]);
        let from = window.card("c");
        window.rt.pointer_down(from[0], from[1]);
        window.frames();
        window.rt.pointer_move(from[0] + 60.0, from[1]);
        window.frames();
        let mut changed = three();
        changed.push(member("d", &[]));
        window.tell(message(&changed, &[]));
        window.rt.pointer_up(from[0] + 60.0, from[1]);
        window.frames();
        assert!(window.graph().shown().unwrap().member("d").is_some());
        assert!(window.tree().contains("changed on the server"), "{}", window.tree());
    }

    #[test]
    fn a_link_is_made_by_the_keys_from_one_dot_to_another() {
        let mut window = Window::new(&three(), &[]);
        let mut card = String::new();
        let mut started = false;
        for _ in 0..80 {
            window.key(Key::Tab);
            let Some(name) = window.focused() else { continue };
            if name.starts_with("Agent ") {
                card = name;
            } else if !started && card == "Agent c" && name == "OK output port" {
                window.key(Key::Enter);
                started = true;
            } else if started && card == "Agent b" && name == "Link input port" {
                window.key(Key::Enter);
                break;
            }
        }
        assert_eq!(window.after("b"), ["a", "c"]);
    }

    #[test]
    fn a_pan_or_a_zoom_in_the_middle_of_a_pull_leaves_the_drop_under_the_pointer() {
        for zoom in [false, true] {
            let mut window = Window::new(&three(), &[]);
            let from = window.handle("ok", "b");
            let held = [from[0] + 20.0, from[1] + 20.0];
            window.rt.pointer_down(from[0], from[1]);
            window.frames();
            window.rt.pointer_move(held[0], held[1]);
            window.frames();
            if zoom {
                window.rt.magnify_event(MagnifyEvent::new(-0.3).at(200.0, 200.0));
            } else {
                window.rt.wheel_event(WheelEvent::new(-300.0, 0.0).at(held[0], held[1]));
            }
            window.frames();
            let target = window.card("c");
            window.rt.pointer_move(target[0], target[1]);
            window.frames();
            window.rt.pointer_up(target[0], target[1]);
            window.frames();
            assert_eq!(window.after("c"), ["b"], "zoom {zoom}, let go at {target:?}: {:?}", window.graph().note);
        }
    }

    #[test]
    fn what_the_server_took_back_is_said_on_that_pipeline_only() {
        let two = |name: &str, more: bool| {
            let mut members = three();
            if more {
                members.push(member("d", &[]));
            }
            let team = |id: &str, name: &str, members: &[Value]| json!({ "id": id, "name": name, "lead": { "name": "Lena" }, "members": members });
            json!({ "t": "teams", "state": { "teams": [team("t", name, &members), team("u", "Other", &three())], "runs": [] } }).to_string()
        };
        let mut window = Window::new(&three(), &[]);
        window.tell(two("Release", false));
        let from = window.card("a");
        window.drag(from, [from[0] + 100.0, from[1]]);
        let other = window.middle("team:u");
        window.click(other);
        window.tell(two("Release", true));
        assert!(!window.tree().contains("is gone"), "not about this one: {}", window.tree());
        let back = window.middle("team:t");
        window.click(back);
        assert!(window.tree().contains("changed on the server"), "said where it happened: {}", window.tree());
        // once seen and left, it is not said again
        let other = window.middle("team:u");
        window.click(other);
        let back = window.middle("team:t");
        window.click(back);
        assert!(!window.tree().contains("is gone"), "{}", window.tree());
    }

    #[test]
    fn a_pipeline_changed_here_and_removed_by_the_server_is_named() {
        let mut window = Window::new(&three(), &[]);
        let from = window.card("a");
        window.drag(from, [from[0] + 100.0, from[1]]);
        let other = json!({ "id": "u", "name": "Other", "lead": { "name": "Lena" }, "members": three() });
        window.tell(json!({ "t": "teams", "state": { "teams": [other], "runs": [] } }).to_string());
        assert!(window.tree().contains("Release was removed on the server: what was changed here is gone."), "{}", window.tree());
    }

    #[test]
    fn launch_pulled_onto_a_step_it_already_starts_changes_nothing() {
        let mut window = Window::new(&three(), &[]);
        let (from, to) = (window.handle("ok", START), window.card("a"));
        window.drag(from, to);
        assert!(!window.tree().contains("nothing is saved"), "{}", window.tree());
        // onto one that waits, it clears the wait
        let (from, to) = (window.handle("ok", START), window.card("b"));
        window.drag(from, to);
        assert!(window.after("b").is_empty());
        assert!(window.tree().contains("nothing is saved"));
    }

    #[test]
    fn a_long_wait_name_is_cut_to_two_lines_as_on_the_page() {
        let long = json!({ "kind": "you", "label": "Your review of the whole release before anything goes out to anyone" });
        // b has one link: its wait is on it; c has two: its wait stands before its card
        let (mut b, mut c) = (member("b", &["a"]), member("c", &["a", "x"]));
        b["wait"] = long.clone();
        c["wait"] = long;
        let run = json!({ "id": "r1", "teamId": "t", "teamName": "Release", "members": [] });
        let mut window = Window::new(&[member("a", &[]), member("x", &[]), b, c], &[run]);
        for (sideways, wide) in [(false, 160.0), (true, 88.0)] {
            if sideways {
                let at = window.middle("run:r1");
                window.click(at);
                assert!(window.card("a")[0] < window.card("b")[0]);
            }
            for id in ["b", "c"] {
                let [_, _, width, height] = window.rt.presented(&format!("wait:{id}")).expect(id).0;
                let zoom = window.graph().canvas.scale();
                assert!(width <= wide * zoom + 1.0, "{id}, sideways {sideways}: {width} wide");
                assert!(height > 25.0 * zoom && height <= 40.0 * zoom, "{id}, sideways {sideways}: two lines, {height}");
            }
        }
    }

    #[test]
    fn with_no_pipeline_it_says_so() {
        let mut window = Window::new(&three(), &[]);
        window.tell(json!({ "t": "teams", "state": { "teams": [], "runs": [] } }).to_string());
        assert!(window.tree().contains("No pipeline yet"), "{}", window.tree());
    }
}
