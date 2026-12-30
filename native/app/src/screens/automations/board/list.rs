//! The page: its head, what to look at, and the automations as a list.

use rune::{Color, Current, Cursor, Cx, El, LoopSpec, ScrollSpec, Shadow, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{self, capitalized, home_relative};
use snowkite_core::help::media;
use snowkite_core::protocol::{Session, SessionState, Trigger, TriggerAuthor, TriggerKind};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::teams::board::{Busy, FILTERS, RunTone, WatchKind, last_tones, matches_filter, tone_of, watch_of};
use snowkite_core::words::t;

use super::clock::DAY;
use super::runs::{self, MEDIUM, outcome_words, tone_color};
use super::{
    Board, DISMISSED, Editing, View, asks, cancel, copy_hook, edit, filter, follow, inspector, interrupt, outside, pause_all, pick, remove, restore, run_now, show_view, toggle,
};
use crate::icons::fibre::fibre;
use crate::icons::marks::MarkSize;
use crate::icons::tools::mod_mark;
use crate::kit::{Button, Choice, Tone, digits, frames, icon_button, segmented, switch};
use crate::screens::automations::editor::Editor;
use crate::screens::decoration::ground::empty_in_halo;
use crate::screens::menus::{Item, MenuItems, context_menu, menu_under};
use crate::screens::shared::filed;
use crate::screens::shared::marks::{can_set, session_face};
use crate::theme::{Colors, sizes};
use crate::{Place, Snowkite, icons};

/// Under it, a row has neither its schedule nor its last runs.
const ROOMY: f32 = 1120.0;
const MODELS: [&str; 4] = ["opus", "sonnet", "haiku", "fable"];

/// A working card of the page.
pub(super) fn card(board: &Board, key: &str) -> El {
    let c = &board.theme.colors;
    let card = col().w_full().grow(1.0).min_h(0.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).border(1.0, c.border);
    board.app.look.flat_pane(card, key, c.work)
}

/// What chooses the rows, at the head of a card.
pub(super) fn filters(board: &Board) -> El {
    row().w_full().h(44.0).pl(10.0).pr(8.0).gap(8.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], board.theme.colors.tint_2)
}

pub(super) fn scrolled(key: &str, body: El) -> El {
    col().key(key.to_owned()).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body)
}

/// "claude-opus-5" gives "Opus".
pub(super) fn family_of(model: &str) -> String {
    let lower = model.to_lowercase();
    capitalized(MODELS.into_iter().find(|family| lower.contains(family)).unwrap_or(model))
}

pub(super) fn kind_icon(trigger: &Trigger) -> El {
    if trigger.input.kind == TriggerKind::Webhook { icons::webhook() } else { icons::clock() }
}

fn is_large(side: f32) -> bool {
    side > 30.0
}

fn radius_of(side: f32) -> f32 {
    if is_large(side) { 10.0 } else { sizes::RADIUS_MD }
}

fn icon_size(side: f32) -> f32 {
    if is_large(side) { sizes::ICON_MD } else { sizes::ICON_SM }
}

/// The face of an automation (`TriggerFace`): the mark of its mod, the terminal of a script alone, or its points of light.
fn face(app: &Snowkite, trigger: &Trigger, side: f32, ink: Color) -> El {
    let mine = |id: &Option<String>| id.as_ref() == Some(&trigger.id);
    if let Some(one) = app.state.mods().iter().find(|one| mine(&one.trigger) || mine(&one.refresh_trigger)) {
        return mod_mark(one.catalog.as_ref().map(|from| from.id.as_str()), one.icon.as_str(), one.logo.as_deref(), icon_size(side), ink);
    }
    if trigger.input.script.as_ref().is_some_and(|script| script.only) {
        return icons::sized(icons::terminal(), icon_size(side)).color(ink);
    }
    let size = if is_large(side) { MarkSize::Lg } else { MarkSize::Md };
    session_face(&format!("auto-light-{}", trigger.id), &trigger.input.name, &[&trigger.input.prompt], size, false, None, &app.look.theme).radius(radius_of(side))
}

/// `picture`, whose size is its own, on the ground of a tile.
fn tile(picture: El, side: f32, live: Option<Color>, c: &Colors) -> El {
    let radius = radius_of(side);
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    let light =
        live.map(|tone| fibre(&[(0.0, tone.alpha(0.0)), (0.62, tone.alpha(0.0)), (0.82, tone.alpha(0.9)), (0.96, tone.alpha(0.0)), (1.0, tone.alpha(0.0))], 1.0, radius, 2.4));
    row().size(side, side).center().radius(radius).fill(c.node).box_shadow(edge).child(picture).children(light)
}

