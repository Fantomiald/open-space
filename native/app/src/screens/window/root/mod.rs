//! The window's frame (`src/App.tsx`, `src/main.tsx`): the rail with the header's tools, then the list and the sessions,
//! or the page that takes their place, at every width. A dialog is drawn over it by the `overlay` of its own place.
//!
//! What each place gives it: `Settings`, `Board` (the recap), `PipelinesPage`, `Automations`, `ToolsPage`, `ModsPage`, `Dashboards` and
//! `ModWindows` (the room of the mod shown as a page) are the `view` of theirs, in the whole room at the right of the
//! rail. The first start covers the window by its `overlay`; the aquarium's `view` is the strip at the bottom, with its own margins.

use std::cell::Cell;

use rune::{Cursor, Cx, El, Key, KeyEvent, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::Part;
use snowkite_core::help::media::{is_small, is_split_home, is_wide};
use snowkite_core::protocol::{self, AccessState, BannerPlace, Message};
use snowkite_core::rules::machines::machine_of;
use snowkite_core::state::desk::{self, AddonsPage, PanelView, ToastKind, View};
use snowkite_core::state::layout::out::{OutTarget, out_key, parse_back_hash};
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::computer::bar_session;
use snowkite_core::state::{Change, store};
use snowkite_core::words::{language, t};

use crate::kit::{icon_button, ring};
use crate::screens::automations::board::Automations;
use crate::screens::board::Board;
use crate::screens::browser::Browser;
use crate::screens::changes::Changes;
use crate::screens::computer;
use crate::screens::decoration::banner::{self, Banner};
use crate::screens::mods::dashboards::{self, Dashboards};
use crate::screens::mods::page::ModsPage;
use crate::screens::mods::windows::ModWindows;
use crate::screens::new_session::NewSession;
use crate::screens::pipelines::graph::Graph;
use crate::screens::pipelines::page::PipelinesPage;
use crate::screens::rail::{WIDTH, dashboards_closed, rail};
use crate::screens::sessions::{self, Sessions};
use crate::screens::settings::main::Settings;
use crate::screens::swarm::{self, Swarm};
use crate::screens::terminal::Terminal;
use crate::screens::tools::ToolsPage;
use crate::screens::window::stack::Stack;
use crate::screens::window::tabs;
use crate::theme::sizes;
use crate::{
    MAIN, Panel, Place, Snowkite,
    desktop::window::{TitleBar, title_bar},
    icons,
};

mod presence;
#[cfg(test)]
mod tests;
mod tools;

#[cfg(test)]
use presence::{AWAY, INPUT_EVERY};

/// The list, until it is dragged, and beside the launcher in a window of middling width.
const LIST: f32 = 300.0;
const LIST_SPLIT: f32 = 260.0;
/// From this wide on, the list has all its width and the tools still fit beside a conversation.
const ROOMY: f32 = 1280.0;
/// What the system's buttons take at the top of the window, and how far down it can be dragged.
const TITLE_BAR: f32 = 32.0;
const DRAGGED: f32 = 40.0;
/// The button that hides the list: this far after the three of the system.
const AFTER_BUTTONS: f32 = 8.0;
const LIST_BUTTON: f32 = 28.0;
/// How long a link waits for the server, or for the machine of its session, in milliseconds.
const PATIENCE: f64 = 30_000.0;

#[derive(Default)]
pub struct Root {
    presence: presence::Presence,
    /// the usage is open over the rail
    quota: bool,
    /// when the usage was last worked out
    quota_at: f64,
    /// why a phone cannot reach this computer, as the server last said
    phone: Option<String>,
    /// in a small window, the launcher shows in place of the list
    unfolded: bool,
    /// it does now
    launching: Cell<bool>,
    /// a link that cannot be opened yet, and since when
    link: Option<(OutTarget, f64)>,
    /// the session and the mods there were, to tell what is opened from the dashboards
    before: Option<(Option<String>, Vec<String>)>,
}

impl Place for Root {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        presence::look(app, cx);
        let session = app.state.opened().unwrap_or_default();
        let whole = col().w_full().h_full().children(app.part.map(|_| connection(app)));
        match app.part {
            Some(Part::Graph) => whole.child(Graph::view(app, cx)),
            Some(Part::Terminal) => whole.child(Terminal::of(app, session, cx)),
            Some(Part::Picture) => whole.child(Browser::of(app, session, cx)),
            Some(Part::Diff) => whole.child(Changes::of(app, session, cx)),
            None => frame(app, cx),
        }
    }

    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        if cx.window_key().is_some_and(|key| key != MAIN) {
            return None;
        }
        tools::usage_open(app, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Store(store::Change::Server) => app.root.presence.forget_told(),
            Change::Desk(desk::Change::Dialogs) => app.root.unfolded |= app.state.desk.ui().new_session.is_some(),
            Change::Desk(desk::Change::Shown | desk::Change::Mods) => {
                app.root.unfolded &= app.state.opened().is_none();
                leave_dashboards(app, tx);
            }
            Change::Desk(desk::Change::Started) => app.root.unfolded = false,
            // the last mod or the last dashboard is gone
            Change::Store(store::Change::Mods | store::Change::Preferences | store::Change::Device)
                if app.state.desk.ui().view == View::Dashboards && dashboards_closed(&app.state.store) =>
            {
                app.act(tx, |desk| desk.set_view(View::Focus));
            }
            _ => {}
        }
    }

    fn heard(app: &mut Snowkite, message: &str, _: &mut Tx) {
        if message.contains(r#""t":"devices""#)
            && let Some(Message::Devices { state }) = protocol::parse(message)
        {
            app.root.phone = match state.access.get("tailscale") {
                Some(AccessState::Waiting { reason, .. }) => Some(reason.as_str().to_owned()),
                _ => None,
            };
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let now = presence::follow(app, tx);
        if tx.window_key().is_some_and(|key| key != MAIN) {
            return false;
        }
        if app.root.before.is_none() && app.state.store.connection() == Connection::Live {
            app.root.before = Some(shown(app));
        }
        follow_link(app, now, tx) | tools::follow_usage(app, now, tx)
    }

    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        let folds = event.key == Key::Escape && tx.window_key().is_none_or(|key| key == MAIN) && app.root.launching.get();
        if folds {
            app.root.unfolded = false;
        }
        folds
    }
}

