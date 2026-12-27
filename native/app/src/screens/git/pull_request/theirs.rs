//! A pull request of someone else: read here, then reviewed with the points the session proposes.

use rune::{Cursor, Cx, El, ScrollSpec, TextStyle, Tx, col, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{GitFile, PrAction, PullRequestState, ReviewEvent, ReviewNote, ReviewPoint, SessionState};
use snowkite_core::rules::js;
use snowkite_core::state::desk::ToastKind;
use snowkite_core::state::git::{OpenFile, Source};
use snowkite_core::words::t;

use super::{On, any_busy, description, field, is_busy, is_set, list, opens, read, run, runs, sent, set, written};
use crate::kit::{Button, icon_button};
use crate::screens::git::panel::parts::{Choice, MainAction, file_path, fold, foot, note, quiet, section, tick};
use crate::screens::git::panel::{Want, file_list, following};
use crate::theme::sizes;
use crate::{Snowkite, icons};

fn of_body(url: &str) -> String {
    format!("review {url}")
}

fn of_point(url: &str, point: &str) -> String {
    format!("point {url} {point}")
}

fn of_tick(url: &str, point: &str) -> String {
    format!("theirs {url} {point}")
}

/// The points that leave with the review, as the user left them.
fn kept(app: &Snowkite, on: &On) -> Vec<ReviewNote> {
    let url = &on.detail.url;
    let points = on.pilot.points.iter().flatten().filter(|point| is_set(app, &of_tick(url, &point.id), true));
    let notes = points.map(|point| ReviewNote { path: point.path.clone(), line: point.line, text: written(app, &of_point(url, &point.id), &point.text) });
    notes.filter(|note| !js::trim(&note.text).is_empty()).collect()
}

fn submit(app: &mut Snowkite, id: &str, url: &str, event: &ReviewEvent, tx: &mut Tx) {
    let Some(on) = read(app, id, url) else { return };
    let points = kept(app, &on);
    let body = written(app, &of_body(url), "");
    let mut drafts = vec![(of_body(url), body.clone())];
    drafts.extend(on.pilot.points.iter().flatten().map(|point| (of_point(url, &point.id), written(app, &of_point(url, &point.id), &point.text))));
    let action = PrAction::SubmitReview { event: event.clone(), body, points, head_sha: on.detail.head_sha.clone() };
    run(app, id, url, action, tx, move |app, ok, tx| {
        if ok {
            for (draft, text) in &drafts {
                sent(app, draft, "", text);
            }
            app.act(tx, |desk| desk.toast(ToastKind::Success, t().git.theirs.sent));
        }
    });
}

/// What the review can say: nothing written, it can only approve. The first is that of the main button.
fn choices(app: &Snowkite, id: &str, url: &str) -> Vec<(ReviewEvent, &'static str, &'static str)> {
    let words = &t().git.theirs;
    let Some(on) = read(app, id, url) else { return vec![] };
    let points = !kept(app, &on).is_empty();
    let approve = (ReviewEvent::Approve, words.approve, words.approve_text);
    if !points && js::trim(&written(app, &of_body(url), "")).is_empty() {
        return vec![approve];
    }
    let comment = (ReviewEvent::Comment, words.comment, words.comment_text);
    let request = (ReviewEvent::RequestChanges, words.request, words.request_text);
    if points { vec![comment, approve, request] } else { vec![approve, comment, request] }
}

fn point(app: &Snowkite, id: &str, url: &str, point: &ReviewPoint) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let (draft, ticked) = (of_point(url, &point.id), of_tick(url, &point.id));
    let on = is_set(app, &ticked, true);
    let said = written(app, &draft, &point.text);
    let place = (!point.path.is_empty()).then(|| {
        let look = row().key(format!("pr-place-{}", point.id)).w_full().gap(sizes::SPACE_2).items_center().cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus);
        let look = look.child(file_path(&point.path, &theme.colors)).children(point.line.map(|line| quiet(line.to_string(), theme)));
        let file = OpenFile { root: String::new(), path: point.path.clone(), source: Source::Pr(url.to_owned()), line: point.line };
        let whose = id.to_owned();
        let press = move |app: &mut Snowkite, _: &mut Tx| app.state.git.open_file(&whose, Some(file.clone()));
        headless::Button::new(look).label(point.line.map_or(point.path.clone(), |line| format!("{} {line}", point.path))).on_press(press).build()
    });
    let words = field(app, format!("pr-note-{}", point.id), t().git.pr.reply_placeholder, &draft, &point.text, usize::MAX).rows(2, 12).build(theme);
    let tick = tick(format!("pr-tick-{}", point.id), on, said, false, theme, move |app, on, _| set(app, &ticked, on));
    let inside = col().grow(1.0).min_w(0.0).gap(3.0).children(place).child(words);
    row().w_full().py(sizes::SPACE_2).gap(10.0).items_start().role("listitem").child(row().pt(2.0).child(tick)).child(inside)
}

