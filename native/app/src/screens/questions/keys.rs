//! The keys a session asks for by name, those it holds, and the rows they are typed in.

use std::collections::BTreeMap;
use std::rc::Rc;

use atrium_core::help::format::folder_name;
use atrium_core::protocol::{ClientMessage, KeysStorage, OfferScope, PasteScope, PermissionDecision, PermissionPrompt, Secret, SecretEntry, StoredOffer};
use atrium_core::rules::js;
use atrium_core::rules::session_names::display_name;
use atrium_core::state::desk::SettingsSection;
use atrium_core::words::t;
use rune::{ClipboardContent, Cx, El, InputPasteHandler, LiveRegion, TextDecoration, TextEdit, TextStyle, Tx, col, row, text};
use rune_kit::headless::text_field::TextField;

use super::permission::actions;
use super::{asked, asked_mut, decide, give, held, key, lens_of, on, session, words};
use crate::kit::{Button, Dialog, Tone, icon_button, ring};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::shared::marks::can;
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

const MONO: TextStyle = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).lh(sizes::TEXT_XS * sizes::LEADING).mono();
const SCOPES: [PasteScope; 3] = [PasteScope::Session, PasteScope::Project, PasteScope::All];
/// As tall as a field of the card.
const TALL: f32 = 36.0;
/// Where the window of keys keeps its rows.
const WINDOW: &str = "session-keys";

/// Where the rows of a session's request are kept.
pub(super) fn place(id: &str) -> String {
    format!("{}-keys", key(id))
}

/// A name usable as an environment variable (`isSecretName`, shared/secrets.ts).
fn is_name(name: &str) -> bool {
    name.len() <= 100 && name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_') && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// `NAME=value` lines pasted at once, or none when the text is not such a block (`parseEnvBlock`, shared/secrets.ts).
fn env_block(pasted: &str) -> Option<Vec<(String, Secret)>> {
    let lines = pasted.split('\n').map(js::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
    let entries = lines.map(|line| {
        let (name, value) = line.split_once('=')?;
        let name = name.trim_end_matches(js::is_space);
        let name = name.strip_prefix("export").filter(|rest| rest.starts_with(js::is_space)).map_or(name, js::trim);
        let value = js::trim(value);
        let quoted = ['"', '\''].iter().find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote));
        is_name(name).then(|| (name.to_owned(), Secret::from(quoted.unwrap_or(value).to_owned())))
    });
    entries.collect::<Option<Vec<_>>>().filter(|entries| !entries.is_empty())
}

/// A key as it is typed. Its value is a hidden field, which prints nothing and is wiped with the row.
#[derive(Debug, Default)]
struct Row {
    name: TextEdit,
    value: TextEdit,
    /// a value of several lines (a .p8 or .pem key), kept whole and shown as its count of lines
    lines: Option<Secret>,
}

impl Row {
    fn new(name: &str) -> Self {
        Self { name: TextEdit::new(name), value: TextEdit::default().secure(), lines: None }
    }

    fn with(name: &str, value: &str) -> Self {
        let mut row = Self::new(name);
        row.put(value);
        row
    }

    fn put(&mut self, value: &str) {
        self.value.replace_text("");
        self.lines = None;
        if value.contains('\n') {
            self.lines = Some(Secret::from(value.to_owned()));
        } else {
            self.value.replace_text(value);
        }
    }

    fn name(&self) -> &str {
        js::trim(&self.name.text)
    }

    fn value(&self) -> &str {
        self.lines.as_ref().map_or(&self.value.text, |lines| lines.as_str())
    }

    fn filled(&self) -> bool {
        !self.name().is_empty() || !self.value().is_empty()
    }
}

/// Name and value rows, as many as needed. A block of `NAME=value` lines pasted in any field fills the rows at once.
/// The place that asks keeps none of it: it gives the rows with [`KeyRows::set`], draws them with [`secret_rows`], reads
/// them with [`KeyRows::entries`] when it saves, and lets go of them with [`KeyRows::drop`].
#[derive(Debug)]
pub struct KeyRows {
    rows: Vec<Row>,
    /// the names asked for, which cannot be changed
    fixed: Vec<String>,
    /// where each key is kept, chosen at the end of its row, and the folder that "this project" is
    scopes: Option<(BTreeMap<String, PasteScope>, String)>,
    /// names whose value the server already holds: an empty field keeps it
    pub kept: Vec<String>,
    /// a line under the row of a name
    pub hints: BTreeMap<String, String>,
    /// a button adds a row
    pub more: bool,
    pub add_label: Option<String>,
}

impl Default for KeyRows {
    fn default() -> Self {
        Self { rows: vec![Row::new("")], fixed: vec![], scopes: None, kept: vec![], hints: BTreeMap::new(), more: true, add_label: None }
    }
}

