//! The files of a session (`src/command/FilesView.tsx`): the tree of its folder beside the open file, or one of the two
//! at a time in a narrow window. What is listed and open, and what is typed, is in `state.workspace.files`; here is what
//! the panel keeps while the window lives: its editor, a name being written, what the tree is at.

mod code;
mod editor;
mod file;
mod find;
mod preview;
mod tree;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rune::{Cx, El, TextEdit, Tx, col, el, row};
use serde_json::{Value, json};
use snowkite_core::protocol::{ClientMessage, FileOutcome, Message, Session, Unreadable};
use snowkite_core::rules::machines::machine_of;
use snowkite_core::state::desk::{self, ToastKind};
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::files::{Explorer, move_paths, preview_of};
use snowkite_core::state::workspace::reach_of;
use snowkite_core::state::workspace::{self, files};
use snowkite_core::state::{Change, Effects, State, store};
use snowkite_core::words::t;

pub use tree::kind_icon;

use crate::kit::frames::ResizeHandle;
use crate::screens::shared::marks::can;
use crate::theme::sizes;
use crate::{Panel, Place, Snowkite};

/// The tree's width: the least, the usual one, and the part of the panel it never passes.
const TREE: (f32, f32) = (160.0, 240.0);
const MOST: f32 = 0.6;
/// Narrower, the panel shows the tree or the file.
const NARROW: f32 = 544.0;

#[derive(Default)]
pub struct Files {
    /// by session
    views: BTreeMap<String, View>,
    removing: Option<tree::Removing>,
    /// what a field that is closing gives back: Rune asks for it once more
    blank: TextEdit,
}

/// What the panel of a session keeps.
#[derive(Default)]
struct View {
    /// drawn, in this window, with this width
    shown: bool,
    window: Option<String>,
    width: f32,
    /// the width of the tree while its edge is dragged
    tree: Option<f32>,
    /// in a narrow panel: the file, not the tree
    file_side: bool,
    /// the last line asked for that brought the file
    line: u64,
    /// the connection and the turn it was last read at
    read: Option<(u64, u64)>,
    lines: Vec<tree::Line>,
    /// the path of the line the keyboard is on
    cursor: Option<String>,
    /// the tree has the keyboard
    focused: bool,
    /// the path of the line the pointer is on
    pointed: Option<String>,
    naming: Option<tree::Naming>,
    editor: Option<editor::Editor>,
    preview: Option<preview::Preview>,
    /// the SVG shown as its code
    code_of: Option<String>,
    /// typed in files that are no longer the open one, by path, each with the version it was read at: the page drops them
    aside: HashMap<String, (String, String)>,
    /// the last error said when the file on its way was asked for
    asked: u64,
}

fn session<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

fn explorer<'a>(app: &'a Snowkite, id: &str) -> &'a Explorer {
    app.state.workspace.files.explorer(id)
}

pub fn unsaved_files(app: &Snowkite) -> Vec<String> {
    let open = app.state.workspace.files.unsaved();
    let aside = app.files.views.iter().flat_map(|(id, view)| view.aside.keys().map(move |path| (id.as_str(), path.as_str())));
    let all: BTreeSet<(&str, &str)> = open.chain(aside).collect();
    all.into_iter().map(|(_, path)| path.rsplit('/').next().unwrap_or(path).to_owned()).collect()
}

/// Whether this window and the session's computer may be asked this.
fn may(app: &Snowkite, id: &str, kind: &str) -> bool {
    can(&app.state.store, kind, machine_of(id))
}

fn view<'a>(app: &'a mut Snowkite, id: &str) -> &'a mut View {
    app.files.views.entry(id.to_owned()).or_default()
}

fn last_error(app: &Snowkite) -> u64 {
    app.state.desk.ui().toasts.iter().filter(|toast| toast.kind == ToastKind::Error).map(|toast| toast.id).max().unwrap_or(0)
}

/// One of the functions of the state, and the places told what it changed.
fn act(app: &mut Snowkite, tx: &mut Tx, act: impl FnOnce(&mut files::Files, &store::Store, &mut Effects)) {
    let ((), effects) = app.state.edit(|State { workspace, store, .. }, effects| act(&mut workspace.files, store, effects));
    app.apply(effects, tx);
}

/// What is typed in the open file is put aside before another takes its place.
fn put_aside(app: &mut Snowkite, id: &str) {
    let error = last_error(app);
    let kept = explorer(app, id).file.as_ref().and_then(|file| Some((file.disk.path.clone(), (file.draft.clone()?, file.disk.version.clone()))));
    let view = view(app, id);
    view.aside.extend(kept);
    view.asked = error;
}

fn open(app: &mut Snowkite, id: &str, path: &str, tx: &mut Tx) {
    if explorer(app, id).file.as_ref().is_none_or(|file| file.disk.path != path) {
        put_aside(app, id);
        act(app, tx, |files, store, effects| files.open(id, path, store, effects));
    }
    view(app, id).file_side = true;
}

