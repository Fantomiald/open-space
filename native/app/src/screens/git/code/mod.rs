//! The code of a changed file, in the place of the conversation (`src/command/GitCode.tsx`): its lines in one column,
//! the comments left on them, and those of its pull request. `lines` draws them, `threads` what a pull request says of a
//! line, `card` a comment, whose state is in `comments`.

mod card;
mod comments;
mod lines;
#[cfg(test)]
mod tests;
mod threads;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};

use rune::{Cx, El, Key, KeyEvent, LiveRegion, TextEdit, Tx, col, el, row, text};
use serde_json::json;
use snowkite_core::Part;
use snowkite_core::protocol::{GitFile, GitRange, OpenedFile, PrDetail, PullRequestState, Session};
use snowkite_core::rules::git::{PrStage, stage_of};
use snowkite_core::state::git::places::path_key;
use snowkite_core::state::git::{OpenFile, PrEntry, Source};
use snowkite_core::state::thread::diff::{Comments, LineComment};
use snowkite_core::state::{Change, desk, store};
use snowkite_core::words::t;

use super::panel::parts::{file_counts, file_path, quiet};
use super::panel::{Want, following};
use crate::kit::{self, Button, Tone, digits, icon_button, segmented};
use crate::screens::menus::{FileOf, Item, MenuItems, editor_items, menu_under};
use crate::screens::shared::marks::can;
use crate::screens::window::out;
use crate::theme::sizes;
use crate::{Panel, Place, Snowkite, icons};

use lines::Reading;

/// What the file open in each session keeps, by the session's id.
#[derive(Default)]
pub struct GitCode {
    comments: Comments,
    /// what was remembered of the comments has been read
    loaded: bool,
    /// the one field open, and its session: the line it is on
    editing: Option<(String, LineComment)>,
    /// what is typed in it
    field: TextEdit,
    /// the last comments sent, until the session is seen to have them
    sent: Option<comments::Sent>,
    /// the lines of the files open, read once
    read: RefCell<BTreeMap<String, Rc<Reading>>>,
    /// the sessions whose file is on screen: held by what draws it
    drawn: RefCell<BTreeMap<String, Weak<()>>>,
    /// how wide each panel was last drawn
    widths: RefCell<BTreeMap<String, f32>>,
    /// the line last gone to, with how many the file had
    gone_to: BTreeMap<String, (OpenFile, usize)>,
    /// the answers being written, by [`snowkite_core::state::git::places::reply_key`]
    answers: BTreeMap<String, threads::Answer>,
}

/// The keys of the file open in a session: several are open side by side.
fn panel(session: &str) -> String {
    format!("code-{session}")
}

fn find<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

/// Whether the lines take comments: the session can be written to from here, and has the file.
fn commentable(app: &Snowkite, id: &str, open: &OpenFile) -> bool {
    !open.root.is_empty() && find(app, id).is_some_and(|session| can(&app.state.store, "send", session.machine.as_deref()))
}

/// The files the one open is among, and where it is there. None until they are read.
fn files<'a>(app: &'a Snowkite, id: &str, open: &OpenFile) -> Option<(&'a [GitFile], Option<usize>)> {
    let files = app.state.git.listed(id, &open.root, &open.source)?;
    Some((files, files.iter().position(|file| file.path == open.path)))
}

/// The lines of the file open, worked out again when it changed.
fn reading(app: &Snowkite, id: &str) -> Option<Rc<Reading>> {
    let open = app.state.git.opened(id)?;
    let (files, at) = files(app, id, open)?;
    let file = &files[at?];
    let path = path_key(&open.root, &file.path);
    let blanks = lines::blanks(app);
    let mut read = app.git_code.read.borrow_mut();
    if let Some(reading) = read.get(id).filter(|reading| reading.is_of(&path, &file.patch, blanks)) {
        return Some(reading.clone());
    }
    let reading = Rc::new(Reading::of(path, &file.patch, blanks));
    read.insert(id.to_owned(), reading.clone());
    Some(reading)
}

/// The pull request the file is of: the one it was opened from, else that of its branch.
fn pull_request<'a>(app: &'a Snowkite, id: &str, open: &OpenFile) -> Option<&'a PrEntry> {
    match &open.source {
        Source::Pr(url) => app.state.git.pull_request(id, url),
        _ => app.state.git.pull_request_at(id, &open.root),
    }
}

