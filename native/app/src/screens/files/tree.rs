//! The tree: folders unfolded in place, a file opened, and from their line files and folders made, renamed and put in
//! the Trash. It is one stop of Tab; the arrows walk it as in the Finder.

use std::borrow::Cow;

use rune::{Cursor, Cx, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, Shadow, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless::text_field::TextField;
use snowkite_core::help::format::{folder_name, without_trailing_separator};
use snowkite_core::protocol::{FileAction, Session};
use snowkite_core::rules::shortcuts::ShortcutAction;
use snowkite_core::state::desk::ProjectSearch;
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::files::{FileKind, TreeRow, file_kind, join_path, parent_of, tree_rows};
use snowkite_core::state::workspace::reach_of;
use snowkite_core::words::t;

use super::{View, act, explorer, may, moved, open, put_aside, reveal, view};
use crate::kit::over::Dialog;
use crate::kit::shown::skeleton;
use crate::kit::{Button, Tone, icon_button};
use crate::screens::menus::{Item, MenuItems, context_menu};
use crate::screens::palette::keys_of;
use crate::screens::shared::marks::away_note;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const ROW: f32 = 28.0;
const INDENT: f32 = 14.0;

/// A name being written: for a new file or folder in `folder`, or a new one for `path`.
pub(super) struct Naming {
    of: Named,
    pub edit: TextEdit,
}

#[derive(Clone, PartialEq)]
enum Named {
    New { folder: bool, inside: String },
    Rename { path: String, folder: bool },
}

/// What is about to go to the Trash, asked about in this window.
pub(super) struct Removing {
    session: String,
    row: TreeRow,
    window: Option<String>,
}

/// A line drawn: a file, a folder, or the field of a name.
#[derive(Clone)]
pub(super) enum Line {
    Row(TreeRow),
    Naming { depth: usize },
}

/// The key of a line: "/" is what Rune's paths of keys are cut at.
pub(super) fn key_of(id: &str, path: &str) -> String {
    format!("files-{id}-row-{}", path.replace('/', "\0"))
}

fn tree_key(id: &str) -> String {
    format!("files-{id}-tree")
}

fn naming_key(id: &str) -> String {
    format!("files-{id}-naming")
}

/// The lines as they are to be drawn, from what is listed, unfolded and being named.
pub(super) fn list(app: &mut Snowkite, id: &str) {
    let rows = tree_rows(explorer(app, id));
    let view = view(app, id);
    let named = view.naming.as_ref().map(|naming| naming.of.clone());
    let mut lines = Vec::with_capacity(rows.len() + 1);
    if matches!(&named, Some(Named::New { inside, .. }) if inside.is_empty()) {
        lines.push(Line::Naming { depth: 0 });
    }
    for row in rows {
        let (inside, depth) = (matches!(&named, Some(Named::New { inside, .. }) if *inside == row.path), row.depth);
        let renamed = matches!(&named, Some(Named::Rename { path, .. }) if *path == row.path);
        lines.push(if renamed { Line::Naming { depth } } else { Line::Row(row) });
        if inside {
            lines.push(Line::Naming { depth: depth + 1 });
        }
    }
    view.lines = lines;
}

impl View {
    fn rows(&self) -> impl Iterator<Item = &TreeRow> {
        self.lines.iter().filter_map(|line| if let Line::Row(row) = line { Some(row) } else { None })
    }

    fn row(&self, path: &str) -> Option<&TreeRow> {
        self.rows().find(|row| row.path == path)
    }
}

fn start(app: &mut Snowkite, id: &str, of: Named, tx: &mut Tx) {
    let name = if let Named::Rename { path, .. } = &of { path.rsplit('/').next().unwrap_or(path) } else { "" };
    let mut edit = TextEdit::new(name);
    edit.set_max_len(Some(255));
    // the name selected without its end, as in the Finder
    let end = name.rfind('.').filter(|dot| *dot > 0).unwrap_or(name.len());
    edit.set_selection(0, end);
    if let Named::New { inside, .. } = &of
        && !inside.is_empty()
        && !explorer(app, id).expanded.contains(inside)
    {
        let inside = inside.clone();
        act(app, tx, |files, store, effects| files.toggle(id, &inside, store, effects));
    }
    view(app, id).naming = Some(Naming { of, edit });
    list(app, id);
    tx.scroll_into_view(naming_key(id));
    tx.focus_when_shown(naming_key(id), false);
}

fn give_up(app: &mut Snowkite, id: &str) {
    view(app, id).naming = None;
    list(app, id);
}

/// Enter in the field: the name is given.
fn name(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(Naming { of, edit }) = view(app, id).naming.take() else { return };
    list(app, id);
    tx.focus(tree_key(id), false);
    let name = edit.text.trim().to_owned();
    if name.is_empty() {
        return;
    }
    let action = match of {
        Named::New { folder: true, inside } => FileAction::NewFolder { folder: inside, name },
        Named::New { folder: false, inside } => {
            put_aside(app, id);
            view(app, id).file_side = true;
            FileAction::NewFile { folder: inside, name }
        }
        Named::Rename { path, .. } => {
            if path.rsplit('/').next() == Some(&name) {
                return;
            }
            let to = join_path(parent_of(&path), &name);
            let view = view(app, id);
            moved(&mut view.aside, &path, Some(&to));
            view.cursor = Some(to);
            FileAction::Rename { path, name }
        }
    };
    act(app, tx, |files, store, effects| files.act(id, action, store, effects));
}

fn pick(app: &mut Snowkite, id: &str, row: &TreeRow, tx: &mut Tx) {
    view(app, id).cursor = Some(row.path.clone());
    if row.folder {
        act(app, tx, |files, store, effects| files.toggle(id, &row.path, store, effects));
    } else {
        open(app, id, &row.path, tx);
    }
}

/// A folder of the path above the file: shown in the tree, its line with the keyboard.
pub(super) fn show(app: &mut Snowkite, id: &str, folder: &str, tx: &mut Tx) {
    act(app, tx, |files, store, effects| files.reveal(id, folder, store, effects));
    let view = view(app, id);
    view.file_side = false;
    view.cursor = Some(folder.to_owned());
    tx.scroll_into_view(key_of(id, folder));
    tx.focus_when_shown(tree_key(id), false);
}

fn remove(app: &mut Snowkite, id: &str, row: TreeRow, tx: &Tx) {
    app.files.removing = Some(Removing { session: id.to_owned(), row, window: tx.window_key().map(str::to_owned) });
}

fn key(app: &mut Snowkite, id: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    let view = view(app, id);
    let rows: Vec<TreeRow> = view.rows().cloned().collect();
    let at = view.cursor.as_ref().and_then(|cursor| rows.iter().position(|row| row.path == *cursor));
    let plain = event.mods == Mods::default();
    let Some(row) = at.map(|at| rows[at].clone()) else {
        // nothing is chosen yet: the first arrow goes to the first line
        let first = rows.first().filter(|_| plain && matches!(event.key, Key::Down | Key::Up | Key::Home | Key::End));
        return first.is_some_and(|row| go(app, id, Some(row), tx));
    };
    let at = at.unwrap_or_default();
    let writes = may(app, id, "fileAction");
    let unfolded = row.folder && explorer(app, id).expanded.contains(&row.path);
    match event.key {
        Key::Delete if writes => remove(app, id, row, tx),
        Key::Backspace if writes && event.mods.cmd => remove(app, id, row, tx),
        _ if !plain => return false,
        Key::Down => return go(app, id, rows.get(at + 1), tx),
        Key::Up => return go(app, id, at.checked_sub(1).map(|at| &rows[at]), tx),
        Key::Home => return go(app, id, rows.first(), tx),
        Key::End => return go(app, id, rows.last(), tx),
        Key::Right if unfolded => return go(app, id, rows.get(at + 1), tx),
        Key::Right if !row.folder => return false,
        Key::Left if !unfolded => return go(app, id, rows.iter().find(|each| each.path == parent_of(&row.path)), tx),
        Key::Right | Key::Left | Key::Enter => pick(app, id, &row, tx),
        Key::Text(ref space) if space == " " => pick(app, id, &row, tx),
        Key::Function(2) if writes => start(app, id, Named::Rename { path: row.path, folder: row.folder }, tx),
        _ => return false,
    }
    true
}

fn go(app: &mut Snowkite, id: &str, row: Option<&TreeRow>, tx: &mut Tx) -> bool {
    let Some(row) = row else { return false };
    view(app, id).cursor = Some(row.path.clone());
    tx.scroll_into_view(key_of(id, &row.path));
    true
}

/// A file's icon, tinted by what it is.
pub fn kind_icon(name: &str, size: f32, theme: &Theme) -> El {
    let c = &theme.colors;
    let (icon, color) = match file_kind(name) {
        FileKind::Code => (icons::file_code(), c.working),
        FileKind::Markup => (icons::file_code(), c.peer),
        FileKind::Data => (icons::file_data(), c.permission),
        FileKind::Table => (icons::file_table(), c.permission),
        FileKind::Text => (icons::file_text(), c.text),
        FileKind::Config => (icons::file_config(), c.compact),
        FileKind::Lock => (icons::file_lock(), c.text_muted),
        FileKind::Image => (icons::file_image(), c.reply),
        FileKind::Video => (icons::file_video(), c.reply),
        FileKind::Audio => (icons::file_audio(), c.reply),
        FileKind::Archive => (icons::file_archive(), c.text_muted),
        FileKind::Other => (icons::file(), c.text_muted),
    };
    icons::sized(icon, size).color(color)
}

fn folder_icon(unfolded: bool, theme: &Theme) -> El {
    icons::sized(if unfolded { icons::folder_open() } else { icons::folder() }, sizes::ICON_SM).color(theme.colors.accent)
}

/// The mark of what is typed and not saved.
pub(super) fn dirty_dot(theme: &Theme) -> El {
    let c = &theme.colors;
    let words = t().session.explorer.unsaved;
    let halo = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 3.0, color: c.permission_soft, inset: false };
    el().role("img").label(words).help(words).size(7.2, 7.2).radius(3.6).fill(c.permission).box_shadow(halo)
}

