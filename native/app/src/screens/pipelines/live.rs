//! Agents at work (`src/command/LiveFlow.tsx`): who waits for whom, and a light on the line to the one that just took
//! over. It knows nothing of the pipelines: the page, the cards and the tour all draw with it.

use std::rc::Rc;

use rune::{BlendMode, Color, Cx, Easing, El, LineCap, LoopSpec, Shape, TextStyle, Transition, Tx, canvas, col, el, row, text};
use snowkite_core::state::teams::live::{Drawing, LinkState, LiveAgent, LiveBack, LiveSize, LiveState, Plan, draw};
use snowkite_core::words::t;

use crate::icons::fibre::fibre;
use crate::icons::marks::MarkSize;
use crate::kit::{Button, Tone};
use crate::screens::shared::marks::session_face;
use crate::theme::{Colors, Theme, sizes};
use crate::{Snowkite, icons, kit};

/// How long a light takes along a line, in seconds.
const PACE: f64 = 1.15;
/// The room of its glow round a line.
const AROUND: f32 = 8.0;
/// The line of words at the foot of a card.
const SAYS: f32 = 35.0;
const ROUND: f32 = 14.0;
const NAME: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(17.0);
const ROLE: TextStyle = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).lh(16.0);

/// Told the id of an agent.
pub type Act = Rc<dyn Fn(&mut Snowkite, &str, &mut Tx)>;

/// What can be done on the drawing: both may be left out.
#[derive(Clone, Default)]
pub struct Acts {
    /// gives the user's go to an agent that waits for it
    pub go: Option<Act>,
    /// opens an agent
    pub open: Option<Act>,
}

impl Acts {
    /// The Go looks as it does where it can be pressed, in a drawing that is only looked at.
    pub fn shown() -> Self {
        Self { go: Some(Rc::new(|_, _, _| {})), open: None }
    }
}

/// A curve as the points of a line.
pub fn curve([start, one, two, end]: [[f32; 2]; 4]) -> Vec<[f32; 2]> {
    const STEPS: u16 = 28;
    let at = |t: f32| {
        let left = 1.0 - t;
        std::array::from_fn(|axis| left.powi(3) * start[axis] + 3.0 * left * left * t * one[axis] + 3.0 * left * t * t * two[axis] + t.powi(3) * end[axis])
    };
    (0..=STEPS).map(|step| at(f32::from(step) / f32::from(STEPS))).collect()
}

/// The way of a KO: beside the cards, then back up to who takes it, with round corners.
fn back_line(back: &LiveBack) -> Vec<[f32; 2]> {
    let LiveBack { side, start, end, .. } = *back;
    let round = ROUND.min((start[1] - end[1]).abs() / 2.0);
    let corner = |from: [f32; 2], over: [f32; 2], to: [f32; 2]| (0..=6_u8).map(move |step| bent(from, over, to, f32::from(step) / 6.0));
    let low = corner([side - round, start[1]], [side, start[1]], [side, start[1] - round]);
    let high = corner([side, end[1] + round], [side, end[1]], [side - round, end[1]]);
    std::iter::once(start).chain(low).chain(high).chain([[end[0] + 5.0, end[1]]]).collect()
}

fn bent(from: [f32; 2], over: [f32; 2], to: [f32; 2], t: f32) -> [f32; 2] {
    std::array::from_fn(|axis| (1.0 - t).powi(2) * from[axis] + 2.0 * (1.0 - t) * t * over[axis] + t * t * to[axis])
}

fn dashed(mut shape: Shape, points: &[[f32; 2]], color: Color) -> Shape {
    let (mut drawn, mut left, mut part) = (true, 4.0_f32, vec![points[0]]);
    for pair in points.windows(2) {
        let (mut at, mut long) = (pair[0], (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]));
        while long > 0.0 {
            let goes = left.min(long);
            let next: [f32; 2] = std::array::from_fn(|axis| at[axis] + (pair[1][axis] - at[axis]) * goes / long);
            part.push(next);
            (at, long, left) = (next, long - goes, left - goes);
            if left <= 0.0 {
                if drawn {
                    shape = shape.stroke_with(std::mem::take(&mut part), false, 1.5, LineCap::Butt, color);
                }
                (drawn, left, part) = (!drawn, 4.0, vec![at]);
            }
        }
    }
    if drawn && part.len() > 1 { shape.stroke_with(part, false, 1.5, LineCap::Butt, color) } else { shape }
}

