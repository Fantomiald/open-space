//! The tour of a page (`src/command/PageTour.tsx`): by itself the first time the page is open and nothing is over it, then
//! by the question mark after its name. Its words are at the left, a scene that lives at the right.

mod film;
mod pieces;
pub use pieces::hand;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::time::Duration;

use rune::{Cursor, Cx, El, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Transition, Tx, col, el, row, text};
use rune_kit::headless;
use serde_json::json;
use snowkite_core::state::page_tour::{self, SEEN, TourPage, seen};
use snowkite_core::words::t;

use crate::kit::{Button, Dialog, Tone, icon_button, ring};
use crate::screens::swarm;
use crate::theme::{Theme, sizes};
use crate::{MAIN, Place, Snowkite, icons, keys};

const WIDTH: f32 = 860.0;
const HEIGHT: f32 = 480.0;
const WORDS: f32 = 332.0;
/// Narrower, its words take less, then are under its scene.
const LESS: f32 = 900.0;
const WORDS_LESS: f32 = 304.0;
const HEIGHT_LESS: f32 = 464.0;
const ONE_COLUMN: f32 = 704.0;
const TITLE: TextStyle = TextStyle::new(21.0, sizes::SEMIBOLD).lh(27.0).tracking(-0.3);
const STEP: TextStyle = TextStyle::new(sizes::TEXT_MD, sizes::MEDIUM).lh(21.0);
/// Between two images of a film.
const PACE: f64 = 1.0 / 60.0;

#[derive(Default)]
pub struct Tour {
    open: Option<Open>,
    now: f64,
    /// nothing may move, as the last image was drawn
    still: Cell<bool>,
    /// its question mark has the keyboard
    focused: bool,
}

struct Open {
    page: TourPage,
    step: usize,
    /// when its step was opened, on the window's clock
    since: f64,
}

fn page_in_sight(app: &Snowkite) -> Option<TourPage> {
    let ui = app.state.desk.ui();
    TourPage::named(&ui.page_shown()?).filter(|_| !ui.settings_open)
}

/// Whether the page in sight shows its tour by itself: once, where that can be remembered, and never to who was led to one
/// of its things.
fn is_due(app: &Snowkite, page: TourPage) -> bool {
    let (store, ui) = (&app.state.store, app.state.desk.ui());
    let aimed = ui.automaton_id.is_some() || ui.team_id.is_some() || ui.team_ask.is_some() || ui.mod_settings.is_some();
    app.memory.is_some()
        && app.part.is_none()
        && store.preferences().is_some()
        && store.onboarded()
        && !aimed
        && !seen(app.state.desk.kept(page_tour::KEY)).contains(&page)
        && !keys::dialog(app)
}

fn start(app: &mut Snowkite, page: TourPage, tx: &mut Tx) {
    let mut pages = seen(app.state.desk.kept(page_tour::KEY));
    if !pages.contains(&page) {
        pages.push(page);
        app.act(tx, |desk| desk.keep(page_tour::KEY, json!(pages.iter().map(|page| page.as_str()).collect::<Vec<_>>())));
    }
    app.tour.open = Some(Open { page, step: 0, since: tx.clock() });
    tx.wake_after(Duration::ZERO);
}

fn close(app: &mut Snowkite, _: &mut Tx) {
    app.tour.open = None;
}

fn go_to(app: &mut Snowkite, step: usize, tx: &mut Tx) {
    if let Some(open) = app.tour.open.as_mut().filter(|open| open.step != step) {
        (open.step, open.since) = (step, tx.clock());
        tx.wake_after(Duration::ZERO);
    }
}

fn next(app: &mut Snowkite, tx: &mut Tx) {
    let Some(open) = &app.tour.open else { return };
    let (page, step) = (open.page, open.step + 1);
    if step < page.words().2.len() {
        go_to(app, step, tx);
        return;
    }
    close(app, tx);
    tx.focus(starts_with(page), false);
}

/// What the page is used with first: the keyboard goes there once its tour is over.
fn starts_with(page: TourPage) -> &'static str {
    match page {
        TourPage::Swarm => "swarm-new",
        TourPage::Automata => "auto-describe",
        TourPage::Pipelines => "pipe-ask",
        TourPage::Tools => "tools-ask",
        TourPage::Mods => "mod-describe",
        TourPage::Dashboards => "dash-describe",
    }
}

fn arrows(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(open) = app.tour.open.as_ref().filter(|_| event.mods == Mods::default()) else { return false };
    let last = open.page.words().2.len() - 1;
    let step = match event.key {
        Key::Right | Key::Down => (open.step + 1).min(last),
        Key::Left | Key::Up => open.step.saturating_sub(1),
        _ => return false,
    };
    go_to(app, step, tx);
    true
}

/// After the name of a page that has a tour: to see it again.
pub fn button(app: &Snowkite) -> Option<El> {
    let page = page_in_sight(app)?;
    let c = &app.look.theme.colors;
    let icon = icons::sized(icons::question(), sizes::ICON_SM).color(if app.tour.focused { c.text } else { c.text_faint }).group_color(c.text);
    let body = el().key("tour-open").size(sizes::HEIGHT_SMALL, sizes::HEIGHT_SMALL).shrink_by(0.0).ml(-10.0).center().radius(sizes::RADIUS_SM);
    let body = body.hover_group().cursor(Cursor::Pointer).help(t().tour.again).child(icon).on_focus_change(|app: &mut Snowkite, focused, _: &mut Tx| app.tour.focused = focused);
    Some(headless::Button::new(ring(body, &app.look.theme)).label(t().tour.again).on_press(move |app: &mut Snowkite, tx: &mut Tx| start(app, page, tx)).build())
}

