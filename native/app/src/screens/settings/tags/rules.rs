//! The rules in their order: the ones to start from, the status of the pull requests, then the user's own.

use rune::{Cursor, Cx, El, Span, TextStyle, Tx, col, el, rich, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{RuleAction, RuleActionKind, RuleTextField, SavedTag, StatusGroup, TagRule};
use snowkite_core::rules::tag_rules::{MAX_RULES, Reach, rule_reach, status_row_of, status_rows};
use snowkite_core::rules::tags::{MAX_SAVED_TAGS, is_saved_tag};
use snowkite_core::words::t;

use super::editor::{self, At, Editing, blank};
use super::sentence::{section, sentence, tag};
use super::{Kept, Subject, Template, change, kept, leave, relative, seen, subjects};
use crate::kit::frames::line;
use crate::kit::{Button, Opt, Tone, digits, icon_button, over, ring, select, switch};
use crate::screens::rail::saved_tags;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// The widths under which the editor and the rows are laid out in one column, then everything.
const NARROW: f32 = 760.0;
const PHONE: f32 = 480.0;
/// The column of the switches, and that of the buttons that show when a row is pointed at.
const SWITCH: f32 = 34.0;
const BUTTONS: f32 = 88.0;
const RANK: f32 = 14.0;
/// The id of the status in what is asked before it is deleted.
const STATUS: &str = "status";
/// The option for no folder: a path is never this.
const EVERYWHERE: &str = "*";
/// The most sessions of a column of the status.
const SHOWN: usize = 4;

/// What a frame of the rules is drawn from.
pub struct Page<'a> {
    pub app: &'a Snowkite,
    pub theme: &'a Theme,
    pub kept: &'a Kept,
    pub subjects: Vec<Subject<'a>>,
    pub narrow: bool,
    pub phone: bool,
    /// what is open over the page
    pub layer: Vec<El>,
}

impl Page<'_> {
    pub fn small(&self, words: impl Into<String>) -> El {
        text(words.into()).font(sizes::SMALL).color(self.theme.colors.text_muted)
    }

    /// One of a list that opens: `choose` is told the one picked.
    pub fn select(
        &mut self,
        key: &str,
        name: &str,
        options: Vec<Opt>,
        chosen: Option<&str>,
        placeholder: Option<&str>,
        choose: impl Fn(&mut Snowkite, &str, &mut Tx) + 'static,
    ) -> El {
        let own = key.to_owned();
        let mut list = select(key, name, options, chosen, self.app.tags.is_open(key));
        if let Some(words) = placeholder {
            list = list.placeholder(words);
        }
        list.on_open(move |app: &mut Snowkite, open, _| app.tags.open = open.then(|| own.clone())).on_choose(choose).build(self.theme, &mut self.layer)
    }
}

/// A rule is new, or changed: the tags it puts that are not the user's yet become so.
pub fn keep(app: &mut Snowkite, tx: &mut Tx, actions: &[RuleAction], edit: impl FnOnce(&mut Kept)) {
    change(app, tx, |kept| {
        edit(kept);
        for action in actions.iter().filter(|action| action.kind == RuleActionKind::Add) {
            if kept.tags.len() < MAX_SAVED_TAGS && !is_saved_tag(&kept.tags, &action.value) {
                kept.tags.push(SavedTag { name: action.value.clone(), hint: String::new(), hue: None });
            }
        }
    });
}

fn new_rule(app: &mut Snowkite, kind: &str, action: RuleActionKind, tx: &mut Tx) {
    let mut when = blank(kind);
    if let snowkite_core::protocol::RuleCondition::Text { fields, .. } = &mut when {
        *fields = vec![RuleTextField::Title, RuleTextField::Branch];
    }
    editor::open(app, Editing::new(At::New, vec![when], vec![RuleAction { kind: action, value: String::new() }]), tx);
}

