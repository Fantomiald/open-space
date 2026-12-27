//! The shortcuts of the rail: a pipeline, an automation, a command, a saved prompt or a session, one click away.

use std::time::{SystemTime, UNIX_EPOCH};

use rune::{El, Key, KeyEvent, Mods, Tx};
use snowkite_core::protocol::{ClientMessage, Preferences, RailShortcut, SessionExtras, SessionOptions, ShortcutKind, Snippet};
use snowkite_core::rules::folders::default_folder;
use snowkite_core::rules::rail::{MAX_RAIL_SHORTCUTS, RAIL_SHORTCUT_KINDS};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::desk::{AddonsPage, ToastKind};
use snowkite_core::state::teams::agents::{MarkKind, mark_kind};
use snowkite_core::words::t;

use super::order::{List, movable};
use super::pages::{Tab, leave_settings, may_hide, nav, page_items};
use super::{keep, mods, pick};
use crate::screens::menus::{Beside, Item, MenuItems, context_menu_beside};
use crate::screens::palette::write_snippet;
use crate::screens::shared::marks::can;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The mods the menu of the rail offers: the others are in their own window.
const SHOWN_MODS: usize = 6;

pub(super) fn key_of(shortcut: &RailShortcut) -> String {
    format!("{}:{}", shortcut.kind.as_str(), shortcut.id)
}

pub(super) fn placed(app: &Snowkite) -> &[RailShortcut] {
    app.state.store.preferences().and_then(|preferences| preferences.rail_shortcuts.as_deref()).unwrap_or_default()
}

/// Whether this window may start one of this kind.
fn allowed(app: &Snowkite, kind: &ShortcutKind) -> bool {
    let message = match kind {
        ShortcutKind::Pipeline => "launchTeam",
        ShortcutKind::Trigger => "runTrigger",
        ShortcutKind::Command => "create",
        _ => return true,
    };
    can(&app.state.store, message, None)
}

/// The saved prompts, those without a name or a text too.
pub(super) fn prompts(app: &Snowkite) -> &[Snippet] {
    app.state.store.preferences().and_then(|preferences| preferences.snippets.as_deref()).unwrap_or_default()
}

/// What it is for, by its name; none when that is gone.
fn name_of(app: &Snowkite, shortcut: &RailShortcut) -> Option<String> {
    let id = &shortcut.id;
    match shortcut.kind {
        ShortcutKind::Pipeline => app.state.teams.pipelines().teams.iter().find(|team| team.id == *id).map(|team| team.input.name.clone()),
        ShortcutKind::Trigger => app.state.teams.automations().triggers.iter().find(|trigger| trigger.id == *id).map(|trigger| trigger.input.name.clone()),
        ShortcutKind::Command => Some(format!("/{id}")),
        ShortcutKind::Session => app.state.sessions().iter().find(|session| session.id == *id).map(|session| display_name(&session.name, session.title.as_deref()).to_owned()),
        ShortcutKind::Snippet => prompts(app).iter().find(|snippet| snippet.id == *id).map(|snippet| snippet.name.clone()),
        _ => None,
    }
    .filter(|name| !name.is_empty())
}

/// The shortcuts there is something behind, each with its name.
pub(super) fn shown(app: &Snowkite) -> Vec<(&RailShortcut, String)> {
    placed(app).iter().filter(|shortcut| allowed(app, &shortcut.kind)).filter_map(|shortcut| Some((shortcut, name_of(app, shortcut)?))).collect()
}

fn kind_icon(kind: &ShortcutKind) -> El {
    match kind {
        ShortcutKind::Pipeline => icons::pipeline(),
        ShortcutKind::Trigger => icons::automaton(),
        ShortcutKind::Command => icons::terminal(),
        ShortcutKind::Snippet => icons::notes(),
        _ => icons::sessions(),
    }
}

