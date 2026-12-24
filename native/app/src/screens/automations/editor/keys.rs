//! The keys an automation gives its runs: the names of those saved, never shown again, and the rows new ones are typed
//! in (`TriggerKeys` and `SecretRows` of `src/command/SecretPrompt.tsx`).

use atrium_core::protocol::{ClientMessage, SecretEntry};
use atrium_core::rules::js;
use atrium_core::words::t;
use rune::{ClipboardContent, El, InputPasteHandler, TextEdit, Tx, col, row, text};
use rune_kit::headless::text_field::TextField;

use super::kept;
use super::script::is_key;
use super::view::Form;
use crate::kit::{Button, Tone, icon_button};
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// A key being given.
#[derive(Default)]
pub struct Row {
    name: TextEdit,
    value: TextEdit,
    /// a value of several lines, kept whole: a field would join them
    lines: Option<TextEdit>,
}

impl Row {
    fn of(name: &str, value: &str) -> Self {
        let mut row = Self { name: TextEdit::new(name), ..Self::default() };
        row.paste(value);
        row
    }

    fn name(&self) -> &str {
        js::trim(&self.name.text)
    }

    fn value(&self) -> &str {
        self.lines.as_ref().map_or(&self.value.text, |lines| &lines.text)
    }

    fn paste(&mut self, value: &str) {
        if value.contains('\n') {
            self.lines = Some(TextEdit::new(value).secure());
        } else {
            self.value = TextEdit::new(value).secure();
        }
    }

    fn is_blank(&self) -> bool {
        self.name().is_empty() && self.value().is_empty()
    }
}

/// The rows with something in them, as they are sent; none when one of them cannot be.
fn entries(rows: &[Row]) -> Option<Vec<SecretEntry>> {
    let filled: Vec<&Row> = rows.iter().filter(|row| !row.is_blank()).collect();
    let fits = !filled.is_empty() && filled.iter().all(|row| is_key(row.name()) && !row.value().is_empty());
    fits.then(|| filled.iter().map(|row| SecretEntry { name: row.name().to_owned(), value: row.value().to_owned().into(), scope: None }).collect())
}

/// `NAME=value` lines pasted at once (a block copied from a `.env`, `export NAME=value` too), or none when the text is
/// not such a block. The quotes round a value are taken off, comments and blank lines skipped.
fn env_block(pasted: &str) -> Option<Vec<(String, String)>> {
    let lines = pasted.lines().map(js::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
    let entries = lines.map(|line| {
        let line = line.strip_prefix("export").filter(|rest| rest.starts_with(js::is_space)).map_or(line, js::trim);
        let (name, value) = line.split_once('=')?;
        let (name, value) = (js::trim(name), js::trim(value));
        let bare = ['"', '\''].into_iter().find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote)).unwrap_or(value);
        is_key(name).then(|| (name.to_owned(), bare.to_owned()))
    });
    entries.collect::<Option<Vec<_>>>().filter(|entries| !entries.is_empty())
}

/// What a paste in a row makes of the rows: true when it was taken whole, the field reading nothing of it.
fn pasted(rows: &mut Vec<Row>, at: usize, value: bool, words: &str) -> bool {
    if let Some(block) = env_block(words) {
        let mut next: Vec<Row> = Vec::new();
        for (index, row) in std::mem::take(rows).into_iter().enumerate() {
            if index != at && !row.is_blank() && !block.iter().any(|(name, _)| name == &row.name.text) {
                next.push(row);
            }
        }
        next.extend(block.iter().map(|(name, value)| Row::of(name, value)));
        *rows = next;
        return true;
    }
    let whole = words.replace("\r\n", "\n").replace('\r', "\n");
    let whole = js::trim(&whole);
    match rows.get_mut(at).filter(|_| value && whole.contains('\n')) {
        Some(row) => {
            row.paste(whole);
            true
        }
        None => false,
    }
}

fn save(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let Some(entries) = entries(&kept(app).keys) else { return };
    // not sent, the reason is said and the rows stay
    if app.act(tx, |desk| desk.send(&ClientMessage::TriggerKeys { id: id.to_owned(), entries })) {
        kept(app).keys = vec![Row::default()];
    }
}

