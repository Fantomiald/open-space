//! `src/state/dictation.ts`: speech cut at its pauses, the bars of its wave, and the words put where the caret was.

use std::sync::Arc;

use crate::rules::js;

pub const HOLD_MS: f64 = 400.0;
pub const MAX_DICTATION_MS: f64 = 30.0 * 60_000.0;
/// Cancelled after this much speech, a dictation can be taken back.
pub const RECOVERABLE_SECONDS: f64 = 3.0;

const PAUSE_SECONDS: f64 = 0.5;
const MIN_SEGMENT_SECONDS: f64 = 4.0;
const MAX_SEGMENT_SECONDS: f64 = 20.0;
const FORCED_CUT_SECONDS: f64 = 6.0;
const WHOLE_SECONDS: f64 = 30.0;
const SHORT_TAIL_SECONDS: f64 = 4.0;
const SILENT_PEAK: f64 = 0.0025;
const SPEECH_FLOOR: f64 = 0.006;
const LOUDEST_NOISE: f64 = 0.03;
const FLOOR_RISE: f64 = 0.00005;

/// Samples of 16 bits, as they are sent.
pub type Speech = Arc<[i16]>;

pub fn loudness(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&sample| f64::from(sample) * f64::from(sample)).sum();
    (sum / samples.len() as f64).sqrt()
}

/// From 0 for silence to 1 for a shout.
pub fn wave_height(rms: f64) -> f64 {
    if rms <= 0.005 {
        return 0.0;
    }
    ((rms / 0.005).log2() / (0.4_f64 / 0.005).log2()).min(1.0)
}

/// Adds a sample to the wave, which keeps the last `size`, the newest at the end.
pub fn push_sample(history: &mut Vec<f64>, value: f64, size: usize) {
    history.push(value);
    history.drain(..history.len().saturating_sub(size));
}

/// "1:15"
pub fn elapsed_label(ms: f64) -> String {
    let seconds = (ms / 1000.0).floor().max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub fn to_speech(samples: &[f32]) -> Vec<i16> {
    // `as` keeps what is out of range at its end, and makes a silence of what is no number
    samples.iter().map(|&sample| js::round(f64::from(sample).clamp(-1.0, 1.0) * 32_767.0) as i16).collect()
}

fn seconds(length: usize, rate: u32) -> f64 {
    length as f64 / f64::from(rate)
}

struct Chunk {
    speech: Vec<i16>,
    rms: f64,
}

/// Cuts what the microphone gives into pieces, at the pauses, so that the first ones are heard while the next are said.
pub struct SpeechCutter {
    rate: u32,
    chunks: Vec<Chunk>,
    length: usize,
    quiet: usize,
    /// how loud the room is when nobody speaks
    floor: f64,
}

impl SpeechCutter {
    pub fn new(rate: u32) -> Self {
        Self { rate, chunks: vec![], length: 0, quiet: 0, floor: f64::INFINITY }
    }

    /// The piece these samples end, if they do.
    pub fn push(&mut self, samples: &[f32]) -> Option<Speech> {
        let rms = loudness(samples);
        self.floor = rms.min(self.floor + FLOOR_RISE);
        self.chunks.push(Chunk { speech: to_speech(samples), rms });
        self.length += samples.len();
        let speaks = rms > LOUDEST_NOISE.min(SPEECH_FLOOR.max(self.floor * 2.5));
        self.quiet = if speaks { 0 } else { self.quiet + samples.len() };
        if seconds(self.length, self.rate) >= MIN_SEGMENT_SECONDS && seconds(self.quiet, self.rate) >= PAUSE_SECONDS {
            return self.take(self.chunks.len());
        }
        if seconds(self.length, self.rate) >= MAX_SEGMENT_SECONDS {
            return self.take(self.quietest_cut());
        }
        None
    }

    /// What is left; none when it is a silence.
    pub fn finish(&mut self) -> Option<Speech> {
        self.take(self.chunks.len())
    }

    /// Before the quietest of the last chunks.
    fn quietest_cut(&self) -> usize {
        let mut reach = FORCED_CUT_SECONDS * f64::from(self.rate);
        let mut best = self.chunks.len();
        for (at, chunk) in self.chunks.iter().enumerate().skip(1).rev() {
            if reach <= 0.0 {
                break;
            }
            reach -= chunk.speech.len() as f64;
            if self.chunks.get(best).is_none_or(|quietest| chunk.rms < quietest.rms) {
                best = at;
            }
        }
        best
    }

    fn take(&mut self, count: usize) -> Option<Speech> {
        let taken: Vec<Chunk> = self.chunks.drain(..count).collect();
        self.length = self.chunks.iter().map(|chunk| chunk.speech.len()).sum();
        self.quiet = self.quiet.min(self.length);
        let heard = taken.iter().any(|chunk| chunk.rms > SILENT_PEAK);
        heard.then(|| taken.into_iter().flat_map(|chunk| chunk.speech).collect())
    }
}

/// A piece of what was said, with its words once they are known.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub speech: Speech,
    pub text: Option<String>,
}

