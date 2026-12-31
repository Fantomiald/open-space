//! One of several, on or off, and a value along a line.

use std::ops::RangeInclusive;

use rune::{Cursor, El, Shadow, TextStyle, Tx, el, row, text};
use rune_kit::headless;

use super::{digits, ring};
use crate::icons;
use crate::theme::{Theme, sizes};

/// One of the choices of a segmented control.
pub struct Choice {
    id: String,
    name: String,
    icon: Option<El>,
    mark: Option<El>,
    count: Option<(String, bool)>,
    help: Option<String>,
    disabled: bool,
}

impl Choice {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self { id: id.into(), name: name.into(), icon: None, mark: None, count: None, help: None, disabled: false }
    }

    pub fn icon(mut self, icon: El) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A point before its name, drawn at its own size where an icon takes the size of the icons.
    pub fn mark(mut self, mark: El) -> Self {
        self.mark = Some(mark);
        self
    }

    /// A number after its name, in amber when it asks for attention.
    pub fn count(mut self, count: impl Into<String>, warns: bool) -> Self {
        self.count = Some((count.into(), warns));
        self
    }

    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Side by side, one chosen. The value of a setting unless `tabs` says it is what is shown below.
pub struct Segmented {
    key: String,
    choices: Vec<Choice>,
    chosen: Option<usize>,
    disabled: bool,
    spread: bool,
    mono: bool,
    control: headless::Segmented,
}

/// The element of each choice is keyed `<key>-<id>`.
pub fn segmented(key: &str, name: &str, choices: Vec<Choice>, chosen: Option<usize>) -> Segmented {
    let control = headless::Segmented::new(key).label(name).selected_opt(chosen).wrap(true);
    Segmented { key: key.to_owned(), choices, chosen, disabled: false, spread: false, mono: false, control }
}

impl Segmented {
    /// The views of a place, not the value of a setting.
    pub fn tabs(mut self) -> Self {
        self.control = self.control.as_tabs();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// As wide as its place, the choices sharing it.
    pub fn spread(mut self) -> Self {
        self.spread = true;
        self
    }

    /// Its names are words of a program: an effort, not a sentence.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    pub fn on_choose<S: 'static>(mut self, choose: impl Fn(&mut S, usize, &mut Tx) + 'static) -> Self {
        self.control = self.control.on_select_tx(move |state: &mut S, at, _: &str, tx| choose(state, at, tx));
        self
    }

    pub fn build(self, theme: &Theme) -> El {
        let c = &theme.colors;
        let mut control = self.control.disabled(self.disabled);
        for (at, choice) in self.choices.into_iter().enumerate() {
            let on = self.chosen == Some(at);
            let idle = !self.disabled && !choice.disabled;
            let (ink, hover) = (if on { c.text } else { c.text_muted }, if idle { c.text } else { c.text_muted });
            let mut body = row().h(sizes::HEIGHT_SMALL).px(8.0).gap(6.0).items_center().justify_center().radius(sizes::RADIUS_SM).shrink().hover_group();
            if self.spread {
                body = body.grow(1.0).flex_basis(0.0);
            }
            if on {
                body = body.fill(c.tint_2);
            }
            if idle {
                body = body.cursor(Cursor::Pointer);
            }
            body = body.children(choice.icon.map(|icon| icons::sized(icon, sizes::ICON_SM).color(ink).group_color(hover)));
            body = body.children(choice.mark);
            let font = if self.mono { TextStyle::new(sizes::TEXT_XS, sizes::MEDIUM).mono() } else { sizes::LABEL };
            body = body.child(text(choice.name.clone()).key("words").font(font).color(ink).group_color(hover).truncate().shrink().a11y_hidden());
            if let Some((count, warns)) = choice.count {
                let ink = if warns { c.permission } else { c.text_muted };
                body = body.child(digits(text(count).font(sizes::CAPTION)).color(ink));
            }
            body = match choice.help {
                Some(help) => body.help(help),
                None => body.help_when_descendant_truncated("words", choice.name.clone(), None),
            };
            if choice.disabled || self.disabled {
                body = body.opacity(0.4);
            }
            // inside its own edge: beside another, a ring outside would be cut
            let body = body.key(format!("{}-{}", self.key, choice.id)).focus_ring(2.0, -2.0, c.focus);
            control = control.item(headless::SegmentedItem::new(choice.id, choice.name).disabled(choice.disabled).visual(body));
        }
        let ground = row().key(self.key).padding(2.0).gap(1.0).radius(sizes::RADIUS_MD).fill(c.shade_2).max_w_full();
        let ground = if self.spread { ground.w_full() } else { ground.w_fit().shrink() };
        control.container(ground).build()
    }
}

