//! The tools of a session (what it changed, its files, its browsers, a simulator, the Mac's apps, its pages, its run)
//! and the tabs of those open, over the panel (`src/command/useToolTabs.tsx`, `SessionTabs.tsx`).

use rune::{Cursor, El, TextStyle, Tx, col, el, row, text};
use rune_kit::{Placement, headless};
use snowkite_core::protocol::{ComputerPhase, Session, TeamRun};
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::state::desk::{PanelView, TeamView};
use snowkite_core::state::list::labels::is_running;
use snowkite_core::state::thread::feed::published_pages;
use snowkite_core::state::workspace::computer::has_computer_tab;
use snowkite_core::state::workspace::lanes::{CHROME_LANE, SHARED_LANE, accounts_lanes, browser_lanes, drives_browser, testers_at_work};
use snowkite_core::words::t;

use super::head::{large, zoom};
use super::{ROOMY, Shown, find, has_simulator, run_of, tools};
use crate::kit::buttons::icon_button;
use crate::kit::digits;
use crate::screens::git;
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::pipelines::room;
use crate::screens::shared::marks::can;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// What the page counts to tell how many tabs fit: a letter, the padding of a tab, its count, its dot; then the padding
/// of the bar, the button of the others, and the gap before each control beside the tabs.
const LETTER: f32 = 6.9;
const TAB: f32 = 22.0;
const COUNT: f32 = 14.0;
const DOT: f32 = 12.0;
const BAR: f32 = 32.0;
const ADD: f32 = 32.0;
const GAP: f32 = 12.0;
/// How high a tab is.
const HEIGHT: f32 = 26.0;

/// The name of a view in the keys of what draws it.
pub(super) fn name_of(view: &PanelView) -> &'static str {
    match view {
        PanelView::Thread => "thread",
        PanelView::Changes => "changes",
        PanelView::Browser => "browser",
        PanelView::Simulator => "simulator",
        PanelView::Computer => "computer",
        PanelView::Files => "files",
        PanelView::Pages => "pages",
        PanelView::Flow => "flow",
        PanelView::Inspect(_) => "inspect",
    }
}

/// A tool of a session. Each of its browsers is one.
pub(super) struct Tool {
    /// what it is kept under while it is open
    pub key: String,
    pub view: PanelView,
    /// which of the browsers
    pub lane: Option<u64>,
    pub label: String,
    pub icon: El,
    pub count: usize,
    /// the agent is at work there
    pub live: bool,
    /// it waits for the user
    pub asks: bool,
}

impl Tool {
    fn new(view: PanelView, label: &str, icon: El) -> Self {
        Self { key: name_of(&view).to_owned(), view, lane: None, label: label.to_owned(), icon, count: 0, live: false, asks: false }
    }

    /// The run of a pipeline is always in the tabs.
    fn fixed(&self) -> bool {
        self.view == PanelView::Flow
    }

    /// Its name, how much it holds and what goes on there, for who does not see it.
    fn said(&self) -> String {
        let words = &t().focus;
        let mut said = self.label.clone();
        if self.count > 0 {
            said += &format!(", {}", self.count);
        }
        if self.asks {
            said += &format!(", {}", words.agent_asks);
        } else if self.live {
            said += &format!(", {}", words.agent_here);
        }
        said
    }

    /// About how wide its tab is.
    fn width(&self) -> f32 {
        let count = if self.count > 0 { COUNT } else { 0.0 };
        let dot = if self.live || self.asks { DOT } else { 0.0 };
        self.label.encode_utf16().count() as f32 * LETTER + count + dot + TAB
    }
}

/// The tools a session has, the one shown, and those open.
pub(super) struct Tools {
    pub all: Vec<Tool>,
    view: PanelView,
    lane: u64,
    opened: Vec<String>,
}

/// The browser of the session that is looked at.
fn chosen_lane(app: &Snowkite, id: &str) -> u64 {
    app.state.desk.ui().lanes.get(id).copied().unwrap_or(0)
}

