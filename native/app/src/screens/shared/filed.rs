//! The user's own sections of the Pipelines and Automations pages (`src/command/FiledSections.tsx`): the same on both,
//! each showing those that hold something on it.

use std::collections::HashSet;

use rune::{Cursor, DragPayload, El, InputBudget, Key, KeyEvent, PayloadDragOutcome, PayloadHover, TextEdit, Tx, col, el, row, text};
use rune_kit::headless;
use rune_kit::headless::text_field::TextField;
use serde_json::{Value, json};
use snowkite_core::protocol::{ClientMessage, ListSection, ListSections, Preferences};
use snowkite_core::rules::js;
use snowkite_core::rules::list_sections::{MAX_SECTION_NAME, add_section, move_section, place_session, remove_section, rename_section};
use snowkite_core::state::teams::sections::{FiledGroup, filed_groups, first_filed, place_of, step_section};
use snowkite_core::words::t;

use super::marks::can_set;
use super::sure::{self, Ask};
use crate::kit::digits;
use crate::screens::menus::{Item, MenuItems, context_menu};
use crate::theme::sizes;
use crate::{Place, Snowkite, icons};

const FOLDED: &str = "automationsFolded";
const FIELD: &str = "filed-name";

/// What the pointer carries: a pipeline or an automation, or a section.
#[derive(Debug, Clone, PartialEq)]
enum Carried {
    Item(String),
    Section(String),
}

#[derive(Default)]
pub struct Filed {
    carried: Option<Carried>,
    /// the section under what is carried, "" for none
    over: Option<String>,
    /// the section whose name is being written
    naming: Option<String>,
    edit: TextEdit,
}

impl Place for Filed {}

fn sections(app: &Snowkite) -> ListSections {
    app.state.store.preferences().and_then(|preferences| preferences.automation_sections.clone()).unwrap_or_default()
}

fn edits(app: &Snowkite) -> bool {
    can_set(&app.state.store, "automationSections")
}

/// Asks for the sections to become `next`: false when it could not be sent, which was said.
fn save(app: &mut Snowkite, next: ListSections, tx: &mut Tx) -> bool {
    if next == sections(app) {
        return true;
    }
    let preferences = Preferences { automation_sections: Some(next), ..Preferences::default() };
    app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences: Box::new(preferences) }))
}

fn file(app: &mut Snowkite, id: &str, section: Option<&str>, tx: &mut Tx) {
    let next = place_session(&sections(app), id, section);
    save(app, next, tx);
}

/// Makes a section, with `id` in it, and asks for its name.
fn add_new(app: &mut Snowkite, id: Option<&str>, tx: &mut Tx) {
    let (current, section, name) = (sections(app), js::random_id(16), t().session.list.new_section);
    let next = add_section(&current, &section, name);
    let filed = id.map_or_else(|| next.clone(), |id| place_session(&next, id, Some(&section)));
    if next != current && save(app, filed, tx) {
        rename(app, &section, name, tx);
    }
}

fn rename(app: &mut Snowkite, id: &str, name: &str, tx: &mut Tx) {
    app.filed.naming = Some(id.to_owned());
    app.filed.edit = TextEdit::new(name);
    tx.focus_when_shown(FIELD, true);
}

fn keep_name(app: &mut Snowkite, tx: &mut Tx) {
    let Some(id) = app.filed.naming.clone() else { return };
    let next = rename_section(&sections(app), &id, &app.filed.edit.text);
    if save(app, next, tx) {
        app.filed.naming = None;
    }
}

fn folded(app: &Snowkite) -> Vec<String> {
    let kept = app.state.desk.kept(FOLDED).and_then(Value::as_array);
    kept.into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned)).collect()
}

fn fold(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let mut folded = folded(app);
    let before = folded.len();
    folded.retain(|each| each != id);
    if folded.len() == before {
        folded.push(id.to_owned());
    }
    app.act(tx, |desk| desk.keep(FOLDED, json!(folded)));
}

/// The one a page shows first, its sections being in their order.
pub fn first(app: &Snowkite, ids: &[&str]) -> Option<String> {
    first_filed(ids, &sections(app)).map(str::to_owned)
}

/// The row that makes an empty section, in the menu of a page.
pub fn new_item(app: &Snowkite) -> Option<Item> {
    let item = Item::new(t().session.list.new_section).key("filed-new").icon(icons::new_folder());
    edits(app).then(|| item.on_select(|app: &mut Snowkite, tx: &mut Tx| add_new(app, None, tx)))
}

/// The list itself, whose menu makes a section where there is no row.
pub fn area(app: &Snowkite, key: &str, list: El, name: &'static str) -> El {
    if !edits(app) {
        return list;
    }
    context_menu(key, list, move |app| new_item(app).into_iter().fold(MenuItems::new(name), MenuItems::item))
}