impl KeyRows {
    /// A row for each of these names, which stay as they are.
    pub fn fixed(names: &[String]) -> Self {
        Self { rows: names.iter().map(|name| Row::new(name)).collect(), fixed: names.to_vec(), ..Self::default() }
    }

    /// And a row for each of these, which can be changed or taken off.
    pub fn and(mut self, names: impl IntoIterator<Item = String>) -> Self {
        self.rows.extend(names.into_iter().map(|name| Row::new(&name)));
        self
    }

    pub(super) fn asked(prompt: &PermissionPrompt) -> Option<Self> {
        let card = prompt.keys.as_ref();
        let scopes = card.filter(|card| card.can_save).map(|card| (card.scopes.clone().unwrap_or_default(), card.project.clone().unwrap_or_default()));
        Some(Self { scopes, ..Self::fixed(prompt.secrets.as_ref()?) })
    }

    pub fn set(app: &mut Atrium, place: &str, rows: Self) {
        app.questions.rows.insert(place.to_owned(), rows);
    }

    pub fn get<'a>(app: &'a Atrium, place: &str) -> Option<&'a Self> {
        app.questions.rows.get(place)
    }

    pub fn drop(app: &mut Atrium, place: &str) {
        app.questions.rows.remove(place);
    }

    /// The rows with something in them.
    pub fn entries(&self) -> Vec<SecretEntry> {
        let scope = |name: &str| self.scopes.as_ref()?.0.get(name).filter(|scope| **scope != PasteScope::Session).cloned();
        let filled = self.rows.iter().filter(|row| row.filled());
        filled.map(|row| SecretEntry { name: row.name().to_owned(), value: Secret::from(row.value().to_owned()), scope: scope(row.name()) }).collect()
    }

    /// Whether there is a key at least, each with a name that can be one and a value.
    pub fn valid(&self) -> bool {
        self.rows.iter().any(Row::filled) && self.rows.iter().filter(|row| row.filled()).all(|row| is_name(row.name()) && !row.value().is_empty())
    }

    /// True when the paste was taken whole here; a lone value goes in its field as anywhere.
    fn paste(&mut self, at: usize, in_value: bool, pasted: &str) -> bool {
        // in a value, lines that all end at their `=` are a key in base64 with its padding: taken as names, it would show
        let key = |block: &Vec<(String, Secret)>| in_value && block.iter().all(|(_, value)| value.trim_matches('=').is_empty());
        if let Some(block) = env_block(pasted).filter(|block| !key(block)) {
            let mut index = 0;
            self.rows.retain(|row| {
                index += 1;
                index - 1 != at && (!row.name.text.is_empty() || !row.value().is_empty()) && !block.iter().any(|(name, _)| *name == row.name.text)
            });
            self.rows.extend(block.iter().map(|(name, value)| Row::with(name, value)));
            return true;
        }
        // a hidden field drops line breaks: the key is kept whole instead
        if in_value && js::trim(pasted).contains('\n') {
            if let Some(row) = self.rows.get_mut(at) {
                row.put(js::trim(&pasted.replace("\r\n", "\n").replace('\r', "\n")));
            }
            return true;
        }
        false
    }
}

fn rows_mut<'a>(app: &'a mut Atrium, place: &str) -> &'a mut KeyRows {
    app.questions.rows.entry(place.to_owned()).or_default()
}

/// What Enter does in a field.
type Submit = Rc<dyn Fn(&mut Atrium, &mut Tx)>;

/// The keys something asks by name (a mod, a linked service), typed in the rows it gave to `place`.
pub fn secret_rows(app: &Atrium, place: &str, cx: &mut Cx<Atrium>) -> El {
    match KeyRows::get(app, place) {
        Some(rows) => drawn(app, place, rows, None, false, cx),
        None => rune::el(),
    }
}

/// `first`: the first empty field takes the keyboard as its dialog opens.
fn drawn(app: &Atrium, place: &str, rows: &KeyRows, submit: Option<Submit>, first: bool, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let said = &t().composer.secrets;
    let narrow = cx.layout_size(place).is_some_and(|[width, _]| width < 544.0);
    let lines = rows.rows.iter().enumerate().map(|(at, _)| line(place, rows, at, submit.as_ref(), first && at == 0, narrow, theme));
    let add = rows.more.then(|| {
        let place = place.to_owned();
        let add = Button::new(format!("{place}-add"), rows.add_label.clone().unwrap_or(said.add_row.to_owned())).tone(Tone::Quiet).icon(icons::plus());
        row().ml(-4.0).child(add.on_press(move |app: &mut Atrium, _: &mut Tx| rows_mut(app, &place).rows.push(Row::new(""))).build(theme))
    });
    col().key(place.to_owned()).w_full().gap(sizes::SPACE_2).children(lines.collect::<Vec<_>>()).children(add)
}

