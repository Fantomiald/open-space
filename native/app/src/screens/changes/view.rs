//! The panel: how much changed, the files with their lines, and the bar that sends the comments. The lines are one long
//! list, of which only those in sight are built: a session may write hundreds of files.

use std::borrow::Cow;

use atrium_core::help::format::{home_relative, split_path};
use atrium_core::protocol::{ChecksState, ReviewState, Session};
use atrium_core::state::list::machines::reach_of;
use atrium_core::state::list::pending::git_summary;
use atrium_core::state::thread::diff::{FileChange, Kind, LineComment, LineSide, Status, row_target};
use atrium_core::words::t;
use rune::{Color, Cursor, Cx, El, GrowthSpec, Key, KeyEvent, LiveRegion, ScrollSpec, TextStyle, Tx, WheelEvent, col, el, row, text};
use rune_kit::headless;

use super::card::card;
use super::{Lines, Shown, arrange, clear, commentable, counts, editing, is_open, left, open_field, panel, refresh, send_all, session};
use crate::kit::frames::{empty, line as hairline};
use crate::kit::shown::kbd;
use crate::kit::{Button, Tone, digits, icon_button};
use crate::screens::shared::marks::away_note;
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// The font of the lines, and the width of one of its characters.
pub(super) const CODE: TextStyle = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).lh(18.0).mono();
pub(super) const CELL: f32 = sizes::TEXT_XS * 0.6;
/// The sign before a line.
pub(super) const SIGN: f32 = CELL * 1.2;
const PADDING: f32 = 6.0;
const FILE: f32 = 32.0;
const HUNK: f32 = 26.0;
/// A line, and one with the button that comments it.
pub(super) const LINE: f32 = 18.0;
const LINE_BUTTON: f32 = 20.0;
/// The room under the list for the bar over it.
const BAR: f32 = 72.0;

/// Why a file has no line to show.
pub(super) fn why_empty(file: &FileChange, lines: &Lines) -> Option<&'static str> {
    let words = &t().session.changes;
    match file.status {
        Status::Outside => Some(words.outside),
        _ if file.binary => Some(words.binary),
        _ if file.truncated && lines.rows.is_empty() => Some(words.too_long),
        _ => None,
    }
}

/// The colour of a line added or removed.
pub(super) fn ink(kind: Kind, theme: &Theme) -> Option<Color> {
    match kind {
        Kind::Add => Some(theme.colors.reply),
        Kind::Remove => Some(theme.colors.error),
        Kind::Context | Kind::Hunk => None,
    }
}

pub(super) fn sign(kind: Kind) -> &'static str {
    match kind {
        Kind::Add => "+",
        Kind::Remove => "−",
        Kind::Context | Kind::Hunk => " ",
    }
}

/// How wide a column of numbers is.
pub(super) fn number_width(digits: usize) -> f32 {
    2.0 * sizes::SPACE_2 + digits as f32 * CELL
}

pub(super) fn number(number: Option<u32>, width: f32, theme: &Theme) -> El {
    let shown = number.map(|number| text(number.to_string()).font(CODE).color(theme.colors.tint_4));
    row().w(width).px(sizes::SPACE_2).justify_end().children(shown)
}

/// A path from the session's folder when it is inside it, from the home otherwise: its folder and its name.
fn shown_path(path: &str, cwd: &str) -> (String, String) {
    let (path, base) = (path.replace('\\', "/"), cwd.replace('\\', "/"));
    let inside = path.strip_prefix(&base).and_then(|rest| rest.strip_prefix('/')).map(str::to_owned);
    let shown = inside.unwrap_or_else(|| home_relative(&path));
    let (folder, name) = split_path(&shown);
    (folder.to_owned(), name.to_owned())
}

/// "line 4", or "old line 4" for a removed one.
pub(super) fn line_label(comment: &LineComment) -> String {
    let words = &t().session.changes.comments;
    match comment.side {
        LineSide::Old => (words.old_line)(comment.line.into()),
        LineSide::New => (words.line)(comment.line.into()),
    }
}

