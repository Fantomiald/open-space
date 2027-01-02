//! The film of each step of the page's tour: the page itself, with made up agents, drawn from the time alone.

use rune::{Align, El, TextStyle, canvas, col, el, row, text};
use snowkite_core::state::swarm::layout::{Plan, Point, Words, layout};
use snowkite_core::state::swarm::people::{Agent, People, Run, Seat, Tone};
use snowkite_core::state::teams::agents::{MarkKind, mark_kind};
use snowkite_core::words::t;

use super::Camera;
use super::paint::{Painting, Stage, inks, smooth};
use crate::icons::marks::{MarkSize, snowkite};
use crate::screens::decoration::agent_light::agent_light;
use crate::screens::tour::hand;
use crate::theme::{Theme, sizes};

/// In seconds, each then starts again.
const LASTS: f64 = 8.0;
/// Who is pressed, who waits for the user, and how close one looks at it.
const PRESSED: &str = "1";
const WAITS: &str = "0";
const CLOSE: f32 = 1.7;
const CARD: Point = [236.0, 300.0];

fn agent(id: String, name: &str, kind: MarkKind, tone: Tone) -> Agent {
    Agent { id, session: None, helper: None, name: name.to_owned(), kind, script: false, tone, says: "" }
}

fn part(now: f64, at: f64, over: f64) -> f32 {
    smooth(((now - at) / over) as f32)
}

fn who(step: usize, now: f64) -> People {
    let scene = &t().tour.scene;
    let roles = &scene.roles;
    let at_step = if now < 3.4 { 1 } else { 2 };
    let state = |stage: usize| {
        if stage < at_step {
            Tone::Ok
        } else if stage == at_step {
            Tone::Work
        } else {
            Tone::Rest
        }
    };
    let of = |stage: usize, name: &str, kind: MarkKind| agent(format!("run/{name}"), name, kind, state(stage));
    let stages = vec![
        vec![of(0, roles.lead.name, MarkKind::Lead)],
        vec![of(1, roles.screen.name, MarkKind::Design), of(1, roles.server.name, MarkKind::Code)],
        vec![of(2, roles.review.name, MarkKind::Review)],
    ];
    let seats = scene.night.iter().take(4).enumerate().map(|(at, name)| {
        let id = at.to_string();
        let tone = match at {
            0 if step == 1 && now > 2.2 => Tone::Ask,
            3 if step == 1 => Tone::Ko,
            2 => Tone::Ok,
            _ => Tone::Work,
        };
        let helpers = (0..[2, 3, 0, 0][at]).map(|one| agent(format!("{id}/{one}"), "", [MarkKind::Research, MarkKind::Test, MarkKind::Write][one], Tone::Work)).collect();
        Seat { agent: agent(id, name, mark_kind([*name]), tone), calm: false, helpers }
    });
    People { runs: vec![Run { id: "run".to_owned(), name: scene.pull.to_owned(), lead: None, calm: false, stages }], seats: seats.collect(), resting: vec![] }
}

fn look(plan: &Plan, step: usize, now: f64, room: Point) -> Camera {
    let whole = Camera { at: plan.middle(), zoom: plan.fit(room) };
    let toward = |to: Camera, share: f32| {
        let between = |from: f32, to: f32| from + (to - from) * share;
        Camera { at: [between(whole.at[0], to.at[0]), between(whole.at[1], to.at[1])], zoom: between(whole.zoom, to.zoom) }
    };
    let at = |id: &str| plan.spots.get(id).map_or([0.0; 2], |spot| spot.at);
    match step {
        0 => toward(Camera { at: [0.0; 2], zoom: CLOSE }, 1.0 - part(now, 0.3, 2.2)),
        1 => toward(Camera { at: at(WAITS), zoom: CLOSE * 0.8 }, part(now, 2.4, 1.2) - part(now, 6.2, 1.2)),
        2 => toward(Camera { at: [at(PRESSED)[0] + 110.0, at(PRESSED)[1]], zoom: CLOSE * 0.7 }, part(now, 1.7, 0.8) - part(now, 6.8, 0.9)),
        _ => toward(Camera { at: at(PRESSED), zoom: CLOSE }, part(now, 0.6, 1.2) - part(now, 3.0, 1.2)),
    }
}