fn line(place: &str, rows: &KeyRows, at: usize, submit: Option<&Submit>, first: bool, narrow: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let said = &t().composer.secrets;
    let each = &rows.rows[at];
    let base = format!("{place}-{at}");
    let written = each.name.text.as_str();
    let fixed = rows.fixed.iter().any(|name| name == written);
    let wrong = !each.name().is_empty() && !is_name(each.name());
    let kept = rows.kept.iter().any(|name| name == each.name());
    let value_name = (said.value_of)(if written.is_empty() { said.name } else { written });

    let input = |field: &str, in_value: bool| {
        let (lens_place, paste_place, submit) = (place.to_owned(), place.to_owned(), submit.cloned());
        let edit = if in_value { &each.value } else { &each.name };
        let lens = lens_of(move |app| {
            let row = app.questions.rows.get_mut(&lens_place)?.rows.get_mut(at)?;
            Some(if in_value { &mut row.value } else { &mut row.name })
        });
        let paste = InputPasteHandler::new(move |app: &mut Atrium, pasted: &ClipboardContent, _: &mut Tx| {
            app.questions.rows.get_mut(&paste_place).is_some_and(|rows| rows.paste(at, in_value, pasted.text()))
        });
        let style = if in_value { sizes::BODY } else { MONO };
        let input = TextField::input(edit, style).key(format!("{base}-{field}")).secure(in_value).on_edit_opt(lens).on_paste_handler(paste);
        match submit {
            Some(submit) => input.on_submit(move |app: &mut Atrium, tx: &mut Tx| submit(app, tx)),
            None => input,
        }
    };
    let boxed = |input: TextField, wrong: bool, first: bool| {
        let input = input.invalid(wrong).build().color(c.text).no_focus_ring();
        let input = if first { input.autofocus() } else { input };
        let lit = if wrong { c.error } else { c.accent };
        let edge = if wrong { c.error } else { c.line };
        let body = row().role("textbox").w_full().h(TALL).px(sizes::SPACE_3).items_center().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, edge);
        body.focus_within_ring(1.0, -1.0, lit.alpha(0.6)).child(input.grow(1.0).min_w(0.0))
    };

    let name = if fixed {
        let name = text(written.to_owned()).key("name").font(MONO).color(c.text_secondary).truncate().shrink();
        let name =
            row().h(TALL).px(sizes::SPACE_3).items_center().radius(sizes::RADIUS_SM).fill(c.tint_1).child(name).help_when_descendant_truncated("name", written.to_owned(), None);
        if narrow { name.w_full().max_w(256.0) } else { name.shrink().max_w(288.0) }
    } else {
        let name = boxed(input("name", false).label(said.name).placeholder(said.name_placeholder, c.text_faint), wrong, first && written.is_empty());
        if narrow { name } else { col().flex_basis(0.0).grow(2.0).min_w(112.0).child(name) }
    };
    let value = match &each.lines {
        Some(lines) => {
            let place = place.to_owned();
            let clear = icon_button(format!("{base}-clear"), said.clear_value, icons::close()).small().on_press(move |app: &mut Atrium, tx: &mut Tx| {
                if let Some(row) = rows_mut(app, &place).rows.get_mut(at) {
                    row.put("");
                }
                tx.focus_when_shown(format!("{place}-{at}-value"), false);
            });
            let count = (said.lines)(lines.split('\n').count() as f64);
            let shown = row()
                .grow(1.0)
                .min_w(0.0)
                .role("img")
                .label(format!("{value_name}: {count}"))
                .child(text(count).font(sizes::BODY).color(c.text_muted).truncate().shrink().a11y_hidden());
            row()
                .w_full()
                .h(TALL)
                .pl(sizes::SPACE_3)
                .pr(6.0)
                .gap(sizes::SPACE_2)
                .items_center()
                .radius(sizes::RADIUS_SM)
                .fill(c.canvas)
                .border(1.0, c.border)
                .child(shown)
                .child(clear.build(theme))
        }
        None => {
            let placeholder = if kept {
                said.kept_placeholder
            } else if rows.scopes.is_some() {
                said.paste_placeholder
            } else {
                said.value_placeholder
            };
            boxed(input("value", true).label(value_name).placeholder(placeholder, c.text_faint), false, first && !written.is_empty())
        }
    };
    let remove = (!fixed && (rows.rows.len() > 1 || kept)).then(|| {
        let place = place.to_owned();
        let remove = move |app: &mut Atrium, _: &mut Tx| {
            let rows = &mut rows_mut(app, &place).rows;
            if at < rows.len() {
                rows.remove(at);
            }
        };
        icon_button(format!("{base}-remove"), said.remove_row, icons::remove()).small().on_press(remove).build(theme)
    });
    let rest = row()
        .gap(sizes::SPACE_2)
        .items_center()
        .child(col().flex_basis(0.0).grow(3.0).min_w(if narrow { 0.0 } else { 112.0 }).child(value))
        .children(scope(place, rows, at, theme))
        .children(remove);
    let whole = if narrow {
        col().w_full().gap(sizes::SPACE_2).child(name).child(rest.w_full())
    } else {
        row().w_full().gap(sizes::SPACE_2).items_center().child(name).child(rest.flex_basis(0.0).grow(3.0).min_w(0.0))
    };
    let hint = rows.hints.get(each.name()).map(|hint| words(hint.clone(), sizes::SMALL, c.text_muted));
    col().key(base).w_full().gap(sizes::SPACE_1).child(whole).children(hint)
}

