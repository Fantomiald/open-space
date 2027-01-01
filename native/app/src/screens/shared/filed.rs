//! The user's own sections of the Pipelines and Automations pages (`src/command/FiledSections.tsx`): the same on both,
//! each showing those that hold something on it.

use std::collections::HashSet;

use rune::{Cursor, DragPayload, El, InputBudget, Key, KeyEvent, PayloadDragOutcome, PayloadHover, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use rune_kit::headless::text_field::TextField;
use serde_json::{Value, json};
use snowkite_core::protocol::{ClientMessage, ListSection, ListSections, Preferences};
use snowkite_core::rules::js;
use snowkite_core::rules::list_sections::{MAX_SECTION_NAME, add_section, move_section, place_session, remove_section, rename_section};
use snowkite_core::state::teams::sections::{FiledGroup, filed_groups, place_of, step_section};
use snowkite_core::words::t;

use super::marks::{can_set, session_face};
use super::sure::{self, Ask};
use crate::icons::marks::MarkSize;
use crate::kit::frames::{TILES, block, tiles};
use crate::kit::{digits, icon_button, over};
use crate::screens::automations::board::small_tile;
use crate::screens::menus::{Item, MenuItems, context_menu};
use crate::theme::{Theme, sizes};
use crate::{Place, Snowkite, icons};

const FIELD: &str = "filed-name";
/// How high the band over a group is.
const HEAD: f32 = 46.0;

/// A page with the sections of the user: each keeps which are folded there.
#[derive(Clone, Copy)]
pub enum Page {
    Automations,
    Pipelines,
    Agents,
}

impl Page {
    fn folded(self) -> &'static str {
        match self {
            Page::Automations => "automationsFolded",
            Page::Pipelines => "pipelinesFolded",
            Page::Agents => "agentsFolded",
        }
    }
}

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

pub fn edits(app: &Snowkite) -> bool {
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

fn folded(app: &Snowkite, page: Page) -> Vec<String> {
    let kept = app.state.desk.kept(page.folded()).and_then(Value::as_array);
    kept.into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned)).collect()
}

fn fold(app: &mut Snowkite, page: Page, id: &str, tx: &mut Tx) {
    let mut folded = folded(app, page);
    let before = folded.len();
    folded.retain(|each| each != id);
    if folded.len() == before {
        folded.push(id.to_owned());
    }
    app.act(tx, |desk| desk.keep(page.folded(), json!(folded)));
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

/// The rows of an item's menu that file it and take it out of its section.
pub fn filing(menu: MenuItems, app: &Snowkite, id: &str) -> MenuItems {
    if !edits(app) {
        return menu;
    }
    let current = sections(app);
    let place = place_of(&current, id);
    let choice = |section: &ListSection| {
        let (id, to) = (id.to_owned(), section.id.clone());
        let item = Item::new(section.name.clone()).key(format!("file-{to}")).radio(place == Some(to.as_str()));
        item.on_select(move |app: &mut Snowkite, tx: &mut Tx| file(app, &id, Some(&to), tx))
    };
    let mut choices: Vec<Item> = current.sections.iter().map(choice).collect();
    let (id, out) = (id.to_owned(), id.to_owned());
    let new = Item::new(t().session.list.new_section).key("file-new").icon(icons::plus()).apart(true);
    choices.push(new.on_select(move |app: &mut Snowkite, tx: &mut Tx| add_new(app, Some(&id), tx)));
    let menu = menu.item(Item::new(t().session.detail.file_in).key("file-in").icon(icons::inbox()).submenu(choices));
    if place.is_none() {
        return menu;
    }
    menu.item(Item::new(t().automata.sections.take_out).key("file-out").icon(icons::close()).on_select(move |app: &mut Snowkite, tx: &mut Tx| file(app, &out, None, tx)))
}

/// The button that makes an empty section, beside what chooses what a page shows.
pub fn new_button(app: &Snowkite) -> Option<El> {
    let button = icon_button("filed-add", t().session.list.new_section, icons::new_folder()).on_press(|app: &mut Snowkite, tx: &mut Tx| add_new(app, None, tx));
    edits(app).then(|| button.build(&app.look.theme))
}

/// Where a row is among the others.
#[derive(Clone, Copy)]
pub struct Spot {
    /// none is over it in its list
    pub first: bool,
    /// under a head that folds it
    pub inside: bool,
}

pub type Line<'a> = &'a dyn Fn(&str, Spot) -> El;
pub type Loose<'a> = &'a dyn for<'l> Fn(&[&str], Line<'l>) -> El;

/// What a page says of its groups: the same band on the automations, the pipelines and the agents.
pub struct Groups<'a> {
    pub page: Page,
    /// of what is in no section
    pub name: &'a str,
    pub role: &'static str,
    /// how many cards are side by side, none for rows in one block
    pub cards: Option<usize>,
    /// at the right of a head, by what it holds
    pub end: &'a dyn Fn(&[&str]) -> Vec<El>,
    /// what is in no section, when the page has groups of its own for it: only as long as there is no section
    pub loose: Option<Loose<'a>>,
}

