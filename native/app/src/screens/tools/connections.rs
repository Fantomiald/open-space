//! The sign-ins to a tool, and who uses which (`src/command/ToolConnections.tsx`).

use rune::{El, Key, KeyEvent, TextEdit, Tx, col, el, row, text};
use snowkite_core::protocol::{ClientMessage, ConnectedTool, ConnectionDo, ConnectionProblem, ConnectionWay, Preferences, ToolConnection, ToolStatus};
use snowkite_core::rules::js;
use snowkite_core::rules::tools::{MAX_LABEL, NO_CONNECTION, choose_connection, connection_for};

use super::panel::{full, section, starts};
use super::read::{Page, preferences};
use super::view::stated;
use super::{connect, keep, tell, words};
use crate::icons::tools::tool_mark;
use crate::kit::shown::{copy_button, waiting};
use crate::kit::{Button, Field, Opt, Tone, icon_button, select, switch};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// Words under what they are about, after a shield when they say what is safe.
pub fn note(icon: Option<El>, said: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let icon = icon.map(|icon| row().mt(2.0).shrink_by(0.0).child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted)));
    let said = text(said.to_owned()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.5)).color(c.text_muted).wrap().grow(1.0).min_w(0.0);
    row().key("note").w_full().gap(8.0).items_start().children(icon).child(said)
}

/// What went wrong.
pub fn trouble(said: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let icon = row().mt(2.0).shrink_by(0.0).child(icons::sized(icons::alert(), sizes::ICON_SM).color(c.permission));
    let words = text(said.to_owned()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.5)).color(c.permission).wrap().grow(1.0).min_w(0.0);
    row().key("trouble").w_full().gap(8.0).items_start().role("alert").label(said.to_owned()).child(icon).child(words.a11y_hidden())
}

/// A copy button of the page, which says so for a moment.
pub fn copies(key: &str, value: &str, page: &Page) -> Button {
    let id = key.to_owned();
    let copied = page.app.tools_page.copied.get(key).cloned().unwrap_or_default();
    copy_button(key, value, &copied, move |app: &mut Snowkite| app.tools_page.copied.entry(id.clone()).or_default())
}

fn use_it(app: &mut Snowkite, runner: &str, tool: &str, connection: Option<&str>, tx: &mut Tx) {
    let uses = choose_connection(preferences(app).tool_uses.as_ref(), runner, tool, connection);
    keep(app, Preferences { tool_uses: Some(uses), ..Preferences::default() }, tx);
}

fn shown_label(connection: &ToolConnection, at: usize) -> String {
    if connection.label.is_empty() { (words().panel.unnamed)((at + 1) as f64) } else { connection.label.clone() }
}

/// What there is to do first, then the lists. `name`: the tool's.
pub fn connections(page: &Page, tool: &ConnectedTool, name: &str, layer: &mut Vec<El>) -> (Vec<El>, Vec<El>) {
    let said = &words().panel;
    let only = <&[_; 1]>::try_from(&tool.connections[..]).ok().map(|[only]| only);
    let signs_in = tool.connections.iter().any(|one| one.waiting.is_some());
    let mut another = tool.tool.clone().filter(|_| !signs_in).map(|id| {
        let add = move |app: &mut Snowkite, tx: &mut Tx| {
            tell(app, &ClientMessage::AddTool { tool: id.clone(), account: None }, tx);
        };
        row().key("another").child(Button::new("panel-another", said.another).icon(icons::plus()).on_press(add).build(page.theme))
    });
    let (mut first, mut lists) = (vec![], vec![]);
    match only {
        Some(only) => {
            if only.waiting.is_some() || !matches!(only.status, ToolStatus::Connected | ToolStatus::Checking) {
                first.push(starts(sign_in(page, only, name)));
            }
        }
        None => {
            let rows = tool.connections.iter().enumerate().map(|(at, each)| connection(page, tool, each, name, at));
            let list = col().key("list").w_full().gap(2.0).role("list").label(said.connections).children(rows);
            lists.push(section("panel-connections", said.connections, [list].into_iter().chain(another.take()), page.theme));
        }
    }
    if let Some(way) = only.and_then(|only| only.way.as_ref()) {
        first.push(note(Some(icons::guard()), if *way == ConnectionWay::Key { said.own_key } else { said.own_command }, page.theme));
    }
    if only.is_none_or(|only| only.status == ToolStatus::Connected) {
        let title = if only.is_some() { said.used_by } else { said.who_opens };
        let rows: Vec<El> = (0..page.runners.len()).map(|at| runner(page, tool, only.is_some(), name, at, layer)).collect();
        let list = col().key("list").w_full().gap(2.0).role("list").label(title).children(rows);
        lists.push(section("panel-uses", title, [list, note(None, said.later, page.theme)].into_iter().chain(another), page.theme));
    }
    (first, lists)
}

