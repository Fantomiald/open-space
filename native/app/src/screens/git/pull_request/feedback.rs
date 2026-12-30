//! The step "feedback": the checks, the reviews and the comments of a pull request, the fix that waits, and what is done
//! about them at the foot of the panel.

use std::collections::BTreeSet;

use rune::{Cx, El, Key, KeyEvent, Tx, col, row, text};
use snowkite_core::protocol::{
    CheckState, ChecksState, ClientMessage, FixStatus, GitAction, GitRange, PilotBusy, PilotMode, PrAction, PrCheck, PrDetail, PrReviewState, PullRequestState,
};
use snowkite_core::rules::git::{PointKind, PrBoard, PrPoint, PrStage, board_of, fixable, stage_of, ticked_first};
use snowkite_core::rules::js;
use snowkite_core::state::git::Source;
use snowkite_core::state::git::places::{Tone, checks_count, first_words, replies_of, reply_key};
use snowkite_core::words::t;

use super::points::{check_link, choose, inline, point, rerun, title_of};
use super::{ANSWER, On, any_busy, busy_note, end, field, is_busy, is_set, list, read, run, runs, see, sent, set, start, written};
use crate::kit::{Button, Tone as Kind};
use crate::screens::git::panel::parts::{MainAction, StateRow, fold, foot, notice, quiet, say_failure, toast_failure, tone_color};
use crate::screens::git::panel::{Want, act, act_pr, file_list, following, panel};
use crate::screens::shared::sure::{self, Ask};
use crate::theme::sizes;
use crate::{Snowkite, icons};

const LOGIN: usize = 60;
/// The longest title of a comment answered by a fix.
const ANSWERED: usize = 70;

fn of_tick(id: &str, url: &str, point: &str) -> String {
    format!("tick {id} {url} {point}")
}

/// Every point in its group, but those the fix under way took on.
fn waiting(on: &On) -> PrBoard {
    let whole = board_of(on.detail, on.pilot);
    let Some(fix) = &on.pilot.fix else { return whole };
    let left = |group: Vec<PrPoint>| group.into_iter().filter(|point| !fix.items.contains(&point.id)).collect();
    PrBoard { blocks: left(whole.blocks), fix: left(whole.fix), unsorted: left(whole.unsorted), leave: vec![], ..whole }
}

/// The points ticked to be fixed: all but those of a stranger, unless the user said otherwise.
fn ticked(app: &Snowkite, on: &On, points: &[&PrPoint]) -> Vec<String> {
    let first: BTreeSet<&str> = ticked_first(points).into_iter().collect();
    let is_on = |point: &&&PrPoint| is_set(app, &of_tick(&on.session.id, &on.detail.url, &point.id), first.contains(point.id.as_str()));
    points.iter().filter(is_on).map(|point| point.id.clone()).collect()
}

/// The step "feedback": its checks, its reviews and its comments, and what the pilot proposes.
pub fn feedback(app: &Snowkite, id: &str, url: &str, _: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    if let Some(on) = read(app, id, url) {
        return own(app, &on);
    }
    let Some(error) = app.state.git.pull_request(id, url).and_then(|entry| entry.error.clone()) else { return quiet(t().git.pr.reading, theme) };
    let (session_id, url) = (id.to_owned(), url.to_owned());
    let again = Button::new("pr-again", t().git.refresh).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.send(&ClientMessage::Pr { session_id: session_id.clone(), url: url.clone(), known: false }));
    });
    notice(Tone::Bad, t().git.pr.failed, Some(error), None, vec![again.build(theme)], theme)
}