/// The row of an item's menu that files it.
pub fn menu_item(app: &Snowkite, id: &str) -> Option<Item> {
    if !edits(app) {
        return None;
    }
    let current = sections(app);
    let place = place_of(&current, id);
    let choice = |name: &str, key: String, section: Option<String>| {
        let (id, on) = (id.to_owned(), place == section.as_deref());
        Item::new(name).key(key).radio(on).on_select(move |app: &mut Snowkite, tx: &mut Tx| file(app, &id, section.as_deref(), tx))
    };
    let mut choices = vec![choice(t().automata.sections.unsorted, "file-unsorted".to_owned(), None)];
    choices.extend(current.sections.iter().map(|section| choice(&section.name, format!("file-{}", section.id), Some(section.id.clone()))));
    let id = id.to_owned();
    let new = Item::new(t().session.list.new_section).key("file-new").icon(icons::plus()).apart(true);
    choices.push(new.on_select(move |app: &mut Snowkite, tx: &mut Tx| add_new(app, Some(&id), tx)));
    Some(Item::new(t().session.detail.file_in).key("file-in").icon(icons::inbox()).submenu(choices))
}

/// The rows of a page under the titles of their sections; as they are when there is none. `name`: of the rows in no
/// section; `role`: of the rows of a section.
pub fn draw(app: &Snowkite, ids: &[&str], name: &str, role: &'static str, mut line: impl FnMut(&str) -> El) -> Vec<El> {
    let current = sections(app);
    let teams = app.state.teams.pipelines().teams.iter().map(|team| team.id.as_str());
    let known: HashSet<&str> = teams.chain(app.state.teams.automations().triggers.iter().map(|trigger| trigger.id.as_str())).collect();
    let (groups, apart) = filed_groups(ids, &current, &known);
    let shown: Vec<String> = groups.iter().filter_map(|group| group.section.map(|section| section.id.clone())).collect();
    let folded = folded(app);
    let carries = edits(app) && !current.sections.is_empty();
    let apart = apart.into_iter().filter(|_| matches!(app.filed.carried, Some(Carried::Item(_))));
    let mut drawn = vec![];
    for (at, group) in groups.into_iter().chain(apart).enumerate() {
        let closed = group.section.is_some_and(|section| folded.contains(&section.id));
        let bare = group.section.is_none() && !group.items.is_empty();
        let label = group.section.map_or(t().automata.sections.unsorted, |section| &section.name);
        let mut body = col().key(format!("filed-{}", group.section.map_or("none", |section| &section.id))).w_full().gap(2.0);
        if !bare {
            body = body.child(title(app, &group, label, closed, at == 0, &shown));
        }
        if !closed {
            let rows: Vec<El> = group.items.iter().map(|id| if carries { carried(line(id), app, Carried::Item((*id).to_owned())) } else { line(id) }).collect();
            let empty = rows.is_empty().then(|| {
                let words = text(t().session.list.empty_section).font(sizes::SMALL).color(app.look.theme.colors.text_faint);
                row().w_full().pl(28.0).py(4.0).child(words)
            });
            body = body.child(col().w_full().gap(2.0).role(role).label(if bare { name } else { label }).children(rows).children(empty));
        }
        drawn.push(target(body, app, group.section.map(|section| section.id.clone())));
    }
    drawn
}

fn title(app: &Snowkite, group: &FiledGroup, label: &str, closed: bool, first: bool, shown: &[String]) -> El {
    let c = &app.look.theme.colors;
    let words = &t().session.list;
    let top = if first { 0.0 } else { 6.0 };
    let name = text(label.to_owned()).font(sizes::LABEL).color(c.text_muted).truncate().shrink().min_w(0.0);
    let head = row().w_full().h(sizes::HEIGHT).px(10.0).gap(6.0).items_center().radius(sizes::RADIUS_MD);
    let Some(section) = group.section else { return col().w_full().pt(top).child(head.child(name)) };
    if app.filed.naming.as_ref() == Some(&section.id) {
        return col().w_full().pt(top).child(field(app));
    }
    let chevron = if closed { icons::chevron_right() } else { icons::chevron_down() };
    let count = group.items.len().to_string();
    let key = format!("filed-title-{}", section.id);
    let head = head
        .key(key.clone())
        .cursor(Cursor::Pointer)
        .hover_fill(c.tint_1)
        .focus_ring(2.0, -2.0, c.focus)
        .child(icons::sized(chevron, sizes::ICON_XS).color(c.text_muted))
        .child(name.a11y_hidden())
        .child(digits(text(count.clone()).font(sizes::LABEL)).color(c.text_muted).a11y_hidden());
    let id = section.id.clone();
    let head = headless::Button::new(head).label(format!("{label}, {count}")).on_press(move |app: &mut Snowkite, tx: &mut Tx| fold(app, &id, tx)).build();
    let head = head.expanded(!closed);
    if !edits(app) {
        return col().w_full().pt(top).child(head.help((words.collapse)(label)));
    }
    let named = section.clone();
    let head = head.help(words.section_title).on_double_press(move |app: &mut Snowkite, tx: &mut Tx| rename(app, &named.id, &named.name, tx));
    let head = carried(head, app, Carried::Section(section.id.clone()));
    let (section, shown) = (section.clone(), shown.to_vec());
    col().w_full().pt(top).child(context_menu(key, head, move |_| section_menu(&section, &shown)))
}

