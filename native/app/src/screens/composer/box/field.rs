//! The field itself: its text, its colours, its hint.

use std::borrow::Cow;

use rune::{Color, Cursor, Cx, El, Family, KeyEvent, PointerButton, PointerEvent, Span, TextEdit, TextHighlight, TextStyle, Tx, auto_grow, col, el, row, text, text_input};
use snowkite_core::protocol::SessionState;
use snowkite_core::rules::js;
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::words::t;

use super::{Waking, above, edit_of, files, is_run, keep, offers, send, session};
use crate::Snowkite;
use crate::icons::tools;
use crate::screens::conversation::thread::copy_selected;
use crate::theme::sizes;

/// The key of the field in its box.
pub(super) const KEY: &str = "message";
const LINE: f32 = 22.0;

/// The key of the place of the field of `id`: the lists are drawn above it, or under it when there is more room.
pub(super) fn place_key(id: &str) -> String {
    format!("field-{id}")
}

/// What marks the place of the field of `id`, over the whole of what it is laid in.
pub(super) fn over(id: &str) -> El {
    el().key(place_key(id)).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert().a11y_hidden()
}

/// What Claude Code expects the user to write next, for a field still empty.
pub(super) fn expected<'a>(app: &'a Snowkite, id: &str) -> Option<&'a str> {
    let session = session(app, id)?;
    let draft = app.message_box.drafts.get(id);
    let on = app.state.store.preferences().is_some_and(|preferences| preferences.prompt_suggestions == Some(true));
    let empty = draft.is_none_or(|draft| draft.edit.text.is_empty() && !draft.edit.is_composing() && draft.files.is_empty() && draft.said.is_none());
    let idle = session.state == SessionState::Wait;
    session.suggestion.as_deref().filter(|words| on && empty && idle && !words.is_empty() && provider_can(session.provider.as_deref(), Capability::Suggestions))
}

fn hint<'a>(app: &'a Snowkite, id: &str, shell: bool, cx: &Cx<Snowkite>) -> Cow<'a, str> {
    let words = &t().composer.composer;
    if let Some((said, _)) = app.message_box.drafts.get(id).and_then(|draft| draft.said) {
        return said.into();
    }
    let Some(session) = session(app, id) else {
        return if is_run(app, id) { words.group_placeholder } else { words.placeholder }.into();
    };
    if let Some(expected) = expected(app, id) {
        return expected.into();
    }
    let hint = match session.state {
        _ if shell => words.placeholder_shell,
        SessionState::Closed | SessionState::Done | SessionState::Error => words.placeholder_stopped,
        SessionState::Perm => words.placeholder_permission,
        _ if send::busy(session) => return if session.steers { words.placeholder_busy.into() } else { (words.placeholder_queue)(&above::agent_of(app, session)).into() },
        _ if above::compact(app, id, cx) => words.placeholder_short,
        _ => words.placeholder,
    };
    hint.into()
}

