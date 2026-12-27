//! The short diff of one edit, as the conversation and a permission question show it: what was done to which file, how
//! many lines went in and out, then its numbered lines, coloured by the file's language.

use std::ops::Range;

use rune::{Color, ColorSpan, Cursor, Cx, El, TextStyle, Tx, col, el, row, text};
use rune_kit::diff::{FileDiff as Compared, LineKind};
use rune_kit::headless;
use rune_kit::syntax::{Highlight, Highlighter, Paint, Syntax, lang_for_path};
use snowkite_core::help::format::{Locale, short_count};
use snowkite_core::protocol::{DiffHunk, FileDiff};
use snowkite_core::state::thread::diff::{DiffHunk as Hunk, EditRow, Kind, edit_rows};
use snowkite_core::words::{locale, t};

use crate::Snowkite;
use crate::kit::digits;
use crate::theme::{Theme, sizes};

/// The font of the lines, and the width of one of its characters.
pub const CODE: TextStyle = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).lh(18.0).mono();
pub const CELL: f32 = sizes::TEXT_XS * 0.6;
/// The sign before a line.
pub const SIGN: f32 = CELL * 1.2;
const LINE: f32 = 18.0;

/// The rows shown before "… +N lines" opens the rest.
const SHOWN: usize = 40;
/// Where the words start in a conversation read as a terminal, after the dot, and the room of the corner before a summary.
const COLUMN: f32 = 28.0;
const CORNER: f32 = 24.0;

/// The colour of a line added or removed.
pub fn ink(kind: Kind, theme: &Theme) -> Option<Color> {
    match kind {
        Kind::Add => Some(theme.colors.reply),
        Kind::Remove => Some(theme.colors.error),
        Kind::Context | Kind::Hunk => None,
    }
}

pub fn sign(kind: Kind) -> &'static str {
    match kind {
        Kind::Add => "+",
        Kind::Remove => "−",
        Kind::Context | Kind::Hunk => " ",
    }
}

/// How wide a column of numbers is.
fn number_width(digits: usize) -> f32 {
    2.0 * sizes::SPACE_2 + digits as f32 * CELL
}

/// The bar at the left of a line that says something of it.
pub fn edge(ink: Color) -> El {
    el().pin(Some(0.0), Some(0.0), None, Some(0.0)).w(2.0).fill(ink)
}

/// "+12 −3", in two colours; `cut` for a chip: "+11k −2k".
pub fn counts(added: u64, removed: u64, cut: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let shown = |count: u64| if cut { short_count(if locale() == "fr" { Locale::Fr } else { Locale::En }, count) } else { count.to_string() };
    let part = |words: String, ink: Color| digits(text(words).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(ink).a11y_hidden());
    let said = (t().session.changes.line_counts)(added as f64, removed as f64);
    row().gap(3.0).items_center().role("img").label(said).child(part(format!("+{}", shown(added)), c.reply)).child(part(format!("−{}", shown(removed)), c.error))
}

/// [`counts`] where only the context is at hand: in the colours of the style Snowkite starts with, light or dark.
pub fn line_counts(added: u64, removed: u64, _: &mut Cx<Snowkite>) -> El {
    counts(added, removed, false, &Theme::default())
}

/// The short diff from a file's two texts.
pub fn short(app: &Snowkite, path: &str, before: &str, after: &str, _: &mut Cx<Snowkite>) -> El {
    let compared = Compared::from_texts(path, before, after);
    let hunks = compared.hunks.iter().map(|hunk| DiffHunk {
        old_start: hunk.old_start.into(),
        new_start: hunk.new_start.into(),
        lines: hunk
            .lines
            .iter()
            .map(|line| {
                let sign = match line.kind {
                    LineKind::Added => '+',
                    LineKind::Removed => '-',
                    LineKind::Context => ' ',
                };
                format!("{sign}{}", line.text)
            })
            .collect(),
    });
    let diff = FileDiff {
        path: path.to_owned(),
        created: before.is_empty(),
        added: compared.additions() as u64,
        removed: compared.deletions() as u64,
        hunks: hunks.collect(),
        truncated: false,
    };
    edit(app, &format!("edit-{path}"), &diff)
}

