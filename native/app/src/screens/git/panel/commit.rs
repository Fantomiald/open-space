//! What goes in the next commit: its message, written or proposed, the push, and what was refused.

use rune::{El, Key, KeyEvent, TextEdit, Tx, row};
use snowkite_core::protocol::{GitAction, GitFile, GitOperation, GitOutcome, GitRefused, GitRepo, SuggestFor};
use snowkite_core::rules::git::branch_from;
use snowkite_core::rules::js;
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::git::commit_key;
use snowkite_core::state::git::places::{Batch, Tone, batches_of};
use snowkite_core::words::t;

use super::parts::{Choice, MainAction, foot, notice, toast_failure};
use super::{On, Want, act, following, on};
use crate::kit::{Button, Field, Tone as Kind, icon_button};
use crate::screens::shared::marks::can_set;
use crate::{Snowkite, icons};

/// The most of what a hook wrote that is handed to the session, from its end.
const OUTPUT: usize = 4000;

#[derive(Clone, Copy, PartialEq)]
enum Busy {
    Commit,
    Write,
}

/// What the commit of a session waits for, and what was refused last.
#[derive(Default)]
pub(super) struct Box {
    busy: Option<Busy>,
    refusal: Option<Refusal>,
}

#[derive(Clone)]
struct Refusal {
    root: String,
    name: String,
    outcome: GitOutcome,
    /// the commit is made: only the push is left
    committed: bool,
}

/// One repository's part of a commit, as it was when it was asked for.
struct Part {
    root: String,
    name: String,
    files: Vec<String>,
    on_base: bool,
}

struct Run {
    parts: std::vec::IntoIter<Part>,
    message: String,
    push: bool,
    branch: Option<String>,
    unsent: Option<Refusal>,
}

fn batches<'a>(app: &'a Snowkite, id: &str) -> Vec<Batch<'a>> {
    app.state.git.state(id).map(|state| batches_of(&state.repos, app.state.git.ticks(id))).unwrap_or_default()
}

fn merging<'a>(batches: &[Batch<'a>]) -> Option<&'a GitRepo> {
    batches.iter().map(|batch| batch.repo).find(|repo| repo.operation == Some(GitOperation::Merge))
}

/// The message as it would leave: what was typed, else that of the merge under way.
fn message(app: &Snowkite, id: &str) -> String {
    let typed = app.state.git.drafted(&commit_key(id)).map(str::to_owned);
    typed.or_else(|| merging(&batches(app, id)).map(|repo| (t().git.commit.merge)(repo.base.as_deref().unwrap_or_default()))).unwrap_or_default()
}

fn kept<'a>(app: &'a mut Snowkite, id: &str) -> &'a mut Box {
    app.git_panel.commits.entry(id.to_owned()).or_default()
}

fn busy(app: &Snowkite, id: &str) -> Option<Busy> {
    app.git_panel.commits.get(id).and_then(|kept| kept.busy)
}

/// Starts something that ends on its own; false when something else is not over.
fn start(app: &mut Snowkite, id: &str, what: Busy) -> bool {
    let free = busy(app, id).is_none();
    if free {
        kept(app, id).busy = Some(what);
    }
    free
}

fn end(app: &mut Snowkite, id: &str, refusal: Option<Refusal>) {
    *kept(app, id) = Box { busy: None, refusal };
}

/// Commits what is ticked, one repository after the other.
fn commit(app: &mut Snowkite, id: &str, push: bool, on_branch: bool, tx: &mut Tx) {
    let message = message(app, id);
    let parts: Vec<Part> =
        batches(app, id).into_iter().map(|batch| Part { root: batch.repo.root.clone(), name: batch.repo.name.clone(), files: batch.files, on_base: batch.repo.on_base }).collect();
    if parts.is_empty() || js::trim(&message).is_empty() || !start(app, id, Busy::Commit) {
        return;
    }
    kept(app, id).refusal = None;
    let branch = on_branch.then(|| branch_from(&message));
    next(app, id.to_owned(), Run { parts: parts.into_iter(), message, push, branch, unsent: None }, tx);
}