pub(super) fn panel_of(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let mut all = col().key(panel(id)).w_full().grow(1.0).min_h(0.0).role("region").label(t().session.changes.label);
    let Some(session) = session(app, id) else { return all };
    let width = cx.layout_size(&panel(id)).map_or(cx.window_size().0, |size| size[0]) - 2.0 * PADDING;
    let waiting = if commentable(app, id) { app.changes.comments.of(id).len() } else { 0 };
    let count = app.changes.views.get(id).map_or(FALLBACK.len(), |view| view.list.len().max(FALLBACK.len()));
    let (of_key, of_row, of_guess) = (id.to_owned(), id.to_owned(), id.to_owned());
    let lines = col()
        .key("changes-lines")
        .w_full()
        .selection_group(true)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            LINE_BUTTON,
            move |app: &Atrium, at| match app.changes.views.get(&of_key).and_then(|view| view.list.get(at)) {
                Some((key, _)) => Cow::Borrowed(key.as_str()),
                None => Cow::Borrowed(if at == 0 { "top" } else { "bottom" }),
            },
            move |app: &Atrium, at| shown(app, &of_row, at, width),
        )
        .virtual_row_estimates(move |app: &Atrium, at| guess(app, &of_guess, at));
    let body = col().key("changes-body").w_full().grow(1.0).min_h(0.0).padding(PADDING).pb(if waiting > 0 { BAR } else { PADDING }).scroll(ScrollSpec::default()).child(lines);
    let sent = id.to_owned();
    all = all.on_key(move |app: &mut Atrium, event: &KeyEvent, tx: &mut Tx| {
        let sends = event.key == Key::Enter && (event.mods.cmd || event.mods.ctrl) && commentable(app, &sent);
        if sends {
            send_all(app, &sent, tx);
        }
        sends
    });
    all.children(head(app, session)).child(body).children((waiting > 0).then(|| review_bar(app, id, waiting, theme)))
}

/// What the list shows of a session nothing is known of yet.
const FALLBACK: [Shown; 2] = [Shown::Top, Shown::Bottom];

fn at(app: &Atrium, id: &str, at: usize) -> Option<Shown> {
    match app.changes.views.get(id).filter(|view| !view.list.is_empty()) {
        Some(view) => view.list.get(at).map(|(_, shown)| *shown),
        None => FALLBACK.get(at).copied(),
    }
}

/// How tall a line is, before it is drawn.
fn guess(app: &Atrium, id: &str, place: usize) -> Option<f32> {
    let view = app.changes.views.get(id)?;
    Some(match at(app, id, place)? {
        Shown::File(_) => FILE,
        Shown::Row(file, line) if view.files.get(file)?.rows.get(line)?.kind == Kind::Hunk => HUNK,
        Shown::Row(..) => LINE_BUTTON,
        Shown::Thread(..) => 84.0,
        Shown::Note(_) | Shown::Cut(_) => 34.0,
        Shown::Top | Shown::Bottom => 0.0,
    })
}

/// The line above the files: how much changed, and reading it again. None while there is nothing to say.
fn head(app: &Atrium, session: &Session) -> Option<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = |words: String| digits(text(words).font(sizes::SMALL).color(c.text_muted));
    let summary = row().grow(1.0).min_w(0.0).items_center().live_region(LiveRegion::Polite);
    let summary = match super::answer(app, &session.id) {
        // nothing is being worked out while the machine, or the server, does not answer
        None if app.state.gone() || reach_of(&app.state.store, session.machine.as_deref()).is_none() => return None,
        None => summary.child(words(t().session.changes.computing.to_owned()).truncate().shrink()),
        Some(answer) if answer.files.is_empty() => return None,
        Some(answer) => summary.child(words(format!("{} · ", (t().session.files)(answer.files.len() as f64)))).child(counts(answer.added, answer.removed, false, theme)),
    };
    let id = session.id.clone();
    let again = icon_button("changes-refresh", t().session.panel.refresh, icons::refresh()).on_press(move |app: &mut Atrium, tx: &mut Tx| refresh(app, &id, tx)).build(theme);
    Some(col().w_full().child(row().w_full().h(40.0).pl(12.0).pr(8.0).gap(8.0).items_center().child(summary).child(again)).child(hairline(theme)))
}