fn templates(page: &Page) -> El {
    let c = &page.theme.colors;
    let words = &t().settings.rules.templates;
    let full = page.kept.rules.rules.len() >= MAX_RULES;
    let added = page.kept.rules.status.is_some();
    let card = |key: &str, icon: El, title: &str, said: &str, off: bool, press: fn(&mut Snowkite, &mut Tx)| {
        let name = text(title.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING)).color(c.text).truncate().shrink();
        let head = row().gap(6.0).items_center().child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted)).child(name);
        let label = format!("{title} {said}");
        let said = text(said.to_owned()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(c.text_muted).wrap();
        let mut body = col().key(format!("rules-template-{key}")).px(12.0).py(10.0).gap(2.0).radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2).child(head).child(said);
        body = if page.phone { body.w_full() } else { body.grow(1.0).flex_basis(0.0).min_w(0.0) };
        body = if off { body.opacity(0.5) } else { body.hover_fill(c.tint_2).cursor(Cursor::Pointer) };
        headless::Button::new(ring(body, page.theme)).label(label).disabled(off).on_press(press).build()
    };
    let status = card("status", icons::pull_request(), words.status.title, if added { words.status.added } else { words.status.text }, added, |app, tx| {
        app.tags.editing = None;
        (app.tags.open, app.tags.asking) = (None, None);
        app.tags.template = Some(Template { repos: vec![], sections: true });
        tx.focus_when_shown("rules-template-add", false);
    });
    let ticket = card("ticket", icons::r#type(), words.ticket.title, words.ticket.text, full, |app, tx| new_rule(app, "text", RuleActionKind::Add, tx));
    let repo = card("repo", icons::folder(), words.repo.title, words.repo.text, full, |app, tx| new_rule(app, "repo", RuleActionKind::Section, tx));
    let all = if page.phone { col() } else { row().items_stretch() };
    all.key("rules-templates").w_full().gap(8.0).child(status).child(ticket).child(repo)
}

fn subhead(key: &str, words: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let title = text(words.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING)).color(c.text_muted).role("heading");
    row().key(key.to_owned()).w_full().pt(22.0).gap(8.0).items_center().child(title).child(el().h(1.0).grow(1.0).fill(c.tint_2))
}

/// Where the status applies: everywhere, or in one folder.
fn scope(page: &mut Page, key: &str, value: &[String], choose: impl Fn(&mut Snowkite, Vec<String>, &mut Tx) + 'static) -> El {
    let words = &t().settings.rules;
    let mut paths: Vec<String> = vec![];
    for folder in seen(&page.subjects) {
        paths.push(folder.folder);
        paths.extend(folder.repos.into_iter().map(|repo| repo.main));
    }
    for path in value {
        if !paths.contains(path) {
            paths.push(path.clone());
        }
    }
    let all = [Opt::new(EVERYWHERE, words.all_repos)].into_iter().chain(paths.iter().map(|path| Opt::new(path, relative(path)))).collect();
    let chosen = value.first().map_or(EVERYWHERE, String::as_str);
    let list = page.select(key, words.scope, all, Some(chosen), None, move |app, picked, tx| {
        choose(app, if picked == EVERYWHERE { vec![] } else { vec![picked.to_owned()] }, tx);
    });
    row().gap(6.0).items_center().shrink().max_w_full().child(page.small(words.scope).a11y_hidden()).child(row().w(190.0).shrink().min_w(0.0).child(list))
}

fn template(page: &mut Page, template: &Template) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let words = &t().settings.rules;
    let cancel = Button::new("rules-template-cancel", words.cancel).tone(Tone::Quiet).on_press(|app: &mut Snowkite, _: &mut Tx| app.tags.template = None);
    let add = Button::new("rules-template-add", words.add).tone(Tone::Primary).on_press(|app: &mut Snowkite, tx: &mut Tx| {
        let Some(template) = app.tags.template.take() else { return };
        let rows = status_rows(template.sections);
        let actions: Vec<RuleAction> = rows.iter().flat_map(|row| row.actions.clone()).collect();
        keep(app, tx, &actions, |kept| kept.rules.status = Some(StatusGroup { on: true, repos: template.repos, rows }));
    });
    let rows = status_rows(template.sections);
    let lines = rows.iter().enumerate().map(|(at, rule)| {
        let (drawn, said) = sentence(&rule.when, &rule.actions, saved_tags(page.app), theme);
        let rank = row().w(RANK).child(digits(page.small((at + 1).to_string())));
        row().w_full().gap(6.0).items_center().role("group").label(said).child(rank).child(row().grow(1.0).min_w(0.0).child(drawn.a11y_hidden()))
    });
    let body = col().w_full().px(16.0).pt(12.0).pb(14.0).gap(10.0).children(lines.collect::<Vec<_>>());
    let on = scope(page, "rules-template-scope", &template.repos, |app, repos, _| {
        if let Some(template) = &mut app.tags.template {
            template.repos = repos;
        }
    });
    let checked = template.sections;
    let filed = row().gap(8.0).items_center().shrink().cursor(Cursor::Pointer).radius(sizes::RADIUS_XS).key("rules-template-sections");
    let filed = filed.child(tick(checked, false, theme)).child(text(words.status_sections).font(sizes::BODY).color(c.text).wrap().shrink().a11y_hidden());
    let filed = headless::Button::new(ring(filed, theme)).label(words.status_sections).on_press(|app: &mut Snowkite, _: &mut Tx| {
        if let Some(template) = &mut app.tags.template {
            template.sections = !template.sections;
        }
    });
    let filed = filed.build().role("checkbox").checked(checked);
    let options = col().w_full().gap(10.0).child(line(theme)).child(row().w_full().flex_wrap().gap(20.0).items_center().child(on).child(filed));
    let head = editor::head(words.templates.status.title, vec![cancel.build(theme), add.build(theme)], theme);
    editor::frame(theme).key("rules-template").child(head).child(line(theme)).child(body.child(options))
}

