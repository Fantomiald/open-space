//! What a session's branch says in its conversation: the card at the end (ready to merge, or a merge that did not go
//! through), and a line for each thing that became of it.

use rune::{Color, Cx, El, LiveRegion, ScrollSpec, Span, TextStyle, Tx, col, el, rich, row, text};
use snowkite_core::help::format::folder_name;
use snowkite_core::protocol::{BranchAction, BranchNews, BranchStatus, ClientMessage, MergeProblem, Session, WorktreeInfo};
use snowkite_core::state::list::worktrees::{BranchCard, branch_card, branch_signature, queue_stage, shown_files};
use snowkite_core::state::thread::Kind;
use snowkite_core::words::t;

use super::{home, last_error, queue, reach, session, written};
use crate::kit::{Button, Tone, icon_button};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::shared::marks::{can, can_set};
use crate::screens::shared::sure::{self, Ask};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// What was pressed on a card, until the branch is no longer as it was then.
pub(super) struct Pressed {
    stamp: String,
    /// asked of the session, that has not answered
    pending: Option<BranchAction>,
    refused: u64,
    reach: Option<u64>,
}

fn stamp(session: &Session) -> String {
    let worktree = session.worktree.as_ref();
    let head = worktree.and_then(|worktree| worktree.status.as_ref()).map(|status| &status.head);
    let step = worktree.and_then(|worktree| worktree.merge.as_ref()).map(|merge| &merge.step);
    format!("{head:?}:{step:?}:{:?}:{:?}", queue_stage(session), session.state)
}

fn press(app: &mut Snowkite, id: &str, pending: Option<BranchAction>) {
    let Some(session) = session(app, id) else { return };
    let pressed = Pressed { stamp: stamp(session), pending, refused: last_error(app), reach: reach(app, session.machine.as_deref()) };
    app.branches.cards.insert(id.to_owned(), pressed);
}

/// Lets go of what was pressed once the branch changed or an error was said. A connection lost since gives the buttons
/// back: nothing is asked again by itself.
pub(super) fn follow(app: &mut Snowkite) {
    let mut cards = std::mem::take(&mut app.branches.cards);
    cards.retain(|id, pressed| {
        let Some(session) = session(app, id) else { return false };
        if pressed.reach != reach(app, session.machine.as_deref()) {
            pressed.pending = None;
        }
        pressed.stamp == stamp(session) && pressed.refused >= last_error(app)
    });
    app.branches.cards = cards;
}

pub(super) fn act(app: &mut Snowkite, id: &str, action: BranchAction, tx: &mut Tx) {
    // no place without a check to run: its command is asked for first
    if action == BranchAction::Queue && session(app, id).and_then(|session| session.worktree.as_ref()?.can_check) != Some(true) {
        return queue::ask(app, id, tx);
    }
    press(app, id, Some(action.clone()));
    let message = ClientMessage::Branch { session_id: id.to_owned(), action };
    if !app.act(tx, |desk| desk.send(&message))
        && let Some(pressed) = app.branches.cards.get_mut(id)
    {
        pressed.pending = None;
    }
}

/// A session with its branch and what its card has to say, when this window may act on it.
fn shown<'a>(app: &'a Snowkite, id: &str) -> Option<(&'a Session, &'a WorktreeInfo, BranchCard<'a>)> {
    let session = session(app, id)?;
    let card = branch_card(session, app.state.desk.ui().branch_snoozes.get(id).map(String::as_str))?;
    // merging or throwing a branch away from a phone needs the desktop's leave (Settings > Devices)
    can(&app.state.store, "branch", session.machine.as_deref()).then_some((session, session.worktree.as_ref()?, card))
}

