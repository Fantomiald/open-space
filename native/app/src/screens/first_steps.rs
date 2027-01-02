//! What is left to set up, at the foot of the list of sessions (`src/command/FirstSteps.tsx`): each step is checked by
//! what there is, not by a click, and a card says more of the one pointed at.

use std::time::Duration;

use rune::{Align, Cursor, Cx, El, LiveRegion, Shadow, Side, TextStyle, Transition, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::ClientMessage;
use snowkite_core::state::accounts::setup::{SetupState, setup_agents};
use snowkite_core::state::desk::{AddonsPage, NewSessionDraft, SettingsSection};
use snowkite_core::state::first_steps::{FirstStep, KEY, Kept, Shown};
use snowkite_core::state::store::Connection;
use snowkite_core::state::tools::{github_state, shown_tools};
use snowkite_core::state::{Change, desk::Click};
use snowkite_core::words::t;

use crate::kit::{digits, icon_button, ring};
use crate::screens::decoration::ground::Halo;
use crate::screens::shared::marks::{can, is_limited};
use crate::theme::{Theme, sizes};
use crate::{MAIN, Place, Snowkite, icons};

/// How long its last words stay, in seconds.
const OVER: f64 = 4.0;
/// A window less high shows its title alone, until it is pressed.
const LOW: f32 = 700.0;
const STEP: f32 = 30.0;
const CARD: f32 = 296.0;
const PICTURE: f32 = 140.0;
const TILE: f32 = 44.0;
const NAME: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(20.0);

#[derive(Default)]
pub struct FirstSteps {
    /// something changed since the steps were looked at
    stale: bool,
    /// the server was asked which tools there are
    asked: bool,
    /// shown again by the menu of the list: it stays, even with nothing left
    by_hand: bool,
    unfolded: bool,
    pointed: Option<FirstStep>,
    /// when its last words go, on the window's clock
    ends: Option<f64>,
}

pub(super) fn kept(app: &Snowkite) -> Option<Kept> {
    Kept::read(app.state.desk.kept(KEY))
}

fn save(app: &mut Snowkite, kept: &Kept, tx: &mut Tx) {
    app.act(tx, |desk| desk.keep(KEY, kept.value()));
}

/// Whether it may show: where it can be remembered that it was closed, or when asked for.
fn wanted(app: &Snowkite) -> bool {
    let store = &app.state.store;
    (app.memory.is_some() || app.first_steps.by_hand) && app.part.is_none() && store.preferences().is_some() && store.onboarded() && !kept(app).is_some_and(|kept| kept.closed)
}

/// What can be done from here, and what of it already is; none until the server has said all of it.
fn facts(app: &Snowkite) -> Option<(Vec<FirstStep>, Vec<FirstStep>)> {
    let store = &app.state.store;
    let preferences = store.preferences()?;
    let reads = can(store, "tools", None);
    if store.connection() != Connection::Live || (reads && app.state.tools.state().is_none()) {
        return None;
    }
    let here = store.home(None);
    let agents = setup_agents(here.claude.as_ref(), app.state.accounts.claude(), &here.worker_status, preferences);
    let account = app.state.accounts.accounts().iter().any(|account| !account.id.is_empty() && !account.expired);
    let tools = shown_tools(app.state.tools.state(), &github_state(app.state.tools.forges(), preferences)).0;
    let all = [
        (FirstStep::Agent, !is_limited(store), account || agents.iter().any(|agent| agent.state == SetupState::Ready)),
        (FirstStep::Folder, can(store, "create", None), !store.sessions().is_empty()),
        (FirstStep::Tool, reads, !tools.is_empty()),
        (FirstStep::Pipeline, can(store, "launchTeam", None), !app.state.teams.pipelines().runs.is_empty()),
        (FirstStep::Automation, can(store, "saveTrigger", None), !app.state.teams.automations().triggers.is_empty()),
        (FirstStep::Phone, store.scope().is_none(), app.links.linked() > 0),
    ];
    let offered = || all.iter().filter(|step| step.1);
    Some((offered().map(|step| step.0).collect(), offered().filter(|step| step.2).map(|step| step.0).collect()))
}

fn shown(app: &Snowkite) -> Option<Shown> {
    let offered = facts(app).filter(|_| wanted(app))?.0;
    kept(app)?.shown(&offered)
}

fn close(app: &mut Snowkite, tx: &mut Tx) {
    let done = kept(app).unwrap_or_default().done;
    app.first_steps = FirstSteps { asked: app.first_steps.asked, ..FirstSteps::default() };
    save(app, &Kept { done, closed: true }, tx);
}

/// Shows it again, whatever is left.
pub fn open(app: &mut Snowkite, tx: &mut Tx) {
    let done = kept(app).unwrap_or_default().done;
    (app.first_steps.by_hand, app.first_steps.unfolded, app.first_steps.stale) = (true, true, true);
    save(app, &Kept { done, closed: false }, tx);
    tx.wake_after(Duration::ZERO);
}

fn go(app: &mut Snowkite, step: FirstStep, tx: &mut Tx) {
    app.first_steps.pointed = None;
    app.act(tx, |desk: &mut Click| match step {
        FirstStep::Agent => desk.open_settings(true, Some(SettingsSection::Accounts), None),
        FirstStep::Folder => desk.open_new_session(Some(NewSessionDraft::default())),
        FirstStep::Tool => desk.open_addons(Some(AddonsPage::Tools)),
        FirstStep::Pipeline => desk.open_teams(true, None),
        FirstStep::Automation => desk.open_automata(true, None, None, false),
        FirstStep::Phone => desk.open_settings(true, Some(SettingsSection::Devices), None),
    });
}

fn words(step: FirstStep) -> [&'static str; 2] {
    let steps = &t().tour.first.steps;
    match step {
        FirstStep::Agent => [steps.agent.title, steps.agent.text],
        FirstStep::Folder => [steps.folder.title, steps.folder.text],
        FirstStep::Tool => [steps.tool.title, steps.tool.text],
        FirstStep::Pipeline => [steps.pipeline.title, steps.pipeline.text],
        FirstStep::Automation => [steps.automation.title, steps.automation.text],
        FirstStep::Phone => [steps.phone.title, steps.phone.text],
    }
}

fn icon(step: FirstStep) -> El {
    match step {
        FirstStep::Agent => icons::agent(),
        FirstStep::Folder => icons::folder(),
        FirstStep::Tool => icons::tools(),
        FirstStep::Pipeline => icons::pipeline(),
        FirstStep::Automation => icons::automaton(),
        FirstStep::Phone => icons::phone(),
    }
}

impl Place for FirstSteps {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let step = app.first_steps.pointed?;
        let ui = app.state.desk.ui();
        if cx.window_key().is_some_and(|key| key != MAIN) || ui.settings_open || ui.sessions_covered() || ui.list_hidden {
            return None;
        }
        let at = cx.window_layout(&key_of(step))?;
        Some(card(app, step, at, cx))
    }

    fn changed(app: &mut Snowkite, change: &Change, _: &mut Tx) {
        app.first_steps.stale = true;
        if matches!(change, Change::Store(snowkite_core::state::store::Change::Server)) {
            app.first_steps.asked = false;
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        if tx.window_key().is_some_and(|key| key != MAIN) {
            return false;
        }
        if let Some(ends) = app.first_steps.ends {
            if now >= ends {
                close(app, tx);
                return true;
            }
            tx.wake_after(Duration::from_secs_f64(ends - now));
        }
        if !std::mem::take(&mut app.first_steps.stale) || !wanted(app) {
            return false;
        }
        let store = &app.state.store;
        if !app.first_steps.asked && store.connection() == Connection::Live && can(store, "tools", None) {
            app.first_steps.asked = true;
            app.act(tx, |desk| desk.send(&ClientMessage::Tools { again: false, list: true }));
        }
        let Some((offered, done)) = facts(app) else { return false };
        let before = kept(app);
        let after = Kept::follow(before.as_ref(), &offered, &done);
        if before.as_ref() != Some(&after) {
            save(app, &after, tx);
        }
        let over = after.shown(&offered).is_some_and(|shown| shown.over) && !app.first_steps.by_hand;
        if over && app.first_steps.ends.is_none() {
            app.first_steps.ends = Some(now + OVER);
            tx.wake_after(Duration::from_secs_f64(OVER));
        }
        true
    }
}

fn key_of(step: FirstStep) -> String {
    format!("first-step-{}", step.as_str())
}

fn check(c: &crate::theme::Colors) -> El {
    el().size(14.0, 14.0).shrink_by(0.0).center().radius(7.0).fill(c.reply).child(icons::sized(icons::check(), 10.0).color(c.floor))
}

/// Under all there is in the list, which ends over it.
pub fn view(app: &Snowkite, cx: &Cx<Snowkite>) -> Option<El> {
    let Shown { steps, over } = shown(app)?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().tour.first;
    let low = cx.window_size().1 <= LOW;
    let folded = low && !app.first_steps.unfolded;
    let done = steps.iter().filter(|step| step.1).count();

    let count = digits(text((words.count)(done as f64, steps.len() as f64)).font(sizes::SMALL).color(c.text_muted)).nowrap();
    let title = row().grow(1.0).min_w(0.0).px(8.0).h(sizes::HEIGHT_SMALL).gap(8.0).items_center().radius(sizes::RADIUS_SM);
    let title = title.child(text(words.title).font(NAME).color(c.text).truncate()).child(count);
    let title = if low {
        let fold = headless::Button::new(ring(title.key("first-steps-fold").cursor(Cursor::Pointer), theme)).label(words.title).expanded(!folded);
        fold.on_press(move |app: &mut Snowkite, _: &mut Tx| app.first_steps.unfolded = folded).build()
    } else {
        title
    };
    let hide = icon_button("first-steps-close", words.hide, icons::close()).small().on_press(close).build(theme);
    let head = row().w_full().items_center().child(title).child(hide);

    let inside = if over && !app.first_steps.by_hand {
        let said = text(words.over).font(sizes::BODY).color(c.text).wrap();
        vec![row().w_full().min_h(STEP).px(8.0).gap(9.0).items_center().role("status").live_region(LiveRegion::Polite).child(check(c)).child(said)]
    } else if folded {
        vec![]
    } else {
        steps.into_iter().map(|(step, done)| line(step, done, theme)).collect()
    };
    let card = col().key("first-steps").w_full().padding(5.0).radius(sizes::RADIUS_MD).fill(c.tint_1).border(1.0, c.tint_2).role("region").label(words.title);
    Some(col().w_full().shrink_by(0.0).px(8.0).pb(8.0).pt(4.0).child(card.child(head).children(inside)))
}

fn line(step: FirstStep, done: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let [title, said] = words(step);
    let line = row().key(key_of(step)).w_full().h(STEP).px(8.0).gap(9.0).items_center().radius(sizes::RADIUS_SM);
    if done {
        let name = text(title).font(sizes::BODY).color(c.text_faint).truncate().strike(0, title.len(), None).a11y_hidden();
        return line.role("listitem").label(format!("{title}, {}", t().tour.first.done)).child(check(c)).child(name);
    }
    let circle = el().size(14.0, 14.0).shrink_by(0.0).radius(7.0).border(1.5, c.text_faint);
    let name = text(title).font(sizes::BODY).color(c.text_secondary).group_color(c.text).truncate().grow(1.0).min_w(0.0).a11y_hidden();
    let arrow = icons::sized(icons::chevron_right(), sizes::ICON_SM).color(c.text.alpha(0.0)).group_color(c.text);
    let line = line.hover_group().hover_fill(c.tint_2).focus_ring(2.0, -2.0, c.focus).cursor(Cursor::Pointer).child(circle).child(name).child(arrow);
    let line = line.on_hover_change(move |app: &mut Snowkite, on, _: &mut Tx| {
        if on {
            app.first_steps.pointed = Some(step);
        } else {
            app.first_steps.pointed.take_if(|pointed| *pointed == step);
        }
    });
    headless::Button::new(line).label(title).description(said).on_press(move |app: &mut Snowkite, tx: &mut Tx| go(app, step, tx)).build()
}

/// What a step leads to, beside its line.
fn card(app: &Snowkite, step: FirstStep, at: [f32; 4], cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let [title, said] = words(step);
    let tile = el().size(TILE, TILE).center().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, c.line).child(icons::sized(icon(step), sizes::ICON_MD).color(c.text));
    let picture = Halo::new("first-step-card", TILE, true).side(PICTURE + 60.0).build(app, tile, cx);
    let picture = row().w_full().h(PICTURE).center().radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD).fill(c.floor).child(picture.shrink_by(0.0));
    let shadow = |y: f32, blur: f32, color| Shadow { x: 0.0, y, blur, spread: 0.0, color, inset: false };
    let whole = col().key("first-step-card").w(CARD).padding(6.0).pb(14.0).gap(2.0).radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line);
    let whole = whole.box_shadow(shadow(16.0, 40.0, c.shade_3)).box_shadow(shadow(2.0, 6.0, c.shade_2)).child(picture);
    let whole = whole.child(text(title).font(sizes::STRONG).color(c.text).px(8.0).pt(8.0)).child(text(said).font(sizes::SMALL).color(c.text_muted).wrap().px(8.0));
    let placed = whole.inert().a11y_hidden().anchored_rect(at, Side::Right, Align::Center, 16.0).anchored_flip(false).anchored_margin(12.0).anchored_round();
    placed.transition(Transition::opacity())
}
