//! The rail itself: the pages, then the mods, then the shortcuts, and its menu.

use rune::{Color, Cursor, Cx, El, ScrollSpec, Shadow, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::media::is_small;
use snowkite_core::protocol::{Preferences, RailPage};
use snowkite_core::rules::dashboards::{has_news, unread_mods};
use snowkite_core::state::desk::{AddonsPage, ToastKind, View};
use snowkite_core::state::list::list_groups::listed_count;
use snowkite_core::state::list::queue::{AttentionItem, SessionsSignal, is_paused, is_working, sessions_signal};
use snowkite_core::state::list::status::{RunReason, SessionPlace, not_hidden, state_groups, user_queue};
use snowkite_core::state::store::Connection;
use snowkite_core::state::teams::agents::seated_runs;
use snowkite_core::state::teams::runs::{RunReason as Reason, run_progress};
use snowkite_core::state::workspace::mods::mods_news;
use snowkite_core::words::t;

use super::rules::{dashboards_shown, is_page_shown, toggle_page};
use super::{WIDTH, keep, mods, shortcuts};
use crate::icons::{self, fibre::fibre};
use crate::kit::{corner_dot, digits, over::helped_beside, ring};
use crate::screens::shared::marks::{can, can_set, is_limited};
use crate::theme::{Theme, sizes};
use crate::{
    Snowkite,
    screens::menus::{Beside, Item, MenuItems, context_menu_beside, menu_beside},
};

/// A button of the rail: an icon, its name read out and shown beside it.
pub(super) struct Tab {
    pub key: String,
    pub name: String,
    pub icon: El,
    pub pressed: bool,
    pub news: bool,
    /// shown when it is pointed at, for what its name does not say
    pub help: Option<&'static str>,
    pub count: Option<El>,
}

impl Tab {
    pub fn new(key: impl Into<String>, name: impl Into<String>, icon: El, pressed: bool) -> Self {
        Self { key: key.into(), name: name.into(), icon, pressed, news: false, help: None, count: None }
    }

    pub fn build(self, theme: &Theme, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
        let c = &theme.colors;
        let ink = if self.pressed { c.text } else { c.text_muted };
        let size = sizes::HEIGHT_LARGE;
        let mut body = row().size(size, size).center().radius(sizes::RADIUS_MD).fill(if self.pressed { c.panel_selected } else { Color::TRANSPARENT });
        body = body.hover_group().hover_fill(c.panel_selected).cursor(Cursor::Pointer);
        body = body.child(icons::sized(self.icon, sizes::ICON_MD).color(ink).group_color(c.text));
        if self.news {
            let dot = corner_dot(c.permission, theme.side).key(format!("{}-news", self.key.trim_end_matches("-tab")));
            body = body.child(dot.pin(None, Some(6.0), Some(6.0), None).a11y_hidden());
        }
        body = body.children(self.count.map(|count| count.pin(None, Some(3.0), Some(2.0), None)));
        let help = self.help.map_or_else(|| self.name.clone(), str::to_owned);
        let mut button = headless::Button::new(helped_beside(ring(body.key(self.key), theme).help(help))).label(self.name).pressed(self.pressed);
        if let Some(said) = self.help {
            button = button.description(said);
        }
        let button = button.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            leave_settings(app, tx);
            press(app, tx);
        });
        button.build()
    }
}

/// The settings lie over the page: a button of the rail's groups leaves them before it does its own (the page's `onHeader`).
pub(super) fn leave_settings(app: &mut Snowkite, tx: &mut Tx) {
    if app.state.desk.ui().settings_open {
        app.act(tx, |desk| desk.open_settings(false, None, None));
    }
}

/// A ring of the colour of what is behind, so that a mark stands out from the icon it covers.
fn halo(color: Color) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color, inset: false }
}

/// A group of buttons.
pub(super) fn nav(name: &str, buttons: impl IntoIterator<Item = El>) -> El {
    col().w_full().items_center().gap(2.0).role("navigation").label(name.to_owned()).children(buttons)
}