fn own(app: &Snowkite, on: &On) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.pr;
    let On { detail, pilot, .. } = *on;
    let (id, url) = (&on.session.id, &detail.url);
    let board = waiting(on);
    let points = fixable(&board);
    let acts = on.allowed && !on.ended();
    let ticks = on.can_fix() && pilot.mode == PilotMode::Manual;
    let chosen = if ticks { ticked(app, on, &points) } else { vec![] };
    let asked = if let [only] = &board.ask[..] { Some(only) } else { None };
    let boxed = ticks && points.len() > 1;
    let draw = |group: &[&PrPoint], with_ticks: bool| {
        let lines = group.iter().map(|one| {
            let tick = (with_ticks && boxed).then(|| (chosen.contains(&one.id), of_tick(id, url, &one.id)));
            point(app, on, one, asked.is_some_and(|asked| asked.id == one.id), tick)
        });
        (!group.is_empty()).then(|| list(lines.collect()))
    };
    let threads = |group: &[PrPoint], with_ticks: bool| draw(&group.iter().filter(|point| point.thread.is_some()).collect::<Vec<_>>(), with_ticks);
    let all = |group: &[PrPoint], with_ticks: bool| draw(&group.iter().collect::<Vec<_>>(), with_ticks);

    let failing: Vec<&PrPoint> = board.blocks.iter().filter(|point| point.check.is_some()).collect();
    let conflicts: Vec<&PrPoint> = board.ask.iter().chain(&board.blocks).filter(|point| point.kind == PointKind::Conflict).collect();
    let answers = board.leave.iter().filter(|point| point.verdict.as_ref().and_then(|verdict| verdict.reply.as_ref()).is_some_and(|reply| !reply.is_empty())).count();

    let problem = pilot.problem.as_ref().filter(|problem| pilot.stopped.is_none() && !problem.is_empty());
    let mut body = col().w_full().gap(sizes::SPACE_2).children(problem.map(|problem| notice(Tone::Warn, problem, None, None, vec![], theme)));
    let is_fixed = pilot.fix.as_ref().is_some_and(|fix| fix.status != FixStatus::Working && !(pilot.mode == PilotMode::Auto && fix.auto));
    if let Some(root) = detail.root.as_deref().filter(|_| is_fixed) {
        body = body.child(fix_card(app, on, root));
    }
    body = body.child(checks(app, id, detail, acts && pilot.mode == PilotMode::Manual, Some(draw(&failing, true))));
    body = body.children(reviewers(app, id, detail, acts && detail.can_write)).children(threads(&board.ask, false)).children(threads(&board.fix, true));
    if pilot.busy == Some(PilotBusy::Triage) {
        body = body.child(busy_note(words.triaging, theme));
    } else if board.unsorted.len() > 1 && ticks {
        let sort = see("pr-triage".to_owned(), &(words.triage)(board.unsorted.len() as f64), None, None, theme, runs(id, url, PrAction::Triage));
        body = body.child(sort.description(words.triage_title).disabled(any_busy(app, id, url)).build().help(words.triage_title));
    }
    body = body.children(all(&board.unsorted, true));
    if !board.leave.is_empty() {
        let count = board.leave.len().to_string();
        let note = if answers > 0 { format!("{count}, {}", (words.ready)(answers as f64)) } else { count };
        body = body.child(fold(app, &format!("pr-fold-leave {url}"), words.leave, Some(note), false, || all(&board.leave, false).unwrap_or_else(col)));
    }
    if !board.done.is_empty() {
        body = body.child(fold(app, &format!("pr-fold-done {url}"), words.done, Some((words.points)(board.done.len() as f64)), false, || {
            let lines = board.done.iter().map(|point| {
                let title = text(title_of(point)).font(sizes::BODY).color(c.text_secondary).truncate().grow(1.0).min_w(0.0);
                row().w_full().min_h(36.0).gap(10.0).items_center().role("listitem").child(icons::sized(icons::check(), sizes::ICON_SM).color(c.text_muted)).child(title)
            });
            list(lines.collect())
        }));
    }
    if !on.ended() {
        if detail.conflicts {
            let row = StateRow::new(icons::alert(), (words.conflict)(&detail.base)).tone(Some(Tone::Warn));
            let row = match draw(&conflicts, true) {
                Some(inside) => row.inside(format!("{url} conflict"), true, inside),
                None => row,
            };
            body = body.child(row.build(app));
        } else if !detail.computing {
            body = body.child(StateRow::new(icons::check(), (words.no_conflict)(&detail.base)).tone(Some(Tone::Good)).build(app));
        }
    }
    if on.allowed {
        let stage = stage_of(detail, pilot);
        match asked.filter(|_| acts && stage == PrStage::Decide) {
            Some(asked) => foot(app, [choose(app, on, asked, true)]),
            None => foot(app, footer(app, on, stage, &points, chosen)),
        }
    }
    body
}

