//! What is quick to know of a session, in a line of its head: its pull requests, the lines it changed, its branch, its
//! plan, its keys and what it left running. With little room, all but the first are folded behind a count.

use atrium_core::help::format::short_count;
use atrium_core::protocol::{ClientMessage, PlanStatus};
use atrium_core::state::desk::PanelView;
use atrium_core::state::list::labels::locale;
use atrium_core::words::t;
use rune::{Color, Cursor, Cx, El, OwnedIcon, Shadow, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::headless;

use super::{Opened, Shown, head, open};
use crate::kit::digits;
use crate::kit::over::Popover;
use crate::screens::conversation::blocks;
use crate::screens::shared::marks::{can, pull_request_pill};
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// In a window this narrow the chips are folded, however few the sessions.
const COMPACT: f32 = 1352.0;
/// What is written on a chip in the font of code.
const CODE: TextStyle = TextStyle::new(11.5, sizes::MEDIUM).mono();
const SMALL_TEXT: TextStyle = TextStyle::new(sizes::TEXT_XS, sizes::MEDIUM);

/// The short facts of a session, in a line.
pub fn chips(app: &Atrium, session: &str, cx: &mut Cx<Atrium>) -> El {
    let key = cx.window_key().map(str::to_owned);
    super::shown(app, session, key.as_deref()).and_then(|shown| line(app, &shown, cx, &mut vec![])).unwrap_or_else(el)
}

/// The line, none when there is nothing to say. What is open under a chip goes in `layer`.
pub(super) fn line(app: &Atrium, shown: &Shown, cx: &mut Cx<Atrium>, layer: &mut Vec<El>) -> Option<El> {
    let compact = shown.several || cx.window_size().0 <= COMPACT;
    let pull_requests = shown.session.pull_requests.as_deref().filter(|all| !all.is_empty());
    let there = present(app, shown);
    // the first of all stays: the pull requests when there are some
    let folds = compact && there.len() + usize::from(pull_requests.is_some()) > 2;
    let kept = if !folds { there.len() } else { usize::from(pull_requests.is_none()) };
    let mut chips: Vec<El> = vec![];
    if let Some(all) = pull_requests {
        let open = shown.opened(app) == Some(Opened::PullRequests);
        chips.extend(pull_requests_pill(shown.id, all, open, &app.look.theme, cx, layer));
    }
    chips.extend(there[..kept].iter().map(|chip| chip.draw(app, shown, false, cx, layer)));
    if folds {
        chips.push(more(app, shown, &there[kept..], cx, layer));
    }
    if chips.is_empty() {
        return None;
    }
    let c = &app.look.theme.colors;
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    let mut line = row().key(format!("chips-{}", shown.id)).h(sizes::HEIGHT_SMALL).padding(2.0).items_center().radius(sizes::RADIUS_SM).fill(c.tint_1).box_shadow(edge).min_w(0.0);
    // nothing between the changes and what is before them while they are shown
    let joined = (shown.view == PanelView::Changes && pull_requests.is_some() && matches!(there[..kept].first(), Some(Chip::Changes))).then_some(1);
    for (at, chip) in chips.into_iter().enumerate() {
        if at > 0 && joined != Some(at) {
            line = line.child(el().w(1.0).h(12.0).mr(-1.0).fill(c.tint_2));
        }
        line = line.child(chip);
    }
    Some(line)
}

impl Shown<'_> {
    fn opened(&self, app: &Atrium) -> Option<Opened> {
        app.session_window.opened(self.id)
    }
}

fn pull_requests_pill(id: &str, all: &[atrium_core::protocol::PullRequestLink], open_: bool, theme: &Theme, cx: &Cx<Atrium>, layer: &mut Vec<El>) -> Option<El> {
    let (toggled, stopped) = (id.to_owned(), id.to_owned());
    let toggle = move |app: &mut Atrium, on: bool, tx: &mut Tx| open(app, &toggled, on.then_some(Opened::PullRequests), tx);
    let stop = move |app: &mut Atrium, url: &str, unlink: bool, tx: &mut Tx| {
        let message = ClientMessage::PullRequest { session_id: stopped.clone(), url: url.to_owned(), watched: false, unlink };
        app.act(tx, |desk| desk.send(&message));
    };
    pull_request_pill(&format!("chip-{id}-pull-requests"), all, open_, theme, cx, layer, toggle, stop)
}

#[derive(Clone, Copy)]
enum Chip {
    Changes,
    Branch,
    Plan,
    Keys,
    Background,
}

