//! The lines of the file: one column, a removed line by its number before and the others by the one after, the long ones
//! going on under themselves. Only those in sight are built.

use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

use rune::{Cursor, Cx, El, GrowthSpec, ScrollSpec, TextStyle, Tx, col, row, text};
use rune_kit::headless;
use rune_kit::syntax::{Highlight, Highlighter, lang_for_path};
use serde_json::Value;
use snowkite_core::protocol::{DiffSide, GitFile, PrDetail};
use snowkite_core::state::git::places::threads_at;
use snowkite_core::state::git::{OpenFile, Source};
use snowkite_core::state::thread::diff::{DiffRow, Kind, LineComment, LineSide, line_key, row_target, rows, split_rows, without_blanks};
use snowkite_core::words::t;

use super::card::{CARD, card};
use super::comments::{editing, open_field};
use super::threads::thread_card;
use super::{commentable, panel, pull_request, reading};
use crate::screens::changes::short::{CELL, CODE, SIGN, coloured, edge, ink, sign};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// The number of a line, and the button that comments it, at both ends.
const NUMBER: f32 = 52.0;
const MARGIN: f32 = 32.0;
/// The same in one of two columns.
const HALF_MARGIN: f32 = 24.0;
const LINE: f32 = sizes::TEXT_XS * 1.7;
const TEXT: TextStyle = CODE.lh(LINE);
/// The narrowest panel the two columns are shown in.
pub(super) const SPLIT: f32 = 520.0;
/// Between the sign and the words.
const GAP: f32 = CELL * 0.6;

/// The lines of a file's diff, read once.
pub(super) struct Reading {
    path: String,
    patch: String,
    /// the changes of spaces alone are left out
    blanks: bool,
    rows: Vec<DiffRow>,
    /// the same in two columns
    split: Vec<(Option<usize>, Option<usize>)>,
    /// what the comments call each line, nothing for a hunk
    keys: Vec<String>,
    /// how many cells each takes
    columns: Vec<usize>,
    /// where each is in the whole code, and the colours of that
    places: Vec<Range<usize>>,
    colours: Rc<[Highlight]>,
}

impl Reading {
    /// `path`: with its repository's.
    pub(super) fn of(path: String, patch: &str, blanks: bool) -> Self {
        let mut rows = rows(patch);
        if blanks {
            rows = without_blanks(&rows);
        }
        if rows.first().is_some_and(|row| row.kind == Kind::Hunk && row.after.is_none_or(|line| line <= 1)) {
            rows.remove(0);
        }
        let key = |row: &DiffRow| match row_target(row) {
            Some((side, line)) => line_key(&path, side, line),
            None => String::new(),
        };
        let keys = rows.iter().map(key).collect();
        let columns = rows.iter().map(|row| columns(&row.text)).collect();
        let mut code = String::with_capacity(patch.len());
        let place = |row: &DiffRow| {
            let start = code.len();
            code.push_str(&row.text);
            code.push('\n');
            start..start + row.text.len()
        };
        let places = rows.iter().map(place).collect();
        let colours = lang_for_path(&path).map(|language| Highlighter::builtin().highlight(Some(language), &code)).unwrap_or_default();
        let split = split_rows(&rows);
        Self { path, patch: patch.to_owned(), blanks, split, rows, keys, columns, places, colours }
    }

    pub(super) fn is_of(&self, path: &str, patch: &str, blanks: bool) -> bool {
        self.path == path && self.patch == patch && self.blanks == blanks
    }

    /// The first line changed, where an editor opens the file.
    pub(super) fn first_change(&self) -> Option<u64> {
        self.rows.iter().find(|row| row.kind == Kind::Add).and_then(|row| row.after).map(u64::from)
    }

    /// What tells a line of the two columns from the others: its right side, else its left.
    fn split_key(&self, at: usize) -> String {
        self.split.get(at).and_then(|(left, right)| right.or(*left)).map(|at| row_key(&self.rows[at])).unwrap_or_default()
    }

    pub(super) fn has(&self, key: &str) -> bool {
        self.keys.iter().any(|other| other == key)
    }
}

