//! Toasts, the trust question and the other notices.

use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::time::LocalTime;
use rune::{Color, Cx, El, LiveRegion, Shadow, Span, Transition, Tx, TxHandler, col, el, rich, row, text};
use rune_kit::headless::{self, Toast};
use snowkite_core::help::format::{self, home_relative};
use snowkite_core::protocol::{AccountInfo, AppUpdate, CacheRebuild, ClientMessage, Mod, Preferences, Session, SessionState, SwitchOff, Trust, WorkerSignIn};
use snowkite_core::rules::providers::agent_clis;
use snowkite_core::state::Change;
use snowkite_core::state::accounts;
use snowkite_core::state::accounts::agents::{agent_default, agent_name};
use snowkite_core::state::accounts::notices::{Notice, NoticeFacts, notice_shown};
use snowkite_core::state::accounts::star::{DAYS_NEEDED, StarPrompt, ended, parse_prompt, postponed, star_due, with_finished};
use snowkite_core::state::desk::{self, SettingsSection, Toast as ToastState, ToastKind};
use snowkite_core::state::list::labels::{Words, background_work};
use snowkite_core::state::list::queue::{AttentionKind, agent_on, attention_kind, attention_queue, display_name, is_working};
use snowkite_core::state::list::status::not_hidden;
use snowkite_core::state::list::worktrees::{has_news, shown_files};
use snowkite_core::state::store::{self, Connection, scope};
use snowkite_core::state::thread::cache::{CacheAlert, CacheAlertKind, CachePrefs, due_cache_alerts};
use snowkite_core::words::t;

use crate::desktop::background::unsaved_words;
use crate::desktop::update as updater;
use crate::kit::shown::progress;
use crate::kit::{Button, Dialog, Tone, icon_button};
use crate::screens::accounts::claude::sign_in_button;
use crate::screens::files::unsaved_files;
use crate::screens::questions::{first_limit, limit_card};
use crate::screens::settings::main::open_studio;
use crate::theme::{Theme, sizes};
use crate::{MAIN, Place, Snowkite, icons};

#[cfg(test)]
mod card_tests;
#[cfg(test)]
mod page_tests;
#[cfg(test)]
mod test_help;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod update_tests;

#[derive(Clone, Debug, PartialEq)]
struct HeldToast {
    id: u64,
    kind: ToastKind,
    text: String,
    remaining: f64,
    until: Option<f64>,
}

#[derive(Default)]
pub struct Notices {
    /// The toast the pointer is on, and the time it had left when the pointer arrived.
    hovered: Option<u64>,
    held: Option<HeldToast>,
    restart_warning: bool,
    restarting: bool,
    cache_fired: HashSet<String>,
    cache_since: Option<f64>,
    cache_next: Option<f64>,
    cache_enabled: bool,
    switch_off: Option<String>,
    /// today is in the star's record: once for each start, as the page does when it opens
    day_counted: bool,
    working: HashSet<String>,
    /// the accounts signed out whose card was put off, until they are signed in again
    put_off: HashSet<String>,
    armed: Option<String>,
    attention_known: Option<HashSet<String>>,
    announcement: String,
}

impl Place for Notices {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let layers: Vec<El> = [attention_announcer(app), trust_dialog(app, cx), switch_off_dialog(app, cx), notice_cards(app, cx), restart_warning(app, cx), toasts(app, cx)]
            .into_iter()
            .flatten()
            .collect();
        (!layers.is_empty()).then(|| el().absolute(0.0, 0.0).w_full().h_full().children(layers))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        // `poll` gives a new toast its time, and starts or stops looking at the caches
        if matches!(change, Change::Desk(desk::Change::Toasts) | Change::Store(store::Change::Preferences)) {
            tx.wake_after(Duration::ZERO);
        }
        if *change == Change::Accounts(accounts::Change::Accounts) {
            let known = app.state.accounts.accounts();
            app.notices.put_off.retain(|id| known.iter().any(|account| account.expired && account.id == *id));
        }
        if app.notices.switch_off.is_some() && switch_off_session(app).is_none() {
            app.notices.switch_off = None;
        }
        let sessions = matches!(change, Change::Store(store::Change::Sessions | store::Change::Session(_)));
        if sessions {
            let mut working = std::mem::take(&mut app.notices.working);
            let mut finished = Vec::new();
            for session in app.state.sessions().iter().filter(|session| not_hidden(session)) {
                if is_working(session) {
                    working.insert(session.id.clone());
                } else if working.remove(&session.id) && session.state == SessionState::Wait && !session.turn_failed {
                    finished.push(session.id.clone());
                }
            }
            app.notices.working = working;
            if !finished.is_empty() || !app.notices.day_counted {
                app.notices.day_counted = true;
                let prompt = finished.iter().fold(star_prompt(app), |prompt, id| with_finished(prompt, id));
                keep_star(app, &with_today(prompt), tx);
            }
            if let Some(first) = finished.into_iter().next() {
                app.notices.armed = Some(first);
            }
        }
        if sessions || matches!(change, Change::Store(store::Change::Seen)) {
            announce_attention(app);
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let before = shown_toasts(app);
        if tx.window_key() == Some(MAIN) {
            tick_at(app, wall_now(), tx);
            cache_poll(app, tx);
            wake_for_next(app, tx);
        }
        before != shown_toasts(app)
    }
}

