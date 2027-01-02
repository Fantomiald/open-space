//! The card of what a session finished (`src/command/ResultCard.tsx`).
//!
//! It needs nothing of the frame: a row of a conversation and one of the room of a pipeline draw the same card.

use std::collections::HashSet;

use rune::{Color, Cursor, El, ScrollSpec, Shadow, SurfaceFit, TextStyle, Tx, col, el, row, text};
use snowkite_core::net::files::{attachment, download};
use snowkite_core::protocol::{CheckStatus, ResultCheck, ResultInfo, SentFile};
use snowkite_core::state::thread::feed::page_copy;
use snowkite_core::state::thread::results::ResultVersion;
use snowkite_core::words::t;

use crate::kit::{digits, icon_button};
use crate::screens::shared::media::{self, Kind, Original, Source, Viewed};
use crate::theme::{Colors, sizes};
use crate::{Place, Snowkite, icons};

/// How high the pictures are on a line that scrolls, then when they are one or two.
const THUMB: f32 = 152.0;
const LARGE: f32 = 288.0;
/// The room on both sides of the card, then between two pictures.
const SIDE: f32 = 12.0;
const GAP: f32 = 10.0;
/// The least width of a card with pictures.
const LEAST: f32 = 320.0;

/// Which cards and which outputs were opened, by session.
#[derive(Default)]
pub struct Results {
    opened: HashSet<String>,
}

impl Place for Results {}

/// What the viewer can show: a picture, a film or a page that was kept.
pub fn is_visual(file: &SentFile) -> bool {
    file.stored.is_some() && (file.image || file.video || file.page)
}

fn label_of<'a>(files: &'a [SentFile], labels: &'a [String], at: usize) -> &'a str {
    labels.get(at).filter(|label| !label.is_empty()).unwrap_or(&files[at].title)
}

/// What the viewer goes through: the files it can show, each with its place on the line.
fn gallery(session: &str, key: &str, files: &[SentFile], labels: &[String]) -> Vec<(usize, Viewed)> {
    let shown = files.iter().enumerate().filter(|(_, file)| is_visual(file));
    shown
        .map(|(at, file)| {
            let stored = file.stored.as_deref().unwrap_or_default();
            let kept = || Original::Download { path: download(session, stored, &file.title), title: file.title.clone() };
            let viewed = Viewed {
                source: Source::Server(match file {
                    SentFile { page: true, .. } => page_copy(file.bundle.as_deref(), Some(stored), session).unwrap_or_else(|| attachment(session, stored)),
                    _ => attachment(session, stored),
                }),
                name: file.title.clone(),
                kind: match file {
                    SentFile { page: true, .. } => Kind::Page,
                    SentFile { video: true, .. } => Kind::Video,
                    _ => Kind::Picture,
                },
                caption: label_of(files, labels, at).to_owned(),
                original: if file.image { Original::Itself } else { kept() },
                back: format!("{key}-item-{at}"),
            };
            (at, viewed)
        })
        .collect()
}

fn edge(c: &Colors) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true }
}

fn ground(key: &str, width: Option<f32>, c: &Colors) -> El {
    let card = col().key(key.to_owned()).w_full().min_w(0.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.node).box_shadow(edge(c));
    if let Some(width) = width { card.max_w(width.max(LEAST)) } else { card }
}

/// Opens or folds what `toggle` names.
fn turn(app: &mut Snowkite, toggle: &str) {
    if !app.results.opened.remove(toggle) {
        app.results.opened.insert(toggle.to_owned());
    }
}