/// The light that runs along a line, in the room of its parent; none when the user reduces motion. `sideways`: from the
/// left to the right, else from the top to the bottom. `backwards`: the other way.
pub fn light(points: &[[f32; 2]], color: Color, sideways: bool, backwards: bool, reduced: bool) -> Option<El> {
    if reduced || points.len() < 2 {
        return None;
    }
    let bound = |axis: usize, pick: fn(f32, f32) -> f32, from: f32| points.iter().map(|point| point[axis]).fold(from, pick);
    let [left, top] = [bound(0, f32::min, f32::MAX) - AROUND, bound(1, f32::min, f32::MAX) - AROUND];
    let [width, height] = [bound(0, f32::max, f32::MIN) + AROUND - left, bound(1, f32::max, f32::MIN) + AROUND - top];
    let own: Vec<[f32; 2]> = points.iter().map(|[x, y]| [x - left, y - top]).collect();
    let glow = [(8.0, 0.1), (5.0, 0.22), (2.0, 1.0)];
    let line = glow.into_iter().fold(Shape::new(), |shape, (wide, share)| shape.stroke_with(own.clone(), false, wide, LineCap::Round, Color::WHITE.alpha(share)));
    let none = color.alpha(0.0);
    let beam = [(0.0, none), (0.42, none), (0.5, color), (0.58, none), (1.0, none)];
    let (from, to) = if backwards { (0.0, -2.0 / 3.0) } else { (-2.0 / 3.0, 0.0) };
    let easing = Easing::cubic(0.45, 0.1, 0.55, 0.9);
    // three times as long as the line, so that it always covers the whole of it: what it does not cover would stay white
    let beam = if sideways {
        let run = LoopSpec::slide(PACE, [from, 0.0], [to, 0.0]).easing(easing);
        el().absolute(0.0, 0.0).size(width * 3.0, height).linear_gradient(std::f32::consts::FRAC_PI_2, beam).looping(run)
    } else {
        let run = LoopSpec::slide(PACE, [0.0, from], [0.0, to]).easing(easing);
        el().absolute(0.0, 0.0).size(width, height * 3.0).linear_gradient(std::f32::consts::PI, beam).looping(run)
    };
    let lit = el().absolute(left, top).size(width, height).opacity(0.99).child(canvas(line).absolute(0.0, 0.0).size(width, height)).child(beam.blend_mode(BlendMode::SrcIn));
    Some(lit.inert().a11y_hidden())
}

/// The colour of a light on its line, which stays seen on a light ground.
pub fn beam(tone: Color, theme: &Theme) -> Color {
    if theme.light { tone } else { tone.mix(theme.colors.text, 0.7) }
}

/// The light round what works.
pub fn at_work(radius: f32, theme: &Theme) -> El {
    let tone = theme.colors.working;
    let none = tone.alpha(0.0);
    fibre(&[(0.0, none), (0.58, none), (0.74, tone.alpha(0.45)), (0.86, beam(tone, theme)), (0.93, none), (1.0, none)], 1.5, radius, 1.9)
}

fn wires(drawing: &Drawing, sideways: bool, reduced: bool, theme: &Theme) -> Vec<El> {
    let c = &theme.colors;
    let mut still = Shape::new();
    let mut lights = Vec::new();
    for link in &drawing.links {
        let points = curve(link.points);
        let color = match link.state {
            LinkState::Rest => c.tint_4,
            LinkState::Run => c.working.alpha(0.55),
            LinkState::Done => c.reply.alpha(0.55),
        };
        if link.state == LinkState::Run {
            lights.extend(light(&points, beam(c.working, theme), sideways, false, reduced));
        }
        still = still.stroke_with(points, false, 1.5, LineCap::Butt, color);
    }
    let still = canvas(still).absolute(0.0, 0.0).size(drawing.width, drawing.height).inert().a11y_hidden();
    std::iter::once(still).chain(lights).chain(drawing.backs.iter().flat_map(|one| back(one, reduced, theme))).collect()
}

