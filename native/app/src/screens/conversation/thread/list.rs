//! The list of a conversation: what it holds, how it follows its end, and what is copied from it.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{Cx, El, GrowthSpec, Key, KeyEvent, PointerEvent, ScrollSpec, SelectedText, SelectionChange, TextSelection, Tx, col, el, row, text};
use rune_kit::{Kit, scroll_bar};
use snowkite_core::state::Row;
use snowkite_core::state::store::log::{EarlierState, Log};
use snowkite_core::words::t;

use super::{Copied, Spot, back, card, entries, find, rows, session, speaker, working};
use crate::kit::shown::skeleton;
use crate::kit::{Button, Tone, ring};
use crate::screens::conversation::message::{self, Message};
use crate::screens::shared::media;
use crate::screens::window::out;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// What a row not built yet counts for in the scroll bar, until it is.
const GUESS: f32 = 60.0;
/// The room over and under the rows, and at their sides.
const EDGE: (f32, f32) = (14.0, 16.0);
/// Between two rows.
pub(super) const GAP: f32 = 10.0;
/// This much of the thread hidden below, and the button to go down shows.
const BELOW: f32 = 120.0;
/// How long "Copied" stays, in seconds.
const COPIED: f64 = 0.9;

/// What follows the entries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum End {
    /// the message being written
    Draft,
    /// at work, and nothing written yet
    Working,
    /// what the session's branch asks
    Branch,
    /// what an agent gave back
    Report,
}

/// One row of the list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum At {
    /// what an agent was asked
    Brief,
    Earlier(EarlierState),
    /// one of `View::lines`
    Line(usize),
    End(End),
}

/// What a list holds: the task of an agent, the entries, what follows them.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Plan {
    brief: bool,
    earlier: Option<EarlierState>,
    lines: usize,
    ends: Vec<End>,
}

impl Plan {
    pub fn brief(&self) -> usize {
        usize::from(self.brief || self.earlier.is_some())
    }

    pub fn count(&self) -> usize {
        self.brief() + self.lines + self.ends.len()
    }

    pub fn at(&self, index: usize) -> Option<At> {
        let Some(index) = index.checked_sub(self.brief()) else { return Some(self.earlier.map_or(At::Brief, At::Earlier)) };
        if index < self.lines { Some(At::Line(index)) } else { self.ends.get(index - self.lines).map(|&end| At::End(end)) }
    }

    pub fn key(&self, app: &Snowkite, spot: &Spot, index: usize) -> String {
        let mut key = String::new();
        self.with_key(app, spot, index, &mut |given| given.clone_into(&mut key));
        key
    }

    fn with_key(&self, app: &Snowkite, spot: &Spot, index: usize, give: &mut dyn FnMut(&str)) {
        let view = app.thread.view(spot);
        let name = match self.at(index) {
            Some(At::Line(at)) => view.and_then(|view| view.lines.get(at)).map(|line| line.name),
            Some(At::End(End::Draft)) => view.and_then(|view| view.draft),
            Some(At::Brief) => return give("brief"),
            Some(At::Earlier(_)) => return give("earlier"),
            Some(At::End(End::Working)) => return give("working"),
            Some(At::End(End::Branch)) => return give("branch"),
            Some(At::End(End::Report)) => return give("report"),
            None => None,
        };
        match name {
            Some(name) => give(&format!("row-{name}")),
            None => give(&format!("none-{index}")),
        }
    }
}

pub(super) fn plan(app: &Snowkite, spot: &Spot) -> Plan {
    let lines = app.thread.view(spot).map_or(0, |view| view.lines.len());
    let writing = app.state.store.writing_by(&spot.session, spot.who()).is_some_and(|text| !text.is_empty());
    let mut ends = vec![];
    let mut brief = false;
    if writing {
        ends.push(End::Draft);
    }
    if let Some(agent) = &spot.agent {
        let card = card(app, &spot.session, agent);
        brief = card.is_some_and(|card| !(if card.prompt.is_empty() { &card.task } else { &card.prompt }).trim().is_empty());
        if card.is_some_and(|card| !card.report.is_empty()) {
            ends.push(End::Report);
        }
    } else if !writing {
        if working(app, &spot.session) {
            ends.push(End::Working);
        }
        if session(app, &spot.session).is_some_and(|session| session.worktree.is_some()) {
            ends.push(End::Branch);
        }
    }
    let earlier = app.state.store.log(&spot.session).filter(|_| spot.agent.is_none()).and_then(Log::earlier);
    Plan { brief, earlier, lines, ends }
}

