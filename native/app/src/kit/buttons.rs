//! Buttons, with words or an icon alone.

use rune::{Color, Cursor, El, IntoPressHandler, Shadow, TxHandler, row, text};
use rune_kit::headless;

use super::ring;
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
        if self.pressed == Some(true) && !self.held && self.tone != Tone::Primary {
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
        if let Some(edge) = paint.edge {
            body = body.box_shadow(edge);
        }
        if idle {
            body = body.hover_fill(paint.hover).press_offset(0.0, 1.0).cursor(Cursor::Pointer);
        }
        let inked = |icon: El| icon.color(paint.ink).group_color(if idle { paint.ink_hover } else { paint.ink });
        let tinted = |icon: El| inked(icons::sized(icon, sizes::ICON_SM));
        let icon = if self.busy { Some(tinted(icons::starting())) } else { self.icon.map(tinted) };
        body = body.children(icon);
        if !self.icon_only {
            let words = text(self.name.clone()).key("words").font(sizes::LABEL).color(paint.ink).group_color(if idle { paint.ink_hover } else { paint.ink });
            body = body.child(words.truncate().shrink().a11y_hidden());
        }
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