/// What the Sessions button says of the sessions and Automatons of theirs.
struct Counts {
    waiting: usize,
    /// the sessions the list shows, a pipeline run once
    listed: usize,
    signal: Option<SessionsSignal>,
    automata: usize,
}

fn reason(reason: Reason) -> RunReason {
    match reason {
        Reason::Permission => RunReason::Permission,
        Reason::Question => RunReason::Question,
        Reason::Go => RunReason::Go,
        Reason::Blocked => RunReason::Blocked,
        Reason::Interrupted => RunReason::Interrupted,
        Reason::Answer => RunReason::Answer,
        Reason::Ko => RunReason::Ko,
        Reason::Halted => RunReason::Halted,
        Reason::Working => RunReason::Working,
        Reason::Failed => RunReason::Failed,
        Reason::Waiting => RunReason::Waiting,
        Reason::Finished => RunReason::Finished,
        Reason::Resting => RunReason::Resting,
    }
}

fn counts(app: &Snowkite) -> Counts {
    let (sessions, seen) = (app.state.sessions(), app.state.store.seen());
    let shown = || sessions.iter().filter(|session| not_hidden(session));
    let queue: Vec<AttentionItem> = user_queue(shown(), &app.state.teams.pipelines().runs, seen, |run| reason(run_progress(run, sessions, seen).reason));
    let active: Vec<_> = state_groups(shown(), seen, SessionPlace::Active).into_iter().flatten().collect();
    let automata = state_groups(shown(), seen, SessionPlace::Automata).iter().map(Vec::len).sum::<usize>() + seated_runs(app.state.teams.automata()).len();
    let sections = app.state.store.preferences().and_then(|preferences| preferences.list_sections.as_ref());
    let listed = listed_count(sessions.iter(), &app.state.teams.pipelines().runs, seen, sections, |run| reason(run_progress(run, sessions, seen).reason));
    Counts { waiting: queue.len(), listed, signal: sessions_signal(&queue, active.iter().any(|session| is_working(session) && !is_paused(session))), automata }
}

fn badge(count: usize, hot: bool, signal: Option<SessionsSignal>, pressed: bool, theme: &Theme) -> Option<El> {
    if count == 0 {
        return None;
    }
    let c = &theme.colors;
    let (fill, ink) = match signal {
        _ if hot => (c.accent, c.accent_text),
        Some(SessionsSignal::Ask) => (c.permission, c.accent_text),
        Some(SessionsSignal::Error) => (c.error, c.accent_text),
        Some(SessionsSignal::Finished) => (c.reply, c.accent_text),
        Some(SessionsSignal::Working) | None => (c.text.alpha(0.14), c.text_secondary),
    };
    let said = if signal == Some(SessionsSignal::Ask) { "!".to_owned() } else { count.to_string() };
    let words = digits(text(said).font(TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD).lh(15.0))).color(ink);
    let mut badge = row().h(15.0).min_w(15.0).px(4.0).center().radius(sizes::RADIUS_SM).fill(fill).child(words);
    // the quiet one is seen through: the icon it covers is not
    badge = row().radius(sizes::RADIUS_SM).fill(theme.side).child(badge).box_shadow(halo(if pressed { c.panel_selected } else { theme.side }));
    if signal == Some(SessionsSignal::Working) {
        let work = c.working;
        let stops = [(0.0, work.alpha(0.0)), (0.6, work.alpha(0.0)), (0.74, work.alpha(0.4)), (0.86, work.mix(Color::WHITE, 0.4)), (0.94, work.alpha(0.0)), (1.0, work.alpha(0.0))];
        let light = fibre(&stops, 1.0, sizes::RADIUS_SM + 2.0, 2.4);
        badge = badge.child(row().pin(Some(-2.0), Some(-2.0), Some(-2.0), Some(-2.0)).child(light));
    }
    Some(badge.a11y_hidden().inert())
}

