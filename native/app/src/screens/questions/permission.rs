//! A tool call waiting for yes, no or always, with the exact command, path or change it is about.

use rune::{Color, El, Key, ScrollPos, ScrollSpec, Shadow, Span, TextEdit, TextStyle, Tx, col, el, rich, row, text};
use rune_kit::headless::text_field::TextField;
use rune_kit::syntax::{Highlighter, Paint, Syntax, lang_for_path};
use snowkite_core::protocol::{FileDiff, PermissionDecision, PermissionPrompt, Session};
use snowkite_core::state::list::labels::{permission_title, request_title};
use snowkite_core::state::thread::diff::{DiffHunk, EditRow, Kind, edit_rows};
use snowkite_core::words::t;

use super::{ARROW, Spot, asked, asked_mut, decide, held, key, lens_of, on, refuse, words};
use crate::Snowkite;
use crate::kit::{Button, Tone};
use crate::screens::shared::marks::session_pin;
use crate::theme::{Theme, sizes};

/// The rows shown before the rest is asked for.
const SHOWN_ROWS: usize = 40;
const MONO: TextStyle = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).lh(sizes::TEXT_XS * sizes::LEADING).mono();
const MONO_STRONG: TextStyle = TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD).lh(sizes::TEXT_XS * sizes::LEADING).mono();

/// A hairline inside a box.
pub(super) fn hairline(theme: &Theme) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: theme.colors.tint_2, inset: true }
}

/// A card and a group have their own margins.
pub(super) fn padded(asked: El, spot: Spot) -> El {
    if spot == Spot::Dock { asked.px(sizes::SPACE_3).pt(sizes::SPACE_3).pb(10.0) } else { asked }
}

pub(super) fn actions(buttons: impl IntoIterator<Item = El>) -> El {
    row().w_full().flex_wrap().gap(sizes::SPACE_2).children(buttons)
}

pub(super) fn prompt(app: &Snowkite, session: &Session, prompt: &PermissionPrompt, spot: Spot) -> El {
    let in_card = spot == Spot::Card;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let said = &t().composer.permission;
    let (id, request) = (session.id.as_str(), prompt.request_id.as_str());
    let base = key(id);
    let title = permission_title(&prompt.tool);
    let more = session.permissions.len() - 1;

    let head = row()
        .w_full()
        .pr(if spot == Spot::Dock { ARROW } else { 0.0 })
        .gap(6.0)
        .items_center()
        .mb(sizes::SPACE_2)
        .children((spot == Spot::Dock).then(|| session_pin(&format!("{base}-pin"), session, app.state.store.seen(), false, None, theme)))
        .child(
            text(request_title(&prompt.tool).to_owned())
                .font(TextStyle::new(if in_card { sizes::TEXT_MD } else { sizes::TEXT_XS }, sizes::SEMIBOLD))
                .color(c.text)
                .truncate()
                .shrink(),
        )
        .children((more > 0).then(|| text((said.more_pending)(more as f64)).font(sizes::SMALL).color(c.text_muted)));
    let about = |name: &str, words_: &Option<String>, color| {
        let said = words_.as_ref().filter(|said| !said.is_empty())?;
        let said = words(said.clone(), sizes::BODY, color).selectable(true);
        Some(col().key(format!("{base}-{name}")).w_full().max_h(72.0).mb(sizes::SPACE_2).scroll(ScrollSpec::default()).child(said))
    };
    let what = match &prompt.diff {
        Some(diff) => change(app, id, request, diff),
        None => {
            // whole, however long: this is what is allowed
            let command = words(prompt.detail.clone(), MONO, c.text).selectable(true);
            let command = col()
                .key(format!("{base}-detail"))
                .w_full()
                .min_h(sizes::CONTROL)
                .max_h(if in_card { 256.0 } else { 120.0 })
                .px(10.0)
                .py(sizes::SPACE_2)
                .scroll(ScrollSpec::default())
                .child(command);
            let command = if in_card { counted(command, id, request) } else { command };
            col().w_full().radius(sizes::RADIUS_SM).clip_rounded(sizes::RADIUS_SM).fill(c.canvas).box_shadow(hairline(theme)).child(command)
        }
    };

    let off = held(app, id, request);
    let button = |name: &str, words: &str, decision: PermissionDecision| {
        Button::new(format!("{base}-{name}"), words).disabled(off).on_press(on(id, request, move |app, id, request, tx| decide(app, id, request, decision.clone(), tx)))
    };
    let scope = prompt.always.as_ref().filter(|rules| prompt.can_always && !rules.is_empty()).map(|rules| (said.always_scope)(rules));
    let always = prompt.can_always.then(|| button("always", said.always, PermissionDecision::Always).tone(Tone::Quiet).help(scope.clone().unwrap_or(said.always_title.to_owned())));
    let buttons = [button("allow", said.yes, PermissionDecision::Allow).tone(Tone::Primary), button("deny", said.no, PermissionDecision::Deny)];
    let opens = format!("{base}-why");
    let why = Button::new(format!("{base}-because"), said.no_because).tone(Tone::Quiet).disabled(off).on_press(on(id, request, move |app, id, request, tx| {
        if let Some(asked) = asked_mut(app, id, request) {
            asked.why = Some(TextEdit::default());
            tx.focus_when_shown(opens.clone(), false);
        }
    }));
    padded(col().key(base.clone()).w_full(), spot)
        .role("group")
        .label((said.label)(title))
        .child(head)
        .children(about("reason", &prompt.reason, c.text))
        .children(about("cause", &prompt.cause, c.text_secondary))
        .child(what)
        .children(
            asked(app, id, request).filter(|asked| in_card && asked.below > 0).map(|asked| words((said.lines_below)(asked.below as f64), sizes::CAPTION, c.text_muted).mt(6.0)),
        )
        .child(match asked(app, id, request).and_then(|asked| asked.why.as_ref()) {
            Some(why) => because(id, request, why, off, theme).mt(10.0),
            None => actions(buttons.into_iter().chain(always).chain([why]).map(|button| button.build(theme))).mt(10.0),
        })
        .children(scope.map(|scope| words(scope, sizes::CAPTION, c.text_muted).mt(6.0)))
}

