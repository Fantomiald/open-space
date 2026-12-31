//! A page that is read (the settings, a form, the tools): its name at the top of a column, and under it groups, each a
//! title over a block of rows with their control on the right.

use rune::{Cursor, El, IntoPressHandler, Span, TextStyle, col, el, rich, row, text};
use rune_kit::headless;

use super::frames::block;
use super::{Button, Tone, digits, link};
use crate::icons;
use crate::theme::{Theme, sizes};

/// How wide the column is at the most, and one with tiles side by side.
pub const COLUMN: f32 = 840.0;
pub const COLUMN_WIDE: f32 = 1016.0;
/// Over the name of the page, and under its last group.
pub const TOP: f32 = 20.0;
const BOTTOM: f32 = 64.0;

/// The top of the page: its name, what is done there at the right, and a line on what it is for.
pub fn head(name: &str, note: Option<&str>, action: Option<El>, theme: &Theme) -> El {
    head_with(name, None, note, action, theme)
}

/// The same, with something right after its name: where its saving stands.
pub fn head_with(name: &str, beside: Option<El>, note: Option<&str>, action: Option<El>, theme: &Theme) -> El {
    let c = &theme.colors;
    let name = text(name.to_owned()).font(sizes::TITLE.tracking(-0.4)).color(c.text).truncate().shrink().role("heading");
    let name = row().w_full().min_h(sizes::CONTROL).gap(12.0).items_center().child(name).children(beside).child(el().grow(1.0)).children(action);
    let note = note.map(|note| text(note.to_owned()).font(sizes::BODY).color(c.text_muted).wrap().max_w(704.0));
    col().w_full().child(name).children(note)
}

/// The column of the page, in the middle of what scrolls: `side` is left on each side of it.
pub fn column(inside: El, most: f32, side: f32) -> El {
    col().w_full().px(side).items_center().child(inside.w_full().max_w(most).pt(TOP).pb(BOTTOM))
}

/// On each side of what a block holds.
pub const BLOCK_SIDE: f32 = 16.0;
/// Over the title of a group.
pub const ABOVE: f32 = 28.0;
/// The title of a group.
pub const GROUP: TextStyle = TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(20.0);
/// A field, a menu of a row.
pub const CONTROL: f32 = 256.0;

pub const fn heavier(style: TextStyle, weight: f32) -> TextStyle {
    TextStyle { weight, ..style }
}

/// What a field is for, over it, where there is no room for a `Row`.
pub fn label(words: &str, theme: &Theme) -> El {
    text(words.to_owned()).font(TITLE).color(theme.colors.text).wrap()
}

/// A field under what it is for, and what to know of it below, in a window that asks for a few things.
pub fn labelled(name: &str, field: El, hint: Option<&str>, theme: &Theme) -> El {
    let hint = hint.filter(|hint| !hint.is_empty()).map(|hint| text(hint.to_owned()).font(HINT).color(theme.colors.text_muted).wrap().w_full());
    col().w_full().gap(6.0).child(label(name, theme).a11y_hidden()).child(field).children(hint)
}

/// One of the ways to go on, in a window that asks which: its mark, its name, and what it is.
pub fn way<M>(key: &str, mark: El, name: &str, about: &str, off: bool, press: impl IntoPressHandler<M>, theme: &Theme) -> El {
    let c = &theme.colors;
    let said = col().grow(1.0).min_w(0.0).gap(2.0).child(text(name.to_owned()).font(sizes::STRONG).color(c.text).wrap());
    let said = said.child(text(about.to_owned()).font(HINT).color(c.text_muted).wrap()).a11y_hidden();
    let body = row().key(key.to_owned()).w_full().padding(12.0).gap(12.0).items_center().radius(sizes::RADIUS_MD).focus_ring(2.0, -2.0, c.focus);
    let body = if off { body.opacity(0.4) } else { body.hover_fill(c.tint_2).cursor(Cursor::Pointer) };
    let body = body.child(mark).child(said).child(icons::sized(icons::chevron_right(), sizes::ICON_SM).color(c.text_muted));
    headless::Button::new(body).label(name.to_owned()).description(about.to_owned()).disabled(off).on_press(press).build()
}

/// The ways of a window, one under the other: their marks are under its words, their ground a little outside.
pub fn ways(all: impl IntoIterator<Item = El>) -> El {
    col().mx(-12.0).gap(2.0).children(all)
}

/// Back to what a window showed before, at the left of its foot: what goes on is on the right.
pub fn back<M>(key: &str, name: &str, press: impl IntoPressHandler<M>, theme: &Theme) -> El {
    row().grow(1.0).child(Button::new(key, name).icon(icons::back()).tone(Tone::Quiet).on_press(press).build(theme))
}

