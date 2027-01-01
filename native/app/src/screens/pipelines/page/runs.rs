//! The runs (`src/command/PipelineRuns.tsx`): every one on the page, those of one pipeline in it, and one over the whole
//! page, live.

use std::rc::Rc;

use rune::{Color, Cursor, Cx, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{self, Locale, TimeZone};
use snowkite_core::protocol::{ClientMessage, TeamRun};
use snowkite_core::rules::usage::day_of;
use snowkite_core::state::accounts::usage::days_until;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::teams::live::{LiveAgent, LiveRun, LiveSize, LiveState, Plan, draw as drawing, plan_of};
use snowkite_core::state::teams::run_list::{RunKind, awaited, run_days, run_kind, run_stage};
use snowkite_core::words::{language, t};

use super::list::ground;
use super::{allowed, approve, follow};
use crate::icons::marks::MarkSize;
use crate::kit::{Button, Field, Tone, digits, dot, frames, icon_button, ring};
use crate::screens::conversation::thread::clock;
use crate::screens::menus::{Item, MenuItems, context_menu, menu_under};
use crate::screens::pipelines::graph;
use crate::screens::pipelines::live::{self, Act, Acts, Fit};
use crate::screens::shared::marks::session_face;
use crate::screens::shared::place::{self, Room};
use crate::screens::usage::days;
use crate::theme::{Colors, Theme, sizes};
use crate::{Snowkite, icons};

const MOST_MARKS: usize = 5;
const TASK: usize = 160;
const ROW: f32 = 60.0;
const MARKS: f32 = 136.0;
/// Never drawn smaller than this over the page: it scrolls.
const LEAST: f32 = 0.8;

fn kind_of(app: &Snowkite, run: &TeamRun) -> RunKind {
    run_kind(run, app.state.sessions(), app.state.store.seen())
}

fn task_of(run: &TeamRun) -> String {
    let task: String = run.task.trim().lines().next().unwrap_or_default().chars().take(TASK).collect();
    if task.is_empty() { t().teams.run.no_task.to_owned() } else { format::capitalized(&task) }
}

fn said(kind: RunKind) -> &'static str {
    let words = &t().teams.page.runs.states;
    match kind {
        RunKind::Ask => words.ask,
        RunKind::Work => words.work,
        RunKind::Halted => words.halted,
        RunKind::Failed => words.failed,
        RunKind::Done => words.done,
    }
}

fn is_over(run: &TeamRun, kind: RunKind) -> bool {
    run.ended == Some(true) || kind == RunKind::Done
}

/// Where a run stands: a point and a word.
fn state(kind: RunKind, c: &Colors) -> El {
    let (point, ink): (Color, Color) = match kind {
        RunKind::Ask => (c.permission, c.permission),
        RunKind::Work => (c.working, c.working),
        RunKind::Failed => (c.error, c.error),
        RunKind::Halted => (c.text_faint, c.text_muted),
        RunKind::Done => (c.reply, c.text_muted),
    };
    row().shrink_by(0.0).gap(6.0).items_center().child(dot(point)).child(text(said(kind)).font(sizes::SMALL).color(ink).nowrap()).a11y_hidden()
}

fn plan(app: &Snowkite, run: &TeamRun) -> Plan {
    plan_of(&graph::plan(&app.state, run), app.state.teams.agents(), Some(&LiveRun { run, sessions: app.state.sessions() }))
}

/// The session of the lead, where the conversation of a run is.
fn lead(app: &Snowkite, run: &TeamRun) -> Option<String> {
    run.lead_session_id.clone().filter(|lead| app.state.sessions().iter().any(|session| session.id == *lead))
}