/// Over a piece shown alone, for who tries it: whether the server is there.
fn connection(app: &Snowkite) -> El {
    let words = if app.state.gone() {
        "The Snowkite server is gone. Trying again."
    } else if app.connected {
        "connected"
    } else {
        "Connecting to the server"
    };
    row().key("connection").role("status").label(words).w_full().px(12.0).py(4.0).child(text(words).font(sizes::LABEL).color(app.look.theme.colors.text_secondary))
}

fn frame(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    app.root.launching.set(false);
    let swarm = swarm::fills(app);
    if swarm || dashboards::fills(app) {
        let inset = title_bar(cx) == Some(TitleBar::Inset);
        let drag = inset.then(|| el().key("title-bar").absolute(0.0, 0.0).w_full().h(DRAGGED).window_drag().a11y_hidden());
        let whole = col().w_full().h_full().padding(sizes::GAP).children(drag);
        let whole = if inset { whole.pt(TITLE_BAR) } else { whole };
        let page = if swarm { Swarm::view(app, cx) } else { Dashboards::view(app, cx) };
        return whole.child(el().w_full().grow(1.0).min_h(0.0).child(page));
    }
    let width = cx.window_width();
    let tools = tools::tools(app, cx);
    let mut room = col().grow(1.0).min_w(0.0).h_full();
    if bar_session(app.state.workspace.computers.all()).is_some_and(|id| !sees_computer(app, id)) {
        room = room.child(col().w_full().pt(sizes::GAP).px(sizes::GAP).child(computer::bar(app, cx)));
    }
    let room = room.child(col().w_full().grow(1.0).min_h(0.0).child(page(app, width, cx)));
    let bar = title_bar(cx);
    let button = hides_list(app, width, bar, cx.titlebar_inset());
    // in full screen the page has the whole height, unless the list is to be shown again
    let bar = bar.filter(|bar| *bar == TitleBar::Inset || button.is_some());
    let mut whole = col().w_full().h_full();
    let left = match bar {
        Some(TitleBar::Inset) => cx.titlebar_inset() + AFTER_BUTTONS + LIST_BUTTON + sizes::SPACE_2,
        Some(TitleBar::Full) => WIDTH + sizes::GAP + LIST_BUTTON + sizes::SPACE_2,
        None => WIDTH + sizes::GAP,
    };
    let strip = is_wide(width).then(|| tabs::strip(app, left, cx)).flatten();
    let topped = bar.is_some() || strip.is_some();
    let over = banner::shown(app).is_some_and(|(_, place)| place == BannerPlace::Top) && !is_small(width);
    // only the buttons of the system keep the rail down: without them it goes up to the edge, beside the tabs
    let lowered = topped && (bar == Some(TitleBar::Inset) || over);
    if lowered {
        whole = whole.pt(TITLE_BAR);
    }
    let room = if topped && !lowered { room.pt(TITLE_BAR) } else { room };
    // keyed: it is the same one whether something is over it or not
    let body = row().key("frame").w_full().grow(1.0).min_h(0.0).child(rail(app, Some(tools), cx)).child(room);
    if bar.is_some() {
        whole = whole.child(el().key("title-bar").absolute(0.0, 0.0).w_full().h(DRAGGED).window_drag().a11y_hidden());
    }
    whole = whole.children(strip).children(button);
    let strip = banner::shown(app).filter(|_| !is_small(width)).map(|(_, place)| (place, el().w_full().px(sizes::GAP).child(Banner::view(app, cx))));
    match strip {
        Some((BannerPlace::Top, strip)) => whole.child(strip.pt(sizes::GAP)).child(body),
        // what opens in a page goes over the strip
        Some((_, strip)) => whole.child(body.paint_order(1)).child(strip.pb(sizes::GAP)),
        None => whole.child(body),
    }
}

