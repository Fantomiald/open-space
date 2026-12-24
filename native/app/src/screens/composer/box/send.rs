//! What Enter does with the box, and what was sent until it is known to have arrived.
//!
//! The link takes a message and may lose it: the connection drops before it leaves, or the server refuses it. What was
//! sent is held until its session shows it, and comes back to the box when it will not. One that comes back and had
//! arrived after all leaves the box again, unless the user changed it since.

use std::time::{Duration, Instant};

use atrium_core::protocol::{ClientMessage, Secret, Session, SessionState};
use atrium_core::rules::js;
use atrium_core::rules::providers::{Capability, provider_can};
use atrium_core::state::Kind;
use atrium_core::state::desk::PanelView;
use atrium_core::state::thread::commands::{OwnCommand, Tuning, aside_question, native_view, own_command, tuning};
use atrium_core::words::t;
use rune::Tx;

use super::files::File;
use super::{commands, keep, say, session, write};
use crate::Atrium;
use crate::screens::shared::marks::can;

/// How long a message is held with the server there: refused, it would be said by then.
const HELD: Duration = Duration::from_secs(10);
/// How often what is held is looked at.
const LOOK: Duration = Duration::from_millis(250);

pub(super) struct Sent {
    pub session: String,
    text: String,
    files: Vec<File>,
    /// how many messages of the session said the same before it
    alike: usize,
    at: Instant,
    /// it is in the box again
    back: bool,
}

/// What the text of a box asks for.
#[derive(Debug, PartialEq)]
pub(super) enum Ask {
    Shell(String),
    /// empty: "/btw" alone, which asks nothing yet
    Aside(String),
    Message,
}

pub(super) fn ask(app: &Atrium, session: &Session, text: &str) -> Ask {
    if let Some(command) = shell(app, session, text) {
        return Ask::Shell(command.to_owned());
    }
    match aside_question(text).filter(|_| provider_can(session.provider.as_deref(), Capability::Aside)) {
        Some(question) => Ask::Aside(question.to_owned()),
        None => Ask::Message,
    }
}

/// "!command": run in the session's folder at once, without Claude. A linked phone has no shell: "!" is only text there.
pub(super) fn shell<'a>(app: &Atrium, session: &Session, text: &'a str) -> Option<&'a str> {
    text.strip_prefix('!').filter(|_| can(&app.state.store, "shell", session.machine.as_deref())).map(js::trim)
}

/// Whether there is something to send, all of it there.
pub(super) fn ready(app: &Atrium, session: &Session) -> bool {
    let Some(draft) = app.message_box.drafts.get(&session.id) else { return false };
    match shell(app, session, &draft.edit.text) {
        Some(command) => !command.is_empty(),
        None => (!js::trim(&draft.edit.text).is_empty() || !draft.files.is_empty()) && !draft.files.preparing(),
    }
}

/// One of Atrium's own commands, in a box without files.
pub(super) fn own(app: &Atrium, session: &Session) -> Option<OwnCommand> {
    let draft = app.message_box.drafts.get(&session.id).filter(|draft| draft.files.is_empty())?;
    own_command(&draft.edit.text, session.provider.as_deref())
}

/// Sends `message` as the user asks it; false, and the reason said, when it cannot leave.
pub(super) fn tell(app: &mut Atrium, message: &ClientMessage, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(message))
}

