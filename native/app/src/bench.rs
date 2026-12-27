//! `--bench`: the window measured by `npm run speed -- --native` (scripts/bench/speed/native.ts), one JSON per line
//! each way.
//!
//! Rune gives no drawable to a window that is not on screen, so there is no window: the app runs on Rune's headless
//! runtime, on a GPU device as a window would have, and is stepped 60 times a second. A step draws when the primitives
//! it built differ from those of the draw before, and what is drawn is rendered on the GPU. A key is timed from the moment
//! its line arrives to the end of the draw that holds it, before the GPU takes it: the page's clock stops there too.
//!
//! Each gap between two beats longer than [`LONG`] is also said with where its time went.
//!
//! The headless runtime waits for the GPU to finish each draw, to time it. A window on screen does not: it presents and
//! goes on. So every gap is also given without that wait, and `SNOWKITE_BENCH_GPU_WAIT=no` measures with no wait at all.
//!
//! It needs a build with `--features tooling`.

use std::cell::Cell;
use std::io::BufRead;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use rune::{App, Key, KeyEvent, Mods, Runtime, Tx};
use serde_json::{Value, json};

use crate::{Snowkite, app};
use snowkite_core::net::link::{self, Link};

/// A frame at 60 Hz.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// How often the main thread is asked to answer.
const BEAT: Duration = Duration::from_millis(5);
/// The conversation is drawn once nothing changed in the window for this long.
const STILL: Duration = Duration::from_millis(300);
/// The content of the headless Chrome page of the React bench, unless SNOWKITE_BENCH_SIZE says another, and its pixels
/// per point.
const SIZE: (f32, f32) = (1728., 1030.);
const SCALE: f32 = 2.;
/// The key of the message box (composer.rs).
const BOX: &str = "message";
/// A gap longer than this, in milliseconds, is said with where its time went.
const LONG: f64 = 50.;

thread_local! {
    /// What `poll` took since the last beat, in milliseconds: the news of the server and each place's turn.
    static NEWS: Cell<f64> = const { Cell::new(0.) };
}

fn timed_poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
    let from = Instant::now();
    let changed = crate::poll(app, now, tx);
    NEWS.set(NEWS.get() + since(from));
    changed
}

/// Where the main thread's time went since the last beat, in milliseconds; `news` is in none of the others.
#[derive(Default)]
struct Spent {
    /// the bench's own build of the frame
    build: f64,
    /// the build the headless runtime does again before it draws
    again: f64,
    /// the upload, encoding and submission of the draw
    encode: f64,
    /// what the draw took besides: the headless runtime waits for the GPU to finish
    wait: f64,
    /// keys, reports and what is written back
    commands: f64,
}

impl Spent {
    fn all(&self) -> f64 {
        self.build + self.again + self.encode + self.wait + self.commands
    }
}

/// What a draw says of itself, in milliseconds.
#[derive(Default)]
struct Rendered {
    again: f64,
    encode: f64,
    /// what the GPU worked on it, when it says
    gpu: f64,
}

fn since(from: Instant) -> f64 {
    from.elapsed().as_secs_f64() * 1000.
}

/// Runs `work` and gives what it took, the news apart.
fn timed<T>(work: impl FnOnce() -> T) -> (T, f64) {
    let (from, news) = (Instant::now(), NEWS.get());
    let done = work();
    (done, since(from) - (NEWS.get() - news))
}

/// The load of the computer over the last minute.
fn load() -> f64 {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn getloadavg(into: *mut f64, count: i32) -> i32;
        }
        let mut one = 0.;
        // SAFETY: room for the one number asked for
        if unsafe { getloadavg(&mut one, 1) } == 1 {
            return one;
        }
    }
    0.
}

fn rounded(millis: f64) -> f64 {
    (millis * 10.).round() / 10.
}

#[derive(Debug, PartialEq)]
enum Command {
    /// one key typed in the message box, answered once it is drawn
    Key { key: String },
    /// the gaps between two beats and the draws since the last time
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
    rounded(time.as_secs_f64() * 1000.)
}

/// Answers for the keys a frame holds, those the window took before it began to draw it: the time from each arrival to
/// `shown`.
fn answers(keys: &mut Vec<(Instant, Instant)>, drawn_from: Instant, shown: Instant) -> Vec<Value> {
    let held = keys.iter().take_while(|(_, taken)| *taken <= drawn_from).count();
    keys.drain(..held).map(|(arrived, _)| json!({ "key": millis(shown - arrived) })).collect()
}

