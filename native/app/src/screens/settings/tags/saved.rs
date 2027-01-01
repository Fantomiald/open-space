//! The user's own tags: their names, when each is put, their order, and how many sessions have them.

use rune::{Cursor, Cx, El, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::SavedTag;
use snowkite_core::rules::js;
use snowkite_core::rules::tags::{MAX_SAVED_TAGS, MAX_TAG, MAX_TAG_HINT, has_tag, usual_tags};
use snowkite_core::words::t;

use super::{change, cut, leave, name_left, told};
use crate::kit::frames::{empty, line};
use crate::kit::over::{menu_check, menu_line, menu_row};
use crate::kit::{Button, Create, Field, Popover, Tone, digits, icon_button, over, ring};
use crate::screens::shared::sure::{self, Ask};
use crate::theme::{sizes, tags};
use crate::{Snowkite, icons};

/// The usual tags: used at least so many times, and no more than so many at once.
const USUAL: (usize, usize) = (2, 8);
/// The widths of the columns: the name, how many sessions, the buttons.
const COLUMNS: [f32; 3] = [144.0, 48.0, 56.0];

/// The keys of the two fields of a tag: while the keyboard is in one, it is not written again.
pub fn fields(at: usize) -> [String; 2] {
    [format!("tag-name-{at}"), format!("tag-hint-{at}")]
}

pub fn dot_key(at: usize) -> String {
    format!("tag-hue-{at}")
}

fn add(app: &mut Snowkite, tx: &mut Tx) {
    name_left(app, tx);
    let at = app.tags.tags.len();
    change(app, tx, |kept| kept.tags.push(SavedTag::default()));
    tx.focus_when_shown(format!("tag-name-{at}"), false);
}

fn add_usual(app: &mut Snowkite, tx: &mut Tx) {
    name_left(app, tx);
    let tags = &app.tags.tags;
    let lists = app.state.sessions().iter().map(|session| session.tags.as_deref().unwrap_or_default());
    let room = USUAL.1.min(MAX_SAVED_TAGS.saturating_sub(tags.len()));
    let found: Vec<SavedTag> =
        usual_tags(lists, tags).into_iter().filter(|(_, count)| *count >= USUAL.0).take(room).map(|(name, _)| SavedTag { name, hint: String::new(), hue: None }).collect();
    app.tags.no_usual = found.is_empty();
    if !found.is_empty() {
        change(app, tx, |kept| kept.tags.extend(found));
    }
}

fn field(app: &Snowkite, at: usize, name: bool) -> El {
    let words = &t().settings.prefs.rows.saved_tags;
    let (key, label, hint, most) = if name { ("tag-name", words.name, words.new_name, MAX_TAG) } else { ("tag-hint", words.when, words.when_placeholder, MAX_TAG_HINT) };
    let side = usize::from(!name);
    let typed = app.tags.rows.get(at).map(|row| row[side].clone()).unwrap_or_default();
    let field = Field::new(format!("{key}-{at}"), label, &typed).placeholder(hint);
    let field = field.on_edit(move |app: &mut Snowkite| match app.tags.rows.get_mut(at) {
        Some(row) => &mut row[side],
        None => &mut app.tags.spare,
    });
    let field = field.on_change(move |app: &mut Snowkite, tx| {
        let Some(typed) = app.tags.rows.get_mut(at).map(|row| cut(&mut row[side], most)) else { return };
        if name && app.tags.named.as_ref().is_none_or(|(named, _)| *named != at) {
            let before = app.tags.tags.get(at).map(|tag| js::trim(&tag.name).to_owned());
            app.tags.named = before.map(|before| (at, before));
        }
        change(app, tx, |kept| {
            if let Some(tag) = kept.tags.get_mut(at) {
                *(if name { &mut tag.name } else { &mut tag.hint }) = typed;
            }
        });
    });
    let field = field.on_blur(|app: &mut Snowkite, tx| {
        name_left(app, tx);
        // what the server said meanwhile
        told(app, tx);
    });
    field.build(&app.look.theme)
}

/// The colours in a line of the menu.
const LINE: usize = 6;

/// The dot of a tag, which opens the twelve colours and the choice of none.
fn dot(app: &Snowkite, at: usize, tag: &SavedTag, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.saved_tags;
    let key = dot_key(at);
    let open = app.tags.is_open(&key);
    let said = (words.color_of)(&tag.name);
    let shown = tags::hue(&tag.name, std::slice::from_ref(tag));
    let round = |hue: Option<usize>, size: f32| el().size(size, size).radius(size / 2.0).fill(theme.tag_dot(hue));
    let body = row().key(key.clone()).size(24.0, 24.0).center().radius(sizes::RADIUS_SM).hover_fill(c.tint_2).cursor(Cursor::Pointer).child(round(shown, 10.0)).help(words.color);
    let body = if open { body.fill(c.tint_2) } else { body };
    let opened = key.clone();
    let toggle = move |app: &mut Snowkite, _: &mut Tx| app.tags.open = (!open).then(|| opened.clone());
    let button = headless::Button::new(ring(body, theme)).label(said.clone()).on_press(toggle).build();
    let choice = |id: String, body: El, name: String, hue: Option<u8>, checked: bool| {
        let pick = move |app: &mut Snowkite, tx: &mut Tx| {
            app.tags.open = None;
            change(app, tx, |kept| {
                if let Some(tag) = kept.tags.get_mut(at) {
                    tag.hue = hue;
                }
            });
        };
        let body = body.key(format!("{key}-{id}"));
        headless::Button::new(ring(body, theme)).label(name).on_press(pick).build().role("menuitemradio").checked(checked)
    };
    let swatch = |hue: usize| {
        let body = row().size(28.0, 28.0).center().radius(sizes::RADIUS_SM).hover_fill(c.tint_2).cursor(Cursor::Pointer).child(round(Some(hue), 16.0));
        let body = if Some(hue) == shown { body.border(1.5, c.text) } else { body };
        let swatch = choice(hue.to_string(), body, (words.color_number)(hue as f64 + 1.0), u8::try_from(hue).ok(), Some(hue) == shown);
        if Some(hue) == shown { swatch.autofocus() } else { swatch }
    };
    let content = || {
        let lines = (0..tags::COLORS.len()).step_by(LINE).map(|from| row().gap(2.0).children((from..from + LINE).map(swatch)));
        let none = text(words.color_none).font(sizes::SMALL).color(c.text).grow(1.0).a11y_hidden();
        let none = menu_row(String::new(), c).child(none).child(menu_check(tag.hue.is_none(), c));
        let none = choice("none".to_owned(), none, words.color_none.to_owned(), None, tag.hue.is_none());
        let none = if shown.is_none() { none.autofocus() } else { none };
        col().role("menu").label(said.clone()).directional_focus().children(lines).child(menu_line(c)).child(none)
    };
    Popover::new(&format!("{key}-menu"), &said, button, open).from_left().on_close(|app: &mut Snowkite, _| app.tags.open = None).content(content).build(theme, layer)
}

fn tag_row(app: &Snowkite, at: usize, tag: &SavedTag, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.saved_tags;
    let count = app.state.sessions().iter().filter(|session| has_tag(session.tags.as_deref().unwrap_or_default(), &tag.name)).count();
    let count = if js::trim(&tag.name).is_empty() { String::new() } else { count.to_string() };
    let up = (at > 0).then(|| {
        icon_button(format!("tag-up-{at}"), (words.up)(&tag.name), icons::chevron_up()).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            name_left(app, tx);
            change(app, tx, |kept| {
                if at < kept.tags.len() {
                    kept.tags.swap(at - 1, at);
                }
            });
        })
    });
    let gone = move |app: &mut Snowkite, tx: &mut Tx| {
        name_left(app, tx);
        change(app, tx, |kept| {
            if at < kept.tags.len() {
                kept.tags.remove(at);
            }
        });
    };
    let remove = icon_button(format!("tag-remove-{at}"), (words.remove)(&tag.name), icons::remove()).tone(Tone::Danger);
    let remove = if js::trim(&tag.name).is_empty() {
        remove.on_press(gone).build(theme)
    } else {
        let sure = &t().common.sure;
        sure::button(remove, Ask::new((sure.delete)(&tag.name), sure.delete_yes).said(sure.tag), gone, theme)
    };
    let name = row().w(COLUMNS[0]).gap(8.0).items_center().child(dot(app, at, tag, layer)).child(row().grow(1.0).min_w(0.0).child(field(app, at, true)));
    let when = row().grow(1.0).flex_basis(0.0).min_w(0.0).child(field(app, at, false));
    let count = row().w(COLUMNS[1]).justify_end().child(digits(text(count).font(sizes::SMALL)).color(c.text_faint));
    let actions = row().w(COLUMNS[2]).gap(2.0).justify_end().children(up.map(|up| up.build(theme))).child(remove);
    let drawn = row().w_full().py(4.0).gap(8.0).items_center().child(name).child(when).child(count).child(actions);
    col().key(format!("tag-row-{at}")).w_full().child(line(theme)).child(drawn)
}

