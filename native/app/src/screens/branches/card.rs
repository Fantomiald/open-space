//! What a session's branch says in its conversation: the card at the end (ready to merge, or a merge that did not go
//! through), and a line for each thing that became of it.

use rune::{Color, Cx, El, LiveRegion, Span, Tx, col, el, rich, row, text};
use snowkite_core::help::format::folder_name;
use snowkite_core::protocol::{BranchAction, BranchNews, BranchStatus, ClientMessage, MergeProblem, Session, WorktreeInfo};
use snowkite_core::state::list::worktrees::{BranchCard, branch_card, branch_signature, shown_files};
use snowkite_core::state::thread::Kind;
use snowkite_core::words::t;

use super::{home, last_error, reach, session, written};
use crate::kit::{Button, Tone, icon_button};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::shared::marks::can;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// What was pressed on a card, until the branch is no longer as it was then.
pub(super) struct Pressed {
    stamp: String,
    /// throwing the branch away is being confirmed
    confirming: bool,
    /// asked of the session, that has not answered
    pending: bool,
    refused: u64,
    reach: Option<u64>,
}

fn stamp(session: &Session) -> String {
    let worktree = session.worktree.as_ref();
    let head = worktree.and_then(|worktree| worktree.status.as_ref()).map(|status| &status.head);
    format!("{head:?}:{:?}:{:?}", worktree.and_then(|worktree| worktree.merge.as_ref()).map(|merge| &merge.step), session.state)
}

fn press(app: &mut Snowkite, id: &str, confirming: bool, pending: bool) {
    let Some(session) = session(app, id) else { return };
    let pressed = Pressed { stamp: stamp(session), confirming, pending, refused: last_error(app), reach: reach(app, session.machine.as_deref()) };
    app.branches.cards.insert(id.to_owned(), pressed);
}

/// Lets go of what was pressed once the branch changed or an error was said. A connection lost since gives the buttons
/// back: nothing is asked again by itself.
pub(super) fn follow(app: &mut Snowkite) {
    let mut cards = std::mem::take(&mut app.branches.cards);
    cards.retain(|id, pressed| {
        let Some(session) = session(app, id) else { return false };
        pressed.pending &= pressed.reach == reach(app, session.machine.as_deref());
        pressed.stamp == stamp(session) && pressed.refused >= last_error(app)
    });
    app.branches.cards = cards;
}

fn act(app: &mut Snowkite, id: &str, action: BranchAction, tx: &mut Tx) {
    let confirming = app.branches.cards.get(id).is_some_and(|pressed| pressed.confirming);
    press(app, id, confirming, true);
    let message = ClientMessage::Branch { session_id: id.to_owned(), action };
    if !app.act(tx, |desk| desk.send(&message))
        && let Some(pressed) = app.branches.cards.get_mut(id)
    {
        pressed.pending = false;
    }
}

/// A session with its branch and what its card has to say, when this window may act on it.
fn shown<'a>(app: &'a Snowkite, id: &str) -> Option<(&'a Session, &'a WorktreeInfo, BranchCard<'a>)> {
    let session = session(app, id)?;
    let card = branch_card(session, app.state.desk.ui().branch_snoozes.get(id).map(String::as_str))?;
    // merging or throwing a branch away from a phone needs the desktop's leave (Settings > Devices)
    can(&app.state.store, "branch", session.machine.as_deref()).then_some((session, session.worktree.as_ref()?, card))
}

fn problem_text(problem: &MergeProblem, session: &Session, worktree: &WorktreeInfo) -> Option<String> {
    let words = &t().branches.card.problems;
    Some(match problem {
        MergeProblem::Dirty { count } => (words.dirty)(*count as f64),
        MergeProblem::Behind => (words.behind)(&worktree.base),
        MergeProblem::Overlap { count } => (words.overlap)(home(session), *count as f64),
        MergeProblem::Elsewhere { folder } => (words.elsewhere)(&worktree.base, folder_name(folder)),
        MergeProblem::Git { text } => (words.git)(text),
        MergeProblem::Stopped => words.stopped.to_owned(),
        MergeProblem::Other => return None,
    })
}

