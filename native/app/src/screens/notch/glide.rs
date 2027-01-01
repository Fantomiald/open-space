//! A length that goes to another without a bounce, from where it is and as fast as it was going.

use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, Default)]
pub struct Glide {
    pub at: f32,
    speed: f32,
    /// when it last moved; none at rest
    since: Option<f64>,
}

impl Glide {
    pub fn land(&mut self, to: f32) {
        *self = Self { at: to, speed: 0.0, since: None };
    }

    pub fn moves(&self) -> bool {
        self.since.is_some()
    }

    /// `pace`: about how long the whole way takes, in seconds; `near`: how close counts as there.
    pub fn step(&mut self, to: f32, pace: f32, near: f32, clock: f64) {
        let left = self.at - to;
        if left.abs() <= near && self.speed.abs() <= near * 20.0 {
            self.land(to);
            return;
        }
        let Some(since) = self.since.replace(clock) else { return };
        let (time, pull) = ((clock - since).max(0.0) as f32, TAU / pace);
        let push = self.speed + pull * left;
        let fades = (-pull * time).exp();
        self.at = to + (left + push * time) * fades;
        self.speed = (self.speed - pull * push * time) * fades;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_gets_there_without_going_past_whatever_the_frames() {
        for frame in [1.0 / 120.0, 1.0 / 60.0, 0.15, 2.0] {
            let (mut glide, mut clock) = (Glide::default(), 5.0);
            let mut before = 0.0;
            for _ in 0..400 {
                glide.step(200.0, 0.42, 0.1, clock);
                assert!(glide.at >= before && glide.at <= 200.0, "{} after {before}", glide.at);
                (before, clock) = (glide.at, clock + frame);
            }
            assert!(!glide.moves() && (glide.at - 200.0).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn it_turns_back_from_where_it_is() {
        let mut glide = Glide::default();
        for frame in 0..8 {
            glide.step(200.0, 0.42, 0.1, f64::from(frame) / 60.0);
        }
        let turned = glide.at;
        glide.step(0.0, 0.36, 0.1, 8.0 / 60.0);
        assert!((glide.at - turned).abs() < 30.0, "no jump: {turned} then {}", glide.at);
        for frame in 9..90 {
            glide.step(0.0, 0.36, 0.1, f64::from(frame) / 60.0);
        }
        assert!(!glide.moves() && glide.at.abs() < f32::EPSILON);
    }
}
