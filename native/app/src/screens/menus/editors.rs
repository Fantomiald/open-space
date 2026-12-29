//! A file opened in one of the code editors of this computer (`src/command/EditorMenu.tsx`).

use std::rc::Rc;

use rune::{El, Tx};
use snowkite_core::protocol::{ClientMessage, OpenTarget, OpenedFile};
use snowkite_core::words::t;

use super::{Item, MenuItems, menu_under};
use crate::kit::icon_button;
use crate::screens::shared::marks::can;
use crate::{Snowkite, icons};

pub type FileOf = Rc<dyn Fn(&Snowkite) -> OpenedFile>;

fn open(app: &mut Snowkite, session: &str, target: OpenTarget, file: &FileOf, tx: &mut Tx) {
    let message = ClientMessage::OpenIn { session_id: session.to_owned(), target, file: Some(file(app)) };
    app.act(tx, |desk| desk.send(&message));
}

/// A line for each editor found, nothing where a session is on another computer or none may be opened from here.
pub fn editor_items(app: &Snowkite, session: &str, file: &FileOf) -> Vec<Item> {
    let here = app.state.sessions().iter().any(|each| each.id == session && each.machine.is_none());
    if !here || !can(&app.state.store, "openIn", None) {
        return vec![];
    }
    let item = |(id, name): (&str, &str)| {
        let (session, file, target) = (session.to_owned(), file.clone(), OpenTarget::from(id));
        let item = Item::new((t().session.detail.open_in_editor)(name)).key(format!("open-{id}")).icon(icons::external_link());
        item.on_select(move |app: &mut Snowkite, tx| open(app, &session, target.clone(), &file, tx))
    };
    app.state.store.editors().iter().map(|editor| item((editor.id.as_str(), &editor.name))).collect()
}

/// The button that opens the file in the only editor there is, or a menu of them.
pub fn editor_button(app: &Snowkite, key: &str, session: &str, file: FileOf) -> Option<El> {
    let theme = &app.look.theme;
    let editors = app.state.store.editors();
    if editor_items(app, session, &file).is_empty() {
        return None;
    }
    if let [editor] = editors {
        let (session, target) = (session.to_owned(), OpenTarget::from(editor.id.as_str()));
        let button = icon_button(key.to_owned(), (t().session.detail.open_in_editor)(&editor.name), icons::external_link()).small();
        return Some(button.on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &session, target.clone(), &file, tx)).build(theme));
    }
    let words = t().session.detail.open_in;
    let session = session.to_owned();
    let button = icon_button(format!("{key}-trigger"), words, icons::external_link()).small().build(theme);
    Some(menu_under(key, button, move |app| editor_items(app, &session, &file).into_iter().fold(MenuItems::new(words), MenuItems::item)))
}