/// A box that is ticked, or not: greyed when something else ticks it.
pub fn tick(on: bool, covered: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let mark = || icons::sized(icons::check(), sizes::ICON_XS).color(c.accent_text);
    let place = row().size(16.0, 16.0).center().radius(sizes::RADIUS_XS);
    match (on, covered) {
        (true, _) => place.fill(c.accent).child(mark()),
        (false, true) => place.fill(c.tint_3).child(mark()),
        _ => place.border(1.5, c.tint_4),
    }
}

/// Deletes at the second press.
fn delete(page: &Page, key: &str, id: &str, name: &str, gone: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    let words = &t().settings.rules;
    let id = id.to_owned();
    if page.app.tags.asking.as_deref() == Some(&id) {
        let sure = move |app: &mut Snowkite, tx: &mut Tx| {
            app.tags.asking = None;
            gone(app, tx);
        };
        return Button::new(key, words.confirm).tone(Tone::Danger).small().icon(icons::remove()).on_press(sure).build(page.theme);
    }
    let error = page.theme.colors.error;
    let ask = move |app: &mut Snowkite, _: &mut Tx| app.tags.asking = Some(id.clone());
    let body = row().key(key.to_owned()).size(sizes::HEIGHT_SMALL, sizes::HEIGHT_SMALL).center().radius(sizes::RADIUS_SM).hover_fill(error.alpha(0.12)).cursor(Cursor::Pointer);
    let body = body.child(icons::sized(icons::remove(), sizes::ICON_SM).color(error)).help(name.to_owned());
    headless::Button::new(ring(body, page.theme)).label(name.to_owned()).on_press(ask).build()
}

/// A rule of the list, `rank` being its place in the status.
fn rule_row(page: &Page, rule: &TagRule, rank: Option<usize>, off: bool, hits: usize, toggle: impl Fn(&mut Kept, bool) + 'static, actions: Vec<El>) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let words = &t().settings.rules;
    let key = format!("rule-{}", rule.id);
    let on = switch(format!("{key}-on"), words.toggle, rule.on).on_change(move |app: &mut Snowkite, on, tx| change(app, tx, |kept| toggle(kept, on))).build(theme);
    let (drawn, said) = sentence(&rule.when, &rule.actions, saved_tags(page.app), theme);
    let drawn = row().key(key.clone()).w_full().min_w(0.0).radius(sizes::RADIUS_XS).cursor(Cursor::Pointer).child(drawn);
    let drawn = if off { drawn.opacity(0.45) } else { drawn };
    let at = if rank.is_some() { At::Row(rule.id.clone()) } else { At::Rule(rule.id.clone()) };
    let drawn = headless::Button::new(ring(drawn, theme)).label(said).description(words.edit).on_press(edits(at)).build();
    let hits = digits(page.small((words.hits)(hits as f64)));
    // always seen where nothing can point at the row, and while something is asked
    let shown = page.narrow || page.app.tags.asking.as_deref() == Some(&rule.id);
    let actions = row().gap(2.0).justify_end().children(actions);
    let actions = if shown { actions } else { actions.group_opacity(0.01, 1.0) };
    let rank = rank.map(|rank| row().w(RANK).child(digits(page.small(rank.to_string()))));
    let ranked = rank.is_some();
    let least = if ranked { 40.0 } else { 48.0 };
    let place = row().w(SWITCH).child(on);
    let body = if page.narrow {
        let under = row().w_full().items_center().child(hits.grow(1.0)).child(actions);
        let rest = col().grow(1.0).flex_basis(0.0).min_w(0.0).gap(4.0).child(drawn).child(under);
        row().py(10.0).items_start().child(place.pt(3.0)).children(rank.map(|rank| rank.pt(3.0))).child(rest)
    } else {
        let rest = row().grow(1.0).flex_basis(0.0).min_w(0.0).child(drawn);
        row().py(6.0).items_center().child(place).children(rank).child(rest).child(hits).child(actions.min_w(BUTTONS))
    };
    let body = body.w_full().min_h(least).gap(12.0).hover_group();
    col().key(format!("{key}-row")).w_full().child(body).child(el().w_full().h(1.0).fill(if ranked { c.tint_1 } else { c.tint_2 }))
}

