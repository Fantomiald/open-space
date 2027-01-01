//! What a session asks (`PermissionPrompt.tsx`, `QuestionPrompt.tsx`, `SecretPrompt.tsx`, `LimitQuestion.tsx`): a
//! permission, a choice, a key, what to do at a limit.
//!
//! A key typed or pasted is only in the fields of [`keys::KeyRows`], which print nothing and are wiped when the request
//! goes; from there it goes to the server.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rune::{Cx, El, ScrollSpec, TextEdit, TextStyle, Tx, col, el, text};
use snowkite_core::protocol::{PermissionDecision, PermissionPrompt, Session};
use snowkite_core::rules::js;
use snowkite_core::state::{Change, desk, store};

use crate::screens::composer::dictation::Field;
use crate::{Panel, Place, Snowkite};

mod choices;
pub mod fold;
mod keys;
mod limit;
mod permission;
#[cfg(test)]
pub(crate) mod tests;

pub use keys::{KeyRows, peek, secret_rows};
pub use limit::{first_limit, hear_limits, held_by_a_limit, limit_card};

/// A request that just appeared answers nothing for this long: a double click must not answer what was not read.
const GUARD: Duration = Duration::from_millis(400);
/// When an answer got no update back (refused by the server), the buttons come back after this long.
const RETRY: Duration = Duration::from_secs(3);
const MAX_REASON: usize = 2000;
/// What the head of a card leaves to the arrow in its corner.
const ARROW: f32 = 28.0;

/// Where a request is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    /// over the message box of its session
    Dock,
    /// beside its row of the list
    Card,
    /// over the message box of its group, which says who asks and has its own margins
    Room,
}

#[derive(Debug, Default)]
pub struct Questions {
    /// by session: the request on screen, until it is answered
    asked: BTreeMap<String, Asked>,
    /// the keys being typed, by the place that asks for them
    rows: BTreeMap<String, KeyRows>,
    /// whose keys the window of keys is open on
    keys_of: Option<keys::Target>,
    limits: limit::Limits,
    /// the requests put aside: a line each
    folded: BTreeSet<String>,
}

/// A request, and what was done with it so far.
#[derive(Debug, Default)]
struct Asked {
    request: String,
    /// the window it is in: the one its buttons come back in
    window: Option<String>,
    /// its buttons answer nothing until then
    hold: Option<Instant>,
    /// the choices, and the answers of one's own, by question
    chosen: BTreeMap<String, Vec<String>>,
    other: BTreeMap<String, TextEdit>,
    step: usize,
    /// the question to go on to, and when: the choice stays in view for a moment
    next: Option<(usize, Instant)>,
    /// every line of its diff
    unfolded: bool,
    /// the lines of its command still under the bottom of its box
    below: usize,
    /// the saved keys left out
    skipped: BTreeSet<String>,
    why: Option<TextEdit>,
}

impl Place for Questions {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        keys::dialog(app, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Store(store::Change::Sessions | store::Change::Session(_)) => forget_answered(app),
            Change::Desk(desk::Change::Dialogs) => keys::follow_dialog(app, tx),
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let now = clock();
        let mut changed = limit::poll(app, tx);
        let window = tx.window_key().map(str::to_owned);
        for asked in app.questions.asked.values_mut().filter(|asked| asked.window == window) {
            for due in [asked.hold, asked.next.map(|(_, at)| at)].into_iter().flatten().filter(|due| *due > now) {
                tx.wake_after(due - now);
            }
            if asked.hold.is_some_and(|until| until <= now) {
                asked.hold = None;
                changed = true;
            }
            if let Some((step, _)) = asked.next.take_if(|(_, at)| *at <= now) {
                asked.step = step;
                changed = true;
            }
        }
        changed
    }
}

impl Panel for Questions {
    /// What this session waits to be answered.
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        shown(app, id, Spot::Dock, cx)
    }
}

/// The same over the message box of its group.
pub fn in_room(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    shown(app, id, Spot::Room, cx)
}

fn shown(app: &Snowkite, id: &str, spot: Spot, cx: &mut Cx<Snowkite>) -> El {
    let Some(session) = session(app, id) else { return el() };
    let Some(prompt) = session.permissions.first() else { return el() };
    if spot == Spot::Dock && fold::is_folded(app, &prompt.request_id) {
        return fold::of_session(app, session, prompt);
    }
    let card = if prompt.secrets.is_some() {
        keys::prompt(app, id, prompt, spot, cx)
    } else if prompt.questions.is_some() {
        choices::prompt(app, session, prompt, spot)
    } else {
        permission::prompt(app, session, prompt, spot)
    };
    let card = framed(id, &prompt.request_id, card, cx);
    if spot == Spot::Dock { fold::foldable(card, &prompt.request_id, held(app, id, &prompt.request_id), &app.look.theme) } else { card }
}

/// What this session asks, for the card of its row: without the frame nor the name, which are the card's. None for keys.
pub fn in_card(app: &Snowkite, session: &Session) -> Option<El> {
    let prompt = session.permissions.first().filter(|prompt| prompt.secrets.is_none())?;
    let asked = if prompt.questions.is_some() { choices::prompt(app, session, prompt, Spot::Card) } else { permission::prompt(app, session, prompt, Spot::Card) };
    // it never takes the keyboard by itself
    let shown = on(&session.id, &prompt.request_id, arrived);
    Some(col().key(format!("request-{}", prompt.request_id)).w_full().on_mount(shown).child(asked))
}

