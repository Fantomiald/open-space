//! What is drawn over the rest: a tooltip, a popover, a select, a dialog.
//!
//! A popover and a select give back their button, and push what is open in `layer`: `over(page, layer)` puts it over the
//! page. A dialog is an element of its own, over the whole window, for `Place::overlay`. One that is open is not in the
//! window's tree twice: draw it only while it is.

use std::cell::Cell;

use rune::{Cursor, Cx, El, HelpLook, ScrollSpec, Shadow, Side, Transition, Tx, TxHandler, col, el, row, text};
use rune_kit::headless;

use super::buttons::icon_button;
use crate::icons;
use crate::theme::{Colors, Theme, sizes};

thread_local! {
    static COVERED: Cell<bool> = const { Cell::new(false) };
}

/// While the frame is drawn: a question is open over the dialogs, which leave it the keyboard. Rune tells the one on top by
/// the slots of its tree, and a question that takes the slot of a menu just closed would come out under them.
pub(crate) fn cover_dialogs(on: bool) {
    COVERED.set(on);
}

/// How far what opens is from what opened it: a tooltip, a menu, a popover.
pub const GAP: f32 = 6.0;

/// What every window sets for the controls before it draws: how a tooltip looks, the ring of the keyboard.
pub fn dress<S>(theme: &Theme, cx: &mut Cx<S>) {
    let c = &theme.colors;
    // the widest is said without its padding and its edge
    let widest = (cx.window_width() - 2.0 * 8.0).min(320.0) - 2.0 * 9.0;
    cx.foreground(c.text);
    cx.focus_ring(2.0, 2.0, c.focus);
    cx.press_cursor(Cursor::Pointer);
    cx.help_look(
        HelpLook::system(!theme.light)
            .fill(c.field)
            .ink(c.text)
            .ring(1.0, c.border)
            .radius(sizes::RADIUS_SM)
            .padding(8.0, 4.0)
            .font(sizes::LABEL.lh(sizes::TEXT_XS * 1.4))
            .max_width(Some(widest.max(40.0)))
            .gap(GAP)
            .margin(8.0)
            .delay(0.0)
            .on_focus(true)
            .fade(0.0, 0.0, 1.0)
            .shadows(theme.overlay.iter().copied()),
    );
}

/// `page` with what is open over it.
pub fn over(page: El, layer: impl IntoIterator<Item = El>) -> El {
    rune_kit::root(page, layer.into_iter().collect::<Vec<_>>())
}

/// The ground of what opens: a menu, a popover, the choices of a select.
pub fn surface(theme: &Theme) -> El {
    let c = &theme.colors;
    floats(col().radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line), theme)
}

/// The one shadow of what is over the page without being a window: a menu, a notice, a bar.
pub fn floats(ground: El, theme: &Theme) -> El {
    theme.menu.iter().fold(ground, |ground, shadow| ground.box_shadow(*shadow))
}

/// A row of a menu drawn by hand, like those of a `Select`: what is chosen has a check at its end, and no ground.
pub fn menu_row(key: impl Into<String>, c: &Colors) -> El {
    let body = row().key(key.into()).w_full().min_h(sizes::HEIGHT_ROW).px(8.0).py(4.0).gap(10.0).items_center().radius(sizes::RADIUS_SM);
    body.hover_fill(c.tint_2).focus_fill(c.tint_2).focus_ring(2.0, -2.0, c.focus).cursor(Cursor::Pointer)
}

/// The check of what is chosen, or its place.
pub fn menu_check(on: bool, c: &Colors) -> El {
    el().size(sizes::ICON_SM, sizes::ICON_SM).children(on.then(|| icons::sized(icons::check(), sizes::ICON_SM).color(c.text)))
}

/// The title of a group of a menu.
pub fn menu_title(words: &str, c: &Colors) -> El {
    text(words.to_owned()).font(sizes::CAPTION).color(c.text_muted).truncate().px(8.0).pt(6.0).pb(2.0)
}

/// Between two groups of a menu, set in like their words.
pub fn menu_line(c: &Colors) -> El {
    col().py(4.0).child(el().h(1.0).mx(8.0).fill(c.tint_2))
}

/// A little panel at a button, for a few controls. It takes the keyboard, Escape and a click outside close it.
pub struct Popover<F> {
    inner: headless::Popover,
    open: bool,
    placement: headless::Placement,
    padding: f32,
    content: Option<F>,
}

