//! The field itself: its text, its colours, its hint.

use atrium_core::protocol::SessionState;
use atrium_core::rules::js;
use atrium_core::rules::providers::{Capability, provider_can};
use atrium_core::rules::session_names::display_name;
use atrium_core::words::t;
use rune::{Cursor, Cx, El, Family, Span, TextEdit, TextStyle, Tx, auto_grow, col, el, row, text, text_input};

use super::{above, files, is_run, keep, offers, send, session};
use crate::Atrium;
use crate::screens::conversation::thread::copy_selected;
use crate::theme::sizes;

/// The key of the field in its box.
pub(super) const KEY: &str = "message";
const LINE: f32 = 22.0;

/// What marks the top of the field of `id`: the lists are drawn over it.
pub(super) fn top_key(id: &str) -> String {
    format!("field-{id}")
}

/// What Claude Code expects the user to write next, for a field still empty.
pub(super) fn expected<'a>(app: &'a Atrium, id: &str) -> Option<&'a str> {
    let session = session(app, id)?;
    let draft = app.message_box.drafts.get(id);
    let on = app.state.store.preferences().is_some_and(|preferences| preferences.prompt_suggestions == Some(true));
    let empty = draft.is_none_or(|draft| draft.edit.text.is_empty() && !draft.edit.is_composing() && draft.files.is_empty() && draft.said.is_none());
    let idle = session.state == SessionState::Wait;
    session.suggestion.as_deref().filter(|words| on && empty && idle && !words.is_empty() && provider_can(session.provider.as_deref(), Capability::Suggestions))
}

fn hint<'a>(app: &'a Atrium, id: &str, shell: bool, cx: &Cx<Atrium>) -> &'a str {
    let words = &t().composer.composer;
    if let Some((said, _)) = app.message_box.drafts.get(id).and_then(|draft| draft.said) {
        return said;
    }
    let Some(session) = session(app, id) else {
        return if is_run(app, id) { words.group_placeholder } else { words.placeholder };
    };
    if let Some(expected) = expected(app, id) {
        return expected;
    }
    match session.state {
        _ if shell => words.placeholder_shell,
        SessionState::Closed | SessionState::Done | SessionState::Error => words.placeholder_stopped,
        SessionState::Perm => words.placeholder_permission,
        _ if send::busy(session) => words.placeholder_busy,
        _ if above::compact(app, id, cx) => words.placeholder_short,
        _ => words.placeholder,
    }
}

/// A field for a message with this id's draft, that does `submit` on Enter: the box of a conversation, and where a
/// session is started or a run is spoken to.
pub fn field(app: &Atrium, id: &str, submit: fn(&mut Atrium, &str, &mut Tx), cx: &mut Cx<Atrium>) -> El {
    let c = &app.look.theme.colors;
    let empty = TextEdit::default();
    let edit = app.message_box.drafts.get(id).map_or(&empty, |draft| &draft.edit);
    let words = edit.text.as_str();
    let here = session(app, id);
    let shell = here.is_some_and(|session| send::shell(app, session, words).is_some());
    let command = words.starts_with('/');
    let choice = app.look.choice();
    let mono = shell || command || choice.thread_font == Family::Mono;
    let font = TextStyle::new(sizes::TEXT_MD, sizes::REGULAR).lh(LINE);
    let font = if mono { font.mono() } else { font.family(choice.thread_font) };
    let ink = match (shell, command) {
        (true, _) => c.peer,
        (_, true) => c.accent,
        _ => c.text,
    };
    let spans = if shell { vec![Span::new(0, 1).weight(sizes::SEMIBOLD)] } else { offers::marks(app, id, words) };
    let name = here.map_or_else(|| "Message".to_owned(), |session| (t().composer.composer.field_label)(display_name(&session.name, session.title.as_deref())));
    let list = offers::chosen(app, id);
    let [edited, changed, sent, pasted, keyed, pressed, chosen] = [(); 7].map(|()| id.to_owned());
    let mut input = text_input(edit, font)
        .key(KEY)
        .label(name)
        .placeholder(hint(app, id, shell, cx), c.text_muted)
        .color(ink)
        .caret_color(c.text)
        .spans(spans)
        // the system's checker, in the system's language; the field's menu offers its words
        .spellcheck(!shell)
        .no_focus_ring()
        .w_full()
        .expanded(list.is_some())
        .on_edit(move |app: &mut Atrium| &mut app.message_box.draft(&edited).edit)
        .on_input_change(move |app: &mut Atrium, tx| {
            let draft = app.message_box.draft(&changed);
            (draft.note, draft.said) = (None, None);
            offers::typed(app, &changed);
            keep(app, &changed, tx);
        })
        .on_input_paste(move |app: &mut Atrium, content, tx| (session(app, &pasted).is_some() || is_run(app, &pasted)) && files::paste(app, &pasted, content, tx))
        .on_submit(move |app: &mut Atrium, tx: &mut Tx| submit(app, &sent, tx))
        // the pointer let go: what was selected with it is copied, when the settings say so (`CopyOnSelect.tsx`)
        .on_pressing_change(move |app: &mut Atrium, pressing, tx| {
            if !pressing && let Some(draft) = app.message_box.drafts.get(&chosen) {
                let words = draft.edit.selected().to_owned();
                copy_selected(app, &words, tx);
            }
        });
    if let Some(line) = list {
        input = input.controls(offers::list_key(id)).active_descendant(line);
    }
    // in a small window the conversation keeps its height
    let most = if above::compact(app, id, cx) { 56.0 } else { 128.0 };
    let prompt = (choice.terminal_thread && !shell).then(|| text("❯").font(font).color(c.text_muted).a11y_hidden().pt(12.0).pl(14.0));
    let left = if prompt.is_some() { 8.0 } else { 14.0 };
    // under the words too, a press is for the field
    let body = col().grow(1.0).min_w(0.0).min_h(42.0).pt(12.0).pb(4.0).pl(left).pr(14.0).cursor(Cursor::Text).child(auto_grow(input, 1, 9).max_h(most));
    let body = body.on_press(move |app: &mut Atrium, tx: &mut Tx| super::focus(app, &pressed, tx)).focusable(false).role("presentation");
    col()
        .w_full()
        .on_key_preview(move |app: &mut Atrium, event, tx| offers::key(app, &keyed, event, tx))
        .child(el().key(top_key(id)).w_full().h(0.0))
        .child(row().w_full().children(prompt).child(body))
}

/// The end of the text, where a word is added with one space between.
pub(super) fn add(app: &mut Atrium, id: &str, mark: &str, tx: &mut Tx) {
    let typed = app.message_box.text(id);
    let space = if typed.is_empty() || typed.ends_with(js::is_space) { "" } else { " " };
    let next = format!("{typed}{space}{mark}");
    super::write(app, id, &next, tx);
    offers::typed(app, id);
    super::focus(app, id, tx);
}

/// A "/" at the start of the text, for the list of the commands.
pub(super) fn command(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let typed = app.message_box.text(id);
    let next = if typed.starts_with('/') { typed.to_owned() } else { format!("/{typed}") };
    super::write(app, id, &next, tx);
    offers::typed(app, id);
    super::focus(app, id, tx);
}
