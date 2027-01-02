//! A rule being written: when it applies, what it does, the sentence it makes, and the sessions it touches now.

use rune::{Cursor, El, Key, KeyEvent, LiveRegion, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{RuleAction, RuleActionKind, RuleCondition, RulePrState, RulePrTarget, RuleRunState, RuleTextField, TagRule, TagRules};
use snowkite_core::rules::js;
use snowkite_core::rules::list_sections::MAX_SECTION_NAME;
use snowkite_core::rules::tag_rules::{
    MAX_BRANCH, MAX_RULE_TEXT, RULE_ACTION_KINDS, RULE_PR_STATES, RULE_PR_TARGETS, RULE_RUN_STATES, RULE_TEXT_FIELDS, Reach, rule_id, rule_reach,
};
use snowkite_core::rules::tags::MAX_TAG;
use snowkite_core::words::t;

use super::rules::{Page, keep, title_of};
use super::sentence::sentence;
use super::{Subject, cut, last_part, relative, seen};
use crate::kit::frames::{empty, line};
use crate::kit::sheet::BLOCK_SIDE;
use crate::kit::{Button, Field, Opt, Tone, digits, icon_button, tick};
use crate::screens::rail::saved_tags;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const KINDS: [&str; 4] = ["repo", "text", "pr", "run"];
/// The option that writes a new name.
const NEW: &str = "__new";
/// The width of what the rule touches, beside the form.
const PREVIEW: f32 = 280.0;
/// The most sessions shown: those it touches, then those it leaves.
const TOUCHED: usize = 8;
const LEFT: usize = 4;

/// What is being written: a new rule, one of the user's, or a row of the status.
#[derive(Debug, Clone, PartialEq)]
pub enum At {
    New,
    Rule(String),
    Row(String),
}

/// A condition, and what is typed in it.
struct Condition {
    is: RuleCondition,
    text: TextEdit,
    filter: TextEdit,
    other: TextEdit,
}

impl From<RuleCondition> for Condition {
    fn from(is: RuleCondition) -> Self {
        let text = match &is {
            RuleCondition::Text { text, .. } => TextEdit::new(text.as_str()),
            RuleCondition::Pr { target: RulePrTarget::Other(branch), .. } => TextEdit::new(branch.as_str()),
            _ => TextEdit::default(),
        };
        Self { is, text, filter: TextEdit::default(), other: TextEdit::default() }
    }
}

pub struct Editing {
    pub at: At,
    when: Vec<Condition>,
    pub actions: Vec<RuleAction>,
    /// the action whose new name is typed
    naming: Option<(usize, TextEdit)>,
}

/// Whether a state is asked with the branch it goes to.
fn is_aimed(state: &RulePrState) -> bool {
    !matches!(state, RulePrState::None | RulePrState::Shipped)
}

pub fn blank(kind: &str) -> RuleCondition {
    match kind {
        "repo" => RuleCondition::Repo { repos: vec![] },
        "text" => RuleCondition::Text { text: String::new(), fields: RULE_TEXT_FIELDS.to_vec() },
        "pr" => RuleCondition::Pr { state: RulePrState::Open, target: RulePrTarget::Main },
        _ => RuleCondition::Run { state: RuleRunState::Working },
    }
}

fn kind_of(condition: &RuleCondition) -> &'static str {
    match condition {
        RuleCondition::Repo { .. } => "repo",
        RuleCondition::Text { .. } => "text",
        RuleCondition::Pr { .. } => "pr",
        RuleCondition::Run { .. } => "run",
        RuleCondition::Other => "",
    }
}

impl Editing {
    pub fn new(at: At, when: Vec<RuleCondition>, actions: Vec<RuleAction>) -> Self {
        Self { at, when: when.into_iter().map(Condition::from).collect(), actions, naming: None }
    }

    fn when(&self) -> Vec<RuleCondition> {
        self.when.iter().map(|condition| condition.is.clone()).collect()
    }