/// The card `key` of a session: its pictures, then what was checked. One a later card replaced is folded.
pub fn card(app: &Snowkite, session: &str, key: &str, files: &[SentFile], result: &ResultInfo, version: ResultVersion) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.feed.result;
    let failed = result.checks.iter().any(|check| check.status == CheckStatus::Failed);
    let icon = match (files.is_empty(), failed) {
        (false, _) => icons::image(),
        (true, true) => icons::failed(),
        (true, false) => icons::terminal(),
    };
    let toggle = format!("{session}/{key}");
    let folded = version.replaced && !app.results.opened.contains(&toggle);
    let (weight, ink) = if folded { (sizes::MEDIUM, c.text_secondary) } else { (sizes::SEMIBOLD, c.text) };
    let title = text(result.title.clone()).font(TextStyle { weight, ..sizes::BODY }).color(ink).truncate().shrink().min_w(0.0).help(result.title.clone());
    let made = (version.version > 1 || version.replaced).then(|| pill(&format!("v{}", version.version), c));
    let mut head = row().w_full().min_w(0.0).items_center().gap(sizes::SPACE_2).pl(SIDE);
    head = head.child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted)).child(title).children(made);
    if folded {
        let name = format!("{}, v{}, {}", result.title, version.version, words.replaced);
        let head = head
            .key(format!("{key}-old"))
            .role("button")
            .label(name)
            .expanded(false)
            .focusable(true)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .h(36.0)
            .pr(SIDE)
            .hover_fill(c.tint_1)
            .focus_ring(2.0, -2.0, c.focus)
            .on_press(move |app: &mut Snowkite, _: &mut Tx| turn(app, &toggle))
            .child(note(words.replaced, c.text_muted))
            .child(icons::sized(icons::chevron_down(), sizes::ICON_SM).color(c.text_muted));
        return ground(key, None, c).child(head);
    }

    let shown: Vec<Viewed> = gallery(session, key, files, &result.labels).into_iter().map(|(_, viewed)| viewed).collect();
    let large = (!shown.is_empty()).then(|| {
        let back = format!("{key}-large");
        let shown: Vec<Viewed> = shown.into_iter().map(|viewed| Viewed { back: back.clone(), ..viewed }).collect();
        let button = icon_button(back, t().session.feed.files.open, icons::maximize());
        row().grow(1.0).justify_end().child(button.on_press(move |app: &mut Snowkite, tx: &mut Tx| media::open_among(app, shown.clone(), 0, tx)).build(theme))
    });
    let head = head.py(sizes::SPACE_2).pr(sizes::SPACE_2).min_h(44.0).children(large);
    let (line, width) = if files.is_empty() { (None, None) } else { Some(line(app, session, key, files, &result.labels)).unzip() };
    let checks = (!result.checks.is_empty()).then(|| {
        let checks = result.checks.iter().enumerate().map(|(at, checked)| check(app, session, &format!("{key}-check-{at}"), checked));
        col().w_full().px(SIDE).py(6.0).border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2).role("list").label(words.checks).children(checks)
    });
    ground(key, width, c).role("region").label(result.title.clone()).child(head).children(line).children(checks)
}

/// Pictures, films and pages side by side on a card of their own, or on a line that scrolls, each over its label, else
/// its name.
pub fn strip(app: &Snowkite, session: &str, key: &str, files: &[SentFile], labels: &[String]) -> El {
    let (line, width) = line(app, session, key, files, labels);
    ground(key, Some(width), &app.look.theme.colors).pt(SIDE).child(line)
}

/// The line itself, and the width of the card that shows it whole.
fn line(app: &Snowkite, session: &str, key: &str, files: &[SentFile], labels: &[String]) -> (El, f32) {
    let shown = gallery(session, key, files, labels);
    let all: Vec<Viewed> = shown.iter().map(|(_, viewed)| viewed.clone()).collect();
    let few = files.len() < 3;
    let sides: Vec<Option<(f32, f32)>> = (0..files.len()).map(|at| shown.iter().find(|(each, _)| *each == at).and_then(|(_, viewed)| size_of(app, viewed))).collect();
    // one height for all: the tallest's, when it is smaller than the room
    let tallest = sides.iter().flatten().map(|(_, tall)| *tall).reduce(f32::max);
    let waits = sides.iter().any(Option::is_none);
    let high = if few { tallest.filter(|_| !waits).map_or(LARGE, |tall| tall.min(LARGE)) } else { THUMB };
    let items: Vec<(El, f32)> = (0..files.len())
        .map(|at| {
            let place = shown.iter().position(|(each, _)| *each == at);
            item(app, &format!("{key}-item-{at}"), label_of(files, labels, at), place.map(|place| (&all[..], place)), (sides[at], high, few))
        })
        .collect();
    let whole = items.iter().map(|(_, width)| width).sum::<f32>();
    let line = row().key(format!("{key}-line")).w_full().min_w(0.0).items_start().gap(GAP).px(SIDE).pb(GAP).role("list");
    let line = if few { line } else { line.scroll_x() };
    let items = items.into_iter().map(|(item, width)| {
        let item = item.role("listitem").gap(6.0);
        // two share the card by their widths, which keeps them of one height; more keep their size, and a wide one leaves
        // the next in sight
        if few { item.grow(width).flex_basis(0.0).min_w(0.0) } else { item.w(width) }
    });
    (line.children(items), whole + GAP * files.len().saturating_sub(1) as f32 + 2.0 * SIDE)
}

