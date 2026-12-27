//! Dictation, `src/command/useDictation.ts` and `Dictation.tsx`: hold the microphone or click it, speak, and the words
//! come where the caret was, piece by piece while one speaks. They are heard by a model on the computer the server runs
//! on, installed the first time it is asked for.
//!
//! A field draws `control` among its tools, and `note` beside itself as long as it is on the screen: that tells when it
//! leaves, and what the shortcut can start in. It hides its other tools while `busy`. The box of a session is one
//! (`message`), the field of a new session and the answer of a question are the others.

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

use rune::{Cx, El, Key, KeyEvent, LiveRev, Recorder, TextEdit, Tx};
use snowkite_core::rules::dictation::DictationModel;
use snowkite_core::state::store::drafts::LAUNCHER_DRAFT;
use snowkite_core::state::thread::dictation::{
    HOLD_MS, MAX_DICTATION_MS, Place as Written, RECOVERABLE_SECONDS, Segment, Speech, SpeechCutter, close_segments, heard_so_far, loudness, push_sample, seconds_of, wave_height,
};

use crate::desktop::input::{Microphone, Trouble};
use crate::screens::composer::r#box as message_box;
use crate::screens::pipelines::room;
use crate::screens::questions;
use crate::{MAIN, Panel, Place, Snowkite, keys};
use send::{Ask, Reply};

/// How long "nothing heard" stays, in seconds.
const EMPTY_NOTE: f64 = 4.0;
/// How long a dictation cancelled can be taken back.
const CANCELLED_NOTE: f64 = 8.0;
/// The bars kept, more than the widest box shows.
const WAVE_HISTORY: usize = 240;
/// The microphone hears this long after it is told to stop: the end of the last word.
const LAST_WORD: f64 = 0.15;
/// What one bar of the wave shows, and the least the cutter is given (public/dictation-recorder.js).
const CHUNK_SECONDS: f64 = 0.064;
/// How often the microphone is read, and the answers looked for.
const LOOK: Duration = Duration::from_millis(33);

#[derive(Default)]
pub struct Dictation {
    /// by the id of the field
    boxes: HashMap<String, One>,
    /// the fields there are: twice while one moves from a place to another
    placed: Vec<Placed>,
    model: Model,
}

/// A field in its window.
struct Placed {
    window: Option<String>,
    field: Field,
    /// it has a width: a session behind another keeps its box, without one
    laid: bool,
    /// neither that, nor under a page
    seen: bool,
}

impl Placed {
    fn is(&self, id: &str, tx: &Tx) -> bool {
        self.field.id == id && self.window.as_deref() == tx.window_key()
    }
}

/// The model of the server, one for all the fields.
#[derive(Default)]
struct Model {
    /// none until it was asked, or when it was found gone
    known: Option<DictationModel>,
    answer: Option<Receiver<Option<DictationModel>>>,
    /// how many answers came: who asked waits for the next
    answers: u64,
    /// the last one did not come
    silent: bool,
}

type Edit = Rc<dyn for<'a> Fn(&'a Snowkite) -> Option<&'a TextEdit>>;
/// Writes the whole text in a field, and puts its caret there (in bytes).
pub type Write = Rc<dyn Fn(&mut Snowkite, &str, usize, &mut Tx)>;
/// Changes what a field's draft keeps: given what is kept, what to keep instead.
pub type Keep = Rc<dyn Fn(&mut Snowkite, &mut dyn FnMut(&str) -> String, &mut Tx)>;
pub type Do = Rc<dyn Fn(&mut Snowkite, &mut Tx)>;

/// What dictation writes into (`DictationField` of useDictation.ts).
#[derive(Clone)]
pub struct Field {
    /// the id of the field, and of its dictation
    pub id: String,
    /// the key of what it is in: with the keyboard anywhere there, the shortcut is for it
    pub form: String,
    /// its text and its caret; none once the field is gone
    pub edit: Edit,
    pub write: Write,
    /// keeps what was heard in the field's draft once the field is gone
    pub keep: Keep,
    /// sends what it holds, as Enter does in it
    pub send: Do,
    /// gives it the keyboard
    pub focus: Do,
}