/// Under what a file is marked as read: changed since, it is to be read again.
fn stamp(open: &OpenFile, file: Option<&GitFile>) -> String {
    let content = file.map(|file| (file.patch.len(), file.added, file.removed));
    format!("{} {:?} {} {content:?}", open.root, open.source, open.path)
}

fn close(app: &mut Snowkite, id: &str) {
    app.state.git.open_file(id, None);
}

/// Opens the file `step` places further.
fn go(app: &mut Snowkite, id: &str, step: isize) {
    let Some(open) = app.state.git.opened(id).cloned() else { return };
    let next = files(app, id, &open).and_then(|(files, at)| files.get(at?.checked_add_signed(step)?)).map(|file| file.path.clone());
    if let Some(path) = next {
        app.state.git.open_file(id, Some(OpenFile { path, line: None, ..open }));
    }
}

/// Marks the file as read and goes to the next one, or takes the mark away.
fn toggle_seen(app: &mut Snowkite, id: &str) {
    let Some(open) = app.state.git.opened(id) else { return };
    let stamp = stamp(open, files(app, id, open).and_then(|(files, at)| files.get(at?)));
    let seen = app.state.git.is_seen(id, &stamp);
    app.state.git.mark_seen(id, &stamp, !seen);
    if !seen {
        go(app, id, 1);
    }
}

fn is_drawn(app: &Snowkite, id: &str) -> bool {
    app.git_code.drawn.borrow().get(id).is_some_and(|mark| mark.strong_count() > 0)
}

/// A dialog is over the sessions: the keys are its own.
fn dialog(app: &Snowkite) -> bool {
    let ui = app.state.desk.ui();
    ui.palette.is_some()
        || ui.usage_open
        || ui.whats_new_open
        || ui.settings_open
        || ui.secrets.is_some()
        || ui.board_open
        || ui.mod_settings.is_some()
        || ui.team_ask.is_some()
        || ui.naming_section.is_some()
        || ui.trust.is_some()
        || ui.branches_for.is_some()
        || ui.launcher_open
}

impl Place for GitCode {
    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        if app.part.is_some_and(|part| part != Part::Diff) {
            return;
        }
        comments::load(app);
        comments::follow(app, tx);
        let news = matches!(change, Change::Store(store::Change::Server | store::Change::Sessions | store::Change::Machines | store::Change::Device));
        if news && app.state.store.connection() == store::Connection::Live {
            comments::forget(app, tx);
        }
        // no window shows its session any more: what was typed waits with its comments
        let left = matches!(change, Change::Desk(desk::Change::Shown | desk::Change::Out | desk::Change::Grid));
        if left && app.git_code.editing.as_ref().is_some_and(|(id, _)| !app.state.desk.held().contains(id)) {
            comments::close_field(app, tx);
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        threads::follow(app);
        let git = &app.state.git;
        app.git_code.read.get_mut().retain(|id, _| git.opened(id).is_some());
        app.git_code.gone_to.retain(|id, _| git.opened(id).is_some());
        // another file is open, or the line has left this one: what was typed waits
        let editing = app.git_code.editing.as_ref();
        let gone = editing.is_some_and(|(id, target)| {
            let takes = app.state.git.opened(id).is_some_and(|open| commentable(app, id, open));
            !takes || reading(app, id).is_none_or(|reading| !reading.has(&target.key()))
        });
        if gone {
            comments::close_field(app, tx);
        }
        let here = match out::shown_in(app, tx.window_key()) {
            Some(session) => vec![session.to_owned()],
            None => app.state.desk.shown().to_vec(),
        };
        for id in here {
            if is_drawn(app, &id) {
                lines::go_to(app, &id, tx);
            }
        }
        gone
    }

    /// Before the shortcuts of the window, as on the page: Escape closes the file, not its session.
    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        let mods = event.mods;
        if mods.cmd || mods.ctrl || mods.alt || tx.text_focused() || dialog(app) {
            return false;
        }
        let Some(id) = out::shown_in(app, tx.window_key()).or(app.state.opened()).filter(|id| is_drawn(app, id)).map(str::to_owned) else { return false };
        match &event.key {
            Key::Text(letter) if letter == "j" => go(app, &id, 1),
            Key::Text(letter) if letter == "k" => go(app, &id, -1),
            Key::Text(letter) if letter == "v" => toggle_seen(app, &id),
            Key::Escape => close(app, &id),
            _ => return false,
        }
        true
    }
}