/// The places of the messages as they are written, by the key of their row: what the links copied from them are read in.
pub type Sources = Rc<RefCell<BTreeMap<String, (usize, String)>>>;

/// A selection over several messages, its links with their addresses.
pub fn copied_across(selection: &TextSelection, sources: &Sources) -> Option<String> {
    let sources = sources.borrow();
    let mut read: Vec<&(usize, String)> = vec![];
    for text in selection.texts() {
        let found = text.path().split('/').find_map(|part| sources.get(part));
        if let Some(found) = found.filter(|found| read.last().is_none_or(|last| last.0 != found.0)) {
            read.push(found);
        }
    }
    let source = read.iter().map(|(_, source)| source.as_str()).collect::<Vec<_>>().join("\n\n");
    media::copied(selection, &source)
}

/// Copied at once, as in a terminal, when the settings say so: a small "Copied" shows by the pointer. The message box
/// calls it with what was selected in it.
pub fn copy_selected(app: &mut Snowkite, words: &str, tx: &mut Tx) {
    let asked = app.state.store.preferences().and_then(|preferences| preferences.copy_on_select).unwrap_or(false);
    if !asked || words.trim().is_empty() {
        return;
    }
    let (at, window) = (app.thread.pointer, tx.window_key().map(str::to_owned));
    tx.copy_then(words.to_owned(), move |app: &mut Snowkite, copied, tx: &mut Tx| {
        // the clipboard refused: nothing to tell
        if copied.is_ok() {
            app.thread.copied = Some(Copied { at, window: window.clone(), until: tx.clock() + COPIED });
            tx.wake_after(std::time::Duration::from_secs_f64(COPIED));
        }
    });
}

/// Who said the passage selected, empty when several did; none when it starts or ends outside of a message. `author`: the
/// message a text is of, and who said it.
pub fn one_author(selection: &TextSelection, author: impl Fn(&SelectedText) -> Option<(u64, String)>) -> Option<String> {
    let mut touched = selection.texts().iter().filter(|text| text.is_selected());
    let first = author(touched.next()?)?;
    let last = touched.next_back().map_or_else(|| Some(first.clone()), author)?;
    Some(if first.0 == last.0 { first.1 } else { String::new() })
}

fn said_by(app: &Snowkite, spot: &Spot, selection: &TextSelection) -> Option<String> {
    let name = speaker(app, &spot.session);
    one_author(selection, |text| {
        let row = text.path().split('/').find_map(|part| part.strip_prefix("row-")?.parse::<u32>().ok())?;
        let line = app.thread.view(spot)?.lines.iter().find(|line| line.name == row)?;
        let Row::Item(at) = entries(app, spot).get(line.entry)? else { return None };
        Message::of_item(app.state.items(&spot.session).get(*at)?, &name).map(|message| (message.id, message.author))
    })
}

fn selected(app: &mut Snowkite, spot: &Spot, change: &SelectionChange, sources: &Sources, tx: &mut Tx) {
    let name = speaker(app, &spot.session);
    heard(app, rows::spoken(spot, &name), &spot.list(), |app, selection| said_by(app, spot, selection), change, sources, tx);
}

/// Hears the selection made in `list`: once the pointer is let go, what can be done with it shows over it.
pub fn heard(
    app: &mut Snowkite,
    of: message::Source,
    list: &str,
    said_by: impl Fn(&Snowkite, &TextSelection) -> Option<String>,
    change: &SelectionChange,
    sources: &Sources,
    tx: &mut Tx,
) {
    let let_go = !change.dragging() && std::mem::take(&mut app.thread.dragging);
    app.thread.dragging |= change.dragging();
    let Some(selection) = change.selection().filter(|_| !change.dragging()) else {
        if !message::unpick(app) {
            // nothing drawn reads it
            tx.live_only();
        }
        return;
    };
    let words = copied_across(selection, sources).unwrap_or_else(|| selection.text().to_owned());
    match said_by(app, selection) {
        Some(author) => message::pick(app, of, list, selection, &words, &author, tx),
        None => {
            message::unpick(app);
        }
    }
    if let_go {
        copy_selected(app, &words, tx);
    }
}