/// The chips this session has, the pull requests aside.
fn present(app: &Atrium, shown: &Shown) -> Vec<Chip> {
    let session = shown.session;
    let (_, added, removed) = shown.window.changes;
    [
        (Chip::Changes, added + removed > 0),
        (Chip::Branch, session.worktree.is_some()),
        (Chip::Plan, head::plan(app, shown.id).1 > 0),
        (Chip::Keys, session.secrets.is_some() && can(&app.state.store, "secrets", None)),
        (Chip::Background, session.background.as_ref().is_some_and(|tasks| !tasks.is_empty())),
    ]
    .into_iter()
    .filter_map(|(chip, there)| there.then_some(chip))
    .collect()
}

/// A chip of the line, or a row of the list of those that did not fit (`folded`), before it is pressed.
struct Face {
    key: String,
    /// what it says to who does not see it
    name: String,
    help: String,
    folded: bool,
    lit: bool,
}

impl Face {
    fn build(self, parts: Vec<El>, theme: &Theme, press: impl Fn(&mut Atrium, &mut Tx) + 'static) -> El {
        let c = &theme.colors;
        let mut face = row().key(self.key).gap(6.0).items_center().cursor(Cursor::Pointer).hover_fill(c.tint_2);
        face = if self.folded {
            face.w_full().h(sizes::HEIGHT).px(sizes::SPACE_2).radius(sizes::RADIUS_SM).focus_ring(2.0, -2.0, c.focus)
        } else {
            face.h(20.0).px(7.0).radius(sizes::RADIUS_XS).focus_ring(2.0, 2.0, c.focus)
        };
        if self.lit {
            face = face.fill(c.tint_2);
        }
        headless::Button::new(face.children(parts).help(self.help.clone())).label(self.name).description(self.help).on_press(press).build()
    }
}

impl Chip {
    fn draw(self, app: &Atrium, shown: &Shown, folded: bool, cx: &mut Cx<Atrium>, layer: &mut Vec<El>) -> El {
        let (id, session, theme) = (shown.id, shown.session, &app.look.theme);
        let c = &theme.colors;
        let words = &t().session.detail;
        let owned = id.to_owned();
        let face = |name: &str, said: String, help: String, lit: bool| Face { key: format!("chip-{id}-{name}"), name: said, help, folded, lit };
        let lead = |icon: El| icons::sized(icon, sizes::ICON_SM).color(c.text_muted);
        let label = |words: &str| text(words.to_owned()).font(SMALL_TEXT).color(c.text_secondary);
        match self {
            Self::Changes => {
                let (_, added, removed) = shown.window.changes;
                let counted = (t().session.changes.line_counts)(added as f64, removed as f64);
                let on = shown.view == PanelView::Changes;
                let mut parts = vec![];
                if folded {
                    parts.extend([lead(icons::diff()), label(t().focus.tabs.changes), row().grow(1.0)]);
                }
                parts.push(line_counts(added, removed, theme));
                let said = format!("{} {counted}", t().focus.tabs.changes);
                let help = format!("{counted}. {}", words.changes_title);
                face("changes", said, help, false).build(parts, theme, move |app, tx| {
                    super::show(app, &owned, if on { PanelView::Thread } else { PanelView::Changes }, tx);
                    if on && app.session_window.window(&owned).is_some_and(|window| window.width >= super::ROOMY) {
                        super::close_panel(app, &owned, false, tx);
                    }
                    open(app, &owned, None, tx);
                })
            }
            Self::Branch => {
                let Some(worktree) = &session.worktree else { return el() };
                let help = (t().branches.pill)(&worktree.branch, &worktree.base);
                let name = text(worktree.branch.clone()).key("branch").font(CODE).color(c.text_secondary).truncate().shrink().min_w(0.0).max_w(126.0);
                let (home, machine) = (if worktree.home.is_empty() { session.cwd.clone() } else { worktree.home.clone() }, session.machine.clone());
                let chip = face("branch", worktree.branch.clone(), help, false).build(vec![lead(icons::branch()), name], theme, move |app, tx| {
                    open(app, &owned, None, tx);
                    app.act(tx, |desk| desk.open_branches(Some(&home), machine.as_deref()));
                });
                if folded { chip } else { chip.shrink().min_w(28.0) }
            }
            Self::Plan => plan(app, shown, folded, layer),
            Self::Keys => {
                let count = session.secrets.as_ref().map_or(0, Vec::len);
                let mut parts = vec![lead(icons::key())];
                if folded {
                    parts.extend([label(words.keys), row().grow(1.0)]);
                }
                parts.push(digits(label(&count.to_string())));
                face("keys", (words.keys_held)(count as f64), words.keys_title.to_owned(), false).build(parts, theme, move |app, tx| {
                    open(app, &owned, None, tx);
                    app.act(tx, |desk| desk.open_secrets(Some(&owned), ""));
                })
            }
            Self::Background => blocks::tasks(app, id, cx),
        }
    }
}

