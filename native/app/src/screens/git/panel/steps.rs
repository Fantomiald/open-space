//! The five steps one under the other, the light that joins those done while the autopilot is on, and its switch
//! (`src/command/GitSteps.tsx`).

use rune::{Color, Cursor, Cx, Easing, El, LoopSpec, Shadow, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{GitAction, PilotMode, PilotOption, PrAction};
use snowkite_core::rules::git::{DEFAULT_PILOT_OPTIONS, PILOT_OPTIONS};
use snowkite_core::state::git::places::Tone;
use snowkite_core::state::git::steps::{Flow, Step, last_actions, live_link};
use snowkite_core::state::thread::feed::action_name;
use snowkite_core::words::t;

use super::parts::{say_failure, tone_color};
use super::{On, act, act_pr};
use crate::icons::fibre::fibre;
use crate::kit::{Popover, digits, switch};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const MARK: f32 = 20.0;
/// How long the light that runs along the steps is, and how much of a run it takes before it rests.
const LIGHT: f32 = 88.0;
static RUN: [[f32; 2]; 6] = [[0.0, 0.0], [0.155, 0.1], [0.31, 0.5], [0.465, 0.9], [0.62, 1.0], [1.0, 1.0]];

/// A step: what is said beside its name, and what it holds while it is open.
pub(super) struct Drawn {
    pub step: Step,
    pub note: Option<String>,
    pub done: bool,
    pub reachable: bool,
    /// none while it is closed
    pub content: Option<El>,
}

pub(super) fn key_of(step: Step) -> &'static str {
    match step {
        Step::Changes => "changes",
        Step::Review => "review",
        Step::Pull => "pull",
        Step::Feedback => "feedback",
        Step::Merge => "merge",
    }
}

fn name_of(step: Step) -> &'static str {
    let words = &t().git.steps;
    match step {
        Step::Changes => words.changes,
        Step::Review => words.review,
        Step::Pull => words.pull,
        Step::Feedback => words.feedback,
        Step::Merge => words.merge,
    }
}

/// The colour of the light along the steps, none while the autopilot is off.
fn light_of(flow: &Flow, theme: &Theme) -> Option<Color> {
    let tone = if flow.driving || flow.tone == Tone::Idle { Tone::Work } else { flow.tone };
    flow.auto.then(|| tone_color(tone, theme))
}

/// A part of the line that joins the marks, `top` to `bottom` from the edges of its row.
fn line(top: f32, bottom: Option<f32>, height: Option<f32>, width: f32, ink: Color) -> El {
    let line = el().pin(Some((MARK - width) / 2.0), Some(top), None, bottom).w(width).fill(ink).inert().a11y_hidden();
    match height {
        Some(height) => line.h(height),
        None => line,
    }
}

fn mark(flow: &Flow, now: bool, done: bool, light: Option<Color>, theme: &Theme) -> El {
    let c = &theme.colors;
    let tone = if flow.tone == Tone::Idle { c.text } else { tone_color(flow.tone, theme) };
    let busy = now && flow.busy;
    let mut mark = row().size(MARK, MARK).mt(1.0).items_center().justify_center().radius(MARK / 2.0);
    let past = done && !now;
    mark = match light {
        Some(light) if past => mark.fill(c.canvas.mix(light, 0.16)).border(1.0, c.canvas.mix(light, 0.35)),
        Some(light) if now => {
            let glow = |blur: f32, spread: f32, share: f32| Shadow { x: 0.0, y: 0.0, blur, spread, color: light.alpha(share), inset: false };
            mark.fill(c.canvas).border(1.75, c.text.mix(light, 0.3)).box_shadow(glow(10.0, 1.0, 0.45)).box_shadow(glow(28.0, 4.0, 0.22))
        }
        _ if past => mark.fill(c.reply.alpha(0.14)),
        _ if now && !busy => mark.border(1.5, tone),
        _ => mark.border(1.5, c.line),
    };
    if done {
        let ink = light.filter(|_| past).map_or(c.reply, |light| c.text.mix(light, 0.4));
        return mark.child(icons::sized(icons::check(), sizes::ICON_XS).color(ink));
    }
    if !now {
        return mark;
    }
    if busy {
        let stops = [(0.0, c.working.alpha(0.0)), (0.5, c.working.alpha(0.0)), (0.7, c.working.alpha(0.4)), (0.88, c.working.mix(c.text, 0.4)), (0.94, c.working.alpha(0.0))];
        mark = mark.child(fibre(&stops, 1.5, MARK / 2.0, 1.6));
    }
    mark.child(el().size(8.0, 8.0).radius(4.0).fill(light.unwrap_or(tone)))
}

