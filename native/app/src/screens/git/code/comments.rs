//! The comments left on the lines of the files a session changed: they wait, by session, until sent together as one
//! message, and are found again at the next start. Here, what a click or a key does to them; `card` draws them.

use std::collections::BTreeMap;

use rune::{TextEdit, Tx};
use serde_json::{Map, Value, json};
use snowkite_core::protocol::{ClientMessage, Event};
use snowkite_core::rules::machines::machine_of;
use snowkite_core::state::list::machines::reach_of;
use snowkite_core::state::thread::diff::{LineComment, LineSide, ReviewWords, compose_review, put_comment};
use snowkite_core::words::t;

use super::{card, find, panel};
use crate::Snowkite;

/// Where the comments are remembered: the page's key.
pub(super) const KEPT: &str = "lineComments";

/// Comments on their way: put back if the server goes before the session has them.
pub(super) struct Sent {
    session: String,
    text: String,
    comments: Vec<LineComment>,
    back: bool,
}

pub(super) fn editing<'a>(app: &'a Snowkite, id: &str) -> Option<&'a LineComment> {
    app.git_code.editing.as_ref().filter(|(session, _)| session == id).map(|(_, target)| target)
}

fn side_name(side: LineSide) -> &'static str {
    match side {
        LineSide::Old => "old",
        LineSide::New => "new",
    }
}

/// Remembers the comments, what is being typed with them: a start later it waits as a comment.
pub(super) fn save(app: &mut Snowkite, tx: &mut Tx) {
    let comments = &app.git_code.comments;
    let mut all: BTreeMap<&str, Vec<LineComment>> = comments.sessions().map(|id| (id, comments.of(id).to_vec())).collect();
    if let Some((id, draft)) = comments.draft().filter(|(_, draft)| !draft.text.trim().is_empty()) {
        let with = put_comment(comments.of(id), draft.clone());
        all.insert(id, with);
    }
    let written = |comment: &LineComment| json!({ "path": comment.path, "side": side_name(comment.side), "line": comment.line, "code": comment.code, "text": comment.text });
    let all: Map<String, Value> = all.into_iter().map(|(id, comments)| (id.to_owned(), comments.iter().map(written).collect())).collect();
    app.act(tx, |desk| desk.keep(KEPT, Value::Object(all)));
}

/// Reads the comments of the last start, once.
pub(super) fn load(app: &mut Snowkite) {
    if std::mem::replace(&mut app.git_code.loaded, true) {
        return;
    }
    let read = |value: &Value| {
        let text = |key: &str| value[key].as_str().map(str::to_owned);
        let side = if value["side"] == "old" { LineSide::Old } else { LineSide::New };
        Some(LineComment { path: text("path")?, side, line: u32::try_from(value["line"].as_u64()?).ok()?, code: text("code")?, text: text("text")? })
    };
    let kept = app.state.desk.kept(KEPT).and_then(Value::as_object).cloned().unwrap_or_default();
    for (id, comments) in &kept {
        for comment in comments.as_array().into_iter().flatten().filter_map(read) {
            app.git_code.comments.put(id, comment);
        }
    }
}

/// Lets go of what is kept of sessions that are no more. One of a machine that has not spoken yet is waited for.
pub(super) fn forget(app: &mut Snowkite, tx: &mut Tx) {
    let store = &app.state.store;
    let waited = |id: &str| machine_of(id).and_then(|machine| store.machine(machine)).is_some_and(|machine| machine.heard.is_none() || reach_of(store, machine_of(id)).is_none());
    let there = |id: &str| store.sessions().iter().any(|session| session.id == id) || waited(id);
    let ids: Vec<String> = app.git_code.comments.sessions().map(str::to_owned).collect();
    let kept: Vec<&str> = ids.iter().map(String::as_str).filter(|id| there(id)).collect();
    if app.git_code.editing.as_ref().is_some_and(|(id, _)| !there(id)) {
        app.git_code.comments.drop_draft();
        app.git_code.editing = None;
    }
    if kept.len() < ids.len() {
        app.git_code.comments.keep(&kept);
        save(app, tx);
    }
}

/// The field closes on its own: what was typed is kept.
pub(super) fn close_field(app: &mut Snowkite, tx: &mut Tx) {
    app.git_code.comments.keep_draft();
    app.git_code.editing = None;
    save(app, tx);
}