/// "Copied", by the pointer.
pub(super) fn copied(app: &Snowkite, cx: &Cx<Snowkite>) -> Option<El> {
    let copied = app.thread.copied.as_ref().filter(|copied| copied.window.as_deref() == cx.window_key())?;
    let c = &app.look.theme.colors;
    let words = t().common.copied;
    let pill = row()
        .key("copied")
        .role("status")
        .label(words)
        .absolute(copied.at.0 + 10.0, (copied.at.1 - 28.0).max(0.0))
        .px(sizes::SPACE_2)
        .py(2.0)
        .radius(11.0)
        .fill(c.text)
        .inert()
        .child(text(words).font(sizes::LABEL).color(c.work).a11y_hidden());
    Some(pill)
}

/// The way back from the thread of an agent to the conversation.
pub(super) fn back(app: &Snowkite, session: &str) -> El {
    let of = session.to_owned();
    let back = Button::new("thread-back", t().focus.panel_chat).tone(Tone::Quiet).icon(icons::back());
    let back = back.on_press(move |app: &mut Snowkite, _: &mut Tx| super::show_agent(app, &of, None));
    row().px(sizes::SPACE_3).pt(sizes::SPACE_2).child(back.build(&app.look.theme))
}

pub(super) fn earlier(app: &Snowkite, spot: &Spot, state: EarlierState) -> El {
    let words = &t().session.feed;
    let loading = state == EarlierState::Loading;
    let load = |session: &str| {
        let session = session.to_owned();
        move |app: &mut Snowkite, tx: &mut Tx| {
            let effects = app.state.load_earlier(&session);
            app.apply(effects, tx);
        }
    };
    let button = Button::new(format!("earlier-{}", spot.session), if loading { words.earlier_loading } else { words.earlier }).tone(Tone::Quiet).small().busy(loading);
    row().w_full().justify_center().on_mount(load(&spot.session)).child(button.on_press(load(&spot.session)).build(&app.look.theme))
}

/// The keys that scroll the conversation when it has the keyboard, as a page does.
pub fn scroll_key(app: &mut Snowkite, list: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        // to what is offered for the passage selected
        Key::Tab => return !event.mods.shift && tx.focused() == Some(list) && message::into_bubble(app, list, tx),
        Key::PageDown => tx.scroll_page(list, 1),
        Key::PageUp => tx.scroll_page(list, -1),
        Key::Text(ref space) if space == " " => tx.scroll_page(list, if event.mods.shift { -1 } else { 1 }),
        Key::Home => tx.scroll_to_y(list, 0.0),
        Key::End => tx.scroll_to_bottom(list),
        _ => return false,
    }
    true
}

/// To the end, which it then follows.
fn to_bottom(app: &mut Snowkite, spot: &Spot, tx: &mut Tx) {
    if let Some(view) = app.thread.views.get_mut(spot) {
        view.unread.clear();
    }
    if app.look.choice().reduce_motion {
        tx.scroll_to_bottom_instant(spot.list());
    } else {
        tx.scroll_to_bottom(spot.list());
    }
}

/// The button to go down: what came since, or a round one when there is only more below.
fn latest(app: &Snowkite, spot: &Spot) -> Option<El> {
    let view = app.thread.view(spot).filter(|view| view.below)?;
    let spot = spot.clone();
    Some(to_end(app, view.unread.len(), move |app, tx| to_bottom(app, &spot, tx)))
}

