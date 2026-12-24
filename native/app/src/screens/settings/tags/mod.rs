//! Settings: the user's own tags and the rules that put them (`src/command/TagRules.tsx`, `src/command/SavedTags.tsx`).
//!
//! What is changed is kept here and saved by itself, a moment later: only these two settings are sent, and what the
//! server says of the others is nobody's business here. A name typed again is told to the server once it is left, which
//! renames the tag wherever it is; the rules that put it or take it off are renamed here.

mod editor;
mod rules;
mod saved;
mod sentence;
#[cfg(test)]
mod tests;

use atrium_core::protocol::{ClientMessage, CodeRepo, Preferences, RuleAction, RuleActionKind, RuleCondition, RuleTextField, SavedTag, Session, TagRules};
use atrium_core::rules::js;
use atrium_core::rules::tag_rules::{RuleSubject, SeenFolder, WorktreeBranch, seen_repos};
use atrium_core::rules::tags::{MAX_TAG, fold_tag, parse_saved_tags};
use atrium_core::state::desk::{self, RuleDraft, ToastKind};
use atrium_core::state::store::scope::changed_settings;
use atrium_core::state::{Change, store};
use atrium_core::words::t;
use rune::{Cx, El, TextEdit, Tx, col};

use crate::kit::autosave::{Autosave, Saving, Status};
use crate::kit::shown::save_note;
use crate::{Atrium, Place};

use editor::Editing;
pub use rules::rules;
pub use saved::saved;

/// The two settings changed here.
#[derive(Debug, Clone, Default, PartialEq)]
struct Kept {
    rules: TagRules,
    tags: Vec<SavedTag>,
}

struct Draft {
    now: Kept,
    /// what the server was last sent, or said
    sent: Kept,
    /// what the server last said
    told: Kept,
    save: Autosave<Kept>,
}

/// The status of the pull requests, before it is added.
struct Template {
    repos: Vec<String>,
    sections: bool,
}

#[derive(Default)]
pub struct Tags {
    draft: Option<Draft>,
    /// the tags renamed the server was not told of yet, from and to
    renames: Vec<(String, String)>,
    /// the tag whose name is being typed, and the name it had
    named: Option<(usize, String)>,
    /// what is typed of each tag: its name, and when it is put
    rows: Vec<[TextEdit; 2]>,
    /// the usual tags were looked for, and there is none
    no_usual: bool,
    editing: Option<Editing>,
    template: Option<Template>,
    /// what is asked before it is deleted: a rule by its id, or the status
    asking: Option<String>,
    /// the list that is open, by its key
    open: Option<String>,
    /// the settings are on the rules, and the rule last made from a session
    there: bool,
    came: Option<RuleDraft>,
    /// of the rules, none until they are drawn
    width: Option<f32>,
    /// what a field writes in during the frame that closes it
    spare: TextEdit,
}

fn written(typed: &mut TextEdit, value: &str) {
    if typed.text != value {
        typed.replace_text(value);
    }
}

/// What is typed, no longer than `most`: what is over is taken off the field too.
fn cut(typed: &mut TextEdit, most: usize) -> String {
    let kept = js::head(&typed.text, most);
    written(typed, &kept);
    kept
}

impl Tags {
    /// The fields say what the tags are, but one that already does.
    fn follow(&mut self) {
        let Some(draft) = &self.draft else { return };
        self.rows.resize_with(draft.now.tags.len(), Default::default);
        for (row, tag) in self.rows.iter_mut().zip(&draft.now.tags) {
            written(&mut row[0], &tag.name);
            written(&mut row[1], &tag.hint);
        }
    }

    fn is_open(&self, key: &str) -> bool {
        self.open.as_deref() == Some(key)
    }
}

/// `~/…` for a folder of the home, as the rules are read.
fn relative(folder: &str) -> String {
    atrium_core::help::format::home_relative(folder)
}

fn last_part(folder: &str) -> &str {
    folder.split('/').rfind(|part| !part.is_empty()).unwrap_or(folder)
}

/// The settings as they are here: with what is not saved yet.
fn kept(app: &Atrium) -> Option<&Kept> {
    app.tags.draft.as_ref().map(|draft| &draft.now)
}

fn change(app: &mut Atrium, tx: &mut Tx, edit: impl FnOnce(&mut Kept)) {
    let Some(draft) = &mut app.tags.draft else { return };
    edit(&mut draft.now);
    draft.save.changed(&draft.now, tx);
    app.tags.follow();
}

