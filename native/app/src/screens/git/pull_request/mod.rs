//! The pull request of a session, inside the Git panel (`src/command/GitPullRequest.tsx`): each function draws one of
//! the panel's steps, from what `app.state.git` has of the pull request at `url`.
//!
//! `create` opens one, `feedback` its checks, its reviews and its comments, `points` one of them, `merge` its end,
//! `theirs` one of someone else.

mod create;
mod feedback;
mod merge;
mod points;
#[cfg(test)]
mod tests;
mod theirs;

use std::collections::{BTreeMap, BTreeSet};

use rune::{Cursor, Cx, El, IntoPressHandler, TextEdit, TextStyle, Tx, col, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{
    ClientMessage, Forge, ForgeStatus, GitOutcome, Message, PrAction, PrCheck, PrDetail, PrPilot, PullRequestLink, PullRequestState, Session, SessionState,
};
use snowkite_core::rules::js;
use snowkite_core::state::{Change, git};
use snowkite_core::words::t;

use super::panel::act_pr;
use super::panel::parts::{MainAction, foot, quiet, toast_failure};
use crate::desktop::files::open_link;
use crate::kit::Field;
use crate::kit::shown::Copied;
use crate::screens::shared::marks::can;
use crate::screens::shared::media::Prose;
use crate::theme::{Theme, sizes};
use crate::{Place, Snowkite, icons};

pub use create::create;
pub use feedback::feedback;
pub use merge::merge;
pub use theirs::other;

/// The longest answer, in UTF-16 units as the page counts them.
const ANSWER: usize = 5000;

/// What is being written and what is picked, by the pull request's address.
#[derive(Default)]
pub struct PullRequest {
    /// the fields, by the draft each writes
    fields: BTreeMap<String, Written>,
    /// what was asked and has not ended: its session, its pull request or its repository, and what it is
    busy: BTreeSet<(String, String, String)>,
    /// what the user turned on or off, against what it is from the start
    set: BTreeMap<String, bool>,
    /// how opening one, or taking the commits of someone else in, failed last: by session, and address or root
    failures: BTreeMap<(String, String), GitOutcome>,
    /// the checks asked to run again, by address and name, until they are no longer red
    again: BTreeSet<(String, String)>,
    sure: Option<merge::Sure>,
    /// what the command lines of the forges say, none until the server has told
    forges: Option<Vec<ForgeStatus>>,
    copied: Copied,
}

/// A field, and the words it was last given or gave.
#[derive(Default)]
struct Written {
    edit: TextEdit,
    synced: String,
}

impl Place for PullRequest {
    fn changed(app: &mut Snowkite, change: &Change, _: &mut Tx) {
        if let Change::Git(git::Change::PullRequest(id)) = change {
            let git = &app.state.git;
            let is_red = |check: &PrCheck| check.state == snowkite_core::protocol::CheckState::Failure;
            app.pull_request.again.retain(|(url, name)| {
                let detail = git.pull_request(id, url).and_then(|entry| entry.detail.as_ref());
                detail.is_none_or(|detail| detail.checks.iter().any(|check| check.name == *name && is_red(check)))
            });
        }
    }

    fn heard(app: &mut Snowkite, text: &str, _: &mut Tx) {
        if let Some(Message::Forges { forges }) = snowkite_core::protocol::parse(text) {
            app.pull_request.forges = Some(forges);
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        let copied = app.pull_request.copied.poll(now);
        merge::forget(app, now, tx) || copied
    }
}

/// A pull request read, and what may be done with it from here.
struct On<'a> {
    session: &'a Session,
    detail: &'a PrDetail,
    pilot: &'a PrPilot,
    /// this window may act on it
    allowed: bool,
}

fn read<'a>(app: &'a Snowkite, id: &str, url: &str) -> Option<On<'a>> {
    let session = find(app, id)?;
    let entry = app.state.git.pull_request(id, url)?;
    let allowed = can(&app.state.store, "prAct", session.machine.as_deref());
    Some(On { session, detail: entry.detail.as_ref()?, pilot: &entry.pilot, allowed })
}

impl On<'_> {
    fn ended(&self) -> bool {
        matches!(self.detail.state, PullRequestState::Merged | PullRequestState::Closed)
    }

    fn working(&self) -> bool {
        matches!(self.session.state, SessionState::Work | SessionState::Perm)
    }

    /// The session can be put on it: its branch is here, and nothing else is under way.
    fn can_fix(&self) -> bool {
        self.allowed && !self.ended() && self.pilot.fix.is_none() && self.detail.root.is_some() && !self.working()
    }
}