fn next(app: &mut Snowkite, id: String, mut run: Run, tx: &mut Tx) {
    let Some(part) = run.parts.next() else {
        // what was typed since is for the next one
        if message(app, &id) == run.message {
            app.state.git.draft(&commit_key(&id), None);
        }
        end(app, &id, run.unsent);
        return;
    };
    let branch = run.branch.clone().filter(|_| part.on_base);
    let action = GitAction::Commit { root: part.root.clone(), message: run.message.clone(), files: part.files, push: run.push, branch };
    act(app, &id.clone(), action, tx, move |app, outcome, tx| {
        if !outcome.ok {
            let committed = outcome.refused == Some(GitRefused::Push);
            let refusal = Refusal { root: part.root, name: part.name, outcome, committed };
            if !committed {
                end(app, &id, Some(refusal));
                return;
            }
            run.unsent.get_or_insert(refusal);
        }
        next(app, id, run, tx);
    });
}

fn push(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(repo) = on(app, id).and_then(|on| on.place.repo) else { return };
    let (root, name) = (repo.root.clone(), repo.name.clone());
    if !start(app, id, Busy::Commit) {
        return;
    }
    kept(app, id).refusal = None;
    let whose = id.to_owned();
    act(app, id, GitAction::Push { root: root.clone() }, tx, move |app, outcome, _| {
        end(app, &whose, (!outcome.ok).then_some(Refusal { root, name, outcome, committed: true }));
    });
}

/// Takes in what someone else pushed on the branch, then pushes again.
fn catch_up(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(refusal) = app.git_panel.commits.get(id).and_then(|kept| kept.refusal.clone()) else { return };
    if !start(app, id, Busy::Commit) {
        return;
    }
    let whose = id.to_owned();
    let ended = move |app: &mut Snowkite, outcome: GitOutcome| {
        let refused = Refusal { outcome: GitOutcome { refused: Some(GitRefused::Push), ..outcome.clone() }, ..refusal.clone() };
        end(app, &whose, (!outcome.ok).then_some(refused));
    };
    let root = app.git_panel.commits.get(id).and_then(|kept| kept.refusal.as_ref()).map(|refusal| refusal.root.clone()).unwrap_or_default();
    let whose = id.to_owned();
    act(app, id, GitAction::Update { root: root.clone(), own: true }, tx, move |app, outcome, tx| {
        if !outcome.ok {
            return ended(app, outcome);
        }
        act(app, &whose, GitAction::Push { root }, tx, move |app, outcome, _| ended(app, outcome));
    });
}

fn repair(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(refusal) = app.git_panel.commits.get(id).and_then(|kept| kept.refusal.as_ref()) else { return };
    let why = refusal.outcome.why.clone().unwrap_or_default();
    let output = js::slice(&why, js::len(&why).saturating_sub(OUTPUT), usize::MAX);
    let whose = id.to_owned();
    act(app, id, GitAction::Repair { root: refusal.root.clone(), output }, tx, move |app, outcome, tx| {
        if toast_failure(app, &outcome, tx) {
            kept(app, &whose).refusal = None;
        }
    });
}

/// Has a message proposed. `asked`: by the user, who is told when it fails.
fn write(app: &mut Snowkite, id: &str, asked: bool, tx: &mut Tx) {
    let batch = batches(app, id).into_iter().next().map(|batch| (batch.repo.root.clone(), batch.files));
    let Some((root, files)) = batch else { return };
    if !start(app, id, Busy::Write) {
        return;
    }
    let (whose, before) = (id.to_owned(), message(app, id));
    act(app, id, GitAction::Suggest { root, files, r#for: SuggestFor::Commit }, tx, move |app, outcome, tx| {
        kept(app, &whose).busy = None;
        let ok = if asked { toast_failure(app, &outcome, tx) } else { outcome.ok };
        // what was typed meanwhile is not written over
        if let Some(text) = outcome.text.filter(|text| ok && !text.is_empty() && message(app, &whose) == before) {
            app.state.git.draft(&commit_key(&whose), Some(&text));
        }
    });
}

/// What tells the changes ticked from others.
fn stamp(id: &str, batches: &[Batch]) -> String {
    let of = |repo: &GitRepo, path: &String| {
        let file = |file: &GitFile| format!("{path}:{}:{}", file.added, file.removed);
        repo.files.iter().find(|file| file.path == *path).map_or_else(|| path.clone(), file)
    };
    let lines: Vec<String> =
        batches.iter().map(|batch| format!("{} {}", batch.repo.root, batch.files.iter().map(|path| of(batch.repo, path)).collect::<Vec<_>>().join(","))).collect();
    format!("{id} {}", lines.join("\n"))
}

