//! What a session asks (`PermissionPrompt.tsx`, `QuestionPrompt.tsx`, `SecretPrompt.tsx`, `LimitQuestion.tsx`): a
//! permission, a choice, a key, what to do at a limit.
//!
//! A key typed or pasted is only in the fields of [`keys::KeyRows`], which print nothing and are wiped when the request
//! goes; from there it goes to the server.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rune::{Cx, El, ScrollSpec, TextEdit, TextStyle, Tx, col, el, text};
use snowkite_core::protocol::{PermissionDecision, PermissionPrompt, Session};
use snowkite_core::state::{Change, desk, store};

use crate::screens::composer::dictation::Field;
use crate::theme::sizes;
use crate::{Panel, Place, Snowkite};

mod choices;
mod keys;
mod limit;
mod permission;
#[cfg(test)]
pub(crate) mod tests;

pub use keys::{KeyRows, secret_rows};
pub use limit::{first_limit, hear_limits, limit_card};

/// A request that just appeared answers nothing for this long: a double click must not answer what was not read.
const GUARD: Duration = Duration::from_millis(400);
/// When an answer got no update back (refused by the server), the buttons come back after this long.
const RETRY: Duration = Duration::from_secs(3);

#[derive(Debug, Default)]
pub struct Questions {
    /// by session: the request on screen, until it is answered
    asked: BTreeMap<String, Asked>,
    /// the keys being typed, by the place that asks for them
    rows: BTreeMap<String, KeyRows>,
    /// whose keys the window of keys is open on
    keys_of: Option<keys::Target>,
    limits: limit::Limits,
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
        let Some(session) = session(app, id) else { return el() };
        let Some(prompt) = session.permissions.first() else { return el() };
        let card = if prompt.secrets.is_some() {
            keys::prompt(app, id, prompt, cx)
        } else if prompt.questions.is_some() {
            choices::prompt(app, session, prompt, false)
        } else {
            permission::prompt(app, session, prompt, false)
        };
        framed(app, id, &prompt.request_id, card, cx)
    }
}

/// What this session asks, for the card of its row: without the frame nor the name, which are the card's. None for keys.
pub fn in_card(app: &Snowkite, session: &Session) -> Option<El> {
    let prompt = session.permissions.first().filter(|prompt| prompt.secrets.is_none())?;
    let asked = if prompt.questions.is_some() { choices::prompt(app, session, prompt, true) } else { permission::prompt(app, session, prompt, true) };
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

/// The card of a request, on top of the message box it is attached to: it scrolls past half the window.
fn framed(app: &Snowkite, id: &str, request: &str, card: El, cx: &mut Cx<Snowkite>) -> El {
    let c = &app.look.theme.colors;
    let radii = [sizes::RADIUS_LG, sizes::RADIUS_LG, 0.0, 0.0];
    let light = el().absolute(0.0, 0.0).w_full().h(64.0).linear_gradient(std::f32::consts::PI, [(0.0, c.permission.alpha(0.045)), (1.0, c.permission.alpha(0.0))]);
    let body = col().key("body").w_full().max_h(cx.window_height() * 0.55).scroll(ScrollSpec::default()).child(card);
    let ground = col().key(format!("request-{request}")).w_full().corners(radii).clip_corners(radii).fill(c.field).border_sides([1.0, 1.0, 0.0, 1.0], c.line);
    let ground = ground.on_mount(on(id, request, appeared)).child(light).child(body);
    col().w_full().px(sizes::SPACE_4).child(ground)
}

/// Words that wrap, even inside one.
fn words(said: impl Into<String>, font: TextStyle, color: rune::Color) -> El {
    text(said.into()).font(font).color(color).wrap_anywhere().w_full()
}

/// Says that a closure gives a field of what it is given.
fn lens_of<F: for<'a> Fn(&'a mut Snowkite) -> Option<&'a mut TextEdit>>(lens: F) -> F {
    lens
}