/// The same, which does `press`: `unread` messages came since.
pub fn to_end(app: &Snowkite, unread: usize, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.feed;
    let button = row().key("latest").role("button").focusable(true).cursor(rune::Cursor::Pointer).items_center().fill(c.field).on_press(press);
    let button = theme.overlay.iter().fold(button, |button, &shadow| button.box_shadow(shadow));
    let button = if unread > 0 {
        let said = (words.unread)(unread as f64);
        button
            .label(said.clone())
            .px(sizes::SPACE_3)
            .py(sizes::SPACE_1)
            .gap(sizes::SPACE_1)
            .radius(14.0)
            .border(1.0, c.accent)
            .hover_fill(c.node)
            .child(text(said).font(sizes::LABEL).color(c.text).a11y_hidden())
            .child(icons::sized(icons::chevron_down(), sizes::ICON_MD).color(c.text))
    } else {
        button
            .label(words.to_bottom)
            .help(words.to_bottom)
            .padding(sizes::SPACE_2)
            .radius(17.0)
            .border(1.0, c.line)
            .hover_fill(c.node)
            .child(icons::sized(icons::chevron_down(), sizes::ICON_MD).color(c.text))
    };
    ring(button, theme)
}

/// Turns to come: the user's bubble, then lines of an answer.
fn loading(app: &Snowkite) -> El {
    let theme = &app.look.theme;
    let turn = || {
        let line = |width: f32| skeleton(width, 9.0, sizes::RADIUS_XS, theme);
        let bubble = row().w_full().justify_end().child(col().w_frac(0.55).max_w(288.0).child(skeleton(1.0, 40.0, sizes::RADIUS_LG, theme)));
        col().w_full().gap(16.0).child(bubble).child(line(0.78)).child(line(0.92)).child(skeleton(0.4, 7.0, sizes::RADIUS_XS, theme)).a11y_hidden()
    };
    col().key("feed-loading").role("status").label(t().session.feed.loading).busy(true).w_full().px(EDGE.1).py(30.0).gap(32.0).children((0..3).map(|_| turn()))
}

/// What the list says of itself comes while it is drawn. The view changes at the next frame (`Thread::poll`), never in
/// that one: Rune fails when the button to go down leaves as the list changes the rows it has built.
pub fn noted(app: &mut Snowkite, window: &Option<String>, changed: bool) -> bool {
    if changed {
        app.thread.moved.insert(window.clone());
        if let Some(waker) = &app.waker {
            waker();
        }
    }
    false
}