/// On or off, for what applies at once.
pub struct Switch {
    on: bool,
    disabled: bool,
    key: String,
    name: String,
    change: Option<rune::TxHandler>,
}

pub fn switch(key: impl Into<String>, name: impl Into<String>, on: bool) -> Switch {
    Switch { on, disabled: false, key: key.into(), name: name.into(), change: None }
}

impl Switch {
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change<S: 'static>(mut self, change: impl Fn(&mut S, bool, &mut Tx) + 'static) -> Self {
        let to = !self.on;
        self.change = Some(rune::TxHandler::new(move |state: &mut S, tx| change(state, to, tx)));
        self
    }

    pub fn build(self, theme: &Theme) -> El {
        let c = &theme.colors;
        let (track, thumb) = if self.on { (c.accent, c.accent_text) } else { (c.tint_3, c.knob_off) };
        let thumb = el()
            .absolute(2.0, 2.0)
            .offset(if self.on { 10.0 } else { 0.0 }, 0.0)
            .size(12.0, 12.0)
            .radius(6.0)
            .fill(thumb)
            .offset_motion(sizes::ease(sizes::DURATION))
            .animated_changes();
        let mut body = el().size(26.0, 16.0).radius(sizes::RADIUS_MD).fill(track).child(thumb);
        body = if self.disabled { body.opacity(0.4) } else { body.cursor(Cursor::Pointer) };
        let mut control = headless::Switch::new(self.on, ring(body, theme).key(self.key)).label(self.name).disabled(self.disabled);
        if let Some(change) = self.change {
            control = control.on_toggle_handler(change);
        }
        control.build()
    }
}

/// The knob of a slider.
const KNOB: f32 = 14.0;

/// A value along a line.
pub struct Slider {
    control: headless::slider::Slider,
    /// how far along the value is, out of 1
    part: f32,
    disabled: bool,
    width: Option<f32>,
}

impl Slider {
    pub fn new(key: &str, name: &str, value: f32, range: RangeInclusive<f32>) -> Self {
        let (from, to) = (*range.start(), *range.end());
        let part = if to > from { ((value - from) / (to - from)).clamp(0.0, 1.0) } else { 0.0 };
        Self { control: headless::slider::Slider::new(key, value).range(range).label(name).knob_size(KNOB), part, disabled: false, width: Some(160.0) }
    }

    pub fn step(mut self, step: f32) -> Self {
        self.control = self.control.step(step);
        self
    }

    /// Read out in place of the number.
    pub fn said(mut self, words: impl Into<String>) -> Self {
        self.control = self.control.value_text(words);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// As wide as its row, in place of 160 points.
    pub fn wide(mut self) -> Self {
        self.width = None;
        self
    }

    /// Told while it is dragged, and again when it is let go.
    pub fn on_change<S: 'static>(mut self, change: impl Fn(&mut S, f32, bool) + 'static) -> Self {
        self.control = self.control.on_change(change);
        self
    }

    pub fn build(self, theme: &Theme) -> El {
        let c = &theme.colors;
        let line = |color| el().h(4.0).radius(2.0).fill(color);
        let knob = el().size(KNOB, KNOB).radius(KNOB / 2.0).fill(c.text).box_shadow(Shadow { x: 0.0, y: 1.0, blur: 3.0, spread: 0.0, color: c.shade_3, inset: false });
        // the knob stops at both ends of the line: what is left of it grows with the value
        let before = line(c.accent).grow(self.part).flex_basis(0.0);
        let after = line(c.track).grow(1.0 - self.part).flex_basis(0.0);
        let mut body = row().h(16.0).items_center().radius(sizes::RADIUS_MD).focus_ring(2.0, 4.0, c.focus).child(before).child(knob).child(after);
        body = match self.width {
            Some(width) => body.w(width),
            None => body.w_full(),
        };
        body = if self.disabled { body.opacity(0.4) } else { body.cursor(Cursor::Pointer) };
        self.control.disabled(self.disabled).content(body).build()
    }
}

/// The box of what is ticked: one drawing for all of them. `covered`: something else ticks it.
pub fn tick(on: bool, covered: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let mark = || icons::sized(icons::check(), sizes::ICON_XS).color(c.accent_text);
    let place = row().size(16.0, 16.0).shrink_by(0.0).center().radius(sizes::RADIUS_XS);
    match (on, covered) {
        (true, _) => place.fill(c.accent).child(mark()),
        (false, true) => place.fill(c.tint_3).child(mark()),
        _ => place.border(1.5, c.tint_4),
    }
}
