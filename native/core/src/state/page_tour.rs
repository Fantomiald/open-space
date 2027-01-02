//! The tours of the pages: which were seen, and the software factory the one of the pipelines shows at work
//! (`src/state/page-tour.ts`, read from what `node native/tools/tour-films.ts` takes from it).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::Value;

use super::teams::live::{LiveAgent, LiveState, Plan};
use super::tour_films::PieceFilm;
use crate::words::t;

/// The pages whose tour was seen, as the window keeps them under the page's key.
pub const KEY: &str = "tours";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TourPage {
    Swarm,
    Automata,
    Pipelines,
    Tools,
    Mods,
    Dashboards,
}

impl TourPage {
    pub const ALL: [Self; 6] = [Self::Swarm, Self::Automata, Self::Pipelines, Self::Tools, Self::Mods, Self::Dashboards];

    /// As the rail names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Swarm => "swarm",
            Self::Automata => "automata",
            Self::Pipelines => "pipelines",
            Self::Tools => "tools",
            Self::Mods => "mods",
            Self::Dashboards => "dashboards",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|page| page.as_str() == name)
    }

    /// Its title, the line under it, and its steps: a title and what is said of it.
    pub fn words(self) -> (&'static str, &'static str, Vec<[&'static str; 2]>) {
        let words = &t().tour.pages;
        macro_rules! said {
            ($page:expr) => {
                ($page.title, $page.note, $page.steps.iter().map(|step| [step.title, step.text]).collect())
            };
        }
        match self {
            Self::Swarm => said!(words.swarm),
            Self::Automata => said!(words.automata),
            Self::Pipelines => said!(words.pipelines),
            Self::Tools => said!(words.tools),
            Self::Mods => said!(words.mods),
            Self::Dashboards => said!(words.dashboards),
        }
    }
}

pub fn seen(kept: Option<&Value>) -> Vec<TourPage> {
    kept.and_then(Value::as_array).into_iter().flatten().filter_map(|name| TourPage::named(name.as_str()?)).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Lead,
    Screen,
    Server,
    Review,
    Tests,
    Ship,
}
use LiveState::{Go, Ko, Ok, Wait, Work};
use Role::{Lead, Review, Screen, Server, Ship, Tests};

impl Role {
    fn id(self) -> &'static str {
        match self {
            Lead => "lead",
            Screen => "screen",
            Server => "server",
            Review => "review",
            Tests => "tests",
            Ship => "ship",
        }
    }

    /// Its name, what it does, and its three lines.
    fn words(self) -> (&'static str, &'static str, &'static [&'static str]) {
        let words = &t().tour.scene.roles;
        match self {
            Lead => (words.lead.name, words.lead.job, words.lead.says),
            Screen => (words.screen.name, words.screen.job, words.screen.says),
            Server => (words.server.name, words.server.job, words.server.says),
            Review => (words.review.name, words.review.job, words.review.says),
            Tests => (words.tests.name, words.tests.job, words.tests.says),
            Ship => (words.ship.name, words.ship.job, words.ship.says),
        }
    }

    fn agent(self, state: LiveState, says: &str) -> LiveAgent {
        let (name, job, _) = self.words();
        LiveAgent { id: self.id().to_owned(), name: name.to_owned(), role: job.to_owned(), about: vec![self.id().to_owned()], state, says: says.to_owned(), ..LiveAgent::default() }
    }
}

/// What an agent says: one of its own lines by its place, or what a refusal makes it say.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(untagged)]
enum Said {
    Own(usize),
    Of(Refusal),
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Refusal {
    Refused,
    Fixes,
    Fixed,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Becomes {
    Wait,
    Work,
    Ok,
    Ko,
    Go,
}

impl From<Becomes> for LiveState {
    fn from(state: Becomes) -> Self {
        match state {
            Becomes::Wait => Wait,
            Becomes::Work => Work,
            Becomes::Ok => Ok,
            Becomes::Ko => Ko,
            Becomes::Go => Go,
        }
    }
}

/// Where the camera goes: from when, in how long, the point of the stage it looks at, and how close.
pub type Shot = (f64, f64, f32, f32, f32);

#[derive(Debug, Deserialize)]
pub struct Film {
    /// in its own seconds, then it starts again
    pub lasts: f64,
    pub camera: Vec<Shot>,
}

/// How much of the stage the camera sees at a zoom of 1.
pub const SEEN: [f32; 2] = [606.0, 538.0];
/// How long a film takes to come, and to go before it starts again.
pub const FADES: [f64; 2] = [0.12, 0.22];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub at: [f32; 2],
    pub zoom: f32,
}

/// The camera leaves softly and takes long to settle.
fn glided(share: f64) -> f32 {
    (1.0 - (1.0 - share.clamp(0.0, 1.0).powf(1.25)).powf(3.5)) as f32
}

/// Fast, then slower and slower.
pub fn settled(share: f64) -> f32 {
    (1.0 - (1.0 - share.clamp(0.0, 1.0)).powi(4)) as f32
}

impl Film {
    pub fn camera(&self, seconds: f64) -> Camera {
        let (_, _, mut x, mut y, mut zoom) = self.camera[0];
        for &(at, over, to_x, to_y, to_zoom) in &self.camera[1..] {
            if seconds <= at {
                break;
            }
            let share = glided((seconds - at) / over);
            x += (to_x - x) * share;
            y += (to_y - y) * share;
            zoom += (to_zoom - zoom) * share;
        }
        Camera { at: [x, y], zoom }
    }