/// `place`: where the project's check command is written, as this window reaches it.
fn problem_text(problem: &MergeProblem, session: &Session, worktree: &WorktreeInfo, place: &str) -> Option<String> {
    let words = &t().branches.card.problems;
    Some(match problem {
        MergeProblem::Dirty { count } => (words.dirty)(*count as f64),
        MergeProblem::Behind => (words.behind)(&worktree.base),
        MergeProblem::Overlap { count } => (words.overlap)(home(session), *count as f64),
        MergeProblem::Elsewhere { folder } => (words.elsewhere)(&worktree.base, folder_name(folder)),
        MergeProblem::Git { text } => (words.git)(text),
        MergeProblem::Stopped => words.stopped.to_owned(),
        MergeProblem::Conflict { files } => (words.conflict)(&worktree.base, &shown_files(files)),
        MergeProblem::Red { code, .. } => (words.red)(*code as f64),
        MergeProblem::NoStart { code, .. } => (words.no_start)(*code as f64, place),
        MergeProblem::TimedOut { minutes, .. } => (words.timed_out)(*minutes as f64, place),
        MergeProblem::NoCheck => (words.no_check)(place),
        MergeProblem::Other => return None,
    })
}

/// The end of what a check wrote, which says why: its end is shown first.
fn output(id: &str, problem: &MergeProblem, theme: &Theme) -> Option<El> {
    let (MergeProblem::Red { output, .. } | MergeProblem::NoStart { output, .. } | MergeProblem::TimedOut { output, .. }) = problem else { return None };
    let output = output.trim();
    let c = &theme.colors;
    let key = format!("branch-{id}-output");
    let opened = key.clone();
    let words = text(output.to_owned()).font(TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).mono()).color(c.text_secondary).wrap().wrap_anywhere().w_full();
    (!output.is_empty()).then(|| {
        col()
            .key(key)
            .w_full()
            .max_h(192.0)
            .px(12.0)
            .py(8.0)
            .radius(sizes::RADIUS_MD)
            .border(1.0, c.tint_2)
            .scroll(ScrollSpec::default())
            .focusable(true)
            .focus_ring(2.0, 2.0, c.focus)
            .role("log")
            .label(t().branches.card.queue.output)
            .child(words)
            .on_mount(move |_: &mut Snowkite, tx: &mut Tx| tx.scroll_to_bottom_instant(opened.clone()))
    })
}

pub(super) fn frame(key: String, icon: El, tone: Color, title: String, theme: &Theme) -> El {
    let c = &theme.colors;
    let name = text(title.clone()).font(sizes::STRONG.lh(sizes::TEXT_SM * 1.4)).color(c.text).wrap().shrink().min_w(0.0);
    let head = row().w_full().gap(8.0).items_center().role("heading").label(title.clone()).child(icons::sized(icon, sizes::ICON_SM).color(tone)).child(name.a11y_hidden());
    // the page's padding with its border, which takes no room here
    col().key(key).w_full().min_w(0.0).gap(6.0).padding(13.0).radius(sizes::RADIUS_LG).fill(c.node).border(1.0, c.tint_2).role("group").label(title).child(head)
}

fn paragraph(words: String, theme: &Theme) -> El {
    text(words).font(sizes::SMALL).color(theme.colors.text_muted).wrap().w_full()
}

/// "3 commits": the number stands out, the word does not.
fn count(words: String, theme: &Theme) -> El {
    let number = words.bytes().take_while(u8::is_ascii_digit).count();
    let spans = if number > 0 { vec![Span::new(0, number).weight(sizes::SEMIBOLD).color(theme.colors.text)] } else { vec![] };
    rich(words, spans).font(sizes::SMALL).color(theme.colors.text_muted)
}

fn facts(worktree: &WorktreeInfo, status: &BranchStatus, theme: &Theme) -> El {
    let words = &t().branches.card;
    let pending = if status.dirty > 0 { (words.dirty)(status.dirty as f64) } else { words.clean.to_owned() };
    row()
        .w_full()
        .flex_wrap()
        .items_baseline()
        .gaps(4.0, 12.0)
        .child(written(&worktree.branch, sizes::TEXT_XS, theme))
        .children((status.ahead > 0).then(|| count((words.commits)(status.ahead as f64), theme)))
        .child(count((words.files)(status.files as f64), theme))
        .child(text(pending).font(sizes::SMALL).color(theme.colors.text_muted))
}