/// One line of the list.
fn shown(app: &Atrium, id: &str, place: usize, width: f32) -> El {
    let theme = &app.look.theme;
    let (Some(shown), Some(session)) = (at(app, id, place), session(app, id)) else { return el() };
    match shown {
        Shown::Top => return top(app, session),
        Shown::Bottom => return bottom(app, session, width),
        _ => {}
    }
    let Some(view) = app.changes.views.get(id) else { return el() };
    let file = |at: usize| view.answer.as_ref().and_then(|answer| answer.files.get(at)).zip(view.files.get(at));
    let (first, last) = {
        let inside = |other: Option<usize>| other.and_then(|other| at(app, id, other)).is_some_and(|shown| matches!(shown, Shown::Row(..) | Shown::Thread(..) | Shown::Cut(_)));
        (!inside(place.checked_sub(1)), !inside(Some(place + 1)))
    };
    let drawn = match shown {
        Shown::File(at) => file(at).map(|(change, _)| file_line(app, session, change)),
        Shown::Note(at) => file(at).and_then(|(change, lines)| why_empty(change, lines)).map(|why| note(why, theme)),
        Shown::Cut(_) => Some(framed(note(t().session.changes.cut, theme), first, last, theme)),
        Shown::Row(at, line) => file(at).map(|(change, lines)| framed(code_line(app, id, change, lines, line, width), first, last, theme)),
        Shown::Thread(at, line) => file(at).and_then(|(change, lines)| {
            let (side, number) = row_target(lines.rows.get(line)?)?;
            let target = LineComment { path: change.path.clone(), side, line: number, code: lines.rows[line].text.clone(), text: String::new() };
            let place = line_label(&target);
            let card = card(app, id, &target, &place).max_w(544.0);
            Some(framed(col().w_full().px(8.0).pt(4.0).pb(8.0).child(card), first, last, theme))
        }),
        Shown::Top | Shown::Bottom => None,
    };
    drawn.unwrap_or_else(el)
}

/// The ground and the edge a file's lines have together, each line drawing its part of them.
fn framed(line: El, first: bool, last: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let radius = |end: bool| if end { sizes::RADIUS_MD } else { 0.0 };
    // past the ends that are not its own, where it is cut
    let past = |end: bool| Some(if end { 0.0 } else { -20.0 });
    let edge = el().pin(Some(0.0), past(first), Some(0.0), past(last)).radius(sizes::RADIUS_MD).border(1.0, c.tint_2);
    let corners = [radius(first), radius(first), radius(last), radius(last)];
    let body = col().w_full().corners(corners).clip_corners(corners).fill(c.node).child(edge).child(line);
    col().w_full().pt(if first { 4.0 } else { 0.0 }).pb(if last { 8.0 } else { 0.0 }).child(body)
}

/// The line of a file: pressed, it opens or closes it.
fn file_line(app: &Atrium, session: &Session, file: &FileChange) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.changes;
    let (id, path) = (session.id.clone(), file.path.clone());
    let open = is_open(app, &id, &path);
    let (folder, name) = shown_path(&path, &session.cwd);
    let (letter, status, tone) = match file.status {
        Status::Modified => ("M", words.status.modified, c.working),
        Status::Added => ("A", words.status.added, c.reply),
        Status::Deleted => ("D", words.status.deleted, c.error),
        Status::Outside => ("?", words.status.outside, c.working),
    };
    let commented = app.changes.comments.of(&id).iter().filter(|comment| comment.path == path).count();
    let counted = file.status != Status::Outside && !file.binary;
    let mut said = format!("{status}, {folder}{name}");
    if commented > 0 {
        said += &format!(", {}", (words.comments.count)(commented as f64));
    }
    if counted {
        said += &format!(", {}", (words.line_counts)(file.added as f64, file.removed as f64));
    }
    let letter = text(letter).font(TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD)).color(if file.status == Status::Outside { c.idle } else { tone });
    let letter = row().size(16.0, 16.0).items_center().justify_center().radius(sizes::RADIUS_SM).fill(tone.alpha(0.12)).child(letter);
    let folder = text(folder).font(CODE).color(c.text_muted).truncate().shrink().min_w(0.0);
    let path_line = row().grow(1.0).min_w(0.0).child(folder).child(text(name).font(CODE).color(c.text));
    let mut line = row().key("file").w_full().h(FILE).px(8.0).gap(8.0).items_center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
    line = if open { line.fill(c.tint_2) } else { line.hover_fill(c.tint_1) };
    line = line.help(path.clone()).child(letter).child(path_line);
    if commented > 0 {
        let count = digits(text(commented.to_string()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.permission));
        line = line.child(row().gap(4.0).items_center().child(icons::sized(icons::message(), sizes::ICON_XS).color(c.permission)).child(count));
    }
    let line = line.children(counted.then(|| counts(file.added, file.removed, false, theme)));
    let press = move |app: &mut Atrium, _: &mut Tx| {
        let open = is_open(app, &id, &path);
        if let Some(view) = app.changes.views.get_mut(&id) {
            view.open.insert(path.clone(), !open);
        }
        arrange(app, &id);
    };
    headless::Button::new(line).label(said).expanded(open).on_press(press).build()
}

