//! The menus of the list: a session's, a section's, the list's own, and how it is sorted.

use std::rc::Rc;

use rune::{El, Tx};
use serde_json::{Value, json};
use snowkite_core::rules::list_sections::{remove_section, shift_section};
use snowkite_core::state::list::list_groups::ListSort;
use snowkite_core::words::t;

use super::lines::{hidden, hides, section_sorts, sections};
use super::naming::{self, Named};
use super::{actions, agents_shown, keep, new_section, new_session, new_session_in, rest_all, send_sections, session, sort};
use crate::screens::first_steps;
use crate::screens::menus::{Item, MenuItems, list_menu_items};
use crate::screens::pipelines::room;
use crate::screens::shared::marks::can_set;
use crate::screens::shared::sure::{self, Ask};
use crate::{Snowkite, icons};

/// Everything a session can be asked; for a run, what the whole of it can.
pub fn session_menu(app: &Snowkite, id: &str) -> MenuItems {
    session_menu_with(app, id, |_, _| ())
}

/// The same, with what is done before its name is asked for in the list.
pub fn session_menu_with(app: &Snowkite, id: &str, before: fn(&mut Snowkite, &mut Tx)) -> MenuItems {
    let Some(team) = session(app, id).and_then(|session| session.team.as_ref()) else {
        let mut all = actions();
        if let Some(rename) = all.on_rename.take() {
            all.on_rename = Some(Rc::new(move |app: &mut Snowkite, id: &str, tx: &mut Tx| {
                before(app, tx);
                rename(app, id, tx);
            }));
        }
        return list_menu_items(app, id, &all);
    };
    let run = team.run_id.clone();
    room::list_rows(app, list_menu_items(app, id, &Default::default()), &team.run_id, move |app, tx| {
        before(app, tx);
        naming::start(app, Named::Run(run.clone()), tx);
    })
}

pub fn list_menu(app: &Snowkite) -> MenuItems {
    let words = &t().session.list;
    let menu = MenuItems::new(words.title);
    let menu = menu.item(Item::new(t().focus.new_session).key("list-new-session").icon(icons::plus()).on_select(|app: &mut Snowkite, tx: &mut Tx| new_session(app, None, tx)));
    if !can_set(&app.state.store, "listSections") {
        return menu;
    }
    menu.item(Item::new(words.new_section).key("list-new-section").icon(icons::new_folder()).on_select(new_section))
}

pub fn section_menu(app: &Snowkite, id: &str) -> MenuItems {
    let words = &t().session.list;
    let current = sections(app);
    let Some(at) = current.sections.iter().position(|section| section.id == id) else { return MenuItems::new(words.title) };
    let group = format!("section:{id}");
    let act = |label: &str, key: &str, icon: El, act: fn(&mut Snowkite, &str, &mut Tx)| {
        let id = id.to_owned();
        Item::new(label).key(format!("section-{key}")).icon(icon).on_select(move |app: &mut Snowkite, tx: &mut Tx| act(app, &id, tx))
    };
    let edits = can_set(&app.state.store, "listSections");
    let mut menu = MenuItems::new(current.sections[at].name.clone());
    menu = menu.item(act(words.new_here, "new", icons::plus(), |app, id, tx| new_session_in(app, &format!("section:{id}"), id, tx)));
    if edits {
        menu = menu.item(act(words.rename_section, "rename", icons::pencil(), |app, id, tx| app.act(tx, |desk| desk.name_section(Some(id)))));
    }
    menu = menu.item(Item::new(words.sort_by).key("section-sort").icon(icons::sort()).submenu(section_sort_items(app, id)));
    if edits && current.sections.len() > 1 {
        menu = menu.item(act(words.section_up, "up", icons::chevron_up(), |app, id, tx| shift(app, id, -1, tx)).disabled(at == 0));
        menu = menu.item(act(words.section_down, "down", icons::chevron_down(), |app, id, tx| shift(app, id, 1, tx)).disabled(at + 1 == current.sections.len()));
    }
    let count = app.sessions.line(&group).map_or(0, |line| if let super::Kind::Title { count, .. } = line.kind { count } else { 0 });
    let rest = act(words.rest_all, "rest", icons::rest(), |app, id, tx| rest_all(app, &format!("section:{id}"), tx));
    menu = menu.item(rest.help(words.rest_all_title).disabled(count == 0));
    if edits {
        let gone = id.to_owned();
        let remove = {
            let asks = &t().common.sure;
            let ask = Ask::new((asks.delete)(&current.sections[at].name), asks.delete_yes).said(words.remove_section_title);
            sure::row("section-remove", words.remove_section, ask, move |app, tx| {
                let current = sections(app);
                send_sections(app, &current, remove_section(&current, &gone), tx);
            })
        };
        menu = menu.item(remove);
    }
    menu
}

