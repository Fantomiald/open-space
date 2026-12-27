//! What waited, failed and finished while the user was away, answered from here (`RecapPage.tsx`).

use std::collections::{BTreeMap, HashMap};

use rune::time::LocalTime;
use rune::{Align, Cursor, Cx, El, Key, KeyEvent, ScrollSpec, Span, TextEdit, TextStyle, Tx, col, el, rich, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{Locale, capitalized, duration};
use snowkite_core::protocol::{Absence, ClientMessage, PermissionDecision, PermissionPrompt, Question, TimeFormat, Trigger, TriggerKind};
use snowkite_core::rules::js;
use snowkite_core::state::desk::View;
use snowkite_core::state::list::labels::{Words, locale, permission_title};
use snowkite_core::state::list::queue::AttentionKind;
use snowkite_core::state::list::recap::{self, AskKind, Failure, RecapAsk, RecapFailure, RecapFinished, RecapInput, RunVerdict, last_day, recap_empty, recap_of, worth_opening};
use snowkite_core::state::list::status::{RunReason, Status};
use snowkite_core::state::store::drafts::LAUNCHER_DRAFT;
use snowkite_core::state::teams::board::{RunTone, needs_check, tone_of};
use snowkite_core::state::teams::runs::{self, run_progress};
use snowkite_core::state::teams::triggers::{RunStatus, run_status};
use snowkite_core::words::t;

use super::dialog;
use crate::kit::{Button, Field, Tone, digits, frames, icon_button, ring};
use crate::screens::decoration::ground::empty_in_halo;
use crate::screens::shared::marks::{can, pull_request_mark, status_pin};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// The failed runs put away, under the page's key: the alerts of the automations are there too.
const DISMISSED: &str = "automata-dismissed";
/// In seconds: a request that just appeared answers nothing for this long, a double click must not answer what was not
/// read; an answer the server gave no news of may be given again after that long; the ages are written again this often.
const GUARD: f64 = 0.4;
const RETRY: f64 = 3.0;
const EVERY: f64 = 15.0;
/// The user is back when they did something this short a while ago (`src/lib/touch.ts`).
const JUST_NOW: f64 = 10.0;
/// Up to these widths the cards are under each other, and a request has no tile.
const NARROW: f32 = 960.0;
const PHONE: f32 = 640.0;
const LIVELY: TextStyle = TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD);
const MEDIUM: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM);

#[derive(Default)]
pub struct Recap {
    open: bool,
    /// the day before it was opened, for when the server knows no absence
    day: Option<Absence>,
    /// until when the buttons of a request answer nothing, by request; one not there was not drawn yet
    held: HashMap<String, Option<f64>>,
    /// what is typed, by request
    replies: HashMap<String, TextEdit>,
    /// when the user last did something in the main window
    touched: Option<f64>,
    again_at: f64,
}

/// The page opened or closed.
pub fn turned(app: &mut Snowkite) {
    let open = app.state.desk.ui().recap_open;
    if open != app.board.recap.open {
        let touched = app.board.recap.touched;
        app.board.recap = Recap { open, touched, ..Recap::default() };
    }
}

fn reason(run: runs::RunReason) -> RunReason {
    use runs::RunReason as R;
    match run {
        R::Permission => RunReason::Permission,
        R::Question => RunReason::Question,
        R::Go => RunReason::Go,
        R::Blocked => RunReason::Blocked,
        R::Interrupted => RunReason::Interrupted,
        R::Answer => RunReason::Answer,
        R::Ko => RunReason::Ko,
        R::Halted => RunReason::Halted,
        R::Working => RunReason::Working,
        R::Failed => RunReason::Failed,
        R::Waiting => RunReason::Waiting,
        R::Finished => RunReason::Finished,
        R::Resting => RunReason::Resting,
    }
}

fn dismissed(app: &Snowkite) -> Vec<String> {
    app.state.desk.kept(DISMISSED).and_then(|kept| serde_json::from_value(kept.clone()).ok()).unwrap_or_default()
}

fn found<'a>(app: &'a Snowkite, dismissed: &'a [String], absence: Absence) -> recap::Recap<'a> {
    let sessions = app.state.sessions();
    let seen = app.state.store.seen();
    let automations = app.state.teams.automations();
    recap_of(&RecapInput {
        sessions,
        team_runs: &app.state.teams.pipelines().runs,
        seen,
        triggers: &automations.triggers,
        runs: &automations.runs,
        dismissed,
        absence,
        reason: &|run| reason(run_progress(run, sessions, seen).reason),
        judge: &|run, session| match tone_of(run_status(run, session)) {
            tone if needs_check(Some(tone)) => RunVerdict::Failed,
            RunTone::Ok => RunVerdict::Ok,
            _ => RunVerdict::Other,
        },
    })
}