fn scope_words(scope: &PasteScope) -> &'static str {
    let scopes = &t().composer.secrets.scopes;
    match scope {
        PasteScope::Project => scopes.project,
        PasteScope::All => scopes.all,
        _ => scopes.session,
    }
}

/// Where a key is kept, chosen at the end of its row.
fn scope(place: &str, rows: &KeyRows, at: usize, theme: &Theme) -> Option<El> {
    let c = &theme.colors;
    let said = &t().composer.secrets;
    let (scopes, project) = rows.scopes.as_ref()?;
    // as it is sent, without the spaces around it
    let written = rows.rows[at].name().to_owned();
    let chosen = scopes.get(&written).cloned().unwrap_or(PasteScope::Session);
    let name = (said.keep_for)(if written.is_empty() { said.name } else { &written });
    let face = row().h(TALL).pl(sizes::SPACE_3).pr(sizes::SPACE_3).gap(6.0).items_center().radius(TALL / 2.0).fill(c.field).hover_fill(c.tint_2).border(1.0, c.line);
    let face = face.child(text(scope_words(&chosen)).font(sizes::BODY).color(c.text).a11y_hidden()).child(icons::sized(icons::chevron_down(), sizes::ICON_XS).color(c.text_muted));
    let face = ring(face, theme).cursor(rune::Cursor::Pointer).role("button").focusable(true).label(name.clone()).description(scope_words(&chosen)).has_popup(rune::HasPopup::Menu);
    let face = face.help((said.scopes_hint)(folder_name(project)));
    let place = place.to_owned();
    Some(menu_under(format!("{place}-{at}-scope"), face, move |app| {
        let menu = MenuItems::new(name.clone());
        let Some((scopes, _)) = KeyRows::get(app, &place).and_then(|rows| rows.scopes.as_ref()) else { return menu };
        let chosen = scopes.get(&written).cloned().unwrap_or(PasteScope::Session);
        SCOPES.iter().fold(menu, |menu, scope| {
            let (place, written, scope) = (place.clone(), written.clone(), scope.clone());
            let item = Item::new(scope_words(&scope)).key(format!("{place}-{at}-scope-{}", scope.as_str())).radio(scope == chosen);
            menu.item(item.on_select(move |app, _| {
                if let Some((scopes, _)) = &mut rows_mut(app, &place).scopes {
                    scopes.insert(written.clone(), scope.clone());
                }
            }))
        })
    }))
}

/// Keys of the vault offered to a session: each with where it is kept (or the account it is the key of), and a button to
/// leave it out or take it back when `leaving` says of which request.
fn stored_chips(app: &Atrium, stored: &[StoredOffer], leaving: Option<(&str, &str)>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let said = &t().composer.secrets;
    let chips = stored.iter().map(|offer| {
        let name = offer.name.clone();
        let off = leaving.and_then(|(id, request)| asked(app, id, request)).is_some_and(|asked| asked.skipped.contains(&name));
        let kept = match offer.scope {
            OfferScope::Account => (said.from_account)(offer.account.as_deref().unwrap_or_default()),
            OfferScope::Project => said.scopes.project.to_owned(),
            _ => said.scopes.all.to_owned(),
        };
        let written = |words: String, font: TextStyle, ink| {
            let long = words.len();
            let words = text(words).font(font).color(if off { c.text_muted } else { ink });
            if off { words.text_decoration(TextDecoration::strikethrough(0..long)) } else { words }
        };
        let toggle = leaving.map(|(id, request)| {
            let (words, icon) = if off { ((said.give_back)(&name), icons::undo()) } else { ((said.dont_give)(&name), icons::close()) };
            let left = name.clone();
            let turn = on(id, request, move |app, id, request, _| {
                if let Some(asked) = asked_mut(app, id, request)
                    && !asked.skipped.remove(&left)
                {
                    asked.skipped.insert(left.clone());
                }
            });
            icon_button(format!("{}-stored-{name}", key(id)), words, icon).small().pressed(off).on_press(turn).build(theme).size(20.0, 20.0)
        });
        let chip = row()
            .min_h(sizes::HEIGHT)
            .pl(sizes::SPACE_3)
            .pr(if toggle.is_some() { sizes::SPACE_1 } else { sizes::SPACE_3 })
            .gap(sizes::SPACE_2)
            .items_center()
            .radius(sizes::HEIGHT / 2.0);
        let chip = if off { chip.border(1.0, c.border) } else { chip.fill(c.reply_soft).border(1.0, c.reply) };
        let shown = written(name.clone(), MONO, c.text).truncate().shrink().help(name.clone());
        chip.role("listitem").child(shown).child(written(kept, sizes::SMALL, c.text_muted)).children(toggle)
    });
    row().w_full().flex_wrap().gap(sizes::SPACE_2).role("list").children(chips.collect::<Vec<_>>())
}

