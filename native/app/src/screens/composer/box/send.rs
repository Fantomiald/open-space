//! What Enter does with the box, and what was sent until it is known to have arrived.
//!
//! The link takes a message and may lose it: the connection drops before it leaves, or the server refuses it. What was
//! sent is held until its session shows it, and comes back to the box when it will not. One that comes back and had
//! arrived after all leaves the box again, unless the user changed it since. What is held is also remembered: a window
//! that quits in between puts it back at the next start.

use std::time::{Duration, Instant};

use rune::Tx;
use serde_json::{Value, json};
use snowkite_core::help::images::MAX_IMAGES;
use snowkite_core::protocol::{ClientMessage, Secret, SendWhen, Session, SessionState};
use snowkite_core::rules::js;
use snowkite_core::rules::machines::machine_of;
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::state::Kind;
use snowkite_core::state::desk::{PanelView, ToastKind};
use snowkite_core::state::list::labels::is_running;
use snowkite_core::state::thread::commands::{OwnCommand, Tuning, aside_question, native_view, own_command, tuning};
use snowkite_core::state::thread::quotes::with_quotes;
use snowkite_core::words::t;

use super::files::{File, MAX_FILES};
use super::{commands, keep, open, say, say_removed, session, write};
use crate::Snowkite;
use crate::screens::shared::marks::can;

/// How long a message is held with the server there: more than the 45 s after which the link leaves one that is silent.
const HELD: Duration = Duration::from_secs(60);
/// An error said this long after a message may be about it.
const REFUSED: Duration = Duration::from_secs(10);
/// The key what is held is remembered under.
const KEY: &str = "box-sent";
/// How often what is held is looked at.
const LOOK: Duration = Duration::from_millis(250);

pub(super) struct Sent {
    pub session: String,
    text: String,
    files: Vec<File>,
    /// how many of the same the session shows before it: those already there, and those still on their way
    alike: usize,
    at: Instant,
    /// it is in the box again, with these files
    back: Option<Vec<u64>>,
}

#[cfg(test)]
impl Sent {
    pub fn age(&mut self, by: Duration) {
        self.at = self.at.checked_sub(by).expect("a time after the start of the computer");
    }
}

/// What the text of a box asks for.
#[derive(Debug, PartialEq)]
pub(super) enum Ask {
    Shell(String),
    /// empty: "/btw" alone, which asks nothing yet
    Aside(String),
    Message,
}

pub(super) fn ask(app: &Snowkite, session: &Session, text: &str) -> Ask {
    if let Some(command) = shell(app, session, text) {
        return Ask::Shell(command.to_owned());
    }
    match aside_question(text).filter(|_| provider_can(session.provider.as_deref(), Capability::Aside)) {
        Some(question) => Ask::Aside(question.to_owned()),
        None => Ask::Message,
    }
}

/// "!command": run in the session's folder at once, without Claude. A linked phone has no shell: "!" is only text there.
pub(super) fn shell<'a>(app: &Snowkite, session: &Session, text: &'a str) -> Option<&'a str> {
    text.strip_prefix('!').filter(|_| can(&app.state.store, "shell", session.machine.as_deref())).map(js::trim)
}

/// Whether there is something to send, all of it there.
pub(super) fn ready(app: &Snowkite, session: &Session) -> bool {
    let Some(draft) = app.message_box.drafts.get(&session.id) else { return false };
    match shell(app, session, &draft.edit.text) {
        Some(command) => !command.is_empty(),
        None => (!js::trim(&draft.edit.text).is_empty() || !app.state.thread.quotes.of(&session.id).is_empty() || !draft.files.is_empty()) && !draft.files.preparing(),
    }
}

/// One of Snowkite's own commands, in a box without files.
pub(super) fn own(app: &Snowkite, session: &Session) -> Option<OwnCommand> {
    let draft = app.message_box.drafts.get(&session.id).filter(|draft| draft.files.is_empty())?;
    own_command(&draft.edit.text, session.provider.as_deref())
}

/// Sends `message` as the user asks it; false, and the reason said, when it cannot leave.
pub(super) fn tell(app: &mut Snowkite, message: &ClientMessage, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(message))
}

