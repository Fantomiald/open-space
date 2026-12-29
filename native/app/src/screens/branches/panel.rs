//! The branches of a project: every worktree of Snowkite and Claude Code, every `os/*` branch without one. The merged ones
//! nobody works on are checked; checking one with work turns the button red with what it would lose. Nothing goes
//! before the press on Clean.

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use rune::{Color, Cursor, Cx, El, ScrollSpec, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{age, folder_name};
use snowkite_core::protocol::{self, CleanedBranch, ClientMessage, MachineState, Message, Session};
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::list::worktrees::{BranchLine, RowSession, branch_lines, checked_by_default, key_of, loss, shown_files};
use snowkite_core::state::store::machines::place_of;
use snowkite_core::words::t;

use super::{last_error, reach, written};
use crate::kit::frames::{empty, line as hairline};
use crate::kit::over::Dialog;
use crate::kit::{Button, Tone, digits, icon_button};
use crate::screens::shared::marks::{away_note, can, machine_badge, session_pin, status_pin};
use crate::theme::{Theme, sizes};
use crate::{MAIN, Snowkite, icons};

/// The ages are told again this often, in seconds.
const MINUTE: f64 = 60.0;

/// The panel, while it is open.
pub(super) struct Open {
    folder: String,
    machine: Option<String>,
    /// the window it was asked in
    pub(super) window: Option<String>,
    /// by [`key_of`], none until the branches are known
    checked: Option<HashSet<String>>,
    cleaning: bool,
    /// the last error said when it was asked to clean
    refused: u64,
    reach: Option<u64>,
    /// the last connection it was read on
    read_on: Option<u64>,
    /// when its ages are told again
    due: f64,
}

impl Open {
    fn place(&self) -> String {
        place_of(self.machine.as_deref(), &self.folder)
    }
}

fn defaults(app: &Snowkite, open: &Open) -> Option<HashSet<String>> {
    let list = app.state.store.branches(&open.place())?;
    Some(checked_by_default(&branch_lines(&list.rows, app.state.sessions(), open.machine.as_deref())))
}

/// A dialog opened or closed: maybe this one.
pub(super) fn asked(app: &mut Snowkite, tx: &Tx) {
    let wanted = app.state.desk.ui().branches_for.clone();
    if wanted.as_ref().map(|(folder, machine)| (folder, machine)) == app.branches.panel.as_ref().map(|open| (&open.folder, &open.machine)) {
        return;
    }
    app.branches.panel = wanted.map(|(folder, machine)| {
        let reach = reach(app, machine.as_deref());
        let mut open = Open { folder, machine, window: tx.window_key().map(str::to_owned), checked: None, cleaning: false, refused: 0, reach, read_on: reach, due: 0.0 };
        open.checked = defaults(app, &open);
        open
    });
}

/// A window of its own closed: the panel opened in it goes too.
pub(super) fn left(app: &mut Snowkite, tx: &mut Tx) {
    let window = app.branches.panel.as_ref().and_then(|open| open.window.as_deref());
    if window.is_some_and(|window| window != MAIN && !app.state.desk.ui().out.iter().any(|out| out == window)) {
        app.act(tx, |desk| desk.open_branches(None, None));
    }
}

/// The branches as they are now, read or cleaned: the merged ones are checked again.
pub(super) fn heard(app: &mut Snowkite, message: &str) {
    let Some(open) = &app.branches.panel else { return };
    let ours = matches!(protocol::parse(message), Some(Message::Branches { cwd, machine, .. }) if place_of(machine.as_deref(), &cwd) == open.place());
    if ours {
        let checked = defaults(app, open);
        if let Some(open) = &mut app.branches.panel {
            (open.checked, open.cleaning) = (checked, false);
        }
    }
}

/// An error said, a connection lost or back, a machine removed.
pub(super) fn follow(app: &mut Snowkite, tx: &mut Tx) {
    let Some(open) = &app.branches.panel else { return };
    let machine = open.machine.clone();
    if machine.as_ref().is_some_and(|machine| app.state.store.machine(machine).is_none()) {
        return app.act(tx, |desk| desk.open_branches(None, None));
    }
    let (now, error) = (reach(app, machine.as_deref()), last_error(app));
    let Some(open) = &mut app.branches.panel else { return };
    let back = open.reach.is_none();
    open.cleaning &= now == open.reach && error <= open.refused;
    open.reach = now;
    // a machine is told online before it speaks again: asked then, once. This computer has one number for all its connections
    let again = now.is_some() && (now != open.read_on || back && machine.is_none());
    if again {
        open.read_on = now;
        // read again, never cleaned again
        let message = ClientMessage::Branches { cwd: open.folder.clone(), machine };
        app.act(tx, |desk| desk.send(&message));
    }
}

pub(super) fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
    let Some(open) = app.branches.panel.as_mut().filter(|open| open.window.as_deref() == tx.window_key()) else { return false };
    if now < open.due {
        return false;
    }
    open.due = now + MINUTE;
    tx.wake_at(open.due);
    true
}

