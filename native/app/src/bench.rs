//! `--bench`: the window driven by bench/native.ts of prototype/gpui, one JSON per line each way, the same commands as
//! the GPUI window.
//!
//! Rune gives no drawable to a window that is not on screen, and has no call to draw one by hand. So there is no window:
//! the app runs on Rune's headless runtime, on a GPU device as a window would have, and is stepped 60 times a second. A
//! step counts as a draw when the primitives it built differ from those of the draw before. A key is timed from the
//! moment its line arrives to the end of the draw that holds it. Only the draws of the start are rendered on the GPU,
//! unless ATRIUM_BENCH_PICTURE asks for each to be rendered and read back.

use std::io::BufRead;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use rune::{App, Key, KeyEvent, Mods, Runtime, Tx};
use serde_json::{Value, json};

use crate::Atrium;

/// A frame at 60 Hz.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// How often the main thread is asked to answer.
const BEAT: Duration = Duration::from_millis(5);
/// The conversation is drawn once nothing changed in the window for this long.
const STILL: Duration = Duration::from_millis(300);
/// The content of the headless Chrome page of the React bench, unless ATRIUM_BENCH_SIZE says another, and its pixels
/// per point.
const SIZE: (f32, f32) = (1728., 1030.);
const SCALE: f32 = 2.;
/// The key of the message box (composer.rs).
const BOX: &str = "message";

#[derive(Default)]
pub struct Bench;

/// Once a frame: nothing, the commands are taken between frames.
pub fn poll(_: &mut Atrium, _: f64, _: &mut Tx) -> bool {
    false
}

#[derive(Debug, PartialEq)]
enum Command {
    /// one key typed in the message box, answered once it is drawn
    Key { key: String },
    /// what the beats and the draws were since the last time
    Pauses,
}

fn parse(line: &str) -> Result<Command, String> {
    let refused = || format!("not a command: {line:?}");
    let said: Value = serde_json::from_str(line).map_err(|_| refused())?;
    match (said["cmd"].as_str(), said["key"].as_str()) {
        (Some("key"), Some(key)) if !key.is_empty() => Ok(Command::Key { key: key.to_owned() }),
        (Some("pauses"), _) => Ok(Command::Pauses),
        _ => Err(refused()),
    }
}

/// A size written "1728x1030".
fn size_of(given: Option<String>) -> Result<(f32, f32), String> {
    let Some(given) = given else { return Ok(SIZE) };
    given
        .split_once('x')
        .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)))
        .filter(|&(width, height): &(f32, f32)| width > 0. && height > 0.)
        .ok_or_else(|| format!("not a size: {given:?}"))
}

fn millis(time: Duration) -> f64 {
    (time.as_secs_f64() * 10_000.).round() / 10.
}

/// The time between the answers of the main thread.
#[derive(Default)]
struct Beats(Vec<Duration>);

impl Beats {
    fn heard(&mut self, gap: Duration) {
        self.0.push(gap);
    }

    /// Since the last report: the longest time without an answer, and how often it was long, as Chrome counts its long
    /// tasks. The median says whether the beat itself was slowed.
    fn report(&mut self) -> Value {
        let mut gaps = std::mem::take(&mut self.0);
        gaps.sort_unstable();
        let over = |ms| gaps.iter().filter(|gap| **gap > Duration::from_millis(ms)).count();
        let p50 = gaps.get(gaps.len() / 2).copied().map(millis);
        json!({ "beats": gaps.len(), "p50Ms": p50, "longestMs": gaps.last().copied().map(millis), "over50": over(50), "over200": over(200) })
    }
}

/// Answers for the keys a frame holds, those the window took before it began to draw it: the time from each arrival to
/// `shown`.
fn answers(keys: &mut Vec<(Instant, Instant)>, drawn_from: Instant, shown: Instant) -> Vec<Value> {
    let held = keys.iter().take_while(|(_, taken)| *taken <= drawn_from).count();
    keys.drain(..held).map(|(arrived, taken)| json!({ "key": millis(shown - arrived), "queuedMs": millis(taken - arrived) })).collect()
}

fn error(why: impl Into<String>) -> Value {
    json!({ "error": why.into() })
}