fn edit_of(app: &mut Atrium, at: usize, value: bool) -> Option<&mut TextEdit> {
    let row = kept(app).keys.get_mut(at)?;
    Some(if value { &mut row.value } else { &mut row.name })
}

/// One of the two fields of a row, `value` or the name.
fn field(at: usize, value: bool, edit: &TextEdit, label: &str, hint: &str, wrong: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let key = format!("auto-key-{}-{at}", if value { "value" } else { "name" });
    let paste = InputPasteHandler::new(move |app: &mut Atrium, content: &ClipboardContent, _: &mut Tx| pasted(&mut kept(app).keys, at, value, content.text()));
    let style = if value { sizes::BODY } else { sizes::SMALL.mono() };
    let input = TextField::input(edit, style).key(key.clone()).label(label.to_owned()).placeholder(hint.to_owned(), c.text_faint).secure(value).invalid(wrong);
    let input = input.on_edit_opt(move |app: &mut Atrium| edit_of(app, at, value)).on_paste_handler(paste).build().color(c.text).no_focus_ring().spellcheck(false);
    let lit = if wrong { c.error } else { c.accent };
    let body = row().role("textbox").w_full().min_h(sizes::HEIGHT).px(10.0).items_center().radius(sizes::RADIUS_MD).fill(c.field);
    let body = body.border(1.0, if wrong { c.error } else { c.line }).focus_within_ring(1.0, -1.0, lit.alpha(0.6)).child(input.grow(1.0).min_w(0.0));
    col().key(format!("{key}-box")).min_w(0.0).flex_basis(0.0).radius(sizes::RADIUS_MD).focus_within_ring(3.0, 0.0, lit.alpha(0.14)).child(body)
}