fn lifetime(kind: ToastKind) -> f64 {
    if kind == ToastKind::Error { 8000.0 } else { 4500.0 }
}

fn shown_toasts(app: &Snowkite) -> Vec<ToastState> {
    let mut shown = app.state.desk.ui().toasts.clone();
    if let Some(held) = &app.notices.held
        && !shown.iter().any(|toast| toast.id == held.id)
    {
        shown.push(ToastState { id: held.id, kind: held.kind, text: held.text.clone(), until: held.until });
    }
    shown.sort_by_key(|toast| toast.id);
    shown
}

/// A window nobody touches draws nothing and polls nothing: it is woken for the next toast to go or look at the caches.
fn wake_for_next(app: &Snowkite, tx: &mut Tx) {
    let toasts = app.state.desk.ui().toasts.iter().filter_map(|toast| toast.until);
    let held = app.notices.held.as_ref().and_then(|held| held.until);
    if let Some(due) = toasts.chain(held).chain(app.notices.cache_next).reduce(f64::min) {
        tx.wake_after(Duration::from_secs_f64((due - wall_now()).max(0.0) / 1000.0));
    }
}

fn hover(app: &mut Snowkite, id: u64, over: bool, tx: &mut Tx) {
    let now = wall_now();
    if over {
        let Some(toast) = shown_toasts(app).into_iter().find(|toast| toast.id == id) else { return };
        let remaining = app
            .notices
            .held
            .as_ref()
            .filter(|held| held.id == id)
            .map(|held| held.remaining)
            .unwrap_or_else(|| toast.until.map_or_else(|| lifetime(toast.kind), |until| (until - now).max(0.0)));
        app.notices.held = Some(HeldToast { id, kind: toast.kind, text: toast.text, remaining, until: None });
        app.notices.hovered = Some(id);
    } else if app.notices.hovered == Some(id) {
        app.notices.hovered = None;
        if let Some(held) = &mut app.notices.held {
            held.until = Some(now + held.remaining);
            tx.wake_after(Duration::ZERO);
        }
    }
}

fn tick_at(app: &mut Snowkite, now: f64, tx: &mut Tx) {
    let effects = app.state.tick(now);
    app.apply(effects, tx);
    let current = app.notices.held.as_ref().and_then(|held| app.state.desk.ui().toasts.iter().find(|toast| toast.kind == held.kind && toast.text == held.text).cloned());
    if let Some(current) = current
        && app.notices.held.as_ref().is_some_and(|held| held.id != current.id)
    {
        let remaining = lifetime(current.kind);
        app.notices.hovered = app.notices.hovered.map(|_| current.id);
        app.notices.held =
            Some(HeldToast { id: current.id, kind: current.kind, text: current.text, remaining, until: app.notices.hovered.map_or(Some(now + remaining), |_| None) });
    }
    if app.notices.held.as_ref().is_some_and(|held| held.until.is_some_and(|until| now >= until)) {
        app.notices.held = None;
    }
}

fn announce_attention(app: &mut Snowkite) {
    let queue = attention_queue(app.state.sessions().iter().filter(|session| not_hidden(session)), app.state.store.seen());
    let ids: HashSet<String> = queue.iter().map(|item| item.session.id.clone()).collect();
    if let Some(known) = &app.notices.attention_known {
        let added: Vec<String> = queue
            .iter()
            .filter(|item| !known.contains(&item.session.id))
            .map(|item| (t().common.notices.waiting_for_you)(display_name(&item.session.name, item.session.title.as_deref())))
            .collect();
        if !added.is_empty() {
            app.notices.announcement = added.join(". ");
        }
    }
    app.notices.attention_known = Some(ids);
}

/// Says which session came up by itself, once another was answered.
pub fn went_on(app: &mut Snowkite, session: &str) {
    let Some(session) = app.state.sessions().iter().find(|each| each.id == session) else { return };
    app.notices.announcement = (t().common.notices.went_on)(display_name(&session.name, session.title.as_deref()));
}

fn attention_announcer(app: &Snowkite) -> Option<El> {
    app.notices.attention_known.as_ref()?;
    Some(el().key("attention-announcer").size(1.0, 1.0).role("status").label(app.notices.announcement.clone()).live_region(LiveRegion::Polite))
}

pub fn wall_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0
}

fn cache_poll(app: &mut Snowkite, tx: &mut Tx) {
    cache_poll_at(app, wall_now(), tx);
}

fn cache_poll_at(app: &mut Snowkite, now: f64, tx: &mut Tx) {
    let enabled = app.state.store.preferences().is_some_and(|preferences| preferences.cache_timer == Some(true));
    if enabled != app.notices.cache_enabled {
        app.notices.cache_enabled = enabled;
        app.notices.cache_since = enabled.then_some(now);
        app.notices.cache_next = enabled.then_some(now);
    }
    if !enabled || app.notices.cache_next.is_none_or(|next| now < next) {
        return;
    }
    app.notices.cache_next = Some(now + 5000.0);
    let since = app.notices.cache_since.unwrap_or(now);
    let preferences = CachePrefs::of(app.state.store.preferences());
    let alerts: Vec<(String, String)> = due_cache_alerts(app.state.sessions(), now, &preferences, &app.notices.cache_fired, since)
        .into_iter()
        .map(|alert| {
            let said = cache_text(&alert);
            (alert.key, said)
        })
        .collect();
    for (key, said) in alerts {
        app.notices.cache_fired.insert(key);
        app.act(tx, |desk| desk.toast(ToastKind::Info, &said));
    }
}

