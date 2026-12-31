//! What is typed: a line, several lines, a number.

use std::ops::RangeInclusive;
use std::rc::Rc;

use rune::{El, Key, Mods, TextEdit, Tx, auto_grow, col, row, text};
use rune_kit::headless::text_field::TextField;
use snowkite_core::rules::js;

use crate::icons;
use crate::theme::{Theme, sizes};

/// A text field: `Field::new("name", words.name, &self.name).on_edit(|app: &mut Snowkite| &mut app.crew.name).build(&theme)`.
///
/// The field has its key, for `tx.focus`; the box round it `<key>-box`.
pub struct Field {
    key: String,
    name: String,
    placeholder: String,
    icon: Option<El>,
    after: Option<El>,
    rows: Option<(usize, usize)>,
    code: bool,
    search: bool,
    bare: bool,
    whole: bool,
    disabled: bool,
    error: Option<String>,
    edit: TextEdit,
    /// a number and its bounds
    number: Option<[f64; 3]>,
    dress: Vec<Box<dyn FnOnce(TextField) -> TextField>>,
}

impl Field {
    /// `name` is read out: write it beside the field as well.
    pub fn new(key: impl Into<String>, name: impl Into<String>, edit: &TextEdit) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            placeholder: String::new(),
            icon: None,
            after: None,
            rows: None,
            code: false,
            search: false,
            bare: false,
            whole: false,
            disabled: false,
            error: None,
            edit: edit.clone(),
            number: None,
            dress: vec![],
        }
    }

    fn with(mut self, dress: impl FnOnce(TextField) -> TextField + 'static) -> Self {
        self.dress.push(Box::new(dress));
        self
    }

    pub fn placeholder(mut self, words: impl Into<String>) -> Self {
        self.placeholder = words.into();
        self
    }

    /// Inside its box, before what is typed.
    pub fn icon(mut self, icon: El) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Inside its box, after what is typed: a button, a unit.
    pub fn after(mut self, after: El) -> Self {
        self.after = Some(after);
        self
    }

    /// Several lines: as tall as `least` of them, then as what is typed, up to `most`. Enter goes to the next line, Tab
    /// to the next control.
    pub fn rows(mut self, least: usize, most: usize) -> Self {
        self.rows = Some((least, most));
        self
    }

    /// In the font of code.
    pub fn code(mut self) -> Self {
        self.code = true;
        self
    }

    /// What a list is searched with: said as such, after its icon.
    pub fn search(mut self) -> Self {
        self.search = true;
        self.icon(icons::search())
    }

    /// The line at the top of a menu that is searched: the menu is its box.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// All of it is picked when it gets the keyboard: a value to replace.
    pub fn picked_whole(mut self) -> Self {
        self.whole = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// What is wrong with what is typed, written under it.
    pub fn error(mut self, why: Option<impl Into<String>>) -> Self {
        self.error = why.map(Into::into);
        self
    }

    /// Hides what is typed: a key, a password.
    pub fn secret(self) -> Self {
        self.with(|field| field.secure(true))
    }

    /// Where what is typed is kept. Without it the field takes nothing.
    pub fn on_edit<S: 'static>(self, edit: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static) -> Self {
        self.with(|field| field.on_edit(edit))
    }

    pub fn on_change<S: 'static>(self, change: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.with(|field| field.on_change(change))
    }

    /// Enter, or Cmd+Enter where Enter goes to the next line.
    pub fn on_submit<S: 'static>(self, submit: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.with(|field| field.on_submit(submit))
    }

    /// The keyboard went elsewhere.
    pub fn on_blur<S: 'static>(self, blur: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.with(|field| field.on_blur(blur))
    }

    /// The keyboard came, or went elsewhere in the window.
    pub fn on_focus_change<S: 'static>(self, change: impl Fn(&mut S, bool, &mut Tx) + 'static) -> Self {
        self.with(|field| field.on_focus_change(change))
    }

    /// Before the field reads them: true for one that was taken.
    pub fn on_key<S: 'static>(self, key: impl Fn(&mut S, &rune::KeyEvent, &mut Tx) -> bool + 'static) -> Self {
        self.with(|field| field.on_key(key))
    }

    pub fn build(self, theme: &Theme) -> El {
        let c = &theme.colors;
        let style = if self.code { sizes::CODE } else { sizes::BODY };
        let mut field = match self.rows {
            Some(_) => TextField::area(&self.edit, style).return_inserts_newline(true).indent_with_tab(false),
            None => TextField::input(&self.edit, style),
        };
        field = field.key(self.key.clone()).label(self.name).placeholder(self.placeholder, c.text_faint).disabled(self.disabled).invalid(self.error.is_some());
        if let Some(why) = &self.error {
            field = field.error(why.clone());
        }
        let mut input = self.dress.into_iter().fold(field, |field, dress| dress(field)).build().color(c.text).no_focus_ring();
        if let Some([value, from, to]) = self.number {
            input = input.role("spinbutton").range_value(value, from, to).range_step(1.0);
        }
        if self.search {
            input = input.role("searchbox").spellcheck(false);
        }
        if self.whole {
            input = input.select_all_on_focus(true);
        }
        if self.bare {
            let icon = self.icon.map(|icon| icons::sized(icon, sizes::ICON_SM).color(c.text_muted));
            let line = row().key(format!("{}-box", self.key)).role("textbox").w_full().h(sizes::HEIGHT_LARGE).px(12.0).gap(8.0).items_center();
            return line.children(icon).child(input.grow(1.0).min_w(0.0)).children(self.after);
        }
        let mut body = row().role("textbox").w_full().min_h(sizes::HEIGHT).px(10.0).gap(6.0).radius(sizes::RADIUS_MD).fill(c.field);
        body = match self.rows {
            // of one line, as high as the others
            Some((least, most)) => body.py(if least == 1 { 4.0 } else { 6.0 }).items_start().child(col().grow(1.0).min_w(0.0).child(auto_grow(input.w_full(), least, most))),
            None => {
                let icon = self.icon.map(|icon| icons::sized(icon, sizes::ICON_SM).color(c.text_muted));
                body.items_center().children(icon).child(input.grow(1.0).min_w(0.0))
            }
        };
        body = body.children(self.after).border(1.0, if self.error.is_some() { c.error } else { c.line });
        if self.disabled {
            body = body.opacity(0.4);
        }
        let lit = if self.error.is_some() { c.error } else { c.accent };
        let body = super::field_focus(body, lit).key(format!("{}-box", self.key)).shrink();
        match self.error {
            None => body,
            Some(why) => {
                let why = text(why).key(format!("{}-error", self.key)).font(sizes::SMALL).color(c.error).wrap();
                col().w_full().shrink().gap(4.0).child(body).child(TextField::error_live_region(why).a11y_hidden())
            }
        }
    }
}

