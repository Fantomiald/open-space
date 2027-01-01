//! The queue of merges (src/command/MergeQueue.tsx): where a session stands in it, its entry in the session's menu, and
//! the dialog that asks for the project's check command before a first place is taken.

use rune::{Cx, El, TextEdit, TextStyle, Tx, col, el, row, text};
use snowkite_core::protocol::{BranchAction, ClientMessage, Preferences, Session};
use snowkite_core::rules::app_preferences::MAX_SCRIPT;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::State;
use snowkite_core::state::list::worktrees::{can_queue, queue_of, queue_stage};
use snowkite_core::words::t;

use super::{card, home, reach, session};
use crate::kit::{Button, Dialog, Field, Tone, fields};
use crate::screens::menus::Item;
use crate::screens::shared::marks::{can, can_set};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// How long the command just saved has to come back with the session's branch before the dialog says it did not.
const SEEN: f64 = 8.0;

enum Step {
    Typing,
    /// sent on the connection `reach`; `due` is set at the next frame
    Saving {
        due: Option<f64>,
        reach: Option<u64>,
    },
    Late,
}

/// The session whose project is asked for its check command.
pub(super) struct Asking {
    session: String,
    window: Option<String>,
    command: TextEdit,
    step: Step,
}

/// What the queue says of a session: the stage, or why it was sent back.
fn stage_words(session: &Session) -> &'static str {
    let words = &t().branches.card.queue;
    let Some(stage) = queue_stage(session) else { return "" };
    let why = session.worktree.as_ref().and_then(|worktree| worktree.merge.as_ref()?.why.as_ref());
    let sent_back = why.filter(|_| stage == "fixing").and_then(|why| words.fixing.get(why.as_str()));
    sent_back.or_else(|| words.stages.get(stage)).unwrap_or_default()
}

/// What the card of a queued session says: its title, what is being done, its place and everyone in the queue.
pub(super) fn card(app: &Snowkite, of: &Session, base: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().branches.card.queue;
    let queue = queue_of(app.state.sessions(), of);
    let idle = matches!(queue_stage(of), Some("waiting" | "working"));
    let icon = if idle { icons::timer() } else { icons::starting() };
    let place = queue.iter().find(|(each, _)| each.id == of.id).map_or(1, |(_, place)| *place);
    let stage = text(stage_words(of)).font(sizes::STRONG).color(c.text).wrap().shrink().min_w(0.0);
    let place = (queue.len() > 1).then(|| text((words.place)(place as f64, queue.len() as f64)).font(sizes::SMALL).color(c.text_muted));
    let facts = row().w_full().flex_wrap().items_baseline().gaps(4.0, 12.0).child(stage).children(place);
    let small = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR);
    let list = (queue.len() > 1).then(|| {
        let rows = queue.iter().map(|(each, place)| {
            let own = each.id == of.id;
            let name = display_name(&each.name, each.title.as_deref());
            let font = if own { TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD) } else { small };
            let said = text(name).font(font).color(if own { c.text } else { c.text_secondary }).wrap().wrap_anywhere().grow(1.0).flex_basis(160.0).min_w(0.0);
            // the stage goes under the name when the card is narrow
            let what = row().grow(1.0).flex_wrap().items_baseline().gaps(0.0, 8.0).child(said).child(text(stage_words(each)).font(small).color(c.text_muted).wrap());
            let number = text(place.to_string()).font(small).color(c.text_muted).w(20.0).shrink_by(0.0);
            let line = row().key(format!("queue-{}-{}", of.id, each.id)).w_full().items_start().gap(8.0).py(4.0).role("listitem").child(number).child(what.min_w(0.0));
            if own { line.current(rune::Current::True) } else { line }
        });
        let edge = || el().w_full().h(sizes::BORDER).fill(c.tint_2);
        col().w_full().role("list").label(words.list).child(edge()).children(rows.collect::<Vec<_>>()).child(edge())
    });
    let tone = c.text_muted;
    card::frame(format!("branch-{}", of.id), icon, tone, (words.title)(base), theme).child(facts).children(list)
}

/// "Merge when ready", or "Leave the queue", in the menu of a session: to take a place while it still works, its card
/// being hidden then, or to leave it.
pub fn menu_item(app: &Snowkite, id: &str) -> Option<Item> {
    let of = session(app, id).filter(|session| can(&app.state.store, "branch", session.machine.as_deref()))?;
    let worktree = of.worktree.as_ref()?;
    let words = &t().branches.card.queue;
    let (name, help, icon, action) = match queue_stage(of) {
        Some(stage) if stage != "landing" => (words.leave, words.leave_title.to_owned(), icons::close(), BranchAction::LeaveQueue),
        _ if can_queue(of) => (words.action, (words.action_title)(&worktree.base), icons::timer(), BranchAction::Queue),
        _ => return None,
    };
    let id = id.to_owned();
    Some(Item::new(name).key("queue").icon(icon).help(help).on_select(move |app: &mut Snowkite, tx| card::act(app, &id, action.clone(), tx)))
}

/// Asks for the check command of a session's project, and for what the project offers.
pub(super) fn ask(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(of) = session(app, id) else { return };
    let Some(worktree) = &of.worktree else { return };
    let kept = app.state.store.preferences().and_then(|preferences| preferences.project_scripts.as_ref()?.get(&worktree.main_root)?.check.clone());
    let reads = of.machine.is_none() && can(&app.state.store, "projectCommands", None);
    app.branches.asking = Some(Asking { session: id.to_owned(), window: tx.window_key().map(str::to_owned), command: TextEdit::new(kept.unwrap_or_default()), step: Step::Typing });
    if reads {
        let (_, effects) = app.state.edit(|State { workspace, store, .. }, effects| workspace.tabs.ask_commands(id, store, effects));
        app.apply(effects, tx);
    }
}

