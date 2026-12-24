//! The tabs of a session: in its head, or over the panel beside the conversation. Its sub-agents have a button and a menu
//! in the first case, a tab and a list in the second.

use std::time::Duration;

use atrium_core::protocol::ComputerPhase;
use atrium_core::state::desk::PanelView;
use atrium_core::state::list::labels::is_running;
use atrium_core::state::thread::feed::{Subagent, SubagentStatus};
use atrium_core::state::workspace::computer::has_computer_tab;
use atrium_core::state::workspace::lanes::drives_browser;
use atrium_core::words::t;
use rune::{Align, Cursor, El, HasPopup, LoopSpec, ScrollSpec, Side, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;

use super::head::large;
use super::{Opened, Shown, open};
use crate::kit::buttons::icon_button;
use crate::kit::digits;
use crate::kit::frames::empty;
use crate::screens::shared::marks::can;
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// In a head this narrow only the tab shown has its name.
const NAMED: f32 = 832.0;
/// In a head narrower still, none has.
const ICONS: f32 = 400.0;
/// The same over a panel.
const WORK_NAMED: f32 = 480.0;
/// Long enough to cross the gap between the button and its menu without it closing.
const LEAVE: Duration = Duration::from_millis(200);

const COUNT: TextStyle = TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD);

/// The name of a view in the keys of what draws it.
pub(super) fn name_of(view: &PanelView) -> &'static str {
    match view {
        PanelView::Thread => "thread",
        PanelView::Changes => "changes",
        PanelView::Browser => "browser",
        PanelView::Computer => "computer",
        PanelView::Files => "files",
        PanelView::Pages => "pages",
        PanelView::Flow => "flow",
        PanelView::Agents => "agents",
        PanelView::Inspect(_) => "inspect",
    }
}

struct Tab {
    view: PanelView,
    name: &'static str,
    icon: El,
    count: usize,
    /// the agent is at work there
    live: bool,
    help: String,
}

impl Tab {
    fn new(view: PanelView, name: &'static str, icon: El) -> Self {
        Self { view, name, icon, count: 0, live: false, help: name.to_owned() }
    }

    fn count(self, count: usize) -> Self {
        Self { count, ..self }
    }

    fn live(self, live: bool) -> Self {
        Self { live, ..self }
    }

    fn help(self, help: impl Into<String>) -> Self {
        Self { help: help.into(), ..self }
    }
}

/// The tabs between the conversation's and the agents': only those the session has.
fn views(app: &Atrium, shown: &Shown, beside: bool) -> Vec<Tab> {
    let store = &app.state.store;
    let (feed, short) = (&t().session.feed, &t().focus.tabs);
    let named = |in_head: &'static str, over_panel: &'static str| if beside { over_panel } else { in_head };
    let session = shown.session;
    let mut tabs = vec![Tab::new(PanelView::Changes, short.changes, icons::diff()).count(shown.window.changes.0)];
    if can(store, "listFolder", None) {
        tabs.push(Tab::new(PanelView::Files, named(feed.files_tab, short.files), icons::folder()));
    }
    let machine = session.machine.as_deref();
    if machine.is_some() || store.home(None).browser_available {
        let driving = is_running(session) && store.log(shown.id).is_some_and(|log| drives_browser(log.events()));
        let tab = Tab::new(PanelView::Browser, named(feed.browser_tab, short.browser), icons::globe()).live(driving);
        // a machine without Chrome keeps the tab, which says why it is empty
        let missing = machine.and_then(|id| store.machine(id)).filter(|machine| machine.heard.is_some() && !machine.home.browser_available);
        tabs.push(match missing {
            Some(machine) => tab.help((t().focus.machine_no_chrome)(&machine.listed.name)),
            None if driving && !beside => tab.help(feed.browser_live),
            None => tab,
        });
    }
    let computers = &app.state.workspace.computers;
    if has_computer_tab(computers.support(), session) {
        let acting = computers.all().get(shown.id).is_some_and(|computer| computer.phase == ComputerPhase::Acting);
        let tab = Tab::new(PanelView::Computer, t().computer.tab, icons::mac_apps()).live(acting);
        tabs.push(if acting && !beside { tab.help(t().computer.tab_live) } else { tab });
    }
    // the app shows a page of claude.ai itself, so there is always something to do there
    tabs.push(Tab::new(PanelView::Pages, named(feed.pages_tab, short.pages), icons::pages()).count(shown.window.pages));
    if shown.run.is_some() {
        tabs.push(Tab::new(PanelView::Flow, named(feed.flow_tab, short.flow), icons::pipeline()));
    }
    tabs
}

