//! The pipeline graph, without a canvas: what the server says of the pipelines, where the page puts each card, which
//! links there are, which may be made, and what a run says on each card. The same rules as `src/state/teams.ts` and
//! `shared/teams.ts`: a change there is carried here.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;

/// The ids of the two cards that are not steps.
pub const LEAD: &str = "lead";
pub const START: &str = "start";

pub const NODE_WIDTH: f32 = 240.0;
pub const NODE_HEIGHT: f32 = 96.0;
pub const START_HEIGHT: f32 = 40.0;
/// the launch sits a little under the middle in a run laid sideways, level with the cards beside it
pub const START_DROP: f32 = 16.0;

/// The heights a layout plans for, and the space between two rows.
#[derive(Clone, Copy)]
pub struct Sizes {
    pub height: f32,
    pub lead: f32,
    pub row: f32,
}

pub const UPRIGHT: Sizes = Sizes { height: 66.0, lead: 52.0, row: 72.0 };
pub const EDIT: Sizes = Sizes { height: 60.0, lead: 64.0, row: 64.0 };
const GAP_ACROSS: f32 = 20.0;
const GAP_LEAD: f32 = 16.0;
const GAP_START: f32 = 40.0;
const COLUMN: f32 = 380.0;
const ROW: f32 = 110.0;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Wait {
    pub kind: String,
    pub label: Option<String>,
    pub event: Option<String>,
    pub minutes: Option<u32>,
    pub from: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Script {
    pub command: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub job: String,
    pub command: String,
    pub model: String,
    pub after: Vec<String>,
    pub after_any: bool,
    pub after_ko: Vec<String>,
    pub on_ko: Option<String>,
    pub wait: Option<Wait>,
    pub script: Option<Script>,
    pub spot: Option<Spot>,
    pub upright_spot: Option<Spot>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Lead {
    pub name: String,
    pub spot: Option<Spot>,
    pub upright_spot: Option<Spot>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub lead: Lead,
    pub members: Vec<Member>,
    pub start: Option<Spot>,
    pub upright_start: Option<Spot>,
}

impl Team {
    pub fn member(&self, id: &str) -> Option<&Member> {
        self.members.iter().find(|member| member.id == id)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunMember {
    pub member_id: String,
    pub step: String,
    pub verdict: Option<String>,
    pub reason: Option<String>,
    pub late: bool,
    pub approved: bool,
    pub return_to: Option<String>,
    pub takes_back: Option<Vec<String>>,
}

/// The pipeline as a run keeps it, so that editing the pipeline leaves the run as it was.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Crew {
    pub lead: Lead,
    pub members: Vec<Member>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Run {
    pub id: String,
    pub team_id: String,
    pub team_name: String,
    pub members: Vec<RunMember>,
    pub crew: Option<Crew>,
    pub ended: bool,
    pub halted: bool,
}

impl Run {
    pub fn member(&self, id: &str) -> Option<&RunMember> {
        self.members.iter().find(|member| member.member_id == id)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Teams {
    pub teams: Vec<Team>,
    pub runs: Vec<Run>,
}

/// The server's message about the pipelines, `{t: "teams", state}`; None for any other.
pub fn parse(text: &str) -> Option<Teams> {
    #[derive(Deserialize)]
    struct Message {
        t: String,
        state: Teams,
    }
    let message: Message = serde_json::from_str(text).ok()?;
    (message.t == "teams").then_some(message.state)
}

/// How far from the launch each step is: one more than the furthest it waits for.
fn depths(members: &[Member]) -> HashMap<&str, i32> {
    fn depth<'a>(id: &'a str, by_id: &HashMap<&'a str, &'a Member>, known: &mut HashMap<&'a str, i32>, trail: &mut HashSet<&'a str>) -> i32 {
        if let Some(depth) = known.get(id) {
            return *depth;
        }
        if !trail.insert(id) {
            return 1;
        }
        let after: Vec<&str> =
            by_id.get(id).map(|member| member.after.iter().filter_map(|other| by_id.get_key_value(other.as_str()).map(|(id, _)| *id)).collect()).unwrap_or_default();
        let value = after.iter().map(|other| 1 + depth(other, by_id, known, trail)).max().unwrap_or(1);
        known.insert(id, value);
        value
    }
    let by_id: HashMap<&str, &Member> = members.iter().map(|member| (member.id.as_str(), member)).collect();
    let mut known = HashMap::new();
    for member in members {
        depth(&member.id, &by_id, &mut known, &mut HashSet::new());
    }
    // one that waits for nobody moves up to just before the first it feeds
    members
        .iter()
        .map(|member| {
            let own = known[member.id.as_str()];
            let next = members.iter().filter(|other| other.after.contains(&member.id)).map(|other| known[other.id.as_str()]).min();
            let pulled = match next {
                Some(next) if member.after.is_empty() => own.max(next - 1),
                _ => own,
            };
            (member.id.as_str(), pulled)
        })
        .collect()
}

pub type Spots = HashMap<String, [f32; 2]>;

/// One centred column: the lead, the launch, then a row for each depth.
pub fn upright_spots(team: &Team, size: Sizes) -> Spots {
    let depth = depths(&team.members);
    let mut rows: Vec<(i32, Vec<&str>)> = Vec::new();
    for member in &team.members {
        let own = depth[member.id.as_str()];
        match rows.iter_mut().find(|(row, _)| *row == own) {
            Some((_, ids)) => ids.push(&member.id),
            None => rows.push((own, vec![&member.id])),
        }
    }
    rows.sort_by_key(|(depth, _)| *depth);
    let half = NODE_WIDTH / 2.0;
    let start = size.lead + GAP_LEAD;
    let gated = rows.first().is_some_and(|(top, _)| team.members.iter().any(|member| depth[member.id.as_str()] == *top && member.wait.is_some()));
    let first = start + START_HEIGHT + if gated { size.row } else { GAP_START };
    let mut spots = Spots::from([(LEAD.to_owned(), [-half, 0.0]), (START.to_owned(), [-half, start])]);
    for (index, (_, ids)) in rows.iter().enumerate() {
        for (place, id) in ids.iter().enumerate() {
            let x = ((place as f32 - (ids.len() - 1) as f32 / 2.0) * (NODE_WIDTH + GAP_ACROSS) - half).round();
            spots.insert((*id).to_owned(), [x, first + index as f32 * (size.height + size.row)]);
        }
    }
    // a step alone before a row stands over the one that only follows it
    for (own, ids) in &rows {
        let below = rows.iter().find(|(row, _)| *row == own + 1).map_or(0, |(_, ids)| ids.len());
        let [only] = ids[..] else { continue };
        let next: Vec<&Member> = team.members.iter().filter(|member| depth[member.id.as_str()] == own + 1 && member.after.iter().any(|other| other == only)).collect();
        if next.len() == 1 && below > 1 {
            let x = spots[&next[0].id][0];
            spots.get_mut(only).expect("placed")[0] = x;
        }
    }
    spots
}

/// Rows pushed down so that no card covers the one under it, with the height each really has.
fn spread_rows(spots: Spots, heights: &HashMap<String, f32>, size: Sizes) -> Spots {
    let planned = |id: &str| match id {
        LEAD => size.lead,
        START => START_HEIGHT,
        _ => size.height,
    };
    let mut rows: Vec<f32> = spots.values().map(|spot| spot[1]).collect();
    rows.sort_by(f32::total_cmp);
    rows.dedup();
    let mut moved: Vec<f32> = rows.first().copied().into_iter().collect();
    for pair in rows.windows(2) {
        let (above, y) = (pair[0], pair[1]);
        let ids: Vec<&String> = spots.iter().filter(|(_, spot)| spot[1] == above).map(|(id, _)| id).collect();
        let gap = y - above - ids.iter().map(|id| planned(id)).fold(0.0, f32::max);
        let tallest = ids.iter().map(|id| heights.get(*id).copied().unwrap_or_else(|| planned(id))).fold(0.0, f32::max);
        moved.push(moved.last().expect("a first row") + (y - above).max(tallest + gap));
    }
    spots.into_iter().map(|(id, [x, y])| (id, [x, moved[rows.iter().position(|row| *row == y).expect("its row")]])).collect()
}

/// The places of the pipeline being edited: laid upright, what the user moved where they put it.
pub fn edit_spots(team: &Team, heights: &HashMap<String, f32>) -> Spots {
    let mut spots = spread_rows(upright_spots(team, EDIT), heights, EDIT);
    let kept = [(START, team.upright_start), (LEAD, team.lead.upright_spot)].into_iter().chain(team.members.iter().map(|member| (member.id.as_str(), member.upright_spot)));
    for (id, spot) in kept {
        if let Some(Spot { x, y }) = spot {
            spots.insert(id.to_owned(), [x, y]);
        }
    }
    spots
}

/// A run on a narrow panel: upright, rows spread for the cards' heights.
pub fn run_upright_spots(team: &Team, heights: &HashMap<String, f32>) -> Spots {
    spread_rows(upright_spots(team, UPRIGHT), heights, UPRIGHT)
}

/// A run laid sideways: a column for each depth, a step on the row of the one it follows.
pub fn flow_spots(team: &Team) -> Spots {
    let depth = depths(&team.members);
    let mut ordered: Vec<&Member> = team.members.iter().collect();
    ordered.sort_by_key(|member| (depth[member.id.as_str()], member.after.is_empty()));
    let mut taken: HashSet<(i32, i32)> = HashSet::new();
    let mut row_of: HashMap<&str, i32> = HashMap::new();
    let mut spots = Spots::new();
    for member in ordered {
        let column = depth[member.id.as_str()];
        let mut before: Vec<i32> = member.after.iter().filter_map(|other| row_of.get(other.as_str()).copied()).collect();
        before.sort_unstable();
        let wanted = if before.is_empty() { 0 } else { before[(before.len() - 1) / 2] };
        let used = |row: i32| taken.contains(&(column, row));
        let mut row = wanted;
        let mut distance = 1;
        while used(row) {
            row = if !used(wanted + distance) || wanted - distance < 0 || used(wanted - distance) { wanted + distance } else { wanted - distance };
            distance += 1;
        }
        taken.insert((column, row));
        row_of.insert(&member.id, row);
        let at = member.spot.map_or([column as f32 * COLUMN, row as f32 * ROW], |spot| [spot.x, spot.y]);
        spots.insert(member.id.clone(), at);
    }
    // one that waits for nobody and feeds several stands between them
    for member in &team.members {
        if member.spot.is_some() || !member.after.is_empty() {
            continue;
        }
        let fed: Vec<f32> = team.members.iter().filter(|each| each.after.contains(&member.id)).map(|each| spots[&each.id][1]).collect();
        if fed.len() < 2 {
            continue;
        }
        let own = spots[&member.id];
        let y = (fed.iter().copied().fold(f32::INFINITY, f32::min) + fed.iter().copied().fold(f32::NEG_INFINITY, f32::max)) / 2.0;
        if team.members.iter().all(|each| each.id == member.id || spots[&each.id][0] != own[0] || (spots[&each.id][1] - y).abs() >= ROW) {
            spots.insert(member.id.clone(), [own[0], y]);
        }
    }
    let fold = |axis: usize, pick: fn(f32, f32) -> f32| spots.values().map(|spot| spot[axis]).reduce(pick);
    let top = fold(1, f32::min).unwrap_or(0.0);
    let bottom = fold(1, f32::max).unwrap_or(0.0);
    let left = fold(0, f32::min).unwrap_or(COLUMN);
    let start = team.start.map_or([left - COLUMN, ((top + bottom) / 2.0).round() + START_DROP], |spot| [spot.x, spot.y]);
    let lead = team.lead.spot.map_or([left - COLUMN, top - ROW * 1.4], |spot| [spot.x, spot.y]);
    spots.insert(START.to_owned(), start);
    spots.insert(LEAD.to_owned(), lead);
    spots
}

#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

pub fn bounds(spots: &Spots) -> Bounds {
    let fold = |axis: usize, pick: fn(f32, f32) -> f32| spots.values().map(|spot| spot[axis]).reduce(pick).unwrap_or(0.0);
    let (left, top) = (fold(0, f32::min), fold(1, f32::min));
    Bounds { left, top, width: fold(0, f32::max) + NODE_WIDTH - left, height: fold(1, f32::max) + NODE_HEIGHT - top }
}

/// The least and most zoom a run or the editor opens at.
pub const RUN_ZOOM: [f32; 2] = [0.85, 1.0];
pub const EDIT_ZOOM: [f32; 2] = [0.8, 1.0];
const PAD_SIDE: f32 = 32.0;
const PAD_ENDS: f32 = 64.0;

/// What is seen: a point of the graph is at `point * zoom + (x, y)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

/// The zoom at which the whole graph fits.
pub fn fit_zoom(bounds: Bounds, [width, height]: [f32; 2]) -> f32 {
    ((width - PAD_SIDE * 2.0) / bounds.width).min((height - PAD_ENDS * 2.0) / bounds.height)
}

fn view(bounds: Bounds, size: [f32; 2], [least, most]: [f32; 2]) -> View {
    let zoom = fit_zoom(bounds, size).clamp(least, most);
    let [width, height] = size;
    let tall = bounds.height * zoom > height - PAD_ENDS * 2.0;
    let y = if tall { PAD_ENDS } else { (height - bounds.height * zoom) / 2.0 };
    View { zoom, x: ((width - bounds.width * zoom) / 2.0 - bounds.left * zoom).round(), y: (y - bounds.top * zoom).round() }
}

pub fn run_view(bounds: Bounds, size: [f32; 2]) -> View {
    view(bounds, size, RUN_ZOOM)
}

pub fn edit_view(bounds: Bounds, size: [f32; 2]) -> View {
    view(bounds, size, EDIT_ZOOM)
}

/// `other` waits, directly or not, for `id`.
fn is_downstream(members: &[Member], id: &str, other: &str) -> bool {
    let mut seen = HashSet::new();
    let mut to_see = vec![other];
    while let Some(current) = to_see.pop() {
        if !seen.insert(current) {
            continue;
        }
        let Some(own) = members.iter().find(|member| member.id == current) else { continue };
        if own.after.iter().any(|each| each == id) {
            return true;
        }
        to_see.extend(own.after.iter().map(String::as_str));
    }
    false
}

/// The KOs that start a step, rather than sending it its work back.
fn ko_starts<'a>(members: &[Member], member: &'a Member) -> Vec<&'a String> {
    member.after_ko.iter().filter(|other| !is_downstream(members, &member.id, other)).collect()
}

/// Its wait is drawn on the one link that leads to it, not on the card.
pub fn gate_on_link(members: &[Member], member: &Member) -> bool {
    member.wait.is_some() && member.after.len() <= 1 && ko_starts(members, member).is_empty()
}

/// The names of the steps a KO of this one sends back to work, and whether one of them takes over further on.
pub fn sends_to<'a>(members: &'a [Member], id: &str) -> (Vec<&'a Member>, bool) {
    let targets = members.iter().filter(|each| each.after_ko.iter().any(|from| from == id));
    let (back, forward): (Vec<_>, Vec<_>) = targets.partition(|each| is_downstream(members, &each.id, id));
    (back, !forward.is_empty())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub from: String,
    pub to: String,
    /// from the KO output: the work sent back, or taken over
    pub ko: bool,
}

impl Link {
    pub fn id(&self) -> String {
        format!("{}{}>{}", if self.ko { "ko:" } else { "" }, self.from, self.to)
    }
}

/// Every link the page draws, in its order. A KO that sends work back is not one: the card that gives it says so (`sends_to`).
pub fn links(team: &Team) -> Vec<Link> {
    let mut links = Vec::new();
    for member in &team.members {
        let link = |from: &str, ko: bool| Link { from: from.to_owned(), to: member.id.clone(), ko };
        if !member.after.is_empty() {
            links.extend(member.after.iter().map(|from| link(from, false)));
        } else if ko_starts(&team.members, member).is_empty() {
            links.push(link(START, false));
        }
        links.extend(member.after_ko.iter().filter(|from| !is_downstream(&team.members, &member.id, from)).map(|from| link(from, true)));
    }
    links
}

/// Why a link cannot be made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Refusal {
    Own,
    Place,
    Linked,
    Next,
    Swap,
    Loop,
    Ko,
}

impl Refusal {
    pub fn words(self) -> &'static str {
        match self {
            Self::Own => "A step cannot link to itself",
            Self::Place => "Only a step can take this link",
            Self::Linked => "Already linked",
            Self::Next => "Already starts after this step",
            Self::Swap => "Already sends its KO here",
            Self::Loop => "They would wait for each other",
            Self::Ko => "Already starts on its KO",
        }
    }
}