pub fn trigger_tile(app: &Snowkite, trigger: &Trigger, side: f32, ink: Color, live: Option<Color>) -> El {
    tile(face(app, trigger, side, ink), side, live, &app.look.theme.colors)
}

/// The dot of what is at work.
pub(super) fn dot(tone: Color, halo: bool, breathes: bool) -> El {
    let dot = el().size(6.0, 6.0).radius(3.0).fill(tone);
    let dot = if halo { dot.box_shadow(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 3.0, color: tone.alpha(0.18), inset: false }) } else { dot };
    if breathes { dot.looping(LoopSpec::opacity(1.8, 0.0, 0.35, 1.0)) } else { dot }
}

/// Between two facts of a line.
pub(super) fn point(c: &Colors) -> El {
    el().size(3.0, 3.0).radius(1.5).fill(c.text_faint)
}

pub(super) fn duration(span: i64) -> String {
    format::duration(&Words, span)
}

/// Since when a session is at work, or waits for a go.
fn since(session: &Session) -> i64 {
    if asks(session) { session.state_since as i64 } else { session.busy_since.unwrap_or(session.state_since) as i64 }
}

pub(super) fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let board = Board::of(app);
    let page = &app.automations;
    let narrow = !media::is_wide(cx.window_width());
    let inspected = board.picked(narrow).filter(|_| page.view != View::Outside && page.editing.is_none());
    let body = row().key("automations").w_full().h_full().min_h(0.0).gap(sizes::GAP).role("region").label(t().automata.title);
    let main = |cx: &mut Cx<Snowkite>| {
        let main = col().key("auto-main").grow(1.0).min_w(0.0).h_full().min_h(0.0).gap(sizes::GAP).child(head(&board));
        if page.editing.is_some() {
            return main.child(col().key("auto-editor").w_full().grow(1.0).min_h(0.0).child(Editor::view(app, cx)));
        }
        match page.view {
            View::Outside => main.child(outside::draw(&board)),
            View::History => main.child(runs::history(&board)),
            View::List => main.children(watch(&board, narrow)).child(automations(&board, inspected.map(|trigger| trigger.id.as_str()), cx)),
        }
    };
    if narrow {
        return match inspected {
            Some(trigger) => body.child(inspector::draw(&board, trigger, true).grow(1.0).min_w(0.0)),
            None => body.child(main(cx)),
        };
    }
    let side = if cx.window_width() > ROOMY { 416.0 } else { 352.0 };
    body.child(main(cx)).children(inspected.map(|trigger| inspector::draw(&board, trigger, false).w(side).grow(0.0)))
}