/// A page of the rail and its name.
pub struct Page {
    pub page: RailPage,
    pub label: &'static str,
}

/// The pages this rail can show here, hidden or not: a linked device or a Snowkite without a mod lacks some.
pub fn rail_pages(app: &Snowkite) -> Vec<Page> {
    let (store, words) = (&app.state.store, &t().common.header);
    let all = [
        (RailPage::Swarm, t().swarm.title, true),
        (RailPage::Pipelines, words.teams_tab, true),
        (RailPage::Automata, words.automata_tab, true),
        (RailPage::Tools, words.tools, can(store, "addTool", None)),
        (RailPage::Mods, words.mods, !is_limited(store) || !store.mods().is_empty()),
        (RailPage::Dashboards, words.dashboards, dashboards_shown(store)),
    ];
    all.into_iter().filter(|(.., here)| *here).map(|(page, label, _)| Page { page, label }).collect()
}

fn hidden(app: &Snowkite) -> &[RailPage] {
    app.state.store.preferences().and_then(|preferences| preferences.rail_hidden.as_deref()).unwrap_or_default()
}

/// Hides a page of the rail or shows it again; false, said to the user, when the server is not there.
pub fn toggle_rail_page(app: &mut Snowkite, page: &RailPage, tx: &mut Tx) -> bool {
    let next = toggle_page(page, hidden(app));
    keep(app, Preferences { rail_hidden: Some(next), ..Preferences::default() }, tx)
}

/// Whether a page may be hidden here. Not in a small window, which shows them all.
pub(super) fn may_hide(app: &Snowkite) -> bool {
    can_set(&app.state.store, "railHidden") && !is_small(app.rail.width.get() as f32)
}

/// One line per page in the menu of the rail, ticked when it shows.
pub(super) fn page_items(app: &Snowkite) -> Vec<Item> {
    let line = |Page { page, label }: Page| {
        let item = Item::new(label).key(format!("rail-page-{}", page.as_str())).icon(page_icon(&page)).checked(!hidden(app).contains(&page));
        item.close_on_select(false).on_select(move |app: &mut Snowkite, tx| {
            toggle_rail_page(app, &page, tx);
        })
    };
    rail_pages(app).into_iter().map(line).collect()
}

/// The pages that are not in the rail, to open them without putting them back.
pub(super) fn hidden_items(app: &Snowkite) -> Vec<Item> {
    let away = rail_pages(app).into_iter().filter(|each| hidden(app).contains(&each.page) && !is_open(app, &each.page));
    let line = |Page { page, label }: Page| {
        Item::new(label).key(format!("rail-open-{}", page.as_str())).icon(page_icon(&page)).on_select(move |app: &mut Snowkite, tx| {
            leave_settings(app, tx);
            open(app, &page, tx);
        })
    };
    away.map(line).collect()
}

/// The menu of the rail, under its pages: what it does not show, and what to add to it.
fn more(app: &Snowkite) -> Option<El> {
    if is_small(app.rail.width.get() as f32) || shortcuts::menu(app).entries.is_empty() {
        return None;
    }
    let c = &app.look.theme.colors;
    let size = sizes::HEIGHT_LARGE;
    let name = t().mods.rail_more;
    let body = row().key("rail-more").size(size, size).center().radius(sizes::RADIUS_MD).hover_group().hover_fill(c.panel_selected).cursor(Cursor::Pointer);
    let body = body.child(icons::sized(icons::more(), sizes::ICON_MD).color(c.text_muted).group_color(c.text));
    let button = headless::Button::new(helped_beside(ring(body, &app.look.theme).help(name))).label(name).on_press(|_: &mut Snowkite, _: &mut Tx| {}).build();
    Some(menu_beside("rail-more-of", "rail-more", button, shortcuts::menu))
}

pub fn page_icon(page: &RailPage) -> El {
    match page {
        RailPage::Pipelines => icons::pipeline(),
        RailPage::Automata => icons::automaton(),
        RailPage::Tools => icons::tools(),
        RailPage::Mods => icons::mods(),
        RailPage::Swarm => icons::swarm(),
        _ => icons::dashboard(),
    }
}