/// The changes have rested: a message is proposed for them, once.
pub(super) fn propose(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let stamp = stamp(id, &batches(app, id));
    if app.git_panel.suggested.insert(stamp) {
        write(app, id, false, tx);
    }
}

fn is_wanted(app: &Snowkite, on: &On, repo: &GitRepo, batches: &[Batch], text: &str) -> bool {
    let id = &on.session.id;
    let store = &app.state.store;
    let preferences = store.home(on.session.machine.as_deref()).preferences.as_deref().or(store.preferences());
    let suggests = preferences.is_none_or(|preferences| preferences.git_suggest != Some(false));
    let rests = !on.working() && merging(batches).is_none() && busy(app, id).is_none() && repo.flight.is_none();
    suggests && rests && text.is_empty() && !batches.is_empty() && !app.git_panel.suggested.contains(&stamp(id, batches))
}

/// What the main button does: commits and pushes, or has the message written when there is none.
fn go(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if js::trim(&message(app, id)).is_empty() { write(app, id, true, tx) } else { commit(app, id, true, false, tx) }
}

/// The other ways to commit, none while there is nothing to commit.
fn choices(app: &Snowkite, id: &str) -> Vec<Choice> {
    let words = &t().git.commit;
    let batches = batches(app, id);
    let text = message(app, id);
    if batches.is_empty() || js::trim(&text).is_empty() || busy(app, id).is_some() {
        return vec![];
    }
    let whose = id.to_owned();
    let mut all = vec![Choice::new(words.only, move |app, tx| commit(app, &whose, false, false, tx)).text(words.only_text)];
    if let Some(batch) = batches.iter().find(|batch| batch.repo.on_base) {
        let whose = id.to_owned();
        let said = (words.to_branch)(batch.repo.base.as_deref().unwrap_or_default(), &branch_from(&text));
        all.push(Choice::new(words.branch, move |app, tx| commit(app, &whose, true, true, tx)).text(said));
    }
    all
}

/// The field shows the message kept, unless it is the one that has just changed.
fn edited<'a>(app: &'a mut Snowkite, id: &str) -> &'a mut TextEdit {
    let text = message(app, id);
    let kept = app.git_panel.messages.entry(id.to_owned()).or_default();
    if kept.synced != text {
        if kept.edit.text != text {
            kept.edit.replace_text(&text);
        }
        kept.synced = text;
    }
    &mut kept.edit
}

fn typed(app: &mut Snowkite, id: &str) {
    let Some(kept) = app.git_panel.messages.get_mut(id) else { return };
    kept.synced = kept.edit.text.to_string();
    let text = kept.synced.clone();
    app.state.git.draft(&commit_key(id), Some(&text));
}

/// Enter alone does nothing: the message is a line, unless Shift is held. Cmd+Enter commits.
fn field_key(app: &mut Snowkite, id: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    // during a composition, Enter is its own
    let composing = app.git_panel.messages.get(id).is_some_and(|kept| kept.edit.preedit().is_some());
    if event.key != Key::Enter || event.mods.shift || composing {
        return false;
    }
    if event.mods.cmd || event.mods.ctrl {
        go(app, id, tx);
    }
    true
}

fn field(app: &Snowkite, on: &On, text: &str) -> El {
    let theme = &app.look.theme;
    let words = &t().git.commit;
    let id = &on.session.id;
    let now = busy(app, id);
    let mut edit = app.git_panel.messages.get(id).map(|kept| kept.edit.clone()).unwrap_or_default();
    if edit.text != text && app.git_panel.messages.get(id).is_none_or(|kept| kept.synced != text) {
        edit.replace_text(text);
    }
    let whose = id.clone();
    let writes = icon_button("git-write", words.write, icons::sparkles()).busy(now == Some(Busy::Write)).disabled(now == Some(Busy::Commit));
    let writes = writes.on_press(move |app: &mut Snowkite, tx: &mut Tx| write(app, &whose, true, tx)).build(theme);
    let tunes = can_set(&app.state.store, "gitStyle").then(|| {
        let press = |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Git), None));
        icon_button("git-tune", words.tune, icons::tune()).on_press(press).build(theme)
    });
    let [of_edit, of_change, of_key] = [id.clone(), id.clone(), id.clone()];
    Field::new("git-message", words.message, &edit)
        .placeholder(if now == Some(Busy::Write) { words.writing } else { words.placeholder })
        .rows(1, 7)
        .after(row().my(-4.0).mr(-6.0).child(writes).children(tunes))
        .on_edit(move |app: &mut Snowkite| edited(app, &of_edit))
        .on_change(move |app: &mut Snowkite, _: &mut Tx| typed(app, &of_change))
        .on_key(move |app: &mut Snowkite, event, tx: &mut Tx| field_key(app, &of_key, event, tx))
        .build(theme)
}