/// A wide halo behind the mark of the step under way, breathing while the autopilot drives.
fn halo(light: Color, driving: bool) -> El {
    let side = MARK + 2.0 * 110.0;
    let stops = [(0.0, light.alpha(0.13)), (0.45, light.alpha(0.05)), (1.0, light.alpha(0.0))];
    let halo = el().absolute(-110.0, 9.0 - 110.0).size(side, side).radial_gradient([0.5, 0.5], side / 2.0, stops).inert().a11y_hidden();
    if driving { halo.looping(LoopSpec::opacity(3.2, 0.0, 0.7, 1.0)) } else { halo }
}

/// The light that runs down to the step under way while the autopilot drives, over `height`.
fn running(height: f32, light: Color) -> El {
    let stops = [(0.0, light.alpha(0.0)), (0.55, light.alpha(0.55)), (0.88, light.mix(Color::WHITE, 0.55)), (1.0, Color::WHITE)];
    let beam = el().w(1.75).h(LIGHT).radius(1.0).linear_gradient(std::f32::consts::PI, stops);
    let beam = beam.looping(LoopSpec::slide(3.2, [0.0, -1.0], [0.0, height / LIGHT]).easing(Easing::Piecewise(&RUN)));
    el().absolute((MARK - 1.75) / 2.0, 6.0).w(1.75).h(height).clip_x().clip_y().child(beam).inert().a11y_hidden()
}