pub(super) fn chooses(app: &Snowkite, session: &Session) -> bool {
    let working = matches!(session.state, SessionState::Work | SessionState::Perm) && is_running(session);
    working && ready(app, session) && own(app, session).is_none() && ask(app, session, app.message_box.text(&session.id)) == Ask::Message
}

pub(super) fn steers(app: &Snowkite, session: &Session) -> bool {
    session.steers && !app.message_box.text(&session.id).trim_start().starts_with('/')
}

pub(super) fn submit(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let when = session(app, id).filter(|session| busy(session)).map(|_| SendWhen::Steer);
    deliver(app, id, when, tx);
}

pub(super) fn cut_in(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    deliver(app, id, Some(SendWhen::Cut), tx);
}

fn deliver(app: &mut Snowkite, id: &str, when: Option<SendWhen>, tx: &mut Tx) {
    let Some(session) = session(app, id).filter(|session| ready(app, session)).cloned() else { return };
    let text = app.message_box.text(id).to_owned();
    let provider = session.provider.as_deref();
    let bare = app.message_box.drafts.get(id).is_some_and(|draft| draft.files.is_empty());
    let session_id = id.to_owned();
    let words = js::trim(&text).to_owned();
    let before = alike(app, id, &words);
    let asked = ask(app, &session, &text);
    // these show in the session as a message does: they are held the same way
    let held = asked != Ask::Message;
    let done = match asked {
        Ask::Shell(command) => tell(app, &ClientMessage::Shell { session_id, command: Secret(command) }, tx),
        Ask::Aside(question) => !question.is_empty() && tell(app, &ClientMessage::Aside { session_id, question, follow: None }, tx),
        Ask::Message => {
            if let Some(view) = native_view(&text, provider).filter(|_| bare) {
                // Snowkite's own view of it, in place of Claude Code's line of text
                app.act(tx, |desk| desk.set_panel(id, PanelView::Inspect(view)));
                true
            } else if let Some(own) = own(app, &session) {
                commands::run(app, own.name, &own.argument, Some(id), tx)
            } else if !provider_can(provider, Capability::Effort) && js::trim(&text).split(js::is_space).next() == Some("/effort") {
                say(app, id, t().composer.composer.claude_only, tx);
                return;
            } else if let Some(tuned) = tuning(&text, provider).filter(|_| bare) {
                tell(app, &tune(session_id, tuned), tx)
            } else {
                let text = with_quotes(js::trim(&text), app.state.thread.quotes.of(id), false, &app.message_box.pictures(id));
                send(app, &session, &text, when, tx);
                return;
            }
        }
    };
    if done {
        if held {
            hold(app, id, words, vec![], before, tx);
        }
        app.message_box.clear(id);
        keep(app, id, tx);
    }
}

fn tune(session_id: String, tuned: Tuning) -> ClientMessage {
    let (model, effort) = match tuned {
        Tuning::Model(model) => (Some(model), None),
        // "" : the model's own
        Tuning::Effort(effort) => (None, Some(effort.unwrap_or_else(|| "".into()))),
    };
    ClientMessage::Tune { session_id, model, effort, ultracode: None, fast_mode: None, permission_mode: None, options: None }
}

/// A message, with the files of the box. They stay when it could not leave.
fn send(app: &mut Snowkite, session: &Session, text: &str, when: Option<SendWhen>, tx: &mut Tx) {
    let id = &session.id;
    let (images, files) = app.message_box.draft(id).files.sent();
    // files that came back may be more than a message takes: the server would drop it without a word
    let too_many = &t().composer.attachments;
    let too_many = [(images.len() > MAX_IMAGES).then(|| (too_many.too_many)(MAX_IMAGES as f64)), (files.len() > MAX_FILES).then(|| (too_many.too_many_files)(MAX_FILES as f64))];
    if too_many.iter().any(Option::is_some) {
        for words in too_many.iter().flatten() {
            app.act(tx, |desk| desk.toast(ToastKind::Error, words));
        }
        return;
    }
    let some = |empty: bool| (!empty).then_some(());
    let message = ClientMessage::Send {
        session_id: id.clone(),
        text: text.to_owned(),
        images: some(images.is_empty()).map(|()| images),
        files: some(files.is_empty()).map(|()| files),
        when,
    };
    let alike = alike(app, id, text);
    if !tell(app, &message, tx) {
        return;
    }
    let files = app.message_box.draft(id).files.take();
    // remembered as sent before it is no draft any more
    hold(app, id, text.to_owned(), files, alike, tx);
    app.message_box.clear(id);
    keep(app, id, tx);
    let ((), effects) = app.state.edit(|state, effects| state.thread.quotes.clear(id, effects));
    app.apply(effects, tx);
}