/// An account or an agent, and what it uses: on or off with one connection, else which one.
fn runner(page: &Page, tool: &ConnectedTool, single: bool, name: &str, at: usize, layer: &mut Vec<El>) -> El {
    let c = &page.theme.colors;
    let said = &words().panel;
    let runner = &page.runners[at];
    let used = connection_for(tool, page.preferences.tool_uses.as_ref(), &runner.id);
    let (id, held, key) = (runner.id.clone(), tool.name.clone(), format!("use-{at}"));
    let control = if single {
        let change = move |app: &mut Snowkite, on: bool, tx: &mut Tx| use_it(app, &id, &held, (!on).then_some(NO_CONNECTION), tx);
        switch(key, (said.sees)(&runner.name, name), used.is_some()).on_change(change).build(page.theme)
    } else {
        let mut choices: Vec<Opt> = tool.connections.iter().enumerate().map(|(at, each)| Opt::new(each.id.clone(), shown_label(each, at))).collect();
        choices.push(Opt::new(NO_CONNECTION, said.none));
        let open = page.app.tools_page.choosing.as_deref() == Some(&runner.id);
        let choosing = id.clone();
        let menu = select(&key, &(said.opens)(&runner.name), choices, Some(used.map_or(NO_CONNECTION, |one| &one.id)), open).list_width(200.0);
        let menu = menu.on_open(move |app: &mut Snowkite, open, _| app.tools_page.choosing = open.then(|| choosing.clone()));
        row().w(144.0).shrink_by(0.0).child(menu.on_choose(move |app: &mut Snowkite, chosen, tx| use_it(app, &id, &held, Some(chosen), tx)).build(page.theme, layer))
    };
    let badge = runner.badge(28.0, 14.0, page.theme);
    let badge = if used.is_some() { badge } else { badge.opacity(0.45) };
    let name = text(runner.name.clone()).font(sizes::BODY).color(c.text).truncate().grow(1.0).min_w(0.0);
    row().w_full().min_h(44.0).gap(10.0).items_center().role("listitem").child(badge).child(name).child(control)
}

/// Why the last sign-in did not end well.
pub fn problem(connection: &ToolConnection, name: &str, theme: &Theme) -> Option<El> {
    let said = &words().panel;
    let problems = &said.connection_problems;
    let why = match connection.problem.as_ref()? {
        ConnectionProblem::Elsewhere => (said.signs_elsewhere)(name, connection.place.as_deref().unwrap_or_default()),
        ConnectionProblem::TimedOut => (problems.timed_out)(),
        ConnectionProblem::Refused => (problems.refused)(),
        ConnectionProblem::UnknownApp => (problems.unknown_app)(name),
        ConnectionProblem::KeyNeeded => (problems.key_needed)(name),
        // or a word this window does not know yet
        ConnectionProblem::Unreachable | ConnectionProblem::Other(_) => (problems.unreachable)(name),
    };
    Some(trouble(&why, theme))
}