fn send(app: &Atrium, message: ClientMessage) -> bool {
    app.connected && serde_json::to_value(message).is_ok_and(|message| app.outbox.send(&message))
}

/// Tells the server the tags renamed, in their order. One it cannot be told waits for it.
fn send_renames(app: &mut Atrium) {
    while let Some((from, to)) = app.tags.renames.first().cloned() {
        if !send(app, ClientMessage::RenameTag { from, to }) {
            return;
        }
        app.tags.renames.remove(0);
    }
}

fn preferences(kept: &Kept) -> Preferences {
    Preferences { tag_rules: Some(kept.rules.clone()), saved_tags: Some(kept.tags.clone()), ..Preferences::default() }
}

fn save(app: &Atrium, sent: &Kept, next: &Kept) -> Saving {
    let changes = changed_settings(app.state.store.scope(), &preferences(sent), &preferences(next));
    if changes == Preferences::default() || send(app, ClientMessage::Preferences { preferences: Box::new(changes) }) {
        Saving::Sent
    } else {
        Saving::Away(t().settings.no_server.to_owned())
    }
}

/// The settings close: what waits is saved now. What cannot be is said, kept, and sent once the server is back.
fn leave(app: &mut Atrium, tx: &mut Tx) {
    name_left(app, tx);
    app.tags.open = None;
    let Some(mut draft) = app.tags.draft.take() else { return };
    let sent = draft.sent.clone();
    let saved = draft.save.flush(&draft.now, tx, |next| save(app, &sent, next));
    if saved {
        draft.sent = draft.now.clone();
    }
    app.tags.draft = Some(draft);
    if !saved || !app.tags.renames.is_empty() {
        app.act(tx, |desk| desk.toast(ToastKind::Error, t().settings.no_server));
    }
}

/// The server said its settings: what is not being changed here follows.
fn told(app: &mut Atrium, tx: &mut Tx) {
    let Some(said) = app.state.store.preferences() else { return };
    let said = Kept { rules: said.tag_rules.clone().unwrap_or_default(), tags: said.saved_tags.clone().unwrap_or_default() };
    let Some(draft) = &mut app.tags.draft else {
        app.tags.draft = Some(Draft { now: said.clone(), sent: said.clone(), told: said.clone(), save: Autosave::new(said) });
        app.tags.follow();
        return;
    };
    let before = (draft.now.clone(), draft.sent.clone());
    if said.rules != draft.told.rules {
        draft.told.rules = said.rules.clone();
        if draft.now.rules == draft.sent.rules {
            (draft.now.rules, draft.sent.rules) = (said.rules.clone(), said.rules);
        }
    }
    // a name being typed must not move: heard again once it is left
    if said.tags != draft.told.tags && !tx.focus_within(saved::ROWS) {
        draft.told.tags = said.tags.clone();
        // what was sent as it is typed comes back tidied, without the tags that have no name yet: the same ones
        let ours = serde_json::to_value(&draft.now.tags).ok().and_then(|tags| parse_saved_tags(&tags));
        if draft.now.tags == draft.sent.tags && ours.as_ref() != Some(&said.tags) {
            (draft.now.tags, draft.sent.tags) = (said.tags.clone(), said.tags);
        }
    }
    if before != (draft.now.clone(), draft.sent.clone()) {
        draft.save.start(draft.sent.clone());
        draft.save.changed(&draft.now, tx);
        let rules = draft.now.rules.clone();
        if let Some(editing) = &mut app.tags.editing {
            editing.follow(&rules);
        }
        app.tags.follow();
    }
}

/// A rule was asked for from a session: a new one opens, with what is known of it.
fn turned(app: &mut Atrium, tx: &mut Tx) {
    let ui = app.state.desk.ui();
    let there = ui.settings_open && ui.settings_row.as_deref() == Some("tagRules");
    // nothing says that it was taken: it is new when the settings come to the rules, or when it is another one
    let new = there && (!app.tags.there || ui.rule_draft != app.tags.came);
    app.tags.there = there;
    let Some(asked) = ui.rule_draft.clone().filter(|_| new) else { return };
    app.tags.came = Some(asked.clone());
    let repo = asked.repo.filter(|repo| !repo.is_empty()).map(|repo| RuleCondition::Repo { repos: vec![repo] });
    let branch = asked.branch.filter(|branch| !branch.is_empty()).map(|text| RuleCondition::Text { text, fields: vec![RuleTextField::Branch] });
    let mut when: Vec<RuleCondition> = repo.into_iter().chain(branch).collect();
    if when.is_empty() {
        when.push(editor::blank("repo"));
    }
    let of_status: Vec<&str> = kept(app)
        .and_then(|kept| kept.rules.status.as_ref())
        .into_iter()
        .flat_map(|status| &status.rows)
        .flat_map(|row| &row.actions)
        .map(|action| action.value.as_str())
        .collect();
    let mut actions: Vec<RuleAction> =
        asked.tags.into_iter().filter(|tag| !of_status.contains(&tag.as_str())).map(|value| RuleAction { kind: RuleActionKind::Add, value }).collect();
    if actions.is_empty() {
        actions.push(RuleAction { kind: RuleActionKind::Add, value: String::new() });
    }
    editor::open(app, Editing::new(editor::At::New, when, actions), tx);
}