fn duration(ms: f64) -> String {
    format::duration(&Words, ms as i64)
}

fn cache_text(alert: &CacheAlert) -> String {
    let words = &t().session.cache;
    let name = display_name(&alert.session.name, alert.session.title.as_deref());
    match &alert.kind {
        CacheAlertKind::Expiring { remaining_ms } if *remaining_ms > 0.0 => (words.expiring)(name, &duration(*remaining_ms), &alert.cost),
        CacheAlertKind::Expiring { .. } => (words.expired_alert)(name, &alert.cost),
        CacheAlertKind::Rebuilt { cause } => {
            let cause = match cause {
                CacheRebuild::Idle => words.causes.idle,
                CacheRebuild::Compact => words.causes.compact,
                CacheRebuild::Model => words.causes.model,
                CacheRebuild::Prefix => words.causes.prefix,
                CacheRebuild::Other(word) => word,
            };
            (words.rebuilt)(name, cause, &alert.cost)
        }
    }
}

fn answer(app: &mut Snowkite, choice: Option<Trust>, tx: &mut Tx) {
    let effects = app.state.answer_trust(choice);
    app.apply(effects, tx);
}

/// The folder's own code, shown before anything in it is allowed to run.
fn trust_dialog(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let request = app.state.desk.ui().trust.as_ref()?;
    let theme = &app.look.theme;
    let colors = &theme.colors;
    let words = &t().composer.trust;
    let home = app.state.store.home(request.machine.as_deref());
    let preferences = home.preferences.clone().unwrap_or_default();
    let provider = request.options.extras.provider.as_deref().filter(|provider| *provider != "claude");
    let agent = provider.map(|provider| agent_name(provider, &preferences));
    let trusts = app.state.store.device().is_none();
    let machine = request.machine.as_ref().and_then(|id| app.state.store.machine(id)).map(|machine| machine.listed.name.as_str());
    let folder = home_relative(&request.cwd);
    let folder_end = folder.len();
    let mut intro = format!("{folder} ");
    if let Some(machine) = machine {
        intro.push_str(&(words.on_machine)(machine));
        intro.push(' ');
    }
    intro.push_str(words.never_trusted);

    let section = |key: &str, title: &str, rows: &[String]| {
        let item = |(at, code): (usize, &String)| {
            row()
                .key(format!("trust-{key}-{at}"))
                .w_full()
                .gap(sizes::SPACE_2)
                .role("listitem")
                .label(code.clone())
                .child(text("•").font(sizes::SMALL).color(colors.text).w(sizes::SPACE_2).shrink_by(0.0).a11y_hidden())
                .child(text(code.clone()).font(sizes::SMALL.mono()).color(colors.text).wrap_anywhere().grow(1.0).min_w(0.0).a11y_hidden())
        };
        col()
            .w_full()
            .gap(sizes::SPACE_1)
            .child(text(title).font(sizes::STRONG).color(colors.text_muted).role("heading").label(title))
            .child(col().w_full().gap(sizes::SPACE_1).role("list").children(rows.iter().enumerate().map(item)))
    };
    let mut body =
        col().w_full().max_w(640.0).gap(sizes::SPACE_3).child(rich(intro, vec![Span::new(0, folder_end).bold()]).wrap_anywhere().font(sizes::READING).color(colors.text));
    if !request.code.hooks.is_empty() {
        body = body.child(section("hook", words.hooks, &request.code.hooks));
    }
    if !request.code.mcp_servers.is_empty() {
        body = body.child(section("mcp", words.mcp_servers, &request.code.mcp_servers));
    }
    if !request.code.settings.is_empty() {
        body = body.child(section("setting", words.settings, &request.code.settings));
    }
    if let Some(ref agent) = agent {
        let said = if trusts { (words.agent_untrusted)(agent) } else { (words.agent_untrusted_phone)(agent) };
        body = body.child(text(said).font(sizes::READING).color(colors.text).wrap_anywhere());
    }
    let without = format!("{}{}", words.without_settings, if request.code.instructions { words.instructions_read } else { "" });
    body = body.child(text(without).font(sizes::READING).color(colors.text_muted).wrap_anywhere());

    let cancel = Button::new("trust-cancel", words.cancel).on_press(|app: &mut Snowkite, tx: &mut Tx| answer(app, None, tx)).build(theme);
    let restricted = Button::new("trust-restricted", if agent.is_some() { words.start_on_claude } else { words.start_restricted })
        .tone(Tone::Primary)
        .on_press(|app: &mut Snowkite, tx: &mut Tx| answer(app, Some(Trust::Restricted), tx))
        .build(theme)
        .autofocus();
    let mut actions = vec![cancel];
    if trusts {
        actions.push(Button::new("trust-folder", words.trust_folder).on_press(|app: &mut Snowkite, tx: &mut Tx| answer(app, Some(Trust::Folder), tx)).build(theme));
    }
    actions.push(restricted);
    Some(Dialog::new("trust", words.title).wide().child(body).actions(actions).on_close(|app: &mut Snowkite, tx: &mut Tx| answer(app, None, tx)).build(theme, cx.window_size()))
}

