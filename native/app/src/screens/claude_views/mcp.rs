//! /mcp: the servers of the session, those that need the user first, and what can be done with each.

use rune::{Color, Cx, El, LoopSpec, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format::home_relative;
use snowkite_core::protocol::{ClientMessage, InspectView, Inspection, McpAction, McpServer, McpState, Session};
use snowkite_core::words::t;

use super::{Asked, heading, note, silent};
use crate::Snowkite;
use crate::kit::frames::line;
use crate::kit::{Button, Tone};
use crate::screens::shared::marks::can;
use crate::theme::{Theme, sizes};

/// Under this width what can be done goes under the name, which keeps the width.
const NARROW: f32 = 480.0;

pub(super) fn servers(answer: &Inspection) -> Option<&[McpServer]> {
    match answer {
        Inspection::Mcp { servers } => Some(servers),
        _ => None,
    }
}

/// What needs the user, what is on its way, what works, what is off.
fn rank(state: &McpState) -> usize {
    match state {
        McpState::Failed => 0,
        McpState::NeedsAuth => 1,
        McpState::Pending => 2,
        McpState::Connected => 3,
        _ => 4,
    }
}

/// A server's name as the user knows it, and the plugin it comes from: a plugin's ("plugin:context7:context7") and
/// claude.ai's ("claude.ai Gmail") come with a prefix.
fn name_of(server: &McpServer) -> (&str, Option<&str>) {
    let name = server.name.as_str();
    let plugin = name.strip_prefix("plugin:").and_then(|rest| rest.split_once(':')).filter(|(from, name)| !from.is_empty() && !name.is_empty());
    match plugin {
        Some((from, name)) => (name, Some(from)),
        None => (name.strip_prefix("claude.ai ").filter(|name| !name.is_empty()).unwrap_or(name), None),
    }
}

fn act(app: &mut Snowkite, id: &str, server: &str, action: McpAction, tx: &mut Tx) {
    let message = ClientMessage::McpAction { session_id: id.to_owned(), server: server.to_owned(), action: action.clone() };
    if !app.act(tx, |desk| desk.send(&message)) {
        return;
    }
    if let Some(kept) = app.claude_views.kept.get_mut(id) {
        if action == McpAction::Authenticate {
            kept.signing.insert(server.to_owned());
        }
        kept.working = Some((server.to_owned(), action));
        // it ends with the list of the servers
        kept.asked.insert(InspectView::Mcp, Asked::now());
    }
}

/// The line that sums the servers up, and the servers.
pub(super) fn draw(app: &Snowkite, session: &Session, servers: &[McpServer], cx: &Cx<Snowkite>) -> (String, El) {
    let theme = &app.look.theme;
    let words = &t().session.mcp;
    if servers.is_empty() {
        return (words.none.to_owned(), text(words.empty).font(sizes::READING).color(theme.colors.text_muted).wrap().w_full());
    }
    let mut sorted: Vec<&McpServer> = servers.iter().collect();
    sorted.sort_by_cached_key(|server| (rank(&server.state), server.name.to_lowercase()));
    let count = |ranks: &[usize]| sorted.iter().filter(|server| ranks.contains(&rank(&server.state))).count() as f64;
    let (connected, to_fix) = (count(&[3]), count(&[0, 1]));
    let mut summary = vec![(words.servers)(servers.len() as f64)];
    summary.extend((connected > 0.0).then(|| (words.connected)(connected)));
    summary.extend((to_fix > 0.0).then(|| (words.to_fix)(to_fix)));

    let narrow = cx.window_width() <= NARROW;
    let groups = [(words.groups.failed, &[0, 1][..]), (words.groups.pending, &[2]), (words.groups.connected, &[3]), (words.groups.disabled, &[4])];
    let groups = groups.into_iter().filter_map(|(title, ranks)| {
        let rows: Vec<El> = sorted.iter().filter(|server| ranks.contains(&rank(&server.state))).flat_map(|server| [one(app, session, server, narrow), line(theme)]).collect();
        (!rows.is_empty()).then(|| {
            let list = col().w_full().role("list").label(title).child(line(theme)).children(rows);
            col().key(format!("mcp-{}-group-{}", session.id, ranks[0])).w_full().pt(12.0).gap(4.0).child(heading(title, theme)).child(list)
        })
    });
    let body = col().w_full().gap(12.0).children(groups).child(note((words.note)(&home_relative(&session.cwd)), theme));
    (summary.join(" · "), body)
}

fn dot(state: &McpState, theme: &Theme) -> El {
    let c = &theme.colors;
    let of = |color: Color| el().size(8.0, 8.0).radius(4.0).fill(color).a11y_hidden();
    match state {
        McpState::Connected => of(c.reply),
        McpState::Failed => of(c.error),
        McpState::NeedsAuth => of(c.permission),
        McpState::Pending => of(c.working).looping(LoopSpec::opacity(2.4, 0.0, 0.35, 1.0)),
        _ => of(c.idle),
    }
}

fn one(app: &Snowkite, session: &Session, server: &McpServer, narrow: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.mcp;
    let id = &session.id;
    let kept = app.claude_views.kept.get(id);
    let working = kept.and_then(|kept| kept.working.as_ref()).filter(|(name, _)| *name == server.name && !silent(app, id, &InspectView::Mcp)).map(|(_, action)| action);
    let signing = server.state == McpState::NeedsAuth && kept.is_some_and(|kept| kept.signing.contains(&server.name));
    let (name, plugin) = name_of(server);
    let state = words.states.get(server.state.as_str()).unwrap_or_default();

    let from = plugin.map_or_else(|| words.sources.get(server.source.as_str()).unwrap_or_default().to_owned(), words.from_plugin);
    let last = if server.state == McpState::Connected { (words.tools)(server.tools as f64) } else { state.to_owned() };
    let meta: Vec<String> = [from, (words.transport)(&server.transport), last].into_iter().filter(|part| !part.is_empty()).collect();
    let ink = if server.state == McpState::Disabled { c.text_muted } else { c.text };
    let small = |words: String, ink: Color| text(words).font(sizes::SMALL).color(ink).wrap().wrap_anywhere().w_full();
    let title = text(name.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING)).color(ink).wrap().wrap_anywhere().w_full();
    let mut about = col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(small(meta.join(" · "), c.text_muted));
    if let Some(error) = server.error.as_ref().filter(|error| !error.is_empty()) {
        about = about.child(small(error.clone(), c.error).selectable(true).pt(4.0));
    }
    if signing {
        about = about.child(small(words.signing_in.to_owned(), c.permission));
    }

    let button = |label: &str, action: McpAction, tone: Tone| {
        let (id, of, asked) = (id.clone(), server.name.clone(), action.clone());
        // the one pressed keeps the keyboard
        let mine = working == Some(&action);
        let button = Button::new(format!("mcp-{id}-{}-{of}", action.as_str()), label).small().tone(tone).busy(mine).disabled(working.is_some() && !mine);
        button.on_press(move |app: &mut Snowkite, tx: &mut Tx| act(app, &id, &of, asked.clone(), tx)).build(theme)
    };
    let mut actions = vec![];
    if can(&app.state.store, "mcpAction", session.machine.as_deref()) {
        match server.state {
            McpState::Failed => actions.push(button(words.reconnect, McpAction::Reconnect, Tone::Secondary)),
            // once the page is open: the connectors of claude.ai only connect when asked again
            McpState::NeedsAuth if signing => actions.push(button(words.check, McpAction::Reconnect, Tone::Secondary)),
            McpState::NeedsAuth => actions.push(button(words.sign_in, McpAction::Authenticate, Tone::Secondary)),
            McpState::Disabled => actions.push(button(words.enable, McpAction::Enable, Tone::Secondary)),
            _ => {}
        }
        if matches!(server.state, McpState::Failed | McpState::NeedsAuth | McpState::Connected) {
            actions.push(button(words.disable, McpAction::Disable, Tone::Quiet));
        }
    }
    let actions = (!actions.is_empty()).then(|| row().gap(4.0).children(actions));
    let whole = row().w_full().gap(12.0).items_start().child(col().pt(6.0).child(dot(&server.state, theme))).child(about);
    let whole = if narrow { col().w_full().gap(12.0).child(whole).children(actions.map(|actions| row().w_full().pl(20.0).child(actions))) } else { whole.children(actions) };
    let whole = whole.key(format!("mcp-{id}-{}", server.name)).py(12.0).role("listitem").label(format!("{name}, {state}"));
    if working.is_some() { whole.busy(true).opacity(0.6) } else { whole }
}
