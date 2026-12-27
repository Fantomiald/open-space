//! The app of a session's folder on its device (`src/command/SimulatorApp.tsx`): its bar, why it does not run
//! (`trouble`), its log (`log`), the apps installed (`installed`), and one dropped on the screen (`dropped`).

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::PathBuf;

use rune::{Cursor, Curve, Cx, Easing, El, LiveRegion, Tx, el, row, text};
use rune_kit::{Placement, headless};
use snowkite_core::protocol::{AppConfiguration, AppKind, AppPhase, AppStep, ClientMessage, Metro, SessionState, SimulatorApp as Launched, SimulatorAppAction, SimulatorPhase};
use snowkite_core::rules::simulator_app::{launch_progress, launch_steps, reloads_code};
use snowkite_core::state::rewind;
use snowkite_core::state::simulator::app::{Shown, chosen, round_left};
use snowkite_core::state::store::Connection;
use snowkite_core::words::t;

use crate::icons::fibre::fibre_line;
use crate::kit::frames::view_bar;
use crate::kit::{Button, Tone, digits, icon_button};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::shared::marks::can;
use crate::theme::sizes;
use crate::{Place, Snowkite, icons};

mod dropped;
mod installed;
mod log;
#[cfg(test)]
mod tests;
mod trouble;

pub use dropped::drop_target;
pub use installed::{installed, show_installed};
pub use log::log;
pub use trouble::trouble;

/// What is open of each session's app, by the session's id, and the apps on their way to a device, by its own.
#[derive(Default)]
pub struct SimulatorApp {
    /// the panels on screen; one that leaves it forgets
    open: BTreeMap<String, Open>,
    sending: BTreeMap<String, dropped::Sending>,
    /// what may be an app is dragged over a window
    dragging: bool,
    /// the device something is dragged over that may be an app
    over: Option<String>,
}

#[derive(Default)]
struct Open {
    /// this connection was asked for the app of the folder
    looked: bool,
    log: Option<log::Log>,
    /// the last launch went wrong
    wrong: bool,
    installed: Option<installed::List>,
    /// the launch whose errors were closed, by its start, and the one whose output shows whole
    closed: Option<f64>,
    whole: Option<f64>,
    shown: Cell<Shown>,
}

impl SimulatorApp {
    /// These files are dragged over a window; none once they no longer are.
    pub fn files_over(&mut self, files: &[PathBuf]) {
        self.dragging = dropped::holds_app(files);
    }
}

impl Place for SimulatorApp {
    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        keep_keyboard(app, tx);
        // one sheet at a time: the elements or the notification took the place of the log
        for (session, open) in &mut app.simulator_app.open {
            open.log.take_if(|_| app.simulator_eyes.sheets.contains_key(session));
        }
        dropped::poll(app, tx)
    }
}

/// The app stopped: the button that stopped it is about to go, and the keyboard goes to the one that runs it again.
fn keep_keyboard(app: &Snowkite, tx: &mut Tx) {
    let Some(session) = tx.focused().and_then(|key| key.strip_prefix(STOP)) else { return };
    if app.state.simulators.apps.of(session).is_some_and(|launched| launched.phase != AppPhase::Running) {
        tx.focus(run_key(session), tx.by_keys());
    }
}

fn act(app: &mut Snowkite, id: &str, action: SimulatorAppAction, tx: &mut Tx) {
    let message = ClientMessage::SimulatorApp { session_id: id.to_owned(), action };
    // one that cannot leave says so by itself
    app.act(tx, |desk| desk.send(&message));
}

fn open_of<'a>(app: &'a mut Snowkite, session: &str) -> &'a mut Open {
    app.simulator_app.open.entry(session.to_owned()).or_default()
}

/// The app shown: one of the folder is chosen, and this window may launch it.
fn shown<'a>(app: &'a Snowkite, session: &str) -> Option<&'a Launched> {
    let here = app.state.simulators.apps.of(session).filter(|_| can(&app.state.store, "simulatorApp", None))?;
    chosen(here).map(|_| here)
}

fn is_android(app: &Snowkite, id: &str) -> bool {
    app.state.simulators.all().get(id).is_some_and(|simulator| simulator.platform.is_some())
}

