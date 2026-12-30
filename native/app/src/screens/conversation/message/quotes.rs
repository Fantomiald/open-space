//! The passages quoted in the message being written (`src/command/Quotes.tsx`).

use rune::{Cx, El, Tx, col, el, row, text};
use snowkite_core::words::t;

use super::to_field;
use crate::kit::icon_button;
use crate::screens::composer::r#box as message_box;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

pub const THUMBNAIL: (f32, f32) = (56.0, 40.0);

/// An element of a web page shown to the agent: its picture, when there is one, and its name.
pub fn element_card(key: String, name: String, picture: Option<El>, theme: &Theme) -> El {
    let c = &theme.colors;
    let line = |said: String, ink| text(said).font(sizes::SMALL).color(ink).truncate().w_full();
    let mark = || icons::sized(icons::point(), sizes::ICON_SM).color(c.text_muted);
    let (width, height) = THUMBNAIL;
    let frame = el().size(width, height).center().radius(sizes::RADIUS_SM).clip_rounded(sizes::RADIUS_SM).fill(c.tint_2).child(picture.unwrap_or_else(mark));
    let body = col().grow(1.0).min_w(0.0).child(line(t().session.message.element.to_owned(), c.text_muted)).child(line(name, c.text));
    row().key(key).role("listitem").w_full().gap(10.0).padding(6.0).items_center().radius(sizes::RADIUS_MD).fill(c.tint_2).child(frame).child(body)
}

/// The passages quoted in the message being written, over its field; none without any.
pub fn quotes(app: &Snowkite, field: &str, _: &mut Cx<Snowkite>) -> Option<El> {
    let quotes = app.state.thread.quotes.of(field);
    if quotes.is_empty() {
        return None;
    }
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.message;
    let items = quotes.iter().map(|quote| {
        let (of, id, picture) = (field.to_owned(), quote.id, quote.picture);
        let off = icon_button(format!("unquote-{id}"), words.unquote, icons::close()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            let ((), effects) = app.state.edit(|state, effects| state.thread.quotes.unquote(&of, id, effects));
            app.apply(effects, tx);
            app.message_box.remove_files(&of, picture.as_slice());
            // the button is gone: back to what is being written
            to_field(&of, tx);
        });
        if let Some(name) = &quote.element {
            let picture = quote.picture.and_then(|number| message_box::thumbnail(app, field, number, THUMBNAIL));
            return element_card(format!("quote-{id}"), name.clone(), picture, theme).child(off.build(theme));
        }
        let from = quote.from.as_ref().map_or_else(|| words.quoted.to_owned(), |from| (words.message_of)(from));
        let line = |said: String, ink| text(said).font(sizes::SMALL).color(ink).truncate().w_full();
        let said = quote.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let body = col().grow(1.0).min_w(0.0).child(line(from, c.text_muted)).child(line(said, c.text));
        let icon = if quote.from.is_some() { icons::message() } else { icons::quote() };
        row()
            .key(format!("quote-{id}"))
            .role("listitem")
            .w_full()
            .gap(10.0)
            .pl(10.0)
            .pr(6.0)
            .py(6.0)
            .items_center()
            .radius(sizes::RADIUS_MD)
            .fill(c.tint_2)
            .child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted))
            .child(body)
            .child(off.build(theme))
    });
    Some(col().key("quotes").role("list").label(words.quoted).w_full().gap(4.0).px(8.0).pt(8.0).children(items))
}
