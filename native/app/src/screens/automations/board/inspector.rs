//! The automation picked: its state, its last days, what it does, its settings and its runs.

use atrium_core::protocol::{Session, SessionState, Trigger, TriggerKind};
use atrium_core::state::teams::board::{RunTone, needs_check, tone_of};
use atrium_core::words::t;
use rune::{Color, Cursor, El, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;

use super::clock::{DAY, day_of};
use super::list::{card, dot, family_of, folder_name, kind_icon, more_button, point, scrolled, team_name, trigger_tile, upcoming};
use super::runs::{self, MEDIUM, tone_color};
use super::{Board, Editing, asks, cancel, copy_hook, edit, follow, interrupt, relist, remove, run_now, toggle};
use crate::kit::{Button, Tone, digits, frames, icon_button, switch};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::theme::sizes;
use crate::{Atrium, icons};

/// How many days are shown, today last.
const DAYS: i64 = 14;
/// How many runs are, before all are asked for.
const LATEST: usize = 5;

fn only_script(trigger: &Trigger) -> bool {
    trigger.input.script.as_ref().is_some_and(|script| script.only)
}

pub(super) fn draw(board: &Board, trigger: &Trigger, narrow: bool) -> El {
    let page = &board.app.automations;
    let body = if page.all_runs { all_runs(board, trigger) } else { overview(board, trigger) };
    // the same body for two automations would keep the place where the first was read
    card(board)
        .key("auto-side")
        .h_full()
        .role("complementary")
        .label(trigger.input.name.clone())
        .child(head(board, trigger, narrow))
        .child(scrolled("auto-body", body.px(14.0).pt(12.0).pb(16.0)))
}

fn head(board: &Board, trigger: &Trigger, narrow: bool) -> El {
    let c = &board.theme.colors;
    let words = &t().automata.triggers;
    let detail = &t().automata.board.detail;
    let (id, input) = (&trigger.id, &trigger.input);
    let working = board.working(id);
    let busy = working.first().copied();
    let script = board.script(id).filter(|_| busy.is_none());
    let live = match busy {
        Some(session) if asks(session) => Some(c.permission),
        Some(_) => Some(c.working),
        None => script.map(|_| c.working),
    };
    let manages = board.can("saveTrigger");
    let hook = input.kind == TriggerKind::Webhook;
    let only = only_script(trigger);

    let mut title = row().w_full().gap(12.0).items_center();
    if narrow {
        let back = |app: &mut Atrium, _: &mut Tx| app.automations.chosen = None;
        title = title.child(icon_button("auto-back", detail.back, icons::back()).on_press(back).build(board.theme));
    }
    let what = if only { detail.script.to_owned() } else { some(team_name(board, trigger), !input.team.is_empty()).map_or_else(|| family_of(&input.model), str::to_owned) };
    let small = |words: String| text(words).font(sizes::SMALL).color(c.text_muted).truncate().shrink();
    let facts = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(icons::sized(kind_icon(trigger), sizes::ICON_XS).color(c.text_muted))
        .child(small(board.clock.schedule(input)))
        .child(point(c))
        .child(small(what));
    let name = text(input.name.clone()).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text).truncate().role("heading").help_when_truncated(input.name.clone());
    title = title.child(trigger_tile(board, trigger, 36.0, c.text_secondary, live)).child(col().grow(1.0).min_w(0.0).gap(2.0).child(name).child(facts));
    if manages {
        let id = id.clone();
        let on = switch("auto-side-on", if input.enabled { words.pause } else { words.resume }, input.enabled);
        title = title.child(on.on_change(move |app: &mut Atrium, _, tx: &mut Tx| toggle(app, &id, tx)).build(board.theme));
    }

    let mut actions = row().w_full().gap(8.0).items_center();
    if board.can("runTrigger") {
        let taken = busy.is_some() || script.is_some();
        let id = id.clone();
        let run = Button::new("auto-run-now", words.run_now).icon(icons::play()).tone(if taken { Tone::Secondary } else { Tone::Primary }).disabled(taken);
        actions = actions.child(run.on_press(move |app: &mut Atrium, tx: &mut Tx| run_now(app, &id, tx)).build(board.theme));
    }
    let opens = |id: &str, test: bool| {
        let on = Editing { id: Some(id.to_owned()), test };
        move |app: &mut Atrium, _: &mut Tx| edit(app, Some(on.clone()))
    };
    if manages && hook && input.team.is_empty() && !only {
        actions = actions.child(Button::new("auto-test", words.test).icon(icons::test()).on_press(opens(id, true)).build(board.theme));
    }
    actions = actions.child(el().grow(1.0));
    if manages {
        let pencil = icon_button("auto-edit-this", detail.edit, icons::pencil()).on_press(opens(id, false)).build(board.theme).border(1.0, c.border);
        actions = actions.child(pencil).child(menu(board, id));
    }
    let strip = match (busy, script) {
        (Some(session), _) => session_strip(board, session, working.len()),
        (None, Some(run)) => {
            let id = run.id.clone();
            let stop = Button::new("auto-stop", words.stop).icon(icons::stop()).tone(Tone::Quiet).on_press(move |app: &mut Atrium, tx: &mut Tx| cancel(app, &id, tx));
            state(board, c.working, true, said(board, detail.script_working.to_owned())).children(board.can("cancelTriggerRun").then(|| stop.build(board.theme)))
        }
        _ => idle_strip(board, trigger, hook),
    };
    col().w_full().px(14.0).pt(14.0).pb(12.0).gap(12.0).border_sides([0.0, 0.0, 1.0, 0.0], c.tint_2).child(title).child(actions).child(strip)
}

