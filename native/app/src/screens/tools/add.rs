//! A server of the user's own, by its address (`src/command/ServerDialog.tsx`).

use rune::{El, TextEdit, Tx, col, row};
use snowkite_core::protocol::{ClientMessage, Secret};
use snowkite_core::rules::custom_command::{MAX_CUSTOM_COMMAND, parse_custom_command};
use snowkite_core::rules::js;
use snowkite_core::rules::tools::{is_header_name, is_server_name, server_url};
use snowkite_core::rules::triggers::is_own_server;

use super::{close_panel, open_panel, tell, words};
use crate::Snowkite;
use crate::icons::tools::{Tile, tool_logo};
use crate::kit::sheet::labelled;
use crate::kit::{Button, Choice, Field, Tone, segmented};
use crate::screens::accounts::agents::command_error;
use crate::screens::shared::place;

const MAX_NAME: usize = 64;
const MAX_KEY: usize = 500;
const MAX_HEADER: usize = 100;

#[derive(Default)]
pub struct Adding {
    pub(super) name: TextEdit,
    pub(super) url: TextEdit,
    key: TextEdit,
    pub(super) header: TextEdit,
    /// run by a command of this computer, in place of an address
    by_command: bool,
    command: TextEdit,
    /// it was asked for once: what is wrong is said from then on
    tried: bool,
}

/// What was searched for, as a server may be named.
fn name_of(query: &str) -> String {
    let (mut name, mut left_out) = (String::new(), false);
    for c in query.to_lowercase().chars() {
        let kept = c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if kept || !left_out {
            name.push(if kept { c } else { '-' });
        }
        left_out = !kept;
    }
    name.trim_matches('-').to_owned()
}

pub fn open(app: &mut Snowkite, tx: &mut Tx) {
    let name = name_of(js::trim(&app.tools_page.query.text));
    start(app, Adding { name: TextEdit::new(name), ..Adding::default() }, tx);
}

/// One whose address is known.
pub fn open_address(app: &mut Snowkite, name: &str, url: &str, tx: &mut Tx) {
    start(app, Adding { name: TextEdit::new(name_of(name)), url: TextEdit::new(url), ..Adding::default() }, tx);
}

/// One whose command is known.
pub fn open_command(app: &mut Snowkite, name: &str, command: &str, tx: &mut Tx) {
    start(app, Adding { name: TextEdit::new(name_of(name)), by_command: true, command: TextEdit::new(command), ..Adding::default() }, tx);
}

fn start(app: &mut Snowkite, adding: Adding, tx: &mut Tx) {
    close_panel(app);
    app.tools_page.adding = Some(adding);
    tx.focus_when_shown("server-name", true);
}

fn close(app: &mut Snowkite, _: &mut Tx) {
    app.tools_page.adding = None;
}

/// What is wrong with a name.
fn bad_name(app: &Snowkite, name: &str) -> Option<&'static str> {
    let said = &words().server;
    let taken = |name: &str| app.state.tools.state().is_some_and(|state| state.servers.iter().any(|one| one.name == name) || state.connected.iter().any(|one| one.name == name));
    if !is_server_name(name) {
        Some(said.bad_name)
    } else if is_own_server(name) {
        Some(said.reserved)
    } else {
        taken(name).then_some(said.taken)
    }
}

fn submit(app: &mut Snowkite, tx: &mut Tx) {
    let Some(adding) = &mut app.tools_page.adding else { return };
    adding.tried = true;
    let said = |edit: &TextEdit| Some(js::trim(&edit.text).to_owned()).filter(|said| !said.is_empty());
    let name = js::trim(&adding.name.text).to_owned();
    let message = if adding.by_command {
        let command = said(&adding.command).filter(|line| parse_custom_command(line).is_ok());
        command.map(|command| ClientMessage::AddCommand { name: name.clone(), command: Secret(command) })
    } else {
        let key = said(&adding.key);
        let header = said(&adding.header).filter(|_| key.is_some());
        let url = server_url(&adding.url.text).filter(|_| header.as_deref().is_none_or(is_header_name));
        url.map(|url| ClientMessage::AddServer { name: name.clone(), url: Secret(url), key: key.map(Secret), header })
    };
    let Some(message) = message.filter(|_| bad_name(app, &name).is_none()) else { return };
    // it could not leave, which was said: what was typed stays
    if !tell(app, &message, tx) {
        return;
    }
    let page = &mut app.tools_page;
    (page.adding, page.query) = (None, TextEdit::default());
    open_panel(app, &format!("server:{name}"));
}

