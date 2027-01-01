//! The agent asks for an app of the Mac: at the foot of its view, else in the thread as a permission. No key answers it: nothing here takes the keyboard by
//! itself. A linked phone reads it, the answer is the computer's. `src/command/ComputerCard.tsx`, `useAnswerButtons.ts`.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use rune::{El, ScrollSpec, TextStyle, Tx, col, row, text};
use snowkite_core::protocol::{ClickButton, ClientMessage, ComputerAnswer, ComputerAsked, ComputerCard, Session};
use snowkite_core::state::workspace::computer::{keys_of, lines_of};
use snowkite_core::words::t;

use super::{IconSize, app_icon, in_front, on_device, send, state_of};
use crate::Snowkite;
use crate::kit::{Button, Tone, digits, ring};
use crate::screens::questions::fold;
use crate::theme::{Theme, sizes};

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

fn shut(app: &mut Snowkite, card: &str, time: Duration, tx: &mut Tx) {
    app.computer.cards.insert(card.to_owned(), Guard { until: Instant::now() + time, shut: true });
    tx.wake_after(time);
}

/// The cards that are gone.
pub(super) fn forget(app: &mut Snowkite) {
    let there: BTreeSet<&str> = app.state.workspace.computers.all().values().filter_map(|state| Some(state.card.as_ref()?.id.as_str())).collect();
    app.computer.cards.retain(|id, _| there.contains(id.as_str()));
}

pub(super) fn poll(app: &mut Snowkite) -> bool {
    let now = Instant::now();
    app.computer.cards.values_mut().filter(|guard| guard.shut && now >= guard.until).fold(false, |_, guard| {
        guard.shut = false;
        true
    })
}

