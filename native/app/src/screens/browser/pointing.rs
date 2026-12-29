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
    /// the message it goes to
    draft: String,
    over: Option<PageElement>,
    asked: Option<Instant>,
    waiting: bool,
}

pub(super) fn is_on(app: &Snowkite, spot: &Spot) -> bool {
    app.browser.pointing.as_ref().is_some_and(|pointing| pointing.spot == *spot)
}

pub(super) fn toggle(app: &mut Snowkite, spot: &Spot, draft: &str, tx: &mut Tx) {
    if is_on(app, spot) {
        app.browser.pointing = None;
        return;
    }
    app.browser.pointing = Some(Pointing { spot: spot.clone(), draft: draft.to_owned(), over: None, asked: None, waiting: false });
    // Escape is heard there
    tx.focus(spot.key(), false);
}

/// The pointer is `at` this place of a screen of this size; `pick`: it was clicked.
pub(super) fn ask(app: &mut Snowkite, spot: &Spot, area: (f64, f64), at: (f64, f64), pick: bool, tx: &mut Tx) {
    let picture = app.browser.views.get(spot).map_or((0, 0), super::screen::View::size);
    let Some(pointing) = app.browser.pointing.as_mut().filter(|pointing| pointing.spot == *spot) else { return };
    let wait = if pointing.waiting { ANSWER } else { EVERY };
    if !pick && pointing.asked.is_some_and(|asked| asked.elapsed() < wait) {
        return;
    }
    let Some((x, y)) = fraction(area, picture, at) else { return };
    (pointing.asked, pointing.waiting) = (Some(Instant::now()), true);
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
    let Some(told) = app.state.workspace.browsers.take_pointed() else { return };
    let Some(pointing) = app.browser.pointing.as_mut().filter(|pointing| (pointing.spot.session.as_str(), pointing.spot.lane) == (&told.session, told.lane)) else { return };
    if !told.pick {
        (pointing.over, pointing.waiting) = (told.element, false);
        return;
    }
    let draft = std::mem::take(&mut pointing.draft);
    app.browser.pointing = None;
    let words = &t().session.browser;
    let Some(PageElement { label, text: Some(said), picture, .. }) = told.element else {
        app.warn(words.pointed_nothing, tx);
        return;
    };
    let picture = picture.and_then(|picture| BASE64_STANDARD.decode(picture).ok());
    let picture = picture.and_then(|picture| message_box::attach_numbered(app, &draft, (format!("{}.jpg", words.element_picture), picture), tx));
    let ((), effects) = app.state.edit(|state, effects| state.thread.quotes.show(&draft, &said, &label, picture, effects));
    app.apply(effects, tx);
    tx.focus_when_shown_in(format!("s-{draft}"), "message", false);
}

/// The element under the pointer, outlined with its name, over a page drawn in this box: its left, top, width and height.
pub(super) fn overlay(app: &Snowkite, page: [f32; 4]) -> El {
    let c = &app.look.theme.colors;
    let [left, top, width, height] = page;
    let whole = el().key("pointing").absolute(0.0, 0.0).w_full().h_full().cursor(Cursor::Crosshair).a11y_hidden();
    let Some(over) = app.browser.pointing.as_ref().and_then(|pointing| pointing.over.as_ref()) else { return whole };
    let side = |share: f64, all: f32| share as f32 * all;
    let (x, y) = (left + side(over.at.x, width), top + side(over.at.y, height));
    let (wide, high) = (side(over.at.width, width), side(over.at.height, height));
    let outline = el().key("pointed").absolute(x, y).size(wide, high).border(2.0, c.working).radius(sizes::RADIUS_XS).fill(c.working.alpha(0.16));
    let label = text(over.label.clone()).font(TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR).mono()).color(c.text).truncate();
    let above = if over.at.y < 0.05 { y + high } else { y - 18.0 };
    let label = el().key("pointed-name").absolute(x, above).max_w(288.0).h(18.0).px(6.0).radius(sizes::RADIUS_XS).fill(c.work).child(label);
    whole.child(outline).child(label)
}