/// The list of sessions is hidden: only where a button shows it again.
fn list_hidden(app: &Snowkite, width: f32, bar: Option<TitleBar>) -> bool {
    app.state.desk.ui().list_hidden && bar.is_some() && is_wide(width)
}

/// The button that hides the list and shows it again, where the list has its place: not on a page, nor in a narrow
/// window. In full screen there is no bar for it, but to show the list again.
fn hides_list(app: &Snowkite, width: f32, bar: Option<TitleBar>, inset: f32) -> Option<El> {
    let (store, ui) = (&app.state.store, app.state.desk.ui());
    let hidden = list_hidden(app, width, bar);
    let left = match bar? {
        // where the system's last button ends, which the zoom does not move on screen
        TitleBar::Inset => inset + AFTER_BUTTONS,
        TitleBar::Full if hidden => WIDTH + sizes::GAP,
        TitleBar::Full => return None,
    };
    // the settings take the place of the sessions too
    if !store.onboarded() || !is_wide(width) || ui.settings_open || ui.sessions_covered() {
        return None;
    }
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.list;
    let name = if hidden { words.show_list } else { words.hide_list };
    let body = row().key("list-hide").size(LIST_BUTTON, LIST_BUTTON).center().radius(sizes::RADIUS_SM).hover_group().hover_fill(c.tint_2).cursor(Cursor::Pointer);
    let body = body.child(icons::sized(icons::rail(), sizes::ICON_MD).color(c.text_muted).group_color(c.text));
    let button = headless::Button::new(ring(body, theme).help(name)).label(name).on_press(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.hide_list(!hidden)));
    Some(button.build().absolute(left, 6.0))
}

/// The view of the Mac apps of this session is in sight, with a Stop of its own.
fn sees_computer(app: &Snowkite, id: &str) -> bool {
    let ui = app.state.desk.ui();
    ui.escape_reaches_sessions() && app.state.opened() == Some(id) && ui.panel(id) == PanelView::Computer
}

