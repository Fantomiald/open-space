//! The box around the field: what waits and what the session has to say above it, its tools and its button under it.

use std::time::Duration;

use atrium_core::help::format::TimeWords;
use atrium_core::protocol::{ClientMessage, Preferences, Quota, Session, SessionState, TimeFormat};
use atrium_core::rules::js;
use atrium_core::rules::providers::{Capability, LimitedSession, agents_at_limit, provider_can};
use atrium_core::state::list::labels::{ContextLevel, Words, context_level, is_running};
use atrium_core::state::list::machines::on_computer;
use atrium_core::state::list::queue::{Relays, claude_can_resume, is_paused, relays_at_limit};
use atrium_core::state::teams::agents::agent_name;
use atrium_core::state::thread::hints;
use atrium_core::words::{locale, t};
use rune::time::LocalTime;
use rune::{Color, Cursor, Cx, El, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;

use super::files::{self, Over};
use super::send::{self, Ask, tell};
use super::{field, offers, session, wall_now};
use crate::icons::marks::agent_logo;
use crate::kit::{Button, Tone, icon_button, ring};
use crate::screens::claude_views;
use crate::screens::composer::dictation::{self, Dictation};
use crate::screens::conversation::{blocks, message};
use crate::screens::menus::{Item, MenuItems, menu_under, session_tune_menu};
use crate::screens::shared::marks::{cache_band, can};
use crate::screens::window::{out, stack};
use crate::theme::sizes;
use crate::{Atrium, Panel, icons};

/// The room around the box in its window.
const MARGIN: f32 = 16.0;

/// Whether the window of this session is a small one: the conversation keeps its height.
pub(super) fn compact(app: &Atrium, id: &str, cx: &Cx<Atrium>) -> bool {
    out::session_of(cx.window_key()).is_none() && stack::compact(app, id)
}

pub(super) fn composer(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
    let c = &app.look.theme.colors;
    let draft = app.message_box.drafts.get(id);
    let focused = draft.is_some_and(|draft| draft.edit.focused);
    // always there: what comes and goes in it does not move the field, which is known by its place
    let mut top = col().w_full();
    if let Some(note) = draft.and_then(|draft| draft.note) {
        let words = text(note).font(sizes::SMALL).color(c.text_secondary).wrap().a11y_hidden();
        top = top.child(el().key("box-note").w_full().px(14.0).pt(8.0).role("status").label(note).child(words));
    }
    let session = session(app, id);
    if let Some(session) = session {
        top = top.children(above(app, session, cx));
    }
    let mut inside = col().w_full().child(top).child(field(app, id, send::submit, cx));
    if let Some(session) = session {
        inside = inside.child(under(app, session, cx));
    }
    let ground = el().w_full().radius(sizes::RADIUS_LG).fill(c.field).border(sizes::BORDER, if focused { c.tint_4 } else { c.tint_3 });
    let ground = ground.child(inside.radius(sizes::RADIUS_LG - 1.0).clip_rounded(sizes::RADIUS_LG - 1.0));
    with_escape(id, col().key("composer").w_full().px(MARGIN).pb(MARGIN).child(files::taking(app, ground, id, Over::Box)))
}

fn with_escape(id: &str, composer: El) -> El {
    let of = id.to_owned();
    composer.on_key_preview(move |app: &mut Atrium, event: &KeyEvent, tx: &mut Tx| escape(app, &of, event, tx))
}

/// Escape is for the window, and the field keeps the keyboard: Rune would take it for itself, and leave the field. Not in
/// the middle of a composition, nor with a list open over the field, which it closes.
fn escape(app: &mut Atrium, id: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    let composing = app.message_box.drafts.get(id).is_some_and(|draft| draft.edit.is_composing());
    let own = event.key == Key::Escape && tx.text_focused() && !composing && offers::chosen(app, id).is_none() && session(app, id).is_some();
    if own {
        crate::key(app, event, tx);
    } else {
        message::typing(app);
    }
    own
}

fn above(app: &Atrium, session: &Session, cx: &mut Cx<Atrium>) -> Vec<El> {
    let id = &session.id;
    let provider = session.provider.as_deref();
    let paused = is_paused(session);
    let mut lines = vec![];
    lines.extend(queue(app, session));
    lines.push(col().key("box-pending").w_full().child(blocks::pending(app, id, cx)));
    if paused {
        lines.extend(session.paused_until.map(|until| pause(app, session, until)));
    }
    lines.extend(origin(app, session).filter(|_| !paused && session.pending_switch.is_none()));
    lines.extend(switching(app, session));
    lines.extend(compact_hint(app, session).filter(|_| provider_can(provider, Capability::Compact)));
    if provider_can(provider, Capability::CacheTimer) {
        let (open, toggled) = (app.message_box.drafts.get(id).is_some_and(|draft| draft.cache_open), id.clone());
        let toggle = move |app: &mut Atrium, open, _: &mut Tx| app.message_box.draft(&toggled).cache_open = open;
        let band = cache_band(&format!("cache-{id}"), session, app.message_box.now, app.state.store.preferences(), open, &app.look.theme, clock(app), toggle);
        lines.extend(band);
    }
    lines.push(col().key("box-dictation").w_full().child(dictation::note(app, id, cx)));
    lines.extend(goes_with(app, id, cx));
    lines
}

/// What leaves with the message: what it quotes, then its files.
fn goes_with(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> Vec<El> {
    message::quotes(app, id, cx).into_iter().chain(files::strip(app, id)).collect()
}

/// What was sent during a turn and waits for its end.
fn queue(app: &Atrium, session: &Session) -> Option<El> {
    let queued: Vec<_> = session.queued.iter().flatten().filter(|message| !message.quiet).collect();
    if queued.is_empty() {
        return None;
    }
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.composer;
    let (id, count) = (&session.id, queued.len() as f64);
    let (paused, busy) = (is_paused(session), send::busy(session));
    let when = match (paused, busy) {
        (true, _) => (words.leave_at_resume)(count),
        (_, true) => (words.leave_at_turn_end)(count),
        _ => String::new(),
    };
    let title = text(format!("{}{when}", (words.queued)(count))).font(sizes::SMALL).color(c.text_muted).wrap().shrink().min_w(0.0);
    let mut head = row().w_full().min_h(sizes::HEIGHT_SMALL).items_center().gap(8.0).child(title).child(el().grow(1.0));
    if !paused {
        let message = ClientMessage::SendNow { session_id: id.clone() };
        let now = Button::new(format!("queue-now-{id}"), if busy { words.send_now } else { words.send }).tone(Tone::Primary).small();
        let now = if busy { now.help(words.send_now_title) } else { now };
        head = head.child(
            now.on_press(move |app: &mut Atrium, tx: &mut Tx| {
                tell(app, &message, tx);
            })
            .build(theme),
        );
    }
    let items = queued.into_iter().map(|message| {
        let count = |icon: El, count: Option<u64>, said: fn(f64) -> String| {
            let count = count.filter(|count| *count > 0)?;
            let words = said(count as f64);
            let number = text(count.to_string()).font(sizes::SMALL).color(c.text_muted).a11y_hidden();
            Some(row().items_center().gap(2.0).role("note").label(words.clone()).help(words).child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted)).child(number))
        };
        let (session, queue, said) = (id.clone(), message.id.clone(), message.text.clone());
        let unqueue = move |app: &mut Atrium, tx: &mut Tx| tell(app, &ClientMessage::Unqueue { session_id: session.clone(), queue_id: queue.clone() }, tx);
        let (remove, session) = (unqueue.clone(), id.clone());
        let edit = icon_button(format!("queue-edit-{}", message.id), words.edit_label, icons::pencil()).help(words.edit).small();
        let edit = edit.on_press(move |app: &mut Atrium, tx: &mut Tx| {
            if !unqueue(app, tx) {
                return;
            }
            // back in the field, before what is being typed there
            send::put_before(app, &session, &said, tx);
            super::focus(app, &session, tx);
        });
        let off = icon_button(format!("queue-remove-{}", message.id), words.remove_label, icons::close()).help(words.remove).small();
        let off = off.on_press(move |app: &mut Atrium, tx: &mut Tx| {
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
            .child(text(message.text.replace('\n', " ")).font(sizes::BODY).color(c.text_secondary).truncate().shrink().min_w(0.0))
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
    fn build(self, app: &Atrium, actions: impl IntoIterator<Item = El>) -> El {
        let c = &app.look.theme.colors;
        let words = text(self.words.clone()).font(sizes::SMALL).color(c.text_secondary).a11y_hidden();
        let words = if self.long { words.wrap() } else { words.truncate() };
        let (ground, edge) = self.tone.map_or((c.tint_1, c.tint_2), |tone| (tone.alpha(0.07), tone.alpha(0.18)));
        let says = row().grow(1.0).flex_basis(if self.long { 192.0 } else { 0.0 }).min_w(0.0).items_center().gap(8.0).role(self.role).label(self.words);
        let says = says.child(icons::sized(self.icon, sizes::ICON_SM)).child(words.shrink().min_w(0.0));
        let line = row().w_full().min_h(34.0).pl(12.0).pr(4.0).items_center().gap(8.0).fill(ground);
        let line = if self.long { line.flex_wrap().py(6.0) } else { line };
        col().key(self.key).w_full().child(line.child(says).children(actions)).child(el().w_full().h(sizes::BORDER).fill(edge))
    }
}

/// A small button in the colour of its banner.
fn action(app: &Atrium, key: String, words: &str, help: Option<&str>, tone: Color, message: ClientMessage) -> El {
    let label = TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD);
    let body = row().h(sizes::HEIGHT_SMALL).px(8.0).items_center().radius(sizes::RADIUS_SM).fill(tone.alpha(0.12)).hover_fill(tone.alpha(0.2)).cursor(Cursor::Pointer);
    let mut body = ring(body.child(text(words.to_owned()).font(label).color(tone).nowrap().a11y_hidden()), &app.look.theme).key(key);
    if let Some(help) = help {
        body = body.help(help.to_owned());
    }
    headless::Button::new(body)
        .label(words.to_owned())
        .on_press(move |app: &mut Atrium, tx: &mut Tx| {
            tell(app, &message, tx);
        })
        .build()
}

fn home_preferences<'a>(app: &'a Atrium, session: &Session) -> Option<&'a Preferences> {
    app.state.store.home(session.machine.as_deref()).preferences.as_deref().or(app.state.store.preferences())
}

fn switch(session: &Session, to: &str) -> ClientMessage {
    ClientMessage::SwitchProvider { session_id: session.id.clone(), to: to.to_owned() }
}

fn here(session: &Session) -> &str {
    session.provider.as_deref().filter(|provider| !provider.is_empty()).unwrap_or("claude")
}

/// A usage limit paused the session: whose, until when, and the ways not to wait.
fn pause(app: &Atrium, session: &Session, until: f64) -> El {
    let c = &app.look.theme.colors;
    let words = &t().composer.composer;
    let preferences = home_preferences(app, session);
    let said = (words.at_limit)(&agent_name(here(session), preferences), &pause_time(until, app.message_box.now));
    let banner = Banner { key: "box-pause", icon: icons::pause().color(c.permission), words: said, tone: Some(c.permission), long: true, role: "status" };
    let relay = relay(app, session).map(|relay| {
        let name = agent_name(&relay, preferences);
        action(app, format!("limit-relay-{}", session.id), &(words.go_on_with)(&name), Some(&(words.go_on_with_title)(&name)), c.permission, switch(session, &relay))
    });
    let again = ClientMessage::ResumeNow { session_id: session.id.clone() };
    let again = action(app, format!("limit-again-{}", session.id), words.try_again, Some(words.try_again_title), c.permission, again);
    banner.build(app, relay.into_iter().chain([again]))
}

/// The first agent that can take the session over (`src/command/useRelays.ts`).
fn relay(app: &Atrium, session: &Session) -> Option<String> {
    let machine = session.machine.as_deref();
    let home = app.state.store.home(machine);
    let now = app.message_box.now;
    let account = session.account.as_deref().unwrap_or_default();
    let own = app.state.accounts.accounts().iter().find(|one| machine.is_none() && one.id == account);
    let quota: Option<&Quota> = own.and_then(|account| account.quota.as_ref()).or(home.quota.as_ref());
    let back_at = session.limit_origin.as_ref().filter(|origin| origin.agent == "claude").and_then(|origin| origin.back_at);
    let claude = claude_can_resume(home.claude.as_ref().is_none_or(|claude| claude.found), quota, back_at, now as i64);
    let near = on_computer(app.state.sessions(), machine);
    let held: Vec<LimitedSession> = near
        .iter()
        .map(|one| LimitedSession {
            provider: one.provider.as_deref(),
            paused_until: one.paused_until,
            limit_origin: one.limit_origin.as_ref(),
            agent_limits: one.agent_limits.as_ref(),
        })
        .collect();
    let limited = agents_at_limit(&held, now);
    let preferences = home_preferences(app, session)?;
    let relays = relays_at_limit(&Relays { preferences, status: &home.worker_status, limited: &limited, claude, from: here(session) });
    // another agent does not run in a folder that is not trusted
    relays.into_iter().find(|relay| !session.untrusted || relay == "claude")
}

fn logo(app: &Atrium, provider: &str) -> El {
    let c = &app.look.theme.colors;
    let color = match provider {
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
fn switching(app: &Atrium, session: &Session) -> Option<El> {
    let to = &session.pending_switch.as_ref()?.to;
    let words = &t().composer.composer;
    let name = agent_name(to, app.state.store.home(session.machine.as_deref()).preferences.as_deref());
    let banner = Banner { key: "box-switch", icon: logo(app, to), words: (words.pending_switch)(&name), tone: None, long: true, role: "status" };
    let stay = action(
        app,
        format!("switch-cancel-{}", session.id),
        words.cancel_switch,
        Some(words.cancel_switch_title),
        app.look.theme.colors.text_secondary,
        switch(session, here(session)),
    );
    Some(banner.build(app, [stay]))
}

/// A usage limit made the session leave its agent: until when, then the offer to go back or stay.
fn origin(app: &Atrium, session: &Session) -> Option<El> {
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
        let back = action(app, format!("origin-back-{id}"), &(words.back_to)(&home), Some(&(words.back_to_title)(&home)), ink, switch(session, &origin.agent));
        [back, action(app, format!("origin-stay-{id}"), &(words.stay_on)(&running), None, ink, switch(session, here(session)))]
    });
    Some(banner.build(app, actions.into_iter().flatten()))
}

/// Says when a long conversation is worth compacting, with the button that does it, told what to keep.
fn compact_hint(app: &Atrium, session: &Session) -> Option<El> {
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
    let asked = ClientMessage::Send { session_id: session.id.clone(), text: words.compact_command.to_owned(), images: None, files: None };
    let compact = action(app, format!("compact-{}", session.id), words.compact, None, tone, asked);
    let hide = icon_button(format!("compact-hide-{}", session.id), words.hide, icons::close()).small().on_press(move |app: &mut Atrium, tx: &mut Tx| {
        let mut closed = closed_hints(app);
        hints::close_compact(&mut closed, &hint);
        app.act(tx, |desk| desk.keep(hints::KEY, closed.into()));
    });
    Some(banner.build(app, [compact, hide.build(theme)]))
}

fn closed_hints(app: &Atrium) -> Vec<String> {
    app.state.desk.kept(hints::KEY).and_then(|kept| serde_json::from_value(kept.clone()).ok()).unwrap_or_default()
}

fn under(app: &Atrium, session: &Session, cx: &mut Cx<Atrium>) -> El {
    let id = &session.id;
    let line = row().w_full().items_center().gap(8.0).pt(10.0).px(8.0).pb(8.0);
    let mut tools = row().grow(1.0).min_w(0.0).items_center().gap(4.0).child(add_menu(app, id)).child(Dictation::of(app, id, cx));
    if dictation::busy(app, id) {
        // the wave takes the room of the others
        return line.child(tools);
    }
    let small = compact(app, id, cx);
    let tune = session_tune_menu(app, &format!("tune-{id}"), id, small, small.then(|| format!("s-{id}")).as_deref());
    tools = tools.child(el().grow(1.0)).children(tune);
    if can(&app.state.store, "inspect", session.machine.as_deref()) && session.context.as_ref().is_some_and(|context| context.max > 0) {
        tools = tools.child(claude_views::meter(app, id, cx));
    }
    line.child(tools).child(send_button(app, session))
}

/// "+": files, a command, someone.
/// "+" of a box: files, commands, a session to name.
pub fn add_menu(app: &Atrium, id: &str) -> El {
    let key = format!("add-{id}");
    let button = icon_button(format!("{key}-trigger"), t().composer.attachments.add, icons::plus()).build(&app.look.theme);
    let (id, grouped) = (id.to_owned(), session(app, id).is_none());
    menu_under(key.clone(), button, move |_| {
        let words = &t().composer.attachments;
        let (chosen, named, asked) = (id.clone(), id.clone(), id.clone());
        MenuItems::new(words.add)
            .item(Item::new(words.attach).key(format!("{key}-files")).icon(icons::paperclip()).on_select(move |_, tx| files::choose(&chosen, tx)))
            .item(Item::new(words.commands).key(format!("{key}-commands")).icon(icons::slash_command()).shortcut("/").on_select(move |app: &mut Atrium, tx| match grouped {
                // the palette's commands are those of a session: the group's box takes the "/" instead
                true => field::command(app, &asked, tx),
                false => app.act(tx, |desk| desk.open_palette(Some("/"))),
            }))
            .item(Item::new(words.mention).key(format!("{key}-mention")).icon(icons::at()).shortcut("@").on_select(move |app, tx| field::add(app, &named, "@", tx)))
    })
}

/// While it works and nothing is written, the button stops it (Escape too); a message written joins the turn.
fn send_button(app: &Atrium, session: &Session) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let key = format!("send-{}", session.id);
    let id = session.id.clone();
    let words = &t().composer.composer;
    let ready = send::ready(app, session);
    if is_running(session) && !ready {
        let words = &t().session.detail;
        let starting = session.state == SessionState::Starting;
        let body = el().size(sizes::HEIGHT, sizes::HEIGHT).center().radius(sizes::RADIUS_MD).fill(c.text).child(icons::sized(icons::square_stop(), sizes::ICON_XS).color(c.floor));
        let body = if starting { body.opacity(0.4) } else { body.cursor(Cursor::Pointer) };
        let stop = headless::Button::new(ring(body, theme).help(words.interrupt_title).key(key)).label(words.interrupt).disabled(starting);
        return stop
            .on_press(move |app: &mut Atrium, tx: &mut Tx| {
                tell(app, &ClientMessage::Interrupt { session_id: id.clone() }, tx);
            })
            .build();
    }
    let stopped = matches!(session.state, SessionState::Closed | SessionState::Done | SessionState::Error);
    let label = match send::ask(app, session, app.message_box.text(&session.id)) {
        Ask::Shell(_) => words.run,
        Ask::Aside(_) => words.ask_aside,
        Ask::Message if stopped => words.resume_and_send,
        // one of Atrium's own commands does not wait for the end of the turn
        Ask::Message if send::busy(session) && send::own(app, session).is_none() => words.queue,
        Ask::Message => words.send,
    };
    let send = icon_button(key, label, icons::sized(icons::send_up(), sizes::ICON_MD)).tone(Tone::Primary).disabled(!ready);
    send.on_press(move |app: &mut Atrium, tx: &mut Tx| {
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
pub(super) fn clock(app: &Atrium) -> impl Fn(f64) -> String + 'static {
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
pub(super) fn poll(app: &mut Atrium, tx: &mut Tx) -> bool {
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