/// `other` is `id`, or `id` waits for it, directly or not.
fn waits_on(members: &[Member], id: &str, other: &str) -> bool {
    id == other || is_downstream(members, other, id)
}

pub fn refusal(team: &Team, from: &str, to: &str, ko: bool) -> Option<Refusal> {
    if from == to {
        return Some(Refusal::Own);
    }
    let source = team.member(from);
    // only the launch may start an OK link without being a step
    let Some(target) = team.member(to).filter(|_| source.is_some() || (!ko && from == START)) else { return Some(Refusal::Place) };
    let source = source?;
    let has = |ids: &[String], id: &str| ids.iter().any(|each| each == id);
    if ko {
        if has(&target.after_ko, from) {
            Some(Refusal::Linked)
        } else if has(&target.after, from) {
            Some(Refusal::Next)
        } else {
            has(&source.after_ko, to).then_some(Refusal::Swap)
        }
    } else if has(&target.after, from) {
        Some(Refusal::Linked)
    } else if has(&target.after_ko, from) {
        Some(Refusal::Ko)
    } else {
        waits_on(&team.members, from, to).then_some(Refusal::Loop)
    }
}

/// The pipeline with this link, or why not.
pub fn link(team: &Team, from: &str, to: &str, ko: bool) -> Result<Team, Refusal> {
    if let Some(why) = refusal(team, from, to, ko) {
        return Err(why);
    }
    let mut next = team.clone();
    for member in &mut next.members {
        if member.id == to {
            match (ko, from) {
                (true, _) => member.after_ko.push(from.to_owned()),
                (false, START) => member.after.clear(),
                (false, _) => member.after.push(from.to_owned()),
            }
        } else if ko && member.id == from {
            member.on_ko = None;
        }
    }
    Ok(next)
}