/// The bar at the left of a line that says something of it.
pub(super) fn edge(ink: Color) -> El {
    el().pin(Some(0.0), Some(0.0), None, Some(0.0)).w(2.0).fill(ink)
}

/// A line of a diff: its button to comment it, its numbers, what it says. Pressed, it takes a comment too, unless the
/// press was to select its words.
fn code_line(app: &Atrium, id: &str, file: &FileChange, lines: &Lines, at: usize, width: f32) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let Some(line) = lines.rows.get(at) else { return el() };
    if line.kind == Kind::Hunk {
        let words = text(format!("⋯ {}", line.text)).font(CODE).color(c.text_muted).truncate().shrink().min_w(0.0);
        return row().w_full().h(HUNK).px(8.0).items_center().fill(c.tint_1).child(words);
    }
    let takes = commentable(app, id);
    let tone = ink(line.kind, theme);
    let mut all = row().w_full().h(if takes { LINE_BUTTON } else { LINE }).items_center().hover_group();
    if let Some(tone) = tone {
        all = all.fill(tone.alpha(0.09)).child(edge(tone.alpha(0.65)));
    }
    let numbers = (number_width(lines.digits.0), number_width(lines.digits.1));
    let mut room = width - numbers.0 - numbers.1;
    let target = row_target(line).filter(|_| takes).zip(lines.keys[at].clone());
    let target = target.map(|((side, number), key)| (LineComment { path: file.path.clone(), side, line: number, code: line.text.clone(), text: String::new() }, key));
    if let Some((target, key)) = &target {
        let label = comment_label(target);
        let commented = editing(app, id).is_some_and(|editing| editing.key() == *key) || app.changes.comments.of(id).iter().any(|comment| comment.key() == *key);
        let icon = icons::sized(icons::message(), sizes::ICON_XS).color(if commented { c.permission } else { c.text_muted });
        if commented && tone.is_none() {
            all = all.child(edge(c.permission));
        }
        let button = row().key(format!("comment-{key}")).size(20.0, 20.0).items_center().justify_center().radius(sizes::RADIUS_SM).hover_fill(c.tint_2).cursor(Cursor::Pointer);
        let button = button.focus_ring(2.0, -2.0, c.focus).help(label.clone()).child(icon);
        let button = if commented { button } else { button.group_opacity(0.0, 1.0) };
        let (id, target) = (id.to_owned(), target.clone());
        let button = headless::Button::new(button).label(label).on_press(move |app: &mut Atrium, tx: &mut Tx| open_field(app, &id, target.clone(), tx)).build();
        all = all.child(row().w(24.0).pl(4.0).child(button));
        room -= 24.0;
    }
    all = all.child(number(line.before, numbers.0, theme)).child(number(line.after, numbers.1, theme));

    let most = (2.0 * sizes::SPACE_2 + SIGN + (lines.longest as f32 + 1.0) * CELL - room).max(0.0);
    let across = app.changes.views.get(id).and_then(|view| view.across.get(&file.path)).copied().unwrap_or_default().min(most);
    let words = text(line.text.clone()).font(CODE).color(tone.map_or(c.text, |tone| tone.mix(c.text, 0.55))).selectable(true).grow(1.0);
    let sign = row().w(SIGN).child(text(sign(line.kind)).font(CODE).color(tone.unwrap_or(c.text_muted)).a11y_hidden());
    let mut code = row().key("code").grow(1.0).min_w(0.0).h_full().items_center().clip_x().child(row().grow(1.0).ml(sizes::SPACE_2 - across).child(sign).child(words));
    if let Some((target, _)) = target {
        // a blank line has no words to be called by
        if line.text.trim().is_empty() {
            code = code.label(comment_label(&target));
        }
        let id = id.to_owned();
        code = code.cursor(Cursor::Pointer).on_press(move |app: &mut Atrium, tx: &mut Tx| open_field(app, &id, target.clone(), tx));
    }
    let (id, path) = (id.to_owned(), file.path.clone());
    // the lines of a file go sideways together
    all.child(code).on_wheel(move |app: &mut Atrium, wheel: WheelEvent, _: &mut Tx| {
        if most <= 0.0 || wheel.dx.abs() <= wheel.dy.abs() {
            return false;
        }
        if let Some(view) = app.changes.views.get_mut(&id) {
            let across = view.across.entry(path.clone()).or_default();
            *across = (across.min(most) - wheel.dx).clamp(0.0, most);
        }
        true
    })
}

