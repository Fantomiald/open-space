//! A point of a pull request: a conflict, a check that fails, or what someone wrote, with what the session thinks of it,
//! the choice it leaves to the user and the answer to it.

use atrium_core::protocol::{GitRange, PilotMode, PointVerdict, PrAction, PrDetail, PrThread};
use atrium_core::rules::git::{PointKind, PrPoint};
use atrium_core::rules::js;
use atrium_core::state::git::places::{first_words, reply_key};
use atrium_core::state::git::{OpenFile, Source};
use atrium_core::words::t;
use rune::{Align, Color, Cursor, El, ScrollSpec, TextStyle, Tx, col, row, text};
use rune_kit::headless;

use super::{ANSWER, On, field, is_busy, is_set, opens, read, run, runs, sent, set, written};
use crate::desktop::files::open_link;
use crate::kit::{Button, Tone, icon_button};
use crate::screens::git::panel::parts::{face, tick};
use crate::screens::shared::media::Prose;
use crate::theme::sizes;
use crate::{Atrium, icons};

const CHOICE: usize = 1000;
/// The longest title made of a comment.
const TITLE: usize = 110;

pub(super) fn title_of(point: &PrPoint) -> String {
    let given = point.verdict.as_ref().and_then(|verdict| verdict.title.clone());
    match (&point.kind, &point.check) {
        (PointKind::Conflict, _) => given.unwrap_or_else(|| t().git.pr.conflict_text.to_owned()),
        (_, Some(check)) => check.name.clone(),
        _ => given.unwrap_or_else(|| {
            let words = point.thread.as_ref().and_then(|thread| thread.comments.first()).map(|first| first_words(&first.body, TITLE)).unwrap_or_default();
            if words.is_empty() { point.id.clone() } else { words }
        }),
    }
}

/// Who wrote it, and on what.
fn from(app: &Atrium, thread: &PrThread) -> Option<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.pr;
    let first = thread.comments.first()?;
    let place = if thread.path.is_empty() {
        words.general.to_owned()
    } else {
        (words.line)(thread.path.rsplit('/').next().unwrap_or_default(), thread.line.map(|line| line as f64))
    };
    let outdated = if thread.outdated { format!(" ({})", words.outdated) } else { String::new() };
    let who = if first.bot { icons::sized(icons::agent(), sizes::ICON_SM).color(c.text_muted) } else { face(&first.author, theme) };
    let small = |words: String, ink: Color| text(words).font(sizes::SMALL).color(ink);
    let said = small(format!("{}, {place}{outdated}", first.author), c.text_muted).truncate().shrink().min_w(0.0);
    let stranger = (!thread.trusted).then(|| small(words.stranger.to_owned(), c.permission));
    Some(row().w_full().gap(6.0).items_center().child(who).child(said).children(stranger))
}

/// All that was said, once it is open.
fn said(app: &Atrium, id: &str, thread: &PrThread) -> El {
    let c = &app.look.theme.colors;
    let comments = thread.comments.iter().enumerate().map(|(at, comment)| {
        let who = (at > 0).then(|| text(comment.author.clone()).font(sizes::LABEL).color(c.text_secondary));
        col().w_full().children(who).child(Prose::new(&format!("pr-said-{id}-{}-{}", thread.id, comment.id), &comment.body).note().build(app))
    });
    let all = col().key(format!("pr-said-{}", thread.id)).w_full().max_h(224.0).my(sizes::SPACE_1).px(10.0).py(sizes::SPACE_2).gap(sizes::SPACE_1).radius(sizes::RADIUS_MD);
    all.fill(c.tint_1).scroll(ScrollSpec::default()).children(comments.collect::<Vec<_>>())
}

/// Opens what someone wrote with its line in the code, and closes it.
fn press_thread(app: &mut Atrium, id: &str, detail_root: Option<&str>, url: &str, thread: &PrThread, key: &str, open: bool) {
    set(app, key, !open);
    if open || thread.path.is_empty() {
        return;
    }
    let source = if detail_root.is_some() { Source::Range(GitRange::Branch) } else { Source::Pr(url.to_owned()) };
    let line = thread.line.filter(|line| *line > 0 && thread.side == atrium_core::protocol::DiffSide::New);
    app.state.git.open_file(id, Some(OpenFile { root: detail_root.unwrap_or_default().to_owned(), path: thread.path.clone(), source, line }));
}