/// What stays at the top while it is true: the server is not there, or this computer has no Claude Code.
fn connection_words(app: &Snowkite) -> Option<(String, Color)> {
    let words = &t().common.notices;
    let colors = &app.look.theme.colors;
    let store = &app.state.store;
    Some(match store.connection() {
        Connection::Connecting => (words.connecting.to_owned(), colors.working),
        Connection::Stopped => (words.stopped.to_owned(), colors.error),
        Connection::Unpaired => (words.unpaired.to_owned(), colors.error),
        Connection::Live => {
            let here = store.home(None);
            let preferences = here.preferences.as_deref()?;
            if here.claude.as_ref()?.found || !store.onboarded() || agent_default(preferences, &here.worker_status).is_some() {
                return None;
            }
            let ready: Vec<String> = agent_clis(preferences.agents.as_deref().unwrap_or_default())
                .iter()
                .filter(|cli| here.worker_status.get(*cli) == Some(&WorkerSignIn::Ready) && agent_on(cli, preferences))
                .map(|cli| agent_name(cli, preferences))
                .collect();
            if ready.is_empty() { (words.claude_missing.to_owned(), colors.error) } else { ((words.claude_missing_agents)(&ready.join(", ")), colors.working) }
        }
    })
}

/// How far down the messages are while the sessions show as tabs.
const UNDER_TABS: f32 = 64.0;

/// One message at the top, as wide as its words.
fn notice(key: &str, said: &str, dot: Color, theme: &Theme) -> El {
    let colors = &theme.colors;
    row()
        .max_w(28.0 * 16.0)
        .min_h(40.0)
        .px(14.0)
        .gap(sizes::SPACE_2)
        .items_center()
        .radius(sizes::RADIUS_LG)
        .fill(colors.field)
        .border(sizes::BORDER, colors.line)
        .box_shadow(Shadow { x: 0.0, y: 16.0, blur: 40.0, spread: 0.0, color: colors.shade_3, inset: false })
        .child(el().key(format!("{key}-dot")).w(6.0).h(6.0).radius(3.0).fill(dot).shrink_by(0.0).a11y_hidden())
        .child(text(said).font(sizes::SMALL).color(colors.text).wrap_anywhere().min_w(0.0).shrink())
}

/// The messages at the top, each a button that dismisses itself but the first, which stays while it is true.
fn toasts(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let shown = shown_toasts(app);
    // a refused window says it in a toast too: not twice at once
    let standing = connection_words(app).filter(|(said, _)| !shown.iter().any(|toast| toast.text == *said));
    if shown.is_empty() && standing.is_none() {
        return None;
    }
    let theme = &app.look.theme;
    let colors = &theme.colors;
    let width = (cx.window_size().0 - 2.0 * sizes::GUTTER).min(28.0 * 16.0);
    let standing = standing.map(|(said, dot)| notice("connection-notice", &said, dot, theme).key("connection-notice").role("status").label(said).live_region(LiveRegion::Polite));
    let toasts = shown.iter().map(|toast| {
        let id = toast.id;
        let key = format!("toast-{id}");
        let said = toast.text.clone();
        let dot = match toast.kind {
            ToastKind::Error => colors.error,
            ToastKind::Success => colors.reply,
            ToastKind::Info => colors.text_muted,
        };
        let content = notice(&key, &said, dot, theme).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.dismiss_toast(id));
            if app.notices.held.as_ref().is_some_and(|held| held.id == id) {
                app.notices.held = None;
            }
            if app.notices.hovered == Some(id) {
                app.notices.hovered = None;
            }
        });
        let builder = if toast.kind == ToastKind::Error { Toast::alert(key) } else { Toast::new(key) };
        builder.label(said).content(content).on_hover_change(move |app: &mut Snowkite, over: bool, tx: &mut Tx| hover(app, id, over, tx)).build()
    });
    let stack = col().w(width).gap(sizes::SPACE_2).items_center().children(standing).children(toasts);
    // in tabs, under them
    let top = if app.state.desk.tabbed() { UNDER_TABS } else { sizes::SPACE_2 };
    Some(row().absolute(0.0, top).w_full().justify_center().child(stack))
}

fn star_prompt(app: &Snowkite) -> StarPrompt {
    parse_prompt(app.state.desk.kept("star-prompt").unwrap_or(&serde_json::Value::Null))
}

/// The day on the user's clock, written as the page writes it: "2026-12-1".
fn with_today(mut prompt: StarPrompt) -> StarPrompt {
    let LocalTime { year, month, day, .. } = LocalTime::at(wall_now() as i64);
    let today = format!("{year}-{month}-{day}");
    if prompt.days.len() < DAYS_NEEDED && !prompt.days.contains(&today) {
        prompt.days.push(today);
    }
    prompt
}

fn keep_star(app: &mut Snowkite, prompt: &StarPrompt, tx: &mut Tx) {
    let value = serde_json::to_value(prompt).unwrap_or(serde_json::Value::Null);
    app.act(tx, |desk| desk.keep("star-prompt", value));
}

