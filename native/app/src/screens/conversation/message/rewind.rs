//! The dialog that goes back in a conversation (`src/command/RewindDialog.tsx`), and the two Escapes that open it.

use rune::{Cursor, Cx, El, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::ClientMessage;
use snowkite_core::rules::machines::machine_of;
use snowkite_core::state::Kind;
use snowkite_core::state::list::labels::is_running;
use snowkite_core::state::rewind::{OwnMessage, Preview};
use snowkite_core::state::teams::agents::agent_name;
use snowkite_core::words::t;

use super::that_goes_back;
use crate::kit::over::Dialog;
use crate::screens::shared::marks::can_now;
use crate::screens::window::out;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// How many files are named.
const NAMED: usize = 3;
/// Two presses this close are one gesture, in seconds.
const DOUBLE: f64 = 0.5;

/// What the dialog asks about.
pub(super) struct Rewinding {
    window: Option<String>,
    session: String,
    before: u64,
    /// the user's own, which comes back in the field
    message: Option<OwnMessage>,
}

pub(super) fn open(app: &mut Snowkite, session: &str, before: u64, message: Option<OwnMessage>, tx: &mut Tx) {
    app.messages.rewinding = Some(Box::new(Rewinding { window: tx.window_key().map(str::to_owned), session: session.to_owned(), before, message }));
    ask(app, tx);
}

/// Asks what would change: when the dialog opens, and again when the server is back with it still open.
pub(super) fn ask(app: &mut Snowkite, tx: &mut Tx) {
    if let Some(Rewinding { session, before, .. }) = app.messages.rewinding.as_deref() {
        let message = ClientMessage::PreviewRewind { session_id: session.clone(), before: *before };
        app.act(tx, |desk| desk.send(&message));
    }
}

/// The dialog goes with its session.
pub(super) fn forget(app: &mut Snowkite) {
    let sessions = app.state.sessions();
    let gone = |asked: &mut Box<Rewinding>| !sessions.iter().any(|session| session.id == asked.session);
    app.messages.rewinding.take_if(gone);
}

fn go(app: &mut Snowkite, files: bool, tx: &mut Tx) {
    let Some(asked) = app.messages.rewinding.take() else { return };
    let (_, effects) = app.state.go_back(&asked.session, asked.before, files, asked.message);
    app.apply(effects, tx);
}

pub(super) fn escaped(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let Some(id) = out::session_of(tx.window_key()).or(app.state.opened()).map(str::to_owned) else { return false };
    let allowed = can_now(&app.state.store, "previewRewind", machine_of(&id));
    if !allowed || !that_goes_back(app, &id).is_some_and(|session| !is_running(session)) {
        return false;
    }
    let scope = format!("s-{id}");
    let in_field = tx.focused_path().is_some_and(|path| path.split('/').any(|part| part == scope) && path.ends_with("/message"));
    if !in_field {
        return false;
    }
    let now = tx.clock();
    if !app.messages.escaped.replace(now).is_some_and(|last| now - last <= DOUBLE) {
        return false;
    }
    app.messages.escaped = None;
    let mine = app.state.items(&id).iter().rev().find(|item| matches!(item.kind, Kind::User { steered: false, .. }));
    let Some((before, message)) = mine.map(|item| (item.id, OwnMessage::of(item))) else { return false };
    if !app.message_box.text(&id).trim().is_empty() {
        return false;
    }
    open(app, &id, before, message, tx);
    true
}

/// "a.rs, b.rs and 2 others go back to how they were".
fn files_line(files: &[String]) -> String {
    let words = &t().session.message.rewind;
    if files.is_empty() {
        return words.no_change.to_owned();
    }
    let names: Vec<String> = files.iter().take(NAMED).map(|file| file.rsplit('/').next().unwrap_or(file).to_owned()).collect();
    (words.files_back)(&names, (files.len() - names.len()) as f64)
}

/// One of the two ways to go back: what it does, and under it what becomes of the files.
fn choice(app: &Snowkite, icon: El, name: &str, about: &str, whole: Option<String>, files: bool, disabled: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let mark = el().size(36.0, 36.0).center().radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2);
    let mark = mark.child(icons::sized(icon, sizes::ICON_LG).color(c.text_secondary));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(name.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::SEMIBOLD)).color(c.text).wrap())
        .child(text(about.to_owned()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(c.text_muted).wrap());
    let body = row().key(if files { "rewind-both" } else { "rewind-talk" }).w_full().padding(12.0).gap(14.0).items_center().radius(sizes::RADIUS_MD).focus_ring(2.0, -2.0, c.focus);
    let body = if disabled { body.opacity(0.5) } else { body.hover_fill(c.tint_2).cursor(Cursor::Pointer) };
    let body = body.child(mark).child(words.a11y_hidden()).child(icons::sized(icons::chevron_right(), sizes::ICON_SM).color(c.text_muted));
    let body = match whole {
        Some(whole) => body.help(whole),
        None => body,
    };
    let button = headless::Button::new(body).label(name.to_owned()).description(about.to_owned()).disabled(disabled);
    button.on_press(move |app: &mut Snowkite, tx: &mut Tx| go(app, files, tx)).build()
}

pub(super) fn dialog(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let asked = app.messages.rewinding.as_ref().filter(|asked| asked.window.as_deref() == cx.window_key())?;
    let theme = &app.look.theme;
    let words = &t().session.message.rewind;
    let own = asked.message.is_some();
    let preview = app.state.rewind.preview().filter(|preview| preview.session == asked.session && preview.before == asked.before);
    let may = can_now(&app.state.store, "rewind", machine_of(&asked.session));
    let refused = preview.is_some_and(|preview| preview.exchanges == 0);
    let what = match preview {
        None => words.reading.to_owned(),
        Some(preview) if refused => preview.why.clone().unwrap_or_default(),
        Some(preview) => (words.what)(preview.exchanges as f64, own),
    };
    let about = match preview {
        None => words.reading.to_owned(),
        Some(Preview { files: Some(files), .. }) => files_line(files),
        Some(Preview { why, .. }) => why.clone().unwrap_or_default(),
    };
    let files = preview.and_then(|preview| preview.files.as_ref());
    let whole = files.filter(|files| !files.is_empty()).map(|files| files.join("\n"));
    let both = choice(app, icons::undo(), words.both, &about, whole, true, !may || files.is_none());
    let both = if files.is_some() { both.autofocus() } else { both };
    let talk = choice(app, icons::message(), words.talk_only, words.files_stay, None, false, !may || preview.is_none());
    let what = text(what).font(TextStyle::new(sizes::TEXT_SM, sizes::REGULAR).lh(sizes::TEXT_SM * 1.5)).color(theme.colors.text_secondary).wrap().w_full();
    let provider = app.state.sessions().iter().find(|session| session.id == asked.session).and_then(|session| session.provider.clone());
    let retold = provider.map(|provider| {
        let name = agent_name(&provider, app.state.store.preferences());
        text((words.retold)(&name)).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(theme.colors.text_muted).wrap().w_full()
    });
    let dialog = Dialog::new("rewind", if own { words.title_own } else { words.title });
    let dialog = if refused {
        dialog.child(what)
    } else {
        dialog.child(col().w_full().gap(8.0).child(what).children(retold)).child(col().mx(-8.0).gap(2.0).child(both).child(talk))
    };
    Some(dialog.on_close(|app: &mut Snowkite, _: &mut Tx| app.messages.rewinding = None).build(theme, cx.window_size()))
}
