//! An automation in the list: its light, what it does, how its last runs ended, when it starts next.

use rune::{Color, Current, Cursor, El, Shadow, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{self, capitalized, folder_name};
use snowkite_core::protocol::{Preferences, RunSource, Session, Trigger, TriggerInput, TriggerKind};
use snowkite_core::rules::js;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::teams::agents::agent_name;
use snowkite_core::state::teams::board::{RunTone, folder_of, tone_of};
use snowkite_core::words::t;

use super::clock::DAY;
use super::runs::{MEDIUM, outcome_words, tone_color};
use super::{Board, Editing, asks, copy_hook, edit, pick, remove, run_now, toggle};
use crate::icons::fibre::fibre;
use crate::icons::marks::MarkSize;
use crate::icons::tools::{mod_mark, origin_of};
use crate::kit::shown::beat;
use crate::kit::{digits, dot, icon_button, switch};
use crate::screens::menus::{Item, MenuItems, context_menu, menu_under};
use crate::screens::shared::filed;
use crate::screens::shared::marks::session_face;
use crate::screens::shared::sure::{self, Ask};
use crate::theme::{Colors, sizes};
use crate::{Snowkite, icons};

const MODELS: [&str; 4] = ["opus", "sonnet", "haiku", "fable"];
/// How many of its last runs a row shows.
const LAST: usize = 7;
/// The light of a row or of the panel, and of one among many.
pub(super) const TILE: f32 = 32.0;
const SMALL_TILE: f32 = 22.0;

/// The agent and the model the runs of an automation work on: "claude-opus-5" gives "Opus".
pub(super) fn runs_on(input: &TriggerInput, preferences: Option<&Preferences>) -> String {
    if let Some(provider) = &input.provider {
        return [agent_name(provider, preferences), input.model.clone()].into_iter().filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    }
    let usual = preferences.and_then(|preferences| preferences.model.as_deref()).unwrap_or_default();
    let model = if input.model.is_empty() { usual } else { &input.model };
    if model.is_empty() {
        return agent_name("claude", preferences);
    }
    let lower = model.to_lowercase();
    capitalized(MODELS.into_iter().find(|family| lower.contains(family)).unwrap_or(model))
}

pub(super) fn kind_icon(trigger: &Trigger) -> El {
    if trigger.input.kind == TriggerKind::Webhook { icons::webhook() } else { icons::clock() }
}

fn radius_of(side: f32) -> f32 {
    if side < TILE { sizes::RADIUS_SM } else { sizes::RADIUS_MD }
}

pub(super) fn icon_size(side: f32) -> f32 {
    if side < TILE { sizes::ICON_XS } else { sizes::ICON_MD }
}

/// The face of an automation (`TriggerFace`): the mark of its mod, the terminal of a script alone, or its points of light.
fn face(app: &Snowkite, trigger: &Trigger, side: f32, ink: Color) -> El {
    let mine = |id: &Option<String>| id.as_ref() == Some(&trigger.id);
    if let Some(one) = app.state.mods().iter().find(|one| mine(&one.trigger) || mine(&one.refresh_trigger)) {
        return mod_mark(origin_of(one), one.icon.as_str(), one.logo.as_deref(), icon_size(side), ink);
    }
    if trigger.input.script.as_ref().is_some_and(|script| script.only) {
        return icons::sized(icons::terminal(), icon_size(side)).color(ink);
    }
    let size = if side < TILE { MarkSize::Sm } else { MarkSize::Md };
    session_face(&format!("auto-light-{}", trigger.id), &trigger.input.name, &[&trigger.input.prompt], size, false, None, &app.look.theme).size(side, side).radius(radius_of(side))
}

/// `picture`, whose size is its own, on the ground of a tile.
pub(super) fn tile(picture: El, side: f32, live: Option<Color>, c: &Colors) -> El {
    let radius = radius_of(side);
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    let light =
        live.map(|tone| fibre(&[(0.0, tone.alpha(0.0)), (0.62, tone.alpha(0.0)), (0.82, tone.alpha(0.9)), (0.96, tone.alpha(0.0)), (1.0, tone.alpha(0.0))], 1.0, radius, 2.4));
    row().size(side, side).center().radius(radius).fill(c.node).box_shadow(edge).child(picture).children(light)
}

pub(super) fn trigger_tile(app: &Snowkite, trigger: &Trigger, side: f32, ink: Color, live: Option<Color>) -> El {
    tile(face(app, trigger, side, ink), side, live, &app.look.theme.colors)
}

/// The one of a row among many, to name an automation elsewhere.
pub fn small_tile(app: &Snowkite, trigger: &Trigger) -> El {
    trigger_tile(app, trigger, SMALL_TILE, app.look.theme.colors.text_secondary, None)
}

/// The dot of what is at work.
pub(super) fn live_dot(tone: Color, live: bool) -> El {
    if live { dot(tone).looping(beat(0.0)) } else { dot(tone) }
}

pub(super) fn duration(span: i64) -> String {
    format::duration(&Words, span)
}

/// Since when a session is at work, or waits for a go.
pub(super) fn since(session: &Session) -> i64 {
    if asks(session) { session.state_since as i64 } else { session.busy_since.unwrap_or(session.state_since) as i64 }
}

/// "in 3 h", then the day once it is more than a day away.
pub(super) fn upcoming(board: &Board, at: i64) -> String {
    let left = at - board.clock.now;
    if left < DAY { (t().automata.board.r#in)(&duration(left)) } else { board.clock.day(at) }
}

/// The colour of what is at work in an automation, none when nothing is.
pub(super) fn live_of(board: &Board, id: &str) -> Option<Color> {
    let c = &board.theme.colors;
    match board.working(id).first() {
        Some(session) if asks(session) => Some(c.permission),
        Some(_) => Some(c.working),
        None => board.script(id).map(|_| c.working),
    }
}

/// When it starts next, or since when it is at work: what is drawn, and what is said.
fn next(board: &Board, trigger: &Trigger) -> (Vec<El>, String) {
    let c = &board.theme.colors;
    let words = &t().automata.board;
    let now = board.clock.now;
    let small = |words: String| digits(text(words).font(sizes::SMALL).color(c.text_muted).nowrap());
    let strong = |words: String, ink| digits(text(words).font(sizes::LABEL).color(ink).nowrap());
    let live = |tone: Color, name: String, since: String| {
        let named = row().gap(6.0).items_center().child(live_dot(tone, true)).child(strong(name.clone(), tone));
        (vec![named, small(since.clone())], format!("{name} {since}"))
    };
    let only = |said: &str| (vec![small(said.to_owned())], said.to_owned());
    if let Some(session) = board.working(&trigger.id).first() {
        let time = duration(now - since(session));
        return if asks(session) {
            live(c.permission, capitalized(t().automata.triggers.outcome.asking), time)
        } else {
            live(c.working, words.live.to_owned(), (words.since)(&time))
        };
    }
    if let Some(run) = board.script(&trigger.id) {
        return live(c.working, words.live.to_owned(), (words.since)(&duration(now - run.at as i64)));
    }
    if !trigger.input.enabled {
        return only(&words.filters.paused.to_lowercase());
    }
    if trigger.input.kind == TriggerKind::Webhook {
        return only(words.on_call);
    }
    if board.paused() {
        return (vec![small("-".to_owned())], words.all_paused_short.to_owned());
    }
    let Some(at) = board.next(trigger) else { return only(&words.starts.never.to_lowercase()) };
    let (time, day) = (board.clock.time(at), upcoming(board, at));
    let said = format!("{time} {day}");
    (vec![strong(time, c.text), small(day)], said)
}

/// What it does, on one line: after its pipeline when it starts one.
fn does(board: &Board, trigger: &Trigger) -> String {
    let input = &trigger.input;
    if let Some(script) = input.script.as_ref().filter(|script| script.only) {
        return if script.script.command.is_empty() { t().automata.board.detail.script.to_owned() } else { js::squeeze(&script.script.command) };
    }
    let first = js::trim(&input.prompt).lines().next().unwrap_or_default();
    let team = (!input.team.is_empty()).then(|| team_name(board, trigger));
    team.into_iter().chain(Some(first).filter(|first| !first.is_empty())).collect::<Vec<_>>().join(", ")
}

pub(super) fn team_name<'a>(board: &Board<'a>, trigger: &Trigger) -> &'a str {
    let team = board.app.state.teams.pipelines().teams.iter().find(|team| team.id == trigger.input.team);
    team.map_or(t().automata.triggers.errors.team, |team| &team.input.name)
}

/// How a row is drawn.
#[derive(Clone, Copy)]
pub(super) struct Look {
    /// on one line, among many
    pub thin: bool,
    /// with the folder it works in
    pub place: bool,
    /// in a group that folds: it stands back from its head, with no hairline over it
    pub inside: bool,
    /// with how its last runs ended: there is room
    pub bars: bool,
    /// none over it in its list
    pub first: bool,
}

pub(super) fn line(board: &Board, trigger: &Trigger, look: Look) -> El {
    let c = &board.theme.colors;
    let words = &t().automata.triggers;
    let (id, input) = (&trigger.id, &trigger.input);
    let key = format!("auto-{id}");
    let on = board.picked().is_some_and(|picked| picked.id == *id);
    let ink = if input.enabled { c.text } else { c.text_muted };
    let folder = folder_of(trigger, &board.app.state.teams.pipelines().teams);
    let about = match (look.thin, look.place) {
        (false, _) => does(board, trigger),
        (true, true) => folder_name(folder).to_owned(),
        (true, false) => String::new(),
    };
    let (next, next_said) = next(board, trigger);
    let schedule = board.clock.schedule(input);

    let name = text(input.name.clone()).font(MEDIUM).color(ink).truncate().a11y_hidden();
    let name = row().key(format!("{key}-name")).max_w_full().cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).child(name);
    let picked = id.clone();
    let name = headless::Button::new(name).label(input.name.clone()).on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, &picked, tx)).build();
    let said = (!about.is_empty()).then(|| text(about.clone()).font(sizes::SMALL).color(c.text_muted).truncate());
    let named = if look.thin {
        let said = said.map(|line| line.shrink_by(1000.0).min_w(24.0));
        row().grow(1.0).flex_basis(0.0).min_w(0.0).gap(10.0).items_center().child(name.shrink().min_w(0.0)).children(said)
    } else {
        col().grow(1.0).flex_basis(0.0).min_w(0.0).gap(1.0).child(row().w_full().child(name)).children(said.map(El::w_full))
    };

    let (height, side) = match (look.thin, look.inside) {
        (false, _) => (60.0, TILE),
        (true, true) => (38.0, SMALL_TILE),
        (true, false) => (40.0, SMALL_TILE),
    };
    let mut body = row().w_full().min_h(height).px(14.0).gap(if look.thin { 10.0 } else { 12.0 }).items_center().cursor(Cursor::Pointer).hover_group();
    body = if look.inside { body.pl(34.0) } else { body };
    body = if look.first || look.inside { body } else { body.border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2) };
    body = if on { body.fill(c.tint_1).current(Current::True) } else { body.hover_fill(c.tint_1) };
    body = body.role("listitem").label([input.name.as_str(), &about, &schedule, &next_said].into_iter().filter(|each| !each.is_empty()).collect::<Vec<_>>().join(", "));
    let tile = trigger_tile(board.app, trigger, side, c.text_secondary, live_of(board, id));
    body = body.child(if input.enabled { tile } else { tile.opacity(0.5) }).child(named);
    let of = id.clone();
    let more = icon_button("more", format!("{}: {}", t().automata.board.more, input.name), icons::more()).small().build(board.theme);
    let more = menu_under(format!("{key}-more"), more, move |app: &Snowkite| actions(app, &of));
    body = body.child(row().group_opacity(0.0, 1.0).group_focus_within(key.clone()).child(more));
    if look.bars {
        let bars = bars(board, id);
        body = body.child(if input.enabled { bars } else { row().opacity(0.5).child(bars) });
    }
    body = body.child(row().min_w(if look.bars { 112.0 } else { 0.0 }).gap(5.0).items_center().justify_end().help(schedule).children(next));
    if board.can("saveTrigger") {
        let id = id.clone();
        let turn = switch(format!("{key}-on"), if input.enabled { words.pause } else { words.resume }, input.enabled);
        body = body.child(turn.on_change(move |app: &mut Snowkite, _, tx: &mut Tx| toggle(app, &id, tx)).build(board.theme));
    }
    let picked = id.clone();
    let body = body.on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, &picked, tx));
    let id = id.clone();
    context_menu(key, body, move |app| actions(app, &id))
}

