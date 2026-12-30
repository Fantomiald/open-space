//! Where a banner of the user's own is asked for, followed while an agent makes it, then changed or shown
//! (`src/command/BannerStudio.tsx`).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::{Cx, El, Shadow, TextEdit, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format::elapsed;
use snowkite_core::protocol::{ClientMessage, Mod};
use snowkite_core::rules::js;
use snowkite_core::state::desk::{BannerChange, ModKind, Studio};
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::teams::writer::Step;
use snowkite_core::state::workspace::making::{Made, Progress, asked_by, is_changing, making_of, writer_of};
use snowkite_core::words::t;

use super::{change, draft};
use crate::kit::{Button, Dialog, Tone, icon_button};
use crate::screens::decoration::ground::picture_field;
use crate::screens::mods::page::{Asked, Describe, DescribeWords, MAX_REQUEST, follow, steps};
use crate::screens::mods::windows::page;
use crate::theme::sizes;
use crate::{Snowkite, icons};

const WIDTH: f32 = 704.0;
const STAGE: f32 = 336.0;
const UNDER: f32 = 72.0;
const SIDE: f32 = 32.0;
const STRIP: f32 = 40.0;
const IDEA: f64 = 3500.0;
const TICK: Duration = Duration::from_secs(1);
const SEED: u64 = 11;
const PLACE: &str = "studio";

#[derive(Default)]
pub struct Typing {
    request: TextEdit,
    /// what cannot be taken back waits for a second press
    sure: bool,
    since: Option<f64>,
    second: u64,
}

pub fn clock() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
}

pub fn open(app: &mut Snowkite, studio: Option<Studio>, tx: &mut Tx) {
    app.settings.studio = Typing { since: Some(clock()), ..Typing::default() };
    app.act(tx, |desk| desk.open_studio(studio));
}

fn close(app: &mut Snowkite, tx: &mut Tx) {
    open(app, None, tx);
}

/// The banners an agent is making.
pub fn being_made(app: &Snowkite, now: f64) -> Vec<(&Mod, Made<'_>)> {
    app.state.mods().iter().filter(|each| each.banner).filter_map(|each| Some((each, making_of(each, app.state.sessions(), now)?))).collect()
}

/// Whether time passes on what is drawn. Closes the studio of a banner that is gone.
pub fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let ui = app.state.desk.ui();
    if !ui.settings_open {
        return false;
    }
    if let Some(Studio::On(id)) = &ui.studio
        && !ui.mods_in_making.contains(id)
        && app.state.mods().iter().all(|each| each.id != *id)
    {
        close(app, tx);
        return true;
    }
    let now = clock();
    if ui.studio.is_none() && being_made(app, now).is_empty() {
        return false;
    }
    tx.wake_after(TICK);
    let second = (now / 1000.0) as u64;
    std::mem::replace(&mut app.settings.studio.second, second) != second
}

fn ideas() -> &'static [&'static str] {
    t().settings.banner_studio.ideas
}

fn idea(app: &Snowkite) -> &'static str {
    let since = app.settings.studio.since.unwrap_or_default();
    ideas()[((clock() - since).max(0.0) / IDEA) as usize % ideas().len()]
}

fn said_by(title: &'static str, label: &'static str) -> DescribeWords {
    let (words, asked) = (&t().settings.banner_studio, &t().addons.mods.describe);
    DescribeWords { title, label: Some(label), send: words.send, busy: words.changing, follow: asked.follow, asking: asked.asking, see: asked.see }
}

fn ask(app: &mut Snowkite, tx: &mut Tx) {
    let request = js::trim(&app.settings.studio.request.text).to_owned();
    if !request.is_empty() && app.act(tx, |desk| desk.describe_mod(&request, ModKind::Banner)) {
        app.settings.studio.request = TextEdit::default();
    }
}

fn ask_change(app: &mut Snowkite, tx: &mut Tx) {
    let Some(Studio::On(id)) = app.state.desk.ui().studio.clone() else { return };
    let request = js::trim(&app.settings.studio.request.text).to_owned();
    if !request.is_empty() && app.act(tx, |desk| desk.change_banner(&id, &request, clock())) {
        app.settings.studio.request = TextEdit::default();
    }
}

fn stage(app: &Snowkite, drawing: bool, light: f32, inside: Vec<El>, cx: &mut Cx<Snowkite>) -> El {
    let dots = picture_field(app, "studio-dots", SEED, drawing, None, cx).map(|dots| el().absolute(0.0, 0.0).w_full().h_full().opacity(light).inert().child(dots));
    el().w_full().h(STAGE).clip_rounded(0.0).fill(app.look.theme.colors.canvas).children(dots).children(inside)
}

/// What is in the middle of the stage, above its field.
fn middle(gap: f32, inside: Vec<El>) -> El {
    col().absolute(0.0, 0.0).w_full().h(STAGE - UNDER).px(SIDE).gap(gap).items_center().justify_center().children(inside)
}