/// The name of a tag was typed again and is left: the tag has it wherever it is.
fn name_left(app: &mut Atrium, tx: &mut Tx) {
    let Some((at, from)) = app.tags.named.take() else { return };
    let to = kept(app).and_then(|kept| kept.tags.get(at)).map(|tag| js::trim(&tag.name).to_owned()).unwrap_or_default();
    if from.is_empty() || to.is_empty() || from == to {
        return;
    }
    let wanted = fold_tag(&from);
    let rename = |actions: &mut Vec<RuleAction>| {
        for action in actions.iter_mut().filter(|action| action.kind != RuleActionKind::Section && fold_tag(&action.value) == wanted) {
            action.value = js::head(&to, MAX_TAG);
        }
    };
    if let Some(editing) = &mut app.tags.editing {
        rename(&mut editing.actions);
    }
    change(app, tx, |kept| {
        let status = kept.rules.status.iter_mut().flat_map(|status| &mut status.rows);
        kept.rules.rules.iter_mut().chain(status).for_each(|rule| rename(&mut rule.actions));
    });
    app.tags.renames.push((from, to));
    send_renames(app);
}

/// The sessions the rules are for: not the agents of a pipeline.
struct Subject<'a> {
    session: &'a Session,
    rule: RuleSubject,
}

// ponytail: read again at each drawing; kept from one to the next if thousands of sessions with many rules make it slow
fn subjects(app: &Atrium) -> Vec<Subject<'_>> {
    let all = app.state.sessions().iter().filter(|session| session.team.is_none());
    all.map(|session| Subject {
        session,
        rule: RuleSubject {
            name: session.name.clone(),
            title: session.title.clone(),
            first_message: session.first_message.clone(),
            repo: session.repo.clone(),
            worktree: session.worktree.as_ref().map(|worktree| WorktreeBranch { branch: worktree.branch.clone() }),
            pull_requests: session.pull_requests.clone(),
            state: session.state.clone(),
            resting: Some(session.resting),
            manual: session.manual.clone(),
        },
    })
    .collect()
}

fn seen(subjects: &[Subject]) -> Vec<SeenFolder> {
    let repos = subjects.iter().map(|subject| subject.rule.repo.as_ref()).collect::<Vec<Option<&CodeRepo>>>();
    seen_repos(repos, |a, b| fold_tag(a).cmp(&fold_tag(b)).then_with(|| b.cmp(a)))
}

/// Why what is here is not saved, while it is not.
fn unsaved(app: &Atrium) -> Option<El> {
    let draft = app.tags.draft.as_ref().filter(|draft| matches!(draft.save.status(), Status::Blocked(_)))?;
    Some(save_note("tags-unsaved", draft.save.status(), false, &app.look.theme))
}

impl Place for Tags {
    /// The rules, then the tags. A page with a title for each takes [`rules`] and [`saved`] apart.
    fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        col().w_full().gap(24.0).child(rules(app, cx)).child(saved(app, cx))
    }

    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        match change {
            Change::Store(store::Change::Preferences) => told(app, tx),
            Change::Desk(desk::Change::Dialogs) => turned(app, tx),
            _ => {}
        }
    }

    fn poll(app: &mut Atrium, _: f64, tx: &mut Tx) -> bool {
        if app.connected && !app.tags.renames.is_empty() {
            send_renames(app);
        }
        let Some(mut draft) = app.tags.draft.take() else { return false };
        let sent = draft.sent.clone();
        let mut left = false;
        let changed = draft.save.poll(&draft.now, tx, |next| {
            let saving = save(app, &sent, next);
            left = matches!(saving, Saving::Sent);
            saving
        });
        if left {
            draft.sent = draft.now.clone();
        }
        app.tags.draft = Some(draft);
        changed
    }
}