/// The server said how long the user was away: the recap opens by itself when they are back, something is worth it and
/// they do nothing else.
pub fn back(app: &mut Snowkite, tx: &mut Tx) {
    let Some(absence) = app.state.desk.ui().absence.clone() else { return };
    let here = app.board.recap.touched.is_none_or(|at| tx.clock() - at <= JUST_NOW);
    if !here || !tx.window_visible() {
        return;
    }
    let wanted = app.state.store.preferences().and_then(|preferences| preferences.absence_recap).unwrap_or(false);
    let opens = app.state.store.onboarded() && wanted && !dialog(app) && !writing(app, tx) && worth_opening(&found(app, &dismissed(app), absence));
    if opens {
        app.act(tx, |desk| desk.open_recap(true));
    } else if let Some(id) = app.state.desk.focused().map(str::to_owned) {
        seen(app, &id, tx);
    }
}

/// Whether the user is in the middle of typing something. An empty message box is not: it has the keyboard by itself.
fn writing(app: &Snowkite, tx: &Tx) -> bool {
    if !tx.text_focused() {
        return false;
    }
    let drafts = app.state.store.drafts();
    let empty = drafts.read(app.state.opened().unwrap_or(LAUNCHER_DRAFT)).trim().is_empty();
    !(tx.focused() == Some("message") && empty)
}

/// The user marks a session as read. One marked as unread is so for the server too, which says when it no longer is.
fn seen(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if let Some(session) = app.state.sessions().iter().find(|session| session.id == id && session.unread) {
        let seen = ClientMessage::Seen { session_id: id.to_owned(), seq: session.last_seq };
        app.act(tx, |desk| desk.send(&seen));
        return;
    }
    let effects = app.state.mark_seen(id, true);
    app.apply(effects, tx);
}

pub fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let clock = tx.clock();
    if tx.input_waiting() || app.board.recap.touched.is_none() {
        app.board.recap.touched = Some(clock);
    }
    if !app.board.recap.open {
        return false;
    }
    let mut changed = false;
    if clock >= app.board.recap.again_at {
        app.board.recap.again_at = clock + EVERY;
        changed = true;
    }
    tx.wake_at(app.board.recap.again_at);
    for held in app.board.recap.held.values_mut() {
        changed |= held.take_if(|until| *until <= clock).is_some();
        if let Some(until) = held {
            tx.wake_at(*until);
        }
    }
    changed
}

/// Escape leaves the page, but for what is open over it.
pub fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let closes = app.board.recap.open && event.key == Key::Escape && !dialog(app);
    if closes {
        close(app, tx);
    }
    closes
}

fn close(app: &mut Snowkite, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_recap(false));
}

fn open_session(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    app.act(tx, |desk| desk.set_view(View::Focus));
    app.show(id, tx);
    // shown beside others, one of them would take the keyboard
    tx.focus_in(format!("s-{id}"), "message", false);
}

/// Gives an answer, unless the request holds its buttons: they are held again until it goes, or the server had its time.
fn answer(app: &mut Snowkite, key: &str, tx: &mut Tx, send: impl FnOnce(&mut Snowkite, &mut Tx) -> bool) -> bool {
    let sent = !is_held(app, key) && send(app, tx);
    if sent {
        let until = tx.clock() + RETRY;
        app.board.recap.held.insert(key.to_owned(), Some(until));
        tx.wake_at(until);
    }
    sent
}

fn is_held(app: &Snowkite, key: &str) -> bool {
    app.board.recap.held.get(key).is_none_or(Option::is_some)
}

fn send_text(app: &mut Snowkite, session: &str, text: &str, tx: &mut Tx) -> bool {
    let message = ClientMessage::Send { session_id: session.to_owned(), text: text.to_owned(), images: None, files: None };
    app.act(tx, |desk| desk.send(&message))
}