fn found<'a>(kept: &'a Kept, at: &At) -> Option<&'a TagRule> {
    match at {
        At::New => None,
        At::Rule(id) => kept.rules.rules.iter().find(|rule| rule.id == *id),
        At::Row(id) => kept.rules.status.iter().flat_map(|status| &status.rows).find(|row| row.id == *id),
    }
}

/// Opens the rule in its place.
fn edits(at: At) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    move |app: &mut Snowkite, tx: &mut Tx| {
        let Some(kept) = kept(app) else { return };
        let Some(rule) = found(&kept, &at) else { return };
        let editing = Editing::new(at.clone(), rule.when.clone(), rule.actions.clone());
        editor::open(app, editing, tx);
    }
}

fn pencil(page: &Page, at: At) -> El {
    let words = &t().settings.rules;
    let (At::Rule(id) | At::Row(id)) = &at else { return el() };
    icon_button(format!("rule-{id}-edit"), words.edit, icons::pencil()).small().on_press(edits(at.clone())).build(page.theme)
}

fn status(page: &mut Page, group: &StatusGroup) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let words = &t().settings.rules;
    let set = |edit: fn(&mut StatusGroup, bool)| {
        move |app: &mut Snowkite, on: bool, tx: &mut Tx| {
            change(app, tx, |kept| {
                if let Some(status) = &mut kept.rules.status {
                    edit(status, on);
                }
            });
        }
    };
    let on = switch("rules-status-on", words.toggle_group, group.on).on_change(set(|status, on| status.on = on)).build(theme);
    let title = text(words.templates.status.title).font(TextStyle::new(sizes::TEXT_MD, sizes::MEDIUM).lh(sizes::TEXT_MD * sizes::LEADING)).color(c.text);
    let once = text(words.one_at_atime).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.text_secondary);
    let once = row().h(20.0).px(7.0).items_center().radius(10.0).fill(c.tint_2).child(once);
    let where_ = scope(page, "rules-status-scope", &group.repos, |app, repos, tx| {
        change(app, tx, |kept| {
            if let Some(status) = &mut kept.rules.status {
                status.repos = repos;
            }
        });
    });
    let title = row().grow(1.0).flex_basis(0.0).min_w(0.0).flex_wrap().gap(8.0).items_center().child(title).child(once).child(where_);
    let remove = delete(page, "rules-status-remove", STATUS, words.remove_group, |app, tx| change(app, tx, |kept| kept.rules.status = None));
    let shown = page.narrow || page.app.tags.asking.as_deref() == Some(STATUS);
    let remove = row().justify_end().child(remove);
    let remove = if shown { remove } else { remove.min_w(BUTTONS).group_opacity(0.01, 1.0) };
    let head = row().w_full().min_h(48.0).py(6.0).gap(12.0).items_center().hover_group().child(row().w(SWITCH).child(on)).child(title).child(remove);
    let mut body = col().key("rules-status").w_full().child(head).child(el().w_full().h(1.0).fill(c.tint_1));
    let rows: Vec<Option<&TagRule>> = page.subjects.iter().map(|subject| status_row_of(Some(group), &subject.rule, &relative)).collect();
    let in_row: Vec<Vec<&Subject>> = group
        .rows
        .iter()
        .map(|each| rows.iter().zip(&page.subjects).filter(|(row, _)| row.is_some_and(|row| std::ptr::eq(row, each))).map(|(_, subject)| subject).collect())
        .collect();
    let counts: Vec<usize> = in_row.iter().map(Vec::len).collect();
    let columns = columns(page, group, &in_row);
    for (at, each) in group.rows.iter().enumerate() {
        let place = At::Row(each.id.clone());
        if let Some(editing) = page.app.tags.editing.as_ref().filter(|editing| editing.at == place) {
            body = body.child(editor::editor(page, editing, words.titles.row, words.save));
            continue;
        }
        let toggle = move |kept: &mut Kept, on| {
            if let Some(row) = kept.rules.status.as_mut().and_then(|status| status.rows.get_mut(at)) {
                row.on = on;
            }
        };
        body = body.child(rule_row(page, each, Some(at + 1), !each.on || !group.on, counts[at], toggle, vec![pencil(page, place)]));
    }
    body.child(page.small(words.status_note).key("rules-status-note").wrap().pt(10.0)).child(columns).child(line(theme))
}

