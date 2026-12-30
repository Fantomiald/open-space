//! The box around the field: what waits and what the session has to say above it, its tools and its button under it.

use std::time::Duration;

use rune::time::LocalTime;
use rune::{Color, Cursor, Cx, El, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::TimeWords;
use snowkite_core::protocol::{ClientMessage, PlanStatus, Preferences, Session, SessionState, TimeFormat};
use snowkite_core::rules::js;
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::state::layout::out::parse_out;
use snowkite_core::state::list::labels::{ContextLevel, Words, context_level, is_running};
use snowkite_core::state::list::queue::is_paused;
use snowkite_core::state::teams::agents::agent_name;
use snowkite_core::state::thread::elements::brief;
use snowkite_core::state::thread::hints;
use snowkite_core::words::{locale, t};

use super::files::{self, Over};
use super::send::{self, Ask, tell};
use super::{field, offers, session, wall_now};
use crate::icons::marks::agent_logo;
use crate::kit::{Button, Tone, digits, icon_button, ring};
use crate::screens::accounts::claude::{relays, sign_in};
use crate::screens::claude_views;
use crate::screens::composer::dictation::{self, Dictation};
use crate::screens::conversation::{blocks, message};
use crate::screens::menus::{Item, MenuItems, menu_under, session_tune_menu};
use crate::screens::shared::marks::{cache_band, can};
use crate::screens::window::{out, session as session_window, stack};
use crate::theme::sizes;
use crate::{Panel, Snowkite, icons};

/// The room around the box in its window.
const MARGIN: f32 = 16.0;
/// Under this width the two ways to send have a line of their own under the tools.
const BESIDE: f32 = 600.0;

/// Whether the window of this session is a small one: the conversation keeps its height.
pub(super) fn compact(app: &Snowkite, id: &str, cx: &Cx<Snowkite>) -> bool {
    out::session_of(cx.window_key()).is_none() && stack::compact(app, id)
}

/// Whether the field of this session is one line: it is empty and without the keyboard, and something else than the
/// conversation is looked at.
pub(super) fn folded(app: &Snowkite, id: &str, cx: &Cx<Snowkite>) -> bool {
    let rests = app.message_box.drafts.get(id).is_none_or(|draft| !draft.fold.open && draft.edit.text.is_empty() && !draft.edit.is_composing() && draft.files.is_empty());
    rests && session_window::covers_talk(app, id, cx.window_key())
}

pub(super) fn composer(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    let c = &app.look.theme.colors;
    let draft = app.message_box.drafts.get(id);
    // always there: what comes and goes in it does not move the field, which is known by its place
    let mut top = col().key("box-top").w_full();
    if let Some(note) = draft.and_then(|draft| draft.note) {
        let words = text(note).font(sizes::SMALL).color(c.text_secondary).wrap().a11y_hidden();
        top = top.child(el().key("box-note").w_full().px(14.0).pt(8.0).role("status").label(note).child(words));
    }
    let session = session(app, id);
    let folded = folded(app, id, cx);
    if let Some(session) = session {
        top = top.children(above(app, session, folded, cx));
    }
    // folded, the button is beside the field; it stays the same element, or the press that opens the field would be lost
    let written = col().min_w(0.0).child(field(app, id, send::submit, cx));
    let written = if folded { written.grow(1.0).flex_basis(0.0) } else { written.w_full() };
    let mut line = row().w_full().flex_wrap().items_center().child(written);
    if folded {
        line = line.gap(4.0).padding(4.0);
    }
    if let Some(session) = session {
        line = line.child(under(app, session, folded, cx));
    }
    let of = id.to_owned();
    let inside = col().w_full().child(top).child(line);
    let inside = inside.on_focus_within_change(move |app: &mut Snowkite, within, tx: &mut Tx| app.message_box.draft(&of).fold.focused(within, tx));
    with_escape(id, col().key("composer").w_full().child(files::taking(app, inside, id, Over::Box)))
}

pub fn dock(app: &Snowkite, id: &str, asks: bool, attached: impl IntoIterator<Item = (&'static str, El)>, composer: Option<El>) -> El {
    let c = &app.look.theme.colors;
    let light = asks.then(|| {
        let tint = [(0.0, c.permission.alpha(0.045)), (1.0, c.permission.alpha(0.0))];
        el().key("dock-light").absolute(0.0, 0.0).w_full().h(64.0).linear_gradient(std::f32::consts::PI, tint).inert().a11y_hidden()
    });
    let mut attached = attached.into_iter().peekable();
    let mut parts = vec![];
    while let Some((key, part)) = attached.next() {
        let edge = (attached.peek().is_some() || composer.is_some()).then(|| el().w_full().h(sizes::BORDER).shrink_by(0.0).fill(c.tint_2));
        // what is over the field takes the height that is left: the field and its button never leave. A request
        // scrolls by itself, and a second scroll around it would hold the wheel before its buttons; the rest scrolls here
        let read = if key == "dock-asked" { part } else { col().key(format!("{key}-scroll")).w_full().min_h(0.0).shrink().scroll(ScrollSpec::default()).child(part) };
        parts.push(col().key(key).w_full().min_h(0.0).shrink().child(read).children(edge));
    }
    let focused = app.message_box.drafts.get(id).is_some_and(|draft| draft.edit.focused);
    let edge = match (focused, asks) {
        (true, _) => c.tint_4,
        (false, true) => c.line,
        (false, false) => c.tint_3,
    };
    let inside = col()
        .w_full()
        .min_h(0.0)
        .shrink()
        .radius(sizes::RADIUS_LG - 1.0)
        .clip_rounded(sizes::RADIUS_LG - 1.0)
        .children(light)
        .children(parts)
        .children(composer.map(|composer| composer.shrink_by(0.0)));
    let card =
        col().w_full().min_h(0.0).shrink().max_w(app.look.choice().thread_width).radius(sizes::RADIUS_LG).fill(app.look.theme.typed_in()).border(sizes::BORDER, edge).child(inside);
    col().w_full().min_h(0.0).shrink().px(MARGIN).pb(MARGIN).items_center().child(card)
}

fn with_escape(id: &str, composer: El) -> El {
    let of = id.to_owned();
    composer.on_key_preview(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| escape(app, &of, event, tx))
}

/// Escape is for the window, and the field keeps the keyboard: Rune would take it for itself, and leave the field. Not in
/// the middle of a composition, nor with a list open over the field, which it closes.
fn escape(app: &mut Snowkite, id: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    let composing = app.message_box.drafts.get(id).is_some_and(|draft| draft.edit.is_composing());
    let own = event.key == Key::Escape && tx.text_focused() && !composing && offers::chosen(app, id).is_none() && session(app, id).is_some();
    if own {
        // the keys of its own window: one taken out has none of the main window's shortcuts
        match tx.window_key().and_then(parse_out) {
            Some(_) => out::key(app, event, tx),
            None => crate::key(app, event, tx),
        };
    } else {
        message::typing(app);
    }
    own
}

fn above(app: &Snowkite, session: &Session, folded: bool, cx: &mut Cx<Snowkite>) -> Vec<El> {
    let id = &session.id;
    let provider = session.provider.as_deref();
    let paused = is_paused(session);
    let mut lines = vec![];
    lines.extend(queue(app, session));
    lines.push(col().key("box-pending").w_full().child(blocks::pending(app, id, cx)));
    if !folded && (send::busy(session) || session.pending.as_ref().is_none_or(Vec::is_empty)) {
        lines.extend(plan(app, id));
    }
    if paused {
        lines.extend(session.paused_until.map(|until| pause(app, session, until)));
    }
    if session.signed_out && !send::busy(session) {
        lines.push(signed_out(app, session));
    }
    lines.extend(origin(app, session).filter(|_| !paused && session.pending_switch.is_none()));
    lines.extend(switching(app, session));
    // a word of the dictation takes their place
    let noted = dictation::noted(app, id);
    lines.extend(compact_hint(app, session).filter(|_| !noted && provider_can(provider, Capability::Compact)));
    if !noted && provider_can(provider, Capability::CacheTimer) {
        let (open, toggled) = (app.message_box.drafts.get(id).is_some_and(|draft| draft.cache_open), id.clone());
        let toggle = move |app: &mut Snowkite, open, _: &mut Tx| app.message_box.draft(&toggled).cache_open = open;
        let band = cache_band(&format!("cache-{id}"), session, app.message_box.now, app.state.store.preferences(), open, &app.look.theme, toggle);
        lines.extend(band);
    }
    lines.extend(over(app, id, cx));
    lines
}

/// What is right over the field of `id`, a session's or a pipeline's: a word of the dictation, then what leaves with the
/// message, what it quotes and its files.
pub fn over(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> Vec<El> {
    let note = col().key("box-dictation").w_full().child(dictation::note(app, &dictation::message(id)));
    [note].into_iter().chain(message::quotes(app, id, cx)).chain(files::strip(app, id)).collect()
}

/// The steps the agent gave itself, until all are done: the one it is at, and all of them once open
/// (`src/command/PlanStrip.tsx`).
fn plan(app: &Snowkite, id: &str) -> Option<El> {
    let plan = app.state.thread.plan(id);
    let done = plan.iter().filter(|step| step.status == PlanStatus::Completed).count();
    if done == plan.len() {
        return None;
    }
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = t().focus.steps;
    let current = plan.iter().find(|step| step.status == PlanStatus::InProgress).or_else(|| plan.iter().find(|step| step.status != PlanStatus::Completed));
    let current = current.map_or("", |step| step.text.as_str());
    let open = app.message_box.drafts.get(id).is_some_and(|draft| draft.plan_open);
    let count = format!("{done}/{}", plan.len());
    let chevron = icons::sized(icons::chevron_down(), sizes::ICON_SM).color(c.text_muted);
    let title = row().w_full().min_w(0.0).h(sizes::HEIGHT_SMALL).gap(sizes::SPACE_2).items_center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer).hover_group();
    let title = title
        .child(if open { chevron } else { chevron.rotate(-std::f32::consts::FRAC_PI_2) })
        .child(text(if open { words } else { current }.to_owned()).font(sizes::LABEL).color(c.text_secondary).group_color(c.text).truncate().shrink().min_w(0.0).a11y_hidden())
        .child(digits(text(count.clone()).font(sizes::CAPTION).color(c.text_muted)).a11y_hidden());
    let toggled = id.to_owned();
    let title = headless::Button::new(ring(title, theme).key(format!("plan-{id}"))).label(format!("{words}, {count}, {current}")).expanded(open);
    let title = title.on_press(move |app: &mut Snowkite, _: &mut Tx| {
        let open = &mut app.message_box.draft(&toggled).plan_open;
        *open = !*open;
    });
    let steps = open.then(|| {
        let steps = plan.iter().enumerate().map(|(at, step)| {
            let over = step.status == PlanStatus::Completed;
            let mark = el().size(14.0, 14.0).mt(1.0);
            let mark = match step.status {
                PlanStatus::Completed => mark.child(icons::sized(icons::check(), 14.0).color(c.text_muted)),
                PlanStatus::InProgress => mark.radius(7.0).border(1.5, c.working),
                _ => mark.radius(7.0).border(1.5, c.tint_3),
            };
            let said = text(step.text.clone()).font(sizes::SMALL).color(if over { c.text_muted } else { c.text }).wrap().grow(1.0).min_w(0.0);
            row().key(format!("plan-{id}-{at}")).role("listitem").w_full().gap(8.0).child(mark.a11y_hidden()).child(said)
        });
        let steps = col().role("list").label(words).w_full().gap(8.0).pt(4.0).pb(6.0).children(steps);
        col().key(format!("plan-{id}-steps")).w_full().max_h(144.0).scroll(ScrollSpec::default()).child(steps)
    });
    let strip = col().key("box-plan").role("region").label(words).w_full().pt(8.0).pr(8.0).pl(14.0).pb(if open { 6.0 } else { 8.0 });
    Some(strip.border_sides([0.0, 0.0, 1.0, 0.0], c.tint_2).child(title.build()).children(steps))
}

/// Claude refused the account of this session, which waits: whose, and the way back in when it is here.
fn signed_out(app: &Snowkite, session: &Session) -> El {
    let c = &app.look.theme.colors;
    let words = &t().composer.composer;
    let id = session.account.as_deref().unwrap_or_default();
    let account = app.state.accounts.accounts().iter().find(|account| session.machine.is_none() && account.id == id);
    let said = match (account, &session.machine) {
        (Some(account), _) => (words.signed_out)(if account.name.is_empty() { t().common.accounts.main } else { &account.name }),
        (None, Some(machine)) => (words.signed_out_there)(app.state.store.machine(machine).map_or(machine, |machine| &machine.listed.name)),
        (None, None) => words.signed_out_elsewhere.to_owned(),
    };
    let banner = Banner { key: "box-signed-out", icon: icons::alert().color(c.permission), words: said, tone: Some(c.permission), long: true, role: "status" };
    let sign_in = account.filter(|account| account.needs_sign_in()).map(|account| {
        let (name, help, asked) = sign_in(app, account);
        action(app, format!("signed-out-{}", session.id), Some(icons::login()), name, Some(help), c.permission, asked)
    });
    banner.build(app, sign_in)
}

/// What was sent during a turn and waits for its end.
fn queue(app: &Snowkite, session: &Session) -> Option<El> {
    let queued: Vec<_> = session.queued.iter().flatten().filter(|message| !message.quiet).collect();
    if queued.is_empty() {
        return None;
    }
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.composer;
    let (id, count) = (&session.id, queued.len() as f64);
    let (paused, busy) = (is_paused(session), send::busy(session));
    let held = queued.iter().any(|message| message.held);
    let read_next = queued.iter().all(|message| message.steering);
    let when = match (paused, held, busy) {
        (true, ..) => (words.leave_at_resume)(count),
        (_, true, _) => words.on_hold.to_owned(),
        _ if read_next => (words.read_next)(count),
        (_, _, true) => (words.leave_at_turn_end)(count),
        _ => String::new(),
    };
    let title = text(format!("{}{when}", (words.queued)(count))).font(sizes::SMALL).color(c.text_muted).wrap().grow(1.0).flex_basis(0.0).min_w(0.0);
    let mut head = row().w_full().min_h(sizes::HEIGHT_SMALL).items_center().gap(8.0).child(title);
    if !paused {
        let message = ClientMessage::SendNow { session_id: id.clone() };
        let now = Button::new(format!("queue-now-{id}"), if busy { words.send_now } else { words.send }).tone(Tone::Primary).small();
        let now = if busy { now.help(words.send_now_title) } else { now };
        head = head.child(
            now.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                tell(app, &message, tx);
            })
            .build(theme),
        );
    }
    let items = queued.into_iter().map(|message| {
        let line = message.sender.as_ref().map_or_else(|| brief(&message.text), |sender| format!("{}: {}", sender.name, message.text));
        let count = |icon: El, count: Option<u64>, said: fn(f64) -> String| {
            let count = count.filter(|count| *count > 0)?;
            let words = said(count as f64);
            let number = text(count.to_string()).font(sizes::SMALL).color(c.text_muted).a11y_hidden();
            Some(row().items_center().gap(2.0).role("note").label(words.clone()).help(words).child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted)).child(number))
        };
        let (session, queue, said) = (id.clone(), message.id.clone(), message.text.clone());
        let unqueue = move |app: &mut Snowkite, tx: &mut Tx| tell(app, &ClientMessage::Unqueue { session_id: session.clone(), queue_id: queue.clone() }, tx);
        let (remove, session) = (unqueue.clone(), id.clone());
        let edit = icon_button(format!("queue-edit-{}", message.id), words.edit_label, icons::pencil()).help(words.edit).small();
        let edit = edit.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            if !unqueue(app, tx) {
                return;
            }
            // back in the field, before what is being typed there
            send::put_before(app, &session, &said, tx);
            super::focus(app, &session, tx);
        });
        let off = icon_button(format!("queue-remove-{}", message.id), words.remove_label, icons::close()).help(words.remove).small();
        let off = off.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            remove(app, tx);
        });
        let tools = row().gap(4.0).group_opacity(0.0, 1.0).child(edit.build(theme)).child(off.build(theme));
        row()
            .key(format!("queue-{}", message.id))
            .w_full()
            .min_h(sizes::HEIGHT)
            .items_center()
            .gap(4.0)
            .role("listitem")
            .hover_group()
            .hover_group_focus()
            .child(text(line.replace('\n', " ")).font(sizes::BODY).color(c.text_secondary).truncate().shrink().min_w(0.0))
            .children(count(icons::image(), message.images, words.images))
            .children(count(icons::file(), message.files, words.files))
            .child(el().grow(1.0))
            .child(tools)
    });
    let list = col().key(format!("queue-list-{id}")).w_full().max_h(144.0).gap(4.0).role("list").scroll(ScrollSpec::default()).children(items);
    let inside = col().w_full().pl(14.0).pr(8.0).py(8.0).gap(4.0).role("region").label(words.queue_label).child(head).child(list);
    Some(col().key("box-queue").w_full().child(inside).child(el().w_full().h(sizes::BORDER).fill(c.tint_2)))
}