fn head(board: &Board) -> El {
    let c = &board.theme.colors;
    let (app, state) = (board.app, board.state);
    let page = &app.automations;
    let words = &t().automata.board;
    let small = |words: String, ink: Color| digits(text(words).font(sizes::SMALL).color(ink).nowrap());
    let strong = |words: String| digits(text(words).font(sizes::LABEL).color(c.text_secondary).nowrap());
    let mut line = row().key("auto-head").w_full().h(48.0).pl(16.0).pr(10.0).gap(10.0).items_center().radius(sizes::RADIUS_LG).fill(c.head).border(1.0, c.border);
    line = line.child(text(t().automata.title).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text).nowrap().role("heading"));
    if board.paused() {
        let pill =
            row().key("auto-paused").h(20.0).px(7.0).gap(4.0).items_center().radius(sizes::RADIUS_SM).fill(c.permission.alpha(0.14)).role("status").label(words.all_paused_short);
        let pill = pill
            .child(icons::sized(icons::pause(), sizes::ICON_XS).color(c.permission))
            .child(text(words.all_paused_short).font(sizes::SMALL).color(c.permission).nowrap().a11y_hidden());
        line = line.child(pill.help(words.all_paused));
        if can_set(&app.state.store, "automataPaused") {
            let resume = Button::new("auto-resume", words.resume_all).icon(icons::play()).on_press(|app: &mut Snowkite, tx: &mut Tx| pause_all(app, false, tx));
            line = line.child(resume.build(board.theme));
        }
    } else if state.triggers.is_empty() {
        line = line.child(text(words.intro).font(sizes::SMALL).color(c.text_muted).wrap().shrink());
    } else {
        let active = state.triggers.iter().filter(|trigger| trigger.input.enabled).count();
        let live = state.triggers.iter().filter(|trigger| !board.working(&trigger.id).is_empty() || board.script(&trigger.id).is_some()).count();
        let next = state.triggers.iter().filter_map(|trigger| board.next(trigger)).min();
        let mut summary = row().shrink().min_w(0.0).gap(8.0).items_center().clip_x().child(strong((words.summary.active)(active as f64)));
        if live > 0 {
            let live = text((words.summary.live)(live as f64)).font(sizes::LABEL).color(c.working).nowrap();
            summary = summary.child(point(c)).child(row().px(3.0).gap(6.0).items_center().child(dot(c.working, true, true)).child(live));
        }
        if let Some(next) = next {
            summary = summary.child(point(c)).child(small(words.summary.next.to_owned(), c.text_muted)).child(strong(board.clock.time(next)));
        }
        line = line.child(summary);
    }
    line = line.child(el().grow(1.0));

    let mut views = vec![(View::List, Choice::new("list", words.views.list)), (View::History, Choice::new("history", words.views.history))];
    if board.outside() {
        views.push((View::Outside, Choice::new("outside", t().automata.tabs.runs)));
    }
    if !state.triggers.is_empty() || views.len() > 2 {
        let shown = if page.editing.is_some() { View::List } else { page.view };
        let (keys, views): (Vec<View>, Vec<Choice>) = views.into_iter().unzip();
        let chosen = keys.iter().position(|view| *view == shown);
        let choice = segmented("auto-view", t().automata.title, views, chosen).tabs();
        // what does not fit is the summary's, never a name of these
        line = line.child(row().child(choice.on_choose(move |app: &mut Snowkite, at, tx: &mut Tx| show_view(app, keys[at], tx)).build(board.theme)));
    }
    let manages = board.can("saveTrigger");
    line.children(manages.then(|| new_button(board))).children(page_menu(board, manages))
}

fn create(app: &mut Snowkite, _: &mut Tx) {
    edit(app, Some(Editing { id: None, test: false }));
}

/// The button that makes one: its cross is on the accent.
fn new_button(board: &Board) -> El {
    let c = &board.theme.colors;
    let name = t().automata.board.add;
    let on = board.app.automations.editing.as_ref().is_some_and(|editing| editing.id.is_none());
    let cross = row().size(16.0, 16.0).center().radius(sizes::RADIUS_XS).fill(c.accent).child(icons::sized(icons::plus(), 10.0).color(c.accent_text));
    let body = row().key("auto-new").h(sizes::HEIGHT).pl(6.0).pr(10.0).gap(6.0).items_center().radius(sizes::RADIUS_MD).border(1.0, c.line).cursor(Cursor::Pointer);
    let body = body.hover_fill(c.panel_raised).focus_ring(2.0, 2.0, c.focus);
    let body = if on { body.fill(c.panel_raised) } else { body };
    let ink = if on { c.text } else { c.text_secondary };
    let body = body.child(cross).child(text(name).font(sizes::LABEL).color(ink).nowrap().a11y_hidden());
    headless::Button::new(body).label(name).pressed(on).on_press(create).build()
}

/// The button of a menu.
pub(super) fn more_button(board: &Board, name: &str) -> El {
    icon_button("more", name, icons::more()).tone(Tone::Secondary).build(board.theme)
}

fn page_menu(board: &Board, manages: bool) -> Option<El> {
    let pauses = can_set(&board.app.state.store, "automataPaused");
    (pauses || manages).then(|| {
        menu_under("auto-page", more_button(board, t().automata.board.more), move |app: &Snowkite| {
            let words = &t().automata.board;
            let paused = app.state.store.preferences().and_then(|preferences| preferences.automata_paused).unwrap_or_default();
            let mut menu = MenuItems::new(words.more);
            if pauses {
                let all = Item::new(words.pause_all).key("auto-pause-all").icon(icons::pause()).checked(paused);
                menu = menu.item(all.on_select(move |app: &mut Snowkite, tx| pause_all(app, !paused, tx)));
            }
            if app.automations.view == View::List
                && app.automations.editing.is_none()
                && !app.state.teams.automations().triggers.is_empty()
                && let Some(item) = filed::new_item(app)
            {
                menu = menu.item(item);
            }
            if manages {
                let settings =
                    |section: SettingsSection, row: Option<&'static str>| move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_settings(true, Some(section), row));
                menu = menu
                    .item(Item::new(words.account).key("auto-account").icon(icons::its_me()).on_select(settings(SettingsSection::Accounts, Some("automataAccount"))))
                    .item(Item::new(words.connections).key("auto-connections").icon(icons::message()).on_select(settings(SettingsSection::Connections, None)));
            }
            menu
        })
    })
}