fn menu(app: &Snowkite, id: &str, path: Option<&str>) -> MenuItems {
    let words = &t().session.explorer;
    let row = path.and_then(|path| app.files.views.get(id)?.row(path)).cloned();
    let mut items = MenuItems::new(row.as_ref().map_or(words.tree, |row| &row.name));
    // its line went meanwhile
    if path.is_some() && row.is_none() {
        return items;
    }
    let writes = may(app, id, "fileAction");
    if writes {
        let inside = row.as_ref().map(|row| if row.folder { row.path.as_str() } else { parent_of(&row.path) }).unwrap_or_default();
        for (words, icon, folder) in [(words.new_file, icons::new_file(), false), (words.new_folder, icons::new_folder(), true)] {
            let (id, inside) = (id.to_owned(), inside.to_owned());
            items = items.item(Item::new(words).icon(icon).on_select(move |app, tx| start(app, &id, Named::New { folder, inside: inside.clone() }, tx)));
        }
    }
    let Some(row) = row else {
        let id = id.to_owned();
        let again = Item::new(t().session.panel.refresh).icon(icons::refresh()).apart(true);
        return items.item(again.on_select(move |app, tx| act(app, tx, |files, store, effects| files.refresh(&id, store, effects))));
    };
    let cwd = super::session(app, id).map(|session| without_trailing_separator(&session.cwd)).unwrap_or_default();
    let whole = format!("{cwd}/{}", row.path);
    items = items.item(Item::new(words.copy_path).icon(icons::copy()).apart(true).on_select(move |_, tx| tx.copy(whole.clone())));
    if may(app, id, "revealFile") {
        let (id, path) = (id.to_owned(), row.path.clone());
        items = items.item(Item::new(reveal_words()).icon(icons::reveal()).on_select(move |app, tx| reveal(app, &id, &path, tx)));
    }
    if writes {
        let (named, gone, renamed) = (id.to_owned(), id.to_owned(), Named::Rename { path: row.path.clone(), folder: row.folder });
        items = items
            .item(Item::new(words.rename_it).icon(icons::pencil()).apart(true).on_select(move |app, tx| start(app, &named, renamed.clone(), tx)))
            .item(Item::new(words.remove_confirm).icon(icons::remove()).danger(true).on_select(move |app, tx| remove(app, &gone, row.clone(), tx)));
    }
    items
}