/// "14:05" or "02:05 PM", with the day before it when it is not today.
fn clock_of(app: &Snowkite, at: f64, now: i64) -> String {
    let (date, today) = (LocalTime::at(at as i64), LocalTime::at(now));
    let day = |time: LocalTime, at: i64| (at + i64::from(time.offset) * 1000).div_euclid(86_400_000);
    let french = locale() == Locale::Fr;
    let halves = match app.state.store.preferences().and_then(|preferences| preferences.time_format.as_ref()) {
        Some(TimeFormat::H12) => true,
        Some(TimeFormat::H24) => false,
        _ => !french,
    };
    let time = if halves {
        format!("{:02}:{:02} {}", (date.hour + 11) % 12 + 1, date.minute, if date.hour < 12 { "AM" } else { "PM" })
    } else {
        format!("{:02}:{:02}", date.hour, date.minute)
    };
    match (day(today, now) - day(date, at as i64), french) {
        (0, _) => time,
        (1, true) => format!("hier {time}"),
        (1, false) => format!("yesterday {time}"),
        (2, true) => format!("avant-hier {time}"),
        (days, true) => format!("il y a {days} jours {time}"),
        (days, false) => format!("{days} days ago {time}"),
    }
}

/// Of a run to check: no other status is listed.
fn outcome(status: RunStatus) -> String {
    let words = &t().automata.triggers.outcome;
    capitalized(match status {
        RunStatus::Missed => words.missed,
        RunStatus::Errored => words.errored,
        RunStatus::Limited => words.limited,
        RunStatus::Capped => words.capped,
        RunStatus::Unfinished => words.unfinished,
        _ => words.failed,
    })
}

fn trigger_icon(app: &Snowkite, trigger: &Trigger) -> El {
    let own = |id: &Option<String>| id.as_ref() == Some(&trigger.id);
    if let Some(one) = app.state.mods().iter().find(|one| own(&one.trigger) || own(&one.refresh_trigger)) {
        icons::mod_icon(one.icon.as_str())
    } else if trigger.input.script.as_ref().is_some_and(|script| script.only) {
        icons::terminal()
    } else if !trigger.input.team.is_empty() {
        icons::pipeline()
    } else if trigger.input.kind == TriggerKind::Webhook {
        icons::webhook()
    } else {
        icons::clock()
    }
}

/// How tall a card is.
#[derive(Clone, Copy)]
enum Room {
    /// as what it says: the page scrolls
    Page,
    /// all that is left
    Rest,
    /// as what it says, up to a part of the page
    Fits,
}

struct Page<'a> {
    app: &'a Snowkite,
    theme: &'a Theme,
    now: i64,
    width: f32,
}

pub fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().recap;
    let page = Page { app, theme, now: cx.unix_ms(), width: cx.window_width() };
    let known = app.state.desk.ui().absence.clone();
    let span = known.as_ref().map_or_else(|| words.last_day.to_owned(), |known| (words.span)(&clock_of(app, known.from, page.now), &clock_of(app, known.to, page.now)));
    let day = known.or_else(|| app.board.recap.day.clone()).unwrap_or_else(|| last_day(page.now as f64));
    let dismissed = dismissed(app);
    let recap = found(app, &dismissed, day);

    let title = text(words.title).font(LIVELY).color(c.text).nowrap().role("heading");
    let span = digits(text(span).font(sizes::SMALL).color(c.text_muted)).truncate().shrink().min_w(0.0);
    let leave = icon_button("recap-close", words.close, icons::close()).on_press(close).build(theme);
    let head = row().w_full().h(48.0).pl(16.0).pr(10.0).gap(10.0).items_center().radius(sizes::RADIUS_LG).fill(c.head).border(1.0, c.border);
    let head = head.child(title).child(span).child(el().grow(1.0)).child(leave);
    let narrow = page.width <= NARROW;
    let body = if recap_empty(&recap) { page.nothing(recap.quiet_triggers, cx) } else { page.cards(&recap, narrow) };
    let whole = col().key("recap").role("region").label(words.title).w_full().gap(sizes::GAP).child(head).child(body);
    let whole = if narrow {
        col().key("recap-scroll").w_full().h_full().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).scroll(ScrollSpec::default()).child(whole.min_h_frac(1.0))
    } else {
        whole.h_full().min_h(0.0)
    };
    whole.on_mount(|app: &mut Snowkite, tx: &mut Tx| app.board.recap.day = Some(last_day(tx.unix_ms() as f64)))
}