/// What is done next, at the foot of the panel.
fn footer(app: &Snowkite, on: &On, stage: PrStage, points: &[&PrPoint], chosen: Vec<String>) -> Vec<El> {
    let theme = &app.look.theme;
    let words = &t().git.pr;
    let On { detail, pilot, .. } = *on;
    let (id, url) = (&on.session.id, &detail.url);
    let does = |label: &str, action: PrAction| {
        let busy = is_busy(app, id, url, &super::name_of(&action));
        vec![MainAction::new(label, runs(id, url, action)).busy(busy).build(app)]
    };
    match detail.state {
        PullRequestState::Merged => return vec![],
        PullRequestState::Closed => return does(words.reopen, PrAction::Reopen),
        _ => {}
    }
    if let Some(root) = detail.root.as_deref().filter(|_| detail.moved) {
        return catch_up(app, on, root);
    }
    if let Some(fix) = &pilot.fix {
        if fix.status == FixStatus::Working {
            let session_id = id.clone();
            let stop = Button::new("pr-stop", words.stop).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                app.act(tx, |desk| desk.send(&ClientMessage::Interrupt { session_id: session_id.clone() }));
            });
            return vec![stop.build(theme)];
        }
        let words = &t().git.fix;
        let commits = fix.commits.as_ref().map_or(0, Vec::len);
        let replies = answers(app, on).len();
        let label = match (commits as u64 + fix.files.unwrap_or(0) > 0, replies > 0) {
            (true, true) => words.push,
            (true, false) => words.push_only,
            _ => words.reply_only,
        };
        let waits = on.working() || any_busy(app, id, url);
        // while the session works it cannot be undone, and says so by being asleep
        let undo = if waits {
            Button::new("pr-undo-fix", words.undo).tone(Kind::Quiet).small().disabled(true).build(theme)
        } else {
            {
                let asks = &t().common.sure;
                let ask = Ask::new(asks.fix, asks.fix_yes).said(asks.fix_text);
                sure::button(Button::new("pr-undo-fix", words.undo).tone(Kind::Quiet).small(), ask, runs(id, url, PrAction::CancelFix), theme)
            }
        };
        let (whose, of) = (id.clone(), url.clone());
        let main =
            MainAction::new(label, move |app: &mut Snowkite, tx: &mut Tx| push(app, &whose, &of, tx)).note(Some((words.summary)(commits as f64, replies as f64, &detail.viewer)));
        return vec![main.end(undo).busy(is_busy(app, id, url, "push") || fix.status == FixStatus::Pushing).disabled(waits && !is_busy(app, id, url, "push")).build(app)];
    }
    if !points.is_empty() && pilot.mode == PilotMode::Manual {
        if detail.root.is_none() {
            return vec![quiet((words.not_here)(&detail.head), theme).wrap().w_full()];
        }
        let settles = chosen.len() == 1 && points.iter().any(|point| point.id == chosen[0] && point.kind == PointKind::Conflict);
        let label = if settles { words.settle_conflict.to_owned() } else { (words.fix_all)(chosen.len() as f64) };
        let note = if on.working() { t().git.commit.busy } else { words.fix_note };
        let fixing = is_busy(app, id, url, "fix");
        let waits = chosen.is_empty() || on.working() || (any_busy(app, id, url) && !fixing);
        return vec![MainAction::new(label, runs(id, url, PrAction::Fix { items: chosen })).note(Some(note.to_owned())).busy(fixing).disabled(waits).build(app)];
    }
    if stage == PrStage::Draft { does(words.mark_ready, PrAction::Ready) } else { vec![] }
}

/// The answers that leave with the fix: by thread, with their words.
fn answers(app: &Snowkite, on: &On) -> Vec<(String, String)> {
    let all = replies_of(on.detail, on.pilot, &app.state.git).into_iter();
    all.filter(|(_, text)| !js::trim(text).is_empty()).map(|(thread, text)| (thread.id.clone(), text)).collect()
}

