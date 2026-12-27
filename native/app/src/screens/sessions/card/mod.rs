//! The card beside a row of the list (`src/command/RowCard.tsx`): what the session asks, answered there, else its last
//! answer and a one line reply.
//!
//! The pointer opens it after a moment, the arrows at once. It never takes the keyboard by itself: Tab goes from the row
//! into it. A click or the keyboard in it holds it; Escape, a click elsewhere, a scroll of the list close it.

use std::cell::Cell;
use std::time::Duration;

use rune::{Align, Cursor, Cx, El, PointerButton, PointerEvent, ScrollSpec, Shadow, Side, TextEdit, TextStyle, Transition, Tx, auto_grow, col, el, row, text, text_input};
use rune_kit::headless;
use snowkite_core::protocol::{ClientMessage, Event, PostKind, Session, TeamPost, TeamRun};
use snowkite_core::rules::js;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::list::ask_card::switch_delay;
use snowkite_core::state::list::last_said::last_said;
use snowkite_core::state::list::queue::attention_kind;
use snowkite_core::state::list::session_line::asker_of;
use snowkite_core::state::store::drafts::run_draft;
use snowkite_core::state::thread::results::ResultVersion;
use snowkite_core::words::t;

use super::lines::Kind;
use super::{runs, session};
use crate::screens::composer::{r#box as message_box, dictation};
use crate::screens::shared::media::Prose;
use crate::screens::{conversation::result, questions};
use crate::theme::{Colors, sizes};
use crate::{Snowkite, icons};

const CARD: &str = "row-card";
const FIELD: &str = "card-reply";
/// Before it opens on a session that asks, or that said something; then before it closes. In milliseconds.
const OPEN: u64 = 180;
const PREVIEW: u64 = 380;
const CLOSE: u64 = 160;
/// How long the list may still scroll after an arrow, in seconds: that scroll does not close the card.
const SCROLLS: f64 = 0.6;
const WIDTH: f32 = 368.0;
const TALLEST_ASKED: f32 = 512.0;
const TALLEST_READ: f32 = 320.0;
/// The room left around it in the window.
const EDGE: f32 = 12.0;
const GAP: f32 = 8.0;
/// Narrower, the list has no room beside it (`WIDE_LAYOUT`).
const WIDE: f32 = 960.0;
/// A last message this long is all on the line of its row.
const SHORT_LINE: usize = 36;
/// `MAX_TEAM_TASK`, shared/teams.ts: longer, the server cuts it.
const MAX_WORDS: usize = 20_000;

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

fn last_post(run: &TeamRun) -> Option<&TeamPost> {
    let said = |post: &&TeamPost| matches!(post.kind, PostKind::Say | PostKind::Message) && post.text.as_ref().is_some_and(|text| !text.is_empty());
    run.feed.iter().flatten().rev().find(said)
}

/// The run a session is in, once it is known.
fn run_of<'a>(app: &'a Snowkite, session: &Session) -> Option<&'a TeamRun> {
    runs::run(app, &session.team.as_ref()?.run_id)
}

/// The draft its reply is written in: that of the session, or of its pipeline.
fn draft_of(app: &Snowkite, id: &str) -> Option<String> {
    let session = session(app, id)?;
    Some(run_of(app, session).map_or_else(|| id.to_owned(), |run| run_draft(&run.id)))
}

/// The session a row has a card for, and whether it asks something: none for one already open, nor for keys.
fn card_of(app: &Snowkite, key: &str) -> Option<(String, bool)> {
    let Kind::Row { session: front, .. } = &app.sessions.line(key)?.kind else { return None };
    let front = session(app, front).filter(|front| !is_open(app, &front.id))?;
    let own: Vec<&Session> = match &front.team {
        Some(team) => app.state.sessions().iter().filter(|each| each.team.as_ref().is_some_and(|each| each.run_id == team.run_id)).collect(),
        None => vec![front],
    };
    if let Some(asker) = asker_of(&own) {
        return (!is_open(app, &asker.id)).then(|| (asker.id.clone(), true));
    }
    let more = if front.team.is_some() {
        run_of(app, front).and_then(last_post).is_some()
    } else {
        js::len(&front.last_message) > SHORT_LINE || attention_kind(front, app.state.store.seen()).is_some()
    };
    (more && front.permissions.is_empty()).then(|| (front.id.clone(), false))
}

fn later(app: &mut Snowkite, next: Option<Shown>, ms: u64, tx: &mut Tx) {
    let delay = Duration::from_millis(ms);
    app.sessions.card.next = Some((next, tx.clock() + delay.as_secs_f64()));
    tx.wake_after(delay);
}

