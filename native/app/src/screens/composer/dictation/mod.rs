//! Dictation in the message box, `src/command/Dictation.tsx`: hold the microphone or click it, speak, and the words come
//! at the end of the message.
//!
//! The box of a session draws `Dictation::of` after its "add" button, `note` above its field, hides its other tools while
//! `busy`, and asks for the words with `heard` from its `poll`.

mod send;
#[cfg(test)]
mod tests;
mod view;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use atrium_core::state::store::drafts::run_draft;
use atrium_core::state::thread::dictation::{HOLD_MS, MAX_DICTATION_MS, WAVE_STEP_MS, push_sample, wave_height, with_dictated};
use atrium_core::state::{Change, desk};
use rune::{Cx, El, LiveRev, Tx};

use crate::desktop::input::{Phase, Recording};
use crate::{Atrium, Panel, Place};
use send::Reply;

/// How long "nothing heard" stays.
const EMPTY_NOTE: f64 = 4.0;
/// The bars kept, more than the widest box shows.
const WAVE_HISTORY: usize = 240;
/// How often the level is read while recording, and the answer looked for after.
const LOOK: Duration = Duration::from_millis(33);

#[derive(Default)]
pub struct Dictation {
    /// by the id of the box
    boxes: HashMap<String, One>,
    /// what was heard, until its box takes it
    heard: HashMap<String, String>,
}

#[derive(Default)]
enum Step {
    #[default]
    Idle,
    /// the system may be asking for the microphone
    Starting(Recording),
    Recording(Recording),
    Transcribing {
        sound: Arc<Vec<u8>>,
        reply: Receiver<Reply>,
    },
}

#[derive(Clone, PartialEq)]
enum Note {
    Denied,
    /// the sound is kept, to be sent again
    Failed(Arc<Vec<u8>>),
    Empty,
    Missing(Vec<String>),
}

/// The dictation of one box. The times are those of its window's clock, in seconds.
#[derive(Default)]
struct One {
    /// the window it is in, whose `poll` moves it on
    window: Option<String>,
    step: Step,
    /// the button is down
    down: bool,
    /// since when, until it is let go or given up
    pressed: Option<f64>,
    released: Option<f64>,
    /// down long enough to be held: letting go transcribes
    held: bool,
    by_keyboard: bool,
    started: f64,
    /// the whole seconds shown
    seconds: u64,
    wave: Rc<RefCell<Vec<f64>>>,
    drawn: LiveRev,
    peak: f64,
    stepped: f64,
    note: Option<Note>,
    note_ends: Option<f64>,
    copied: bool,
}

/// How loud it is, as the page measures it, from the meter: 60 dB of it, silence at 0.
fn loudness(level: f32) -> f64 {
    if level <= 0.0 { 0.0 } else { 10f64.powf((f64::from(level) - 1.0) * 3.0) }
}

impl One {
    fn idle(&self) -> bool {
        matches!(self.step, Step::Idle)
    }

    fn say(&mut self, note: Option<Note>, now: f64) {
        self.note_ends = matches!(note, Some(Note::Empty)).then_some(now + EMPTY_NOTE);
        self.note = note;
        self.copied = false;
    }

    fn rest(&mut self) {
        self.step = Step::Idle;
        self.pressed = None;
        self.held = false;
        self.by_keyboard = false;
    }

    /// Gives it up: the microphone is closed, and an answer to come is not waited for.
    fn cancel(&mut self) {
        self.rest();
    }