/// The band over a group: what folds it (`closed`, none for one that does not), its icon, its name, how many it holds, and
/// at its right what is said of them.
pub fn head(icon: El, name: &str, count: usize, closed: Option<bool>, end: Vec<El>, theme: &Theme) -> El {
    let c = &theme.colors;
    let chevron = closed.map(|closed| icons::sized(if closed { icons::chevron_right() } else { icons::chevron_down() }, sizes::ICON_XS).color(c.text_muted));
    let name = text(name.to_owned()).font(TextStyle { weight: sizes::MEDIUM, ..sizes::BODY }).color(c.text).truncate().shrink().a11y_hidden();
    let count = digits(text(count.to_string()).font(sizes::SMALL).color(c.text_muted).nowrap()).a11y_hidden();
    let band = row().w_full().h(HEAD).pl(12.0).pr(14.0).gap(10.0).items_center().children(chevron).child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted));
    band.child(name).child(count).child(el().grow(1.0)).child(row().shrink().min_w(0.0).gap(4.0).clip_x().children(end))
}

/// What is under a band: rows a little darker than it, after a hairline.
pub fn under(rows: Vec<El>, name: &str, role: &'static str, theme: &Theme) -> El {
    let c = &theme.colors;
    col().w_full().py(4.0).fill(c.shade_1).border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2).role(role).label(name.to_owned()).children(rows)
}

/// Cards under the sections of the user, `columns` of them side by side.
pub fn cards(app: &Snowkite, page: Page, ids: &[&str], name: &str, columns: usize, line: impl FnMut(&str) -> El) -> Vec<El> {
    let line = std::cell::RefCell::new(line);
    groups(app, ids, &|id, _| line.borrow_mut()(id), &Groups { page, name, role: "group", cards: Some(columns), end: &|_| vec![], loose: None })
}

/// Whether a page that shows `ids` has sections among them, those empty everywhere included.
pub fn sectioned(app: &Snowkite, ids: &[&str]) -> bool {
    filed_groups(ids, &sections(app), &known(app)).0.iter().any(|group| group.section.is_some())
}

fn known(app: &Snowkite) -> HashSet<&str> {
    let teams = app.state.teams.pipelines().teams.iter().map(|team| team.id.as_str());
    let triggers = app.state.teams.automations().triggers.iter().map(|trigger| trigger.id.as_str());
    let agents = app.state.teams.agents().iter().map(|agent| agent.agent.id.as_str());
    teams.chain(triggers).chain(agents).collect()
}

/// What a page shows: first what is in no section, without a band, then the sections of the user, in their order. Rows are
/// for one block, cards for a column. While something of a section is carried, the top says it can go back there.
pub fn groups(app: &Snowkite, ids: &[&str], line: Line, how: &Groups) -> Vec<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let current = sections(app);
    let (groups, apart) = filed_groups(ids, &current, &known(app));
    let shown: Vec<String> = groups.iter().filter_map(|group| group.section.map(|section| section.id.clone())).collect();
    let plain = how.loose.filter(|_| shown.is_empty());
    let folded = folded(app, how.page);
    let carries = edits(app) && !current.sections.is_empty();
    let drawn = |id: &str, spot| if carries { carried(line(id, spot), app, Carried::Item(id.to_owned())) } else { line(id, spot) };
    let laid = |ids: &[&str], inside: bool| -> Vec<El> { ids.iter().enumerate().map(|(at, id)| drawn(id, Spot { first: at == 0, inside })).collect() };
    let leaves = matches!(&app.filed.carried, Some(Carried::Item(id)) if place_of(&current, id).is_some());
    let apart = apart.into_iter().filter(|group| matches!(app.filed.carried, Some(Carried::Item(_))) && (leaves || group.section.is_some()));
    let (named, loose): (Vec<FiledGroup>, Vec<FiledGroup>) = groups.into_iter().chain(apart).partition(|group| group.section.is_some());
    let framed = |band: El| if how.cards.is_some() { block(theme).child(band) } else { band };
    let group = |(at, FiledGroup { section, items }): (usize, FiledGroup)| {
        let body = col().key(format!("filed-{}", section.map_or("none", |section| &section.id))).w_full();
        let body = if how.cards.is_some() { body.gap(TILES) } else { body };
        let body = if at > 0 && how.cards.is_none() { body.border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2) } else { body };
        let Some(section) = section else {
            let out = || row().w_full().h(HEAD).items_center().justify_center().child(text(t().automata.sections.take_out).font(sizes::SMALL).color(c.text_secondary));
            let edge = || el().key("filed-out").absolute(0.0, 0.0).w_full().h_full().radius(sizes::RADIUS_LG).border(1.0, c.accent).inert();
            let body = match (how.cards, plain) {
                _ if items.is_empty() => body.child(out()),
                (Some(columns), _) => body.child(tiles(laid(&items, false), columns).role(how.role).label(how.name.to_owned())),
                (None, Some(loose)) => body.child(loose(&items, &drawn)),
                (None, None) => body.child(col().w_full().role(how.role).label(how.name.to_owned()).children(laid(&items, false))),
            };
            return target(body.children(leaves.then(edge)), app, None);
        };
        let closed = folded.contains(&section.id);
        let band = match app.filed.naming.as_ref() == Some(&section.id) {
            true => row().w_full().h(HEAD).px(8.0).items_center().child(field(app)),
            false => handled(app, how.page, head(icons::inbox(), &section.name, items.len(), Some(closed), (how.end)(&items), theme), section, items.len(), closed, &shown),
        };
        let none = || row().w_full().pl(34.0).py(6.0).child(text(t().session.list.empty_section).font(sizes::SMALL).color(c.text_faint));
        let held = (!closed).then(|| match how.cards {
            _ if items.is_empty() && how.cards.is_some() => none(),
            Some(columns) => tiles(laid(&items, true), columns).role(how.role).label(section.name.clone()),
            None if items.is_empty() => under(vec![none()], &section.name, how.role, theme),
            None => under(laid(&items, true), &section.name, how.role, theme),
        });
        target(body.child(framed(band)).children(held), app, Some(section.id.clone()))
    };
    loose.into_iter().chain(named).enumerate().map(group).collect()
}

