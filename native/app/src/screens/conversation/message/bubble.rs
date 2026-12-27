//! What can be done with a passage selected in a conversation (`src/command/SelectionBubble.tsx`).

use std::cell::RefCell;
use std::time::Duration;

use rune::{Cursor, Cx, El, Key, KeyEvent, SelectedText, TextMark, TextSelection, Tx, TxHandler, row, text};
use rune_kit::headless;
use snowkite_core::words::t;

use super::menu::{destinations, hung};
use super::{Origin, Source, to_field};
use crate::kit::ring;
use crate::screens::menus::{MenuItems, menu_under};
use crate::theme::sizes;
use crate::{Snowkite, icons};

const KEY: &str = "selection-bubble";
/// Its first button, which has the keyboard when it comes in it.
const QUOTE: &str = "selection-quote";
/// Between it and the passage, and the edges of the conversation.
const GAP: f32 = 8.0;

/// The passage selected.
pub(super) struct Picked {
    window: Option<String>,
    origin: Origin,
    /// the key of the list it is in
    list: String,
    text: String,
    /// who said it; empty when several did
    author: String,
    /// how large the bubble is, once it was laid out
    size: Option<(f32, f32)>,
    /// the keyboard, or its menu, takes the selection away: from then on this is what is left of it
    held: Held,
    marks: Vec<TextMark>,
    /// the lines of the passage when it was last seen selected
    // ponytail: they do not follow a scroll while the keyboard is in the bubble; Rune gives no place for a mark
    lines: RefCell<Vec<[f32; 4]>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Held {
    No,
    /// the keyboard, or the menu, is in it
    In,
    /// it is on its way, in or out, since this time on the window's clock
    Between(f64),
}

/// How long the keyboard takes at most from its list, or its menu, to the bubble, in seconds.
const BETWEEN: f64 = 0.3;

/// A passage of `list` was selected; nothing is offered for one that is empty.
pub fn pick(app: &mut Snowkite, source: Source, list: &str, selection: &TextSelection, text: &str, author: &str, tx: &Tx) {
    let text = text.trim();
    app.messages.picked = (!text.is_empty()).then(|| {
        Box::new(Picked {
            window: tx.window_key().map(str::to_owned),
            origin: source.into(),
            list: list.to_owned(),
            text: text.to_owned(),
            author: author.to_owned(),
            size: None,
            held: Held::No,
            marks: selection.texts().iter().filter(|text| text.is_selected()).map(SelectedText::mark).collect(),
            lines: RefCell::default(),
        })
    });
}

/// Nothing is selected any more; true when something was. The bubble stays while the keyboard is in it.
pub fn unpick(app: &mut Snowkite) -> bool {
    app.messages.picked.take_if(|picked| picked.held == Held::No).is_some()
}

/// The bubble goes once the keyboard left it, and its menu.
pub(super) fn left(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let (inside, now) = (app.menus.is_open() || tx.focus_within(KEY), tx.clock());
    let gone = |picked: &mut Box<Picked>| {
        let held = picked.held;
        if held == Held::No || picked.window.as_deref() != tx.window_key() {
            return false;
        }
        picked.held = match held {
            _ if inside => Held::In,
            Held::In => Held::Between(now),
            held => held,
        };
        if let Held::Between(since) = picked.held {
            tx.wake_after(Duration::from_secs_f64(BETWEEN));
            return now - since >= BETWEEN;
        }
        false
    };
    app.messages.picked.take_if(gone).is_some()
}

/// Tab goes from the conversation to the bubble over it; false without one.
pub fn into(app: &mut Snowkite, list: &str, tx: &mut Tx) -> bool {
    let Some(picked) = app.messages.picked.as_mut().filter(|picked| picked.list == list && picked.window.as_deref() == tx.window_key()) else { return false };
    picked.held = Held::Between(tx.clock());
    tx.focus(QUOTE, true);
    true
}

pub(super) fn done(app: &mut Snowkite, tx: &mut Tx) -> Option<Picked> {
    tx.clear_text_selection();
    app.messages.picked.take().map(|picked| *picked)
}

fn quote(app: &mut Snowkite, tx: &mut Tx) {
    let Some(Picked { origin, text, author, .. }) = done(app, tx) else { return };
    let from = Some(author.as_str()).filter(|author| origin.named && !author.is_empty());
    let ((), effects) = app.state.edit(|state, effects| state.thread.quotes.quote(&origin.field, &text, from, effects));
    app.apply(effects, tx);
    to_field(&origin.field, tx);
}

/// Over the first line of the passage, under its last one without the room; none while it is scrolled away.
pub(super) fn bubble(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let picked = app.messages.picked.as_ref().filter(|picked| picked.window.as_deref() == cx.window_key())?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.message;
    let selected = cx.selection_rects();
    if !selected.is_empty() {
        picked.lines.replace(selected);
    } else if picked.held == Held::No {
        return None;
    }
    if picked.held != Held::No {
        cx.mark_texts(picked.marks.iter().cloned());
    }
    let lines = picked.lines.borrow();
    let (first, last) = (lines.first()?, lines.last()?);
    let [left, top, width, height] = cx.window_layout(&picked.list)?;
    let (w, h) = picked.size.unwrap_or_default();
    let under = first[1] - h - GAP < top;
    let line = if under { last } else { first };
    if line[1] + line[3] < top || line[1] > top + height {
        return None;
    }
    let y = if under { line[1] + line[3] + GAP } else { line[1] - h - GAP };
    let x = (line[0] + line[2] / 2.0 - w / 2.0).min(left + width - GAP - w).max(left + GAP);

    let button = |key: &str, name: &'static str, icon: El, press: TxHandler| {
        let body = row().key(key.to_owned()).h(28.0).px(10.0).gap(6.0).items_center();
        let body = body.radius(sizes::RADIUS_SM).hover_fill(c.tint_2).cursor(Cursor::Pointer);
        let words = text(name).font(sizes::SMALL).color(c.text).a11y_hidden();
        let body = ring(body.child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted)).child(words), theme);
        headless::Button::new(body).label(name).on_press(press).build()
    };
    let copy = |app: &mut Snowkite, tx: &mut Tx| {
        if let Some(picked) = done(app, tx) {
            tx.copy(picked.text);
        }
    };
    let (text, origin, list) = (picked.text.clone(), picked.origin.clone(), picked.list.clone());
    let hold = |app: &mut Snowkite, _: &mut Tx| {
        if let Some(picked) = &mut app.messages.picked {
            picked.held = Held::In;
        }
    };
    let send = menu_under("selection-send", button("selection-send-trigger", words.send_to_short, icons::forward(), TxHandler::new(hold)), move |app: &Snowkite| {
        hung(destinations(app, &text, &origin).into_iter().fold(MenuItems::new(t().session.message.more), MenuItems::item))
    });
    // Escape leaves the passage, and the keyboard where it was
    let keys = move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
        let leaves = event.key == Key::Escape;
        if leaves {
            done(app, tx);
            tx.focus(list.clone(), false);
        }
        leaves
    };
    let ground = row().key(KEY).role("toolbar").label(words.selection).absolute(x.round(), y.round()).padding(4.0).gap(2.0).items_center();
    let ground = ground.radius(sizes::RADIUS_LG).fill(c.field).border(sizes::BORDER, c.line).keeps_text_selection().on_key(keys);
    let ground = theme.menu.iter().fold(ground, |ground, shadow| ground.box_shadow(*shadow));
    let ground = ground
        .child(button(QUOTE, words.quote, icons::quote(), TxHandler::new(quote)))
        .child(button("selection-copy", words.copy, icons::copy(), TxHandler::new(copy)))
        .child(send);
    let ground = ground.on_layout_tx(|app: &mut Snowkite, [_, _, w, h], tx| match &mut app.messages.picked {
        Some(picked) if picked.size != Some((w, h)) => picked.size = Some((w, h)),
        _ => tx.live_only(),
    });
    // laid out once before it is seen, to know its size
    Some(if picked.size.is_none() { ground.opacity(0.0) } else { ground })
}