fn group(label: Option<&str>, theme: &Theme, content: El) -> El {
    let label = label.map(|label| text(label.to_owned()).font(sizes::SMALL).color(theme.colors.text_muted));
    col().w_full().gap(6.0).children(label).child(content)
}

/// An agent's `os-secret ask`. When every key it wants is in the vault: their names, handed over this time or for good
/// in this project. Otherwise the vault's keys it may have, each of which can be left out, then a row per key to paste
/// with where to keep it, or the key to replace when the agent says the saved one fails.
pub(super) fn prompt(app: &Atrium, id: &str, prompt: &PermissionPrompt, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let said = &t().composer.secrets;
    let request = prompt.request_id.as_str();
    let base = key(id);
    let wanted = prompt.secrets.as_deref().unwrap_or_default();
    let card = prompt.keys.as_ref();
    let stored = card.map(|card| card.stored.as_slice()).unwrap_or_default();
    let again = card.is_some_and(|card| card.again);
    let can_save = card.is_some_and(|card| card.can_save);
    let off = held(app, id, request);
    // a linked phone never hands over a key: it may only refuse
    let gives = can(&app.state.store, "secrets", None);
    let whole = gives && wanted.is_empty() && !stored.is_empty();

    let title = match (whole, again && gives) {
        (true, _) => (said.wants_stored)(stored.len() as f64),
        (_, true) => said.again.to_owned(),
        _ => (said.asks_count)((wanted.len() + stored.len()) as f64),
    };
    let head = row().w_full().gap(6.0).items_center().child(icons::sized(icons::key(), sizes::ICON_MD).color(c.text_muted));
    let head = head.child(words(title, TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD), c.text).shrink().min_w(0.0));
    let why = (!prompt.detail.is_empty()).then(|| words(capital(&prompt.detail), sizes::BODY, c.text_secondary).mt(-6.0));
    let refuse =
        Button::new(format!("{base}-deny"), said.refuse).disabled(off).on_press(on(id, request, |app, id, request, tx| decide(app, id, request, PermissionDecision::Deny, tx)));
    let give_all = |name: &str, words: &str, always: bool| {
        let press = on(id, request, move |app, id, request, tx| {
            let names = super::prompt(app, id, request).and_then(|prompt| prompt.keys.as_ref()).map(|card| card.stored.iter().map(|offer| offer.name.clone()).collect());
            hand_over(app, id, request, vec![], names.unwrap_or_default(), always, tx);
        });
        Button::new(format!("{base}-{name}"), words).disabled(off).on_press(press)
    };

    let mut body = vec![];
    let mut buttons = vec![];
    let note = if !gives {
        said.from_computer
    } else if whole {
        let always = card.is_some_and(|card| card.can_always);
        body.push(stored_chips(app, stored, None));
        buttons.extend(always.then(|| give_all("always", said.always, true).tone(Tone::Primary)));
        buttons.push(give_all("once", said.once, false).tone(if always { Tone::Secondary } else { Tone::Primary }));
        said.only_names
    } else {
        if !stored.is_empty() {
            body.push(group(Some(said.stored_group), theme, stored_chips(app, stored, Some((id, request)))));
        }
        let place = place(id);
        // before its first frame the request has no rows yet: they are drawn as they will be
        let fresh;
        let rows = match KeyRows::get(app, &place).filter(|_| asked(app, id, request).is_some()) {
            Some(rows) => Some(rows),
            None => {
                fresh = KeyRows::asked(prompt);
                fresh.as_ref()
            }
        };
        if let Some(rows) = rows.filter(|_| !wanted.is_empty()) {
            let label = (!stored.is_empty() || again).then_some(if again { said.replace_group } else { said.to_paste });
            let submit: Submit = Rc::new(on(id, request, give_typed));
            body.push(group(label, theme, drawn(app, &place, rows, Some(submit), false, cx)));
        }
        buttons.push(Button::new(format!("{base}-give"), said.give).tone(Tone::Primary).disabled(off || !ready(app, id, request)).on_press(on(id, request, give_typed)));
        if can_save { said.only_names } else { said.never }
    };
    // the third button of a card has no ground
    buttons.push(if buttons.len() == 2 { refuse.tone(Tone::Quiet) } else { refuse });
    let note = words(note, sizes::CAPTION, c.text_faint).mt(-4.0);
    let role = if gives && !whole { "form" } else { "group" };
    col()
        .key(base)
        .role(role)
        .label(said.ask_label)
        .w_full()
        .gap(14.0)
        .px(18.0)
        .pt(sizes::SPACE_4)
        .pb(14.0)
        .child(head)
        .children(why)
        .children(body)
        .child(actions(buttons.into_iter().map(|button| button.build(theme))))
        .child(note)
}

