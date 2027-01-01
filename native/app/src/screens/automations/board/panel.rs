//! The panel over the page: what an automation did and what it is set to, or its settings (`automations::editor`).

use rune::{Color, Cx, El, Tx, col, el, row, text};
use snowkite_core::help::format::{folder_name, home_relative};
use snowkite_core::protocol::{RunSource, Session, SessionState, Trigger, TriggerKind};
use snowkite_core::state::teams::board::{RunTone, folder_of, tone_of};
use snowkite_core::state::teams::triggers::run_action;
use snowkite_core::words::t;

use super::clock::{DAY, day_of};
use super::list::{PAGE, tabs};
use super::rows::{TILE, live_dot, live_of, runs_on, team_name, trigger_tile};
use super::runs::{self, tone_color};
use super::watch::lower_first;
use super::{Board, Editing, asks, cancel, close, copy_hook, edit, escapes, follow, interrupt, relist, remove, run_now, show_tab, toggle};
use crate::kit::{Button, Tone, digits, frames, icon_button, switch};
use crate::screens::automations::editor::{Editor, broken_links};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::shared::place;
use crate::screens::shared::sure::{self, Ask};
use crate::theme::sizes;
use crate::{Place, Snowkite, icons};

/// What scrolls in the panel, what an automation did being shown.
pub(super) const BODY: &str = "auto-overview-body";
/// How many days are shown, today last.
const DAYS: i64 = 14;
/// How many runs are, before all are asked for.
const LATEST: usize = 5;

/// The parts of the panel. A new automation has nothing to look at yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    Overview,
    Settings,
    Advanced,
}

const TABS: [Tab; 3] = [Tab::Overview, Tab::Settings, Tab::Advanced];

pub(super) fn draw(board: &Board, cx: &mut Cx<Snowkite>) -> Option<El> {
    let app = board.app;
    let inside = match (app.automations.editing.is_some() && board.can("saveTrigger"), board.picked()) {
        (true, _) => Editor::view(app, cx),
        (_, Some(trigger)) => overview(board, trigger),
        _ => return None,
    };
    // before the field typed in, which would only let the keyboard go
    Some(el().w_full().h_full().on_key_preview(escapes).child(inside))
}

/// What the panel has around each of its parts: the name of an automation, or of a new one (none), what is done with it,
/// and its tabs. `note`: where its saving stands; `making`: what makes a new one.
pub fn shell(app: &Snowkite, trigger: Option<&Trigger>, tab: Tab, note: Option<El>, making: Vec<El>, body: Vec<El>) -> El {
    let board = Board::of(app);
    let theme = board.theme;
    let words = &t().automata.board;
    let names = &words.detail.tabs;
    let manages = board.can("saveTrigger");
    let ends = match trigger {
        Some(trigger) => actions(&board, trigger, manages),
        None => making,
    };
    let mark = trigger.map(|trigger| trigger_tile(app, trigger, TILE, theme.colors.text_secondary, live_of(&board, &trigger.id)));
    let name = match trigger {
        Some(trigger) if trigger.input.name.is_empty() => words.editor.untitled,
        Some(trigger) => &trigger.input.name,
        None => words.add,
    };
    let note_of = |trigger: &Trigger| {
        let folder = folder_name(folder_of(trigger, &app.state.teams.pipelines().teams)).to_owned();
        [folder, lower_first(&board.clock.schedule(&trigger.input))].into_iter().filter(|each| !each.is_empty()).collect::<Vec<_>>().join(", ")
    };
    let title = place::panel_title(mark, name, &trigger.map_or_else(|| words.new_intro.to_owned(), note_of), theme);
    let shown = &TABS[usize::from(trigger.is_none())..];
    let named = shown.iter().map(|tab| match tab {
        Tab::Overview => ("overview", names.overview),
        Tab::Settings => ("settings", names.settings),
        Tab::Advanced => ("advanced", names.advanced),
    });
    let on = shown.iter().position(|each| *each == tab).unwrap_or_default();
    // those of a new one are one less: it has no overview
    let choose =
        if trigger.is_some() { |app: &mut Snowkite, at, tx: &mut Tx| show_tab(app, TABS[at], tx) } else { |app: &mut Snowkite, at, tx: &mut Tx| show_tab(app, TABS[at + 1], tx) };
    let tabs = (trigger.is_none() || manages).then(|| tabs("auto-tab", name, named.collect(), on, theme, choose).px(place::PANEL_SIDE).pt(18.0));
    let key = match tab {
        Tab::Overview => "auto-overview",
        Tab::Settings => "auto-settings",
        Tab::Advanced => "auto-advanced",
    };
    let head = place::panel_head(PAGE, close, note.into_iter().chain(ends), theme);
    let frame = col().key("auto-panel").w_full().h_full().min_h(0.0).role("complementary").label(name.to_owned());
    frame.child(head).child(title).children(tabs).child(place::panel_body(key, body))
}