fn toggle(app: &mut Snowkite, key: &str) {
    if let Some(open) = &mut app.branches.panel {
        let checked = open.checked.get_or_insert_default();
        if !checked.remove(key) {
            checked.insert(key.to_owned());
        }
    }
}

fn clean(app: &mut Snowkite, tx: &mut Tx) {
    let Some(open) = app.branches.panel.as_ref().filter(|open| !open.cleaning) else { return };
    let (Some(list), Some(checked)) = (app.state.store.branches(&open.place()), &open.checked) else { return };
    // what was seen of each: one that got work since is left by the server
    let branches: Vec<CleanedBranch> = branch_lines(&list.rows, app.state.sessions(), open.machine.as_deref())
        .iter()
        .filter(|line| checked.contains(&key_of(line)))
        .map(|BranchLine { row, .. }| CleanedBranch {
            branch: row.branch.clone(),
            folder: row.folder.clone(),
            head: row.head.clone(),
            dirty: row.dirty,
            local_files: row.local_files.clone(),
            unread: row.unread,
        })
        .collect();
    if branches.is_empty() {
        return;
    }
    let message = ClientMessage::CleanBranches { cwd: open.folder.clone(), branches, machine: open.machine.clone() };
    let error = last_error(app);
    let sent = app.act(tx, |desk| desk.send(&message));
    if let Some(open) = &mut app.branches.panel {
        (open.cleaning, open.refused) = (sent, error);
    }
}

fn pill(words: &str, tone: Color) -> El {
    let words = digits(text(words.to_owned()).font(sizes::SMALL)).color(tone);
    row().h(sizes::COUNT).px(8.0).items_center().radius(sizes::COUNT / 2.0).fill(tone.alpha(0.15)).child(words)
}

fn check(on: bool, locked: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let mut check = el().size(18.0, 18.0).center().radius(sizes::RADIUS_SM);
    check = if on { check.fill(c.accent).border(1.5, c.accent) } else { check.border(1.5, c.tint_3) };
    if locked {
        check = check.border_dash(3.0, 3.0).opacity(0.6);
    }
    check.children(on.then(|| icons::sized(icons::check(), sizes::ICON_XS).color(c.accent_text)))
}

fn branch(app: &Snowkite, line: &BranchLine, at: usize, on: bool, now: f64) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().branches.panel;
    let of = line.row;
    let label = if of.branch.is_empty() { folder_name(of.folder.as_deref().unwrap_or_default()) } else { &of.branch };
    let who = line.name.unwrap_or(if of.claude { words.claude } else { words.nobody });
    let state = match line.state {
        RowSession::Working if of.ahead > 0 => (words.ahead)(of.ahead as f64),
        RowSession::Working => words.sessions.working.to_owned(),
        RowSession::Resting if on => format!("{}, {}", words.sessions.resting, (words.rebranched)(&of.base)),
        RowSession::Resting => words.sessions.resting.to_owned(),
        RowSession::Ready if on => format!("{}, {}", words.sessions.ready, (words.rebranched)(&of.base)),
        RowSession::Ready => words.sessions.ready.to_owned(),
        RowSession::Off => words.sessions.off.to_owned(),
    };
    let key = format!("branches-row-{at}");
    let face = match line.session {
        Some(session) => session_pin(&format!("{key}-face"), session, app.state.store.seen(), line.state == RowSession::Resting, None, true, theme),
        None => status_pin(&format!("{key}-face"), None, false, None, true, theme),
    };
    let mut pills = vec![];
    if line.locked {
        pills.push(pill(if line.state == RowSession::Working { words.states.working } else { words.states.in_use }, c.working));
    } else {
        pills.extend(of.merged.then(|| pill(words.states.merged, c.reply)));
        pills.extend((of.ahead > 0).then(|| pill(&(words.states.ahead)(of.ahead as f64), c.permission)));
        pills.extend((of.dirty > 0).then(|| pill(words.states.dirty, c.error)));
        pills.extend((!of.local_files.is_empty()).then(|| pill(&(words.states.local)(of.local_files.len() as f64), c.error).help(shown_files(&of.local_files))));
        pills.extend(of.unread.then(|| pill(words.states.unread, c.error)));
    }
    let name = written(if of.branch.is_empty() { words.no_branch } else { &of.branch }, sizes::TEXT_SM, theme);
    let said = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(row().w_full().flex_wrap().items_center().gaps(4.0, 8.0).child(name).children(pills))
        .child(text(format!("{who} · {state}")).font(sizes::SMALL).color(c.text_muted).truncate().w_full());
    let old = if of.at > 0.0 { age(&Words, (now - of.at) as i64) } else { String::new() };
    let mut body = row()
        .key(key)
        .w_full()
        .gap(12.0)
        // the page's paddings with its border, which takes no room here
        .px(13.0)
        .py(9.0)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .fill(c.glass_tint)
        .border(1.0, if on { c.bubble_mine_edge } else { c.tint_2 })
        .focus_ring(2.0, 2.0, c.focus)
        .child(check(on, line.locked, theme))
        .child(face.size(28.0, 28.0))
        .child(said)
        .child(digits(text(old).font(sizes::SMALL.lh(sizes::COUNT))).color(c.text_muted).self_start());
    let control = |body: El| headless::Checkbox::new(on, body).label((words.check)(label)).aria_disabled(line.locked);
    if line.locked {
        let why = if line.state == RowSession::Working { words.locked } else { words.in_use };
        body = body.help(why);
        return control(body).description(why).build();
    }
    let of = key_of(line);
    control(body.hover_fill(c.tint_2).hover_border(c.tint_3).cursor(Cursor::Pointer)).on_toggle(move |app: &mut Snowkite| toggle(app, &of)).build().press_on_return()
}