/// What the tool of this view is kept under; none for the conversation, and for the run, which is always there.
pub(super) fn key_of(app: &Snowkite, id: &str, view: &PanelView) -> Option<String> {
    match view {
        PanelView::Thread | PanelView::Inspect(_) | PanelView::Flow => None,
        PanelView::Browser => Some(format!("browser-{}", chosen_lane(app, id))),
        view => Some(name_of(view).to_owned()),
    }
}

impl Tools {
    pub fn of(app: &Snowkite, session: &Session) -> Self {
        let (id, all, view) = (&session.id, all(app, session), super::asked_view(app, session));
        // in the room of its run, that is what is beside the conversation when nothing else is
        let view = if room_of(app, session).is_some() && !all.iter().any(|tool| tool.view == view) { PanelView::Flow } else { view };
        Self { all, view, lane: chosen_lane(app, id), opened: app.state.workspace.left_off.tools(id).to_vec() }
    }

    fn is_current(&self, tool: &Tool) -> bool {
        self.view == tool.view && tool.lane.is_none_or(|lane| lane == self.lane)
    }

    fn is_shown(&self, tool: &Tool) -> bool {
        tool.fixed() || self.is_current(tool) || self.opened.contains(&tool.key)
    }

    /// Those in the tabs with this much room, those open there is none for, and those not open. The one shown is always
    /// in the tabs.
    fn fitting(&self, room: f32) -> (Vec<&Tool>, Vec<&Tool>, Vec<&Tool>) {
        let (open, rest): (Vec<_>, Vec<_>) = self.all.iter().partition(|tool| self.is_shown(tool));
        let mut used = 0.0;
        let (mut kept, mut hidden): (Vec<_>, Vec<_>) = open.into_iter().partition(|tool| {
            used += tool.width();
            used <= room
        });
        if let Some(at) = hidden.iter().position(|tool| self.is_current(tool)) {
            let current = hidden.remove(at);
            if let Some(last) = kept.pop() {
                hidden.insert(0, last);
            }
            kept.push(current);
        }
        (kept, hidden, rest)
    }
}

/// The run whose room is what shows of this session.
fn room_of<'a>(app: &'a Snowkite, session: &Session) -> Option<&'a TeamRun> {
    run_of(app, session).filter(|run| app.state.desk.ui().team_view(&run.id) == TeamView::Salon)
}

/// The tools of a session, in their order. Its run comes first in the conversation of its group, last in its own.
pub(super) fn all(app: &Snowkite, session: &Session) -> Vec<Tool> {
    let (store, id) = (&app.state.store, &session.id);
    let (short, words) = (&t().focus.tabs, &t().session.browser);
    let machine = session.machine.as_deref();
    // its repositories are read once there is room for a panel, or when theirs opens
    if app.session_window.windows.get(id).is_some_and(|window| window.width >= ROOMY) {
        git::panel::count(app, id);
    }
    let changed = tools::changed(app, id).0;
    let mut tools = vec![Tool { count: changed, ..Tool::new(PanelView::Changes, short.changes, icons::branch()) }];
    if can(store, "listFolder", None) {
        tools.push(Tool::new(PanelView::Files, short.files, icons::folder()));
    }
    // a machine without Chrome keeps the browser, which says why it is empty
    if machine.is_some() || store.home(None).browser_available {
        let driving = is_running(session) && store.log(id).is_some_and(|log| drives_browser(log.events()));
        let mut accounts = accounts_lanes(session.untrusted, store.home(machine).browser_available);
        if !provider_can(session.provider.as_deref(), Capability::Chrome) {
            accounts.retain(|lane| *lane != CHROME_LANE);
        }
        let at_work = testers_at_work(&session.subagents);
        tools.extend(browser_lanes(&app.state.workspace.browsers.lanes_of(id), &accounts).into_iter().map(|lane| {
            let (label, icon) = match lane {
                0 => (short.browser.to_owned(), icons::globe()),
                SHARED_LANE => (t().focus.shared_browser.to_owned(), icons::crew()),
                CHROME_LANE => (words.chrome.to_owned(), icons::its_me()),
                _ => ((words.tester)(lane as f64), icons::globe()),
            };
            let live = at_work.contains(&lane) || lane == 0 && driving;
            Tool { key: format!("browser-{lane}"), lane: Some(lane), live, ..Tool::new(PanelView::Browser, &label, icon) }
        }));
    }
    if has_simulator(app, session) {
        let touched = app.state.simulators.all().get(id).is_some_and(|simulator| simulator.act.is_some());
        tools.push(Tool { live: touched, ..Tool::new(PanelView::Simulator, short.simulator, icons::phone()) });
    }
    let computers = &app.state.workspace.computers;
    let together = room_of(app, session);
    // the room leaves the apps of the Mac to the session itself
    if together.is_none() && has_computer_tab(computers.support(), session) {
        let state = computers.all().get(id).filter(|computer| computer.on);
        let asks = state.is_some_and(|computer| computer.card.is_some());
        let live = !asks && state.is_some_and(|computer| computer.phase == ComputerPhase::Acting);
        tools.push(Tool { live, asks, ..Tool::new(PanelView::Computer, t().computer.tab, icons::mac_apps()) });
    }
    let own = || app.session_window.windows.get(id).map_or_else(|| published_pages(app.state.items(id), id).len(), |window| window.pages);
    let pages = together.map_or_else(own, |run| room::page_count(app, &run.id));
    if pages > 0 {
        tools.push(Tool { count: pages, ..Tool::new(PanelView::Pages, short.pages, icons::pages()) });
    }
    if run_of(app, session).is_some() {
        tools.insert(if together.is_some() { 0 } else { tools.len() }, Tool::new(PanelView::Flow, short.flow, icons::pipeline()));
    }
    tools
}