/// The list, its search bar and its button to go down.
pub(super) fn feed(app: &Snowkite, spot: &Spot, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.feed;
    if app.thread.view(spot).is_none() {
        // drawn by a screen before anything said it was: made at the next frame
        app.thread.wanted.borrow_mut().push(spot.clone());
        if let Some(waker) = &app.waker {
            waker();
        }
    }
    app.thread.drawn.borrow_mut().insert(spot.session.clone(), spot.clone());
    let list = spot.list();
    let plan = Rc::new(plan(app, spot));
    let known = session(app, &spot.session).is_some();
    let loaded = app.state.store.log(&spot.session).is_some_and(|log| log.loaded());
    let sources = Sources::default();
    // what a row draws is told of the window by its own copy: a picture being drawn rests when the window does
    let (_, _) = (cx.window_focused(), cx.is_reduced_motion());
    let window = RefCell::new(cx.retype::<Snowkite>());
    let version = app.thread.view(spot).map_or(0, |view| view.version);
    let draft = app.thread.view(spot).and_then(|view| view.draft);
    let (named, drawn, kept) = ((spot.clone(), plan.clone()), (spot.clone(), plan.clone()), sources.clone());
    let (across, selecting) = (sources.clone(), spot.clone());
    let rows = col()
        .key("rows")
        .w_full()
        .max_w(app.look.choice().thread_width + 2.0 * EDGE.1)
        .px(EDGE.1)
        .py(EDGE.0)
        .gap(GAP)
        .selection_group(true)
        .selection_copy(move |selection| copied_across(selection, &across))
        .on_selection_change(move |app: &mut Snowkite, change, tx| selected(app, &selecting, change, &sources, tx))
        .growth(GrowthSpec::default())
        .virtual_rows_key_with(
            plan.count(),
            GUESS,
            move |app: &Snowkite, index, give| named.1.with_key(app, &named.0, index, give),
            move |app: &Snowkite, index| {
                let (spot, plan) = &drawn;
                if let Some(source) = rows::source(app, spot, plan, index) {
                    kept.borrow_mut().insert(plan.key(app, spot, index), (index, source.to_owned()));
                }
                rows::draw(app, spot, plan, index, &mut window.borrow_mut())
            },
        )
        .virtual_rows_version((version, draft, plan.brief, plan.earlier, plan.lines, plan.ends.iter().map(|&end| end as u8).collect::<Vec<_>>()));
    let (bottom, below, sized, keys) = (spot.clone(), spot.clone(), spot.clone(), list.clone());
    let here = cx.window_key().map(str::to_owned);
    let there = here.clone();
    let viewport = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::stick_bottom())
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus)
        .on_key(move |app: &mut Snowkite, event, tx| scroll_key(app, &keys, event, tx))
        .on_at_bottom_if(move |app: &mut Snowkite, at| {
            let Some(view) = app.thread.views.get_mut(&bottom) else { return false };
            let changed = view.away == at;
            view.away = !at;
            if at {
                view.unread.clear();
            }
            noted(app, &here, changed)
        })
        .on_scroll_tail_gap_if(BELOW, move |app: &mut Snowkite, far| {
            let changed = app.thread.views.get_mut(&below).is_some_and(|view| std::mem::replace(&mut view.below, far) != far);
            noted(app, &there, changed)
        })
        .on_layout_tx(move |app: &mut Snowkite, rect, tx| {
            if let Some(view) = app.thread.views.get_mut(&sized) {
                view.height = rect[3];
                if view.returning.is_some() {
                    return back::find_place(app, &sized, tx);
                }
            }
            tx.live_only();
        })
        .on_pointer_move_local(|app: &mut Snowkite, at: PointerEvent, tx: &mut Tx| {
            let at = at.window();
            app.thread.pointer = (at.x, at.y);
            tx.live_only();
        })
        .child(rows);
    let area = scroll_bar(&Kit::neutral(!theme.light), "conversation", &list, viewport).role("region").label(words.region).w_full().grow(1.0).min_h(0.0);
    let mut body = col().key("feed-body").w_full().grow(1.0).min_h(0.0).child(area);
    if known && !loaded {
        body = body.child(el().key("feed-over").absolute(0.0, 0.0).w_full().h_full().child(loading(app)));
    } else if known && plan.count() == 0 {
        let empty = text(words.empty).font(sizes::READING).color(c.text_muted).wrap();
        body = body.child(col().key("feed-over").absolute(0.0, 0.0).w_full().px(EDGE.1).py(EDGE.0).child(empty));
    }
    // the others stand back when there are several
    let shown = app.state.desk.shown();
    let back = shown.len() > 1 && out::session_of(cx.window_key()).is_none() && app.state.opened().is_some_and(|opened| opened != spot.session) && shown.contains(&spot.session);
    if back {
        body = body.opacity(0.78);
    }
    // pinned by a parent without a key, after the list: it comes and goes and the list stays where it is
    let latest = latest(app, spot).map(|latest| row().pin(Some(0.0), None, Some(0.0), Some(sizes::SPACE_3)).justify_center().child(latest));
    col().key("feed").w_full().grow(1.0).min_h(0.0).children(find::bar(app, spot)).child(body).children(latest)
}

/// The message being written took more room: once it no longer fits, its top is put at the top and the list stops
/// following, so that a long answer reads at the user's pace as it grows. A short one keeps the end in view.
pub(super) fn grew(app: &mut Snowkite, spot: &Spot, height: f32, tx: &mut Tx) {
    let Some(view) = app.thread.views.get_mut(spot) else { return tx.live_only() };
    let Some(name) = view.draft.filter(|name| view.height > 0.0 && view.held != Some(*name) && height + EDGE.0 > view.height) else { return tx.live_only() };
    if view.away {
        // the user went away by themselves, or it is held now
        if view.holding {
            view.held = Some(name);
        }
        return tx.live_only();
    }
    // asked again as it grows until the list has left its end: a first line too many is still the end
    view.holding = true;
    tx.scroll_key_to(format!("{}/row-{name}", spot.list()), 0.0);
}