/// The icon its name calls for, as an agent's mark; else the one of its kind.
pub(super) fn icon_of(kind: &ShortcutKind, name: &str) -> El {
    match mark_kind([name]) {
        mark if *kind != ShortcutKind::Session && mark != MarkKind::Agent => icons::marks::kind_icon(&format!("{mark:?}").to_lowercase()),
        _ => kind_icon(kind),
    }
}

fn run(app: &mut Snowkite, shortcut: &RailShortcut, name: &str, alone: bool, tx: &mut Tx) {
    let id = shortcut.id.as_str();
    match shortcut.kind {
        ShortcutKind::Pipeline => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64);
            app.act(tx, |desk| desk.ask_team_launch(id, now));
        }
        ShortcutKind::Trigger => app.act(tx, |desk| {
            if desk.send(&ClientMessage::RunTrigger { id: id.to_owned(), test: None, body: None }) {
                desk.toast(ToastKind::Info, &(t().mods.shortcuts.started)(name));
            }
        }),
        ShortcutKind::Command => {
            let preferences = app.state.store.preferences().cloned().unwrap_or_default();
            let cwd = default_folder(&app.state.store.home(None).roots, &preferences.default_folder.unwrap_or_default()).to_owned();
            let extras = SessionExtras {
                model: preferences.model,
                effort: preferences.effort.filter(|effort| !effort.as_str().is_empty()),
                permission_mode: preferences.permission_mode,
                text: Some(format!("/{id}")),
                ..SessionExtras::default()
            };
            app.act(tx, |desk| {
                desk.create(SessionOptions { cwd, extras }, None);
            });
        }
        ShortcutKind::Snippet => write_snippet(app, id, tx),
        _ if alone => app.act(tx, |desk| desk.show_alone(id)),
        _ => app.show(id, tx),
    }
}

fn items(app: &Snowkite, shortcut: &RailShortcut) -> MenuItems {
    let words = &t().mods.shortcuts;
    let Some(name) = name_of(app, shortcut) else { return MenuItems::new("") };
    let session = shortcut.kind == ShortcutKind::Session;
    let (label, icon) = if session { (words.open, icons::sessions()) } else { (words.run, icons::play()) };
    let (runs, removes) = (shortcut.clone(), shortcut.clone());
    let mut menu = MenuItems::new(name.clone()).item(Item::new(label).key("shortcut-run").icon(icon).on_select(move |app: &mut Snowkite, tx| run(app, &runs, &name, false, tx)));
    if List::Shortcuts.may_change(app) {
        menu = menu.item(Item::new(t().mods.unpin).key("shortcut-unpin").icon(icons::unpin()).apart(true).on_select(move |app: &mut Snowkite, tx| {
            let left = placed(app).iter().filter(|each| **each != removes).cloned().collect();
            keep(app, Preferences { rail_shortcuts: Some(left), ..Preferences::default() }, tx);
        }));
    }
    menu
}

pub(super) fn buttons(app: &Snowkite) -> Option<El> {
    if placed(app).is_empty() {
        return None;
    }
    let words = &t().mods.shortcuts;
    let ui = app.state.desk.ui();
    let order = List::Shortcuts.shown(app);
    let mut all = shown(app);
    all.sort_by_key(|(shortcut, _)| order.iter().position(|key| *key == key_of(shortcut)));
    let buttons = all.into_iter().map(|(shortcut, name)| {
        let label = match shortcut.kind {
            ShortcutKind::Pipeline => words.labels.pipeline,
            ShortcutKind::Trigger => words.labels.trigger,
            ShortcutKind::Command => words.labels.command,
            ShortcutKind::Snippet => words.labels.snippet,
            _ => words.labels.session,
        };
        let open = shortcut.kind == ShortcutKind::Session && ui.mod_page.is_none() && app.state.desk.shown().contains(&shortcut.id);
        let id = key_of(shortcut);
        let key = format!("rail-shortcut-{id}-tab");
        let tab = Tab::new(key.clone(), label(&name), icon_of(&shortcut.kind, &name), open);
        let (plain, alone, of) = (shortcut.clone(), shortcut.clone(), shortcut.clone());
        let (named, again, keyed) = (name.clone(), name.clone(), shortcut.clone());
        let button = tab.build(&app.look.theme, move |app, tx| run(app, &plain, &named, false, tx));
        let button = button.on_press_with(Mods::SHIFT, move |app: &mut Snowkite, tx: &mut Tx| {
            leave_settings(app, tx);
            run(app, &alone, &name, true, tx);
        });
        let button = button.chain_on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            let shift = event.key == Key::Enter && event.mods.shift;
            if shift {
                leave_settings(app, tx);
                run(app, &keyed, &again, true, tx);
            }
            shift
        });
        context_menu_beside(key, movable(app, List::Shortcuts, &id, button), Beside::Always, move |app| items(app, &of))
    });
    Some(nav(words.title, buttons.collect::<Vec<_>>(), &app.look.theme))
}