/// The message box of a session, or of the room of a pipeline.
pub fn message(id: &str) -> Field {
    let [read, written, kept, sent, focused] = [(); 5].map(|()| id.to_owned());
    Field {
        id: id.to_owned(),
        form: format!("tools-{id}"),
        edit: Rc::new(move |app| message_box::edit_of(app, &read)),
        write: Rc::new(move |app, words, caret, tx| message_box::dictated(app, &written, words, caret, tx)),
        keep: Rc::new(move |app, compose, tx| {
            message_box::open(app, &kept);
            let words = compose(app.message_box.text(&kept));
            message_box::dictated(app, &kept, &words, words.len(), tx);
        }),
        send: Rc::new(move |app, tx| if message_box::is_run(app, &sent) { room::say(app, &sent, tx) } else { message_box::submit(app, &sent, tx) }),
        focus: Rc::new(move |app, tx| message_box::focus(app, &focused, tx)),
    }
}

#[derive(Default)]
enum Step {
    #[default]
    Idle,
    /// waits for the server to say how the model is, after so many answers
    Asking(u64),
    /// the system may be asking for the microphone
    Opening(Receiver<Result<Microphone, Trouble>>),
    Recording(Listening),
    /// told to stop: until when it still hears
    Closing(Listening, f64),
    Transcribing,
    /// the model was found gone: what the server says of it now
    Forgotten(u64),
}

struct Listening {
    microphone: Microphone,
    cutter: SpeechCutter,
    /// heard, and less than a chunk
    rest: Vec<f32>,
}

/// What was said, until it is written.
struct Take {
    segments: Vec<Segment>,
    hearing: Vec<Hearing>,
    rate: u32,
    place: Written,
    /// some words came that are not written yet
    news: bool,
}

/// A piece on its way to the server.
struct Hearing {
    speech: Speech,
    way: Way,
    /// it is not sent again after this time
    last: bool,
}

enum Way {
    Waiting(Receiver<Reply>),
    Failed,
    Gone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Note {
    Denied,
    Absent,
    /// what was said is kept, to be sent again
    Failed,
    Empty,
    Cancelled,
    /// what the model needs: installed, waited for, or tried now that it is there
    Model,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Write,
    Send,
    Cancel,
}

/// The dictation of one field. The times are those of its window's clock, in seconds.
#[derive(Default)]
struct One {
    field: Option<Field>,
    /// the window it is in, whose `poll` moves it on
    window: Option<String>,
    /// its field left the screen: any window moves it on
    left: bool,
    step: Step,
    take: Option<Take>,
    /// the message is sent once it is written
    sending: bool,
    /// the button is down
    down: bool,
    /// since when, until it is let go or given up
    pressed: Option<f64>,
    released: Option<f64>,
    /// down long enough to be held: letting go transcribes
    held: bool,
    started: f64,
    /// the whole seconds shown
    seconds: u64,
    wave: Rc<RefCell<Vec<f64>>>,
    drawn: LiveRev,
    note: Option<Note>,
    note_ends: Option<f64>,
}

impl Model {
    fn ask(&mut self, ask: Ask, app: &Server) {
        self.answer = Some(send::model(app.link.clone(), ask, app.waker.clone()));
    }

    /// True when it said something.
    fn poll(&mut self, server: &Server) -> bool {
        let Some(answer) = &self.answer else { return false };
        let said = match answer.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Ok(said) => said,
            Err(TryRecvError::Disconnected) => None,
        };
        self.answer = None;
        self.answers += 1;
        self.silent = said.is_none();
        let changed = said.is_some() && said != self.known;
        self.known = said.or(self.known.take());
        if matches!(self.known, Some(DictationModel::Installing { .. })) {
            self.ask(Ask::ReadAgain, server);
        }
        changed
    }
}

/// How the server is reached.
struct Server {
    link: Option<snowkite_core::net::link::Link>,
    waker: Option<rune::Waker>,
}

impl Server {
    fn of(app: &Snowkite) -> Self {
        Self { link: app.link.clone(), waker: app.waker.clone() }
    }

    fn hear(&self, speech: &Speech, rate: u32) -> Way {
        Way::Waiting(send::hear(self.link.clone(), speech.clone(), rate, self.waker.clone()))
    }
}

impl Listening {
    /// Gives the cutter what was heard since the last time, `all` of it or by whole chunks: the pieces it cut.
    fn listen(&mut self, all: bool, mut chunk: impl FnMut(f64)) -> Vec<Speech> {
        self.rest.extend(self.microphone.read());
        let size = (f64::from(self.microphone.rate()) * CHUNK_SECONDS).round() as usize;
        let whole = if all { self.rest.len() } else { self.rest.len() / size * size };
        let heard: Vec<f32> = self.rest.drain(..whole).collect();
        heard
            .chunks(size)
            .filter_map(|samples| {
                chunk(wave_height(loudness(samples)));
                self.cutter.push(samples)
            })
            .collect()
    }
}