pub(super) fn submit(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let Some(session) = session(app, id).filter(|session| ready(app, session)).cloned() else { return };
    let text = app.message_box.text(id).to_owned();
    let provider = session.provider.as_deref();
    let bare = app.message_box.drafts.get(id).is_some_and(|draft| draft.files.is_empty());
    let session_id = id.to_owned();
    let done = match ask(app, &session, &text) {
        Ask::Shell(command) => tell(app, &ClientMessage::Shell { session_id, command: Secret(command) }, tx),
        Ask::Aside(question) => !question.is_empty() && tell(app, &ClientMessage::Aside { session_id, question, follow: None }, tx),
        Ask::Message => {
            if let Some(view) = native_view(&text, provider).filter(|_| bare) {
                // Atrium's own view of it, in place of Claude Code's line of text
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
                send(app, &session, js::trim(&text), tx);
                return;
            }
        }
    };
    if done {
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
fn send(app: &mut Atrium, session: &Session, text: &str, tx: &mut Tx) {
    let id = &session.id;
    let (images, files) = app.message_box.draft(id).files.sent();
    let some = |empty: bool| (!empty).then_some(());
    let message =
        ClientMessage::Send { session_id: id.clone(), text: text.to_owned(), images: some(images.is_empty()).map(|()| images), files: some(files.is_empty()).map(|()| files) };
    let alike = alike(app, id, text);
    if !tell(app, &message, tx) {
        return;
    }
    let files = app.message_box.draft(id).files.take();
    app.message_box.clear(id);
    app.message_box.sent.push(Sent { session: id.clone(), text: text.to_owned(), files, alike, at: Instant::now(), back: false });
    keep(app, id, tx);
    tx.wake_after(LOOK);
}

/// The messages of the user this session shows with these words, in its queue or its conversation.
fn alike(app: &Atrium, id: &str, text: &str) -> usize {
    let queued = session(app, id).and_then(|session| session.queued.as_ref()).into_iter().flatten().filter(|message| message.text == text).count();
    queued + app.state.items(id).iter().filter(|item| matches!(&item.kind, Kind::User { text: said, .. } if said == text)).count()
}

/// Puts what may be lost back in its box, before what was typed since.
pub(super) fn give_back(app: &mut Atrium, tx: &mut Tx) {
    settle(app, tx);
    let mut sent = std::mem::take(&mut app.message_box.sent);
    for one in sent.iter_mut().rev().filter(|one| !one.back) {
        one.back = true;
        one.at = Instant::now();
        let typed = app.message_box.text(&one.session);
        let words = if js::trim(typed).is_empty() { one.text.clone() } else { format!("{}\n{typed}", one.text) };
        write(app, &one.session, &words, tx);
        app.message_box.draft(&one.session).files.put_back(std::mem::take(&mut one.files));
    }
    app.message_box.sent = sent;
}

/// The server is back, and is about to tell what it has: what was sent is held anew.
pub(super) fn again(app: &mut Atrium) {
    for one in &mut app.message_box.sent {
        one.at = Instant::now();
    }
}

/// The server refuses what it cannot do with an error, which does not say of what.
pub(super) fn heard(app: &mut Atrium, message: &str, tx: &mut Tx) {
    if app.message_box.sent.is_empty() || !message.starts_with(r#"{""#) || !message.contains(r#""toast""#) {
        return;
    }
    let refused = serde_json::from_str::<serde_json::Value>(message).is_ok_and(|said| said["t"] == "toast" && said["kind"] == "error");
    if refused {
        give_back(app, tx);
    }
}

/// Lets go of what arrived; true when a box changed.
fn settle(app: &mut Atrium, tx: &mut Tx) -> bool {
    let mut changed = false;
    let there = !app.state.gone();
    for one in std::mem::take(&mut app.message_box.sent) {
        if alike(app, &one.session, &one.text) > one.alike {
            if one.back && app.message_box.text(&one.session) == one.text {
                app.message_box.clear(&one.session);
                app.message_box.draft(&one.session).files.take();
                keep(app, &one.session, tx);
                changed = true;
            }
        } else if !there || one.at.elapsed() < HELD {
            app.message_box.sent.push(one);
        }
    }
    changed
}

pub(super) fn poll(app: &mut Atrium, tx: &mut Tx) -> bool {
    if app.message_box.sent.is_empty() {
        return false;
    }
    let changed = settle(app, tx);
    if !app.message_box.sent.is_empty() {
        tx.wake_after(LOOK);
    }
    changed
}

/// Starting, at work, or waiting for an answer: a message waits for the end of the turn.
pub(super) fn busy(session: &Session) -> bool {
    matches!(session.state, SessionState::Starting | SessionState::Work | SessionState::Perm)
}
