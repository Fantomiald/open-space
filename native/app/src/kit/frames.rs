//! What holds the rest: a card, the bar of a view, an empty place, the frame of a panel, and the handle between two panes.

use std::ops::RangeInclusive;

use rune::{Cursor, Drag, El, IntoPressHandler, Key, LiveRegion, Mods, Phase, ScrollSpec, Tx, TxHandler, col, el, row, text};

use super::{Button, Tone, digits, icon_button};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};
use snowkite_core::words::t;

/// A card on the ground of a page. Never a card in a card: inside, a `line` or a title sets things apart.
pub fn card(theme: &Theme) -> El {
    let c = &theme.colors;
    col().w_full().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).linear_gradient(std::f32::consts::PI, theme.work_fill()).border(1.0, c.border)
}

/// The same, of a panel of the window: `key` is its own there.
pub fn pane(app: &Snowkite, key: &str) -> El {
    let theme = &app.look.theme;
    app.look.pane(col().w_full().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).border(1.0, theme.colors.border), key, theme.work_fill())
}

/// A hairline from side to side.
pub fn line(theme: &Theme) -> El {
    el().w_full().h(1.0).fill(theme.colors.tint_2)
}

/// The bar of a view beside the conversation: a browser, a page, the Mac's apps. What takes the room left grows; a
/// button there that opens a menu is a `screens::menus::menu_under`.
pub fn view_bar(controls: impl IntoIterator<Item = El>, theme: &Theme) -> El {
    let controls = row().w_full().grow(1.0).pl(12.0).pr(8.0).gap(4.0).items_center().children(controls);
    col().w_full().h(44.0).shrink_by(0.0).child(controls).child(line(theme))
}

/// Nothing here yet: an icon, a title, and what to do about it. For a view that is empty as a whole, or that waits:
/// `screens::decoration::ground::empty_in_halo`.
pub fn empty(icon: El, title: &str, words: Option<&str>, theme: &Theme) -> El {
    empty_under(empty_mark(icon, theme), title, words, theme)
}

/// How wide the tile of an empty place is.
pub(crate) const EMPTY_MARK: f32 = 40.0;

/// The icon of an empty place, in its tile.
pub(crate) fn empty_mark(icon: El, theme: &Theme) -> El {
    let c = &theme.colors;
    let icon = icons::sized(icon, sizes::ICON_LG).color(c.text_secondary);
    row().size(EMPTY_MARK, EMPTY_MARK).items_center().justify_center().radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.line).child(icon)
}

/// The words of an empty place, under its `mark`.
pub(crate) fn empty_under(mark: El, title: &str, words: Option<&str>, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = words.map(|words| text(words.to_owned()).font(sizes::SMALL).color(c.text_muted).wrap().max_w(288.0).align(rune::Align::Center));
    col().w_full().shrink().padding(16.0).gap(6.0).items_center().child(mark).child(text(title.to_owned()).font(sizes::STRONG).color(c.text).wrap()).children(words)
}

/// A view shown in place of a conversation: a way back, a line that says what is there, a refresh, and what scrolls
/// below.
pub struct PanelFrame {
    key: String,
    name: String,
    summary: String,
    back: Option<TxHandler>,
    refresh: Option<(String, TxHandler)>,
}

impl PanelFrame {
    /// `name` is read out. Its buttons are keyed `<key>-back` and `<key>-refresh`.
    pub fn new(key: &str, name: &str, summary: &str) -> Self {
        Self { key: key.to_owned(), name: name.to_owned(), summary: summary.to_owned(), back: None, refresh: None }
    }

    pub fn back<M>(mut self, back: impl IntoPressHandler<M>) -> Self {
        self.back = Some(back.into_tx_handler());
        self
    }

    pub fn refresh_named<M>(mut self, name: &str, refresh: impl IntoPressHandler<M>) -> Self {
        self.refresh = Some((name.to_owned(), refresh.into_tx_handler()));
        self
    }

