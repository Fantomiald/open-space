//! The rail itself: the pages, then the mods, then the shortcuts, and its menu.

use atrium_core::rules::dashboards::{has_news, unread_mods};
use atrium_core::state::desk::View;
use atrium_core::state::list::queue::{AttentionItem, SessionsSignal, is_paused, is_working, sessions_signal};
use atrium_core::state::list::status::{RunReason, SessionPlace, not_hidden, state_groups, user_queue};
use atrium_core::state::store::Connection;
use atrium_core::state::teams::agents::seated_runs;
use atrium_core::state::teams::runs::{RunReason as Reason, run_progress};
use atrium_core::words::t;
use rune::{Color, Cursor, Cx, El, ScrollSpec, Shadow, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;

use super::{mods, shortcuts};
use crate::icons::{self, fibre::fibre};
use crate::kit::{digits, over::helped_beside, ring};
use crate::screens::shared::marks::is_limited;
use crate::theme::{Theme, sizes};
use crate::{Atrium, screens::menus::context_menu};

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

    pub fn build(self, theme: &Theme, press: impl Fn(&mut Atrium, &mut Tx) + 'static) -> El {
        let c = &theme.colors;
        let ink = if self.pressed { c.text } else { c.text_muted };
        let size = sizes::HEIGHT_LARGE;
        let mut body = row().size(size, size).center().radius(sizes::RADIUS_MD).fill(if self.pressed { c.panel_selected } else { Color::TRANSPARENT });
        body = body.hover_group().hover_fill(c.panel_selected).cursor(Cursor::Pointer);
        body = body.child(icons::sized(self.icon, sizes::ICON_MD).color(ink).group_color(c.text));
        if self.news {
            let dot = el().key(format!("{}-news", self.key.trim_end_matches("-tab"))).size(7.0, 7.0).radius(3.5).fill(c.permission).box_shadow(halo(c.nav));
            body = body.child(dot.pin(None, Some(7.0), Some(7.0), None).a11y_hidden());
        }
        body = body.children(self.count.map(|count| count.pin(None, Some(3.0), Some(2.0), None)));
        let help = self.help.map_or_else(|| self.name.clone(), str::to_owned);
        let mut button = headless::Button::new(helped_beside(ring(body.key(self.key), theme).help(help))).label(self.name).pressed(self.pressed);
        if let Some(said) = self.help {
            button = button.description(said);
        }
        let button = button.on_press(move |app: &mut Atrium, tx: &mut Tx| {
            leave_settings(app, tx);
            press(app, tx);
        });
        button.build()
    }
}

/// The settings lie over the page: a button of the rail's groups leaves them before it does its own (the page's `onHeader`).
pub(super) fn leave_settings(app: &mut Atrium, tx: &mut Tx) {
    if app.state.desk.ui().settings_open {
        app.act(tx, |desk| desk.open_settings(false, None, None));
    }
}

/// A ring of the colour of what is behind, so that a mark stands out from the icon it covers.
fn halo(color: Color) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color, inset: false }
}

/// Buttons under a line.
pub(super) fn nav(name: &str, buttons: impl IntoIterator<Item = El>, theme: &Theme) -> El {
    let line = el().size(20.0, 1.0).fill(theme.colors.panel_edge).my(sizes::SPACE_2);
    col().w_full().items_center().gap(2.0).role("navigation").label(name.to_owned()).child(line).children(buttons)
}