pub(super) fn reveal_words() -> &'static str {
    let words = &t().session.explorer;
    if cfg!(target_os = "windows") { words.reveal_windows } else { words.reveal }
}

/// A small button of the head or of a line.
fn tool(key: String, words: String, icon: El, theme: &Theme, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    icon_button(key, words, icon).small().on_press(press).build(theme)
}

pub(super) fn pane(app: &Snowkite, session: &Session, view: &View) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.explorer;
    let id = session.id.as_str();
    let root = folder_name(without_trailing_separator(&session.cwd));
    let mut tools = row().gap(2.0);
    if may(app, id, "searchText") {
        let of = id.to_owned();
        let words = format!("{} ({})", t().search.project.search_files, keys_of(app, ShortcutAction::SearchFiles));
        tools = tools.child(tool(format!("files-{id}-search"), words, icons::search(), theme, move |app, tx| {
            app.show(&of, tx);
            app.act(tx, |desk| desk.open_project_search(Some(ProjectSearch::Text)));
        }));
    }
    if may(app, id, "fileAction") {
        for (key, words, icon, folder) in [("new-file", words.new_file, icons::new_file(), false), ("new-folder", words.new_folder, icons::new_folder(), true)] {
            let of = id.to_owned();
            tools = tools.child(tool(format!("files-{id}-{key}"), words.to_owned(), icon, theme, move |app, tx| start(app, &of, Named::New { folder, inside: String::new() }, tx)));
        }
    }
    let of = id.to_owned();
    tools = tools.child(tool(format!("files-{id}-refresh"), t().session.panel.refresh.to_owned(), icons::refresh(), theme, move |app, tx| {
        act(app, tx, |files, store, effects| files.refresh(&of, store, effects));
    }));
    let name = text(root.to_owned()).font(TextStyle { weight: sizes::MEDIUM, ..sizes::BODY }).color(c.text).truncate();
    let head = row().w_full().h(43.0).pl(sizes::SPACE_3).pr(sizes::SPACE_2).gap(sizes::SPACE_2).items_center();
    let head = head.child(name.grow(1.0).min_w(0.0).help(session.cwd.clone())).child(tools);

    let store = &app.state.store;
    let away = away_note(&format!("files-{id}-away"), session.machine.as_deref(), None, store, theme).map(|note| row().w_full().padding(sizes::SPACE_3).child(note));
    let listed = explorer(app, id).folders.contains_key("");
    let here = store.connection() != Connection::Live || reach_of(store, session.machine.as_deref()).is_some();
    let waiting = (!listed && here).then(|| {
        let lines = [58.0, 72.0, 40.0, 66.0, 50.0]
            .map(|part| row().w_full().h(ROW).px(sizes::SPACE_2).items_center().child(row().w_frac(part / 100.0).child(skeleton(0.0, 8.8, 4.4, theme).w_full())));
        col().w_full().children(lines).a11y_hidden()
    });
    let nothing = (listed && view.lines.is_empty()).then(|| row().w_full().padding(sizes::SPACE_3).child(text(words.empty).font(sizes::BODY).color(c.text_muted)));

    let (of, drawn, pressed) = (id.to_owned(), id.to_owned(), id.to_owned());
    let lines = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        view.lines.len(),
        ROW,
        move |app: &Snowkite, at| match app.files.views.get(&of).and_then(|view| view.lines.get(at)) {
            Some(Line::Row(row)) => Cow::Owned(key_of(&of, &row.path)),
            Some(Line::Naming { .. }) => Cow::Owned(format!("{}-row", naming_key(&of))),
            None => Cow::Borrowed(""),
        },
        move |app: &Snowkite, at| line(app, &drawn, at),
    );
    let mut rows = col().key(tree_key(id)).role("tree").label(words.tree).busy(!listed).w_full().focusable(true).no_focus_ring();
    let of = id.to_owned();
    rows = rows.on_focus_change(move |app: &mut Snowkite, on, _| self::view(app, &of).focused = on);
    rows = rows.on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| key(app, &pressed, event, tx));
    if let Some(cursor) = view.cursor.as_ref().filter(|cursor| view.row(cursor).is_some()) {
        rows = rows.active_descendant(key_of(id, cursor));
    }
    // from the keyboard, the menu of the line it is on
    let (of, at) = (id.to_owned(), view.cursor.clone());
    let rows = context_menu(tree_key(id), rows.child(lines), move |app| menu(app, &of, at.as_deref()));
    let body = col().key(format!("files-{id}-list")).w_full().grow(1.0).min_h(0.0).px(sizes::SPACE_1).pt(sizes::SPACE_1).pb(sizes::SPACE_6).scroll(ScrollSpec::default());
    let body = body.children(waiting).children(nothing).child(rows);

    let whole = col().w_full().h_full().min_h(0.0);
    let of = id.to_owned();
    context_menu(format!("files-{id}-ground"), whole.child(head).child(el().w_full().h(sizes::BORDER).fill(c.border)).children(away).child(body), move |app| menu(app, &of, None))
}

