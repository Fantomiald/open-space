//! The card beside a row of the list (`src/command/RowCard.tsx`): what the session asks, answered there. A session that
//! asks nothing has none.
//!
//! The pointer opens it after a moment, the arrows at once. It never takes the keyboard by itself: Tab goes from the row
//! into it. A click or the keyboard in it holds it; Escape, a click elsewhere, a scroll of the list close it.

use std::cell::Cell;
use std::time::Duration;

use rune::{Align, Cx, El, PointerButton, PointerEvent, ScrollSpec, Shadow, Side, Transition, Tx, col, row, text};
use snowkite_core::protocol::Session;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::list::ask_card::switch_delay;
use snowkite_core::state::list::session_line::asker_of;

use super::lines::Kind;
use super::{rows, session};
use crate::Snowkite;
use crate::screens::composer::dictation;
use crate::screens::questions;
use crate::screens::shared::marks::session_pin;
use crate::theme::sizes;

const CARD: &str = "row-card";
/// Before it opens, then before it closes. In milliseconds.
const OPEN: u64 = 300;
const CLOSE: u64 = 160;
/// How long the list may still scroll after an arrow, in seconds: that scroll does not close the card.
const SCROLLS: f64 = 0.6;
const WIDTH: f32 = 368.0;
const TALLEST: f32 = 512.0;
/// The room left around it in the window.
const EDGE: f32 = 12.0;
const GAP: f32 = 8.0;
/// Narrower, the list has no room beside it (`WIDE_LAYOUT`).
const WIDE: f32 = 960.0;

#[derive(Default)]
pub struct Card {
    shown: Option<Shown>,
    /// what takes its place (none: nothing) and when, on the window's clock
    next: Option<(Option<Shown>, f64)>,
    /// the row under the pointer, and where across the window it came on it
    over: Option<String>,
    entered_at: f32,
    clicked: bool,
    keyboard: bool,
    /// a scroll before this is that of the arrows
    scrolls: f64,
    wide: Cell<bool>,
}

#[derive(Debug, Clone)]
struct Shown {
    session: String,
    row: String,
    by_keys: bool,
    /// where its row is, or was when the pointer came: a list that moves does not take the card along
    at: Cell<Option<[f32; 4]>>,
}

impl Card {
    /// The session it shows.
    pub fn shown(&self) -> Option<&str> {
        self.shown.as_ref().map(|shown| shown.session.as_str())
    }

    fn held(&self) -> bool {
        self.clicked || self.keyboard
    }
}

fn is_open(app: &Snowkite, id: &str) -> bool {
    app.state.desk.shown().iter().any(|open| open == id)
}

/// The session a row has a card for: the one that asks something, unless it is already open or asks for keys.
fn card_of(app: &Snowkite, key: &str) -> Option<String> {
    let Kind::Row { session: front, .. } = &app.sessions.line(key)?.kind else { return None };
    let front = session(app, front).filter(|front| !is_open(app, &front.id))?;
    let own: Vec<&Session> = match &front.team {
        Some(team) => app.state.sessions().iter().filter(|each| each.team.as_ref().is_some_and(|each| each.run_id == team.run_id)).collect(),
        None => vec![front],
    };
    asker_of(&own).filter(|asker| !is_open(app, &asker.id)).map(|asker| asker.id.clone())
}

fn later(app: &mut Snowkite, next: Option<Shown>, ms: u64, tx: &mut Tx) {
    let delay = Duration::from_millis(ms);
    app.sessions.card.next = Some((next, tx.clock() + delay.as_secs_f64()));
    tx.wake_after(delay);
}

fn show(app: &mut Snowkite, shown: Shown) {
    let card = &mut app.sessions.card;
    (card.shown, card.next, card.clicked, card.keyboard) = (Some(shown), None, false, false);
}

/// Closes it at once; false when there was none.
pub fn close(app: &mut Snowkite) -> bool {
    let card = &mut app.sessions.card;
    (card.next, card.clicked, card.keyboard) = (None, false, false);
    card.shown.take().is_some()
}

/// Escape: a dictation in it is given up first, then it closes. False when there was no card.
pub fn escape(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let said = app.sessions.card.shown().and_then(|id| questions::answer(app, id));
    said.is_some_and(|field| dictation::cancel(app, &field.id, tx)) || close(app)
}

/// The pointer or the arrows left its row, or the pointer left it: it closes soon, unless something holds it.
fn leave(app: &mut Snowkite, tx: &mut Tx) {
    if !app.sessions.card.held() {
        later(app, None, CLOSE, tx);
    }
}

/// The row `key`, that the pointer opens the card of.
pub fn opens(row: El, key: &str) -> El {
    let key = key.to_owned();
    row.on_pointer_move_local(move |app: &mut Snowkite, at: PointerEvent, tx: &mut Tx| {
        if app.sessions.card.over.as_deref() == Some(&key) {
            tx.live_only();
            return;
        }
        app.sessions.card.over = Some(key.clone());
        let next = card_of(app, &key);
        let card = &mut app.sessions.card;
        if card.held() || (next.is_none() && card.shown.is_none()) {
            return;
        }
        let delay = if card.shown.is_some() { switch_delay(f64::from(card.entered_at), f64::from(at.window_x)) } else { OPEN };
        card.entered_at = at.window_x;
        let place = [at.window_x - at.x, at.window_y - at.y, at.w, at.h];
        let next = next.map(|session| Shown { session, row: key.clone(), by_keys: false, at: Cell::new(Some(place)) });
        later(app, next, delay, tx);
    })
}

/// The pointer left the row `key`.
pub fn left(app: &mut Snowkite, key: &str, tx: &mut Tx) {
    if app.sessions.card.over.take_if(|over| over == key).is_some() {
        leave(app, tx);
    }
}

