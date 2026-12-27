//! What a pull request says of a line, under it, and the answer to it.

use rune::{El, Key, KeyEvent, TextEdit, Tx, col, row, text};
use snowkite_core::protocol::{PrAction, PrDetail, PrThread};
use snowkite_core::state::git::places::reply_key;
use snowkite_core::words::t;

use super::{find, is_live};
use crate::kit::{Button, Field};
use crate::screens::git::panel::act_pr;
use crate::screens::git::panel::parts::{face, quiet, toast_failure};
use crate::screens::shared::marks::can;
use crate::screens::shared::media::Prose;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The longest answer, in letters.
const MOST: usize = 5000;

/// An answer being written; its words are kept with the drafts of the pull request, where its panel writes them too.
#[derive(Default)]
pub(super) struct Answer {
    edit: TextEdit,
    busy: bool,
}

fn edit_of(app: &Snowkite, key: &str) -> TextEdit {
    app.git_code.answers.get(key).map_or_else(|| TextEdit::new(app.state.git.drafted(key).unwrap_or_default()), |answer| answer.edit.clone())
}

/// The draft was written elsewhere, by the panel: the field says it too.
pub(super) fn follow(app: &mut Snowkite) {
    for (key, answer) in &mut app.git_code.answers {
        let draft = app.state.git.drafted(key).unwrap_or_default();
        if answer.edit.text.as_str() != draft {
            answer.edit = TextEdit::new(draft);
        }
    }
}

fn send(app: &mut Snowkite, id: &str, url: &str, thread: &str, tx: &mut Tx) {
    let key = reply_key(url, thread);
    let text = app.state.git.drafted(&key).unwrap_or_default().to_owned();
    let answer = app.git_code.answers.entry(key.clone()).or_default();
    if text.trim().is_empty() || std::mem::replace(&mut answer.busy, true) {
        return;
    }
    let action = PrAction::Reply { thread: thread.to_owned(), text, resolve: false };
    act_pr(app, id, url, action, tx, move |app, outcome, tx| {
        // refused, or cut on its way: it stays to be sent again
        app.git_code.answers.entry(key.clone()).or_default().busy = false;
        if toast_failure(app, &outcome, tx) {
            app.git_code.answers.remove(&key);
            app.state.git.draft(&key, None);
        }
    });
}

fn answer(app: &Snowkite, id: &str, detail: &PrDetail, thread: &PrThread) -> El {
    let theme = &app.look.theme;
    let key = reply_key(&detail.url, &thread.id);
    let edit = edit_of(app, &key);
    let busy = app.git_code.answers.get(&key).is_some_and(|answer| answer.busy);
    let label = (t().git.code.answer)(thread.comments.first().map_or("", |comment| &comment.author));
    let sends = {
        let (id, url, thread) = (id.to_owned(), detail.url.clone(), thread.id.clone());
        move |app: &mut Snowkite, tx: &mut Tx| send(app, &id, &url, &thread, tx)
    };
    let (edited, typed) = (key.clone(), key);
    let field = Field::new(format!("code-answer-{}", thread.id), label.clone(), &edit).placeholder(label).disabled(busy);
    let field = field
        .on_edit(move |app: &mut Snowkite| {
            let edit = edit_of(app, &edited);
            &mut app.git_code.answers.entry(edited.clone()).or_insert(Answer { edit, busy: false }).edit
        })
        .on_change(move |app: &mut Snowkite, _: &mut Tx| {
            let Some(answer) = app.git_code.answers.get_mut(&typed) else { return };
            let words = answer.edit.text.to_string();
            let cut: String = words.chars().take(MOST).collect();
            if cut.len() < words.len() {
                answer.edit = TextEdit::new(cut.clone());
            }
            app.state.git.draft(&typed, Some(&cut));
        })
        .on_key(|app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            let leaves = event.key == Key::Escape && app.git_code.answers.values().all(|answer| answer.edit.preedit().is_none());
            if leaves {
                tx.blur();
            }
            leaves
        })
        .on_submit(sends.clone());
    let nothing = edit.text.trim().is_empty();
    let button = Button::new(format!("code-answer-send-{}", thread.id), t().git.pr.send).small().disabled(busy || nothing).on_press(sends);
    row().w_full().gap(6.0).items_center().child(col().grow(1.0).min_w(0.0).child(field.build(theme))).child(button.build(theme))
}

pub(super) fn thread_card(app: &Snowkite, id: &str, detail: &PrDetail, thread: &PrThread) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    // settled, all that was said steps back
    let ink = if thread.resolved { c.quiet() } else { *c };
    let said = thread.comments.iter().enumerate().map(|(at, comment)| {
        let who = if comment.bot { icons::sized(icons::agent(), sizes::ICON_SM).color(c.text_muted) } else { face(&comment.author, &ink) };
        let name = text(comment.author.clone()).font(sizes::LABEL).color(ink.text_secondary);
        let settled = (at == 0 && thread.resolved).then(|| quiet(t().git.code.settled, theme));
        let head = row().w_full().gap(6.0).items_center().child(who).child(name).children(settled);
        col().w_full().gap(2.0).child(head).child(Prose::new(&format!("code-said-{id}-{}", comment.id), &comment.body).colors(ink).build(app))
    });
    let can_answer = is_live(detail) && !thread.resolved && find(app, id).is_some_and(|session| can(&app.state.store, "prAct", session.machine.as_deref()));
    let card = col().key(format!("code-thread-{}", thread.id)).w_full().px(12.0).py(8.0).gap(8.0).radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line);
    card.children(said.collect::<Vec<_>>()).children(can_answer.then(|| answer(app, id, detail, thread)))
}