    /// Where it is in its loop, and which one; none: nothing may move, it shows its end.
    pub fn now(&self, seconds: Option<f64>) -> (f64, u64) {
        seconds.map(|seconds| seconds / FILMS.tempo).map_or((self.lasts, 0), |seconds| (seconds % self.lasts, (seconds / self.lasts) as u64))
    }

    /// How much of it shows, as it comes and goes.
    pub fn light(&self, now: f64) -> f32 {
        if now >= self.lasts { 1.0 } else { (now / FADES[0]).min((self.lasts - now) / FADES[1]).clamp(0.0, 1.0) as f32 }
    }
}

#[derive(Debug, Deserialize)]
struct Line {
    #[serde(flatten)]
    film: Film,
    /// when the agents of each step come
    steps: Vec<(f64, Vec<Role>)>,
    /// when, who, and what becomes of it
    beats: Vec<(f64, Role, Becomes, Option<Said>)>,
    ko: Option<Refuses>,
}

/// Who refuses, and who takes it back.
#[derive(Debug, Deserialize)]
struct Refuses {
    from: Role,
    to: Vec<Role>,
}

/// What comes beside the agents: the parts of the request, and who takes each.
#[derive(Debug, Deserialize)]
pub struct Parts {
    pub come: [f64; 3],
    pub taken: [f64; 3],
}

/// The lines an agent writes: when it starts, in how long, and how many.
#[derive(Debug, Deserialize)]
pub struct WritesLines {
    pub at: f64,
    pub over: f64,
    pub lines: usize,
}

/// The hand on the Go, and what is shipped.
#[derive(Debug, Deserialize)]
pub struct GoGiven {
    pub hand: f64,
    pub reaches: f64,
    pub press: f64,
    pub shipped: f64,
    pub checks: [f64; 3],
    pub lines: usize,
}

/// The counter of what is shipped at night, and when the lines leave it alone.
#[derive(Debug, Deserialize)]
pub struct Delivered {
    pub at: f64,
    pub over: f64,
    pub alone: f64,
    pub count: usize,
    minutes: usize,
}

/// All the films, as the page writes them.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Films {
    /// how many seconds one of the films' own takes
    tempo: f64,
    pub(super) pieces: BTreeMap<String, Vec<PieceFilm>>,
    lines: Vec<Line>,
    night: Film,
    rows: Vec<Vec<Vec<Role>>>,
    night_comes: Vec<f64>,
    night_turns: Vec<f64>,
    pub parts: Parts,
    pub written: [WritesLines; 2],
    pub go: GoGiven,
    pub delivered: Delivered,
}

pub static FILMS: LazyLock<Films> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../../shared/tour-films-data.json")).expect("the films are written by native/tools/tour-films.ts"));

/// The film of a step of the pipelines.
pub fn factory_film(step: usize) -> &'static Film {
    FILMS.lines.get(step).map_or(&FILMS.night, |line| &line.film)
}

/// The agents of a step of the tour, `now` in its film.
pub fn factory_plan(step: usize, now: f64) -> Plan {
    let line = &FILMS.lines[step];
    let words = &t().tour.scene;
    let agent = |role: Role| {
        let beat = line.beats.iter().rfind(|beat| beat.1 == role && beat.0 <= now);
        let says = match beat.and_then(|beat| beat.3) {
            None => "",
            Some(Said::Own(at)) => role.words().2[at],
            Some(Said::Of(Refusal::Refused)) => words.refused,
            Some(Said::Of(Refusal::Fixes)) => words.fixes,
            Some(Said::Of(Refusal::Fixed)) => words.fixed,
        };
        role.agent(beat.map_or(Wait, |beat| beat.2.into()), says)
    };
    let steps = line.steps.iter().filter(|step| step.0 <= now).map(|step| step.1.iter().map(|role| agent(*role)).collect()).collect();
    Plan { steps, links: None, ko: line.ko.iter().map(|ko| (ko.from.id().to_owned(), ko.to.iter().map(|to| to.id().to_owned()).collect())).collect() }
}