fn actions() -> El {
    row().w_full().flex_wrap().items_center().gap(6.0).mt(4.0)
}

fn button(id: &str, action: BranchAction, name: &str, pending: Option<&BranchAction>) -> Button {
    let id = id.to_owned();
    let busy = pending == Some(&action);
    let key = format!("branch-{id}-{}", action.as_str());
    Button::new(key, name).busy(busy).disabled(pending.is_some() && !busy).on_press(move |app: &mut Snowkite, tx: &mut Tx| act(app, &id, action.clone(), tx))
}

/// The other choices of a card: later (one that is ready), throw the branch away.
fn more(id: &str, theme: &Theme) -> El {
    let words = &t().branches.card;
    let id = id.to_owned();
    let trigger = icon_button("", words.more, icons::more()).build(theme).size(sizes::CONTROL, sizes::CONTROL).has_popup(rune::HasPopup::Menu);
    let menu = menu_under(format!("branch-{id}-more"), trigger, move |app| {
        let words = &t().branches.card;
        let menu = MenuItems::new(words.more).min_width(208.0);
        // none once there is no card any more: the menu closes by itself
        let Some((_, _, card)) = shown(app, &id) else { return menu };
        let (later, discard) = (id.clone(), id.clone());
        let menu = match card {
            BranchCard::Ready(status) => {
                let signature = branch_signature(status);
                let item = Item::new(words.later).key(format!("branch-{id}-later")).icon(icons::timer()).help(words.later_title);
                menu.item(item.on_select(move |app, tx| app.act(tx, |desk| desk.snooze_branch(&later, &signature))))
            }
            BranchCard::Queued | BranchCard::Failed => menu,
        };
        menu.item(Item::new(words.discard).key(format!("branch-{id}-discard")).icon(icons::remove()).danger(true).on_select(move |app, tx| {
            let Some(ask) = shown(app, &discard).map(|(session, worktree, _)| question(session, worktree)) else { return };
            let id = discard.clone();
            sure::ask(app, ask, move |app, tx| act(app, &id, BranchAction::Discard, tx), tx);
        }))
    });
    row().grow(1.0).justify_end().child(menu)
}

/// Before the branch is thrown away: what goes with it.
fn question(session: &Session, worktree: &WorktreeInfo) -> Ask {
    let words = &t().branches.card;
    let mut said = (words.discard_text)(home(session));
    if let Some(status) = worktree.status.as_ref().filter(|status| !status.local_files.is_empty()) {
        said = format!("{said} {}", (t().branches.local_files)(&shown_files(&status.local_files)));
    }
    if worktree.borrowed == Some(true) {
        said = format!("{said} {}", words.desktop);
    }
    Ask::new((words.discard_question)(&worktree.branch), words.discard_confirm).said(said)
}