/// The field at the foot of the stage.
fn prompt(field: El) -> El {
    row().pin(None, None, Some(0.0), Some(20.0)).w_full().px(SIDE).justify_center().child(field.max_w(576.0))
}

fn strip(app: &Snowkite, of: &Mod, cx: &mut Cx<Snowkite>) -> El {
    let c = &app.look.theme.colors;
    let shadow = Shadow { x: 0.0, y: 18.0, blur: 48.0, spread: 0.0, color: c.shade_3, inset: false };
    let inside = row().w_full().h(STRIP - 2.0).clip_rounded(sizes::RADIUS_LG - 1.0).child(page(app, PLACE, &of.id, true, cx));
    el().w_full().h(STRIP).radius(sizes::RADIUS_LG).fill(c.nav).border(1.0, c.tint_3).box_shadow(shadow).role("group").label(of.name.clone()).child(inside)
}

fn foot(app: &Snowkite, parts: Vec<El>) -> El {
    let c = &app.look.theme.colors;
    let bar = row().w_full().min_h(52.0).px(12.0).gap(sizes::SPACE_2).items_center().children(parts);
    col().w_full().child(el().w_full().h(1.0).fill(c.tint_2)).child(bar)
}

/// A button that asks once more before it acts.
fn twice(app: &Snowkite, key: &str, words: [&'static str; 2], icon: Option<El>, act: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    let sure = app.settings.studio.sure;
    let button = Button::new(key, words[usize::from(sure)]).tone(if sure { Tone::Danger } else { Tone::Quiet });
    let button = if let Some(icon) = icon { button.icon(icon) } else { button };
    let press = move |app: &mut Snowkite, tx: &mut Tx| {
        if app.settings.studio.sure {
            act(app, tx);
        }
        app.settings.studio.sure ^= true;
    };
    let button = button.on_press(press).build(&app.look.theme).shrink_by(0.0);
    button.on_hover_change(|app: &mut Snowkite, over, _: &mut Tx| app.settings.studio.sure &= over)
}

fn asking(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Vec<El> {
    let c = &app.look.theme.colors;
    let words = &t().settings.banner_studio;
    let title = text(words.hello).font(TextStyle::new(24.0, sizes::SEMIBOLD).lh(30.0).tracking(-0.5)).color(c.text).role("heading");
    let intro = text(words.intro).font(sizes::BODY).color(c.text_secondary).wrap();
    let clear = Shadow { x: 0.0, y: 0.0, blur: 40.0, spread: 16.0, color: c.canvas, inset: false };
    let hello = col().px(24.0).py(8.0).gap(8.0).items_center().radius(32.0).fill(c.canvas).box_shadow(clear).child(title).child(intro);
    let idea = idea(app);
    let field = Describe {
        key: "studio-request",
        words: said_by(idea, words.describe),
        writer: None,
        edit: |app| &mut app.settings.studio.request,
        value: &app.settings.studio.request,
        send: ask,
        named: false,
        most: MAX_REQUEST,
        idea: Some((idea, words.use_idea)),
    };
    vec![stage(app, false, 0.75, vec![middle(0.0, vec![hello]), prompt(field.build(app))], cx)]
}

fn making(app: &Snowkite, of: Option<&Mod>, made: Made, now: f64, cx: &mut Cx<Snowkite>) -> Vec<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let (words, steps_words) = (&t().settings.banner_studio, &t().addons.mods.making);
    let asked = of.and_then(|of| of.making.as_ref());
    let shown = match of {
        Some(of) if asked.is_some_and(|asked| asked.written) => strip(app, of, cx),
        _ => el().w_full().h(STRIP),
    };
    let bars = steps(app, made.step, made.state, cx);
    let bars = el().w_full().px(14.0).py(12.0).radius(sizes::RADIUS_LG).fill(c.canvas.alpha(0.86)).child(bars);
    let request = asked.map(|asked| {
        let said = text(asked.request.clone()).font(sizes::BODY).color(c.text_secondary).truncate().help_when_truncated(asked.request.clone());
        let ground = row().min_w(0.0).shrink().px(12.0).py(6.0).radius(sizes::RADIUS_MD).fill(c.canvas.alpha(0.86));
        row().pin(None, None, Some(0.0), Some(22.0)).w_full().px(SIDE).justify_center().child(ground.child(said))
    });
    let inside = [Some(middle(20.0, vec![shown, bars])), request].into_iter().flatten().collect();
    let stage = stage(app, made.state == Progress::Working, 0.6, inside, cx);

    let question = made.session.filter(|_| made.state == Progress::Asking).and_then(asked_by);
    let line = match made.state {
        Progress::Stopped => steps_words.stopped,
        Progress::Asking => question.unwrap_or(words.waiting),
        Progress::Working => words.doing[made.step],
    };
    let time = asked.filter(|_| made.state == Progress::Working).map(|asked| elapsed(&Words, (now - asked.at).max(0.0) as i64));
    let line = time.map_or_else(|| line.to_owned(), |time| format!("{line} · {time}"));
    let said = crate::kit::digits(text(line).font(sizes::SMALL)).color(c.text_secondary).truncate().grow(1.0).min_w(0.0).pl(6.0).role("status");
    let mut parts = vec![said];
    if let Some(of) = of {
        let (id, session) = (of.id.clone(), made.session.map(|session| session.id.clone()));
        parts.push(twice(
            app,
            "studio-stop",
            if made.state == Progress::Stopped { [words.remove, words.confirm_remove] } else { [words.stop, words.confirm_stop] },
            None,
            move |app, tx| {
                let left = |session: &String| ClientMessage::Close { session_id: session.clone() };
                // its agent first: left at work, it would write in a folder that is gone
                if session.as_ref().is_none_or(|session| app.act(tx, |desk| desk.send(&left(session)))) {
                    app.act(tx, |desk| desk.delete_mod(&id));
                }
            },
        ));
    }
    if let Some(session) = made.session {
        let id = session.id.clone();
        let (name, tone) = match made.state {
            Progress::Asking => (steps_words.reply, Tone::Primary),
            Progress::Stopped => (t().addons.mods.describe.see, Tone::Secondary),
            Progress::Working => (steps_words.follow, Tone::Secondary),
        };
        parts.push(Button::new("studio-follow", name).tone(tone).on_press(move |app: &mut Snowkite, tx: &mut Tx| follow(app, &id, tx)).build(theme).shrink_by(0.0));
    }
    if made.state == Progress::Working {
        parts.push(Button::new("studio-background", words.background).tone(Tone::Primary).on_press(close).build(theme).shrink_by(0.0).autofocus());
    }
    vec![stage, foot(app, parts)]
}

fn ready(app: &Snowkite, of: &Mod, now: f64, cx: &mut Cx<Snowkite>) -> Vec<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().settings.banner_studio;
    let asked = app.state.desk.ui().banner_change.as_ref().filter(|asked| asked.id == of.id);
    let session = writer_of(of, app.state.sessions());
    let changing = is_changing(asked.map(|asked| asked.at), session, now);
    let request = asked.map_or(words.changing, |BannerChange { text, .. }| text.as_str());
    let writer = changing.then(|| Asked { session_id: session.map(|session| session.id.as_str()), request, step: Step::Writing });
    let name = text(of.name.clone()).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text).truncate();
    let name = row().max_w(320.0).px(12.0).py(6.0).radius(sizes::RADIUS_MD).fill(c.canvas).child(name);
    let field = Describe {
        key: "studio-change",
        words: said_by(words.change, words.change),
        writer,
        edit: |app| &mut app.settings.studio.request,
        value: &app.settings.studio.request,
        send: ask_change,
        named: false,
        most: MAX_REQUEST,
        idea: None,
    };
    let field = prompt(field.build(app));
    let shown = strip(app, of, cx);
    let stage = stage(app, changing, 0.6, vec![middle(20.0, vec![shown, name]), field], cx);

    let id = of.id.clone();
    let remove = twice(app, "studio-remove", [words.remove, words.confirm_remove], Some(icons::remove()), move |app, tx| app.act(tx, |desk| desk.delete_mod(&id)));
    let on = draft(app).is_some_and(|now| now.aquarium == Some(true) && now.banner_mod.as_ref() == Some(&of.id));
    let id = of.id.clone();
    let show = Button::new("studio-show", if on { words.done } else { words.show }).tone(Tone::Primary).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        if !on {
            change(app, tx, |now| (now.aquarium, now.banner_mod) = (Some(true), Some(id.clone())));
        }
        close(app, tx);
    });
    vec![stage, foot(app, vec![remove, el().grow(1.0), show.build(theme).shrink_by(0.0)])]
}

pub fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let ui = app.state.desk.ui();
    let studio = ui.studio.as_ref().filter(|_| ui.settings_open)?;
    let words = &t().settings.banner_studio;
    let now = clock();
    let starting = Made { step: 0, state: Progress::Working, session: None };
    let of = match studio {
        Studio::On(id) => app.state.mods().iter().find(|each| each.id == *id),
        Studio::Ask | Studio::Sent => None,
    };
    let parts = match (studio, of) {
        (Studio::Ask, _) => asking(app, cx),
        (_, None) => making(app, None, starting, now, cx),
        (_, Some(of)) if !of.draft => ready(app, of, now, cx),
        (_, Some(of)) => {
            let made = making_of(of, app.state.sessions(), now).unwrap_or(Made { state: Progress::Stopped, ..starting });
            making(app, Some(of), made, now, cx)
        }
    };
    let shut = icon_button("studio-close", t().settings.close, icons::close()).on_press(close).build(&app.look.theme);
    let whole = col().w_full().children(parts).child(row().pin(None, Some(12.0), Some(12.0), None).child(shut));
    Some(Dialog::new("studio", words.title).bare(WIDTH, None).child(whole).on_close(close).build(&app.look.theme, cx.window_size()))
}
