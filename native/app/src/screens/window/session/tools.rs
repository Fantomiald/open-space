//! The buttons of a head (`src/command/SessionHead.tsx`): its agents, Git with its counts, and the list of the other
//! tools.

use rune::{Color, Cursor, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::Session;
use snowkite_core::state::State;
use snowkite_core::state::desk::PanelView;
use snowkite_core::state::thread::feed::{Subagent, SubagentStatus};
use snowkite_core::words::t;

use super::head::large;
use super::tabs::{self, Tool, Tools};
use super::{Opened, Shown, find, open};
use crate::icons::marks::MarkSize;
use crate::kit::buttons::icon_button;
use crate::kit::digits;
use crate::kit::over::Popover;
use crate::screens::shared::marks::{can, session_face};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// How wide a list is, its padding, and the most of its height.
const LIST: (f32, f32, f32) = (272.0, 6.0, 384.0);

/// How the buttons of a head are drawn: narrower in a narrow one, where Git keeps its icon only once it is less high, on
/// a line under the name.
#[derive(Clone, Copy, Default)]
pub(super) struct Looks {
    pub tight: bool,
    pub under: bool,
}

fn head_button(key: String, on: bool, looks: Looks, theme: &Theme) -> El {
    let c = &theme.colors;
    let (gap, padding) = if looks.tight { (4.0, 5.0) } else { (6.0, 8.0) };
    let body = row().key(key).h(sizes::HEIGHT).px(padding).gap(gap).items_center().radius(sizes::RADIUS_SM);
    let body = body.hover_group().hover_fill(c.tint_2).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
    if on { body.fill(c.tint_2) } else { body }
}

/// The icon before the words of a button of the head.
fn mark(icon: El, on: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    icons::sized(icon, 15.0).color(if on { c.text } else { c.text_muted }).group_color(c.text)
}

/// A line of a list: what it is, and what goes on there, `tone` being the colour of its dot and of its words.
struct Line {
    key: String,
    icon: El,
    label: String,
    detail: String,
    tone: Option<(Color, Color)>,
}

impl Line {
    fn build(self, theme: &Theme, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
        let c = &theme.colors;
        let said = if self.detail.is_empty() { self.label.clone() } else { format!("{}, {}", self.label, self.detail) };
        let name = text(self.label.clone()).key("label").font(sizes::SMALL).color(c.text).truncate().grow(1.0).shrink().min_w(0.0);
        let mut body = row().key(self.key).w_full().h(32.0).px(sizes::SPACE_2).gap(10.0).items_center().radius(sizes::RADIUS_SM);
        body = body.hover_fill(c.tint_2).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus).child(self.icon).child(name);
        if !self.detail.is_empty() {
            let (dot, ink) = self.tone.map_or((None, c.text_muted), |(dot, ink)| (Some(dot), ink));
            let words = digits(text(self.detail).font(TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR))).color(ink).truncate().shrink().min_w(0.0);
            let dot = dot.map(|dot| el().size(6.0, 6.0).radius(3.0).fill(dot));
            body = body.child(row().max_w(144.0).min_w(0.0).gap(6.0).items_center().children(dot).child(words));
        }
        let body = body.help_when_descendant_truncated("label", self.label, None);
        headless::Button::new(body).label(said).on_press(press).build()
    }
}

/// A button of the head, and in `layer` the list it opens.
fn with_list(app: &Snowkite, id: &str, what: Opened, title: &str, button: El, lines: impl FnOnce() -> Vec<El>, layer: &mut Vec<El>) -> El {
    let on = app.session_window.opened(id) == Some(what);
    let key = if what == Opened::Agents { format!("agents-{id}") } else { format!("tools-{id}") };
    let closed = id.to_owned();
    let (width, padding, height) = LIST;
    Popover::new(&key, title, button, on)
        .padding(0.0)
        .on_close(move |app: &mut Snowkite, tx| open(app, &closed, None, tx))
        .content(move || col().w(width).max_h(height).padding(padding).scroll(ScrollSpec::default()).children(lines()))
        .build(&app.look.theme, layer)
}

fn face(key: &str, agent: &Subagent, theme: &Theme) -> El {
    session_face(key, &agent.name, &[&agent.task], MarkSize::Xs, false, None, theme).a11y_hidden()
}