impl Take {
    fn ask(&mut self, speech: Speech, server: &Server, last: bool) {
        self.hearing.retain(|hearing| !Arc::ptr_eq(&hearing.speech, &speech));
        let way = server.hear(&speech, self.rate);
        self.hearing.push(Hearing { speech, way, last });
    }

    /// Reads the answers that came.
    fn hear(&mut self) {
        for hearing in &mut self.hearing {
            let Way::Waiting(answer) = &hearing.way else { continue };
            hearing.way = match answer.try_recv() {
                Err(TryRecvError::Empty) => continue,
                Ok(Reply::Text(text)) => {
                    if let Some(segment) = self.segments.iter_mut().find(|segment| Arc::ptr_eq(&segment.speech, &hearing.speech)) {
                        segment.text = Some(text);
                        self.news = true;
                    }
                    continue;
                }
                Ok(Reply::Gone) => Way::Gone,
                Ok(Reply::Failed) | Err(TryRecvError::Disconnected) => Way::Failed,
            };
        }
        let segments = &self.segments;
        self.hearing.retain(|hearing| segments.iter().any(|segment| segment.text.is_none() && Arc::ptr_eq(&segment.speech, &hearing.speech)));
    }

    /// Once all is said: asks again, once, for each piece that was refused. The words, or why there are none; nothing yet
    /// while some are waited for.
    fn finish(&mut self, server: &Server) -> Option<Result<String, Note>> {
        let missing: Vec<Speech> = self.segments.iter().filter(|segment| segment.text.is_none()).map(|segment| segment.speech.clone()).collect();
        if missing.is_empty() {
            return Some(Ok(heard_so_far(&self.segments)));
        }
        for speech in missing {
            match self.hearing.iter().find(|hearing| Arc::ptr_eq(&hearing.speech, &speech)) {
                Some(Hearing { way: Way::Gone, .. }) => return Some(Err(Note::Model)),
                Some(Hearing { way: Way::Failed, last: true, .. }) => return Some(Err(Note::Failed)),
                Some(Hearing { way: Way::Waiting(_), .. }) => {}
                None | Some(Hearing { way: Way::Failed, .. }) => self.ask(speech, server, true),
            }
        }
        None
    }
}

impl One {
    fn idle(&self) -> bool {
        matches!(self.step, Step::Idle)
    }

    fn starting(&self) -> bool {
        matches!(self.step, Step::Asking(_) | Step::Opening(_))
    }

    /// The microphone was told to stop, and the words are waited for.
    fn transcribing(&self) -> bool {
        matches!(self.step, Step::Closing(..) | Step::Transcribing | Step::Forgotten(_))
    }

    fn say(&mut self, note: Option<Note>, now: f64) {
        self.note_ends = match note {
            Some(Note::Empty) => Some(now + EMPTY_NOTE),
            Some(Note::Cancelled) => Some(now + CANCELLED_NOTE),
            _ => None,
        };
        self.note = note;
    }

    /// Hides what it says, and with it what could still be taken back.
    fn hide(&mut self) {
        self.say(None, 0.0);
        if self.idle() {
            self.take = None;
        }
    }

    fn rest(&mut self) {
        self.step = Step::Idle;
        self.pressed = None;
        self.held = false;
        self.sending = false;
    }