/// The pipeline without the link of this id (`Link::id`).
pub fn unlink(team: &Team, id: &str) -> Team {
    let (ko, pair) = match id.strip_prefix("ko:") {
        Some(pair) => (true, pair),
        None => (false, id),
    };
    let mut next = team.clone();
    if let Some((from, to)) = pair.split_once('>') {
        for member in next.members.iter_mut().filter(|member| member.id == to) {
            if ko { &mut member.after_ko } else { &mut member.after }.retain(|each| each != from);
        }
    }
    next
}

pub fn without_member(team: &Team, id: &str) -> Team {
    let mut next = team.clone();
    next.members.retain(|member| member.id != id);
    for member in &mut next.members {
        member.after.retain(|each| each != id);
        member.after_ko.retain(|each| each != id);
        // a wait for its pull request has nothing left to wait for: it becomes a go
        if let Some(wait) = &mut member.wait
            && wait.from.as_deref() == Some(id)
        {
            *wait = Wait { kind: "you".into(), label: wait.label.take(), event: None, minutes: None, from: None };
        }
    }
    next
}

/// The card was put there by hand: kept, over its automatic place.
pub fn place(team: &mut Team, id: &str, [x, y]: [f32; 2]) {
    let spot = Some(Spot { x: x.round(), y: y.round() });
    match id {
        START => team.upright_start = spot,
        LEAD => team.lead.upright_spot = spot,
        _ => team.members.iter_mut().filter(|member| member.id == id).for_each(|member| member.upright_spot = spot),
    }
}