/// The way back of a KO, its arrow, its words, and the light on it while it is lit.
pub fn back(back: &LiveBack, reduced: bool, theme: &Theme) -> Vec<El> {
    let c = &theme.colors;
    let points = back_line(back);
    let [left, top] = [back.start[0].min(back.end[0]), back.start[1].min(back.end[1])].map(|at| at - AROUND);
    let [width, height] = [back.side - left + AROUND, (back.start[1] - back.end[1]).abs() + 2.0 * AROUND];
    let own = |[x, y]: [f32; 2]| [x - left, y - top];
    let line: Vec<[f32; 2]> = points.iter().copied().map(own).collect();
    let still = if back.lit { Shape::new().stroke_with(line, false, 1.5, LineCap::Butt, c.error) } else { dashed(Shape::new(), &line, c.error.alpha(0.4)) };
    let [x, y] = own(back.end);
    let arrow = vec![[x + 10.0, y - 4.0], [x + 5.0, y], [x + 10.0, y + 4.0]];
    let still = still.stroke_with(arrow, false, 1.5, LineCap::Round, if back.lit { c.error } else { c.error.alpha(0.6) });
    let still = canvas(still).absolute(left, top).size(width, height).inert().a11y_hidden();
    let words = text(t().teams.live.if_ko).font(TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR).lh(16.0)).color(c.error).nowrap();
    let words = row().px(6.0).radius(sizes::RADIUS_SM).fill(c.canvas).child(words).a11y_hidden();
    let words = el().absolute(back.side - 30.0, f32::midpoint(back.start[1], back.end[1]) - 9.0).size(60.0, 18.0).center().inert().child(words);
    let light = if back.lit { light(&points, beam(c.error, theme), false, true, reduced) } else { None };
    std::iter::once(still).chain(light).chain([words]).collect()
}

fn ink(state: LiveState, c: &Colors) -> Color {
    match state {
        LiveState::Wait => c.text_faint,
        LiveState::Work => c.working,
        LiveState::Ok => c.reply,
        LiveState::Ko => c.error,
        LiveState::Go | LiveState::Ask => c.permission,
    }
}

pub fn state_words(state: LiveState) -> &'static str {
    let words = &t().teams.live.states;
    match state {
        LiveState::Wait => words.wait,
        LiveState::Work => words.work,
        LiveState::Ok => words.ok,
        LiveState::Ko => words.ko,
        LiveState::Go => words.go,
        LiveState::Ask => words.ask,
    }
}

fn mark(key: &str, agent: &LiveAgent, theme: &Theme) -> El {
    let role = [agent.role.clone()];
    let about: Vec<&str> = if agent.about.is_empty() { &role[..] } else { &agent.about[..] }.iter().map(String::as_str).collect();
    session_face(&format!("{key}-mark-{}", agent.id), &agent.name, &about, MarkSize::Md, agent.script, None, theme)
}

fn mini(key: &str, agent: &LiveAgent, theme: &Theme) -> El {
    let c = &theme.colors;
    let radius = sizes::RADIUS_MD;
    let tile = el().key(format!("{key}-{}", agent.id)).center().radius(radius).fill(c.canvas).child(mark(key, agent, theme).size(30.0, 30.0));
    let ring = |color| el().absolute(-1.5, -1.5).size(33.0, 33.0).radius(radius + 1.5).border(1.5, color).inert();
    let tile = match agent.state {
        LiveState::Ko => tile.child(ring(c.error)),
        LiveState::Go | LiveState::Ask => tile.child(ring(c.permission)),
        LiveState::Work => tile.child(el().absolute(-2.0, -2.0).size(34.0, 34.0).child(at_work(radius + 2.0, theme)).inert()),
        LiveState::Wait | LiveState::Ok => tile,
    };
    tile.help(agent.name.clone())
}