/// What tells a row from the others of its file.
fn row_key(row: &DiffRow) -> String {
    match row_target(row) {
        Some((LineSide::New, line)) => format!("line-{line}"),
        Some((LineSide::Old, line)) => format!("old-{line}"),
        None => format!("hunk-{:?}-{:?}", row.before, row.after),
    }
}

/// How many cells of a fixed font a text takes: a tab goes to the next eighth, a wide character takes two.
fn columns(text: &str) -> usize {
    text.chars().fold(0, |at, letter| match letter {
        '\t' => (at / 8 + 1) * 8,
        letter if u32::from(letter) >= 0x1100 => at + 2,
        _ => at + 1,
    })
}

/// Goes to the line asked for, once: again only when the file changed or another line is asked for.
pub(super) fn go_to(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(open) = app.state.git.opened(id).filter(|open| open.line.is_some()).cloned() else { return };
    let Some(reading) = reading(app, id) else { return };
    let line = open.line.and_then(|line| u32::try_from(line).ok()).unwrap_or_default();
    let now = (open, reading.rows.len());
    if app.git_code.gone_to.get(id) != Some(&now) {
        tx.scroll_center_in_instant(panel(id), format!("line-{line}"));
        app.git_code.gone_to.insert(id.to_owned(), now);
    }
}

pub(super) fn empty(words: &str, theme: &Theme) -> El {
    text(words.to_owned()).font(sizes::BODY).color(theme.colors.text_muted).wrap().w_full().padding(sizes::SPACE_4)
}

pub(super) fn view(app: &Snowkite, id: &str, open: &OpenFile, file: &GitFile, detail: Option<&PrDetail>, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().session.changes;
    if file.binary {
        return empty(words.binary, theme);
    }
    let Some(reading) = reading(app, id).filter(|reading| !reading.rows.is_empty()) else {
        if blanks(app) && !file.patch.is_empty() {
            return empty(t().git.code.only_blanks, theme);
        }
        let status = t().git.work.status.get(file.status.as_str()).unwrap_or_default();
        return empty(if file.truncated { words.too_long } else { status }, theme);
    };
    let width = cx.layout_size(&panel(id)).map_or(cx.window_size().0, |size| size[0]);
    app.git_code.widths.borrow_mut().insert(id.to_owned(), width);
    let cells = ((width - NUMBER - MARGIN - 2.0 * sizes::SPACE_2 - SIGN - GAP) / CELL).max(1.0) as usize;
    // what is said under a line makes it taller: worked out once for the frame, not line by line
    let said: HashSet<String> = detail
        .filter(|_| open.source != Source::Work)
        .into_iter()
        .flat_map(|detail| &detail.threads)
        .filter(|thread| thread.path == open.path)
        .filter_map(|thread| {
            let side = if thread.side == DiffSide::Old { LineSide::Old } else { LineSide::New };
            Some(line_key(&reading.path, side, u32::try_from(thread.line?).ok()?))
        })
        .collect();
    if width >= SPLIT && is_split(app) {
        return split(id, open, file, &reading, said, width, theme);
    }
    let (of_key, of_row, of_guess, whose) = (reading.clone(), reading.clone(), reading.clone(), id.to_owned());
    let lines = col()
        .key("code-lines")
        .w_full()
        .selection_group(true)
        .growth(GrowthSpec::default())
        .virtual_rows(
            reading.rows.len(),
            LINE,
            move |_: &Snowkite, at| Cow::Owned(of_key.rows.get(at).map(row_key).unwrap_or_default()),
            move |app: &Snowkite, at| shown(app, &whose, &of_row, at, &said),
        )
        .virtual_row_estimates(move |_: &Snowkite, at| {
            let hunk = of_guess.rows.get(at)?.kind == Kind::Hunk;
            Some(if hunk { LINE + 8.0 } else { LINE * of_guess.columns[at].div_ceil(cells).max(1) as f32 })
        });
    body(open, file, lines, theme)
}

fn body(open: &OpenFile, file: &GitFile, lines: El, theme: &Theme) -> El {
    let key = format!("code-body {:?} {}", open.source, open.path);
    let body = col().key(key).w_full().grow(1.0).min_h(0.0).pt(sizes::SPACE_1).pb(sizes::SPACE_5).scroll(ScrollSpec::default()).child(lines);
    body.children(file.truncated.then(|| empty(t().session.changes.cut, theme)))
}

