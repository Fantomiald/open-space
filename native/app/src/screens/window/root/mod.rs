//! The window's frame (`src/App.tsx`, `src/main.tsx`): the rail with the header's tools, then the list and the sessions,
//! or the page that takes their place, at every width. A dialog is drawn over it by the `overlay` of its own place.
//!
//! What each place gives it: `Settings`, `Board` (the recap), `PipelinesPage`, `Automations`, `Dashboards` and
//! `ModWindows` (the mod shown as a page) are the `view` of theirs, in the whole room at the right of the rail. The first
//! start covers the window by its `overlay`; the aquarium's `view` is the strip at the bottom, with its own margins.

use std::cell::Cell;

use atrium_core::Part;
use atrium_core::help::media::{is_small, is_split_home, is_wide};
use atrium_core::protocol::{self, AccessState, Message};
use atrium_core::rules::machines::machine_of;
use atrium_core::state::desk::{self, ToastKind, View};
use atrium_core::state::layout::out::{OutTarget, out_key, parse_back_hash};
use atrium_core::state::store::Connection;
use atrium_core::state::workspace::computer::bar_session;
use atrium_core::state::{Change, store};
use atrium_core::words::{language, t};
use rune::{Cursor, Cx, El, Key, KeyEvent, Tx, col, el, row, text};
use rune_kit::headless;

use crate::kit::{icon_button, ring};
use crate::screens::automations::board::Automations;
use crate::screens::board::Board;
use crate::screens::browser::Browser;
use crate::screens::changes::Changes;
use crate::screens::computer;
use crate::screens::decoration::aquarium::Aquarium;
use crate::screens::mods::dashboards::Dashboards;
use crate::screens::mods::windows::ModWindows;
use crate::screens::new_session::NewSession;
use crate::screens::pipelines::graph::Graph;
use crate::screens::pipelines::page::PipelinesPage;
use crate::screens::rail::rail;
use crate::screens::sessions::{self, Sessions};
use crate::screens::settings::main::Settings;
use crate::screens::terminal::Terminal;
use crate::screens::window::stack::Stack;
use crate::theme::sizes;
use crate::{Atrium, MAIN, Panel, Place, desktop::background, icons};

mod presence;
#[cfg(test)]
mod tests;
mod tools;

#[cfg(test)]
use presence::{AWAY, INPUT_EVERY};

/// The list, until it is dragged, and beside the launcher in a window of middling width.
const LIST: f32 = 268.0;
const LIST_SPLIT: f32 = 240.0;
/// What the system's buttons take at the top of the window, and how far down it can be dragged.
const TITLE_BAR: f32 = 20.0;
const DRAGGED: f32 = 28.0;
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
    fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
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

    fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
        if cx.window_key().is_some_and(|key| key != MAIN) {
            return None;
        }
        tools::usage_open(app, cx)
    }

    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        match change {
            Change::Store(store::Change::Server) => app.root.presence.forget_told(),
            Change::Desk(desk::Change::Dialogs) => app.root.unfolded |= app.state.desk.ui().new_session.is_some(),
            Change::Desk(desk::Change::Shown | desk::Change::Mods) => {
                app.root.unfolded &= app.state.opened().is_none();
                leave_dashboards(app, tx);
            }
            Change::Desk(desk::Change::Started) => app.root.unfolded = false,
            // a linked phone whose mods are all gone has no dashboards left
            Change::Store(store::Change::Mods) if tools::no_mods(app) && app.state.desk.ui().view == View::Dashboards => app.act(tx, |desk| desk.set_view(View::Focus)),
            _ => {}
        }
    }

    fn heard(app: &mut Atrium, message: &str, _: &mut Tx) {
        if message.contains(r#""t":"devices""#)
            && let Some(Message::Devices { state }) = protocol::parse(message)
        {
            app.root.phone = match state.access.get("tailscale") {
                Some(AccessState::Waiting { reason, .. }) => Some(reason.as_str().to_owned()),
                _ => None,
            };
        }
    }

    fn poll(app: &mut Atrium, _: f64, tx: &mut Tx) -> bool {
        let now = presence::follow(app, tx);
        if tx.window_key().is_some_and(|key| key != MAIN) {
            return false;
        }
        if app.root.before.is_none() && app.state.store.connection() == Connection::Live {
            app.root.before = Some(shown(app));
        }
        follow_link(app, now, tx) | tools::follow_usage(app, now, tx)
    }

    fn key(app: &mut Atrium, event: &KeyEvent, tx: &mut Tx) -> bool {
        let folds = event.key == Key::Escape && tx.window_key().is_none_or(|key| key == MAIN) && app.root.launching.get();
        if folds {
            app.root.unfolded = false;
        }
        folds
    }
}

/// Over a piece shown alone, for who tries it: whether the server is there.
fn connection(app: &Atrium) -> El {
    let words = if app.state.gone() {
        "The Atrium server is gone. Trying again."
    } else if app.connected {
        "connected"
    } else {
        "Connecting to the server"
    };
    row().key("connection").role("status").label(words).w_full().px(12.0).py(4.0).child(text(words).font(sizes::LABEL).color(app.look.theme.colors.text_secondary))
}

