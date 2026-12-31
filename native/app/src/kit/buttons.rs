//! Buttons, with words or an icon alone.

use rune::{Color, Cursor, El, IntoPressHandler, Shadow, TextStyle, TxHandler, row, text};
use rune_kit::headless;

use super::{dot, ring};
use crate::icons;
use crate::theme::{DESTROY, Theme, sizes};

/// What a button is for. The accent is for the one main action of a place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Secondary,
    Primary,
    /// no ground until pointed at
    Quiet,
    Danger,
    /// what does it, in the window that asks first
    Destroy,
}

/// The ground of a control, what it turns to when pointed at, the colour of its words, and what they turn to.
struct Paint {
    fill: Color,
    hover: Color,
    ink: Color,
    ink_hover: Color,
    edge: Option<Shadow>,
}

impl Tone {
    fn paint(self, theme: &Theme) -> Paint {
        let c = &theme.colors;
        let edge = |color| Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color, inset: true };
        match self {
            Self::Secondary => Paint { fill: c.tint_2, hover: c.tint_3, ink: c.text, ink_hover: c.text, edge: Some(edge(c.tint_2)) },
            Self::Primary => Paint {
                fill: c.accent,
                hover: c.accent.mix(c.accent_text, 0.12),
                ink: c.accent_text,
                ink_hover: c.accent_text,
                edge: Some(Shadow { y: 1.0, spread: 0.0, ..edge(c.tint_4) }),
            },
            Self::Quiet => Paint { fill: Color::TRANSPARENT, hover: c.tint_2, ink: c.text_secondary, ink_hover: c.text, edge: None },
            Self::Destroy => Paint {
                fill: *DESTROY,
                hover: DESTROY.mix(Color::WHITE, 0.1),
                ink: Color::WHITE,
                ink_hover: Color::WHITE,
                edge: Some(Shadow { y: 1.0, spread: 0.0, ..edge(Color::WHITE.alpha(0.16)) }),
            },
            Self::Danger => Paint { fill: c.error.alpha(0.12), hover: c.error.alpha(0.18), ink: c.error, ink_hover: c.error, edge: None },
        }
    }
}

/// A button: `Button::new("save", words.save).tone(Tone::Primary).on_press(..).build(&theme)`.
pub struct Button {
    key: String,
    name: String,
    icon: Option<El>,
    /// after the words: a key, a count, a chevron
    after: Option<El>,
    after_icon: Option<El>,
    icon_only: bool,
    tone: Tone,
    small: bool,
    disabled: bool,
    busy: bool,
    refused: Option<String>,
    pressed: Option<bool>,
    held: bool,
    among: bool,
    flush: bool,
    news: Option<Color>,
    help: Option<String>,
    press: Option<TxHandler>,
}

/// A button that is an icon alone: `name` is read out, and shown when it is pointed at.
pub fn icon_button(key: impl Into<String>, name: impl Into<String>, icon: El) -> Button {
    Button { icon_only: true, tone: Tone::Quiet, ..Button::new(key, name) }.icon(icon)
}