/// What a number field keeps of what is typed: `text` when it is a whole number within bounds, else what there was
/// before the typing. `before`: the value when the typing began; `current`: the one of now.
pub fn typed_number(text: &str, bounds: &RangeInclusive<u64>, fallback: u64, before: Option<u64>, current: Option<u64>) -> Option<u64> {
    let whole = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    match text.parse().ok().filter(|value| whole && bounds.contains(value)) {
        Some(value) => Some(value),
        None => before.or(current.map(|_| fallback)),
    }
}

/// What a number field keeps from one frame to the next: a field of the screen that draws it.
#[derive(Clone, Default)]
pub struct Typed {
    edit: TextEdit,
    /// the value last written in the field, none once it was left
    shown: Option<String>,
    typing: bool,
    before: Option<u64>,
}

impl Typed {
    pub fn text(&self) -> &str {
        &self.edit.text
    }

    /// Shows `value` unless something is being typed. Rune asks for the field again between a key and `on_change`, so a
    /// value already shown is not written twice.
    fn follow(&mut self, value: &str) {
        if !self.typing && self.shown.as_deref() != Some(value) {
            self.shown = Some(value.to_owned());
            if self.edit.text != value {
                self.edit.replace_text(value);
            }
        }
    }

    fn left(&mut self) {
        (self.typing, self.shown) = (false, None);
    }

    fn began(&mut self, value: Option<u64>) {
        if !self.typing {
            (self.typing, self.before) = (true, value);
        }
    }
}

type Kept<S> = dyn for<'a> Fn(&'a mut S) -> &'a mut Typed;

