//! What holds the rest: a card, the head of a page, the frame of a panel, the row of a setting, tabs, a table, and the
//! handle between two panes.

use std::ops::RangeInclusive;

use rune::{Cursor, Drag, El, IntoPressHandler, Key, LiveRegion, Mods, Phase, ScrollSpec, TextStyle, Tx, TxHandler, col, el, row, text};
use rune_kit::headless;

use super::{Button, Tone, digits, icon_button};
use crate::icons;
use crate::theme::{Theme, sizes};
use snowkite_core::words::t;

/// A card on the ground of a page. Never a card in a card: inside, a `line` or a title sets things apart.
pub fn card(theme: &Theme) -> El {
    let c = &theme.colors;
    col().w_full().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).linear_gradient(std::f32::consts::PI, theme.work_fill()).border(1.0, c.border)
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

/// The head of a page: its picture, its title and what it is, then what can be done with it. Going back is on the left,
/// closing on the right, both always in sight.
pub struct PageHead {
    key: String,
    title: String,
    picture: El,
    intro: Option<String>,
    actions: Vec<El>,
    back: Option<TxHandler>,
    close: Option<TxHandler>,
}

impl PageHead {
    /// Its arrow is keyed `<key>-back`, its cross `<key>-close`.
    pub fn new(key: &str, title: &str, picture: El) -> Self {
        Self { key: key.to_owned(), title: title.to_owned(), picture, intro: None, actions: vec![], back: None, close: None }
    }

    pub fn intro(mut self, words: &str) -> Self {
        self.intro = Some(words.to_owned());
        self
    }

    pub fn child(mut self, action: El) -> Self {
        self.actions.push(action);
        self
    }

    pub fn back<M>(mut self, back: impl IntoPressHandler<M>) -> Self {
        self.back = Some(back.into_tx_handler());
        self
    }

    pub fn close<M>(mut self, close: impl IntoPressHandler<M>) -> Self {
        self.close = Some(close.into_tx_handler());
        self
    }

    pub fn build(self, theme: &Theme) -> El {
        let c = &theme.colors;
        let button = |end: &str, icon: El, press: TxHandler| icon_button(format!("{}-{end}", self.key), t().settings.close, icon).on_press(press).build(theme);
        let picture = icons::sized(self.picture, sizes::ICON_LG).color(c.accent);
        let tile = row().size(36.0, 36.0).items_center().justify_center().radius(sizes::RADIUS_MD).fill(c.accent_soft).child(picture);
        let title = text(self.title.clone()).font(sizes::HEADING).color(c.text).truncate().w_full().role("heading").help_when_truncated(self.title);
        let intro = self.intro.map(|words| text(words).font(sizes::BODY).color(c.text_muted).wrap().w_full());
        let head = row().w_full().pl(20.0).pr(16.0).pt(16.0).pb(12.0).gap(12.0).items_start();
        let head = head.children(self.back.map(|back| button("back", icons::back(), back))).child(tile);
        let head = head.child(col().grow(1.0).min_w(0.0).gap(2.0).child(title).children(intro));
        let head = head.child(row().gap(8.0).items_center().children(self.actions).children(self.close.map(|close| button("close", icons::close(), close))));
        col().w_full().child(head).child(line(theme))
    }
}

/// A view shown in place of a conversation: a way back, a line that says what is there, a refresh, and what scrolls
/// below.
pub struct PanelFrame {
    key: String,
    name: String,
    summary: String,
    back: Option<TxHandler>,
    refresh: Option<(String, TxHandler)>,
    foot: Option<El>,
}

impl PanelFrame {
    /// `name` is read out. Its buttons are keyed `<key>-back` and `<key>-refresh`.
    pub fn new(key: &str, name: &str, summary: &str) -> Self {
        Self { key: key.to_owned(), name: name.to_owned(), summary: summary.to_owned(), back: None, refresh: None, foot: None }
    }

    pub fn back<M>(mut self, back: impl IntoPressHandler<M>) -> Self {
        self.back = Some(back.into_tx_handler());
        self
    }

    pub fn refresh<M>(self, refresh: impl IntoPressHandler<M>) -> Self {
        self.refresh_named(t().session.panel.refresh, refresh)
    }

