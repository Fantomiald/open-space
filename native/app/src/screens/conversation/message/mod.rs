//! What can be done with a message (`src/command/MessageLayer.tsx`, `SelectionBubble.tsx`, `RewindDialog.tsx`,
//! `Quotes.tsx`): its buttons, its menu, a passage of it quoted. The menus and the dialogs are the `overlay` of the place.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

/// The menu, the bubble or the dialog that is open.
#[derive(Default)]
pub struct Messages {}

impl Place for Messages {}

/// The conversation a message is of.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    /// its field, where a quote goes: the session's id, or the draft of the pipeline
    pub field: &'a str,
    /// what it is called where a passage of it is quoted elsewhere
    pub name: &'a str,
    /// the session that can go back or be forked; none for what the agents of a pipeline say together
    pub session: Option<&'a str>,
    /// several people speak in it: a quote says whose words they are
    pub named: bool,
}

/// A message, as it is copied, quoted or sent to another session.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub id: u64,
    pub author: String,
    pub mine: bool,
    /// its Markdown
    pub text: String,
}

/// The conversation as drawn, with what a right click on a message and a passage selected in it open.
pub fn layer(_: &Atrium, _: Source, thread: El, _: &mut Cx<Atrium>) -> El {
    thread
}

/// The buttons of a message. `copies`: with the one that copies it, which a message of a session has elsewhere.
pub fn buttons(_: &Atrium, _: Source, _: &Message, _copies: bool, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The buttons at the end of the turn `turn`: copy its answer, ask it again and its versions (`last`), its menu.
pub fn turn_buttons(_: &Atrium, _: Source, _turn: u64, _last: bool, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The passages quoted in the message being written, over its field; none without any.
pub fn quotes(_: &Atrium, _field: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}