/// A line that says something of the session, with what can be done about it.
struct Banner {
    key: &'static str,
    icon: El,
    words: String,
    /// what tints it; none for a neutral one
    tone: Option<Color>,
    /// a whole sentence, which wraps in a narrow window
    long: bool,
    role: &'static str,
}

impl Banner {
    fn build(self, app: &Snowkite, actions: impl IntoIterator<Item = El>) -> El {
        let c = &app.look.theme.colors;
        let words = text(self.words.clone()).font(sizes::SMALL).color(c.text_secondary).a11y_hidden();
        let words = if self.long { words.wrap() } else { words.truncate() };
        let (ground, edge) = self.tone.map_or((c.tint_1, c.tint_2), |tone| (tone.alpha(0.07), tone.alpha(0.18)));
        let says = row().grow(1.0).flex_basis(if self.long { 192.0 } else { 0.0 }).min_w(0.0).items_center().gap(8.0).role(self.role).label(self.words);
        let says = says.child(icons::sized(self.icon, sizes::ICON_SM)).child(words.shrink().min_w(0.0));
        let line = row().w_full().min_h(34.0).pl(12.0).pr(if self.long { 8.0 } else { 4.0 }).items_center().gap(8.0).fill(ground);
        let line = if self.long { line.flex_wrap().py(6.0) } else { line };
        col().key(self.key).w_full().child(line.child(says).children(actions)).child(el().w_full().h(sizes::BORDER).fill(edge))
    }
}

