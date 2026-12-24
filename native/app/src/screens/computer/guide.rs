//! What the computer still needs before an agent can act. macOS is asked nothing but by a click.
//! `src/command/ComputerGuide.tsx`.

use std::time::{Duration, Instant};

use atrium_core::protocol::{ComputerCommand, ComputerMissing, ComputerPhase, ComputerState};
use atrium_core::state::store::Connection;
use atrium_core::state::workspace::computer::{SetupStep, StepId, StepStatus, setup_steps, waits_for_permission};
use atrium_core::words::t;
use rune::{Cx, El, Span, TextStyle, Tx, col, rich, row, text};

use serde_json::json;

use super::{Spot, command, state_of};
use crate::kit::{Tone, digits};
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// macOS tells nobody that a permission was given in its settings: it is looked for this often.
const CHECK: Duration = Duration::from_secs(2);
const DRIVER_PAGE: &str = "https://github.com/openclaw/Peekaboo";

/// Looks for the permission the guides of this window wait for, while they can be seen.
pub(super) fn look(app: &mut Atrium, tx: &mut Tx) {
    let window = tx.window_key().map(str::to_owned);
    let now = Instant::now();
    let due: Vec<Spot> = app.computer.guides.iter().filter(|(spot, last)| spot.0 == window && now.duration_since(**last) >= CHECK).map(|(spot, _)| spot.clone()).collect();
    for spot in due {
        // nobody asked for it by hand: one that cannot leave is not said
        if tx.window_visible() && app.state.store.connection() == Connection::Live && state_of(app, &spot.1).is_some_and(waits_for_permission) {
            app.outbox.send(&json!({ "t": "computer", "sessionId": spot.1, "action": "check" }));
        }
        app.computer.guides.insert(spot, now);
        tx.wake_after(CHECK);
    }
}

fn words(said: &str, theme: &Theme) -> El {
    text(said.to_owned()).font(sizes::BODY).color(theme.colors.text_secondary).wrap_anywhere().w_full()
}

fn install(session: &str, state: &ComputerState, theme: &Theme) -> Vec<El> {
    let said = &t().computer.guide;
    let c = &theme.colors;
    let link = row().key("computer-driver-page").w_fit().gap(4.0).items_center().radius(sizes::RADIUS_XS).href(DRIVER_PAGE).label(said.driver_page);
    let link = link
        .child(rich(said.driver_page, vec![Span::new(0, said.driver_page.len()).underline(c.text_secondary)]).font(sizes::BODY).color(c.text_secondary))
        .child(icons::sized(icons::external_link(), sizes::ICON_SM).color(c.text_secondary));
    let act = if state.phase == ComputerPhase::Installing {
        words(said.installing, theme).role("status")
    } else {
        command("computer", session, ComputerCommand::Install, if state.failure.is_some() { said.retry } else { said.install }).tone(Tone::Primary).small().build(theme)
    };
    vec![words(said.driver, theme), link, act]
}

fn permission(session: &str, state: &ComputerState, id: StepId, current: bool, theme: &Theme) -> Vec<El> {
    let said = &t().computer.guide;
    let (why, ask, open) = if id == StepId::Screen {
        (said.why.screen, ComputerCommand::AskScreen, ComputerCommand::OpenScreen)
    } else {
        (said.why.accessibility, ComputerCommand::AskAccessibility, ComputerCommand::OpenAccessibility)
    };
    let ask = command("computer", session, ask, said.ask).tone(if current { Tone::Primary } else { Tone::Secondary }).small().build(theme);
    let retry = (current && state.failure.is_some()).then(|| command("computer", session, ComputerCommand::Check, said.retry).small().build(theme));
    let acts = row().w_full().flex_wrap().gap(sizes::SPACE_2).child(ask).child(command("computer", session, open, said.open).small().build(theme)).children(retry);
    let mut lines = vec![words(why, theme), words(&(said.tick)(&state.host), theme)];
    // every host but the app itself is the terminal Atrium was started in
    if state.host != "Atrium" {
        lines.push(words(said.all_programs, theme));
    }
    lines.push(acts);
    lines
}

