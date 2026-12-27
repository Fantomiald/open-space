//! The sound of the opening, made sample by sample as `src/lib/intro-sound.ts` has the browser make it.

use std::f64::consts::TAU;

use super::{RATE, envelope, frame, frames, ramp};

const ROOT: f64 = 146.83;
const PAD: [f64; 5] = [1.0, 1.5, 2.0, 2.5198, 3.0];
const GLINTS: [f64; 5] = [1174.66, 1318.51, 1479.98, 1760.0, 1975.53];
const LEVEL: f64 = 0.55;
const WET: f64 = 0.42;
/// When the page skips or closes its opening, and how long it then takes to fade.
const CLOSES: (f64, f64) = (6.3, 1.6);
const SKIP_FADE: f64 = 0.7;
const LIFT: f64 = 5.6;

/// What the notes are sent to: heard as they are, and through the reverb.
struct Mix {
    dry: Vec<f64>,
    wet: Vec<f64>,
    seed: u64,
}

impl Mix {
    fn new(length: usize) -> Self {
        Self { dry: vec![0.0; length], wet: vec![0.0; length], seed: 0x9e37_79b9_7f4a_7c15 }
    }

    fn out(&mut self, at: usize, value: f64, reverb: f64) {
        self.dry[at] += value;
        self.wet[at] += value * reverb;
    }

    /// Between -1 and 1, the same from one run to the next.
    fn noise(&mut self) -> f64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
    }

    /// An oscillator of `hz(t)` under `gain(t)`.
    fn voice(&mut self, from: f64, to: f64, reverb: f64, hz: impl Fn(f64) -> f64, gain: impl Fn(f64) -> f64) {
        let mut phase = 0.0;
        frames(self.dry.len(), from, to, |at, t| {
            self.out(at, f64::sin(TAU * phase) * gain(t), reverb);
            phase += hz(t) / f64::from(RATE);
        });
    }

    fn tone(&mut self, hz: f64, at: f64, level: f64, decay: f64, reverb: f64) {
        self.voice(at, at + decay + 0.05, reverb, |_| hz, |t| envelope(t, at, at + 0.012, level, at + decay));
    }

    /// Noise through a band that moves from one pitch to another.
    fn sweep(&mut self, at: f64, seconds: f64, (from, to): (f64, f64), level: f64) {
        let mut filter = Filter::default();
        frames(self.dry.len(), at, at + seconds + 0.1, |index, t| {
            let (sin, cos) = (TAU * ramp(t, (at, from), (at + seconds, to)) / f64::from(RATE)).sin_cos();
            let alpha = sin / (2.0 * 1.4);
            let noise = self.noise();
            let band = filter.run(noise, [alpha, 0.0, -alpha], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]);
            self.out(index, band * envelope(t, at, at + seconds * 0.8, level, at + seconds), 0.5);
        });
    }

    fn rise(&mut self, now: f64) {
        self.sweep(now + 0.15, 1.35, (220.0, 2600.0), 0.05);
        self.voice(now, now + 1.7, 0.2, |t| ramp(t, (now, ROOT / 2.0), (now + 1.4, ROOT)), |t| envelope(t, now, now + 1.3, 0.07, now + 1.6));
    }

    fn ignite(&mut self, now: f64) {
        self.voice(now, now + 0.75, 0.3, |t| ramp(t, (now, ROOT / 1.5), (now + 0.5, ROOT / 3.0)), |t| envelope(t, now, now + 0.01, 0.32, now + 0.7));
        for (strand, hz) in (0_u8..).zip(GLINTS) {
            self.tone(hz, now + 0.03 + f64::from(strand) * 0.11, 0.016, 0.5, 0.6);
        }
    }

    /// The chord that holds until `lift`.
    fn bloom(&mut self, now: f64, lift: Option<f64>) {
        let held = |t: f64| {
            if t < now + 0.7 { ramp(t, (now, 0.0001), (now + 0.7, 0.11)) } else { ramp(t, (now + 0.7, 0.11), (now + 2.4, 0.06)) }
        };
        let gain = |t: f64| match lift {
            Some(lift) if t >= lift => ramp(t, (lift, held(lift).max(0.0001)), (lift + 1.1, 0.0001)),
            _ => held(t),
        };
        let stops = lift.map_or(f64::INFINITY, |lift| lift + 1.15);
        let length = self.dry.len();
        let mut chord = vec![0.0; length];
        for ratio in PAD {
            for cents in [-4.0, 4.0] {
                let step = ROOT * ratio * f64::powf(2.0, cents / 1200.0) / f64::from(RATE);
                let mut phase: f64 = 0.0;
                frames(length, now, stops, |at, _| {
                    let wave = if ratio == 1.0 {
                        // a triangle, starting at zero and rising
                        1.0 - 4.0 * ((phase + 0.25).fract() - 0.5).abs()
                    } else {
                        (TAU * phase).sin()
                    };
                    chord[at] += wave / PAD.len() as f64 / 2.0;
                    phase += step;
                });
            }
        }
        let mut filter = Filter::default();
        frames(length, now, stops, |at, t| {
            let (sin, cos) = (TAU * ramp(t, (now, 500.0), (now + 1.6, 2200.0)) / f64::from(RATE)).sin_cos();
            // the browser reads the Q of a low pass in decibels, 1 by default
            let alpha = sin / (2.0 * f64::powf(10.0, 1.0 / 20.0));
            let side = (1.0 - cos) / 2.0;
            let soft = filter.run(chord[at], [side, 2.0 * side, side], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]);
            self.out(at, soft * gain(t), 0.7);
        });
        self.tone(ROOT * 4.0, now + 0.04, 0.07, 2.6, 0.6);
        self.tone(ROOT * 8.0, now + 0.04, 0.018, 1.8, 0.6);
    }

    fn name(&mut self, now: f64) {
        for (step, at) in [0, 2, 4].into_iter().zip([0.0, 0.09, 0.18]) {
            self.tone(GLINTS[step] * 2.0, now + at, 0.006, 0.6, 0.9);
        }
    }

    fn tagline(&mut self, now: f64) {
        self.tone(ROOT * 3.0, now, 0.035, 2.2, 0.6);
        self.tone(ROOT * 6.0, now + 0.02, 0.01, 1.6, 0.6);
    }
}