/// The sub-agents, with how many are at work, or how many there are once none is. The one picked has its thread in the
/// place of the conversation. None without any.
pub(super) fn agents(app: &Snowkite, shown: &Shown, looks: Looks, layer: &mut Vec<El>) -> Option<El> {
    if shown.agents.is_empty() {
        return None;
    }
    let (id, theme) = (shown.id, &app.look.theme);
    let (c, words) = (&theme.colors, &t().session.feed);
    let working = shown.working_agents();
    let all = shown.agents.len();
    let on = app.session_window.opened(id) == Some(Opened::Agents);
    let count = text((if working > 0 { working } else { all }).to_string()).font(sizes::LABEL).color(if on { c.text } else { c.text_secondary }).group_color(c.text);
    let title = (words.agents_title)(working as f64, all as f64);
    let body = head_button(format!("agents-{id}"), on, looks, theme).child(mark(icons::agent(), on, theme)).child(digits(count)).help(title.clone());
    let pressed = id.to_owned();
    let button = headless::Button::new(body).label(title).on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &pressed, (!on).then_some(Opened::Agents), tx));
    let lines = || {
        shown
            .agents
            .iter()
            .map(|agent| {
                let status = &words.subagent_status;
                let (detail, tone) = match agent.status {
                    SubagentStatus::Working => (status.working, Some((c.working, c.text_muted))),
                    SubagentStatus::Done => (status.done, None),
                    SubagentStatus::Failed => (status.failed, None),
                };
                let label = if agent.task.is_empty() { &agent.name } else { &agent.task };
                let key = format!("agents-{id}-row-{}", agent.agent_id);
                let line = Line { icon: face(&format!("{key}-face"), agent, theme), key, label: label.clone(), detail: detail.to_owned(), tone };
                let (session, chosen, split) = (id.to_owned(), agent.agent_id.clone(), shown.split());
                line.build(theme, move |app, tx| {
                    if let Some(window) = app.session_window.window(&session) {
                        window.agent = Some(chosen.clone());
                    }
                    // beside, the tool stays where it is
                    if !split {
                        tabs::close_panel(app, &session, tx);
                    }
                    open(app, &session, None, tx);
                })
            })
            .collect()
    };
    Some(with_list(app, id, Opened::Agents, words.agents_list, button.build(), lines, layer))
}

/// How many files the session changed, and the lines added and removed: in its repositories once they are known.
pub(super) fn changed(app: &Snowkite, id: &str) -> (usize, u64, u64) {
    let Some(state) = app.state.git.state(id) else {
        return app.session_window.changes.get(id).copied().unwrap_or_default();
    };
    let mine = state.repos.iter().flat_map(|repo| &repo.files).filter(|file| file.mine);
    mine.fold((0, 0, 0), |(files, added, removed), file| (files + 1, added + file.added, removed + file.removed))
}

/// Git, with the lines the session changed: it opens the panel, or closes it. None without any change.
pub(super) fn git(app: &Snowkite, id: &str, looks: Looks) -> Option<El> {
    let (files, added, removed) = changed(app, id);
    if files == 0 {
        return None;
    }
    let theme = &app.look.theme;
    let (c, words) = (&theme.colors, &t().focus);
    let on = app.state.desk.ui().panel(id) == PanelView::Changes;
    let said = if on { words.git_close.to_owned() } else { (words.git_open)(files as f64, added as f64, removed as f64) };
    let count = |sign: &str, count: u64, ink: Color| digits(text(format!("{sign}{count}")).font(sizes::LABEL).color(ink)).a11y_hidden();
    let mut body = head_button(format!("head-git-{id}"), on, looks, theme);
    if !looks.tight || looks.under {
        body = body.child(mark(icons::branch(), on, theme));
    }
    if looks.under {
        body = body.h(sizes::HEIGHT_SMALL);
    }
    let body = body.child(count("+", added, c.reply)).child(count("−", removed, c.error)).help(said.clone());
    let owned = id.to_owned();
    let press = move |app: &mut Snowkite, tx: &mut Tx| if on { tabs::close_panel(app, &owned, tx) } else { tabs::open(app, &owned, PanelView::Changes, None, tx) };
    Some(headless::Button::new(body).label(said).expanded(on).on_press(press).build())
}

/// The project's commands may be run from here: the session's computer has a terminal, and lets this one ask.
fn runs(app: &Snowkite, session: &Session) -> bool {
    let (store, machine) = (&app.state.store, session.machine.as_deref());
    (machine.is_some() || app.state.workspace.tabs.available()) && can(store, "projectCommands", machine)
}