fn token(kind: Syntax, theme: &Theme) -> Option<Color> {
    let c = &theme.colors;
    match kind {
        Syntax::Keyword => Some(c.compact),
        Syntax::String | Syntax::Inserted => Some(c.reply),
        Syntax::Regex | Syntax::Link => Some(c.peer),
        Syntax::Comment | Syntax::Punctuation | Syntax::Operator => Some(c.text_muted),
        Syntax::Type => Some(c.working),
        Syntax::Number => Some(c.permission),
        Syntax::Property => Some(c.text),
        Syntax::Heading => Some(c.accent),
        Syntax::Deleted => Some(c.error),
        _ => None,
    }
}

/// The colours of one line, `line` being where it is in the code read whole.
pub fn coloured(found: &[Highlight], line: &Range<usize>, theme: &Theme) -> Vec<ColorSpan> {
    let first = found.partition_point(|(range, _)| range.end <= line.start);
    let inside = found[first..].iter().take_while(|(range, _)| range.start < line.end);
    inside
        .filter_map(|(range, paint)| {
            let Paint::Kind(kind) = paint else { return None };
            let (from, to) = (range.start.max(line.start) - line.start, range.end.min(line.end) - line.start);
            Some(ColorSpan::new(u32::try_from(from).ok()?, u32::try_from(to).ok()?, token(*kind, theme)?))
        })
        .collect()
}