/// On or off, what else can be asked of it, and its start.
fn actions(board: &Board, trigger: &Trigger, manages: bool) -> Vec<El> {
    let words = &t().automata.triggers;
    let (id, input) = (&trigger.id, &trigger.input);
    let mut all = vec![];
    if manages {
        let own = id.clone();
        let on = switch("auto-side-on", if input.enabled { words.pause } else { words.resume }, input.enabled);
        all.push(on.on_change(move |app: &mut Snowkite, _, tx: &mut Tx| toggle(app, &own, tx)).build(board.theme));
    }
    if manages || input.kind == TriggerKind::Webhook {
        all.push(menu(board, id));
    }
    if board.can("runTrigger") {
        let taken = live_of(board, id).is_some();
        let id = id.clone();
        let run = Button::new("auto-run-now", t().automata.board.detail.run).icon(icons::play()).tone(if taken { Tone::Secondary } else { Tone::Primary }).disabled(taken);
        all.push(run.on_press(move |app: &mut Snowkite, tx: &mut Tx| run_now(app, &id, tx)).build(board.theme));
    }
    all
}

/// What it can also be asked, its deletion among them.
fn menu(board: &Board, id: &str) -> El {
    let own = id.to_owned();
    let more = icon_button("more", t().automata.board.more, icons::more()).build(board.theme);
    menu_under("auto-more", more, move |app: &Snowkite| {
        let words = &t().automata.triggers;
        let detail = &t().automata.board.detail;
        let mut menu = MenuItems::new(t().automata.board.more);
        let board = Board::of(app);
        let Some(trigger) = board.state.triggers.iter().find(|trigger| trigger.id == own) else { return menu };
        if trigger.input.kind == TriggerKind::Webhook {
            let id = own.clone();
            let copied = app.automations.copied.is_copied();
            let copy = Item::new(if copied { detail.hook_copied } else { detail.copy_hook }).key("auto-copy").icon(icons::copy()).close_on_select(false);
            menu = menu.item(copy.on_select(move |app: &mut Snowkite, tx| copy_hook(app, &id, tx)));
            if board.can("saveTrigger") && trigger.input.team.is_empty() && !only_script(trigger) {
                let on = Editing { id: Some(own.clone()), test: true, ..Editing::default() };
                menu = menu.item(Item::new(words.test).key("auto-test-this").icon(icons::test()).on_select(move |app: &mut Snowkite, _| edit(app, Some(on.clone()))));
            }
        }
        if !board.can("saveTrigger") {
            return menu;
        }
        let id = own.clone();
        menu.item(sure::row(
            "auto-delete",
            words.remove,
            Ask::new((t().common.sure.delete)(&trigger.input.name), t().common.sure.delete_yes).said(t().common.sure.automation),
            move |app, tx| remove(app, &id, tx),
        ))
    })
}

fn only_script(trigger: &Trigger) -> bool {
    trigger.input.script.as_ref().is_some_and(|script| script.only)
}

/// The command of its script, when it has one.
fn command_of(trigger: &Trigger) -> Option<&str> {
    let script = trigger.input.script.as_ref()?;
    Some(if script.script.command.is_empty() { t().automata.board.detail.script_hidden } else { &script.script.command })
}

/// A folder as the page names it.
fn folder_words(path: &str) -> String {
    let short = home_relative(path);
    if short.is_empty() { folder_name(path).to_owned() } else { short }
}

