//! The short films of the tours (`src/command/Film.tsx`, `FactoryFilm.tsx`): a camera over a stage, drawn from the time
//! alone.

use rune::{Cx, El, Shape, TextStyle, canvas_with, col, el, row, text};
use snowkite_core::state::page_tour as tour;
use snowkite_core::state::page_tour::{FILMS, SEEN, TourPage, climbed, factory_film, factory_plan, night_clock, night_comes, night_lines, night_plan, settled};
use snowkite_core::state::teams::live::{LiveSize, draw};
use snowkite_core::state::tour_films::piece_film;
use snowkite_core::words::t;

use super::pieces;
use crate::icons::marks::MarkSize;
use crate::icons::tools::tool_mark;
use crate::kit::{digits, frames};
use crate::screens::pipelines::live::{self, Acts, Fit};
use crate::screens::shared::marks::session_face;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const MIDDLE: f32 = 260.0;
/// Where the agents start, under the ticket.
const AGENTS: f32 = 92.0;
/// What the stage holds, and the dots of its ground around it.
const STAGE: [f32; 2] = [520.0, 680.0];
const AROUND: f32 = 480.0;
const DOTS: f32 = 24.0;
/// How long a thing takes to come, in seconds.
const COMES: f64 = 0.36;
const NAME: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(20.0);

/// The film of a step in `room`, `seconds` after it was opened; none when nothing may move.
pub fn film(page: TourPage, step: usize, seconds: Option<f64>, room: [f32; 2], theme: &Theme, cx: &Cx<Snowkite>) -> El {
    let pieces = piece_film(page, step);
    let film = pieces.map_or_else(|| factory_film(step), |pieces| &pieces.film);
    let (now, round) = film.now(seconds);
    let camera = film.camera(now);
    let fit = (room[0] / SEEN[0]).min(room[1] / SEEN[1]);
    let zoom = camera.zoom * fit;
    let drawn = Drawn { theme, cx, now, key: format!("tour-film-{}-{step}-{round}", page.as_str()) };
    let held = match pieces {
        Some(film) => film.pieces.iter().enumerate().filter_map(|(at, piece)| pieces::drawn(piece, now, &format!("{}-{at}", drawn.key), theme)).collect(),
        None if step < 4 => drawn.factory(step),
        None => drawn.night(),
    };
    // scaled about its middle
    let [left, top] = std::array::from_fn(|axis| room[axis] / 2.0 + zoom * (STAGE[axis] / 2.0 - camera.at[axis]) - STAGE[axis] / 2.0);
    let stage = el().key("tour-stage").absolute(left, top).size(STAGE[0], STAGE[1]).scale(zoom).scale_motion(rune::Anim::INSTANT);
    stage.opacity(film.light(now)).opacity_motion(rune::Anim::INSTANT).instant_changes().child(ground(theme)).children(held)
}

fn ground(theme: &Theme) -> El {
    let ink = theme.colors.tint_4.alpha(theme.colors.tint_4.a * 0.7);
    let dots = canvas_with(move |[wide, high], _| {
        let (across, down) = ((wide / DOTS) as u16, (high / DOTS) as u16);
        let spots = (0..down).flat_map(|y| (0..across).map(move |x| [f32::from(x) * DOTS, f32::from(y) * DOTS]));
        spots.fold(Shape::new(), |shape, [x, y]| shape.rounded_rect([x, y, 2.0, 2.0], 1.0, ink))
    });
    dots.absolute(-AROUND, -AROUND).size(STAGE[0] + 2.0 * AROUND, STAGE[1] + 2.0 * AROUND)
}

struct Drawn<'a> {
    theme: &'a Theme,
    cx: &'a Cx<Snowkite>,
    /// in the film, in seconds
    now: f64,
    key: String,
}