fn find<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

fn link_of<'a>(app: &'a Snowkite, id: &str, url: &str) -> Option<&'a PullRequestLink> {
    find(app, id)?.pull_requests.iter().flatten().find(|link| link.url == url)
}

/// What tells an action from the others of the same pull request while it is under way.
fn name_of(action: &PrAction) -> String {
    match action {
        PrAction::Triage => "triage".to_owned(),
        PrAction::Fix { .. } => "fix".to_owned(),
        PrAction::Choose { item, .. } => format!("choose {item}"),
        PrAction::CancelFix => "cancel".to_owned(),
        PrAction::Push { .. } => "push".to_owned(),
        PrAction::Reply { thread, .. } => format!("reply {thread}"),
        PrAction::Rerun { check } => format!("rerun {check}"),
        PrAction::Method { method } => format!("method {}", method.as_str()),
        PrAction::Merge { .. } => "merge".to_owned(),
        PrAction::Ready => "ready".to_owned(),
        PrAction::Reopen => "reopen".to_owned(),
        PrAction::AskReview { .. } => "ask".to_owned(),
        PrAction::Review => "review".to_owned(),
        PrAction::SubmitReview { .. } => "submit".to_owned(),
        PrAction::Mode { .. } | PrAction::SetOption { .. } => "pilot".to_owned(),
    }
}

fn is_busy(app: &Snowkite, id: &str, on: &str, what: &str) -> bool {
    app.pull_request.busy.iter().any(|(session, of, name)| session == id && of == on && name == what)
}

/// Something is under way on this pull request.
fn any_busy(app: &Snowkite, id: &str, on: &str) -> bool {
    app.pull_request.busy.iter().any(|(session, of, _)| session == id && of == on)
}

/// Notes that `what` starts; false when it is already under way.
fn start(app: &mut Snowkite, id: &str, on: &str, what: &str) -> bool {
    app.pull_request.busy.insert((id.to_owned(), on.to_owned(), what.to_owned()))
}

fn end(app: &mut Snowkite, id: &str, on: &str, what: &str) {
    app.pull_request.busy.remove(&(id.to_owned(), on.to_owned(), what.to_owned()));
}

/// Asks for an action, once until it ends; why it failed is said, then `then` is told whether it went through.
fn run(app: &mut Snowkite, id: &str, url: &str, action: PrAction, tx: &mut Tx, then: impl FnOnce(&mut Snowkite, bool, &mut Tx) + 'static) {
    let what = name_of(&action);
    if !start(app, id, url, &what) {
        return;
    }
    let (whose, of) = (id.to_owned(), url.to_owned());
    act_pr(app, id, url, action, tx, move |app, outcome, tx| {
        end(app, &whose, &of, &what);
        let ok = toast_failure(app, &outcome, tx);
        then(app, ok, tx);
    });
}

/// A press that asks for this, and nothing after it.
fn runs(id: &str, url: &str, action: PrAction) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    let (id, url) = (id.to_owned(), url.to_owned());
    move |app: &mut Snowkite, tx: &mut Tx| run(app, &id, &url, action.clone(), tx, |_, _, _| {})
}

fn is_set(app: &Snowkite, key: &str, at_first: bool) -> bool {
    app.pull_request.set.get(key).copied().unwrap_or(at_first)
}

fn set(app: &mut Snowkite, key: &str, on: bool) {
    app.pull_request.set.insert(key.to_owned(), on);
}

/// What the user wrote under `draft`, else `first`.
fn written(app: &Snowkite, draft: &str, first: &str) -> String {
    app.state.git.drafted(draft).unwrap_or(first).to_owned()
}

/// Lets go of a draft that has left, unless it was changed since.
fn sent(app: &mut Snowkite, draft: &str, first: &str, text: &str) {
    if written(app, draft, first) == text {
        app.state.git.draft(draft, None);
    }
}

