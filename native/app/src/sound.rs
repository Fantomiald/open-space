//! The sounds of the app, made from notes. `on` is the user's choice: off, no audio device is opened.
//! The notes, lengths and volumes are those of the page (`src/lib/chime.ts`, `src/lib/intro-sound.ts`).

use std::f64::consts::TAU;
use std::sync::OnceLock;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use rune::{AudioClip, AudioClipError, AudioClipPlayer, AudioOutputError};

mod opening;
use opening::opening;

const RATE: u32 = 44_100;

static SPEAKER: OnceLock<Sender<(Sound, Instant)>> = OnceLock::new();

#[cfg(test)]
thread_local! {
    /// What this test's thread asked to hear: the speaker is one for the whole process.
    pub static ASKED: std::cell::RefCell<Vec<Sound>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sound {
    Chime { blocked: bool },
    Error,
    Intro,
    Skip,
}

/// Several sessions finishing together ring once.
const QUIET: Duration = Duration::from_millis(400);
/// The device is closed this long after a sound ends.
const SLEEP_AFTER: Duration = Duration::from_secs(1);

/// A session finished, or waits for the user (`blocked`: a question or a permission, rung twice).
/// Also the sample heard when sound is turned on.
pub fn chime(on: bool, blocked: bool) {
    ask(on, Sound::Chime { blocked });
}

/// A session just failed.
pub fn error_chime(on: bool) {
    ask(on, Sound::Error);
}

/// The sound of the opening, to call with its first picture.
pub fn intro(on: bool) {
    ask(on, Sound::Intro);
}

/// The user skipped the opening: its sound lifts and fades with it.
pub fn skip_intro() {
    ask(SPEAKER.get().is_some(), Sound::Skip);
}

/// Hands the sound to a thread of its own: making the samples and opening a device take time.
fn ask(on: bool, sound: Sound) {
    if !on {
        return;
    }
    #[cfg(test)]
    ASKED.with_borrow_mut(|asked| asked.push(sound));
    let speaker = SPEAKER.get_or_init(|| {
        let (asked, heard) = channel::<(Sound, Instant)>();
        let thread = std::thread::Builder::new().name("sound".into()).spawn(move || {
            // the tests of the whole screen ring too: nothing is heard from them
            let open = if cfg!(test) { AudioClipPlayer::open_silent } else { AudioClipPlayer::open };
            let mut speaker = Speaker::new(open);
            loop {
                let next = match speaker.left() {
                    Some(left) => heard.recv_timeout(left + SLEEP_AFTER),
                    None => heard.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match next {
                    Ok((sound, asked)) => speaker.play(sound, asked),
                    // a device that started late is still playing: it is looked at again
                    Err(RecvTimeoutError::Timeout) if !speaker.over() => {}
                    Err(RecvTimeoutError::Timeout) => speaker.playing = None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        if let Err(why) = thread {
            eprintln!("sound: {why}");
        }
        asked
    });
    // no thread, no sound: already said above
    let _ = speaker.send((sound, Instant::now()));
}

/// The gain at `t` of a ramp from `from` at `start` to `to` at `end`, exponential as the page's.
fn ramp(t: f64, (start, from): (f64, f64), (end, to): (f64, f64)) -> f64 {
    from * (to / from).powf(((t - start) / (end - start)).clamp(0.0, 1.0))
}

/// Silent, then `level` at `peak`, then silent again at `end`.
fn envelope(t: f64, start: f64, peak: f64, level: f64, end: f64) -> f64 {
    if t < peak { ramp(t, (start, 0.0001), (peak, level)) } else { ramp(t, (peak, level), (end, 0.0001)) }
}

fn frame(seconds: f64) -> usize {
    (seconds * f64::from(RATE)).round() as usize
}

/// Calls `each` with the index and the time of every frame between two seconds, inside `length`.
fn frames(length: usize, from: f64, to: f64, mut each: impl FnMut(usize, f64)) {
    for at in frame(from)..frame(to).min(length) {
        each(at, at as f64 / f64::from(RATE));
    }
}

/// One bell stroke: a sine and its octave, struck at `at` and fading out.
fn strike(samples: &mut [f32], hz: f64, at: f64) {
    for (ratio, level) in [(1.0, 0.22), (2.0, 0.06)] {
        frames(samples.len(), at, at + 0.95, |index, t| {
            let value = (TAU * hz * ratio * (t - at)).sin() * envelope(t, at, at + 0.008, level, at + 0.9);
            samples[index] += value as f32;
        });
    }
}

fn bell(blocked: bool) -> Vec<f32> {
    let mut samples = vec![0.0; frame(if blocked { 1.11 } else { 0.95 })];
    strike(&mut samples, 659.25, 0.0);
    if blocked {
        strike(&mut samples, 880.0, 0.16);
    }
    samples
}

/// The error sound where the system has none.
fn low() -> Vec<f32> {
    let mut samples = vec![0.0; frame(0.95)];
    strike(&mut samples, 196.0, 0.0);
    samples
}

/// macOS's own "Basso", read where the system keeps it, so that no Apple sound ships with the app.
fn system_error() -> Option<AudioClip> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    AudioClip::from_file("/System/Library/Sounds/Basso.aiff").ok()
}

struct Speaker<O> {
    open: O,
    playing: Option<(Sound, AudioClipPlayer)>,
    rang: Option<Instant>,
    /// Since when the opening has been asked for, to stay in step with its picture.
    opened: Instant,
    /// How far the device was when last looked at.
    heard: u64,
    complained: bool,
}

impl<O: Fn(AudioClip) -> Result<AudioClipPlayer, AudioOutputError>> Speaker<O> {
    fn new(open: O) -> Self {
        Self { open, playing: None, rang: None, opened: Instant::now(), heard: 0, complained: false }
    }

    /// Whether the device can be closed: the sound is heard, or the device no longer moves.
    fn over(&mut self) -> bool {
        let Some((_, player)) = &self.playing else { return true };
        let heard = player.frame_position();
        let over = !player.is_playing() || heard == self.heard;
        self.heard = heard;
        over
    }

    /// What is still to be heard.
    fn left(&self) -> Option<Duration> {
        let (_, player) = self.playing.as_ref()?;
        let frames = player.clip().total_frames().saturating_sub(player.frame_position());
        Some(Duration::from_secs_f64(frames as f64 / f64::from(player.sample_rate())))
    }

    /// Plays one sound, never two at once: it takes the place of the one before, but nothing rings
    /// over the opening.
    fn play(&mut self, sound: Sound, asked: Instant) {
        let opening_plays = matches!(&self.playing, Some((Sound::Intro, player)) if player.is_playing());
        match sound {
            Sound::Chime { blocked } => {
                if opening_plays || self.rang.is_some_and(|rang| asked.duration_since(rang) < QUIET) {
                    return;
                }
                self.rang = Some(asked);
                self.start(sound, mono(bell(blocked)), Duration::ZERO);
            }
            Sound::Error if !opening_plays => {
                let clip = system_error().map_or_else(|| mono(low()), Ok);
                self.start(sound, clip, Duration::ZERO);
            }
            Sound::Error => {}
            Sound::Intro => {
                self.opened = asked;
                let clip = stereo(opening(None));
                self.start(sound, clip, asked.elapsed());
            }
            Sound::Skip if opening_plays => {
                let skipped = asked.duration_since(self.opened);
                let clip = stereo(opening(Some(skipped.as_secs_f64())));
                self.start(Sound::Intro, clip, self.opened.elapsed());
            }
            Sound::Skip => {}
        }
    }

    fn start(&mut self, sound: Sound, clip: Result<AudioClip, AudioClipError>, from: Duration) {
        if let Some((_, before)) = self.playing.take() {
            before.stop();
        }
        let opened = clip.map_err(|why| why.to_string()).and_then(|clip| (self.open)(clip).map_err(|why| why.to_string()));
        match opened {
            Ok(player) => {
                // making the samples takes a moment, longer in a debug build
                if from > Duration::from_millis(50) {
                    player.seek(from);
                }
                player.play();
                self.heard = 0;
                self.playing = Some((sound, player));
            }
            Err(why) if !self.complained => {
                self.complained = true;
                eprintln!("sound: no audio output, the app stays silent: {why}");
            }
            Err(_) => {}
        }
    }
}

fn mono(samples: Vec<f32>) -> Result<AudioClip, AudioClipError> {
    AudioClip::from_pcm_f32(RATE, 1, samples)
}

fn stereo(samples: Vec<f32>) -> Result<AudioClip, AudioClipError> {
    AudioClip::from_pcm_f32(RATE, 2, samples)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// How loud `hz` is between two seconds of `samples`, one channel of `channels`.
    fn level(samples: &[f32], channels: usize, from: f64, to: f64, hz: f64) -> f64 {
        let frames = (from * f64::from(RATE)) as usize..(to * f64::from(RATE)) as usize;
        let count = frames.len() as f64;
        let (mut re, mut im) = (0.0, 0.0);
        for at in frames {
            let phase = TAU * hz * at as f64 / f64::from(RATE);
            let value = f64::from(samples[at * channels]);
            re += value * phase.cos();
            im += value * phase.sin();
        }
        2.0 * re.hypot(im) / count
    }

    fn seconds(samples: &[f32], channels: usize) -> f64 {
        samples.len() as f64 / channels as f64 / f64::from(RATE)
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |most, value| most.max(value.abs()))
    }

    #[test]
    fn a_finished_session_rings_one_bell_and_its_octave() {
        let samples = bell(false);
        assert!((seconds(&samples, 1) - 0.95).abs() < 0.001);
        assert!(peak(&samples) > 0.2 && peak(&samples) <= 0.28);
        assert!(level(&samples, 1, 0.008, 0.108, 659.25) > 0.08);
        assert!(level(&samples, 1, 0.008, 0.108, 1318.5) > 0.02);
        assert!(level(&samples, 1, 0.2, 0.3, 880.0) < 0.005);
    }

    #[test]
    fn a_blocked_session_rings_twice() {
        let samples = bell(true);
        assert!((seconds(&samples, 1) - 1.11).abs() < 0.001);
        assert!(level(&samples, 1, 0.0, 0.15, 880.0) < 0.01);
        assert!(level(&samples, 1, 0.17, 0.27, 880.0) > 0.08);
    }

    #[test]
    fn the_error_without_the_system_sound_is_a_low_bell() {
        assert!(level(&low(), 1, 0.008, 0.108, 196.0) > 0.08);
    }

    #[test]
    fn the_opening_plays_the_notes_of_the_page_and_fades_out() {
        let samples = opening(None);
        // closed by the page 6.3 s in, with a fade of 1.6 s
        assert!((seconds(&samples, 2) - 7.9).abs() < 0.001);
        assert!(peak(&samples) > 0.05 && peak(&samples) < 1.0);
        // the thud of the mark, falling from 97.9 Hz, at 1.48 s
        assert!(level(&samples, 2, 1.5, 1.6, 85.0) > 4.0 * level(&samples, 2, 1.3, 1.4, 85.0));
        // the chord, from 2.35 s: its root and its fifth
        for hz in [146.83, 220.245] {
            assert!(level(&samples, 2, 3.0, 4.0, hz) > 4.0 * level(&samples, 2, 3.0, 4.0, hz * 1.19));
        }
        // the tagline, from 3.25 s
        assert!(level(&samples, 2, 3.27, 3.47, 880.98) > 0.001);
        assert!(peak(&samples[samples.len() - 200..]) < 0.001);
    }

    #[test]
    fn skipping_keeps_what_was_heard_and_fades_in_700_ms() {
        let full = opening(None);
        let skipped = opening(Some(3.0));
        assert!((seconds(&skipped, 2) - 3.7).abs() < 0.001);
        let heard = (2.9 * f64::from(RATE)) as usize * 2;
        for at in (0..heard).step_by(997) {
            assert!((full[at] - skipped[at]).abs() < 1e-5, "sample {at}");
        }
        assert!(peak(&skipped[skipped.len() - 200..]) < 0.001);
    }

    fn silent(clip: AudioClip) -> Result<AudioClipPlayer, AudioOutputError> {
        AudioClipPlayer::open_silent(clip)
    }

    fn playing<O>(speaker: &Speaker<O>) -> Option<Sound> {
        speaker.playing.as_ref().map(|(sound, _)| *sound)
    }

    #[test]
    fn several_sessions_finishing_together_ring_once() {
        let opened = Cell::new(0);
        let mut speaker = Speaker::new(|clip| {
            opened.set(opened.get() + 1);
            silent(clip)
        });
        let now = Instant::now();
        speaker.play(Sound::Chime { blocked: false }, now);
        speaker.play(Sound::Chime { blocked: true }, now + Duration::from_millis(399));
        assert_eq!(opened.get(), 1);
        speaker.play(Sound::Chime { blocked: true }, now + Duration::from_millis(401));
        assert_eq!(opened.get(), 2);
    }

    #[test]
    fn a_new_sound_stops_the_one_before() {
        let mut speaker = Speaker::new(silent);
        speaker.play(Sound::Chime { blocked: false }, Instant::now());
        let before = speaker.playing.as_ref().unwrap().1.clone();
        assert!(before.is_playing());
        speaker.play(Sound::Error, Instant::now());
        assert!(!before.is_playing());
        assert_eq!(playing(&speaker), Some(Sound::Error));
    }

    #[test]
    fn nothing_rings_over_the_opening() {
        let mut speaker = Speaker::new(silent);
        speaker.play(Sound::Intro, Instant::now());
        speaker.play(Sound::Chime { blocked: true }, Instant::now());
        speaker.play(Sound::Error, Instant::now());
        assert_eq!(playing(&speaker), Some(Sound::Intro));
    }

    #[test]
    fn skipping_swaps_the_opening_and_does_nothing_without_one() {
        let opened = Cell::new(0);
        let mut speaker = Speaker::new(|clip| {
            opened.set(opened.get() + 1);
            silent(clip)
        });
        speaker.play(Sound::Skip, Instant::now());
        assert_eq!(opened.get(), 0);
        speaker.play(Sound::Intro, Instant::now());
        let before = speaker.playing.as_ref().unwrap().1.clone();
        speaker.play(Sound::Skip, Instant::now());
        assert_eq!(opened.get(), 2);
        assert!(!before.is_playing());
        assert!(speaker.playing.as_ref().unwrap().1.clip().total_frames() < before.clip().total_frames());
    }

    #[test]
    fn a_computer_without_sound_stays_silent_and_says_so_once() {
        let mut speaker = Speaker::new(|_| Err(AudioOutputError::Unsupported));
        let now = Instant::now();
        speaker.play(Sound::Error, now);
        assert!(speaker.complained);
        speaker.play(Sound::Intro, now);
        speaker.play(Sound::Skip, now);
        assert!(speaker.playing.is_none());
    }

    #[test]
    fn a_sound_the_device_is_late_with_is_not_cut_off() {
        let mut speaker = Speaker::new(silent);
        assert!(speaker.over());
        speaker.play(Sound::Chime { blocked: true }, Instant::now());
        std::thread::sleep(Duration::from_millis(100));
        assert!(!speaker.over(), "it is still being heard");
        speaker.playing.as_ref().unwrap().1.pause();
        assert!(speaker.over(), "a device that stopped is closed");
    }

    #[test]
    fn sound_turned_off_opens_nothing() {
        chime(false, true);
        error_chime(false);
        intro(false);
        skip_intro();
        // the speaker is one for the process, and other tests ring: skipping follows it, nothing else is asked
        assert!(ASKED.with_borrow(|asked| asked.iter().all(|sound| *sound == Sound::Skip)));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_systems_error_sound_is_read() {
        let clip = system_error().expect("Basso is part of macOS");
        assert!(clip.total_frames() > 10_000);
    }

    #[test]
    fn what_the_server_says_rings_in_the_window() {
        let (outbox, _news) = crate::testing::nowhere();
        let mut window = crate::testing::Window::new(outbox);
        let session = |id: &str, state: &str| serde_json::json!({ "id": id, "name": id, "state": state, "turns": 1, "lastSeq": 1 });
        let mut hears = |message: serde_json::Value| {
            let message = snowkite_core::protocol::parse(&message.to_string()).expect("a message");
            window.rt.update(|app, tx| app.hear(snowkite_core::net::link::News::Message(Box::new(message)), tx));
            ASKED.with_borrow_mut(std::mem::take)
        };
        assert!(hears(serde_json::json!({ "t": "hello", "sessions": [session("a", "work"), session("b", "work")] })).is_empty());
        assert_eq!(hears(serde_json::json!({ "t": "session", "session": session("b", "perm") })), [Sound::Chime { blocked: true }]);
        assert_eq!(hears(serde_json::json!({ "t": "session", "session": session("b", "error") })), [Sound::Error]);
    }
}