    fn edit<'a>(&self, app: &'a Snowkite) -> Option<&'a TextEdit> {
        (self.field.as_ref()?.edit)(app)
    }

    /// Puts `heard` where the caret was when it started. The caret stays where the user has it.
    fn write(&mut self, app: &mut Snowkite, heard: &str, tx: &mut Tx) {
        let (Some(field), Some(take)) = (&self.field, &mut self.take) else { return };
        take.news = false;
        let place = &mut take.place;
        let Some((text, caret)) = (field.edit)(app).map(|edit| (edit.text.clone(), edit.focus)) else {
            return (field.keep)(app, &mut |kept| place.write(kept, heard).0, tx);
        };
        let (next, _) = place.write(&text, heard);
        if next == text {
            return;
        }
        let before = place.before.len();
        let at = if caret < before { caret } else { (caret + next.len()).saturating_sub(text.len()).max(before) };
        (field.write)(app, &next, at, tx);
    }

    /// Reads what the microphone heard, and sends the pieces it makes.
    fn listen(&mut self, server: &Server, all: bool) {
        let (Step::Recording(listening) | Step::Closing(listening, _), Some(take)) = (&mut self.step, &mut self.take) else { return };
        let mut wave = self.wave.borrow_mut();
        let mut drew = false;
        let pieces = listening.listen(all, |height| {
            push_sample(&mut wave, height, WAVE_HISTORY);
            drew = true;
        });
        for speech in pieces {
            take.segments.push(Segment::new(speech.clone()));
            take.ask(speech, server, false);
        }
        if drew {
            // the bars alone are drawn again, not the window
            self.drawn.bump();
        }
    }

    /// Closes the microphone: what it heard is all there.
    fn close(&mut self, server: &Server) {
        self.listen(server, true);
        if let (Step::Recording(mut listening) | Step::Closing(mut listening, _), Some(take)) = (std::mem::take(&mut self.step), &mut self.take) {
            let tail = listening.cutter.finish();
            take.segments = close_segments(std::mem::take(&mut take.segments), tail, take.rate);
        }
    }

    fn stop(&mut self, app: &mut Snowkite, ending: Ending, tx: &mut Tx) {
        tx.request_poll();
        if self.idle() {
            return;
        }
        if self.starting() {
            return self.rest();
        }
        match (ending, std::mem::take(&mut self.step)) {
            (Ending::Cancel, step) => {
                self.step = step;
                self.undo(app, tx);
            }
            (_, Step::Recording(listening)) => {
                self.sending = ending == Ending::Send;
                (self.pressed, self.held) = (None, false);
                // told from another window, or its field gone: that clock is not its own
                let own = !self.left && self.window.as_deref() == tx.window_key();
                self.step = Step::Closing(listening, if own { tx.clock() + LAST_WORD } else { f64::NEG_INFINITY });
            }
            (_, step) => {
                self.step = step;
                self.sending |= ending == Ending::Send;
            }
        }
    }

    /// The field is given back as it was. Enough was said to be missed: it can be taken back.
    fn undo(&mut self, app: &mut Snowkite, tx: &mut Tx) {
        self.close(&Server::of(app));
        self.write(app, "", tx);
        self.rest();
        let long = self.take.as_mut().is_some_and(|take| {
            take.hearing.clear();
            seconds_of(&take.segments, take.rate) >= RECOVERABLE_SECONDS
        });
        if !long {
            self.take = None;
        }
        self.say(long.then_some(Note::Cancelled), tx.clock());
    }

    /// Once a frame of its window: whether what is shown changed, and whether a microphone was opened.
    fn poll(&mut self, app: &mut Snowkite, now: f64, tx: &mut Tx) -> (bool, bool) {
        let mut changed = false;
        if self.note_ends.is_some_and(|ends| now >= ends) {
            self.hide();
            changed = true;
        }
        if !self.held && self.pressed.is_some_and(|pressed| (now - pressed) * 1000.0 > HOLD_MS) {
            self.held = true;
            changed = true;
        }
        let server = Server::of(app);
        self.listen(&server, false);
        if let Some(take) = &mut self.take {
            take.hear();
        }
        // words are not put in the middle of a letter an input method is making
        let composing = self.edit(app).is_some_and(TextEdit::is_composing);
        match &self.step {
            Step::Idle => return (changed, false),
            Step::Asking(asked) => {
                if app.dictation.model.answers <= *asked {
                    return (changed, false);
                }
                let model = &app.dictation.model;
                if model.known == Some(DictationModel::Ready) {
                    self.open(&server);
                } else {
                    let note = if model.silent { Note::Failed } else { Note::Model };
                    self.rest();
                    self.say(Some(note), now);
                }
            }
            Step::Opening(answer) => {
                let opened = match answer.try_recv() {
                    Err(TryRecvError::Empty) => return (changed, false),
                    Ok(opened) => opened,
                    Err(TryRecvError::Disconnected) => Err(Trouble::Failed),
                };
                match opened {
                    Ok(microphone) => {
                        let rate = microphone.rate();
                        if let Some(take) = &mut self.take {
                            take.rate = rate;
                        }
                        (self.started, self.seconds) = (now, 0);
                        self.step = Step::Recording(Listening { microphone, cutter: SpeechCutter::new(rate), rest: vec![] });
                        return (true, true);
                    }
                    Err(trouble) => {
                        self.rest();
                        self.take = None;
                        let note = match trouble {
                            Trouble::Refused => Note::Denied,
                            Trouble::Absent => Note::Absent,
                            Trouble::Failed => Note::Failed,
                        };
                        self.say(Some(note), now);
                    }
                }
            }
            Step::Recording(listening) => {
                let elapsed = (now - self.started) * 1000.0;
                if listening.microphone.lost() || elapsed >= MAX_DICTATION_MS {
                    self.stop(app, Ending::Write, tx);
                    return (true, false);
                }
                let seconds = (elapsed / 1000.0) as u64;
                changed |= seconds != self.seconds;
                self.seconds = seconds;
                if !composing && let Some(take) = self.take.as_ref().filter(|take| take.news) {
                    let heard = heard_so_far(&take.segments);
                    self.write(app, &heard, tx);
                    changed = true;
                }
                return (changed, false);
            }
            Step::Closing(_, closes) => {
                if now < *closes {
                    return (changed, false);
                }
                self.close(&server);
                self.step = Step::Transcribing;
                return (self.transcribe(app, composing, &server, now, tx) | changed, false);
            }
            Step::Transcribing => return (self.transcribe(app, composing, &server, now, tx) | changed, false),
            Step::Forgotten(asked) => {
                if app.dictation.model.answers <= *asked {
                    return (changed, false);
                }
                let note = if app.dictation.model.silent { Note::Failed } else { Note::Model };
                self.rest();
                self.say(Some(note), now);
            }
        }
        (true, false)
    }

    fn open(&mut self, server: &Server) {
        send::warm(server.link.clone());
        self.step = Step::Opening(Microphone::open(server.waker.clone()));
    }

    /// Writes the words once they are all there. Whether what is shown changed.
    fn transcribe(&mut self, app: &mut Snowkite, composing: bool, server: &Server, now: f64, tx: &mut Tx) -> bool {
        let Some(take) = &mut self.take else {
            self.rest();
            return true;
        };
        let heard = match take.finish(server) {
            None => return false,
            Some(Ok(_)) if composing => return false,
            Some(Ok(heard)) => heard,
            Some(Err(Note::Model)) => {
                let model = &mut app.dictation.model;
                model.known = None;
                self.step = Step::Forgotten(model.answers);
                model.ask(Ask::Read, server);
                return true;
            }
            Some(Err(note)) => {
                self.rest();
                self.say(Some(note), now);
                return true;
            }
        };
        self.write(app, &heard, tx);
        let sent = self.sending && !heard.is_empty();
        self.rest();
        if heard.is_empty() {
            self.say(Some(Note::Empty), now);
        }
        let after = self.take.take().map_or(0, |take| take.place.after.len());
        if !self.left {
            self.settle(app, sent, after, tx);
        }
        true
    }

    /// Sends the message, or gives the keyboard back to its field, the caret before the `after` last bytes.
    fn settle(&self, app: &mut Snowkite, sent: bool, after: usize, tx: &mut Tx) {
        let Some(field) = &self.field else { return };
        if sent {
            return (field.send)(app, tx);
        }
        let Some((typing, text)) = (field.edit)(app).map(|edit| (edit.focused, edit.text.clone())) else { return };
        let another = app.dictation.boxes.values().any(|one| matches!(one.step, Step::Recording(_)));
        if typing || another || tx.text_focused() {
            return;
        }
        (field.focus)(app, tx);
        (field.write)(app, &text, text.len().saturating_sub(after), tx);
    }
}

