//! The keys of a run: their names, those to forget, and those to give to every session of it (`SecretsDialog` of
//! `src/command/SecretPrompt.tsx` for a group). A value is typed hidden and leaves only for the server.

use rune::{ClipboardContent, Cx, El, InputPasteHandler, TextEdit, Tx, col, row, text};
use rune_kit::headless::TextField;
use snowkite_core::protocol::{ClientMessage, KeysStorage, Secret, SecretEntry, Session, TeamRun};
use snowkite_core::rules::js;
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::teams::runs::run_sessions;
use snowkite_core::words::t;

use super::find_run;
use crate::kit::{Button, Dialog, Tone, icon_button};
use crate::screens::questions::peek;
use crate::screens::shared::sure::{self, Ask};
use crate::theme::sizes;
use crate::{Snowkite, icons};

#[derive(Default)]
struct Row {
    name: TextEdit,
    value: TextEdit,
    /// a value of several lines, kept whole: a field would make one line of it
    lines: Option<Secret>,
}

impl Row {
    fn entry(&self) -> SecretEntry {
        let value = self.lines.clone().unwrap_or_else(|| Secret(self.value.text.clone()));
        SecretEntry { name: js::trim(&self.name.text).to_owned(), value, scope: None }
    }

    fn is_empty(&self) -> bool {
        let entry = self.entry();
        entry.name.is_empty() && entry.value.is_empty()
    }
}

/// What is typed in the window of the keys.
pub(super) struct Form {
    rows: Vec<Row>,
    /// the text of a row that is gone: Rune asks for it once more
    blank: TextEdit,
}

impl Default for Form {
    fn default() -> Self {
        Self { rows: vec![Row::default()], blank: TextEdit::default() }
    }
}

/// `isSecretName`, shared/secrets.ts.
fn is_name(name: &str) -> bool {
    name.len() <= 100 && name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_') && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// The entries of a block copied from a `.env` (`parseEnvBlock`, shared/secrets.ts); none when a line is not one.
fn env_block(words: &str) -> Option<Vec<(String, String)>> {
    let lines = words.lines().map(js::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
    let entries: Option<Vec<_>> = lines
        .map(|line| {
            let line = line.strip_prefix("export").filter(|rest| rest.starts_with(char::is_whitespace)).map_or(line, js::trim);
            let (name, value) = line.split_once('=')?;
            let (name, value) = (js::trim(name), js::trim(value));
            let bare = ['"', '\''].into_iter().find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote));
            is_name(name).then(|| (name.to_owned(), bare.unwrap_or(value).to_owned()))
        })
        .collect();
    entries.filter(|entries| !entries.is_empty())
}

impl Form {
    fn entries(&self) -> Vec<SecretEntry> {
        self.rows.iter().filter(|row| !row.is_empty()).map(Row::entry).collect()
    }

    fn ready(&self) -> bool {
        let entries = self.entries();
        !entries.is_empty() && entries.iter().all(|entry| is_name(&entry.name) && !entry.value.is_empty())
    }

    /// A paste in a row: a block fills the rows, a value of several lines stays whole. False when it is for the field.
    fn paste(&mut self, at: usize, value: bool, words: &str) -> bool {
        if let Some(block) = env_block(words) {
            let kept = |(index, row): (usize, &Row)| index != at && !row.is_empty() && !block.iter().any(|(name, _)| *name == row.entry().name);
            let keep: Vec<bool> = self.rows.iter().enumerate().map(kept).collect();
            let mut keep = keep.into_iter();
            self.rows.retain(|_| keep.next().unwrap_or_default());
            self.rows.extend(block.into_iter().map(|(name, value)| Row { name: TextEdit::new(name), value: TextEdit::new(value), lines: None }));
            return true;
        }
        let trimmed = js::trim(words);
        let Some(row) = self.rows.get_mut(at).filter(|_| value && trimmed.contains('\n')) else { return false };
        row.lines = Some(Secret(trimmed.replace("\r\n", "\n")));
        true
    }
}

fn form(app: &mut Snowkite) -> Option<&mut Form> {
    match app.room.asked.as_mut().map(|open| &mut open.what) {
        Some(super::Asked::Keys(form)) => Some(form),
        _ => None,
    }
}

fn give(app: &mut Snowkite, run: &str, tx: &mut Tx) {
    let Some(entries) = form(app).filter(|form| form.ready()).map(|form| form.entries()) else { return };
    let message = ClientMessage::TeamSecrets { run_id: run.to_owned(), entries };
    // not sent, and said: what was typed stays
    if app.act(tx, |desk| desk.send(&message))
        && let Some(form) = form(app)
    {
        *form = Form::default();
    }
}