/// What the Sessions button says of the sessions and Automatons of theirs.
struct Counts {
    waiting: usize,
    active: usize,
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

fn counts(app: &Atrium) -> Counts {
    let (sessions, seen) = (app.state.sessions(), app.state.store.seen());
    let shown = || sessions.iter().filter(|session| not_hidden(session));
    let queue: Vec<AttentionItem> = user_queue(shown(), &app.state.teams.pipelines().runs, seen, |run| reason(run_progress(run, sessions, seen).reason));
    let active: Vec<_> = state_groups(shown(), seen, SessionPlace::Active).into_iter().flatten().collect();
    let automata = state_groups(shown(), seen, SessionPlace::Automata).iter().map(Vec::len).sum::<usize>() + seated_runs(app.state.teams.automata()).len();
    Counts { waiting: queue.len(), active: active.len(), signal: sessions_signal(&queue, active.iter().any(|session| is_working(session) && !is_paused(session))), automata }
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
    badge = row().radius(sizes::RADIUS_SM).fill(c.nav).child(badge).box_shadow(halo(if pressed { c.panel_selected } else { c.nav }));
    if signal == Some(SessionsSignal::Working) {
        let work = c.working;
        let stops = [(0.0, work.alpha(0.0)), (0.6, work.alpha(0.0)), (0.74, work.alpha(0.4)), (0.86, work.mix(Color::WHITE, 0.4)), (0.94, work.alpha(0.0)), (1.0, work.alpha(0.0))];
        let light = fibre(&stops, 1.0, sizes::RADIUS_SM + 2.0, 2.4);
        badge = badge.child(row().pin(Some(-2.0), Some(-2.0), Some(-2.0), Some(-2.0)).child(light));
    }
    Some(badge.a11y_hidden().inert())
}

fn pages(app: &Atrium) -> El {
    let theme = &app.look.theme;
    let words = &t().common.header;
    let ui = app.state.desk.ui();
    let Counts { waiting, active, signal, automata } = counts(app);
    // the settings cover the page there was
    let lit = |shown: bool| shown && !ui.settings_open;
    let sessions = ui.mod_page.is_none() && ui.view == View::Focus && !ui.automata_open && !ui.teams_open && !ui.recap_open;
    let mut first = Tab::new("rail-sessions", words.sessions_tab, icons::sessions(), lit(sessions));
    let count = if waiting > 0 { waiting } else { active };
    first.count = badge(count, sessions && waiting > 0, signal.filter(|_| !sessions), first.pressed, theme);
    let mut automations = Tab::new("rail-automations", words.automata_tab, icons::automaton(), lit(ui.automata_open));
    let working = (!ui.automata_open && automata > 0).then_some(SessionsSignal::Working);
    automations.count = badge(automata, false, working, automations.pressed, theme);
    let mut buttons = vec![
        first.build(theme, |app, tx| app.act(tx, |desk| desk.set_view(View::Focus))),
        Tab::new("rail-pipelines", words.teams_tab, icons::pipeline(), lit(ui.teams_open)).build(theme, |app, tx| app.act(tx, |desk| desk.open_teams(true, None))),
        automations.build(theme, |app, tx| app.act(tx, |desk| desk.open_automata(true, None, None, false))),
    ];
    // a linked phone opens the mods the computer made: without any, no dashboards
    let mods = app.state.mods();
    if !is_limited(&app.state.store) || !mods.is_empty() {
        let shown = ui.view == View::Dashboards;
        let unread = unread_mods(mods.iter().map(|each| (each.id.as_str(), each.unread)));
        let dashboards = app.state.store.preferences().and_then(|preferences| preferences.dashboards.as_deref()).unwrap_or_default();
        let mut tab = Tab::new("rail-dashboards", words.dashboards, icons::dashboard(), lit(shown));
        tab.news = !shown && dashboards.iter().any(|dashboard| has_news(dashboard, &unread));
        tab.help = tab.news.then_some(words.dashboards_news);
        buttons.push(tab.build(theme, |app, tx| app.act(tx, |desk| desk.set_view(View::Dashboards))));
    }
    nav(words.rooms, buttons, theme)
}

fn home(app: &Atrium) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let open = app.state.desk.ui().recap_open;
    let size = sizes::HEIGHT_LARGE;
    let mark = row().key("rail-recap").size(size, size).center().radius(sizes::RADIUS_MD).fill(if open { c.panel_selected } else { Color::TRANSPARENT });
    let mark = mark.hover_fill(if open { c.panel_selected } else { c.tint_1 }).cursor(Cursor::Pointer).child(icons::marks::atrium(20.0).color(c.text));
    let name = t().common.header.recap;
    headless::Button::new(helped_beside(ring(mark, theme).help(name)))
        .label(name)
        .pressed(open)
        .on_press(move |app: &mut Atrium, tx: &mut Tx| app.act(tx, |desk| desk.open_recap(!open)))
        .build()
}

/// Only while something is wrong: a live connection is the normal state.
fn signal(app: &Atrium) -> Option<El> {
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

fn card(key: &str, theme: &Theme) -> El {
    let ground = theme.nav_fill();
    col().key(key.to_owned()).w_full().padding(5.0).gap(2.0).items_center().radius(sizes::RADIUS_LG).linear_gradient(std::f32::consts::PI, ground).border(1.0, theme.colors.border)
}

/// The rail, 56 points wide and as tall as the window. `tools` (the search, the usage, the settings) are at its foot,
/// always in sight: what is above scrolls when the window is too low.
pub fn rail(app: &Atrium, tools: Option<El>, _: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let top = card("rail-top", theme)
        .min_h(0.0)
        .shrink()
        .scroll(ScrollSpec::default())
        .children(signal(app))
        .child(home(app))
        .child(pages(app))
        .children(mods::buttons(app))
        .children(shortcuts::buttons(app));
    let mut rail = col().w(56.0).h_full().pl(sizes::GAP).py(sizes::GAP).gap(sizes::GAP).child(top).child(el().grow(1.0));
    rail = rail.children(tools.map(|tools| card("rail-tools", theme).child(tools)));
    if shortcuts::menu(app).entries.is_empty() { rail.key("rail-void") } else { context_menu("rail-void", rail, shortcuts::menu) }
}