/// Someone else's, in the place of the steps: its review.
pub fn other(app: &Snowkite, id: &str, url: &str, _: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.theirs;
    let Some(on) = read(app, id, url) else { return col() };
    let On { detail, pilot, .. } = on;
    let acts = on.allowed && !on.ended();
    let lead = match detail.state {
        PullRequestState::Merged => t().git.status.merged[0],
        PullRequestState::Closed => t().git.status.closed[0],
        _ => words.lead,
    };
    let title =
        text(detail.title.clone()).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(sizes::TEXT_MD * 1.35)).color(c.text).wrap().wrap_anywhere().w_full().role("heading");
    let said = text(format!("{}. {lead}", (words.by)(&detail.author))).font(sizes::BODY).color(c.text_muted).wrap().w_full();
    let open = icon_button("pr-open-url", t().git.open, icons::external_link()).on_press(opens(url)).build(theme).role("link");
    let head = row().w_full().gap(sizes::SPACE_3).items_start().child(col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(said)).child(open);
    let mut all = col().key("git-body").w_full().grow(1.0).min_h(0.0).px(16.0).pt(16.0).pb(24.0).scroll(ScrollSpec::default()).child(head);
    if acts && pilot.points.is_none() {
        all = all.child(row().w_full().mt(sizes::SPACE_4).child(if pilot.busy == Some(snowkite_core::protocol::PilotBusy::Review) {
            super::busy_note(words.asking, theme)
        } else {
            let ask = Button::new("pr-ask", words.ask).icon(icons::sparkles()).help(words.ask_title);
            ask.disabled(any_busy(app, id, url) || on.session.state == SessionState::Work).on_press(runs(id, url, PrAction::Review)).build(theme)
        }));
    }
    if let Some(points) = pilot.points.as_ref().filter(|_| !on.ended()) {
        let inside = if points.is_empty() { note(words.none, theme) } else { list(points.iter().map(|one| point(app, id, url, one)).collect()) };
        all = all.child(section(words.points, (!points.is_empty()).then(|| points.len().to_string()), inside, theme));
    }
    let source = Source::Pr(url.to_owned());
    let files = app.state.git.listed(id, "", &source);
    let count = files.map_or(detail.files, |files| files.len() as u64);
    let inside = match files {
        Some(files) => file_list(app, id, "pr", "", &files.iter().collect::<Vec<&GitFile>>(), &source, false),
        None => note(t().git.pr.reading, theme),
    };
    let inside = following(app, Want::Files { session: id.to_owned(), root: String::new(), source }, col().w_full().child(inside));
    all = all.child(section(t().git.work.list, Some((t().git.work.count)(count as f64)), inside, theme));
    all = all.child(super::feedback::checks(app, id, detail, acts && detail.can_write, None)).children(super::feedback::reviewers(app, id, detail, false));
    if !js::trim(&detail.body).is_empty() {
        all = all.child(fold(app, &format!("pr-fold-body {url}"), t().git.pr.description, None, true, || description(app, id, detail)));
    }
    if acts {
        let view = field(app, "pr-view", words.body, &of_body(url), "", usize::MAX).placeholder(words.body_placeholder).rows(2, 7).build(theme);
        let choices_ = choices(app, id, url);
        let presses = |event: ReviewEvent| {
            let (id, url) = (id.to_owned(), url.to_owned());
            move |app: &mut Snowkite, tx: &mut Tx| submit(app, &id, &url, &event, tx)
        };
        let (event, label, _) = choices_[0].clone();
        let count = (words.count)(kept(app, &on).len() as f64, &detail.viewer);
        let mut main = MainAction::new(label, presses(event)).note(Some(count)).busy(is_busy(app, id, url, "submit"));
        if choices_.len() > 1 {
            let (whose, of) = (id.to_owned(), url.to_owned());
            main = main.choices(&format!("review-{id}"), move |app| {
                let others = choices(app, &whose, &of).into_iter().skip(1).map(|(event, label, said)| {
                    let (id, url) = (whose.clone(), of.clone());
                    Choice::new(label, move |app, tx| submit(app, &id, &url, &event, tx)).text(said)
                });
                others.collect()
            });
        }
        foot(app, [view, main.build(app)]);
    }
    all
}
