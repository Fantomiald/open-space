//! The last runs of a pipeline: where each stands, and what can be done with it.

use rune::{Color, Cx, El, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format;
use snowkite_core::protocol::{ClientMessage, MemberStep, TeamRun, TeamRunMember};
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::teams::runs::{RunState, failed_member, run_state};
use snowkite_core::words::t;

use super::list::dot;
use super::{allowed, follow};
use crate::kit::{Button, Tone, frames, icon_button};
use crate::screens::pipelines::room;
use crate::theme::{Colors, sizes};
use crate::{Snowkite, icons};

const SHOWN: usize = 5;
const TASK: usize = 120;

pub(super) fn draw(app: &Snowkite, team: &str, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let mut runs: Vec<&TeamRun> = app.state.teams.pipelines().runs.iter().filter(|run| run.team_id == team).collect();
    runs.sort_by(|a, b| b.at.total_cmp(&a.at));
    let list = col().key("pipe-runs").w_full().role("region").label(t().teams.run.history);
    if runs.is_empty() {
        let words = &t().common.empty.pipeline_runs;
        return list.child(frames::empty(icons::play(), words.title, Some(words.text), theme));
    }
    let rows = runs.into_iter().take(SHOWN).map(|run| draw_run(app, run, cx)).collect::<Vec<_>>();
    list.child(frames::line(theme)).children(rows.into_iter().flat_map(|row| [row, frames::line(theme)]))
}

fn name(member: &TeamRunMember) -> &str {
    member.name.as_deref().unwrap_or(&member.member_id)
}

fn tone(status: RunState, c: &Colors) -> Color {
    match status {
        RunState::Working => c.working,
        RunState::Asking => c.permission,
        RunState::Failed | RunState::Halted => c.error,
        RunState::Waiting | RunState::Resting => c.text_faint,
    }
}

fn state_words(status: RunState) -> &'static str {
    let words = &t().teams.states;
    match status {
        RunState::Working => words.working,
        RunState::Asking => words.asking,
        RunState::Waiting => words.waiting,
        RunState::Failed => words.failed,
        RunState::Resting => words.resting,
        RunState::Halted => words.halted,
    }
}

fn step_color(step: &MemberStep, c: &Colors) -> Color {
    match step {
        MemberStep::Done => c.reply,
        MemberStep::Started => c.working,
        MemberStep::Ready | MemberStep::Blocked => c.permission,
        MemberStep::Failed => c.error,
        _ => c.line,
    }
}

fn draw_run(app: &Snowkite, run: &TeamRun, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams.run;
    let over = run.ended == Some(true);
    let status = run_state((!over).then_some(run), app.state.sessions(), app.state.store.seen());
    let done = run.members.iter().filter(|member| member.step == MemberStep::Done).count();
    let finished = over || (status == RunState::Resting && done == run.members.len());
    let live = !finished && run.error.is_none();
    let waiting = run.members.iter().find(|member| live && status == RunState::Asking && matches!(member.step, MemberStep::Ready | MemberStep::Blocked));
    let small = |words: String, ink: Color| text(words).font(sizes::SMALL).color(ink);

    let state = if run.error.is_some() {
        Some((dot(c.error), words.failed.to_owned(), c.error))
    } else if finished {
        Some((icons::sized(icons::check(), sizes::ICON_XS).color(c.reply), words.finished.to_owned(), c.reply))
    } else if status != RunState::Working {
        let failed = failed_member(run).filter(|_| status == RunState::Failed).map(|member| (words.waits_failed)(name(member)));
        let ink = if matches!(status, RunState::Asking | RunState::Failed | RunState::Halted) { tone(status, c) } else { c.text_secondary };
        Some((dot(tone(status, c)), failed.unwrap_or_else(|| state_words(status).to_owned()), ink))
    } else {
        None
    };
    let who = waiting.map(|member| {
        let said = if member.step == MemberStep::Ready { words.waits_go } else { words.waits_blocked };
        small(said(name(member)), c.permission).truncate().shrink()
    });
    let head = state.map(|(mark, said, ink)| row().w_full().gap(10.0).items_center().child(row().gap(6.0).items_center().child(mark).child(small(said, ink))).children(who));

    let task: String = run.task.lines().next().unwrap_or_default().chars().take(TASK).collect();
    let task = if task.is_empty() { words.no_task.to_owned() } else { format::capitalized(&task) };
    let ink = if run.error.is_some() { c.error } else { c.text };
    let task = text(task).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * 1.4)).color(ink).wrap().w_full();
    let steps = (live && !run.members.is_empty()).then(|| {
        let step = |member: &TeamRunMember| el().grow(1.0).h(4.0).radius(2.0).fill(step_color(&member.step, c));
        row().w_full().max_w(224.0).py(2.0).gap(3.0).a11y_hidden().children(run.members.iter().map(step))
    });
    let ago = format::ago(&Words, (app.pipelines.now - run.at) as i64);
    let when = if live { (words.progress)(done as f64, run.members.len() as f64, &ago) } else { ago };
    let when = [Some(when), run.error.clone()].into_iter().flatten().filter(|each| !each.is_empty()).collect::<Vec<_>>().join(" · ");
    let when = small(when.clone(), c.text_muted).truncate().w_full().help(when);

    let key = |what: &str| format!("run-{}-{what}", run.id);
    let mut actions = row().gap(4.0).items_center();
    if !finished {
        actions = actions.child(room::halt(app, &run.id, cx));
    }
    if !over && allowed(app, "stopTeamRun") {
        let id = run.id.clone();
        let close = icon_button(key("close"), words.close, icons::check()).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.send(&ClientMessage::StopTeamRun { run_id: id.clone() }));
        });
        actions = actions.child(close.build(theme));
    }
    if over && run.error.is_none() && allowed(app, "reopenTeamRun") {
        let id = run.id.clone();
        let reopen = Button::new(key("reopen"), words.reopen).icon(icons::reset()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.send(&ClientMessage::ReopenTeamRun { run_id: id.clone() }));
        });
        actions = actions.child(reopen.build(theme));
    }
    let lead = run.lead_session_id.clone().filter(|lead| app.state.sessions().iter().any(|session| session.id == *lead));
    if let Some(lead) = lead {
        let (said, look) = if waiting.is_some() { (words.answer, Tone::Primary) } else { (words.conversation, Tone::Secondary) };
        let talk = Button::new(key("talk"), said).icon(icons::message()).small().tone(look).on_press(move |app: &mut Snowkite, tx: &mut Tx| follow(app, &lead, tx));
        actions = actions.child(talk.build(theme));
    }
    let said = col().w_full().gap(2.0).children(head).child(task).children(steps).child(when);
    col().key(key("row")).w_full().px(2.0).py(12.0).gap(8.0).child(said).child(actions)
}
