//! Putting a session to rest and switching it off: asked first when something would stop or be lost.

use rune::{Cx, El, Tx, text};
use snowkite_core::protocol::ClientMessage;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::list::labels::background_work;
use snowkite_core::state::list::worktrees::asks_before_switching_off;
use snowkite_core::state::teams::agents::agent_name;
use snowkite_core::words::t;

use crate::Snowkite;
use crate::kit::buttons::{Button, Tone};
use crate::kit::over::Dialog;
use crate::screens::menus::Leaving;
use crate::screens::notices;
use crate::theme::sizes;

/// The question asked, in the window it was asked from.
pub struct Asked {
    pub session: String,
    pub window: Option<String>,
    leaving: Leaving,
}

pub fn leave(app: &mut Snowkite, id: &str, leaving: Leaving, tx: &mut Tx) {
    let Some(session) = super::find(app, id) else { return };
    if leaving == Leaving::Rest && background_work(session).is_empty() {
        send(app, id, &leaving.message(id), tx);
    } else if leaving == Leaving::Off && asks_before_switching_off(session) {
        // its branch has work on it: another question
        notices::ask_switch_off(app, id);
    } else {
        app.session_window.leaving = Some(Asked { session: id.to_owned(), window: tx.window_key().map(str::to_owned), leaving });
    }
}

/// Sends it, and the window closes; not sent, it is said, and everything stays.
fn send(app: &mut Snowkite, id: &str, message: &ClientMessage, tx: &mut Tx) {
    if !app.act(tx, |desk| desk.send(message)) {
        return;
    }
    app.session_window.leaving = None;
    super::hide(app, id, tx);
}

pub(super) fn dialog(app: &Snowkite, asked: &Asked, cx: &mut Cx<Snowkite>) -> Option<El> {
    let session = super::find(app, &asked.session)?;
    let theme = &app.look.theme;
    let words = &t().session.detail;
    let name = display_name(&session.name, session.title.as_deref());
    let work = background_work(session);
    let off = asked.leaving == Leaving::Off;
    let title = (if off { words.switch_off_question } else { words.rest_question })(name);
    let mut dialog = Dialog::new("leave", &title).question().on_close(|app: &mut Snowkite, _: &mut Tx| app.session_window.leaving = None);
    let says = |said: String| text(said).font(sizes::BODY).color(theme.colors.text_muted).wrap().w_full();
    if off {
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
    let cancel = Button::new("leave-cancel", words.cancel).on_press(|app: &mut Snowkite, _: &mut Tx| app.session_window.leaving = None).build(theme);
    let (left, message) = (id.clone(), asked.leaving.message(id));
    let confirm = Button::new("leave-confirm", if off { words.switch_off } else { words.rest }).tone(Tone::Destroy);
    let confirm = confirm.on_press(move |app: &mut Snowkite, tx: &mut Tx| send(app, &left, &message, tx)).build(theme).autofocus();
    Some(dialog.actions([cancel, confirm]).build(theme, cx.window_size()))
}