/// How much of the tabs is written.
#[derive(Clone, Copy, PartialEq)]
enum Written {
    All,
    Chosen,
    Icons,
}

fn list(key: &str, tabs: Vec<Tab>, chosen: Option<usize>, written: Written, beside: bool, theme: &Theme, choose: impl Fn(&mut Atrium, PanelView, &mut Tx) + 'static) -> El {
    let c = &theme.colors;
    let label = if beside { t().focus.panel_tabs } else { t().session.feed.tabs };
    let mut control = headless::Segmented::new(key).label(label).selected_opt(chosen).wrap(true).as_tabs();
    let views: Vec<PanelView> = tabs.iter().map(|tab| tab.view.clone()).collect();
    for (at, tab) in tabs.into_iter().enumerate() {
        let on = chosen == Some(at);
        let named = written == Written::All || on && written == Written::Chosen;
        let ink = if on { c.text } else { c.text_muted };
        let icon = icons::sized(tab.icon, sizes::ICON_SM);
        let icon = if tab.live { row().looping(LoopSpec::opacity(1.4, 0.0, 0.4, 1.0)).child(icon.color(c.working)) } else { icon.color(ink).group_color(c.text) };
        let mut face = row().gap(6.0).items_center().child(icon);
        if named {
            face = face.child(text(tab.name).font(sizes::LABEL).color(ink).group_color(c.text));
        }
        let mut body = row().h(sizes::HEIGHT_SMALL).px(if named || beside { 8.0 } else { 6.0 }).gap(2.0).items_center().justify_center().radius(sizes::RADIUS_SM);
        body = body.hover_group().cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus).child(face);
        if tab.count > 0 && written != Written::Icons {
            body = body.child(digits(text(tab.count.to_string()).font(COUNT)).color(if beside { c.text_muted } else { c.text_faint }));
        }
        if !beside {
            body = body.min_w(26.0);
        }
        if on {
            body = body.fill(c.tint_2);
        }
        let name = name_of(&tab.view);
        control = control.item(headless::SegmentedItem::new(name, tab.name).visual(body.key(format!("{key}-{name}")).help(tab.help)));
    }
    let control = control.on_select_tx(move |app: &mut Atrium, at, _: &str, tx| choose(app, views[at].clone(), tx));
    control.container(row().padding(2.0).gap(1.0).radius(sizes::RADIUS_MD).fill(c.shade_2).w_fit()).build()
}

/// The tabs in the head, then the button of the agents.
pub(super) fn strip(app: &Atrium, shown: &Shown) -> El {
    let id = shown.id;
    let mut tabs = vec![Tab::new(PanelView::Thread, t().focus.tabs.thread, icons::message()).help(t().session.feed.conversation)];
    tabs.extend(views(app, shown, false));
    // on the thread of an agent, its button is the one lit
    let agent = shown.view == PanelView::Thread && shown.agent().is_some();
    let chosen = tabs.iter().position(|tab| tab.view == shown.view).filter(|_| !agent);
    let written = match shown.window.width {
        width if width <= ICONS => Written::Icons,
        width if width <= NAMED => Written::Chosen,
        _ => Written::All,
    };
    let session = id.to_owned();
    let strip = list(&format!("tabs-{id}"), tabs, chosen, written, false, &app.look.theme, move |app, view, tx| {
        if let Some(window) = app.session_window.window(&session) {
            window.agent = None;
        }
        super::show(app, &session, view, tx);
    });
    let mut both = row().gap(sizes::SPACE_1).items_center().child(strip);
    if !shown.agents.is_empty() {
        both = both.child(agents_menu(app, shown, &mut vec![]));
    }
    both
}

