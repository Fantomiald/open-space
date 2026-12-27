//! The access of other programs (`AccessGroup`, `src/command/ConnectionsPage.tsx`): whether they reach Snowkite's MCP server,
//! and how to add it to them. Its address holds the key.

use rune::{Cx, El, Tx, col, row};
use snowkite_core::protocol::ClientMessage;
use snowkite_core::state::teams::triggers::{claude_mcp_command, external_mcp_config};
use snowkite_core::words::t;

use super::look::{Look, copyable};
use super::send;
use crate::kit::{Button, Choice, segmented, switch};
use crate::screens::settings::main::look::Row;
use crate::{Snowkite, icons};

pub fn panel(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let look = Look::new(app, "links-access", cx);
    let words = &t().automata.access;
    let title = t().automata.tabs.access;
    let url = app.state.teams.automations().external_mcp.as_ref();
    let set = |app: &mut Snowkite, enabled: bool, tx: &mut Tx| {
        send(app, &ClientMessage::ExternalMcp { enabled }, tx);
    };
    let enabled = switch("access-enabled", words.enable, url.is_some()).on_change(set).build(look.theme);
    let enabled = Row::new("access-enabled", words.title).hint(words.intro, look.theme).beside().control(enabled);
    let way = url.map(|url| {
        let ways = [("command", "Claude Code"), ("config", "JSON"), ("url", words.url)];
        let at = app.links.open.way;
        let value = match at {
            0 => claude_mcp_command(url),
            1 => external_mcp_config(url),
            _ => url.to_string(),
        };
        let choices = ways.iter().map(|(id, name)| Choice::new(*id, *name)).collect();
        let choice = segmented("access-way", words.connect, choices, Some(at)).on_choose(|app: &mut Snowkite, at, _| app.links.open.way = at);
        let renew = Button::new("access-renew", words.regenerate).small().icon(icons::key()).help(words.regenerate_hint);
        let renew = renew.on_press(move |app: &mut Snowkite, tx: &mut Tx| set(app, true, tx)).build(look.theme);
        let head = row().w_full().flex_wrap().gap(8.0).items_center().justify_between().child(choice.build(look.theme)).child(renew);
        let value = copyable(app, &format!("access-{}-copy", ways[at].0), &value, at == 1);
        Row::new("access-way", words.connect).hint(words.secret, look.theme).wide().control(col().w_full().gap(10.0).child(head).child(value))
    });
    let body = col().key("links-access").w_full().role("group").label(title).child(look.title(title, false, None).key("group-programs"));
    body.child(look.card(look.rows([enabled].into_iter().chain(way)))).child(rune::el().h(8.0))
}
