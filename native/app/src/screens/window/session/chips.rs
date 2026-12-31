//! What is quick to know of a session, in a line of its head: its pull requests, its branch, its keys and what it left
//! running. With little room, all but the first are folded behind a count.

use rune::{Cursor, Cx, El, Shadow, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::ClientMessage;
use snowkite_core::state::workspace::tabs::servers_of;
use snowkite_core::words::t;

use super::{Opened, Shown, open};
use crate::desktop::files::open_link;
use crate::kit::digits;
use crate::kit::over::Popover;
use crate::screens::conversation::blocks;
use crate::screens::shared::marks::{can, pull_request_pill};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// In a window this narrow the chips are folded, however few the sessions.
const COMPACT: f32 = 1352.0;
/// What is written on a chip in the font of code.
const CODE: TextStyle = TextStyle::new(11.5, sizes::MEDIUM).mono();
const SMALL_TEXT: TextStyle = TextStyle::new(sizes::TEXT_XS, sizes::MEDIUM);

/// The short facts of a session, in a line.
pub fn chips(app: &Snowkite, session: &str, cx: &mut Cx<Snowkite>) -> El {
    let key = cx.window_key().map(str::to_owned);
    super::shown(app, session, key.as_deref()).and_then(|shown| line(app, &shown, cx, &mut vec![])).unwrap_or_else(el)
}

/// There is something to say in the line.
pub(super) fn any(app: &Snowkite, shown: &Shown) -> bool {
    shown.session.pull_requests.as_ref().is_some_and(|all| !all.is_empty()) || !present(app, shown).is_empty()
}

/// The line, none when there is nothing to say. What is open under a chip goes in `layer`.
pub(super) fn line(app: &Snowkite, shown: &Shown, cx: &mut Cx<Snowkite>, layer: &mut Vec<El>) -> Option<El> {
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
    chips.extend(there[..kept].iter().map(|chip| chip.draw(app, shown, false, cx)));
    if folds {
        chips.push(more(app, shown, &there[kept..], cx, layer));
    }
    if chips.is_empty() {
        return None;
    }
    let c = &app.look.theme.colors;
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    let mut line = row().key(format!("chips-{}", shown.id)).h(sizes::HEIGHT_SMALL).padding(2.0).items_center().radius(sizes::RADIUS_SM).fill(c.tint_1).box_shadow(edge).min_w(0.0);
    for (at, chip) in chips.into_iter().enumerate() {
        if at > 0 {
            line = line.child(el().w(1.0).h(12.0).mr(-1.0).fill(c.tint_2));
        }
        line = line.child(chip);
    }
    Some(line)
}

impl Shown<'_> {
    fn opened(&self, app: &Snowkite) -> Option<Opened> {
        app.session_window.opened(self.id)
    }
}

fn pull_requests_pill(id: &str, all: &[snowkite_core::protocol::PullRequestLink], open_: bool, theme: &Theme, cx: &Cx<Snowkite>, layer: &mut Vec<El>) -> Option<El> {
    let (toggled, stopped) = (id.to_owned(), id.to_owned());
    let toggle = move |app: &mut Snowkite, on: bool, tx: &mut Tx| open(app, &toggled, on.then_some(Opened::PullRequests), tx);
    let stop = move |app: &mut Snowkite, url: &str, unlink: bool, tx: &mut Tx| {
        let message = ClientMessage::PullRequest { session_id: stopped.clone(), url: url.to_owned(), watched: false, unlink };
        app.act(tx, |desk| desk.send(&message));
    };
    pull_request_pill(&format!("chip-{id}-pull-requests"), all, open_, theme, cx, layer, toggle, stop)
}

#[derive(Clone, Copy)]
enum Chip {
    Ticket,
    Branch,
    Keys,
    Servers,
    Background,
}