fn comment_label(target: &LineComment) -> String {
    let words = &t().session.changes.comments;
    match target.side {
        LineSide::Old => (words.comment_old_line)(target.line.into()),
        LineSide::New => (words.comment_line)(target.line.into()),
    }
}

fn note(words: &str, theme: &Theme) -> El {
    let words = text(words.to_owned()).font(sizes::CAPTION).color(theme.colors.text_muted).wrap().w_full();
    row().w_full().padding(8.0).child(words)
}

/// Above the files: the machine away, the pull request, and why there is no file.
fn top(app: &Atrium, session: &Session) -> El {
    let theme = &app.look.theme;
    let away = away_note("changes-away", session.machine.as_deref(), None, &app.state.store, theme);
    let mut top = col().w_full().children(away).children(pull_request(session, theme));
    if let Some(answer) = super::answer(app, &session.id).filter(|answer| answer.files.is_empty()) {
        let (words, nothing) = (&t().session.changes, &t().common.empty);
        let why = match answer.touched {
            0 => empty(icons::diff(), nothing.changes, Some(words.nothing_written), theme),
            _ => empty(icons::check(), nothing.settled, Some(words.all_settled), theme),
        };
        let id = session.id.clone();
        let again = Button::new("changes-again", t().session.panel.refresh).tone(Tone::Quiet).icon(icons::refresh());
        let again = again.on_press(move |app: &mut Atrium, tx: &mut Tx| refresh(app, &id, tx)).build(theme);
        top = top.child(why).child(row().w_full().justify_center().pb(16.0).child(again));
    }
    top
}

/// The latest pull request of the session: opens it.
fn pull_request(session: &Session, theme: &Theme) -> Option<El> {
    let latest = session.pull_requests.as_ref()?.last()?;
    let c = &theme.colors;
    let words = &t().focus;
    let number = text(format!("#{}", latest.number)).font(sizes::STRONG).color(c.text);
    let title = row().w_full().gap(8.0).items_center().child(icons::sized(icons::pull_request(), sizes::ICON_SM).color(c.reply)).child(number);
    let title = title.child(text(latest.title.clone()).font(sizes::BODY).color(c.text).truncate().grow(1.0).min_w(0.0));
    let title = title.child(icons::sized(icons::external_link(), sizes::ICON_SM).color(c.text_muted));
    let fact = |said: &str, tone: Option<Color>| {
        let (ink, ground) = tone.map_or((c.text_muted, c.tint_2), |tone| (tone, tone.alpha(0.12)));
        row().h(18.0).px(6.0).items_center().radius(sizes::RADIUS_SM).fill(ground).child(text(said.to_owned()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(ink))
    };
    let branch = session.worktree.as_ref().map(|tree| format!("{} → {}", tree.branch, tree.base));
    let branch = branch.map(|branch| text(branch).font(sizes::CAPTION.mono()).color(c.text_muted).truncate().shrink().min_w(0.0));
    let checks = match latest.checks {
        ChecksState::None => None,
        ChecksState::Success => Some(fact(words.checks.passing, Some(c.reply))),
        ChecksState::Failure => Some(fact(words.checks.failing, Some(c.error))),
        _ => Some(fact(words.checks.pending, None)),
    };
    let review = (latest.review != ReviewState::None).then(|| words.reviews.get(latest.review.as_str())).flatten().map(|said| fact(said, None));
    let facts = [branch, checks, review].into_iter().flatten().collect::<Vec<_>>();
    let facts = (!facts.is_empty()).then(|| row().w_full().gap(8.0).items_center().children(facts));
    let url = latest.url.clone();
    let card = col().key("changes-pr").w_full().padding(12.0).gap(4.0).border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2).hover_fill(c.tint_1).cursor(Cursor::Pointer);
    let card =
        card.focus_ring(2.0, -2.0, c.focus).role("link").focusable(true).press_on_return().label(format!("#{} {}", latest.number, latest.title)).help(words.pull_request_open);
    Some(card.child(title).children(facts).on_press(move |_: &mut Atrium, tx: &mut Tx| drop(tx.open_url(&url))))
}

