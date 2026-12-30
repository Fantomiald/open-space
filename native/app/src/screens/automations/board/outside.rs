//! The runs another program starts, read only: those at work, the last ended, and the thread of the one picked.

use std::borrow::Cow;

use rune::{Color, Current, El, GrowthSpec, LiveRegion, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::home_relative;
use snowkite_core::protocol::{AutomataFolder, AutomatonRun, RunStatus};
use snowkite_core::state::teams::agents::{all_runs, role_of};
use snowkite_core::state::thread::feed::{Call, Feed, Kind, Row, Subagent, SubagentStatus, action_name, thread_of};
use snowkite_core::words::t;

use super::list::duration;
use super::runs::{MEDIUM, NAMES};
use super::{Board, View};
use crate::kit::{Choice, digits, frames, segmented, shown};
use crate::screens::shared::media::Prose;
use crate::theme::sizes;
use crate::{Snowkite, icons};

const SIDE: f32 = 268.0;
/// What a row counts for in the scroll bar until it is built.
const GUESS: f32 = 60.0;

#[derive(Default)]
pub(super) struct Outside {
    /// the run read, and its sub-agent when its thread is the one shown
    run: Option<String>,
    agent: Option<String>,
    feed: Feed,
    rows: Vec<Row>,
    /// the connection came back: the thread is asked for again, or it would stay as it was
    pub again: bool,
}

/// The run shown: the one picked, or the first.
fn current(app: &Snowkite) -> Option<&AutomatonRun> {
    let state = app.state.teams.automata();
    let picked = app.state.desk.ui().automaton_id.as_ref();
    all_runs(state).find(|run| Some(&run.id) == picked).or_else(|| all_runs(state).next())
}

/// The view shows a run, and its thread is asked for.
pub(super) fn ensure(app: &mut Snowkite, tx: &mut Tx) {
    if !app.automations.open || app.automations.view != View::Outside {
        return;
    }
    let Some(id) = current(app).map(|run| run.id.clone()) else { return };
    let ui = app.state.desk.ui();
    let again = std::mem::take(&mut app.automations.outside.again);
    if ui.automaton_id.as_ref() != Some(&id) || again {
        let agent = ui.automaton_agent.clone().filter(|_| ui.automaton_id.as_ref() == Some(&id));
        // it comes back here once the page has moved
        app.act(tx, |desk| desk.open_automata(true, Some(&id), agent.as_deref(), false));
        return;
    }
    if app.automations.outside.run.as_ref() != Some(&id) {
        app.automations.outside = Outside { run: Some(id), agent: ui.automaton_agent.clone(), ..Outside::default() };
        read(app);
    }
}

/// The server said what a run did.
pub(super) fn heard(app: &mut Snowkite, run: &str) {
    if app.automations.outside.run.as_deref() == Some(run) {
        read(app);
    }
}

fn read(app: &mut Snowkite) {
    let outside = &mut app.automations.outside;
    let mut feed = Feed::default();
    let log = outside.run.as_ref().and_then(|run| app.state.teams.run_log(run));
    for event in log.iter().flat_map(|log| &log.events) {
        feed.push(event);
    }
    let detailed = app.state.store.preferences().and_then(|preferences| preferences.detailed_actions).unwrap_or_default();
    outside.rows = thread_of(feed.items(), outside.agent.as_deref(), detailed);
    outside.feed = feed;
}

/// A role's name as people read it: "code-reviewer" gives "Code reviewer".
fn role_label(role: &str) -> String {
    let words: Vec<&str> = role.trim().split(['-', '_']).filter(|word| !word.is_empty()).collect();
    if words.is_empty() { "?".to_owned() } else { snowkite_core::help::format::capitalized(&words.join(" ")) }
}

fn name_of(run: &AutomatonRun) -> String {
    role_label([&run.role, &run.task, &run.id].into_iter().find(|name| !name.is_empty()).map_or("", String::as_str))
}

fn status_words(status: &RunStatus) -> &'static str {
    let words = &t().automata.runs.status;
    match status {
        RunStatus::Running => words.running,
        RunStatus::Failed => words.failed,
        RunStatus::Interrupted => words.interrupted,
        _ => words.done,
    }
}