impl Panel for GitCode {
    /// The file open in this session.
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        let theme = &app.look.theme;
        let Some(open) = app.state.git.opened(id) else { return el() };
        let mark = Rc::new(());
        app.git_code.drawn.borrow_mut().insert(id.to_owned(), Rc::downgrade(&mark));
        let all = col().key(panel(id)).w_full().grow(1.0).min_h(0.0).role("region").label(open.path.clone());
        let found = files(app, id, open);
        let file = found.and_then(|(files, at)| files.get(at?));
        let entry = pull_request(app, id, open);
        let detail = entry.and_then(|entry| entry.detail.as_ref());
        let body = match file {
            Some(file) => lines::view(app, id, open, file, detail, cx),
            None => lines::empty(if found.is_some() { t().git.code.gone } else { t().git.code.reading }, theme),
        };
        let body = col().w_full().grow(1.0).min_h(0.0).fill(theme.colors.canvas).child(body);
        // held by the element: gone with it
        let body = body.on_layout_any(move |_, tx| {
            let _ = &mark;
            tx.live_only();
        });
        let want = match &open.source {
            Source::Work => Want::State(id.to_owned()),
            source => Want::Files { session: id.to_owned(), root: open.root.clone(), source: source.clone() },
        };
        following(app, want, all.child(head(app, id, open, found, entry)).child(body).children(pending_comments(app, id, cx)))
    }
}

/// The commit a fix started from, while it is ready to be read on this branch.
fn fix_from<'a>(entry: Option<&'a PrEntry>, open: &OpenFile) -> Option<&'a str> {
    let entry = entry?;
    let detail: &PrDetail = entry.detail.as_ref()?;
    let ready = stage_of(detail, &entry.pilot) == PrStage::Ready && detail.root.as_deref() == Some(open.root.as_str());
    entry.pilot.fix.as_ref().filter(|_| ready).map(|fix| fix.from.as_str())
}

/// Going back, the file's name and counts, the one before and the one after, and marking it as read.
fn head(app: &Snowkite, id: &str, open: &OpenFile, found: Option<(&[GitFile], Option<usize>)>, entry: Option<&PrEntry>) -> El {
    let theme = &app.look.theme;
    let words = &t().git.code;
    let on = |act: fn(&mut Snowkite, &str)| {
        let id = id.to_owned();
        move |app: &mut Snowkite, _: &mut Tx| act(app, &id)
    };
    let file = found.and_then(|(files, at)| files.get(at?));
    let back = icon_button("code-back", words.back, icons::back()).help(format!("{} (Esc)", words.back)).on_press(on(close));
    let mut head = row().w_full().min_h(44.0).px(12.0).py(sizes::SPACE_2).gap(sizes::SPACE_2).items_center().border_sides([0.0, 0.0, 1.0, 0.0], theme.colors.border);
    head = head.child(back.build(theme)).child(file_path(&open.path, &theme.colors)).children(file.map(|file| file_counts(file, &theme.colors))).child(el().grow(1.0));
    let alone = match &open.source {
        Source::Range(GitRange::Since { .. }) => Some(true),
        Source::Range(GitRange::Branch) => Some(false),
        _ => None,
    };
    if let Some((from, alone)) = fix_from(entry, open).zip(alone) {
        let (id, open, sha) = (id.to_owned(), open.clone(), from.to_owned());
        let choices = vec![kit::Choice::new("since", t().git.fix.only), kit::Choice::new("branch", t().git.fix.whole)];
        let picker = segmented(&format!("code-range-{id}"), t().git.work.ranges.label, choices, Some(usize::from(!alone)));
        let picker = picker.on_choose(move |app: &mut Snowkite, at, _| {
            let range = if at == 0 { GitRange::Since { sha: sha.clone() } } else { GitRange::Branch };
            app.state.git.open_file(&id, Some(OpenFile { source: Source::Range(range), ..open.clone() }));
        });
        head = head.child(picker.build(theme));
    }
    if let Some((files, Some(at))) = found.filter(|(files, _)| files.len() > 1) {
        let place = digits(quiet((words.position)((at + 1) as f64, files.len() as f64), theme));
        let previous = icon_button("code-previous", words.previous, icons::chevron_up()).help(format!("{} (K)", words.previous)).disabled(at == 0);
        let next = icon_button("code-next", words.next, icons::chevron_down()).help(format!("{} (J)", words.next)).disabled(at + 1 == files.len());
        head = head.child(place).child(previous.on_press(on(|app, id| go(app, id, -1))).build(theme)).child(next.on_press(on(|app, id| go(app, id, 1))).build(theme));
    }
    head.child(view_menu(app, id)).children(file.map(|file| {
        let seen = app.state.git.is_seen(id, &stamp(open, Some(file)));
        let button = Button::new("code-seen", words.seen).small().pressed(seen).help(format!("{} (V)", words.seen)).on_press(on(toggle_seen));
        if seen { button.icon(icons::check().color(theme.colors.reply)) } else { button }.build(theme)
    }))
}

