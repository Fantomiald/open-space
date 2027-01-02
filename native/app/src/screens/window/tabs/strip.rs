//! The tabs at the top of the window (`src/command/TabStrip.tsx`): the sessions, when one window shows them all, and the
//! pages opened from the rail. Side by side, each window keeps the bar of its own sessions, and the pages have the top.

use rune::{Cursor, Cx, El, Key, KeyEvent, Tx, row, text};
use rune_kit::headless;
use snowkite_core::protocol::RailPage;
use snowkite_core::state::layout::docking::mod_of_slot;
use snowkite_core::words::t;

use super::{MAX_PAGE, PAGES, bar, carriable, closed_button, cross_button, drop_line, landing, menu, past_all, running_name, tab_ground, with_drop};
use crate::icons::tools::{mod_mark, origin_of};
use crate::screens::menus::{Item, MenuItems, context_menu};
use crate::screens::rail::page_icon;
use crate::screens::window::stack::asking;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// How high it is: the system's buttons are in it on a Mac.
pub const STRIP: f32 = 40.0;

/// Whether the tabs of the sessions are at the top of the window: one window shows them all.
pub fn in_strip(app: &Snowkite) -> bool {
    app.state.desk.tabbed() && app.state.desk.one_bar()
}

/// Whether the window of a session has the bar of its tabs, in the place of its name.
pub fn in_window(app: &Snowkite) -> bool {
    app.state.desk.tabbed() && !in_strip(app) && app.state.desk.ui().swarm_panel().is_none()
}

/// The pages open as tabs that are still there, with their names.
pub(super) fn pages(app: &Snowkite) -> Vec<(String, String)> {
    let named = |tab: &String| {
        let words = &t().common.header;
        let name = match (mod_of_slot(tab), RailPage::from(tab.as_str())) {
            (Some(id), _) => app.state.mods().iter().find(|each| each.id == id)?.name.clone(),
            (_, RailPage::Pipelines) => words.teams_tab.to_owned(),
            (_, RailPage::Automata) => words.automata_tab.to_owned(),
            (_, RailPage::Tools) => words.tools.to_owned(),
            (_, RailPage::Mods) => words.mods.to_owned(),
            (_, RailPage::Dashboards) => words.dashboards.to_owned(),
            (_, RailPage::Swarm) => t().swarm.title.to_owned(),
            _ => return None,
        };
        Some((tab.clone(), name))
    };
    app.state.desk.ui().page_tabs.iter().filter_map(named).collect()
}

/// The strip, `left` points from the edge; none while there is nothing to show in it.
pub fn strip(app: &Snowkite, left: f32, cx: &mut Cx<Snowkite>) -> Option<El> {
    let desk = &app.state.desk;
    if !desk.tabbed() || desk.ui().settings_open {
        return None;
    }
    let sessions = in_strip(app) && desk.shown().len() == 1;
    let pages = pages(app);
    if !sessions && pages.is_empty() {
        return None;
    }
    let line = row().key("tab-strip").absolute(0.0, 0.0).w_full().h(STRIP).pl(left).pr(sizes::GAP).gap(2.0).items_center().window_drag();
    if let Some(id) = app.state.opened().filter(|_| sessions) {
        let adding = asking(app).is_some() && !desk.ui().sessions_covered();
        return Some(line.child(bar(app, id, adding, cx)).children(landing(app, id, left)));
    }
    let around = (!desk.shown().is_empty()).then(|| sessions_tab(app, cx));
    let tabs = row().shrink().min_w(0.0).gap(2.0).items_center().role("tablist").label(t().focus.open_tabs.pages).children(around).children(page_tabs(app, cx));
    let tabs = tabs.children(past_all(app, PAGES).then(|| drop_line(&app.look.theme)));
    let line = line.on_layout(|app: &mut Snowkite, [_, _, width, _]: [f32; 4]| {
        app.tab_bar.rooms.insert(PAGES.to_owned(), f64::from(width));
    });
    Some(line.child(tabs).children(closed_button(app, "none").filter(|_| desk.shown().is_empty())).children(landing(app, PAGES, 0.0)))
}

/// The sessions side by side, as one tab beside those of the pages.
fn sessions_tab(app: &Snowkite, cx: &Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let shown = !app.state.desk.ui().sessions_covered();
    let (name, count) = (t().common.header.sessions_tab, app.state.desk.shown().len());
    let icon = icons::sized(icons::sessions(), sizes::ICON_SM).color(if shown { c.text } else { c.text_muted }).group_color(c.text);
    let body = row().key("page-tab-sessions").h_full().px(10.0).gap(7.0).items_center().radius(sizes::RADIUS_MD).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
    let body = body.child(icon).child(running_name("page-tab-sessions-words", name, shown, false, false, theme, cx));
    let body = body.children((count > 1).then(|| text(count.to_string()).font(sizes::CAPTION).color(c.text_muted)));
    let press = |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.show_sessions());
    tab_ground(theme, shown).child(headless::Button::new(body).label(name).on_press(press).build().role("tab").a11y_selected(shown))
}