/// The panel of `session` is on screen, or something changed under it: the app of its folder is looked for each time it
/// opens and each time the server is back. `id`: the device shown.
pub fn follow(app: &mut Snowkite, session: &str, id: &str, tx: &mut Tx) {
    let live = app.state.store.connection() == Connection::Live;
    let runs = app.state.sessions().iter().any(|each| each.id == session && !each.untrusted && !each.resting && each.state != SessionState::Closed);
    let looks = live && runs && can(&app.state.store, "simulatorApp", None);
    if std::mem::replace(&mut open_of(app, session).looked, looks) != looks && looks {
        act(app, session, SimulatorAppAction::Look, tx);
        act(app, session, SimulatorAppAction::ReadLog, tx);
    }
    let wrong = trouble::is_there(app, session);
    if !std::mem::replace(&mut open_of(app, session).wrong, wrong) && wrong {
        // its errors are seen, whatever sheet was open
        app.simulator_eyes.sheets.remove(session);
    }
    log::follow(app, session);
    installed::follow(app, session, id, live, tx);
}

/// The panel of `session` left the screen.
pub fn leave(app: &mut Snowkite, session: &str) {
    app.simulator_app.open.remove(session);
}

/// Adds words to what is typed in the message box of `draft`, for the user to read and send (`fillDraft`).
fn fill(app: &mut Snowkite, draft: &str, words: &str, tx: &mut Tx) {
    let typed = app.state.store.drafts().read(draft).trim_end();
    let next = if typed.is_empty() { words.to_owned() } else { format!("{typed}\n\n{words}") };
    let written = app.state.write_draft(draft, &next);
    app.apply(written, tx);
    // its field reads it again
    let ((), effects) = app.state.edit(|_, effects| effects.changed(rewind::Change::Field(draft.to_owned())));
    app.apply(effects, tx);
}

const STOP: &str = "simulator-app-stop-";

/// The button that launches, stops the launch or runs again: one key, so that it keeps the keyboard from one to the next.
fn run_key(session: &str) -> String {
    format!("simulator-app-run-{session}")
}

fn status_key(session: &str) -> String {
    format!("simulator-app-status-{session}")
}

fn log_key(session: &str) -> String {
    format!("simulator-app-log-{session}")
}

fn apps_key(session: &str) -> String {
    format!("simulator-app-installed-{session}")
}

fn elapsed(ms: f64) -> String {
    (t().session.simulator.app.elapsed)((ms / 1000.0).round())
}

fn title_of(launched: &Launched) -> &'static str {
    let words = &t().session.simulator.app;
    if launched.phase == AppPhase::Crashed {
        return words.crashed_title;
    }
    launched.failure.as_ref().and_then(|failure| words.failed_title.get(failure.as_str())).unwrap_or(words.failed_title.tool)
}

/// What a screen reader is told of it as it changes.
fn heard(launched: &Launched) -> String {
    let words = &t().session.simulator.app;
    match &launched.phase {
        AppPhase::Launching => words.steps.get(launched.step.clone().unwrap_or_default().as_str()).unwrap_or_default().to_owned(),
        AppPhase::Failed => title_of(launched).to_owned(),
        AppPhase::Idle => format!("{} · {}", words.phases.idle, words.may_run),
        phase => words.phases.get(phase.as_str()).unwrap_or_default().to_owned(),
    }
}

/// How much room the bar has: under each width it says less.
fn width_of(session: &str, cx: &Cx<Snowkite>) -> f32 {
    cx.layout_size(&format!("simulator-{session}")).map_or(f32::MAX, |[width, _]| width)
}

const WIDE: f32 = 544.0;
const MIDDLE: f32 = 480.0;
const NARROW: f32 = 416.0;