/// Brings the panel up to what the state says of its files.
fn follow(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    // still open, the one that was to take its place never asked for: nothing is put aside
    if let Some(path) = explorer(app, id).file.as_ref().filter(|file| file.draft.is_some()).map(|file| file.disk.path.clone()) {
        view(app, id).aside.remove(&path);
    }
    take_back(app, id, tx);
    tree::list(app, id);
    let waker = app.waker.clone();
    let (link, readable) = (app.link.clone(), may(app, id, "writeFile"));
    let (file, line) = (explorer(app, id).file.clone(), explorer(app, id).go_to.as_ref().map(|go_to| go_to.asked));
    let view = view(app, id);
    if let Some(line) = line.filter(|line| view.line != *line) {
        (view.line, view.file_side) = (line, true);
    }
    let Some(file) = file else {
        (view.editor, view.preview, view.file_side) = (None, None, false);
        return;
    };
    let path = &file.disk.path;
    if file.loading {
        (view.editor, view.preview) = (None, None);
        return;
    }
    match file.draft.as_ref().or(file.disk.text.as_ref()) {
        Some(text) => {
            let same = |editor: &editor::Editor| editor.loaded == file.loaded && (editor.path == *path || editor.edit.text == *text);
            match view.editor.as_mut().filter(|editor| same(editor)) {
                Some(editor) => editor.named(path),
                None => {
                    // in the same place: it is not laid out again
                    let size = view.editor.as_ref().map(|editor| editor.size).unwrap_or_default();
                    let mut editor = editor::Editor::new(id, path, file.loaded, text, !readable || file.disk.not_utf8);
                    editor.size = size;
                    view.editor = Some(editor);
                }
            }
        }
        None => view.editor = None,
    }
    let kind = preview_of(path).filter(|_| file.disk.unreadable != Some(Unreadable::Missing));
    view.preview = kind.map(|kind| match view.preview.take() {
        Some(preview) if preview.is_of(path, file.loaded) => preview,
        _ => preview::Preview::new(id, path, file.loaded, kind, link.as_ref(), waker),
    });
}

/// What had been typed in the file just read, back in it. The session wrote it meanwhile: it is asked whose text stays,
/// as after a refused save.
fn take_back(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(file) = &explorer(app, id).file else { return };
    let Some(text) = file.disk.text.clone().filter(|_| !file.loading && file.draft.is_none()) else { return };
    let disk = file.disk.clone();
    let Some((typed, version)) = view(app, id).aside.remove(&disk.path).filter(|(typed, _)| *typed != text) else { return };
    act(app, tx, |files, _, effects| files.edit(id, &typed, effects));
    if disk.version != version {
        app.told(vec![Message::File { session_id: id.to_owned(), file: disk, outcome: FileOutcome::Conflict }], tx);
    }
}

/// Reads the folder and the file again: as the panel opens, at the end of each turn, and once the computer is back.
fn read(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let store = &app.state.store;
    let reach = if store.connection() == Connection::Live { reach_of(store, machine_of(id)) } else { None };
    let now = reach.zip(session(app, id).map(|session| session.turns));
    let view = view(app, id);
    if view.shown && view.read != now {
        view.read = now;
        if now.is_some() {
            act(app, tx, |files, store, effects| files.refresh(id, store, effects));
        }
    }
}

/// Shows the line asked for once its file is read and its text drawn in this window, and puts the keyboard there.
fn go_to(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let explorer = explorer(app, id);
    let Some((file, asked)) = explorer.file.as_ref().zip(explorer.go_to.as_ref()).filter(|(file, asked)| !file.loading && file.disk.path == asked.path) else { return };
    let Some(shown) = app.files.views.get(id).filter(|view| view.shown && view.window.as_deref() == tx.window_key()) else { return };
    let drawn = shown.editor.is_some() && !file::pictured(shown, file) && (shown.width > NARROW || shown.file_side);
    let line = asked.line;
    if !drawn {
        return;
    }
    if let Some(editor) = &mut view(app, id).editor {
        editor.go_to(line, tx);
    }
    act(app, tx, |files, _, effects| files.line_shown(id, effects));
}

fn tree_width(app: &Snowkite, view: &View) -> f32 {
    let kept = view.tree.or_else(|| app.state.desk.kept("filesTree").and_then(Value::as_f64).map(|width| width as f32));
    kept.unwrap_or(TREE.1).clamp(TREE.0, (view.width * MOST).max(TREE.0))
}

