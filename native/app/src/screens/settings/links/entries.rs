//! The rows where keys are typed (`SecretRows`, `src/command/SecretPrompt.tsx`), as many as needed. A block of
//! `NAME=value` lines pasted in any field fills them at once; a value of several other lines stays whole, and shows as
//! its count of lines.

use rune::{ClipboardContent, El, TextEdit, Tx, col, row, text};
use rune_kit::headless::text_field::TextField;
use snowkite_core::rules::js;
use snowkite_core::words::t;

use super::look::Look;
use crate::kit::{Button, Tone, icon_button};
use crate::screens::questions::peek;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// `MAX_SECRET_LENGTH`, shared/secrets.ts: longer, the server drops it.
pub const MAX_VALUE: usize = 20_000;

#[derive(Default)]
pub struct Entry {
    /// none has another's
    id: u64,
    name: TextEdit,
    value: TextEdit,
    /// a value of several lines, which its field cannot hold
    whole: Option<String>,
}

impl Entry {
    pub fn name(&self) -> &str {
        js::trim(&self.name.text)
    }

    pub fn value(&self) -> &str {
        self.whole.as_deref().unwrap_or(&self.value.text)
    }

    fn put(&mut self, value: &str) {
        self.value = TextEdit::default();
        self.whole = value.contains('\n').then(|| value.to_owned());
        if self.whole.is_none() {
            self.value.replace_text(value);
        }
    }
}

/// `isSecretName`, shared/secrets.ts: a name an environment variable can have.
pub fn is_name(name: &str) -> bool {
    let known = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    name.len() <= 100 && name.bytes().all(known) && name.starts_with(|first: char| !first.is_ascii_digit())
}

/// The entries of a block copied from a `.env`; none when the text is not one (`parseEnvBlock`).
pub fn parse_block(pasted: &str) -> Option<Vec<(String, String)>> {
    let lines = pasted.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
    let read = |line: &str| {
        let bare = line.strip_prefix("export").filter(|rest| rest.starts_with(char::is_whitespace)).map_or(line, str::trim_start);
        let (name, value) = bare.split_once('=')?;
        let (name, value) = (name.trim_end(), value.trim_start());
        let quoted = ['"', '\''].iter().find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote));
        is_name(name).then(|| (name.to_owned(), quoted.unwrap_or(value).to_owned()))
    };
    let entries: Vec<_> = lines.map(read).collect::<Option<_>>()?;
    (!entries.is_empty()).then_some(entries)
}

#[derive(Default)]
pub struct Entries {
    pub rows: Vec<Entry>,
    last: u64,
}

impl Entries {
    /// One row, for this name if any.
    pub fn new(name: &str) -> Self {
        let mut all = Self::default();
        all.add(name, "");
        all
    }

    fn add(&mut self, name: &str, value: &str) {
        self.last += 1;
        let mut entry = Entry { id: self.last, ..Entry::default() };
        entry.name.replace_text(name);
        entry.put(value);
        self.rows.push(entry);
    }

    fn row(&mut self, id: u64) -> Option<&mut Entry> {
        self.rows.iter_mut().find(|row| row.id == id)
    }

    /// Takes a paste its field could not hold as it is: false for the others.
    fn paste(&mut self, id: u64, in_value: bool, pasted: &str) -> bool {
        if let Some(block) = parse_block(pasted) {
            self.rows.retain(|row| row.id != id && (!row.name.text.is_empty() || !row.value().is_empty()) && !block.iter().any(|(name, _)| *name == row.name.text));
            block.iter().for_each(|(name, value)| self.add(name, value));
            return true;
        }
        let whole = pasted.replace("\r\n", "\n").replace('\r', "\n");
        let whole = whole.trim();
        let several = in_value && whole.contains('\n');
        if several && let Some(row) = self.row(id) {
            row.put(whole);
        }
        several
    }
}

/// Where the rows are kept: none once their form is closed.
type Of = fn(&mut Snowkite) -> Option<&mut Entries>;