fn key_of(page: &RailPage) -> String {
    // the name its button always had
    format!("rail-{}", if *page == RailPage::Automata { "automations" } else { page.as_str() })
}

fn open(app: &mut Snowkite, page: &RailPage, tx: &mut Tx) {
    app.act(tx, |desk| match page {
        RailPage::Pipelines => desk.open_teams(true, None),
        RailPage::Automata => desk.open_automata(true, None, None, false),
        RailPage::Tools => desk.open_addons(Some(AddonsPage::Tools)),
        RailPage::Mods => desk.open_addons(Some(AddonsPage::Mods)),
        RailPage::Swarm => desk.set_view(View::Swarm),
        _ => desk.set_view(View::Dashboards),
    });
}

/// Whether a page is the one open, under the settings or not.
fn is_open(app: &Snowkite, page: &RailPage) -> bool {
    let ui = app.state.desk.ui();
    match page {
        RailPage::Pipelines => ui.teams_open,
        RailPage::Automata => ui.automata_open,
        RailPage::Tools => ui.addons == Some(AddonsPage::Tools),
        RailPage::Mods => ui.addons == Some(AddonsPage::Mods),
        RailPage::Swarm => ui.view == View::Swarm,
        _ => ui.view == View::Dashboards,
    }
}

/// The menu of a page's button. `beside`: the button that takes the keyboard when this one goes.
fn hiding(page: RailPage, label: &'static str, beside: String) -> MenuItems {
    MenuItems::new(label).item(Item::new(t().mods.rail_hide).key("rail-hide").icon(icons::rail_hide()).on_select(move |app: &mut Snowkite, tx| {
        if !toggle_rail_page(app, &page, tx) {
            return;
        }
        let open = is_open(app, &page);
        let words = &t().mods;
        let said = if open { (words.rail_hidden_later)(label) } else { (words.rail_hidden)(label) };
        app.act(tx, |desk| desk.toast(ToastKind::Info, &said));
        if !open {
            tx.focus(beside.clone(), true);
        }
    }))
}

fn pages(app: &Snowkite) -> El {
    let theme = &app.look.theme;
    let words = &t().common.header;
    let ui = app.state.desk.ui();
    let Counts { waiting, listed, signal, automata } = counts(app);
    // the settings cover the page there was
    let lit = |shown: bool| shown && !ui.settings_open;
    let sessions = ui.view == View::Focus && !ui.sessions_covered();
    let mut first = Tab::new("rail-sessions", words.sessions_tab, icons::sessions(), lit(sessions));
    let count = if waiting > 0 { waiting } else { listed };
    first.count = badge(count, sessions && waiting > 0, signal.filter(|_| !sessions), first.pressed, theme);
    let mut buttons = vec![first.build(theme, |app, tx| app.act(tx, |desk| desk.set_view(View::Focus)))];

    let small = is_small(app.rail.width.get() as f32);
    let (hidden, may) = (hidden(app), can_set(&app.state.store, "railHidden"));
    let mut shown = rail_pages(app);
    shown.retain(|Page { page, .. }| is_page_shown(page, hidden, is_open(app, page), small, may));
    let keys: Vec<String> = shown.iter().map(|each| key_of(&each.page)).collect();
    for (at, Page { page, label }) in shown.into_iter().enumerate() {
        let open_now = is_open(app, &page);
        let mut tab = Tab::new(keys[at].clone(), label, page_icon(&page), lit(open_now));
        match page {
            RailPage::Automata => tab.count = badge(automata, false, (!open_now && automata > 0).then_some(SessionsSignal::Working), tab.pressed, theme),
            RailPage::Mods => {
                tab.news = mods_news(app.state.mods(), &ui.open_mods);
                tab.help = tab.news.then_some(t().mods.news);
            }
            RailPage::Dashboards => {
                let unread = unread_mods(app.state.mods().iter().map(|each| (each.id.as_str(), each.unread)));
                let dashboards = app.state.store.preferences().and_then(|preferences| preferences.dashboards.as_deref()).unwrap_or_default();
                tab.news = !open_now && dashboards.iter().any(|dashboard| has_news(dashboard, &unread));
                tab.help = tab.news.then_some(words.dashboards_news);
            }
            _ => {}
        }
        let hides = may_hide(app) && !hidden.contains(&page);
        let opens = page.clone();
        let button = tab.build(theme, move |app, tx| open(app, &opens, tx));
        let beside = keys.get(at + 1).cloned().unwrap_or_else(|| at.checked_sub(1).map_or_else(|| "rail-sessions".to_owned(), |before| keys[before].clone()));
        let key = keys[at].clone();
        buttons.push(if hides { context_menu_beside(key, button, Beside::Always, move |_| hiding(page.clone(), label, beside.clone())) } else { button });
    }
    nav(words.rooms, buttons.into_iter().chain(more(app))).pt(12.0)
}