/// A small button in the colour of its banner.
fn action(app: &Snowkite, key: String, icon: Option<El>, words: &str, help: Option<&str>, tone: Color, message: ClientMessage) -> El {
    let label = TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD);
    let body = row().h(sizes::HEIGHT_SMALL).px(8.0).gap(4.0).items_center().radius(sizes::RADIUS_SM).fill(tone.alpha(0.12)).hover_fill(tone.alpha(0.2)).cursor(Cursor::Pointer);
    let body = body.children(icon.map(|icon| icons::sized(icon, sizes::ICON_SM).color(tone)));
    let mut body = ring(body.child(text(words.to_owned()).font(label).color(tone).nowrap().a11y_hidden()), &app.look.theme).key(key);
    if let Some(help) = help {
        body = body.help(help.to_owned());
    }
    headless::Button::new(body)
        .label(words.to_owned())
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            tell(app, &message, tx);
        })
        .build()
}

fn home_preferences<'a>(app: &'a Snowkite, session: &Session) -> Option<&'a Preferences> {
    app.state.store.home(session.machine.as_deref()).preferences.as_deref().or(app.state.store.preferences())
}

fn switch(session: &Session, to: &str) -> ClientMessage {
    ClientMessage::SwitchProvider { session_id: session.id.clone(), to: to.to_owned() }
}