/// What shows the app: a runtime, and what is done with each draw.
trait Shown {
    fn runtime(&mut self) -> &mut Runtime<Atrium>;

    /// The window drew. `starting`: the conversation is not said drawn yet.
    fn render(&mut self, starting: bool) -> Result<(), String>;
}

/// The app on a GPU device, as under a window. The draws of the start are rendered there, so that the glyphs and the
/// frame are in its memory; after that nothing is sent to it, unless each draw is to be rendered and read back.
struct OnGpu {
    stepper: HeadlessStepper<Atrium>,
    picture: bool,
}

impl Shown for OnGpu {
    fn runtime(&mut self) -> &mut Runtime<Atrium> {
        self.stepper.runtime_mut()
    }

    fn render(&mut self, starting: bool) -> Result<(), String> {
        if starting || self.picture {
            // no time passes: what was just built is rendered
            self.stepper.step_by(0.0)?;
        }
        if self.picture {
            self.stepper.read_rgba_buffer()?;
        }
        Ok(())
    }
}

struct Driver<W> {
    window: W,
    size: (f32, f32),
    scale: f32,
    /// the keys not shown yet: when each arrived and when the window took it
    keys: Vec<(Instant, Instant)>,
    /// what the message box holds once the window has taken them
    typed: String,
    beats: Beats,
    /// the primitives of the last draw, as bytes
    primitives: Vec<u8>,
    /// when the window was last stepped
    stepped: Instant,
    /// the end of the last draw, for this process and on the clock
    last: Option<(Instant, SystemTime)>,
    /// draws since the last report
    drawn: u64,
    ready: bool,
}

impl<W: Shown> Driver<W> {
    fn new(window: W, size: (f32, f32), scale: f32) -> Self {
        Self { window, size, scale, keys: vec![], typed: String::new(), beats: Beats::default(), primitives: vec![], stepped: Instant::now(), last: None, drawn: 0, ready: false }
    }

    /// Steps the app by the time that passed: true when it drew something else than before.
    fn step(&mut self) -> bool {
        let now = Instant::now();
        let runtime = self.window.runtime();
        runtime.frame((now - self.stepped).as_secs_f64());
        self.stepped = now;
        let primitives = runtime.instances();
        // SAFETY: plain numbers laid out for the GPU, without padding, read as long as the slice borrows them
        let bytes = unsafe { std::slice::from_raw_parts(primitives.as_ptr().cast::<u8>(), size_of_val(primitives)) };
        if bytes == self.primitives.as_slice() {
            return false;
        }
        bytes.clone_into(&mut self.primitives);
        true
    }

    /// A step, what it drew, and the answers for the keys that shows.
    fn frame(&mut self) -> Vec<Value> {
        let from = Instant::now();
        if !self.step() {
            return vec![];
        }
        if let Err(why) = self.window.render(!self.ready) {
            return vec![error(format!("no picture of the window: {why}"))];
        }
        let shown = Instant::now();
        self.drawn += 1;
        self.last = Some((shown, SystemTime::now()));
        answers(&mut self.keys, from, shown)
    }

    fn tick(&mut self) -> Vec<Value> {
        let mut said = self.frame();
        if !self.keys.is_empty() {
            self.keys.clear();
            said.push(error("a key changed nothing that is drawn"));
        }
        let typed = std::mem::take(&mut self.typed);
        let runtime = self.window.runtime();
        if !typed.is_empty() && runtime.state.composer.text() != typed {
            said.push(error(format!("the keys are not in the message box: {typed:?} was typed")));
        }
        let rows = runtime.state.state.rows().len();
        let opened = runtime.state.state.opened().map(str::to_owned);
        let Some((at, clock)) = self.last else { return said };
        if !self.ready && rows > 0 && at.elapsed() >= STILL {
            self.ready = true;
            said.push(json!({
                "event": "ready",
                "drawnAt": clock.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.,
                "opened": opened,
                "rows": rows,
                "width": self.size.0,
                "height": self.size.1,
                "scale": self.scale,
                "drawnBy": "headless runtime",
            }));
        }
        said
    }