/// Changes the dictation of a field, which is out of `app` meanwhile.
fn with<T>(app: &mut Snowkite, id: &str, change: impl FnOnce(&mut One, &mut Snowkite) -> T) -> Option<T> {
    let mut one = app.dictation.boxes.remove(id)?;
    let done = change(&mut one, app);
    app.dictation.boxes.insert(id.to_owned(), one);
    Some(done)
}

/// Only the last note shows, whatever field it is for.
fn alone(app: &mut Snowkite, id: &str) {
    if app.dictation.boxes.get(id).is_some_and(|one| one.note.is_some()) {
        app.dictation.boxes.iter_mut().filter(|(other, one)| *other != id && one.note.is_some()).for_each(|(_, one)| one.hide());
    }
}

fn start(app: &mut Snowkite, field: &Field, tx: &mut Tx) {
    if busy(app, &field.id) {
        return;
    }
    let server = Server::of(app);
    let (text, caret, focused) =
        (field.edit)(app).map_or((String::new(), 0, false), |edit| (edit.text.clone(), if edit.focused { edit.focus } else { edit.text.len() }, edit.focused));
    let one = app.dictation.boxes.entry(field.id.clone()).or_default();
    one.field = Some(field.clone());
    one.window = tx.window_key().map(str::to_owned);
    one.left = false;
    one.say(None, 0.0);
    one.wave.borrow_mut().clear();
    one.take = Some(Take { segments: vec![], hearing: vec![], rate: 0, place: Written::open(&text, caret), news: false });
    let model = &mut app.dictation.model;
    if model.known == Some(DictationModel::Ready) {
        one.open(&server);
    } else {
        one.step = Step::Asking(model.answers);
        model.ask(Ask::Read, &server);
    }
    if !focused {
        (field.focus)(app, tx);
        // where it will write: a field that takes the keyboard may put its caret elsewhere
        (field.write)(app, &text, caret, tx);
    }
    tx.request_poll();
}