fn looked(app: &Snowkite) -> bool {
    let Some(id) = app.notices.armed.as_deref() else { return false };
    app.state.sessions().iter().find(|session| session.id == id).is_none_or(|session| attention_kind(session, app.state.store.seen()) != Some(AttentionKind::Finished))
}

fn notice_cards(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let ready = match updater::status(app) {
        Some(updater::Status::Ready(version)) => Some(version),
        _ => None,
    };
    cards_with_ready(app, ready, cx)
}

fn switch_off_session(app: &Snowkite) -> Option<&Session> {
    let id = app.notices.switch_off.as_deref()?;
    app.state.sessions().iter().find(|session| session.id == id && session.worktree.is_some())
}

fn cards_with_ready(app: &Snowkite, ready: Option<String>, cx: &mut Cx<Snowkite>) -> Option<El> {
    let ui = app.state.desk.ui();
    if ui.settings_open || ui.whats_new_open || ui.trust.is_some() || switch_off_session(app).is_some() {
        return None;
    }
    let blocked = app.state.sessions().iter().any(|session| matches!(attention_kind(session, app.state.store.seen()), Some(AttentionKind::Permission | AttentionKind::Question)));
    let update_dismissed = app.state.desk.kept("update-card").and_then(serde_json::Value::as_str).unwrap_or_default();
    let phone_done = app.state.desk.kept("phone-card").and_then(serde_json::Value::as_bool).unwrap_or(false);
    let prompt = star_prompt(app);
    let limit = first_limit(app);
    let expired = app.state.accounts.accounts().iter().find(|account| account.expired && !app.notices.put_off.contains(&account.id));
    let facts = NoticeFacts {
        signed_out: expired.is_some(),
        limit: limit.is_some(),
        blocked,
        ready: ready.as_deref(),
        update_dismissed,
        can_restart: ready.is_some() && !scope::is_limited(app.state.store.scope()),
        phone_done,
        phone_possible: !scope::is_device(app.state.store.scope()),
        devices: app.links.linked(),
        looked: looked(app),
        star_due: app.state.store.device().is_none() && star_due(&prompt, wall_now()),
    };
    let shown = notice_shown(&facts);
    let made = ui.banner_ready.as_ref().and_then(|id| app.state.mods().iter().find(|of| of.id == *id));
    if let Some(of) = made.filter(|_| !matches!(shown, Some(Notice::SignedOut | Notice::Limit))) {
        return Some(banner_card(app, of, cx));
    }
    match shown? {
        Notice::SignedOut => expired.map(|account| signed_out_card(app, account, cx)),
        Notice::Update => ready.as_ref().map(|version| update_card(app, version, cx)),
        Notice::Star => Some(star_card(app, cx)),
        Notice::Limit => limit.map(|id| limit_card(app, &id, cx)),
        Notice::Phone => Some(phone_card(app, cx)),
    }
}

/// A banner an agent has just finished, away from the settings.
fn banner_card(app: &Snowkite, of: &Mod, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().settings.banner_studio;
    let later = TxHandler::new(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.put_off_banner()));
    let (shown, edited) = (of.id.clone(), of.id.clone());
    let show = move |app: &mut Snowkite, tx: &mut Tx| {
        let changes = Preferences { aquarium: Some(true), banner_mod: Some(shown.clone()), ..Preferences::default() };
        app.act(tx, |desk| {
            if desk.send(&ClientMessage::Preferences { preferences: Box::new(changes.clone()) }) {
                desk.put_off_banner();
            }
        });
    };
    let edit = move |app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Office), Some("aquarium")));
        open_studio(app, &edited, tx);
    };
    let icon = icons::sized(icons::sparkles(), sizes::ICON_SM).color(theme.colors.permission);
    let actions = vec![
        Button::new("banner-card-show", words.show).tone(Tone::Primary).on_press(show).build(theme),
        Button::new("banner-card-edit", words.edit_short).on_press(edit).build(theme),
    ];
    notice_card(app, "banner-card", icon, words.ready, of.name.clone(), Some((t().settings.close, later)), actions, None, cx)
}

/// An account Claude refuses: how many sessions it stopped, and its sign-in.
fn signed_out_card(app: &Snowkite, account: &AccountInfo, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().common.signed_out_card;
    let name = if account.name.is_empty() { t().common.accounts.main } else { &account.name };
    let on_it = |session: &&Session| session.machine.is_none() && session.signed_out && session.account.as_deref().unwrap_or_default() == account.id;
    let stopped = app.state.sessions().iter().filter(on_it).count();
    let id = account.id.clone();
    let later = TxHandler::new(move |app: &mut Snowkite, _: &mut Tx| {
        app.notices.put_off.insert(id.clone());
    });
    notice_card(
        app,
        "signed-out-card",
        icons::sized(icons::alert(), sizes::ICON_SM).color(theme.colors.permission),
        &(words.title)(name),
        account.claude.failed.clone().unwrap_or_else(|| (words.text)(stopped as f64)),
        Some((words.close, later.clone())),
        vec![sign_in_button(app, &account.id, "signed-out-card-sign-in", true, cx), Button::new("signed-out-card-later", words.later).on_press(later).build(theme)],
        None,
        cx,
    )
}