/// What is at the right of the rail: a page, or the list and the sessions. These stay behind a page, where they were
/// scrolled to.
fn page(app: &Snowkite, width: f32, cx: &mut Cx<Snowkite>) -> El {
    let ui = app.state.desk.ui();
    let shown = if ui.settings_open {
        // it has margins of its own
        Some(("settings", Settings::view(app, cx)))
    } else if ui.mod_page.is_some() {
        Some(("mod", padded(ModWindows::view(app, cx))))
    } else if ui.view == View::Dashboards {
        Some(("dashboards", padded(Dashboards::view(app, cx))))
    } else if ui.view == View::Swarm {
        Some(("swarm", padded(Swarm::view(app, cx))))
    } else if ui.recap_open {
        Some(("recap", padded(Board::view(app, cx))))
    } else if ui.teams_open {
        Some(("pipelines", padded(PipelinesPage::view(app, cx))))
    } else if ui.automata_open {
        Some(("automations", padded(Automations::view(app, cx))))
    } else {
        ui.addons.map(|page| match page {
            AddonsPage::Tools => ("tools", padded(ToolsPage::view(app, cx))),
            AddonsPage::Mods => ("mods", padded(ModsPage::view(app, cx))),
        })
    };
    let covered = shown.is_some();
    let sessions = sessions(app, width, cx).key("sessions");
    let all = el().w_full().h_full().child(if covered { behind(sessions) } else { sessions });
    all.children(shown.map(|(name, page)| el().key(format!("page-{name}")).w_full().h_full().child(page)))
}

fn padded(page: El) -> El {
    el().w_full().h_full().padding(sizes::GAP).child(page)
}

/// Kept as it was, neither seen nor heard nor reached.
fn behind(kept: El) -> El {
    kept.absolute(0.0, 0.0).inert().a11y_hidden().opacity(0.0)
}

/// The list and the sessions, or the launcher when none is open: side by side, or one at a time in a narrow window.
fn sessions(app: &Snowkite, width: f32, cx: &mut Cx<Snowkite>) -> El {
    let open = app.state.opened().is_some();
    let docked = !app.state.desk.shown().is_empty() || !app.state.desk.ui().columns.is_empty();
    let small = !is_split_home(width) && !open;
    let usual = if width < ROOMY { LIST_SPLIT } else { LIST };
    let list = col().key("room-list").h_full().gap(sizes::GAP).child(col().w_full().grow(1.0).min_h(0.0).child(Sessions::view(app, cx)));
    let (list, beside) = if list_hidden(app, width, title_bar(cx)) {
        (behind(list.w(sessions::width(app).unwrap_or(usual))), true)
    } else if is_wide(width) {
        (list.w(sessions::width(app).unwrap_or(usual)), true)
    } else if open || small && app.root.unfolded {
        (behind(list.w_full().padding(sizes::GAP)), true)
    } else if small {
        (list.grow(1.0).min_w(0.0).child(unfold(app)), false)
    } else {
        (list.w(LIST_SPLIT), true)
    };
    let mut room = row().w_full().h_full().padding(sizes::GAP).gap(sizes::GAP).child(list);
    if beside {
        let mut side = col().key("room-sessions").grow(1.0).min_w(0.0).h_full();
        if small {
            app.root.launching.set(true);
            side = side.child(folded_bar(app));
        }
        // a session is drawn once: in the panel of the Swarm page while it is open there
        let shown = if app.state.desk.ui().swarm_panel().is_some() {
            el()
        } else if docked && !small {
            Stack::view(app, cx)
        } else {
            none_open(app, cx)
        };
        room = room.child(side.child(col().w_full().grow(1.0).min_h(0.0).child(shown)));
    }
    room
}

/// The launcher, when no session is open, and the tabs closed lately in its corner.
fn none_open(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let closed = tabs::closed(app, cx).filter(|_| app.state.desk.ui().page_tabs.is_empty()).map(|closed| row().pin(None, Some(12.0), Some(16.0), None).child(closed));
    el().w_full().h_full().child(NewSession::view(app, cx)).children(closed)
}

/// Over the launcher in a small window: back to the list.
fn folded_bar(app: &Snowkite) -> El {
    let theme = &app.look.theme;
    let words = &t().composer.launcher;
    let close = icon_button("launcher-fold", words.close, icons::close()).on_press(|app: &mut Snowkite, _: &mut Tx| app.root.unfolded = false).build(theme);
    let title = text(words.label).font(sizes::STRONG).color(theme.colors.text).role("heading").truncate();
    // as wide as the button, for the title to be in the middle
    row().w_full().pb(12.0).items_center().child(close).child(row().grow(1.0).min_w(0.0).justify_center().child(title)).child(el().w(sizes::CONTROL))
}

