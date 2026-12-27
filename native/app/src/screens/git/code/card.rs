//! A pending comment under its line, or the field to write it: Enter keeps it (Shift+Enter for a new line), Cmd+Enter
//! keeps it and sends them all, Escape gives up the edit.

use rune::{El, Key, KeyEvent, Tx, col, row, text};
use snowkite_core::state::thread::diff::LineComment;
use snowkite_core::words::t;

use super::comments::{cancel, editing, keep, open_field, remove, send_all, typed};
use crate::kit::{Button, Field, Tone, icon_button};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// How wide what is said of a line may be.
pub(super) const CARD: f32 = 640.0;
pub(super) const FIELD: &str = "code-comment";

fn field_key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    // during a composition, Enter and Escape are its own
    let Some((id, _)) = app.git_code.editing.clone().filter(|_| app.git_code.field.preedit().is_none()) else { return false };
    match event.key {
        Key::Enter if !event.mods.shift => {
            keep(app, tx);
            if event.mods.cmd || event.mods.ctrl {
                send_all(app, &id, tx);
            }
        }
        Key::Escape => cancel(app, tx),
        _ => return false,
    }
    true
}

/// `target`: the line it is on.
pub(super) fn card(app: &Snowkite, id: &str, target: &LineComment) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.changes.comments;
    let key = target.key();
    let you = text(words.you).font(sizes::LABEL).color(c.text);
    let waits = text(words.pending).font(sizes::SMALL).color(c.text_muted).truncate().grow(1.0).min_w(0.0);
    let head = row().w_full().min_h(24.0).gap(8.0).items_center().child(you).child(waits);
    let card = col().key(format!("card-{key}")).w_full().max_w(CARD).px(12.0).py(8.0).gap(8.0).radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line);
    if editing(app, id).is_some_and(|editing| editing.key() == key) {
        let field = Field::new(FIELD, words.field, &app.git_code.field).placeholder(words.placeholder).rows(2, 8);
        let field = field.on_edit(|app: &mut Snowkite| &mut app.git_code.field).on_change(typed).on_key(field_key).build(theme);
        let gives_up = Button::new("code-cancel", words.cancel).tone(Tone::Quiet).small().on_press(cancel).build(theme);
        let keeps = Button::new("code-keep", words.save).small().on_press(keep).build(theme);
        return card.child(head).child(field).child(row().w_full().justify_end().gap(8.0).child(gives_up).child(keeps));
    }
    let comment = app.git_code.comments.of(id).iter().find(|comment| comment.key() == key);
    let said = comment.map(|comment| comment.text.clone()).unwrap_or_default();
    let (whose, edited) = (id.to_owned(), target.clone());
    let edits = icon_button("code-edit", words.edit, icons::pencil()).on_press(move |app: &mut Snowkite, tx: &mut Tx| open_field(app, &whose, edited.clone(), tx));
    let (whose, removed) = (id.to_owned(), key);
    let removes = icon_button("code-remove", words.remove, icons::remove()).on_press(move |app: &mut Snowkite, tx: &mut Tx| remove(app, &whose, &removed, tx));
    let head = head.child(row().gap(2.0).child(edits.build(theme)).child(removes.build(theme)));
    card.child(head).child(text(said).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.45)).color(c.text).selectable(true).wrap().wrap_anywhere().w_full())
}