impl Button {
    pub fn new(key: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            icon: None,
            after: None,
            after_icon: None,
            icon_only: false,
            tone: Tone::default(),
            small: false,
            disabled: false,
            busy: false,
            refused: None,
            pressed: None,
            held: false,
            among: false,
            flush: false,
            news: None,
            help: None,
            press: None,
        }
    }

    pub fn icon(mut self, icon: El) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn after(mut self, after: El) -> Self {
        self.after = Some(after);
        self
    }

    pub fn after_icon(mut self, icon: El) -> Self {
        self.after_icon = Some(icon);
        self
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// What it started is not over: its icon turns, it keeps the keyboard, and a press does nothing.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// It cannot act yet, and `why` says so: it stays in the order of the keyboard. Write `why` beside it as well.
    pub fn refused(mut self, why: impl Into<String>) -> Self {
        self.refused = Some(why.into());
        self
    }

    /// One that stays on.
    pub fn pressed(mut self, pressed: bool) -> Self {
        self.pressed = Some(pressed);
        self
    }

    pub fn held(mut self, held: bool) -> Self {
        self.held = true;
        self.pressed(held)
    }

    /// One of several that may each be on, side by side: the days of a week, what a run may do.
    pub fn among(mut self, on: bool) -> Self {
        self.among = true;
        self.pressed(on)
    }

    /// A quiet one at the start of a line: its icon, or its words, are under what is over it.
    pub fn flush(mut self) -> Self {
        self.flush = true;
        self
    }

    /// A dot at its corner: what it opens has something new, or at work.
    pub fn news(mut self, ink: Option<Color>) -> Self {
        self.news = ink;
        self
    }

    /// Shown when it is pointed at, for what its name does not say.
    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn on_press<M>(mut self, press: impl IntoPressHandler<M>) -> Self {
        self.press = Some(press.into_tx_handler());
        self
    }

    pub fn build(self, theme: &Theme) -> El {
        let c = &theme.colors;
        let mut paint = self.tone.paint(theme);
        if self.disabled && self.tone == Tone::Primary {
            paint = Paint { ink: c.text_muted, ink_hover: c.text_muted, edge: None, ..Tone::Secondary.paint(theme) };
        }
        if self.among {
            let on = self.pressed == Some(true);
            let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: if on { c.accent.alpha(0.5) } else { c.tint_2 }, inset: true };
            let (fill, hover) = if on { (c.tint_2, c.tint_3) } else { (Color::TRANSPARENT, c.tint_1) };
            paint = Paint { fill, hover, ink: if on { c.text } else { c.text_muted }, ink_hover: c.text, edge: Some(edge) };
        } else if self.pressed == Some(true) && !self.held && self.tone != Tone::Primary {
            let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.accent.alpha(0.5), inset: true };
            paint = Paint { ink: c.accent, ink_hover: c.accent, edge: Some(edge), ..paint };
        }
        if self.icon_only && self.tone == Tone::Danger {
            paint = Paint { fill: Color::TRANSPARENT, hover: c.error.alpha(0.12), ink: c.text_secondary, ..paint };
        }
        let idle = !self.disabled && !self.busy && self.refused.is_none();
        let (height, padding, radius) = if self.small { (sizes::HEIGHT_SMALL, 8.0, sizes::RADIUS_SM) } else { (sizes::HEIGHT, 10.0, sizes::RADIUS_MD) };
        let mut body = row().h(height).items_center().justify_center().gap(6.0).radius(radius).fill(paint.fill).hover_group();
        body = if self.icon_only { body.w(height) } else { body.px(padding).w_fit().shrink().max_w_full() };
        body = if self.flush { body.ml(-padding) } else { body };
        if let Some(edge) = paint.edge {
            body = body.box_shadow(edge);
        }
        if idle {
            body = body.hover_fill(paint.hover).press_offset(0.0, 1.0).cursor(Cursor::Pointer);
        }
        let inked = |icon: El| icon.color(paint.ink).group_color(if idle { paint.ink_hover } else { paint.ink });
        let size = if self.icon_only && !self.small { sizes::ICON_MD } else { sizes::ICON_SM };
        let tinted = |icon: El| inked(icons::sized(icon, size));
        let icon = if self.busy { Some(tinted(icons::starting())) } else { self.icon.map(tinted) };
        body = body.children(icon);
        if !self.icon_only {
            let words = text(self.name.clone()).key("words").font(sizes::LABEL).color(paint.ink).group_color(if idle { paint.ink_hover } else { paint.ink });
            body = body.child(words.truncate().shrink().a11y_hidden());
        }
        let corner = if self.small { 3.0 } else { 4.0 };
        body = body.children(self.news.map(|ink| dot(ink).key(format!("{}-dot", self.key)).pin(None, Some(corner), Some(corner), None).a11y_hidden()));
        body = body.children(self.after.map(|after| after.a11y_hidden()));
        body = body.children(self.after_icon.map(|icon| inked(icon).a11y_hidden()));
        body = match (self.help.clone().or(self.refused.clone()), self.icon_only) {
            (Some(help), _) => body.help(help),
            (None, true) => body.help(self.name.clone()),
            (None, false) => body.help_when_descendant_truncated("words", self.name.clone(), None),
        };
        if self.disabled && self.tone != Tone::Primary || self.refused.is_some() {
            body = body.opacity(0.4);
        }
        let mut button =
            headless::Button::new(ring(body, theme).busy(self.busy).key(self.key)).label(self.name).disabled(self.disabled).aria_disabled(self.busy || self.refused.is_some());
        if let Some(said) = self.refused.or(self.help) {
            button = button.description(said);
        }
        if let Some(pressed) = self.pressed {
            button = button.pressed(pressed);
        }
        if let Some(press) = self.press {
            button = button.on_press(press);
        }
        button.build()
    }
}

