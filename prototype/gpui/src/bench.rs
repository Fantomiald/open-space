//! `--bench`: the window driven by bench/native.ts, one JSON per line each way.
//!
//! A window nobody sees is given no frame: it is drawn by hand, 60 times a second, when something in it changed. A key
//! is timed from the moment its line arrives, as the browser stamps a key event, to the end of the draw that holds it.
//! With ATRIUM_BENCH_DISPLAY the window is on screen and GPUI draws it: a key is then timed to the presentation of that
//! frame. GPUI's own input latency counts only what changes the window while the key event is handled, which leaves out
//! the characters typed.

use std::cell::RefCell;
use std::io::BufRead;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use futures::{FutureExt, StreamExt, select_biased};
use gpui_kit::profiler::journal::{ForegroundJournalCollector, ForegroundJournalEntry, IntervalBoundary};
use gpui_kit::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::window::Atrium;

/// A frame at 60 Hz.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// How often the main thread is asked to answer.
const BEAT: Duration = Duration::from_millis(5);
/// The conversation is drawn once nothing changed in the window for this long.
const STILL: Duration = Duration::from_millis(300);
/// The content of the headless Chrome page of the React bench, unless ATRIUM_BENCH_SIZE says another.
const SIZE: (f32, f32) = (1728., 1030.);

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum Command {
    /// one key typed in the message box, answered once it is drawn
    Key { key: String },
    /// what the beats and the draws were since the last time
    Pauses,
}

fn parse(line: &str) -> Result<Command, String> {
    serde_json::from_str(line).map_err(|error| format!("not a command: {error}"))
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

/// Types a key in the message box as a keyboard does. An error when the box does not hold it.
fn press(atrium: &Entity<Atrium>, window: &mut Window, cx: &mut App, key: &str) -> Result<(), String> {
    let input = atrium.read(cx).composer.read(cx).input.clone();
    if !input.focus_handle(cx).is_focused(window) {
        input.focus_handle(cx).focus(window, cx);
    }
    // GPUI names the space bar, and gives the character a key types by itself
    let keystroke = Keystroke { key: if key == " " { "space" } else { key }.to_owned(), ..Default::default() };
    let had = input.read(cx).value().len();
    window.dispatch_keystroke(keystroke, cx);
    let value = input.read(cx).value();
    (value.len() == had + key.len() && value.ends_with(key)).then_some(()).ok_or_else(|| format!("the key {key:?} is not in the message box"))
}

fn draws(window: &Window) -> u64 {
    window.frame_duration_snapshot().draw_duration_histogram.len()
}

/// Draws the window if something in it changed, and says whether it did. GPUI does so itself before it handles a key
/// event: this one is the release of no key, which nothing listens to. (A change of modifiers would not do: the text
/// field marks itself changed at each one.)
fn draw_if_changed(window: &mut Window, cx: &mut App) -> bool {
    let before = draws(window);
    window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: Keystroke::default() }), cx);
    draws(window) > before
}

fn say(message: &Value) {
    println!("{message}");
}

/// Answers for the keys a frame holds, those the window took before it began to draw it: the time from each arrival to
/// `shown`.
fn answers(keys: &mut Vec<(Instant, Instant)>, drawn_from: Instant, shown: Instant) -> Vec<Value> {
    let held = keys.iter().take_while(|(_, taken)| *taken <= drawn_from).count();
    keys.drain(..held).map(|(arrived, taken)| json!({ "key": millis(shown - arrived), "queuedMs": millis(taken - arrived) })).collect()
}

struct Bench {
    atrium: Entity<Atrium>,
    /// on screen, where GPUI draws and presents the window itself: its own record of the frames presented
    screen: Option<ForegroundJournalCollector>,
    /// the keys not shown yet: when each arrived and when the window took it
    keys: Vec<(Instant, Instant)>,
    beats: Rc<RefCell<Beats>>,
    /// the end of the last draw, for this process and on the clock
    last: Option<(Instant, SystemTime)>,
    /// frames since the last report
    drawn: u64,
    counted: u64,
    ready: bool,
}

impl Bench {
    /// The frames shown since the last look, drawing what changed if nobody else does: each as when its drawing began
    /// and when it was done, for a window on screen when GPUI had it presented.
    fn shown(&mut self, window: &mut Window, cx: &mut App) -> Vec<(Instant, Instant)> {
        if let Some(journal) = &mut self.screen {
            let entries = journal.collect_unseen().entries.into_iter();
            return entries
                .filter_map(|entry| match entry {
                    ForegroundJournalEntry::Boundary(IntervalBoundary::Presented(frame)) => Some((frame.frame.draw_start, frame.presentation.present_end)),
                    _ => None,
                })
                .collect();
        }
        let from = Instant::now();
        draw_if_changed(window, cx);
        // every draw, the one GPUI makes before it takes a key included
        let count = draws(window);
        if count == std::mem::replace(&mut self.counted, count) {
            return vec![];
        }
        #[cfg(feature = "shot")]
        if let Err(error) = window.render_to_image() {
            say(&json!({ "error": format!("no picture of the window: {error}") }));
        }
        vec![(from, Instant::now())]
    }