fn dismissed(app: &Snowkite) -> Vec<String> {
    app.state.desk.kept(DISMISSED).and_then(|kept| serde_json::from_value(kept.clone()).ok()).unwrap_or_default()
}

/// What an alert is put aside by: the run it is about, so that the next one that fails is said again.
fn dismiss_key(board: &Board, id: &str) -> String {
    format!("{id}:{}", board.last(id).map_or_else(String::new, |run| run.at.to_string()))
}

fn dismiss(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let board = Board::of(app);
    let mut keys: Vec<String> = board.state.triggers.iter().map(|trigger| dismiss_key(&board, &trigger.id)).collect();
    let before = dismissed(app);
    keys.retain(|key| before.contains(key));
    keys.push(dismiss_key(&board, id));
    app.act(tx, |desk| desk.keep(DISMISSED, keys.into()));
}

/// The three automations to look at first: what waits for a go, what went wrong, what is at work.
fn watch(board: &Board, narrow: bool) -> Option<El> {
    let tones = last_tones(&board.state.runs, board.app.state.sessions());
    let aside = dismissed(board.app);
    let mut found: Vec<(WatchKind, &Trigger)> = board
        .state
        .triggers
        .iter()
        .filter_map(|trigger| {
            let busy = match board.working(&trigger.id).first() {
                Some(session) if asks(session) => Some(Busy::Perm),
                Some(_) => Some(Busy::Work),
                None => board.script(&trigger.id).map(|_| Busy::Work),
            };
            let kind = watch_of(busy, tones.get(trigger.id.as_str()).copied())?;
            (kind != WatchKind::Check || !aside.contains(&dismiss_key(board, &trigger.id))).then_some((kind, trigger))
        })
        .collect();
    found.sort_by_key(|(kind, _)| *kind);
    found.truncate(3);
    if found.is_empty() {
        return None;
    }
    let c = &board.theme.colors;
    let alone = found.len() == 1;
    let items = found.into_iter().enumerate().map(|(at, (kind, trigger))| {
        let item = watched(board, kind, trigger, alone);
        match (at, narrow) {
            (0, _) => item,
            (_, true) => item.border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2),
            (_, false) => item.border_sides([0.0, 0.0, 0.0, 1.0], c.tint_2),
        }
    });
    let frame = if narrow { col() } else { row() };
    let frame = frame.key("auto-watch").w_full().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).border(1.0, c.border);
    let frame = board.app.look.flat_pane(frame, "auto-watch", c.work);
    Some(frame.role("list").label(t().automata.board.watch.title).children(items.collect::<Vec<_>>()))
}