/// The menu of a row.
fn actions(app: &Snowkite, id: &str) -> MenuItems {
    let board = Board::of(app);
    let words = &t().automata.triggers;
    let detail = &t().automata.board.detail;
    let Some(trigger) = board.state.triggers.iter().find(|trigger| trigger.id == id) else { return MenuItems::new(t().automata.title) };
    let mut menu = MenuItems::new(trigger.input.name.clone());
    let of = || id.to_owned();
    if board.can("runTrigger") {
        let (id, busy) = (of(), !board.working(id).is_empty() || board.script(id).is_some());
        menu = menu.item(Item::new(words.run_now).key("auto-run").icon(icons::play()).disabled(busy).on_select(move |app: &mut Snowkite, tx| run_now(app, &id, tx)));
    }
    let manages = board.can("saveTrigger");
    if manages {
        let (own, turned) = (of(), of());
        let (name, icon) = if trigger.input.enabled { (words.pause, icons::pause()) } else { (words.resume, icons::play()) };
        menu = menu
            .item(
                Item::new(detail.edit)
                    .key("auto-edit")
                    .icon(icons::pencil())
                    .on_select(move |app: &mut Snowkite, _| edit(app, Some(Editing { id: Some(own.clone()), ..Editing::default() }))),
            )
            .item(Item::new(name).key("auto-toggle").icon(icon).on_select(move |app: &mut Snowkite, tx| toggle(app, &turned, tx)));
    }
    if trigger.input.kind == TriggerKind::Webhook {
        let id = of();
        menu = menu.item(Item::new(detail.copy_hook).key("auto-hook").icon(icons::copy()).on_select(move |app: &mut Snowkite, tx| copy_hook(app, &id, tx)));
    }
    menu = filed::filing(menu, app, id);
    if manages {
        let id = of();
        menu = menu.item(sure::row(
            "auto-remove",
            words.remove,
            Ask::new((t().common.sure.delete)(&trigger.input.name), t().common.sure.delete_yes).said(t().common.sure.automation),
            move |app, tx| remove(app, &id, tx),
        ));
    }
    menu
}

/// How its last runs ended, oldest first.
fn bars(board: &Board, trigger: &str) -> El {
    let c = &board.theme.colors;
    let mut last = [None; LAST];
    let own = board.runs(trigger).filter(|run| run.source != RunSource::Test);
    for (slot, run) in last.iter_mut().rev().zip(own) {
        *slot = Some(board.status(run));
    }
    let bar = |status: Option<_>| {
        let one = el().size(4.0, 12.0).radius(2.0);
        let Some(status) = status else { return one.fill(c.tint_3) };
        let fill = match tone_of(status) {
            RunTone::Ok => c.reply.alpha(0.55),
            RunTone::Idle => c.tint_3,
            tone => tone_color(tone, c),
        };
        one.fill(fill).help(capitalized(outcome_words(status)))
    };
    // never run: nothing is said, its place is kept
    let shown = if last.iter().any(Option::is_some) { 1.0 } else { 0.0 };
    row().gap(2.0).items_center().opacity(shown).children(last.map(bar))
}