fn stop(app: &mut Snowkite, id: &str, ending: Ending, tx: &mut Tx) {
    with(app, id, |one, app| one.stop(app, ending, tx));
    alone(app, id);
}

/// Gives up the dictation of this field, if there is one.
pub fn cancel(app: &mut Snowkite, id: &str, tx: &mut Tx) -> bool {
    let was = busy(app, id);
    if was {
        stop(app, id, Ending::Cancel, tx);
    }
    was
}

/// What the field holds is asked to go: while it is dictated to, it does once the words are written. Whether it waits.
pub fn sends_later(app: &mut Snowkite, id: &str, tx: &mut Tx) -> bool {
    let was = busy(app, id);
    if was {
        stop(app, id, Ending::Send, tx);
    }
    was
}

/// Sends again what could not be transcribed. Nothing was said yet: it starts.
fn retry(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(one) = app.dictation.boxes.get_mut(id).filter(|one| one.idle()) else { return };
    match &mut one.take {
        Some(take) if !take.segments.is_empty() => {
            take.hear();
            take.hearing.clear();
            one.window = tx.window_key().map(str::to_owned);
            one.left = false;
            one.say(None, 0.0);
            one.step = Step::Transcribing;
            tx.request_poll();
        }
        _ => {
            if let Some(field) = one.field.clone() {
                start(app, &field, tx);
            }
        }
    }
}

/// Takes back what was cancelled, at the end of what is typed now.
fn recover(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    with(app, id, |one, app| {
        let text = one.edit(app).map(|edit| edit.text.clone()).unwrap_or_default();
        if let Some(take) = &mut one.take {
            take.place = Written::open(&text, text.len());
        }
    });
    retry(app, id, tx);
}

/// Installs the model, or gives it up.
fn install(app: &mut Snowkite, ask: Ask, tx: &mut Tx) {
    let server = Server::of(app);
    app.dictation.model.ask(ask, &server);
    tx.request_poll();
}

/// The button of the microphone goes down or up, by the mouse.
fn pressing(app: &mut Snowkite, field: &Field, down: bool, tx: &mut Tx) {
    // from the keyboard it is a click: `pressed`
    if down && tx.by_keys() {
        return;
    }
    let now = tx.clock();
    if down {
        start(app, field, tx);
    }
    let Some(one) = app.dictation.boxes.get_mut(&field.id) else { return };
    let was = std::mem::replace(&mut one.down, down);
    if down {
        one.pressed = Some(now);
        return;
    }
    if was {
        one.released = Some(now);
    }
    if one.pressed.take().is_some_and(|pressed| (now - pressed) * 1000.0 > HOLD_MS) {
        stop(app, &field.id, Ending::Write, tx);
    }
}

/// Enter, the space bar or a screen reader. The end of a press that `pressing` told comes here too.
fn pressed(app: &mut Snowkite, field: &Field, tx: &mut Tx) {
    if app.dictation.boxes.get(&field.id).is_none_or(|one| !one.down && one.released != Some(tx.clock())) {
        start(app, field, tx);
    }
}