/// The tile a way has its icon in.
pub fn way_mark(mark: El, theme: &Theme) -> El {
    let c = &theme.colors;
    row().size(36.0, 36.0).center().radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2).child(mark)
}

/// Where a step of several is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reached {
    Done,
    Now,
    Later,
}

/// The circle before a step: its number, or a check once it is done.
pub fn step_mark(number: usize, reached: Reached, theme: &Theme) -> El {
    let c = &theme.colors;
    let mark = row().size(STEP, STEP).shrink_by(0.0).center().radius(STEP / 2.0).a11y_hidden();
    let figure = |ink| digits(text(number.to_string()).font(sizes::LABEL)).color(ink);
    match reached {
        Reached::Done => mark.fill(c.reply.alpha(0.14)).child(icons::sized(icons::check(), sizes::ICON_XS).color(c.reply)),
        Reached::Now => mark.fill(c.accent).child(figure(c.accent_text)),
        Reached::Later => mark.border(1.0, c.tint_4).child(figure(c.text_muted)),
    }
}

const STEP: f32 = 24.0;

/// A step of a guide, and the line to the next one: only those under way have something `inside`.
pub fn step(number: usize, title: &str, reached: Reached, last: bool, inside: impl IntoIterator<Item = El>, theme: &Theme) -> El {
    let c = &theme.colors;
    let now = reached == Reached::Now;
    let line = (!last).then(|| el().pin(Some(STEP / 2.0), Some(STEP + 4.0), None, Some(4.0)).w(1.0).fill(c.tint_3));
    let title = text(title.to_owned()).font(if now { sizes::STRONG } else { TITLE }).color(if now { c.text } else { c.text_muted }).wrap().role("heading");
    let head = row().min_h(STEP).items_center().child(title);
    let said = col().grow(1.0).min_w(0.0).pb(if last { 4.0 } else { 20.0 }).gap(8.0).items_start().child(head).children(inside);
    let step = row().w_full().gap(12.0).items_stretch().role("listitem").children(line).child(col().child(step_mark(number, reached, theme))).child(said);
    if now { step.current(rune::Current::Step) } else { step }
}

/// Words with code among them: `(words, whether they are code)`.
pub fn words(parts: &[(&str, bool)], font: TextStyle, theme: &Theme) -> El {
    let (mut all, mut spans) = (String::new(), vec![]);
    for (part, code) in parts {
        let from = all.len();
        all.push_str(part);
        if *code {
            spans.push(Span::new(from, all.len()).mono().bg(theme.colors.canvas, 4.0));
        }
    }
    rich(all, spans).font(font)
}

/// One setting: its title, what it does, and its control on the right, or under them for a wide one.
pub struct Row {
    id: String,
    title: String,
    hint: Vec<El>,
    icon: Option<El>,
    badge: Option<String>,
    controls: Vec<El>,
    wide: bool,
    /// its control stays beside it in a narrow window
    beside: bool,
}

impl Row {
    /// Keyed `setting-<id>`: what a search leads to.
    pub fn new(id: &str, title: &str) -> Self {
        Self { id: id.to_owned(), title: title.to_owned(), hint: vec![], icon: None, badge: None, controls: vec![], wide: false, beside: false }
    }

    pub fn hint(self, said: &str, theme: &Theme) -> Self {
        if said.is_empty() { self } else { self.extra(text(said.to_owned()).font(HINT).color(theme.colors.text_muted).wrap()) }
    }

    /// Under what it does: a state, a warning, a way back.
    pub fn extra(mut self, extra: El) -> Self {
        self.hint.push(extra);
        self
    }

    /// Only for a mark: the rows of the page show no icon.
    pub fn mark(mut self, icon: El) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn badge(mut self, badge: &str) -> Self {
        self.badge = Some(badge.to_owned());
        self
    }

    pub fn control(mut self, control: El) -> Self {
        self.controls.push(control);
        self
    }