/// `status`: what is said of the work, over the steps. `panel`: the key of the panel, `open`: opens or closes a step.
pub(super) fn timeline(app: &Snowkite, on: &On, status: El, steps: Vec<Drawn>, cx: &Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let flow = &on.flow;
    let panel = super::panel(&on.session.id);
    let light = light_of(flow, theme);
    let current = steps.iter().position(|drawn| drawn.step == flow.step).unwrap_or_default();
    let last = steps.len().saturating_sub(1);
    let height = |key: &str| cx.layout_size_in(&panel, key).map_or(0.0, |[_, height]| height);
    let status = match light {
        Some(light) => {
            let fade = [(0.0, light.alpha(0.0)), (1.0, light.alpha(0.62))];
            let start = line(6.0, Some(0.0), None, 1.25, Color::TRANSPARENT).linear_gradient(std::f32::consts::PI, fade);
            row().key("git-status").w_full().child(start).child(status)
        }
        None => row().key("git-status").w_full().child(status),
    };
    let above = height("git-status") + steps[..current].iter().map(|drawn| height(&format!("git-row-{}", key_of(drawn.step)))).sum::<f32>();
    let mut all = col().key("git-steps").w_full().role("group").label(t().git.steps.label).child(status);
    if let Some(light) = light.filter(|_| flow.driving && above > 0.0 && !cx.is_reduced_motion()) {
        all = all.child(running(above + 18.0 - 6.0, light));
    }
    for (at, drawn) in steps.into_iter().enumerate() {
        let now = drawn.step == flow.step && !flow.over;
        let key = key_of(drawn.step);
        let mut whole = row().key(format!("git-row-{key}")).w_full().py(8.0).gap(sizes::SPACE_3).items_start();
        match light.map(|light| light.alpha(0.62)) {
            Some(light) if at < current => whole = whole.child(line(0.0, Some(0.0), None, 1.25, light)),
            Some(light) if at == current => whole = whole.child(line(0.0, None, Some(18.0), 1.25, light)),
            _ => {}
        }
        if at < last && (light.is_none() || at >= current) {
            whole = whole.child(line(30.0, Some(-6.0), None, 1.0, c.line));
        }
        if let Some(light) = light.filter(|_| now) {
            whole = whole.child(halo(light, flow.driving));
        }
        let (ink, weight) = if now {
            (c.text, sizes::SEMIBOLD)
        } else if drawn.done {
            (c.text_secondary, sizes::MEDIUM)
        } else {
            (c.text_muted, sizes::MEDIUM)
        };
        let name = name_of(drawn.step);
        let mut head = row().key(format!("git-step-{key}")).w_full().min_h(22.0).gap(sizes::SPACE_2).items_center().focus_ring(2.0, 2.0, c.focus).hover_group();
        let title = text(name).font(TextStyle::new(sizes::TEXT_SM, weight).lh(sizes::TEXT_SM * sizes::LEADING)).color(ink).truncate().grow(1.0).min_w(0.0);
        head = head.child(if drawn.reachable { title.group_color(c.text) } else { title });
        head = head.children(drawn.note.clone().map(|note| digits(text(note).font(sizes::SMALL).color(c.text_muted))));
        head = if drawn.reachable { head.cursor(Cursor::Pointer) } else { head.opacity(0.5) };
        let said = drawn.note.map_or(name.to_owned(), |note| format!("{name}, {note}"));
        let mut button = headless::Button::new(head).label(said).disabled(!drawn.reachable);
        if now {
            button = button.description(on.flow.status.words().0);
        }
        if drawn.reachable {
            let open = drawn.content.is_some();
            let (id, step, place) = (on.session.id.clone(), drawn.step, on.place.key.to_owned());
            let at = flow.step;
            button = button.expanded(open).on_press(move |app: &mut Snowkite, _: &mut Tx| {
                app.git_panel.steps.insert(id.clone(), super::Opened { place: place.clone(), at, step: (!open).then_some(step) });
            });
        }
        let content = drawn.content.map(|content| {
            let live = (now && flow.busy).then(|| live_log(app, on)).flatten();
            col().w_full().gap(sizes::SPACE_2).pt(sizes::SPACE_2).pb(sizes::SPACE_1).child(content).children(live)
        });
        whole = whole.child(mark(flow, now, drawn.done, light, theme)).child(col().grow(1.0).min_w(0.0).child(button.build()).children(content));
        all = all.child(whole);
    }
    all
}

/// What the agent did last in the turn under way, while it works.
fn live_log(app: &Snowkite, on: &On) -> Option<El> {
    if !on.working() {
        return None;
    }
    let c = &app.look.theme.colors;
    let actions = last_actions(app.state.store.log(&on.session.id)?.events().iter());
    let last = actions.len().checked_sub(1)?;
    let lines = actions.into_iter().enumerate().map(|(at, (tool, detail))| {
        let ink = if at == last { c.text_secondary } else { c.text_muted };
        let detail = text(detail.to_owned()).font(TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR).lh(sizes::TEXT_2XS * 1.6).mono()).color(ink);
        row().w_full().role("listitem").gap(sizes::SPACE_2).items_center().child(text(action_name(tool)).font(sizes::LABEL).color(ink)).child(detail.truncate().shrink().min_w(0.0))
    });
    Some(col().w_full().role("list").gap(sizes::SPACE_1).children(lines.collect::<Vec<_>>()))
}

/// Gives the work to the autopilot, or takes it over.
pub(super) fn turn(app: &mut Snowkite, id: &str, start: bool, tx: &mut Tx) {
    let Some((url, root)) = super::on(app, id).map(|on| on.address()) else { return };
    match (url, root) {
        (Some(url), _) => act_pr(app, id, &url, PrAction::Mode { mode: if start { PilotMode::Auto } else { PilotMode::Manual } }, tx, say_failure),
        (None, Some(root)) => act(app, id, GitAction::Fly { root, on: start }, tx, say_failure),
        _ => {}
    }
}