pub(super) fn blanks(app: &Snowkite) -> bool {
    app.state.desk.kept("diffBlanks").and_then(Value::as_bool).unwrap_or(false)
}

pub(super) fn is_split(app: &Snowkite) -> bool {
    app.state.desk.kept("diffSplit").and_then(Value::as_bool).unwrap_or(false)
}

/// The two columns: what was on the left, what is on the right.
fn split(id: &str, open: &OpenFile, file: &GitFile, reading: &Rc<Reading>, said: HashSet<String>, width: f32, theme: &Theme) -> El {
    let cells = ((width / 2.0 - NUMBER - HALF_MARGIN - 2.0 * sizes::SPACE_2 - SIGN - GAP) / CELL).max(1.0) as usize;
    let (of_key, of_row, of_guess, whose) = (reading.clone(), reading.clone(), reading.clone(), id.to_owned());
    let lines = col()
        .key("code-split")
        .w_full()
        .selection_group(true)
        .growth(GrowthSpec::default())
        .virtual_rows(reading.split.len(), LINE, move |_: &Snowkite, at| Cow::Owned(of_key.split_key(at)), move |app: &Snowkite, at| shown_split(app, &whose, &of_row, at, &said))
        .virtual_row_estimates(move |_: &Snowkite, at| {
            let (left, right) = *of_guess.split.get(at)?;
            if left.is_some_and(|at| of_guess.rows[at].kind == Kind::Hunk) {
                return Some(LINE + 8.0);
            }
            let tall = |at: Option<usize>| at.map_or(1, |at| of_guess.columns[at].div_ceil(cells).max(1));
            Some(LINE * tall(left).max(tall(right)) as f32)
        });
    body(open, file, lines, theme)
}

fn shown_split(app: &Snowkite, id: &str, reading: &Reading, at: usize, said: &HashSet<String>) -> El {
    let c = &app.look.theme.colors;
    let Some((left, right)) = reading.split.get(at).copied() else { return row() };
    if let Some(at) = left.filter(|at| reading.rows[*at].kind == Kind::Hunk) {
        return shown(app, id, reading, at, said);
    }
    let kept = left.is_some() && left == right;
    let half = |at: Option<usize>, side: LineSide| {
        let half = row().key(if side == LineSide::Old { "before" } else { "after" }).grow(1.0).flex_basis(0.0).min_w(0.0).min_h(LINE).items_start();
        let Some(at) = at else { return half.fill(c.tint_1) };
        let row = &reading.rows[at];
        let number = if side == LineSide::Old { row.before } else { row.after };
        half.child(code_line(app, id, reading, at, number.unwrap_or_default(), side == LineSide::New || !kept, HALF_MARGIN))
    };
    let lines = row().w_full().child(half(left, LineSide::Old)).child(row().w(1.0).self_stretch().fill(c.border)).child(half(right, LineSide::New));
    let places = [left.filter(|_| !kept), right];
    col().w_full().child(lines).children(places.into_iter().flatten().filter_map(|at| under(app, id, reading, at, said)))
}

/// A line, and under it what is said of it.
fn shown(app: &Snowkite, id: &str, reading: &Reading, at: usize, said: &HashSet<String>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let Some(line) = reading.rows.get(at) else { return row() };
    let Some((_, number)) = row_target(line) else {
        let words = text(format!("⋯ {}", line.text)).font(TEXT).color(c.text_muted).wrap().wrap_anywhere().w_full();
        return row().w_full().px(sizes::SPACE_4).py(sizes::SPACE_1).fill(c.tint_1).child(words);
    };
    col().w_full().child(code_line(app, id, reading, at, number, true, MARGIN)).children(under(app, id, reading, at, said))
}

fn target_of(reading: &Reading, at: usize) -> Option<LineComment> {
    let row = reading.rows.get(at)?;
    let (side, line) = row_target(row)?;
    Some(LineComment { path: reading.path.clone(), side, line, code: row.text.clone(), text: String::new() })
}