    /// Nothing is left to say: it can be saved.
    fn is_ready(&self) -> bool {
        let said = |text: &str| !js::trim(text).is_empty();
        let whole = |condition: &Condition| match &condition.is {
            RuleCondition::Text { text, fields } => said(text) && !fields.is_empty(),
            RuleCondition::Repo { repos } => !repos.is_empty(),
            RuleCondition::Pr { state, target } => !is_aimed(state) || said(target.as_str()),
            _ => true,
        };
        !self.actions.is_empty() && self.actions.iter().all(|action| said(&action.value)) && !self.when.is_empty() && self.when.iter().all(whole)
    }

    /// The rules changed elsewhere. One removed meanwhile is written as a new one, so that nothing of it is lost.
    pub fn follow(&mut self, rules: &TagRules) {
        let mut rows = rules.status.iter().flat_map(|status| &status.rows);
        let there = match &self.at {
            At::New => true,
            At::Rule(id) => rules.rules.iter().any(|rule| rule.id == *id),
            At::Row(id) => rows.any(|row| row.id == *id),
        };
        if !there {
            self.at = At::New;
        }
    }
}

/// Opens a rule, in place of whatever was being written.
pub fn open(app: &mut Snowkite, editing: Editing, tx: &mut Tx) {
    app.tags.editing = Some(editing);
    (app.tags.open, app.tags.template) = (None, None);
    // Escape and Tab are the editor's from the start
    tx.focus_when_shown("rule-when-0-trigger", false);
}

/// Closes it, and gives the keyboard back to what it was opened from.
fn close(app: &mut Snowkite, tx: &mut Tx) {
    app.tags.open = None;
    if let Some(editing) = app.tags.editing.take() {
        let from = match editing.at {
            At::New => "rules-new".to_owned(),
            At::Rule(id) | At::Row(id) => format!("rule-{id}"),
        };
        tx.focus_when_shown(from, false);
    }
}

fn save(app: &mut Snowkite, tx: &mut Tx) {
    let Some(editing) = app.tags.editing.as_ref().filter(|editing| editing.is_ready()) else { return };
    let (at, when, actions) = (editing.at.clone(), editing.when(), editing.actions.clone());
    keep(app, tx, &actions.clone(), |kept| {
        let write = |rule: Option<&mut TagRule>| {
            if let Some(rule) = rule {
                (rule.when, rule.actions) = (when.clone(), actions.clone());
            }
        };
        match &at {
            At::New => kept.rules.rules.push(TagRule { id: rule_id(), on: true, when, actions }),
            At::Rule(id) => write(kept.rules.rules.iter_mut().find(|rule| rule.id == *id)),
            At::Row(id) => write(kept.rules.status.iter_mut().flat_map(|status| &mut status.rows).find(|row| row.id == *id)),
        }
    });
    close(app, tx);
}

/// Changes what is written.
fn edit(app: &mut Snowkite, edit: impl FnOnce(&mut Editing)) {
    if let Some(editing) = &mut app.tags.editing {
        edit(editing);
    }
}

fn set(app: &mut Snowkite, at: usize, set: impl FnOnce(&mut Condition)) {
    edit(app, |editing| {
        if let Some(condition) = editing.when.get_mut(at) {
            set(condition);
        }
    });
}

/// Takes a folder in or out of those chosen.
type Toggle = Box<dyn Fn(&mut Vec<String>)>;

/// One of the texts of a condition.
type Of = fn(&mut Condition) -> &mut TextEdit;

fn typed(at: usize, of: Of) -> impl for<'a> Fn(&'a mut Snowkite) -> &'a mut TextEdit + 'static {
    move |app: &mut Snowkite| match app.tags.editing.as_mut().and_then(|editing| editing.when.get_mut(at)) {
        Some(condition) => of(condition),
        None => &mut app.tags.spare,
    }
}

/// Over and under what a block of the settings holds.
const BLOCK_TOP: f32 = 14.0;

/// What is being written, from side to side of its block: `top`, the first thing in it.
pub fn frame(page: &Page, top: bool) -> El {
    let frame = col().mx(-BLOCK_SIDE);
    if top && page.kept.rules.status.is_none() && page.kept.rules.rules.is_empty() {
        return frame.my(-BLOCK_TOP);
    }
    let frame = frame.border_sides([if top { 0.0 } else { 1.0 }, 0.0, 1.0, 0.0], page.theme.colors.tint_2);
    if top { frame.mt(-BLOCK_TOP) } else { frame.mt(-1.0) }
}