/// Has every session of the run forget these keys, or all of them.
fn forget(run: &str, names: Option<Vec<String>>) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    let run = run.to_owned();
    move |app: &mut Snowkite, tx: &mut Tx| {
        let Some(run) = find_run(app, &run) else { return };
        let sessions: Vec<String> = run_sessions(run, app.state.sessions()).iter().map(|session| session.id.clone()).collect();
        app.act(tx, |desk| {
            // the first one that cannot leave says it for all
            let _ = sessions.into_iter().all(|session_id| desk.send(&ClientMessage::ForgetSecrets { session_id, names: names.clone() }));
        });
    }
}

pub(super) fn dialog(app: &Snowkite, run: &TeamRun, lead: &Session, form: &Form, name: &str, cx: &Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.secrets;
    let id = &run.id;
    let inherited = lead.inherited_secrets.clone().unwrap_or_default();
    let given: Vec<String> = lead.secrets.iter().flatten().filter(|name| !inherited.contains(name)).cloned().collect();
    let held = |names: &[String], label: &str| {
        let line = |name: &String| {
            let remove = icon_button(format!("secret-forget-{name}"), (words.forget)(name), icons::remove()).small();
            let remove =
                sure::button(remove, Ask::new((t().common.sure.key)(name), t().common.sure.key_yes).said(t().common.sure.key_text), forget(id, Some(vec![name.clone()])), theme);
            let name = text(name.clone()).font(sizes::SMALL.mono()).color(c.text).truncate().grow(1.0).min_w(0.0);
            row().role("listitem").w_full().h(sizes::HEIGHT).gap(8.0).items_center().child(name).child(remove)
        };
        let list = col().role("list").label(label.to_owned()).w_full().children(names.iter().map(line));
        col().w_full().gap(4.0).child(text(label.to_owned()).font(sizes::LABEL).color(c.text_muted)).child(list)
    };

    let mut dialog = Dialog::new(&format!("keys-{id}"), &(words.title)(name)).on_close(|app: &mut Snowkite, _| app.room.asked = None);
    if !given.is_empty() {
        dialog = dialog.child(held(&given, words.given));
    }
    if !inherited.is_empty() {
        dialog = dialog.child(held(&inherited, words.inherited));
    }
    if app.state.accounts.keys().is_none_or(|keys| keys.storage != KeysStorage::Memory) {
        let manage = Button::new(format!("keys-manage-{id}"), words.manage).tone(Tone::Quiet).on_press(|app: &mut Snowkite, tx: &mut Tx| {
            app.room.asked = None;
            app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Keys), None));
        });
        dialog = dialog.child(row().child(manage.build(theme)));
    }
    let rows = form.rows.iter().enumerate().map(|(at, one)| draw_row(app, at, one, form.rows.len() > 1));
    let more = Button::new(format!("keys-more-{id}"), words.add_row).tone(Tone::Quiet).icon(icons::plus()).on_press(|app: &mut Snowkite, _: &mut Tx| {
        if let Some(form) = self::form(app) {
            form.rows.push(Row::default());
        }
    });
    let note = text(format!("{} {}", words.never, words.how_to_use)).font(sizes::SMALL).color(c.text_muted).wrap().w_full();
    dialog = dialog.child(col().w_full().gap(8.0).children(rows).child(row().child(more.build(theme)))).child(note);

    let mut actions = vec![];
    if given.len() + inherited.len() > 1 {
        actions.push(sure::button(
            Button::new(format!("keys-forget-{id}"), words.forget_all),
            Ask::new(t().common.sure.keys, t().common.sure.keys_yes).said(t().common.sure.keys_text),
            forget(id, None),
            theme,
        ));
    }
    actions.push(Button::new(format!("keys-close-{id}"), words.close).on_press(|app: &mut Snowkite, _: &mut Tx| app.room.asked = None).build(theme));
    let gives = id.clone();
    let add = Button::new(format!("keys-give-{id}"), words.add).tone(Tone::Primary).disabled(!form.ready());
    actions.push(add.on_press(move |app: &mut Snowkite, tx: &mut Tx| give(app, &gives, tx)).build(theme));
    dialog.actions(actions).build(theme, cx.window_size())
}