fn frame(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    app.root.launching.set(false);
    let width = cx.window_width();
    let tools = tools::tools(app, cx);
    let mut room = col().grow(1.0).min_w(0.0).h_full();
    if bar_session(app.state.workspace.computers.all()).is_some() {
        room = room.child(col().w_full().pt(sizes::GAP).px(sizes::GAP).child(computer::bar(app, cx)));
    }
    let room = room.child(col().w_full().grow(1.0).min_h(0.0).child(page(app, width, cx)));
    let body = row().w_full().grow(1.0).min_h(0.0).child(rail(app, Some(tools), cx)).child(room);
    let mut whole = col().w_full().h_full().child(body);
    let aquarium = app.state.store.preferences().and_then(|preferences| preferences.aquarium).unwrap_or(false);
    if aquarium && !is_small(width) {
        whole = whole.child(Aquarium::view(app, cx));
    }
    // no buttons of the system over a picture, nor in full screen
    if !background::headless() && cx.titlebar_inset() > 0.0 {
        whole = whole.pt(TITLE_BAR).child(el().key("title-bar").absolute(0.0, 0.0).w_full().h(DRAGGED).window_drag().a11y_hidden());
    }
    whole
}

/// What is at the right of the rail: a page, or the list and the sessions. These stay behind a page, where they were
/// scrolled to.
fn page(app: &Atrium, width: f32, cx: &mut Cx<Atrium>) -> El {
    let ui = app.state.desk.ui();
    let shown = if ui.settings_open {
        // it has margins of its own
        Some(("settings", Settings::view(app, cx)))
    } else if ui.mod_page.is_some() {
        Some(("mod", padded(ModWindows::view(app, cx))))
    } else if ui.view == View::Dashboards {
        Some(("dashboards", padded(Dashboards::view(app, cx))))
    } else if ui.recap_open {
        Some(("recap", padded(Board::view(app, cx))))
    } else if ui.teams_open {
        Some(("pipelines", padded(PipelinesPage::view(app, cx))))
    } else if ui.automata_open {
        Some(("automations", padded(Automations::view(app, cx))))
    } else {
        None
    };
    let covered = shown.is_some();
    let sessions = sessions(app, width, cx).key("sessions");
    let mut all = el().w_full().h_full().child(if covered { behind(sessions) } else { sessions });
    if !covered && !ui.open_mods.is_empty() {
        all = all.child(mods(app, cx));
    }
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
fn sessions(app: &Atrium, width: f32, cx: &mut Cx<Atrium>) -> El {
    let open = app.state.opened().is_some();
    let docked = !app.state.desk.shown().is_empty() || !app.state.desk.ui().columns.is_empty();
    let small = !is_split_home(width) && !open;
    let list = col().key("room-list").h_full().gap(sizes::GAP).child(col().w_full().grow(1.0).min_h(0.0).child(Sessions::view(app, cx)));
    let (list, beside) = if is_wide(width) {
        (list.w(sessions::width(app).unwrap_or(LIST)), true)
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
        let shown = if docked && !small { Stack::view(app, cx) } else { NewSession::view(app, cx) };
        room = room.child(side.child(col().w_full().grow(1.0).min_h(0.0).child(shown)));
    }
    room
}

/// Over the launcher in a small window: back to the list.
fn folded_bar(app: &Atrium) -> El {
    let theme = &app.look.theme;
    let words = &t().composer.launcher;
    let close = icon_button("launcher-fold", words.close, icons::close()).on_press(|app: &mut Atrium, _: &mut Tx| app.root.unfolded = false).build(theme);
    let title = text(words.label).font(sizes::STRONG).color(theme.colors.text).role("heading").truncate();
    // as wide as the button, for the title to be in the middle
    row().w_full().pb(12.0).items_center().child(close).child(row().grow(1.0).min_w(0.0).justify_center().child(title)).child(el().w(sizes::CONTROL))
}

/// Under the list in a small window: what opens the launcher, dressed as its field.
fn unfold(app: &Atrium) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.launcher;
    let draft = app.state.store.drafts().read(store::drafts::LAUNCHER_DRAFT).lines().next().unwrap_or_default().to_owned();
    let (said, ink) = if draft.is_empty() { (words.placeholder.to_owned(), c.text_muted) } else { (draft, c.text) };
    let field = row().key("launcher-unfold").w_full().h(48.0).px(12.0).items_center().radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line).cursor(Cursor::Text);
    let field = field.child(text(said).font(sizes::BODY).color(ink).truncate().min_w(0.0));
    headless::Button::new(ring(field, theme)).label(words.label).on_press(|app: &mut Atrium, _: &mut Tx| app.root.unfolded = true).build()
}

/// The mods open over the sessions, at the right.
// ponytail: one panel for the mod there is, until `mods::windows` draws each in its own window by its `overlay`
fn mods(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let c = &app.look.theme.colors;
    let gap = 2.0 * sizes::GAP;
    let panel = col().key("mods").w_full().max_w(320.0).h_full().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.nav).border(1.0, c.border);
    row().pin(Some(gap), Some(gap), Some(gap), Some(gap)).justify_end().child(panel.child(ModWindows::view(app, cx)))
}

fn shown(app: &Atrium) -> (Option<String>, Vec<String>) {
    (app.state.opened().map(str::to_owned), app.state.desk.ui().open_mods.clone())
}

/// A session or a mod opened from the dashboards shows beside the list. What the last start left open is not.
fn leave_dashboards(app: &mut Atrium, tx: &mut Tx) {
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
pub fn open_link(app: &mut Atrium, link: &str, tx: &mut Tx) {
    let Some(target) = link.split_once('#').and_then(|(_, hash)| parse_back_hash(hash)) else { return };
    let now = app.root.presence.now();
    app.root.link = Some((target, now));
    follow_link(app, now, tx);
}

fn follow_link(app: &mut Atrium, now: f64, tx: &mut Tx) -> bool {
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
fn is_there(app: &Atrium, target: &OutTarget) -> Option<bool> {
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
