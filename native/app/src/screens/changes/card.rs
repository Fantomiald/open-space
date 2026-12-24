//! A pending comment under its line, or the field to write it: Enter keeps it (Shift+Enter for a new line), Cmd+Enter
//! keeps it and sends them all, Escape gives up the edit.

use atrium_core::state::thread::diff::LineComment;
use atrium_core::words::t;
use rune::{El, Key, KeyEvent, Tx, col, row, text};

use super::{cancel, commentable, editing, keep, open_field, remove, send_all, typed};
use crate::kit::{Button, Field, Tone, icon_button};
use crate::theme::sizes;
use crate::{Atrium, icons};

pub(super) const FIELD: &str = "changes-comment";

fn field_key(app: &mut Atrium, event: &KeyEvent, tx: &mut Tx) -> bool {
    // during a composition, Enter and Escape are its own
    let Some((id, _)) = app.changes.editing.clone().filter(|_| app.changes.field.preedit().is_none()) else { return false };
    match event.key {
        Key::Enter if !event.mods.shift => {
            keep(app, tx);
            if (event.mods.cmd || event.mods.ctrl) && commentable(app, &id) {
                send_all(app, &id, tx);
            }
        }
        Key::Escape => cancel(app, tx),
        _ => return false,
    }
    true
}

/// `target`: the line it is on; `place`: what says which one.
pub(super) fn card(app: &Atrium, id: &str, target: &LineComment, place: &str) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.changes.comments;
    let key = target.key();
    let you = text(words.you).font(sizes::LABEL).color(c.text);
    let place = text(format!("{place} · {}", words.pending)).font(sizes::SMALL).color(c.text_muted).truncate().grow(1.0).min_w(0.0);
    let head = row().w_full().min_h(24.0).gap(8.0).items_center().child(you).child(place);
    let card = col().key(format!("card-{key}")).w_full().px(12.0).py(8.0).gap(8.0).radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line);
    if editing(app, id).is_some_and(|editing| editing.key() == key) {
        let field = Field::new(FIELD, words.field, &app.changes.field).placeholder(words.placeholder).rows(2, 8);
        let field = field.on_edit(|app: &mut Atrium| &mut app.changes.field).on_change(typed).on_key(field_key).build(theme);
        let label = text(words.field).font(sizes::SMALL).color(c.text_muted).a11y_hidden();
        let gives_up = Button::new("changes-cancel", words.cancel).tone(Tone::Quiet).small().on_press(cancel).build(theme);
        let keeps = Button::new("changes-keep", words.save).small().on_press(keep).build(theme);
        return card.child(head).child(col().w_full().gap(4.0).child(label).child(field)).child(row().w_full().justify_end().gap(8.0).child(gives_up).child(keeps));
    }
    let comment = app.changes.comments.of(id).iter().find(|comment| comment.key() == key);
    let said = comment.map(|comment| comment.text.clone()).unwrap_or_default();
    let (whose, edited) = (id.to_owned(), target.clone());
    let edits = icon_button("changes-edit", words.edit, icons::pencil()).on_press(move |app: &mut Atrium, tx: &mut Tx| open_field(app, &whose, edited.clone(), tx));
    let (whose, removed) = (id.to_owned(), key);
    let removes = icon_button("changes-remove", words.remove, icons::remove()).on_press(move |app: &mut Atrium, tx: &mut Tx| remove(app, &whose, &removed, tx));
    let head = head.child(row().gap(2.0).child(edits.build(theme)).child(removes.build(theme)));
    card.child(head).child(text(said).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.45)).color(c.text).selectable(true).wrap().wrap_anywhere().w_full())
}