fn close(app: &mut Snowkite, _: &mut Tx) {
    app.branches.asking = None;
}

/// Writes the command in the project's settings; the place is taken once the session's branch says it has a check.
fn save(app: &mut Snowkite, tx: &mut Tx) {
    let Some(asking) = app.branches.asking.as_ref().filter(|asking| !matches!(asking.step, Step::Saving { .. })) else { return };
    let (id, command) = (asking.session.clone(), asking.command.text.trim().to_owned());
    let Some(root) = session(app, &id).and_then(|of| Some(of.worktree.as_ref()?.main_root.clone())) else { return };
    if command.is_empty() {
        return;
    }
    let mut all = app.state.store.preferences().and_then(|preferences| preferences.project_scripts.clone()).unwrap_or_default();
    all.entry(root).or_default().check = Some(command);
    let message = ClientMessage::Preferences { preferences: Box::new(Preferences { project_scripts: Some(all), ..Preferences::default() }) };
    // not sent, and said: what was typed stays
    if !app.act(tx, |desk| desk.send(&message)) {
        return;
    }
    app.act(tx, |desk| desk.send(&ClientMessage::Branch { session_id: id, action: BranchAction::Refresh }));
    let reach = reach(app, None);
    if let Some(asking) = &mut app.branches.asking {
        asking.step = Step::Saving { due: None, reach };
    }
}

/// Takes the place once the command came back; a session gone closes the dialog, a connection lost since the command
/// left says so.
pub(super) fn follow(app: &mut Snowkite, tx: &mut Tx) {
    let Some(asking) = &app.branches.asking else { return };
    let id = asking.session.clone();
    let Some(ready) = session(app, &id).and_then(|of| Some(of.worktree.as_ref()?.can_check == Some(true))) else { return close(app, tx) };
    let Step::Saving { reach: sent, .. } = asking.step else { return };
    if sent != reach(app, None) {
        if let Some(asking) = &mut app.branches.asking {
            asking.step = Step::Late;
        }
    } else if ready {
        close(app, tx);
        card::act(app, &id, BranchAction::Queue, tx);
    }
}

pub(super) fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
    let Some(asking) = app.branches.asking.as_mut().filter(|asking| asking.window.as_deref() == tx.window_key()) else { return false };
    let Step::Saving { due, .. } = &mut asking.step else { return false };
    match *due {
        None => {
            *due = Some(now + SEEN);
            tx.wake_at(now + SEEN);
            false
        }
        Some(due) if now >= due => {
            asking.step = Step::Late;
            true
        }
        Some(_) => false,
    }
}

pub(super) fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let asking = app.branches.asking.as_ref().filter(|asking| asking.window.as_deref() == cx.window_key())?;
    let of = session(app, &asking.session)?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().branches.card.queue.ask;
    let said = |words: &str| text(words.to_owned()).font(sizes::SMALL).color(c.text_muted).wrap().w_full();
    let dialog = Dialog::new("queue", words.title).question().on_close(close).child(said(&(words.text)(home(of))));
    if of.machine.is_some() || !can_set(&app.state.store, "projectScripts") {
        let leave = Button::new("queue-close", words.close).on_press(close).build(theme).autofocus();
        return Some(dialog.child(said(words.elsewhere)).actions([leave]).build(theme, cx.window_size()));
    }
    let scripts = &t().settings.prefs.rows.project_scripts;
    let saving = matches!(asking.step, Step::Saving { .. });
    let field = Field::new("queue-command", words.field, &asking.command).placeholder(scripts.placeholders.check).code().disabled(saving);
    let field = field
        .on_edit(|app: &mut Snowkite| match &mut app.branches.asking {
            Some(asking) => &mut asking.command,
            None => &mut app.branches.spare,
        })
        .on_change(|app: &mut Snowkite, _| {
            if let Some(asking) = &mut app.branches.asking {
                fields::cut(&mut asking.command, MAX_SCRIPT);
            }
        })
        .on_submit(save);
    let named = text(words.field).font(sizes::LABEL).color(c.text_secondary).a11y_hidden();
    let typed = col().w_full().gap(4.0).child(named).child(field.build(theme)).child(said(scripts.check_hint));
    // commands that never end check nothing
    let ends = |name: &str| !matches!(name.split(':').next(), Some("dev" | "start" | "serve"));
    let found = app.state.workspace.tabs.commands(&asking.session).iter().filter(|each| ends(&each.name));
    let found: Vec<El> = found
        .map(|each| {
            let command = each.command.clone();
            let press = move |app: &mut Snowkite, _: &mut Tx| {
                if let Some(asking) = &mut app.branches.asking {
                    asking.command.replace_text(command.as_str());
                }
            };
            Button::new(format!("queue-found-{}", each.name), each.command.clone()).disabled(saving).on_press(press).build(theme).max_w_full()
        })
        .collect();
    let found =
        (!found.is_empty()).then(|| col().w_full().gap(6.0).role("group").label(words.found).child(said(words.found)).child(row().w_full().flex_wrap().gap(8.0).children(found)));
    let late = matches!(asking.step, Step::Late).then(|| said(words.late).key("queue-late").role("status"));
    let cancel = Button::new("queue-cancel", t().branches.card.cancel).on_press(close).build(theme);
    let label = if saving { words.saving } else { words.save };
    let yes = Button::new("queue-save", label).tone(Tone::Primary).busy(saving).disabled(asking.command.text.trim().is_empty()).on_press(save).build(theme);
    let dialog = [found, late].into_iter().flatten().fold(dialog.child(typed), Dialog::child).actions([cancel, yes]);
    Some(dialog.build(theme, cx.window_size()))
}