/// A whole number within bounds. What is typed stays in the field until it is left; only a number within bounds is told,
/// and what there was before comes back otherwise.
pub struct NumberField {
    field: Field,
    value: Option<u64>,
    bounds: RangeInclusive<u64>,
    fallback: u64,
}

impl NumberField {
    /// `fallback`: what is in effect when there is no value, shown as if it was one, so that the arrows start from it.
    pub fn new(key: &str, name: &str, typed: &Typed, value: Option<u64>, bounds: RangeInclusive<u64>, fallback: u64) -> Self {
        let mut shown = typed.clone();
        shown.follow(&value.unwrap_or(fallback).to_string());
        Self { field: Field::new(key, name, &shown.edit), value, bounds, fallback }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.field = self.field.disabled(disabled);
        self
    }

    /// `kept` is where the `Typed` given to `new` lives.
    pub fn on_change<S: 'static>(mut self, kept: impl for<'a> Fn(&'a mut S) -> &'a mut Typed + 'static, change: impl Fn(&mut S, Option<u64>, &mut Tx) + 'static) -> Self {
        let Self { value, fallback, .. } = self;
        let bounds = self.bounds.clone();
        let (kept, change): (Rc<Kept<S>>, _) = (Rc::new(kept), Rc::new(change));
        let shown = value.unwrap_or(fallback);
        let (edit, typed, left, stepped) = (kept.clone(), kept.clone(), kept.clone(), kept);
        let (told, step) = (change.clone(), change);
        let steps = bounds.clone();
        self.field = self
            .field
            .on_edit(move |state: &mut S| {
                let typed = edit(state);
                typed.follow(&shown.to_string());
                &mut typed.edit
            })
            .on_change(move |state: &mut S, tx| {
                let typed = typed(state);
                typed.began(value);
                let kept = typed_number(&typed.edit.text, &bounds, fallback, typed.before, value);
                if kept != value {
                    told(state, kept, tx);
                }
            })
            .on_blur(move |state: &mut S, _| left(state).left())
            .on_key(move |state: &mut S, event, tx| {
                if event.mods != Mods::default() {
                    return false;
                }
                let typed = stepped(state);
                // from the text, not from the value drawn: two keys may come before the next frame
                let from = typed.edit.text.parse().ok().filter(|from| steps.contains(from)).unwrap_or(shown);
                let to = match event.key {
                    Key::Up => from.saturating_add(1),
                    Key::Down => from.saturating_sub(1),
                    _ => return false,
                };
                let to = to.clamp(*steps.start(), *steps.end());
                typed.left();
                typed.follow(&to.to_string());
                if to != from || value.is_none() {
                    step(state, Some(to), tx);
                }
                true
            });
        self
    }

    pub fn build(self, theme: &Theme) -> El {
        let (from, to) = (*self.bounds.start() as f64, *self.bounds.end() as f64);
        let value = self.value.unwrap_or(self.fallback) as f64;
        col().w(88.0).child(Field { number: Some([value, from, to]), ..self.field }.build(theme))
    }
}

/// A field from one frame to the next: what is typed, and the value of the draft it was last made to say.
#[derive(Clone, Default)]
pub struct Typing {
    pub edit: TextEdit,
    said: Option<String>,
}

impl Typing {
    /// Says the draft's value when it is not the one it said last: undone, or changed elsewhere.
    pub fn follow(&mut self, value: &str) {
        if self.said.as_deref() != Some(value) {
            self.said = Some(value.to_owned());
            if self.edit.text != value {
                self.edit.replace_text(value);
            }
        }
    }

    /// What was typed made this value of it. `loose`: the field may say more than its value, as an empty line just begun.
    pub fn typed(&mut self, loose: bool, value: &str) {
        if loose {
            self.said = Some(value.to_owned());
        } else {
            self.said = None;
            self.follow(value);
        }
    }

    /// The field was left: a number says what is kept of it.
    pub fn left(&mut self) {
        self.said = None;
    }
}

/// Takes what is typed past `most` UTF-16 units off, as a field of the page does; not while a letter is composed.
pub fn cut(edit: &mut TextEdit, most: usize) {
    if edit.preedit().is_none() && js::len(&edit.text) > most {
        edit.replace_text(js::head(&edit.text, most));
    }
}