/// The card at the end of an isolated session's conversation.
pub(super) fn view(app: &Snowkite, id: &str) -> Option<El> {
    let (session, worktree, card) = shown(app, id)?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().branches.card;
    let pressed = app.branches.cards.get(id);
    let pending = pressed.and_then(|pressed| pressed.pending.as_ref());
    let mut buttons = vec![];
    let view = match card {
        BranchCard::Queued => {
            if queue_stage(session) != Some("landing") {
                let leave = button(id, BranchAction::LeaveQueue, words.queue.leave, pending).icon(icons::close()).help(words.queue.leave_title);
                buttons.push(leave);
            }
            queue::card(app, session, &worktree.base, theme)
        }
        BranchCard::Failed => {
            let merge = worktree.merge.as_ref();
            let problem = merge.and_then(|merge| merge.problem.as_ref());
            let writes = session.machine.is_none() && can_set(&app.state.store, "projectScripts");
            let place = if writes { words.queue.here } else { words.queue.there };
            let said = problem.and_then(|problem| problem_text(problem, session, worktree, place));
            let again = if merge.is_some_and(|merge| merge.queued == Some(true)) { BranchAction::Queue } else { BranchAction::Merge };
            buttons.push(button(id, again, words.retry, pending).icon(icons::refresh()).tone(Tone::Primary));
            buttons.push(button(id, BranchAction::Dismiss, words.dismiss, pending).tone(Tone::Quiet).help(words.dismiss_title));
            let told = said.map(|said| paragraph(said, theme));
            frame(format!("branch-{id}"), icons::failed(), c.error, words.failed.to_owned(), theme).children(told).children(problem.and_then(|problem| output(id, problem, theme)))
        }
        BranchCard::Ready(status) => {
            buttons.push(button(id, BranchAction::Merge, words.merge, pending).icon(icons::merge()).tone(Tone::Primary).help((words.merge_title)(&worktree.base)));
            let queue = button(id, BranchAction::Queue, words.queue.action, pending).icon(icons::timer()).help((words.queue.action_title)(&worktree.base));
            buttons.push(queue);
            if worktree.can_pr == Some(true) {
                buttons.push(button(id, BranchAction::Pr, words.pull_request, pending).icon(icons::pull_request()).help((words.pull_request_title)(&worktree.base)));
            }
            frame(format!("branch-{id}"), icons::merge(), c.reply, (words.ready)(&worktree.base), theme).child(facts(worktree, status, theme))
        }
    };
    let view = view.live_region(LiveRegion::Polite);
    if pending == Some(&BranchAction::Discard) {
        let going = Button::new(format!("branch-{id}-discarding"), words.discarding).busy(true);
        return Some(view.child(actions().child(going.build(theme))));
    }
    // a branch of Claude Desktop's goes from Desktop too: said before anything is done
    let desktop = (worktree.borrowed == Some(true)).then(|| paragraph(words.desktop.to_owned(), theme));
    // in the queue, only leaving it is offered
    let more = (!matches!(card, BranchCard::Queued)).then(|| more(id, theme));
    let foot = (!buttons.is_empty()).then(|| actions().children(buttons.into_iter().map(|button| button.build(theme))).children(more));
    Some(view.children(desktop).children(foot))
}

/// What happened to a branch, as a line of its conversation: the last of this session.
pub fn news(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    let last = app.state.items(id).iter().rev().find(|item| matches!(item.kind, Kind::Branch { .. })).map(|item| item.id);
    last.map_or_else(el, |item| news_item(app, id, item, cx))
}

/// The same for one item of the conversation.
pub fn news_item(app: &Snowkite, id: &str, item: u64, _: &mut Cx<Snowkite>) -> El {
    let Some(Kind::Branch { what, branch, base, behind }) = app.state.items(id).iter().find(|each| each.id == item).map(|item| &item.kind) else { return el() };
    let folder = session(app, id).map(home).unwrap_or_default();
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().branches.card;
    let (icon, tone, title, said) = match what {
        BranchNews::Moved => (icons::refresh(), c.permission, (words.moved)(base), (words.moved_text)(base, behind.map(|behind| behind as f64))),
        BranchNews::Merged => (icons::check(), c.reply, (words.merged)(base), (words.merged_text)(folder, base)),
        BranchNews::Discarded => (icons::remove(), c.text_muted, words.discarded.to_owned(), (words.discarded_text)(branch, folder)),
        BranchNews::Kept => (icons::branch(), c.text_muted, words.kept.to_owned(), (words.kept_text)(branch)),
        BranchNews::Cleaned => (icons::branch(), c.text_muted, words.cleaned.to_owned(), (words.cleaned_text)(branch, folder)),
        BranchNews::Other(_) => return el(),
    };
    frame(format!("branch-{id}-news-{item}"), icon, tone, title, theme).child(paragraph(said, theme))
}