fn draw_row(app: &Snowkite, at: usize, one: &Row, several: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.secrets;
    let typed = js::trim(&one.name.text);
    let name = input(app, at, false, words.name.to_owned(), words.name_placeholder, one);
    let label = (words.value_of)(if typed.is_empty() { words.name } else { typed });
    let value = match &one.lines {
        Some(lines) => {
            let clear = icon_button(format!("secret-clear-{at}"), words.clear_value, icons::close()).small().on_press(move |app: &mut Snowkite, _: &mut Tx| {
                if let Some(row) = form(app).and_then(|form| form.rows.get_mut(at)) {
                    row.lines = None;
                }
            });
            let count = text((words.lines)(lines.lines().count() as f64)).font(sizes::BODY).color(c.text_muted).grow(1.0);
            row()
                .role("group")
                .label(label)
                .w_full()
                .h(sizes::HEIGHT)
                .px(10.0)
                .items_center()
                .radius(sizes::RADIUS_MD)
                .fill(c.field)
                .border(1.0, c.line)
                .child(count)
                .child(clear.build(theme))
        }
        None => input(app, at, true, label, words.value_placeholder, one),
    };
    let remove = several.then(|| {
        let remove = icon_button(format!("secret-remove-{at}"), words.remove_row, icons::remove()).small().on_press(move |app: &mut Snowkite, _: &mut Tx| {
            if let Some(form) = form(app).filter(|form| form.rows.len() > 1) {
                form.rows.remove(at);
            }
        });
        remove.build(theme)
    });
    let half = |field: El| col().grow(1.0).w(0.0).child(field);
    row().w_full().gap(8.0).items_start().child(half(name)).child(half(value)).children(remove)
}

/// The name or the value of a row: a field of the kit, but for what a paste does in it.
fn input(app: &Snowkite, at: usize, value: bool, label: String, placeholder: &str, one: &Row) -> El {
    let c = &app.look.theme.colors;
    let edit = if value { &one.value } else { &one.name };
    let typed = js::trim(&edit.text);
    let wrong = !value && !typed.is_empty() && !is_name(typed);
    let field = TextField::input(edit, sizes::CODE)
        .key(format!("secret-{}-{at}", if value { "value" } else { "name" }))
        .label(label)
        .placeholder(placeholder, c.text_faint)
        .secure(value)
        .invalid(wrong)
        .on_edit(move |app: &mut Snowkite| field(app, at, if value { |row| &mut row.value } else { |row| &mut row.name }))
        .on_paste_handler(InputPasteHandler::new(move |app: &mut Snowkite, content: &ClipboardContent, _: &mut Tx| {
            form(app).is_some_and(|form| form.paste(at, value, content.text()))
        }))
        .on_submit(|app: &mut Snowkite, tx: &mut Tx| {
            if let Some(run) = app.room.asked.as_ref().map(|asked| asked.run.clone()) {
                give(app, &run, tx);
            }
        })
        .build()
        .color(c.text)
        .no_focus_ring();
    let lit = if wrong { c.error } else { c.accent };
    let ground = row().w_full().h(sizes::HEIGHT).px(10.0).items_center().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, if wrong { c.error } else { c.line });
    let eye = value.then(|| peek(format!("secret-peek-{at}"), js::trim(&one.name.text), edit, move |app| Some(&mut form(app)?.rows.get_mut(at)?.value), &app.look.theme)).flatten();
    let ground = if eye.is_some() { ground.pr(6.0) } else { ground };
    crate::kit::field_focus(ground, lit).child(field.grow(1.0).min_w(0.0)).children(eye)
}

/// The text of a field of a row.
fn field(app: &mut Snowkite, at: usize, of: fn(&mut Row) -> &mut TextEdit) -> &mut TextEdit {
    match app.room.asked.as_mut().map(|open| &mut open.what) {
        Some(super::Asked::Keys(form)) => {
            let Form { rows, blank } = &mut **form;
            rows.get_mut(at).map_or(blank, of)
        }
        _ => &mut app.room.blank,
    }
}

#[cfg(test)]
mod tests {
    use super::{Form, env_block};

    fn entries(words: &str) -> Option<Vec<(String, String)>> {
        env_block(words)
    }

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_owned(), value.to_owned())
    }

    #[test]
    fn a_block_of_a_dotenv_is_read_line_by_line() {
        let block = "# made up\nexport A_KEY = \"one two\"\n\nB=it's=fine\r\nC=\n";
        assert_eq!(entries(block), Some(vec![pair("A_KEY", "one two"), pair("B", "it's=fine"), pair("C", "")]));
        for not in ["", "# only a comment", "a lone value", "A=1\nnot a line", "1A=2", "exported"] {
            assert_eq!(entries(not), None, "{not}");
        }
    }

    #[test]
    fn a_value_of_several_lines_stays_whole() {
        let mut form = Form::default();
        assert!(form.paste(0, true, "-----BEGIN-----\r\nmade up\r\n-----END-----\n"));
        assert_eq!(*form.entries()[0].value, "-----BEGIN-----\nmade up\n-----END-----");
        // a lone value is for the field, and a name has one line
        assert!(!form.paste(0, true, "lone") && !form.paste(0, false, "two\nlines"));
    }
}
