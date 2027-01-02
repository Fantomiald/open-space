//! The films made of pieces: written once in `src/state/tour-films.ts`, read here from what
//! `node native/tools/tour-films.ts` takes from it.

use serde::Deserialize;

use super::page_tour::{FILMS, Film, TourPage, settled};

type Span = (f64, f64);

/// One thing on the stage: where it is, when it comes, moves and leaves, and what it shows.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Piece {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub at: Option<f64>,
    pub over: Option<f64>,
    pub from: Option<[f32; 3]>,
    pub until: Option<f64>,
    /// when, in how long, how far from its own place, at what scale
    pub moves: Vec<(f64, f64, f32, f32, f32)>,
    pub dims: Option<(f64, f32)>,
    /// `across` or `up`, when, in how long
    pub grows: Option<(String, f64, f64)>,
    pub fill: Option<String>,
    pub edge: Option<String>,
    pub radius: f32,
    pub clip: bool,
    /// by its key among the words of the films
    pub text: Option<String>,
    pub say: Option<String>,
    pub size: Option<f32>,
    pub weight: Option<f32>,
    pub tone: Option<String>,
    pub align: Option<String>,
    pub typed: Option<Span>,
    /// from, to, when, in how long
    pub climb: Option<(f64, f64, f64, f64)>,
    pub before: String,
    pub after: String,
    pub icon: Option<String>,
    pub logo: Option<String>,
    pub brand: bool,
    pub mark: Option<String>,
    pub line: Option<Vec<f32>>,
    pub wire: Option<[[f32; 2]; 4]>,
    pub hand: bool,
    pub kids: Vec<Piece>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub at: [f32; 2],
    pub scale: f32,
    pub opacity: f32,
    pub grown: f32,
}

const LEAVES: f64 = 0.2;
const COMES: f64 = 0.36;

impl Piece {
    pub fn pose(&self, seconds: f64) -> Pose {
        let at = self.at.unwrap_or_default();
        let comes = self.from.is_some() || at > 0.0;
        let share = if comes { settled((seconds - at) / self.over.unwrap_or(COMES)) } else { 1.0 };
        let share = if comes && seconds < at { 0.0 } else { share };
        let [from_x, from_y, from_scale] = self.from.unwrap_or([0.0, 14.0, 1.0]);
        let (mut x, mut y, mut scale) = (0.0, 0.0, 1.0);
        for &(start, lasts, to_x, to_y, to_scale) in &self.moves {
            if seconds <= start {
                break;
            }
            let moved = settled((seconds - start) / lasts);
            x += (to_x - x) * moved;
            y += (to_y - y) * moved;
            scale += (to_scale - scale) * moved;
        }
        let part = |from: f64| ((seconds - from) / LEAVES).clamp(0.0, 1.0) as f32;
        let left = 1.0 - self.until.map_or(0.0, part);
        let dimmed = self.dims.map_or(1.0, |(from, to)| 1.0 + (to - 1.0) * part(from));
        let grown = self.grows.as_ref().map_or(1.0, |(_, from, over)| settled((seconds - from) / over));
        Pose { at: [x + from_x * (1.0 - share), y + from_y * (1.0 - share)], scale: scale * (from_scale + (1.0 - from_scale) * share), opacity: share * left * dimmed, grown }
    }
}

#[derive(Debug, Deserialize)]
pub struct PieceFilm {
    #[serde(flatten)]
    pub film: Film,
    pub pieces: Vec<Piece>,
}

/// The film of a step; none for the pipelines, whose agents are drawn from their plan.
pub fn piece_film(page: TourPage, step: usize) -> Option<&'static PieceFilm> {
    FILMS.pieces.get(page.as_str())?.get(step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::t;

    #[test]
    fn every_step_has_its_film_and_every_word_is_there() {
        fn words(pieces: &[Piece]) -> Vec<&str> {
            pieces.iter().flat_map(|piece| piece.text.as_deref().into_iter().chain(words(&piece.kids))).collect()
        }
        for page in TourPage::ALL.into_iter().filter(|page| !matches!(page, TourPage::Pipelines | TourPage::Swarm)) {
            for step in 0..page.words().2.len() {
                let film = piece_film(page, step).unwrap_or_else(|| panic!("{page:?} {step} has no film"));
                let said = words(&film.pieces);
                assert!(!said.is_empty());
                assert!(said.iter().all(|key| t().tour.film.get(key).is_some()), "{page:?} {step}: {said:?}");
            }
            assert!(piece_film(page, page.words().2.len()).is_none());
        }
    }

    #[test]
    fn a_piece_comes_moves_and_goes() {
        let piece = Piece { at: Some(1.0), moves: vec![(2.0, 1.0, 50.0, 0.0, 2.0)], until: Some(4.0), ..Piece::default() };
        let pose = |x: f32, y: f32, scale: f32, opacity: f32| Pose { at: [x, y], scale, opacity, grown: 1.0 };
        assert_eq!(piece.pose(0.9), pose(0.0, 14.0, 1.0, 0.0));
        assert_eq!(piece.pose(1.5), pose(0.0, 0.0, 1.0, 1.0));
        assert_eq!(piece.pose(3.0), pose(50.0, 0.0, 2.0, 1.0));
        assert_eq!(piece.pose(4.3).opacity, 0.0);
    }
}