fn push(app: &mut Snowkite, id: &str, url: &str, tx: &mut Tx) {
    let Some(on) = read(app, id, url) else { return };
    let answers = answers(app, &on);
    let replies = answers.iter().map(|(thread, text)| (thread.clone(), js::trim(text).to_owned())).collect();
    let of = url.to_owned();
    run(app, id, url, PrAction::Push { replies }, tx, move |app, ok, _| {
        for (thread, text) in answers.iter().filter(|_| ok) {
            sent(app, &reply_key(&of, thread), "", text);
        }
    });
}

/// The commits someone else pushed on the branch, taken in here or handed to the session when both changed the same lines.
fn catch_up(app: &Snowkite, on: &On, root: &str) -> Vec<El> {
    let theme = &app.look.theme;
    let words = &t().git.pr;
    let (id, url) = (&on.session.id, &on.detail.url);
    let failure = app.pull_request.failures.get(&(id.clone(), url.clone()));
    let (whose, of, at) = (id.clone(), url.clone(), root.to_owned());
    if let Some((failure, files)) = failure.and_then(|failure| Some((failure, failure.conflict.clone()?))) {
        let said = notice(Tone::Warn, &(words.conflict)(&on.detail.head), failure.why.clone(), None, vec![], theme);
        let settle = MainAction::new(words.settle_conflict, move |app: &mut Snowkite, tx: &mut Tx| settle(app, &whose, &of, &at, &files, tx));
        return vec![said, settle.busy(is_busy(app, id, url, "settle")).disabled(on.working()).build(app)];
    }
    let said = failure.map(|failure| notice(Tone::Warn, failure.why.as_deref().unwrap_or_default(), None, None, vec![], theme));
    let update = MainAction::new(words.catch_up, move |app: &mut Snowkite, tx: &mut Tx| update(app, &whose, &of, &at, tx));
    said.into_iter().chain([update.busy(is_busy(app, id, url, "update")).disabled(on.working()).build(app)]).collect()
}

fn update(app: &mut Snowkite, id: &str, url: &str, root: &str, tx: &mut Tx) {
    if !start(app, id, url, "update") {
        return;
    }
    let of = (id.to_owned(), url.to_owned());
    act(app, id, GitAction::Update { root: root.to_owned(), own: true }, tx, move |app, outcome, tx| {
        end(app, &of.0, &of.1, "update");
        if !outcome.ok {
            app.pull_request.failures.insert(of, outcome);
            return;
        }
        app.pull_request.failures.remove(&of);
        // it had stopped for those commits
        if app.state.git.pull_request(&of.0, &of.1).is_some_and(|entry| entry.pilot.mode == PilotMode::Auto) {
            act_pr(app, &of.0, &of.1, PrAction::Mode { mode: PilotMode::Auto }, tx, say_failure);
        }
        app.act(tx, |desk| desk.send(&ClientMessage::Pr { session_id: of.0, url: of.1, known: false }));
    });
}

fn settle(app: &mut Snowkite, id: &str, url: &str, root: &str, files: &[String], tx: &mut Tx) {
    if !start(app, id, url, "settle") {
        return;
    }
    let of = (id.to_owned(), url.to_owned());
    act(app, id, GitAction::Settle { root: root.to_owned(), files: files.to_vec(), own: true }, tx, move |app, outcome, tx| {
        end(app, &of.0, &of.1, "settle");
        if toast_failure(app, &outcome, tx) {
            app.pull_request.failures.remove(&of);
        }
    });
}