fn some(words: &str, there: bool) -> Option<&str> {
    there.then_some(words)
}

/// What it can also be asked, its deletion by two presses.
fn menu(board: &Board, id: &str) -> El {
    let own = id.to_owned();
    let button = menu_under("auto-more", more_button(board, t().automata.board.more), move |app: &Atrium| {
        let words = &t().automata.triggers;
        let detail = &t().automata.board.detail;
        let mut menu = MenuItems::new(t().automata.board.more);
        let Some(trigger) = app.state.teams.automations().triggers.iter().find(|trigger| trigger.id == own) else { return menu };
        if trigger.input.kind == TriggerKind::Webhook {
            let id = own.clone();
            let copied = app.automations.copied.is_copied();
            let copy = Item::new(if copied { detail.hook_copied } else { detail.copy_hook }).key("auto-copy").icon(icons::copy()).close_on_select(false);
            menu = menu.item(copy.on_select(move |app: &mut Atrium, tx| copy_hook(app, &id, tx)));
        }
        let id = own.clone();
        let sure = app.automations.removing;
        let gone = Item::new(if sure { words.confirm_remove } else { words.remove }).key("auto-delete").icon(icons::remove()).danger(true).close_on_select(sure);
        menu.item(gone.on_select(move |app: &mut Atrium, tx| {
            if sure {
                remove(app, &id, tx);
            }
            app.automations.removing = !sure;
        }))
    });
    // opened again, it asks again
    button.chain_on_press(|app: &mut Atrium, _: &mut Tx| app.automations.removing = false)
}

fn said(board: &Board, words: String) -> El {
    let c = &board.theme.colors;
    text(words.clone()).font(sizes::SMALL).color(c.text_secondary).truncate().shrink().help_when_truncated(words)
}

/// The line that says where it stands.
fn state(board: &Board, tone: Color, busy: bool, words: El) -> El {
    let c = &board.theme.colors;
    let line =
        row().key("auto-state").w_full().min_h(36.0).pl(10.0).pr(4.0).py(4.0).gap(8.0).items_center().radius(sizes::RADIUS_MD).fill(c.canvas).border(1.0, c.tint_2).role("status");
    line.child(dot(tone, false, busy)).child(row().grow(1.0).min_w(0.0).child(words))
}

fn session_strip(board: &Board, session: &Session, many: usize) -> El {
    let c = &board.theme.colors;
    let words = &t().automata.triggers;
    let waits = asks(session);
    let told = match (waits, many) {
        (true, _) => (words.asking)(&session.name),
        (_, 2..) => (words.working_many)(many as f64),
        _ => (words.working)(&session.name),
    };
    let id = session.id.clone();
    let open =
        Button::new("auto-open", t().automata.board.detail.open).icon(icons::message()).tone(Tone::Quiet).on_press(move |app: &mut Atrium, tx: &mut Tx| follow(app, &id, tx));
    let id = session.id.clone();
    let stop = icon_button("auto-stop", (words.stop_hint)(&session.name), icons::stop()).disabled(session.state == SessionState::Starting);
    let stop = stop.on_press(move |app: &mut Atrium, tx: &mut Tx| interrupt(app, &id, tx));
    let strip = state(board, if waits { c.permission } else { c.working }, !waits, said(board, told)).child(open.build(board.theme));
    strip.children(board.can("runTrigger").then(|| stop.build(board.theme)))
}