/// `alone`: it is the only choice left, made at the foot of the panel. `ticked`: none without a box, and what its ticks
/// are kept under.
pub(super) fn point(app: &Atrium, on: &On, point: &PrPoint, alone: bool, ticked: Option<(bool, String)>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.pr;
    let (id, url) = (&on.session.id, &on.detail.url);
    let PrPoint { thread, check, verdict, .. } = point;
    let title = title_of(point);
    let acts = on.allowed && !on.ended();
    let asks = verdict.as_ref().is_some_and(|verdict| verdict.verdict == PointVerdict::Ask) && point.choice.is_none();
    let has_tick = ticked.is_some();
    let off = ticked.as_ref().is_some_and(|(on, _)| !on);
    let mark = |icon: El, ink: Color| icons::sized(icon, 16.0).color(ink).mt(2.0).a11y_hidden();
    let before = match ticked {
        Some((is_on, key)) => Some(row().pt(2.0).child(tick(format!("pr-tick-{}", point.id), is_on, title.clone(), false, theme, move |app, on, _| set(app, &key, on)))),
        None if asks => Some(mark(icons::question(), c.permission)),
        None => check.as_ref().map(|_| mark(icons::failed(), c.error)),
    };

    let open_key = format!("open {id} {url} {}", point.id);
    let open = is_set(app, &open_key, false);
    let page = check.as_ref().and_then(|check| check.url.clone());
    let presses = thread.is_some() || page.is_some();
    let plain = off || (!presses && check.is_none() && !asks);
    let (weight, ink) = if plain { (sizes::REGULAR, c.text_muted) } else { (sizes::MEDIUM, c.text) };
    let name = text(title.clone()).font(TextStyle::new(sizes::TEXT_SM, weight).lh(sizes::TEXT_SM * 1.4)).color(ink).wrap().wrap_anywhere().w_full();
    let name = if presses {
        let look = row().key(format!("pr-point-{}", point.id)).w_full().cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).child(name.a11y_hidden());
        let button = headless::Button::new(look).label(title.clone());
        let button = if thread.is_some() { button.expanded(open) } else { button };
        let (whose, of, thread, root) = (id.clone(), url.clone(), thread.clone(), on.detail.root.clone());
        button
            .on_press(move |app: &mut Atrium, tx: &mut Tx| match (&thread, &page) {
                (Some(thread), _) => press_thread(app, &whose, root.as_deref(), &of, thread, &open_key, open),
                (None, Some(page)) => drop(open_link(page, tx)),
                _ => {}
            })
            .build()
    } else {
        name
    };

    let mut inside = col().grow(1.0).min_w(0.0).gap(3.0).child(name);
    if let Some(thread) = thread {
        inside = inside.children(from(app, thread));
        let more = thread.comments.len() > 1 || thread.comments.first().is_some_and(|first| js::trim(&first.body) != title);
        inside = inside.children((open && more).then(|| said(app, id, thread)));
    }
    let line = |words: String, font: TextStyle, ink: Color| text(words).font(font).color(ink).wrap().w_full();
    inside = inside.children(verdict.as_ref().and_then(|verdict| verdict.reason.clone()).filter(|reason| !reason.is_empty()).map(|reason| line(reason, sizes::SMALL, c.text_secondary)));
    inside = inside.children(point.choice.as_ref().map(|choice| line((words.chosen)(choice), sizes::LABEL, c.text)));
    if asks && acts && !alone {
        inside = inside.child(choose(app, on, point, false));
    }
    let left = verdict.as_ref().is_some_and(|verdict| verdict.verdict == PointVerdict::Leave);
    if let Some(thread) = thread.as_ref().filter(|_| acts && (open || left) && on.pilot.fix.is_none()) {
        inside = inside.child(reply(app, id, on.detail, thread, verdict.as_ref().and_then(|verdict| verdict.reply.as_deref()).unwrap_or_default()));
    }

    let mut all = row().w_full().py(sizes::SPACE_2).gap(10.0).items_start().role("listitem").hover_group().children(before).child(inside);
    if let Some(check) = check.as_ref().filter(|check| acts && check.run.is_some() && on.pilot.mode == PilotMode::Manual) {
        all = all.child(rerun(app, id, url, &check.name));
    }
    if has_tick && check.is_none() && on.can_fix() {
        let only = text(words.only).font(sizes::SMALL).color(c.text_muted).a11y_hidden();
        let look = row().key(format!("pr-only-{}", point.id)).cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).group_opacity(0.0, 1.0).child(only);
        let press = runs(id, url, PrAction::Fix { items: vec![point.id.clone()] });
        all = all.child(headless::Button::new(look).label(words.only).description(title).disabled(is_busy(app, id, url, "fix")).on_press(press).build());
    }
    all
}