fn choose(app: &mut Snowkite, id: &str, option: &PilotOption, on: bool, tx: &mut Tx) {
    let Some((url, root)) = super::on(app, id).map(|on| on.address()) else { return };
    let option = option.clone();
    match (url, root) {
        (Some(url), _) => act_pr(app, id, &url, PrAction::SetOption { option, on }, tx, say_failure),
        (None, Some(root)) => act(app, id, GitAction::FlyOption { root, option, on }, tx, say_failure),
        _ => {}
    }
}

/// Its name, which opens what it may do in `layer`, and its switch.
pub(super) fn autopilot(app: &Snowkite, on: &On, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.autopilot;
    let id = &on.session.id;
    let open = app.git_panel.pilot.as_ref().is_some_and(|(session, _)| session == id);
    let name = text(words.name).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text_secondary).group_color(c.text);
    let look = row().key("git-auto-name").h(sizes::HEIGHT).pl(sizes::SPACE_2).pr(6.0).gap(4.0).items_center().radius(sizes::RADIUS_SM).hover_group().hover_fill(c.tint_2);
    let look = look.cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).help(words.settings).child(name);
    let look = look.child(icons::sized(icons::chevron_down(), sizes::ICON_XS).color(c.text_muted));
    let whose = id.clone();
    let button = headless::Button::new(look).label(words.name).description(words.settings).expanded(open).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        app.git_panel.pilot = if open { None } else { Some((whose.clone(), tx.window_key().map(str::to_owned))) };
    });
    let options = match on.link {
        Some(_) => on.entry.map(|entry| entry.pilot.options),
        None => on.place.repo.and_then(|repo| repo.options),
    };
    let options = options.unwrap_or(DEFAULT_PILOT_OPTIONS);
    let content = || {
        let lines = PILOT_OPTIONS.into_iter().map(|option| {
            let on = match option {
                PilotOption::Review => options.review,
                PilotOption::Checks => options.checks,
                PilotOption::Comments => options.comments,
                PilotOption::Conflicts => options.conflicts,
                _ => options.merge,
            };
            let name = words.options.get(option.as_str()).unwrap_or_default();
            let id = id.clone();
            let toggle = switch(format!("git-auto-{}", option.as_str()), name, on).on_change(move |app: &mut Snowkite, on, tx| choose(app, &id, &option, on, tx));
            let name = text(name).font(sizes::BODY).color(c.text_secondary).wrap().grow(1.0).min_w(0.0).a11y_hidden();
            row().w_full().min_h(sizes::HEIGHT_LARGE).gap(sizes::SPACE_3).items_center().child(name).child(toggle.build(theme))
        });
        let limits = text(words.limits).font(sizes::SMALL).color(c.text_muted).wrap().w_full();
        let limits = col().w_full().mt(sizes::SPACE_1).pt(sizes::SPACE_2).border_sides([1.0, 0.0, 0.0, 0.0], c.border).child(limits);
        col().w(304.0).px(sizes::SPACE_2).pb(sizes::SPACE_2).children(lines.collect::<Vec<_>>()).child(limits)
    };
    let popover = Popover::new("git-pilot", words.settings, button.build(), open).content(content).on_close(|app: &mut Snowkite, _| app.git_panel.pilot = None);
    let id = id.clone();
    let control = switch("git-auto", words.name, on.flow.auto).on_change(move |app: &mut Snowkite, on, tx| turn(app, &id, on, tx));
    row().gap(sizes::SPACE_1).items_center().child(popover.build(theme, layer)).child(control.build(theme))
}

impl On<'_> {
    /// Its pull request's address and its repository's root.
    fn address(&self) -> (Option<String>, Option<String>) {
        (live_link(&self.place).map(|link| link.url.clone()), self.place.repo.map(|repo| repo.root.clone()))
    }
}