/// A fix ready to be read: what it changed, its commits, and the answers that leave with it.
fn fix_card(app: &Snowkite, on: &On, root: &str) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.fix;
    let (id, detail) = (&on.session.id, on.detail);
    let Some(fix) = &on.pilot.fix else { return col() };
    let source = Source::Range(GitRange::Since { sha: fix.from.clone() });
    let left = fix.files.filter(|left| *left > 0).map(|left| format!(" {}", (words.left)(left as f64))).unwrap_or_default();
    let mut all = col().w_full().padding(sizes::SPACE_3).gap(2.0).radius(sizes::RADIUS_LG).fill(c.tint_1).role("region").label(words.title);
    all = all.child(text(words.title).font(sizes::STRONG).color(c.text).wrap().w_full().role("heading")).child(quiet(format!("{}{left}", words.text), theme).wrap().w_full());
    all = all.children(app.state.git.listed(id, root, &source).map(|files| file_list(app, id, "fix", root, &files.iter().collect::<Vec<_>>(), &source, false)));
    let mut seen = BTreeSet::new();
    let commits = fix.commits.iter().flatten().filter(|commit| seen.insert(commit.as_str())).map(|commit| {
        let said = text(commit.clone()).font(sizes::BODY).color(c.text_secondary).truncate().grow(1.0).min_w(0.0);
        row().w_full().min_h(32.0).gap(sizes::SPACE_2).items_center().role("listitem").child(icons::sized(icons::commit(), sizes::ICON_SM).color(c.text_muted)).child(said)
    });
    let commits: Vec<El> = commits.collect();
    all = all.children((!commits.is_empty()).then(|| list(commits)));
    for (thread, text_) in replies_of(detail, on.pilot, &app.state.git) {
        let first = thread.comments.first();
        let title = on.pilot.verdicts.get(&thread.id).and_then(|verdict| verdict.title.clone());
        let title = title.unwrap_or_else(|| first_words(first.map_or("", |first| &first.body), ANSWERED));
        let name = (words.to)(first.map_or("", |first| &first.author), &title);
        let pushing = fix.status == FixStatus::Pushing || is_busy(app, id, &detail.url, "push");
        let input = field(app, format!("pr-answer-{}", thread.id), name.clone(), &reply_key(&detail.url, &thread.id), &text_, ANSWER).placeholder(words.no_reply).disabled(pushing);
        let reply = col().w_full().py(sizes::SPACE_2).gap(4.0).border_sides([1.0, 0.0, 0.0, 0.0], c.border);
        all = all.child(reply.child(quiet(name, theme).truncate().w_full().a11y_hidden()).child(input.build(theme)));
    }
    following(app, Want::Files { session: id.clone(), root: root.to_owned(), source }, all)
}

fn icon_of(check: &PrCheck) -> (El, Tone) {
    match check.state {
        CheckState::Failure if check.red_on_base => (icons::failed(), Tone::Warn),
        CheckState::Failure => (icons::failed(), Tone::Bad),
        CheckState::Success => (icons::check(), Tone::Good),
        CheckState::Skipped => (icons::pending(), Tone::Idle),
        _ => (icons::pending(), Tone::Work),
    }
}

/// The checks, open unless they are green. `failing`: those that fail because of this pull request, drawn as its points;
/// none when they are listed with the others.
pub(super) fn checks(app: &Snowkite, id: &str, detail: &PrDetail, acts: bool, failing: Option<Option<El>>) -> El {
    let theme = &app.look.theme;
    let words = &t().git.pr;
    let count = checks_count(detail);
    if detail.checks.is_empty() || count.state == ChecksState::None {
        return StateRow::new(icons::pending(), words.checks).note(words.no_checks).build(app);
    }
    let (total, failed, passed) = (count.total as f64, count.failed as f64, count.passed as f64);
    let ours = |check: &PrCheck| check.state == CheckState::Failure && !check.red_on_base;
    let elsewhere = !detail.checks.iter().any(ours);
    let (icon, tone, note) = match count.state {
        ChecksState::Failure => (icons::failed(), if elsewhere { Tone::Warn } else { Tone::Bad }, (words.red_of)(failed, total)),
        ChecksState::Pending => (icons::starting(), Tone::Work, (words.green_of)(passed, total)),
        _ => (icons::check(), Tone::Good, (words.all_green)(total)),
    };
    // drawn as points, they are not listed again
    let drawn = failing.as_ref().is_some_and(Option::is_some);
    let lines = detail.checks.iter().filter(|check| !drawn || !ours(check)).map(|check| {
        let (icon, tone) = icon_of(check);
        let name = match &check.url {
            Some(url) => check_link(app, &check.name, url),
            None => text(check.name.clone()).font(sizes::BODY).color(theme.colors.text_secondary).truncate().grow(1.0).min_w(0.0),
        };
        let state = if check.red_on_base { (words.red_on_base)(&detail.base) } else { words.check_states.get(check.state.as_str()).unwrap_or_default().to_owned() };
        let again = (check.state == CheckState::Failure && check.run.is_some() && acts).then(|| rerun(app, id, &detail.url, &check.name));
        let icon = icons::sized(icon, sizes::ICON_SM).color(tone_color(tone, theme));
        row().w_full().min_h(36.0).gap(10.0).items_center().role("listitem").child(icon).child(name).child(quiet(state, theme)).children(again)
    });
    let inside = col().w_full().pl(24.0).children(failing.flatten()).child(list(lines.collect()));
    StateRow::new(icon, words.checks).tone(Some(tone)).note(note).inside(format!("{} checks", detail.url), count.state != ChecksState::Success, inside).build(app)
}