impl Drawn<'_> {
    /// `inside` at this place of the stage once its time has come: it rises there.
    fn comes(&self, at: f64, place: [f32; 2], inside: El) -> Option<El> {
        self.from(at, place, 14.0, inside)
    }

    fn from(&self, at: f64, [left, top]: [f32; 2], below: f32, inside: El) -> Option<El> {
        let share = settled((self.now - at) / COMES);
        (self.now >= at).then(|| inside.absolute(left, top + below * (1.0 - share)).opacity(share))
    }

    fn factory(&self, step: usize) -> Vec<El> {
        let plan = factory_plan(step, self.now);
        let drawing = draw(&plan, LiveSize::Tour);
        let card = LiveSize::Tour.measure();
        let most = plan.steps.iter().map(Vec::len).max().unwrap_or_default() as f32;
        let left = MIDDLE - (most * card.width + (most - 1.0).max(0.0) * card.across) / 2.0;
        let flow = (most > 0.0).then(|| {
            let flow =
                live::live(&format!("{}-flow", self.key), "", &plan, Fit { size: LiveSize::Tour, room: [drawing.width, drawing.height] }, &Acts::shown(), self.theme, self.cx);
            flow.absolute(left, AGENTS)
        });
        let mut held: Vec<El> = flow.into_iter().collect();
        match step {
            0 => held.extend(self.request()),
            1 => held.extend(self.written()),
            3 => held.extend(self.shipped()),
            _ => {}
        }
        held
    }

    fn request(&self) -> Vec<El> {
        let c = &self.theme.colors;
        let words = &t().tour.scene;
        let mark =
            el().size(32.0, 32.0).shrink_by(0.0).center().radius(sizes::RADIUS_MD).fill(c.tint_1).border(1.0, c.tint_2).child(tool_mark("linear", sizes::ICON_MD, true, c.text));
        let said = col().child(text(words.request).font(NAME).color(c.text).nowrap()).child(text(words.ticket).font(sizes::SMALL).color(c.text_muted));
        let ticket = row().size(280.0, 56.0).px(11.0).gap(11.0).items_center().radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.tint_4).child(mark).child(said);
        let drop = settled(self.now / 0.48);
        let wire = 34.0 * settled((self.now - 0.35) / 0.32);
        let mut held = vec![ticket.absolute(MIDDLE - 140.0, -46.0 * (1.0 - drop)).opacity(drop)];
        held.push(el().absolute(MIDDLE - 1.0, 57.0).size(2.0, wire).radius(1.0).fill(c.working.alpha(0.65)));
        for (at, (part, comes)) in words.parts.iter().zip(FILMS.parts.come).enumerate() {
            let taken = self.now >= FILMS.parts.taken[at];
            let (name, about) = [(words.roles.screen.name, "screen"), (words.roles.server.name, "server"), (words.roles.review.name, "review")][at];
            let mark = icons::sized(if taken { icons::check() } else { icons::todo() }, 15.0).color(if taken { c.reply } else { c.text_muted });
            let line = row()
                .size(300.0, 38.0)
                .pl(12.0)
                .pr(8.0)
                .gap(9.0)
                .items_center()
                .radius(sizes::RADIUS_MD)
                .fill(self.theme.block)
                .border(1.0, if taken { c.reply.alpha(0.45) } else { c.tint_3 });
            let line = line.child(mark).child(text(*part).font(NAME).color(c.text).nowrap().grow(1.0));
            let share = settled((self.now - FILMS.parts.taken[at]) / COMES);
            let who = taken.then(|| {
                let face = session_face(&format!("{}-taker-{at}", self.key), name, &[about], MarkSize::Sm, false, None, self.theme);
                row().gap(7.0).items_center().opacity(share).child(face).child(text(name).font(sizes::SMALL).color(c.text_secondary).nowrap())
            });
            held.extend(self.comes(comes, [110.0, 190.0 + at as f32 * 46.0], line.children(who)));
        }
        held
    }

    fn written(&self) -> Vec<El> {
        let c = &self.theme.colors;
        let count = |writes: &tour::WritesLines| digits(text(format!("+{}", climbed(writes.lines, writes.at, writes.over, self.now))).font(sizes::STRONG).color(c.reply)).nowrap();
        let [screen, server] = &FILMS.written;
        let right = row().w(120.0).justify_end().child(count(server));
        [self.comes(screen.at, [54.0, 293.0], count(screen)), self.comes(server.at, [346.0, 293.0], right)].into_iter().flatten().collect()
    }

    fn shipped(&self) -> Vec<El> {
        let c = &self.theme.colors;
        let go = &FILMS.go;
        let words = &t().tour.scene;
        let mut held = vec![];
        if (go.hand..go.shipped).contains(&self.now) {
            let way = 1.0 - settled((self.now - go.hand) / go.reaches);
            let pressed = (go.press - 0.05..go.press + 0.1).contains(&self.now);
            let (from, seen) = ([350.0 + 74.0 * way, 516.0 + 58.0 * way], settled((self.now - go.hand) / 0.2) * ((go.shipped - self.now) / 0.15).min(1.0) as f32);
            let hand = pieces::hand(self.theme);
            held.push(hand.absolute(from[0], from[1]).size(20.0, 20.0).scale(if pressed { 0.82 } else { 1.0 }).opacity(seen));
        }
        let said = col().grow(1.0).min_w(0.0).child(text(words.request).font(NAME).color(c.text).nowrap()).child(text(words.pull).font(sizes::SMALL).color(c.text_muted));
        let lines = digits(text(format!("+{}", climbed(go.lines, go.shipped, 0.8, self.now))).font(sizes::STRONG).color(c.reply)).nowrap();
        let head = row().w_full().gap(11.0).items_center().child(icons::sized(icons::pull_request(), 18.0).color(c.reply)).child(said).child(lines);
        let checks = words.checks.iter().zip(go.checks).map(|(check, at)| {
            let share = settled((self.now - at) / COMES);
            let mark = icons::sized(icons::check(), 13.0).color(c.reply);
            row().gap(4.0).items_center().opacity(if self.now >= at { share } else { 0.0 }).child(mark).child(text(*check).font(sizes::CAPTION).color(c.text_secondary).nowrap())
        });
        let pull = col()
            .w(320.0)
            .padding(12.0)
            .gap(10.0)
            .radius(sizes::RADIUS_LG)
            .fill(c.field)
            .border(1.0, c.tint_4)
            .child(head)
            .child(row().w_full().h(20.0).items_center().justify_between().children(checks));
        held.extend(self.comes(go.shipped, [100.0, 552.0], pull));
        held
    }

    fn night(&self) -> Vec<El> {
        let c = &self.theme.colors;
        let words = &t().tour.scene;
        let counts = &FILMS.delivered;
        let left = 1.0 - ((self.now - counts.alone) / 0.26).clamp(0.0, 1.0) as f32;
        let rows = (0..night_lines()).filter_map(|line| {
            let place = [(line % 2) as f32 * 266.0, 120.0 + (line / 2) as f32 * 120.0];
            let comes = night_comes(line);
            let drawn = live::live(
                &format!("{}-{line}", self.key),
                words.night[line],
                &night_plan(line, self.now),
                Fit { size: LiveSize::Mini, room: [228.0, 72.0] },
                &Acts::default(),
                self.theme,
                self.cx,
            );
            let card = frames::block(self.theme)
                .size(254.0, 110.0)
                .px(12.0)
                .py(9.0)
                .border(1.0, c.tint_3)
                .child(text(words.night[line]).font(sizes::LABEL).color(c.text_secondary))
                .child(drawn);
            let share = if line == 0 { 1.0 } else { settled((self.now - comes) / 0.42) };
            (self.now >= comes && left > 0.0).then(|| card.absolute(place[0], place[1] + 14.0 * (1.0 - share)).opacity(share * left))
        });
        let sky = if self.now >= counts.alone { icons::wake() } else { icons::rest() };
        let clock = row()
            .h(24.0)
            .gap(6.0)
            .items_center()
            .child(icons::sized(sky, 13.0).color(c.text_muted))
            .child(digits(text(night_clock(self.now)).font(sizes::SMALL).color(c.text_muted)));
        let figure =
            digits(text(climbed(counts.count, counts.at, counts.over, self.now).to_string()).font(TextStyle::new(60.0, sizes::SEMIBOLD).lh(60.0).tracking(-2.4)).color(c.text));
        let count = col().w(260.0).items_center().child(clock).child(figure).child(text(words.delivered).font(sizes::BODY).color(c.text_secondary));
        rows.chain((self.now >= counts.at).then(|| count.absolute(130.0, 0.0))).collect()
    }
}
