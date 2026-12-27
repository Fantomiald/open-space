//! The versions of an automation replaced from somewhere else, to put one back (`TriggerHistory` of
//! `src/command/AutomataDialog.tsx`).

use rune::{Cursor, El, ScrollSpec, Shadow, TextStyle, Tx, col, row, text};
use snowkite_core::help::format;
use snowkite_core::protocol::{ClientMessage, TriggerAuthor, TriggerVersion};
use snowkite_core::state::desk::ToastKind;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::teams::triggers::version_changes;
use snowkite_core::words::t;

use super::kept;
use super::view::{Form, heading, lined, part};
use crate::kit::{Button, ring};
use crate::theme::sizes;
use crate::{Snowkite, icons};

fn author(by: &TriggerAuthor) -> String {
    let words = &t().automata.triggers.authors;
    match by {
        TriggerAuthor::Session { name } => (words.session)(name),
        TriggerAuthor::Messenger { name } => (words.messenger)(name),
        TriggerAuthor::External => words.external.to_owned(),
        TriggerAuthor::Page => words.page.to_owned(),
        TriggerAuthor::Restore => words.restore.to_owned(),
        TriggerAuthor::Other => "?".to_owned(),
    }
}

fn restore(app: &mut Snowkite, id: &str, at: u64, tx: &mut Tx) {
    let message = ClientMessage::RestoreTrigger { id: id.to_owned(), at };
    let (sent, effects) = app.state.edit(|state, effects| state.teams.tell(&state.store, message, effects));
    app.apply(effects, tx);
    if !sent {
        app.act(tx, |desk| desk.toast(ToastKind::Error, t().common.notices.not_connected));
    }
}

pub fn panel(form: &Form, id: &str) -> Option<El> {
    let state = form.app.state.teams.automations();
    let versions = state.history.get(id).filter(|versions| !versions.is_empty())?;
    let current = &state.triggers.iter().find(|trigger| trigger.id == id)?.input;
    let c = &form.theme.colors;
    let words = &t().automata.triggers.history;
    let hint = text(words.hint).font(sizes::SMALL).color(c.text_faint).wrap().w_full();
    let rows = versions.iter().map(|one| version(form, id, one, &version_changes(&one.input, current))).collect();
    let list = col().w_full().role("list").label(words.title).children(lined(rows, form.theme));
    Some(part("auto-history", words.title, form.theme, false).child(heading(words.title, form.theme)).child(hint).child(list))
}

fn version(form: &Form, id: &str, one: &TriggerVersion, changes: &[&str]) -> El {
    let c = &form.theme.colors;
    let words = &t().automata.triggers.history;
    let names = &t().automata.triggers.field_names;
    let at = one.at;
    let who = format::capitalized(&(words.replaced_by)(&author(&one.by), &format::ago(&Words, form.clock.now - at as i64)));
    let mut said = col().grow(1.0).min_w(0.0).gap(4.0).child(text(who).font(TextStyle { weight: sizes::MEDIUM, ..sizes::BODY }).color(c.text).wrap());
    if !changes.is_empty() {
        let list: Vec<&str> = changes.iter().map(|field| names.get(field).unwrap_or(names.other)).collect();
        said = said.child(text((words.changed)(&list.join(", "))).font(sizes::SMALL).color(c.text_muted).wrap());
    }
    if changes.contains(&"prompt") {
        let open = form.ui.unfolded.contains(&at);
        let toggle = move |app: &mut Snowkite, _: &mut Tx| {
            let unfolded = &mut kept(app).unfolded;
            if !unfolded.remove(&at) {
                unfolded.insert(at);
            }
        };
        let icon = icons::sized(if open { icons::chevron_down() } else { icons::chevron_right() }, sizes::ICON_XS).color(c.text_muted);
        let fold = row().key(format!("auto-previous-{at}")).role("button").label(words.previous_prompt).expanded(open).w_fit().gap(4.0).items_center().hover_group();
        let fold = fold.focusable(true).press_on_return().cursor(Cursor::Pointer).child(icon);
        let name = text(words.previous_prompt).font(sizes::SMALL).color(c.text_muted).group_color(c.text).a11y_hidden();
        said = said.child(ring(fold.child(name), form.theme).on_press(toggle));
        if open {
            let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
            let words = text(one.input.prompt.clone()).font(sizes::SMALL.mono()).color(c.text_secondary).wrap_anywhere().w_full().selectable(true);
            let ground = col().key(format!("auto-previous-text-{at}")).w_full().max_h(160.0).px(12.0).py(10.0).radius(sizes::RADIUS_MD).fill(c.field).box_shadow(edge);
            said = said.child(ground.scroll(ScrollSpec::default()).child(words));
        }
    }
    let id = id.to_owned();
    let back = Button::new(format!("auto-restore-{at}"), words.restore).small().icon(icons::undo()).help(words.restore_hint).disabled(changes.is_empty());
    let back = back.on_press(move |app: &mut Snowkite, tx: &mut Tx| restore(app, &id, at, tx)).build(form.theme);
    row().key(format!("auto-version-{at}")).role("listitem").w_full().py(12.0).gap(16.0).items_start().child(said).child(back)
}