/// Over the picture: which app, what it is doing, and its buttons. Drawn without a device too, for the launch that starts
/// one; none when the folder has no app. `id`: the device shown.
pub fn bar(app: &Snowkite, session: &str, id: &str, cx: &mut Cx<Snowkite>) -> Option<El> {
    let launched = shown(app, session)?;
    let (theme, words) = (&app.look.theme, &t().session.simulator.app);
    let c = &theme.colors;
    let width = width_of(session, cx);
    let launching = launched.phase == AppPhase::Launching;
    let android = is_android(app, session);
    if launching {
        // until the next second is told
        let spent = (cx.unix_ms() as f64 - launched.since).max(0.0);
        cx.wake_at_unix((launched.since + ((spent / 1000.0).floor() + 1.0) * 1000.0) as i64);
    }
    let told = el().key(format!("simulator-app-heard-{session}")).size(0.0, 0.0).role("status").label(heard(launched)).live_region(LiveRegion::Polite);
    let status = if launching { under_way(app, launched, android, width, cx) } else { status(app, session, launched, width) };
    let live = app.state.simulators.all().get(id).is_some_and(|simulator| simulator.phase == SimulatorPhase::Live);
    let rule = el().size(1.0, 16.0).mx(4.0).fill(c.tint_3);
    let mut tools = row().shrink_by(0.0).gap(2.0).items_center().children(buttons(app, session, launched, width)).child(rule);
    if live {
        let (of, on) = (session.to_owned(), id.to_owned());
        let apps = icon_button(apps_key(session), words.apps, icons::tidy()).small();
        tools = tools.child(apps.on_press(move |app: &mut Snowkite, tx: &mut Tx| show_installed(app, &of, Some(&on), tx)).build(theme));
    }
    let logged = log::is_shown(app, session);
    let of = session.to_owned();
    let journal = icon_button(log_key(session), if logged { words.close_log } else { words.open_log }, icons::logs()).small().pressed(logged);
    tools = tools.child(journal.on_press(move |app: &mut Snowkite, tx: &mut Tx| log::toggle(app, &of, tx)).build(theme));
    let body = view_bar([told, picked(app, session, launched), row().grow(1.0).min_w(0.0).child(status), tools], theme);
    Some(body.children(launching.then(|| progress(app, session, launched, width, cx))))
}

/// The buttons of what it is doing.
fn buttons(app: &Snowkite, session: &str, launched: &Launched, width: f32) -> Vec<El> {
    let (theme, words) = (&app.look.theme, &t().session.simulator.app);
    let button = |name: &str, help: &str, icon: El, tone: Tone, action: SimulatorAppAction| {
        let of = session.to_owned();
        let button = if width <= NARROW { icon_button(run_key(session), name, icon) } else { Button::new(run_key(session), name).icon(icon) };
        button.help(help).tone(tone).on_press(move |app: &mut Snowkite, tx: &mut Tx| act(app, &of, action.clone(), tx)).build(theme)
    };
    match launched.phase {
        AppPhase::Launching => vec![button(words.stop, words.hints.stop, icons::square_stop(), Tone::Secondary, SimulatorAppAction::Stop)],
        AppPhase::Running => {
            let reloads = !launched.outdated && reloads_code(chosen(launched), &launched.configuration);
            let (name, help) = if reloads { (words.reload, words.hints.reload) } else { (words.again, words.hints.again) };
            let of = session.to_owned();
            let stop = icon_button(format!("{STOP}{session}"), words.stop_app, icons::square_stop()).small();
            let stop = stop.on_press(move |app: &mut Snowkite, tx: &mut Tx| act(app, &of, SimulatorAppAction::Stop, tx)).build(theme);
            vec![button(name, help, icons::refresh(), Tone::Secondary, SimulatorAppAction::Reload), stop]
        }
        AppPhase::Crashed | AppPhase::Failed => vec![button(words.again, words.hints.again, icons::refresh(), Tone::Secondary, SimulatorAppAction::Launch)],
        _ => vec![button(words.launch_short, words.hints.launch, icons::play(), Tone::Primary, SimulatorAppAction::Launch)],
    }
}

