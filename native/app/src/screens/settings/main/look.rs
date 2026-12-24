//! What a section of the settings is made of, as `src/design/redesign-settings.css` lays it out: a title, a hairline, and
//! flat rows with their control on the right.

use rune::{Cursor, El, IntoPressHandler, Span, TextStyle, col, el, rich, row, text};
use rune_kit::headless;

use crate::icons;
use crate::kit::ring;
use crate::theme::{Theme, sizes};

/// The widest a window is to be laid out as on a phone: one thing at a time.
pub const PHONE: f32 = 640.0;
/// The widest without what is on this page, on the right.
pub const NARROW: f32 = 960.0;
/// On each side of what is written, in a narrow window: the lines go to the edges.
pub const PHONE_SIDE: f32 = 24.0;
/// A field, a menu of a row.
pub const CONTROL: f32 = 256.0;

pub const fn heavier(style: TextStyle, weight: f32) -> TextStyle {
    TextStyle { weight, ..style }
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
    config: Option<&'static str>,
    controls: Vec<El>,
    wide: bool,
    sub: bool,
    /// its control stays beside it in a narrow window
    beside: bool,
}

impl Row {
    /// Keyed `setting-<id>`: what a search leads to.
    pub fn new(id: &str, title: &str) -> Self {
        Self { id: id.to_owned(), title: title.to_owned(), hint: vec![], icon: None, badge: None, config: None, controls: vec![], wide: false, sub: false, beside: false }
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

    /// Its name in Claude Code's own /config.
    pub fn config(mut self, name: Option<&'static str>) -> Self {
        self.config = name;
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

    /// It depends on the one before.
    pub fn under(mut self, sub: bool) -> Self {
        self.sub = sub;
        self
    }

    pub fn build(self, theme: &Theme, phone: bool, lit: bool) -> El {
        let c = &theme.colors;
        let key = format!("setting-{}", self.id);
        let chip = |said: String, radius: f32| {
            let said = text(said).font(sizes::CAPTION.mono().lh(sizes::TEXT_2XS)).color(c.text_faint);
            row().h(sizes::HEIGHT_TAG).px(4.0).items_center().radius(radius).fill(c.tint_1).child(said)
        };
        let title = text(self.title).key(format!("{key}-title")).font(if phone { heavier(sizes::READING, sizes::MEDIUM) } else { TITLE }).color(c.text).wrap().shrink();
        let title = row().w_full().gap(8.0).items_center().child(title);
        let title = title.children(self.badge.map(|badge| {
            let said = text(badge).font(sizes::SMALL.mono().lh(sizes::TEXT_XS * 1.4)).color(c.text_muted);
            row().px(8.0).py(1.0).radius(9.0).fill(c.tint_1).child(said)
        }));
        let title = title.children(self.config.map(|name| chip("/config".into(), sizes::RADIUS_XS).help(format!("/config: {name}"))));
        let said = col().grow(1.0).min_w(0.0).max_w(736.0).gap(2.0).child(title).children(self.hint.into_iter().map(|hint| hint.max_w(640.0)));
        let mark = self.icon.map(|icon| {
            let icon = icons::sized(icon, sizes::ICON_MD).color(c.text_secondary);
            row().size(32.0, 32.0).items_center().justify_center().radius(sizes::RADIUS_SM).fill(c.field).border(1.0, c.line).child(icon)
        });
        // lit at once, then out slowly
        let light = el().absolute(0.0, 0.0).w_full().h_full().fill(c.flash).opacity(if lit { 1.0 } else { 0.0 }).opacity_motion(sizes::ease(if lit { 0.0 } else { 0.96 }));
        let body = col().key(key).w_full().min_h(56.0).justify_center().child(light);
        let body = if phone { body.px(PHONE_SIDE).py(12.0) } else { body.py(14.0) };
        let body = if self.sub { body.pl(if phone { PHONE_SIDE + 16.0 } else { 16.0 }) } else { body };
        let line = row()
            .w_full()
            .items_center()
            .gap(if mark.is_none() {
                0.0
            } else if phone {
                12.0
            } else {
                32.0
            })
            .children(mark)
            .child(said);
        if self.controls.is_empty() {
            return body.child(line);
        }
        let under = self.wide || phone && !self.beside;
        if under {
            return body.gap(if self.wide { 12.0 } else { 4.0 }).child(line).child(col().w_full().gap(8.0).items_start().children(self.controls));
        }
        let controls = row().gap(8.0).items_center().justify_end().children(self.controls);
        body.child(row().w_full().gap(32.0).items_center().child(line.grow(1.0).min_w(0.0)).child(controls))
    }
}

pub const HINT: TextStyle = sizes::SMALL;
const TITLE: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING);

/// Rows one under the other, a hairline between them.
pub fn rows(rows: impl IntoIterator<Item = El>, theme: &Theme, phone: bool) -> El {
    let c = &theme.colors;
    let line = |color| el().w_full().h(1.0).fill(color);
    let mut body = if phone { col().w_full() } else { col().w_full().child(line(c.tint_4)) };
    for (at, one) in rows.into_iter().enumerate() {
        body = if at > 0 { body.child(line(if phone { c.border } else { c.tint_1 })) } else { body };
        body = body.child(one);
    }
    if phone { body.child(line(c.border)) } else { body }
}

/// The title of a group and its rows, as the sections drawn by other screens have them too. Keyed `group-<id>`: what
/// "On this page" scrolls to. `first`: nothing is above it but the intro.
pub fn group(id: &str, title: Option<&str>, body: El, first: bool, theme: &Theme, phone: bool) -> El {
    let title = title.map(|title| {
        let font = TextStyle::new(sizes::TEXT_LG, sizes::SEMIBOLD).lh(24.0);
        let title = text(title.to_owned()).font(font).color(theme.colors.text).role("heading");
        let title = row()
            .key(format!("group-{id}"))
            .w_full()
            .pt(if phone {
                24.0
            } else if first {
                32.0
            } else {
                40.0
            })
            .child(title);
        if phone { title.px(PHONE_SIDE) } else { title }
    });
    col().key(format!("groups-{id}")).w_full().role("group").pt(if title.is_none() && !phone { 12.0 } else { 0.0 }).gap(if phone { 4.0 } else { 12.0 }).children(title).child(body)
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

/// Words that lead somewhere, with no ground until pointed at.
pub fn quiet<M>(key: &str, said: &str, press: impl IntoPressHandler<M>, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = text(said.to_owned()).font(sizes::SMALL).color(c.text_faint).group_color(c.text_secondary).a11y_hidden();
    let body = row().key(key.to_owned()).h(20.0).px(6.0).items_center().radius(sizes::RADIUS_SM).hover_fill(c.tint_1).hover_group().cursor(Cursor::Pointer).child(words);
    // its words are under those above, its ground a little outside
    let button = headless::Button::new(ring(body, theme)).label(said.to_owned()).on_press(press).build();
    row().pt(4.0).child(button.ml(-6.0))
}