fn refused(app: &Snowkite, id: &str, repo: &GitRepo, refusal: &Refusal, several: bool) -> El {
    let theme = &app.look.theme;
    let words = &t().git.commit;
    let Refusal { root, name, outcome, committed } = refusal;
    let pushed = outcome.refused == Some(GitRefused::Push);
    let title = if pushed { words.refused_push } else { words.refused };
    let title = if several || *root != repo.root { format!("{title} ({name})") } else { title.to_owned() };
    let [repairs, catches, closes] = [id.to_owned(), id.to_owned(), id.to_owned()];
    let mut end = vec![];
    if outcome.refused == Some(GitRefused::Commit) {
        end.push(Button::new("git-repair", words.repair).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| repair(app, &repairs, tx)));
    }
    if pushed {
        let waits = busy(app, id).is_some();
        end.push(Button::new("git-catch-up", words.catch_up).small().busy(waits).on_press(move |app: &mut Snowkite, tx: &mut Tx| catch_up(app, &catches, tx)));
    }
    end.push(Button::new("git-refusal-close", t().git.close).tone(Kind::Quiet).small().on_press(move |app: &mut Snowkite, _: &mut Tx| kept(app, &closes).refusal = None));
    let tone = if outcome.refused.is_some() { Tone::Bad } else { Tone::Warn };
    let only = (*committed && pushed).then(|| words.committed_only.to_owned());
    notice(tone, &title, only, outcome.why.clone(), end.into_iter().map(|button| button.build(theme)).collect(), theme)
}

/// At the foot of the panel: the message and its button, the commits left to push, and what was refused.
pub(super) fn view(app: &Snowkite, on: &On, repo: &GitRepo) {
    let words = &t().git.commit;
    let id = &on.session.id;
    let batches = batches(app, id);
    let now = busy(app, id);
    let mut all: Vec<El> =
        app.git_panel.commits.get(id).and_then(|kept| kept.refusal.as_ref()).map(|refusal| refused(app, id, repo, refusal, batches.len() > 1)).into_iter().collect();
    if !batches.is_empty() {
        let text = message(app, id);
        let ready = !js::trim(&text).is_empty();
        let field = field(app, on, &text);
        all.push(if is_wanted(app, on, repo, &batches, &text) { following(app, Want::Message(id.clone()), field) } else { field });
        let note = if on.working() {
            Some(words.busy.to_owned())
        } else if let Some(batch) = batches.iter().find(|batch| batch.repo.on_base) {
            Some((words.on_base)(batch.repo.base.as_deref().unwrap_or_default()))
        } else {
            (batches.len() > 1).then(|| (words.from)(&batches.iter().map(|batch| (batch.repo.name.clone(), batch.files.len() as f64)).collect::<Vec<_>>()))
        };
        let label = match now {
            _ if ready => words.push,
            Some(Busy::Write) => words.writing,
            _ => words.write_first,
        };
        let whose = id.clone();
        let mut main = MainAction::new(label, move |app: &mut Snowkite, tx: &mut Tx| go(app, &whose, tx)).note(note).busy(now.is_some());
        if ready && now.is_none() {
            let whose = id.clone();
            main = main.choices(id, move |app| choices(app, &whose));
        }
        all.push(main.build(app));
    } else if repo.unpushed > 0 {
        let whose = id.clone();
        let label = (words.push_commits)(repo.unpushed as f64);
        all.push(MainAction::new(label, move |app: &mut Snowkite, tx: &mut Tx| push(app, &whose, tx)).busy(now == Some(Busy::Commit)).build(app));
    }
    foot(app, all);
}