/// Under the files: the comments of the lines gone, what is not shown, and what is left to finish.
fn bottom(app: &Atrium, session: &Session, width: f32) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.changes;
    let id = &session.id;
    let mut all = col().w_full();
    let gone = if commentable(app, id) { left(app, id) } else { vec![] };
    if !gone.is_empty() {
        let title = text(words.comments.elsewhere).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD)).color(c.text_muted).wrap().w_full().role("heading");
        let cards = gone.into_iter().map(|comment| {
            let (folder, name) = shown_path(&comment.path, &session.cwd);
            card(app, id, comment, &format!("{folder}{name} · {} · {}", line_label(comment), words.comments.gone))
        });
        all = all.child(col().key("changes-left").w(width).role("group").label(words.comments.elsewhere).pt(12.0).gap(8.0).child(title).children(cards));
    }
    if let Some(answer) = super::answer(app, id).filter(|answer| !answer.files.is_empty()) {
        let settled = answer.touched.saturating_sub(answer.files.len() as u64);
        all = all.children((settled > 0).then(|| note(&(words.settled)(settled as f64), theme))).child(note(words.tracked, theme));
    }
    all.children(to_finish(session, theme))
}

/// What the session leaves to do: its lines, and what git says of its folder.
fn to_finish(session: &Session, theme: &Theme) -> Option<El> {
    let c = &theme.colors;
    let items = session.pending.iter().flatten().map(|item| item.text.clone());
    let items: Vec<String> = items.chain(session.git.as_ref().and_then(git_summary)).collect();
    if items.is_empty() {
        return None;
    }
    let words = &t().focus;
    let whose = session.id.clone();
    let later = Button::new("changes-later", words.to_finish_later).tone(Tone::Quiet).small().on_press(move |app: &mut Atrium, tx: &mut Tx| {
        let Some(session) = super::session(app, &whose).cloned() else { return };
        let (_, effects) = app.state.edit(|state, effects| state.list.put_off(&session, effects));
        app.apply(effects, tx);
    });
    let title = text(words.to_finish).font(sizes::STRONG).color(c.text).grow(1.0);
    let head = row().w_full().gap(8.0).items_center().child(icons::sized(icons::plan(), sizes::ICON_SM).color(c.accent)).child(title).child(later.build(theme));
    let lines = items.into_iter().map(|item| {
        let words = |words: String| text(words).font(sizes::SMALL).color(c.text_secondary);
        row().w_full().role("listitem").pl(4.0).gap(6.0).items_start().child(words("•".into()).a11y_hidden()).child(words(item).wrap().grow(1.0).min_w(0.0))
    });
    let all = col().key("changes-finish").w_full().role("region").label(words.to_finish).padding(12.0).gap(6.0).border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2);
    Some(all.child(head).child(col().w_full().role("list").gap(4.0).children(lines)))
}

/// Over the end of the list once comments wait: how many, clear them all, or send them as one message.
fn review_bar(app: &Atrium, id: &str, count: usize, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().session.changes.comments;
    let files = app.changes.comments.of(id).iter().map(|comment| &comment.path).collect::<std::collections::HashSet<_>>().len();
    let said = if files > 1 { (words.count_in_files)(count as f64, files as f64) } else { (words.count)(count as f64) };
    let said = digits(text(said).font(sizes::LABEL).color(c.text).truncate().shrink().min_w(0.0)).live_region(LiveRegion::Polite);
    let said = row().gap(8.0).pr(8.0).items_center().shrink().min_w(0.0).child(icons::sized(icons::message(), sizes::ICON_SM).color(c.permission)).child(said);
    let (cleared, sent) = (id.to_owned(), id.to_owned());
    let clears = Button::new("changes-clear", words.clear_all).tone(Tone::Quiet).on_press(move |app: &mut Atrium, tx: &mut Tx| clear(app, &cleared, tx));
    let keys = if cfg!(target_os = "macos") { "⌘↵" } else { "Ctrl↵" };
    let sends = Button::new("changes-send", words.send).tone(Tone::Primary).after(kbd(keys, true, theme)).help((words.together)(count as f64));
    let sends = sends.on_press(move |app: &mut Atrium, tx: &mut Tx| send_all(app, &sent, tx));
    let mut bar = row().key("changes-bar").max_w_full().pl(12.0).pr(6.0).py(6.0).gap(4.0).items_center().radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line);
    for shadow in &theme.overlay {
        bar = bar.box_shadow(*shadow);
    }
    let bar = bar.child(said).child(clears.build(theme)).child(sends.build(theme));
    row().pin(Some(12.0), None, Some(12.0), Some(12.0)).justify_center().child(bar)
}
