//! A mod an agent is making (`src/command/MakingMod.tsx`): its page as it is so far, its steps, its time, its agent.

use rune::{Current, Cx, El, LoopSpec, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format::{elapsed, rounded_minutes};
use snowkite_core::protocol::{ClientMessage, Mod};
use snowkite_core::rules::js;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::workspace::making::{Made, Pace, Progress, asked_by, pace_of};
use snowkite_core::words::t;

use super::describe::follow;
use super::{ask, asked, looks_elsewhere};
use crate::icons::tools::mod_logo;
use crate::kit::{Button, Tone, digits, icon_button};
use crate::screens::mods::windows;
use crate::screens::shared::marks::can;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The page of the mod, beside the rest of the card, or over it when there is less room.
const SHOT: (f32, f32) = (304.0, 184.0);
const SHOT_OVER: f32 = 144.0;

fn cancel(app: &mut Snowkite, id: &str, session: Option<&str>, tx: &mut Tx) {
    let closed = |session: &str| ClientMessage::Close { session_id: session.to_owned() };
    // its agent first: left at work, it would write in a folder that is gone
    if session.is_none_or(|session| app.act(tx, |desk| desk.send(&closed(session)))) {
        app.act(tx, |desk| desk.delete_mod(id));
    }
}

pub(super) fn card(app: &Snowkite, of: &Mod, made: Made, usual: Option<f64>, now: f64, narrow: bool, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().addons.mods.making;
    let key = format!("making-{}", of.id);
    let (request, at, written) = of.making.as_ref().map_or((of.name.as_str(), now, false), |making| (making.request.as_str(), making.at, making.written));
    let asking = made.state == Progress::Asking;

    let said = made.session.and_then(|session| session.last_message.split('\n').find(|line| !js::trim(line).is_empty()));
    let question = made.session.filter(|_| asking).and_then(asked_by);
    let line = if made.state == Progress::Stopped { words.stopped } else { question.or(said).unwrap_or(words.doing[made.step]) };
    let going = |since: f64| elapsed(&Words, (now - since) as i64);
    let time = match (made.state, made.session) {
        (Progress::Asking, Some(session)) => (words.paused)(&going(session.state_since)),
        (Progress::Stopped, _) => String::new(),
        _ => {
            let pace = match (pace_of(made.step, now - at, usual), usual) {
                (Pace::Usual, Some(usual)) => (words.usual)(&rounded_minutes(usual as i64)),
                (Pace::Usual | Pace::Usually, _) => words.usually.to_owned(),
                (Pace::Almost, _) => words.almost.to_owned(),
                (Pace::Longer, _) => words.longer.to_owned(),
            };
            format!("{} · {pace}", going(at))
        }
    };

    let both = col().grow(1.0).min_w(0.0).gap(2.0);
    let both = both.child(text(request.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).truncate().w_full().help_when_truncated(request));
    let both = both.child(text(line.to_owned()).font(sizes::SMALL).color(if asking { c.text } else { c.text_muted }).truncate().w_full().help_when_truncated(line));
    let mut who = row().w_full().gap(12.0).items_center().child(mod_logo(None, of.icon.as_str(), of.logo.as_deref(), theme)).child(both);
    if can(&app.state.store, "deleteMod", None) {
        let (id, session) = (of.id.clone(), made.session.map(|session| session.id.clone()));
        who = who.child(if asked(app, &of.id) {
            let sure = Button::new(format!("{key}-sure"), words.confirm_cancel).tone(Tone::Danger);
            sure.on_press(move |app: &mut Snowkite, tx: &mut Tx| cancel(app, &id, session.as_deref(), tx)).build(theme).shrink_by(0.0)
        } else {
            let sure = format!("{key}-sure");
            icon_button(format!("{key}-cancel"), words.cancel, icons::close()).on_press(move |app: &mut Snowkite, tx: &mut Tx| ask(app, &id, &sure, tx)).build(theme)
        });
    }

    let steps = steps(app, made.step, made.state, cx);

    let time = digits(text(time).font(sizes::SMALL)).color(c.text_muted).truncate().grow(1.0).min_w(0.0);
    let button = made.session.map(|session| {
        let id = session.id.clone();
        let (name, tone) = match made.state {
            Progress::Asking => (words.reply, Tone::Primary),
            Progress::Stopped => (t().addons.mods.describe.see, Tone::Secondary),
            Progress::Working => (words.follow, Tone::Secondary),
        };
        Button::new(format!("{key}-follow"), name).tone(tone).on_press(move |app: &mut Snowkite, tx: &mut Tx| follow(app, &id, tx)).build(theme).shrink_by(0.0)
    });
    let foot = row().w_full().min_h(28.0).gap(12.0).items_center().child(time).children(button);
    let body = col().min_w(0.0).px(16.0).py(14.0).gap(16.0).justify_between().child(who).child(steps).child(foot);

    let shot = if written { windows::preview(app, &of.id, of.width as f32, cx) } else { ghost(app, made.state == Progress::Working && !cx.is_reduced_motion()) };
    let shot = el().fill(c.tint_1).clip_rounded(0.0).child(shot);
    let edge = el().fill(c.tint_2);
    let card = if narrow {
        col().child(shot.w_full().h(SHOT_OVER)).child(edge.w_full().h(1.0)).child(body.w_full())
    } else {
        row().items_stretch().child(shot.w(SHOT.0 - 1.0).min_h(SHOT.1).shrink_by(0.0)).child(edge.w(1.0)).child(body.grow(1.0))
    };
    let card = card.key(key).w_full().padding(1.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).border(1.0, c.tint_3).fill(c.node).role("listitem");
    looks_elsewhere(card, &of.id)
}

/// How far it is: a bar for each step, and its name.
pub fn steps(app: &Snowkite, at_step: usize, state: Progress, cx: &Cx<Snowkite>) -> El {
    let c = &app.look.theme.colors;
    let mut steps = row().w_full().gap(6.0).role("list");
    for (at, name) in t().addons.mods.making.steps.iter().enumerate() {
        let (done, now) = (at < at_step, at == at_step);
        let mut bar = el().w_full().h(3.0).radius(1.5).clip_rounded(1.5).fill(match state {
            _ if done => c.text_secondary,
            Progress::Asking if now => c.permission,
            _ => c.tint_2,
        });
        if now && state == Progress::Working && !cx.is_reduced_motion() {
            let light = [(0.0, c.text.alpha(0.0)), (1.0, c.text)];
            let run = LoopSpec::slide(1.8, [-0.6, 0.0], [2.0, 0.0]);
            bar = bar.child(el().absolute(0.0, 0.0).w_frac(0.45).h_full().radius(1.5).linear_gradient(std::f32::consts::FRAC_PI_2, light).looping(run));
        }
        let ink = match state {
            _ if !now => c.text_muted,
            Progress::Asking => c.permission,
            _ => c.text,
        };
        let check = done.then(|| icons::sized(icons::check(), sizes::ICON_XS).color(ink));
        let named = row().gap(4.0).items_center().children(check).child(text((*name).to_owned()).font(sizes::SMALL).color(ink).truncate().a11y_hidden());
        let step = col().grow(1.0).flex_basis(0.0).min_w(0.0).gap(8.0).role("listitem").label(*name).child(bar).child(named);
        steps = steps.child(if now { step.current(Current::Step) } else { step });
    }
    steps
}

/// What stands for a page not written yet: `moves` while its agent is at it.
fn ghost(app: &Snowkite, moves: bool) -> El {
    let c = app.look.theme.colors;
    let part = move |body: El, height: f32| {
        let body = body.h(height).radius(height / 2.0).clip_rounded(height / 2.0).fill(c.tint_2);
        if !moves {
            return body;
        }
        let light = [(0.0, c.tint_3.alpha(0.0)), (0.5, c.tint_3), (1.0, c.tint_3.alpha(0.0))];
        let run = LoopSpec::slide(1.8, [-1.0, 0.0], [1.0, 0.0]);
        body.child(el().absolute(0.0, 0.0).w_full().h_full().linear_gradient(std::f32::consts::FRAC_PI_2, light).looping(run))
    };
    let pill = move || part(el().w(40.0).shrink_by(0.0), 12.0);
    let head = row().w_full().pb(2.0).items_center().justify_between().child(part(el().w_frac(0.34), 6.0)).child(pill());
    let rows = (0..4).map(|at| {
        // every other row is shorter, the last ones fade away
        let (wide, thin) = if at % 2 == 0 { (0.72, 0.38) } else { (0.58, 0.30) };
        let lines = col().grow(1.0).min_w(0.0).gap(5.0).child(part(el().w_frac(wide), 6.0)).child(part(el().w_frac(thin), 6.0));
        let row = row().w_full().gap(10.0).items_center().child(part(el().w(14.0).shrink_by(0.0), 14.0)).child(lines).child(pill());
        row.opacity([1.0, 1.0, 0.6, 0.3][at])
    });
    col().w_full().h_full().px(16.0).py(14.0).gap(12.0).child(head).children(rows).a11y_hidden()
}