fn end_phone(app: &mut Snowkite, tx: &mut Tx) {
    app.act(tx, |desk| desk.keep("phone-card", serde_json::Value::Bool(true)));
    app.notices.armed = None;
}

/// Offers to drive the sessions from a phone, while none is linked.
fn phone_card(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().common.phone_card;
    let open = Button::new("phone-card-open", words.link).tone(Tone::Primary).icon(icons::phone()).on_press(|app: &mut Snowkite, tx: &mut Tx| {
        end_phone(app, tx);
        app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Devices), None));
    });
    notice_card(
        app,
        "phone-card",
        icons::sized(icons::phone(), sizes::ICON_SM).color(theme.colors.working),
        words.title,
        words.text.to_owned(),
        Some((words.close, TxHandler::new(end_phone))),
        vec![open.build(theme)],
        None,
        cx,
    )
}

fn dismiss_update(app: &mut Snowkite, version: &str, tx: &mut Tx) {
    app.act(tx, |desk| desk.keep("update-card", serde_json::Value::String(version.to_owned())));
    app.notices.armed = None;
}

fn answer_star(app: &mut Snowkite, prompt: StarPrompt, tx: &mut Tx) {
    keep_star(app, &prompt, tx);
    app.notices.armed = None;
}

fn update_card(app: &Snowkite, version: &str, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().common.app_card;
    let dismissed = version.to_owned();
    let close = TxHandler::new(move |app: &mut Snowkite, tx: &mut Tx| dismiss_update(app, &dismissed, tx));
    let later = Button::new("update-card-later", words.later).on_press(close.clone()).build(theme);
    notice_card(
        app,
        "update-card",
        icons::sized(icons::download(), sizes::ICON_SM).color(theme.colors.working),
        words.title,
        (words.text)(version),
        Some((words.close, close)),
        vec![restart_button(app, theme), later],
        None,
        cx,
    )
}

const REPOSITORY: &str = "https://github.com/Fantomiald/snowkite";

fn star_card(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().common.star;
    let prompt = star_prompt(app);
    let closing = prompt.clone();
    let close = TxHandler::new(move |app: &mut Snowkite, tx: &mut Tx| answer_star(app, ended(closing.clone()), tx));
    let opening = prompt.clone();
    let open = Button::new("star-card-open", words.star)
        .tone(Tone::Primary)
        .icon(icons::star())
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            answer_star(app, ended(opening.clone()), tx);
            let _ = tx.open_url(REPOSITORY);
        })
        .build(theme);
    let waiting = prompt.clone();
    let later =
        Button::new("star-card-later", words.later).on_press(move |app: &mut Snowkite, tx: &mut Tx| answer_star(app, postponed(waiting.clone(), wall_now()), tx)).build(theme);
    notice_card(
        app,
        "star-card",
        icons::sized(icons::star(), sizes::ICON_SM).color(theme.colors.permission),
        words.title,
        words.text.to_owned(),
        Some((words.close, close)),
        vec![open, later],
        None,
        cx,
    )
}

#[allow(clippy::too_many_arguments)]
fn notice_card(app: &Snowkite, key: &str, icon: El, title: &str, said: String, close: Option<(&str, TxHandler)>, actions: Vec<El>, note: Option<El>, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let title_key = format!("{key}-title");
    let mut head = row()
        .w_full()
        .min_h(24.0)
        .gap(sizes::SPACE_2)
        .items_center()
        .child(icon)
        .child(text(title).key(title_key.clone()).font(sizes::STRONG).color(theme.colors.text).wrap_anywhere().grow(1.0));
    if let Some((name, handler)) = close {
        head = head.child(icon_button(format!("{key}-close"), name, icons::close()).small().on_press(handler).build(theme));
    }
    let body = col()
        .w_full()
        .gap(6.0)
        .child(head)
        .child(text(said).font(sizes::SMALL).color(theme.colors.text_secondary).wrap_anywhere().pr(8.0))
        .child(row().key(format!("{key}-actions")).gap(sizes::SPACE_2).pt(6.0).flex_wrap().children(actions))
        .children(note);
    card(app, body, cx).key(key).role("complementary").label(title).labelled_by(title_key)
}

/// A notice with what it asks in it, for the screen that owns the answer.
pub fn card(app: &Snowkite, content: El, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let width = cx.window_size().0;
    let narrow = width < 40.0 * 16.0;
    let ground = col().pt(12.0).pr(12.0).pb(14.0).pl(14.0).gap(6.0).radius(sizes::RADIUS_LG).fill(theme.colors.field).border(sizes::BORDER, theme.colors.line);
    let ground = if narrow { ground.pin(Some(8.0), None, Some(8.0), Some(8.0)) } else { ground.w(320.0).pin(None, None, Some(16.0), Some(16.0)) };
    let ground = theme.menu.iter().fold(ground, |ground, shadow| ground.box_shadow(*shadow));
    let ground = if cx.is_reduced_motion() {
        ground.transition(Transition::identity())
    } else {
        ground
            .transition(Transition::asymmetric(Transition::offset(0.0, 8.0).combined(Transition::opacity()), Transition::identity()))
            .transition_motion(sizes::ease(0.22), sizes::ease(0.22))
    };
    ground.child(content)
}