impl Page<'_> {
    fn surface(&self) -> El {
        let c = &self.theme.colors;
        col().w_full().min_w(0.0).min_h(0.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.work).border(1.0, c.border)
    }

    fn nothing(&self, quiet: usize, cx: &mut Cx<Snowkite>) -> El {
        let words = &t().recap;
        let said = if quiet > 0 { format!("{} {}.", words.empty_text, (words.quiet)(quiet as f64)) } else { words.empty_text.to_owned() };
        self.surface().grow(1.0).center().padding(24.0).child(empty_in_halo(self.app, "recap-none", icons::check(), words.empty, Some(&said), false, cx))
    }

    fn cards(&self, recap: &recap::Recap, narrow: bool) -> El {
        let words = &t().recap;
        let quiet = (recap.quiet_triggers > 0).then(|| (words.quiet)(recap.quiet_triggers as f64));
        let asks = (!recap.asks.is_empty()).then(|| {
            let rows = recap.asks.iter().map(|ask| self.ask(ask)).collect();
            self.card("asks", &(words.waiting)(recap.asks.len() as f64), None, rows, None, if narrow { Room::Page } else { Room::Rest })
        });
        let failures = (!recap.failures.is_empty()).then(|| {
            let rows = recap.failures.iter().map(|failure| self.failure(failure)).collect();
            // beside another card it is as tall as what it says
            let fits = !recap.asks.is_empty() || !recap.finished.is_empty();
            self.card(
                "failed",
                &(words.failed)(recap.failures.len() as f64),
                None,
                rows,
                None,
                if narrow {
                    Room::Page
                } else if fits {
                    Room::Fits
                } else {
                    Room::Rest
                },
            )
        });
        let finished = (!recap.finished.is_empty()).then(|| {
            let rows = recap.finished.iter().map(|each| self.finished(each)).collect();
            let ids: Vec<String> = recap.finished.iter().map(|each| each.session.id.clone()).collect();
            let read = Button::new("recap-read", words.mark_all_read).tone(Tone::Quiet).icon(icons::check());
            let read = read.on_press(move |app: &mut Snowkite, tx: &mut Tx| ids.iter().for_each(|id| seen(app, id, tx)));
            self.card("finished", &(words.finished)(recap.finished.len() as f64), Some(read.build(self.theme)), rows, quiet, if narrow { Room::Page } else { Room::Rest })
        });
        let column = |key: &str| col().key(key.to_owned()).min_w(0.0).min_h(0.0).gap(sizes::GAP);
        if narrow {
            return column("recap-cards").w_full().children(asks).children(failures).children(finished);
        }
        let (waits, ends) = (asks.is_some(), finished.is_some());
        let first = (waits || failures.is_some()).then(|| {
            let failures = failures.map(|card| if waits { card.shrink().max_h_frac(0.4) } else { card.grow(1.0) });
            column("recap-first").children(asks.map(|card| card.grow(1.0))).children(failures)
        });
        let second = finished.map(|card| column("recap-second").child(card.grow(1.0)));
        if waits && ends {
            let side = |column: El, part: f32| column.h_full().flex_basis(0.0).grow(part);
            let columns = row().key("recap-cards").w_full().grow(1.0).min_h(0.0).gap(sizes::GAP);
            return columns.children(first.map(|column| side(column, 1.4))).children(second.map(|column| side(column, 1.0)));
        }
        let stacked = column("recap-cards").w_full().grow(1.0);
        let first = first.map(|column| if ends { column.w_full().shrink().max_h_frac(0.5) } else { column.w_full().grow(1.0) });
        stacked.children(first).children(second.map(|column| column.w_full().grow(1.0)))
    }

    fn card(&self, kind: &str, title: &str, action: Option<El>, rows: Vec<El>, foot: Option<String>, room: Room) -> El {
        let c = &self.theme.colors;
        let said = text(title.to_owned()).font(sizes::HEADING).color(c.text).truncate().grow(1.0).min_w(0.0).role("heading");
        let head = row().w_full().h(48.0).pl(16.0).pr(10.0).gap(8.0).items_center().fill(c.head).border_sides([0.0, 0.0, 1.0, 0.0], c.tint_2);
        let mut list = vec![];
        for (at, line) in rows.into_iter().enumerate() {
            list.extend((at > 0).then(|| frames::line(self.theme).key(format!("line-{at}"))));
            list.push(line);
        }
        let list = col().w_full().role("list").label(title.to_owned()).children(list);
        let scroll = || col().key(format!("recap-{kind}-list")).w_full().min_h(0.0).scroll(ScrollSpec::default());
        let list = match room {
            Room::Page => list,
            Room::Rest => scroll().grow(1.0).child(list),
            Room::Fits => scroll().shrink().child(list),
        };
        let foot = foot.map(|foot| {
            let line = row().w_full().min_h(44.0).px(16.0).py(8.0).gap(10.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2);
            line.child(icons::sized(icons::automaton(), sizes::ICON_SM).color(c.text_muted)).child(text(foot).font(sizes::SMALL).color(c.text_muted).wrap().shrink())
        });
        self.surface().key(format!("recap-{kind}")).child(head.child(said).children(action)).child(list).children(foot)
    }

    fn time(&self, words: String) -> El {
        digits(text(words).font(sizes::SMALL).color(self.theme.colors.text_muted).nowrap())
    }

    /// The name of a session, that opens it.
    fn link(&self, key: &str, name: &str, font: TextStyle, color: rune::Color, open: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
        let name_shown = text(name.to_owned()).key("words").font(font).color(color).group_color(self.theme.colors.text).truncate().min_w(0.0).a11y_hidden();
        let body = row().key(key.to_owned()).min_w(0.0).shrink().radius(sizes::RADIUS_XS).hover_group().cursor(Cursor::Pointer);
        let body = body.help_when_descendant_truncated("words", name.to_owned(), None).child(name_shown);
        headless::Button::new(ring(body, self.theme)).label(name.to_owned()).on_press(open).build()
    }

    fn opener(id: &str) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
        let id = id.to_owned();
        move |app: &mut Snowkite, tx: &mut Tx| open_session(app, &id, tx)
    }

    /// Its buttons answer once it was in sight for a moment.
    fn guarded(&self, key: &str, line: El) -> El {
        let appeared = key.to_owned();
        line.key(format!("recap-row-{key}")).role("listitem").on_mount(move |app: &mut Snowkite, tx: &mut Tx| {
            let until = tx.clock() + GUARD;
            app.board.recap.held.insert(appeared.clone(), Some(until));
            tx.wake_at(until);
        })
    }

    fn said(&self, words: &str, font: TextStyle, color: rune::Color) -> El {
        text(words.to_owned()).font(font).color(color).wrap_anywhere().w_full()
    }

    fn question(&self, words: &str) -> El {
        self.said(words, LIVELY.lh(sizes::TEXT_MD * 1.4), self.theme.colors.text).pt(4.0)
    }

    fn hint(&self, words: &str) -> El {
        self.said(words, sizes::SMALL, self.theme.colors.text_muted).pt(4.0)
    }

    fn ask(&self, ask: &RecapAsk) -> El {
        let words = &t().recap;
        let id = &ask.session.id;
        let (icon, status) = match &ask.kind {
            AskKind::Pending { .. } => (Some(icons::hand()), Status::Question),
            AskKind::Permission { .. } | AskKind::Elsewhere { reason: AttentionKind::Permission, .. } => (None, Status::Permission),
            _ => (None, Status::Question),
        };
        let pending = matches!(ask.kind, AskKind::Pending { .. });
        let since = if pending { clock_of(self.app, ask.at, self.now) } else { (words.blocked)(&duration(&Words, self.now - ask.at as i64)) };
        let c = &self.theme.colors;
        let from = row().w_full().gap(12.0).items_center();
        let from = from.child(self.link(&format!("recap-open-{id}"), ask.name, sizes::SMALL, c.text_secondary, Self::opener(id))).child(el().grow(1.0)).child(self.time(since));
        let request = match &ask.kind {
            AskKind::Permission { prompt } | AskKind::Question { prompt, .. } => prompt.request_id.as_str(),
            AskKind::Elsewhere { .. } => "elsewhere",
            AskKind::Pending { .. } => "pending",
        };
        let key = format!("{id}:{request}");
        let body = col().grow(1.0).min_w(0.0).child(from);
        let body = match &ask.kind {
            AskKind::Question { prompt, question } => body.children(self.choice(id, &key, prompt, question)),
            AskKind::Permission { prompt } => body.children(self.permission(id, &key, prompt)),
            AskKind::Pending { items } => {
                let (done, session) = (key.clone(), id.clone());
                let done = Button::new(format!("recap-done-{id}"), words.done).disabled(is_held(self.app, &key)).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                    answer(app, &done, tx, |app, tx| send_text(app, &session, t().recap.done_message, tx));
                });
                let session = id.clone();
                let reply = self.reply(id, &key, words.reply, &(words.reply_to)(ask.name), Some(done), move |app, text, tx| send_text(app, &session, text, tx));
                body.children(items.iter().map(|item| self.question(item))).child(reply)
            }
            AskKind::Elsewhere { reason, text } => {
                let waits = if *reason == AttentionKind::Permission { words.waits_permission } else { words.waits_answer };
                let open = Button::new(format!("recap-show-{id}"), words.open).on_press(Self::opener(id)).build(self.theme);
                body.child(self.question(if text.is_empty() { waits } else { text })).child(row().w_full().pt(12.0).child(open))
            }
        };
        let tile = (self.width > PHONE).then(|| self.tile(icon, status));
        self.guarded(&key, row().w_full().padding(16.0).gap(14.0).items_start().children(tile).child(body))
    }

    /// The state of a session, or `icon` in its colour.
    fn tile(&self, icon: Option<El>, status: Status) -> El {
        let c = &self.theme.colors;
        let ink = if matches!(status, Status::Error) { c.error } else { c.permission };
        match icon {
            None => status_pin("tile", Some(status), false, None, true, self.theme),
            Some(icon) => {
                let tile = el().size(36.0, 36.0).center().radius(sizes::RADIUS_MD).fill(ink.alpha(0.13)).border(1.0, ink.alpha(0.16));
                tile.child(icons::sized(icon, sizes::ICON_MD).color(ink))
            }
        }
        .a11y_hidden()
    }

    fn choice(&self, id: &str, key: &str, prompt: &PermissionPrompt, question: &Question) -> Vec<El> {
        let words = &t().recap;
        let held = is_held(self.app, key);
        let (session, request, asked) = (id.to_owned(), prompt.request_id.clone(), question.question.clone());
        let give = move |app: &mut Snowkite, said: &str, tx: &mut Tx| {
            let answers = BTreeMap::from([(asked.clone(), said.to_owned())]);
            let now = tx.unix_ms() as f64;
            app.act(tx, |desk| desk.answer_questions(&session, &request, answers, now))
        };
        let count = question.options.len();
        let across = if self.width <= PHONE {
            1
        } else if count == 3 {
            3
        } else {
            2
        };
        let options: Vec<El> = question
            .options
            .iter()
            .enumerate()
            .map(|(at, option)| {
                let (key, label, give) = (key.to_owned(), option.label.clone(), give.clone());
                self.option(&format!("recap-option-{id}-{at}"), &option.label, &option.description, held, move |app, tx| {
                    answer(app, &key, tx, |app, tx| give(app, &label, tx));
                })
            })
            .collect();
        let mut lines = col().w_full().pt(12.0).gap(8.0);
        let mut options = options.into_iter().peekable();
        while options.peek().is_some() {
            let line: Vec<El> = options.by_ref().take(across).collect();
            let missing = across - line.len();
            lines = lines.child(row().w_full().gap(8.0).children(line).children((0..missing).map(|_| el().flex_basis(0.0).grow(1.0))));
        }
        let hint = question.hint.as_ref().filter(|hint| !hint.is_empty()).map(|hint| self.hint(hint));
        let other = self.reply(id, key, words.other_answer, words.other_answer, None, give);
        [Some(self.question(&question.question)), hint, Some(lines), Some(other)].into_iter().flatten().collect()
    }

    fn option(&self, key: &str, label: &str, about: &str, held: bool, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
        let c = &self.theme.colors;
        let (name, recommended) = without_advice(label);
        let mut said = name.to_owned();
        let mut spans = vec![];
        if recommended {
            said.push_str("  ");
            let from = said.len();
            said.push_str(t().recap.recommended);
            spans.push(Span::new(from, said.len()).size(sizes::TEXT_2XS).weight(sizes::REGULAR).color(c.text_muted));
        }
        let name = rich(said, spans).font(MEDIUM).color(c.text).wrap_anywhere().w_full().a11y_hidden();
        let body = col().key(key.to_owned()).flex_basis(0.0).grow(1.0).min_w(0.0).px(12.0).py(10.0).gap(2.0).radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_3);
        let body = body.child(name).children((!about.is_empty()).then(|| self.said(about, sizes::SMALL.lh(sizes::TEXT_XS * 1.4), c.text_muted).a11y_hidden()));
        let body = if held { body } else { body.cursor(Cursor::Pointer).hover_fill(c.tint_2) };
        headless::Button::new(ring(body, self.theme)).label(label.to_owned()).description(about.to_owned()).disabled(held).on_press(press).build()
    }

    fn permission(&self, id: &str, key: &str, prompt: &PermissionPrompt) -> Vec<El> {
        let c = &self.theme.colors;
        let words = &t().composer.permission;
        let tool = permission_title(&prompt.tool);
        let why = prompt.reason.as_deref().filter(|why| !why.is_empty());
        let held = is_held(self.app, key);
        let decide = |name: &str, words: &str, decision: PermissionDecision| {
            let (key, session, request) = (key.to_owned(), id.to_owned(), prompt.request_id.clone());
            Button::new(format!("recap-{name}-{id}"), words).disabled(held).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                let decision = decision.clone();
                let now = tx.unix_ms() as f64;
                answer(app, &key, tx, |app, tx| app.act(tx, |desk| desk.answer_permission(&session, &request, decision, now)));
            })
        };
        // the tool is said here when the title says why
        let named = why.map(|_| text(tool.to_owned()).font(sizes::LABEL).color(c.text_muted).nowrap());
        let command = text(prompt.detail.clone()).font(sizes::SMALL.mono()).color(c.text_secondary).wrap_anywhere().grow(1.0).min_w(0.0);
        let command = row().min_w(0.0).px(10.0).py(5.0).gap(10.0).items_start().radius(sizes::RADIUS_MD).fill(c.canvas).border(1.0, c.tint_2).children(named).child(command);
        let allow = decide("allow", words.yes, PermissionDecision::Allow).tone(Tone::Primary).build(self.theme);
        let deny = decide("deny", words.no, PermissionDecision::Deny).build(self.theme);
        let line = row().w_full().pt(12.0).gap(8.0).items_center();
        let line = if self.width <= PHONE { line.flex_wrap().child(command.w_full()) } else { line.child(command.grow(1.0)) };
        let cause = prompt.cause.as_ref().filter(|cause| !cause.is_empty()).map(|cause| self.hint(cause));
        [Some(self.question(why.unwrap_or(tool))), cause, Some(line.child(allow).child(deny))].into_iter().flatten().collect()
    }

    /// A line to answer in one's own words. `instead`: the button there is while nothing is typed.
    fn reply(&self, id: &str, key: &str, label: &str, name: &str, instead: Option<Button>, send: impl Fn(&mut Snowkite, &str, &mut Tx) -> bool + 'static) -> El {
        let nothing = TextEdit::default();
        let edit = self.app.board.recap.replies.get(key).unwrap_or(&nothing);
        let typed = !js::trim(&edit.text).is_empty();
        let [edited, sent] = [(); 2].map(|()| key.to_owned());
        let submit = std::rc::Rc::new(move |app: &mut Snowkite, tx: &mut Tx| {
            let text = app.board.recap.replies.get(&sent).map(|edit| js::trim(&edit.text).to_owned()).unwrap_or_default();
            // what cannot leave stays in its field
            if !text.is_empty() && answer(app, &sent, tx, |app, tx| send(app, &text, tx)) {
                app.board.recap.replies.remove(&sent);
            }
        });
        let (enter, press) = (submit.clone(), submit);
        let field =
            Field::new(format!("recap-reply-{id}"), name, edit).placeholder(label).on_edit(move |app: &mut Snowkite| app.board.recap.replies.entry(edited.clone()).or_default());
        let field = field.on_submit(move |app: &mut Snowkite, tx: &mut Tx| enter(app, tx)).on_key(|app: &mut Snowkite, event, tx| {
            // during a composition, Escape is its own
            let leaves = event.key == Key::Escape && app.board.recap.replies.values().all(|edit| edit.preedit().is_none());
            if leaves {
                tx.blur();
            }
            leaves
        });
        // under the choices
        let under = instead.is_none();
        let button = if typed {
            let send = Button::new(format!("recap-send-{id}"), t().recap.send).tone(Tone::Primary).icon(icons::send_up()).disabled(is_held(self.app, key));
            Some(send.on_press(move |app: &mut Snowkite, tx: &mut Tx| press(app, tx)))
        } else {
            instead
        };
        let field = col().grow(1.0).min_w(0.0).child(field.build(self.theme));
        row().w_full().pt(if under { 8.0 } else { 12.0 }).gap(8.0).items_center().child(field).children(button.map(|button| button.build(self.theme)))
    }

    fn failure(&self, failure: &RecapFailure) -> El {
        let c = &self.theme.colors;
        let words = &t().recap;
        let filled = |said: &Option<String>| said.clone().filter(|said| !said.is_empty());
        let (id, reason, icon, session) = match &failure.what {
            Failure::Session(session) => {
                let why = filled(&session.error).or_else(|| filled(&Some(session.last_message.clone()))).unwrap_or_else(|| words.stopped.to_owned());
                (&session.id, why, None, Some(session.id.clone()))
            }
            Failure::Run { trigger, run, session_id } => {
                let session = session_id.and_then(|id| self.app.state.sessions().iter().find(|session| session.id == id));
                (&trigger.id, outcome(run_status(run, session)), Some(trigger_icon(self.app, trigger)), session_id.map(str::to_owned))
            }
        };
        let key = format!("failure:{id}");
        let held = is_held(self.app, &key);
        let name = self.link(&format!("recap-open-{id}"), failure.name, MEDIUM.lh(sizes::TEXT_SM * 1.4), c.text, move |app, tx| match &session {
            Some(id) => open_session(app, id, tx),
            None => app.act(tx, |desk| desk.open_automata(true, None, None, false)),
        });
        let why = text(reason.clone()).font(sizes::SMALL).color(c.text_muted).truncate().shrink().min_w(0.0).help(reason);
        let why = row().w_full().gap(12.0).child(why).child(self.time(clock_of(self.app, failure.at, self.now)));
        let body = col().grow(1.0).min_w(0.0).items_start().child(name).child(why);
        let again = format!("recap-again-{id}");
        let (own, held_key) = (id.clone(), key.clone());
        let again = match &failure.what {
            Failure::Run { .. } => can(&self.app.state.store, "runTrigger", None).then(|| {
                Button::new(again, words.retry).icon(icons::refresh()).disabled(held).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                    let run = ClientMessage::RunTrigger { id: own.clone(), test: None, body: None };
                    answer(app, &held_key, tx, |app, tx| app.act(tx, |desk| desk.send(&run)));
                })
            }),
            Failure::Session(session) if session.team.is_some() => Some(Button::new(again, words.open).on_press(Self::opener(id))),
            Failure::Session(_) => Some(Button::new(again, words.resume).icon(icons::refresh()).disabled(held).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                answer(app, &held_key, tx, |app, tx| send_text(app, &own, t().recap.resume_message, tx));
            })),
        };
        let put_away = (words.dismiss)(failure.name);
        let (own, run) = match &failure.what {
            Failure::Session(session) => (session.id.clone(), None),
            Failure::Run { run, .. } => (String::new(), Some(recap::run_key(run))),
        };
        let dismiss = icon_button(format!("recap-dismiss-{id}"), put_away, icons::close()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| match &run {
            Some(run) => {
                let mut all = dismissed(app);
                all.push(run.clone());
                app.act(tx, |desk| desk.keep(DISMISSED, all.into()));
            }
            None => seen(app, &own, tx),
        });
        let line = row().w_full().pl(16.0).pr(10.0).py(12.0).gap(14.0).items_center().child(self.tile(icon, Status::Error)).child(body);
        let ends = row().gap(6.0).items_center().children(again.map(|again| again.build(self.theme))).child(dismiss.build(self.theme));
        self.guarded(&key, line.child(ends))
    }

    fn finished(&self, each: &RecapFinished) -> El {
        let c = &self.theme.colors;
        let id = &each.session.id;
        let name = self.link(&format!("recap-open-{id}"), each.name, MEDIUM.lh(sizes::TEXT_SM * 1.4), c.text, Self::opener(id));
        let pull_requests = pull_request_mark(&format!("recap-pr-{id}"), each.session.pull_requests.as_deref().unwrap_or_default(), true, self.theme);
        let line = row().w_full().gap(10.0).items_center().child(name).children(pull_requests).child(el().grow(1.0)).child(self.time(clock_of(self.app, each.at, self.now)));
        let result = each.result.filter(|result| !result.is_empty()).map(|result| self.said(result, sizes::BODY, c.text_secondary).align(Align::Start));
        let body = col().key(format!("recap-row-{id}")).role("listitem").w_full().px(16.0).py(12.0).gap(2.0).cursor(Cursor::Pointer).hover_fill(c.tint_1);
        body.on_press(Self::opener(id)).focusable(false).child(line).children(result)
    }
}

/// An option without its "(recommended)", and whether it had one.
fn without_advice(label: &str) -> (&str, bool) {
    let trimmed = label.trim_end();
    let lower = trimmed.to_lowercase();
    let advice = ["(recommended)", "(recommandé)", "(conseillé)"].into_iter().find(|advice| lower.ends_with(advice));
    match advice.and_then(|advice| trimmed.char_indices().rev().nth(advice.chars().count() - 1)) {
        Some((at, _)) => (trimmed[..at].trim_end(), true),
        None => (label, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_option_is_told_apart_from_its_advice() {
        assert_eq!(without_advice("Red (Recommended)"), ("Red", true));
        assert_eq!(without_advice("Bleu (conseillé) "), ("Bleu", true));
        assert_eq!(without_advice("Red"), ("Red", false));
    }
}
