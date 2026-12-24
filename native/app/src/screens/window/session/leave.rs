//! Putting a session to rest and switching it off: asked first when something would stop or be lost.

use atrium_core::protocol::{ClientMessage, SwitchOff};
use atrium_core::rules::session_names::display_name;
use atrium_core::state::list::labels::background_work;
use atrium_core::state::list::worktrees::asks_before_switching_off;
use atrium_core::state::teams::agents::agent_name;
use atrium_core::words::t;
use rune::{Cx, El, Tx, col, row, text};
use rune_kit::headless;

use crate::kit::buttons::{Button, Tone};
use crate::kit::over::Dialog;
use crate::screens::menus::Leaving;
use crate::screens::shared::marks::can;
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// The question asked, in the window it was asked from.
pub struct Asked {
    pub session: String,
    pub window: Option<String>,
    leaving: Leaving,
}

pub(super) fn leave(app: &mut Atrium, id: &str, leaving: Leaving, tx: &mut Tx) {
    let Some(session) = super::find(app, id) else { return };
    if leaving == Leaving::Rest && background_work(session).is_empty() {
        send(app, id, &leaving.message(id), tx);
    } else {
        app.session_window.leaving = Some(Asked { session: id.to_owned(), window: tx.window_key().map(str::to_owned), leaving });
    }
}

/// Sends it, and the window closes; not sent, it is said, and everything stays.
fn send(app: &mut Atrium, id: &str, message: &ClientMessage, tx: &mut Tx) {
    if !app.act(tx, |desk| desk.send(message)) {
        return;
    }
    app.session_window.leaving = None;
    // merged first: the session stays open until it is, to be followed
    if !matches!(message, ClientMessage::Forget { branch: Some(SwitchOff::Merge), .. }) {
        super::hide(app, id, tx);
    }
}

pub(super) fn dialog(app: &Atrium, asked: &Asked, cx: &mut Cx<Atrium>) -> Option<El> {
    let session = super::find(app, &asked.session)?;
    let theme = &app.look.theme;
    let words = &t().session.detail;
    let name = display_name(&session.name, session.title.as_deref());
    let work = background_work(session);
    let off = asked.leaving == Leaving::Off;
    let branch = session.worktree.as_ref().filter(|_| off && asks_before_switching_off(session));
    let title = match (off, branch) {
        (true, Some(_)) => (t().branches.switch_off.title)(name),
        (true, None) => (words.switch_off_question)(name),
        (false, _) => (words.rest_question)(name),
    };
    let mut dialog = Dialog::new("leave", &title).on_close(|app: &mut Atrium, _: &mut Tx| app.session_window.leaving = None);
    let says = |said: String| text(said).font(sizes::BODY).color(theme.colors.text_muted).wrap().w_full();
    if let Some(worktree) = branch {
        let words = &t().branches.switch_off;
        let (ahead, dirty) = worktree.status.as_ref().map_or((0, 0), |status| (status.ahead, status.dirty));
        dialog = dialog.child(says(format!("{} {}{}", words.branch, worktree.branch, (words.has)(ahead as f64, dirty as f64))));
    } else if off {
        let agent = |provider: &str| agent_name(provider, app.state.store.home(session.machine.as_deref()).preferences.as_deref().or(app.state.store.preferences()));
        dialog = dialog.child(says(match session.provider.as_deref() {
            None => words.switch_off_text.to_owned(),
            Some(provider) if session.resumable => (words.switch_off_agent)(&agent(provider)),
            Some(provider) => (words.switch_off_agent_only)(&agent(provider)),
        }));
    }
    if !work.is_empty() {
        dialog = dialog.child(says((words.stops_with)(&work.join(", "))));
    }
    if off && session.worktree.as_ref().is_some_and(|worktree| worktree.borrowed == Some(true)) {
        dialog = dialog.child(says(t().branches.switch_off.desktop.to_owned()));
    }
    let id = &asked.session;
    let cancel = Button::new("leave-cancel", words.cancel).tone(if branch.is_some() { Tone::Quiet } else { Tone::Secondary });
    let cancel = cancel.on_press(|app: &mut Atrium, _: &mut Tx| app.session_window.leaving = None).build(theme);
    if let Some(worktree) = branch {
        let words = &t().branches.switch_off;
        // without the branches, it can only be kept
        let branches = can(&app.state.store, "branch", session.machine.as_deref());
        let mut choices = col().w_full().gap(sizes::SPACE_2);
        if branches {
            choices = choices.child(choice(id, SwitchOff::Merge, icons::merge(), words.merge, &(words.merge_text)(&worktree.base), theme).autofocus());
        }
        let keep = choice(id, SwitchOff::Keep, icons::keep(), words.keep, words.keep_text, theme);
        choices = choices.child(if branches { keep } else { keep.autofocus() });
        if branches {
            choices = choices.child(choice(id, SwitchOff::Discard, icons::remove(), words.discard, words.discard_text, theme));
        }
        dialog = dialog.child(choices).actions([cancel]);
    } else {
        let (left, message) = (id.clone(), asked.leaving.message(id));
        let confirm = Button::new("leave-confirm", if off { words.switch_off } else { words.rest }).tone(Tone::Danger);
        let confirm = confirm.on_press(move |app: &mut Atrium, tx: &mut Tx| send(app, &left, &message, tx)).build(theme).autofocus();
        dialog = dialog.actions([cancel, confirm]);
    }
    Some(dialog.build(theme, cx.window_size()))
}

/// One of the ways out of a branch that has work on it: its icon, its name and what it does.
fn choice(id: &str, branch: SwitchOff, icon: El, name: &str, detail: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let ink = match branch {
        SwitchOff::Merge => c.accent,
        SwitchOff::Discard => c.error,
        _ => c.text_secondary,
    };
    let said = col()
        .shrink()
        .min_w(0.0)
        .child(text(name.to_owned()).font(sizes::STRONG).color(if branch == SwitchOff::Discard { c.error } else { c.text }))
        .child(text(detail.to_owned()).font(sizes::SMALL).color(c.text_muted).wrap());
    let body = row()
        .key(format!("leave-{}", branch.as_str()))
        .w_full()
        .gap(sizes::SPACE_3)
        .px(sizes::SPACE_3)
        .py(10.0)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .border(1.0, if branch == SwitchOff::Merge { c.accent } else { c.line })
        .fill(c.field)
        .hover_fill(c.tint_2)
        .focus_ring(2.0, 2.0, c.focus)
        .child(icons::sized(icon, sizes::ICON_MD).color(ink))
        .child(said);
    let (left, message) = (id.to_owned(), ClientMessage::Forget { session_id: id.to_owned(), branch: Some(branch) });
    headless::Button::new(body).label(name).description(detail).on_press(move |app: &mut Atrium, tx: &mut Tx| send(app, &left, &message, tx)).build()
}