fn watched(board: &Board, kind: WatchKind, trigger: &Trigger, alone: bool) -> El {
    let c = &board.theme.colors;
    let words = &t().automata.board.watch;
    let id = trigger.id.as_str();
    let key = |what: &str| format!("watch-{id}-{what}");
    let busy = board.working(id).first().copied();
    let script = board.script(id).filter(|_| kind == WatchKind::Work && busy.is_none());
    let last = board.last(id);
    let session = last.and_then(|run| board.session(run));
    let status = last.map(|run| board.status(run));
    let tone = match (kind, status) {
        (WatchKind::Check, Some(status)) => tone_of(status),
        (WatchKind::Ask, _) => RunTone::Ask,
        _ => RunTone::Live,
    };
    let now = board.clock.now;
    let said = match (kind, last, busy, script) {
        (WatchKind::Check, Some(run), ..) => format!("{} · {}", capitalized(outcome_words(board.status(run))), board.clock.day_and_time(run.at as i64)),
        (_, _, Some(session), _) => format!("{} · {}", if kind == WatchKind::Ask { words.ask } else { words.work }, (words.since)(&duration(now - since(session)))),
        (.., Some(run)) => format!("{} · {}", t().automata.board.detail.script_working, (words.since)(&duration(now - run.at as i64))),
        _ => String::new(),
    };

    let small = |what: &str, name: &str| Button::new(key(what), name).small();
    let opens = |button: Button, session: &Session| {
        let id = session.id.clone();
        button.on_press(move |app: &mut Snowkite, tx: &mut Tx| follow(app, &id, tx)).build(board.theme)
    };
    let mut actions = vec![];
    match (kind, busy) {
        (WatchKind::Ask, Some(session)) => actions.push(opens(small("reply", words.reply).tone(Tone::Primary), session)),
        (WatchKind::Check, _) => {
            if board.can("runTrigger") {
                let id = id.to_owned();
                actions.push(small("retry", words.retry).icon(icons::refresh()).on_press(move |app: &mut Snowkite, tx: &mut Tx| run_now(app, &id, tx)).build(board.theme));
            }
            actions.extend(session.map(|session| opens(small("see", words.see_run).tone(Tone::Quiet), session)));
        }
        (WatchKind::Work, Some(session)) => {
            actions.push(opens(small("open", t().automata.board.detail.open).icon(icons::message()), session));
            if board.can("runTrigger") {
                let id = session.id.clone();
                let stop = small("stop", t().automata.triggers.stop).tone(Tone::Quiet).disabled(session.state == SessionState::Starting);
                actions.push(stop.on_press(move |app: &mut Snowkite, tx: &mut Tx| interrupt(app, &id, tx)).build(board.theme));
            }
        }
        _ => {}
    }
    if let Some(run) = script.filter(|_| board.can("cancelTriggerRun")) {
        let id = run.id.clone();
        actions.push(small("stop", t().automata.triggers.stop).tone(Tone::Quiet).on_press(move |app: &mut Snowkite, tx: &mut Tx| cancel(app, &id, tx)).build(board.theme));
    }
    let actions = (!actions.is_empty()).then(|| row().gap(6.0).items_center().children(actions));

    let name = text(trigger.input.name.clone()).font(MEDIUM).color(c.text).truncate().shrink().a11y_hidden();
    let name = row()
        .key(key("name"))
        .max_w_full()
        .gap(8.0)
        .pl(3.0)
        .items_center()
        .cursor(Cursor::Pointer)
        .focus_ring(2.0, 2.0, c.focus)
        .child(dot(tone_color(tone, c), tone == RunTone::Live, false))
        .child(name);
    let picked = id.to_owned();
    let name = headless::Button::new(name).label(trigger.input.name.clone()).on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, &picked, false, tx)).build();
    let said = digits(text(said.clone()).font(sizes::SMALL).color(c.text_muted).truncate().w_full()).help_when_truncated(said);
    let mut told = col().grow(1.0).min_w(0.0).gap(2.0).child(row().w_full().child(name)).child(said);
    let mut item = row().key(key("item")).grow(1.0).flex_basis(0.0).min_w(0.0).px(16.0).py(14.0).gap(12.0).role("listitem").label(trigger.input.name.clone()).hover_group();
    item = item.child(trigger_tile(board.app, trigger, 28.0, c.text_secondary, None));
    if alone {
        item = item.items_center().child(told).children(actions);
    } else {
        told = told.children(actions.map(|actions| actions.pt(6.0)));
        item = item.items_start().child(told);
    }
    if kind == WatchKind::Check {
        let id = id.to_owned();
        let close = icon_button(key("close"), (words.dismiss)(&trigger.input.name), icons::close()).small().help(words.dismiss_title);
        let close = close.on_press(move |app: &mut Snowkite, tx: &mut Tx| dismiss(app, &id, tx)).build(board.theme);
        item = item.pr(40.0).child(row().pin(None, Some(8.0), Some(8.0), None).group_opacity(0.0, 1.0).child(close));
    }
    item
}