/// Shows a tool in the panel, in a tab of its own.
pub(super) fn open(app: &mut Snowkite, id: &str, view: PanelView, lane: Option<u64>, tx: &mut Tx) {
    app.act(tx, |desk| {
        if let Some(lane) = lane {
            desk.show_lane(id, lane);
        }
        desk.set_panel(id, view.clone());
    });
    if let Some(key) = key_of(app, id, &view) {
        app.state.workspace.left_off.open_tool(id, &key);
    }
}

/// Closes the tab of a tool: the last of the others is shown in its place, and the panel closes with the last one.
fn close(app: &mut Snowkite, id: &str, key: &str, tx: &mut Tx) {
    let Some(tools) = find(app, id).map(|session| Tools::of(app, session)) else { return };
    let current = tools.all.iter().any(|tool| tool.key == key && tools.is_current(tool));
    if current {
        let next = tools.all.iter().rfind(|tool| tool.key != key && tools.is_shown(tool));
        match next.map(|tool| (tool.view.clone(), tool.lane)) {
            Some((view, lane)) => open(app, id, view, lane, tx),
            None => super::show(app, id, PanelView::Thread, tx),
        }
    }
    app.state.workspace.left_off.close_tool(id, key);
}

/// The bar over the panel, `width` wide: the way back to the conversation when the panel is in its place, the tabs, the
/// others behind a plus, then expanding it and closing it.
pub(super) fn bar(app: &Snowkite, shown: &Shown, width: f32) -> El {
    let (id, theme) = (shown.id, &app.look.theme);
    let (c, words) = (&theme.colors, &t().focus);
    let split = shown.split();
    let expands = shown.several || shown.roomy && !shown.room;
    let back = (!split).then(|| words.panel_chat.encode_utf16().count() as f32 * LETTER + 30.0);
    let beside: f32 = back.into_iter().chain([expands, split && !shown.room].into_iter().filter(|there| *there).map(|_| sizes::HEIGHT)).map(|width| width + GAP).sum();
    let room = width - BAR - ADD - beside;
    let tools = Tools::of(app, shown.session);
    let (kept, hidden, rest) = tools.fitting(room);

    let list = row().role("tablist").label(words.panel_tabs).focus_group().items_center().gap(2.0).min_w(0.0);
    let list = list.children(kept.into_iter().map(|tool| tab(shown, tool, tools.is_current(tool), theme)));
    let mut bar = row().w_full().h(39.0).pl(sizes::SPACE_3).pr(if split { sizes::SPACE_3 } else { sizes::SPACE_2 }).gap(if split { 4.0 } else { 2.0 }).items_center();
    if !split {
        let chevron = icons::sized(icons::chevron_left(), sizes::ICON_SM).color(c.text_secondary).group_color(c.text);
        let name = text(words.panel_chat).font(sizes::LABEL).color(c.text_secondary).group_color(c.text);
        let body = row().key(format!("panel-back-{id}")).h(HEIGHT).ml(-4.0).mr(6.0).pl(4.0).pr(8.0).gap(4.0).items_center().radius(sizes::RADIUS_SM);
        let body = body.hover_group().hover_fill(c.tint_2).cursor(Cursor::Pointer).focus_ring(2.0, 0.0, c.focus).child(chevron).child(name);
        let owned = id.to_owned();
        bar = bar.child(headless::Button::new(body).label(words.panel_chat).on_press(move |app: &mut Snowkite, tx: &mut Tx| close_panel(app, &owned, tx)).build());
    }
    bar = bar.child(list);
    if !hidden.is_empty() || !rest.is_empty() {
        let live = hidden.iter().chain(&rest).any(|tool| tool.live || tool.asks);
        bar = bar.child(others(id, room, live, theme));
    }
    bar = bar.child(row().grow(1.0));
    if expands {
        let zoomed = shown.several && app.state.desk.ui().zoomed.as_deref() == Some(id);
        let on = zoomed || shown.expanded();
        let icon = if on { icons::minimize() } else { icons::maximize() };
        let (owned, several) = (id.to_owned(), shown.several);
        let button = icon_button(format!("panel-expand-{id}"), if on { words.panel_reduce } else { words.panel_expand }, large(icon, theme));
        let button = button.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            if several {
                zoom(app, &owned, tx);
            } else if let Some(window) = app.session_window.window(&owned) {
                window.full = !window.full;
            }
        });
        bar = bar.child(button.build(theme));
    }
    if split && !shown.room {
        let owned = id.to_owned();
        let cross = icon_button(format!("panel-close-{id}"), words.panel_close, large(icons::close(), theme));
        bar = bar.child(cross.on_press(move |app: &mut Snowkite, tx: &mut Tx| close_panel(app, &owned, tx)).build(theme));
    }
    col().w_full().child(bar).child(el().w_full().h(1.0).fill(c.tint_2))
}