impl<F: FnOnce() -> El> Popover<F> {
    /// The panel is keyed `<key>-content`; `button` opens it (`open`) by its own press.
    pub fn new(key: &str, name: &str, button: El, open: bool) -> Self {
        let inner = headless::Popover::new(key).label(name).trigger(button).open(open);
        Self { inner, open, placement: headless::Placement::BottomEnd, padding: 4.0, content: None }
    }

    /// From the left edge of its button, in place of the right one.
    pub fn from_left(mut self) -> Self {
        self.placement = headless::Placement::BottomStart;
        self
    }

    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding;
        self
    }

    pub fn on_close<S: 'static>(mut self, close: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.inner = self.inner.on_close_tx(close);
        self
    }

    /// Drawn only while it is open.
    pub fn content(mut self, content: F) -> Self {
        self.content = Some(content);
        self
    }

    pub fn build(self, theme: &Theme, layer: &mut Vec<El>) -> El {
        let placed = headless::FloatingPlacement::new(self.placement).gap(GAP).margin(4.0).flip_align(true).round(true);
        let mut inner = self.inner.floating(placed).transition(Transition::opacity());
        if let Some(content) = self.content.filter(|_| self.open) {
            // what does not fit in the window scrolls
            let body = col().w_full().min_h(0.0).padding(self.padding).scroll(ScrollSpec::default()).child(content());
            inner = inner.content(surface(theme).child(body));
        }
        inner.build(layer)
    }
}

/// One of the choices of a select.
pub struct Opt {
    id: String,
    name: String,
    detail: Option<String>,
    group: Option<String>,
    disabled: bool,
}

impl Opt {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self { id: id.into(), name: name.into(), detail: None, group: None, disabled: false }
    }

    /// A line under its name.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The title it is under, given to each of those under it.
    pub fn group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// The button of a list that opens, as wide as its place: what is chosen, after its `icon`. A menu that is not a `Select`
/// (the accounts, who draws the pictures) has the same.
pub fn chosen(words: &str, icon: Option<El>, theme: &Theme) -> El {
    let c = &theme.colors;
    let body = row().w_full().shrink().h(sizes::HEIGHT).pl(10.0).pr(8.0).gap(6.0).items_center().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, c.line);
    let body = body.focus_ring(2.0, 2.0, c.focus).cursor(Cursor::Pointer).children(icon);
    body.child(text(words.to_owned()).key("words").font(sizes::BODY).color(c.text).truncate().grow(1.0).min_w(0.0).a11y_hidden())
        .child(icons::sized(icons::chevron_down(), sizes::ICON_XS).color(c.text_muted))
        .help_when_descendant_truncated("words", words.to_owned(), None)
}

/// One of a list that opens. Its button is keyed `<key>-trigger`, a choice `<key>-option-<id>`.
pub struct Select {
    inner: headless::Select,
    open: bool,
    disabled: bool,
    width: f32,
    from_right: bool,
    shown: Option<String>,
    close: Option<TxHandler>,
    choose: Option<headless::StrHandler>,
}

pub fn select(key: &str, name: &str, options: Vec<Opt>, chosen: Option<&str>, open: bool) -> Select {
    let shown = chosen.and_then(|chosen| options.iter().find(|one| one.id == chosen)).map(|one| one.name.clone());
    let options = options.into_iter().map(|one| {
        let mut option = headless::SelectOption::new(one.id, one.name).disabled(one.disabled);
        if let Some(detail) = one.detail {
            option = option.detail(detail);
        }
        match one.group {
            Some(group) => option.group(group),
            None => option,
        }
    });
    let inner = headless::Select::new(key).label(name).options(options).current(chosen).open(open).press_on_return(true).key_repeat(false);
    Select { inner, open, disabled: false, width: 260.0, from_right: false, shown, close: None, choose: None }
}

impl Select {
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// How wide its list is, 260 points unless said.
    pub fn list_width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Its list is under the right end of its button: one at the right of a page.
    pub fn from_right(mut self) -> Self {
        self.from_right = true;
        self
    }

    /// Written when nothing is chosen.
    pub fn placeholder(mut self, words: &str) -> Self {
        self.inner = self.inner.placeholder(words);
        self.shown = self.shown.or(Some(words.to_owned()));
        self
    }