fn section_menu(section: &ListSection, shown: &[String]) -> MenuItems {
    let words = &t().session.list;
    let named = section.clone();
    let mut menu = MenuItems::new(section.name.clone()).item(
        Item::new(words.rename_section).key("section-rename").icon(icons::pencil()).on_select(move |app: &mut Snowkite, tx: &mut Tx| rename(app, &named.id, &named.name, tx)),
    );
    if shown.len() > 1 {
        let step = |name: &str, key: &str, icon: El, by: isize, end: Option<&String>| {
            let (id, shown) = (section.id.clone(), shown.to_vec());
            Item::new(name).key(key).icon(icon).disabled(end == Some(&section.id)).on_select(move |app: &mut Snowkite, tx: &mut Tx| {
                let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
                let next = step_section(&sections(app), &shown, &id, by);
                save(app, next, tx);
            })
        };
        menu = menu.item(step(words.section_up, "section-up", icons::chevron_up(), -1, shown.first()));
        menu = menu.item(step(words.section_down, "section-down", icons::chevron_down(), 1, shown.last()));
    }
    let id = section.id.clone();
    let asks = &t().common.sure;
    let ask = Ask::new((asks.delete)(&section.name), asks.delete_yes).said(t().automata.sections.remove_title);
    menu.item(sure::row("section-remove", words.remove_section, ask, move |app: &mut Snowkite, tx: &mut Tx| {
        let next = remove_section(&sections(app), &id);
        save(app, next, tx);
    }))
}

fn field(app: &Snowkite) -> El {
    let c = &app.look.theme.colors;
    let field = TextField::input(&app.filed.edit, sizes::SMALL)
        .key(FIELD)
        .label(t().session.list.section_name)
        .on_edit(|app: &mut Snowkite| &mut app.filed.edit)
        .on_submit(keep_name)
        .on_blur(keep_name)
        .on_key(|app: &mut Snowkite, event: &KeyEvent, _: &mut Tx| {
            let gives_up = event.key == Key::Escape;
            if gives_up {
                app.filed.naming = None;
            }
            gives_up
        });
    let input = field.build().color(c.text).no_focus_ring().select_all_on_focus(true).input_budget(InputBudget::utf16_user(MAX_SECTION_NAME)).spellcheck(false);
    row().w_full().h(sizes::HEIGHT).px(10.0).items_center().radius(sizes::RADIUS_SM).fill(c.field).border(1.0, c.line).child(input.grow(1.0).min_w(0.0))
}

/// What the pointer can carry to a section.
fn carried(line: El, app: &Snowkite, what: Carried) -> El {
    let line = if app.filed.carried.as_ref() == Some(&what) { line.opacity(0.35) } else { line };
    let start = what.clone();
    line.drag_payload(what)
        .on_payload_drag_start(move |app: &mut Snowkite, _, _: &mut Tx| app.filed.carried = Some(start.clone()))
        .on_payload_drag_end(|app: &mut Snowkite, _: PayloadDragOutcome, _: &mut Tx| (app.filed.carried, app.filed.over) = (None, None))
}

/// A group takes what is dropped on any part of it.
fn target(group: El, app: &Snowkite, section: Option<String>) -> El {
    let c = &app.look.theme.colors;
    let place = section.clone().unwrap_or_default();
    let over = app.filed.over.as_ref() == Some(&place);
    let group = match &app.filed.carried {
        Some(Carried::Item(_)) if over => group.radius(sizes::RADIUS_MD).fill(c.accent_soft),
        Some(Carried::Section(_)) if over => group.child(el().absolute(0.0, 0.0).w_full().h(2.0).fill(c.accent).inert()),
        _ => group,
    };
    let titled = section.is_some();
    group
        .accepts_payload(move |_: &Snowkite, payload: &DragPayload| match payload.downcast_ref::<Carried>() {
            Some(Carried::Item(_)) => true,
            Some(Carried::Section(_)) => titled,
            None => false,
        })
        .on_payload_hover(move |app: &mut Snowkite, hover: &PayloadHover, _: &mut Tx| {
            if hover.over() {
                app.filed.over = Some(place.clone());
            } else if app.filed.over.as_ref() == Some(&place) {
                app.filed.over = None;
            }
        })
        .on_payload_drop(move |app: &mut Snowkite, payload: &DragPayload, _, tx: &mut Tx| match payload.downcast_ref::<Carried>() {
            Some(Carried::Item(id)) => file(app, id, section.as_deref(), tx),
            Some(Carried::Section(id)) => {
                let next = move_section(&sections(app), id, section.as_deref());
                save(app, next, tx);
            }
            None => {}
        })
}