/// What it is doing, launches apart: running or not, or what went wrong, which opens the errors.
fn status(app: &Snowkite, session: &str, launched: &Launched, width: f32) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator.app);
    let c = &theme.colors;
    let line = || row().h(sizes::HEIGHT).min_w(0.0).shrink().px(4.0).gap(6.0).items_center().radius(sizes::RADIUS_SM);
    if matches!(launched.phase, AppPhase::Failed | AppPhase::Crashed) {
        let label = match launched.errors.len() {
            _ if launched.phase == AppPhase::Crashed => words.phases.crashed.to_owned(),
            0 => words.failed.to_owned(),
            count => (words.errors)(count as f64),
        };
        let after = (launched.phase == AppPhase::Failed).then(|| (words.after)(&elapsed(launched.took)));
        let shows = trouble::is_shown(app, session);
        let name = after.iter().fold(label.clone(), |name, after| format!("{name} {after}"));
        let after = after.filter(|_| width > NARROW).map(|after| digits(text(after).font(sizes::SMALL)).color(c.text_muted).truncate().shrink());
        let body = line().key(status_key(session)).hover_fill(c.tint_2).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
        let body = body.help(if shows { words.hide_errors } else { words.show_errors }).child(icons::sized(icons::alert(), sizes::ICON_SM).color(c.error));
        let body = body.child(text(label).font(sizes::SMALL).color(c.text).truncate().shrink()).children(after);
        let of = session.to_owned();
        return headless::Button::new(body).label(name).expanded(shows).on_press(move |app: &mut Snowkite, _: &mut Tx| trouble::toggle(app, &of)).build();
    }
    let on = launched.phase == AppPhase::Running;
    let led = el().size(6.0, 6.0).shrink_by(0.0).radius(3.0).fill(if on { c.text } else { c.tint_4 });
    let said = words.phases.get(launched.phase.as_str()).unwrap_or_default();
    let said = text(said).font(sizes::SMALL).color(if on { c.text } else { c.text_muted }).truncate().shrink();
    let may = (launched.phase == AppPhase::Idle && width > MIDDLE).then(|| text(format!("· {}", words.may_run)).font(sizes::SMALL).color(c.text_muted).truncate().shrink());
    let line = line().key(status_key(session)).child(led).child(said).children(may);
    if on { line } else { line.role("group").label(heard(launched)).help(words.only_from_here) }
}

/// The step under way and the time left, from a past launch like it; else the time spent and what is compiled so far.
fn under_way(app: &Snowkite, launched: &Launched, android: bool, width: f32, cx: &Cx<Snowkite>) -> El {
    let words = &t().session.simulator.app;
    let c = &app.look.theme.colors;
    let progress = launch_progress(launched.since, launched.usual.as_ref(), cx.unix_ms() as f64);
    let step = launched.step.clone().unwrap_or(AppStep::Device);
    let steps = launch_steps(chosen(launched), &launched.configuration, android);
    let about = progress.left.map(|left| (words.about)(round_left(left)));
    let built = launched.built.filter(|built| *built > 0).map(|built| (words.built)(built as f64, android));
    let place = steps.iter().position(|each| *each == step).map_or(0, |at| at + 1);
    let mut details = vec![(words.step_of)(words.steps.get(step.as_str()).unwrap_or_default(), place as f64, steps.len() as f64)];
    let spent = elapsed(progress.elapsed);
    details.push(match &launched.usual {
        Some(usual) => (words.usually)(&spent, &elapsed(usual.ms), progress.late),
        None => (words.no_estimate)(&spent),
    });
    details.extend(built.clone());
    details.extend((!launched.file.is_empty()).then(|| (words.compiling)(&launched.file)));
    let details = details.join(" · ");
    let time = match about {
        None => (words.since)(&spent),
        Some(about) if width <= MIDDLE => about,
        Some(about) => (words.left)(&about),
    };
    let small = |words: String| digits(text(words).font(sizes::SMALL)).color(c.text_muted);
    let built = built.filter(|_| progress.left.is_none() && step == AppStep::Compile && width > WIDE).map(|built| small(built).truncate().shrink());
    let icon = icons::sized(icons::starting(), sizes::ICON_SM).color(c.working);
    let short = words.short_steps.get(step.as_str()).unwrap_or_default();
    let said = format!("{short}, {time} · {details}");
    let name = text(short).font(sizes::SMALL).color(c.text).nowrap();
    let line = row().key("simulator-app-under-way").h(sizes::HEIGHT).min_w(0.0).shrink().px(4.0).gap(6.0).items_center().clip_x();
    line.role("group").label(said).help(details).child(icon).child(name).child(small(time).nowrap()).children(built)
}

/// Along the bottom of the bar: how far the launch is, the light running in what is done; across the whole bar while no
/// past launch tells.
fn progress(app: &Snowkite, session: &str, launched: &Launched, width: f32, cx: &Cx<Snowkite>) -> El {
    let c = &app.look.theme.colors;
    let reduced = cx.is_reduced_motion();
    let light = fibre_line(c.working.mix(c.text, 0.3), reduced);
    let along = |line: El| line.pin(Some(0.0), None, Some(0.0), Some(0.0));
    let share = app.simulator_app.open.get(session).and_then(|open| {
        let mut shown = open.shown.get();
        let share = shown.next(launched, cx.unix_ms() as f64);
        open.shown.set(shown);
        share
    });
    let Some(share) = share.map(|share| share as f32) else { return along(el().h(1.0).children(light)).inert() };
    // the whole of it slides in, so that it goes on evenly from one second to the next
    let hidden = if width == f32::MAX { 0.0 } else { width * (share - 1.0) };
    let done = el().w_full().h(2.0).fill(c.working).children(light).offset(hidden, 0.0);
    let done = if reduced { done } else { done.offset_motion(Curve::tween(1.0, Easing::LINEAR)).animated_changes() };
    let line = el().key(format!("simulator-app-progress-{session}")).h(2.0).clip_x().fill(c.tint_2).child(done);
    along(line.role("progressbar").label(t().session.simulator.app.progress).range_value(f64::from((share * 100.0).round()), 0.0, 100.0))
}

