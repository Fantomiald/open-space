//! An element of the page pointed at, to show it to the agent (`PointingOverlay` and `usePicked` of
//! `src/command/BrowserView.tsx`): the one under the pointer is outlined, a click picks it, and it joins the message being
//! written with its picture. What it says comes from the page: the server gives it as data (`quotes`).

use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use rune::{Cursor, El, Key, KeyEvent, TextStyle, Tx, el, text};
use snowkite_core::protocol::{ClientMessage, PageElement};
use snowkite_core::state::workspace::picture::fraction;
use snowkite_core::words::t;

use super::screen::Spot;
use crate::Snowkite;
use crate::screens::composer::r#box as message_box;
use crate::theme::sizes;

/// At most one question this often, and how long an answer is waited for before asking again.
const EVERY: Duration = Duration::from_millis(40);
const ANSWER: Duration = Duration::from_secs(1);

pub(super) struct Pointing {
    pub spot: Spot,
    aim: Aim,
}

pub(in crate::screens) struct Aim {
    /// the message it goes to
    draft: String,
    over: Option<PageElement>,
    asked: Option<Instant>,
    waiting: bool,
}

impl Aim {
    pub fn new(draft: &str) -> Self {
        Self { draft: draft.to_owned(), over: None, asked: None, waiting: false }
    }

    pub fn may_ask(&self, pick: bool) -> bool {
        let wait = if self.waiting { ANSWER } else { EVERY };
        pick || self.asked.is_none_or(|asked| asked.elapsed() >= wait)
    }

    pub fn asks(&mut self) {
        (self.asked, self.waiting) = (Some(Instant::now()), true);
    }

    pub fn is_over(&mut self, element: Option<PageElement>) {
        (self.over, self.waiting) = (element, false);
    }
}

pub(super) fn is_on(app: &Snowkite, spot: &Spot) -> bool {
    app.browser.pointing.as_ref().is_some_and(|pointing| pointing.spot == *spot)
}

pub(super) fn toggle(app: &mut Snowkite, spot: &Spot, draft: &str, tx: &mut Tx) {
    if is_on(app, spot) {
        app.browser.pointing = None;
        return;
    }
    app.browser.pointing = Some(Pointing { spot: spot.clone(), aim: Aim::new(draft) });
    // Escape is heard there
    tx.focus(spot.key(), false);
}

/// The pointer is `at` this place of a screen of this size; `pick`: it was clicked.
pub(super) fn ask(app: &mut Snowkite, spot: &Spot, area: (f64, f64), at: (f64, f64), pick: bool, tx: &mut Tx) {
    let picture = app.browser.views.get(spot).map_or((0, 0), super::screen::View::size);
    let Some(pointing) = app.browser.pointing.as_mut().filter(|pointing| pointing.spot == *spot) else { return };
    if !pointing.aim.may_ask(pick) {
        return;
    }
    let Some((x, y)) = fraction(area, picture, at) else { return };
    pointing.aim.asks();
    let message = ClientMessage::PointElement { session_id: spot.session.clone(), lane: spot.lane, x, y, pick };
    app.act(tx, |desk| desk.send(&message));
}

/// Escape gives up; no other key reaches the page meanwhile.
pub(super) fn key(app: &mut Snowkite, event: &KeyEvent) -> bool {
    if event.key == Key::Escape {
        app.browser.pointing = None;
    }
    true
}

/// The server answered.
pub(super) fn answered(app: &mut Snowkite, tx: &mut Tx) {
    let Some(told) = app.state.workspace.browsers.take_pointed(false) else { return };
    let Some(pointing) = app.browser.pointing.as_mut().filter(|pointing| (pointing.spot.session.as_str(), pointing.spot.lane) == (&told.session, told.lane)) else { return };
    if !told.pick {
        pointing.aim.is_over(told.element);
        return;
    }
    if let Some(pointing) = app.browser.pointing.take() {
        show(app, &pointing.aim, told.element, t().session.browser.pointed_nothing, tx);
    }
}

pub(in crate::screens) fn show(app: &mut Snowkite, aim: &Aim, element: Option<PageElement>, nothing: &str, tx: &mut Tx) {
    let Some(PageElement { label, text: Some(said), picture, .. }) = element else {
        app.warn(nothing, tx);
        return;
    };
    let (draft, words) = (&aim.draft, &t().session.browser);
    let picture = picture.and_then(|picture| BASE64_STANDARD.decode(picture).ok());
    let picture = picture.and_then(|picture| message_box::attach_numbered(app, draft, (format!("{}.jpg", words.element_picture), picture), tx));
    let ((), effects) = app.state.edit(|state, effects| state.thread.quotes.show(draft, &said, &label, picture, effects));
    app.apply(effects, tx);
    tx.focus_when_shown_in(format!("s-{draft}"), "message", false);
}

/// The element under the pointer, outlined with its name, over a page drawn in this box: its left, top, width and height.
pub(super) fn overlay(app: &Snowkite, page: [f32; 4]) -> El {
    let aim = app.browser.pointing.as_ref().map(|pointing| &pointing.aim);
    aimed(app, aim, page)
}

pub(in crate::screens) fn aimed(app: &Snowkite, aim: Option<&Aim>, page: [f32; 4]) -> El {
    let c = &app.look.theme.colors;
    let [left, top, width, height] = page;
    let whole = el().key("pointing").absolute(0.0, 0.0).w_full().h_full().cursor(Cursor::Crosshair).a11y_hidden();
    let Some(over) = aim.and_then(|aim| aim.over.as_ref()) else { return whole };
    let side = |share: f64, all: f32| share as f32 * all;
    let (x, y) = (left + side(over.at.x, width), top + side(over.at.y, height));
    let (wide, high) = (side(over.at.width, width), side(over.at.height, height));
    let outline = el().key("pointed").absolute(x, y).size(wide, high).border(2.0, c.working).radius(sizes::RADIUS_XS).fill(c.working.alpha(0.16));
    let label = text(over.label.clone()).font(TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR).mono()).color(c.text).truncate();
    let above = if over.at.y < 0.05 { y + high } else { y - 18.0 };
    let label = el().key("pointed-name").absolute(x, above).max_w(288.0).h(18.0).px(6.0).radius(sizes::RADIUS_XS).fill(c.work).child(label);
    whole.child(outline).child(label)
}