    pub fn refresh_named<M>(mut self, name: &str, refresh: impl IntoPressHandler<M>) -> Self {
        self.refresh = Some((name.to_owned(), refresh.into_tx_handler()));
        self
    }

    /// Kept under what scrolls.
    pub fn foot(mut self, foot: El) -> Self {
        self.foot = Some(foot);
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
        col().key(self.key.clone()).w_full().h_full().min_h(0.0).role("region").label(self.name).child(head).child(line(theme)).child(body).children(self.foot)
    }
}

/// One setting: its title and what it does, and its control on the right, or below for a wide one.
pub struct Setting {
    key: String,
    title: String,
    hint: Option<String>,
    icon: Option<El>,
    badge: Option<El>,
    controls: Vec<El>,
    wide: bool,
    flash: bool,
}

impl Setting {
    /// The row is keyed `key`, its title `<key>-title`.
    pub fn new(key: &str, title: &str) -> Self {
        Self { key: key.to_owned(), title: title.to_owned(), hint: None, icon: None, badge: None, controls: vec![], wide: false, flash: false }
    }

    pub fn hint(mut self, words: &str) -> Self {
        self.hint = Some(words.to_owned());
        self
    }

    /// The mark of what it is about, drawn as it is.
    pub fn icon(mut self, icon: El) -> Self {
        self.icon = Some(icon);
        self
    }

    /// After its title.
    pub fn badge(mut self, badge: El) -> Self {
        self.badge = Some(badge);
        self
    }

    pub fn control(mut self, control: El) -> Self {
        self.controls.push(control);
        self
    }

    /// Its control goes under its words, as wide as the row.
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    /// Lit for a moment: the one a search has just led to.
    pub fn flash(mut self, flash: bool) -> Self {
        self.flash = flash;
        self
    }

    pub fn build(self, theme: &Theme) -> El {
        let c = &theme.colors;
        let title = text(self.title)
            .key(format!("{}-title", self.key))
            .font(TextStyle::new(sizes::TEXT_MD, sizes::MEDIUM).lh(sizes::TEXT_MD * sizes::LEADING))
            .color(c.text)
            .wrap()
            .shrink();
        let hint = self.hint.map(|words| text(words).font(sizes::BODY.lh(sizes::TEXT_SM * 1.4)).color(c.text_muted).wrap().w_full());
        let words = col().grow(1.0).min_w(0.0).gap(2.0).child(row().w_full().gap(8.0).items_center().child(title).children(self.badge)).children(hint);
        let line = row().w_full().gap(16.0).items_center().children(self.icon).child(words);
        let body = col().key(self.key).w_full().pl(20.0).pr(16.0).py(14.0).gap(8.0);
        let body = if self.flash { body.fill(c.accent_soft) } else { body };
        if self.wide {
            return body.child(line).child(col().w_full().gap(8.0).children(self.controls));
        }
        body.child(line.child(row().gap(8.0).items_center().children(self.controls)))
    }
}

/// One of the tabs that can be closed.
pub struct Tab {
    id: String,
    title: String,
    help: Option<String>,
}

impl Tab {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self { id: id.into(), title: title.into(), help: None }
    }

    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }
}

type Closing = std::rc::Rc<dyn Fn(usize) -> TxHandler>;

/// Things open side by side, each with its cross: shells, pages. For the views of a place, `segmented(..).tabs()`.
pub struct Tabs {
    key: String,
    list: Vec<Tab>,
    chosen: Option<usize>,
    control: headless::Segmented,
    close: Option<Closing>,
}

/// Each is keyed `<key>-<id>`, its cross `<key>-<id>-close`.
pub fn tabs(key: &str, name: &str, list: Vec<Tab>, chosen: Option<usize>) -> Tabs {
    let control = headless::Segmented::new(key).label(name).selected_opt(chosen).as_tabs();
    Tabs { key: key.to_owned(), list, chosen, control, close: None }
}

