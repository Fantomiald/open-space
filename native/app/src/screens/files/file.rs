//! The open file: where it is, what can be done with it, then its text, its preview or why there is none.

use std::rc::Rc;

use rune::{Cx, El, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format::{Locale, size};
use snowkite_core::protocol::{OpenedFile, Unreadable};
use snowkite_core::state::workspace::files::{Keep, OpenFile, Preview as Kind, preview_of};
use snowkite_core::words::t;

use super::tree::{dirty_dot, kind_icon, reveal_words, show};
use super::{View, act, editor, explorer, may, reveal};
use crate::kit::shown::{kbd, skeleton};
use crate::kit::{Button, Tone, digits, icon_button};
use crate::screens::menus::editor_button;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// "⌘S", or "Ctrl+S" (`shortcut`, src/lib/platform.ts).
fn shortcut(letter: &str) -> String {
    if cfg!(target_os = "macos") { format!("⌘{letter}") } else { format!("Ctrl+{letter}") }
}

pub(super) fn weigh(bytes: u64) -> String {
    size(if snowkite_core::words::language() == "fr" { Locale::Fr } else { Locale::En }, bytes)
}

/// The tile above a line of words, in an empty place.
pub(super) fn tile(icon: El, theme: &Theme) -> El {
    let c = &theme.colors;
    el().size(48.0, 48.0).center().radius(sizes::RADIUS_LG).fill(c.tint_1).border(1.0, c.border).child(icon)
}

/// The middle of a pane that has nothing else.
pub(super) fn middle() -> El {
    col().key("files-nothing").w_full().grow(1.0).min_h(0.0).items_center().justify_center().gap(sizes::SPACE_2).padding(sizes::SPACE_6)
}

pub(super) fn said(words: &str, theme: &Theme) -> El {
    text(words.to_owned()).font(sizes::BODY).color(theme.colors.text_muted).wrap().max_w(216.0).align(rune::Align::Center)
}

/// Lines of uneven length where the text will be, while it comes.
fn loading(theme: &Theme) -> El {
    let lines = [62.0, 84.0, 45.0, 70.0, 30.0, 76.0, 52.0].map(|part| row().w_frac(part / 100.0).child(skeleton(0.0, 8.8, 4.4, theme).w_full()));
    col().key("files-loading").role("status").label(t().session.explorer.loading).w_full().grow(1.0).gap(16.0).pt(sizes::SPACE_4).pr(sizes::SPACE_4).pl(52.0).children(lines)
}

fn reveal_press(id: &str, path: &str) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    let (id, path) = (id.to_owned(), path.to_owned());
    move |app: &mut Snowkite, tx: &mut Tx| reveal(app, &id, &path, tx)
}

fn save(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    act(app, tx, |files, store, effects| files.save(id, store, effects));
}

/// Cmd+S in the editor.
pub(super) fn save_typed(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if may(app, id, "writeFile") {
        save(app, id, tx);
    }
}

fn head(app: &Snowkite, id: &str, file: &OpenFile, svg: bool, as_code: bool, narrow: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.explorer;
    let path = &file.disk.path;
    let dirty = file.draft.is_some();
    let mut parts: Vec<&str> = path.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    let mut crumbs = row().grow(1.0).min_w(0.0).h_full().items_center().clip_rounded(0.0);
    let mut above = String::new();
    for part in parts {
        above = if above.is_empty() { part.to_owned() } else { format!("{above}/{part}") };
        let (of, folder) = (id.to_owned(), above.clone());
        let word = text(part.to_owned()).font(sizes::SMALL).color(c.text_muted).group_color(c.text).truncate().shrink().min_w(0.0);
        let crumb = row()
            .key(format!("files-{id}-crumb-{}", above.replace('/', "\0")))
            .role("button")
            .label(part.to_owned())
            .help((words.show_folder)(&above))
            .shrink()
            .min_w(24.0)
            .px(sizes::SPACE_1)
            .py(1.0)
            .radius(sizes::RADIUS_SM)
            .hover_group()
            .hover_fill(c.tint_2)
            .cursor(rune::Cursor::Pointer)
            .focusable(true)
            .focus_ring(1.5, -1.5, c.accent)
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| show(app, &of, &folder, tx))
            .press_on_return()
            .child(word.a11y_hidden());
        crumbs = crumbs.child(crumb).child(icons::sized(icons::chevron_right(), sizes::ICON_XS).color(c.text_muted).opacity(0.6));
    }
    let name = row()
        .items_center()
        .gap(6.0)
        .min_w(0.0)
        .child(kind_icon(name, sizes::ICON_SM, theme))
        .child(text(name.to_owned()).font(TextStyle { weight: sizes::MEDIUM, ..sizes::BODY }).color(c.text).truncate());
    crumbs = crumbs.child(name).children(dirty.then(|| row().pl(sizes::SPACE_2).pr(3.0).child(dirty_dot(theme))));

    let mut line = row().w_full().h(43.0).pr(sizes::SPACE_2).pl(if narrow { sizes::SPACE_1 } else { sizes::SPACE_3 }).gap(sizes::SPACE_1).items_center();
    if narrow {
        let of = id.to_owned();
        let back = icon_button(format!("files-{id}-back"), words.back_to_tree, icons::back()).small();
        line = line.child(back.on_press(move |app: &mut Snowkite, _: &mut Tx| super::view(app, &of).file_side = false).build(theme));
    }
    line = line.child(crumbs);
    if svg {
        let (words, icon) = if as_code { (words.show_preview, icons::preview()) } else { (words.show_code, icons::code()) };
        let (of, next) = (id.to_owned(), (!as_code).then(|| path.clone()));
        let button = icon_button(format!("files-{id}-code"), words, icon).small().pressed(as_code).disabled(dirty);
        line = line.child(button.on_press(move |app: &mut Snowkite, _: &mut Tx| super::view(app, &of).code_of = next.clone()).build(theme));
    }
    if may(app, id, "revealFile") && file.disk.text.is_none() && file.disk.unreadable != Some(Unreadable::Missing) && !file.loading {
        line = line.child(icon_button(format!("files-{id}-reveal"), reveal_words(), icons::reveal()).small().on_press(reveal_press(id, path)).build(theme));
    }
    if file.disk.not_utf8 {
        line = line.child(text(words.not_utf8).font(sizes::SMALL).color(c.text_muted).help(words.not_utf8_title));
    }
    if !file.loading && file.disk.unreadable != Some(Unreadable::Missing) {
        let (of, path) = (id.to_owned(), path.clone());
        let opened = move |app: &Snowkite| {
            let editor = app.files.views.get(&of).and_then(|view| view.editor.as_ref()).filter(|editor| editor.path == path);
            OpenedFile { root: None, path: path.clone(), line: editor.map(|editor| editor.line() as u64) }
        };
        line = line.children(editor_button(app, &format!("files-{id}-editor"), id, Rc::new(opened)));
    }
    if file.saving {
        return line.child(text(words.saving).font(sizes::SMALL).color(c.text_muted).role("status"));
    }
    if dirty && file.conflict.is_none() && !file.disk.not_utf8 && may(app, id, "writeFile") {
        let of = id.to_owned();
        let button = Button::new(format!("files-{id}-save"), words.save).tone(Tone::Primary).icon(icons::save()).help((words.save_title)(&shortcut("S")));
        let button = if narrow { button } else { button.after(kbd(&shortcut("S"), true, theme)) };
        line = line.child(button.on_press(move |app: &mut Snowkite, tx: &mut Tx| save(app, &of, tx)).build(theme));
    }
    line
}