fn error(why: impl Into<String>) -> Value {
    json!({ "error": why.into() })
}

/// What shows the app: a runtime, and what is done with each draw.
trait Shown {
    fn runtime(&mut self) -> &mut Runtime<Snowkite>;

    /// The window drew.
    fn render(&mut self) -> Result<Rendered, String>;
}

struct OnGpu(HeadlessStepper<Snowkite>);

impl Shown for OnGpu {
    fn runtime(&mut self) -> &mut Runtime<Snowkite> {
        self.0.runtime_mut()
    }

    fn render(&mut self) -> Result<Rendered, String> {
        // no time passes: what was just built is rendered
        let took = self.0.step_by(0.0)?;
        Ok(Rendered { again: took.update_ms, encode: took.encode_ms, gpu: took.gpu_ms.unwrap_or_default() })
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
    /// the time between two answers of the main thread, in milliseconds
    beats: Vec<f64>,
    /// the primitives of the last draw, as bytes
    primitives: Vec<u8>,
    /// when the window was last stepped
    stepped: Instant,
    /// the end of the last draw, for this process and on the clock
    last: Option<(Instant, SystemTime)>,
    /// draws since the last report
    drawn: u64,
    ready: bool,
    spent: Spent,
    /// what the GPU worked on the draws since the last beat, in milliseconds
    gpu: f64,
    /// the gaps longer than [`LONG`] since the last report
    long: Vec<Value>,
    /// the same gaps as `beats`, without what the draws waited for the GPU
    unwaited: Vec<f64>,
}

impl<W: Shown> Driver<W> {
    fn new(mut window: W, size: (f32, f32), scale: f32) -> Self {
        window.runtime().poll = Some(timed_poll);
        let (keys, typed, beats, primitives) = (vec![], String::new(), vec![], vec![]);
        Self {
            window,
            size,
            scale,
            keys,
            typed,
            beats,
            primitives,
            stepped: Instant::now(),
            last: None,
            drawn: 0,
            ready: false,
            spent: Spent::default(),
            gpu: 0.,
            long: vec![],
            unwaited: vec![],
        }
    }

    /// A beat: the main thread answers, `gap` after the one before.
    fn beat(&mut self, gap: Duration) {
        let gap = millis(gap);
        self.beats.push(gap);
        let (spent, news, gpu) = (std::mem::take(&mut self.spent), NEWS.replace(0.), std::mem::take(&mut self.gpu));
        self.unwaited.push(rounded((gap - spent.wait).max(0.)));
        if gap <= LONG {
            return;
        }
        self.long.push(json!({
            "at": SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
            "gap": gap,
            "load": rounded(load()),
            "build": rounded(spent.build),
            "again": rounded(spent.again),
            "encode": rounded(spent.encode),
            "wait": rounded(spent.wait),
            "news": rounded(news),
            "commands": rounded(spent.commands),
            // the thread was not running, or was in none of these
            "rest": rounded(gap - spent.all() - news),
            // the GPU's own time, part of none: it works while the thread waits
            "gpu": rounded(gpu),
        }));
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
        let (changed, build) = timed(|| self.step());
        self.spent.build += build;
        if !changed {
            return vec![];
        }
        // the clock stops here, as the page's does: what the GPU then takes is in the pauses, not in a key
        let shown = Instant::now();
        let (rendered, took) = timed(|| self.window.render());
        let rendered = match rendered {
            Ok(rendered) => rendered,
            Err(why) => return vec![error(format!("no picture of the window: {why}"))],
        };
        // the news it polled again are not in `took`; taken off the rebuild they were part of
        let again = rendered.again.min(took);
        self.spent.again += again;
        self.spent.encode += rendered.encode;
        self.spent.wait += (took - again - rendered.encode).max(0.);
        self.gpu += rendered.gpu;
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
        let opened = runtime.state.state.opened().map(str::to_owned);
        if !typed.is_empty() && opened.as_deref().map(|id| runtime.state.message_box.text(id)) != Some(&typed) {
            said.push(error(format!("the keys are not in the message box: {typed:?} was typed")));
        }
        let rows = opened.as_deref().map_or(0, |id| runtime.state.state.rows(id).len());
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
        if self.typed.is_empty()
            && let Some(id) = runtime.state.state.opened()
        {
            self.typed = runtime.state.message_box.text(id).to_owned();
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
                let (pressed, took) = timed(|| self.press(&key));
                self.spent.commands += took;
                match pressed {
                    Ok(()) => self.keys.push((arrived, taken)),
                    Err(why) => said.push(error(why)),
                }
                said
            }
            Ok(Command::Pauses) => {
                vec![
                    json!({ "pauses": std::mem::take(&mut self.beats), "draws": std::mem::take(&mut self.drawn), "long": std::mem::take(&mut self.long), "unwaited": std::mem::take(&mut self.unwaited) }),
                ]
            }
            Err(why) => vec![error(why)],
        }
    }