fn overview(board: &Board, trigger: &Trigger) -> El {
    let c = &board.theme.colors;
    let words = &t().automata.triggers;
    let detail = &t().automata.board.detail;
    let all = board.app.automations.all_runs;
    let mut body: Vec<El> = standing(board, trigger).map(|state| col().w_full().pt(20.0).child(state)).into_iter().collect();
    body.extend(broken_links(board.app, &trigger.id).map(|broken| col().w_full().pt(12.0).child(broken)));
    if all {
        let empty = &t().common.empty.trigger_runs;
        let list = match board.app.automations.lines.is_empty() {
            true => frames::empty(icons::clock(), empty.title, Some(empty.text), board.theme),
            false => runs::long_list(board.app, "auto-own-runs", false).role("list").label(detail.runs),
        };
        let less = Button::new("auto-less", detail.see_less).tone(Tone::Quiet).on_press(show_all(false)).build(board.theme);
        let rule = text((words.busy_rule)(trigger.input.kind == TriggerKind::Webhook, only_script(trigger))).font(sizes::SMALL).color(c.text_muted).wrap().w_full();
        body.push(place::panel_part(detail.runs, Some(less), col().w_full().gap(8.0).child(frames::block(board.theme).child(list)).child(rule), board.theme));
        return shell(board.app, Some(trigger), Tab::Overview, None, vec![], body);
    }
    body.push(days(board, &trigger.id));

    let own: Vec<_> = board.runs(&trigger.id).collect();
    let shown = &own[..own.len().min(LATEST)];
    let more = (own.len() > LATEST).then(|| Button::new("auto-all", detail.see_all).tone(Tone::Quiet).on_press(show_all(true)).build(board.theme));
    let cancels = board.can("cancelTriggerRun");
    let bare = !shown.iter().any(|run| run_action(run, board.session(run), cancels).is_some());
    let last = match shown.is_empty() {
        true => frames::block(board.theme).child(row().min_h(44.0).px(14.0).items_center().child(text(words.no_runs).font(sizes::BODY).color(c.text_muted))),
        false => frames::block(board.theme).role("list").label(detail.runs).children(shown.iter().enumerate().map(|(at, run)| runs::draw(board, run, None, bare, at == 0))),
    };
    body.push(place::panel_part(detail.runs, more, last, board.theme));

    let only = only_script(trigger);
    let does = command_of(trigger).filter(|_| only).unwrap_or(&trigger.input.prompt);
    let does = text(does.to_owned()).font(if only { sizes::SMALL.mono() } else { sizes::BODY }).color(c.text_secondary).wrap_anywhere().w_full().selectable(true);
    let does = frames::block(board.theme).child(col().key("auto-does").w_full().max_h(224.0).px(14.0).py(12.0).scroll(rune::ScrollSpec::default()).child(does));
    body.push(place::panel_part(detail.what, None, does, board.theme));
    body.push(facts(board, trigger));
    shell(board.app, Some(trigger), Tab::Overview, None, vec![], body)
}

/// What it is doing now, or why it does not start: nothing when it only waits for its time.
fn standing(board: &Board, trigger: &Trigger) -> Option<El> {
    let c = &board.theme.colors;
    let words = &t().automata.triggers;
    let page = &t().automata.board;
    let working = board.working(&trigger.id);
    if let Some(session) = working.first().copied() {
        return Some(at_work(board, session, working.len()));
    }
    if let Some(run) = board.script(&trigger.id) {
        let run = run.id.clone();
        let stop = Button::new("auto-stop", words.stop).icon(icons::stop()).on_press(move |app: &mut Snowkite, tx: &mut Tx| cancel(app, &run, tx));
        let stop = board.can("cancelTriggerRun").then(|| stop.build(board.theme));
        return Some(state(board, Some(c.working), page.detail.script_working.to_owned(), stop.into_iter().collect()));
    }
    let why = if board.paused() { page.all_paused_short } else { page.detail.paused_one };
    (board.paused() || !trigger.input.enabled).then(|| state(board, None, why.to_owned(), vec![]))
}