/// What can be done with a run, in words.
fn actions(app: &Snowkite, id: &str, talks: bool) -> MenuItems {
    let (words, own) = (&t().teams.run, &t().teams.page.runs);
    let Some(run) = app.state.teams.pipelines().runs.iter().find(|run| run.id == id) else { return MenuItems::new(own.more) };
    let over = is_over(run, kind_of(app, run));
    let (ended, halted) = (run.ended == Some(true), run.halted == Some(true));
    let sends = |name: &str, key: &str, icon: El, message: ClientMessage| {
        Item::new(name).key(key).icon(icon).on_select(move |app: &mut Snowkite, tx| {
            app.act(tx, |desk| desk.send(&message));
        })
    };
    let run_id = || id.to_owned();
    let mut menu = MenuItems::new(task_of(run));
    if let Some(lead) = lead(app, run).filter(|_| talks) {
        menu = menu.item(Item::new(words.conversation).key("run-talk").icon(icons::message()).on_select(move |app: &mut Snowkite, tx| follow(app, &lead, tx)));
    }
    if !over && allowed(app, "haltTeamRun") {
        menu = menu.item(match halted {
            true => sends(words.r#continue, "run-continue", icons::play(), ClientMessage::ContinueTeamRun { run_id: run_id() }),
            false => sends(words.stop, "run-halt", icons::stop(), ClientMessage::HaltTeamRun { run_id: run_id() }),
        });
    }
    if ended && run.error.is_none() && allowed(app, "reopenTeamRun") {
        menu = menu.item(sends(words.reopen, "run-reopen", icons::reset(), ClientMessage::ReopenTeamRun { run_id: run_id() }));
    }
    if !ended && allowed(app, "stopTeamRun") {
        let message = ClientMessage::StopTeamRun { run_id: run_id() };
        menu = menu.item(if over { sends(own.file, "run-file", icons::keep(), message) } else { sends(own.end, "run-end", icons::square_stop(), message).danger(true) });
    }
    menu
}

fn day_name(day: Option<&str>, today: &str) -> String {
    let locale = if language() == "fr" { Locale::Fr } else { Locale::En };
    match day {
        None => t().teams.page.runs.now.to_owned(),
        Some(day) if day == today => t().usage.today.to_owned(),
        Some(day) if days_until(today, 2).first().is_some_and(|yesterday| yesterday == day) => t().usage.yesterday.to_owned(),
        Some(day) => format::capitalized(&format!("{}{} {}", days::long_weekday(day, locale), if locale == Locale::Fr { "" } else { "," }, days::short(day, locale))),
    }
}

/// The field that looks for a run.
pub(super) fn search(app: &Snowkite) -> El {
    let words = t().teams.page.runs.search;
    Field::new("runs-search", words, &app.pipelines.runs_query).search().placeholder(words).on_edit(|app: &mut Snowkite| &mut app.pipelines.runs_query).build(&app.look.theme)
}

/// The runs, those under way first. `team`: of this pipeline only; none for all of them, each with whose it is.
pub(super) fn draw(app: &Snowkite, team: Option<&str>, room: Room) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams.page.runs;
    let runs: Vec<&TeamRun> = app.state.teams.pipelines().runs.iter().filter(|run| team.is_none_or(|team| run.team_id == team)).collect();
    let query = &app.pipelines.runs_query;
    let zone = TimeZone::system();
    let today = day_of(app.pipelines.now, &zone);
    let groups = run_days(&runs, |run| kind_of(app, run), &query.text, &zone);
    let all = col().key("pipe-runs").w_full().gap(20.0).role("region").label(t().teams.run.history);
    let all = if team.is_some() { all.child(row().w(288.0).max_w_full().child(search(app))) } else { all };
    if groups.is_empty() {
        return all.child(super::list::quiet(if runs.is_empty() { words.none } else { words.none_found }, theme));
    }
    all.children(groups.into_iter().map(|group| {
        let name = day_name(group.day.as_deref(), &today);
        let count = digits(text(group.runs.len().to_string()).font(sizes::SMALL)).color(c.text_muted);
        let title = text(name.clone()).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(20.0)).color(c.text).role("heading");
        let mut rows = Vec::new();
        for run in group.runs {
            if !rows.is_empty() {
                rows.push(frames::line(theme));
            }
            rows.push(line(app, run, team.is_none(), room));
        }
        let block = frames::block(theme).w_full().clip_rounded(sizes::RADIUS_LG).role("list").label(name).children(rows);
        col().w_full().gap(10.0).child(row().gap(8.0).items_center().child(title).child(count.a11y_hidden())).child(block)
    }))
}