    /// Writes what is answered: a script slow to read holds the thread here.
    fn say_all(&mut self, said: &[Value]) {
        let ((), took) = timed(|| said.iter().for_each(say));
        self.spent.commands += took;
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
            self.say_all(&said);
            if beat.elapsed() >= BEAT {
                self.beat(beat.elapsed());
                beat = Instant::now();
            }
            if Instant::now() >= next {
                // the ticks keep their phase, as a screen's do
                while next <= Instant::now() {
                    next += FRAME;
                }
                let said = self.tick();
                self.say_all(&said);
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

/// The window of the page bench, on the server of `pair`: the conversation `open` shown, and no sound.
fn window_of(pair: &str, open: &str) -> Result<App<Snowkite>, String> {
    let link = Link::parse(Some(pair))?;
    let (outbox, news) = link::start(link.clone());
    snowkite_core::words::follow(None);
    let mut snowkite = Snowkite::new(outbox, news, Some(link), None);
    snowkite.state.restore([("layout".to_owned(), json!({ "columns": [[open]], "selectedId": open })), ("sound".to_owned(), false.into())].into_iter().collect());
    Ok(app(snowkite))
}

fn start() -> Result<(), String> {
    let asked = |name: &str| std::env::var(name).map_err(|_| format!("{name} is not set"));
    let app = window_of(&asked("SNOWKITE_PAIR")?, &asked("SNOWKITE_BENCH_OPEN")?)?;
    let size = size_of(std::env::var("SNOWKITE_BENCH_SIZE").ok())?;
    stay_awake();
    // the timestamps are what the runtime waits for
    let gpu_timestamps = std::env::var("SNOWKITE_BENCH_GPU_WAIT").as_deref() != Ok("no");
    let config = HeadlessStepperConfig { size: Some(size), scale: SCALE, gpu_timestamps, ..HeadlessStepperConfig::default() };
    let window = OnGpu(app.headless_stepper(config)?);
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

/// Drives the app as the bench asks, instead of opening it: nothing of this computer's own app is read or started.
pub fn run() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            say(&error(why));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, Driver, Rendered, Shown, answers, parse, size_of};
    use crate::{Snowkite, app};
    use futures::channel::mpsc::{UnboundedSender, unbounded};
    use rune::{Env, Runtime};
    use serde_json::{Value, json};
    use snowkite_core::Part;
    use snowkite_core::net::link::{self, Link, News};
    use snowkite_core::protocol;
    use std::time::{Duration, Instant};

    /// A window that only counts the draws it was given, those of the start apart.
    struct Counted {
        rt: Runtime<Snowkite>,
        rendered: u64,
        /// how long the GPU takes over a draw
        gpu: Duration,
    }

    impl Shown for Counted {
        fn runtime(&mut self) -> &mut Runtime<Snowkite> {
            &mut self.rt
        }

        fn render(&mut self) -> Result<Rendered, String> {
            self.rendered += 1;
            std::thread::sleep(self.gpu);
            Ok(Rendered::default())
        }
    }

    fn driver(part: Option<Part>) -> (Driver<Counted>, UnboundedSender<News>) {
        let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (send, news) = unbounded();
        let mut snowkite = Snowkite::new(outbox, news, None, part);
        snowkite.state.restore([("layout".to_owned(), json!({ "columns": [["a"]], "selectedId": "a" }))].into_iter().collect());
        let rt = app(snowkite).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        (Driver::new(Counted { rt, rendered: 0, gpu: Duration::ZERO }, (1200., 800.), 1.0), send)
    }

    fn hear(send: &UnboundedSender<News>, message: Value) {
        send.unbounded_send(News::Message(Box::new(protocol::parse(&message.to_string()).expect("a message")))).unwrap();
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
        driver.command(Instant::now(), r#"{"cmd":"pauses"}"#)[0].clone()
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
    fn a_frame_answers_for_the_keys_taken_before_it_was_drawn() {
        let at = Instant::now();
        let after = |ms| at + Duration::from_millis(ms);
        // when each arrived and when the window took it
        let mut keys = vec![(at, after(1)), (after(90), after(95))];
        assert_eq!(answers(&mut keys, after(10), after(14)), [json!({ "key": 14.0 })]);
        assert_eq!(keys.len(), 1);
        assert_eq!(answers(&mut keys, after(100), after(101)), [json!({ "key": 11.0 })]);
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
        assert!(driver.window.rendered > rendered);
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
            assert!(answer["key"].as_f64() > Some(0.0), "{answer}");
        }
        assert_eq!(driver.window.rt.state.message_box.text("a"), "a é");
    }

    /// The page's clock stops once its frame is built, before the GPU draws it: this one stops at the same place.
    #[test]
    fn a_key_is_timed_to_the_built_frame_without_what_the_gpu_takes() {
        let (mut driver, send) = driver(None);
        conversation(&send);
        ready(&mut driver);
        driver.window.gpu = Duration::from_millis(500);
        key(&mut driver, "a");
        let said = driver.tick();
        assert!(said[0]["key"].as_f64().is_some_and(|ms| ms < 400.0), "{said:?}");
        assert!(driver.window.rendered > 0);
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
        assert_eq!(driver.window.rt.state.message_box.text("a"), "ab");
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

    #[test]
    fn the_beats_are_given_once_each() {
        let (mut driver, _send) = driver(None);
        driver.beats = vec![5.0, 51.5];
        assert_eq!(pauses(&mut driver)["pauses"], json!([5.0, 51.5]));
        assert_eq!(pauses(&mut driver)["pauses"], json!([]));
    }

    #[test]
    fn a_long_gap_says_where_its_time_went() {
        let (mut driver, send) = driver(None);
        conversation(&send);
        // the draws of the start take time, as on a loaded runner
        driver.window.gpu = Duration::from_millis(2);
        ready(&mut driver);
        // a beat takes what the draws before it waited: the start's are not the next one's
        driver.beat(Duration::from_millis(5));
        pauses(&mut driver);
        driver.beat(Duration::from_millis(5));
        driver.window.gpu = Duration::from_millis(80);
        key(&mut driver, "a");
        driver.tick();
        // longer than the key and the frame ever take, a loaded runner included
        driver.beat(Duration::from_secs(10));
        let report = pauses(&mut driver);
        let [long] = report["long"].as_array().expect("the long gaps").as_slice() else { panic!("{report}") };
        let part = |name: &str| long[name].as_f64().unwrap_or_else(|| panic!("no {name}: {long}"));
        assert_eq!(part("gap"), 10_000.0);
        assert!(part("wait") >= 80.0, "{long}");
        assert!(part("build") > 0.0 && part("build") < 80.0, "{long}");
        assert!(part("news") >= 0.0 && part("commands") >= 0.0 && part("load") >= 0.0 && part("at") > 0.0, "{long}");
        let counted: f64 = ["build", "again", "encode", "wait", "news", "commands", "rest"].into_iter().map(part).sum();
        assert!((counted - 10_000.0).abs() < 1.0, "{long}");
        // every gap is also given without that wait, beside the whole one
        assert_eq!(report["pauses"], json!([5.0, 10_000.0]));
        assert_eq!(report["unwaited"][0], 5.0);
        assert!((report["unwaited"][1].as_f64().expect("a gap") + part("wait") - 10_000.0).abs() < 0.2, "{report}");
        // said once, and the next gap starts from nothing
        driver.beat(Duration::from_millis(60));
        let report = pauses(&mut driver);
        assert_eq!(report["long"][0]["wait"], 0.0, "{report}");
    }

    #[test]
    fn what_the_news_take_is_counted_apart_from_the_frame() {
        let (mut driver, send) = driver(None);
        conversation(&send);
        driver.tick();
        driver.beat(Duration::from_millis(60));
        let report = pauses(&mut driver);
        assert!(report["long"][0]["news"].as_f64() > Some(0.0), "{report}");
    }

    #[test]
    fn the_measured_window_opens_the_conversation_asked_for_and_makes_no_sound() {
        let app = super::window_of("http://127.0.0.1:9/pair?secret=made-up", "b").expect("a window");
        let mut rt = app.headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        let hello =
            json!({ "t": "hello", "sessions": [{ "id": "a", "name": "A", "title": "Work", "state": "wait" }, { "id": "b", "name": "B", "title": "Play", "state": "wait" }] });
        rt.update(|app, tx| app.hear(News::Message(Box::new(protocol::parse(&hello.to_string()).expect("a message"))), tx));
        assert_eq!(rt.state.state.opened(), Some("b"));
        assert!(rt.state.state.desk.ui().muted);
        assert!(super::window_of("not a link", "b").is_err());
    }
}