    pub fn build(self, body: El, theme: &Theme) -> El {
        let c = &theme.colors;
        let key = |end: &str| format!("{}-{end}", self.key);
        let back = self.back.map(|back| Button::new(key("back"), t().session.panel.back).tone(Tone::Quiet).icon(icons::back()).on_press(back).build(theme));
        let refresh = self.refresh.map(|(name, refresh)| icon_button(key("refresh"), name, icons::refresh()).on_press(refresh).build(theme));
        let summary = digits(text(self.summary).font(sizes::SMALL).color(c.text_muted).truncate()).grow(1.0).min_w(0.0).live_region(LiveRegion::Polite);
        let head = row().w_full().h(40.0).pl(12.0).pr(8.0).gap(8.0).items_center().children(back).child(summary).children(refresh);
        let body = col().key(key("body")).w_full().grow(1.0).min_h(0.0).padding(12.0).scroll(ScrollSpec::default()).child(body);
        col().key(self.key.clone()).w_full().h_full().min_h(0.0).role("region").label(self.name).child(head).child(line(theme)).child(body)
    }
}

/// How far an arrow moves a handle.
const NUDGE: f32 = 16.0;

type Moved = std::rc::Rc<dyn Fn(rune::StateAccess<'_>, f32, &mut Tx)>;

/// Between two panes, over the gap: dragged, or moved by the arrows, it sizes the one before it. A double click, or
/// Enter, puts it back.
pub struct ResizeHandle {
    key: String,
    name: String,
    size: f32,
    bounds: RangeInclusive<f32>,
    moved: Option<Moved>,
    end: Option<TxHandler>,
    reset: Option<TxHandler>,
}

impl ResizeHandle {
    /// `size`: how wide the pane is now.
    pub fn new(key: &str, name: &str, size: f32, bounds: RangeInclusive<f32>) -> Self {
        Self { key: key.to_owned(), name: name.to_owned(), size, bounds, moved: None, end: None, reset: None }
    }

    /// The size the pane takes, within its bounds, while it moves. A drag cut short (Escape) says the one of before.
    pub fn on_move<S: 'static>(mut self, moved: impl Fn(&mut S, f32, &mut Tx) + 'static) -> Self {
        self.moved = Some(std::rc::Rc::new(move |state, size, tx| moved(state.downcast::<S>(), size, tx)));
        self
    }

    /// It stopped: time to keep the size.
    pub fn on_end<S: 'static>(mut self, end: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.end = Some(TxHandler::new(end));
        self
    }

    pub fn on_reset<S: 'static>(mut self, reset: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.reset = Some(TxHandler::new(reset));
        self
    }

    pub fn build(self, theme: &Theme) -> El {
        let c = &theme.colors;
        let Self { size, bounds, .. } = self;
        let (least, most) = (*bounds.start(), *bounds.end());
        let hair = el().w(2.0).h_full().group_fill(c.tint_4);
        let mut handle = row().key(self.key).w(9.0).h_full().justify_center().hover_group().cursor(Cursor::ResizeColumn).child(hair);
        handle = handle.role("separator").label(self.name.clone()).help(self.name).range_value(f64::from(size), f64::from(least), f64::from(most));
        handle = handle.focusable(true).focus_ring(2.0, 0.0, c.focus);
        if let Some(moved) = self.moved {
            let (dragged, end) = (moved.clone(), self.end.clone());
            handle = handle.on_drag_handler(rune::DragHandler::from_erased(move |mut state, drag: &mut Drag, tx| {
                let at = drag.window_point()[0];
                if drag.phase == Phase::Down {
                    // the pane is drawn again while it moves: what it was is kept with the drag
                    drag.set_data_xy([size, at]);
                    return;
                }
                let [before, from] = drag.data_xy();
                let to = if drag.cancelled() { before } else { (before + at - from).clamp(least, most) };
                if at != from || drag.cancelled() {
                    tx.instant();
                    dragged(state.reborrow(), to, tx);
                }
                if drag.phase == Phase::Up
                    && let Some(end) = &end
                {
                    end.call(state, tx);
                }
            }));
            let (end, reset) = (self.end, self.reset.clone());
            handle = handle.on_key_handler(rune::KeyHandler::from_erased(move |mut state, event, tx| {
                if event.mods != Mods::default() {
                    return false;
                }
                match event.key {
                    Key::Left => moved(state.reborrow(), (size - NUDGE).clamp(least, most), tx),
                    Key::Right => moved(state.reborrow(), (size + NUDGE).clamp(least, most), tx),
                    Key::Enter => {
                        let Some(reset) = &reset else { return false };
                        reset.call(state.reborrow(), tx);
                    }
                    _ => return false,
                }
                if let Some(end) = &end {
                    end.call(state, tx);
                }
                true
            }));
        }
        match self.reset {
            Some(reset) => handle.on_double_press(reset),
            None => handle,
        }
    }
}
