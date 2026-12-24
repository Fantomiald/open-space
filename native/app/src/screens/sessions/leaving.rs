//! Putting a session to sleep or switching it off, and what is asked first: no work stops and no branch goes without a yes.

use atrium_core::protocol::Session;
use atrium_core::rules::session_names::display_name;
use atrium_core::state::list::labels::background_work;
use atrium_core::state::list::worktrees::asks_before_switching_off;
use atrium_core::state::teams::agents::agent_name;
use atrium_core::words::t;
use rune::{Cx, El, Tx, text};

use super::session;
use crate::Atrium;
use crate::kit::{Button, Dialog, Tone};
use crate::screens::menus::Leaving;
use crate::theme::{Theme, sizes};

/// Asks first when something would be lost, or for a session switched off.
pub fn leave(app: &mut Atrium, id: &str, leaving: Leaving, tx: &mut Tx) {
    let Some(session) = session(app, id) else { return };
    if leaving == Leaving::Rest && background_work(session).is_empty() {
        send(app, id, leaving, tx);
    } else if leaving == Leaving::Off && asks_before_switching_off(session) {
        app.sessions.switching = Some(id.to_owned());
    } else {
        app.sessions.leaving = Some((id.to_owned(), leaving));
    }
}

/// Not sent, the server being away: the question stays, and the session too.
fn send(app: &mut Atrium, id: &str, leaving: Leaving, tx: &mut Tx) {
    if !app.act(tx, |desk| desk.send(&leaving.message(id))) {
        return;
    }
    close(app, tx);
    if app.state.desk.shown().iter().any(|shown| shown == id) {
        app.close(id, tx);
    }
}

fn close(app: &mut Atrium, tx: &mut Tx) {
    if app.sessions.leaving.take().is_some() {
        tx.focus_when_shown("list", false);
    }
}

fn note(words: impl Into<String>, theme: &Theme) -> El {
    text(words.into()).font(sizes::BODY).color(theme.colors.text_muted).wrap()
}

pub fn dialog(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
    let (id, leaving) = app.sessions.leaving.as_ref()?;
    let session = session(app, id)?;
    let theme = &app.look.theme;
    let name = display_name(&session.name, session.title.as_deref());
    Some(plain(app, session, name, *leaving, theme).on_close(close).build(theme, cx.window_size()))
}

fn plain(app: &Atrium, session: &Session, name: &str, leaving: Leaving, theme: &Theme) -> Dialog {
    let words = &t().session.detail;
    let off = leaving == Leaving::Off;
    let mut dialog = Dialog::new("list-leaving", &(if off { words.switch_off_question } else { words.rest_question })(name));
    if off {
        let preferences = app.state.store.home(session.machine.as_deref()).preferences.as_deref().or(app.state.store.preferences());
        dialog = dialog.child(note(
            match session.provider.as_deref() {
                None => words.switch_off_text.to_owned(),
                Some(agent) if session.resumable => (words.switch_off_agent)(&agent_name(agent, preferences)),
                Some(agent) => (words.switch_off_agent_only)(&agent_name(agent, preferences)),
            },
            theme,
        ));
    }
    let work = background_work(session);
    if !work.is_empty() {
        dialog = dialog.child(note((words.stops_with)(&work.join(", ")), theme));
    }
    if off && session.worktree.as_ref().is_some_and(|worktree| worktree.borrowed == Some(true)) {
        dialog = dialog.child(note(t().branches.switch_off.desktop, theme));
    }
    let id = session.id.clone();
    let yes = Button::new("list-leaving-yes", if off { words.switch_off } else { words.rest })
        .tone(Tone::Danger)
        .on_press(move |app: &mut Atrium, tx: &mut Tx| send(app, &id, leaving, tx));
    dialog.actions([Button::new("list-leaving-no", words.cancel).on_press(close).build(theme), yes.build(theme).autofocus()])
}
