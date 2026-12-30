//! The keys an automation gives its runs, names only: the saved ones linked to it (Settings > Keys), those pasted here,
//! and the rows new ones are typed in (`TriggerKeys`, `BrokenLinks`, `SavedKeys` and `SecretRows` of
//! `src/command/SecretPrompt.tsx`).

use rune::{ClipboardContent, Cursor, El, InputPasteHandler, Shadow, TextEdit, Tx, col, row, text};
use rune_kit::headless;
use rune_kit::headless::text_field::TextField;
use snowkite_core::help::format::folder_name;
use snowkite_core::protocol::{ClientMessage, KeyLink, KeyLinkProblem, KeyScope, KeysStorage, SecretEntry};
use snowkite_core::rules::js;
use snowkite_core::state::accounts::keys::{is_linked, linkable_keys};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::words::t;

use super::kept;
use super::script::is_key;
use super::view::Form;
use crate::kit::{Button, Tone, icon_button, ring};
use crate::screens::questions::peek;
use crate::screens::shared::sure::{self, Ask};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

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

fn save(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(entries) = entries(&kept(app).keys) else { return };
    // not sent, the reason is said and the rows stay
    if app.act(tx, |desk| desk.send(&ClientMessage::TriggerKeys { id: id.to_owned(), entries })) {
        kept(app).keys = vec![Row::default()];
    }
}

fn edit_of(app: &mut Snowkite, at: usize, value: bool) -> Option<&mut TextEdit> {
    let row = kept(app).keys.get_mut(at)?;
    Some(if value { &mut row.value } else { &mut row.name })
}

/// One of the two fields of a row, `value` or the name.
fn field(at: usize, value_of: Option<&str>, edit: &TextEdit, label: &str, hint: &str, wrong: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let value = value_of.is_some();
    let eye = value_of.and_then(|name| peek(format!("auto-key-peek-{at}"), name, edit, move |app| edit_of(app, at, true), theme));
    let key = format!("auto-key-{}-{at}", if value { "value" } else { "name" });
    let paste = InputPasteHandler::new(move |app: &mut Snowkite, content: &ClipboardContent, _: &mut Tx| pasted(&mut kept(app).keys, at, value, content.text()));
    let style = if value { sizes::BODY } else { sizes::SMALL.mono() };
    let input = TextField::input(edit, style).key(key.clone()).label(label.to_owned()).placeholder(hint.to_owned(), c.text_faint).secure(value).invalid(wrong);
    let input = input.on_edit_opt(move |app: &mut Snowkite| edit_of(app, at, value)).on_paste_handler(paste).build().color(c.text).no_focus_ring().spellcheck(false);
    let lit = if wrong { c.error } else { c.accent };
    let body = row().role("textbox").w_full().min_h(sizes::HEIGHT).px(10.0).items_center().radius(sizes::RADIUS_MD).fill(c.field);
    let body = crate::kit::field_focus(body.border(1.0, if wrong { c.error } else { c.line }), lit).child(input.grow(1.0).min_w(0.0));
    let body = if eye.is_some() { body.pr(6.0).children(eye) } else { body };
    col().key(format!("{key}-box")).min_w(0.0).flex_basis(0.0).child(body)
}

/// What is wrong with the keys of an automation, on one line or more.
fn warning(key: &str, said: String, theme: &Theme) -> El {
    let ink = theme.colors.permission;
    let icon = icons::sized(icons::alert(), sizes::ICON_SM).color(ink);
    let words = text(said).font(sizes::SMALL).color(ink).wrap().grow(1.0).min_w(0.0);
    row().key(key.to_owned()).w_full().gap(8.0).items_start().role("status").child(icon).child(words)
}

/// The saved keys linked to an automation that its runs cannot get any more; nothing when all can be given.
pub fn broken_links(app: &Snowkite, id: &str) -> Option<El> {
    let links = app.state.teams.automations().links.get(id)?;
    let broken: Vec<String> = links.iter().filter(|link| link.problem.is_some()).map(|link| link.name.clone()).collect();
    (!broken.is_empty()).then(|| warning("auto-keys-broken", (t().automata.triggers.fields.link_broken)(&broken), &app.look.theme))
}

/// Whom a saved key is for: every session, or a project by the name of its folder.
fn scope_words(scope: &KeyScope, project: Option<&str>) -> String {
    if *scope == KeyScope::All { t().settings.keys.everywhere.to_owned() } else { folder_name(project.unwrap_or_default()).to_owned() }
}

fn problem_words(problem: &KeyLinkProblem) -> &'static str {
    let words = &t().automata.triggers.fields.link_problems;
    match problem {
        KeyLinkProblem::Unreadable => words.unreadable,
        KeyLinkProblem::OtherProject => words.other_project,
        _ => words.gone,
    }
}