/// The address of a sign-in, to open by hand: copied, never written.
fn link(page: &Page, connection: &ToolConnection, elsewhere: bool) -> Option<El> {
    let link = connection.waiting.as_ref()?.link.as_ref()?;
    let said = if elsewhere { words().panel.other_browser } else { words().panel.not_opened };
    let copy = copies(&format!("link-{}", connection.id), link, page).build(page.theme).shrink_by(0.0);
    Some(row().key("link").w_full().gap(12.0).items_center().child(note(None, said, page.theme).shrink()).child(copy))
}

/// What the only connection of a tool needs before it can be used.
fn sign_in(page: &Page, connection: &ToolConnection, name: &str) -> Vec<El> {
    let said = &words().panel;
    let does = |what: ConnectionDo| {
        let id = connection.id.clone();
        move |app: &mut Snowkite, tx: &mut Tx| connect(app, &id, what.clone(), tx)
    };
    if connection.waiting.is_some() {
        let wait = Button::new("panel-connect", said.waiting).tone(Tone::Primary).busy(true);
        let cancel = Button::new("panel-cancel", said.cancel).on_press(does(ConnectionDo::Cancel));
        return [full(wait, page.theme), full(cancel, page.theme)].into_iter().chain(link(page, connection, false)).collect();
    }
    match connection.status {
        ToolStatus::SignedOut if connection.way == Some(ConnectionWay::Key) => vec![trouble(&(said.bad_key)(name), page.theme)],
        ToolStatus::SignedOut | ToolStatus::Failed if connection.way == Some(ConnectionWay::Command) => {
            let start = Button::new("panel-start-again", said.start_again).icon(icons::refresh()).on_press(does(ConnectionDo::Login));
            vec![full(start, page.theme)]
        }
        ToolStatus::SignedOut => {
            let words = match &connection.problem {
                Some(ConnectionProblem::Elsewhere) => (said.go_there)(connection.place.as_deref().unwrap_or_default()),
                Some(_) => said.try_again.to_owned(),
                None => words().tools.connect.to_owned(),
            };
            let button = Button::new("panel-connect", words).tone(Tone::Primary).on_press(does(ConnectionDo::Login));
            let under = problem(connection, name, page.theme).unwrap_or_else(|| note(Some(icons::guard()), &(said.private)(name), page.theme));
            vec![full(button, page.theme), under]
        }
        ToolStatus::Failed => vec![full(again("panel-retry"), page.theme)],
        _ => vec![],
    }
}

/// Has every tool looked at once more.
pub fn again(key: &str) -> Button {
    let ask = |app: &mut Snowkite, tx: &mut Tx| {
        tell(app, &ClientMessage::Tools { again: true, list: false }, tx);
    };
    Button::new(key, words().panel.retry).icon(icons::refresh()).on_press(ask)
}

fn rename(app: &mut Snowkite, connection: &ToolConnection, tx: &mut Tx) {
    let mut edit = TextEdit::new(connection.label.clone());
    edit.set_selection(0, edit.text.len());
    app.tools_page.renaming = Some((connection.id.clone(), edit));
    tx.focus_when_shown("connection-name", true);
}

/// Keeps the name typed; one that cannot leave stays in its field.
fn renamed(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let Some((id, typed)) = app.tools_page.renaming.take() else { return false };
    let before = app.state.tools.state().into_iter().flat_map(|state| &state.connected).flat_map(|tool| &tool.connections).find(|one| one.id == id).map(|one| one.label.clone());
    if before.as_deref() != Some(js::trim(&typed.text)) && !tell(app, &ClientMessage::NameConnection { id: id.clone(), label: typed.text.clone() }, tx) {
        app.tools_page.renaming = Some((id, typed));
        return false;
    }
    true
}