impl Place for Files {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        tree::removal(app, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Workspace(workspace::Change::Files(id)) => follow(app, id, tx),
            Change::Store(store::Change::Server | store::Change::Machines | store::Change::Sessions | store::Change::Session(_)) => {
                let gone = app.state.store.gone();
                let sessions = app.state.sessions();
                app.files.views.retain(|id, _| gone || sessions.iter().any(|session| session.id == *id));
                let shown: Vec<String> = app.files.views.iter().filter(|(_, view)| view.shown).map(|(id, _)| id.clone()).collect();
                for id in shown {
                    read(app, &id, tx);
                }
            }
            // what the server refuses, it says: the file asked for will not come
            Change::Desk(desk::Change::Toasts) => {
                let error = last_error(app);
                let refused = |id: &str, view: &View| view.asked < error && explorer(app, id).file.as_ref().is_some_and(|file| file.loading);
                let refused: Vec<String> = app.files.views.iter().filter(|(id, view)| refused(id, view)).map(|(id, _)| id.clone()).collect();
                for id in refused {
                    act(app, tx, |files, _, effects| files.close(&id, effects));
                }
            }
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let asked: Vec<String> = app.files.views.keys().filter(|id| explorer(app, id).go_to.is_some()).cloned().collect();
        for id in asked {
            go_to(app, &id, tx);
        }
        let mut changed = false;
        for (id, view) in &mut app.files.views {
            changed |= view.preview.as_mut().is_some_and(|preview| preview.poll(id, tx));
            // the scroll is one of the window it is drawn in
            if let Some(editor) = view.editor.as_mut().filter(|_| view.window.as_deref() == tx.window_key()) {
                editor.settle(tx);
            }
        }
        changed
    }
}

impl Panel for Files {
    /// The files of the folder of this session.
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        let Some(session) = session(app, id) else { return el() };
        let theme = &app.look.theme;
        let c = &theme.colors;
        let words = &t().session.explorer;
        let empty = View::default();
        let view = app.files.views.get(id).unwrap_or(&empty);
        let (sized, opened, closed) = (id.to_owned(), id.to_owned(), id.to_owned());
        let whole = row()
            .key(format!("files-{id}"))
            .role("region")
            .label(words.label)
            .w_full()
            .h_full()
            .min_h(0.0)
            .on_layout_tx(move |app: &mut Snowkite, [_, _, width, _]: [f32; 4], _: &mut Tx| {
                if width > 0.0 {
                    self::view(app, &sized).width = width;
                }
            })
            .on_mount(move |app: &mut Snowkite, tx: &mut Tx| {
                let file = explorer(app, &opened).file.is_some();
                let view = self::view(app, &opened);
                (view.shown, view.file_side, view.window) = (true, file, tx.window_key().map(str::to_owned));
                follow(app, &opened, tx);
                read(app, &opened, tx);
            })
            .on_unmount(move |app: &mut Snowkite, _: &mut Tx| {
                if let Some(view) = app.files.views.get_mut(&closed) {
                    (view.shown, view.read) = (false, None);
                }
            });
        // laid out once before: what it can show is known
        if view.width == 0.0 {
            return whole;
        }
        if view.width <= NARROW {
            return whole.child(if view.file_side && explorer(app, id).file.is_some() { file::pane(app, id, view, true, cx) } else { tree::pane(app, session, view) });
        }
        // no file open: the tree alone, in the same place so that it keeps the keyboard
        let side = col().key(format!("files-{id}-side")).h_full().min_h(0.0);
        if explorer(app, id).file.is_none() {
            return whole.child(side.grow(1.0).child(tree::pane(app, session, view)));
        }
        let width = tree_width(app, view);
        let (moved, ended) = (id.to_owned(), id.to_owned());
        let edge = ResizeHandle::new(&format!("files-{id}-split"), words.resize, width, TREE.0..=(view.width * MOST).max(TREE.0))
            .on_move(move |app: &mut Snowkite, width, _| self::view(app, &moved).tree = Some(width.round()))
            .on_end(move |app: &mut Snowkite, tx| {
                if let Some(width) = self::view(app, &ended).tree.take() {
                    app.act(tx, |desk| desk.keep("filesTree", json!(width)));
                }
            })
            .on_reset(|app: &mut Snowkite, tx| app.act(tx, |desk| desk.keep("filesTree", json!(TREE.1))));
        whole
            .child(side.w(width).child(tree::pane(app, session, view)))
            .child(el().w(sizes::BORDER).h_full().fill(c.border))
            .child(col().grow(1.0).min_w(0.0).h_full().child(file::pane(app, id, view, false, cx)))
            .child(edge.build(theme).absolute(width - 4.0, 0.0))
    }
}

fn reveal(app: &mut Snowkite, id: &str, path: &str, tx: &mut Tx) {
    let message = ClientMessage::RevealFile { session_id: id.to_owned(), path: path.to_owned() };
    app.act(tx, |desk| desk.send(&message));
}

/// A path renamed, or thrown away: what was typed in it, or under it, follows.
fn moved(aside: &mut HashMap<String, (String, String)>, from: &str, to: Option<&str>) {
    *aside = std::mem::take(aside).into_iter().filter_map(|(path, kept)| Some((move_paths(&[path], from, to).pop()?, kept))).collect();
}