/// A filter of the second order, its coefficients free to change from one sample to the next.
#[derive(Default)]
struct Filter {
    x: [f64; 2],
    y: [f64; 2],
}

impl Filter {
    fn run(&mut self, input: f64, b: [f64; 3], a: [f64; 3]) -> f64 {
        let output = (b[0] * input + b[1] * self.x[0] + b[2] * self.x[1] - a[1] * self.y[0] - a[2] * self.y[1]) / a[0];
        self.x = [input, self.x[0]];
        self.y = [output, self.y[0]];
        output
    }
}

/// `skip`: the second at which the user skipped the opening. Stereo, interleaved.
pub(super) fn opening(skip: Option<f64>) -> Vec<f32> {
    let skip = skip.filter(|at| *at < CLOSES.0);
    let (closes, fade) = skip.map_or(CLOSES, |at| (at, SKIP_FADE));
    let length = frame(closes + fade);
    let lift = skip.map_or(LIFT, |at| at.min(LIFT)) + 0.01;
    let mut mix = Mix::new(length);
    // the cues of the page, those a skipped opening never reaches left out
    let reached = |at: f64| skip.is_none_or(|skip| at < skip + SKIP_FADE);
    mix.rise(0.01);
    if reached(1.48) {
        mix.ignite(1.49);
    }
    if reached(2.35) {
        mix.bloom(2.36, Some(lift));
    }
    if reached(2.65) {
        mix.name(2.66);
    }
    if reached(3.25) {
        mix.tagline(3.26);
    }
    mix.sweep(lift, 0.9, (1800.0, 380.0), 0.025);

    let [left, right] = reverb(&mix.wet);
    let mut samples = Vec::with_capacity(length * 2);
    for at in 0..length {
        let t = at as f64 / f64::from(RATE);
        let master = LEVEL * (1.0 - ((t - closes) / fade).clamp(0.0, 1.0));
        for side in [&left, &right] {
            samples.push(((mix.dry[at] + side[at]) * master) as f32);
        }
    }
    samples
}

/// What the page's convolver makes of `wet`: 2.8 s of fading noise on each side, brought to the loudness
/// a browser gives an impulse.
fn reverb(wet: &[f64]) -> [Vec<f64>; 2] {
    let tail = frame(2.8);
    let size = (wet.len() + tail).next_power_of_two();
    let mut noise = Mix::new(0);
    // the two sides travel together, one as the real part and the other as the imaginary one
    let mut impulse = vec![(0.0, 0.0); size];
    for (at, sample) in impulse.iter_mut().take(tail).enumerate() {
        let shape = (1.0 - at as f64 / tail as f64).powf(3.2);
        *sample = (noise.noise() * shape, noise.noise() * shape);
    }
    let energy: f64 = impulse.iter().map(|(l, r)| l * l + r * r).sum();
    let power = (energy / (2 * tail) as f64).sqrt().max(0.000_125);
    let scale = WET * 0.00125 / power * 44_100.0 / f64::from(RATE);

    let mut signal = vec![(0.0, 0.0); size];
    for (sample, value) in signal.iter_mut().zip(wet) {
        sample.0 = *value;
    }
    transform(&mut signal);
    transform(&mut impulse);
    // the way back is the way there between two conjugates
    for (s, i) in signal.iter_mut().zip(&impulse) {
        *s = (s.0 * i.0 - s.1 * i.1, -(s.0 * i.1 + s.1 * i.0));
    }
    transform(&mut signal);
    let scale = scale / size as f64;
    [signal.iter().take(wet.len()).map(|s| s.0 * scale).collect(), signal.iter().take(wet.len()).map(|s| -s.1 * scale).collect()]
}

/// The fast Fourier transform, in place, of a length that is a power of two.
fn transform(data: &mut [(f64, f64)]) {
    let size = data.len();
    let bits = size.trailing_zeros();
    for at in 0..size {
        let other = at.reverse_bits() >> (usize::BITS - bits);
        if other > at {
            data.swap(at, other);
        }
    }
    // the roots of one, computed once: turning by multiplication would drift over a million of them
    let roots: Vec<(f64, f64)> = (0..size / 2)
        .map(|at| {
            let (sin, cos) = (-TAU * at as f64 / size as f64).sin_cos();
            (cos, sin)
        })
        .collect();
    let mut span = 2;
    while span <= size {
        for block in data.chunks_exact_mut(span) {
            let (low, high) = block.split_at_mut(span / 2);
            for (at, (a, b)) in low.iter_mut().zip(high).enumerate() {
                let root = roots[at * (size / span)];
                let turned = (b.0 * root.0 - b.1 * root.1, b.0 * root.1 + b.1 * root.0);
                *b = (a.0 - turned.0, a.1 - turned.1);
                *a = (a.0 + turned.0, a.1 + turned.1);
            }
        }
        span *= 2;
    }
}