fn here(session: &Session) -> &str {
    session.provider.as_deref().filter(|provider| !provider.is_empty()).unwrap_or("claude")
}

/// A usage limit paused the session: whose, until when, and the ways not to wait.
fn pause(app: &Snowkite, session: &Session, until: f64) -> El {
    let c = &app.look.theme.colors;
    let words = &t().composer.composer;
    let preferences = home_preferences(app, session);
    let said = (words.at_limit)(&agent_name(here(session), preferences), &pause_time(until, app.message_box.now));
    let banner = Banner { key: "box-pause", icon: icons::pause().color(c.permission), words: said, tone: Some(c.permission), long: true, role: "status" };
    let relay = relays(app, &[session]).into_iter().next().map(|relay| {
        let name = agent_name(&relay, preferences);
        action(app, format!("limit-relay-{}", session.id), None, &(words.go_on_with)(&name), Some(&(words.go_on_with_title)(&name)), c.permission, switch(session, &relay))
    });
    let again = ClientMessage::ResumeNow { session_id: session.id.clone() };
    let again = action(app, format!("limit-again-{}", session.id), None, words.try_again, Some(words.try_again_title), c.permission, again);
    banner.build(app, relay.into_iter().chain([again]))
}

fn logo(app: &Snowkite, provider: &str) -> El {
    let c = &app.look.theme.colors;
    let color = match snowkite_core::rules::providers::base_of(provider).as_str() {
        "claude" => c.text_secondary,
        "codex" => c.codex,
        "gemini" => c.gemini,
        "kimi" => c.kimi,
        "opencode" => c.opencode,
        _ => c.custom_agent,
    };
    agent_logo(provider, sizes::ICON_SM).color(color)
}