/// The answer of one's own to the question this session shows, for dictation.
pub fn answer(app: &Snowkite, id: &str) -> Option<Field> {
    let prompt = session(app, id)?.permissions.first()?;
    choices::answer(app, id, &prompt.request_id)
}

fn session<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

/// The request a session shows, while it is still this one.
fn prompt<'a>(app: &'a Snowkite, id: &str, request: &str) -> Option<&'a PermissionPrompt> {
    session(app, id)?.permissions.first().filter(|prompt| prompt.request_id == request)
}

/// The time what waits here is counted on: one that a change of the computer's date leaves alone.
#[cfg(not(test))]
fn clock() -> Instant {
    Instant::now()
}
#[cfg(test)]
use tests::clock;

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
}

/// Everything of a card is keyed under this.
pub fn key(id: &str) -> String {
    format!("ask-{id}")
}

/// What was done with this request, none before its first frame.
fn asked<'a>(app: &'a Snowkite, id: &str, request: &str) -> Option<&'a Asked> {
    app.questions.asked.get(id).filter(|asked| asked.request == request)
}

fn asked_mut<'a>(app: &'a mut Snowkite, id: &str, request: &str) -> Option<&'a mut Asked> {
    app.questions.asked.get_mut(id).filter(|asked| asked.request == request)
}

/// Whether the buttons of this request answer nothing now.
fn held(app: &Snowkite, id: &str, request: &str) -> bool {
    asked(app, id, request).is_none_or(|asked| asked.hold.is_some())
}

/// The request comes on screen in its session, for the first time or again.
fn appeared(app: &mut Snowkite, id: &str, request: &str, tx: &mut Tx) {
    arrived(app, id, request, tx);
    // its digits and arrows answer at once, unless the keyboard is somewhere already
    if prompt(app, id, request).is_some_and(|prompt| prompt.questions.is_some()) && tx.focused().is_none() {
        tx.focus_when_shown(key(id), false);
    }
}

/// Its buttons answer once it could be read.
fn arrived(app: &mut Snowkite, id: &str, request: &str, tx: &mut Tx) {
    let Some(prompt) = prompt(app, id, request) else { return };
    let rows = KeyRows::asked(prompt);
    if asked(app, id, request).is_none() {
        let other = prompt.questions.iter().flatten().map(|question| (question.question.clone(), TextEdit::default())).collect();
        app.questions.asked.insert(id.to_owned(), Asked { request: request.to_owned(), other, ..Asked::default() });
        app.questions.rows.remove(&keys::place(id));
        if let Some(rows) = rows {
            app.questions.rows.insert(keys::place(id), rows);
        }
    }
    let Some(asked) = asked_mut(app, id, request) else { return };
    let until = clock() + GUARD;
    asked.hold = Some(asked.hold.map_or(until, |hold| hold.max(until)));
    asked.window = tx.window_key().map(str::to_owned);
    tx.wake_after(GUARD);
}

/// Answers a request, unless its buttons are held: they are again until the request goes, or the server had its time.
fn give(app: &mut Snowkite, id: &str, request: &str, tx: &mut Tx, send: impl FnOnce(&mut desk::Click) -> bool) {
    if held(app, id, request) || prompt(app, id, request).is_none() || !app.act(tx, send) {
        return;
    }
    if let Some(asked) = asked_mut(app, id, request) {
        asked.hold = Some(clock() + RETRY);
        tx.wake_after(RETRY);
    }
}

fn decide(app: &mut Snowkite, id: &str, request: &str, decision: PermissionDecision, tx: &mut Tx) {
    give(app, id, request, tx, |desk| desk.answer_permission(id, request, decision, now()));
}

fn refuse(app: &mut Snowkite, id: &str, request: &str, tx: &mut Tx) {
    let why = asked(app, id, request).and_then(|asked| asked.why.as_ref()).map(|why| js::head(js::trim(&why.text), MAX_REASON)).filter(|why| !why.is_empty());
    give(app, id, request, tx, |desk| desk.answer_because(id, request, PermissionDecision::Deny, why, now()));
}

/// What a button does with the request it was drawn for.
fn on(id: &str, request: &str, act: impl Fn(&mut Snowkite, &str, &str, &mut Tx) + 'static) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    let (id, request) = (id.to_owned(), request.to_owned());
    move |app: &mut Snowkite, tx: &mut Tx| act(app, &id, &request, tx)
}

/// Lets go of the requests that are no longer asked, and of the keys typed for them.
fn forget_answered(app: &mut Snowkite) {
    let mut asked = std::mem::take(&mut app.questions.asked);
    asked.retain(|id, asked| {
        let still = prompt(app, id, &asked.request).is_some();
        if !still {
            app.questions.rows.remove(&keys::place(id));
        }
        still
    });
    app.questions.asked = asked;
}

fn framed(id: &str, request: &str, card: El, cx: &mut Cx<Snowkite>) -> El {
    let body = col().key("body").w_full().min_h(0.0).shrink().max_h(cx.window_height() * 0.55).scroll(ScrollSpec::default()).scroll_edge_fade(12.0).child(card);
    col().key(format!("request-{request}")).w_full().min_h(0.0).shrink().on_mount(on(id, request, appeared)).child(body)
}

/// Words that wrap, even inside one.
fn words(said: impl Into<String>, font: TextStyle, color: rune::Color) -> El {
    text(said.into()).font(font).color(color).wrap_anywhere().w_full()
}

/// Says that a closure gives a field of what it is given.
fn lens_of<F: for<'a> Fn(&'a mut Snowkite) -> Option<&'a mut TextEdit>>(lens: F) -> F {
    lens
}