fn show(app: &mut Snowkite, shown: Shown, tx: &mut Tx) {
    if let Some(draft) = draft_of(app, &shown.session) {
        message_box::open(app, &draft);
    }
    app.act(tx, |desk| desk.peek(Some(&shown.session)));
    let card = &mut app.sessions.card;
    (card.shown, card.next, card.clicked, card.keyboard) = (Some(shown), None, false, false);
}

/// Closes it at once; false when there was none.
pub fn close(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let card = &mut app.sessions.card;
    (card.next, card.clicked, card.keyboard) = (None, false, false);
    let gone = card.shown.take();
    let was = gone.is_some();
    if let Some(draft) = gone.and_then(|shown| draft_of(app, &shown.session)) {
        app.message_box.edit_mut(&draft).focused = false;
    }
    if was {
        app.act(tx, |desk| desk.peek(None));
    }
    was
}

/// Escape: a dictation in it is given up first, then it closes. False when there was no card.
pub fn escape(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let said = app.sessions.card.shown().and_then(|id| questions::answer(app, id));
    said.is_some_and(|field| dictation::cancel(app, &field.id, tx)) || close(app, tx)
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
        let delay = match &next {
            _ if card.shown.is_some() => switch_delay(f64::from(card.entered_at), f64::from(at.window_x)),
            Some((_, true)) => OPEN,
            _ => PREVIEW,
        };
        card.entered_at = at.window_x;
        let place = [at.window_x - at.x, at.window_y - at.y, at.w, at.h];
        let next = next.map(|(session, _)| Shown { session, row: key.clone(), by_keys: false, at: Cell::new(Some(place)) });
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
        Some((session, _)) => show(app, Shown { session, row: key.to_owned(), by_keys: true, at: Cell::default() }, tx),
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
    let keys = |session: &Session| session.permissions.first().is_some_and(|prompt| prompt.secrets.is_some());
    seen && !is_open(app, id) && session(app, id).is_some_and(|session| !keys(session))
}