    /// Types a key in the message box: it is taken by the next step, as the window takes an event.
    fn press(&mut self, key: &str) -> Result<(), String> {
        let runtime = self.window.runtime();
        if runtime.find(BOX).is_none() {
            return Err("there is no message box to type in".into());
        }
        if runtime.core().focused_key().as_deref() != Some(BOX) {
            runtime.click(BOX);
        }
        if self.typed.is_empty() {
            self.typed = runtime.state.composer.text().to_owned();
        }
        self.typed.push_str(key);
        runtime.key(KeyEvent { key: Key::Text(key.into()), mods: Mods::default() });
        Ok(())
    }

    fn command(&mut self, arrived: Instant, line: &str) -> Vec<Value> {
        match parse(line) {
            Ok(Command::Key { key }) => {
                // what already waits for a frame is drawn before the key
                let mut said = self.frame();
                let taken = Instant::now();
                match self.press(&key) {
                    Ok(()) => self.keys.push((arrived, taken)),
                    Err(why) => said.push(error(why)),
                }
                said
            }
            Ok(Command::Pauses) => {
                let mut report = self.beats.report();
                report["draws"] = std::mem::take(&mut self.drawn).into();
                report["rows"] = self.window.runtime().state.state.rows().len().into();
                vec![json!({ "pauses": report })]
            }
            Err(why) => vec![error(why)],
        }
    }

    /// Takes the commands and draws until the script closes its end.
    fn run(mut self, lines: &Receiver<(Instant, String)>) {
        let mut next = Instant::now();
        let mut beat = Instant::now();
        loop {
            let wait = next.min(beat + BEAT).saturating_duration_since(Instant::now());
            let said = match lines.recv_timeout(wait) {
                Ok((arrived, line)) => self.command(arrived, &line),
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => vec![],
            };
            said.iter().for_each(say);
            if beat.elapsed() >= BEAT {
                self.beats.heard(beat.elapsed());
                beat = Instant::now();
            }
            if Instant::now() >= next {
                // the ticks keep their phase, as a screen's do
                while next <= Instant::now() {
                    next += FRAME;
                }
                self.tick().iter().for_each(say);
            }
        }
    }
}

fn say(message: &Value) {
    println!("{message}");
}

/// macOS slows the timers of an application nobody sees (App Nap).
#[cfg(target_os = "macos")]
fn stay_awake() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    /// NSActivityUserInitiatedAllowingIdleSystemSleep and NSActivityLatencyCritical
    const OPTIONS: u64 = 0x00EF_FFFF | 0xFF_0000_0000;
    // SAFETY: messages of Foundation with the types it declares; the activity is never ended, so it is kept for good
    unsafe {
        let why = objc2_foundation::NSString::from_str("measured by the bench");
        let process: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        let activity: *mut AnyObject = msg_send![process, beginActivityWithOptions: OPTIONS, reason: &*why];
        let _: *mut AnyObject = msg_send![activity, retain];
    }
}

#[cfg(not(target_os = "macos"))]
fn stay_awake() {}

fn start(app: App<Atrium>) -> Result<(), String> {
    let size = size_of(std::env::var("ATRIUM_BENCH_SIZE").ok())?;
    stay_awake();
    let config = HeadlessStepperConfig { size: Some(size), scale: SCALE, ..HeadlessStepperConfig::default() };
    let window = OnGpu { stepper: app.headless_stepper(config)?, picture: std::env::var_os("ATRIUM_BENCH_PICTURE").is_some() };
    let (send, lines) = channel();
    // the arrival is stamped off the main thread, so that what a key waits for a busy window counts
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if send.send((Instant::now(), line)).is_err() {
                break;
            }
        }
    });
    Driver::new(window, size, SCALE).run(&lines);
    Ok(())
}