    pub fn beside(mut self) -> Self {
        self.beside = true;
        self
    }

    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    /// `stacked`: in a narrow window its controls are under what it does, but for one that stays `beside` it.
    pub fn build(self, theme: &Theme, stacked: bool, lit: bool) -> El {
        let c = &theme.colors;
        let key = format!("setting-{}", self.id);
        let title = text(self.title).key(format!("{key}-title")).font(TITLE).color(c.text).wrap().shrink();
        let title = row().w_full().gap(8.0).items_center().child(title);
        let title = title.children(self.badge.map(|badge| {
            let said = text(badge).font(sizes::SMALL.mono().lh(sizes::TEXT_XS * 1.4)).color(c.text_muted);
            row().px(8.0).py(1.0).radius(9.0).fill(c.tint_1).child(said)
        }));
        let said = col().grow(1.0).min_w(0.0).max_w(736.0).gap(2.0).child(title).children(self.hint.into_iter().map(|hint| hint.max_w(640.0)));
        let mark = self.icon.map(|icon| {
            let icon = icons::sized(icon, sizes::ICON_MD).color(c.text_secondary);
            row().size(32.0, 32.0).items_center().justify_center().radius(sizes::RADIUS_SM).fill(c.field).border(1.0, c.line).child(icon)
        });
        // lit at once, then out slowly
        let light =
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(c.flash).opacity(if lit { 1.0 } else { 0.0 }).opacity_motion(sizes::ease(if lit { 0.0 } else { 0.96 }));
        let body = col().key(key).w_full().min_h(56.0).px(BLOCK_SIDE).py(12.0).justify_center().child(light);
        let line = row().w_full().items_center().gap(if mark.is_some() { 12.0 } else { 0.0 }).children(mark).child(said);
        if self.controls.is_empty() {
            return body.child(line);
        }
        if self.wide || stacked && !self.beside {
            return body.gap(8.0).child(line).child(col().w_full().gap(8.0).items_start().children(self.controls));
        }
        let controls = row().gap(8.0).items_center().justify_end().children(self.controls);
        body.child(row().w_full().gap(32.0).items_center().child(line.grow(1.0).min_w(0.0)).child(controls))
    }
}

pub const HINT: TextStyle = sizes::SMALL;
const TITLE: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING);

/// Rows in a block, a hairline between them.
pub fn rows(rows: impl IntoIterator<Item = El>, theme: &Theme) -> El {
    let mut body = block(theme);
    for (at, one) in rows.into_iter().enumerate() {
        body = body.children((at > 0).then(|| inset(theme).key(format!("line-{at}")))).child(one);
    }
    body
}

/// Rows of what is at the right of a page, a hairline between them: its frame is the one of the page.
pub fn between(rows: impl IntoIterator<Item = El>, theme: &Theme) -> El {
    let mut body = col().w_full();
    for (at, one) in rows.into_iter().enumerate() {
        body = body.children((at > 0).then(|| inset(theme))).child(one);
    }
    body
}

/// Between two rows of a block.
pub fn inset(theme: &Theme) -> El {
    col().w_full().px(BLOCK_SIDE).child(el().w_full().h(1.0).fill(theme.colors.tint_2))
}

/// The title of a group and its rows, as the sections drawn by other screens have them too. Keyed `group-<id>`: what
/// the links at the top of the section scroll to.
pub fn group(id: &str, title: Option<&str>, body: El, theme: &Theme) -> El {
    group_with(id, title, Around::default(), body, theme)
}

/// What a group has outside its block: how many it holds after its title, what is said of it under it, and what is done
/// with it at the right.
#[derive(Default)]
pub struct Around {
    pub count: Option<usize>,
    pub note: Option<String>,
    pub action: Option<El>,
}

pub fn group_with(id: &str, title: Option<&str>, around: Around, body: El, theme: &Theme) -> El {
    let title = title.map(|title| {
        let title = text(title.to_owned()).font(GROUP).color(theme.colors.text).truncate().shrink().min_w(0.0).role("heading");
        let count = around.count.map(|count| digits(text(count.to_string()).font(HINT)).color(theme.colors.text_muted));
        // a button is taller than the title, which keeps its place
        let line = row().key(format!("group-{id}")).w_full().pt(ABOVE).h(ABOVE + GROUP.line_height).gap(8.0).items_center().child(title).children(count);
        let line = line.children(around.action.map(|action| row().grow(1.0).justify_end().child(action)));
        let note = around.note.map(|note| text(note).font(HINT).color(theme.colors.text_muted).wrap().max_w(640.0));
        col().w_full().gap(4.0).child(line).children(note)
    });
    col().key(format!("groups-{id}")).w_full().role("group").pt(if title.is_none() { ABOVE } else { 0.0 }).gap(10.0).children(title).child(body)
}

/// Something to know, at the top of the settings.
pub fn banner(key: &str, icon: El, title: &str, hint: &str, action: Option<El>, theme: &Theme) -> El {
    let c = &theme.colors;
    let said = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title.to_owned()).font(TITLE).color(c.text).wrap())
        .child(text(hint.to_owned()).font(sizes::SMALL).color(c.text_muted).wrap());
    let icon = icons::sized(icon, sizes::ICON_MD).color(c.heat_4);
    let body = row().key(key.to_owned()).role("status").w_full().pl(24.0).pr(16.0).py(16.0).gap(12.0).items_center();
    body.radius(sizes::RADIUS_LG).fill(c.heat_4.alpha(0.09)).border(1.0, c.heat_4.alpha(0.45)).child(icon).child(said).children(action)
}

/// Words that lead somewhere, under what a row says.
pub fn quiet<M>(key: &str, said: &str, press: impl IntoPressHandler<M>, theme: &Theme) -> El {
    row().pt(2.0).child(link(key, said, press, theme))
}
