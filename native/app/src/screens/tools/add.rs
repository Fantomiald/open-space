//! A server of the user's own, by its address (`src/command/ServerDialog.tsx`).

use rune::{Cx, El, TextEdit, TextStyle, Tx, col, text};
use snowkite_core::protocol::{ClientMessage, Secret};
use snowkite_core::rules::js;
use snowkite_core::rules::tools::{is_server_name, server_url};
use snowkite_core::rules::triggers::is_own_server;

use super::connections::note;
use super::{open_panel, tell, words};
use crate::Snowkite;
use crate::kit::{Button, Dialog, Field, Tone};
use crate::theme::sizes;

const MAX_NAME: usize = 64;

#[derive(Default)]
pub struct Adding {
    pub(super) name: TextEdit,
    pub(super) url: TextEdit,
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
    app.tools_page.adding = Some(Adding { name: TextEdit::new(name), ..Adding::default() });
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
    let (name, url) = (js::trim(&adding.name.text).to_owned(), server_url(&adding.url.text));
    let Some(url) = url.filter(|_| bad_name(app, &name).is_none()) else { return };
    // it could not leave, which was said: what was typed stays
    if !tell(app, &ClientMessage::AddServer { name: name.clone(), url: Secret(url) }, tx) {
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

pub fn dialog(app: &Snowkite, adding: &Adding, cx: &Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let said = &words().server;
    let why = |wrong: Option<&'static str>| wrong.filter(|_| adding.tried);
    let label = |name: &str, field: El| {
        let name = text(name.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).a11y_hidden();
        col().w_full().gap(6.0).child(name).child(field)
    };
    let name = Field::new("server-name", said.name, &adding.name).tall().placeholder(said.name_example).error(why(bad_name(app, js::trim(&adding.name.text))));
    let name = name.on_edit(|app: &mut Snowkite| &mut app.tools_page.adding.get_or_insert_default().name).on_change(named).on_submit(submit).build(theme);
    let url = Field::new("server-url", said.url, &adding.url).tall().placeholder(said.url_example).error(why(server_url(&adding.url.text).is_none().then_some(said.bad_url)));
    let url = url.on_edit(|app: &mut Snowkite| &mut app.tools_page.adding.get_or_insert_default().url).on_submit(submit).build(theme);
    let cancel = Button::new("server-cancel", said.cancel).tone(Tone::Quiet).on_press(close).build(theme);
    let add = Button::new("server-add", said.add).tone(Tone::Primary).on_press(submit).build(theme);
    let dialog = Dialog::new("server", said.title).child(note(None, said.intro, theme)).child(label(said.name, name)).child(label(said.url, url));
    dialog.actions([cancel, add]).on_close(close).build(theme, cx.window_size())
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