fn at_work(board: &Board, session: &Session, many: usize) -> El {
    let c = &board.theme.colors;
    let words = &t().automata.triggers;
    let waits = asks(session);
    let told = match (waits, many) {
        (true, _) => (words.asking)(&session.name),
        (_, 2..) => (words.working_many)(many as f64),
        _ => (words.working)(&session.name),
    };
    let mut actions = vec![];
    if board.can("runTrigger") {
        let id = session.id.clone();
        let stop = icon_button("auto-stop", (words.stop_hint)(&session.name), icons::stop()).disabled(session.state == SessionState::Starting);
        actions.push(stop.on_press(move |app: &mut Snowkite, tx: &mut Tx| interrupt(app, &id, tx)).build(board.theme));
    }
    let id = session.id.clone();
    let open = Button::new("auto-open", t().automata.board.detail.open).icon(icons::message());
    actions.push(open.on_press(move |app: &mut Snowkite, tx: &mut Tx| follow(app, &id, tx)).build(board.theme));
    state(board, Some(if waits { c.permission } else { c.working }), told, actions)
}

/// A line over what it did: a point while something is at work (`live`), else the mark of a pause.
fn state(board: &Board, live: Option<Color>, said: String, actions: Vec<El>) -> El {
    let c = &board.theme.colors;
    let mark = live.map_or_else(|| icons::sized(icons::pause(), sizes::ICON_MD).color(c.text_muted), |tone| live_dot(tone, true));
    let said = text(said).font(sizes::BODY).color(c.text).wrap().grow(1.0).min_w(0.0);
    let line = row().w_full().min_h(44.0).pl(14.0).pr(10.0).py(6.0).gap(10.0).items_center().child(mark).child(said);
    frames::block(board.theme).key("auto-state").role("status").child(line.child(row().shrink_by(0.0).gap(8.0).items_center().children(actions)))
}

fn show_all(all: bool) -> impl Fn(&mut Snowkite, &mut Tx) {
    move |app, tx| {
        app.automations.all_runs = all;
        tx.scroll_to_instant(BODY, 0.0, 0.0);
        relist(app);
    }
}

/// The worst end of its runs on each of the last days.
fn days(board: &Board, trigger: &str) -> El {
    const WORST: [RunTone; 5] = [RunTone::Bad, RunTone::Capped, RunTone::Ask, RunTone::Live, RunTone::Ok];
    let c = &board.theme.colors;
    let detail = &t().automata.board.detail;
    let legend = &t().automata.board.day.legend;
    let clock = &board.clock;
    let today = day_of(clock.now, clock.zone);
    let mut found = vec![vec![]; DAYS as usize];
    for run in board.runs(trigger).filter(|run| run.source != RunSource::Test) {
        let index = DAYS - 1 - (today - day_of(run.at as i64, clock.zone));
        if let Some(day) = usize::try_from(index).ok().and_then(|index| found.get_mut(index)) {
            day.push(tone_of(board.status(run)));
        }
    }
    let first = clock.now - (DAYS - 1) * DAY;
    let square = |(index, tones): (usize, &Vec<RunTone>)| {
        let tone = WORST.into_iter().find(|tone| tones.contains(tone));
        let day = clock.short_weekday(first + index as i64 * DAY);
        let one = el().grow(1.0).flex_basis(0.0).h(22.0).radius(4.0).role("img");
        let Some(tone) = tone else { return one.fill(c.tint_2).label(day.clone()).help(day) };
        let ends = match tone {
            RunTone::Ok => legend.ok,
            RunTone::Capped => legend.capped,
            RunTone::Bad => legend.bad,
            RunTone::Ask => legend.ask,
            RunTone::Live | RunTone::Idle => legend.live,
        };
        let said = format!("{day} · {ends}");
        let share = if tone == RunTone::Ok { 0.75 } else { 0.85 };
        one.fill(tone_color(tone, c).alpha(share)).label(said.clone()).help(said)
    };
    let small = |words: String| digits(text(words).font(sizes::CAPTION).color(c.text_faint));
    let ends = row().w_full().child(small(clock.short_day(first))).child(el().grow(1.0)).child(small(detail.today.to_owned()));
    let days = row().w_full().gap(4.0).children(found.iter().enumerate().map(square));
    place::panel_part(detail.days, None, col().w_full().gap(7.0).child(days).child(ends), board.theme)
}

