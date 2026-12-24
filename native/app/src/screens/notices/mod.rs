//! Toasts, the trust question and the other notices.

use atrium_core::help::format::home_relative;
use atrium_core::protocol::Trust;
use atrium_core::state::accounts::agents::agent_name;
use atrium_core::state::desk::ToastKind;
use atrium_core::words::t;
use rune::{Cx, El, Tx, col, el, row, text};
use rune_kit::headless::Toast;

use crate::kit::{Button, Dialog, Tone};
use crate::theme::sizes;
use crate::{Atrium, Place};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct Notices {
    /// The pointer is on the toast stack: its timers wait, as they do on the page.
    hovered: bool,
}

impl Place for Notices {
    fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
        trust_dialog(app, cx).or_else(|| toasts(app, cx))
    }

    fn poll(app: &mut Atrium, now: f64, tx: &mut Tx) -> bool {
        let before = app.state.desk.ui().toasts.clone();
        if !app.notices.hovered {
            // Rune's clock is in seconds, the state's in milliseconds.
            let effects = app.state.tick(now * 1000.0);
            app.apply(effects, tx);
        }
        before != app.state.desk.ui().toasts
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

/// The new version and its button, for the settings.
pub fn update_action(_: &Atrium, _: &mut Cx<Atrium>) -> El {
    el()
}