fn mark(key: &str, agent: &LiveAgent, theme: &Theme) -> El {
    let c = &theme.colors;
    let about: Vec<&str> = agent.about.iter().map(String::as_str).collect();
    let face = session_face(&format!("{key}-{}", agent.id), &agent.name, &about, MarkSize::Sm, agent.script, None, theme);
    let radius = sizes::RADIUS_SM;
    let round = |color: Color| el().absolute(-1.5, -1.5).size(23.0, 23.0).radius(radius + 1.5).border(1.5, color).inert();
    let tile = el().size(20.0, 20.0).shrink_by(0.0);
    match agent.state {
        LiveState::Wait => tile.opacity(0.35).child(face),
        LiveState::Ok => tile.child(face),
        LiveState::Ko => tile.child(face).child(round(c.error)),
        LiveState::Go | LiveState::Ask => tile.child(face).child(round(c.permission)),
        LiveState::Work => tile.child(face).child(el().absolute(-2.0, -2.0).size(24.0, 24.0).child(live::at_work(radius + 2.0, theme)).inert()),
    }
}

/// One run: who is at it, what was asked, what it is at, when and how it stands. One thing to do when it counts.
fn line(app: &Snowkite, run: &TeamRun, named: bool, room: Room) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams.run;
    let kind = kind_of(app, run);
    let (task, stage) = (task_of(run), run_stage(run, app.state.sessions(), app.state.store.seen()));
    let key = format!("run-{}", run.id);
    let plan = plan(app, run);
    let members: Vec<&LiveAgent> = plan.steps.iter().skip(1).flatten().collect();
    let more_marks = members.len().saturating_sub(MOST_MARKS);
    let marks = (!room.narrow()).then(|| {
        let marks = row().w(MARKS).shrink_by(0.0).gap(4.0).items_center().children(members.iter().take(MOST_MARKS).map(|agent| mark(&key, agent, theme)));
        marks.children((more_marks > 0).then(|| text(format!("+{more_marks}")).font(sizes::SMALL).color(c.text_muted))).a11y_hidden()
    });
    let under = if named && !run.team_name.is_empty() { format!("{} · {stage}", run.team_name) } else { stage.clone() };
    let about = col().grow(1.0).min_w(0.0);
    let about = about.child(text(task.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(20.0)).color(c.text).truncate().w_full());
    let about = about.child(text(under).font(sizes::SMALL.lh(18.0)).color(c.text_muted).truncate().w_full()).a11y_hidden();
    let talk = |name: &str, tone: Tone| {
        lead(app, run)
            .map(|lead| Button::new(format!("{key}-talk"), name).tone(tone).on_press(move |app: &mut Snowkite, tx: &mut Tx| follow(app, &lead, tx)).build(theme).shrink_by(0.0))
    };
    let go = awaited(run).filter(|_| kind == RunKind::Ask && allowed(app, "approveTeamMember")).map(|member| {
        let (run, step) = (run.id.clone(), member.member_id.clone());
        Button::new(format!("{key}-go"), words.go).tone(Tone::Primary).on_press(move |app: &mut Snowkite, tx: &mut Tx| approve(app, &run, &step, tx)).build(theme).shrink_by(0.0)
    });
    let act = match kind {
        RunKind::Ask => go.or_else(|| talk(words.answer, Tone::Primary)),
        _ if room.narrow() => None,
        _ => talk(words.conversation, Tone::Quiet).map(|talk| talk.group_opacity(0.01, 1.0)),
    };
    let since = (app.pipelines.now - run.at) as i64;
    let time = if is_over(run, kind) || run.error.is_some() { clock(app, run.at) } else { format::age(&Words, since) };
    let time = digits(text(time).font(sizes::SMALL)).color(c.text_muted).nowrap().help(format::ago(&Words, since));
    let time = row().w(52.0).shrink_by(0.0).justify_end().child(time).a11y_hidden();
    let id = run.id.clone();
    let opens = el().key(key.clone()).absolute(0.0, 0.0).w_full().h_full().cursor(Cursor::Pointer);
    let label = [task.as_str(), &run.team_name, said(kind), &stage].join(", ");
    let opens = headless::Button::new(ring(opens, theme)).label(label).on_press(move |app: &mut Snowkite, _: &mut Tx| app.pipelines.watched = Some(id.clone())).build();
    let id = run.id.clone();
    let more = icon_button(format!("{key}-more"), t().teams.page.runs.more, icons::more()).build(theme);
    let more = menu_under(format!("{key}-more"), more, move |app| actions(app, &id, true));
    let inside = row().w_full().h(ROW).pl(14.0).pr(10.0).gap(12.0).items_center().children(marks).child(about);
    let inside = inside.children(act).child(row().w(76.0).shrink_by(0.0).child(state(kind, c))).child(time).child(more);
    let id = run.id.clone();
    let line = el().w_full().h(ROW).role("listitem").hover_group().hover_fill(c.tint_1).child(opens).child(inside);
    context_menu(format!("{key}-row"), line, move |app| actions(app, &id, true))
}