pub fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
    let gone = app.sessions.card.shown().is_some_and(|id| !stands(app, id));
    let mut changed = gone && close(app, tx);
    if let Some((next, _)) = app.sessions.card.next.take_if(|(_, due)| *due <= now) {
        match next {
            Some(next) if stands(app, &next.session) => show(app, next, tx),
            _ => drop(close(app, tx)),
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
    let tallest = if of.permissions.is_empty() { TALLEST_READ } else { TALLEST_ASKED };
    let whole = col()
        .key(CARD)
        .role("group")
        .label(name)
        .w(WIDTH)
        .max_h(tallest.min(height - 2.0 * EDGE))
        .radius(sizes::RADIUS_LG)
        .clip_rounded(sizes::RADIUS_LG)
        .fill(c.field)
        .border(1.0, c.line)
        .box_shadow(shadow(16.0, 40.0, c.shade_3))
        .box_shadow(shadow(2.0, 6.0, c.shade_2))
        .child(card(app, &shown.session, cx));
    let whole = whole
        .on_hover_change(|app: &mut Snowkite, on, tx: &mut Tx| {
            if on {
                app.sessions.card.next = None;
            } else {
                leave(app, tx);
            }
        })
        .on_any_press(|app: &mut Snowkite, _: PointerButton, at: PointerEvent, tx: &mut Tx| {
            if at.x >= 0.0 && at.y >= 0.0 && at.x < at.w && at.y < at.h {
                (app.sessions.card.clicked, app.sessions.card.next) = (true, None);
            } else {
                close(app, tx);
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

/// What the card of the session with this id holds.
pub fn card(app: &Snowkite, id: &str, _: &mut Cx<Snowkite>) -> El {
    let Some(session) = session(app, id) else { return el() };
    let c = &app.look.theme.colors;
    let who = |name: String| text(name).font(sizes::LABEL).color(c.text_secondary).truncate().mb(sizes::SPACE_4);
    let body = |key: String| col().key(key).w_full().min_h(0.0).shrink().padding(sizes::SPACE_3).scroll(ScrollSpec::default());
    if let Some(asked) = questions::in_card(app, session) {
        let name = session.team.as_ref().map(|_| who(display_name(&session.name, session.title.as_deref()).to_owned()));
        return body(format!("card-asks-{id}")).children(name).child(asked);
    }
    let run = run_of(app, session);
    let post = run.and_then(last_post);
    let name = run.zip(post).and_then(|(run, post)| post.from.as_deref().map(|from| runs::name_of(run, None, from))).filter(|name| !name.is_empty());
    let said = app.state.store.log(id).map(|log| last_said(log.events())).unwrap_or_default();
    let words = post.and_then(|post| post.text.as_deref()).or(said.text).unwrap_or(&session.last_message);
    let key = format!("card-{id}");
    let made = said.card.filter(|_| run.is_none()).and_then(|made| match made {
        Event::Files { files, result: Some(made), .. } => {
            Some(result::card(app, id, &format!("{key}-result"), files, made, ResultVersion { version: 1, replaced: false }).mt(10.0))
        }
        _ => None,
    });
    let read = body(format!("card-said-{id}")).children(name.map(who)).child(Prose::new(&key, words).small().build(app)).children(made);
    let ended = run.is_some_and(|run| run.ended == Some(true));
    let unread = run.is_none() && attention_kind(session, app.state.store.seen()).is_some();
    col().w_full().min_h(0.0).shrink().child(read).children((!ended).then(|| reply(app, session, unread, c)))
}

/// One line to answer with: Enter sends it. The button says Seen while nothing is typed.
fn reply(app: &Snowkite, session: &Session, unread: bool, c: &Colors) -> El {
    let words = &t().session.list;
    let id = session.id.clone();
    let draft = draft_of(app, &id).unwrap_or_else(|| id.clone());
    let empty = TextEdit::default();
    let edit = app.message_box.edit(&draft).unwrap_or(&empty);
    let typed = !js::trim(&edit.text).is_empty();
    let (edited, kept, entered, pressed) = (draft.clone(), draft, id.clone(), id);
    let input = text_input(edit, TextStyle::new(sizes::TEXT_SM, sizes::REGULAR).lh(20.0))
        .key(FIELD)
        .label((words.reply_to)(display_name(&session.name, session.title.as_deref())))
        .placeholder(words.reply, c.text_muted)
        .color(c.text)
        .no_focus_ring()
        .w_full()
        .return_inserts_newline(false)
        .on_edit(move |app: &mut Snowkite| app.message_box.edit_mut(&edited))
        .on_input_change(move |app: &mut Snowkite, tx: &mut Tx| message_box::keep(app, &kept, tx))
        .on_submit(move |app: &mut Snowkite, tx: &mut Tx| submit(app, &entered, false, tx));
    let input = col().grow(1.0).min_w(0.0).px(6.0).py(sizes::SPACE_1).child(auto_grow(input, 1, 4).max_h(88.0));

    let reads = unread && !typed;
    let off = !typed && !unread;
    let ink = if typed {
        c.accent_text
    } else if off {
        c.text_faint
    } else {
        c.text
    };
    let icon = if reads { icons::check() } else { icons::send_up() };
    let mut go = row().key("card-go").h(28.0).items_center().radius(sizes::RADIUS_MD).focus_ring(2.0, 0.0, c.focus);
    go = go.child(row().size(28.0, 28.0).center().child(icons::sized(icon, sizes::ICON_SM).color(ink)));
    go = go.children(reads.then(|| text(words.seen).font(sizes::LABEL).color(ink).nowrap().pr(10.0).a11y_hidden()));
    go = match (typed, off) {
        (true, _) => go.fill(c.accent).cursor(Cursor::Pointer),
        (_, true) => go,
        _ => go.fill(c.tint_2).hover_fill(c.tint_3).cursor(Cursor::Pointer),
    };
    let go = headless::Button::new(go).label(if reads { words.mark_read } else { words.send_reply }).disabled(off);
    let go = go.on_press(move |app: &mut Snowkite, tx: &mut Tx| submit(app, &pressed, true, tx)).build().shrink_by(0.0);
    row().w_full().shrink_by(0.0).items_end().gap(6.0).padding(sizes::SPACE_2).border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2).child(input).child(go)
}

/// Sends what is typed, or, by the button alone (`reads`), marks the session as read. What cannot leave stays, and it is said.
fn submit(app: &mut Snowkite, id: &str, reads: bool, tx: &mut Tx) {
    let Some(session) = session(app, id) else { return };
    let run = run_of(app, session).map(|run| run.id.clone());
    let Some(draft) = draft_of(app, id) else { return };
    let words = js::trim(app.message_box.text(&draft)).to_owned();
    let done = match run {
        _ if words.is_empty() => {
            if reads {
                app.act(tx, |desk| desk.read(id));
            }
            reads
        }
        Some(run_id) => {
            let sent = js::len(&words) <= MAX_WORDS && app.act(tx, |desk| desk.send(&ClientMessage::TeamSay { run_id, text: words, images: None, files: None }));
            if sent {
                app.message_box.clear(&draft);
                message_box::keep(app, &draft, tx);
            }
            sent
        }
        None => message_box::reply(app, id, &words, tx),
    };
    if done {
        close(app, tx);
    }
}