fn home(app: &Snowkite) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let open = app.state.desk.ui().recap_open;
    let size = sizes::HEIGHT_LARGE;
    let mark = row().key("rail-recap").size(size, size).center().radius(sizes::RADIUS_MD).fill(if open { c.panel_selected } else { Color::TRANSPARENT });
    let mark = mark.hover_fill(if open { c.panel_selected } else { c.tint_1 }).cursor(Cursor::Pointer).child(icons::marks::snowkite(20.0).color(c.text));
    let name = t().common.header.recap;
    headless::Button::new(helped_beside(ring(mark, theme).help(name)))
        .label(name)
        .pressed(open)
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_recap(!open)))
        .build()
}

/// Only while something is wrong: a live connection is the normal state.
fn signal(app: &Snowkite) -> Option<El> {
    let c = &app.look.theme.colors;
    let (color, soft) = match app.state.store.connection() {
        Connection::Live => return None,
        Connection::Connecting => (c.permission, c.permission_soft),
        Connection::Stopped | Connection::Unpaired => (c.idle, c.idle_soft),
    };
    let words = t().common.header.disconnected;
    let dot = el().key("rail-signal").size(8.0, 8.0).radius(4.0).fill(color).box_shadow(Shadow { spread: 3.0, ..halo(soft) });
    Some(row().py(3.0).child(dot.role("img").label(words).help(words)))
}

fn card(key: &str, app: &Snowkite) -> El {
    let card = col().key(key.to_owned()).w_full().padding(4.0).gap(2.0).items_center().radius(sizes::RADIUS_LG);
    app.look.side(card, key)
}

/// The rail, 52 points wide and as tall as the window. `tools` (the search, the usage, the settings) are at its foot,
/// always in sight: what is above scrolls when the window is too low.
pub fn rail(app: &Snowkite, tools: Option<El>, cx: &mut Cx<Snowkite>) -> El {
    app.rail.width.set(f64::from(cx.window_width()));
    let own: Vec<El> = mods::buttons(app).into_iter().chain(shortcuts::buttons(app)).collect();
    let line = (!own.is_empty()).then(|| el().key("rail-line").w(20.0).h(1.0).my(6.0).shrink_by(0.0).fill(app.look.theme.colors.tint_3));
    let top = card("rail-top", app).min_h(0.0).shrink().scroll(ScrollSpec::default()).children(signal(app)).child(home(app)).child(pages(app)).children(line).children(own);
    let mut rail = col().w(WIDTH).h_full().pl(sizes::GAP).py(sizes::GAP).gap(sizes::GAP).child(top).child(el().grow(1.0));
    rail = rail.children(tools.map(|tools| card("rail-foot", app).child(tools)));
    if shortcuts::menu(app).entries.is_empty() { rail.key("rail-void") } else { context_menu_beside("rail-void", rail, Beside::FromKeys, shortcuts::menu) }
}