fn forget(app: &mut Snowkite, id: &str, name: &str, tx: &mut Tx) {
    app.act(tx, |desk| desk.send(&ClientMessage::ForgetTriggerKey { id: id.to_owned(), name: name.to_owned() }));
}

/// A key it has: pasted here, or `link`ed to a saved one.
fn held_key(id: &str, name: &str, link: Option<&KeyLink>, theme: &Theme) -> El {
    let c = &theme.colors;
    let label = if link.is_some() { (t().automata.triggers.fields.unlink)(name) } else { (t().composer.secrets.forget)(name) };
    let (of, gone) = (id.to_owned(), name.to_owned());
    let button = icon_button(format!("auto-key-forget-{name}"), label, icons::remove()).small();
    let act = move |app: &mut Snowkite, tx: &mut Tx| forget(app, &of, &gone, tx);
    let button = match link {
        Some(_) => button.on_press(act).build(theme),
        None => sure::button(button, Ask::new((t().common.sure.key)(name), t().common.sure.key_yes).said(t().common.sure.key_text), act, theme),
    };
    let said = text(name.to_owned()).font(sizes::SMALL.mono()).color(c.text).truncate().shrink();
    let key = format!("auto-key-{}-{name}", if link.is_some() { "link" } else { "held" });
    let body = row().key(key).role("listitem").max_w_full().pl(10.0).pr(2.0).py(2.0).gap(4.0).items_center().radius(sizes::RADIUS_MD).fill(c.canvas).border(1.0, c.border);
    let body = match link {
        Some(link) => {
            let (icon, ink, state) = match &link.problem {
                Some(problem) => (icons::alert(), c.permission, problem_words(problem).to_owned()),
                None => (icons::link(), c.text_muted, scope_words(&link.scope, link.project.as_deref())),
            };
            let icon = icons::sized(icon, sizes::ICON_SM).color(if link.problem.is_some() { ink } else { c.text });
            body.child(icon).child(said).child(text(state).font(sizes::SMALL).color(ink).truncate().shrink())
        }
        None => body.child(said),
    };
    body.child(button)
}

/// The saved keys it may have: a press links one to it, another takes it back.
fn saved_keys(form: &Form, id: &str, held: &[String], links: &[KeyLink]) -> El {
    let theme = form.theme;
    let c = &theme.colors;
    let fields = &t().automata.triggers.fields;
    let project = form.app.state.teams.automations().projects.get(id).map(String::as_str);
    let offered = linkable_keys(form.app.state.accounts.keys().map_or(&[][..], |keys| &keys.keys), project);
    let hint = text(if offered.is_empty() { fields.pick_none } else { fields.pick_hint }).font(sizes::SMALL).color(c.text_muted).wrap().w_full();
    let choices = offered.iter().map(|key| {
        let on = is_linked(key, links);
        let mut state = scope_words(&key.scope, key.owner.as_deref());
        if held.contains(&key.name) {
            state = format!("{state}, {}", fields.pick_replaces);
        }
        let (of, saved, name) = (id.to_owned(), key.id.clone(), key.name.clone());
        let press = move |app: &mut Snowkite, tx: &mut Tx| {
            if on {
                forget(app, &of, &name, tx);
            } else {
                app.act(tx, |desk| desk.send(&ClientMessage::LinkTriggerKeys { id: of.clone(), keys: vec![saved.clone()] }));
            }
        };
        let label = format!("{} {state}", key.name);
        let ink = if on { c.accent } else { c.text };
        let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: if on { c.accent.alpha(0.5) } else { c.tint_2 }, inset: true };
        let body = row().max_w_full().min_h(sizes::HEIGHT_SMALL).px(8.0).gap(6.0).items_center().radius(sizes::RADIUS_SM).fill(c.tint_2).hover_fill(c.tint_3).box_shadow(edge);
        let body = body
            .children(on.then(|| icons::sized(icons::check(), sizes::ICON_SM).color(ink)))
            .child(text(key.name.clone()).font(sizes::SMALL.mono()).color(ink).truncate().shrink().a11y_hidden())
            .child(text(state).font(sizes::SMALL).color(c.text_muted).truncate().shrink().a11y_hidden());
        let body = ring(body.cursor(Cursor::Pointer).help(label.clone()), theme).key(format!("auto-saved-key-{}", key.id));
        headless::Button::new(body).label(label).pressed(on).on_press(press).build()
    });
    let choices = (!offered.is_empty()).then(|| row().key("auto-saved-keys").role("group").label(fields.pick_saved).w_full().flex_wrap().gap(8.0).children(choices));
    let manage = t().composer.secrets.manage;
    let go = |app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| {
            desk.open_automata(false, None, None, false);
            desk.open_settings(true, Some(SettingsSection::Keys), None);
        });
    };
    let link = row().key("auto-keys-manage").cursor(Cursor::Pointer).radius(sizes::RADIUS_XS).child(text(manage).font(sizes::SMALL).color(c.accent).a11y_hidden());
    let link = headless::Button::new(ring(link, theme)).label(manage).on_press(go).build();
    col().key("auto-keys-saved").w_full().gap(8.0).items_start().child(hint).children(choices).child(link)
}