fn frame(key: String, icon: El, tone: Color, title: String, theme: &Theme) -> El {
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

fn button(id: &str, action: BranchAction, name: &str, pending: bool) -> Button {
    let id = id.to_owned();
    let key = format!("branch-{id}-{}", if action == BranchAction::Discard { "discard-confirm" } else { action.as_str() });
    Button::new(key, name).small().disabled(pending).on_press(move |app: &mut Snowkite, tx: &mut Tx| act(app, &id, action.clone(), tx))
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
            BranchCard::Failed => menu,
        };
        menu.item(Item::new(words.discard).key(format!("branch-{id}-discard")).icon(icons::remove()).danger(true).apart(false).on_select(move |app, tx| {
            press(app, &discard, true, false);
            tx.focus_when_shown(format!("branch-{discard}-discard-confirm"), false);
        }))
    });
    row().grow(1.0).justify_end().child(menu)
}

/// Throwing the branch away is confirmed in the card itself.
fn confirm(id: &str, session: &Session, worktree: &WorktreeInfo, pending: bool, theme: &Theme) -> El {
    let words = &t().branches.card;
    let question = (words.discard_question)(&worktree.branch);
    let mut said = format!("{question} {}", (words.discard_text)(home(session)));
    if let Some(status) = worktree.status.as_ref().filter(|status| !status.local_files.is_empty()) {
        said = format!("{said} {}", (t().branches.local_files)(&shown_files(&status.local_files)));
    }
    if worktree.borrowed == Some(true) {
        said = format!("{said} {}", words.desktop);
    }
    let strong = Span::new(0, question.len()).weight(sizes::MEDIUM).color(theme.colors.error);
    let cancel = id.to_owned();
    let cancel = Button::new(format!("branch-{id}-cancel"), words.cancel).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        app.branches.cards.remove(&cancel);
        tx.focus_when_shown(format!("branch-{cancel}-more-trigger"), false);
    });
    let throw = button(id, BranchAction::Discard, words.discard_confirm, pending).icon(icons::remove()).tone(Tone::Danger);
    col()
        .w_full()
        .gap(8.0)
        .role("alert")
        .label(said.clone())
        .child(rich(said, vec![strong]).font(sizes::BODY).color(theme.colors.text_muted).wrap().w_full().a11y_hidden())
        .child(actions().child(cancel.build(theme)).child(throw.build(theme)))
}

/// The card at the end of an isolated session's conversation.
pub(super) fn view(app: &Snowkite, id: &str) -> Option<El> {
    let (session, worktree, card) = shown(app, id)?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().branches.card;
    let pressed = app.branches.cards.get(id);
    let pending = pressed.is_some_and(|pressed| pressed.pending);
    let mut buttons = vec![];
    let view = match card {
        BranchCard::Failed => {
            let problem = worktree.merge.as_ref().and_then(|merge| merge.problem.as_ref()).and_then(|problem| problem_text(problem, session, worktree));
            buttons.push(button(id, BranchAction::Merge, words.retry, pending).icon(icons::refresh()).tone(Tone::Primary));
            buttons.push(button(id, BranchAction::Dismiss, words.dismiss, pending).tone(Tone::Quiet).help(words.dismiss_title));
            frame(format!("branch-{id}"), icons::failed(), c.error, words.failed.to_owned(), theme).children(problem.map(|problem| paragraph(problem, theme)))
        }
        BranchCard::Ready(status) => {
            buttons.push(button(id, BranchAction::Merge, words.merge, pending).icon(icons::merge()).tone(Tone::Primary).help((words.merge_title)(&worktree.base)));
            if worktree.can_pr == Some(true) {
                buttons.push(button(id, BranchAction::Pr, words.pull_request, pending).icon(icons::pull_request()).help((words.pull_request_title)(&worktree.base)));
            }
            frame(format!("branch-{id}"), icons::merge(), c.reply, (words.ready)(&worktree.base), theme).child(facts(worktree, status, theme))
        }
    };
    let view = view.live_region(LiveRegion::Polite);
    if pressed.is_some_and(|pressed| pressed.confirming) {
        return Some(view.child(confirm(id, session, worktree, pending, theme)));
    }
    // a branch of Claude Desktop's goes from Desktop too: said before anything is done
    let desktop = (worktree.borrowed == Some(true)).then(|| paragraph(words.desktop.to_owned(), theme));
    Some(view.children(desktop).child(actions().children(buttons.into_iter().map(|button| button.build(theme))).child(more(id, theme))))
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