/// The rows; `fixed`: the one there is has its name for good, and none is added.
pub fn rows(entries: &Entries, fixed: bool, of: Of, submit: fn(&mut Snowkite, &mut Tx), look: Look) -> El {
    let words = &t().composer.secrets;
    let c = &look.theme.colors;
    let several = entries.rows.len() > 1;
    let drawn = entries.rows.iter().map(|entry| {
        let id = entry.id;
        let value_name = (words.value_of)(if entry.name.text.is_empty() { words.name } else { &entry.name.text });
        let name = if fixed {
            let name = text(entry.name.text.clone()).font(sizes::SMALL.mono()).color(c.text_muted).truncate();
            row().w_full().h(sizes::HEIGHT).px(10.0).items_center().radius(sizes::RADIUS_MD).fill(c.canvas).border(1.0, c.line).child(name)
        } else {
            let wrong = !entry.name().is_empty() && !is_name(entry.name());
            let field = TextField::input(&entry.name, sizes::SMALL.mono()).key(format!("entry-{id}-name")).label(words.name).placeholder(words.name_placeholder, c.text_faint);
            let field = field.on_edit_opt(move |app: &mut Snowkite| Some(&mut of(app)?.row(id)?.name)).invalid(wrong);
            boxed(field.on_submit(submit), None, wrong, taking(of, id, false), look)
        };
        let value = if let Some(whole) = &entry.whole {
            let said = (words.lines)(whole.split('\n').count() as f64);
            let clear = icon_button(format!("entry-{id}-clear"), words.clear_value, icons::close()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                if let Some(row) = of(app).and_then(|all| all.row(id)) {
                    row.put("");
                    tx.focus_when_shown(format!("entry-{id}-value"), false);
                }
            });
            let ground = row().w_full().h(sizes::HEIGHT).pl(12.0).pr(2.0).items_center().radius(sizes::RADIUS_SM).fill(c.canvas).border(1.0, c.border);
            let said = text(said).font(sizes::BODY).color(c.text_muted).truncate().grow(1.0).min_w(0.0);
            ground.role("group").label(value_name).child(said).child(clear.build(look.theme))
        } else {
            let field = TextField::input(&entry.value, sizes::BODY).key(format!("entry-{id}-value")).label(value_name).placeholder(words.value_placeholder, c.text_faint);
            let field = field.secure(true).on_edit_opt(move |app: &mut Snowkite| Some(&mut of(app)?.row(id)?.value));
            let eye = peek(format!("entry-{id}-peek"), entry.name(), &entry.value, move |app| Some(&mut of(app)?.row(id)?.value), look.theme);
            boxed(field.on_submit(submit), eye, false, taking(of, id, true), look)
        };
        let remove = (!fixed && several).then(|| {
            let drop = move |app: &mut Snowkite, _: &mut Tx| {
                if let Some(all) = of(app) {
                    all.rows.retain(|row| row.id != id);
                }
            };
            icon_button(format!("entry-{id}-remove"), words.remove_row, icons::remove()).small().on_press(drop).build(look.theme)
        });
        let part = |share: f32, inside: El| row().grow(share).flex_basis(0.0).min_w(0.0).child(inside);
        row().key(format!("entry-{id}")).w_full().gap(8.0).items_center().child(part(2.0, name)).child(part(3.0, value)).children(remove)
    });
    let body = col().w_full().gap(8.0).items_start().children(drawn);
    if fixed {
        return body;
    }
    let more = |of: Of| {
        move |app: &mut Snowkite, tx: &mut Tx| {
            if let Some(all) = of(app) {
                all.add("", "");
                tx.focus_when_shown(format!("entry-{}-name", all.last), false);
            }
        }
    };
    body.child(Button::new("entry-more", words.add_row).icon(icons::plus()).tone(Tone::Quiet).on_press(more(of)).build(look.theme))
}

/// What a paste in a field does before the field has it.
fn taking(of: Of, id: u64, in_value: bool) -> impl Fn(&mut Snowkite, &ClipboardContent, &mut Tx) -> bool + 'static {
    move |app, pasted, tx| {
        let taken = of(app).is_some_and(|all| all.paste(id, in_value, pasted.text()));
        if taken {
            // its field is gone: the keyboard would be on what removes the row
            tx.focus_when_shown("key-save", false);
        }
        taken
    }
}

/// A field as the kit draws them: its own do not say what is pasted.
fn boxed(field: TextField, eye: Option<El>, wrong: bool, paste: impl Fn(&mut Snowkite, &ClipboardContent, &mut Tx) -> bool + 'static, look: Look) -> El {
    let c = &look.theme.colors;
    let lit = if wrong { c.error } else { c.accent };
    let input = field.build().on_input_paste(paste).color(c.text).no_focus_ring().grow(1.0).min_w(0.0);
    let body = row().w_full().h(sizes::HEIGHT).px(10.0).items_center().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, if wrong { c.error } else { c.line }).child(input);
    let body = body.focus_within_ring(1.0, -1.0, lit.alpha(0.6));
    let body = if eye.is_some() { body.pr(6.0).children(eye) } else { body };
    row().w_full().radius(sizes::RADIUS_MD).focus_within_ring(3.0, 0.0, lit.alpha(0.14)).child(body)
}