/// The steps whose KO keeps this one from starting.
pub fn held_by_ko(team: &Team, run: &Run, id: &str) -> Vec<String> {
    let (Some(own), Some(live)) = (team.member(id), run.member(id)) else { return Vec::new() };
    if live.step != "waiting" && live.step != "ready" && live.takes_back.is_none() {
        return Vec::new();
    }
    own.after
        .iter()
        .filter(|other| {
            let blocks = team.member(other).is_some_and(|waited| waited.on_ko.as_deref() != Some("continue"));
            blocks && run.member(other).is_some_and(|each| each.step == "done" && each.verdict.as_deref() == Some("ko"))
        })
        .cloned()
        .collect()
}

/// Whether a step is at work on the KO of another, or will be given it back.
pub(super) fn ko_taken(team: &Team, run: &Run, id: &str) -> bool {
    if run.member(id).is_some_and(|member| member.takes_back.is_some()) {
        return true;
    }
    run.members.iter().any(|each| {
        each.member_id != id
            && matches!(each.step.as_str(), "started" | "blocked" | "interrupted")
            && (each.return_to.as_deref() == Some(id) || team.member(&each.member_id).is_some_and(|own| own.after_ko.iter().any(|from| from == id)))
    })
}

/// The colour of what a run says on a card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tone {
    Held,
    Ok,
    Ko,
    Ask,
    Work,
    Wait,
}