/// The head of a section, which folds it and is carried, renamed and moved.
fn handled(app: &Snowkite, page: Page, head: El, section: &ListSection, count: usize, closed: bool, shown: &[String]) -> El {
    let c = &app.look.theme.colors;
    let words = &t().session.list;
    let key = format!("filed-title-{}", section.id);
    let head = head.key(key.clone()).cursor(Cursor::Pointer).hover_fill(c.tint_1).focus_ring(2.0, -2.0, c.focus);
    let id = section.id.clone();
    let head = headless::Button::new(head).label(format!("{}, {count}", section.name)).on_press(move |app: &mut Snowkite, tx: &mut Tx| fold(app, page, &id, tx)).build();
    let head = head.expanded(!closed);
    if !edits(app) {
        return head.help((words.collapse)(&section.name));
    }
    let named = section.clone();
    let head = head.help(words.section_title).on_double_press(move |app: &mut Snowkite, tx: &mut Tx| rename(app, &named.id, &named.name, tx));
    let head = carried(head, app, Carried::Section(section.id.clone()));
    let (section, shown) = (section.clone(), shown.to_vec());
    context_menu(key, head, move |_| section_menu(&section, &shown))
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

/// What follows the pointer: the picture and the name of what it carries.
fn label(app: &Snowkite, what: &Carried) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let icon = |icon: El| icons::sized(icon, sizes::ICON_SM).color(c.text_secondary);
    let teams = &app.state.teams;
    let found = match what {
        Carried::Section(id) => sections(app).sections.into_iter().find(|one| one.id == *id).map(|one| (icon(icons::inbox()), one.name)),
        Carried::Item(id) => {
            let trigger = teams.automations().triggers.iter().find(|one| one.id == *id).map(|one| (small_tile(app, one), one.input.name.clone()));
            let team = || teams.pipelines().teams.iter().find(|one| one.id == *id).map(|one| (icon(icons::pipeline()), one.input.name.clone()));
            let agent = || {
                let one = &teams.agents().iter().find(|one| one.agent.id == *id)?.agent;
                Some((session_face("filed-held-face", &one.name, &[&one.role], MarkSize::Sm, false, None, theme), one.name.clone()))
            };
            trigger.or_else(team).or_else(agent)
        }
    };
    let (picture, name) = found.unwrap_or_else(|| (el(), String::new()));
    let name = text(name).font(TextStyle { weight: sizes::MEDIUM, ..sizes::BODY }).color(c.text).truncate().shrink();
    let ground = row().h(36.0).max_w(260.0).pl(8.0).pr(12.0).gap(8.0).items_center().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, c.line);
    over::floats(ground, theme).child(picture).child(name)
}

/// A button over the whole of a card: pressed first, it is what carries the card.
pub fn cover(app: &Snowkite, button: El, id: &str) -> El {
    if edits(app) && !sections(app).sections.is_empty() { carried(button, app, Carried::Item(id.to_owned())) } else { button }
}

/// What the pointer can carry to a section.
fn carried(line: El, app: &Snowkite, what: Carried) -> El {
    let line = if app.filed.carried.as_ref() == Some(&what) { line.opacity(0.35) } else { line };
    let (start, held) = (what.clone(), what.clone());
    line.drag_payload(what)
        .drag_preview(move |app: &Snowkite| label(app, &held))
        .drag_preview_opacity(1.0)
        .drag_ghost_offset(12.0, 12.0)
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