/// The chips this session has, the pull requests aside.
fn present(app: &Snowkite, shown: &Shown) -> Vec<Chip> {
    let session = shown.session;
    [
        (Chip::Ticket, session.ticket.is_some()),
        (Chip::Branch, session.worktree.is_some()),
        (Chip::Keys, session.secrets.is_some() && can(&app.state.store, "secrets", None)),
        (Chip::Servers, servers_of(app.state.workspace.tabs.servers(), shown.id).next().is_some()),
        (Chip::Background, blocks::has_tasks(app, shown.id)),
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
    fn build(self, parts: Vec<El>, theme: &Theme, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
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
    fn draw(self, app: &Snowkite, shown: &Shown, folded: bool, cx: &mut Cx<Snowkite>) -> El {
        let (id, session, theme) = (shown.id, shown.session, &app.look.theme);
        let c = &theme.colors;
        let words = &t().session.detail;
        let owned = id.to_owned();
        let face = |name: &str, said: String, help: String| Face { key: format!("chip-{id}-{name}"), name: said, help, folded, lit: false };
        let lead = |icon: El| icons::sized(icon, sizes::ICON_SM).color(c.text_muted);
        let label = |words: &str| text(words.to_owned()).font(SMALL_TEXT).color(c.text_secondary);
        match self {
            Self::Ticket => {
                let Some(ticket) = &session.ticket else { return el() };
                let help = (t().session.pull_requests.ticket)(&ticket.key, &ticket.title);
                let url = ticket.url.clone();
                let parts = vec![lead(icons::ticket()), label(&ticket.key)];
                face("ticket", ticket.key.clone(), help).build(parts, theme, move |_: &mut Snowkite, tx: &mut Tx| {
                    open_link(&url, tx);
                })
            }
            Self::Branch => {
                let Some(worktree) = &session.worktree else { return el() };
                let is_setting_up = worktree.setting_up == Some(true);
                let help = if is_setting_up { (t().branches.setting_up)(&worktree.branch) } else { (t().branches.pill)(&worktree.branch, &worktree.base) };
                let icon = if is_setting_up { icons::starting() } else { icons::branch() };
                let name = text(worktree.branch.clone()).key("branch").font(CODE).color(c.text_secondary).truncate().shrink().min_w(0.0).max_w(126.0);
                let (home, machine) = (if worktree.home.is_empty() { session.cwd.clone() } else { worktree.home.clone() }, session.machine.clone());
                let chip = face("branch", worktree.branch.clone(), help).build(vec![lead(icon), name], theme, move |app, tx| {
                    open(app, &owned, None, tx);
                    app.act(tx, |desk| desk.open_branches(Some(&home), machine.as_deref()));
                });
                if folded { chip } else { chip.shrink().min_w(28.0) }
            }
            Self::Keys => {
                let count = session.secrets.as_ref().map_or(0, Vec::len);
                let mut parts = vec![lead(icons::key())];
                if folded {
                    parts.extend([label(words.keys), row().grow(1.0)]);
                }
                parts.push(digits(label(&count.to_string())));
                face("keys", (words.keys_held)(count as f64), words.keys_title.to_owned()).build(parts, theme, move |app, tx| {
                    open(app, &owned, None, tx);
                    app.act(tx, |desk| desk.open_secrets(Some(&owned), ""));
                })
            }
            Self::Servers => blocks::servers(app, id),
            Self::Background => blocks::tasks(app, id, cx),
        }
    }
}

/// The chips there is no room for, behind how many they are.
fn more(app: &Snowkite, shown: &Shown, rest: &[Chip], cx: &mut Cx<Snowkite>, layer: &mut Vec<El>) -> El {
    let (id, theme) = (shown.id, &app.look.theme);
    let c = &theme.colors;
    let on = shown.opened(app) == Some(Opened::More);
    let words = (t().focus.more)(rest.len() as f64);
    let (pressed, closed) = (id.to_owned(), id.to_owned());
    let face = Face { key: format!("chip-{id}-more"), name: words.clone(), help: t().focus.more_title.to_owned(), folded: false, lit: on };
    let count = digits(text(words).font(SMALL_TEXT).color(c.text_muted));
    let chip = face.build(vec![count], theme, move |app, tx| open(app, &pressed, (!on).then_some(Opened::More), tx));
    // drawn before the panel takes them: a chip needs the frame's context
    let rows: Vec<El> = if on { rest.iter().map(|chip| chip.draw(app, shown, true, cx)).collect() } else { vec![] };
    Popover::new(&format!("more-chips-{id}"), t().focus.more_title, chip, on)
        .on_close(move |app: &mut Snowkite, tx| open(app, &closed, None, tx))
        .content(move || col().w(200.0).children(rows))
        .build(theme, layer)
}