fn because(id: &str, request: &str, why: &TextEdit, off: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let said = &t().composer.permission;
    let base = key(id);
    let (of, about) = (id.to_owned(), request.to_owned());
    let close = on(id, request, |app, id, request, _| {
        if let Some(asked) = asked_mut(app, id, request) {
            asked.why = None;
        }
    });
    let escapes = on(id, request, |app, id, request, _| {
        if let Some(asked) = asked_mut(app, id, request) {
            asked.why = None;
        }
    });
    let input = TextField::input(why, sizes::BODY)
        .key(format!("{base}-why"))
        .label(said.why)
        .placeholder(said.why, c.text_faint)
        .on_edit_opt(lens_of(move |app| asked_mut(app, &of, &about)?.why.as_mut()))
        .on_submit(on(id, request, refuse))
        .build()
        .color(c.text)
        .no_focus_ring();
    let field = row().h(sizes::HEIGHT).flex_basis(192.0).grow(1.0).min_w(0.0).px(10.0).items_center().radius(sizes::RADIUS_SM).fill(c.shade_1).border(1.0, c.tint_3);
    let field = crate::kit::field_focus(field, c.accent).child(input.grow(1.0).min_w(0.0));
    let field = field.on_key_preview(move |app: &mut Snowkite, event, tx| {
        let leaves = event.key == Key::Escape;
        if leaves {
            escapes(app, tx);
        }
        leaves
    });
    let deny = Button::new(format!("{base}-why-deny"), said.no).tone(Tone::Primary).disabled(off).on_press(on(id, request, refuse));
    let cancel = Button::new(format!("{base}-why-cancel"), said.why_cancel).on_press(close);
    let choices = row().gap(8.0).items_center().child(deny.build(theme)).child(cancel.build(theme));
    actions([field, choices])
}

/// Counts the lines of a command that are still to be scrolled to.
fn counted(command: El, id: &str, request: &str) -> El {
    let (id, request) = (id.to_owned(), request.to_owned());
    command.on_scroll_offset_state(move |app: &mut Snowkite, at: ScrollPos, _: &mut Tx| {
        if let Some(asked) = asked_mut(app, &id, &request) {
            asked.below = ((at.max[1] - at.offset[1]) / (sizes::TEXT_XS * sizes::LEADING)).round().max(0.0) as usize;
        }
    })
}