pub fn head(title: &str, actions: Vec<El>, theme: &Theme) -> El {
    let title = text(title.to_owned()).font(sizes::STRONG).color(theme.colors.text).truncate().grow(1.0).min_w(0.0).role("heading");
    row().w_full().min_h(48.0).px(16.0).py(8.0).gap(8.0).items_center().child(title).children(actions)
}

fn repos(page: &Page, at: usize, condition: &Condition, chosen: &[String]) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let words = &t().settings.rules;
    let folders = seen(&page.subjects);
    let known = |path: &str| folders.iter().any(|folder| folder.folder == path || folder.repos.iter().any(|repo| repo.main == path));
    let wanted = js::trim(&condition.filter.text).to_lowercase();
    let item = |path: &str, name: El, note: Option<String>, count: Option<usize>, parent: bool, covered: bool, press: Toggle| {
        let on = chosen.iter().any(|each| each == path);
        let label = [Some(relative(path)), note.clone(), count.map(|count| count.to_string())].into_iter().flatten().collect::<Vec<_>>().join(" ");
        let note = note.map(|note| page.small(note).truncate().shrink());
        let count = count.map(|count| digits(page.small(count.to_string())));
        let body =
            row().key(format!("rule-repo-{at}-{path}")).w_full().h(sizes::HEIGHT).pl(if parent { 8.0 } else { 30.0 }).pr(8.0).gap(8.0).items_center().radius(sizes::RADIUS_SM);
        let body = body.hover_fill(c.tint_2).cursor(Cursor::Pointer).child(tick(on, covered, theme));
        let body = body.child(row().grow(1.0).min_w(0.0).gap(6.0).items_center().child(name.truncate().shrink()).children(note)).children(count);
        let button = headless::Button::new(body.focus_ring(2.0, -2.0, c.focus)).label(label).on_press(move |app: &mut Snowkite, _: &mut Tx| {
            set(app, at, |condition| {
                if let RuleCondition::Repo { repos } = &mut condition.is {
                    press(repos);
                }
            });
        });
        button.build().role("checkbox").checked(on || covered)
    };
    // one is chosen in place of the folder it is in, a folder in place of those in it
    let toggle = |path: &str, instead: Vec<String>| -> Toggle {
        let path = path.to_owned();
        Box::new(move |repos| {
            if repos.contains(&path) {
                repos.retain(|each| *each != path);
            } else {
                repos.retain(|each| !instead.contains(each));
                repos.push(path.clone());
            }
        })
    };
    let medium = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM);
    let mono = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).mono();
    let mut list: Vec<El> = vec![];
    for path in chosen.iter().filter(|path| !known(path)) {
        list.push(item(path, text(relative(path)).font(mono).color(c.text), None, None, false, false, toggle(path, vec![])));
    }
    for folder in &folders {
        let shown: Vec<_> = folder.repos.iter().filter(|repo| wanted.is_empty() || relative(&repo.main).to_lowercase().contains(&wanted)).collect();
        if shown.is_empty() {
            continue;
        }
        let inside = shown.iter().map(|repo| repo.main.clone()).collect();
        let covered = chosen.contains(&folder.folder);
        let name = text(relative(&folder.folder)).font(medium).color(c.text);
        list.push(item(&folder.folder, name, Some(words.whole_folder.to_owned()), Some(folder.count), true, false, toggle(&folder.folder, inside)));
        for repo in shown {
            let ink = if covered && !chosen.contains(&repo.main) { c.text_muted } else { c.text };
            let name = text(last_part(&repo.main).to_owned()).font(sizes::BODY).color(ink);
            let copies = (repo.copies > 0).then(|| (words.copies)(repo.copies as f64));
            list.push(item(&repo.main, name, copies, Some(repo.count), false, covered, toggle(&repo.main, vec![folder.folder.clone()])));
        }
    }
    if list.is_empty() {
        let (title, hint) = if folders.is_empty() { (words.no_repo, words.no_repo_hint) } else { (words.no_match, words.no_match_hint) };
        list.push(nothing(title, hint, theme));
    }
    let search = Field::new(format!("rule-repo-{at}-filter"), words.repo_filter, &condition.filter).placeholder(words.repo_filter).search().bare();
    let search = search.on_edit(typed(at, |condition| &mut condition.filter)).on_key(escape).build(theme);
    let add = move |app: &mut Snowkite, _: &mut Tx| {
        set(app, at, |condition| {
            let path = js::trim(&condition.other.text).to_owned();
            condition.other.clear();
            if let RuleCondition::Repo { repos } = &mut condition.is
                && !path.is_empty()
                && !repos.contains(&path)
            {
                repos.push(path);
            }
        });
    };
    let other = Field::new(format!("rule-repo-{at}-other"), words.repo_other, &condition.other).placeholder(words.repo_other).code();
    let other = other.on_edit(typed(at, |condition| &mut condition.other)).on_submit(add).on_key(escape).build(theme);
    let add = Button::new(format!("rule-repo-{at}-add"), words.add).disabled(js::trim(&condition.other.text).is_empty()).on_press(add).build(theme);
    let other = row().w_full().gap(8.0).items_center().child(row().grow(1.0).min_w(0.0).child(other)).child(add);
    let list = col().key(format!("rule-repo-{at}-list")).w_full().max_h(200.0).padding(4.0).scroll(ScrollSpec::default()).children(list);
    let body = crate::kit::field_focus(col().w_full().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, c.line), c.accent);
    col().w_full().gap(8.0).child(body.child(search).child(line(theme)).child(list)).child(other)
}