/// The tab of each page open.
fn page_tabs(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Vec<El> {
    pages(app).iter().map(|(tab, name)| page_tab(app, tab, name, cx)).collect()
}

fn mark(app: &Snowkite, tab: &str, shown: bool) -> El {
    let c = &app.look.theme.colors;
    let ink = if shown { c.text } else { c.text_muted };
    match mod_of_slot(tab).and_then(|id| app.state.mods().iter().find(|each| each.id == id)) {
        Some(of) => mod_mark(origin_of(of), of.icon.as_str(), of.logo.as_deref(), sizes::ICON_SM, ink),
        None => icons::sized(page_icon(&RailPage::from(tab)), sizes::ICON_SM).color(ink).group_color(c.text),
    }
}

pub(super) fn page_tab(app: &Snowkite, tab: &str, name: &str, cx: &mut Cx<Snowkite>) -> El {
    let shown = app.state.desk.ui().page_shown().as_deref() == Some(tab);
    let theme = &app.look.theme;
    let c = &theme.colors;
    let key = format!("page-tab-{tab}");
    let lit = app.tab_bar.lit.as_deref() == Some(tab);
    let [pressed, closed, keys, wheel, pointed] = [(); 5].map(|()| tab.to_owned());
    let body = row().key(format!("{key}-name")).w_full().h_full().min_w(0.0).pl(10.0).pr(if shown || lit { 27.0 } else { 10.0 }).gap(7.0).items_center();
    let body = body.radius(sizes::RADIUS_MD).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
    let body = body.child(mark(app, tab, shown)).child(running_name(&format!("{key}-words"), name, shown, lit, false, theme, cx));
    let button = headless::Button::new(body).label(name.to_owned()).on_press(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.show_page_tab(&pressed)));
    let button = button.build().role("tab").a11y_selected(shown).chain_on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
        let closes = event.key == Key::Delete && event.mods == rune::Mods::default();
        if closes {
            app.act(tx, |desk| desk.close_page_tab(&keys));
        }
        closes
    });
    let button = carriable(button, tab);
    let cross = cross_button(&key, name, shown || lit, theme, move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.close_page_tab(&closed)));
    let whole = tab_ground(theme, shown).key(key.clone()).min_w(36.0).max_w(MAX_PAGE).shrink().child(button).child(cross);
    let whole = with_drop(app, whole, tab);
    let whole = whole.on_middle_press(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.close_page_tab(&wheel)));
    let whole = whole.on_hover_change(move |app: &mut Snowkite, on, _| app.tab_bar.light(&pointed, on));
    let (menu, title) = (tab.to_owned(), name.to_owned());
    context_menu(key, whole, move |app| page_menu(app, &menu, &title))
}

fn page_menu(app: &Snowkite, tab: &str, name: &str) -> MenuItems {
    let words = &t().focus.open_tabs;
    let others: Vec<String> = pages(app).into_iter().map(|(other, _)| other).filter(|other| other != tab).collect();
    let closed = tab.to_owned();
    let bar = app.state.opened().filter(|_| in_strip(app));
    let menu = menu::steps(app, tab, bar).into_iter().fold(MenuItems::new(name), MenuItems::item);
    let menu =
        menu.item(Item::new(words.close).key("page-tab-close").icon(icons::close()).on_select(move |app: &mut Snowkite, tx| app.act(tx, |desk| desk.close_page_tab(&closed))));
    if others.is_empty() {
        return menu;
    }
    menu.item(Item::new(words.close_pages).key("page-tab-close-others").icon(icons::close()).on_select(move |app: &mut Snowkite, tx| {
        app.act(tx, |desk| others.iter().for_each(|other| desk.close_page_tab(other)));
    }))
}

/// How wide the tabs of the pages are, in the bar of the sessions.
pub(super) fn pages_width(app: &Snowkite) -> f64 {
    if !in_strip(app) {
        return 0.0;
    }
    pages(app).iter().map(|(_, name)| page_width(name)).sum()
}

/// How wide the tab of a page is, with the gap after it.
pub(super) fn page_width(name: &str) -> f64 {
    (name.encode_utf16().count() as f64 * 7.0 + 58.0).min(f64::from(MAX_PAGE)) + 2.0
}