/// The film of a step in `room`; `seconds` is none when nothing may move.
pub fn film(step: usize, seconds: Option<f64>, room: Point, theme: &Theme) -> El {
    let c = &theme.colors;
    let now = seconds.map_or(5.0, |seconds| seconds % LASTS);
    let people = who(step, now);
    let scene = people.scene(false, false);
    let plan = layout(&scene, room, None);
    let camera = look(&plan, step, now, room);
    let stage = Stage::default();
    stage.wires(&plan, &people, &scene, |_| None);
    stage.paint(Painting { camera, size: room, middle: room, now, since: now as f32 }, |_| None);
    let names = if step == 3 { 1.0 - part(now, 4.6, 0.5) } else { 1.0 };
    let whole = el().absolute(0.0, 0.0).size(room[0], room[1]).child(canvas(stage.shape(inks(c), seconds.is_none())).absolute(0.0, 0.0).size(room[0], room[1]));
    let side = 44.0 * camera.zoom;
    let [x, y] = camera.to_screen([0.0; 2], room);
    let whole = whole.child(el().absolute(x - side / 2.0, y - side / 2.0).child(snowkite(side).color(c.text)));
    let far = camera.zoom < 0.8;
    let agents = people.agents().filter_map(|agent| {
        let spot = plan.spots.get(&agent.id)?;
        let ([x, y], side) = (camera.to_screen(spot.at, room), spot.size * camera.zoom);
        let size = if spot.words == Words::Hidden { MarkSize::Sm } else { MarkSize::Md };
        let mark = agent_light(agent.kind, &agent.name, size, None, theme).size(side, side).radius(side * 0.235).opacity(if agent.tone == Tone::Rest { 0.42 } else { 1.0 });
        let mark = el().absolute(x - side / 2.0, y - side / 2.0).child(mark);
        let gone = !agent.id.starts_with("run");
        let (wide, size) = (150.0 * camera.zoom, if far { 17.0 } else { 12.0 } * camera.zoom);
        let named = (spot.words != Words::Hidden).then(|| {
            let line = text(agent.name.clone()).font(TextStyle::new(size, sizes::MEDIUM).lh(size * 1.3)).color(c.text).truncate().align(Align::Center);
            let top = if spot.words == Words::Over { y - side / 2.0 - size * 1.3 - 4.0 * camera.zoom } else { y + side / 2.0 + 4.0 * camera.zoom };
            col().w(wide).items_center().absolute(x - wide / 2.0, top).opacity(if gone { names } else { 1.0 }).child(line)
        });
        Some(el().absolute(0.0, 0.0).child(mark).children(named))
    });
    let whole = whole.children(agents.collect::<Vec<_>>());
    if step != 2 {
        return whole;
    }
    let [x, y] = camera.to_screen(plan.spots.get(PRESSED).map_or([0.0; 2], |spot| spot.at), room);
    let way = 1.0 - part(now, 0.4, 0.9);
    let seen = part(now, 0.3, 0.2) * (1.0 - part(now, 1.9, 0.3));
    let pressed = if (1.45..1.65).contains(&now) { 0.82 } else { 1.0 };
    let pointer = hand(theme).absolute(x + 6.0 + 150.0 * way, y + 8.0 + 110.0 * way).scale(pressed).opacity(seen);
    let open = part(now, 1.65, 0.4) * (1.0 - part(now, 6.6, 0.3));
    whole.child(conversation(now, open, room, theme)).child(pointer)
}

/// The conversation that slides from the right.
fn conversation(now: f64, open: f32, room: Point, theme: &Theme) -> El {
    let c = &theme.colors;
    let scene = &t().tour.scene;
    let line = |wide: f32, at: f64| el().size(wide, 7.0).radius(3.5).fill(c.tint_3).opacity(part(now, at, 0.3));
    let head = row().w_full().h(44.0).px(14.0).items_center().child(text(scene.night[1]).font(sizes::STRONG).color(c.text).nowrap());
    let asked = row().w_full().justify_end().child(
        el().px(12.0).py(8.0).radius(sizes::RADIUS_LG).fill(c.tint_2).child(text(t().tour.film.get("addTest").unwrap_or_default()).font(sizes::BODY).color(c.text).nowrap()),
    );
    let asked = asked.opacity(part(now, 3.4, 0.3));
    let inside = col().w_full().grow(1.0).px(14.0).gap(10.0).child(line(178.0, 2.0)).child(line(196.0, 2.2)).child(line(120.0, 2.4));
    let inside = inside.child(asked).child(line(188.0, 4.3)).child(line(150.0, 4.6)).child(line(172.0, 4.9));
    let card = col().size(CARD[0], CARD[1]).radius(sizes::RADIUS_LG).fill(theme.block).border(1.0, c.tint_3).child(head).child(inside);
    card.absolute(room[0] - (CARD[0] + 16.0) * open - 40.0 * (1.0 - open) + CARD[0] * (1.0 - open), (room[1] - CARD[1]) / 2.0).opacity(open)
}