fn size_of(app: &Snowkite, viewed: &Viewed) -> Option<(f32, f32)> {
    match (&viewed.source, viewed.kind) {
        (Source::Server(path), Kind::Picture) => media::picture(app, path, &viewed.name, SurfaceFit::Fit).as_ref().and_then(media::size_of),
        _ => Some((LARGE * 1.6, LARGE)),
    }
}

/// One file over its label, and how wide it is at the height `high` of its line.
fn item(app: &Snowkite, key: &str, label: &str, shown: Option<(&[Viewed], usize)>, (side, high, few): (Option<(f32, f32)>, f32, bool)) -> (El, f32) {
    let c = &app.look.theme.colors;
    let named = text(label.to_owned()).font(sizes::SMALL).color(c.text_secondary).truncate().w_full().help(label.to_owned());
    let Some((all, at)) = shown else {
        let missing = t().session.feed.files.missing;
        let lost = row().w(176.0).max_w_full().h(high).padding(sizes::SPACE_3).items_center().justify_center().radius(sizes::RADIUS_MD).fill(c.canvas);
        return (col().child(lost.child(text(missing).font(sizes::SMALL).color(c.text_muted).wrap())).child(named), 176.0);
    };
    let viewed = &all[at];
    let picture = match (&viewed.source, viewed.kind) {
        (Source::Server(path), Kind::Picture) => media::picture(app, path, &viewed.name, SurfaceFit::Fit),
        (Source::Server(path), kind) => media::thumb(app, path, &viewed.name, kind, 0).map(|thumb| el().w_full().h_full().pixels_fit(thumb.pixels(), SurfaceFit::Fit)),
        _ => None,
    };
    let (wide, tall) = side.unwrap_or((high * 1.6, high));
    // a tall picture still has room to be pressed, and a wide one does not hide that others follow
    let width = (wide * high / tall).clamp(64.0, if few { f32::MAX } else { 720.0 });
    let mark = match viewed.kind {
        Kind::Video => {
            Some(row().size(48.0, 48.0).radius(24.0).items_center().justify_center().fill(c.overlay_strong).child(icons::sized(icons::play(), sizes::ICON_LG).color(c.text)))
        }
        // as the thread's own pages: what it holds shows once it is open
        Kind::Page if picture.is_none() => Some(icons::sized(icons::pages(), 28.0).color(c.text_faint)),
        _ => None,
    };
    let (all, name) = (all.to_vec(), (t().session.feed.artifact.open)(label));
    let open = row()
        .key(key.to_owned())
        .role("button")
        .label(name)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::ZoomIn)
        .w_full()
        .max_w(width)
        .aspect_ratio(width / high)
        .items_center()
        .justify_center()
        .radius(sizes::RADIUS_MD)
        .clip_rounded(sizes::RADIUS_MD)
        .fill(c.canvas)
        .border(1.0, c.line)
        .hover_border(c.accent)
        .focus_ring(2.0, -2.0, c.focus)
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| media::open_among(app, all.clone(), at, tx))
        .children(picture.map(|picture| el().absolute(0.0, 0.0).w_full().h_full().child(picture)))
        .children(mark);
    (col().child(open).child(named), width)
}

fn pill(words: &str, c: &Colors) -> El {
    let said = digits(text(words.to_owned()).font(sizes::CAPTION).color(c.text_secondary));
    row().h(18.0).px(6.0).items_center().radius(sizes::RADIUS_SM).fill(c.tint_2).child(said)
}