/// Sends the words of the box of `id` from elsewhere than its window, as they are and alone: its files stay in it. False
/// when they could not leave, and the reason is said.
pub fn reply(app: &mut Snowkite, id: &str, words: &str, tx: &mut Tx) -> bool {
    let alike = alike(app, id, words);
    let message = ClientMessage::Send { session_id: id.to_owned(), text: words.to_owned(), images: None, files: None, when: None };
    let sent = tell(app, &message, tx);
    if sent {
        hold(app, id, words.to_owned(), vec![], alike, tx);
        app.message_box.clear(id);
        keep(app, id, tx);
    }
    sent
}

fn hold(app: &mut Snowkite, id: &str, text: String, files: Vec<File>, alike: usize, tx: &mut Tx) {
    // what had come back to this box left with it: only the new one is still to show
    app.message_box.sent.retain(|one| one.session != id || one.back.is_none());
    app.message_box.sent.push(Sent { session: id.to_owned(), text, files, alike, at: Instant::now(), back: None });
    remember(app, tx);
    tx.wake_after(LOOK);
}

/// The same words of the user that this session shows, or is still to show: those back in the box are not on their way.
fn alike(app: &Snowkite, id: &str, text: &str) -> usize {
    shown(app, id, text) + app.message_box.sent.iter().filter(|one| one.session == id && one.text == text && one.back.is_none()).count()
}

/// How often the user's words show in this session: in its queue, its conversation, or aside.
fn shown(app: &Snowkite, id: &str, text: &str) -> usize {
    let command = text.strip_prefix('!').map(js::trim);
    let queued = session(app, id).and_then(|session| session.queued.as_ref()).into_iter().flatten().filter(|message| message.text == text).count();
    let said = app.state.items(id).iter().filter(|item| match &item.kind {
        Kind::User { text: said, .. } => said == text,
        Kind::Shell(shell) => Some(shell.command.as_str()) == command,
        _ => false,
    });
    let asides = aside_question(text).zip(app.state.store.aside(id)).map_or(0, |(question, aside)| {
        let earlier = aside.earlier.iter().flatten().filter(|one| one.question == question).count();
        earlier + usize::from(aside.question == question)
    });
    queued + said.count() + asides
}

/// What is remembered of a message.
fn kept(app: &Snowkite, one: &Sent) -> Value {
    let files: Vec<Value> = match &one.back {
        None => one.files.iter().map(File::kept).collect(),
        Some(numbers) => app.message_box.drafts.get(&one.session).map(|draft| draft.files.kept(numbers)).unwrap_or_default(),
    };
    // "back": its words are in the draft again
    json!({ "session": one.session, "text": one.text, "files": files, "alike": one.alike, "back": one.back.is_some() })
}

/// Writes what is held, for a window that quits before it is known to have arrived.
fn remember(app: &mut Snowkite, tx: &mut Tx) {
    // what the last window left is not written over before it was read
    read(app);
    let held = app.message_box.sent.iter().map(|one| kept(app, one));
    let value = held.chain(app.message_box.waiting.iter().flatten().cloned()).collect();
    app.act(tx, |desk| desk.keep(KEY, value));
}

/// What was held when the window last quit, read the first time it is needed.
fn read(app: &mut Snowkite) -> &mut Vec<Value> {
    let kept = &app.state.desk;
    app.message_box.waiting.get_or_insert_with(|| kept.kept(KEY).and_then(Value::as_array).cloned().unwrap_or_default())
}