fn failed(status: &RunStatus) -> bool {
    matches!(status, RunStatus::Failed | RunStatus::Interrupted)
}

pub(super) fn draw(board: &Board) -> El {
    let words = &t().automata.runs;
    let state = board.app.state.teams.automata();
    if state.folder != AutomataFolder::Ok {
        let folder = board.preferences().and_then(|preferences| preferences.automata_folder.as_deref()).unwrap_or_default();
        let why = if state.folder == AutomataFolder::Off { words.off.to_owned() } else { (words.missing)(&home_relative(folder)) };
        return col().w_full().child(frames::empty(icons::folder(), t().common.empty.external_runs, Some(&why), board.theme));
    }
    let c = &board.theme.colors;
    let shown = current(board.app);
    let on = shown.map(|run| run.id.as_str());
    let title = |words: &str| row().px(8.0).pt(8.0).pb(6.0).child(text(words.to_owned()).font(NAMES).color(c.text_muted).role("heading"));
    let none = |words: &str| row().px(8.0).pb(8.0).child(text(words.to_owned()).font(sizes::SMALL).color(c.text_muted).wrap());
    let section = |name: &str, runs: &[AutomatonRun], empty: &str| {
        let list = col().w_full().gap(2.0).role("list").label(name.to_owned()).children(runs.iter().map(|run| line(board, run, on)));
        col().w_full().child(title(name)).child(if runs.is_empty() { none(empty) } else { list })
    };
    let side = col().w_full().px(6.0).py(8.0).child(section(words.running, &state.running, words.none_running)).child(section(words.recent, &state.recent, words.none));
    let frame = col()
        .key("outside-side")
        .w(SIDE)
        .h_full()
        .min_h(0.0)
        .radius(sizes::RADIUS_LG)
        .clip_rounded(sizes::RADIUS_LG)
        .border(1.0, c.tint_1)
        .role("navigation")
        .label(t().automata.tabs.runs);
    let side_pane = board.app.look.flat_pane(frame, "outside-side", c.nav).child(super::list::scrolled("outside-runs", side));
    let body = match shown {
        Some(run) => detail(board, run),
        None => col().grow(1.0).child(text(words.pick).font(sizes::READING).color(c.text_muted).wrap()),
    };
    row().key("auto-outside").w_full().grow(1.0).min_h(0.0).gap(sizes::GAP).child(side_pane).child(body)
}

fn line(board: &Board, run: &AutomatonRun, on: Option<&str>) -> El {
    let c = &board.theme.colors;
    let name = name_of(run);
    let task = [run.task.clone(), home_relative(&run.cwd), run.id.clone()].into_iter().find(|words| !words.is_empty()).unwrap_or_default();
    let when = format!("{} · {}", status_words(&run.status), duration(board.clock.now - run.ended_at.unwrap_or(run.started_at) as i64));
    let ink = if run.status == RunStatus::Running { c.working } else { c.text_muted };
    let title = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(icons::sized(icons::automaton(), sizes::ICON_SM).color(ink))
        .child(text(name.clone()).font(MEDIUM).color(c.text).truncate().shrink());
    let small = |words: String, ink: Color| row().w_full().pl(22.0).child(digits(text(words).font(sizes::SMALL).color(ink).truncate().shrink()));
    let mut body = col().key(format!("outside-{}", run.id)).w_full().px(10.0).py(8.0).radius(sizes::RADIUS_MD).focus_ring(2.0, -2.0, c.focus);
    body = if on == Some(&run.id) { body.fill(c.tint_2).current(Current::True) } else { body.hover_fill(c.tint_1) };
    let said = format!("{name}, {task}, {when}");
    let body = body
        .child(title.a11y_hidden())
        .child(small(task, c.text_secondary).a11y_hidden())
        .child(small(when, if failed(&run.status) { c.error } else { c.text_muted }).a11y_hidden());
    let id = run.id.clone();
    let press = move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_automata(true, Some(&id), None, false));
    headless::Button::new(body).label(said).on_press(press).build()
}