impl Segment {
    pub fn new(speech: Speech) -> Self {
        Self { speech, text: None }
    }
}

pub fn seconds_of(segments: &[Segment], rate: u32) -> f64 {
    seconds(segments.iter().map(|segment| segment.speech.len()).sum(), rate)
}

/// The pieces once all is said: a short dictation is heard again whole, and a few last words with what came before, for
/// the model writes better what it hears at once.
pub fn close_segments(mut segments: Vec<Segment>, tail: Option<Speech>, rate: u32) -> Vec<Segment> {
    let short_tail = tail.as_ref().is_some_and(|tail| seconds(tail.len(), rate) < SHORT_TAIL_SECONDS);
    segments.extend(tail.map(Segment::new));
    let last_two = segments.len().saturating_sub(2);
    let from = if segments.len() < 2 {
        return segments;
    } else if seconds_of(&segments, rate) <= WHOLE_SECONDS {
        0
    } else if short_tail && seconds_of(&segments[last_two..], rate) <= WHOLE_SECONDS {
        last_two
    } else {
        return segments;
    };
    let joined = segments.drain(from..).flat_map(|segment| segment.speech.to_vec()).collect();
    segments.push(Segment::new(joined));
    segments
}

/// The words known, in the order they were said, up to the first piece still missing.
pub fn heard_so_far(segments: &[Segment]) -> String {
    let known = segments.iter().map_while(|segment| segment.text.as_deref());
    known.map(js::trim).filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Where dictated words go in a text: what is around them, and those already there.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Place {
    pub before: String,
    pub after: String,
    written: String,
}

fn spaced(left: &str, right: &str) -> String {
    let close = |sign: char| js::is_space(sign) || ",.;:!?)".contains(sign);
    let joined = left.is_empty() || right.is_empty() || left.ends_with(js::is_space) || right.starts_with(close);
    format!("{left}{}{right}", if joined { "" } else { " " })
}

impl Place {
    /// At `caret`, in bytes.
    pub fn open(text: &str, caret: usize) -> Self {
        let (before, after) = text.split_at(text.floor_char_boundary(caret));
        Self { before: before.to_owned(), after: after.to_owned(), written: String::new() }
    }

    fn composed(&self) -> String {
        if self.written.is_empty() { format!("{}{}", self.before, self.after) } else { spaced(&spaced(&self.before, &self.written), &self.after) }
    }

    /// `current` was typed in meanwhile: the words are looked for in it, else they go at its end.
    fn reopened(&self, current: &str) -> Self {
        match current.rfind(&self.written).filter(|_| !self.written.is_empty()) {
            Some(at) => Self { before: current[..at].to_owned(), after: current[at + self.written.len()..].to_owned(), written: self.written.clone() },
            None => Self::open(current, current.len()),
        }
    }

    /// `current` with `heard` in place of the words written before, and where they end.
    pub fn write(&mut self, current: &str, heard: &str) -> (String, usize) {
        if current != self.composed() {
            *self = self.reopened(current);
        }
        heard.clone_into(&mut self.written);
        let caret = if heard.is_empty() { self.before.len() } else { spaced(&self.before, heard).len() };
        (self.composed(), caret)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 1000;
    const CHUNK: usize = 100;

    fn said(seconds: f64, level: f32) -> Vec<Vec<f32>> {
        vec![vec![level; CHUNK]; (seconds * f64::from(RATE) / CHUNK as f64).round() as usize]
    }

    /// The seconds of each piece cut while these are said.
    fn cut(cutter: &mut SpeechCutter, chunks: &[Vec<Vec<f32>>]) -> Vec<f64> {
        chunks.concat().iter().filter_map(|chunk| cutter.push(chunk)).map(|speech| seconds(speech.len(), RATE)).collect()
    }

    fn silence(seconds: usize) -> Speech {
        vec![0; seconds * RATE as usize].into()
    }

    fn segment(seconds: usize, text: Option<&str>) -> Segment {
        Segment { speech: silence(seconds), text: text.map(str::to_owned) }
    }

    fn shown(segments: &[Segment]) -> Vec<(f64, Option<&str>)> {
        segments.iter().map(|segment| (seconds(segment.speech.len(), RATE), segment.text.as_deref())).collect()
    }

    fn written(text: &str, caret: usize, heard: &str) -> (String, usize, Place) {
        let mut place = Place::open(text, caret);
        let (text, caret) = place.write(text, heard);
        (text, caret, place)
    }

    /// measures a sound and its bar
    #[test]
    fn a_sound_is_measured_and_has_its_bar() {
        assert_eq!(loudness(&[]), 0.0);
        assert_eq!(loudness(&[0.5, -0.5]), 0.5);
        assert_eq!(wave_height(0.001), 0.0);
        assert_eq!(wave_height(1.0), 1.0);
        let mut history = vec![1.0, 2.0, 3.0];
        push_sample(&mut history, 4.0, 3);
        assert_eq!(history, [2.0, 3.0, 4.0]);
        assert_eq!(elapsed_label(65_400.0), "1:05");
        assert_eq!(elapsed_label(-5.0), "0:00");
    }

    /// never wraps a sound too loud
    #[test]
    fn a_sound_too_loud_is_never_wrapped() {
        assert_eq!(to_speech(&[0.0, 1.0, -1.0, 2.0, -2.0]), [0, 32_767, -32_767, 32_767, -32_767]);
    }

    /// cuts at a pause once enough was said, never in the middle of a short sentence
    #[test]
    fn a_pause_cuts_once_enough_was_said() {
        let mut cutter = SpeechCutter::new(RATE);
        assert_eq!(cut(&mut cutter, &[said(0.2, 0.0), said(2.0, 0.2), said(1.0, 0.0), said(4.0, 0.2)]), [0.0; 0]);
        assert_eq!(cut(&mut cutter, &[said(1.0, 0.0)]), [7.7]);
    }

    /// cuts someone who never pauses at the quietest moment of the last seconds
    #[test]
    fn someone_who_never_pauses_is_cut_at_the_quietest_moment() {
        let mut cutter = SpeechCutter::new(RATE);
        assert_eq!(cut(&mut cutter, &[said(16.0, 0.2), said(0.1, 0.05), said(3.9, 0.2)]), [16.0]);
        assert_eq!(cutter.finish().map(|speech| speech.len()), Some(4 * RATE as usize));
    }

    /// hears a pause over a steady noise
    #[test]
    fn a_pause_is_heard_over_a_steady_noise() {
        let mut cutter = SpeechCutter::new(RATE);
        assert_eq!(cut(&mut cutter, &[said(0.5, 0.02), said(7.0, 0.2), said(1.0, 0.02)]).len(), 1);
    }

    /// has nothing to send of a silence
    #[test]
    fn a_silence_has_nothing_to_send() {
        let mut cutter = SpeechCutter::new(RATE);
        assert_eq!(cut(&mut cutter, &[said(30.0, 0.0005)]), [0.0; 0]);
        assert_eq!(cutter.finish(), None);
    }

    /// hears a short one again in one piece
    #[test]
    fn a_short_one_is_heard_again_in_one_piece() {
        assert_eq!(shown(&close_segments(vec![segment(8, Some("Je veux que."))], Some(silence(3)), RATE)), [(11.0, None)]);
    }

    /// only joins the last words of a long one to what came before
    #[test]
    fn only_the_last_words_of_a_long_one_are_joined() {
        let long = || vec![segment(20, Some("Un.")), segment(20, Some("Deux."))];
        assert_eq!(shown(&close_segments(long(), Some(silence(2)), RATE)), [(20.0, Some("Un.")), (22.0, None)]);
        assert_eq!(close_segments(long(), Some(silence(10)), RATE).len(), 3);
        assert_eq!(close_segments(vec![], None, RATE).len(), 0);
    }

    /// shows what was heard in order, up to the first piece still missing
    #[test]
    fn what_was_heard_is_shown_in_order() {
        let segments = [segment(1, Some(" Un. ")), segment(1, Some("")), segment(1, Some("Deux.")), segment(1, None), segment(1, Some("Quatre."))];
        assert_eq!(heard_so_far(&segments), "Un. Deux.");
    }

    /// at the caret, spaced from what surrounds them
    #[test]
    fn words_go_at_the_caret_spaced_from_what_surrounds_them() {
        let (text, caret, mut place) = written("Salut toi", 5, "à");
        // in bytes, where the page counts 7 letters
        assert_eq!((text.as_str(), caret), ("Salut à toi", "Salut à".len()));
        assert_eq!(place.write(&text, "à vous et").0, "Salut à vous et toi");
        assert_eq!(written("Oui.", 3, "merci").0, "Oui merci.");
    }

    /// keeps what was typed meanwhile
    #[test]
    fn what_was_typed_meanwhile_is_kept() {
        let (_, _, mut place) = written("", 0, "Bonjour");
        assert_eq!(place.write("Bonjour, JD", "Bonjour à tous").0, "Bonjour à tous, JD");
        assert_eq!(Place::open("", 0).write("tapé", "dit").0, "tapé dit");
    }

    /// gives the field back as it was when cancelled
    #[test]
    fn a_cancelled_one_gives_the_field_back() {
        let (text, _, mut place) = written("Salut toi", 5, "à");
        assert_eq!(place.write(&text, "").0, "Salut toi");
    }
}
