//! Going back in a conversation: the line that undoes it, the one that says which session it goes on from, the arrows
//! between the versions of its last answer (`RewindDialog.tsx`, `TurnButtons`), and the place it is left at, found again
//! when it is shown again (`src/state/thread-place.ts`, `ThreadScroller.tsx`).
//!
//! not carried: the entry at the top of a thread is the last that starts there or above, else the first
//! because: the list of Rune gives the row at its top itself (`Tx::read_anchors`)

use atrium_core::protocol::{AnswerVersions, ClientMessage, ModelChoice};
use atrium_core::rules::machines::machine_of;
use atrium_core::state::list::labels::is_running;
use atrium_core::state::rewind::goes_back;
use atrium_core::state::thread::feed::last_turn_of;
use atrium_core::state::workspace::left_off::Place;
use atrium_core::state::{Item, Kind};
use atrium_core::words::t;
use rune::{Cursor, El, ScrollAnchor, TextStyle, Tx, row, text};

use super::{Spot, counts_as_news, entries, session};
use crate::kit::{digits, icon_button, ring};
use crate::screens::shared::marks::can_now;
use crate::theme::sizes;
use crate::{Atrium, icons};

/// The rewind that can be undone, and the version of the last answer shown among how many.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Offers {
    undo: Option<u64>,
    versions: Option<(u64, usize)>,
}

pub(super) fn offers(app: &Atrium, id: &str) -> Offers {
    Offers { undo: undoable(app, id), versions: versions_of(app, id).map(|versions| (versions.shown, versions.list.len())) }
}

/// The cut of the rewind this session can still undo.
pub(super) fn undoable(app: &Atrium, id: &str) -> Option<u64> {
    session(app, id)?.rewound.as_ref().map(|rewound| rewound.cut)
}

/// The versions of the last answer of a session, while another can be shown.
fn versions_of<'a>(app: &'a Atrium, id: &str) -> Option<&'a AnswerVersions> {
    let session = session(app, id).filter(|session| goes_back(session) && !is_running(session))?;
    session.versions.as_ref().filter(|_| can_now(&app.state.store, "retry", machine_of(id)))
}

/// The same, for the end of this turn: only the last one has them.
pub(super) fn versions_at<'a>(app: &'a Atrium, id: &str, turn: u64) -> Option<&'a AnswerVersions> {
    versions_of(app, id).filter(|_| last_turn_of(app.state.items(id)) == Some(turn))
}

/// "Opus 5.6" for "Opus 5.6 (best)" (`modelName`, `src/state/retry-models.ts`).
fn model_name(model: &ModelChoice) -> &str {
    if model.value == "default" {
        return t().session.models.default;
    }
    let named = model.label.strip_suffix(')').and_then(|label| label.split_once('(')).map(|(name, _)| name.trim_end());
    named.unwrap_or(&model.label)
}

/// The arrows between the versions of the last answer, at the end of its turn.
pub(super) fn versions(app: &Atrium, spot: &Spot, turn: u64) -> Option<El> {
    let versions = versions_at(app, &spot.session, turn).filter(|_| spot.agent.is_none())?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.message;
    let (shown, count) = (versions.shown, versions.list.len() as u64);
    let model = versions.list.get(shown as usize).map_or("", |version| &version.model);
    let model = if model.is_empty() { "default" } else { model };
    let model = app.state.store.home(None).models.iter().find(|choice| choice.value == model);
    let arrow = |key: &str, name: &str, icon: El, to: Option<u64>| {
        let of = spot.session.clone();
        let button = icon_button(key, name, icon).small().disabled(to.is_none());
        let press = move |app: &mut Atrium, tx: &mut Tx| {
            if let Some(version) = to {
                app.act(tx, |desk| desk.send(&ClientMessage::ShowVersion { session_id: of.clone(), version }));
            }
        };
        button.on_press(press).build(theme)
    };
    let group = row()
        .key("versions")
        .role("group")
        .label(words.versions)
        .items_center()
        .children(model.map(|model| text(model_name(model).to_owned()).font(sizes::SMALL).color(c.text_muted).pr(6.0)))
        .child(arrow("version-previous", words.previous, icons::chevron_left(), shown.checked_sub(1)))
        .child(digits(text((words.version)((shown + 1) as f64, count as f64)).font(sizes::SMALL).color(c.text)))
        .child(arrow("version-next", words.next, icons::chevron_right(), Some(shown + 1).filter(|next| *next < count)));
    // over the end of the line, which keeps its height
    Some(group.pin(Some(-4.0), Some(0.0), None, None))
}

/// A line of the thread about the session itself, with what can be done of it at its end.
fn line(app: &Atrium, icon: El, said: Option<El>, act: Option<El>) -> El {
    let c = &app.look.theme.colors;
    let said = said.map(|said| said.font(sizes::SMALL).color(c.text_secondary).selectable(true).wrap().grow(1.0).min_w(0.0));
    row()
        .w_full()
        .min_w(0.0)
        .gap(sizes::SPACE_2)
        .px(10.0)
        .py(sizes::SPACE_2)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .fill(c.tint_1)
        .child(icons::sized(icon, sizes::ICON_SM).color(c.text_secondary))
        .children(said)
        .children(act)
}