/// Its first letter as a sentence begins.
fn capital(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// The names of the saved keys that are not left out.
fn handed(app: &Atrium, id: &str, request: &str) -> Vec<String> {
    let Some(asked) = asked(app, id, request) else { return vec![] };
    let stored = super::prompt(app, id, request).and_then(|prompt| prompt.keys.as_ref()).map(|card| card.stored.as_slice()).unwrap_or_default();
    stored.iter().map(|offer| offer.name.clone()).filter(|name| !asked.skipped.contains(name)).collect()
}

fn ready(app: &Atrium, id: &str, request: &str) -> bool {
    let wanted = super::prompt(app, id, request).and_then(|prompt| prompt.secrets.as_ref()).is_some_and(|names| !names.is_empty());
    if wanted { KeyRows::get(app, &place(id)).is_some_and(KeyRows::valid) } else { !handed(app, id, request).is_empty() }
}

fn give_typed(app: &mut Atrium, id: &str, request: &str, tx: &mut Tx) {
    if ready(app, id, request) {
        let entries = KeyRows::get(app, &place(id)).filter(|rows| rows.valid()).map(KeyRows::entries).unwrap_or_default();
        hand_over(app, id, request, entries, handed(app, id, request), false, tx);
    }
}

fn hand_over(app: &mut Atrium, id: &str, request: &str, entries: Vec<SecretEntry>, stored: Vec<String>, always: bool, tx: &mut Tx) {
    let stored = (!stored.is_empty()).then_some(stored);
    let message = ClientMessage::Secrets { session_id: id.to_owned(), request_id: Some(request.to_owned()), entries, stored, always };
    give(app, id, request, tx, |desk| desk.send(&message));
}

/// The keys of every session of a pipeline's run, given and forgotten together.
#[derive(Clone, Debug, PartialEq)]
pub struct RunKeys {
    pub run: String,
    pub name: String,
    /// the session whose keys are listed
    pub lead: String,
    pub sessions: Vec<String>,
}

#[derive(Debug, PartialEq)]
enum Whose {
    Session(String),
    Run(RunKeys),
}

/// What the window of keys is open on, and the window it was opened from.
#[derive(Debug)]
pub(super) struct Target {
    whose: Whose,
    window: Option<String>,
}

/// Opens the window of keys on a run.
pub fn open_run_keys(app: &mut Atrium, run: RunKeys, tx: &mut Tx) {
    app.questions.keys_of = Some(Target { whose: Whose::Run(run), window: tx.window_key().map(str::to_owned) });
    KeyRows::set(app, WINDOW, KeyRows::default());
}

/// The window of keys follows what the desk says is open: what is typed goes when it closes.
pub(super) fn follow_dialog(app: &mut Atrium, tx: &Tx) {
    let open = app.state.desk.ui().secrets.clone();
    match (&app.questions.keys_of, open) {
        (Some(Target { whose: Whose::Session(shown), .. }), Some((id, _))) if *shown == id => {}
        (_, Some((id, name))) => {
            app.questions.keys_of = Some(Target { whose: Whose::Session(id), window: tx.window_key().map(str::to_owned) });
            KeyRows::set(app, WINDOW, KeyRows { rows: vec![Row::new(&name)], ..KeyRows::default() });
        }
        (Some(Target { whose: Whose::Session(_), .. }), None) => {
            app.questions.keys_of = None;
            KeyRows::drop(app, WINDOW);
        }
        _ => {}
    }
}

fn close_dialog(app: &mut Atrium, tx: &mut Tx) {
    if matches!(&app.questions.keys_of, Some(Target { whose: Whose::Run(_), .. })) {
        app.questions.keys_of = None;
        KeyRows::drop(app, WINDOW);
    } else {
        app.act(tx, |desk| desk.open_secrets(None, ""));
    }
}

/// New keys, given without being asked: the rows start over once they left.
fn add(app: &mut Atrium, tx: &mut Tx) {
    let Some(entries) = KeyRows::get(app, WINDOW).filter(|rows| rows.valid()).map(KeyRows::entries) else { return };
    let message = match app.questions.keys_of.as_ref().map(|target| &target.whose) {
        Some(Whose::Session(id)) => ClientMessage::Secrets { session_id: id.clone(), request_id: None, entries, stored: None, always: false },
        Some(Whose::Run(run)) => ClientMessage::TeamSecrets { run_id: run.run.clone(), entries },
        None => return,
    };
    if app.act(tx, |desk| desk.send(&message)) {
        KeyRows::set(app, WINDOW, KeyRows::default());
    }
}

fn forget(app: &mut Atrium, names: Option<&str>, tx: &mut Tx) {
    let sessions = match app.questions.keys_of.as_ref().map(|target| &target.whose) {
        Some(Whose::Session(id)) => vec![id.clone()],
        Some(Whose::Run(run)) => run.sessions.clone(),
        None => return,
    };
    for session_id in sessions {
        let message = ClientMessage::ForgetSecrets { session_id, names: names.map(|name| vec![name.to_owned()]) };
        app.act(tx, |desk| desk.send(&message));
    }
}

/// The names already given, each with a button that forgets it.
fn held_names(base: &str, names: &[&String], label: &str, forget: impl Fn(&mut Atrium, &str, &mut Tx) + Clone + 'static, theme: &Theme) -> El {
    let c = &theme.colors;
    let chips = names.iter().map(|name| {
        let (forget, forgotten) = (forget.clone(), (*name).clone());
        let button = icon_button(format!("{base}-forget-{name}"), (t().composer.secrets.forget)(name), icons::remove());
        let button = button.small().on_press(move |app: &mut Atrium, tx: &mut Tx| forget(app, &forgotten, tx)).build(theme);
        let chip = row().py(2.0).pl(sizes::SPACE_2).pr(sizes::SPACE_1).gap(sizes::SPACE_1).items_center().radius(sizes::RADIUS_SM).fill(c.canvas).border(1.0, c.border);
        chip.role("listitem").child(text((*name).clone()).font(MONO).color(c.text).truncate().shrink()).child(button)
    });
    row().w_full().flex_wrap().gap(sizes::SPACE_2).role("list").label(label.to_owned()).children(chips.collect::<Vec<_>>())
}

/// The keys a session holds (names only): those given to it alone and those it was handed from the vault, forgotten one
/// by one or all at once; new ones given without being asked, for this session only.
pub(super) fn dialog(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
    let target = app.questions.keys_of.as_ref().filter(|target| target.window.as_deref() == cx.window_key())?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let said = &t().composer.secrets;
    let (id, run) = match &target.whose {
        Whose::Session(id) => (id, None),
        Whose::Run(run) => (&run.lead, Some(run.name.as_str())),
    };
    let session = session(app, id)?;
    let inherited: Vec<&String> = session.inherited_secrets.iter().flatten().collect();
    let given: Vec<&String> = session.secrets.iter().flatten().filter(|name| !inherited.contains(name)).collect();
    let list = |base: &str, names: &[&String], label: &str| {
        let chips = held_names(base, names, label, |app, name, tx| forget(app, Some(name), tx), theme);
        (!names.is_empty()).then(|| group(Some(label), theme, chips))
    };
    let lasting = app.state.accounts.keys().is_some_and(|keys| keys.storage != KeysStorage::Memory);
    let manage = lasting.then(|| {
        let open = |app: &mut Atrium, tx: &mut Tx| {
            close_dialog(app, tx);
            app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Keys), None));
        };
        let link = text(said.manage).font(sizes::SMALL).color(c.accent).a11y_hidden();
        row().child(
            rune_kit::headless::Button::new(ring(row().cursor(rune::Cursor::Pointer).child(link), theme).key("session-keys-manage")).label(said.manage).on_press(open).build(),
        )
    });
    let rows = KeyRows::get(app, WINDOW)?;
    let submit: Submit = Rc::new(add);
    let form = drawn(app, WINDOW, rows, Some(submit), true, cx);
    let everything = (given.len() + inherited.len() > 1)
        .then(|| Button::new("session-keys-forget-all", said.forget_all).tone(Tone::Danger).on_press(|app: &mut Atrium, tx: &mut Tx| forget(app, None, tx)).build(theme));
    let close = Button::new("session-keys-leave", said.close).on_press(close_dialog).build(theme);
    let give = Button::new("session-keys-give", said.add).tone(Tone::Primary).disabled(!rows.valid()).on_press(add).build(theme);
    let name = run.unwrap_or(display_name(&session.name, session.title.as_deref()));
    let body = col()
        .w_full()
        .gap(sizes::SPACE_3)
        .children(list("session-keys-given", &given, said.given))
        .children(list("session-keys-inherited", &inherited, said.inherited))
        .children(manage)
        .child(form)
        .child(words(format!("{} {}", said.never, said.how_to_use), sizes::SMALL, c.text_muted));
    Some(
        Dialog::new("session-keys-window", &(said.title)(name))
            .on_close(close_dialog)
            .child(body)
            .actions(everything.into_iter().chain([close, give]))
            .build(theme, cx.window_size()),
    )
}

