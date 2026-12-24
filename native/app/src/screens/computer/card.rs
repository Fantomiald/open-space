//! The agent asks for an app of the Mac, in the look of a permission. No key answers it: nothing here takes the keyboard by
//! itself. A linked phone reads it, the answer is the computer's. `src/command/ComputerCard.tsx`, `useAnswerButtons.ts`.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use atrium_core::protocol::{ClientMessage, ComputerAnswer, ComputerReason, Session};
use atrium_core::words::t;
use rune::{El, TextStyle, Tx, col, row, text};

use super::{in_front, name_of, on_device, send, state_of};
use crate::Atrium;
use crate::kit::{Button, Tone};
use crate::screens::shared::marks::session_pin;
use crate::theme::sizes;

/// The buttons of a new card do nothing for this long: a double click must not answer what was not read.
const UNREAD: Duration = Duration::from_millis(400);
/// An answer the server refused without a word: the buttons come back after this long.
const RETRY: Duration = Duration::from_secs(3);

/// The buttons of a card do nothing until then.
pub(super) struct Guard {
    until: Instant,
    /// as it is drawn
    shut: bool,
}

fn shut(app: &mut Atrium, card: &str, time: Duration, tx: &mut Tx) {
    app.computer.cards.insert(card.to_owned(), Guard { until: Instant::now() + time, shut: true });
    tx.wake_after(time);
}

/// The cards that are gone.
pub(super) fn forget(app: &mut Atrium) {
    let there: BTreeSet<&str> = app.state.workspace.computers.all().values().filter_map(|state| Some(state.card.as_ref()?.id.as_str())).collect();
    app.computer.cards.retain(|id, _| there.contains(id.as_str()));
}

pub(super) fn poll(app: &mut Atrium) -> bool {
    let now = Instant::now();
    app.computer.cards.values_mut().filter(|guard| guard.shut && now >= guard.until).fold(false, |_, guard| {
        guard.shut = false;
        true
    })
}

fn answer(app: &mut Atrium, session: &str, card: &str, answer: ComputerAnswer, tx: &mut Tx) {
    if app.computer.cards.get(card).is_none_or(|guard| Instant::now() < guard.until) {
        return;
    }
    if !in_front(tx) {
        // the second click of a double one is no answer either
        shut(app, card, UNREAD, tx);
    } else if send(app, &ClientMessage::ComputerAnswer { session_id: session.to_owned(), card_id: card.to_owned(), answer }, tx) {
        shut(app, card, RETRY, tx);
    }
}

/// `joined`: on top of the message box, which goes on from it; else a card of its own, in the view of the Mac apps.
pub(super) fn card(app: &Atrium, session: &Session, joined: bool) -> Option<El> {
    let card = state_of(app, &session.id)?.card.as_ref()?;
    let (theme, words) = (&app.look.theme, &t().computer.card);
    let c = &theme.colors;
    let title = (words.title)(name_of(session), &card.app.name);
    let line = |words: &str, color| text(words.to_owned()).font(sizes::BODY).color(color).wrap().w_full();
    let reason = if card.reason == ComputerReason::New { None } else { words.reasons.get(card.reason.as_str()) };
    let said = text(title.clone()).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD).lh(sizes::TEXT_XS * sizes::LEADING)).color(c.text).wrap().min_w(0.0).shrink();
    let what = row().w_full().gap(6.0).items_center().child(session_pin("computer-card-pin", session, app.state.store.seen(), false, None, false, theme)).child(said);
    let act = if on_device(app) {
        line(words.at_computer, c.text)
    } else {
        let shut = app.computer.cards.get(&card.id).is_none_or(|guard| guard.shut);
        let button = |key: &str, name: &str, given: ComputerAnswer| {
            let (session, card) = (session.id.clone(), card.id.clone());
            Button::new(key, name).disabled(shut).on_press(move |app: &mut Atrium, tx: &mut Tx| answer(app, &session, &card, given.clone(), tx))
        };
        let allow = button("computer-allow", if card.once { words.allow_once } else { words.allow }, ComputerAnswer::Allow).tone(Tone::Primary);
        row().w_full().flex_wrap().pt(10.0).gap(sizes::SPACE_2).child(allow.build(theme)).child(button("computer-refuse", words.refuse, ComputerAnswer::Refuse).build(theme))
    };
    let body = col()
        // another card is another element: its buttons wait again
        .key(format!("computer-card-{}", card.id))
        .role("group")
        .label(title)
        .w_full()
        .padding(sizes::SPACE_3)
        .gap(if joined { sizes::SPACE_2 } else { sizes::SPACE_4 })
        .on_mount({
            let id = card.id.clone();
            move |app: &mut Atrium, tx: &mut Tx| shut(app, &id, UNREAD, tx)
        })
        .child(what)
        .children(reason.map(|reason| line(reason, c.text)))
        .child(line(if card.once { words.means_once } else { words.means }, c.text_secondary))
        .child(act);
    Some(if joined {
        let top = [sizes::RADIUS_LG, sizes::RADIUS_LG, 0.0, 0.0];
        let tint = [(0.0, c.permission.alpha(0.045)), (1.0, c.permission.alpha(0.0))];
        let body = body.corners(top).linear_gradient(std::f32::consts::PI, tint).border_sides([sizes::BORDER, sizes::BORDER, 0.0, sizes::BORDER], c.line);
        col().w_full().px(sizes::SPACE_4).child(col().w_full().corners(top).fill(c.field).child(body))
    } else {
        let body = body.radius(sizes::RADIUS_LG).fill(c.permission.alpha(0.05)).border(sizes::BORDER, c.permission.alpha(0.4));
        col().w_full().px(14.0).pb(sizes::SPACE_2).child(body)
    })
}