    fn frame(&mut self, window: &mut Window, cx: &mut App) {
        for (from, shown) in self.shown(window, cx) {
            self.drawn += 1;
            self.last = Some((shown, SystemTime::now()));
            answers(&mut self.keys, from, shown).iter().for_each(say);
        }
    }

    fn tick(&mut self, window: &mut Window, cx: &mut App) {
        self.frame(window, cx);
        // on screen, the frame that holds a key is presented when the display says
        if self.screen.is_none() && !self.keys.is_empty() {
            self.keys.clear();
            say(&json!({ "error": "a key changed nothing that is drawn" }));
        }
        let rows = self.atrium.read(cx).model.read(cx).rows().len();
        let Some((at, clock)) = self.last else { return };
        if !self.ready && rows > 0 && at.elapsed() >= STILL {
            self.ready = true;
            let size = window.viewport_size();
            say(&json!({
                "event": "ready",
                "drawnAt": clock.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.,
                "opened": self.atrium.read(cx).model.read(cx).opened(),
                "rows": rows,
                "width": f32::from(size.width),
                "height": f32::from(size.height),
                "scale": window.scale_factor(),
            }));
        }
    }

    fn command(&mut self, arrived: Instant, line: &str, window: &mut Window, cx: &mut App) {
        match parse(line) {
            Ok(Command::Key { key }) => {
                // what already waits for a frame is drawn before the key, as GPUI would
                self.frame(window, cx);
                let taken = Instant::now();
                match press(&self.atrium, window, cx, &key) {
                    Ok(()) => self.keys.push((arrived, taken)),
                    Err(why) => say(&json!({ "error": why })),
                }
            }
            Ok(Command::Pauses) => {
                let mut report = self.beats.borrow_mut().report();
                report["draws"] = std::mem::take(&mut self.drawn).into();
                report["rows"] = self.atrium.read(cx).model.read(cx).rows().len().into();
                say(&json!({ "pauses": report }));
            }
            Err(why) => say(&json!({ "error": why })),
        }
    }

    /// Takes the commands and draws until the script closes its end.
    async fn run(mut self, mut lines: UnboundedReceiver<(Instant, String)>, cx: &mut AsyncWindowContext) {
        let mut next = Instant::now();
        loop {
            let wait = next.saturating_duration_since(Instant::now());
            let done = select_biased! {
                line = lines.next().fuse() => match line {
                    Some((arrived, line)) => cx.update(|window, cx| self.command(arrived, &line, window, cx)),
                    None => break,
                },
                () = cx.background_executor().timer(wait).fuse() => {
                    // the ticks keep their phase, as a screen's do
                    while next <= Instant::now() {
                        next += FRAME;
                    }
                    cx.update(|window, cx| self.tick(window, cx))
                }
            };
            if done.is_err() {
                return;
            }
        }
        cx.update(|_, cx| cx.quit()).ok();
    }
}

/// macOS slows the timers of an application nobody sees (App Nap): after some twenty seconds a 5 ms beat came every
/// 200 ms, and the ticker with it. A window somebody looks at is not slowed.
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

/// Puts the hidden window on screen without taking the keyboard from the application in use.
#[cfg(target_os = "macos")]
fn show() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    // SAFETY: messages of AppKit with the types it declares, on the main thread
    unsafe {
        let application: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let windows: *mut AnyObject = msg_send![application, windows];
        let count: usize = msg_send![windows, count];
        for index in 0..count {
            let window: *mut AnyObject = msg_send![windows, objectAtIndex: index];
            let _: () = msg_send![window, orderFrontRegardless];
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn stay_awake() {}

#[cfg(not(target_os = "macos"))]
fn show() {}

pub fn start(atrium: Entity<Atrium>, window: &mut Window, cx: &mut App) {
    match size_of(std::env::var("ATRIUM_BENCH_SIZE").ok()) {
        Ok((width, height)) => window.resize(size(px(width), px(height))),
        Err(why) => {
            say(&json!({ "error": why }));
            return cx.quit();
        }
    }
    // ATRIUM_BENCH_DISPLAY: the figures of a window on screen
    let display = std::env::var_os("ATRIUM_BENCH_DISPLAY").is_some();
    stay_awake();
    if display {
        show();
    }
    let screen = display.then(|| cx.foreground_journal().collector());
    let (send, lines) = unbounded();
    // the arrival is stamped off the main thread, so that what a key waits for a busy window counts
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if send.unbounded_send((Instant::now(), line)).is_err() {
                break;
            }
        }
    });
    let beats = Rc::new(RefCell::new(Beats::default()));
    let heard = beats.clone();
    cx.spawn(async move |cx| {
        let mut last = Instant::now();
        loop {
            cx.background_executor().timer(BEAT).await;
            heard.borrow_mut().heard(last.elapsed());
            last = Instant::now();
        }
    })
    .detach();
    let bench = Bench { atrium, screen, keys: vec![], beats, last: None, drawn: 0, counted: 0, ready: false };
    window.spawn(cx, async move |cx| bench.run(lines, cx).await).detach();
}