/// A switch of agent waits for the end of the turn: it says so, and the current agent can be kept.
fn switching(app: &Snowkite, session: &Session) -> Option<El> {
    let to = &session.pending_switch.as_ref()?.to;
    let words = &t().composer.composer;
    let name = agent_name(to, app.state.store.home(session.machine.as_deref()).preferences.as_deref());
    let banner = Banner { key: "box-switch", icon: logo(app, to), words: (words.pending_switch)(&name), tone: None, long: true, role: "status" };
    let stay = action(
        app,
        format!("switch-cancel-{}", session.id),
        None,
        words.cancel_switch,
        Some(words.cancel_switch_title),
        app.look.theme.colors.text_secondary,
        switch(session, here(session)),
    );
    Some(banner.build(app, [stay]))
}

/// A usage limit made the session leave its agent: until when, then the offer to go back or stay.
fn origin(app: &Snowkite, session: &Session) -> Option<El> {
    let origin = session.limit_origin.as_ref()?;
    let ink = app.look.theme.colors.text_secondary;
    let words = &t().composer.composer;
    let preferences = home_preferences(app, session);
    let (home, running) = (agent_name(&origin.agent, preferences), agent_name(here(session), preferences));
    let waits = origin.back_at.filter(|at| *at > app.message_box.now);
    let said = waits.map_or_else(|| (words.is_back)(&home), |at| (words.meanwhile)(&running, &home, &pause_time(at, app.message_box.now)));
    let banner = Banner { key: "box-origin", icon: logo(app, here(session)), words: said, tone: None, long: true, role: "status" };
    let actions = waits.is_none().then(|| {
        let id = &session.id;
        let back = action(app, format!("origin-back-{id}"), None, &(words.back_to)(&home), Some(&(words.back_to_title)(&home)), ink, switch(session, &origin.agent));
        [back, action(app, format!("origin-stay-{id}"), None, &(words.stay_on)(&running), None, ink, switch(session, here(session)))]
    });
    Some(banner.build(app, actions.into_iter().flatten()))
}