/// What a run says on the card of a step: nothing while it only waits for the steps before.
pub fn state_of(team: &Team, run: &Run, id: &str) -> Option<(Tone, &'static str)> {
    let live = run.member(id)?;
    let own = team.member(id)?;
    if !held_by_ko(team, run, id).is_empty() {
        return Some((Tone::Held, "Held by a KO"));
    }
    Some(match live.step.as_str() {
        "done" if live.verdict.as_deref() == Some("ko") => (Tone::Ko, "KO"),
        "done" => (Tone::Ok, "OK"),
        "started" if live.late => (Tone::Ask, "Late"),
        "started" if own.script.is_some() => (Tone::Work, "Running"),
        "started" => (Tone::Work, "At work"),
        "ready" if own.wait.as_ref().is_some_and(|wait| wait.kind != "you") => (Tone::Wait, "Waits"),
        "ready" => (Tone::Ask, "Waits for your go"),
        "blocked" => (Tone::Ask, "Blocked"),
        "failed" => (Tone::Ko, "Error"),
        "interrupted" => (Tone::Ko, "Interrupted"),
        _ => return None,
    })
}

/// Where the whole run stands, and the step whose KO holds it with nobody on it.
pub fn run_line(team: &Team, run: &Run) -> (&'static str, Option<String>) {
    let finished = !run.members.is_empty() && run.members.iter().all(|member| member.step == "done" || member.step == "failed");
    let line = if run.ended {
        "Ended"
    } else if run.halted {
        "Stopped"
    } else if finished {
        "All done"
    } else if run.members.iter().any(|member| member.step == "failed") {
        "Stopped on an error"
    } else {
        "Under way"
    };
    let holding = run.members.iter().find(|member| {
        member.verdict.as_deref() == Some("ko")
            && !ko_taken(team, run, &member.member_id)
            && run.members.iter().any(|other| held_by_ko(team, run, &other.member_id).contains(&member.member_id))
    });
    (line, holding.map(|member| member.member_id.clone()))
}