/// A field for a message with this id's draft, that does `submit` on Enter: the box of a conversation, and where a
/// session is started or a run is spoken to. The settings may ask for the modifier too.
pub fn field(app: &Snowkite, id: &str, submit: fn(&mut Snowkite, &str, &mut Tx), cx: &mut Cx<Snowkite>) -> El {
    let c = &app.look.theme.colors;
    let empty = TextEdit::default();
    let edit = app.message_box.drafts.get(id).map_or(&empty, |draft| &draft.edit);
    let words = edit.text.as_str();
    let here = session(app, id);
    let shell = here.is_some_and(|session| send::shell(app, session, words).is_some());
    let command = words.starts_with('/');
    let choice = app.look.choice();
    let mono = shell || command || choice.thread_font == Family::Mono;
    let font = TextStyle::new(choice.thread_size, sizes::REGULAR).lh(LINE);
    let font = if mono { font.mono() } else { font.family(choice.thread_font) };
    let ink = match (shell, command) {
        (true, _) => c.peer,
        (_, true) => c.accent,
        _ => c.text,
    };
    let name = here.map_or_else(
        || if is_run(app, id) { t().teams.salon.send } else { "Message" }.to_owned(),
        |session| (t().composer.composer.field_label)(display_name(&session.name, session.title.as_deref())),
    );
    let list = offers::chosen(app, id);
    let [edited, changed, sent, pasted, keyed, pressed, chosen, woken] = [(); 8].map(|()| id.to_owned());
    let mut input = text_input(edit, font)
        .key(KEY)
        .label(name)
        .placeholder(hint(app, id, shell, cx), c.text_muted)
        .color(ink)
        .caret_color(c.text)
        .spans(if shell { vec![Span::new(0, 1).weight(sizes::SEMIBOLD)] } else { vec![] })
        // the system's checker, in the system's language; the field's menu offers its words
        .spellcheck(!shell)
        .no_focus_ring()
        .wrap_anywhere()
        .trailing_space_on_double_click(false)
        .w_full()
        .return_inserts_newline(super::enter_breaks(app))
        .expanded(list.is_some())
        .on_edit(move |app: &mut Snowkite| &mut app.message_box.draft(&edited).edit)
        .on_input_change(move |app: &mut Snowkite, tx| {
            let draft = app.message_box.draft(&changed);
            (draft.note, draft.said) = (None, None);
            offers::typed(app, &changed);
            keep(app, &changed, tx);
        })
        .on_input_paste(move |app: &mut Snowkite, content, tx| (session(app, &pasted).is_some() || is_run(app, &pasted)) && files::paste(app, &pasted, content, tx))
        .on_submit(move |app: &mut Snowkite, tx: &mut Tx| submit(app, &sent, tx))
        .on_any_press(move |app: &mut Snowkite, button: PointerButton, at: PointerEvent, _: &mut Tx| {
            let inside = at.x >= 0.0 && at.y >= 0.0 && at.x < at.w && at.y < at.h;
            if inside && button == PointerButton::Primary {
                let (asleep, at) = (!app.message_box.draft(&woken).edit.focused, at.window());
                app.message_box.waking = asleep.then(|| Waking { id: woken.clone(), from: (at.x, at.y), caret: 0, dragged: false });
            }
        })
        // the pointer let go: what was selected with it is copied, when the settings say so (`CopyOnSelect.tsx`)
        .on_pressing_change(move |app: &mut Snowkite, pressing, tx| {
            let woken = app.message_box.waking.as_mut().filter(|waking| waking.id == chosen);
            let Some(draft) = app.message_box.drafts.get_mut(&chosen) else { return };
            if pressing {
                woken.into_iter().for_each(|waking| waking.caret = draft.edit.focus);
                return;
            }
            let shaken = woken.filter(|waking| !waking.dragged).map(|waking| waking.caret);
            app.message_box.waking = None;
            if let Some(caret) = shaken {
                return draft.edit.set_caret(caret);
            }
            let words = draft.edit.selected().to_owned();
            copy_selected(app, &words, tx);
        });
    if let Some(line) = list {
        input = input.controls(offers::list_key(id)).active_descendant(line);
    }
    let folded = above::folded(app, id, cx);
    // in a small window the conversation keeps its height
    let most = if above::compact(app, id, cx) { 56.0 } else { 128.0 };
    let prompt =
        (choice.terminal_thread && !shell).then(|| text("❯").font(font).color(c.text_muted).a11y_hidden().pt(if folded { 3.0 } else { 12.0 }).pl(if folded { 10.0 } else { 14.0 }));
    let (top, bottom, side) = if folded { (3.0, 3.0, 10.0) } else { (12.0, 4.0, 14.0) };
    let left = if prompt.is_some() { 8.0 } else { side };
    // under the words too, a press is for the field
    let body = col().grow(1.0).min_w(0.0).min_h(if folded { 28.0 } else { 42.0 }).pt(top).pb(bottom).pl(left).pr(side).cursor(Cursor::Text);
    let body = body.child(if shell { auto_grow(input, 1, 9).max_h(most) } else { grown(app, id, input, choice.thread_size, (9, most), cx) });
    let body = body.on_press(move |app: &mut Snowkite, tx: &mut Tx| super::focus(app, &pressed, tx)).focusable(false).role("presentation");
    let keys = move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
        if super::sends(app, &keyed, event) {
            submit(app, &keyed, tx);
            return true;
        }
        if super::cuts(app, &keyed, event) {
            send::cut_in(app, &keyed, tx);
            return true;
        }
        offers::key(app, &keyed, event, tx) || super::go_through(app, &keyed, event, tx)
    };
    col().w_full().on_key_preview(keys).child(over(id)).child(row().w_full().children(prompt).child(body))
}