/// A field whose words are kept as a draft, while the user looks elsewhere too. `first`: what it says until written in;
/// `most`: its longest, in UTF-16 units.
fn field(app: &Snowkite, key: impl Into<String>, name: impl Into<String>, draft: &str, first: &str, most: usize) -> Field {
    let words = written(app, draft, first);
    let kept = app.pull_request.fields.get(draft).filter(|kept| kept.edit.text == words);
    let edit = kept.map_or_else(|| TextEdit::new(words), |kept| kept.edit.clone());
    let (of_edit, first, of_change) = (draft.to_owned(), first.to_owned(), draft.to_owned());
    Field::new(key, name, &edit)
        .on_edit(move |app: &mut Snowkite| {
            let words = written(app, &of_edit, &first);
            let kept = app.pull_request.fields.entry(of_edit.clone()).or_default();
            // written elsewhere: not by the key that is being read now
            if kept.synced != words {
                if kept.edit.text != words {
                    kept.edit.replace_text(&words);
                }
                kept.synced = words;
            }
            &mut kept.edit
        })
        .on_change(move |app: &mut Snowkite, _: &mut Tx| {
            let Some(kept) = app.pull_request.fields.get_mut(&of_change) else { return };
            if js::len(&kept.edit.text) > most {
                let cut = js::head(&kept.edit.text, most);
                kept.edit.replace_text(&cut);
            }
            kept.synced = kept.edit.text.to_string();
            let words = kept.synced.clone();
            app.state.git.draft(&of_change, Some(&words));
        })
}

/// Words that act, without the look of a button.
fn see<M>(key: String, words: &str, before: Option<El>, after: Option<El>, theme: &Theme, press: impl IntoPressHandler<M>) -> headless::Button {
    let c = &theme.colors;
    let icon = |icon: El| icons::sized(icon, sizes::ICON_SM).color(c.text_muted).group_color(c.text);
    let words_ = text(words.to_owned()).font(sizes::BODY).color(c.text_muted).group_color(c.text).truncate().shrink().min_w(0.0).a11y_hidden();
    let look = row().key(key).w_fit().max_w_full().min_h(32.0).gap(6.0).items_center().hover_group().cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus);
    headless::Button::new(look.children(before.map(icon)).child(words_).children(after.map(icon))).label(words.to_owned()).on_press(press)
}

/// A press that opens an address of the web, and no other.
fn opens(url: &str) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    let url = url.to_owned();
    move |_: &mut Snowkite, tx: &mut Tx| {
        open_link(&url, tx);
    }
}

fn busy_note(words: &str, theme: &Theme) -> El {
    row().w_full().gap(sizes::SPACE_2).items_center().role("status").child(icons::sized(icons::starting(), sizes::ICON_SM).color(theme.colors.working)).child(quiet(words, theme))
}

fn list(items: Vec<El>) -> El {
    col().w_full().role("list").children(items)
}

/// The step "pull request" once it is there: its link and its state.
pub fn step(app: &Snowkite, id: &str, url: &str, _: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().git;
    let Some(link) = link_of(app, id, url) else { return col() };
    let detail = app.state.git.pull_request(id, url).and_then(|entry| entry.detail.as_ref());
    let title = detail.map_or(&link.title, |detail| &detail.title);
    let title =
        text(title.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING)).color(theme.colors.text).wrap().wrap_anywhere().w_full();
    let mut all = col().w_full().gap(sizes::SPACE_2).items_start().child(title);
    if link.forge != Forge::Github {
        all = all.child(quiet(words.pr.no_gitea, theme).wrap().w_full());
    }
    all = all.children(detail.filter(|detail| !js::trim(&detail.body).is_empty()).map(|detail| description(app, id, detail)));
    all.child(see("pr-open-url".to_owned(), words.open, None, Some(icons::external_link()), theme, opens(url)).build().role("link"))
}

fn description(app: &Snowkite, id: &str, detail: &PrDetail) -> El {
    col().w_full().py(sizes::SPACE_3).child(Prose::new(&format!("pr-body-{id}-{}", detail.url), &detail.body).note().build(app))
}

/// What is said of one merged or closed.
pub fn ended(app: &Snowkite, id: &str, url: &str, _: &mut Cx<Snowkite>) -> El {
    let rests = read(app, id, url).is_some_and(|on| on.detail.state == PullRequestState::Merged && on.session.state == SessionState::Wait);
    if rests {
        let id = id.to_owned();
        let rest = MainAction::new(t().git.pr.rest, move |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.send(&ClientMessage::Rest { session_id: id.clone() }));
        });
        foot(app, [rest.build(app)]);
    }
    col()
}
