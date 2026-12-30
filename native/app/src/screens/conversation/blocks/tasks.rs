//! The commands a session left running in the background: how many, and the list to stop one of them from
//! (`src/command/BackgroundTasks.tsx`).

use std::collections::HashSet;

use rune::{Color, Cursor, Cx, El, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{BackgroundTask, ClientMessage};
use snowkite_core::state::list::labels::background_label;
use snowkite_core::state::workspace::tabs::tasks_beside;
use snowkite_core::words::t;

use super::session;
use crate::kit::over::{Popover, over};
use crate::kit::{Button, digits};
use crate::theme::sizes;
use crate::{Snowkite, icons};

const WIDTH: f32 = 512.0;

/// The list that is open: there is one at a time.
pub(super) struct Open {
    window: Option<String>,
    session: String,
    /// asked to stop, and still there
    pub stopping: HashSet<String>,
}

pub(super) fn running(app: &Snowkite, id: &str) -> Option<Vec<BackgroundTask>> {
    let tasks = tasks_beside(session(app, id)?.background.as_deref()?, app.state.workspace.tabs.servers(), id);
    (!tasks.is_empty()).then(|| tasks.into_iter().cloned().collect())
}

/// The list closes with the last of its tasks, or with the window of its session.
pub(super) fn follow(app: &mut Snowkite) {
    if let Some(open) = &app.blocks.tasks
        && (running(app, &open.session).is_none() || !app.state.desk.held().contains(&open.session))
    {
        app.blocks.tasks = None;
    }
}

fn close(app: &mut Snowkite, _: &mut Tx) {
    app.blocks.tasks = None;
}

fn stop(app: &mut Snowkite, id: &str, task: &str, tx: &mut Tx) {
    let message = ClientMessage::StopTask { session_id: id.to_owned(), task_id: task.to_owned() };
    if app.act(tx, |desk| desk.send(&message))
        && let Some(open) = &mut app.blocks.tasks
    {
        open.stopping.insert(task.to_owned());
    }
}

/// The button and, over the window, the list: the first is drawn with the session, the second by the overlay.
fn popover(app: &Snowkite, id: &str, button: El, open: Option<&Open>, layer: &mut Vec<El>) -> El {
    let content = || open.zip(running(app, id)).map_or_else(el, |(open, tasks)| list(app, id, &tasks, open));
    Popover::new(&format!("tasks-{id}"), t().session.background.list_label, button, open.is_some()).on_close(close).content(content).build(&app.look.theme, layer)
}

pub(super) fn view(app: &Snowkite, id: &str) -> Option<El> {
    let tasks = running(app, id)?;
    let open = app.blocks.tasks.as_ref().filter(|open| open.session == id);
    let c = &app.look.theme.colors;
    let shown = open.is_some();
    let visual = row()
        .key(format!("tasks-{id}"))
        .h(20.0)
        .px(7.0)
        .gap(6.0)
        .items_center()
        .radius(sizes::RADIUS_XS)
        .fill(if shown { c.tint_2 } else { Color::TRANSPARENT })
        .hover_fill(c.tint_2)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focus_ring(2.0, 2.0, c.focus)
        .help(t().session.background.title)
        .child(icons::sized(icons::terminal(), sizes::ICON_SM).color(c.text_muted))
        .child(digits(text(tasks.len().to_string()).font(sizes::LABEL).color(if shown { c.text } else { c.text_secondary }).group_color(c.text)).a11y_hidden());
    let session = id.to_owned();
    let press = move |app: &mut Snowkite, tx: &mut Tx| {
        let open = app.blocks.tasks.take().is_some_and(|open| open.session == session);
        if !open {
            app.blocks.tasks = Some(Open { window: tx.window_key().map(str::to_owned), session: session.clone(), stopping: HashSet::new() });
        }
    };
    let button = headless::Button::new(visual).label(background_label(&tasks)).on_press(press).build();
    Some(popover(app, id, button, open, &mut vec![]))
}

pub(super) fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let open = app.blocks.tasks.as_ref().filter(|open| open.window.as_deref() == cx.window_key())?;
    let mut layer = vec![];
    popover(app, &open.session, el(), Some(open), &mut layer);
    Some(over(el(), layer).absolute(0.0, 0.0).w_full().h_full())
}

fn list(app: &Snowkite, id: &str, tasks: &[BackgroundTask], open: &Open) -> El {
    let words = &t().session.background;
    let theme = &app.look.theme;
    let mono = sizes::SMALL.mono();
    let rows = tasks.iter().map(|task| {
        let kind = task.kind.as_ref().map_or("other", |kind| kind.as_str());
        let kind = words.kinds.get(kind).or_else(|| words.kinds.get("other")).unwrap_or_default();
        let (session, asked) = (id.to_owned(), task.id.clone());
        let stop = Button::new(format!("tasks-{id}-stop-{}", task.id), words.stop)
            .small()
            .disabled(open.stopping.contains(&task.id))
            .help((words.stop_title)(&task.description))
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| stop(app, &session, &asked, tx));
        row()
            .key(format!("tasks-{id}-{}", task.id))
            .role("listitem")
            .w_full()
            .h(sizes::CONTROL)
            .px(sizes::SPACE_2)
            .gap(sizes::SPACE_2)
            .items_center()
            .child(text(kind).font(mono).color(theme.colors.text_muted))
            .child(text(task.description.clone()).font(mono).color(theme.colors.text_muted).truncate().grow(1.0).min_w(0.0).help(task.description.clone()))
            .child(row().child(stop.build(theme)))
    });
    col().key(format!("tasks-{id}-list")).role("list").label(words.list_label).w(WIDTH - 10.0).gap(sizes::SPACE_1).children(rows)
}
