//! Settings: the user's own tags and the rules that put them (`src/command/TagRules.tsx`, `src/command/SavedTags.tsx`).
//!
//! What is changed goes in the settings being changed (`settings::main`), which save themselves a moment later. A name
//! typed again is told to the server once it is left, which renames the tag wherever it is; the rules that put it or
//! take it off are renamed here, the server leaving them as they are.

mod editor;
mod rules;
mod saved;
mod sentence;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::HashMap;

use atrium_core::protocol::{ClientMessage, CodeRepo, Preferences, RuleAction, RuleActionKind, RuleCondition, RuleTextField, SavedTag, Session, TagRules};
use atrium_core::rules::js;
use atrium_core::rules::tag_rules::{RuleSubject, SeenFolder, WorktreeBranch, seen_repos};
use atrium_core::rules::tags::{MAX_TAG, fold_tag, parse_saved_tags};
use atrium_core::state::desk::{self, RuleDraft, ToastKind};
use atrium_core::state::{Change, store};
use atrium_core::words::t;
use rune::{Cx, El, TextEdit, Tx, col};

use crate::screens::settings::main as settings;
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

/// The status of the pull requests, before it is added.
struct Template {
    repos: Vec<String>,
    sections: bool,
}

#[derive(Default)]
pub struct Tags {
    /// the user's own tags as they are typed: one may have no name yet, which the server leaves out
    tags: Vec<SavedTag>,
    /// the same in the settings, as last read there
    read: Vec<SavedTag>,
    /// the rules as last read or changed there
    rules: TagRules,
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
    /// how many sessions each rule touches, by its id: counted again once a rule or a session changed
    hits: RefCell<HashMap<String, usize>>,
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
        self.rows.resize_with(self.tags.len(), Default::default);
        for (row, tag) in self.rows.iter_mut().zip(&self.tags) {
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

/// The two settings as they are being changed, none while the settings are closed.
fn kept(app: &Atrium) -> Option<Kept> {
    let now = settings::draft(app)?;
    Some(Kept { rules: now.tag_rules.clone().unwrap_or_default(), tags: app.tags.tags.clone() })
}

fn change(app: &mut Atrium, tx: &mut Tx, edit: impl FnOnce(&mut Kept)) {
    let Some(before) = kept(app) else { return };
    let mut next = before.clone();
    edit(&mut next);
    let (rules, tags) = (next.rules != before.rules, next.tags != before.tags);
    if tags {
        (app.tags.tags, app.tags.read) = (next.tags.clone(), next.tags.clone());
        app.tags.follow();
    }
    app.tags.rules.clone_from(&next.rules);
    app.tags.hits.borrow_mut().clear();
    settings::change(app, tx, |now| {
        if rules {
            now.tag_rules = Some(next.rules);
        }
        if tags {
            now.saved_tags = Some(next.tags);
        }
    });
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

/// The screen goes. A name being typed is left; a tag the server cannot be told of is said, and told once it is back.
fn leave(app: &mut Atrium, tx: &mut Tx) {
    name_left(app, tx);
    app.tags.open = None;
    let why = t().settings.no_server;
    let said = app.state.desk.ui().toasts.iter().any(|toast| toast.text == why);
    if !app.tags.renames.is_empty() && !said {
        app.act(tx, |desk| desk.toast(ToastKind::Error, why));
    }
}

/// The settings are not as they were read: what is not being typed here follows.
fn told(app: &mut Atrium, tx: &mut Tx) {
    let Some(now) = settings::draft(app) else { return };
    let (rules, said) = (now.tag_rules.clone().unwrap_or_default(), now.saved_tags.clone().unwrap_or_default());
    if let Some(editing) = &mut app.tags.editing {
        editing.follow(&rules);
    }
    app.tags.rules = rules;
    app.tags.hits.borrow_mut().clear();
    // a name being typed must not move: read again once it is left
    if said == app.tags.read || tx.focus_within(saved::ROWS) {
        return;
    }
    // what was sent as it is typed comes back tidied, without the tags that have no name yet: the same ones
    let tidied = |tags: &[SavedTag]| serde_json::to_value(tags).ok().and_then(|tags| parse_saved_tags(&tags));
    if tidied(&app.tags.tags) != tidied(&said) {
        app.tags.tags.clone_from(&said);
    }
    app.tags.read = said;
    app.tags.follow();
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
    let now = kept(app);
    let of_status: Vec<&str> = now
        .as_ref()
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
    let to = app.tags.tags.get(at).map(|tag| js::trim(&tag.name).to_owned()).unwrap_or_default();
    if from.is_empty() || to.is_empty() || from == to {
        return;
    }
    let wanted = fold_tag(&from);
    let rename = |actions: &mut [RuleAction]| {
        for action in actions.iter_mut().filter(|action| action.kind != RuleActionKind::Section && fold_tag(&action.value) == wanted) {
            action.value = js::head(&to, MAX_TAG);
        }
    };
    if let Some(editing) = &mut app.tags.editing {
        rename(&mut editing.actions);
    }
    let in_rules = |rules: &mut TagRules| {
        let status = rules.status.iter_mut().flat_map(|status| &mut status.rows);
        rules.rules.iter_mut().chain(status).for_each(|rule| rename(&mut rule.actions));
    };
    if settings::draft(app).is_some() {
        change(app, tx, |kept| in_rules(&mut kept.rules));
    } else {
        // the settings closed on it, and are saved already
        let mut rules = app.tags.rules.clone();
        in_rules(&mut rules);
        if rules != app.tags.rules {
            let preferences = Box::new(Preferences { tag_rules: Some(rules), ..Preferences::default() });
            app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences }));
        }
    }
    app.tags.renames.push((from, to));
    send_renames(app);
}

/// The sessions the rules are for: not the agents of a pipeline.
struct Subject<'a> {
    session: &'a Session,
    rule: RuleSubject,
}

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

impl Place for Tags {
    /// The rules, then the tags. A page with a title for each takes [`rules`] and [`saved`] apart.
    fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        col().w_full().gap(24.0).child(rules(app, cx)).child(saved(app, cx))
    }

    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        match change {
            Change::Store(store::Change::Preferences) => told(app, tx),
            Change::Store(store::Change::Sessions | store::Change::Session(_)) => app.tags.hits.borrow_mut().clear(),
            Change::Desk(desk::Change::Dialogs) => {
                if !app.state.desk.ui().settings_open {
                    name_left(app, tx);
                    // opened again, they are those of the server
                    (app.tags.tags, app.tags.read) = (vec![], vec![]);
                }
                told(app, tx);
                turned(app, tx);
            }
            _ => {}
        }
    }

    fn poll(app: &mut Atrium, _: f64, _: &mut Tx) -> bool {
        if app.connected && !app.tags.renames.is_empty() {
            send_renames(app);
        }
        false
    }
}
