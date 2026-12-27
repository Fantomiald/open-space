//! The microphone, as its samples come. Spelling needs nothing here: a text field asks the system's checker with
//! `.spellcheck(true)`.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use rune::{AudioInputStream, Waker};

use crate::Place;

/// What the speech model hears (SPEECH_RATE, src/lib/microphone.ts).
const SPEECH_RATE: u32 = 16_000;
/// How long the samples wait to be read: a window out of sight draws late.
const KEPT: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Input;

impl Place for Input {}

/// Why there is no microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    Refused,
    Absent,
    Failed,
}

/// An open microphone: it is closed once dropped.
pub struct Microphone(AudioInputStream);

impl Drop for Microphone {
    fn drop(&mut self) {
        self.0.stop();
    }
}

impl Microphone {
    /// Opens the microphone. The first time, the system asks the user for it. `waker` is called at the
    /// answer. Nobody waiting for it any more, the microphone is closed at once.
    pub fn open(waker: Option<Waker>) -> Receiver<Result<Self, Trouble>> {
        device::open(waker)
    }

    /// Samples a second.
    pub fn rate(&self) -> u32 {
        self.0.sample_rate()
    }

    /// What was heard since the last time, also once it is unplugged.
    pub fn read(&self) -> Vec<f32> {
        let mut heard = vec![0.0; self.0.available_samples()];
        let read = self.0.try_read_samples(&mut heard);
        heard.truncate(read);
        heard
    }

    /// It was unplugged, or the system took it back.
    pub fn lost(&self) -> bool {
        !self.0.is_running()
    }
}

#[cfg(not(test))]
mod device {
    use std::sync::mpsc::{Receiver, channel};

    use rune::{AudioInputConfig, AudioInputError, AudioInputStream, MicPermission, Recorder, Waker};

    use super::{KEPT, Microphone, SPEECH_RATE, Trouble};

    pub fn open(waker: Option<Waker>) -> Receiver<Result<Microphone, Trouble>> {
        let (answer, waiting) = channel();
        // the stream does not ask for the microphone: without this, macOS gives a silence
        Recorder::request_permission(move |permission| {
            // a device takes a moment to open: never on the thread that draws
            std::thread::spawn(move || {
                let opened = if matches!(permission, MicPermission::Denied | MicPermission::Restricted) { Err(Trouble::Refused) } else { stream() };
                if answer.send(opened).is_ok()
                    && let Some(wake) = waker
                {
                    wake();
                }
            });
        });
        waiting
    }

    fn stream() -> Result<Microphone, Trouble> {
        let config = AudioInputConfig::new(SPEECH_RATE, 1).buffer_duration(KEPT);
        // drawn without a window, for a picture: no device is opened
        let opened = if rune::media::video::playback_enabled() { AudioInputStream::open(config) } else { AudioInputStream::open_silent(config) };
        opened.map(Microphone).map_err(|error| match error {
            AudioInputError::PermissionDenied(_) => Trouble::Refused,
            AudioInputError::DeviceNotFound(_) => Trouble::Absent,
            _ => Trouble::Failed,
        })
    }
}

/// A made-up microphone: a test never opens the real one.
#[cfg(test)]
pub mod device {
    use std::cell::RefCell;
    use std::sync::mpsc::{Receiver, Sender, channel};

    use rune::{AudioInputConfig, AudioInputFeeder, AudioInputStream, Waker};

    use super::{KEPT, Microphone, SPEECH_RATE, Trouble};

    #[derive(Default)]
    struct MadeUp {
        trouble: Option<Trouble>,
        rate: Option<u32>,
        /// the system is still asking the user
        asking: bool,
        asked: Vec<Sender<Result<Microphone, Trouble>>>,
        opened: Vec<AudioInputFeeder>,
    }

    thread_local! {
        static MADE_UP: RefCell<MadeUp> = RefCell::default();
    }

    /// The next ones do not open.
    pub fn fails(trouble: Option<Trouble>) {
        MADE_UP.with_borrow_mut(|made_up| made_up.trouble = trouble);
    }

    pub fn has_rate(rate: u32) {
        MADE_UP.with_borrow_mut(|made_up| made_up.rate = Some(rate));
    }

    /// The system asks the user, until `answer`.
    pub fn asks() {
        MADE_UP.with_borrow_mut(|made_up| made_up.asking = true);
    }

    pub fn answer() {
        MADE_UP.with_borrow_mut(|made_up| {
            made_up.asking = false;
            for asked in std::mem::take(&mut made_up.asked) {
                let opened = made_up.stream();
                let _ = asked.send(opened);
            }
        });
    }

    /// What speaks in each microphone opened since the start of the test, open or not.
    pub fn opened() -> Vec<AudioInputFeeder> {
        MADE_UP.with_borrow(|made_up| made_up.opened.clone())
    }

    pub fn any_open() -> bool {
        opened().iter().any(AudioInputFeeder::is_active)
    }

    impl MadeUp {
        fn stream(&mut self) -> Result<Microphone, Trouble> {
            if let Some(trouble) = self.trouble {
                return Err(trouble);
            }
            let config = AudioInputConfig::new(self.rate.unwrap_or(SPEECH_RATE), 1).buffer_duration(KEPT);
            let (stream, feeder) = AudioInputStream::open_synthetic(config).expect("a rate every stream takes");
            self.opened.push(feeder);
            Ok(Microphone(stream))
        }
    }

    pub fn open(_: Option<Waker>) -> Receiver<Result<Microphone, Trouble>> {
        let (answer, waiting) = channel();
        MADE_UP.with_borrow_mut(|made_up| {
            if made_up.asking {
                made_up.asked.push(answer);
            } else {
                let opened = made_up.stream();
                let _ = answer.send(opened);
            }
        });
        waiting
    }
}

#[cfg(test)]
mod tests {
    use super::{Microphone, Trouble, device};

    fn open() -> Result<Microphone, Trouble> {
        Microphone::open(None).recv().expect("an answer")
    }

    #[test]
    fn samples_are_read_as_they_come_at_the_rate_of_the_microphone() {
        device::has_rate(48_000);
        let microphone = open().expect("a microphone");
        assert_eq!((microphone.rate(), microphone.read()), (48_000, vec![]));
        let speaks = device::opened().pop().expect("opened");
        speaks.push_samples(&[0.1, 0.2]);
        speaks.push_samples(&[0.3]);
        assert_eq!(microphone.read(), [0.1, 0.2, 0.3]);
        assert_eq!(microphone.read(), [0.0; 0]);
    }

    #[test]
    fn a_minute_waits_to_be_read() {
        let microphone = open().expect("a microphone");
        let speaks = device::opened().pop().expect("opened");
        for _ in 0..60 {
            speaks.push_samples(&[0.1; 16_000]);
        }
        assert_eq!(microphone.read().len(), 60 * 16_000);
    }

    #[test]
    fn dropped_it_is_closed() {
        let microphone = open().expect("a microphone");
        assert!(device::any_open());
        drop(microphone);
        assert!(!device::any_open());
    }

    #[test]
    fn nobody_waiting_for_it_any_more_it_is_not_left_open() {
        device::asks();
        drop(Microphone::open(None));
        device::answer();
        assert!(!device::any_open());
    }

    #[test]
    fn unplugged_it_still_gives_what_it_heard() {
        let microphone = open().expect("a microphone");
        let speaks = device::opened().pop().expect("opened");
        speaks.push_samples(&[0.1]);
        assert!(!microphone.lost());
        speaks.disconnect("unplugged");
        assert!(microphone.lost());
        assert_eq!(microphone.read(), [0.1]);
    }
}