fn name_field(page: &Page, connection: &ToolConnection, edit: &TextEdit, at: usize) -> El {
    let back = format!("connection-{}-rename", connection.id);
    let kept = back.clone();
    let field = Field::new("connection-name", words().panel.connection_name, edit).placeholder((words().panel.unnamed)((at + 1) as f64));
    let field = field.on_edit(|app: &mut Snowkite| &mut app.tools_page.renaming.get_or_insert_default().1).on_change(|app: &mut Snowkite, _| {
        let Some((_, edit)) = &mut app.tools_page.renaming else { return };
        if edit.preedit().is_none() && js::len(&edit.text) > MAX_LABEL {
            edit.replace_text(js::head(&edit.text, MAX_LABEL));
        }
    });
    let field = field.on_blur(|app: &mut Snowkite, tx| {
        renamed(app, tx);
    });
    let field = field.on_submit(move |app: &mut Snowkite, tx| {
        if renamed(app, tx) {
            tx.focus_when_shown(kept.clone(), true);
        }
    });
    let field = field.on_key(move |app: &mut Snowkite, event: &KeyEvent, tx| {
        let leaves = event.key == Key::Escape && app.tools_page.renaming.as_ref().is_some_and(|(_, edit)| edit.preedit().is_none());
        if leaves {
            app.tools_page.renaming = None;
            tx.focus_when_shown(back.clone(), true);
        }
        leaves
    });
    row().grow(1.0).min_w(0.0).child(field.build(page.theme))
}

/// One of several connections of a tool.
fn connection(page: &Page, tool: &ConnectedTool, each: &ToolConnection, name: &str, at: usize) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let said = &words().panel;
    let label = shown_label(each, at);
    let key = |end: &str| format!("connection-{}-{end}", each.id);
    let does = |what: ConnectionDo| {
        let id = each.id.clone();
        move |app: &mut Snowkite, tx: &mut Tx| connect(app, &id, what.clone(), tx)
    };
    let one = snowkite_core::state::tools::ShownTool { key: String::new(), tool: None, server: None, connected: Some(tool) };
    let mark = tool.tool.as_deref().or_else(|| page.mark(&one)).unwrap_or("server");
    let logo = el().size(28.0, 28.0).center().radius(14.0).border(1.0, c.tint_3).child(tool_mark(mark, 14.0, false, c.text)).a11y_hidden();
    let line = row().key("line").w_full().gap(10.0).items_center().child(logo);
    let line = match &page.app.tools_page.renaming {
        Some((id, edit)) if *id == each.id => line.child(name_field(page, each, edit, at)),
        _ => {
            let states = &words().tools.states;
            let state = match each.status {
                _ if each.waiting.is_some() => Some(waiting(states.busy, theme)),
                ToolStatus::Connected => None,
                ToolStatus::SignedOut => Some(stated(states.signed_out, Some(c.permission), theme)),
                ToolStatus::Failed => Some(stated(states.failed, Some(c.error), theme)),
                _ => Some(waiting(states.checking, theme)),
            };
            let shown = text(label.clone()).font(sizes::BODY).color(c.text).truncate().w_full();
            let line = line.child(col().grow(1.0).min_w(0.0).gap(2.0).child(shown).children(state));
            if each.waiting.is_some() {
                line.child(Button::new(key("cancel"), said.cancel).on_press(does(ConnectionDo::Cancel)).build(theme))
            } else {
                let signed_out = each.status == ToolStatus::SignedOut;
                let sign = signed_out.then(|| Button::new(key("connect"), words().tools.connect).on_press(does(ConnectionDo::Login)).build(theme));
                let own = each.clone();
                let name = icon_button(key("rename"), (said.rename)(&label), icons::pencil()).on_press(move |app: &mut Snowkite, tx: &mut Tx| rename(app, &own, tx)).build(theme);
                let icon = if signed_out { icons::close() } else { icons::logout() };
                let forget = icon_button(key("forget"), (said.forget)(&label), icon).on_press(does(ConnectionDo::Remove)).build(theme);
                line.children(sign).child(row().gap(4.0).child(name).child(forget))
            }
        }
    };
    let row = col().key(format!("connection-{}", each.id)).w_full().min_h(44.0).justify_center().py(6.0).gap(6.0).role("listitem").child(line);
    row.children(link(page, each, true)).children(problem(each, name, theme))
}