/// Says when a long conversation is worth compacting, with the button that does it, told what to keep.
fn compact_hint(app: &Snowkite, session: &Session) -> Option<El> {
    let theme = &app.look.theme;
    let (level, tone) = match context_level(session.context.as_ref())? {
        ContextLevel::Calm => return None,
        ContextLevel::Rising => ("rising", theme.colors.permission),
        ContextLevel::High => ("high", theme.colors.error),
    };
    let hint = format!("{}:{level}", session.conversation_id.as_ref().unwrap_or(&session.id));
    if hints::compact_closed(&closed_hints(app), &hint) {
        return None;
    }
    let words = &t().session.context;
    let context = session.context.as_ref()?;
    let percent = js::round(context.used as f64 / context.max as f64 * 100.0).min(100.0);
    let banner = Banner { key: "box-compact", icon: icons::alert().color(tone), words: (words.level)(&(t().common.percent)(percent)), tone: Some(tone), long: false, role: "note" };
    let asked = ClientMessage::Send { session_id: session.id.clone(), text: words.compact_command.to_owned(), images: None, files: None, when: None };
    let compact = action(app, format!("compact-{}", session.id), None, words.compact, None, tone, asked);
    let hide = icon_button(format!("compact-hide-{}", session.id), words.hide, icons::close()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        let mut closed = closed_hints(app);
        hints::close_compact(&mut closed, &hint);
        app.act(tx, |desk| desk.keep(hints::KEY, closed.into()));
    });
    Some(banner.build(app, [compact, hide.build(theme)]))
}

fn closed_hints(app: &Snowkite) -> Vec<String> {
    app.state.desk.kept(hints::KEY).and_then(|kept| serde_json::from_value(kept.clone()).ok()).unwrap_or_default()
}