fn automations(board: &Board, shown: Option<&str>, cx: &mut Cx<Snowkite>) -> El {
    let roomy = cx.window_width() > ROOMY;
    let state = board.state;
    let words = &t().automata;
    let app = board.app;
    let tones = last_tones(&state.runs, app.state.sessions());
    let fits = |filter, trigger: &Trigger| matches_filter(filter, trigger, tones.get(trigger.id.as_str()).copied());
    let manages = board.can("saveTrigger");
    let mut list = card(board, "auto-list");
    if !state.triggers.is_empty() {
        let names = &words.board.filters;
        let names = [("all", names.all), ("cron", names.cron), ("webhook", names.webhook), ("paused", names.paused), ("check", names.check)];
        let count = |at: usize| state.triggers.iter().filter(|trigger| fits(FILTERS[at], trigger)).count();
        let there: Vec<usize> = (0..FILTERS.len()).filter(|&at| at == 0 || at == app.automations.filter || count(at) > 0).collect();
        let choices = there.iter().map(|&at| Choice::new(names[at].0, names[at].1).count(count(at).to_string(), at == 4 && count(at) > 0)).collect();
        let chosen = there.iter().position(|&at| at == app.automations.filter);
        let choice = segmented("auto-filter", words.board.filters_label, choices, chosen).on_choose(move |app: &mut Snowkite, at, _: &mut Tx| app.automations.filter = there[at]);
        let sort = Button::new("auto-sort", if app.automations.by_name { words.board.sort.name } else { words.board.sort.next })
            .icon(icons::arrows())
            .tone(Tone::Quiet)
            .help(words.board.sort_hint);
        let sort = sort.on_press(|app: &mut Snowkite, _: &mut Tx| app.automations.by_name = !app.automations.by_name);
        list = list.child(filters(board).child(choice.build(board.theme)).child(el().grow(1.0)).child(sort.build(board.theme)));
    }
    let sorted: Vec<&Trigger> = board.sorted().into_iter().filter(|trigger| fits(filter(app), trigger)).collect();
    let ids: Vec<&str> = sorted.iter().map(|trigger| trigger.id.as_str()).collect();
    let empty = &t().common.empty;
    let mut body = col().w_full().px(6.0).py(6.0).gap(2.0);
    body = match (sorted.is_empty(), state.triggers.is_empty()) {
        (false, _) => body.children(filed::draw(app, &ids, words.title, "list", |id| {
            sorted.iter().find(|trigger| trigger.id == id).map_or_else(el, |trigger| line(board, trigger, shown == Some(id), roomy, manages))
        })),
        (_, false) => body.child(frames::empty(icons::search(), empty.automata_filtered.title, Some(empty.automata_filtered.text), board.theme)),
        _ => {
            let first = manages.then(|| Button::new("auto-first", words.room.add).icon(icons::plus()).tone(Tone::Primary).on_press(create).build(board.theme));
            let blank = empty_in_halo(app, "auto-empty", icons::automaton(), empty.automata.title, Some(empty.automata.text), false, cx).children(first);
            body.child(blank)
        }
    };
    let rows = scrolled("auto-rows", body.children(deleted(board)));
    list.child(if sorted.is_empty() { rows } else { filed::area(app, "auto-rows", rows, words.title) })
}

/// What an automation starts: its model, its script or its pipeline.
fn starts(board: &Board, trigger: &Trigger) -> (El, String) {
    let input = &trigger.input;
    if input.script.as_ref().is_some_and(|script| script.only) {
        return (icons::terminal(), t().automata.board.detail.script.to_owned());
    }
    if !input.team.is_empty() {
        return (icons::pipeline(), team_name(board, trigger).to_owned());
    }
    let effort = input.effort.as_str();
    (icons::agent(), if effort.is_empty() { family_of(&input.model) } else { format!("{} · {effort}", family_of(&input.model)) })
}

pub(super) fn team_name<'a>(board: &Board<'a>, trigger: &Trigger) -> &'a str {
    let team = board.app.state.teams.pipelines().teams.iter().find(|team| team.id == trigger.input.team);
    team.map_or(t().automata.triggers.errors.team, |team| &team.input.name)
}

fn chip(icon: El, words: &str, c: &Colors) -> El {
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    let body = row().h(22.0).px(8.0).gap(5.0).items_center().radius(sizes::RADIUS_SM).fill(c.tint_1).box_shadow(edge);
    body.child(icons::sized(icon, sizes::ICON_XS).color(c.text_muted)).child(text(words.to_owned()).font(sizes::SMALL).color(c.text_muted).nowrap())
}