/// Words that lead somewhere, beside a title or under a line: no ground, whatever is done with them.
pub fn link<M>(key: impl Into<String>, name: &str, press: impl IntoPressHandler<M>, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = text(name.to_owned()).font(sizes::LABEL).color(c.text_muted).group_color(c.text).nowrap().a11y_hidden();
    let body = row().h(20.0).shrink_by(0.0).items_center().radius(sizes::RADIUS_XS).hover_group().cursor(Cursor::Pointer).child(words);
    headless::Button::new(ring(body, theme).key(key.into())).label(name.to_owned()).on_press(press).build()
}

/// What makes a new one of what a page or a group holds: a plus cut in a tile of the accent. The only button that does,
/// at the right of a title, or as wide as the list it is over (`wide`, with its shortcut).
pub struct Create {
    key: String,
    name: String,
    on: bool,
    wide: bool,
    disabled: bool,
    help: Option<String>,
    icon: Option<El>,
    after: Option<El>,
}

impl Create {
    pub fn new(key: impl Into<String>, name: impl Into<String>) -> Self {
        Self { key: key.into(), name: name.into(), on: false, wide: false, disabled: false, help: None, icon: None, after: None }
    }

    /// What it makes is being made.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    pub fn wide(mut self, after: Option<El>) -> Self {
        (self.wide, self.after) = (true, after);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// In the place of the plus, while it works.
    pub fn icon(mut self, icon: Option<El>) -> Self {
        self.icon = icon;
        self
    }

    pub fn body(self, theme: &Theme) -> El {
        let c = &theme.colors;
        let (side, plus) = if self.wide { (20.0, sizes::ICON_XS) } else { (16.0, 10.0) };
        let tile = row().size(side, side).center().radius(if self.wide { sizes::RADIUS_SM } else { sizes::RADIUS_XS }).fill(c.accent);
        let tile = self.icon.unwrap_or_else(|| tile.child(icons::sized(icons::plus(), plus).color(c.accent_text)));
        let edge = |y: f32, spread: f32, color| Shadow { x: 0.0, y, blur: 0.0, spread, color, inset: true };
        let body = row().key(self.key).items_center().radius(sizes::RADIUS_MD).fill(if self.on { c.tint_2 } else { c.tint_1 });
        let body = body.box_shadow(edge(0.0, 1.0, c.tint_2)).box_shadow(edge(1.0, 0.0, c.tint_1)).focus_ring(2.0, 0.0, c.focus);
        let body = if self.wide { body.w_full().h(sizes::HEIGHT_LARGE).px(8.0).gap(8.0) } else { body.h(sizes::HEIGHT).shrink_by(0.0).pl(6.0).pr(10.0).gap(6.0) };
        let body = if self.disabled { body.opacity(0.5) } else { body.hover_fill(c.tint_2).cursor(Cursor::Pointer) };
        let name = text(self.name).font(TextStyle::new(if self.wide { sizes::TEXT_SM } else { sizes::TEXT_XS }, sizes::MEDIUM)).color(c.text).nowrap().a11y_hidden();
        let body = body.child(tile).child(if self.wide { name.truncate().shrink().min_w(0.0) } else { name });
        let body = body.children(self.after.map(|after| row().grow(1.0).justify_end().child(after)));
        self.help.into_iter().fold(body, El::help)
    }

    /// For what opens a menu under it.
    pub fn build(self, theme: &Theme) -> El {
        self.on_press(|_: &mut crate::Snowkite, _: &mut rune::Tx| {}, theme)
    }

    pub fn on_press<M>(self, press: impl IntoPressHandler<M>, theme: &Theme) -> El {
        let (name, off, on) = (self.name.clone(), self.disabled, self.on);
        headless::Button::new(self.body(theme)).label(name).disabled(off).pressed(on).on_press(press).build()
    }
}
