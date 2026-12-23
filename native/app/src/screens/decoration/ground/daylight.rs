//! The light of the hour, from the deep of the night to noon and back: `src/command/daylight.ts`, with the stages of
//! `src/design/aquarium-palette.ts`. It lights the aquarium.

use rune::time::LocalTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Night,
    Dawn,
    Morning,
    Noon,
    Afternoon,
    Sunset,
    Dusk,
    Evening,
}

/// One moment of the day, which the light reaches at its `hour`.
pub(super) struct Moment {
    pub stage: Stage,
    pub hour: f64,
    pub tint: [f64; 3],
    pub glow: [f64; 3],
    pub rays: f64,
    pub depth: f64,
    pub activity: f64,
    pub plankton: f64,
}

const fn moment(stage: Stage, hour: f64, tint: u32, glow: u32, [rays, depth, activity, plankton]: [f64; 4]) -> Moment {
    Moment { stage, hour, tint: channels(tint), glow: channels(glow), rays, depth, activity, plankton }
}

/// Red, green and blue, from 0 to 255.
const fn channels(rgb: u32) -> [f64; 3] {
    let [_, r, g, b] = rgb.to_be_bytes();
    [r as f64, g as f64, b as f64]
}

pub(super) const DAY: [Moment; 8] = [
    moment(Stage::Night, 2.0, 0x46557e, 0x000004, [0.2, -1.6, 0.3, 1.0]),
    moment(Stage::Dawn, 6.5, 0xaa9cb6, 0x22101a, [0.5, -0.7, 0.6, 0.35]),
    moment(Stage::Morning, 9.0, 0xe6f0f4, 0x0e1612, [0.95, 0.0, 1.0, 0.0]),
    moment(Stage::Noon, 13.0, 0xffffff, 0x0a1a1c, [1.3, 0.5, 1.0, 0.0]),
    moment(Stage::Afternoon, 16.0, 0xf6eedc, 0x18120a, [1.05, 0.2, 0.95, 0.0]),
    moment(Stage::Sunset, 19.0, 0xf2b896, 0x2a1006, [0.8, -0.2, 0.8, 0.1]),
    moment(Stage::Dusk, 20.5, 0x8e7aa6, 0x160a1c, [0.35, -0.9, 0.6, 0.55]),
    moment(Stage::Evening, 22.5, 0x5a689a, 0x0a0a1e, [0.25, -1.3, 0.45, 0.85]),
];

/// How much a light style lifts the colours, so that its night can still be read.
const LIGHT_THEME_LIFT: f64 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Daylight {
    /// the nearest moment
    pub stage: Stage,
    /// what the colours are multiplied by, from 0 to 1
    pub tint: [f64; 3],
    /// what is added to them, from 0 to 255
    pub glow: [f64; 3],
    pub rays: f64,
    pub depth: f64,
    pub activity: f64,
    pub plankton: f64,
}

pub fn daylight(hour: f64, light_theme: bool) -> Daylight {
    let hour = hour.rem_euclid(24.0);
    let at = DAY.iter().rposition(|moment| moment.hour <= hour).unwrap_or(DAY.len() - 1);
    let (from, to) = (&DAY[at], &DAY[(at + 1) % DAY.len()]);
    let passed = (hour - from.hour).rem_euclid(24.0) / (to.hour - from.hour).rem_euclid(24.0);
    let share = passed * passed * (3.0 - 2.0 * passed);
    let mix = |from: f64, to: f64| from + (to - from) * share;
    let lift = if light_theme { LIGHT_THEME_LIFT } else { 0.0 };
    Daylight {
        stage: if share < 0.5 { from.stage } else { to.stage },
        tint: std::array::from_fn(|c| {
            let tint = mix(from.tint[c], to.tint[c]) / 255.0;
            tint + (1.0 - tint) * lift
        }),
        glow: std::array::from_fn(|c| mix(from.glow[c], to.glow[c])),
        rays: mix(from.rays, to.rays),
        depth: mix(from.depth, to.depth) * (1.0 - lift),
        activity: mix(from.activity, to.activity),
        plankton: mix(from.plankton, to.plankton) * (1.0 - lift),
    }
}

/// The hour and its fraction, on the clock of the user: `LocalTime::at(cx.unix_ms())`.
pub fn hour_of(time: LocalTime) -> f64 {
    f64::from(time.hour) + f64::from(time.minute) / 60.0 + f64::from(time.second) / 3600.0
}