/// A run: who works, on what, and its thread.
fn detail(board: &Board, run: &AutomatonRun) -> El {
    let app = board.app;
    let c = &board.theme.colors;
    let words = &t().automata.runs;
    let state = app.state.teams.automata();
    let outside = &app.automations.outside;
    let name = name_of(run);
    let small = |words: String, ink: Color| text(words).font(sizes::SMALL).color(ink);

    let (ink, ground) = match &run.status {
        RunStatus::Running => (c.working, c.working_soft),
        status if failed(status) => (c.error, c.error_soft),
        _ => (c.text_secondary, c.tint_2),
    };
    let badge = row()
        .h(18.0)
        .px(6.0)
        .items_center()
        .radius(sizes::RADIUS_SM)
        .fill(ground)
        .child(text(status_words(&run.status)).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(ink).nowrap());
    let since = match run.ended_at {
        _ if run.status == RunStatus::Running => (words.started)(&duration(board.clock.now - run.started_at as i64)),
        Some(ended) => (words.lasted)(&duration((ended - run.started_at) as i64)),
        None => String::new(),
    };
    let title = row()
        .shrink()
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .child(icons::sized(icons::automaton(), sizes::ICON_MD).color(c.text))
        .child(text(name.clone()).font(sizes::STRONG).color(c.text).truncate().shrink().role("heading"));
    let head = row()
        .w_full()
        .min_h(48.0)
        .px(16.0)
        .gap(10.0)
        .items_center()
        .fill(c.head)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.tint_2)
        .child(title)
        .child(badge)
        .child(small(since, c.text_muted).nowrap());

    let fact = |name: &str, value: El| {
        row().w_full().gap(16.0).items_start().child(row().w(72.0).child(small(name.to_owned(), c.text_muted))).child(col().grow(1.0).min_w(0.0).child(value))
    };
    let plain = |words: String| small(words, c.text).wrap_anywhere().w_full();
    let role = (!run.role.is_empty()).then(|| {
        let role = role_of(state, &run.role);
        let about = role.map(|role| role.description.as_str()).filter(|about| !about.is_empty()).unwrap_or(words.no_role);
        let model = role.map(|role| role.model.as_str()).filter(|model| !model.is_empty()).map(|model| small((words.model)(model), c.text_muted));
        fact(words.role, col().w_full().child(plain(about.to_owned())).children(model))
    });
    let task = fact(words.task, plain(if run.task.is_empty() { words.no_task.to_owned() } else { run.task.clone() }));
    let folder = (!run.cwd.is_empty()).then(|| fact(words.folder, plain(home_relative(&run.cwd))));
    let facts = col().w_full().max_w(600.0).gap(8.0).children(role).child(task).children(folder);

    let log = app.state.teams.run_log(&run.id);
    let cut = log.is_some_and(|log| log.truncated).then(|| small(words.truncated.to_owned(), c.text_muted).wrap());
    let agents: Vec<&Subagent> = outside.feed.items().iter().filter_map(|item| if let Kind::Subagent(agent) = &item.kind { Some(&**agent) } else { None }).collect();
    let tabs = (!agents.is_empty()).then(|| {
        let ids: Vec<Option<String>> = std::iter::once(None).chain(agents.iter().map(|agent| Some(agent.agent_id.clone()))).collect();
        let choices = std::iter::once(Choice::new("", words.conversation)).chain(agents.iter().map(|agent| {
            let named = if agent.task.is_empty() { agent.name.clone() } else { format!("{} · {}", agent.name, agent.task) };
            Choice::new(agent.agent_id.clone(), named).help(if agent.task.is_empty() { agent.name.clone() } else { agent.task.clone() })
        }));
        let chosen = ids.iter().position(|id| *id == outside.agent);
        let tabs = segmented("outside-agents", words.subagents, choices.collect(), chosen).tabs();
        tabs.on_choose(move |app: &mut Snowkite, at, _: &mut Tx| {
            app.automations.outside.agent.clone_from(&ids[at]);
            read(app);
        })
        .build(board.theme)
    });
    // a sub-agent is named after its role: its file says what it is for
    let shown = agents.iter().find(|agent| Some(&agent.agent_id) == outside.agent.as_ref());
    let about = shown.and_then(|agent| state.roles.iter().find(|role| role_label(&role.name) == agent.name)).filter(|role| !role.description.is_empty());
    let about = about.map(|role| small(role.description.clone(), c.text_muted).wrap().w_full());

    let readable = run.session_id.len() == 36 && run.session_id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f' | b'-')) && !run.cwd.is_empty();
    let thread = if !readable {
        row().w_full().pt(14.0).child(small(words.no_transcript.to_owned(), c.text_muted).wrap())
    } else if log.is_none() {
        col().w_full().pt(14.0).child(shown::skeleton_rows("outside-loading", t().session.feed.loading, 4, None, board.theme))
    } else {
        thread(board, run)
    };
    let body = col().w_full().grow(1.0).min_h(0.0).px(20.0).pt(16.0).gap(16.0).child(facts).children(cut).children(tabs).children(about);
    let body = body.child(col().w_full().grow(1.0).min_h(0.0).border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2).child(thread));
    let frame = col()
        .key(format!("outside-detail-{}", run.id))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .radius(sizes::RADIUS_LG)
        .clip_rounded(sizes::RADIUS_LG)
        .border(1.0, c.border)
        .role("region")
        .label(name);
    board.app.look.flat_pane(frame, "outside-detail", c.work).child(head).child(body)
}