/// An edit as Claude Code shows it: "Update(path)", how much went in and out, its lines. `key`: its own in the window,
/// under which it is remembered that it is shown whole.
pub fn edit(app: &Snowkite, key: &str, diff: &FileDiff) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.feed.diff;
    let terminal = app.look.choice().terminal_thread;
    // "⎿", drawn: the one of the fonts is too small
    let corner = || row().w(18.0).pl(5.0).pt(2.0).child(el().size(6.0, 12.0).border_sides([0.0, 0.0, 1.0, 1.0], c.text_muted));
    let small = |words: String| {
        let words = text(words).font(sizes::SMALL).color(c.text_muted).wrap().grow(1.0).min_w(0.0);
        row().w_full().pl(if terminal { COLUMN } else { sizes::SPACE_3 }).pr(sizes::SPACE_3).items_start().children(terminal.then(corner)).child(words)
    };
    let summary = if diff.created { (words.wrote)(diff.added as f64) } else { (words.changed)(diff.added as f64, diff.removed as f64) };
    let name = if diff.created { words.write } else { words.update };
    let head = text(format!("{name}({})", diff.path)).font(sizes::CODE).color(c.text).spans(vec![rune::Span::new(0, name.len()).weight(sizes::SEMIBOLD)]);
    let dot = terminal.then(|| el().key(format!("{key}-dot")).size(8.0, 8.0).radius(4.0).fill(c.reply));
    let dot = dot.map(|dot| row().w(COLUMN).h(sizes::CODE.line_height).pl(sizes::SPACE_2).items_center().child(dot));
    let head = head.wrap().wrap_anywhere().grow(1.0).min_w(0.0);
    let head = row().w_full().items_start().pr(12.0).py(8.0).border_sides([0.0, 0.0, 1.0, 0.0], c.tint_2).children(dot).child(head);

    let number = |number: u64| u32::try_from(number).unwrap_or(u32::MAX);
    let hunks: Vec<Hunk> = diff.hunks.iter().map(|hunk| Hunk { old_start: number(hunk.old_start), new_start: number(hunk.new_start), lines: hunk.lines.clone() }).collect();
    let rows = edit_rows(&hunks);
    let open = app.changes.whole.contains(key);
    let count = if open { rows.len() } else { rows.len().min(SHOWN) };
    let code = rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>().join("\n");
    let found = lang_for_path(&diff.path).map(|language| Highlighter::builtin().highlight(Some(language), &code)).unwrap_or_default();
    let width = number_width(rows[..count].iter().filter_map(|row| row.number).max().map_or(1, |most| most.to_string().len()));
    let mut start = 0;
    let lines = rows[..count].iter().map(|line| {
        let range = start..start + line.text.len();
        start = range.end + 1;
        edit_line(line, coloured(&found, &range, theme), width, terminal, theme)
    });
    // the lines go sideways together, as wide as the longest
    let last = rows.len() <= SHOWN && !diff.truncated;
    let lines = row()
        .key(format!("{key}-lines"))
        .w_full()
        .pb(if last { 8.0 } else { 0.0 })
        .fill(if terminal { Color::TRANSPARENT } else { c.shade_2 })
        .scroll_x()
        .child(col().grow(1.0).selection_group(true).children(lines.collect::<Vec<_>>()));

    let more = (rows.len() > SHOWN).then(|| {
        let said = if open { words.less.to_owned() } else { (words.more)((rows.len() - SHOWN) as f64) };
        let toggled = key.to_owned();
        let visual = row()
            .key(format!("{key}-more"))
            .ml(if terminal { COLUMN + CORNER } else { sizes::SPACE_3 })
            .radius(sizes::RADIUS_XS)
            .cursor(Cursor::Pointer)
            .focus_ring(2.0, 0.0, c.focus)
            .hover_group();
        let visual = visual.child(text(said.clone()).font(CODE).color(c.text_muted).group_color(c.text).a11y_hidden());
        let press = move |app: &mut Snowkite, _: &mut Tx| {
            if !app.changes.whole.remove(&toggled) {
                app.changes.whole.insert(toggled.clone());
            }
        };
        row().w_full().child(headless::Button::new(visual).label(said).expanded(open).on_press(press).build())
    });
    let all =
        col().key(key.to_owned()).w_full().gap(2.0).pb(if last { 0.0 } else { 8.0 }).radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD).fill(c.canvas).border(1.0, c.tint_2);
    let all = all.child(head).child(col().w_full().pt(8.0).child(small(summary))).child(col().w_full().pl(if terminal { COLUMN } else { 0.0 }).child(lines)).children(more);
    all.children(diff.truncated.then(|| small(words.cut.to_owned())))
}

fn edit_line(line: &EditRow, spans: Vec<ColorSpan>, width: f32, terminal: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let tone = ink(line.kind, theme);
    let hunk = line.kind == Kind::Hunk;
    let shown = if hunk { "⋮".to_owned() } else { line.number.map(|number| number.to_string()).unwrap_or_default() };
    // a terminal has the number and the sign of a line that changed in the colour of its words
    let plain = (terminal && tone.is_some()).then_some(c.text);
    let number = row().w(width).px(sizes::SPACE_2).justify_end().child(text(shown).font(CODE).color(if hunk { c.text_muted } else { plain.unwrap_or(c.tint_4) }));
    let sign = row().w(SIGN + CELL).child(text(if hunk { "" } else { sign(line.kind) }).font(CODE).color(plain.or(tone).unwrap_or(c.text_muted)).a11y_hidden());
    let words = text(line.text.clone()).font(CODE).color(tone.map_or(c.text, |tone| tone.mix(c.text, 0.55))).color_spans_shared(spans.into()).selectable(true);
    let mut all = row().w_full().min_h(LINE).items_center();
    if let Some(tone) = tone {
        all = all.fill(tone.alpha(0.09)).child(edge(tone.alpha(0.65)));
    } else if hunk {
        all = all.min_h(if terminal { LINE } else { 26.0 }).fill(c.tint_1);
    }
    all.child(number).child(row().px(sizes::SPACE_2).child(sign).child(words))
}