/// The tabs over the panel beside the conversation, and the cross that closes it.
pub(super) fn work(app: &Atrium, shown: &Shown, width: f32) -> El {
    let (id, theme) = (shown.id, &app.look.theme);
    let c = &theme.colors;
    let mut tabs = views(app, shown, true);
    if shown.run.is_none() {
        let working = shown.working_agents();
        let tab = Tab::new(PanelView::Agents, t().focus.tabs.agents, icons::agent());
        tabs.push(tab.count(if working > 0 { working } else { shown.agents.len() }));
    }
    let chosen = tabs.iter().position(|tab| tab.view == shown.view);
    let written = if width - 17.0 <= WORK_NAMED { Written::Chosen } else { Written::All };
    let (session, closed) = (id.to_owned(), id.to_owned());
    let list = list(&format!("work-{id}"), tabs, chosen, written, true, theme, move |app, view, tx| super::show(app, &session, view, tx));
    let cross = icon_button(format!("panel-close-{id}"), t().focus.panel_close, large(icons::close(), theme));
    let cross = cross.on_press(move |app: &mut Atrium, tx: &mut Tx| {
        super::close_panel(app, &closed, true, tx);
        super::show(app, &closed, PanelView::Thread, tx);
    });
    let bar = row().w_full().h(43.0).px(sizes::SPACE_2).gap(2.0).items_center().child(list).child(row().grow(1.0)).child(cross.build(theme));
    col().w_full().child(bar).child(el().w_full().h(1.0).fill(c.tint_2))
}

fn face(size: f32, theme: &Theme) -> El {
    let c = &theme.colors;
    el().size(size, size).center().radius(sizes::RADIUS_SM).fill(c.tint_1).a11y_hidden().child(icons::sized(icons::agent(), sizes::ICON_SM).color(c.text_muted))
}

/// A sub-agent on a line: its face, its name, its task and how it is doing.
fn agent_row(shown: &Shown, agent: &Subagent, height: f32, size: f32, help: Option<String>, theme: &Theme) -> El {
    let c = &theme.colors;
    let alone = agent.task.is_empty();
    let status = &t().session.feed.subagent_status;
    let (said, ink) = match agent.status {
        SubagentStatus::Working => (status.working, c.working),
        SubagentStatus::Done => (status.done, c.reply),
        SubagentStatus::Failed => (status.failed, c.error),
    };
    let strong = TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD).lh(18.0);
    let name = text(agent.name.clone()).key("name").font(strong).color(c.text).truncate().shrink().min_w(0.0);
    let mut body = row().key(format!("agents-{}-row-{}", shown.id, agent.agent_id)).w_full().h(height).px(sizes::SPACE_2).gap(sizes::SPACE_2).items_center();
    body = body.radius(sizes::RADIUS_SM).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus).child(face(size, theme));
    let mut said_of = row().grow(1.0).min_w(0.0).gap(sizes::SPACE_2).items_center().child(name);
    if !alone {
        said_of = said_of.child(text(agent.task.clone()).font(sizes::SMALL).color(c.text_muted).truncate().shrink_by(10.0).min_w(0.0));
    }
    let state = TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM).lh(16.5);
    body = body.child(said_of).child(row().gap(6.0).items_center().child(el().size(6.0, 6.0).radius(3.0).fill(ink)).child(text(said).font(state).color(ink)));
    body = match help {
        Some(help) => body.help(help),
        None => body.help_when_descendant_truncated("name", agent.name.clone(), None),
    };
    let (session, chosen) = (shown.id.to_owned(), agent.agent_id.clone());
    let label = if alone { format!("{}, {said}", agent.name) } else { format!("{}, {}, {said}", agent.name, agent.task) };
    let split = shown.split();
    headless::Button::new(body)
        .label(label)
        .on_press(move |app: &mut Atrium, tx: &mut Tx| {
            if let Some(window) = app.session_window.window(&session) {
                window.agent = Some(chosen.clone());
            }
            // beside, the list stays where it is and the thread changes
            if !split {
                super::show(app, &session, PanelView::Thread, tx);
            }
            open(app, &session, None, tx);
        })
        .build()
}