pub(super) fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let open = app.branches.panel.as_ref().filter(|open| open.window.as_deref() == cx.window_key())?;
    let store = &app.state.store;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().branches.panel;
    let machine = open.machine.as_deref();
    let list = store.branches(&open.place());
    let lines = list.map(|list| branch_lines(&list.rows, app.state.sessions(), machine)).unwrap_or_default();
    let nothing = HashSet::new();
    let checked = open.checked.as_ref().unwrap_or(&nothing);
    let picked = || lines.iter().filter(|line| checked.contains(&key_of(line)));
    let lost = loss(&lines, checked);
    let losing = lost.commits > 0 || lost.files > 0 || lost.unknown;
    let title = (words.title)(folder_name(list.map(|list| &list.root).filter(|root| !root.is_empty()).unwrap_or(&open.folder)));
    let close = |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_branches(None, None));

    // only its name is used: this computer has no badge
    let there = Session { machine: open.machine.clone(), ..Session::default() };
    let badge = machine_badge("branches-machine", &there, store, false, theme, |machine| (machine.state == MachineState::Offline).then(String::new));
    let name = text(title.clone()).font(sizes::HEADING).color(c.text).truncate().grow(1.0).min_w(0.0).role("heading");
    let head = row().w_full().gap(8.0).pl(24.0).pr(12.0).py(12.0).items_center().child(name).children(badge);
    let head = head.child(icon_button("branches-close", words.close, icons::close()).on_press(close).build(theme).size(sizes::CONTROL, sizes::CONTROL));

    let away = away_note("branches-away", machine, None, store, theme).map(|note| row().w_full().padding(24.0).child(note));
    let body = match list {
        None => away.is_none().then(|| row().w_full().padding(24.0).child(text(words.loading).font(sizes::BODY).color(c.text_muted).role("status"))),
        Some(list) if list.root.is_empty() => Some(empty(icons::branch(), t().common.empty.not_repo, Some(words.not_repo), theme)),
        Some(_) if lines.is_empty() => Some(empty(icons::clean(), t().common.empty.branches, Some(words.empty), theme)),
        Some(_) => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64);
            let rows =
                lines.iter().enumerate().map(|(at, line)| row().key(key_of(line)).w_full().role("listitem").child(branch(app, line, at, checked.contains(&key_of(line)), now)));
            let rows = col().w_full().gap(8.0).px(16.0).py(12.0).role("list").label(words.list).children(rows);
            Some(col().key("branches-list").w_full().min_h(0.0).shrink().scroll(ScrollSpec::default()).child(rows))
        }
    };
    let failed = list.filter(|list| !list.failed.is_empty()).map(|list| (words.failed)(&list.failed.join(", ")));
    let failed = failed.map(|said| row().w_full().px(24.0).pb(8.0).role("alert").child(text(said).font(sizes::SMALL).color(c.error).wrap().w_full()));

    let folders = picked().filter(|line| line.row.folder.is_some()).count();
    let meta = match (losing, folders) {
        (true, _) => {
            let known = (words.lost)(lost.commits as f64, lost.files as f64);
            let said = [known.as_str(), if lost.unknown { words.lost_unknown } else { "" }];
            said.into_iter().filter(|said| !said.is_empty()).collect::<Vec<_>>().join(", ")
        }
        (false, 0) => String::new(),
        (false, folders) => (words.folders)(folders as f64),
    };
    let meta = text(meta).font(sizes::BODY).color(if losing { c.error } else { c.text_muted }).wrap().grow(1.0).min_w(0.0);
    // a phone lists the branches; cleaning them needs the desktop's leave (Settings > Devices)
    let clean = can(store, "cleanBranches", machine).then(|| {
        let count = picked().count();
        let tone = if losing { Tone::Danger } else { Tone::Primary };
        Button::new("branches-clean", (words.clean)(count as f64)).icon(icons::clean()).tone(tone).disabled(count == 0 || open.cleaning).on_press(clean).build(theme)
    });
    let foot = row().w_full().gap(12.0).pl(24.0).pr(16.0).pt(12.0).pb(16.0).items_center().child(meta).children(clean);

    let content = col().w_full().min_h(0.0).shrink().child(head).child(hairline(theme)).children(away).children(body).children(failed).child(hairline(theme)).child(foot);
    Some(Dialog::new("branches", &title).bare(640.0, None).child(content).on_close(close).build(theme, cx.window_size()))
}