/// The field left the screen: what was said is still written, in what it keeps.
fn left(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let placed = &mut app.dictation.placed;
    if let Some(at) = placed.iter().position(|one| one.is(id, tx)) {
        placed.remove(at);
    }
    // it is still in another place of this window
    if placed.iter().any(|one| one.is(id, tx)) {
        return;
    }
    // shown in another window meanwhile
    if app.dictation.boxes.get(id).is_some_and(|one| one.window.as_deref() == tx.window_key()) {
        leave(app, id, tx);
    }
}

fn leave(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if let Some(one) = app.dictation.boxes.get_mut(id).filter(|one| one.note != Some(Note::Failed)) {
        one.hide();
    }
    out_of_sight(app, id, tx);
}

/// Nothing goes on listening where it is not seen. What was said above the field still is once it is back.
fn out_of_sight(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    with(app, id, |one, app| {
        (one.left, one.down) = (true, false);
        one.stop(app, Ending::Write, tx);
        if matches!(one.step, Step::Closing(..)) {
            // now: with its window closed, there may be none left to do it in a moment
            one.poll(app, tx.clock(), tx);
        }
    });
}

/// The place of a field was laid out, with a width or none.
fn laid(app: &mut Snowkite, id: &str, on: bool, tx: &mut Tx) {
    match app.dictation.placed.iter_mut().find(|one| one.is(id, tx) && one.laid != on) {
        Some(one) => one.laid = on,
        None => return tx.live_only(),
    }
    tx.request_poll();
}

/// Follows which fields of this window can be seen.
fn look(app: &mut Snowkite, tx: &mut Tx) {
    let ui = app.state.desk.ui();
    let covered = tx.window_key().is_none_or(|key| key == MAIN) && (ui.settings_open || ui.sessions_covered());
    let mut moved = vec![];
    for one in app.dictation.placed.iter_mut().filter(|one| one.window.as_deref() == tx.window_key()) {
        let seen = one.laid && !covered;
        if std::mem::replace(&mut one.seen, seen) != seen {
            moved.push((one.field.id.clone(), seen));
        }
    }
    for (id, seen) in moved {
        if !seen {
            out_of_sight(app, &id, tx);
        } else if let Some(one) = app.dictation.boxes.get_mut(&id) {
            one.left = false;
        }
    }
}

/// The field is on the screen again: its keys are for it, and its words may still be on their way.
fn back(app: &mut Snowkite, field: &Field, tx: &mut Tx) {
    let (id, window) = (field.id.as_str(), tx.window_key().map(str::to_owned));
    let twice = app.dictation.placed.iter().any(|one| one.is(id, tx));
    app.dictation.placed.push(Placed { window: window.clone(), field: field.clone(), laid: true, seen: true });
    // another place takes it: it left the first one, which may not have said so yet
    if app.dictation.boxes.get(id).is_some_and(|one| !one.left && (twice || one.window != window)) {
        leave(app, id, tx);
    }
    if let Some(one) = app.dictation.boxes.get_mut(id) {
        one.window = window;
        one.left = false;
        tx.request_poll();
    }
}

/// A window closed: what it showed is not told that it left. The main one opens again with what it showed, nothing
/// mounted a second time: its fields are kept, out of sight.
pub fn window_closed(app: &mut Snowkite, tx: &mut Tx) {
    let there: Vec<String> = app.dictation.boxes.iter().filter(|(_, one)| one.window.as_deref() == tx.window_key()).map(|(id, _)| id.clone()).collect();
    if tx.window_key().is_none_or(|key| key == MAIN) {
        app.dictation.placed.iter_mut().filter(|one| one.window.as_deref() == tx.window_key()).for_each(|one| one.seen = false);
        there.iter().for_each(|id| leave(app, id, tx));
    } else {
        app.dictation.placed.retain(|one| one.window.as_deref() != tx.window_key());
        there.iter().for_each(|id| left(app, id, tx));
    }
}

/// The button of a field, and what takes its place while it listens.
pub fn control(app: &Snowkite, field: &Field) -> El {
    view::control(app, field)
}