/// The menu of the empty part of the rail: what may be added to it.
pub(super) fn menu(app: &Snowkite) -> MenuItems {
    let words = &t().mods.shortcuts;
    let mut menu = MenuItems::new(words.menu);
    let (pins, adds) = (List::Mods.may_change(app), List::Shortcuts.may_change(app));
    let hides = may_hide(app);
    if !pins && !adds && !hides {
        return menu;
    }
    if hides {
        menu = menu.item(Item::new(t().mods.rail_pages).key("rail-pages").icon(icons::rail()).submenu(page_items(app)));
    }
    if pins {
        let known = mods::known(app);
        let pinned = app.state.store.preferences().and_then(|preferences| preferences.rail_mods.as_deref()).unwrap_or_default();
        let free = app.state.mods().iter().filter(|each| !each.draft && !pinned.contains(&each.id)).take(if known.len() < mods::MOST { SHOWN_MODS } else { 0 });
        let mut rows: Vec<Item> = free
            .map(|each| {
                let next: Vec<String> = known.iter().chain([&each.id]).cloned().collect();
                Item::new(each.name.clone())
                    .key(format!("rail-add-mod-{}", each.id))
                    .icon(mods::mark(each, sizes::ICON_SM, app.look.theme.colors.text_muted))
                    .on_select(move |app: &mut Snowkite, tx| mods::pin(app, next.clone(), tx))
            })
            .collect();
        rows.push(
            Item::new(t().mods.dashboards.all_mods)
                .key("rail-all-mods")
                .icon(icons::mods())
                .apart(true)
                .on_select(|app: &mut Snowkite, tx| app.act(tx, |desk| desk.open_addons(Some(AddonsPage::Mods)))),
        );
        menu = menu.item(Item::new(words.add_mod).key("rail-add-mod").icon(icons::mods()).submenu(rows));
    }
    if adds {
        let add = Item::new(words.add).key("rail-add").icon(icons::plus());
        menu = menu.item(if placed(app).len() >= MAX_RAIL_SHORTCUTS {
            add.disabled(true).help((words.full)(MAX_RAIL_SHORTCUTS as f64))
        } else {
            let kinds = RAIL_SHORTCUT_KINDS.into_iter().filter(|kind| allowed(app, kind));
            add.submenu(
                kinds
                    .map(|kind| {
                        Item::new(pick::kind_name(&kind))
                            .key(format!("rail-add-{}", kind.as_str()))
                            .icon(kind_icon(&kind))
                            .on_select(move |app: &mut Snowkite, tx| pick::open(app, &kind, tx))
                    })
                    .collect(),
            )
        });
    }
    if can(&app.state.store, "createMod", None) {
        menu = menu.item(
            Item::new(t().mods.dashboards.new_mod)
                .key("rail-new-mod")
                .icon(icons::plus())
                .on_select(|app: &mut Snowkite, tx| app.act(tx, |desk| desk.open_addons(Some(AddonsPage::Mods)))),
        );
    }
    menu
}