/// The words at the end of a line, which do something.
fn link(app: &Atrium, key: String, words: &'static str, press: impl Fn(&mut Atrium, &mut Tx) + 'static) -> El {
    let theme = &app.look.theme;
    let said = text(words).font(TextStyle { weight: sizes::MEDIUM, ..sizes::SMALL }).color(theme.colors.text).a11y_hidden();
    let button = row().key(key).role("button").label(words).focusable(true).cursor(Cursor::Pointer).radius(sizes::RADIUS_XS).hover_fill(theme.colors.tint_2);
    ring(button.on_press(press).child(said), theme)
}

/// The session went back: undone from here until its next message.
pub(super) fn rewound(app: &Atrium, spot: &Spot, cut: u64, said: Option<El>) -> El {
    let of = spot.session.clone();
    let undo = can_now(&app.state.store, "undoRewind", machine_of(&of)).then(|| {
        link(app, format!("undo-{cut}"), t().session.message.rewind.undo, move |app, tx| {
            let (_, effects) = app.state.undo_back(&of);
            app.apply(effects, tx);
        })
    });
    line(app, icons::undo(), said, undo)
}

/// The session goes on from another one, opened from here while it is there.
pub(super) fn forked(app: &Atrium, spot: &Spot, item: u64, from: &str, said: Option<El>) -> El {
    // named as on its own computer
    let source = machine_of(&spot.session).map_or_else(|| from.to_owned(), |machine| format!("{machine}_{from}"));
    let open = session(app, &source).is_some().then(|| link(app, format!("forked-{item}"), t().session.message.open, move |app, tx| app.show(&source, tx)));
    line(app, icons::fork(), said, open)
}

/// The user's last message, when nothing came after it.
fn sent_last(items: &[Item]) -> Option<u64> {
    items.last().filter(|item| matches!(item.kind, Kind::User { .. })).map(|item| item.id)
}

/// In tabs, each conversation that leaves the screen is remembered at its top message.
pub(super) fn leave(app: &mut Atrium, held: &[String], tx: &mut Tx) {
    if !app.state.desk.tabbed() {
        return;
    }
    let left = app.thread.views.iter().filter(|(spot, _)| spot.agent.is_none() && !held.contains(&spot.session));
    for (spot, view) in left {
        // not found again yet: the place it was going back to
        if view.returning.is_some() {
            continue;
        }
        let names: Vec<(u32, u64)> = view.lines.iter().map(|line| (line.name, line.item)).collect();
        let place = Place {
            stuck: !view.away,
            sent_seen: sent_last(app.state.items(&spot.session)),
            // what is not read yet still is not
            away_from: Some(view.unread.first().map_or(view.last, |first| first - 1)),
            ..Place::default()
        };
        let id = spot.session.clone();
        tx.read_anchors(format!("{}/rows", spot.list()), 1, move |app: &mut Atrium, anchors, tx| {
            let top = anchors.first().and_then(|anchor| Some((anchor.key.strip_prefix("row-")?.parse::<u32>().ok()?, anchor.local_offset)));
            let entry = top.and_then(|(name, offset)| Some((names.iter().find(|known| known.0 == name)?.1.to_string(), offset)));
            let (entry, offset) = entry.unzip();
            if session(app, &id).is_some() {
                // without a message at its top, nothing to go back to but its end
                let place = Place { stuck: place.stuck || entry.is_none(), entry, offset: offset.unwrap_or_default(), ..place };
                app.state.workspace.left_off.leave_place(&id, place);
            }
            tx.live_only();
        });
    }
}

/// A conversation shown again goes back where it was left.
pub(super) fn come_back(app: &mut Atrium, spot: &Spot, tx: &mut Tx) {
    let place = app.state.workspace.left_off.place(&spot.session).filter(|place| !place.stuck && app.state.desk.tabbed()).cloned();
    if let Some(view) = app.thread.views.get_mut(spot) {
        view.returning = place;
    }
    find_place(app, spot, tx);
}

/// Goes to the place looked for, once the list is drawn and its rows are there.
pub(super) fn find_place(app: &mut Atrium, spot: &Spot, tx: &mut Tx) {
    let Some(view) = app.thread.views.get(spot).filter(|view| view.height > 0.0 && !view.lines.is_empty()) else { return };
    let Some(place) = view.returning.clone() else { return };
    let mine = sent_last(app.state.items(&spot.session));
    let away_from = place.away_from.unwrap_or(u64::MAX);
    let entries = entries(app, spot);
    let unread = view.lines.iter().filter(|line| line.item > away_from && counts_as_news(app, &spot.session, &entries[line.entry])).map(|line| line.item).collect();
    let at = view.lines.iter().find(|line| place.entry.as_deref() == Some(&*line.item.to_string())).map(|line| line.name);
    let Some(view) = app.thread.views.get_mut(spot) else { return };
    view.returning = None;
    // a message of the user's own since then brings it to its end
    if mine.is_some() && mine != place.sent_seen {
        return;
    }
    (view.away, view.unread) = (true, unread);
    match at {
        Some(name) => tx.scroll_to_anchor(ScrollAnchor::new(format!("{}/rows/row-{name}", spot.list()), place.offset)),
        // what was at the top is gone
        None => tx.scroll_to_instant(spot.list(), 0.0, 0.0),
    }
}