/// When it starts next, or since when it is at work: what is drawn, and what is said.
fn next(board: &Board, trigger: &Trigger, roomy: bool) -> (Vec<El>, String) {
    let c = &board.theme.colors;
    let words = &t().automata.board;
    let now = board.clock.now;
    let small = |words: String| digits(text(words).font(sizes::SMALL).color(c.text_muted).nowrap());
    let live = |tone: Color, name: String, since: String| {
        let name_el = row().px(3.0).gap(6.0).items_center().child(dot(tone, true, true)).child(text(name.clone()).font(MEDIUM).color(tone).nowrap());
        (vec![name_el, small(since.clone())], format!("{name} {since}"))
    };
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
        return (vec![chip(icons::pause(), words.filters.paused, c)], words.filters.paused.to_owned());
    }
    if trigger.input.kind == TriggerKind::Webhook {
        // where there is room, its schedule says it already
        return (if roomy { vec![] } else { vec![chip(icons::webhook(), words.on_call, c)] }, words.on_call.to_owned());
    }
    if board.paused() {
        return (vec![small("-".to_owned())], words.all_paused_short.to_owned());
    }
    let Some(at) = board.next(trigger) else { return (vec![], String::new()) };
    let (time, day) = (board.clock.time(at), upcoming(board, at));
    let said = format!("{time} {day}");
    (vec![digits(text(time).font(MEDIUM).color(c.text).nowrap()), small(day)], said)
}

/// "in 3 h", then the day once it is more than a day away.
pub(super) fn upcoming(board: &Board, at: i64) -> String {
    let left = at - board.clock.now;
    if left < DAY { (t().automata.board.r#in)(&duration(left)) } else { board.clock.day(at) }
}

fn line(board: &Board, trigger: &Trigger, on: bool, roomy: bool, manages: bool) -> El {
    let c = &board.theme.colors;
    let words = &t().automata.triggers;
    let (id, input) = (&trigger.id, &trigger.input);
    let key = format!("auto-{id}");
    let live = match board.working(id).first() {
        Some(session) if asks(session) => Some(c.permission),
        Some(_) => Some(c.working),
        None => board.script(id).map(|_| c.working),
    };
    let ink = if input.enabled { c.text } else { c.text_muted };
    let (icon, starts) = starts(board, trigger);
    let schedule = board.clock.schedule(input);
    let (next, next_said) = next(board, trigger, roomy);

    let name = text(input.name.clone()).font(MEDIUM).color(ink).truncate().a11y_hidden();
    let name = row().key(format!("{key}-name")).max_w_full().cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).child(name);
    let picked = id.clone();
    let name = headless::Button::new(name).label(input.name.clone()).on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, &picked, false, tx)).build();
    let starts_line = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(icons::sized(icon, sizes::ICON_XS).color(c.text_muted))
        .child(text(starts.clone()).font(sizes::SMALL).color(c.text_muted).truncate().shrink());
    let named = col().grow(1.2).flex_basis(0.0).min_w(if roomy { 144.0 } else { 0.0 }).gap(1.0).child(row().w_full().child(name)).child(starts_line);

    let mut body = row().w_full().min_h(50.0).pl(10.0).pr(12.0).gap(14.0).items_center().radius(sizes::RADIUS_MD).cursor(Cursor::Pointer);
    body = if on { body.fill(c.tint_2).current(Current::True) } else { body.hover_fill(c.tint_1) };
    body = body.role("listitem").label([input.name.as_str(), &starts, &schedule, &next_said].into_iter().filter(|each| !each.is_empty()).collect::<Vec<_>>().join(", "));
    let tile = trigger_tile(board.app, trigger, 28.0, c.text_secondary, live);
    body = body.child(if input.enabled { tile } else { tile.opacity(0.5) }).child(named);
    if roomy {
        let when = text(schedule.clone()).font(sizes::SMALL).color(c.text_secondary).truncate().shrink();
        let when = row().grow(1.0).flex_basis(0.0).min_w(128.0).gap(6.0).items_center().child(icons::sized(kind_icon(trigger), sizes::ICON_SM).color(c.text_muted)).child(when);
        body = body.child(when.help(schedule)).child(squares(board, id));
    }
    body = body.child(row().w(152.0).gap(8.0).items_center().justify_end().children(next));
    let mut end = row().w(28.0).justify_end();
    if manages {
        let id = id.clone();
        end = end.child(
            switch(format!("{key}-on"), if input.enabled { words.pause } else { words.resume }, input.enabled)
                .on_change(move |app: &mut Snowkite, _, tx: &mut Tx| toggle(app, &id, tx))
                .build(board.theme),
        );
    }
    let picked = id.clone();
    let body = body.child(end).on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, &picked, false, tx));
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
                    .on_select(move |app: &mut Snowkite, _| edit(app, Some(Editing { id: Some(own.clone()), test: false }))),
            )
            .item(Item::new(name).key("auto-toggle").icon(icon).on_select(move |app: &mut Snowkite, tx| toggle(app, &turned, tx)));
    }
    if trigger.input.kind == TriggerKind::Webhook {
        let id = of();
        menu = menu.item(Item::new(detail.copy_hook).key("auto-hook").icon(icons::copy()).on_select(move |app: &mut Snowkite, tx| copy_hook(app, &id, tx)));
    }
    if let Some(item) = filed::menu_item(app, id) {
        menu = menu.item(item);
    }
    if manages {
        let id = of();
        menu = menu.item(Item::new(words.remove).key("auto-remove").icon(icons::remove()).danger(true).on_select(move |app: &mut Snowkite, tx| remove(app, &id, tx)));
    }
    menu
}