/// Runs a check again: it says so until the check is no longer red.
pub(super) fn rerun(app: &Atrium, id: &str, url: &str, name: &str) -> El {
    let words = &t().git.pr;
    let key = (url.to_owned(), name.to_owned());
    let again = app.pull_request.again.contains(&key);
    let id = id.to_owned();
    let button = Button::new(format!("pr-rerun-{name}"), if again { words.rerunning } else { words.rerun }).tone(Tone::Quiet).small().disabled(again).help(name);
    let press = move |app: &mut Atrium, tx: &mut Tx| {
        app.pull_request.again.insert(key.clone());
        let of = key.clone();
        run(app, &id, &key.0, PrAction::Rerun { check: key.1.clone() }, tx, move |app, ok, _| {
            if !ok {
                app.pull_request.again.remove(&of);
            }
        });
    };
    button.on_press(press).build(&app.look.theme)
}

/// Tells the session what was chosen; once it is known, the point is fixed.
fn chose(app: &mut Atrium, id: &str, url: &str, item: &str, choice: &str, tx: &mut Tx) {
    let choice = js::trim(choice).to_owned();
    if choice.is_empty() {
        return;
    }
    let (whose, of, what) = (id.to_owned(), url.to_owned(), item.to_owned());
    run(app, id, url, PrAction::Choose { item: item.to_owned(), choice }, tx, move |app, ok, tx| {
        if !ok {
            return;
        }
        app.state.git.draft(&choice_key(&of, &what), None);
        // the autopilot goes on by itself
        if read(app, &whose, &of).is_some_and(|on| on.pilot.mode != PilotMode::Auto && on.can_fix()) {
            run(app, &whose, &of, PrAction::Fix { items: vec![what] }, tx, |_, _, _| {});
        }
    });
}

fn choice_key(url: &str, item: &str) -> String {
    format!("choice {url} {item}")
}