impl Tabs {
    pub fn on_choose<S: 'static>(mut self, choose: impl Fn(&mut S, usize, &mut Tx) + 'static) -> Self {
        self.control = self.control.on_select_tx(move |state: &mut S, at, _: &str, tx| choose(state, at, tx));
        self
    }

    /// By its cross, or Delete on it.
    pub fn on_close<S: 'static>(mut self, close: impl Fn(&mut S, usize, &mut Tx) + 'static) -> Self {
        let close = std::rc::Rc::new(close);
        self.close = Some(std::rc::Rc::new(move |at| {
            let close = close.clone();
            TxHandler::new(move |state: &mut S, tx| close(state, at, tx))
        }));
        self
    }

    pub fn build(self, theme: &Theme) -> El {
        let c = &theme.colors;
        let mut control = self.control;
        for (at, tab) in self.list.into_iter().enumerate() {
            let on = self.chosen == Some(at);
            let ink = if on { c.text } else { c.text_muted };
            let key = format!("{}-{}", self.key, tab.id);
            let title = text(tab.title.clone()).key("words").font(sizes::SMALL).color(ink).group_color(c.text).truncate().grow(1.0).min_w(0.0).a11y_hidden();
            let mut body = row().key(key.clone()).h(sizes::HEIGHT_SMALL).pl(8.0).gap(4.0).items_center().radius(sizes::RADIUS_SM).hover_group().cursor(Cursor::Pointer);
            body = body.flex_basis(176.0).shrink().min_w(88.0).focus_ring(2.0, -2.0, c.focus).child(title);
            body = if on { body.fill(c.tint_2) } else { body.hover_fill(c.tint_1) };
            body = match tab.help {
                Some(help) => body.help(help),
                None => body.help_when_descendant_truncated("words", tab.title.clone(), None),
            };
            if let Some(close) = &self.close {
                let (press, delete) = (close(at), close(at));
                let name = (t().session.browser.close_tab)(&tab.title);
                let cross = icons::sized(icons::close(), sizes::ICON_XS).color(c.text_muted);
                let cross = row().size(20.0, 20.0).items_center().justify_center().radius(sizes::RADIUS_XS).hover_fill(c.tint_3).child(cross);
                let cross = headless::Button::new(cross.key(format!("{key}-close")).help(name.clone())).label(name).on_press(press).build().focusable(false);
                body = body.pr(2.0).child(cross).on_key_handler(rune::KeyHandler::from_erased(move |state, event, tx| {
                    let deletes = event.mods == Mods::default() && matches!(event.key, Key::Delete | Key::Backspace);
                    if deletes {
                        delete.call(state, tx);
                    }
                    deletes
                }));
            }
            control = control.item(headless::SegmentedItem::new(tab.id, tab.title).visual(body));
        }
        control.container(row().key(self.key).gap(4.0).grow(1.0).min_w(0.0).clip_x()).build()
    }
}

/// A column of a table.
pub struct Column {
    title: String,
    width: Option<f32>,
}

impl Column {
    /// It takes the room the others leave.
    pub fn wide(title: &str) -> Self {
        Self { title: title.to_owned(), width: None }
    }

    pub fn of(title: &str, width: f32) -> Self {
        Self { title: title.to_owned(), width: Some(width) }
    }

    fn cell(&self, content: El, role: &'static str) -> El {
        let cell = row().min_w(0.0).px(12.0).items_center().role(role).child(content);
        match self.width {
            Some(width) => cell.w(width),
            None => cell.grow(1.0),
        }
    }
}

/// Rows under the titles of their columns. A row has one cell for each column.
pub fn table(key: &str, name: &str, columns: &[Column], rows: Vec<Vec<El>>, theme: &Theme) -> El {
    let c = &theme.colors;
    let line_of = |cells: Vec<El>| row().w_full().min_h(36.0).items_center().role("row").children(cells);
    let titles = columns.iter().map(|column| column.cell(text(column.title.clone()).font(sizes::LABEL).color(c.text_muted).truncate().shrink(), "columnheader")).collect();
    let last = rows.len().saturating_sub(1);
    let body = rows.into_iter().enumerate().flat_map(|(at, cells)| {
        let cells = columns.iter().zip(cells).map(|(column, cell)| column.cell(cell, "cell")).collect();
        [Some(line_of(cells)), (at < last).then(|| line(theme))].into_iter().flatten()
    });
    col().key(key.to_owned()).w_full().role("table").label(name.to_owned()).child(line_of(titles)).child(line(theme)).children(body)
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