fn under(app: &Snowkite, session: &Session, folded: bool, cx: &mut Cx<Snowkite>) -> El {
    let id = &session.id;
    let under = format!("box-under-{id}");
    let room = cx.layout_size(&under).map_or(BESIDE, |[width, _]| width);
    let line = row().key(under).items_center();
    if folded {
        return line.child(send_button(app, session));
    }
    let line = line.w_full().gap(8.0).pt(10.0).px(8.0).pb(8.0);
    let small = compact(app, id, cx);
    // in words as the page, whatever the size of the window: a small one only places the menu over itself
    let tune = session_tune_menu(app, &format!("tune-{id}"), id, false, small.then(|| format!("s-{id}")).as_deref());
    let metered = can(&app.state.store, "inspect", session.machine.as_deref()) && session.context.as_ref().is_some_and(|context| context.max > 0);
    let meter = metered.then(|| claude_views::meter(app, id, cx));
    let tools = tools(app, id, tune.into_iter().chain(meter).collect(), cx);
    if send::chooses(app, session) && !dictation::busy(app, id) {
        let choices = send_choices(app, session);
        if room < BESIDE {
            let tools = row().w_full().items_center().child(tools);
            return line.child(col().grow(1.0).min_w(0.0).gap(8.0).child(tools).child(row().w_full().justify_end().child(choices.shrink())));
        }
        return line.child(tools).child(choices.shrink_by(0.0));
    }
    let line = line.child(tools);
    // the wave takes the room of the others
    if dictation::busy(app, id) { line } else { line.child(send_button(app, session)) }
}

pub(super) fn agent_of(app: &Snowkite, session: &Session) -> String {
    agent_name(here(session), home_preferences(app, session))
}

fn send_choices(app: &Snowkite, session: &Session) -> El {
    let theme = &app.look.theme;
    let words = &t().composer.composer;
    let (id, cut) = (session.id.clone(), session.id.clone());
    let steers = send::steers(app, session);
    let keys = if cfg!(target_os = "macos") { "⌘⇧enter" } else { "Ctrl+⇧+enter" };
    let cut = Button::new(format!("cut-{id}"), words.send_now).help((words.cut_and_send)(keys)).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        send::cut_in(app, &cut, tx);
        super::focus(app, &cut, tx);
    });
    let help = if steers { words.send_along_title.to_owned() } else { (words.queue_title)(&agent_of(app, session)) };
    let send =
        Button::new(format!("send-{id}"), if steers { words.send_along } else { words.queue }).tone(Tone::Primary).help(help).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            send::submit(app, &id, tx);
            super::focus(app, &id, tx);
        });
    row().key("box-choices").gap(6.0).items_center().child(cut.build(theme)).child(send.build(theme))
}

/// The tools under the field of `id`, a session's or a pipeline's (`src/command/ComposerTools.tsx`): "+", the
/// microphone, then `more` at their end, all but the microphone out of its way while it listens.
pub fn tools(app: &Snowkite, id: &str, more: Vec<El>, cx: &mut Cx<Snowkite>) -> El {
    let tools = row().key(format!("tools-{id}")).grow(1.0).min_w(0.0).items_center().gap(4.0).child(add_menu(app, id)).child(Dictation::of(app, id, cx));
    if dictation::busy(app, id) { tools } else { tools.child(el().grow(1.0)).children(more) }
}

/// "+" of a box: files, commands, a session to name.
pub fn add_menu(app: &Snowkite, id: &str) -> El {
    let key = format!("add-{id}");
    let button = icon_button(format!("{key}-trigger"), t().composer.attachments.add, icons::plus()).build(&app.look.theme);
    let (id, grouped) = (id.to_owned(), session(app, id).is_none());
    menu_under(key.clone(), button, move |_| {
        let words = &t().composer.attachments;
        let (chosen, named, asked) = (id.clone(), id.clone(), id.clone());
        MenuItems::new(words.add)
            .item(Item::new(words.attach).key(format!("{key}-files")).icon(icons::paperclip()).on_select(move |_, tx| files::choose(&chosen, tx)))
            .item(Item::new(words.commands).key(format!("{key}-commands")).icon(icons::slash_command()).shortcut("/").on_select(move |app: &mut Snowkite, tx| match grouped {
                // the palette's commands are those of a session: the group's box takes the "/" instead
                true => field::command(app, &asked, tx),
                false => app.act(tx, |desk| desk.open_palette(Some("/"))),
            }))
            .item(Item::new(words.mention).key(format!("{key}-mention")).icon(icons::at()).shortcut("@").on_select(move |app, tx| field::add(app, &named, "@", tx)))
    })
}