/// Nothing in a list, and why.
fn nothing(title: &str, hint: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let centered = |words: &str| text(words.to_owned()).wrap().align(rune::Align::Center);
    let title = centered(title).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING)).color(c.text_secondary);
    col().w_full().px(10.0).py(16.0).gap(4.0).items_center().child(title).child(centered(hint).font(sizes::SMALL).color(c.text_muted))
}

fn condition(page: &mut Page, at: usize, condition: &Condition, alone: bool) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let words = &t().settings.rules;
    let narrow = |list: El, width: f32| row().w(width).shrink().min_w(0.0).child(list);
    let kinds = KINDS.map(|kind| Opt::new(kind, words.kinds.get(kind).unwrap_or_default())).into();
    let kind = page
        .select(&format!("rule-when-{at}"), words.when, kinds, Some(kind_of(&condition.is)), None, move |app, kind, _| set(app, at, |condition| *condition = blank(kind).into()));
    let mut said = row().grow(1.0).min_w(0.0).flex_wrap().gap(8.0).items_center().child(narrow(kind, 124.0));
    let mut under = vec![];
    let word = |word: &str| text(word.to_owned()).font(sizes::BODY).color(c.text_muted);
    match &condition.is {
        RuleCondition::Text { fields, .. } => {
            let field = Field::new(format!("rule-text-{at}"), words.contains, &condition.text).placeholder(words.text_placeholder).code().on_key(escape);
            let field = field.on_edit(typed(at, |condition| &mut condition.text)).on_change(move |app: &mut Snowkite, _| {
                set(app, at, |condition| {
                    let said = cut(&mut condition.text, MAX_RULE_TEXT);
                    if let RuleCondition::Text { text, .. } = &mut condition.is {
                        *text = said;
                    }
                });
            });
            said = said.child(word(words.contains).a11y_hidden()).child(row().grow(1.0).flex_basis(144.0).min_w(0.0).max_w(288.0).child(field.build(theme)));
            let places = RULE_TEXT_FIELDS.into_iter().map(|field| place(at, &field, fields.contains(&field), theme)).collect::<Vec<_>>();
            let places = row().padding(2.0).gap(1.0).radius(sizes::RADIUS_MD).fill(c.shade_2).shrink().max_w_full().role("group").label(words.r#in).children(places);
            under.push(row().w_full().flex_wrap().gap(8.0).items_center().child(page.small(words.r#in).a11y_hidden()).child(places));
        }
        RuleCondition::Repo { repos: chosen } => {
            under.push(repos(page, at, condition, chosen));
            under.push(page.small(words.repo_hint).wrap());
        }
        RuleCondition::Pr { state, target } => {
            let states = RULE_PR_STATES.map(|state| Opt::new(state.as_str(), words.pr_states.get(state.as_str()).unwrap_or_default())).into();
            let list = page.select(&format!("rule-pr-{at}"), words.kinds.pr, states, Some(state.as_str()), None, move |app, picked, _| {
                set(app, at, |condition| {
                    if let RuleCondition::Pr { state, .. } = &mut condition.is {
                        *state = picked.into();
                    }
                });
            });
            said = said.child(narrow(list, 160.0));
            if is_aimed(state) {
                let mut targets: Vec<Opt> = RULE_PR_TARGETS.map(|target| Opt::new(target.as_str(), words.pr_targets.get(target.as_str()).unwrap_or_default())).into();
                targets.push(Opt::new(NEW, words.other_branch));
                let named = matches!(target, RulePrTarget::Other(_));
                let list = page.select(&format!("rule-target-{at}"), words.to, targets, Some(if named { NEW } else { target.as_str() }), None, move |app, picked, _| {
                    set(app, at, |condition| {
                        if let RuleCondition::Pr { target, .. } = &mut condition.is {
                            *target = if picked == NEW { RulePrTarget::default() } else { picked.into() };
                        }
                        condition.text.clear();
                    });
                });
                said = said.child(word(words.to).a11y_hidden()).child(narrow(list, 160.0));
                if named {
                    let field = Field::new(format!("rule-branch-{at}"), words.branch_name, &condition.text).placeholder(words.branch_name).code().on_key(escape);
                    let field = field.on_edit(typed(at, |condition| &mut condition.text)).on_change(move |app: &mut Snowkite, _| {
                        set(app, at, |condition| {
                            let said = cut(&mut condition.text, MAX_BRANCH);
                            if let RuleCondition::Pr { target, .. } = &mut condition.is {
                                *target = RulePrTarget::Other(said);
                            }
                        });
                    });
                    said = said.child(narrow(field.build(theme), 160.0));
                }
            }
        }
        RuleCondition::Run { state } => {
            let states = RULE_RUN_STATES.map(|state| Opt::new(state.as_str(), words.run_states.get(state.as_str()).unwrap_or_default())).into();
            let list = page.select(&format!("rule-run-{at}"), words.kinds.run, states, Some(state.as_str()), None, move |app, picked, _| {
                set(app, at, |condition| condition.is = RuleCondition::Run { state: picked.into() });
            });
            said = said.child(narrow(list, 160.0));
        }
        RuleCondition::Other => {}
    }
    let remove = (!alone).then(|| {
        let remove = move |app: &mut Snowkite, _: &mut Tx| {
            edit(app, |editing| {
                if at < editing.when.len() {
                    editing.when.remove(at);
                }
            });
        };
        icon_button(format!("rule-when-{at}-remove"), words.remove_condition, icons::remove()).on_press(remove).build(theme)
    });
    let body = col().key(format!("rule-condition-{at}")).w_full().gap(8.0);
    body.child(row().w_full().gap(8.0).items_start().child(said).children(remove)).children(under)
}

/// Where a text is looked for: several at once.
fn place(at: usize, field: &RuleTextField, on: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let name = t().settings.rules.fields.get(field.as_str()).unwrap_or_default();
    let ink = if on { c.text } else { c.text_muted };
    let mut body =
        row().key(format!("rule-field-{at}-{}", field.as_str())).h(sizes::HEIGHT_SMALL).px(8.0).items_center().radius(sizes::RADIUS_SM).shrink().min_w(0.0).cursor(Cursor::Pointer);
    if on {
        body = body.fill(c.tint_2);
    }
    let body = body.hover_group().child(text(name).font(sizes::LABEL).color(ink).group_color(c.text).truncate().shrink().a11y_hidden());
    let field = field.clone();
    let press = move |app: &mut Snowkite, _: &mut Tx| {
        set(app, at, |condition| {
            if let RuleCondition::Text { fields, .. } = &mut condition.is {
                if fields.contains(&field) {
                    fields.retain(|each| *each != field);
                } else {
                    fields.push(field.clone());
                }
            }
        });
    };
    headless::Button::new(body.focus_ring(2.0, -2.0, c.focus)).label(name).pressed(on).on_press(press).build()
}

/// The new name of a tag or of a section is typed: it is the action's, unless it is empty.
fn named(app: &mut Snowkite, tx: &mut Tx) {
    edit(app, |editing| {
        let Some((at, typed)) = editing.naming.take() else { return };
        let Some(action) = editing.actions.get_mut(at) else { return };
        let most = if action.kind == RuleActionKind::Section { MAX_SECTION_NAME } else { MAX_TAG };
        let name = js::head(js::trim(&typed.text), most);
        if !name.is_empty() {
            action.value = name;
        }
        tx.focus_when_shown(format!("rule-value-{at}-trigger"), false);
    });
}

fn action(page: &mut Page, at: usize, action: &RuleAction, naming: Option<&TextEdit>, alone: bool) -> El {
    let theme = page.theme;
    let words = &t().settings.rules;
    let section = action.kind == RuleActionKind::Section;
    let kinds = RULE_ACTION_KINDS.map(|kind| Opt::new(kind.as_str(), words.actions.get(kind.as_str()).unwrap_or_default())).into();
    let kind = page.select(&format!("rule-then-{at}"), words.outcome, kinds, Some(action.kind.as_str()), None, move |app, kind, _| {
        edit(app, |editing| {
            if let Some(action) = editing.actions.get_mut(at) {
                *action = RuleAction { kind: kind.into(), value: String::new() };
            }
        });
    });
    let value = if let Some(typed) = naming {
        let name = if section { words.section_name } else { words.tag_name };
        let field = Field::new(format!("rule-name-{at}"), name, typed).placeholder(name).on_edit(|app: &mut Snowkite| {
            match app.tags.editing.as_mut().and_then(|editing| editing.naming.as_mut()) {
                Some((_, typed)) => typed,
                None => &mut app.tags.spare,
            }
        });
        let field = field.on_change(move |app: &mut Snowkite, _| {
            edit(app, |editing| {
                if let Some((_, typed)) = &mut editing.naming {
                    cut(typed, if section { MAX_SECTION_NAME } else { MAX_TAG });
                }
            });
        });
        let field = field.on_submit(named).on_blur(named).on_key(move |app: &mut Snowkite, event: &KeyEvent, tx| {
            let leaves = event.key == Key::Escape;
            if leaves {
                edit(app, |editing| editing.naming = None);
                tx.focus_when_shown(format!("rule-value-{at}-trigger"), false);
            }
            leaves
        });
        field.build(theme)
    } else {
        let mut names: Vec<&str> = vec![];
        if section {
            let sections = page.app.state.store.preferences().and_then(|preferences| preferences.list_sections.as_ref());
            names.extend(sections.into_iter().flat_map(|sections| &sections.sections).map(|section| section.name.as_str()));
        } else {
            let status = page.kept.rules.status.iter().flat_map(|status| &status.rows).flat_map(|row| &row.actions);
            let status = status.filter(|action| action.kind != RuleActionKind::Section).map(|action| action.value.as_str());
            for name in page.kept.tags.iter().map(|tag| tag.name.as_str()).filter(|name| !name.is_empty()).chain(status) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        if !action.value.is_empty() && !names.contains(&action.value.as_str()) {
            names.push(&action.value);
        }
        let options = names.into_iter().map(|name| Opt::new(name, name)).chain([Opt::new(NEW, if section { words.new_section } else { words.new_tag })]).collect();
        let chosen = Some(action.value.as_str()).filter(|value| !value.is_empty());
        let name = words.actions.get(action.kind.as_str()).unwrap_or_default();
        page.select(&format!("rule-value-{at}"), name, options, chosen, Some(words.pick), move |app, picked, tx| {
            let new = picked == NEW;
            edit(app, |editing| {
                if new {
                    editing.naming = Some((at, TextEdit::default()));
                } else if let Some(action) = editing.actions.get_mut(at) {
                    picked.clone_into(&mut action.value);
                }
            });
            if new {
                tx.focus_when_shown(format!("rule-name-{at}"), false);
            }
        })
    };
    let remove = (!alone).then(|| {
        let remove = move |app: &mut Snowkite, _: &mut Tx| {
            edit(app, |editing| {
                editing.naming = None;
                if at < editing.actions.len() {
                    editing.actions.remove(at);
                }
            });
        };
        icon_button(format!("rule-then-{at}-remove"), words.remove_action, icons::remove()).on_press(remove).build(theme)
    });
    let cell = |child: El| row().w_full().min_w(0.0).child(child);
    let both = if page.phone {
        col().grow(1.0).min_w(0.0).gap(6.0).child(cell(kind)).child(cell(value))
    } else {
        row().grow(1.0).min_w(0.0).gap(8.0).items_center().child(row().w(176.0).shrink().min_w(0.0).child(kind)).child(row().grow(1.0).flex_basis(0.0).min_w(0.0).child(value))
    };
    let body = row().w_full().py(6.0).gap(8.0).items_center().child(both).child(row().w(sizes::HEIGHT).justify_end().children(remove));
    col().key(format!("rule-action-{at}")).w_full().children((at == 0).then(|| line(theme))).child(body).child(line(theme))
}

fn session(page: &Page, subject: &Subject, skipped: bool) -> El {
    let c = &page.theme.colors;
    let words = &t().settings.rules.preview;
    let request = subject.rule.pull_requests.as_ref().and_then(|requests| requests.last());
    let repo = subject.rule.repo.as_ref();
    let branch = repo.and_then(|repo| repo.branch.as_deref()).filter(|branch| !branch.is_empty());
    let more = match (request, branch) {
        (Some(request), _) => {
            let base = request.base.as_deref().filter(|base| !base.is_empty()).map(|base| format!(" → {base}")).unwrap_or_default();
            format!(" · PR #{}{base}", request.number)
        }
        (None, Some(branch)) => format!(" · {branch}"),
        _ => String::new(),
    };
    let about = format!("{}{more}", repo.map_or(words.no_repo, |repo| last_part(&repo.main)));
    let title = text(title_of(subject).to_owned()).font(sizes::BODY).color(if skipped { c.text_muted } else { c.text }).truncate();
    let about = text(about).font(TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR).mono().lh(sizes::TEXT_2XS * 1.4)).color(c.text_muted).truncate();
    col().key(format!("try-{}", subject.session.id)).w_full().min_w(0.0).px(8.0).py(6.0).gap(1.0).radius(sizes::RADIUS_SM).hover_fill(c.tint_1).child(title).child(about)
}

/// The rule tried on the sessions there.
fn preview(page: &Page, editing: &Editing) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let words = &t().settings.rules.preview;
    let when = editing.when();
    let id = match &editing.at {
        At::New => None,
        At::Rule(id) | At::Row(id) => Some(id.as_str()),
    };
    let (mut touched, mut above, mut manual) = (vec![], vec![], vec![]);
    for subject in &page.subjects {
        match rule_reach(&page.kept.rules, &when, &editing.actions, id, &subject.rule, &relative) {
            Reach::Yes => touched.push(subject),
            Reach::Above => above.push(subject),
            Reach::Manual => manual.push(subject),
            Reach::No => {}
        }
    }
    let by_repo = when.iter().any(|condition| matches!(condition, RuleCondition::Repo { .. }));
    let waiting = if by_repo { page.subjects.iter().filter(|subject| subject.rule.repo.is_none()).count() } else { 0 };
    let count = digits(text(touched.len().to_string()).font(sizes::STRONG)).color(c.text);
    let head = text((words.touched)(touched.len() as f64)).font(sizes::SMALL).color(c.text_muted).wrap().shrink();
    let head = row().w_full().gap(6.0).items_baseline().child(count).child(head);
    let mut body = col().key("rule-try").min_w(0.0).padding(16.0).gap(10.0).live_region(LiveRegion::Polite).child(head);
    if touched.is_empty() && above.is_empty() && manual.is_empty() {
        body = body.child(col().w_full().py(12.0).child(empty(icons::search(), words.none, Some(words.none_hint), theme)));
    } else {
        let mut list = col().w_full().gap(2.0).children(touched.iter().take(TOUCHED).map(|subject| session(page, subject, false)));
        if touched.len() > TOUCHED {
            list = list.child(page.small((t().settings.rules.more)((touched.len() - TOUCHED) as f64)));
        }
        for (title, left) in [(words.above, above), (words.manual, manual)] {
            if !left.is_empty() {
                list = list.child(text(title).font(sizes::LABEL).color(c.text_muted).wrap().px(8.0).pt(4.0));
                list = list.children(left.iter().take(LEFT).map(|subject| session(page, subject, true)));
            }
        }
        body = body.child(list);
    }
    body.children((waiting > 0).then(|| page.small((words.waiting)(waiting as f64)).wrap()))
}

pub fn editor(page: &mut Page, editing: &Editing, title: &str, saves: &str, top: bool) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let words = &t().settings.rules;
    let cancel = Button::new("rule-cancel", words.cancel).on_press(close).build(theme);
    let done = Button::new("rule-save", saves).tone(Tone::Primary).disabled(!editing.is_ready()).on_press(save).build(theme);
    let part = |name: &str| text(name.to_owned()).font(sizes::STRONG).color(c.text);
    let mut when = col().w_full().gap(8.0).child(part(words.when));
    for (at, one) in editing.when.iter().enumerate() {
        if at > 0 {
            let and = row().h(24.0).pl(12.0).gap(8.0).items_center().child(el().w(1.0).h_full().fill(c.tint_3));
            when = when.child(and.child(text(words.and).font(sizes::LABEL).color(c.text_muted)));
        }
        when = when.child(condition(page, at, one, editing.when.len() == 1));
    }
    let add = Button::new("rule-add-condition", words.add_condition).tone(Tone::Quiet).icon(icons::plus()).flush().on_press(|app: &mut Snowkite, _: &mut Tx| {
        edit(app, |editing| {
            let next = ["pr", "text", "repo", "run"].into_iter().find(|kind| !editing.when.iter().any(|condition| kind_of(&condition.is) == *kind));
            editing.when.push(blank(next.unwrap_or("text")).into());
        });
    });
    let when = when.child(row().child(add.build(theme)));
    let mut then = col().w_full();
    for (at, one) in editing.actions.iter().enumerate() {
        let naming = editing.naming.as_ref().filter(|(named, _)| *named == at).map(|(_, typed)| typed);
        then = then.child(action(page, at, one, naming, editing.actions.len() == 1));
    }
    let add = Button::new("rule-add-action", words.add_action).tone(Tone::Quiet).icon(icons::plus()).flush().on_press(|app: &mut Snowkite, _: &mut Tx| {
        edit(app, |editing| editing.actions.push(RuleAction { kind: RuleActionKind::Add, value: String::new() }));
    });
    let then = col().w_full().gap(8.0).child(part(words.outcome)).child(then).child(row().child(add.build(theme)));
    let (drawn, said) = sentence(&editing.when(), &editing.actions, saved_tags(page.app), theme);
    let whole = row().key("rule-sentence").w_full().px(12.0).py(10.0).radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2).role("group").label(said);
    let form = col().min_w(0.0).padding(16.0).gap(16.0).child(when).child(then).child(whole.child(drawn.a11y_hidden()));
    let tried = preview(page, editing);
    let body = if page.narrow {
        col().w_full().child(form.w_full()).child(line(theme)).child(tried.w_full())
    } else {
        row().w_full().items_stretch().child(form.grow(1.0).flex_basis(0.0)).child(el().w(1.0).fill(c.tint_2)).child(tried.w(PREVIEW))
    };
    frame(page, top).key("rule-editor").role("group").label(title.to_owned()).child(head(title, vec![cancel, done], theme)).child(line(theme)).child(body).on_key(escape)
}

/// Escape leaves the rule as it was; from a text that is written, that text first. The fields ask here before they take it.
fn escape(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key != Key::Escape {
        return false;
    }
    let written = app.tags.editing.as_ref().is_some_and(|editing| {
        editing.when.iter().enumerate().any(|(at, condition)| {
            let texts = [(format!("rule-text-{at}"), &condition.text), (format!("rule-repo-{at}-filter"), &condition.filter), (format!("rule-repo-{at}-other"), &condition.other)];
            texts.iter().any(|(key, typed)| !typed.text.is_empty() && tx.focus_within(key))
        })
    });
    if written {
        // still in the editor, which the next one closes
        tx.focus("rule-cancel", false);
    } else {
        close(app, tx);
    }
    true
}