/// The side of a card a link leaves or reaches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// The two control points of a link's curve, as the page draws it (`getBezierPath`, curvature 0.25).
pub fn controls(from: [f32; 2], from_side: Side, to: [f32; 2], to_side: Side) -> ([f32; 2], [f32; 2]) {
    fn control([x, y]: [f32; 2], side: Side, other: [f32; 2]) -> [f32; 2] {
        let reach = |ahead: f32| if ahead >= 0.0 { 0.5 * ahead } else { 0.25 * 25.0 * (-ahead).sqrt() };
        match side {
            Side::Right => [x + reach(other[0] - x), y],
            Side::Left => [x - reach(x - other[0]), y],
            Side::Bottom => [x, y + reach(other[1] - y)],
            Side::Top => [x, y - reach(y - other[1])],
        }
    }
    (control(from, from_side, to), control(to, to_side, from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const PAGE_UPRIGHT: [[f32; 2]; 6] = [[-120.0, 0.0], [-120.0, 80.0], [-120.0, 160.0], [-250.0, 284.0], [10.0, 284.0], [-120.0, 408.0]];
    const PAGE_FLOW: [[f32; 2]; 6] = [[0.0, -154.0], [0.0, 71.0], [380.0, 55.0], [760.0, 0.0], [760.0, 110.0], [1140.0, 0.0]];

    fn member(id: &str, after: &[&str]) -> Value {
        json!({ "id": id, "name": id, "after": after })
    }

    fn team(members: Vec<Value>) -> Team {
        serde_json::from_value(json!({ "id": "t", "name": "T", "lead": { "name": "Bob" }, "members": members })).expect("a team")
    }

    fn with(mut value: Value, extra: Value) -> Value {
        value.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        value
    }

    fn after<'a>(team: &'a Team, id: &str) -> &'a [String] {
        &team.member(id).unwrap().after
    }

    #[test]
    fn the_servers_message_about_pipelines_is_read() {
        let text = json!({ "t": "teams", "state": { "teams": [{ "id": "t", "name": "T", "lead": { "name": "Bob" }, "members": [with(member("a", &[]), json!({ "wait": { "kind": "you" }, "script": { "command": "make" }, "unknown": 1 }))] }], "runs": [{ "id": "r", "teamId": "t", "teamName": "T", "members": [{ "memberId": "a", "step": "done", "verdict": "ko", "reason": "red" }] }] } });
        let read = parse(&text.to_string()).expect("read");
        assert_eq!(read.teams[0].members[0].script.as_ref().unwrap().command, "make");
        assert_eq!(read.runs[0].members[0].verdict.as_deref(), Some("ko"));
        assert_eq!(parse(r#"{"t":"journal"}"#), None);
        assert_eq!(parse(r#"{"t":"teams","state":{"teams":3}}"#), None);
    }

    #[test]
    fn upright_spots_stack_lead_launch_and_steps_in_one_column_parallel_steps_side_by_side() {
        let spots = upright_spots(&team(vec![member("a", &[]), member("b", &["a"]), member("c", &["a"]), member("d", &["b", "c"])]), UPRIGHT);
        let centre = |id: &str| spots[id][0] + NODE_WIDTH / 2.0;
        for id in [LEAD, START, "a", "d"] {
            assert_eq!(centre(id), 0.0, "{id}");
        }
        assert_eq!(centre("b"), -centre("c"));
        assert_eq!(spots["b"][1], spots["c"][1]);
        let order: Vec<f32> = [LEAD, START, "a", "b", "d"].iter().map(|id| spots[*id][1]).collect();
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    }

    #[test]
    fn the_places_are_the_pages_to_the_point() {
        // what src/state/teams.ts gives for the same pipeline: node -e on uprightSpots and flowSpots
        let shape = team(vec![member("a", &[]), member("b", &["a"]), member("c", &["a"]), member("d", &["b", "c"])]);
        let spots = upright_spots(&shape, EDIT);
        assert_eq!([spots[LEAD], spots[START], spots["a"], spots["b"], spots["c"], spots["d"]], PAGE_UPRIGHT);
        let spots = flow_spots(&shape);
        assert_eq!([spots[LEAD], spots[START], spots["a"], spots["b"], spots["c"], spots["d"]], PAGE_FLOW);
    }

    #[test]
    fn the_places_the_user_moved_win_in_each_layout() {
        let moved = team(vec![with(member("a", &[]), json!({ "spot": { "x": 900, "y": 40 }, "uprightSpot": { "x": 7, "y": 300 } }))]);
        assert_eq!(flow_spots(&moved)["a"], [900.0, 40.0]);
        assert_eq!(edit_spots(&moved, &HashMap::new())["a"], [7.0, 300.0]);
    }

    #[test]
    fn a_taller_card_pushes_the_rows_under_it() {
        let shape = team(vec![member("a", &[]), member("b", &["a"])]);
        let flat = edit_spots(&shape, &HashMap::new());
        let tall = edit_spots(&shape, &HashMap::from([("a".to_owned(), EDIT.height + 44.0)]));
        assert_eq!(tall["a"], flat["a"]);
        assert_eq!(tall["b"][1], flat["b"][1] + 44.0);
    }

    #[test]
    fn an_agent_stays_on_the_row_of_the_one_it_follows_and_before_the_one_it_feeds() {
        let spots = flow_spots(&team(vec![member("a", &[]), member("b", &[]), member("c", &["b"]), member("d", &["c", "a"])]));
        assert_eq!(spots["c"][1], spots["b"][1]);
        assert_eq!(spots["d"][1], spots["c"][1]);
        let spots = flow_spots(&team(vec![member("a", &[]), member("b", &["a"]), member("q", &[]), member("c", &["b", "q"])]));
        assert_eq!(spots["q"][0], spots["b"][0]);
    }

    #[test]
    fn a_run_is_kept_between_085_and_1_centred_from_the_top_when_taller_than_the_panel() {
        let bounds = bounds(&upright_spots(&team(vec![member("a", &[]), member("b", &["a"]), member("c", &["b"])]), UPRIGHT));
        let narrow = run_view(bounds, [420.0, 500.0]);
        assert_eq!((narrow.zoom, narrow.y), (0.85, 64.0));
        assert_eq!((narrow.x + (bounds.left + bounds.width / 2.0) * narrow.zoom).round(), 210.0);
        assert_eq!(run_view(bounds, [1200.0, 1400.0]).zoom, 1.0);
        assert_eq!(edit_view(bounds, [360.0, 300.0]).zoom, 0.8);
    }

    #[test]
    fn a_link_adds_a_wait_refuses_loops_and_launch_clears_the_waits() {
        let base = team(vec![member("a", &[]), member("b", &["a"])]);
        for (from, to) in [("b", "a"), ("a", "b"), ("a", "a")] {
            assert!(link(&base, from, to, false).is_err(), "{from} {to}");
        }
        let three = team(vec![member("a", &[]), member("b", &[]), member("c", &[])]);
        assert_eq!(after(&link(&three, "a", "c", false).unwrap(), "c"), ["a"]);
        assert!(after(&link(&base, START, "b", false).unwrap(), "b").is_empty());
    }

    #[test]
    fn a_refused_link_says_why() {
        let base = team(vec![member("dev", &[]), member("qa", &["dev"]), with(member("fix", &[]), json!({ "afterKo": ["qa"] })), member("ship", &[])]);
        let why = |from: &str, to: &str, ko: bool| refusal(&base, from, to, ko);
        assert_eq!(why("ship", "dev", true), None);
        assert_eq!(why("qa", "dev", true), None);
        assert_eq!(why("dev", "dev", true), Some(Refusal::Own));
        for (from, to) in [("dev", LEAD), ("dev", START), ("dev", "gone"), (START, "dev"), (LEAD, "dev")] {
            assert_eq!(why(from, to, true), Some(Refusal::Place), "{from} {to}");
        }
        assert_eq!(why("qa", "fix", true), Some(Refusal::Linked));
        assert_eq!(why("dev", "qa", true), Some(Refusal::Next));
        assert_eq!(why("fix", "qa", true), Some(Refusal::Swap));
        assert_eq!(why("dev", "qa", false), Some(Refusal::Linked));
        assert_eq!(why("qa", "dev", false), Some(Refusal::Loop));
        assert_eq!(why("qa", "fix", false), Some(Refusal::Ko));
    }

    #[test]
    fn a_ko_link_replaces_the_choice_made_before_and_links_are_removed_by_their_id() {
        let base = team(vec![member("dev", &[]), with(member("qa", &["dev"]), json!({ "onKo": "continue" }))]);
        let sent = link(&base, "qa", "dev", true).unwrap();
        assert_eq!(sent.member("dev").unwrap().after_ko, ["qa"]);
        assert_eq!(sent.member("qa").unwrap().on_ko, None);
        assert!(unlink(&sent, "ko:qa>dev").member("dev").unwrap().after_ko.is_empty());
        assert!(unlink(&sent, "dev>qa").member("qa").unwrap().after.is_empty());
    }

    #[test]
    fn a_removed_step_leaves_no_link_and_no_wait_behind() {
        let base = team(vec![member("a", &[]), with(member("b", &["a"]), json!({ "afterKo": ["a"], "wait": { "kind": "pullRequest", "event": "merged", "from": "a" } }))]);
        let gone = without_member(&base, "a");
        let b = gone.member("b").unwrap();
        assert!(gone.member("a").is_none() && b.after.is_empty() && b.after_ko.is_empty());
        assert_eq!(b.wait.as_ref().unwrap().kind, "you");
    }

    #[test]
    fn the_links_of_a_pipeline_are_those_of_the_page() {
        // qa waits for dev and sends its KO back to it (said on qa's card, no link); fix starts only on qa's KO
        let shape = team(vec![
            with(member("dev", &[]), json!({ "afterKo": ["qa"] })),
            member("qa", &["dev"]),
            with(member("fix", &[]), json!({ "afterKo": ["qa"] })),
            member("alone", &[]),
        ]);
        let ids: Vec<String> = links(&shape).iter().map(Link::id).collect();
        assert_eq!(ids, ["start>dev", "dev>qa", "ko:qa>fix", "start>alone"]);
        let (back, forward) = sends_to(&shape.members, "qa");
        assert_eq!((back.iter().map(|member| member.id.as_str()).collect::<Vec<_>>(), forward), (vec!["dev"], true));
    }

    #[test]
    fn a_ko_holds_the_steps_that_wait_until_someone_takes_it() {
        let shape = team(vec![member("qa", &[]), member("ship", &["qa"]), with(member("fix", &[]), json!({ "afterKo": ["qa"] }))]);
        let run = |fix: &str| -> Run {
            serde_json::from_value(json!({ "id": "r", "teamId": "t", "teamName": "T", "members": [{ "memberId": "qa", "step": "done", "verdict": "ko", "reason": "red" }, { "memberId": "ship", "step": "waiting" }, { "memberId": "fix", "step": fix }] })).unwrap()
        };
        assert_eq!(held_by_ko(&shape, &run("waiting"), "ship"), ["qa"]);
        assert_eq!(state_of(&shape, &run("waiting"), "ship"), Some((Tone::Held, "Held by a KO")));
        assert_eq!(state_of(&shape, &run("waiting"), "qa"), Some((Tone::Ko, "KO")));
        assert_eq!(state_of(&shape, &run("started"), "fix"), Some((Tone::Work, "At work")));
        assert_eq!(run_line(&shape, &run("waiting")), ("Under way", Some("qa".to_owned())));
        assert_eq!(run_line(&shape, &run("started")), ("Under way", None));
    }

    #[test]
    fn the_curve_of_a_link_is_the_pages() {
        // getBezierPath of @xyflow/react, curvature 0.25: half the way out ahead, 6.25 times its root behind
        assert_eq!(controls([0.0, 0.0], Side::Bottom, [40.0, 100.0], Side::Top), ([0.0, 50.0], [40.0, 50.0]));
        assert_eq!(controls([0.0, 100.0], Side::Bottom, [0.0, 36.0], Side::Top), ([0.0, 150.0], [0.0, -14.0]));
        assert_eq!(controls([0.0, 0.0], Side::Right, [200.0, 0.0], Side::Left), ([100.0, 0.0], [100.0, 0.0]));
    }
}