/// The shortcut (`toggleDictation`): stops the dictation that runs, else starts one in the field that has the keyboard,
/// the question of this session, then its box; with no session, in the new one. Whether it did anything.
pub fn toggle(app: &mut Snowkite, session: Option<&str>, tx: &mut Tx) -> bool {
    let running = app.dictation.boxes.iter().find(|(_, one)| matches!(one.step, Step::Recording(_))).map(|(id, _)| id.clone());
    if let Some(id) = running {
        stop(app, &id, Ending::Write, tx);
        return true;
    }
    if !Recorder::supported() {
        return false;
    }
    let question = session.and_then(|id| questions::answer(app, id)).map(|field| field.id);
    let own = session.unwrap_or(LAUNCHER_DRAFT);
    let here = || app.dictation.placed.iter().filter(|one| one.seen && one.window.as_deref() == tx.window_key() && !busy(app, &one.field.id)).map(|one| &one.field);
    let typed_in = |field: &&Field| (field.edit)(app).is_some_and(|edit| edit.focused) || tx.focus_within(&field.form);
    let found = here().find(typed_in).or_else(|| here().find(|field| Some(&field.id) == question.as_ref())).or_else(|| here().find(|field| field.id == own));
    let Some(field) = found.cloned() else { return false };
    start(app, &field, tx);
    true
}

/// The keys of a dictation, before any field reads them: Enter writes, Mod+Enter sends, Escape cancels. Not those typed
/// elsewhere, nor on a button.
pub fn capture(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let (escape, mods) = (event.key == Key::Escape, event.mods);
    if !(escape || event.key == Key::Enter) || mods.shift || mods.alt || keys::dialog_in(app, tx.window_key()) {
        return false;
    }
    let nowhere = tx.focused_path().is_none();
    let on = |(id, one): (&String, &One)| {
        let here = !one.idle() && one.window.as_deref() == tx.window_key() && !one.left;
        let field = one.edit(app).is_some_and(|edit| edit.focused);
        // Escape on a button of the capsule is for the capsule
        (here && (nowhere || field || escape && tx.focus_within(&view::frame_key(id)))).then(|| (one.transcribing(), id.clone()))
    };
    // the one that listens, before one that only waits for its words
    let Some((transcribing, id)) = app.dictation.boxes.iter().filter_map(on).min() else { return false };
    if tx.key_repeat() {
        return true;
    }
    let ending = match () {
        () if escape => Ending::Cancel,
        () if mods.cmd || mods.ctrl || transcribing => Ending::Send,
        () => Ending::Write,
    };
    // nothing is said yet: Enter waits for it
    if escape || app.dictation.boxes.get(&id).is_some_and(|one| !one.starting()) {
        stop(app, &id, ending, tx);
    }
    true
}

impl Place for Dictation {
    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        look(app, tx);
        let server = Server::of(app);
        let mut changed = app.dictation.model.poll(&server);
        let ids: Vec<String> = app.dictation.boxes.iter().filter(|(_, one)| one.left || one.window.as_deref() == tx.window_key()).map(|(id, _)| id.clone()).collect();
        for id in ids {
            let noted = app.dictation.boxes.get(&id).and_then(|one| one.note);
            let (moved, opened) = with(app, &id, |one, app| one.poll(app, now, tx)).unwrap_or_default();
            changed |= moved;
            if opened {
                // one microphone at a time: the other writes what it heard
                let others: Vec<String> =
                    app.dictation.boxes.iter().filter(|(other, one)| **other != id && matches!(one.step, Step::Recording(_))).map(|(id, _)| id.clone()).collect();
                others.iter().for_each(|other| stop(app, other, Ending::Write, tx));
            }
            let Some(one) = app.dictation.boxes.get(&id) else { continue };
            if !one.idle() || one.pressed.is_some() {
                tx.wake_after(LOOK);
            } else if let Some(ends) = one.note_ends {
                tx.wake_at(ends);
            }
            if one.note.is_some() && one.note != noted {
                alone(app, &id);
            }
        }
        changed
    }
}

impl Panel for Dictation {
    /// The button of the message box with this id, and what takes its place while it listens.
    fn of(app: &Snowkite, id: &str, _: &mut Cx<Snowkite>) -> El {
        control(app, &message(id))
    }
}

/// What dictation has to say above a field.
pub fn note(app: &Snowkite, field: &Field) -> El {
    view::note(app, field, false)
}

/// The same, under a field that is a line among others.
pub fn note_under(app: &Snowkite, field: &Field) -> El {
    view::note(app, field, true)
}

/// Whether it says something of the field with this id: what else is said there makes room.
pub fn noted(app: &Snowkite, id: &str) -> bool {
    app.dictation.boxes.get(id).is_some_and(|one| one.note.is_some())
}

/// Whether the field with this id is being dictated to: its other tools make room.
pub fn busy(app: &Snowkite, id: &str) -> bool {
    app.dictation.boxes.get(id).is_some_and(|one| !one.idle())
}