#[cfg(test)]
mod tests {
    // not `super::*`: GPUI's own `test` macro is in it
    use super::{Beats, Command, answers, draw_if_changed, parse, press, size_of};
    use crate::window::Atrium;
    use atrium_core::link::{self, Link};
    use gpui_kit::{Entity, TestAppContext, VisualTestContext};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    #[test]
    fn a_frame_answers_for_the_keys_taken_before_it_was_drawn() {
        let at = Instant::now();
        let after = |ms| at + Duration::from_millis(ms);
        // when each arrived and when the window took it
        let mut keys = vec![(at, after(1)), (after(90), after(95))];
        assert_eq!(answers(&mut keys, after(10), after(14)), [serde_json::json!({ "key": 14.0, "queuedMs": 1.0 })]);
        assert_eq!(keys.len(), 1);
        assert_eq!(answers(&mut keys, after(100), after(101)), [serde_json::json!({ "key": 11.0, "queuedMs": 5.0 })]);
        assert!(keys.is_empty());
    }

    #[test]
    fn a_line_is_a_command() {
        assert_eq!(parse(r#"{"cmd":"key","key":"a"}"#), Ok(Command::Key { key: "a".into() }));
        assert_eq!(parse(r#"{"cmd":"pauses"}"#), Ok(Command::Pauses));
        for wrong in ["", "pauses", r#"{"cmd":"rm"}"#, r#"{"cmd":"key"}"#] {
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
        assert_eq!(beats.report(), serde_json::json!({ "beats": 6, "p50Ms": 49.0, "longestMs": 250.0, "over50": 2, "over200": 1 }));
        // counted again from here
        assert_eq!(beats.report(), serde_json::json!({ "beats": 0, "p50Ms": null, "longestMs": null, "over50": 0, "over200": 0 }));
    }

    /// The whole window on a server that is not there.
    fn window(cx: &mut TestAppContext) -> (Entity<Atrium>, &mut VisualTestContext) {
        cx.update(gpui_kit::init);
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let (outbox, news) = link::start(Link::parse(Some(&format!("http://127.0.0.1:{port}/pair?secret=a"))).unwrap());
        let (atrium, cx) = cx.add_window_view(|window, cx| Atrium::new(outbox, news, window, cx));
        cx.run_until_parked();
        (atrium, cx)
    }

    #[gpui_kit::test]
    fn a_key_goes_into_the_message_box(cx: &mut TestAppContext) {
        let (atrium, cx) = window(cx);
        for key in ["a", " ", "b"] {
            cx.update(|window, cx| press(&atrium, window, cx, key)).unwrap();
        }
        let typed = cx.update(|_, cx| atrium.read(cx).composer.read(cx).input.read(cx).value().to_string());
        assert_eq!(typed, "a b");
    }

    #[gpui_kit::test]
    fn a_key_the_box_does_not_hold_is_an_error(cx: &mut TestAppContext) {
        let (atrium, cx) = window(cx);
        assert_eq!(cx.update(|window, cx| press(&atrium, window, cx, "enter")), Err("the key \"enter\" is not in the message box".into()));
    }

    #[gpui_kit::test]
    fn the_window_is_drawn_only_when_something_changed_in_it(cx: &mut TestAppContext) {
        let (atrium, cx) = window(cx);
        // in one update: a test window draws what changed by itself at the end of each
        cx.update(|window, cx| {
            press(&atrium, window, cx, "a").unwrap();
            assert!(draw_if_changed(window, cx), "a key is a change");
            // the box has the keyboard: asking must not be a change of its own
            assert!(!draw_if_changed(window, cx));
            assert!(!draw_if_changed(window, cx));
        });
    }
}