fn idle_strip(board: &Board, trigger: &Trigger, hook: bool) -> El {
    let c = &board.theme.colors;
    let words = &t().automata.board;
    let detail = &words.detail;
    if board.paused() || !trigger.input.enabled {
        let why = if board.paused() { words.all_paused_short } else { detail.paused_one };
        return state(board, c.text_faint, false, said(board, why.to_owned()));
    }
    if hook {
        let copied = board.app.automations.copied.is_copied();
        let id = trigger.id.clone();
        let copy = Button::new("auto-copy-hook", if copied { detail.hook_copied } else { detail.copy_hook }).icon(icons::copy()).tone(Tone::Quiet);
        let copy = copy.on_press(move |app: &mut Atrium, tx: &mut Tx| copy_hook(app, &id, tx)).build(board.theme);
        return state(board, c.reply, false, said(board, detail.waiting_hook.to_owned())).child(copy);
    }
    let Some(next) = board.next(trigger) else { return state(board, c.reply, false, said(board, t().automata.triggers.fields.no_next.to_owned())) };
    let part = |words: String, font, ink| digits(text(words).font(font).color(ink).nowrap());
    let line = row().child(part(format!("{}\u{a0}", words.stats.next), sizes::SMALL, c.text_secondary)).child(part(board.clock.time(next), sizes::LABEL, c.text));
    state(board, c.reply, false, line.child(part(format!(", {}", upcoming(board, next)), sizes::SMALL, c.text_secondary)))
}

fn block(board: &Board, name: &str, link: Option<El>) -> El {
    let title = text(name.to_owned()).font(sizes::LABEL).color(board.theme.colors.text_muted).role("heading");
    let title = row().w_full().items_center().child(title).child(el().grow(1.0)).children(link);
    col().w_full().gap(6.0).role("region").label(name.to_owned()).child(title)
}

fn link(board: &Board, key: &str, name: &str, press: impl Fn(&mut Atrium, &mut Tx) + 'static) -> El {
    let c = &board.theme.colors;
    let words = text(name.to_owned()).font(sizes::LABEL).color(c.text_secondary).group_color(c.text).a11y_hidden();
    let body = row().key(key.to_owned()).cursor(Cursor::Pointer).hover_group().radius(sizes::RADIUS_XS).focus_ring(2.0, 2.0, c.focus).child(words);
    headless::Button::new(body).label(name.to_owned()).on_press(press).build()
}

fn note(board: &Board, words: String) -> El {
    text(words).font(sizes::SMALL).color(board.theme.colors.text_faint).wrap().w_full()
}

fn show_all(all: bool) -> impl Fn(&mut Atrium, &mut Tx) {
    move |app, tx| {
        app.automations.all_runs = all;
        tx.scroll_to_instant("auto-body", 0.0, 0.0);
        relist(app);
    }
}

fn all_runs(board: &Board, trigger: &Trigger) -> El {
    let detail = &t().automata.board.detail;
    let words = &t().automata.triggers;
    let empty = &t().common.empty.trigger_runs;
    let list = if board.app.automations.lines.is_empty() {
        frames::empty(icons::clock(), empty.title, Some(empty.text), board.theme)
    } else {
        runs::long_list(board.app, "auto-own-runs", false).role("list").label(detail.runs)
    };
    let less = link(board, "auto-less", detail.see_less, show_all(false));
    let rule = (words.busy_rule)(trigger.input.kind == TriggerKind::Webhook, only_script(trigger));
    col().w_full().child(block(board, detail.runs, Some(less)).child(list).child(note(board, rule)))
}