/// The sessions changed: puts back what was held when the window quit, or when its machine went away, once its session
/// is there. What was held for one that was removed is said.
pub(super) fn restore(app: &mut Snowkite, tx: &mut Tx) {
    let (sent, left): (Vec<_>, _) = std::mem::take(&mut app.message_box.sent).into_iter().partition(|one| session(app, &one.session).is_some());
    app.message_box.sent = sent;
    let mut waiting = std::mem::take(read(app));
    for one in left {
        waiting.push(kept(app, &one));
        // the files in the box wait with it: they are put back once, unless the user changed its words
        if let (Some(files), Some(draft)) = (&one.back, app.message_box.drafts.get_mut(&one.session))
            && after(&draft.edit.text, &one.text).is_some()
        {
            draft.files.remove(files);
        }
    }
    if waiting.is_empty() {
        return;
    }
    let (mut later, mut gone) = (vec![], false);
    // the last one first: each goes before the others
    for one in waiting.into_iter().rev() {
        let (Some(id), Some(text)) = (one["session"].as_str(), one["text"].as_str()) else { continue };
        if session(app, id).is_none() {
            // that of a machine not heard from yet is waited for
            if machine_of(id).is_some() {
                later.insert(0, one);
            } else {
                // a command may have been done without a word
                gone |= !text.starts_with('/');
            }
            continue;
        }
        open(app, id);
        if one["back"] != true {
            put_before(app, id, text, tx);
        } else if after(app.message_box.text(id), text).is_none() {
            continue;
        }
        let waker = app.waker.clone();
        let back = app.message_box.draft(id).files.restore(one["files"].as_array().cloned().unwrap_or_default(), waker);
        let alike = one["alike"].as_u64().unwrap_or_default() as usize;
        app.message_box.sent.insert(0, Sent { session: id.to_owned(), text: text.to_owned(), files: vec![], alike, at: Instant::now(), back: Some(back) });
    }
    app.message_box.waiting = Some(later);
    remember(app, tx);
    if gone {
        say_removed(app, tx);
    }
    tx.wake_after(LOOK);
}

/// What follows `words` in a box they were put back in; none when the user changed them.
fn after<'a>(typed: &'a str, words: &str) -> Option<&'a str> {
    let rest = typed.strip_prefix(words)?;
    if rest.is_empty() { Some(rest) } else { rest.strip_prefix('\n') }
}

/// Puts words before those typed in a box, where the caret and a character being made stay as they are.
pub(super) fn put_before(app: &mut Snowkite, id: &str, words: &str, tx: &mut Tx) {
    let edit = &mut app.message_box.draft(id).edit;
    if js::trim(&edit.text).is_empty() && !edit.is_composing() {
        write(app, id, words, tx);
        return;
    }
    let (anchor, focus) = (edit.anchor, edit.focus);
    edit.set_selection(0, 0);
    edit.insert(&format!("{words}\n"));
    let moved = words.len() + 1;
    edit.set_selection(anchor + moved, focus + moved);
    keep(app, id, tx);
}

/// Puts what may be lost back in its box, before what was typed since: all that is held when the server is gone.
pub(super) fn give_back(app: &mut Snowkite, since: Option<Duration>, tx: &mut Tx) {
    settle(app, tx);
    back(app, since, tx);
}

fn back(app: &mut Snowkite, since: Option<Duration>, tx: &mut Tx) {
    let mut sent = std::mem::take(&mut app.message_box.sent);
    for one in sent.iter_mut().rev().filter(|one| since.is_none_or(|since| one.at.elapsed() < since)) {
        put_back(app, one, tx);
    }
    app.message_box.sent = sent;
    remember(app, tx);
}

/// Puts what was sent in its box again, with its files, unless it is there already.
fn put_back(app: &mut Snowkite, one: &mut Sent, tx: &mut Tx) {
    if one.back.is_some() {
        return;
    }
    one.at = Instant::now();
    put_before(app, &one.session, &one.text, tx);
    let files = std::mem::take(&mut one.files);
    one.back = Some(files.iter().map(File::number).collect());
    app.message_box.draft(&one.session).files.put_back(files);
}