/// Drives the app as the bench asks, instead of opening it.
pub fn run(app: App<Atrium>) -> ExitCode {
    match start(app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            say(&error(why));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Beats, Command, Driver, Shown, answers, parse, size_of};
    use crate::{Atrium, app};
    use atrium_core::Part;
    use atrium_core::link::{self, Link, News};
    use atrium_core::state;
    use futures::channel::mpsc::{UnboundedSender, unbounded};
    use rune::{Env, Runtime};
    use serde_json::{Value, json};
    use std::time::{Duration, Instant};

    /// A window that only counts the draws it was given, those of the start apart.
    struct Counted {
        rt: Runtime<Atrium>,
        rendered: u64,
        starting: u64,
    }

    impl Shown for Counted {
        fn runtime(&mut self) -> &mut Runtime<Atrium> {
            &mut self.rt
        }

        fn render(&mut self, starting: bool) -> Result<(), String> {
            self.rendered += 1;
            self.starting += u64::from(starting);
            Ok(())
        }
    }

    fn driver(part: Option<Part>) -> (Driver<Counted>, UnboundedSender<News>) {
        let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (send, news) = unbounded();
        let rt = app(Atrium::new(outbox, news, None, part)).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        (Driver::new(Counted { rt, rendered: 0, starting: 0 }, (1200., 800.), 1.0), send)
    }

    fn hear(send: &UnboundedSender<News>, message: Value) {
        send.unbounded_send(News::Message(Box::new(state::parse(&message.to_string()).expect("a message")))).unwrap();
    }

    /// Session "a" with a few messages.
    fn conversation(send: &UnboundedSender<News>) {
        hear(send, json!({ "t": "hello", "sessions": [{ "id": "a", "name": "A", "title": "Work", "state": "wait" }] }));
        let events: Vec<Value> = (0..3).map(|i| json!({ "seq": i + 1, "ev": { "k": "say", "who": "chef", "text": format!("Message {i}") } })).collect();
        hear(send, json!({ "t": "log", "sessionId": "a", "events": events }));
    }

    /// Ticks at the screen's pace until `found` says something of what was answered.
    fn until<T>(driver: &mut Driver<Counted>, what: &str, found: impl Fn(&Value) -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            for said in driver.tick() {
                if let Some(found) = found(&said) {
                    return found;
                }
            }
            assert!(Instant::now() < end, "{what} never came");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn ready(driver: &mut Driver<Counted>) -> Value {
        until(driver, "ready", |said| (said["event"] == "ready").then(|| said.clone()))
    }

    fn key(driver: &mut Driver<Counted>, key: &str) -> Vec<Value> {
        driver.command(Instant::now(), &json!({ "cmd": "key", "key": key }).to_string())
    }

    fn pauses(driver: &mut Driver<Counted>) -> Value {
        driver.command(Instant::now(), r#"{"cmd":"pauses"}"#)[0]["pauses"].clone()
    }

    #[test]
    fn a_line_is_a_command() {
        assert_eq!(parse(r#"{"cmd":"key","key":"a"}"#), Ok(Command::Key { key: "a".into() }));
        assert_eq!(parse(r#"{"cmd":"pauses"}"#), Ok(Command::Pauses));
        for wrong in ["", "pauses", r#"{"cmd":"rm"}"#, r#"{"cmd":"key"}"#, r#"{"cmd":"key","key":""}"#] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn the_size_is_that_of_the_browser_page_unless_said() {
        assert_eq!(size_of(None), Ok((1728., 1030.)));
        assert_eq!(size_of(Some("800x600".into())), Ok((800., 600.)));
        for wrong in ["800", "0x600", "ax600", "800x600x2"] {
            assert!(size_of(Some(wrong.into())).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_beats_say_the_longest_pause_and_how_many_were_long() {
        let mut beats = Beats::default();
        for ms in [6, 6, 6, 51, 250, 49] {
            beats.heard(Duration::from_millis(ms));
        }
        assert_eq!(beats.report(), json!({ "beats": 6, "p50Ms": 49.0, "longestMs": 250.0, "over50": 2, "over200": 1 }));
        // counted again from here
        assert_eq!(beats.report(), json!({ "beats": 0, "p50Ms": null, "longestMs": null, "over50": 0, "over200": 0 }));
    }

    #[test]
    fn a_frame_answers_for_the_keys_taken_before_it_was_drawn() {
        let at = Instant::now();
        let after = |ms| at + Duration::from_millis(ms);
        // when each arrived and when the window took it
        let mut keys = vec![(at, after(1)), (after(90), after(95))];
        assert_eq!(answers(&mut keys, after(10), after(14)), [json!({ "key": 14.0, "queuedMs": 1.0 })]);
        assert_eq!(keys.len(), 1);
        assert_eq!(answers(&mut keys, after(100), after(101)), [json!({ "key": 11.0, "queuedMs": 5.0 })]);
        assert!(keys.is_empty());
    }

    #[test]
    fn the_conversation_is_said_drawn_once_it_stayed_still() {
        let (mut driver, send) = driver(None);
        let from = Instant::now();
        conversation(&send);
        let said = ready(&mut driver);
        assert!(from.elapsed() >= Duration::from_millis(300), "{:?}", from.elapsed());
        assert_eq!((said["opened"].as_str(), said["rows"].as_u64()), (Some("a"), Some(3)));
        assert_eq!((said["width"].as_f64(), said["height"].as_f64(), said["scale"].as_f64()), (Some(1200.), Some(800.), Some(1.)));
        assert_eq!(said["drawnBy"], "headless runtime");
        assert!(said["drawnAt"].as_f64().expect("a time") > 0.);
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(16));
            assert_eq!(driver.tick(), Vec::<Value>::new(), "said once");
        }
    }

    #[test]
    fn a_window_is_drawn_and_rendered_only_when_it_changed() {
        let (mut driver, send) = driver(None);
        conversation(&send);
        ready(&mut driver);
        pauses(&mut driver);
        let rendered = driver.window.rendered;
        assert_eq!(driver.window.starting, rendered, "every draw so far was of the start");
        assert!(rendered > 0);
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(16));
            driver.tick();
        }
        assert_eq!(pauses(&mut driver)["draws"], 0);
        assert_eq!(driver.window.rendered, rendered);
        hear(&send, json!({ "t": "partial", "sessionId": "a", "who": "chef", "text": "Being written" }));
        let report = until_drawn(&mut driver);
        assert!(report["draws"].as_u64() >= Some(1), "{report}");
        assert_eq!(report["rows"], 3);
        assert!(driver.window.rendered > rendered);
        assert_eq!(driver.window.starting, rendered, "the start is over");
    }

    /// Ticks until a report counts a draw.
    fn until_drawn(driver: &mut Driver<Counted>) -> Value {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            std::thread::sleep(Duration::from_millis(5));
            driver.tick();
            let report = pauses(driver);
            if report["draws"] != 0 {
                return report;
            }
            assert!(Instant::now() < end, "nothing was drawn");
        }
    }

    #[test]
    fn every_key_goes_into_the_message_box_and_is_answered_once_drawn() {
        let (mut driver, send) = driver(None);
        conversation(&send);
        ready(&mut driver);
        for letter in ["a", " ", "é"] {
            assert_eq!(key(&mut driver, letter), Vec::<Value>::new(), "not answered before it is drawn");
            let said = driver.tick();
            let [answer] = said.as_slice() else { panic!("{letter:?}: {said:?}") };
            assert!(answer["key"].as_f64() >= answer["queuedMs"].as_f64(), "{answer}");
        }
        assert_eq!(driver.window.rt.state.composer.text(), "a é");
    }

    #[test]
    fn two_keys_before_a_frame_are_both_answered() {
        let (mut driver, send) = driver(None);
        conversation(&send);
        ready(&mut driver);
        let mut said = key(&mut driver, "a");
        // the second one draws what waits first, as the window would
        said.extend(key(&mut driver, "b"));
        said.extend(driver.tick());
        assert_eq!(said.iter().filter(|answer| answer["key"].is_number()).count(), 2, "{said:?}");
        assert_eq!(driver.window.rt.state.composer.text(), "ab");
    }

    #[test]
    fn a_window_with_no_message_box_says_so() {
        let (mut driver, _send) = driver(Some(Part::Graph));
        driver.tick();
        assert_eq!(key(&mut driver, "a"), [json!({ "error": "there is no message box to type in" })]);
    }

    #[test]
    fn what_is_not_a_command_is_an_error() {
        let (mut driver, _send) = driver(None);
        let said = driver.command(Instant::now(), "rm");
        assert!(said[0]["error"].as_str().is_some_and(|why| why.starts_with("not a command")), "{said:?}");
    }
}
