//! The forges (`ForgesGroup`, `src/command/ConnectionsPage.tsx`), at the end of the Git section.

use rune::{Cx, El, Tx, col};
use snowkite_core::protocol::{ClientMessage, Forge, ForgeStatus};
use snowkite_core::words::t;

use super::look::Look;
use super::send;
use crate::kit::{Button, switch};
use crate::screens::settings::main;
use crate::screens::settings::main::look::Row;
use crate::{Snowkite, icons};

const FORGES: [Forge; 3] = [Forge::Github, Forge::Gitlab, Forge::Gitea];

/// The forges Snowkite may call the command line of, to read and watch pull requests.
pub fn panel(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let look = Look::new(app, "links-forges", cx);
    let words = &t().automata.forges;
    let on = main::draft(app).and_then(|all| all.forges.clone()).unwrap_or_default();
    let ask = |app: &mut Snowkite, tx: &mut Tx| {
        send(app, &ClientMessage::Forges, tx);
    };
    let refresh = Button::new("forges-refresh", words.refresh).small().icon(icons::refresh()).on_press(ask).build(look.theme);
    let rows = FORGES.iter().map(|forge| {
        let id = forge.as_str();
        let name = words.names.get(id).unwrap_or(id);
        let enabled = on.get(id) == Some(&true);
        let set = move |app: &mut Snowkite, to: bool, tx: &mut Tx| {
            main::change(app, tx, |all| {
                all.forges.get_or_insert_default().insert(id.to_owned(), to);
            });
        };
        let status = app.links.forges.as_ref().and_then(|all| all.iter().find(|status| status.forge == *forge));
        let row = Row::new(&format!("forge-{id}"), name).beside().control(switch(format!("forge-{id}"), (words.toggle)(name), enabled).on_change(set).build(look.theme));
        lines(id, enabled, status).iter().fold(row, |row, line| row.hint(line, look.theme))
    });
    let body =
        col().key("links-forges").w_full().role("group").label(words.title).child(look.title(words.title, false, Some(refresh)).key("group-forges")).child(look.note(words.intro));
    body.child(look.card(look.rows(rows)))
}

/// Under a forge: its command and version, then, once on, who it is signed in as or what is left to do.
fn lines(id: &str, on: bool, status: Option<&ForgeStatus>) -> Vec<String> {
    let words = &t().automata.forges;
    let said = |words: Option<&'static str>| words.unwrap_or_default().to_owned();
    let Some(status) = status else { return vec![words.checking.to_owned()] };
    let Some(version) = &status.version else { return vec![words.not_installed.to_owned(), said(words.install.get(id))] };
    let mut lines = vec![(words.installed)(&status.cli, version)];
    match &status.error {
        _ if !on => {}
        Some(error) => lines.push((words.error)(error)),
        None if status.accounts.is_empty() => lines.push(said(words.not_signed_in.get(id))),
        None => lines.extend(status.accounts.iter().map(|account| (words.account)(&account.user, &account.host))),
    }
    lines
}