/// How the diff is shown, and the editors the file opens in.
fn view_menu(app: &Snowkite, id: &str) -> El {
    let words = &t().git.code;
    let key = format!("code-view-{id}");
    let button = icon_button(format!("{key}-trigger"), words.view, icons::more()).build(&app.look.theme);
    let id = id.to_owned();
    menu_under(key, button, move |app| {
        let turn = |label: &'static str, key: &'static str, on: bool, icon: El| {
            Item::new(label).key(key).icon(icon).many(on).on_select(move |app: &mut Snowkite, tx| app.act(tx, |desk| desk.keep(key, json!(!on))))
        };
        let split = turn(words.split, "diffSplit", lines::is_split(app), icons::columns());
        let wide = app.git_code.widths.borrow().get(&id).is_none_or(|width| *width >= lines::SPLIT);
        let split = if wide { split } else { split.description(words.split_narrow) };
        let menu = MenuItems::new(words.view).item(split).item(turn(words.blanks, "diffBlanks", lines::blanks(app), icons::space()));
        let Some(open) = app.state.git.opened(&id).filter(|open| !open.root.is_empty()).cloned() else { return menu };
        let line = open.line.or_else(|| reading(app, &id)?.first_change());
        let file = OpenedFile { root: Some(open.root), path: open.path, line };
        let editors = editor_items(app, &id, &(Rc::new(move |_: &Snowkite| file.clone()) as FileOf));
        editors.into_iter().enumerate().fold(menu, |menu, (at, item)| menu.item(item.apart(at == 0)))
    })
}

/// The comments written on lines and not sent yet, with the button that sends them together: at the foot of the panel.
/// None without any.
pub fn pending_comments(app: &Snowkite, session: &str, _: &mut Cx<Snowkite>) -> Option<El> {
    let theme = &app.look.theme;
    let words = &t().session.changes.comments;
    let pending = app.git_code.comments.of(session);
    if pending.is_empty() {
        return None;
    }
    let count = pending.len() as f64;
    let files = pending.iter().map(|comment| &comment.path).collect::<std::collections::BTreeSet<_>>().len();
    let said = if files > 1 { (words.count_in_files)(count, files as f64) } else { (words.count)(count) };
    let said = text(said).font(sizes::BODY).color(theme.colors.text).truncate().grow(1.0).min_w(0.0);
    let (cleared, sent) = (session.to_owned(), session.to_owned());
    let clears = Button::new("code-clear", words.clear_all).tone(Tone::Quiet).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| comments::clear(app, &cleared, tx));
    let sends = Button::new("code-send", words.send).small().help((words.together)(count)).on_press(move |app: &mut Snowkite, tx: &mut Tx| comments::send_all(app, &sent, tx));
    let bar = row().w_full().px(sizes::SPACE_4).py(sizes::SPACE_2).gap(sizes::SPACE_2).items_center().border_sides([1.0, 0.0, 0.0, 0.0], theme.colors.border);
    let bar = bar.role("status").live_region(LiveRegion::Polite).child(icons::sized(icons::message(), sizes::ICON_SM).color(theme.colors.permission));
    Some(bar.child(said).child(clears.build(theme)).child(sends.build(theme)))
}

/// Whether what is said on this pull request can be answered.
fn is_live(detail: &PrDetail) -> bool {
    matches!(detail.state, PullRequestState::Open | PullRequestState::Draft)
}