/// A space becomes a dash, and what is too long is cut.
fn named(app: &mut Snowkite, _: &mut Tx) {
    let Some(name) = app.tools_page.adding.as_mut().map(|adding| &mut adding.name).filter(|name| name.preedit().is_none()) else { return };
    if name.text.contains(js::is_space) || js::len(&name.text) > MAX_NAME {
        let clean = js::head(&name.text.replace(js::is_space, "-"), MAX_NAME);
        let caret = name.focus.min(clean.len());
        name.replace_text(clean);
        name.set_caret(caret);
    }
}

/// The panel where it is added.
pub fn panel(app: &Snowkite, adding: &Adding) -> El {
    let theme = &app.look.theme;
    let said = &words().server;
    let why = |wrong: Option<&'static str>| wrong.filter(|_| adding.tried);
    let label = |name: &str, field: El| labelled(name, field, None, theme);
    let name = Field::new("server-name", said.name, &adding.name).placeholder(said.name_example).error(why(bad_name(app, js::trim(&adding.name.text))));
    let name = name.on_edit(|app: &mut Snowkite| &mut app.tools_page.adding.get_or_insert_default().name).on_change(named).on_submit(submit).build(theme);
    let url = Field::new("server-url", said.url, &adding.url).placeholder(said.url_example).error(why(server_url(&adding.url.text).is_none().then_some(said.bad_url)));
    let url = url.on_edit(|app: &mut Snowkite| &mut app.tools_page.adding.get_or_insert_default().url).on_submit(submit).build(theme);
    let held = |edit: fn(&mut Adding) -> &mut TextEdit, most: usize| {
        move |app: &mut Snowkite, _: &mut Tx| {
            let edit = edit(app.tools_page.adding.get_or_insert_default());
            if js::len(&edit.text) > most {
                edit.replace_text(js::head(&edit.text, most));
            }
        }
    };
    let ways = segmented("server-way", said.ways, vec![Choice::new("address", said.way.address), Choice::new("command", said.way.command)], Some(usize::from(adding.by_command)));
    let ways = ways.on_choose(|app: &mut Snowkite, at, _| {
        let adding = app.tools_page.adding.get_or_insert_default();
        (adding.by_command, adding.tried) = (at == 1, false);
    });
    let fields = if adding.by_command {
        let wrong = parse_custom_command(&adding.command.text).err().map(command_error);
        let command = Field::new("server-command", said.command, &adding.command).code().placeholder(said.command_example).error(why(wrong));
        let command = command.on_edit(|app: &mut Snowkite| &mut app.tools_page.adding.get_or_insert_default().command);
        let command = command.on_change(held(|adding| &mut adding.command, MAX_CUSTOM_COMMAND)).on_submit(submit).build(theme);
        vec![labelled(said.command, command, why(wrong).is_none().then_some(said.command_hint), theme)]
    } else {
        let key = Field::new("server-key", said.key, &adding.key).secret().on_edit(|app: &mut Snowkite| &mut app.tools_page.adding.get_or_insert_default().key);
        let key = key.on_change(held(|adding| &mut adding.key, MAX_KEY)).on_submit(submit).build(theme);
        let typed = js::trim(&adding.header.text);
        let wrong = (!typed.is_empty() && !is_header_name(typed)).then_some(said.bad_header);
        let header = Field::new("server-header", said.header, &adding.header).placeholder("Authorization").error(why(wrong));
        let header = header.on_edit(|app: &mut Snowkite| &mut app.tools_page.adding.get_or_insert_default().header);
        let header = header.on_change(held(|adding| &mut adding.header, MAX_HEADER)).on_submit(submit).build(theme);
        let hint = why(wrong).is_none().then_some(said.header_hint);
        let header = (!js::trim(&adding.key.text).is_empty()).then(|| labelled(said.header, header, hint, theme));
        [label(said.url, url), labelled(said.key, key, Some(said.key_hint), theme)].into_iter().chain(header).collect()
    };
    let cancel = Button::new("server-cancel", said.cancel).tone(Tone::Quiet).on_press(close).build(theme);
    let add = Button::new("server-add", said.add).tone(Tone::Primary).on_press(submit).build(theme);
    let note = if adding.by_command { said.command_note } else { said.intro };
    let title = place::panel_title(Some(tool_logo(None, adding.by_command, Tile::Normal, theme)), said.title, note, theme);
    let inside = col().w_full().pt(20.0).gap(16.0).child(label(said.name, name)).child(row().child(ways.build(theme))).children(fields);
    let whole = col().key("server-panel").w_full().h_full().min_h(0.0).role("form").label(said.title);
    whole.child(place::panel_head("server", close, [cancel, add], theme)).child(title).child(place::panel_body("server", [inside]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_becomes_a_name_a_server_may_have() {
        for (typed, name) in [("Mon Outil", "mon-outil"), ("  é my_tool!! ", "my_tool"), ("a  /  b", "a-b"), ("a - b", "a---b"), ("été", "t")] {
            assert_eq!(name_of(typed), name);
        }
    }
}