fn overview(board: &Board, trigger: &Trigger) -> El {
    let c = &board.theme.colors;
    let detail = &t().automata.board.detail;
    let input = &trigger.input;
    let only = only_script(trigger);

    let mut what = block(board, detail.what, None);
    if !input.team.is_empty() {
        let line = row().w_full().child(text(format!("{}:\u{a0}", detail.pipeline)).font(sizes::BODY).color(c.text_muted).nowrap());
        what = what.child(line.child(text(team_name(board, trigger).to_owned()).font(MEDIUM).color(c.text).truncate().shrink()));
    }
    let command = input.script.as_ref().map(|script| if script.script.command.is_empty() { detail.script_hidden } else { &script.script.command });
    let does = command.filter(|_| only).unwrap_or(&input.prompt);
    let does = text(does.to_owned()).font(if only { sizes::SMALL.mono() } else { sizes::SMALL }).color(c.text).wrap_anywhere().w_full().selectable(true);
    what = what.child(col().w_full().px(12.0).py(10.0).radius(sizes::RADIUS_MD).fill(c.canvas).border(1.0, c.tint_2).child(does));

    let own: Vec<_> = board.runs(&trigger.id).collect();
    let shown = &own[..own.len().min(LATEST)];
    let more = (own.len() > LATEST).then(|| link(board, "auto-all", detail.see_all, show_all(true)));
    let mut last = block(board, detail.runs, more);
    last = if shown.is_empty() {
        last.child(note(board, t().automata.triggers.no_runs.to_owned()))
    } else {
        let cancels = board.can("cancelTriggerRun");
        let bare = !shown.iter().any(|run| atrium_core::state::teams::triggers::run_action(run, board.session(run), cancels).is_some());
        last.child(col().w_full().role("list").label(detail.runs).children(shown.iter().map(|run| runs::draw(board, run, None, bare))))
    };
    col().w_full().gap(18.0).child(days(board, &trigger.id)).child(what).child(settings(board, trigger, command)).child(last)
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
    for run in board.runs(trigger).filter(|run| run.source != atrium_core::protocol::RunSource::Test) {
        let index = DAYS - 1 - (today - day_of(run.at as i64, clock.zone));
        if let Some(day) = usize::try_from(index).ok().and_then(|index| found.get_mut(index)) {
            day.push(tone_of(board.status(run)));
        }
    }
    let first = clock.now - (DAYS - 1) * DAY;
    let square = |(index, tones): (usize, &Vec<RunTone>)| {
        let tone = WORST.into_iter().find(|tone| tones.contains(tone));
        let day = clock.short_weekday(first + index as i64 * DAY);
        let one = el().grow(1.0).flex_basis(0.0).h(12.0).radius(3.0).role("img");
        let Some(tone) = tone else { return one.border(1.0, c.tint_1).label(day.clone()).help(day) };
        let ends = match tone {
            RunTone::Ok => legend.ok,
            RunTone::Capped => legend.capped,
            RunTone::Bad => legend.bad,
            RunTone::Ask => legend.ask,
            RunTone::Live | RunTone::Idle => legend.live,
        };
        let said = format!("{day} · {ends}");
        let share = if needs_check(Some(tone)) || tone != RunTone::Ok { 0.65 } else { 0.32 };
        one.fill(c.work.mix(tone_color(tone, c), share)).label(said.clone()).help(said)
    };
    let small = |words: String| digits(text(words).font(sizes::CAPTION).color(c.text_faint));
    let ends = row().w_full().child(small(clock.short_day(first))).child(el().grow(1.0)).child(small(detail.today.to_owned()));
    block(board, detail.days, None).child(row().w_full().gap(3.0).children(found.iter().enumerate().map(square))).child(ends)
}

fn settings(board: &Board, trigger: &Trigger, command: Option<&str>) -> El {
    let c = &board.theme.colors;
    let detail = &t().automata.board.detail;
    let (input, only) = (&trigger.input, only_script(trigger));
    let agentic = input.team.is_empty() && !only;
    let plain = |words: String, code: bool| text(words).font(if code { sizes::SMALL.mono() } else { sizes::SMALL }).color(c.text).truncate().shrink();
    let mut facts: Vec<(&str, El, Option<String>)> = vec![];

    let (icon, starts) = if only {
        (icons::terminal(), detail.a_script.to_owned())
    } else if input.team.is_empty() {
        (icons::agent(), (detail.session)(&family_of(&input.model)))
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
    if accounts.len() > 1 && !only {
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
        facts.push((detail.folder, plain(folder_name(folder), true), Some(folder.clone())));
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

    let last = facts.len() - 1;
    let rows = facts.into_iter().enumerate().map(|(at, (name, value, help))| {
        let mut line = row().w_full().min_h(32.0).gap(16.0).items_center().child(text(name.to_owned()).font(sizes::SMALL).color(c.text_muted).nowrap());
        let value = row().grow(1.0).min_w(0.0).justify_end().child(value);
        line = line.child(match help {
            Some(help) => value.help(help),
            None => value,
        });
        if at == last { line } else { line.border_sides([0.0, 0.0, 1.0, 0.0], c.tint_1) }
    });
    let own = Editing { id: Some(trigger.id.clone()), test: false };
    let change = board.can("saveTrigger").then(|| link(board, "auto-settings", detail.edit, move |app, _| edit(app, Some(own.clone()))));
    block(board, detail.settings, change).child(col().w_full().children(rows.collect::<Vec<_>>()))
}