/// Words at the end of a line.
fn note(words: &str, ink: Color) -> El {
    row().grow(1.0).justify_end().child(digits(text(words.to_owned()).font(sizes::SMALL).color(ink)))
}

/// A command that was checked: how it ended, and what it wrote once pressed.
fn check(app: &Snowkite, session: &str, key: &str, check: &ResultCheck) -> El {
    let c = &app.look.theme.colors;
    let words = &t().session.feed.result;
    let (icon, ink, state) = match check.status {
        CheckStatus::Passed => (icons::check(), c.reply, words.status.passed),
        CheckStatus::Failed => (icons::failed(), c.error, words.status.failed),
        CheckStatus::Stale => (icons::alert(), c.permission, words.status.stale),
        CheckStatus::Unseen | CheckStatus::Other(_) => (icons::pending(), c.text_muted, words.status.unseen),
    };
    let output = check.output.as_ref();
    let counted = output.and_then(|output| output.tests.as_ref()).filter(|_| check.status != CheckStatus::Stale);
    let state = counted.map_or_else(|| state.to_owned(), |tests| (words.tests)(tests.passed as f64, tests.failed as f64));
    let label = check.label.as_deref().filter(|label| !label.is_empty());
    let named = match label {
        Some(label) => text(label.to_owned()).font(sizes::BODY).color(c.text),
        None => text(check.command.clone()).font(sizes::SMALL.mono()).color(c.text_secondary).group_color(c.text),
    };
    let named = named.truncate().shrink().min_w(0.0).help(check.command.clone());
    let fixed = check.fixed.then_some(words.fixed);
    let ended = note(&state, if check.status == CheckStatus::Failed { c.error } else { c.text_muted });
    let line = row().w_full().min_w(0.0).min_h(36.0).items_center().gap(sizes::SPACE_2);
    let line = line.child(icons::sized(icon, sizes::ICON_SM).color(ink)).child(named).children(fixed.map(|fixed| pill(fixed, c))).child(ended);
    let said = [Some(label.unwrap_or(&check.command)), fixed, Some(&state)].into_iter().flatten().collect::<Vec<_>>().join(", ");
    let whole = col().key(key.to_owned()).w_full().min_w(0.0).role("listitem");
    let Some(output) = output.filter(|output| !output.lines.is_empty()) else { return whole.label(said).child(line) };

    let toggle = format!("{session}/{key}");
    let open = app.results.opened.contains(&toggle);
    let line = line
        .key(format!("{key}-line"))
        .role("button")
        .label(said)
        .expanded(open)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .hover_group()
        .radius(sizes::RADIUS_SM)
        .focus_ring(2.0, 0.0, c.focus)
        .on_press(move |app: &mut Snowkite, _: &mut Tx| turn(app, &toggle))
        .child(icons::sized(if open { icons::chevron_up() } else { icons::chevron_down() }, sizes::ICON_SM).color(c.text_muted));
    let written = open.then(|| {
        let font = TextStyle { line_height: sizes::TEXT_XS * 1.5, ..sizes::SMALL.mono() };
        let line = |said: String, ink| text(said).font(font).color(ink).selectable(true).wrap().wrap_anywhere().w_full();
        let body = col().w_full().px(SIDE).py(GAP).selection_group(true).child(line(format!("$ {}", check.command), c.text_muted)).child(line(written(output), c.text_secondary));
        let sheet = col().key(format!("{key}-output")).w_full().max_h(256.0).mt(4.0).mb(8.0).radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD);
        sheet.fill(c.canvas).box_shadow(edge(c)).scroll(ScrollSpec::default()).child(body)
    });
    whole.child(line).children(written)
}

/// What a command wrote: its first lines, how many are not here, then its last ones.
fn written(output: &snowkite_core::protocol::ToolOutput) -> String {
    let mut lines = output.lines.clone();
    if let Some(end) = &output.end {
        let hidden = output.total.saturating_sub((output.lines.len() + end.len()) as u64);
        if hidden > 0 {
            lines.push(format!("… {}", (t().session.feed.result.more)(hidden as f64)));
        }
        lines.extend(end.iter().cloned());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests;
