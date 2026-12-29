use rune::{El, Key, KeyEvent, TextEdit, Tx, col, row, text, text_input};
use snowkite_core::words::t;

use crate::kit::{digits, icon_button};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Typed,
    Next,
    Previous,
    Close,
}

pub struct SearchBar<'a> {
    pub key: &'a str,
    pub label: &'a str,
    pub edit: &'a TextEdit,
    pub position: Option<(usize, usize)>,
}

impl SearchBar<'_> {
    pub fn build(
        self,
        theme: &Theme,
        edit_of: impl Fn(&mut Snowkite) -> Option<&mut TextEdit> + Clone + 'static,
        act: impl Fn(&mut Snowkite, Act, &mut Tx) + Clone + 'static,
    ) -> El {
        let c = &theme.colors;
        let words = &t().session.search;
        let count = match self.position {
            Some((at, all)) => (words.position)(at as f64, all as f64),
            None if self.edit.text.trim().is_empty() => String::new(),
            None => words.none.to_owned(),
        };
        let (typed, keys) = (act.clone(), act.clone());
        let edited = edit_of.clone();
        let field = text_input(self.edit, sizes::BODY)
            .key("query")
            .label(self.label)
            .placeholder(self.label, c.text_muted)
            .w_full()
            .color(c.text)
            .single_line()
            .on_edit_opt(edited)
            .on_input_change(move |app, tx| typed(app, Act::Typed, tx));
        let on_key = move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            // during a composition, Enter and Escape are its own
            if edit_of(app).is_none_or(|edit| edit.preedit().is_some()) {
                return false;
            }
            let asked = match event.key {
                Key::Enter if event.mods.shift => Act::Previous,
                Key::Enter => Act::Next,
                Key::Escape => Act::Close,
                _ => return false,
            };
            keys(app, asked, tx);
            true
        };
        let alone = self.position.is_none_or(|(_, all)| all < 2);
        let button = |key: &str, name: &str, help: &str, icon: El, asked: Act| {
            let act = act.clone();
            icon_button(key, name, icon).small().help(help).disabled(asked != Act::Close && alone).on_press(move |app: &mut Snowkite, tx: &mut Tx| act(app, asked, tx)).build(theme)
        };
        let count = col()
            .key("found-status")
            .role("status")
            .label(count.clone())
            // in a narrow column the words being typed come first
            .w(66.0)
            .min_w(0.0)
            .shrink()
            .items_end()
            .child(digits(text(count).key("found-count").font(sizes::SMALL).color(c.text_muted)).truncate().a11y_hidden());
        row()
            .key(self.key.to_owned())
            .role("search")
            .label(self.label)
            .w_full()
            .h(41.0)
            .shrink_by(0.0)
            .pl(sizes::SPACE_3)
            .pr(sizes::SPACE_2)
            .gap(sizes::SPACE_1)
            .items_center()
            .fill(c.field)
            .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
            .child(icons::sized(icons::search(), sizes::ICON_MD).color(c.text_muted))
            .child(col().grow(1.0).min_w(64.0).px(sizes::SPACE_2).on_key_preview(on_key).child(field))
            .child(count)
            .child(button("found-previous", words.previous, words.previous_title, icons::chevron_up(), Act::Previous))
            .child(button("found-next", words.next, words.next_title, icons::chevron_down(), Act::Next))
            .child(button("found-close", words.close, words.close_title, icons::close(), Act::Close))
    }
}