/// One run over the whole page: who works, what goes back, and the user's go.
pub(super) fn watch(app: &Snowkite, run: &TeamRun, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let (words, own) = (&t().teams.run, &t().teams.page.runs);
    let kind = kind_of(app, run);
    let task = task_of(run);
    let back = icon_button("run-back", own.back, icons::back()).on_press(|app: &mut Snowkite, _: &mut Tx| app.pipelines.watched = None).build(theme);
    let id = run.id.clone();
    let more = menu_under("run-more", icon_button("run-more", own.more, icons::more()).build(theme), move |app| actions(app, &id, false));
    let talk = lead(app, run)
        .map(|lead| Button::new("run-talk", words.conversation).icon(icons::message()).on_press(move |app: &mut Snowkite, tx: &mut Tx| follow(app, &lead, tx)).build(theme));
    let team = text(run.team_name.clone()).font(sizes::BODY).color(c.text_muted).truncate().shrink_by(100.0).min_w(0.0);
    let head = frames::page_head("run-head", theme).pl(8.0).gap(8.0).child(back).child(frames::page_title(&task, theme).shrink().min_w(0.0).label(task.clone())).child(team);
    let head = head.child(el().grow(1.0)).child(state(kind, c).pr(8.0)).child(more).children(talk);

    let opens = run.id.clone();
    let open: Act = Rc::new(move |app: &mut Snowkite, step: &str, tx: &mut Tx| {
        let run = app.state.teams.pipelines().runs.iter().find(|run| run.id == opens);
        let own = run.and_then(|run| run.members.iter().find(|member| member.member_id == step)).and_then(|member| member.session_id.clone());
        let session = own.or_else(|| run.and_then(|run| run.lead_session_id.clone()));
        if let Some(session) = session.filter(|id| app.state.sessions().iter().any(|session| session.id == *id)) {
            follow(app, &session, tx);
        }
    });
    let goes = run.id.clone();
    let go: Act = Rc::new(move |app: &mut Snowkite, step: &str, tx: &mut Tx| approve(app, &goes, step, tx));
    let acts = Acts { go: allowed(app, "approveTeamMember").then_some(go), open: Some(open) };
    let plan = plan(app, run);
    let drawn = drawing(&plan, LiveSize::Page);
    let [wide, high] = cx.layout_size("run-canvas").unwrap_or([cx.window_width() - 72.0, cx.window_height() - 160.0]);
    let space = [(wide - 48.0).max(drawn.width * LEAST), (high - 48.0).max(drawn.height * LEAST)];
    let flow = live::live("run-flow", &(t().teams.salon.flow_label)(&run.team_name), &plan, Fit { size: LiveSize::Page, room: space }, &acts, theme, cx);
    let flow = el().size(space[0] + 48.0, space[1] + 48.0).child(ground(c.tint_4)).child(flow.absolute(24.0, 24.0));
    let canvas =
        col().key("run-canvas").w_full().grow(1.0).min_h(0.0).fill(if theme.panes.see_through() { Color::TRANSPARENT } else { c.canvas }).scroll(ScrollSpec::default()).child(flow);
    let alert = run.error.clone().map(|why| {
        let why = text(why).font(sizes::BODY).color(c.error).wrap().w_full();
        el().w_full().px(16.0).py(8.0).child(row().w_full().px(12.0).py(8.0).radius(sizes::RADIUS_MD).fill(c.error_soft).border(1.0, c.error).role("alert").child(why))
    });
    frames::page(app, "pipe-main").key("run-view").role("region").label(task).child(head).children(alert).child(canvas)
}

/// The column the runs of one pipeline are in.
pub(super) fn of_team(app: &Snowkite, team: &str, room: Room) -> El {
    let side = if room.narrow() { 16.0 } else { 24.0 };
    let list = col().w_full().max_w(place::COLUMN).pt(24.0).pb(48.0).child(draw(app, Some(team), room));
    col().key("pipe-body").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(col().w_full().px(side).items_center().child(list))
}