/// What the run and its sub-agents said and did. The conversation's own drawing reads only sessions: this one is
/// plainer, a line for each thing done.
fn thread(board: &Board, run: &AutomatonRun) -> El {
    let outside = &board.app.automations.outside;
    let c = &board.theme.colors;
    if outside.rows.is_empty() {
        return row().w_full().pt(14.0).child(text(t().session.feed.empty).font(sizes::SMALL).color(c.text_muted).wrap());
    }
    let who = outside.agent.as_deref().unwrap_or("all");
    let rows = col().key("outside-rows").w_full().py(14.0).gap(12.0).selection_group(true).growth(GrowthSpec::default());
    let rows = rows.virtual_rows(outside.rows.len(), GUESS, key_of, |app: &Snowkite, at| said(&Board::of(app), at));
    // another thread opens at its own end
    col()
        .key(format!("outside-thread-{}-{who}", run.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::stick_bottom())
        .role("log")
        .label(t().session.feed.region)
        .live_region(LiveRegion::Off)
        .child(rows)
}

fn key_of(app: &Snowkite, at: usize) -> Cow<'_, str> {
    let outside = &app.automations.outside;
    outside.rows.get(at).and_then(|row| outside.feed.items().get(row.first())).map_or_else(|| format!("none-{at}"), |item| format!("said-{}", item.id)).into()
}

fn did(board: &Board, calls: &[&Call]) -> El {
    let c = &board.theme.colors;
    let words = &t().session.feed;
    let Some(last) = calls.last() else { return el() };
    let failures = calls.iter().filter(|call| call.ok == Some(false)).count();
    let made = last.tool == "Write" && last.diff.as_ref().is_some_and(|diff| diff.created);
    let verb = if made { Some(words.verbs.created) } else { words.verbs.get(&last.tool) };
    let name = verb.map_or_else(|| action_name(&last.tool), str::to_owned);
    let detail = last.detail.replace('\n', " ");
    let mut more = String::new();
    if calls.len() > 1 {
        more += &format!(" · {}", (words.actions)(calls.len() as f64));
    }
    if failures > 0 {
        more += &format!(" · {}", (words.failures)(failures as f64));
    }
    let ink = if failures > 0 { c.error } else { c.text_muted };
    let line = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .role("article")
        .label(format!("{name} {detail}{more}"))
        .child(icons::sized(if last.tool == "Bash" { icons::terminal() } else { icons::tool() }, sizes::ICON_SM).color(ink));
    let line = line
        .child(text(name).font(sizes::LABEL).color(c.text_secondary).nowrap())
        .child(text(detail.clone()).font(sizes::SMALL.mono()).color(c.text_muted).truncate().shrink().help_when_truncated(detail));
    line.child(text(more).font(sizes::SMALL).color(ink).nowrap())
}