/// The other tools, in a list, with a point on the button while one is at work or asks for something, or once a page came
/// that was not seen.
pub(super) fn list(app: &Snowkite, id: &str, layer: &mut Vec<El>) -> El {
    let Some(session) = find(app, id) else { return el() };
    let theme = &app.look.theme;
    let (c, words) = (&theme.colors, &t().focus);
    let all = Tools::of(app, session).all;
    let on = app.session_window.opened(id) == Some(Opened::Tools);
    // the session's own browser speaks for all of them
    let own = |tool: &&Tool| tool.lane.is_none_or(|lane| lane == 0);
    let asking = all.iter().find(|tool| tool.asks);
    let acting = all.iter().filter(own).find(|tool| tool.live);
    let news = asking.map(|tool| format!("{}, {}", tool.label, words.agent_asks)).or_else(|| acting.map(|tool| format!("{}, {}", tool.label, words.agent_here)));
    let fresh = app.session_window.windows.get(id).is_some_and(|window| window.fresh);
    let mut icon = large(icons::overview(), theme);
    if news.is_some() || fresh {
        let ink = if asking.is_some() { c.permission } else { c.working };
        icon = icon.child(el().key(format!("tools-{id}-dot")).size(6.0, 6.0).radius(3.0).fill(ink).absolute(12.0, -2.0));
    }
    let name = news.map_or_else(|| words.tools.to_owned(), |news| format!("{}: {news}", words.tools));
    let pressed = id.to_owned();
    let button = icon_button(format!("tools-{id}"), name, icon).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        if let Some(window) = app.session_window.window(&pressed) {
            window.fresh = false;
        }
        if !on && find(app, &pressed).is_some_and(|session| runs(app, session)) {
            let (_, effects) = app.state.edit(|State { workspace, store, .. }, effects| workspace.tabs.ask_commands(&pressed, store, effects));
            app.apply(effects, tx);
        }
        open(app, &pressed, (!on).then_some(Opened::Tools), tx);
    });
    let button = if on { button.build(theme).fill(c.tint_2) } else { button.build(theme) };
    let has_git = changed(app, id).0 > 0;
    let lines = || {
        let line = |tool: Tool| {
            let page = tool.lane.and_then(|lane| tabs::address(app, id, lane));
            if tool.view == PanelView::Changes && has_git || tool.lane.is_some_and(|lane| lane > 0) && !tool.live && page.is_none() {
                return None;
            }
            let (detail, tone) = if tool.asks {
                (words.card_asks.to_owned(), Some((c.permission, c.permission)))
            } else if tool.live {
                (words.card_acts.to_owned(), Some((c.working, c.text_muted)))
            } else if tool.lane.is_some() {
                (page.unwrap_or_default(), None)
            } else {
                (if tool.count > 0 { tool.count.to_string() } else { String::new() }, None)
            };
            let icon = icons::sized(tool.icon, sizes::ICON_SM).color(c.text_muted);
            let line = Line { key: format!("tools-{id}-row-{}", tool.key), icon, label: tool.label, detail, tone };
            let (session, view, lane) = (id.to_owned(), tool.view, tool.lane);
            Some(line.build(theme, move |app, tx| {
                open(app, &session, None, tx);
                tabs::open(app, &session, view.clone(), lane, tx);
            }))
        };
        let mut lines: Vec<El> = all.into_iter().filter_map(line).collect();
        let offered = if runs(app, session) { app.state.workspace.tabs.commands(id) } else { &[] };
        if !offered.is_empty() {
            lines.push(el().w_full().h(1.0).my(6.0).shrink_by(0.0).fill(c.tint_2));
            lines.push(text(words.run).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.text_muted).px(sizes::SPACE_2).py(4.0).shrink_by(0.0));
        }
        lines.extend(offered.iter().map(|command| {
            let runs = app.state.workspace.tabs.runs(id, &command.name);
            let (detail, tone) = if runs { (words.runs.to_owned(), Some((c.working, c.text_muted))) } else { (command.command.clone(), None) };
            let icon = icons::sized(icons::play(), sizes::ICON_SM).color(c.text_muted);
            let line = Line { key: format!("tools-{id}-run-{}", command.name), icon, label: command.name.clone(), detail, tone };
            let (session, command) = (id.to_owned(), command.clone());
            line.build(theme, move |app, tx| {
                open(app, &session, None, tx);
                let (_, effects) = app.state.edit(|State { workspace, store, .. }, effects| workspace.tabs.run_command(&session, &command, store, effects));
                app.apply(effects, tx);
            })
        }));
        lines
    };
    with_list(app, id, Opened::Tools, words.tools, button, lines, layer)
}