fn answer(app: &mut Snowkite, session: &str, card: &str, answer: ComputerAnswer, tx: &mut Tx) {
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

fn title_of(card: &ComputerCard) -> String {
    let (ask, name) = (&t().computer.card.ask, card.app.name.as_str());
    match card.asked.as_ref().filter(|_| card.once) {
        Some(ComputerAsked::Open) => (ask.open)(name),
        Some(ComputerAsked::Look) => (ask.look)(name),
        Some(ComputerAsked::Type { text }) => (ask.r#type)(name, lines_of(text.as_str()).len() as f64),
        Some(ComputerAsked::Press { .. }) => (ask.press)(name),
        Some(ComputerAsked::Click { double: true, .. }) => (ask.double_click)(name),
        Some(ComputerAsked::Click { button, .. }) => match button {
            ClickButton::Right => (ask.click.right)(name),
            ClickButton::Middle => (ask.click.middle)(name),
            _ => (ask.click.left)(name),
        },
        Some(ComputerAsked::Scroll { .. }) => (ask.scroll)(name),
        Some(ComputerAsked::Other) | None => (ask.r#use)(name),
    }
}

/// The whole text or the key it would send: what the yes is about.
fn sent(asked: &ComputerAsked, theme: &Theme) -> Option<El> {
    let c = &theme.colors;
    match asked {
        ComputerAsked::Press { keys } => {
            let key = |key: String| {
                let cap = row().h(28.0).min_w(28.0).px(sizes::SPACE_2).items_center().justify_center().radius(sizes::RADIUS_SM);
                cap.fill(c.canvas).border(1.0, c.tint_3).child(text(key).font(sizes::BODY).color(c.text))
            };
            Some(row().w_full().flex_wrap().gap(sizes::SPACE_1).children(keys_of(keys).into_iter().map(key)))
        }
        ComputerAsked::Type { text: typed } => {
            let code = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).mono().lh(sizes::TEXT_XS * 1.5);
            let line = |(at, (line, entered)): (usize, (&str, bool))| {
                let number = digits(text((at + 1).to_string()).font(code).color(c.text_muted)).a11y_hidden();
                let entered = entered.then(|| text("↵").font(code).color(c.text_muted).label(t().computer.card.entered).help(t().computer.card.entered));
                let words = row().grow(1.0).min_w(0.0).child(text(line.to_owned()).font(code).color(c.text).wrap_anywhere().w_full());
                let row = row().w_full().pl(sizes::SPACE_2).pr(sizes::SPACE_3).py(2.0).gap(sizes::SPACE_2).items_start().role("listitem");
                row.child(row_end(number)).child(words).children(entered)
            };
            let lines = col().w_full().py(sizes::SPACE_2).children(lines_of(typed.as_str()).into_iter().enumerate().map(line));
            let list = col().key("computer-card-lines").role("list").w_full().max_h(192.0).shrink_by(0.0).scroll(ScrollSpec::default());
            Some(ring(list.radius(sizes::RADIUS_MD).fill(c.canvas).border(1.0, c.tint_2).focusable(true), theme).child(lines))
        }
        _ => None,
    }
}

/// The number of a line, against the line.
fn row_end(number: El) -> El {
    row().min_w(20.0).shrink_by(0.0).justify_end().child(number)
}

/// The icon, what is said in strong, and what is under it.
pub(super) fn ask_head(icon: El, title: &str, why: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let title = text(title.to_owned()).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(sizes::TEXT_MD * 1.4)).color(c.text).wrap_anywhere().w_full();
    let why = text(why.to_owned()).font(sizes::SMALL).color(c.text_secondary).wrap().w_full();
    row().w_full().gap(sizes::SPACE_3).items_center().child(icon).child(col().grow(1.0).min_w(0.0).child(title).child(why))
}

/// The foot of the view of the Mac apps: what the agent asks, or that it waits.
pub(super) fn foot(body: El, theme: &Theme) -> El {
    let c = &theme.colors;
    body.w_full().padding(14.0).gap(sizes::SPACE_3).border_sides([sizes::BORDER, 0.0, 0.0, 0.0], c.tint_2)
}

/// The same over the message box, where it may be put aside.
pub(super) fn over_the_box(app: &Snowkite, session: &Session) -> Option<El> {
    let asked = state_of(app, &session.id)?.card.as_ref()?;
    let theme = &app.look.theme;
    if !fold::is_folded(app, &asked.id) {
        return card(app, session, true).map(|card| fold::foldable(card, &asked.id, app.computer.cards.get(&asked.id).is_none_or(|guard| guard.shut), theme));
    }
    let why = t().computer.card.reasons.get(asked.reason.as_str()).unwrap_or_default();
    Some(fold::line(&asked.id, app_icon(app, &session.id, Some(&asked.app), IconSize::Small), &title_of(asked), why, theme))
}

pub(super) fn card(app: &Snowkite, session: &Session, joined: bool) -> Option<El> {
    let card = state_of(app, &session.id)?.card.as_ref()?;
    let (theme, words) = (&app.look.theme, &t().computer.card);
    let c = &theme.colors;
    let title = title_of(card);
    let reason = words.reasons.get(card.reason.as_str()).unwrap_or_default();
    let head = ask_head(app_icon(app, &session.id, Some(&card.app), IconSize::Medium), &title, reason, theme);
    let act = if on_device(app) {
        text(words.at_computer).font(sizes::SMALL).color(c.text_secondary).wrap().w_full()
    } else {
        let shut = app.computer.cards.get(&card.id).is_none_or(|guard| guard.shut);
        let button = |key: &str, name: &str, given: ComputerAnswer| {
            let (session, card) = (session.id.clone(), card.id.clone());
            Button::new(key, name).disabled(shut).on_press(move |app: &mut Snowkite, tx: &mut Tx| answer(app, &session, &card, given.clone(), tx))
        };
        let allow = button("computer-allow", if card.once { words.allow_once } else { words.allow }, ComputerAnswer::Allow).tone(Tone::Primary);
        let for_session =
            card.session.then(|| button("computer-session", words.allow_session, ComputerAnswer::Session).help((words.allow_session_hint)(&card.app.name)).build(theme));
        let always = card.always.then(|| button("computer-always", words.always, ComputerAnswer::Always).help(words.always_hint).build(theme));
        let refuse = button("computer-refuse", words.refuse, ComputerAnswer::Refuse);
        row().w_full().shrink_by(0.0).flex_wrap().gap(sizes::SPACE_2).child(allow.build(theme)).children(for_session).children(always).child(refuse.build(theme))
    };
    let body = col()
        // another card is another element: its buttons wait again
        .key(format!("computer-card-{}", card.id))
        .role("group")
        .label(title)
        .on_mount({
            let id = card.id.clone();
            move |app: &mut Snowkite, tx: &mut Tx| shut(app, &id, UNREAD, tx)
        })
        .child(head)
        .children(card.asked.as_ref().filter(|_| card.once).and_then(|asked| sent(asked, theme)))
        .child(act);
    Some(if joined { body.w_full().padding(sizes::SPACE_3).gap(sizes::SPACE_3) } else { foot(body, theme) })
}