/// While it works and nothing is written, the button stops it (Escape too); a message written joins the turn.
fn send_button(app: &Snowkite, session: &Session) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let key = format!("send-{}", session.id);
    let id = session.id.clone();
    let words = &t().composer.composer;
    let ready = send::ready(app, session);
    if is_running(session) && !ready {
        let words = &t().session.detail;
        let starting = session.state == SessionState::Starting;
        let body = el().size(sizes::HEIGHT, sizes::HEIGHT).center().radius(sizes::RADIUS_MD).fill(c.text).child(el().size(10.0, 10.0).radius(1.5).fill(c.floor));
        let body = if starting { body.opacity(0.4) } else { body.cursor(Cursor::Pointer) };
        let stop = headless::Button::new(ring(body, theme).help(words.interrupt_title).key(key)).label(words.interrupt).disabled(starting);
        return stop
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                tell(app, &ClientMessage::Interrupt { session_id: id.clone() }, tx);
            })
            .build();
    }
    let stopped = matches!(session.state, SessionState::Closed | SessionState::Done | SessionState::Error);
    let label = match send::ask(app, session, app.message_box.text(&session.id)) {
        Ask::Shell(_) => words.run,
        Ask::Aside(_) => words.ask_aside,
        Ask::Message if stopped => words.resume_and_send,
        // one of Snowkite's own commands does not wait for the end of the turn
        Ask::Message if send::busy(session) && send::own(app, session).is_none() => words.queue,
        Ask::Message => words.send,
    };
    let send = icon_button(key, label, icons::sized(icons::send_up(), sizes::ICON_MD)).tone(Tone::Primary).disabled(!ready);
    send.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        send::submit(app, &id, tx);
        super::focus(app, &id, tx);
    })
    .build(theme)
}

/// "14:05": a time of today, or with its day. Both in milliseconds.
fn pause_time(until: f64, now: f64) -> String {
    let (then, today) = (LocalTime::at(until as i64), LocalTime::at(now as i64));
    let time = format!("{:02}:{:02}", then.hour, then.minute);
    let day = |at: f64, local: &LocalTime| (at as i64 / 1000 + i64::from(local.offset)).div_euclid(86_400);
    let (then_day, days) = (day(until, &then), day(until, &then) - day(now, &today));
    if days == 0 {
        return time;
    }
    let words = &Words;
    // the first of January 1970 was a Thursday
    let weekday = (then_day + 3).rem_euclid(7) as usize;
    let day = match days {
        ..=0 => words.today(),
        1 => words.tomorrow(),
        2..7 if locale() == "fr" => ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"][weekday].to_owned(),
        2..7 => ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][weekday].to_owned(),
        _ => words.on_date(then.day as u8, &format!("{:02}", then.month)),
    };
    words.at(&day, &time)
}

/// A time of day as the user has it written, from milliseconds.
pub(super) fn clock(app: &Snowkite) -> impl Fn(f64) -> String + 'static {
    let format = app.state.store.preferences().and_then(|preferences| preferences.time_format.clone());
    let twelve = match format {
        Some(TimeFormat::H12) => true,
        Some(TimeFormat::H24) => false,
        _ => locale() == "en",
    };
    move |at| {
        let LocalTime { hour, minute, .. } = LocalTime::at(at as i64);
        if twelve { format!("{:02}:{minute:02} {}", (hour + 11) % 12 + 1, if hour < 12 { "AM" } else { "PM" }) } else { format!("{hour:02}:{minute:02}") }
    }
}

/// Moves on the time of what counts down above a box: each second for the cache, each minute for a pause.
pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let cache = app.state.store.preferences().is_some_and(|preferences| preferences.cache_timer == Some(true));
    let held = |session: &&Session| app.message_box.shown.contains(&session.id);
    let step = app.state.sessions().iter().filter(held).fold(None, |step: Option<f64>, session| match session {
        _ if cache && session.cache.as_ref().is_some_and(|cache| !cache.requests.is_empty()) => Some(1000.0),
        _ if session.paused_until.is_some() || session.limit_origin.is_some() => Some(step.unwrap_or(60_000.0)),
        _ => step,
    });
    let Some(step) = step else { return false };
    let now = wall_now();
    let due = (now / step).floor() > (app.message_box.now / step).floor();
    if due {
        app.message_box.now = now;
    }
    tx.wake_after(Duration::from_secs_f64((step - now % step) / 1000.0 + 0.001));
    due
}