/// Asks what to do with a session's branch before switching it off.
pub fn ask_switch_off(app: &mut Snowkite, session: &str) {
    app.notices.switch_off = Some(session.to_owned());
}

fn answer_switch_off(app: &mut Snowkite, session: &str, choice: SwitchOff, tx: &mut Tx) {
    let merge = choice == SwitchOff::Merge;
    let message = ClientMessage::Forget { session_id: session.to_owned(), branch: Some(choice) };
    let sent = app.act(tx, |desk| desk.send(&message));
    if !sent {
        return;
    }
    app.notices.switch_off = None;
    if !merge {
        app.close(session, tx);
    }
}

#[allow(clippy::too_many_arguments)]
fn switch_choice(key: &str, icon: El, title: &str, detail: String, tone: Tone, session: String, choice: SwitchOff, theme: &Theme) -> El {
    let colors = &theme.colors;
    let ink = if tone == Tone::Danger { colors.error } else { colors.text };
    let tile = row()
        .key(format!("{key}-tile"))
        .size(sizes::HEIGHT_LARGE, sizes::HEIGHT_LARGE)
        .shrink_by(0.0)
        .items_center()
        .justify_center()
        .radius(sizes::RADIUS_MD)
        .fill(colors.node)
        .border(sizes::BORDER, colors.tint_2)
        .child(icons::sized(icon, sizes::ICON_LG).color(colors.text_secondary));
    let words =
        col().grow(1.0).min_w(0.0).gap(2.0).child(text(title).font(sizes::STRONG).color(ink)).child(text(detail).font(sizes::SMALL).color(colors.text_muted).wrap_anywhere());
    let content = row()
        .key(key)
        .w_full()
        .padding(sizes::SPACE_3)
        .gap(14.0)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .hover_fill(colors.tint_2)
        .focus_fill(colors.tint_2)
        .focus_ring(2.0, 2.0, colors.focus)
        .child(tile)
        .child(words)
        .child(icons::sized(icons::chevron_right(), sizes::ICON_XS).color(colors.text_muted));
    headless::Button::new(content).label(title).on_press(move |app: &mut Snowkite, tx: &mut Tx| answer_switch_off(app, &session, choice.clone(), tx)).build()
}

fn switch_off_dialog(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let session = switch_off_session(app)?.clone();
    let id = session.id.clone();
    let worktree = session.worktree.clone()?;
    let theme = &app.look.theme;
    let words = &t().branches.switch_off;
    let name = display_name(&session.name, session.title.as_deref());
    let machine = session.machine.as_ref().and_then(|id| app.state.store.machine(id)).and_then(|machine| machine.scope.as_ref());
    let branches = scope::can(app.state.store.scope(), "branch", machine);
    let status = worktree.status.clone().unwrap_or_default();
    let nothing = worktree.status.as_ref().is_some_and(|status| !has_news(status));
    let has = if nothing { words.nothing.to_owned() } else { (words.has)(status.ahead as f64, status.dirty as f64) };
    let merges = branches && !nothing;
    let keeps_folder = !status.local_files.is_empty();
    let start = words.branch.len() + 1;
    let branch = Span::new(start, start + worktree.branch.len()).mono().weight(sizes::MEDIUM).color(theme.colors.accent);
    let mut body = col()
        .w_full()
        .gap(sizes::SPACE_4)
        .child(rich(format!("{} {}{}", words.branch, worktree.branch, has), vec![branch]).wrap_anywhere().font(sizes::READING).color(theme.colors.text_muted));
    if keeps_folder {
        body = body.child(text((t().branches.local_files)(&shown_files(&status.local_files))).font(sizes::READING).color(theme.colors.text_muted).wrap_anywhere());
    }
    let working = background_work(&session);
    if !working.is_empty() {
        body = body.child(text((t().session.detail.stops_with)(&working.join(", "))).font(sizes::READING).color(theme.colors.text_muted).wrap_anywhere());
    }
    if worktree.borrowed == Some(true) {
        body = body.child(text(words.desktop).font(sizes::READING).color(theme.colors.text_muted).wrap_anywhere());
    }
    let mut choices = Vec::new();
    if merges {
        choices.push(
            switch_choice("switch-off-merge", icons::merge(), words.merge, (words.merge_text)(&worktree.base), Tone::Primary, id.clone(), SwitchOff::Merge, theme).autofocus(),
        );
    }
    let (keep, keep_text) = if keeps_folder { (words.keep_folder, words.keep_folder_text) } else { (words.keep, words.keep_text) };
    let keep = switch_choice("switch-off-keep", icons::keep(), keep, keep_text.to_owned(), Tone::Secondary, id.clone(), SwitchOff::Keep, theme);
    choices.push(if merges { keep } else { keep.autofocus() });
    if branches {
        choices.push(switch_choice("switch-off-discard", icons::remove(), words.discard, words.discard_text.to_owned(), Tone::Danger, id, SwitchOff::Discard, theme));
    }
    body = body.child(col().mx(-8.0).mt(-8.0).gap(2.0).children(choices));
    let cancel = Button::new("switch-off-cancel", words.cancel).tone(Tone::Quiet).on_press(|app: &mut Snowkite, _: &mut Tx| app.notices.switch_off = None).build(theme);
    Some(
        Dialog::new("switch-off", &(words.title)(name))
            .child(body)
            .actions([cancel])
            .on_close(|app: &mut Snowkite, _: &mut Tx| app.notices.switch_off = None)
            .build(theme, cx.window_size()),
    )
}