/// The sessions of each row of the status, side by side.
fn columns(page: &Page, group: &StatusGroup, in_row: &[Vec<&Subject>]) -> El {
    let c = &page.theme.colors;
    let words = &t().settings.rules;
    let quiet = |said: String| page.small(said).truncate();
    let cards = group.rows.iter().zip(in_row).map(|(each, sessions)| {
        let named = |kind: RuleActionKind| each.actions.iter().find(|action| action.kind == kind);
        let (put, filed) = (named(RuleActionKind::Add), named(RuleActionKind::Section));
        let name = put
            .map(|put| tag(&format!("column-{}", each.id), &put.value, saved_tags(page.app), page.theme).shrink())
            .or_else(|| filed.map(|filed| section(&filed.value, page.theme).shrink()));
        let count = digits(page.small(sessions.len().to_string()));
        let head = row().w_full().pb(4.0).gap(6.0).items_center().children(name).child(el().grow(1.0)).child(count);
        let also = put.and(filed).map(|filed| text((words.and_section)(&filed.value)).font(sizes::CAPTION).color(c.text_muted).truncate());
        let list = sessions.iter().take(SHOWN).map(|subject| quiet(title_of(subject).to_owned()).color(c.text_secondary));
        let more = match sessions.len() {
            0 => Some(quiet(words.none_yet.to_owned())),
            count if count > SHOWN => Some(quiet((words.more)((count - SHOWN) as f64))),
            _ => None,
        };
        let card = col().px(10.0).py(8.0).gap(1.0).radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2).min_w(0.0);
        card.child(head).children(also).children(list.collect::<Vec<_>>()).children(more)
    });
    // the page fits as many as it can: 160 points at least, two side by side in a narrow one
    let room = page.app.tags.width.unwrap_or(NARROW);
    let across = if page.phone {
        1
    } else if page.narrow {
        2
    } else {
        (((room + 8.0) / 168.0) as usize).clamp(1, group.rows.len().max(1))
    };
    let mut lines: Vec<Vec<El>> = vec![];
    for (at, card) in cards.enumerate() {
        if at % across == 0 {
            lines.push(vec![]);
        }
        if let Some(line) = lines.last_mut() {
            line.push(card.grow(1.0).flex_basis(0.0));
        }
    }
    let lines = lines.into_iter().map(|mut cards| {
        cards.resize_with(across, || el().grow(1.0).flex_basis(0.0));
        row().w_full().gap(8.0).items_stretch().children(cards)
    });
    col().key("rules-columns").w_full().pt(8.0).pb(12.0).gap(8.0).children(lines.collect::<Vec<_>>())
}

pub fn title_of<'a>(subject: &Subject<'a>) -> &'a str {
    subject.session.title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&subject.session.name)
}