pub fn night_lines() -> usize {
    FILMS.rows.len()
}

pub fn night_comes(row: usize) -> f64 {
    FILMS.night_comes[row]
}

pub fn night_plan(row: usize, now: f64) -> Plan {
    let steps = &FILMS.rows[row];
    let working = (now / FILMS.night_turns[row] + 0.01) as usize % (steps.len() + 1);
    let state = |at: usize| {
        if at < working {
            Ok
        } else if at == working {
            Work
        } else {
            Wait
        }
    };
    Plan { steps: steps.iter().enumerate().map(|(at, roles)| roles.iter().map(|role| role.agent(state(at), "")).collect()).collect(), links: None, ko: vec![] }
}

/// The clock of the night, from 22:00 to 07:00.
pub fn night_clock(now: f64) -> String {
    let counts = &FILMS.delivered;
    let minutes = (22 * 60 + climbed(counts.minutes, counts.at, counts.over, now)) % (24 * 60);
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// How far a counter has climbed: fast, then slower.
pub fn climbed(to: usize, at: f64, over: f64, now: f64) -> usize {
    (to as f64 * (1.0 - (1.0 - ((now - at) / over).clamp(0.0, 1.0)).powi(2))).round() as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn states(step: usize, now: f64) -> Vec<LiveState> {
        factory_plan(step, now).steps.into_iter().flatten().map(|agent| agent.state).collect()
    }

    #[test]
    fn the_pages_seen_are_read_without_what_is_not_known() {
        assert_eq!(seen(Some(&json!(["mods", "moon", 4]))), [TourPage::Mods]);
        assert!(seen(None).is_empty() && seen(Some(&json!({}))).is_empty());
    }

    #[test]
    fn every_film_has_the_same_tempo_and_shows_its_end_when_nothing_may_move() {
        for step in 0..=FILMS.lines.len() {
            let film = factory_film(step);
            assert!((3.8..=4.9).contains(&(film.lasts * FILMS.tempo)), "{step}");
            let (.., x, y, zoom) = *film.camera.last().expect("a shot");
            let end = film.camera(film.lasts);
            assert!((end.at[0] - x).abs() < 1.0 && (end.at[1] - y).abs() < 1.0 && (end.zoom - zoom).abs() < 0.02, "{step}");
            assert_eq!((film.now(None), film.now(Some((film.lasts + 1.0) * FILMS.tempo)).1), ((film.lasts, 0), 1));
            assert_eq!((film.light(0.0), film.light(1.0), film.light(film.lasts)), (0.0, 1.0, 1.0));
        }
    }

    #[test]
    fn two_agents_work_at_the_same_time_then_meet() {
        assert_eq!(states(1, 0.0), [Ok]);
        assert_eq!(states(1, 0.7), [Ok, Work, Work]);
        assert_eq!(states(1, 2.7), [Ok, Ok, Ok, Work]);
    }

    #[test]
    fn a_refusal_sends_the_work_back_then_lets_it_through() {
        assert_eq!(states(2, 0.8), [Ok, Ok, Ok, Ko]);
        assert_eq!(states(2, 1.4), [Ok, Ok, Work, Ko]);
        assert_eq!(states(2, 3.5), [Ok, Ok, Ok, Ok]);
    }

    #[test]
    fn nothing_ships_before_the_go() {
        assert_eq!(states(3, FILMS.go.press).last(), Some(&Go));
        assert_eq!(states(3, FILMS.go.shipped).last(), Some(&Ok));
    }

    #[test]
    fn the_lines_of_the_night_run_at_their_own_pace_and_are_counted() {
        let all = |now: f64| night_plan(1, now).steps.into_iter().flatten().map(|agent| agent.state).collect::<Vec<_>>();
        assert_eq!((all(0.0), night_lines()), (vec![Work, Wait, Wait, Wait], 6));
        assert_eq!(all(1.6), [Ok, Ok, Ok, Ok]);
        assert_eq!((climbed(23, 0.3, 2.6, 0.0), climbed(23, 0.3, 2.6, 3.0)), (0, 23));
        assert_eq!((night_clock(0.0).as_str(), night_clock(3.0).as_str()), ("22:00", "07:00"));
    }

    #[test]
    fn each_tour_has_its_steps() {
        assert_eq!(TourPage::ALL.map(|page| page.words().2.len()), [4, 4, 5, 4, 4, 4]);
        assert!(TourPage::ALL.into_iter().all(|page| TourPage::named(page.as_str()) == Some(page)));
    }
}