fn step(session: &str, state: &ComputerState, at: usize, step: SetupStep, current: Option<StepId>, theme: &Theme) -> El {
    let said = &t().computer.guide;
    let c = &theme.colors;
    let (key, name) = match step.id {
        StepId::Install => ("install", said.steps.install),
        StepId::Screen => ("screen", said.steps.screen),
        StepId::Accessibility => ("accessibility", said.steps.accessibility),
    };
    let (status, ink, edge) = match step.status {
        StepStatus::Todo => (said.status.todo, c.text_muted, c.line),
        StepStatus::Doing => (said.status.doing, c.text, c.accent),
        StepStatus::Done => (said.status.done, c.reply, c.line),
    };
    let number = match step.status {
        StepStatus::Done => icons::sized(icons::check(), sizes::ICON_SM).color(ink),
        _ => digits(text((at + 1).to_string()).font(sizes::SMALL).color(ink)),
    };
    let number = row().size(24.0, 24.0).items_center().justify_center().radius(12.0).border(1.0, edge).a11y_hidden().child(number);
    let title = text(name).font(sizes::STRONG).color(if step.status == StepStatus::Todo { c.text_muted } else { c.text }).wrap().role("heading");
    let head = row()
        .w_full()
        .gap(sizes::SPACE_3)
        .items_center()
        .child(number)
        .child(row().grow(1.0).min_w(0.0).child(title))
        .child(text(status).font(sizes::SMALL).color(c.text_muted).nowrap());
    let current = current == Some(step.id);
    let body = step.open.then(|| {
        let failure = state.failure.as_ref().filter(|_| current).map(|failure| text(failure.clone()).font(sizes::BODY).color(c.error).wrap_anywhere().w_full().role("alert"));
        let lines = if step.id == StepId::Install { install(session, state, theme) } else { permission(session, state, step.id, current, theme) };
        col().w_full().pl(24.0 + sizes::SPACE_3).pt(sizes::SPACE_2).gap(sizes::SPACE_2).children(failure).children(lines)
    });
    col().key(key).w_full().py(sizes::SPACE_3).border_sides([sizes::BORDER, 0.0, 0.0, 0.0], c.border).role("listitem").child(head).children(body)
}

pub(super) fn guide(app: &Atrium, session: &str, state: &ComputerState, cx: &mut Cx<Atrium>) -> El {
    let (theme, said) = (&app.look.theme, &t().computer.guide);
    let c = &theme.colors;
    let steps = setup_steps(state);
    let current = steps.iter().find(|step| step.status != StepStatus::Done).map(|step| step.id);
    let title = text(said.title).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(sizes::TEXT_MD * sizes::LEADING)).color(c.text).role("heading");
    let list = col().w_full().role("list").children(steps.into_iter().enumerate().map(|(at, one)| step(session, state, at, one, current, theme)));
    let restart = (!state.missing.contains(&ComputerMissing::Install)).then(|| {
        let words = if state.host == "Atrium" { said.restart_app } else { said.restart_terminal };
        text(words).font(sizes::SMALL).color(c.text_muted).wrap().w_full()
    });
    let spot: Spot = (cx.window_key().map(str::to_owned), session.to_owned());
    let left = spot.clone();
    let body = col().key("computer-guide").w_full().max_w(544.0).padding(sizes::SPACE_4).gap(sizes::SPACE_3).child(title).child(list).children(restart);
    body.on_mount(move |app: &mut Atrium, tx: &mut Tx| {
        app.computer.guides.insert(spot.clone(), Instant::now());
        tx.wake_after(CHECK);
    })
    .on_unmount(move |app: &mut Atrium, _: &mut Tx| {
        app.computer.guides.remove(&left);
    })
}