fn card(key: &str, agent: &LiveAgent, acts: &Acts, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().teams.live;
    let LiveAgent { id, name, role, state, says, .. } = agent;
    let tone = ink(*state, c);
    let (edge, ground) = match state {
        LiveState::Work => (tone.alpha(0.3), tone.alpha(0.05)),
        LiveState::Ko => (tone.alpha(0.6), tone.alpha(0.07)),
        LiveState::Go | LiveState::Ask => (tone.alpha(0.6), tone.alpha(0.0)),
        LiveState::Wait | LiveState::Ok => (c.tint_3, tone.alpha(0.0)),
    };
    let icon = match state {
        LiveState::Wait => None,
        LiveState::Work => Some(icons::starting()),
        LiveState::Ok => Some(icons::ready()),
        LiveState::Ko => Some(icons::failed()),
        LiveState::Go => Some(icons::hand()),
        LiveState::Ask => Some(icons::alert()),
    };
    let said = match state {
        _ if !says.is_empty() => says.as_str(),
        LiveState::Wait => words.waits,
        LiveState::Go => words.publish,
        _ => "",
    };
    let color = match state {
        LiveState::Work => c.text,
        LiveState::Ok => c.text_muted,
        _ => tone,
    };
    let who = col().grow(1.0).min_w(0.0).child(text(name.clone()).font(NAME).color(c.text).truncate());
    let who = who.children((!role.is_empty()).then(|| text(role.clone()).font(ROLE).color(c.text_muted).truncate()));
    let top = row().w_full().grow(1.0).min_h(0.0).pl(10.0).pr(12.0).gap(10.0).items_center().child(mark(key, agent, theme)).child(who);
    let top = top.children(icon.map(|icon| icons::sized(icon, sizes::ICON_MD).color(tone))).a11y_hidden();
    let foot = row().w_full().h(SAYS - 1.0).shrink_by(0.0).pl(12.0).pr(5.0).gap(8.0).items_center();
    let foot = foot.child(text(said.to_owned()).font(ROLE).color(color).truncate().grow(1.0).min_w(0.0).a11y_hidden());
    let go = (*state == LiveState::Go).then(|| {
        let button = Button::new(format!("{key}-go-{id}"), words.go).tone(Tone::Primary).small();
        match acts.go.clone() {
            Some(go) => {
                let id = id.clone();
                button.on_press(move |app: &mut Snowkite, tx: &mut Tx| go(app, &id, tx)).build(theme)
            }
            None => button.build(theme).inert(),
        }
    });
    let answer = acts.open.clone().filter(|_| *state == LiveState::Ask).map(|open| {
        let id = id.clone();
        Button::new(format!("{key}-answer-{id}"), t().teams.run.answer).tone(Tone::Primary).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &id, tx)).build(theme)
    });
    let label = [name.as_str(), role, state_words(*state), said].into_iter().filter(|each| !each.is_empty()).collect::<Vec<_>>().join(", ");
    let face = col().key(format!("{key}-{id}")).radius(sizes::RADIUS_LG).fill(theme.step()).border(1.0, edge).label(label);
    let face = face.child(el().absolute(0.0, 0.0).w_full().h_full().radius(sizes::RADIUS_LG).fill(ground).inert());
    let face = face.child(top).child(el().w_full().h(1.0).fill(c.tint_2)).child(foot.children(go).children(answer));
    let face = if *state == LiveState::Work { face.child(at_work(sizes::RADIUS_LG, theme)) } else { face };
    match acts.open.clone() {
        Some(open) => {
            let id = id.clone();
            let face = face.role("button").cursor(rune::Cursor::Pointer).hover_border(c.tint_4).focusable(true).press_on_return();
            kit::ring(face.on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &id, tx)), theme)
        }
        None => face.role("group"),
    }
}

/// How big the drawing is made, and the room it has to fit in.
pub struct Fit {
    pub size: LiveSize,
    pub room: [f32; 2],
}

/// The drawing of `plan`, in the middle of its room, drawn smaller when it needs more. `key`: unique in its window.
pub fn live(key: &str, label: &str, plan: &Plan, fit: Fit, acts: &Acts, theme: &Theme, cx: &Cx<Snowkite>) -> El {
    let Fit { size, room } = fit;
    let drawing = draw(plan, size);
    let [width, height] = [drawing.width, drawing.height];
    let scale = (room[0] / width.max(1.0)).min(room[1] / height.max(1.0)).min(1.0);
    let measure = size.measure();
    let mut drawn = el().size(width, height).children(wires(&drawing, measure.sideways, cx.is_reduced_motion(), theme));
    for agent in plan.steps.iter().flatten() {
        let [x, y] = drawing.spots[&agent.id];
        let face = if size == LiveSize::Mini { mini(key, agent, theme) } else { card(key, agent, acts, theme) };
        let face = if size == LiveSize::Tour && !cx.is_reduced_motion() {
            let comes = Transition::asymmetric(Transition::offset(0.0, 18.0).combined(Transition::opacity()), Transition::none());
            face.transition(comes).transition_motion(sizes::ease(0.3), sizes::ease(0.01))
        } else {
            face
        };
        drawn = drawn.child(face.absolute(x, y).size(measure.width, measure.height));
    }
    // scaled about its middle: put back where its smaller self belongs
    let drawn = if scale < 1.0 { drawn.absolute(width * (scale - 1.0) / 2.0, height * (scale - 1.0) / 2.0).scale(scale) } else { drawn };
    let drawn = el().size(width * scale, height * scale).shrink_by(0.0).child(drawn);
    el().key(key.to_owned()).size(room[0], room[1]).center().role("group").label(label.to_owned()).child(drawn)
}