fn trigger_place(id: &str) -> String {
    format!("trigger-{id}-keys")
}

/// The keys an automation hands each run (names only, never shown again once saved): forgotten one by one, added or
/// replaced by name.
pub fn trigger_keys(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let said = &t().composer.secrets;
    let place = trigger_place(id);
    let names: Vec<&String> = app.state.teams.automations().keys.get(id).into_iter().flatten().collect();
    let away = app.state.accounts.keys().and_then(|keys| keys.unreachable.as_ref()?.triggers.get(id)).filter(|names| !names.is_empty()).map(|names| {
        let warning = (t().settings.keys.trigger_unreachable)(names);
        let line = row().w_full().gap(sizes::SPACE_2).items_start().role("status").label(warning.clone()).live_region(LiveRegion::Polite);
        line.child(icons::sized(icons::alert(), sizes::ICON_SM).color(c.permission)).child(words(warning, sizes::SMALL, c.permission).shrink().min_w(0.0).a11y_hidden())
    });
    let trigger = id.to_owned();
    let forget = move |app: &mut Atrium, name: &str, tx: &mut Tx| {
        let message = ClientMessage::ForgetTriggerKey { id: trigger.clone(), name: name.to_owned() };
        app.act(tx, |desk| desk.send(&message));
    };
    let held = (!names.is_empty()).then(|| held_names(&place, &names, said.held, forget, theme));
    let fresh = KeyRows::default();
    let rows = KeyRows::get(app, &place).unwrap_or(&fresh);
    let (opened, left, saved, trigger) = (place.clone(), place.clone(), place.clone(), id.to_owned());
    let save = move |app: &mut Atrium, tx: &mut Tx| {
        let Some(entries) = KeyRows::get(app, &saved).filter(|rows| rows.valid()).map(KeyRows::entries) else { return };
        let message = ClientMessage::TriggerKeys { id: trigger.clone(), entries };
        if app.act(tx, |desk| desk.send(&message)) {
            KeyRows::set(app, &saved, KeyRows::default());
        }
    };
    let save = Button::new(format!("{place}-save"), t().automata.triggers.fields.keys_save).small().disabled(!rows.valid()).on_press(save).build(theme);
    col()
        .key(format!("trigger-{id}"))
        .w_full()
        .gap(sizes::SPACE_2)
        .on_mount(move |app: &mut Atrium, _: &mut Tx| KeyRows::set(app, &opened, KeyRows::default()))
        // as on the page, what is typed goes with its editor
        .on_unmount(move |app: &mut Atrium, _: &mut Tx| KeyRows::drop(app, &left))
        .children(away)
        .children(held)
        .child(drawn(app, &place, rows, None, false, cx))
        .child(row().w_full().justify_end().child(save))
}

#[cfg(test)]
mod tests {
    use super::env_block;

    fn read(pasted: &str) -> Option<Vec<(String, String)>> {
        env_block(pasted).map(|entries| entries.into_iter().map(|(name, value)| (name, value.0)).collect())
    }

    /// reads a pasted .env block, and nothing else as one
    #[test]
    fn a_block_of_an_env_file_is_read_and_nothing_else_as_one() {
        let entry = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        assert_eq!(read("# keys\nexport A=1\nB = \"two words\"\n\nC='x=y'"), Some(vec![entry("A", "1"), entry("B", "two words"), entry("C", "x=y")]));
        assert_eq!(read("sk-abc123"), None, "a lone value");
        assert_eq!(read("A=1\nnot a line"), None);
        assert_eq!(read("  \n# nothing\n"), None);
        assert_eq!(read("export=1\r\nD='"), Some(vec![entry("export", "1"), entry("D", "'")]));
        assert_eq!(read("a base64 key=="), None, "what is before the first = is no name");
    }
}