    /// To open it, or to close it with nothing chosen.
    pub fn on_open<S: 'static>(mut self, set: impl Fn(&mut S, bool, &mut Tx) + 'static) -> Self {
        let set = std::rc::Rc::new(set);
        let (toggle, open) = (set.clone(), self.open);
        let close = TxHandler::new(move |state: &mut S, tx| set(state, false, tx));
        self.inner = self.inner.on_toggle_tx(move |state: &mut S, tx| toggle(state, !open, tx)).on_close_handler(close.clone());
        self.close = Some(close);
        self
    }

    /// Its list is closed first: `on_open` was told so.
    pub fn on_choose<S: 'static>(mut self, choose: impl Fn(&mut S, &str, &mut Tx) + 'static) -> Self {
        self.choose = Some(std::rc::Rc::new(move |state, id, tx| choose(state.downcast::<S>(), id, tx)));
        self
    }

    pub fn build(self, theme: &Theme, layer: &mut Vec<El>) -> El {
        let c = theme.colors;
        let words = self.shown.unwrap_or_default();
        let button = chosen(&words, None, theme);
        let button = if self.disabled { button.opacity(0.4).cursor(Cursor::Default) } else { button };
        let option = move |state: headless::SelectOptionState<'_>| {
            let words = col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(state.label.to_owned()).font(sizes::BODY).color(c.text).truncate().a11y_hidden())
                .children(state.detail.map(|detail| text(detail.to_owned()).font(sizes::CAPTION).color(c.text_muted).wrap().a11y_hidden()));
            let line = row().w_full().min_h(sizes::HEIGHT_ROW).px(8.0).py(4.0).gap(10.0).items_center().radius(sizes::RADIUS_SM).no_focus_ring();
            let line = line.child(words).child(menu_check(state.selected, &c));
            if state.disabled { line.opacity(0.4) } else { line.hover_fill(c.tint_2).focus_fill(c.tint_2).cursor(Cursor::Pointer) }
        };
        let group = move |at: usize, name: &str| menu_title(name, &c).key(format!("group{at}"));
        let (close, choose) = (self.close, self.choose);
        self.inner
            .on_choose_handler(std::rc::Rc::new(move |mut state, id, tx| {
                if let Some(close) = &close {
                    close.call(state.reborrow(), tx);
                }
                if let Some(choose) = &choose {
                    choose(state, id, tx);
                }
            }))
            .disabled(self.disabled)
            .trigger(button)
            .surface(surface(theme).w(self.width).max_h(320.0))
            .rows_container(col().w_full())
            .wrap_rows(|rows| col().w_full().min_h(0.0).padding(4.0).scroll(ScrollSpec::default()).child(rows))
            .render_option(option)
            .render_group(group)
            .transition(Transition::opacity())
            .floating(
                headless::FloatingPlacement::new(if self.from_right { headless::Placement::BottomEnd } else { headless::Placement::BottomStart }).gap(GAP).margin(4.0).round(true),
            )
            .build(layer)
    }
}

/// How high the head of a dialog is: no hairline sets it apart.
pub const HEAD: f32 = 52.0;
/// No dialog is taller, whatever the window: what does not fit scrolls.
pub const TALLEST: f32 = 576.0;
/// Under this width a dialog that asks for a height may fill the window.
const NARROW: f32 = 704.0;
/// On each side of what a dialog holds.
const SIDE: f32 = 24.0;

/// How a dialog is laid out.
#[derive(Clone, Copy, Default, PartialEq)]
enum Shape {
    #[default]
    Titled,
    /// asked in a few words, without a cross: Cancel leaves
    Question,
    /// its content draws its own head: this wide, and at least this tall when it says so
    Bare(f32, Option<f32>),
}

/// A window over the window: it takes the keyboard until it is closed, and gives it back to what had it.
///
/// The control its content marks with `autofocus` has the keyboard first, else its first one. The panel is keyed
/// `<key>-dialog`, its cross `<key>-close`.
pub struct Dialog {
    key: String,
    title: String,
    shape: Shape,
    width: f32,
    locked: bool,
    body: Vec<El>,
    actions: Vec<El>,
    close: Option<TxHandler>,
}

impl Dialog {
    pub fn new(key: &str, title: &str) -> Self {
        Self { key: key.to_owned(), title: title.to_owned(), shape: Shape::Titled, width: 544.0, locked: false, body: vec![], actions: vec![], close: None }
    }

    pub fn wide(mut self) -> Self {
        self.width = 736.0;
        self
    }

    /// Nothing but its edge: the title is only read out, and the content draws its own head and its own cross.
    pub fn bare(mut self, width: f32, height: Option<f32>) -> Self {
        self.shape = Shape::Bare(width, height);
        self
    }

