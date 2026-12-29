//! The servers a session's own programs listen with: how many, and the list to open one or stop it from
//! (`src/command/DevServers.tsx`).

use std::collections::HashSet;

use rune::{Color, Cursor, Cx, El, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{BrowserAction, ClientMessage, DevServer};
use snowkite_core::state::desk::PanelView;
use snowkite_core::state::workspace::tabs::{local_address, servers_of};
use snowkite_core::words::t;

use super::session;
use crate::kit::over::{Popover, over};
use crate::kit::{Button, digits, icon_button};
use crate::screens::shared::marks::can;
use crate::theme::sizes;
use crate::{Snowkite, icons};

const WIDTH: f32 = 352.0;

/// The list that is open: there is one at a time.
pub(super) struct Open {
    window: Option<String>,
    session: String,
    /// asked to stop, and still there
    stopping: HashSet<u16>,
}

fn listening<'a>(app: &'a Snowkite, id: &'a str) -> Vec<&'a DevServer> {
    servers_of(app.state.workspace.tabs.servers(), id).collect()
}

/// The list closes with the last of its servers, or with the window of its session.
pub(super) fn follow(app: &mut Snowkite) {
    if let Some(open) = &app.blocks.servers
        && (listening(app, &open.session).is_empty() || !app.state.desk.held().contains(&open.session))
    {
        app.blocks.servers = None;
    }
}

pub(super) fn close(app: &mut Snowkite, _: &mut Tx) {
    app.blocks.servers = None;
}

fn stop(app: &mut Snowkite, id: &str, port: u16, tx: &mut Tx) {
    let message = ClientMessage::StopServer { session_id: id.to_owned(), port };
    if app.act(tx, |desk| desk.send(&message))
        && let Some(open) = &mut app.blocks.servers
    {
        open.stopping.insert(port);
    }
}

fn browse(app: &mut Snowkite, id: &str, port: u16, tx: &mut Tx) {
    close(app, tx);
    let message = ClientMessage::Browser { session_id: id.to_owned(), lane: 0, action: BrowserAction::Navigate { url: local_address(port) } };
    if !app.act(tx, |desk| desk.send(&message)) {
        return;
    }
    app.act(tx, |desk| {
        desk.show_lane(id, 0);
        desk.set_panel(id, PanelView::Browser);
    });
    app.state.workspace.left_off.open_tool(id, "browser-0");
}

fn popover(app: &Snowkite, id: &str, button: El, open: Option<&Open>, layer: &mut Vec<El>) -> El {
    let content = || open.map_or_else(el, |open| list(app, id, open));
    Popover::new(&format!("servers-{id}"), t().session.servers.list_label, button, open.is_some()).on_close(close).content(content).build(&app.look.theme, layer)
}

pub(super) fn view(app: &Snowkite, id: &str) -> Option<El> {
    let servers = listening(app, id);
    let first = servers.first()?;
    let open = app.blocks.servers.as_ref().filter(|open| open.session == id);
    let c = &app.look.theme.colors;
    let shown = open.is_some();
    let said = if servers.len() > 1 { servers.len().to_string() } else { format!(":{}", first.port) };
    let visual = row()
        .key(format!("servers-{id}"))
        .h(20.0)
        .px(7.0)
        .gap(6.0)
        .items_center()
        .radius(sizes::RADIUS_XS)
        .fill(if shown { c.tint_2 } else { Color::TRANSPARENT })
        .hover_fill(c.tint_2)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focus_ring(2.0, 2.0, c.focus)
        .help(t().session.servers.title)
        .child(icons::sized(icons::server(), sizes::ICON_SM).color(c.text_muted))
        .child(digits(text(said).font(sizes::LABEL).color(if shown { c.text } else { c.text_secondary }).group_color(c.text)).a11y_hidden());
    let session = id.to_owned();
    let press = move |app: &mut Snowkite, tx: &mut Tx| {
        let open = app.blocks.servers.take().is_some_and(|open| open.session == session);
        if !open {
            app.blocks.servers = Some(Open { window: tx.window_key().map(str::to_owned), session: session.clone(), stopping: HashSet::new() });
        }
    };
    let button = headless::Button::new(visual).label((t().session.servers.label)(servers.len() as f64)).on_press(press).build();
    Some(popover(app, id, button, open, &mut vec![]))
}

pub(super) fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let open = app.blocks.servers.as_ref().filter(|open| open.window.as_deref() == cx.window_key())?;
    let mut layer = vec![];
    popover(app, &open.session, el(), Some(open), &mut layer);
    Some(over(el(), layer).absolute(0.0, 0.0).w_full().h_full())
}

fn list(app: &Snowkite, id: &str, open: &Open) -> El {
    let words = &t().session.servers;
    let theme = &app.look.theme;
    let mono = sizes::SMALL.mono();
    let machine = session(app, id).and_then(|session| session.machine.as_deref());
    let store = &app.state.store;
    let browses = store.home(machine).browser_available && can(store, "browser", machine);
    let stops = can(store, "stopServer", machine);
    let rows = listening(app, id).into_iter().map(|server| {
        let port = server.port;
        let key = |what: &str| format!("servers-{id}-{what}-{port}");
        let mut line = row()
            .key(format!("servers-{id}-{port}"))
            .role("listitem")
            .w_full()
            .h(sizes::CONTROL)
            .px(sizes::SPACE_2)
            .gap(sizes::SPACE_2)
            .items_center()
            .child(digits(text(format!(":{port}")).font(mono).color(theme.colors.text)))
            .child(text(server.name.clone()).font(mono).color(theme.colors.text_muted).truncate().grow(1.0).min_w(0.0).help(server.name.clone()));
        if machine.is_none() {
            let outside = icon_button(key("outside"), (words.outside)(f64::from(port)), icons::external_link()).small().on_press(move |_: &mut Snowkite, tx: &mut Tx| {
                // refused: not an address Rune opens
                let _ = tx.open_url(&local_address(port));
            });
            line = line.child(outside.build(theme));
        }
        if browses {
            let session = id.to_owned();
            let button = Button::new(key("open"), words.open).small().help((words.open_title)(f64::from(port)));
            line = line.child(row().child(button.on_press(move |app: &mut Snowkite, tx: &mut Tx| browse(app, &session, port, tx)).build(theme)));
        }
        if stops {
            let session = id.to_owned();
            let button = Button::new(key("stop"), words.stop).small().disabled(open.stopping.contains(&port)).help((words.stop_title)(&server.name, f64::from(port)));
            line = line.child(row().child(button.on_press(move |app: &mut Snowkite, tx: &mut Tx| stop(app, &session, port, tx)).build(theme)));
        }
        line
    });
    col().key(format!("servers-{id}-list")).role("list").label(words.list_label).w(WIDTH - 10.0).gap(sizes::SPACE_1).children(rows)
}