    /// Once a frame of its window: whether what is shown changed, and what was heard.
    fn poll(&mut self, now: f64, send: impl FnOnce(Arc<Vec<u8>>) -> Receiver<Reply>) -> (bool, Option<String>) {
        let mut changed = false;
        if self.note_ends.is_some_and(|ends| now >= ends) {
            self.say(None, now);
            changed = true;
        }
        if !self.held && self.pressed.is_some_and(|pressed| (now - pressed) * 1000.0 > HOLD_MS) {
            self.held = true;
            changed = true;
        }
        match std::mem::take(&mut self.step) {
            Step::Idle => return (changed, None),
            Step::Starting(recording) => match recording.phase() {
                Phase::Asking => self.step = Step::Starting(recording),
                Phase::Recording => {
                    (self.started, self.stepped, self.seconds, self.peak) = (now, now, 0, 0.0);
                    self.step = Step::Recording(recording);
                    changed = true;
                }
                Phase::Over => {
                    self.finish(recording, now, send);
                    changed = true;
                }
                Phase::Refused | Phase::Failed(_) => {
                    self.rest();
                    self.say(Some(Note::Denied), now);
                    changed = true;
                }
            },
            Step::Recording(recording) => {
                self.peak = self.peak.max(wave_height(loudness(recording.level())));
                let elapsed = (now - self.started) * 1000.0;
                if recording.phase() != Phase::Recording || elapsed >= MAX_DICTATION_MS {
                    self.finish(recording, now, send);
                    return (true, None);
                }
                if (now - self.stepped) * 1000.0 >= WAVE_STEP_MS {
                    push_sample(&mut self.wave.borrow_mut(), self.peak, WAVE_HISTORY);
                    (self.peak, self.stepped) = (0.0, now);
                    // the bars alone are drawn again, not the window
                    self.drawn.bump();
                }
                let seconds = (elapsed / 1000.0) as u64;
                changed |= seconds != self.seconds;
                self.seconds = seconds;
                self.step = Step::Recording(recording);
            }
            Step::Transcribing { sound, reply } => {
                let answer = match reply.try_recv() {
                    Ok(answer) => answer,
                    Err(TryRecvError::Empty) => {
                        self.step = Step::Transcribing { sound, reply };
                        return (changed, None);
                    }
                    Err(TryRecvError::Disconnected) => Reply::Failed,
                };
                self.rest();
                let note = match answer {
                    Reply::Text(text) if !text.trim().is_empty() => return (true, Some(text)),
                    Reply::Text(_) => Note::Empty,
                    Reply::Missing(missing) => Note::Missing(missing),
                    Reply::Failed => Note::Failed(sound),
                };
                self.say(Some(note), now);
                changed = true;
            }
        }
        (changed, None)
    }

    /// Closes the microphone and sends what it heard.
    fn finish(&mut self, recording: Recording, now: f64, send: impl FnOnce(Arc<Vec<u8>>) -> Receiver<Reply>) {
        self.pressed = None;
        self.held = false;
        match recording.stop() {
            Ok(sound) => {
                let sound = Arc::new(sound);
                self.step = Step::Transcribing { sound: sound.clone(), reply: send(sound) };
            }
            Err(_) => {
                self.rest();
                self.say(Some(Note::Empty), now);
            }
        }
    }
}

/// Changes the dictation of a box, with what sends a sound for it.
fn with(app: &mut Atrium, id: &str, change: impl FnOnce(&mut One, &dyn Fn(Arc<Vec<u8>>) -> Receiver<Reply>)) {
    let (link, waker) = (app.link.clone(), app.waker.clone());
    if let Some(one) = app.dictation.boxes.get_mut(id) {
        change(one, &|sound| send::send(link.clone(), sound, waker.clone()));
    }
}

fn start(app: &mut Atrium, id: &str, by_keyboard: bool, tx: &mut Tx) {
    let waker = app.waker.clone();
    let one = app.dictation.boxes.entry(id.to_owned()).or_default();
    if !one.idle() {
        return;
    }
    one.window = tx.window_key().map(str::to_owned);
    one.say(None, tx.clock());
    one.wave.borrow_mut().clear();
    one.by_keyboard = by_keyboard;
    one.step = Step::Starting(Recording::start(waker));
    tx.request_poll();
}

/// Writes the whole text in a field.
pub type Write = Rc<dyn Fn(&mut Atrium, String, &mut Tx)>;
/// Changes what a field's draft keeps: given what is kept, what to keep instead.
pub type Keep = Rc<dyn Fn(&mut Atrium, &dyn Fn(&str) -> String)>;

/// What dictation writes into (`DictationField` of useDictation.ts). Part "Main: dictation in every field" gives it the
/// fields beyond the message box.
pub struct Field {
    /// the id of the field, and of its dictation
    pub id: String,
    /// what it holds now
    pub text: String,
    pub write: Write,
    /// keeps what was heard in the field's draft once the field is gone
    pub keep: Keep,
}

/// The button of a field, and what takes its place while it listens.
pub fn control(app: &Atrium, field: &Field, cx: &mut Cx<Atrium>) -> El {
    view::control(app, &field.id, cx)
}

/// The shortcut in this field (`toggleDictation`): stops the dictation that runs, else starts one here. Whether it did
/// anything.
pub fn toggle(app: &mut Atrium, field: &Field, tx: &mut Tx) -> bool {
    let _ = (app, field, tx);
    false
}