impl Place for Tour {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let open = app.tour.open.as_ref().filter(|_| cx.window_key().is_none_or(|key| key == MAIN))?;
        Some(view(app, open, cx))
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        if tx.window_key().is_some_and(|key| key != MAIN) {
            return false;
        }
        app.tour.now = now;
        let page = page_in_sight(app);
        if let Some(open) = &app.tour.open {
            // another page came over it
            if page != Some(open.page) {
                app.tour.open = None;
                return true;
            }
            if !app.tour.still.get() && tx.window_visible() {
                tx.wake_after(Duration::from_secs_f64(PACE));
                return true;
            }
            return false;
        }
        let due = page.filter(|page| is_due(app, *page));
        if let Some(page) = due {
            start(app, page, tx);
        }
        due.is_some()
    }
}

fn view(app: &Snowkite, open: &Open, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let (width, height) = cx.window_size();
    let (wide, tall) = (WIDTH.min(width - 2.0 * sizes::GUTTER), HEIGHT.min(height - 2.0 * sizes::GUTTER));
    // the scene keeps the shape of its films, or it would show what they leave out
    let tall = if width > ONE_COLUMN && width <= LESS { tall.min(((wide - WORDS_LESS) * SEEN[1] / SEEN[0]).max(HEIGHT_LESS)) } else { tall };
    let (title, ..) = open.page.words();
    let cross = icon_button("tour-close", t().tour.close, icons::close()).on_press(close).build(theme);
    let whole = if width <= ONE_COLUMN {
        let high = (tall * 0.42).min(300.0);
        col().w_full().h_full().child(picture(app, open, [wide - 2.0, high], cx).w_full().h(high).shrink_by(0.0)).child(words(open, theme).w_full().grow(1.0).min_h(0.0))
    } else {
        let side = if width <= LESS { WORDS_LESS } else { WORDS };
        row()
            .w_full()
            .h_full()
            .child(words(open, theme).w(side).shrink_by(0.0).h_full())
            .child(picture(app, open, [wide - side - 2.0, tall - 2.0], cx).grow(1.0).min_w(0.0).h_full())
    };
    let tall = if width <= ONE_COLUMN { (height - 2.0 * sizes::GUTTER).min(660.0) } else { tall };
    Dialog::new("tour", title)
        .bare(wide, Some(tall))
        .child(whole.key("tour").on_key_preview(arrows))
        .child(row().pin(None, Some(12.0), Some(12.0), None).child(cross))
        .on_close(close)
        .build(theme, (width, height))
}

fn words(open: &Open, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().tour;
    let (title, note, steps) = open.page.words();
    let last = open.step + 1 == steps.len();
    let title = text(title).font(TITLE).color(c.text).wrap().max_w(236.0).role("heading");
    let note = text(note).font(sizes::BODY).color(c.text_muted).wrap();
    let head = col().w_full().px(8.0).pb(18.0).gap(8.0).child(title).child(note);
    let steps = steps.into_iter().enumerate().map(|(at, [name, said])| {
        let now = at == open.step;
        let line = col().key(format!("tour-step-{}", at + 1)).w_full().px(12.0).py(10.0).gap(3.0).radius(sizes::RADIUS_MD).focus_ring(2.0, -2.0, c.focus).cursor(Cursor::Pointer);
        let line = line.child(text(name).font(STEP).color(if now { c.text } else { c.text_secondary }).wrap().a11y_hidden());
        let line = if now {
            line.fill(c.tint_2).current(rune::Current::Step).child(text(said).font(sizes::BODY).color(c.text_muted).wrap().a11y_hidden())
        } else {
            line.hover_fill(c.tint_1)
        };
        let line = headless::Button::new(line).label(name);
        let line = if now { line.description(said) } else { line };
        line.on_press(move |app: &mut Snowkite, tx: &mut Tx| go_to(app, at, tx)).build()
    });
    let skip = (!last).then(|| Button::new("tour-skip", words.skip).on_press(close).build(theme));
    let on = Button::new("tour-next", if last { words.go } else { words.next }).tone(Tone::Primary).on_press(next).build(theme).autofocus();
    let inside = col().w_full().child(head).child(col().w_full().gap(2.0).children(steps));
    let body = col().key("tour-words").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(inside);
    col().px(18.0).pt(28.0).pb(18.0).child(body).child(row().w_full().pt(16.0).gap(8.0).justify_end().children(skip).child(on))
}

/// The film of a step, in `room`.
fn picture(app: &Snowkite, open: &Open, room: [f32; 2], cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let Open { page, step, since } = *open;
    let still = cx.is_reduced_motion();
    app.tour.still.set(still);
    let seconds = (!still).then_some((app.tour.now - since).max(0.0));
    let shown = match page {
        TourPage::Swarm => swarm::film::film(step, seconds, room, theme),
        _ => film::film(page, step, seconds, room, theme, cx),
    };
    let drawn = el().key(format!("tour-scene-{}-{step}", page.as_str())).size(room[0], room[1]).transition(Transition::none()).child(shown);
    row().clip_soft(0.0).fill(theme.colors.floor).child(drawn.inert().a11y_hidden())
}
