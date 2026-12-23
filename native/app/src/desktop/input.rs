//! The microphone. Spelling needs nothing here: a text field asks the system's checker with `.spellcheck(true)`.

use rune::{Recorder, RecorderConfig, RecorderError, RecorderState, Waker};

use crate::Place;

/// The server resamples to this before it transcribes; five minutes then stay well under what it takes.
const SAMPLE_RATE: u32 = 16_000;

#[derive(Default)]
pub struct Input;

impl Place for Input {}

/// Where a recording is.
#[derive(Debug, PartialEq, Eq)]
pub enum Phase {
    /// The system is asking the user for the microphone.
    Asking,
    Recording,
    /// The microphone went away: `stop` gives what was heard until then.
    Over,
    Refused,
    Failed(String),
}

/// A recording in progress: the microphone is closed when it is stopped or dropped.
pub struct Recording(Recorder);

impl Recording {
    /// Opens the microphone. The first time, the system asks for it: `waker` is called at the answer, and at whatever
    /// happens to the device afterwards.
    pub fn start(waker: Option<Waker>) -> Self {
        let config = RecorderConfig { sample_rate: SAMPLE_RATE, channels: 1, ..RecorderConfig::default() };
        let recorder = Recorder::to_memory_with_config(config).expect("a rate and a channel every recorder takes");
        if let Some(waker) = waker {
            recorder.set_waker(waker);
        }
        recorder.start();
        Self(recorder)
    }

    pub fn phase(&self) -> Phase {
        match self.0.state() {
            RecorderState::Recording | RecorderState::Paused => Phase::Recording,
            RecorderState::Interrupted(_) | RecorderState::Stopped => Phase::Over,
            RecorderState::Failed(why) => match self.0.error() {
                Some(RecorderError::PermissionDenied(_)) => Phase::Refused,
                _ => Phase::Failed(why),
            },
            _ => Phase::Asking,
        }
    }

    /// How loud it is now, from 0 to 1, for the wave.
    pub fn level(&self) -> f32 {
        self.0.level().meter()
    }

    /// The sound as a WAV file, which the server's transcription takes.
    pub fn stop(self) -> Result<Vec<u8>, String> {
        self.0.stop()?.bytes.ok_or_else(|| "the recording is empty".to_owned())
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // after `stop` there is nothing left to cancel
        self.0.cancel();
    }
}

#[cfg(test)]
mod tests {
    use rune::{FakeMicrophone, MicPermission};

    use super::{Phase, Recording};
    use crate::testing::{Window, nowhere};

    /// A window on a made-up microphone: a test never opens the real one.
    fn window(microphone: FakeMicrophone) -> Window {
        microphone.install();
        let (outbox, _news) = nowhere();
        Window::new(outbox)
    }

    fn pass(window: &mut Window, seconds: f64) {
        window.rt.frame(seconds);
    }

    /// Seconds of sound in a mono WAV of 16 bits (the made-up microphone keeps its own rate).
    fn seconds(wav: &[u8]) -> f64 {
        assert_eq!((&wav[..4], &wav[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
        assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1, "mono");
        let rate = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
        (wav.len() - 44) as f64 / f64::from(2 * rate)
    }

    #[test]
    fn what_is_heard_comes_back_as_a_wav_and_the_microphone_is_closed() {
        let mut window = window(FakeMicrophone::sine(440.0, 0.5));
        let recording = Recording::start(None);
        assert_eq!(recording.phase(), Phase::Recording);
        // small enough for the server after five minutes
        assert_eq!((recording.0.config().sample_rate, recording.0.config().channels), (16_000, 1));
        pass(&mut window, 1.0);
        assert!(recording.level() > 0.0);
        let device = recording.0.clone();
        let heard = recording.stop().expect("a sound");
        assert!((seconds(&heard) - 1.0).abs() < 0.1, "{}", seconds(&heard));
        assert!(!device.is_recording());
    }

    #[test]
    fn a_recording_given_up_closes_the_microphone() {
        let _window = window(FakeMicrophone::default());
        let recording = Recording::start(None);
        let device = recording.0.clone();
        drop(recording);
        assert!(!device.is_recording());
    }

    #[test]
    fn the_microphone_is_asked_for_at_the_first_recording() {
        let _window = window(FakeMicrophone::default().permission(MicPermission::Undetermined).answers(MicPermission::Granted));
        assert_eq!(rune::Recorder::permission(), MicPermission::Undetermined);
        assert_eq!(Recording::start(None).phase(), Phase::Recording);
        assert_eq!(rune::Recorder::permission(), MicPermission::Granted);
    }

    #[test]
    fn a_refused_microphone_is_said_and_records_nothing() {
        let undetermined = FakeMicrophone::default().permission(MicPermission::Undetermined).answers(MicPermission::Denied);
        for microphone in [FakeMicrophone::default().permission(MicPermission::Denied), undetermined] {
            let _window = window(microphone);
            let recording = Recording::start(None);
            assert_eq!(recording.phase(), Phase::Refused);
            assert!(recording.stop().is_err());
        }
    }

    #[test]
    fn a_microphone_unplugged_in_the_middle_keeps_what_was_heard() {
        let mut window = window(FakeMicrophone::default().unplug_after(0.5));
        let recording = Recording::start(None);
        pass(&mut window, 1.0);
        assert_eq!(recording.phase(), Phase::Over);
        let heard = recording.stop().expect("what was heard");
        assert!((seconds(&heard) - 0.5).abs() < 0.1, "{}", seconds(&heard));
    }
}
