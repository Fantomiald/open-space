//! What the computer still needs before an agent can act. macOS is asked nothing but by a click.
//! `src/command/ComputerGuide.tsx`.

use std::time::{Duration, Instant};

use rune::{Cx, El, LiveRegion, Span, Tx, col, rich, row, text};
use snowkite_core::protocol::{ComputerCommand, ComputerPhase, ComputerState};
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::computer::{SetupStep, StepId, StepStatus, setup_steps, waits_for_permission};
use snowkite_core::words::t;

use serde_json::json;

use super::{Spot, command, state_of};
use crate::kit::Tone;
use crate::kit::sheet::{self, Reached};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// macOS tells nobody that a permission was given in its settings: it is looked for this often.
const CHECK: Duration = Duration::from_secs(2);
const DRIVER_PAGE: &str = "https://github.com/trycua/cua";

/// Looks for the permission the guides of this window wait for, while they can be seen.
pub(super) fn look(app: &mut Snowkite, tx: &mut Tx) {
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
        .child(icons::sized(icons::external_link(), sizes::ICON_XS).color(c.text_secondary));
    let act = if state.phase == ComputerPhase::Installing {
        let icon = icons::sized(icons::starting(), sizes::ICON_SM).color(c.text_secondary);
        noted(icon, words(said.installing, theme).role("status").live_region(LiveRegion::Polite))
    } else {
        command("computer", session, ComputerCommand::Install, if state.failure.is_some() { said.retry } else { said.install }).tone(Tone::Primary).build(theme)
    };
    vec![words(said.driver, theme), link, act]
}

/// Words with an icon at their first line.
fn noted(icon: El, words: El) -> El {
    row().w_full().gap(sizes::SPACE_2).items_start().child(row().pt(2.0).shrink_by(0.0).child(icon)).child(row().grow(1.0).min_w(0.0).child(words))
}

fn permission(session: &str, state: &ComputerState, id: StepId, theme: &Theme) -> Vec<El> {
    let said = &t().computer.guide;
    let c = &theme.colors;
    let (why, ask, open) = if id == StepId::Screen {
        (said.why.screen, ComputerCommand::AskScreen, ComputerCommand::OpenScreen)
    } else {
        (said.why.accessibility, ComputerCommand::AskAccessibility, ComputerCommand::OpenAccessibility)
    };
    let retry = state.failure.is_some().then(|| command("computer", session, ComputerCommand::Check, said.retry).build(theme));
    let acts = row().w_full().flex_wrap().gap(sizes::SPACE_2).child(command("computer", session, ask, said.ask).tone(Tone::Primary).build(theme));
    let acts = acts.child(command("computer", session, open, said.open).build(theme)).children(retry);
    // every host but the app itself is the terminal Snowkite was started in
    let (spread, restart) = if state.host == "Snowkite" { (said.all_sessions, said.restart_app) } else { (said.all_programs, said.restart_terminal) };
    let small = |said: &str, color| text(said.to_owned()).font(sizes::SMALL).color(color).wrap().w_full();
    let spread = noted(icons::sized(icons::alert(), sizes::ICON_SM).color(c.permission), small(spread, c.text_secondary));
    vec![
        words(&format!("{why} {}", (said.tick)(&state.host)), theme),
        acts,
        spread.pt(sizes::SPACE_3).border_sides([sizes::BORDER, 0.0, 0.0, 0.0], c.tint_2),
        small(restart, c.text_muted),
    ]
}

fn step(session: &str, state: &ComputerState, at: usize, step: SetupStep, last: bool, theme: &Theme) -> El {
    let said = &t().computer.guide;
    let c = &theme.colors;
    let (key, name) = match step.id {
        StepId::Install => ("install", said.steps.install),
        StepId::Screen => ("screen", said.steps.screen),
        StepId::Accessibility => ("accessibility", said.steps.accessibility),
    };
    let status = match step.status {
        StepStatus::Todo => said.status.todo,
        StepStatus::Doing => said.status.doing,
        StepStatus::Done => said.status.done,
    };
    let failure = state.failure.as_ref().filter(|_| step.open).map(|failure| text(failure.clone()).font(sizes::BODY).color(c.error).wrap_anywhere().w_full().role("alert"));
    let lines = match step.id {
        _ if !step.open => vec![],
        StepId::Install => install(session, state, theme),
        _ => permission(session, state, step.id, theme),
    };
    let reached = if step.status == StepStatus::Done {
        Reached::Done
    } else if step.open {
        Reached::Now
    } else {
        Reached::Later
    };
    // how far it is, for who does not see the number
    sheet::step(at + 1, name, reached, last, failure.into_iter().chain(lines), theme).key(key).label(format!("{name} {status}"))
}

pub(super) fn guide(app: &Snowkite, session: &str, state: &ComputerState, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let steps = setup_steps(state);
    let last = steps.len() - 1;
    let list = col().w_full().role("list").children(steps.into_iter().enumerate().map(|(at, one)| step(session, state, at, one, at == last, theme)));
    let spot: Spot = (cx.window_key().map(str::to_owned), session.to_owned());
    let left = spot.clone();
    let body = col().key("computer-guide").w_full().max_w(480.0).px(sizes::SPACE_4).py(20.0).child(list);
    body.on_mount(move |app: &mut Snowkite, tx: &mut Tx| {
        app.computer.guides.insert(spot.clone(), Instant::now());
        tx.wake_after(CHECK);
    })
    .on_unmount(move |app: &mut Snowkite, _: &mut Tx| {
        app.computer.guides.remove(&left);
    })
}