fn shift(app: &mut Snowkite, id: &str, by: i8, tx: &mut Tx) {
    let current = sections(app);
    send_sections(app, &current, shift_section(&current, id, by), tx);
}

fn sorts() -> [(ListSort, &'static str, &'static str); 4] {
    let words = &t().session.list.sorts;
    [(ListSort::State, "state", words.state), (ListSort::Tag, "tag", words.tag), (ListSort::Name, "name", words.name), (ListSort::Created, "created", words.created)]
}

pub fn sort_label(sort: ListSort) -> &'static str {
    sorts().into_iter().find(|(each, ..)| *each == sort).map_or("", |(.., label)| label)
}

fn section_sort_items(app: &Snowkite, id: &str) -> Vec<Item> {
    let own = section_sorts(app).get(id).copied();
    let pick = |name: Option<&'static str>| {
        let id = id.to_owned();
        move |app: &mut Snowkite, tx: &mut Tx| sort_section(app, &id, name, tx)
    };
    let as_list = Item::new((t().session.list.sort_as_list)(sort_label(sort(app)))).key("section-sort-list").radio(own.is_none()).on_select(pick(None));
    let others = sorts().into_iter().map(|(each, name, label)| Item::new(label).key(format!("section-sort-{name}")).radio(own == Some(each)).on_select(pick(Some(name))));
    std::iter::once(as_list).chain(others).collect()
}

fn sort_section(app: &mut Snowkite, id: &str, name: Option<&str>, tx: &mut Tx) {
    let mut sorts = app.state.desk.kept("listSectionSorts").and_then(Value::as_object).cloned().unwrap_or_default();
    match name {
        Some(name) => sorts.insert(id.to_owned(), json!(name)),
        None => sorts.remove(id),
    };
    keep(app, "listSectionSorts", Value::Object(sorts), tx);
}

pub fn options_menu(app: &Snowkite) -> MenuItems {
    let words = &t().session.list;
    let current = sort(app);
    let mut menu = MenuItems::new(words.options).group_label(words.sort_by);
    for (sort, name, label) in sorts() {
        let pick = move |app: &mut Snowkite, tx: &mut Tx| keep(app, "listSort", json!(name), tx);
        menu = menu.item(Item::new(label).key(format!("sort-{name}")).radio(sort == current).on_select(pick));
    }
    menu = menu.group_label(words.shown);
    for (what, label) in [("tags", words.shows.tags), ("pulls", words.shows.pulls), ("time", words.shows.time)] {
        let toggle = move |app: &mut Snowkite, tx: &mut Tx| {
            let mut hidden = hidden(app);
            if hides(app, what) {
                hidden.retain(|each| each != what)
            } else {
                hidden.push(what.to_owned())
            }
            keep(app, "listHides", json!(hidden), tx);
        };
        menu = menu.item(Item::new(label).key(format!("list-shows-{what}")).many(!hides(app, what)).close_on_select(false).on_select(toggle));
    }
    let agents = agents_shown(app);
    let toggle = move |app: &mut Snowkite, tx: &mut Tx| keep(app, "listAgents", json!(!agents), tx);
    menu = menu.item(Item::new(words.show_agents).key("list-agents").many(agents).close_on_select(false).on_select(toggle));
    if can_set(&app.state.store, "listSections") {
        menu = menu.item(Item::new(words.new_section).key("list-options-section").icon(icons::plus()).apart(true).on_select(new_section));
    }
    menu.item(Item::new(t().tour.first.title).key("list-first-steps").icon(icons::plan()).on_select(first_steps::open))
}