fn ask_review(app: &mut Snowkite, id: &str, url: &str, tx: &mut Tx) {
    let draft = format!("reviewer {url}");
    let words = written(app, &draft, "");
    let login = js::trim(&words);
    let login = login.strip_prefix('@').unwrap_or(login).to_owned();
    if login.is_empty() {
        return;
    }
    let adding = format!("reviewer {id} {url}");
    run(app, id, url, PrAction::AskReview { login }, tx, move |app, ok, _| {
        if ok {
            sent(app, &draft, "", &words);
            set(app, &adding, false);
        }
    });
}

/// Who reviews it, and asking someone else to.
pub(super) fn reviewers(app: &Snowkite, id: &str, detail: &PrDetail, acts: bool) -> Option<El> {
    let theme = &app.look.theme;
    let words = &t().git.pr;
    let url = &detail.url;
    if detail.reviewers.is_empty() && !acts {
        return None;
    }
    let rows = detail.reviewers.iter().map(|reviewer| {
        let (icon, tone) = match reviewer.state {
            PrReviewState::Approved => (icons::check(), Some(Tone::Good)),
            PrReviewState::ChangesRequested => (icons::alert(), Some(Tone::Warn)),
            _ => (icons::pending(), None),
        };
        StateRow::new(icon, (words.review_of)(&reviewer.login)).tone(tone).note(words.review_states.get(reviewer.state.as_str()).unwrap_or_default()).build(app)
    });
    let all = col().w_full().gap(if acts { sizes::SPACE_2 } else { 0.0 }).children(rows.collect::<Vec<_>>());
    let adding = format!("reviewer {id} {url}");
    if !acts {
        return Some(all);
    }
    if !is_set(app, &adding, false) {
        let scope = panel(id);
        let press = move |app: &mut Snowkite, tx: &mut Tx| {
            set(app, &adding, true);
            tx.focus_when_shown_in(scope.clone(), "pr-reviewer", false);
        };
        return Some(all.child(see("pr-add-reviewer".to_owned(), words.add_reviewer, Some(icons::plus()), None, theme, press).build()));
    }
    let sends = {
        let (id, url) = (id.to_owned(), url.clone());
        move |app: &mut Snowkite, tx: &mut Tx| ask_review(app, &id, &url, tx)
    };
    let scope = panel(id);
    let input = field(app, "pr-reviewer", words.add_reviewer, &format!("reviewer {url}"), "", LOGIN).placeholder(words.add_reviewer_placeholder);
    let input = input.on_submit(sends.clone()).on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
        let leaves = event.key == Key::Escape;
        if leaves {
            set(app, &adding, false);
            tx.focus_when_shown_in(scope.clone(), "pr-add-reviewer", false);
        }
        leaves
    });
    let send = Button::new("pr-ask-review", words.send).small().disabled(is_busy(app, id, url, "ask")).on_press(sends);
    Some(all.child(inline(input.build(theme), vec![send.build(theme)]).my(sizes::SPACE_2)))
}
