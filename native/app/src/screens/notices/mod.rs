//! Toasts, the trust question and the other notices.

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use atrium_core::help::format::home_relative;
use atrium_core::protocol::{AppUpdate, CacheRebuild, ClientMessage, Session, SessionState, SwitchOff, Trust};
use atrium_core::state::accounts::agents::agent_name;
use atrium_core::state::desk::ToastKind;
use atrium_core::state::list::labels::background_work;
use atrium_core::state::list::queue::display_name;
use atrium_core::state::store::scope;
use atrium_core::state::thread::cache::{CacheAlert, CacheAlertKind, CachePrefs, due_cache_alerts};
use atrium_core::words::t;
use rune::{Cx, El, Tx, col, el, row, text};
use rune_kit::headless::{self, Toast};

use crate::desktop::update as updater;
use crate::kit::shown::progress;
use crate::kit::{Button, Dialog, Tone};
use crate::theme::{Theme, sizes};
use crate::{Atrium, MAIN, Place, icons};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod update_tests;

#[derive(Default)]
pub struct Notices {
    /// The pointer is on the toast stack: its timers wait, as they do on the page.
    hovered: bool,
    restart_warning: bool,
    restarting: bool,
    cache_fired: HashSet<String>,
    cache_since: Option<f64>,
    cache_next: Option<f64>,
    cache_enabled: bool,
    switch_off: Option<String>,
}

impl Place for Notices {
    fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
        let layers: Vec<El> = [trust_dialog(app, cx), switch_off_dialog(app, cx), restart_warning(app, cx), toasts(app, cx)].into_iter().flatten().collect();
        (!layers.is_empty()).then(|| el().absolute(0.0, 0.0).w_full().h_full().children(layers))
    }

    fn poll(app: &mut Atrium, now: f64, tx: &mut Tx) -> bool {
        let before = app.state.desk.ui().toasts.clone();
        if tx.window_key() == Some(MAIN) {
            if !app.notices.hovered {
                // Rune's clock is in seconds, the state's relative clock in milliseconds.
                let effects = app.state.tick(now * 1000.0);
                app.apply(effects, tx);
            }
            cache_poll(app, tx);
        }
        before != app.state.desk.ui().toasts
    }
}

fn wall_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0
}

fn cache_poll(app: &mut Atrium, tx: &mut Tx) {
    cache_poll_at(app, wall_now(), tx);
}