/// What it is set to, in short.
fn facts(board: &Board, trigger: &Trigger) -> El {
    let command = command_of(trigger);
    let c = &board.theme.colors;
    let detail = &t().automata.board.detail;
    let (input, only) = (&trigger.input, only_script(trigger));
    let agentic = input.team.is_empty() && !only;
    let plain = |words: String, code: bool| text(words).font(if code { sizes::SMALL.mono() } else { sizes::SMALL }).color(c.text).truncate().shrink();
    let mut facts: Vec<(&str, El, Option<String>)> = vec![];

    let (icon, starts) = if only {
        (icons::terminal(), detail.a_script.to_owned())
    } else if input.team.is_empty() {
        (icons::agent(), (detail.session)(&runs_on(input, board.preferences())))
    } else {
        (icons::pipeline(), team_name(board, trigger).to_owned())
    };
    let effort = input.effort.as_str();
    let effort = (agentic && !effort.is_empty()).then(|| text(format!("· {effort}")).font(sizes::SMALL.mono()).color(c.text).nowrap());
    let starts = row().shrink().min_w(0.0).gap(6.0).items_center().child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted)).child(plain(starts, false)).children(effort);
    facts.push((detail.launches, starts, None));
    if let Some(command) = command.filter(|_| !only) {
        facts.push((detail.condition, plain(command.to_owned(), true), Some(command.to_owned())));
    }
    let accounts = board.app.state.accounts.accounts();
    if accounts.len() > 1 && !only && input.provider.is_none() {
        let preferences = board.preferences();
        let set = [Some(&input.account), preferences.and_then(|all| all.automata_account.as_ref()), preferences.and_then(|all| all.default_account.as_ref())];
        let id = set.into_iter().flatten().find(|id| !id.is_empty()).map_or("main", String::as_str);
        let account = accounts.iter().find(|account| account.id == id || (id == "main" && account.id.is_empty()));
        let name = account.map(|account| if account.name.is_empty() { t().common.accounts.main } else { &account.name });
        facts.push((t().common.accounts.session, plain(name.unwrap_or(t().automata.triggers.fields.account_default).to_owned(), false), None));
    }
    if input.team.is_empty() {
        let own = input.script.as_ref().map(|script| &script.cwd).filter(|cwd| only && !cwd.is_empty());
        let folder = own.unwrap_or(&input.cwd);
        facts.push((detail.folder, plain(folder_words(folder), true), None));
    }
    if !input.role.is_empty() && !only {
        facts.push((detail.role, plain(input.role.clone(), false), None));
    }
    let script_minutes = input.script.as_ref().filter(|_| only).map(|script| script.script.minutes);
    let minutes = script_minutes.or((input.max_minutes > 0).then_some(input.max_minutes)).map(|minutes| format!("{minutes} min"));
    let cost = (input.max_cost > 0.0 && !only).then(|| format!("{} $", input.max_cost));
    let caps = [minutes, cost].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    facts.push((detail.cap, plain(if caps.is_empty() { detail.no_cap.to_owned() } else { caps }, false), None));

    let bots: Vec<&str> = board.state.messengers.iter().filter(|bot| input.messengers.contains(&bot.id)).map(|bot| bot.name.as_str()).collect();
    // a script run alone is only reported when it goes wrong
    let told = if input.notify_done && !only { format!("{} {}", detail.notify_issue, detail.notify_done) } else { detail.notify_issue.to_owned() };
    let told = if bots.is_empty() { detail.notify_none.to_owned() } else { format!("{}, {told}", bots.join(", ")) };
    facts.push((detail.notify, plain(told, false), None));
    if agentic {
        let rules = &input.allowed_tools;
        facts.push((detail.tools, plain((detail.tools_count)(rules.len() as f64), false), (!rules.is_empty()).then(|| rules.join("\n"))));
    }

    let rows = facts.into_iter().enumerate().map(|(at, (name, value, help))| {
        let line = row().w_full().min_h(40.0).px(14.0).gap(16.0).items_center().child(text(name.to_owned()).font(sizes::SMALL).color(c.text_muted).nowrap());
        let value = row().grow(1.0).min_w(0.0).justify_end().child(value);
        let line = line.child(match help {
            Some(help) => value.help(help),
            None => value,
        });
        if at == 0 { line } else { line.border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2) }
    });
    place::panel_part(detail.settings, None, frames::block(board.theme).children(rows.collect::<Vec<_>>()), board.theme)
}