/// The button of the agents, with how many are at work, and in `layer` the menu it opens: when the pointer passes over
/// it, or with a press of the keyboard.
pub(super) fn agents_menu(app: &Atrium, shown: &Shown, layer: &mut Vec<El>) -> El {
    let (id, theme) = (shown.id, &app.look.theme);
    let c = &theme.colors;
    let words = &t().session.feed;
    let agent = shown.agent().filter(|_| shown.view == PanelView::Thread);
    let working = shown.working_agents();
    let state = app.session_window.opened(id).filter(|opened| matches!(opened, Opened::Agents { .. }));
    let ink = if agent.is_some() || state.is_some() { c.text } else { c.text_muted };
    let tint = |icon: El, size: f32| icons::sized(icon, size).color(ink).group_color(c.text);
    let mut body = row().key(format!("agents-{id}")).h(sizes::HEIGHT_SMALL).min_w(26.0).px(sizes::SPACE_2).gap(6.0).items_center().justify_center().radius(sizes::RADIUS_SM);
    body = body.hover_group().hover_fill(c.tint_1).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus).child(tint(icons::agent(), sizes::ICON_SM));
    if let Some(agent) = agent {
        body = body.child(text(agent.name.clone()).font(sizes::LABEL).color(ink).truncate().shrink().min_w(0.0).max_w(208.0));
    }
    if working > 0 {
        body = body.child(digits(text(working.to_string()).font(COUNT)).color(c.working));
    }
    if agent.is_some() {
        body = body.fill(c.tint_2).child(tint(icons::chevron_down(), sizes::ICON_XS));
    } else if state.is_some() {
        body = body.fill(c.tint_1);
    }
    let name = agent.map_or(words.agents, |agent| &agent.name);
    let help = (words.agents_title)(working as f64, shown.agents.len() as f64);
    let (trigger, menu) = (format!("agents-{id}-trigger"), format!("agents-{id}-menu"));
    let (pressed, under) = (id.to_owned(), trigger.clone());
    let button = headless::Button::new(body.help(help.clone())).label(name).description(help).expanded(state.is_some()).on_press(move |app: &mut Atrium, tx: &mut Tx| {
        // a mouse already opened it by passing over it
        let hovered = tx.is_hovered(&under);
        let toggled = (hovered || state.is_none()).then_some(Opened::Agents { hovered });
        open(app, &pressed, toggled, tx);
    });
    // passed over, it opens; left for something else than what it opened, it closes
    let pass = |own: &str, other: &str| {
        let (session, own, other) = (id.to_owned(), own.to_owned(), other.to_owned());
        move |app: &mut Atrium, inside: bool, tx: &mut Tx| {
            let opened = app.session_window.opened(&session);
            if inside && opened.is_none() {
                open(app, &session, Some(Opened::Agents { hovered: true }), tx);
            } else if !inside && opened == Some(Opened::Agents { hovered: true }) && !tx.is_hovered(&own) && !tx.is_hovered(&other) {
                open(app, &session, None, tx);
            }
        }
    };
    if state.is_some() {
        let ground = col().key(menu.clone()).role("menu").label(words.agents_list).min_w(272.0).max_w(416.0).max_h(384.0).padding(sizes::SPACE_1);
        let ground = theme.menu.iter().fold(ground.radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line), |ground, shadow| ground.box_shadow(*shadow));
        let rows = shown.agents.iter().map(|each| {
            let chosen = agent.is_some_and(|agent| agent.agent_id == each.agent_id);
            let line = agent_row(shown, each, sizes::HEIGHT, 18.0, None, theme).hover_fill(c.tint_2);
            if chosen { line.fill(c.tint_1) } else { line }
        });
        let closed = id.to_owned();
        let panel = ground.child(col().w_full().min_h(0.0).scroll(ScrollSpec::default()).children(rows));
        let panel = panel
            .on_hover_change(pass(&menu, &trigger))
            .hover_delays(Duration::ZERO, LEAVE)
            .anchored(trigger.clone(), Side::Bottom, Align::Start, 4.0)
            .anchored_margin(sizes::SPACE_2);
        layer.push(if state == Some(Opened::Agents { hovered: true }) {
            panel.on_escape(move |app: &mut Atrium, tx: &mut Tx| open(app, &closed, None, tx))
        } else {
            panel
                .modal(true, move |app: &mut Atrium| app.session_window.open = app.session_window.open.take().filter(|open| open.session != closed))
                .focus_return(format!("agents-{id}"))
        });
    }
    let around = row().key(trigger.clone()).padding(2.0).radius(sizes::RADIUS_MD).fill(c.shade_2);
    around.on_hover_change(pass(&trigger, &menu)).hover_delays(Duration::ZERO, LEAVE).child(button.build().has_popup(HasPopup::Menu))
}

/// The sub-agents of the session, as a panel.
pub(super) fn agents_panel(app: &Atrium, shown: &Shown) -> El {
    let theme = &app.look.theme;
    if shown.agents.is_empty() {
        let words = &t().common.empty.subagents;
        return empty(icons::agent(), words.title, Some(words.text), theme);
    }
    let rows = shown.agents.iter().map(|agent| agent_row(shown, agent, 40.0, 22.0, Some((t().focus.agents_open)(&agent.name)), theme).hover_fill(theme.colors.tint_1));
    col().w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(col().w_full().padding(6.0).children(rows))
}