/// The arrows came on the row `key`.
pub fn reached(app: &mut Snowkite, key: &str, tx: &mut Tx) {
    app.sessions.card.scrolls = tx.clock() + SCROLLS;
    if app.sessions.card.held() {
        return;
    }
    match card_of(app, key) {
        Some(session) => show(app, Shown { session, row: key.to_owned(), by_keys: true, at: Cell::default() }),
        None => leave(app, tx),
    }
}

/// The keyboard left the list: for the card, or for elsewhere.
pub fn blurred(app: &mut Snowkite, tx: &mut Tx) {
    if app.sessions.card.shown.as_ref().is_some_and(|shown| shown.by_keys) {
        leave(app, tx);
    }
}

/// The list was scrolled.
pub fn scrolled(app: &mut Snowkite, tx: &mut Tx) {
    if app.sessions.card.shown.is_some() && tx.clock() >= app.sessions.card.scrolls {
        leave(app, tx);
    }
}

/// Tab goes from the row into its card; false when there is none.
pub fn enter(app: &Snowkite, tx: &mut Tx) -> bool {
    let there = app.sessions.card.shown.is_some();
    if there {
        tx.focus_next_in(CARD, true);
    }
    there
}

/// It still has a session to show, beside a list that is in sight.
fn stands(app: &Snowkite, id: &str) -> bool {
    let ui = app.state.desk.ui();
    let seen = app.sessions.card.wide.get() && !ui.list_hidden && !ui.settings_open && !ui.sessions_covered() && !app.media.is_viewing();
    let asks = |session: &Session| session.permissions.first().is_some_and(|prompt| prompt.secrets.is_none());
    seen && !is_open(app, id) && session(app, id).is_some_and(asks)
}

pub fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
    let gone = app.sessions.card.shown().is_some_and(|id| !stands(app, id));
    let mut changed = gone && close(app);
    if let Some((next, _)) = app.sessions.card.next.take_if(|(_, due)| *due <= now) {
        match next {
            Some(next) if stands(app, &next.session) => show(app, next),
            _ => drop(close(app)),
        }
        changed = true;
    } else if let Some((_, due)) = &app.sessions.card.next {
        tx.wake_after(Duration::from_secs_f64(due - now));
    }
    changed
}

/// What is drawn over the window: the card beside its row.
pub fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let (width, height) = cx.window_size();
    app.sessions.card.wide.set(width > WIDE);
    let shown = app.sessions.card.shown.as_ref().filter(|shown| stands(app, &shown.session))?;
    // the arrows may have scrolled the list to its row
    if shown.by_keys && (!app.sessions.card.held() || shown.at.get().is_none()) {
        shown.at.set(cx.window_layout(&shown.row).or(shown.at.get()));
    }
    let place = shown.at.get()?;
    let c = &app.look.theme.colors;
    let shadow = |y: f32, blur: f32, color| Shadow { x: 0.0, y, blur, spread: 0.0, color, inset: false };
    let of = session(app, &shown.session)?;
    let name = display_name(&of.name, of.title.as_deref()).to_owned();
    let whole = col()
        .key(CARD)
        .role("group")
        .label(name)
        .w(WIDTH)
        .max_h(TALLEST.min(height - 2.0 * EDGE))
        .radius(sizes::RADIUS_LG)
        .clip_rounded(sizes::RADIUS_LG)
        .fill(c.field)
        .border(1.0, c.line)
        .box_shadow(shadow(16.0, 40.0, c.shade_3))
        .box_shadow(shadow(2.0, 6.0, c.shade_2))
        .child(asked(app, of)?);
    let whole = whole
        .on_hover_change(|app: &mut Snowkite, on, tx: &mut Tx| {
            if on {
                app.sessions.card.next = None;
            } else {
                leave(app, tx);
            }
        })
        .on_any_press(|app: &mut Snowkite, _: PointerButton, at: PointerEvent, _: &mut Tx| {
            if at.x >= 0.0 && at.y >= 0.0 && at.x < at.w && at.y < at.h {
                (app.sessions.card.clicked, app.sessions.card.next) = (true, None);
            } else {
                close(app);
            }
        })
        .on_focus_within_change(|app: &mut Snowkite, within, tx: &mut Tx| {
            app.sessions.card.keyboard = within;
            if within {
                app.sessions.card.next = None;
            } else if app.sessions.card.shown.is_some() {
                leave(app, tx);
            }
        })
        .on_escape(|app: &mut Snowkite, tx: &mut Tx| {
            escape(app, tx);
        })
        .focus_return("list");
    let placed = whole.anchored_rect(place, Side::Right, Align::Start, GAP).anchored_flip(false).anchored_flip_align(false).anchored_margin(EDGE).anchored_round();
    Some(placed.transition(Transition::opacity()))
}

/// What this session asks, under its name and since when.
fn asked(app: &Snowkite, session: &Session) -> Option<El> {
    let asked = questions::in_card(app, session)?;
    let theme = &app.look.theme;
    let name = text(display_name(&session.name, session.title.as_deref()).to_owned()).font(sizes::LABEL).color(theme.colors.text_secondary).truncate().grow(1.0).min_w(0.0);
    let mark = session_pin(&format!("card-pin-{}", session.id), session, app.state.store.seen(), false, None, theme);
    let since = rows::since(app, session);
    let head = row().w_full().gap(sizes::SPACE_2).items_center().mb(sizes::SPACE_2).child(mark.ml(-2.0)).child(name).child(since);
    let body = col().key(format!("card-asks-{}", session.id)).w_full().min_h(0.0).shrink().padding(sizes::SPACE_3).scroll(ScrollSpec::default());
    Some(body.child(head).child(asked))
}