pub fn panel(form: &Form, id: &str) -> El {
    let theme = form.theme;
    let c = &theme.colors;
    let words = &t().composer.secrets;
    let fields = &t().automata.triggers.fields;
    let held = form.app.state.teams.automations().keys.get(id).map(Vec::as_slice).unwrap_or_default();
    let links = form.app.state.teams.automations().links.get(id).map(Vec::as_slice).unwrap_or_default();
    let lasting = form.app.state.accounts.keys().is_some_and(|keys| keys.storage != KeysStorage::Memory);
    let elsewhere = form.app.state.accounts.keys().and_then(|keys| keys.unreachable.as_ref()?.triggers.get(id)).filter(|names| !names.is_empty());
    let mut body = col().key("auto-keys").w_full().gap(8.0);
    if let Some(names) = elsewhere {
        body = body.child(warning("auto-keys-warning", (t().settings.keys.trigger_unreachable)(names), theme));
    }
    body = body.children(broken_links(form.app, id));
    if !held.is_empty() || !links.is_empty() {
        let list = row().key("auto-keys-held").w_full().flex_wrap().gap(8.0).role("list").label(words.held);
        let linked = links.iter().map(|link| held_key(id, &link.name, Some(link), theme));
        body = body.child(list.children(linked.chain(held.iter().map(|name| held_key(id, name, None, theme)))));
    }
    if lasting {
        let open = form.ui.picking;
        let pick = Button::new("auto-keys-pick", if open { fields.pick_close } else { fields.pick_saved }).small().icon(icons::key());
        let pick = pick.on_press(move |app: &mut Snowkite, _: &mut Tx| kept(app).picking = !open).build(theme).expanded(open);
        body = body.child(row().w_full().child(pick)).children(open.then(|| saved_keys(form, id, held, links)));
    }
    let rows = &form.ui.keys;
    body = body.child(col().key("auto-key-rows").w_full().gap(8.0).children(rows.iter().enumerate().map(|(at, one)| {
        let name = one.name();
        let known = held.iter().any(|held| held == name);
        let of = (words.value_of)(if name.is_empty() { words.name } else { name });
        let value = match &one.lines {
            Some(lines) => {
                let said = text((words.lines)(lines.text.split('\n').count() as f64)).font(sizes::BODY).color(c.text_muted).truncate().grow(1.0).min_w(0.0);
                let clear = icon_button(format!("auto-key-clear-{at}"), words.clear_value, icons::close()).small().on_press(move |app: &mut Snowkite, _: &mut Tx| {
                    if let Some(row) = kept(app).keys.get_mut(at) {
                        row.lines = None;
                    }
                });
                let whole = row().h(sizes::HEIGHT).pl(12.0).pr(2.0).items_center().radius(sizes::RADIUS_SM).fill(c.canvas).border(1.0, c.border);
                whole.min_w(0.0).flex_basis(0.0).role("group").label(of).child(said).child(clear.build(theme))
            }
            None => field(at, Some(name), &one.value, &of, if known { words.kept_placeholder } else { words.value_placeholder }, false, theme),
        };
        let remove = icon_button(format!("auto-key-remove-{at}"), words.remove_row, icons::remove()).small().on_press(move |app: &mut Snowkite, _: &mut Tx| {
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
            .child(field(at, None, &one.name, words.name, words.name_placeholder, !name.is_empty() && !is_key(name), theme).grow(2.0))
            .child(value.grow(3.0))
            .children((rows.len() > 1 || known).then(|| remove.build(theme)))
    })));
    let add = Button::new("auto-key-add", words.add_row).icon(icons::plus()).tone(Tone::Quiet).on_press(|app: &mut Snowkite, _: &mut Tx| kept(app).keys.push(Row::default()));
    let id = id.to_owned();
    let save = Button::new("auto-keys-save", fields.keys_save).small().disabled(entries(rows).is_none()).on_press(move |app: &mut Snowkite, tx: &mut Tx| save(app, &id, tx));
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