/// The user's own tags.
pub fn saved(app: &Snowkite, _: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.saved_tags;
    let tags = &app.tags.tags;
    let head = |said: &'static str| text(said).font(sizes::CAPTION).color(c.text_faint).truncate();
    let mut layer = vec![];
    let mut body = col().key("saved").w_full().gap(12.0);
    if !tags.is_empty() {
        let names = row()
            .w_full()
            .pb(4.0)
            .gap(8.0)
            .child(row().w(COLUMNS[0]).child(head(words.name)))
            .child(row().grow(1.0).flex_basis(0.0).min_w(0.0).child(head(words.when)))
            .child(row().w(COLUMNS[1]).justify_end().child(head(words.count)))
            .child(el().w(COLUMNS[2]));
        body = body.child(col().key("saved-tags").w_full().child(names).children(tags.iter().enumerate().map(|(at, tag)| tag_row(app, at, tag, &mut layer))));
    }
    if tags.is_empty() {
        body = body.child(empty(icons::tag(), words.none, Some(words.none_text), theme).key("saved-none").py(20.0));
    }
    let none = app.tags.no_usual.then(|| text(words.usual_none).font(sizes::SMALL).color(c.text_muted).wrap().shrink().role("status"));
    // in a box of its own: the rules above have such a layer too
    col().w_full().child(over(body.children(none).on_unmount(leave), layer))
}

/// What adds one, or those used the most, at the right of the title.
pub fn new_tag_buttons(app: &Snowkite) -> El {
    let theme = &app.look.theme;
    let words = &t().settings.prefs.rows.saved_tags;
    let full = app.tags.tags.len() >= MAX_SAVED_TAGS;
    let new = Create::new("tags-add", words.add).disabled(full);
    let new = if full { new.help(words.full) } else { new };
    let usual = Button::new("tags-usual", words.usual).icon(icons::sparkles()).tone(Tone::Quiet).disabled(full).on_press(add_usual);
    row().gap(4.0).items_center().child(usual.build(theme)).child(new.on_press(add, theme))
}