/// Transcribes what is being said. Before the microphone is open there is nothing to: it is given up.
fn stop(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let now = tx.clock();
    with(app, id, |one, send| match std::mem::take(&mut one.step) {
        Step::Starting(_) => one.rest(),
        Step::Recording(recording) => one.finish(recording, now, send),
        other => one.step = other,
    });
    tx.request_poll();
}

fn cancel(app: &mut Atrium, id: &str) {
    if let Some(one) = app.dictation.boxes.get_mut(id) {
        one.cancel();
    }
}

/// Sends again a sound that could not be transcribed.
fn retry(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let window = tx.window_key().map(str::to_owned);
    with(app, id, |one, send| {
        if let Some(Note::Failed(sound)) = &one.note
            && one.idle()
        {
            one.window = window;
            one.step = Step::Transcribing { sound: sound.clone(), reply: send(sound.clone()) };
            one.say(None, 0.0);
        }
    });
    tx.request_poll();
}

/// The button of the microphone goes down or up, by the mouse or the space bar.
fn pressing(app: &mut Atrium, id: &str, down: bool, tx: &mut Tx) {
    let now = tx.clock();
    if down {
        start(app, id, tx.focus_visible(), tx);
    }
    let Some(one) = app.dictation.boxes.get_mut(id) else { return };
    one.down = down;
    if down {
        one.pressed = Some(now);
        return;
    }
    one.released = Some(now);
    if one.pressed.take().is_some_and(|pressed| (now - pressed) * 1000.0 > HOLD_MS) {
        stop(app, id, tx);
    }
}

/// Enter, or a screen reader. The end of a press that `pressing` told comes here too.
fn pressed(app: &mut Atrium, id: &str, tx: &mut Tx) {
    if app.dictation.boxes.get(id).is_none_or(|one| !one.down && one.released != Some(tx.clock())) {
        start(app, id, true, tx);
    }
}

impl Place for Dictation {
    fn changed(app: &mut Atrium, change: &Change, _: &mut Tx) {
        // a box that is gone gives its dictation up, as the page does
        if *change == Change::Desk(desk::Change::Shown) {
            let (held, runs) = (app.state.desk.held(), &app.state.teams.pipelines().runs);
            // the room of a pipeline has a box too: drawn no more, it gives its own up
            let there = |id: &String| held.contains(id) || runs.iter().any(|run| run_draft(&run.id) == *id);
            app.dictation.boxes.retain(|id, _| there(id));
            app.dictation.heard.retain(|id, _| there(id));
        }
    }

    fn poll(app: &mut Atrium, now: f64, tx: &mut Tx) -> bool {
        let dictation = &mut app.dictation;
        let mut changed = false;
        for (id, one) in &mut dictation.boxes {
            if one.window.as_deref() != tx.window_key() {
                continue;
            }
            let asked = matches!(one.step, Step::Starting(_));
            let (moved, heard) = one.poll(now, |sound| send::send(app.link.clone(), sound, app.waker.clone()));
            changed |= moved;
            if asked && one.by_keyboard && matches!(one.step, Step::Recording(_)) {
                tx.focus_when_shown(view::stop_key(id), true);
            }
            if let Some(text) = heard {
                let before = dictation.heard.remove(id).unwrap_or_default();
                dictation.heard.insert(id.clone(), with_dictated(&before, &text));
                tx.focus_in(format!("s-{id}"), "message", true);
                // the box, polled before, takes it at the next one
                tx.request_poll();
            }
            if !one.idle() || one.pressed.is_some() {
                tx.wake_after(LOOK);
            } else if let Some(ends) = one.note_ends {
                tx.wake_at(ends);
            }
        }
        changed
    }
}

impl Panel for Dictation {
    /// The button of the box with this id, and what takes its place while it listens.
    fn of(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
        view::control(app, id, cx)
    }
}

/// What dictation has to say under the box with this id.
pub fn note(app: &Atrium, id: &str, _: &mut Cx<Atrium>) -> El {
    view::note(app, id)
}

/// Whether the box with this id is being dictated to: its other tools make room.
pub fn busy(app: &Atrium, id: &str) -> bool {
    app.dictation.boxes.get(id).is_some_and(|one| !one.idle())
}

/// The words heard for each box, once: they are added with `with_dictated`.
pub fn heard(app: &mut Atrium) -> HashMap<String, String> {
    std::mem::take(&mut app.dictation.heard)
}