/// The session changed the file meanwhile: one line, and its two ways out.
fn conflict(id: &str, narrow: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().session.explorer;
    let choice = |key: &str, words: &str, tone, keep| {
        let of = id.to_owned();
        Button::new(format!("files-{id}-{key}"), words)
            .tone(tone)
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| act(app, tx, |files, store, effects| files.settle(&of, keep, store, effects)))
            .build(theme)
    };
    let choices = row().gap(sizes::SPACE_1).child(choice("disk", words.take_disk, Tone::Quiet, Keep::Disk)).child(choice("mine", words.keep_mine, Tone::Primary, Keep::Mine));
    let line = row().w_full().gap(sizes::SPACE_2).items_center().child(icons::sized(icons::alert(), sizes::ICON_MD).color(c.permission));
    let line = line.child(text(words.conflict).font(sizes::BODY).color(c.text).wrap().grow(1.0).min_w(0.0));
    let body = col().w_full().role("alert").fill(c.permission_soft).py(sizes::SPACE_2).pr(sizes::SPACE_2).pl(sizes::SPACE_3).gap(sizes::SPACE_2);
    let body = if narrow { body.child(line).child(row().w_full().justify_end().child(choices)) } else { body.child(line.child(choices)) };
    col().key(format!("files-{id}-conflict")).w_full().child(body).child(el().w_full().h(sizes::BORDER).fill(c.permission.alpha(0.3)))
}

/// Why there is no text, and how large the file is.
pub(super) fn unreadable(app: &Snowkite, id: &str, file: &OpenFile) -> El {
    let theme = &app.look.theme;
    let words = &t().session.explorer;
    let why = file.disk.unreadable.as_ref();
    let name = file.disk.path.rsplit('/').next().unwrap_or_default();
    let weight = file.disk.size.map(|size| digits(text(weigh(size)).font(sizes::SMALL)).color(theme.colors.text_muted));
    let reveals = (may(app, id, "revealFile") && why != Some(&Unreadable::Missing))
        .then(|| Button::new(format!("files-{id}-reveal-it"), reveal_words()).icon(icons::reveal()).small().on_press(reveal_press(id, &file.disk.path)).build(theme));
    let words = match why {
        Some(Unreadable::TooBig) => words.too_big,
        Some(Unreadable::Missing) => words.missing,
        _ => words.binary,
    };
    middle().child(tile(kind_icon(name, sizes::ICON_LG, theme), theme)).child(said(words, theme)).children(weight).children(reveals)
}

/// An SVG is a text and a picture: shown as a picture, its code a press away, and while it is edited.
fn is_svg(file: &OpenFile) -> bool {
    preview_of(&file.disk.path) == Some(Kind::Image) && file.disk.text.is_some()
}

/// What shows is the preview of the file, not its text.
pub(super) fn pictured(view: &View, file: &OpenFile) -> bool {
    let as_code = is_svg(file) && (view.code_of.as_ref() == Some(&file.disk.path) || file.draft.is_some());
    view.preview.is_some() && !as_code
}

pub(super) fn pane(app: &Snowkite, id: &str, view: &View, narrow: bool, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let whole = col().key(format!("files-{id}-file")).w_full().h_full().min_h(0.0);
    let Some(file) = &explorer(app, id).file else { return whole };
    let svg = is_svg(file);
    let as_code = svg && !pictured(view, file);
    let head = head(app, id, file, svg, as_code, narrow);
    let whole = whole.child(head).child(el().w_full().h(sizes::BORDER).fill(theme.colors.border));
    let whole = whole.children(file.conflict.is_some().then(|| conflict(id, narrow, theme)));
    whole.child(match (&view.preview, &view.editor) {
        _ if file.loading => loading(theme),
        (Some(preview), _) if pictured(view, file) => preview.view(app, id, file),
        (_, Some(editor)) => editor::pane(app, id, editor, cx),
        _ => unreadable(app, id, file),
    })
}