/// What is said of a line: the threads of its pull request, and the user's own comment.
fn under(app: &Snowkite, id: &str, reading: &Reading, at: usize, said: &HashSet<String>) -> Option<El> {
    let (target, open) = (target_of(reading, at)?, app.state.git.opened(id)?);
    let key = &reading.keys[at];
    let takes = commentable(app, id, open);
    let commented = takes && (editing(app, id).is_some_and(|editing| editing.key() == *key) || app.git_code.comments.of(id).iter().any(|comment| comment.key() == *key));
    if !commented && !said.contains(key) {
        return None;
    }
    let detail = pull_request(app, id, open).and_then(|entry| entry.detail.as_ref()).filter(|_| said.contains(key));
    let on = if target.side == LineSide::Old { DiffSide::Old } else { DiffSide::New };
    let threads = detail.map(|detail| {
        threads_at(&detail.threads, &open.path, &on, target.line.into()).into_iter().map(|thread| thread_card(app, id, detail, thread).max_w(CARD)).collect::<Vec<_>>()
    });
    let under = col().key(format!("under-{key}")).w_full().pl(NUMBER).pr(sizes::SPACE_4).pt(sizes::SPACE_1).pb(sizes::SPACE_2).gap(sizes::SPACE_2);
    Some(under.children(threads.unwrap_or_default()).children(commented.then(|| card(app, id, &target))))
}

/// Pressed, it takes a comment, unless the press was to select its words. `own`: the side its comments are on, which the
/// left of a line kept is not.
fn code_line(app: &Snowkite, id: &str, reading: &Reading, at: usize, number: u32, own: bool, margin: f32) -> El {
    let theme = &app.look.theme;
    let (Some(target), Some(open)) = (target_of(reading, at), app.state.git.opened(id)) else { return row() };
    let takes = own && commentable(app, id, open);
    let hot = own && target.side == LineSide::New && open.line == Some(target.line.into());
    let c = &theme.colors;
    let line = &reading.rows[at];
    let tone = ink(line.kind, theme);
    let label = match target.side {
        LineSide::Old => (t().session.changes.comments.comment_old_line)(target.line.into()),
        LineSide::New => (t().session.changes.comments.comment_line)(target.line.into()),
    };
    let mut all = row().w_full().min_h(LINE).items_start().hover_group();
    if let Some(tone) = tone {
        all = all.fill(tone.alpha(0.09)).child(edge(if hot { c.permission } else { tone.alpha(0.65) }));
    } else if hot {
        all = all.child(edge(c.permission));
    }
    let number = text(number.to_string()).font(TEXT).color(c.tint_4);
    let sign = text(sign(line.kind)).font(TEXT).color(tone.unwrap_or(c.text_muted)).a11y_hidden();
    let colours = coloured(&reading.colours, &reading.places[at], theme);
    let words = text(line.text.clone()).font(TEXT).color(tone.map_or(c.text, |tone| tone.mix(c.text, 0.55))).color_spans_shared(colours.into());
    let words = words.selectable(true).wrap().wrap_anywhere().grow(1.0).min_w(0.0);
    let mut code = row().key("code").grow(1.0).min_w(0.0).min_h(LINE).px(sizes::SPACE_2).items_start().child(row().w(SIGN + GAP).child(sign)).child(words);
    let mut margin = row().w(margin).h(LINE).items_center();
    if takes {
        // a blank line has no words to be called by
        if line.text.trim().is_empty() {
            code = code.label(label.clone());
        }
        let press = {
            let (id, target) = (id.to_owned(), target.clone());
            move |app: &mut Snowkite, tx: &mut Tx| open_field(app, &id, target.clone(), tx)
        };
        code = code.cursor(Cursor::Pointer).on_press(press.clone());
        let button = row().key(format!("comment-{}", reading.keys[at])).size(20.0, 20.0).items_center().justify_center().radius(sizes::RADIUS_SM);
        let button = button.hover_fill(c.tint_2).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus).help(label.clone()).group_opacity(0.0, 1.0);
        let button = button.child(icons::sized(icons::message(), sizes::ICON_XS).color(c.text_muted));
        margin = margin.child(headless::Button::new(button).label(label).on_press(press).build());
    }
    all.child(row().w(NUMBER).px(sizes::SPACE_2).justify_end().child(number)).child(code).child(margin)
}