/// "+1.4k −5", as Claude Code counts lines, cut to a chip.
fn line_counts(added: u64, removed: u64, theme: &Theme) -> El {
    let c = &theme.colors;
    let count = |sign: &str, count: u64, ink: Color| text(format!("{sign}{}", short_count(locale(), count))).font(CODE).color(ink);
    row().gap(7.0).a11y_hidden().child(count("+", added, c.reply)).child(count("−", removed, c.error))
}

fn ring(part: Option<(usize, usize)>) -> El {
    let dash = part.map_or_else(String::new, |(done, all)| format!(" stroke-linecap=\"round\" pathLength=\"{all}\" stroke-dasharray=\"{done} {all}\""));
    let circle = format!("<circle cx=\"7\" cy=\"7\" r=\"5\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" transform=\"rotate(-90 7 7)\"{dash} />");
    icon(OwnedIcon::from_parts("plan-ring", 14.0, circle), sizes::ICON_SM).absolute(0.0, 0.0)
}

/// How far the plan is, and its steps once pressed.
fn plan(app: &Atrium, shown: &Shown, folded: bool, layer: &mut Vec<El>) -> El {
    let (id, theme) = (shown.id, &app.look.theme);
    let c = &theme.colors;
    let (done, all) = head::plan(app, id);
    let said = (t().session.detail.plan)(done as f64, all as f64);
    let on = if folded { shown.opened(app) == Some(Opened::More { plan: true }) } else { shown.opened(app) == Some(Opened::Plan) };
    let mut wheel = el().size(sizes::ICON_SM, sizes::ICON_SM).a11y_hidden().child(ring(None).color(c.tint_3));
    if done > 0 {
        wheel = wheel.child(ring(Some((done, all))).color(c.text_secondary));
    }
    let count = digits(text(format!("{done}/{all}")).font(SMALL_TEXT).color(if on { c.text } else { c.text_secondary }));
    let pressed = id.to_owned();
    let next = match (folded, on) {
        (true, _) => Some(Opened::More { plan: !on }),
        (false, true) => None,
        (false, false) => Some(Opened::Plan),
    };
    let face = Face { key: format!("chip-{id}-plan"), name: said.clone(), help: said.clone(), folded, lit: on };
    let chip = face.build(vec![wheel, count], theme, move |app, tx| open(app, &pressed, next, tx)).expanded(on);
    let steps = || {
        let steps = app.state.thread.plan(id).iter().map(|step| {
            let words = text(step.text.clone()).font(sizes::BODY).wrap().shrink().min_w(0.0);
            let words = match step.status {
                PlanStatus::Completed => words.color(c.text_muted).strike(0, step.text.len(), None),
                PlanStatus::InProgress => words.color(c.text).font(sizes::STRONG),
                _ => words.color(c.text),
            };
            row().w_full().gap(10.0).role("listitem").label(step.text.clone()).child(text("•").font(sizes::BODY).color(c.text_muted).a11y_hidden()).child(words)
        });
        col().role("list").label(said.clone()).px(sizes::SPACE_3).py(10.0).children(steps)
    };
    if folded {
        // under its row, in the list that is open
        return col().w_full().child(chip).children(on.then(steps));
    }
    let closed = id.to_owned();
    let steps = || steps().max_w(352.0);
    Popover::new(&format!("plan-{id}"), &said, chip, on)
        .from_left()
        .padding(0.0)
        .on_close(move |app: &mut Atrium, tx| open(app, &closed, None, tx))
        .content(steps)
        .build(theme, layer)
}

/// The chips there is no room for, behind how many they are.
fn more(app: &Atrium, shown: &Shown, rest: &[Chip], cx: &mut Cx<Atrium>, layer: &mut Vec<El>) -> El {
    let (id, theme) = (shown.id, &app.look.theme);
    let c = &theme.colors;
    let on = matches!(shown.opened(app), Some(Opened::More { .. }));
    let words = (t().focus.more)(rest.len() as f64);
    let (pressed, closed) = (id.to_owned(), id.to_owned());
    let face = Face { key: format!("chip-{id}-more"), name: words.clone(), help: t().focus.more_title.to_owned(), folded: false, lit: on };
    let count = digits(text(words).font(SMALL_TEXT).color(c.text_muted));
    let chip = face.build(vec![count], theme, move |app, tx| open(app, &pressed, (!on).then_some(Opened::More { plan: false }), tx));
    // drawn before the panel takes them: a chip needs the frame's context
    let rows: Vec<El> = if on { rest.iter().map(|chip| chip.draw(app, shown, true, cx, layer)).collect() } else { vec![] };
    Popover::new(&format!("more-chips-{id}"), t().focus.more_title, chip, on)
        .on_close(move |app: &mut Atrium, tx| open(app, &closed, None, tx))
        .content(move || col().w(200.0).children(rows))
        .build(theme, layer)
}