/// The change a call would make to a file, line by line (`EditDiff` of `DiffBlock.tsx`).
// the shared short diff (`changes::short`) is still empty: nothing would say what is allowed
fn change(app: &Snowkite, id: &str, request: &str, diff: &FileDiff) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let said = &t().session.feed.diff;
    let base = key(id);
    let verb = if diff.created { said.write } else { said.update };
    let name = format!("{verb}({})", diff.path);
    let head = rich(name, vec![Span::new(0, verb.len()).weight(MONO_STRONG.weight).color(c.text)]).font(MONO).color(c.text_secondary).wrap_anywhere().w_full();
    let count = if diff.created { (said.wrote)(diff.added as f64) } else { (said.changed)(diff.added as f64, diff.removed as f64) };
    let note = |words_: String| words(words_, sizes::CAPTION, c.text_muted).px(sizes::SPACE_3).pt(2.0).pb(sizes::SPACE_2);

    let hunks: Vec<DiffHunk> = diff.hunks.iter().map(|hunk| DiffHunk { old_start: hunk.old_start as u32, new_start: hunk.new_start as u32, lines: hunk.lines.clone() }).collect();
    let rows = edit_rows(&hunks);
    let open = asked(app, id, request).is_some_and(|asked| asked.unfolded);
    let shown = if open { rows.as_slice() } else { &rows[..rows.len().min(SHOWN_ROWS)] };
    let digits = rows.iter().filter_map(|row| row.number).max().unwrap_or(0).to_string().len();
    let colours = colours(&rows, &diff.path, theme);
    let lines = shown.iter().zip(colours).map(|(row, spans)| line(row, spans, digits, theme));
    let table = col().key(format!("{base}-diff")).w_full().max_h(192.0).scroll(ScrollSpec::default()).children(lines);
    let more = (rows.len() > SHOWN_ROWS).then(|| {
        let words = if open { said.less.to_owned() } else { (said.more)((rows.len() - SHOWN_ROWS) as f64) };
        let turn = on(id, request, |app, id, request, _: &mut Tx| {
            if let Some(asked) = asked_mut(app, id, request) {
                asked.unfolded = !asked.unfolded;
            }
        });
        Button::new(format!("{base}-more"), words).tone(Tone::Quiet).small().on_press(turn).build(theme)
    });
    col()
        .w_full()
        .radius(sizes::RADIUS_SM)
        .clip_rounded(sizes::RADIUS_SM)
        .fill(c.canvas)
        .box_shadow(hairline(theme))
        .child(col().w_full().px(sizes::SPACE_3).pt(sizes::SPACE_2).child(head))
        .child(note(count))
        .child(el().w_full().h(1.0).fill(c.tint_2))
        .child(table)
        .children(more)
        .children(diff.truncated.then(|| note(said.cut.to_owned())))
}

fn line(line: &EditRow, spans: Vec<Span>, digits: usize, theme: &Theme) -> El {
    let c = &theme.colors;
    let (sign, ink, ground) = match line.kind {
        Kind::Add => ("+", c.reply, c.reply.alpha(0.09)),
        Kind::Remove => ("−", c.error, c.error.alpha(0.09)),
        Kind::Hunk => ("", c.text_muted, c.tint_1),
        _ => (" ", c.text_muted, Color::TRANSPARENT),
    };
    let changed = matches!(line.kind, Kind::Add | Kind::Remove);
    let words = if changed { c.text.mix(ink, 0.45) } else { c.text };
    // a character of the code's font is six tenths of its size
    let wide = |characters: usize| characters as f32 * sizes::TEXT_XS * 0.6;
    let number = line.number.map_or("⋮".to_owned(), |number| number.to_string());
    let number = row().w(wide(digits) + 1.0).shrink_by(0.0).justify_end().child(text(number).font(MONO).color(c.tint_4));
    let sign = text(sign).font(MONO).color(ink).w(wide(2) + 2.0).shrink_by(0.0);
    let code = rich(line.text.clone(), spans).font(MONO).color(words).wrap_anywhere().grow(1.0).min_w(0.0);
    let row = row().w_full().px(sizes::SPACE_2).gap(sizes::SPACE_4).items_start().child(number).child(row().grow(1.0).min_w(0.0).items_start().child(sign).child(code));
    let row = row.fill(ground);
    // a bar at its start tells a changed line without its colour
    if changed { row.child(el().absolute(0.0, 0.0).w(2.0).h_full().fill(ink.alpha(0.65))) } else { row }
}

/// The colours of each row's code, by the language its file is in.
fn colours(rows: &[EditRow], path: &str, theme: &Theme) -> Vec<Vec<Span>> {
    let c = &theme.colors;
    let code = rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>().join("\n");
    let mut lines = vec![vec![]; rows.len()];
    let mut starts = Vec::with_capacity(rows.len());
    let mut start = 0;
    for row in rows {
        starts.push(start);
        start += row.text.len() + 1;
    }
    for (range, paint) in Highlighter::builtin().highlight(lang_for_path(path), &code).iter() {
        // those of the file editor's `.tok-*`
        let color = match paint {
            Paint::Color(color) => *color,
            Paint::Kind(kind) => match kind {
                Syntax::Keyword => c.compact,
                Syntax::String => c.reply,
                Syntax::Regex | Syntax::Link => c.peer,
                Syntax::Number => c.permission,
                Syntax::Type => c.working,
                Syntax::Comment | Syntax::Punctuation | Syntax::Operator => c.text_muted,
                _ => continue,
            },
        };
        // one that goes over several lines (a comment, a string) is cut at each
        let first = starts.partition_point(|start| *start <= range.start).saturating_sub(1);
        for at in first..rows.len() {
            if starts[at] >= range.end {
                break;
            }
            let (from, to) = (range.start.max(starts[at]) - starts[at], range.end.min(starts[at] + rows[at].text.len()).saturating_sub(starts[at]));
            if from < to {
                lines[at].push(Span::new(from, to).color(color));
            }
        }
    }
    lines
}