/// Back to the conversation alone; the tabs are there again the next time.
pub(super) fn close_panel(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if let Some(window) = app.session_window.window(id) {
        window.full = false;
    }
    super::show(app, id, PanelView::Thread, tx);
}

/// A tab, and its cross, seen while the pointer or the keyboard is on it. A press of the wheel closes it too.
fn tab(shown: &Shown, tool: &Tool, current: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let key = format!("work-{}-{}", shown.id, tool.key);
    let ink = if current { c.text } else { c.text_muted };
    let mut face = row().key(key.clone()).h(HEIGHT).px(8.0).gap(6.0).items_center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
    if tool.live || tool.asks && !current {
        face = face.child(el().size(6.0, 6.0).radius(3.0).fill(if tool.asks { c.permission } else { c.working }));
    }
    face = face.child(text(tool.label.clone()).font(sizes::LABEL).color(ink).group_color(c.text).nowrap());
    if tool.count > 0 && tool.view == PanelView::Changes {
        face = face.child(digits(text(tool.count.to_string()).font(TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR))).color(c.text_muted));
    }
    let (id, view, lane) = (shown.id.to_owned(), tool.view.clone(), tool.lane);
    let face = headless::Button::new(face).label(tool.said()).on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &id, view.clone(), lane, tx));
    let around = row().items_center().radius(sizes::RADIUS_SM).hover_group().child(face.build().role("tab").a11y_selected(current));
    let around = if current { around.fill(c.tint_2) } else { around };
    if tool.fixed() {
        return around;
    }

    let lit = shown.window.lit.as_deref() == Some(&*tool.key);
    // a press of the pointer gives the focus too, and says nothing: the cross would move from under it
    let whole = format!("{key}-tab");
    let light = |by_focus: bool| {
        let (id, tool, whole) = (shown.id.to_owned(), tool.key.clone(), whole.clone());
        move |app: &mut Snowkite, on: bool, tx: &mut Tx| {
            let Some(window) = app.session_window.window(&id) else { return };
            if on && (!by_focus || tx.focus_visible()) {
                window.lit = Some(tool.clone());
            } else if !on && window.lit.as_ref() == Some(&tool) && !tx.is_hovered(&whole) && !(tx.focus_visible() && tx.focus_within(&whole)) {
                window.lit = None;
            }
        }
    };
    let owned = || (shown.id.to_owned(), tool.key.clone());
    let ((left, wheel), (closed, cross)) = (owned(), owned());
    let icon = icons::sized(icons::close(), sizes::ICON_XS).color(ink).group_color(c.text);
    // no wider than nothing until it is seen: the names of the tabs do not leave it a place
    let body = row().key(format!("{key}-close")).h(16.0).w(if lit { 16.0 } else { 0.0 }).center().clip_x().radius(4.0).cursor(Cursor::Pointer).hover_fill(c.text.alpha(0.16));
    let body = if lit { body.ml(-3.0).mr(5.0) } else { body.opacity(0.0) }.focus_ring(2.0, 0.0, c.focus).child(icon.opacity(0.7));
    let cross = headless::Button::new(body).label((t().focus.close_tab)(&tool.label)).on_press(move |app: &mut Snowkite, tx: &mut Tx| close(app, &closed, &cross, tx));
    around
        .child(cross.build().focus_group_item(false))
        .on_middle_press(move |app: &mut Snowkite, tx: &mut Tx| close(app, &left, &wheel, tx))
        .key(whole.clone())
        .on_hover_change(light(false))
        .on_focus_within_change(light(true))
}