fn own(page: &mut Page) -> Vec<El> {
    let words = &t().settings.rules;
    let mut list = vec![];
    for (at, rule) in page.kept.rules.rules.iter().enumerate() {
        let place = At::Rule(rule.id.clone());
        if let Some(editing) = page.app.tags.editing.as_ref().filter(|editing| editing.at == place) {
            list.push(editor::editor(page, editing, words.titles.rule, words.save));
            continue;
        }
        let reached = |subject: &&Subject| rule_reach(&page.kept.rules, &rule.when, &rule.actions, Some(&rule.id), &subject.rule, &relative) == Reach::Yes;
        let count = || page.subjects.iter().filter(reached).count();
        let hits = if rule.on { *page.app.tags.hits.borrow_mut().entry(rule.id.clone()).or_insert_with(count) } else { 0 };
        let (toggled, moved, removed) = (rule.id.clone(), rule.id.clone(), rule.id.clone());
        let toggle = move |kept: &mut Kept, on| {
            if let Some(rule) = kept.rules.rules.iter_mut().find(|rule| rule.id == toggled) {
                rule.on = on;
            }
        };
        let up = move |app: &mut Snowkite, tx: &mut Tx| {
            change(app, tx, |kept| {
                let rules = &mut kept.rules.rules;
                if let Some(at) = rules.iter().position(|rule| rule.id == moved).filter(|at| *at > 0) {
                    rules.swap(at - 1, at);
                }
            });
        };
        let up = (at > 0).then(|| icon_button(format!("rule-{}-up", rule.id), words.up, icons::chevron_up()).small().on_press(up).build(page.theme));
        let remove = delete(page, &format!("rule-{}-remove", rule.id), &rule.id, words.remove, move |app, tx| {
            change(app, tx, |kept| kept.rules.rules.retain(|rule| rule.id != removed));
        });
        let actions = up.into_iter().chain([pencil(page, place), remove]).collect();
        list.push(rule_row(page, rule, None, !rule.on, hits, toggle, actions));
    }
    list
}

/// The button of a new rule, or its editor.
fn last(page: &mut Page) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let words = &t().settings.rules;
    if let Some(editing) = page.app.tags.editing.as_ref().filter(|editing| editing.at == At::New) {
        return editor::editor(page, editing, words.titles.new, words.create);
    }
    let full = page.kept.rules.rules.len() >= MAX_RULES;
    let mut body = row().key("rules-new").w_full().h(40.0).px(12.0).gap(8.0).items_center().radius(sizes::RADIUS_MD).border(1.0, c.tint_3).border_dash(4.0, 3.0).hover_group();
    body = if full { body.opacity(0.5) } else { body.hover_fill(c.tint_1).cursor(Cursor::Pointer) };
    let ink = if full { c.text_secondary } else { c.text };
    let body = body.child(icons::sized(icons::plus(), sizes::ICON_SM).color(c.text_secondary).group_color(ink));
    let body = body.child(text(words.new_rule).font(sizes::BODY).color(c.text_secondary).group_color(ink).a11y_hidden());
    let new = headless::Button::new(ring(body, theme)).label(words.new_rule).disabled(full);
    col().key("rules-last").w_full().pt(10.0).child(new.on_press(|app: &mut Snowkite, tx: &mut Tx| new_rule(app, "repo", RuleActionKind::Section, tx)).build())
}

/// Where a rule is made faster.
fn tip(page: &Page) -> El {
    let c = &page.theme.colors;
    let words = &t().settings.rules.tip;
    let (mut said, mut spans) = (String::new(), vec![]);
    for (part, strong) in [(words.before, false), ("⋯", true), (words.next, false), (words.action, true), (words.after, false)] {
        let start = said.len();
        said.push_str(part);
        if strong {
            spans.push(Span::new(start, said.len()).weight(sizes::MEDIUM).color(c.text_secondary));
        }
    }
    let said = rich(said, spans).font(sizes::SMALL).color(c.text_muted).wrap().shrink();
    row().key("rules-tip").w_full().pt(12.0).gap(8.0).items_start().child(col().pt(2.0).child(icons::sized(icons::hand(), sizes::ICON_SM).color(c.text_muted))).child(said)
}

/// The rules.
pub fn rules(app: &Snowkite, _: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().settings.rules;
    let kept = kept(app).unwrap_or_default();
    let kept = &kept;
    let width = app.tags.width.unwrap_or(f32::INFINITY);
    let mut page = Page { app, theme, kept, subjects: subjects(app), narrow: width <= NARROW, phone: width <= PHONE, layer: vec![] };
    let mut body = col().key("rules").w_full().min_w(0.0);
    body = body.child(templates(&page));
    match (&kept.rules.status, &app.tags.template) {
        (Some(group), _) => body = body.child(subhead("rules-one-of", words.one_of, theme)).child(status(&mut page, group)),
        (None, Some(open)) => body = body.child(template(&mut page, open)),
        _ => {}
    }
    body = body.child(subhead("rules-yours", words.yours, theme)).children(own(&mut page)).child(last(&mut page));
    body = body.child(page.small(words.order).key("rules-order").wrap().pt(10.0)).child(tip(&page));
    let body = body.on_layout(|app: &mut Snowkite, [_, _, width, _]| app.tags.width = Some(width)).on_unmount(leave);
    over(body, page.layer)
}