/// Opens the field of a line, with what its comment says.
pub(super) fn open_field(app: &mut Snowkite, id: &str, target: LineComment, tx: &mut Tx) {
    let key = target.key();
    if editing(app, id).is_none_or(|target| target.key() != key) {
        close_field(app, tx);
        let words = app.git_code.comments.of(id).iter().find(|comment| comment.key() == key).map(|comment| comment.text.clone()).unwrap_or_default();
        app.git_code.field = TextEdit::new(words);
        app.git_code.editing = Some((id.to_owned(), target));
    }
    tx.focus_in(panel(id), card::FIELD, false);
}

pub(super) fn typed(app: &mut Snowkite, tx: &mut Tx) {
    if let Some((id, target)) = app.git_code.editing.clone() {
        app.git_code.comments.type_in(&id, LineComment { text: app.git_code.field.text.to_string(), ..target });
        save(app, tx);
    }
}

/// The field is done with: the keyboard goes back to its line.
pub(super) fn done(app: &mut Snowkite, id: &str, key: &str, tx: &mut Tx) {
    app.git_code.comments.drop_draft();
    app.git_code.editing = None;
    save(app, tx);
    tx.focus_in(panel(id), format!("comment-{key}"), false);
}

/// Keeps what the field says: nothing, and the line has no comment.
pub(super) fn keep(app: &mut Snowkite, tx: &mut Tx) {
    let Some((id, target)) = app.git_code.editing.clone() else { return };
    let key = target.key();
    app.git_code.comments.put(&id, LineComment { text: app.git_code.field.text.to_string(), ..target });
    done(app, &id, &key, tx);
}

pub(super) fn cancel(app: &mut Snowkite, tx: &mut Tx) {
    if let Some((id, target)) = app.git_code.editing.clone() {
        done(app, &id, &target.key(), tx);
    }
}

pub(super) fn remove(app: &mut Snowkite, id: &str, key: &str, tx: &mut Tx) {
    app.git_code.comments.remove(id, key);
    save(app, tx);
}

pub(super) fn clear(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    app.git_code.comments.clear(id);
    if editing(app, id).is_some() {
        app.git_code.comments.drop_draft();
        app.git_code.editing = None;
    }
    save(app, tx);
}

/// Sends the comments of a session as one message, what is being typed with them. They stay when it cannot leave.
pub(super) fn send_all(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    app.git_code.comments.keep_draft();
    let comments = app.git_code.comments.of(id).to_vec();
    let Some(cwd) = find(app, id).map(|session| session.cwd.clone()).filter(|_| !comments.is_empty()) else { return };
    let words = &t().session.changes.comments;
    let text = compose_review(&comments, &cwd, &ReviewWords { intro: |count| (t().session.changes.comments.intro)(count as f64), removed_line: words.removed_line });
    let message = ClientMessage::Send { session_id: id.to_owned(), text: text.clone(), images: None, files: None, when: None };
    if app.act(tx, |desk| desk.send(&message)) {
        app.git_code.sent = Some(Sent { session: id.to_owned(), text, comments, back: false });
        clear(app, id, tx);
    } else {
        save(app, tx);
    }
}

/// Follows what was sent: seen in the session it is done with; the server gone before, the comments come back.
pub(super) fn follow(app: &mut Snowkite, tx: &mut Tx) {
    let Some(sent) = &app.git_code.sent else { return };
    let said = |event: &Event| matches!(event, Event::Start { text, .. } if *text == sent.text);
    let waits = find(app, &sent.session).is_some_and(|session| session.queued.iter().flatten().any(|message| message.text == sent.text));
    let arrived = waits || app.state.store.log(&sent.session).is_some_and(|log| log.events().iter().rev().any(|logged| said(&logged.ev)));
    let (arrived, back) = (arrived, sent.back);
    if !arrived && (back || !app.state.gone()) {
        return;
    }
    let Some(sent) = app.git_code.sent.take() else { return };
    let there = app.git_code.comments.of(&sent.session).to_vec();
    if arrived && back {
        // it had arrived after all: what was put back and not changed since goes
        for comment in sent.comments.iter().filter(|comment| there.contains(comment)) {
            app.git_code.comments.remove(&sent.session, &comment.key());
        }
    } else if !arrived {
        for comment in &sent.comments {
            // one written meanwhile on the same line stays
            if !there.iter().any(|other| other.key() == comment.key()) {
                app.git_code.comments.put(&sent.session, comment.clone());
            }
        }
        app.git_code.sent = Some(Sent { back: true, ..sent });
    }
    save(app, tx);
}