/// What a machine never got, as this computer's server says: in the box of its session once that one is there, before what
/// was typed since. What this window sent and holds itself comes back with its files, and once.
pub(super) fn take_back(app: &mut Snowkite, tx: &mut Tx) {
    let ids: Vec<String> = app.state.desk.ui().returned.keys().filter(|id| session(app, id).is_some()).cloned().collect();
    for id in ids {
        let Some(returned) = app.act(tx, |desk| desk.take_back(&id)) else { continue };
        open(app, &id);
        let mut rest = format!("\n{returned}\n");
        let mut sent = std::mem::take(&mut app.message_box.sent);
        let mut lost = vec![];
        for (at, one) in sent.iter().enumerate().filter(|(_, one)| one.session == id) {
            if let Some(found) = rest.find(&format!("\n{}\n", one.text)) {
                rest.replace_range(found..=found + one.text.len(), "");
                lost.push(at);
            }
        }
        let rest = rest.strip_prefix('\n').and_then(|rest| rest.strip_suffix('\n')).unwrap_or_default();
        if !rest.is_empty() {
            put_before(app, &id, rest, tx);
        }
        for at in lost.into_iter().rev() {
            put_back(app, &mut sent[at], tx);
        }
        app.message_box.sent = sent;
        remember(app, tx);
    }
}

/// The server is back, and is about to tell what it has: what was sent is held anew.
pub(super) fn again(app: &mut Snowkite) {
    for one in &mut app.message_box.sent {
        one.at = Instant::now();
    }
}

/// The server refuses what it cannot do with an error, which does not say of what.
pub(super) fn heard(app: &mut Snowkite, message: &str, tx: &mut Tx) {
    if app.message_box.sent.is_empty() || !message.starts_with(r#"{""#) || !message.contains(r#""toast""#) {
        return;
    }
    let refused = serde_json::from_str::<Value>(message).is_ok_and(|said| said["t"] == "toast" && said["kind"] == "error");
    if refused {
        give_back(app, Some(REFUSED), tx);
    }
}

/// Lets go of what arrived; true when a box changed.
fn settle(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let (mut changed, mut lost) = (false, false);
    let before = app.message_box.sent.len();
    for one in std::mem::take(&mut app.message_box.sent) {
        // the conversation is read again after a start, or when its session is opened again
        let read = !app.state.gone() && app.state.store.log(&one.session).is_some();
        if shown(app, &one.session, &one.text) > one.alike {
            changed |= one.back.is_some_and(|files| take_out(app, &one.session, &one.text, &files, tx));
        } else if !read || one.at.elapsed() < HELD {
            app.message_box.sent.push(one);
        } else if one.back.is_none() && !one.text.starts_with('/') {
            // every message shows in its session, but a command may clear it
            lost = true;
            app.message_box.sent.push(one);
        }
    }
    if app.message_box.sent.len() != before {
        remember(app, tx);
    }
    if lost {
        back(app, None, tx);
    }
    changed | lost
}

/// Takes out of a box what was put back in it and had arrived, unless the user changed it.
fn take_out(app: &mut Snowkite, id: &str, words: &str, files: &[u64], tx: &mut Tx) -> bool {
    let draft = app.message_box.draft(id);
    let Some(rest) = after(&draft.edit.text, words) else { return false };
    let cut = draft.edit.text.len() - rest.len();
    let (anchor, focus) = (draft.edit.anchor.saturating_sub(cut), draft.edit.focus.saturating_sub(cut));
    draft.edit.set_selection(0, cut);
    draft.edit.insert("");
    draft.edit.set_selection(anchor, focus);
    draft.files.remove(files);
    keep(app, id, tx);
    true
}

pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    if app.message_box.sent.is_empty() {
        return false;
    }
    let changed = settle(app, tx);
    if app.message_box.sent.iter().any(|one| one.at.elapsed() < HELD) {
        tx.wake_after(LOOK);
    }
    changed
}

/// Starting, at work, or waiting for an answer: a message waits for the end of the turn.
pub(super) fn busy(session: &Session) -> bool {
    matches!(session.state, SessionState::Starting | SessionState::Work | SessionState::Perm)
}