fn said(board: &Board, at: usize) -> El {
    let c = &board.theme.colors;
    let words = &t().session.feed;
    let outside = &board.app.automations.outside;
    let items = outside.feed.items();
    let calls = |all: &[usize]| {
        let calls: Vec<&Call> = all.iter().filter_map(|&at| if let Kind::Tool(call) = &items.get(at)?.kind { Some(&**call) } else { None }).collect();
        did(board, &calls)
    };
    let note = |icon: El, words: String, ink: Color| {
        row()
            .w_full()
            .gap(6.0)
            .items_start()
            .role("article")
            .label(words.clone())
            .child(row().pt(3.0).child(icons::sized(icon, sizes::ICON_XS).color(ink)))
            .child(text(words).font(sizes::SMALL).color(ink).wrap_anywhere().shrink().selectable(true))
    };
    let bubble = |who: &str, said: &str| {
        let body = col()
            .min_w(0.0)
            .shrink()
            .px(12.0)
            .py(8.0)
            .radius(sizes::RADIUS_LG)
            .fill(c.bubble_mine)
            .child(text(said.to_owned()).font(sizes::BODY).color(c.text).wrap_anywhere().selectable(true));
        row().w_full().justify_end().pl(64.0).role("article").label(format!("{who}: {said}")).child(body)
    };
    let Some(shown) = outside.rows.get(at) else { return el() };
    let item = match shown {
        Row::Tools(all) => return calls(all),
        Row::Action(at) => return calls(&[*at]),
        other => match items.get(other.first()) {
            Some(item) => item,
            None => return el(),
        },
    };
    match &item.kind {
        Kind::User { text, .. } => bubble(words.you, text),
        Kind::Peer { from, text, .. } => bubble(from, text),
        Kind::Assistant { text, .. } => col().w_full().role("article").child(Prose::new(&format!("outside-{}", item.id), text).build(board.app)),
        Kind::Tool(call) => did(board, &[call]),
        Kind::Subagent(agent) => {
            let status = match agent.status {
                SubagentStatus::Working => words.subagent_status.working,
                SubagentStatus::Done => words.subagent_status.done,
                SubagentStatus::Failed => words.subagent_status.failed,
            };
            let told = [agent.name.as_str(), &agent.task, status].into_iter().filter(|each| !each.is_empty()).collect::<Vec<_>>().join(" · ");
            note(icons::agent(), told, if agent.status == SubagentStatus::Failed { c.error } else { c.text_secondary })
        }
        Kind::Notice(notice) => {
            let failed = matches!(notice, snowkite_core::state::thread::feed::Notice::Error(_));
            note(if failed { icons::failed() } else { icons::info() }, notice.text(), if failed { c.error } else { c.text_muted })
        }
        Kind::Permission(asked) => note(icons::permission(), format!("{} {}", action_name(&asked.tool), asked.detail), c.permission),
        Kind::Shell(shell) => note(icons::terminal(), shell.command.clone(), c.text_secondary),
        Kind::Files { caption, files, .. } => {
            let names = files.iter().map(|file| file.title.as_str()).collect::<Vec<_>>().join(", ");
            note(icons::paperclip(), if caption.is_empty() { names } else { format!("{caption} · {names}") }, c.text_secondary)
        }
        Kind::Artifact { title, .. } => note(icons::pages(), title.clone(), c.text_secondary),
        Kind::Turn { .. } | Kind::Branch { .. } | Kind::Rewound { .. } | Kind::Forked { .. } => el(),
    }
}