/// Under the list in a small window: what opens the launcher, dressed as its field.
fn unfold(app: &Snowkite) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.launcher;
    let draft = app.state.store.drafts().read(store::drafts::LAUNCHER_DRAFT).lines().next().unwrap_or_default().to_owned();
    let (said, ink) = if draft.is_empty() { (words.placeholder.to_owned(), c.text_muted) } else { (draft, c.text) };
    let field = row().key("launcher-unfold").w_full().h(48.0).px(12.0).items_center().radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line).cursor(Cursor::Text);
    let field = field.child(text(said).font(sizes::BODY).color(ink).truncate().min_w(0.0));
    headless::Button::new(ring(field, theme)).label(words.label).on_press(|app: &mut Snowkite, _: &mut Tx| app.root.unfolded = true).build()
}

fn shown(app: &Snowkite) -> (Option<String>, Vec<String>) {
    (app.state.opened().map(str::to_owned), app.state.desk.ui().open_mods.clone())
}

/// A session or a mod opened from the dashboards shows beside the list. What the last start left open is not.
fn leave_dashboards(app: &mut Snowkite, tx: &mut Tx) {
    let Some(before) = app.root.before.take() else { return };
    let now = shown(app);
    let opened = now.0.is_some() && now.0 != before.0 || now.1.iter().any(|id| !before.1.contains(id));
    app.root.before = Some(now);
    if opened && app.state.desk.ui().view == View::Dashboards {
        app.act(tx, |desk| desk.set_view(View::Focus));
    }
}

/// Follows a link of the app: `#session=<id>`, `#mod=<id>` or `#browser=<id>:<lane>`, alone or at the end of an
/// address. Before the server has spoken, or while the session's machine has not, it waits for them.
pub fn open_link(app: &mut Snowkite, link: &str, tx: &mut Tx) {
    let Some(target) = link.split_once('#').and_then(|(_, hash)| parse_back_hash(hash)) else { return };
    let now = app.root.presence.now();
    app.root.link = Some((target, now));
    follow_link(app, now, tx);
}

fn follow_link(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
    let Some((target, since)) = app.root.link.take() else { return false };
    let there = match is_there(app, &target) {
        None if now - since < PATIENCE => {
            tx.wake_after(std::time::Duration::from_secs_f64((PATIENCE - (now - since)) / 1000.0));
            app.root.link = Some((target, since));
            return false;
        }
        there => there == Some(true),
    };
    if !there {
        let session = !matches!(target, OutTarget::Mod { .. });
        let words = match (language(), session) {
            ("fr", true) => "Cette session n’est plus là.",
            ("fr", false) => "Ce mod n’est plus là.",
            (_, true) => "That session is no longer there.",
            (_, false) => "That mod is no longer there.",
        };
        app.act(tx, |desk| desk.toast(ToastKind::Error, words));
        return true;
    }
    let key = out_key(&target);
    if app.state.desk.ui().out.contains(&key) {
        // in a window of its own already
        tx.focus_window(key);
        return true;
    }
    app.act(tx, |desk| {
        desk.open_settings(false, None, None);
        desk.put_back(&target);
    });
    match app.background.app_handle() {
        Some(handle) => handle.open(),
        None => tx.focus_window(MAIN),
    }
    true
}

/// Whether what a link names is there; none while that cannot be known.
fn is_there(app: &Snowkite, target: &OutTarget) -> Option<bool> {
    let store = &app.state.store;
    if store.connection() != Connection::Live {
        return None;
    }
    match target {
        OutTarget::Mod { mod_id } => Some(store.mods().iter().any(|each| each.id == *mod_id)),
        OutTarget::Session { session_id: id } | OutTarget::Browser { session_id: id, .. } => {
            if store.sessions().iter().any(|session| session.id == *id) {
                return Some(true);
            }
            let silent = machine_of(id).and_then(|machine| store.machine(machine)).is_some_and(|machine| machine.heard.is_none() && !machine.shut());
            (!silent).then_some(false)
        }
    }
}