fn cache_poll_at(app: &mut Atrium, now: f64, tx: &mut Tx) {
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
    let seconds = (ms.max(0.0) as u64 + 500) / 1000;
    let (minutes, hours) = (seconds / 60, seconds / 3600);
    let words = &t().common.duration;
    if seconds < 60 {
        (words.seconds)(seconds as f64)
    } else if minutes < 60 {
        (words.minutes)(minutes as f64)
    } else if hours < 24 {
        (words.hours)(hours as f64, &format!("{:02}", minutes % 60))
    } else {
        (words.days)(hours as f64 / 24.0)
    }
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

fn answer(app: &mut Atrium, choice: Option<Trust>, tx: &mut Tx) {
    let effects = app.state.answer_trust(choice);
    app.apply(effects, tx);
}

/// The folder's own code, shown before anything in it is allowed to run.
fn trust_dialog(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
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
    let mut intro = format!("{} ", home_relative(&request.cwd));
    if let Some(machine) = machine {
        intro.push_str(&(words.on_machine)(machine));
        intro.push(' ');
    }
    intro.push_str(words.never_trusted);

    let section = |title: &str, rows: &[String]| {
        col()
            .w_full()
            .gap(sizes::SPACE_2)
            .child(text(title).font(sizes::STRONG).color(colors.text).role("heading").label(title))
            .child(
                col().w_full().gap(sizes::SPACE_1).role("list").children(rows.iter().map(|code| {
                    text(code.clone()).font(sizes::CODE).color(colors.text).wrap().role("listitem").label(code.clone())
                })),
            )
    };
    let mut body = col().w_full().gap(sizes::SPACE_4).child(text(intro).font(sizes::BODY).color(colors.text).wrap());
    if !request.code.hooks.is_empty() {
        body = body.child(section(words.hooks, &request.code.hooks));
    }
    if !request.code.mcp_servers.is_empty() {
        body = body.child(section(words.mcp_servers, &request.code.mcp_servers));
    }
    if !request.code.settings.is_empty() {
        body = body.child(section(words.settings, &request.code.settings));
    }
    if let Some(ref agent) = agent {
        let said = if trusts { (words.agent_untrusted)(agent) } else { (words.agent_untrusted_phone)(agent) };
        body = body.child(text(said).font(sizes::BODY).color(colors.text).wrap());
    }
    let without = format!("{}{}", words.without_settings, if request.code.instructions { words.instructions_read } else { "" });
    body = body.child(text(without).font(sizes::SMALL).color(colors.text_muted).wrap());

    let cancel = Button::new("trust-cancel", words.cancel).on_press(|app: &mut Atrium, tx: &mut Tx| answer(app, None, tx)).build(theme);
    let restricted = Button::new("trust-restricted", if agent.is_some() { words.start_on_claude } else { words.start_restricted })
        .tone(Tone::Primary)
        .on_press(|app: &mut Atrium, tx: &mut Tx| answer(app, Some(Trust::Restricted), tx))
        .build(theme)
        .autofocus();
    let mut actions = vec![cancel];
    if trusts {
        actions.push(Button::new("trust-folder", words.trust_folder).on_press(|app: &mut Atrium, tx: &mut Tx| answer(app, Some(Trust::Folder), tx)).build(theme));
    }
    actions.push(restricted);
    Some(
        Dialog::new("trust", words.title)
            .wide()
            .child(body)
            .actions(actions)
            .on_close(|app: &mut Atrium, tx: &mut Tx| answer(app, None, tx))
            .build(theme, cx.window_size()),
    )
}

/// The messages at the top, each a button that dismisses itself.
fn toasts(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
    let shown = &app.state.desk.ui().toasts;
    if shown.is_empty() {
        return None;
    }
    let theme = &app.look.theme;
    let colors = &theme.colors;
    let width = (cx.window_size().0 - 2.0 * sizes::GUTTER).min(28.0 * 16.0);
    let toasts = shown.iter().map(|toast| {
        let id = toast.id;
        let key = format!("toast-{id}");
        let said = toast.text.clone();
        let (ink, soft) = match toast.kind {
            ToastKind::Error => (colors.error, colors.error_soft),
            ToastKind::Success => (colors.reply, colors.reply_soft),
            ToastKind::Info => (colors.text, colors.field),
        };
        let content = row()
            .w(width)
            .px(sizes::SPACE_4)
            .py(sizes::SPACE_2)
            .radius(sizes::RADIUS_LG)
            .fill(soft)
            .border(sizes::BORDER, colors.line)
            .justify_center()
            .child(text(said.clone()).font(sizes::BODY).color(ink).wrap())
            .on_press(move |app: &mut Atrium, tx: &mut Tx| {
                app.act(tx, |desk| desk.dismiss_toast(id));
            });
        let content = theme.glass.iter().fold(content, |content, shadow| content.box_shadow(*shadow));
        let builder = if toast.kind == ToastKind::Error { Toast::alert(key) } else { Toast::new(key) };
        builder
            .label(said)
            .content(content)
            .on_hover_change(|app: &mut Atrium, over: bool, _: &mut Tx| app.notices.hovered = over)
            .build()
    });
    Some(row().absolute(0.0, sizes::SPACE_2).w_full().justify_center().child(col().w(width).gap(sizes::SPACE_2).children(toasts)))
}

/// A notice with what it asks in it, for the screen that owns the answer.
pub fn card(_: &Atrium, _: El, _: &mut Cx<Atrium>) -> El {
    el()
}

/// Asks what to do with a session's branch before switching it off.
pub fn ask_switch_off(app: &mut Atrium, session: &str) {
    app.notices.switch_off = Some(session.to_owned());
}

fn answer_switch_off(app: &mut Atrium, session: &str, choice: SwitchOff, tx: &mut Tx) {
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
fn switch_choice(
    key: &str,
    icon: El,
    title: &str,
    detail: String,
    tone: Tone,
    session: String,
    choice: SwitchOff,
    theme: &Theme,
) -> El {
    let colors = &theme.colors;
    let (fill, edge, ink) = match tone {
        Tone::Primary => (colors.bubble_mine, colors.bubble_mine_edge, colors.accent),
        Tone::Danger => (colors.work, colors.line, colors.error),
        _ => (colors.work, colors.line, colors.text),
    };
    let content = col()
        .key(key)
        .w_full()
        .padding(sizes::SPACE_3)
        .gap(sizes::SPACE_1)
        .radius(sizes::RADIUS_MD)
        .fill(fill)
        .border(sizes::BORDER, edge)
        .focus_ring(2.0, 2.0, colors.focus)
        .child(row().gap(sizes::SPACE_3).items_center().child(icons::sized(icon, sizes::ICON_LG).color(ink)).child(text(title).font(sizes::STRONG).color(ink)))
        .child(text(detail).font(sizes::SMALL).color(colors.text_muted).wrap());
    headless::Button::new(content).label(title).on_press(move |app: &mut Atrium, tx: &mut Tx| answer_switch_off(app, &session, choice.clone(), tx)).build()
}

fn switch_off_dialog(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
    let id = app.notices.switch_off.as_ref()?.clone();
    let session = app.state.sessions().iter().find(|session| session.id == id)?.clone();
    let worktree = session.worktree.clone()?;
    let theme = &app.look.theme;
    let words = &t().branches.switch_off;
    let name = display_name(&session.name, session.title.as_deref());
    let machine = session.machine.as_ref().and_then(|id| app.state.store.machine(id)).and_then(|machine| machine.scope.as_ref());
    let branches = scope::can(app.state.store.scope(), "branch", machine);
    let status = worktree.status.clone().unwrap_or_default();
    let mut body = col().w_full().gap(sizes::SPACE_3).child(
        text(format!("{} {}{}", words.branch, worktree.branch, (words.has)(status.ahead as f64, status.dirty as f64)))
            .font(sizes::BODY)
            .color(theme.colors.text_secondary)
            .wrap(),
    );
    let working = background_work(&session);
    if !working.is_empty() {
        body = body.child(text((t().session.detail.stops_with)(&working.join(", "))).font(sizes::BODY).color(theme.colors.text_secondary).wrap());
    }
    if worktree.borrowed == Some(true) {
        body = body.child(text(words.desktop).font(sizes::BODY).color(theme.colors.text_secondary).wrap());
    }
    let mut choices = Vec::new();
    if branches {
        choices.push(
            switch_choice("switch-off-merge", icons::merge(), words.merge, (words.merge_text)(&worktree.base), Tone::Primary, id.clone(), SwitchOff::Merge, theme).autofocus(),
        );
    }
    let keep = switch_choice("switch-off-keep", icons::keep(), words.keep, words.keep_text.to_owned(), Tone::Secondary, id.clone(), SwitchOff::Keep, theme);
    choices.push(if branches { keep } else { keep.autofocus() });
    if branches {
        choices.push(switch_choice("switch-off-discard", icons::remove(), words.discard, words.discard_text.to_owned(), Tone::Danger, id, SwitchOff::Discard, theme));
    }
    body = body.child(col().w_full().gap(sizes::SPACE_2).children(choices));
    let cancel = Button::new("switch-off-cancel", words.cancel)
        .tone(Tone::Quiet)
        .on_press(|app: &mut Atrium, _: &mut Tx| app.notices.switch_off = None)
        .build(theme);
    Some(
        Dialog::new("switch-off", &(words.title)(name))
            .child(body)
            .actions([cancel])
            .on_close(|app: &mut Atrium, _: &mut Tx| app.notices.switch_off = None)
            .build(theme, cx.window_size()),
    )
}

fn told_update(app: &Atrium) -> Option<AppUpdate> {
    updater::told(app).and_then(|told| serde_json::from_value(told).ok()).or_else(|| app.state.store.app_update().cloned())
}

fn send_update(app: &mut Atrium, message: ClientMessage, tx: &mut Tx) {
    app.act(tx, |desk| desk.send(&message));
}

fn busy(session: &Session) -> bool {
    matches!(session.state, SessionState::Starting | SessionState::Work | SessionState::Perm)
        || !session.subagents.is_empty()
        || session.background.as_ref().is_some_and(|tasks| !tasks.is_empty())
        || session.scheduled.is_some_and(|at| at != 0)
}

fn busy_names(app: &Atrium) -> Vec<String> {
    app.state.sessions().iter().filter(|session| busy(session)).map(|session| display_name(&session.name, session.title.as_deref()).to_owned()).collect()
}

fn joined(names: &[String]) -> String {
    let Some((last, first)) = names.split_last() else { return String::new() };
    if first.is_empty() {
        return last.clone();
    }
    let conjunction = if atrium_core::words::language() == "fr" { "et" } else { "and" };
    let before = first.join(", ");
    if atrium_core::words::language() == "fr" || first.len() == 1 {
        format!("{before} {conjunction} {last}")
    } else {
        format!("{before}, {conjunction} {last}")
    }
}

fn restart(app: &mut Atrium, tx: &mut Tx) {
    app.notices.restart_warning = false;
    app.notices.restarting = true;
    send_update(app, ClientMessage::RestartApp, tx);
}

fn ask_restart(app: &mut Atrium, tx: &mut Tx) {
    if busy_names(app).is_empty() {
        restart(app, tx);
    } else {
        app.notices.restart_warning = true;
    }
}

fn restart_button(app: &Atrium, theme: &Theme) -> El {
    let words = &t().settings.prefs.update;
    let button = Button::new("update-restart", words.app_restart)
        .tone(Tone::Primary)
        .disabled(app.notices.restarting)
        .busy(app.notices.restarting)
        .on_press(|app: &mut Atrium, tx: &mut Tx| ask_restart(app, tx));
    let button = if app.notices.restarting { button.icon(icons::starting()) } else { button };
    button.build(theme)
}

fn restart_warning(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
    if !app.notices.restart_warning {
        return None;
    }
    let theme = &app.look.theme;
    let words = &t().settings.prefs.update;
    let names = busy_names(app);
    let said = (words.restart_busy)(names.len() as f64, &joined(&names));
    let cancel = Button::new("update-warning-cancel", words.cancel).on_press(|app: &mut Atrium, _: &mut Tx| app.notices.restart_warning = false).build(theme);
    let anyway = Button::new("update-warning-anyway", words.restart_anyway)
        .tone(Tone::Primary)
        .on_press(|app: &mut Atrium, tx: &mut Tx| restart(app, tx))
        .build(theme)
        .autofocus();
    Some(
        Dialog::new("update-warning", words.restart_question)
            .child(text(said).font(sizes::BODY).color(theme.colors.text_secondary).wrap())
            .actions([cancel, anyway])
            .on_close(|app: &mut Atrium, _: &mut Tx| app.notices.restart_warning = false)
            .build(theme, cx.window_size()),
    )
}

/// The new version and its button, for the settings.
pub fn update_action(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let words = &t().settings.prefs.update;
    let action = match told_update(app) {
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
            button.on_press(|app: &mut Atrium, tx: &mut Tx| send_update(app, ClientMessage::CheckApp, tx)).build(theme)
        }
    };
    el().child(action).children(restart_warning(app, cx))
}