/// The app launched, and the way to another one.
fn picked(app: &Snowkite, session: &str, launched: &Launched) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator.app);
    let c = &theme.colors;
    let name = chosen(launched).map_or("", |app| app.name.as_str()).to_owned();
    let launching = launched.phase == AppPhase::Launching;
    let shown = text(name.clone()).key("words").font(sizes::LABEL).color(if launching { c.text_muted } else { c.text }).truncate().shrink();
    let body = row().h(sizes::HEIGHT).min_w(48.0).shrink_by(100_000.0).px(8.0).gap(6.0).items_center().radius(sizes::RADIUS_MD).focus_ring(2.0, -2.0, c.focus);
    let mut body = body.help(words.options).child(shown).child(icons::sized(icons::chevron_down(), sizes::ICON_SM).color(c.text_muted));
    if !launching {
        body = body.hover_fill(c.tint_2).cursor(Cursor::Pointer);
    }
    let button = headless::Button::new(body).label(format!("{name}. {}", words.options)).disabled(launching).build();
    let of = session.to_owned();
    menu_under(format!("simulator-app-options-{session}"), button, move |app| options(app, &of))
}

/// Which app of the folder is launched, how, and whether it is again once the session changed it.
fn options(app: &Snowkite, session: &str) -> MenuItems {
    let words = &t().session.simulator.app;
    let mut menu = MenuItems::new(words.options).placement(Placement::BottomStart).min_width(368.0).max_width(368.0);
    // nothing to launch any more: a menu without a row closes
    let Some(launched) = shown(app, session) else { return menu };
    let choice = |key: String, name: &str, note: &str, on: bool, app: Option<String>, configuration: Option<AppConfiguration>| {
        let of = session.to_owned();
        let item = Item::new(name).key(key).said(format!("{name}, {note}")).badge(note).radio(on).icon(if on { icons::check() } else { el() }).close_on_select(false);
        item.on_select(move |snowkite, tx| act(snowkite, &of, SimulatorAppAction::Choose { app: app.clone(), configuration: configuration.clone(), relaunch: None }, tx))
    };
    menu = menu.group_label(words.to_launch);
    for each in &launched.apps {
        let on = Some(&each.id) == launched.chosen.as_ref();
        let kind = words.kinds.get(each.kind.as_str()).unwrap_or_default();
        menu = menu.item(choice(format!("simulator-app-pick-{}", each.id), &each.name, kind, on, Some(each.id.clone()), None).help(each.id.clone()));
    }
    let native = chosen(launched).is_some_and(|app| matches!(app.kind, AppKind::Xcode | AppKind::Gradle));
    menu = menu.group_label(words.version);
    for (version, note) in [(AppConfiguration::Debug, if native { words.debug_xcode } else { words.debug }), (AppConfiguration::Release, words.release)] {
        let name = version.as_str().to_owned();
        menu = menu.item(choice(format!("simulator-app-version-{name}"), &name, note, version == launched.configuration, None, Some(version)));
    }
    let (of, relaunch) = (session.to_owned(), !launched.relaunch);
    let again = Item::new(words.relaunch).key("simulator-app-relaunch").description(words.relaunch_hint).checked(launched.relaunch).close_on_select(false);
    menu = menu.separator().item(again.on_select(move |app, tx| {
        act(app, &of, SimulatorAppAction::Choose { app: None, configuration: None, relaunch: Some(relaunch) }, tx);
    }));
    if launched.metro == Some(Metro::Theirs) {
        let hint = text(words.their_metro).font(sizes::SMALL).color(app.look.theme.colors.text_muted).wrap();
        menu = menu.custom(row().w_full().px(8.0).pb(8.0).child(hint));
    }
    menu
}