/// The thin lines of the folders a line is in, one under the chevron of each.
fn guides(depth: usize, theme: &Theme) -> Vec<El> {
    (0..depth).map(|level| el().absolute(4.0 + level as f32 * INDENT + 7.5, 0.0).w(1.0).h_full().fill(theme.colors.tint_2).group_fill(theme.colors.tint_3).inert()).collect()
}

fn line(app: &Snowkite, id: &str, at: usize) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.explorer;
    let Some(view) = app.files.views.get(id) else { return el() };
    let row = match view.lines.get(at) {
        Some(Line::Row(line)) => line,
        Some(Line::Naming { depth }) => return row().w_full().h(ROW).pl(4.0 + *depth as f32 * INDENT).children(guides(*depth, theme)).child(field(id, view, theme)),
        None => return el(),
    };
    let of = explorer(app, id);
    let key = key_of(id, &row.path);
    let unfolded = row.folder && of.expanded.contains(&row.path);
    let selected = of.file.as_ref().is_some_and(|file| file.disk.path == row.path);
    let dirty = selected && of.file.as_ref().is_some_and(|file| file.draft.is_some()) || view.aside.contains_key(&row.path);
    let chosen = view.cursor.as_deref() == Some(&row.path);
    let twist =
        el().w(16.0).center().children(row.folder.then(|| icons::sized(if unfolded { icons::chevron_down() } else { icons::chevron_right() }, sizes::ICON_XS).color(c.text_muted)));
    let icon = if row.folder { folder_icon(unfolded, theme) } else { kind_icon(&row.name, sizes::ICON_SM, theme) };
    let (font, ink) = if selected { (TextStyle { weight: sizes::MEDIUM, ..sizes::BODY }, c.text) } else { (sizes::BODY, c.text_muted) };
    let name = text(row.name.clone()).font(font).color(ink).group_color(c.text).truncate().shrink().min_w(0.0);
    let mut body = self::row()
        .w_full()
        .h(ROW)
        .pl(4.0 + row.depth as f32 * INDENT)
        .pr(sizes::SPACE_1)
        .gap(6.0)
        .items_center()
        .radius(sizes::RADIUS_SM)
        .cursor(Cursor::Pointer)
        .hover_group()
        .role("treeitem")
        .label(row.name.clone())
        .level(row.depth as u32 + 1)
        .a11y_selected(selected)
        .help(row.path.clone())
        .focus_ring(1.5, -1.5, c.accent)
        .children(guides(row.depth, theme))
        .child(twist)
        .child(icon)
        .child(name.a11y_hidden());
    body = if selected { body.fill(c.accent_soft) } else { body.hover_fill(c.tint_1) };
    if row.folder {
        body = body.expanded(unfolded);
    }
    if dirty {
        body = body.child(self::row().key("dot").grow(1.0).justify_end().pr(3.0).child(dirty_dot(theme)));
    }
    // over the end of the line, when it is pointed at or has the keyboard: made for that line alone
    if (view.pointed.as_deref() == Some(&row.path) || chosen && view.focused) && may(app, id, "fileAction") {
        let mut tools = self::row().key("tools").pin(None, Some(1.0), Some(2.0), None).gap(1.0).padding(1.0).radius(sizes::RADIUS_SM).fill(c.field).a11y_hidden();
        tools = tools.box_shadow(Shadow { x: 0.0, y: 2.0, blur: 8.0, spread: 0.0, color: c.shade_2, inset: false });
        if row.folder {
            for (end, words, icon, folder) in
                [("file", (words.new_file_in)(&row.name), icons::new_file(), false), ("folder", (words.new_folder_in)(&row.name), icons::new_folder(), true)]
            {
                let (of, inside) = (id.to_owned(), row.path.clone());
                tools = tools
                    .child(tool(format!("{key}-{end}"), words, icon, theme, move |app, tx| start(app, &of, Named::New { folder, inside: inside.clone() }, tx)).focusable(false));
            }
        }
        let (of, renamed) = (id.to_owned(), Named::Rename { path: row.path.clone(), folder: row.folder });
        let rename = icon_button(format!("{key}-rename"), (words.rename)(&row.name), icons::pencil()).small().help(format!("{} (F2)", (words.rename)(&row.name)));
        tools = tools.child(rename.on_press(move |app: &mut Snowkite, tx: &mut Tx| start(app, &of, renamed.clone(), tx)).build(theme).focusable(false));
        let (of, gone) = (id.to_owned(), row.clone());
        tools = tools.child(tool(format!("{key}-remove"), (words.remove)(&row.name), icons::remove(), theme, move |app, tx| remove(app, &of, gone.clone(), tx)).focusable(false));
        body = body.child(tools);
    }
    let (of, pointed) = (id.to_owned(), row.path.clone());
    let body = body.on_hover_change(move |app: &mut Snowkite, on, _| {
        let at = &mut self::view(app, &of).pointed;
        if on {
            *at = Some(pointed.clone());
        } else if at.as_ref() == Some(&pointed) {
            *at = None;
        }
    });
    let (of, picked) = (id.to_owned(), row.clone());
    let body = body.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        pick(app, &of, &picked, tx);
        tx.focus(tree_key(&of), false);
    });
    let (of, path) = (id.to_owned(), row.path.clone());
    context_menu(key, body.focusable(false), move |app| menu(app, &of, Some(&path)))
}