/// Its last five runs, oldest first.
fn squares(board: &Board, trigger: &str) -> El {
    let c = &board.theme.colors;
    let mut five = [None; 5];
    let own = board.runs(trigger).filter(|run| run.source != snowkite_core::protocol::RunSource::Test);
    for (slot, run) in five.iter_mut().rev().zip(own) {
        *slot = Some(board.status(run));
    }
    let square = |status: Option<_>| {
        let one = el().size(6.0, 14.0).radius(2.0);
        let Some(status) = status else { return one.fill(c.tint_2) };
        let fill = match tone_of(status) {
            RunTone::Ok => c.reply.alpha(0.42),
            RunTone::Idle => c.tint_2,
            RunTone::Live => c.working,
            tone => tone_color(tone, c).alpha(0.85),
        };
        one.fill(fill).help(capitalized(outcome_words(status)))
    };
    row().w(46.0).gap(3.0).items_center().children(five.map(square))
}

pub fn author(by: &TriggerAuthor) -> String {
    let words = &t().automata.triggers.authors;
    match by {
        TriggerAuthor::Session { name } => (words.session)(name),
        TriggerAuthor::Messenger { name } => (words.messenger)(name),
        TriggerAuthor::External => words.external.to_owned(),
        TriggerAuthor::Page => words.page.to_owned(),
        TriggerAuthor::Restore => words.restore.to_owned(),
        TriggerAuthor::Other => "?".to_owned(),
    }
}

/// Those deleted lately, to bring one back.
fn deleted(board: &Board) -> Option<El> {
    if !board.can("saveTrigger") || board.state.deleted.is_empty() {
        return None;
    }
    let c = &board.theme.colors;
    let all = &t().automata.triggers;
    let words = &all.deleted;
    let rows = board.state.deleted.iter().map(|one| {
        let (id, at, name) = (one.trigger.id.clone(), one.at, one.trigger.input.name.clone());
        let by = (words.by)(&author(&one.by), &format::ago(&Words, board.clock.now - at as i64));
        let said = col().grow(1.0).min_w(0.0).gap(1.0);
        let said = said.child(text(name.clone()).font(MEDIUM).color(c.text_muted).truncate()).child(text(by).font(sizes::SMALL).color(c.text_muted).truncate());
        let button = icon_button(format!("restore-{id}"), format!("{} {name}", words.restore), icons::restore()).help((words.restore_hint)(&name));
        let button = button.on_press(move |app: &mut Snowkite, tx: &mut Tx| restore(app, &id, at, tx)).build(board.theme);
        row()
            .key(format!("deleted-{}-{at}", one.trigger.id))
            .w_full()
            .min_h(48.0)
            .gap(14.0)
            .items_center()
            .role("listitem")
            .child(tile(icons::sized(kind_icon(&one.trigger), icon_size(32.0)).color(c.text_faint), 32.0, None, c))
            .child(said)
            .child(button)
    });
    // the page says nothing of a refusal here: without it a press would seem to do nothing
    let refused = board.app.state.teams.trigger_error().map(|error| all.errors.get(error).unwrap_or(all.errors.invalid));
    let refused = refused.map(|why| text(why).font(sizes::SMALL).color(c.error).wrap().w_full().role("alert"));
    let title = row().pb(4.0).child(text(words.title).font(sizes::LABEL).color(c.text_faint).role("heading"));
    let list = col().w_full().role("list").label(words.title).children(rows.collect::<Vec<_>>());
    let body = col().key("auto-deleted").w_full().px(10.0).pt(12.0).gap(4.0).role("region").label(words.title).border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2);
    Some(col().w_full().pt(18.0).child(body.child(title).child(list).children(refused)))
}

/// A folder as the page names it.
pub(super) fn folder_name(path: &str) -> String {
    let short = home_relative(path);
    if short.is_empty() { format::folder_name(path).to_owned() } else { short }
}