fn told_update(app: &Snowkite) -> Option<AppUpdate> {
    updater::told(app).and_then(|told| serde_json::from_value(told).ok()).or_else(|| app.state.store.app_update().cloned())
}

fn busy(session: &Session) -> bool {
    matches!(session.state, SessionState::Starting | SessionState::Work | SessionState::Perm)
        || !session.subagents.is_empty()
        || session.background.as_ref().is_some_and(|tasks| !tasks.is_empty())
        || session.scheduled.is_some_and(|at| at != 0)
}

fn busy_names(app: &Snowkite) -> Vec<String> {
    app.state.sessions().iter().filter(|session| busy(session)).map(|session| display_name(&session.name, session.title.as_deref()).to_owned()).collect()
}

fn joined(names: &[String]) -> String {
    let Some((last, first)) = names.split_last() else { return String::new() };
    if first.is_empty() {
        return last.clone();
    }
    let conjunction = if snowkite_core::words::language() == "fr" { "et" } else { "and" };
    let before = first.join(", ");
    if snowkite_core::words::language() == "fr" || first.len() == 1 { format!("{before} {conjunction} {last}") } else { format!("{before}, {conjunction} {last}") }
}

fn restart(app: &mut Snowkite, tx: &mut Tx) {
    app.notices.restart_warning = false;
    updater::install(app, tx);
    app.notices.restarting = matches!(updater::status(app), Some(updater::Status::Ready(_)));
}

fn ask_restart(app: &mut Snowkite, tx: &mut Tx) {
    if busy_names(app).is_empty() && unsaved_files(app).is_empty() {
        restart(app, tx);
    } else {
        app.notices.restart_warning = true;
    }
}

fn restart_button(app: &Snowkite, theme: &Theme) -> El {
    let words = &t().settings.prefs.update;
    let button = Button::new("update-restart", words.app_restart)
        .tone(Tone::Primary)
        .disabled(app.notices.restarting)
        .busy(app.notices.restarting)
        .on_press(|app: &mut Snowkite, tx: &mut Tx| ask_restart(app, tx));
    let button = if app.notices.restarting { button.icon(icons::starting()) } else { button };
    button.build(theme)
}

fn restart_warning(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    if !app.notices.restart_warning {
        return None;
    }
    let theme = &app.look.theme;
    let words = &t().settings.prefs.update;
    let names = busy_names(app);
    let loses = !unsaved_files(app).is_empty();
    let unsaved = unsaved_words(snowkite_core::words::language(), &unsaved_files(app));
    let busy = (!names.is_empty()).then(|| (words.restart_busy)(names.len() as f64, &joined(&names)));
    let said = [unsaved, busy].into_iter().flatten().collect::<Vec<_>>().join("\n\n");
    let cancel = Button::new("update-warning-cancel", words.cancel).on_press(|app: &mut Snowkite, _: &mut Tx| app.notices.restart_warning = false).build(theme);
    let cancel = if loses { cancel.autofocus() } else { cancel };
    let anyway = Button::new("update-warning-anyway", words.restart_anyway).tone(Tone::Primary).on_press(|app: &mut Snowkite, tx: &mut Tx| restart(app, tx)).build(theme);
    let anyway = if loses { anyway } else { anyway.autofocus() };
    Some(
        Dialog::new("update-warning", words.restart_question)
            .child(text(said).font(sizes::READING).color(theme.colors.text_muted).wrap_anywhere())
            .actions([cancel, anyway])
            .on_close(|app: &mut Snowkite, _: &mut Tx| app.notices.restart_warning = false)
            .build(theme, cx.window_size()),
    )
}

/// The new version and its button, for the settings.
pub fn update_action(app: &Snowkite, _: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().settings.prefs.update;
    match told_update(app) {
        Some(AppUpdate::Downloading { version, percent }) => {
            let label = (words.app_downloading)(&version);
            row()
                .gap(sizes::SPACE_2)
                .items_center()
                .child(progress("update-progress", &label, Some((percent / 100.0) as f32), theme).w(120.0))
                .child(text((t().common.percent)(percent)).key("update-percent").font(sizes::LABEL).color(theme.colors.text_secondary))
        }
        Some(AppUpdate::Ready { .. }) => restart_button(app, theme),
        update => {
            let (name, icon, busy, failure) = match update {
                Some(AppUpdate::Checking) => (words.check, icons::starting(), true, None),
                Some(AppUpdate::UpToDate) => (words.up_to_date, icons::check(), false, None),
                Some(AppUpdate::Failed { text }) => (words.retry, icons::refresh(), false, Some(text)),
                _ => (words.check, icons::refresh(), false, None),
            };
            let button = Button::new("update-check", name).icon(icon).busy(busy);
            let button = match failure {
                Some(reason) => button.help((words.failed)(&reason)),
                None => button,
            };
            button.on_press(|app: &mut Snowkite, _: &mut Tx| updater::check(app)).build(theme)
        }
    }
}
