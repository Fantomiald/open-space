//! The menus of the list: a session's, a section's, the list's own, and how it is sorted.

use rune::{El, TextStyle, Tx, el, row, text};
use serde_json::json;
use snowkite_core::rules::list_sections::{remove_section, shift_section};
use snowkite_core::state::list::list_groups::ListSort;
use snowkite_core::words::t;

use super::lines::sections;
use super::naming::{self, Named};
use super::{actions, agents_shown, keep, new_section, new_session, new_session_in, rest_all, send_sections, session, sort};
use crate::screens::menus::{Item, MenuItems, list_menu_items};
use crate::screens::pipelines::room;
use crate::screens::shared::marks::can_set;
use crate::screens::shared::sure::{self, Ask};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// Everything a session can be asked; for a run, what the whole of it can.
pub fn session_menu(app: &Snowkite, id: &str) -> MenuItems {
    let Some(team) = session(app, id).and_then(|session| session.team.as_ref()) else { return list_menu_items(app, id, &actions()) };
    let run = team.run_id.clone();
    room::list_rows(app, list_menu_items(app, id, &Default::default()), &team.run_id, move |app, tx| naming::start(app, Named::Run(run.clone()), tx))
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

/// The choice made is ticked before its words, as the page does.
fn tick(on: bool) -> El {
    if on { icons::check() } else { el().size(sizes::ICON_SM, sizes::ICON_SM) }
}

pub fn options_menu(app: &Snowkite) -> MenuItems {
    let words = &t().session.list;
    let current = sort(app);
    let sorts = [
        (ListSort::State, "state", words.sorts.state),
        (ListSort::Tag, "tag", words.sorts.tag),
        (ListSort::Name, "name", words.sorts.name),
        (ListSort::Created, "created", words.sorts.created),
    ];
    // a group label of the shared menus is not seen: they draw no faint text
    let title = text(words.sort_by).font(TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD)).color(app.look.theme.colors.text_faint);
    let mut menu = MenuItems::new(words.options).custom(row().w_full().h(26.5).px(8.0).pt(2.0).items_center().child(title));
    for (sort, name, label) in sorts {
        let pick = move |app: &mut Snowkite, tx: &mut Tx| keep(app, "listSort", json!(name), tx);
        menu = menu.item(Item::new(label).key(format!("sort-{name}")).icon(tick(sort == current)).radio(sort == current).on_select(pick));
    }
    let agents = agents_shown(app);
    let toggle = move |app: &mut Snowkite, tx: &mut Tx| keep(app, "listAgents", json!(!agents), tx);
    menu = menu.separator().item(Item::new(words.show_agents).key("list-agents").icon(tick(agents)).radio(agents).on_select(toggle));
    if can_set(&app.state.store, "listSections") {
        menu = menu.item(Item::new(words.new_section).key("list-options-section").icon(icons::plus()).apart(true).on_select(new_section));
    }
    menu
}