/// The plus: the tabs there is no room for, then the tools that are not open.
fn others(id: &str, room: f32, live: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let mut plus = row().center().child(icons::sized(icons::plus(), sizes::ICON_SM).color(c.text_muted).group_color(c.text));
    if live {
        plus = plus.child(el().size(6.0, 6.0).radius(3.0).fill(c.working).absolute(11.0, -3.0));
    }
    let owned = id.to_owned();
    menu_under(format!("add-tab-{id}"), icon_button(format!("add-tab-{id}"), t().focus.open_tab, plus).build(theme).size(HEIGHT, HEIGHT).radius(sizes::RADIUS_SM), move |app| {
        let menu = MenuItems::new(t().focus.open_tab).placement(Placement::BottomStart).min_width(184.0);
        let Some(session) = find(app, &owned) else { return menu };
        let tools = Tools::of(app, session);
        let (_, hidden, rest) = tools.fitting(room);
        let apart = hidden.len();
        hidden.into_iter().chain(rest).enumerate().fold(menu, |menu, (at, tool)| {
            let (id, view, lane) = (owned.clone(), tool.view.clone(), tool.lane);
            let item = Item::new(tool.label.clone()).key(tool.key.clone()).icon(tool.icon.clone()).apart(at > 0 && at == apart);
            menu.item(item.on_select(move |app: &mut Snowkite, tx: &mut Tx| open(app, &id, view.clone(), lane, tx)))
        })
    })
}

/// The address of the page a browser shows, as it is said in a list: none for a blank one.
pub(super) fn address(app: &Snowkite, id: &str, lane: u64) -> Option<String> {
    let browser = app.state.workspace.browsers.get(id, lane)?;
    let url = &browser.tabs.iter().find(|tab| Some(&tab.id) == browser.active.as_ref())?.url;
    if url.is_empty() || url == "about:blank" {
        return None;
    }
    let short = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).map_or(url.as_str(), |rest| rest.strip_prefix("www.").unwrap_or(rest));
    Some(short.strip_suffix('/').unwrap_or(short).to_owned())
}