/// The key of the "@" of what the field of `id` names, in the order it is written.
fn at_key(id: &str, at: usize) -> String {
    format!("mark-{id}-{at}")
}

/// The field of `id`, as tall as its text up to `most` (lines, points), with what it names on its colour: a tool or a
/// file has its logo over the "@", which keeps its place. `size`: that of its text.
pub fn grown(app: &Snowkite, id: &str, input: El, size: f32, most: (usize, f32), cx: &Cx<Snowkite>) -> El {
    let c = &app.look.theme.colors;
    let marks = offers::marks(app, id, edit_of(app, id).map_or("", |edit| &edit.text));
    let (mut spans, mut grounds, mut logos) = (vec![], vec![], vec![]);
    let layer = format!("marks-{id}");
    for (at, offers::Mark { range, logo }) in marks.into_iter().enumerate() {
        let tint = logo.as_deref().map_or(c.peer, |logo| tools::tint(logo).unwrap_or(c.text_muted));
        let ink = tint.mix(c.text, 0.4);
        // its padding takes no room, so that the words stay where they are typed
        grounds.push(TextHighlight::new(range.clone(), tint.alpha(0.17)));
        let Some(logo) = logo else {
            spans.push(Span::new(range.start, range.end).color(ink));
            continue;
        };
        let (sign, key) = (range.start..range.start + 1, at_key(id, at));
        spans.extend([Span::new(sign.start, sign.end).color(Color::TRANSPARENT), Span::new(sign.end, range.end).color(ink)]);
        grounds.push(TextHighlight::new(sign, Color::TRANSPARENT).pad(0.0).vpad(0.0).key(key.as_str()));
        if let (Some([x, y, _, height]), Some([left, top, ..])) = (cx.window_layout(&key), cx.window_layout(&layer)) {
            let side = size * 0.8;
            let mark = el().key(format!("mark-logo-{id}-{at}")).absolute(x - left, y - top + (height - side) / 2.0).size(side, side);
            logos.push(mark.child(tools::tool_mark(&logo, side, true, ink)));
        }
    }
    let input = if spans.is_empty() { input } else { input.spans(spans).text_highlights(grounds) };
    let over = el().key(layer).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).clip_y().inert().a11y_hidden().children(logos);
    el().w_full().child(auto_grow(input, 1, most.0).max_h(most.1)).child(over)
}

/// The end of the text, where a word is added with one space between.
pub(super) fn add(app: &mut Snowkite, id: &str, mark: &str, tx: &mut Tx) {
    let typed = app.message_box.text(id);
    let space = if typed.is_empty() || typed.ends_with(js::is_space) { "" } else { " " };
    let next = format!("{typed}{space}{mark}");
    super::write(app, id, &next, tx);
    offers::typed(app, id);
    super::focus(app, id, tx);
}

/// A "/" at the start of the text, for the list of the commands.
pub(super) fn command(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let typed = app.message_box.text(id);
    let next = if typed.starts_with('/') { typed.to_owned() } else { format!("/{typed}") };
    super::write(app, id, &next, tx);
    offers::typed(app, id);
    super::focus(app, id, tx);
}