pub fn panel(form: &Form, id: &str) -> El {
    let theme = form.theme;
    let c = &theme.colors;
    let words = &t().composer.secrets;
    let held = form.app.state.teams.automations().keys.get(id).map(Vec::as_slice).unwrap_or_default();
    let elsewhere = form.app.state.accounts.keys().and_then(|keys| keys.unreachable.as_ref()?.triggers.get(id)).filter(|names| !names.is_empty());
    let mut body = col().key("auto-keys").w_full().gap(8.0);
    if let Some(names) = elsewhere {
        let said = (t().settings.keys.trigger_unreachable)(names);
        let icon = icons::sized(icons::alert(), sizes::ICON_SM).color(c.permission);
        let said = text(said).font(sizes::SMALL).color(c.permission).wrap().grow(1.0).min_w(0.0);
        body = body.child(row().key("auto-keys-warning").w_full().gap(8.0).items_start().role("status").child(icon).child(said));
    }
    if !held.is_empty() {
        let list = row().key("auto-keys-held").w_full().flex_wrap().gap(8.0).role("list").label(words.held);
        body = body.child(list.children(held.iter().map(|name| {
            let (id, gone) = (id.to_owned(), name.clone());
            let forget = move |app: &mut Atrium, tx: &mut Tx| {
                app.act(tx, |desk| desk.send(&ClientMessage::ForgetTriggerKey { id: id.clone(), name: gone.clone() }));
            };
            let forget = icon_button(format!("auto-key-forget-{name}"), (words.forget)(name), icons::remove()).small().on_press(forget).build(theme);
            let said = text(name.clone()).font(sizes::SMALL.mono()).color(c.text).truncate().shrink();
            row()
                .key(format!("auto-key-held-{name}"))
                .role("listitem")
                .max_w_full()
                .pl(10.0)
                .pr(2.0)
                .py(2.0)
                .gap(4.0)
                .items_center()
                .radius(sizes::RADIUS_MD)
                .fill(c.canvas)
                .border(1.0, c.border)
                .child(said)
                .child(forget)
        })));
    }
    let rows = &form.ui.keys;
    body = body.child(col().key("auto-key-rows").w_full().gap(8.0).children(rows.iter().enumerate().map(|(at, one)| {
        let name = one.name();
        let known = held.iter().any(|held| held == name);
        let of = (words.value_of)(if name.is_empty() { words.name } else { name });
        let value = match &one.lines {
            Some(lines) => {
                let said = text((words.lines)(lines.text.split('\n').count() as f64)).font(sizes::BODY).color(c.text_muted).truncate().grow(1.0).min_w(0.0);
                let clear = icon_button(format!("auto-key-clear-{at}"), words.clear_value, icons::close()).small().on_press(move |app: &mut Atrium, _: &mut Tx| {
                    if let Some(row) = kept(app).keys.get_mut(at) {
                        row.lines = None;
                    }
                });
                let whole = row().h(sizes::HEIGHT).pl(12.0).pr(2.0).items_center().radius(sizes::RADIUS_SM).fill(c.canvas).border(1.0, c.border);
                whole.min_w(0.0).flex_basis(0.0).role("group").label(of).child(said).child(clear.build(theme))
            }
            None => field(at, true, &one.value, &of, if known { words.kept_placeholder } else { words.value_placeholder }, false, theme),
        };
        let remove = icon_button(format!("auto-key-remove-{at}"), words.remove_row, icons::remove()).small().on_press(move |app: &mut Atrium, _: &mut Tx| {
            let rows = &mut kept(app).keys;
            if at < rows.len() {
                rows.remove(at);
            }
            if rows.is_empty() {
                rows.push(Row::default());
            }
        });
        row()
            .key(format!("auto-key-row-{at}"))
            .w_full()
            .gap(8.0)
            .items_center()
            .child(field(at, false, &one.name, words.name, words.name_placeholder, !name.is_empty() && !is_key(name), theme).grow(2.0))
            .child(value.grow(3.0))
            .children((rows.len() > 1 || known).then(|| remove.build(theme)))
    })));
    let add = Button::new("auto-key-add", words.add_row).icon(icons::plus()).tone(Tone::Quiet).on_press(|app: &mut Atrium, _: &mut Tx| kept(app).keys.push(Row::default()));
    let id = id.to_owned();
    let save = Button::new("auto-keys-save", t().automata.triggers.fields.keys_save)
        .small()
        .disabled(entries(rows).is_none())
        .on_press(move |app: &mut Atrium, tx: &mut Tx| save(app, &id, tx));
    body.child(add.build(theme)).child(row().w_full().justify_end().child(save.build(theme)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pasted: &str) -> Option<Vec<(String, String)>> {
        env_block(pasted)
    }

    #[test]
    fn a_block_of_an_env_file_is_read_line_by_line() {
        let two = read("# made up\nexport ONE = \"1\"\n\nTWO='a=b'\n").expect("a block");
        assert_eq!(two, [("ONE".to_owned(), "1".to_owned()), ("TWO".to_owned(), "a=b".to_owned())]);
        assert_eq!(read("just a value"), None);
        assert_eq!(read("ONE=1\nnot a line"), None);
        assert_eq!(read("exported=1").expect("a name").len(), 1);
        assert_eq!(read(" \n"), None);
    }

    #[test]
    fn a_paste_fills_the_rows_or_keeps_a_key_whole() {
        let mut rows = vec![Row::of("KEPT", "k"), Row::of("ONE", "old"), Row::default()];
        assert!(pasted(&mut rows, 2, false, "ONE=1\nTWO=2"));
        let sent: Vec<_> = entries(&rows).expect("keys").into_iter().map(|entry| (entry.name, entry.value.0)).collect();
        assert_eq!(sent, [("KEPT", "k"), ("ONE", "1"), ("TWO", "2")].map(|(name, value)| (name.to_owned(), value.to_owned())));

        let mut rows = vec![Row::of("CERT", "")];
        assert!(!pasted(&mut rows, 0, true, "one line\n"), "the field reads it");
        assert!(!pasted(&mut rows, 0, false, "two\nlines"), "a name takes no line");
        assert!(pasted(&mut rows, 0, true, "-- begin\r\nabc\r\n-- end\n"));
        assert_eq!(entries(&rows).expect("a key")[0].value.0, "-- begin\nabc\n-- end");
    }

    #[test]
    fn only_whole_rows_with_a_good_name_are_sent() {
        assert!(entries(&[Row::default()]).is_none());
        assert!(entries(&[Row::of("ONE", "1"), Row::of("TWO", "")]).is_none());
        assert!(entries(&[Row::of("not a name", "1")]).is_none());
        assert_eq!(entries(&[Row::of(" ONE ", "1"), Row::default()]).expect("one")[0].name, "ONE");
    }
}