/// The name of a new or renamed line, typed in place: Enter keeps it, Escape or leaving the field gives up.
fn field(id: &str, view: &View, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().session.explorer;
    let Some(naming) = &view.naming else { return el() };
    let folder = match &naming.of {
        Named::New { folder, .. } | Named::Rename { folder, .. } => *folder,
    };
    let (edited, given, left, escaped) = (id.to_owned(), id.to_owned(), id.to_owned(), id.to_owned());
    let input = TextField::input(&naming.edit, sizes::BODY)
        .key(naming_key(id))
        .label(words.name_field)
        .placeholder(if folder { words.new_folder } else { words.new_file }, c.text_faint)
        .on_edit(move |app: &mut Snowkite| match app.files.views.get_mut(&edited).and_then(|view| view.naming.as_mut()) {
            Some(naming) => &mut naming.edit,
            None => &mut app.files.blank,
        })
        .on_submit(move |app: &mut Snowkite, tx: &mut Tx| name(app, &given, tx))
        .on_blur(move |app: &mut Snowkite, _: &mut Tx| give_up(app, &left))
        .on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            if event.key != Key::Escape {
                return false;
            }
            give_up(app, &escaped);
            tx.focus(tree_key(&escaped), false);
            true
        })
        .build()
        .color(c.text)
        .no_focus_ring();
    let halo = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 3.0, color: c.accent_soft, inset: false };
    let body = row().grow(1.0).min_w(0.0).h(22.0).px(sizes::SPACE_2).items_center().radius(sizes::RADIUS_SM).fill(c.canvas).border(1.0, c.accent).box_shadow(halo);
    let icon = if folder { folder_icon(false, theme) } else { kind_icon(&naming.edit.text, sizes::ICON_SM, theme) };
    row().grow(1.0).min_w(0.0).h_full().items_center().gap(6.0).pr(sizes::SPACE_1).child(el().w(16.0)).child(icon).child(body.child(input.grow(1.0).min_w(0.0)))
}

/// Asked before anything goes to the Trash.
pub(super) fn removal(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let Removing { session, row, .. } = app.files.removing.as_ref().filter(|removing| removing.window.as_deref() == cx.window_key())?;
    let theme = &app.look.theme;
    let words = &t().session.explorer;
    let close = |app: &mut Snowkite, _: &mut Tx| app.files.removing = None;
    let (id, path) = (session.clone(), row.path.clone());
    let go = move |app: &mut Snowkite, tx: &mut Tx| {
        app.files.removing = None;
        moved(&mut view(app, &id).aside, &path, None);
        act(app, tx, |files, store, effects| files.act(&id, FileAction::Delete { path: path.clone() }, store, effects));
    };
    let said = text(if row.folder { words.remove_folder_text } else { words.remove_text }).font(sizes::BODY).color(theme.colors.text_muted).wrap().w_full();
    let actions = [
        Button::new("files-remove-cancel", words.cancel).on_press(close).build(theme),
        Button::new("files-remove-go", words.remove_confirm).tone(Tone::Destroy).on_press(go).build(theme).autofocus(),
    ];
    Some(Dialog::new("files-remove", &(words.remove_question)(&row.name)).question().child(said).actions(actions).on_close(close).build(theme, cx.window_size()))
}
