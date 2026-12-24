//! The user's own tags: their names, when each is put, their order, and how many sessions have them.

use atrium_core::protocol::SavedTag;
use atrium_core::rules::js;
use atrium_core::rules::tags::{MAX_SAVED_TAGS, MAX_TAG, MAX_TAG_HINT, has_tag, usual_tags};
use atrium_core::words::t;
use rune::{Cx, El, Tx, col, el, row, text};

use super::{change, cut, kept, leave, name_left, told};
use crate::kit::frames::line;
use crate::kit::{Button, Field, digits, icon_button};
use crate::theme::{sizes, tags};
use crate::{Atrium, icons};

/// The key of the rows: while the keyboard is in one, it is not written again.
pub const ROWS: &str = "saved-tags";
/// The usual tags: used at least so many times, and no more than so many at once.
const USUAL: (usize, usize) = (2, 8);
/// The widths of the columns: the name, how many sessions, the buttons.
const COLUMNS: [f32; 3] = [144.0, 48.0, 56.0];

fn add(app: &mut Atrium, tx: &mut Tx) {
    name_left(app, tx);
    let at = kept(app).map_or(0, |kept| kept.tags.len());
    change(app, tx, |kept| kept.tags.push(SavedTag::default()));
    tx.focus_when_shown(format!("tag-name-{at}"), false);
}

fn add_usual(app: &mut Atrium, tx: &mut Tx) {
    name_left(app, tx);
    let Some(kept) = kept(app) else { return };
    let lists = app.state.sessions().iter().map(|session| session.tags.as_deref().unwrap_or_default());
    let room = USUAL.1.min(MAX_SAVED_TAGS.saturating_sub(kept.tags.len()));
    let found: Vec<SavedTag> =
        usual_tags(lists, &kept.tags).into_iter().filter(|(_, count)| *count >= USUAL.0).take(room).map(|(name, _)| SavedTag { name, hint: String::new() }).collect();
    app.tags.no_usual = found.is_empty();
    if !found.is_empty() {
        change(app, tx, |kept| kept.tags.extend(found));
    }
}

fn field(app: &Atrium, at: usize, name: bool) -> El {
    let words = &t().settings.prefs.rows.saved_tags;
    let (key, label, hint, most) = if name { ("tag-name", words.name, words.new_name, MAX_TAG) } else { ("tag-hint", words.when, words.when_placeholder, MAX_TAG_HINT) };
    let side = usize::from(!name);
    let typed = app.tags.rows.get(at).map(|row| row[side].clone()).unwrap_or_default();
    let field = Field::new(format!("{key}-{at}"), label, &typed).placeholder(hint);
    let field = field.on_edit(move |app: &mut Atrium| match app.tags.rows.get_mut(at) {
        Some(row) => &mut row[side],
        None => &mut app.tags.spare,
    });
    let field = field.on_change(move |app: &mut Atrium, tx| {
        let Some(typed) = app.tags.rows.get_mut(at).map(|row| cut(&mut row[side], most)) else { return };
        if name && app.tags.named.as_ref().is_none_or(|(named, _)| *named != at) {
            let before = kept(app).and_then(|kept| kept.tags.get(at)).map(|tag| js::trim(&tag.name).to_owned());
            app.tags.named = before.map(|before| (at, before));
        }
        change(app, tx, |kept| {
            if let Some(tag) = kept.tags.get_mut(at) {
                *(if name { &mut tag.name } else { &mut tag.hint }) = typed;
            }
        });
    });
    let field = field.on_blur(|app: &mut Atrium, tx| {
        name_left(app, tx);
        // what the server said meanwhile
        told(app, tx);
    });
    field.build(&app.look.theme)
}

fn tag_row(app: &Atrium, at: usize, tag: &SavedTag) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.saved_tags;
    let count = app.state.sessions().iter().filter(|session| has_tag(session.tags.as_deref().unwrap_or_default(), &tag.name)).count();
    let count = if js::trim(&tag.name).is_empty() { String::new() } else { count.to_string() };
    let dot = el().size(6.0, 6.0).radius(3.0).fill(theme.tag_dot(tags::hue(&tag.name)));
    let up = (at > 0).then(|| {
        icon_button(format!("tag-up-{at}"), (words.up)(&tag.name), icons::chevron_up()).small().on_press(move |app: &mut Atrium, tx: &mut Tx| {
            name_left(app, tx);
            change(app, tx, |kept| {
                if at < kept.tags.len() {
                    kept.tags.swap(at - 1, at);
                }
            });
        })
    });
    let remove = icon_button(format!("tag-remove-{at}"), (words.remove)(&tag.name), icons::close()).small().on_press(move |app: &mut Atrium, tx: &mut Tx| {
        name_left(app, tx);
        change(app, tx, |kept| {
            if at < kept.tags.len() {
                kept.tags.remove(at);
            }
        });
    });
    let name = row().w(COLUMNS[0]).gap(8.0).items_center().child(dot).child(row().grow(1.0).min_w(0.0).child(field(app, at, true)));
    let when = row().grow(1.0).flex_basis(0.0).min_w(0.0).child(field(app, at, false));
    let count = row().w(COLUMNS[1]).justify_end().child(digits(text(count).font(sizes::SMALL)).color(c.text_faint));
    let actions = row().w(COLUMNS[2]).gap(2.0).justify_end().children(up.map(|up| up.build(theme))).child(remove.build(theme));
    let drawn = row().w_full().py(4.0).gap(8.0).items_center().child(name).child(when).child(count).child(actions);
    col().key(format!("tag-row-{at}")).w_full().child(line(theme)).child(drawn)
}

/// The user's own tags.
pub fn saved(app: &Atrium, _: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.saved_tags;
    let tags = kept(app).map(|kept| kept.tags.as_slice()).unwrap_or_default();
    let full = tags.len() >= MAX_SAVED_TAGS;
    let head = |said: &'static str| text(said).font(sizes::CAPTION).color(c.text_faint).truncate();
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
        body = body.child(col().key(ROWS).w_full().child(names).children(tags.iter().enumerate().map(|(at, tag)| tag_row(app, at, tag))));
    }
    let mut new = Button::new("tags-add", words.add).icon(icons::plus()).disabled(full).on_press(add);
    if full {
        new = new.help(words.full);
    }
    let usual = Button::new("tags-usual", words.usual).icon(icons::sparkles()).disabled(full).on_press(add_usual);
    let none = app.tags.no_usual.then(|| text(words.usual_none).font(sizes::SMALL).color(c.text_muted).wrap().shrink().role("status"));
    let buttons = row().w_full().flex_wrap().gap(8.0).items_center().child(new.build(theme)).child(usual.build(theme)).children(none);
    body.child(buttons).on_unmount(leave)
}