    /// A short question, smaller than the others.
    pub fn question(mut self) -> Self {
        (self.shape, self.width) = (Shape::Question, 440.0);
        self
    }

    /// While what it started is not over: it cannot be closed.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }

    pub fn child(mut self, child: El) -> Self {
        self.body.push(child);
        self
    }

    /// The buttons at its foot, on the right and always in sight: what leaves first, the main one last.
    pub fn actions(mut self, actions: impl IntoIterator<Item = El>) -> Self {
        self.actions = actions.into_iter().collect();
        self
    }

    /// By its cross, Escape or a click outside.
    pub fn on_close<S: 'static>(mut self, close: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.close = Some(TxHandler::new(close));
        self
    }

    /// `window` is its size: `cx.window_size()`.
    pub fn build(self, theme: &Theme, window: (f32, f32)) -> El {
        crate::keys::modal_drawn();
        let c = &theme.colors;
        let mut panel = col().radius(sizes::RADIUS_XL).fill(c.work).border(1.0, c.line).clip_rounded(sizes::RADIUS_XL);
        panel = panel.box_shadow(Shadow { x: 0.0, y: 24.0, blur: 64.0, spread: 0.0, color: c.shade_3, inset: false });
        let room = (window.0 - 2.0 * sizes::GUTTER, window.1 - 2.0 * sizes::GUTTER);
        let tallest = room.1.min(TALLEST);
        panel = match self.shape {
            Shape::Bare(width, height) => {
                let panel = panel.w(width.min(room.0)).children(self.body);
                match height {
                    Some(height) => panel.h(height.min(if window.0 <= NARROW { room.1 } else { tallest })),
                    None => panel.max_h(tallest),
                }
            }
            Shape::Question => {
                let title = text(self.title.clone()).font(sizes::HEADING.lh(22.0).tracking(-0.16)).color(c.text).wrap().w_full();
                let title = col().w_full().role("heading").label(self.title.clone()).child(title.a11y_hidden());
                let body = col().key("body").w_full().min_h(0.0).shrink().gap(6.0).px(SIDE).pt(22.0).scroll(ScrollSpec::default()).child(title).children(self.body);
                let foot = row().w_full().px(SIDE).pt(20.0).pb(22.0).gap(8.0).justify_end().children(self.actions);
                panel.w(self.width.min(room.0)).max_h(tallest).child(body).child(foot)
            }
            Shape::Titled => {
                // the cross comes last: Tab goes through the content first, and what opens the dialog does not land on it
                let title = text(self.title.clone()).font(sizes::HEADING.lh(22.0).tracking(-0.16)).color(c.text).truncate().w_full();
                let head = row().w_full().h(HEAD).pl(SIDE).pr(56.0).pt(8.0).items_center().role("heading").label(self.title.clone()).child(title.a11y_hidden());
                let has_foot = !self.actions.is_empty();
                let body = col().key("body").w_full().min_h(0.0).shrink().gap(16.0).px(SIDE).pt(12.0).pb(if has_foot { 4.0 } else { SIDE });
                let body = body.scroll(ScrollSpec::default()).children(self.body);
                let mut panel = panel.w(self.width.min(room.0)).max_h(tallest).child(head).child(body);
                if has_foot {
                    panel = panel.child(row().w_full().px(SIDE).pt(16.0).pb(22.0).gap(8.0).justify_end().children(self.actions));
                }
                let close = icon_button(format!("{}-close", self.key), snowkite_core::words::t().settings.close, icons::close()).disabled(self.locked);
                let close = match &self.close {
                    Some(handler) => close.on_press(handler.clone()),
                    None => close,
                };
                panel.child(row().pin(None, Some(16.0), Some(16.0), None).child(close.build(theme)))
            }
        };
        let mut layer = vec![];
        let scrim = el().fill(c.shade_3);
        let covered = COVERED.get() && self.shape != Shape::Question;
        if covered {
            layer.push(scrim.clone().key(format!("{}-scrim", self.key)).absolute(0.0, 0.0).w_full().h_full().a11y_hidden());
        }
        let mut dialog = headless::Dialog::new(self.key).open(true).modal(!covered).label(self.title).content(panel).scrim(scrim).close_disabled(self.locked);
        if let Some(close) = self.close {
            dialog = dialog.on_close_handler(close);
        }
        dialog.build(&mut layer);
        el().absolute(0.0, 0.0).w_full().h_full().children(layer)
    }
}

/// On its right in place of under it: for the buttons of the rail.
pub fn helped_beside(control: El) -> El {
    control.help_side(Side::Right)
}