/// The answers the session proposes to choose from, or another. `wide`: at the foot of the panel.
pub(super) fn choose(app: &Atrium, on: &On, point: &PrPoint, wide: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.pr;
    let (id, url, item) = (&on.session.id, &on.detail.url, &point.id);
    let busy = is_busy(app, id, url, &format!("choose {item}"));
    let options = point.verdict.as_ref().and_then(|verdict| verdict.options.as_deref());
    let chosen = |choice: String| {
        let (id, url, item) = (id.clone(), url.clone(), item.clone());
        move |app: &mut Atrium, tx: &mut Tx| chose(app, &id, &url, &item, &choice, tx)
    };
    let buttons = options.unwrap_or_default().iter().enumerate().map(|(at, option)| {
        let key = format!("pr-option-{item}-{at}");
        if !wide {
            return Button::new(key, option.clone()).small().disabled(busy).on_press(chosen(option.clone())).build(theme);
        }
        // as long as it is: read whole
        let said = text(option.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING)).color(c.text).align(Align::Start).wrap().wrap_anywhere().w_full().a11y_hidden();
        let look = row().key(key).w_full().min_h(sizes::HEIGHT_LARGE).px(10.0).py(6.0).items_center().radius(sizes::RADIUS_MD).border(1.0, c.line).fill(c.tint_1);
        let look = look.hover_fill(c.tint_2).cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).child(said);
        headless::Button::new(look).label(option.clone()).disabled(busy).on_press(chosen(option.clone())).build()
    });
    let buttons: Vec<El> = buttons.collect();
    let other = format!("other {id} {url} {item}");
    let end = if wide || options.is_none() || is_set(app, &other, false) {
        let draft = choice_key(url, item);
        let sends = {
            let (id, url, item, draft) = (id.clone(), url.clone(), item.clone(), draft.clone());
            move |app: &mut Atrium, tx: &mut Tx| {
                let choice = written(app, &draft, "");
                chose(app, &id, &url, &item, &choice, tx);
            }
        };
        let input = field(app, format!("pr-choice-{item}"), words.choice, &draft, "", CHOICE).placeholder(words.choice).on_submit(sends.clone());
        let send = Button::new(format!("pr-choice-send-{item}"), words.send).small().disabled(busy).on_press(sends);
        inline(input.build(theme), vec![send.build(theme)])
    } else {
        let (panel, field) = (crate::screens::git::panel::panel(id), format!("pr-choice-{item}"));
        let press = move |app: &mut Atrium, tx: &mut Tx| {
            set(app, &other, true);
            tx.focus_when_shown_in(panel.clone(), field.clone(), false);
        };
        Button::new(format!("pr-other-{item}"), words.choice).tone(Tone::Quiet).small().on_press(press).build(theme)
    };
    let all = if wide { col().gap(sizes::SPACE_2) } else { row().flex_wrap().gaps(6.0, 6.0).items_center().mt(6.0) };
    all.w_full().children(buttons).child(end)
}

/// A field and what sends it, on one line.
pub(super) fn inline(field: El, after: Vec<El>) -> El {
    row().w_full().gap(6.0).items_center().child(col().grow(1.0).min_w(0.0).child(field)).children(after)
}

/// The answer to what someone wrote. `ready`: the one the session proposes.
fn reply(app: &Atrium, id: &str, detail: &PrDetail, thread: &PrThread, ready: &str) -> El {
    let theme = &app.look.theme;
    let words = &t().git.pr;
    let draft = reply_key(&detail.url, &thread.id);
    let busy = is_busy(app, id, &detail.url, &format!("reply {}", thread.id));
    let sends = |resolve: bool| {
        let (id, url, thread, draft, ready) = (id.to_owned(), detail.url.clone(), thread.id.clone(), draft.clone(), ready.to_owned());
        move |app: &mut Atrium, tx: &mut Tx| {
            let text = written(app, &draft, &ready);
            // settled without a word it may be, sent it says something
            if !resolve && js::trim(&text).is_empty() {
                return;
            }
            let (kept, said) = (draft.clone(), text.clone());
            run(app, &id, &url, PrAction::Reply { thread: thread.clone(), text, resolve }, tx, move |app, ok, _| {
                if ok {
                    sent(app, &kept, "", &said);
                }
            });
        }
    };
    let input = field(app, format!("pr-reply-{}", thread.id), words.reply, &draft, ready, ANSWER).placeholder(words.reply_placeholder).on_submit(sends(false));
    let nothing = js::trim(&written(app, &draft, ready)).is_empty();
    let send = Button::new(format!("pr-send-{}", thread.id), words.send).small().disabled(busy || nothing).on_press(sends(false));
    let settle = (!thread.path.is_empty()).then(|| icon_button(format!("pr-settle-{}", thread.id), words.settle, icons::check()).small().disabled(busy).on_press(sends(true)));
    inline(input.build(theme), [Some(send), settle].into_iter().flatten().map(|button| button.build(theme)).collect()).mt(6.0)
}

/// A check whose page a press opens.
pub(super) fn check_link(app: &Atrium, name: &str, url: &str) -> El {
    let c = &app.look.theme.colors;
    let words = text(name.to_owned()).font(sizes::BODY).color(c.text_secondary).group_color(c.text).truncate().shrink().min_w(0.0).a11y_hidden();
    let look = row().key(format!("pr-check-{name}")).grow(1.0).min_w(0.0).hover_group().cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).child(words);
    headless::Button::new(look).label(name.to_owned()).on_press(opens(url)).build().role("link")
}
