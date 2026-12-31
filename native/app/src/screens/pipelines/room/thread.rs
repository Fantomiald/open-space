//! The conversation of a run: what everyone said, what happened between, and who is at work now; with its search.

use std::cell::RefCell;

use rune::{
    Align, Color, Cursor, Cx, El, GrowthSpec, Key, KeyEvent, LiveRegion, ScrollAnchor, ScrollSpec, Span, TextEdit, TextHighlight, TextSelection, TextStyle, Tx, col, el, rich, row,
    text,
};
use rune_kit::headless::{self, TextField};
use rune_kit::{Kit, MarkdownStyle, scroll_bar};
use snowkite_core::protocol::{PostKind, TeamPost, TeamRun};
use snowkite_core::rules::mentions::Names;
use snowkite_core::state::store::drafts::run_draft;
use snowkite_core::state::teams::graph::LEAD;
use snowkite_core::state::teams::runs::{addressed_parts, post_outcome};
use snowkite_core::state::thread::feed::page_copy;
use snowkite_core::state::thread::results::ResultVersion;
use snowkite_core::state::thread::search::{Found, Search};
use snowkite_core::state::workspace::left_off::Place;
use snowkite_core::words::t;

use super::people::{Line, Person, event_text, is_mine, names, speaks, types};
use super::{Shown, View, find_run, lead_of, open_person, script};
use crate::icons::marks::{MarkSize, agent_mark};
use crate::kit::shown::beat;
use crate::kit::{digits, dot, frames, icon_button};
use crate::screens::conversation::message::{self, Message, Source};
use crate::screens::conversation::thread::clock;
use crate::screens::conversation::{result, thread as conversation};
use crate::screens::shared::marks::session_face;
use crate::screens::shared::media::{self, Mark, Prose, texts};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// What a line not built yet counts for in the scroll bar, until it is.
const GUESS: f32 = 60.0;
/// A message longer than this is folded, to this height.
const LONG: usize = 700;
const FOLDED: f32 = 152.0;
/// Something that happened, longer than this, is cut.
const LONG_EVENT: usize = 200;
/// Well under it: what a press shows is worth it.
const CUT_EVENT: usize = 140;
/// Between two lines.
const GAP: f32 = 10.0;
/// This much of the conversation hidden below, and the button to go down shows.
const BELOW: f32 = 120.0;

/// The search over a conversation.
pub(super) struct Find {
    pub edit: TextEdit,
    pub search: Search,
    /// the texts each line shows
    shown: Vec<Vec<String>>,
}

/// How the conversation of a room is read, for as long as it shows.
#[derive(Default)]
pub(super) struct Reading {
    /// scrolled away from the end
    away: bool,
    /// there is more than a glimpse hidden under what is shown
    below: bool,
    /// what was said since, by the ids of the posts
    unread: Vec<u64>,
    /// the last post there was
    last: u64,
    /// where it was left, until its rows are there to go back to
    returning: Option<Place>,
    /// how tall it is on the screen
    height: f32,
}

pub(super) fn list(run: &str) -> String {
    format!("feed-{run}")
}

/// What the user is called.
fn my_name(app: &Snowkite) -> String {
    app.state.store.crew().iter().find(|one| one.own).map(|one| one.name.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| t().session.feed.you.to_owned())
}

/// The names an "@" can call in a room: those who read it, and the user.
fn called(app: &Snowkite, people: &[Person]) -> Vec<String> {
    people.iter().filter(|person| person.script.is_none()).map(|person| person.name.clone()).chain([my_name(app)]).collect()
}

/// A post as it is copied, quoted and drawn: none for what only happened.
fn message_of(app: &Snowkite, post: &TeamPost, people: &[Person]) -> Option<Message> {
    Message::of_post(post, |id| people.iter().find(|person| person.id == id).map_or_else(|| id.to_owned(), |person| person.name.clone()), &my_name(app))
}

/// What a message says to each, each part with the key of its element: nothing where a card says it.
fn parts(app: &Snowkite, run: &str, post: &TeamPost, message: &Message, people: &[Person]) -> Vec<(String, String)> {
    if post.result.is_some() || post.generated.is_some() || post.text.as_ref().is_none_or(String::is_empty) {
        return vec![];
    }
    let parts = addressed_parts(&message.text, &Names::new(&called(app, people)));
    parts.into_iter().enumerate().map(|(at, part)| (format!("{}-{at}", prose_key(run, post)), part)).collect()
}

fn is_script(post: &TeamPost, people: &[Person]) -> bool {
    post.kind == PostKind::Say && people.iter().any(|person| Some(&person.id) == post.from.as_ref() && person.script.is_some())
}

/// What a script wrote, as it is drawn: whole when its run is still known.
fn script_words(run: &TeamRun, post: &TeamPost) -> String {
    post_outcome(run, post).map(|outcome| outcome.output.clone()).or_else(|| post.text.clone()).unwrap_or_default()
}

fn prose_key(run: &str, post: &TeamPost) -> String {
    format!("room-{run}-{}", post.id)
}

/// The texts a line shows, in the order they are read: what is searched, and marked by its place among them.
fn shown(app: &Snowkite, run: &TeamRun, people: &[Person], line: &Line) -> Vec<String> {
    let words = &t().teams;
    let Some(post) = run.feed.as_ref().and_then(|posts| posts.get(line.post())) else { return vec![] };
    let named = |ids: &[String]| ids.iter().map(|id| names(people, std::slice::from_ref(id))).collect::<Vec<_>>();
    match line {
        Line::Event(_) => vec![event_text(post, people)],
        Line::Unlock(_) => std::iter::once(words.salon.unlocked.to_owned()).chain(named(post.members.as_deref().unwrap_or_default())).collect(),
        Line::Relay(_, takers) | Line::KoTaken(_, takers) => {
            let first = if matches!(line, Line::Relay(..)) { event_text(post, people) } else { (words.salon.ko_taken)(&names(people, &[post.from.clone().unwrap_or_default()])) };
            std::iter::once(first).chain(named(takers)).chain([(words.pipes.takes_over)(takers.len() as f64)]).collect()
        }
        Line::Message { follows, .. } => {
            let Some(message) = message_of(app, post, people) else { return vec![] };
            let said = if is_script(post, people) {
                vec![script_words(run, post)]
            } else {
                parts(app, &run.id, post, &message, people).iter().flat_map(|(key, part)| texts(app, key, part)).collect()
            };
            let name = if *follows { String::new() } else { message.author };
            std::iter::once(name).chain(said).collect()
        }
    }
}

/// Reads the conversation again for the search that is open, if one is.
pub(super) fn reread(app: &mut Snowkite, id: &str) {
    let Some(run) = find_run(app, id) else { return };
    let Some(view) = app.room.views.get(id).filter(|view| view.find.is_some()) else { return };
    let fresh: Vec<_> = view.lines.iter().map(|line| shown(app, run, &view.people, line)).collect();
    if let Some(find) = app.room.views.get_mut(id).and_then(|view| view.find.as_mut()) {
        // what the server forgot is at the start: every line may have moved
        find.shown = fresh;
        find.search.read(0, &find.shown);
    }
}

/// Opens the bar on these words, or goes back to it with its words selected.
pub(super) fn open_find(app: &mut Snowkite, id: &str, seed: &str, tx: &mut Tx) {
    let Some(view) = app.room.views.get_mut(id) else { return };
    if view.find.is_none() {
        view.find = Some(Find { edit: TextEdit::new(seed.to_owned()), search: Search::default(), shown: vec![] });
        reread(app, id);
        seek(app, id, tx);
    } else if let Some(find) = &mut view.find {
        let end = find.edit.text.len();
        find.edit.set_selection(0, end);
    }
    tx.focus_when_shown(format!("search-{id}"), false);
}

fn seek(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if let Some(find) = find_of(app, id) {
        find.search.seek(&find.edit.text, &find.shown);
    }
    reveal(app, id, tx);
}

fn step(app: &mut Snowkite, id: &str, forward: bool, tx: &mut Tx) {
    if let Some(find) = find_of(app, id) {
        find.search.step(forward);
    }
    reveal(app, id, tx);
}

fn find_of<'a>(app: &'a mut Snowkite, id: &str) -> Option<&'a mut Find> {
    app.room.views.get_mut(id)?.find.as_mut()
}

/// Brings the match in view to the middle. Nothing is folded while the search is open.
fn reveal(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(at) = app.room.views.get(id).and_then(|view| view.find.as_ref()?.search.current()).map(|found| found.row) else { return };
    let post = app.room.views.get(id).and_then(|view| view.lines.get(at)).map(Line::post);
    let Some(post) = post.and_then(|post| find_run(app, id)?.feed.as_ref()?.get(post)).map(|post| post.id) else { return };
    // a list at its end would follow it again
    tx.release_stick_bottom(list(id));
    tx.scroll_center_highlight_in(list(id), format!("post-{post}"), "found");
}

/// Enter and Shift+Enter in the field go to the next match and the previous one, Escape closes the bar.
fn find_key(app: &mut Snowkite, id: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    // during a composition, Enter and Escape are its own
    if find_of(app, id).is_none_or(|find| find.edit.preedit().is_some()) {
        return false;
    }
    match event.key {
        Key::Enter => step(app, id, !event.mods.shift, tx),
        Key::Escape => super::close_find(app, id, tx),
        _ => return false,
    }
    true
}

fn find_bar(id: &str, find: &Find, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().session.search;
    let [edited, changed, keys, previous, next, closed] = [(); 6].map(|()| id.to_owned());
    let count = match find.search.position() {
        Some((at, all)) => (words.position)(at as f64, all as f64),
        None if find.edit.text.trim().is_empty() => String::new(),
        None => words.none.to_owned(),
    };
    let field = TextField::input(&find.edit, sizes::BODY)
        .key(format!("search-{id}"))
        .label(words.label)
        .placeholder(words.label, c.text_faint)
        .on_edit(move |app: &mut Snowkite| app.room.edit(&edited, |view| view.find.as_mut().map(|find| &mut find.edit)))
        .on_change(move |app: &mut Snowkite, tx| seek(app, &changed, tx))
        .on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| find_key(app, &keys, event, tx))
        .build()
        .color(c.text)
        .no_focus_ring();
    let few = find.search.matches().len() < 2;
    let status = el().role("status").label(count.clone()).live_region(LiveRegion::Polite).child(digits(text(count).font(sizes::SMALL).color(c.text_muted)).a11y_hidden());
    row()
        .role("search")
        .label(words.label)
        .w_full()
        .h(40.0)
        .px(12.0)
        .gap(4.0)
        .items_center()
        .fill(c.field)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.tint_2)
        .child(icons::sized(icons::search(), sizes::ICON_SM).color(c.text_muted))
        .child(field.grow(1.0).min_w(0.0))
        .child(status)
        .child(
            icon_button(format!("search-previous-{id}"), words.previous, icons::chevron_up())
                .help(words.previous_title)
                .small()
                .disabled(few)
                .on_press(move |app: &mut Snowkite, tx: &mut Tx| step(app, &previous, false, tx))
                .build(theme),
        )
        .child(
            icon_button(format!("search-next-{id}"), words.next, icons::chevron_down())
                .help(words.next_title)
                .small()
                .disabled(few)
                .on_press(move |app: &mut Snowkite, tx: &mut Tx| step(app, &next, true, tx))
                .build(theme),
        )
        .child(
            icon_button(format!("search-close-{id}"), words.close, icons::close())
                .help(words.close_title)
                .small()
                .on_press(move |app: &mut Snowkite, tx: &mut Tx| super::close_find(app, &closed, tx))
                .build(theme),
        )
}

/// Those at work now, told under the last line.
fn at_work<'a>(app: &Snowkite, view: &'a View) -> Vec<&'a Person> {
    view.people.iter().filter(|person| person.own(app.state.sessions()).is_some_and(types)).collect()
}

/// The user's last message, when nothing came after it.
fn sent_last(posts: &[TeamPost]) -> Option<u64> {
    posts.last().filter(|post| is_mine(post)).map(|post| post.id)
}

fn posts<'a>(app: &'a Snowkite, id: &str) -> &'a [TeamPost] {
    find_run(app, id).and_then(|run| run.feed.as_deref()).unwrap_or_default()
}

fn reading<'a>(app: &'a mut Snowkite, id: &str) -> Option<&'a mut Reading> {
    app.room.views.get_mut(id)?.read.as_mut()
}

/// The conversation of a room that shows is up to date: what was said since the user went away is counted, and a message
/// of their own brings it back down, unless a match is being looked at.
pub(super) fn follow(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let last = posts(app, id).last().map_or(0, |post| post.id);
    if reading(app, id).is_none() {
        // in tabs, a conversation shown again goes back where it was left
        let returning = app.state.workspace.left_off.place(&run_draft(id)).filter(|place| !place.stuck && app.state.desk.tabbed()).cloned();
        if let Some(view) = app.room.views.get_mut(id) {
            view.read = Some(Reading { last, returning, ..Reading::default() });
        }
        return;
    }
    let all = posts(app, id);
    let before = app.room.views.get(id).and_then(|view| view.read.as_ref()).map_or(0, |read| read.last);
    let said: Vec<u64> = all.iter().filter(|post| post.id > before && speaks(post)).map(|post| post.id).collect();
    let mine = sent_last(all).is_some_and(|mine| mine > before);
    let first = all.first().map_or(0, |post| post.id);
    let looking = app.room.views.get(id).and_then(|view| view.find.as_ref()?.search.current()).is_some();
    let Some(read) = reading(app, id) else { return };
    read.last = last;
    if read.away {
        read.unread.extend(said);
        // what the server forgot is no longer to be read
        read.unread.retain(|post| *post >= first);
    }
    if mine && !looking {
        read.returning = None;
        tx.scroll_to_bottom(list(id));
    }
}

/// The conversation leaves the screen: in tabs, it is remembered at its top message.
pub(super) fn leave(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let sent_seen = sent_last(posts(app, id));
    let Some(read) = app.room.views.get_mut(id).and_then(|view| view.read.take()) else { return };
    // not found again yet: the place it was going back to
    if !app.state.desk.tabbed() || read.returning.is_some() {
        return;
    }
    // what is not read yet still is not
    let away_from = Some(read.unread.first().map_or(read.last, |first| first - 1));
    let place = Place { stuck: !read.away, sent_seen, away_from, ..Place::default() };
    let run = id.to_owned();
    tx.read_anchors(format!("{}/rows", list(id)), 1, move |app: &mut Snowkite, anchors, tx| {
        let top = anchors.first().and_then(|anchor| Some((anchor.key.strip_prefix("post-")?.to_owned(), anchor.local_offset)));
        if find_run(app, &run).is_some() {
            let (entry, offset) = top.unzip();
            // without a message at its top, nothing to go back to but its end
            let place = Place { stuck: place.stuck || entry.is_none(), entry, offset: offset.unwrap_or_default(), ..place };
            app.state.workspace.left_off.leave_place(&run_draft(&run), place);
        }
        tx.live_only();
    });
}

/// Goes to the place looked for, once the list is laid out.
fn find_place(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(place) = reading(app, id).and_then(|read| read.returning.take()) else { return };
    let all = posts(app, id);
    let mine = sent_last(all);
    // a message of the user's own since then brings it to its end
    if mine.is_some() && mine != place.sent_seen {
        return;
    }
    let away_from = place.away_from.unwrap_or(u64::MAX);
    let unread = all.iter().filter(|post| post.id > away_from && speaks(post)).map(|post| post.id).collect();
    let entry = place.entry.filter(|entry| all.iter().any(|post| post.id.to_string() == *entry));
    let Some(read) = reading(app, id) else { return };
    (read.away, read.unread) = (true, unread);
    match entry {
        Some(entry) => tx.scroll_to_anchor(ScrollAnchor::new(format!("{}/rows/post-{entry}", list(id)), place.offset)),
        // what was at the top is gone
        None => tx.scroll_to_instant(list(id), 0.0, 0.0),
    }
}

fn to_bottom(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if let Some(read) = reading(app, id) {
        read.unread.clear();
    }
    if app.look.choice().reduce_motion { tx.scroll_to_bottom_instant(list(id)) } else { tx.scroll_to_bottom(list(id)) }
}

/// Who said the passage selected, as in the conversation of a session.
fn said_by(app: &Snowkite, id: &str, selection: &TextSelection) -> Option<String> {
    let people = &app.room.views.get(id)?.people;
    conversation::one_author(selection, |text| {
        let post = text.path().split('/').find_map(|part| part.strip_prefix("post-")?.parse::<u64>().ok())?;
        message_of(app, posts(app, id).iter().find(|each| each.id == post)?, people).map(|message| (message.id, message.author))
    })
}

/// Where the messages of a run are of: what is quoted of them goes to its field.
fn source<'a>(draft: &'a str, name: &'a str) -> Source<'a> {
    Source { field: draft, name, session: None, named: true }
}

pub(super) fn thread(app: &Snowkite, shown: &Shown, cx: &mut Cx<Snowkite>) -> El {
    let (id, view) = (&shown.run.id, shown.view);
    let theme = &app.look.theme;
    let count = view.lines.len() + usize::from(!at_work(app, view).is_empty());
    let whole = col().key(format!("thread-{id}")).w_full().grow(1.0).min_h(0.0);
    // the same elements around the list whether the bar is there or not
    let whole = whole.child(col().w_full().children(view.find.as_ref().map(|find| find_bar(id, find, theme))));
    let region = |el: El| el.role("region").label(t().teams.salon.region).w_full().grow(1.0).min_h(0.0);
    if count == 0 {
        let words = &t().common.empty.group_feed;
        return whole.child(region(col().key(list(id))).justify_center().child(frames::empty(icons::message(), words.title, Some(words.text), theme)));
    }
    let owned = || id.clone();
    let (keyed, drawn, selecting) = (owned(), owned(), owned());
    let sources = conversation::Sources::default();
    let (across, heard, kept) = (sources.clone(), sources.clone(), sources);
    // what a row draws is told of the window by its own copy
    let (_, _) = (cx.window_focused(), cx.is_reduced_motion());
    let window = RefCell::new(cx.retype::<Snowkite>());
    let rows = col()
        .key("rows")
        .w_full()
        .max_w(app.look.choice().thread_width + 32.0)
        .px(16.0)
        .pt(14.0 - GAP)
        .pb(14.0)
        .selection_group(true)
        .selection_copy(move |selection| conversation::copied_across(selection, &across))
        .on_selection_change(move |app: &mut Snowkite, change, tx| {
            let (draft, name) = (run_draft(&selecting), find_run(app, &selecting).map(|run| run.team_name.clone()).unwrap_or_default());
            conversation::heard(app, source(&draft, &name), &list(&selecting), |app, selection| said_by(app, &selecting, selection), change, &heard, tx);
        })
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            GUESS,
            move |app: &Snowkite, at| {
                let post = app.room.views.get(&keyed).and_then(|view| view.lines.get(at)).map(Line::post);
                match post.and_then(|post| find_run(app, &keyed)?.feed.as_ref()?.get(post)) {
                    Some(post) => format!("post-{}", post.id).into(),
                    None => "typing".into(),
                }
            },
            move |app: &Snowkite, at| {
                // the links copied from a message are read in what was written
                if let Some(post) = app.room.views.get(&drawn).and_then(|view| posts(app, &drawn).get(view.lines.get(at)?.post()))
                    && let Some(text) = post.text.as_ref().filter(|text| text.contains("](") || text.contains("://"))
                {
                    kept.borrow_mut().insert(format!("post-{}", post.id), (at, text.clone()));
                }
                line(app, &drawn, at, &mut window.borrow_mut())
            },
        );
    let (keys, bottom, below, sized) = (list(id), owned(), owned(), owned());
    let here = cx.window_key().map(str::to_owned);
    let there = here.clone();
    let viewport = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::stick_bottom())
        .focusable(true)
        .focus_ring(2.0, -2.0, theme.colors.focus)
        .on_key(move |app: &mut Snowkite, event, tx| conversation::scroll_key(app, &keys, event, tx))
        .on_at_bottom_if(move |app: &mut Snowkite, at| {
            // on its way back where it was left
            let Some(read) = reading(app, &bottom).filter(|read| read.returning.is_none()) else { return false };
            let changed = read.away == at;
            read.away = !at;
            if at {
                read.unread.clear();
            }
            conversation::noted(app, &here, changed)
        })
        .on_scroll_tail_gap_if(BELOW, move |app: &mut Snowkite, far| {
            let changed = reading(app, &below).is_some_and(|read| std::mem::replace(&mut read.below, far) != far);
            conversation::noted(app, &there, changed)
        })
        .on_layout_tx(move |app: &mut Snowkite, rect, tx| {
            if let Some(read) = reading(app, &sized) {
                read.height = rect[3];
                if read.height > 0.0 && read.returning.is_some() {
                    return find_place(app, &sized, tx);
                }
            }
            tx.live_only();
        })
        .child(rows);
    let area = region(scroll_bar(&Kit::neutral(!theme.light), "room", &list(id), viewport));
    // pinned after the list: it comes and goes and the list stays where it is
    let latest = view.read.as_ref().filter(|read| read.below).map(|read| {
        let id = owned();
        let button = conversation::to_end(app, read.unread.len(), move |app, tx| to_bottom(app, &id, tx));
        row().pin(Some(0.0), None, Some(0.0), Some(sizes::SPACE_3)).justify_center().child(button)
    });
    whole.child(area).children(latest)
}

/// What the search marks in one line.
struct Marks<'a> {
    found: &'a [Found],
    current: Option<&'a Found>,
}

impl Marks<'_> {
    /// Marks a text shown as it is, the `block`th of its line.
    fn on(&self, block: usize, words: El, theme: &Theme) -> El {
        let found = self.of(block, theme);
        if found.is_empty() { words } else { words.text_highlights(found) }
    }

    /// The marks of the `block`th text of the line; the match in view is keyed "found", for the list to come to it.
    fn of(&self, block: usize, theme: &Theme) -> Vec<TextHighlight> {
        if self.found.is_empty() {
            return vec![];
        }
        let colors = MarkdownStyle::neutral(!theme.light).find_highlight_colors();
        let mark = |found: &Found| {
            if Some(found) == self.current { TextHighlight::new(found.range.clone(), colors.current_bg).key("found") } else { TextHighlight::new(found.range.clone(), colors.bg) }
        };
        self.found.iter().filter(|found| found.block == block).map(mark).collect()
    }
}

fn line(app: &Snowkite, id: &str, at: usize, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let (Some(run), Some(view)) = (find_run(app, id), app.room.views.get(id)) else { return el() };
    let Some(line) = view.lines.get(at) else { return typing(app, id, view, theme) };
    let Some(post) = run.feed.as_ref().and_then(|posts| posts.get(line.post())) else { return el() };
    let search = view.find.as_ref().map(|find| &find.search);
    let marks = Marks { found: search.map_or(&[], |search| search.in_row(at)), current: search.and_then(Search::current) };
    let drawn = match line {
        Line::Event(_) => event(app, id, view, post, &marks),
        Line::Unlock(_) => unlock(app, id, view, post, &marks),
        Line::Relay(_, takers) => relay(app, id, view, post, takers, true, &marks),
        Line::KoTaken(_, takers) => relay(app, id, view, post, takers, false, &marks),
        Line::Message { follows, .. } => return message(app, run, view, post, *follows, &marks, cx).pt(if *follows { 0.0 } else { GAP }),
    };
    col().w_full().pt(GAP).child(drawn)
}

/// Words in the middle, between two hairlines.
fn between(words: El, theme: &Theme) -> El {
    let hair = || el().grow(1.0).h(1.0).fill(theme.colors.panel_divider);
    row().w_full().gap(12.0).items_center().child(hair()).child(words.max_w_frac(0.8)).child(hair())
}

fn event_color(post: &TeamPost, theme: &Theme) -> Color {
    let c = &theme.colors;
    match post.kind {
        PostKind::Waits if post.text.as_ref().is_some_and(|text| !text.is_empty()) => c.peer,
        PostKind::Waits | PostKind::Late | PostKind::Blocked => c.permission,
        PostKind::Event => c.reply,
        PostKind::Failed | PostKind::Interrupted | PostKind::Halted | PostKind::Cut | PostKind::Ko => c.error,
        _ => c.text_faint,
    }
}

fn event(app: &Snowkite, id: &str, view: &View, post: &TeamPost, marks: &Marks) -> El {
    let theme = &app.look.theme;
    let ink = event_color(post, theme);
    let said = event_text(post, &view.people);
    let long = said.encode_utf16().count() > LONG_EVENT;
    let open = !long || view.unfolded.contains(&(post.id, 0)) || view.find.is_some();
    let shown = if open { said.clone() } else { cut_event(&said) };
    let whole = format!("{shown}  · {}", clock(app, post.at));
    let faded = Span::new(shown.len(), whole.len()).color(ink.alpha(0.8));
    let words = digits(rich(whole, vec![faded])).font(sizes::SMALL).color(ink).wrap().align(Align::Center);
    let words = marks.on(0, words, theme);
    if !long {
        return between(words, theme);
    }
    let c = &theme.colors;
    let body = row().key(format!("fold-{}", post.id)).px(6.0).py(2.0).radius(sizes::RADIUS_SM).cursor(Cursor::Pointer).hover_fill(c.tint_1).focus_ring(2.0, 0.0, c.focus);
    let body = body.child(words.shrink().min_w(0.0)).help(if open { t().teams.salon.show_less } else { t().teams.salon.show_more });
    between(headless::Button::new(body).label(said).on_press(fold(id, post.id, 0)).build().expanded(open), theme)
}

/// Its start, up to a whole word.
fn cut_event(said: &str) -> String {
    let start: String = said.chars().take(CUT_EVENT).collect();
    let whole = start.rfind(char::is_whitespace).filter(|at| *at > CUT_EVENT / 2).map_or(start.as_str(), |at| &start[..at]);
    format!("{}…", whole.trim_end())
}

/// Folds or unfolds a part of what a post says.
fn fold(run: &str, post: u64, part: usize) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    let run = run.to_owned();
    move |app: &mut Snowkite, _: &mut Tx| {
        if let Some(view) = app.room.views.get_mut(&run)
            && !view.unfolded.remove(&(post, part))
        {
            view.unfolded.insert((post, part));
        }
    }
}

/// The mark of someone of the run.
pub(super) fn face(key: &str, person: &Person, size: MarkSize, theme: &Theme) -> El {
    session_face(key, &person.name, &[&person.job], size, person.script.is_some(), None, theme)
}

/// A step named in a line: it opens what the step has.
fn chip(app: &Snowkite, id: &str, view: &View, post: &TeamPost, step: &str, name: El) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let key = format!("chip-{}-{step}", post.id);
    let person = view.people.iter().find(|person| person.id == step);
    let mark = person.map(|person| face(&format!("{key}-mark"), person, MarkSize::Xs, theme));
    let body =
        row().key(key).h(22.0).pl(4.0).pr(8.0).gap(4.0).items_center().radius(sizes::RADIUS_SM).fill(c.panel_raised).children(mark).child(name.font(sizes::SMALL).color(c.text));
    let label = person.map_or_else(|| step.to_owned(), |person| person.name.clone());
    match person.filter(|person| person.session.is_some() || person.script.is_some()) {
        Some(person) => {
            let body = body.cursor(Cursor::Pointer).hover_fill(c.panel_raised.mix(c.text, 0.1)).focus_ring(2.0, 2.0, c.focus).help(person.opens());
            headless::Button::new(body).label(label).description(person.opens()).on_press(open_person(id, step)).build()
        }
        None => body,
    }
}

fn chips(app: &Snowkite, id: &str, view: &View, post: &TeamPost, steps: &[String], marks: &Marks) -> Vec<El> {
    let name = |at: usize, step: &String| marks.on(at + 1, text(names(&view.people, std::slice::from_ref(step))), &app.look.theme);
    steps.iter().enumerate().map(|(at, step)| chip(app, id, view, post, step, name(at, step))).collect()
}

fn unlock(app: &Snowkite, id: &str, view: &View, post: &TeamPost, marks: &Marks) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let line = row().w_full().flex_wrap().items_center().gap(6.0).px(12.0).py(8.0).radius(sizes::RADIUS_MD).border(1.0, c.panel_line);
    let words = marks.on(0, text(t().teams.salon.unlocked).font(sizes::SMALL).color(c.text_muted), theme);
    let time = digits(text(clock(app, post.at)).font(sizes::SMALL).color(c.text_faint));
    line.child(icons::sized(icons::lock_open(), sizes::ICON_SM).color(c.reply))
        .child(words)
        .children(chips(app, id, view, post, post.members.as_deref().unwrap_or_default(), marks))
        .child(el().grow(1.0))
        .child(time)
}

/// A step that ended, or gave a KO, and those that take over.
fn relay(app: &Snowkite, id: &str, view: &View, post: &TeamPost, takers: &[String], done: bool, marks: &Marks) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams;
    let ink = c.text_faint;
    let said = |block: usize, words: String| marks.on(block, text(words).font(sizes::SMALL).color(ink), theme);
    let (icon, tone, first) = if done {
        (icons::check(), c.reply, event_text(post, &view.people))
    } else {
        (icons::turn_left(), c.error, (words.salon.ko_taken)(&names(&view.people, &[post.from.clone().unwrap_or_default()])))
    };
    let line = row().flex_wrap().justify_center().items_center().gap(6.0).child(icons::sized(icon, sizes::ICON_XS).color(tone)).child(said(0, format!("{first} ·")));
    let line = line.children(chips(app, id, view, post, takers, marks)).child(said(takers.len() + 1, (words.pipes.takes_over)(takers.len() as f64)));
    between(line.child(digits(text(format!("· {}", clock(app, post.at))).font(sizes::SMALL)).color(ink.alpha(0.8))), theme)
}

fn message(app: &Snowkite, run: &TeamRun, view: &View, post: &TeamPost, follows: bool, marks: &Marks, cx: &mut Cx<Snowkite>) -> El {
    let Some(said) = message_of(app, post, &view.people) else { return el() };
    let theme = &app.look.theme;
    let c = &theme.colors;
    let id = &run.id;
    let mine = is_mine(post);
    let person = view.people.iter().find(|person| !mine && Some(&person.id) == post.from.as_ref());
    let opens = person.filter(|person| person.session.is_some() || person.script.is_some());
    let time = |size: f32| digits(text(clock(app, post.at)).font(TextStyle::new(size, sizes::REGULAR).lh(size * sizes::LEADING)).color(c.text_faint));
    let name = said.author.clone();

    let side = if follows {
        // the time comes with the pointer
        row().w(36.0).pt(4.0).justify_center().child(time(sizes::TEXT_2XS).wrap().align(Align::Center).group_opacity(0.0, 1.0))
    } else {
        let mark = match person {
            Some(person) => face(&format!("mark-{}", post.id), person, MarkSize::Lg, theme),
            None if mine => agent_mark(icons::person(), c.error, MarkSize::Lg, None),
            None => agent_mark(icons::agent(), c.text_muted, MarkSize::Lg, None),
        };
        let body = el().key(format!("who-{}", post.id)).size(36.0, 36.0).radius(10.8).child(mark);
        match opens {
            Some(person) => {
                let body = body.cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).help(person.opens());
                headless::Button::new(body).label(person.opens()).on_press(open_person(id, &person.id)).build()
            }
            None => body.a11y_hidden(),
        }
    };

    let mut body = col().grow(1.0).min_w(0.0).gap(2.0);
    if !follows {
        let mut name = marks.on(0, text(name).font(sizes::STRONG).color(c.text), theme);
        if let Some(person) = opens {
            name = name.key(format!("name-{}", post.id)).cursor(Cursor::Pointer).on_press(open_person(id, &person.id));
        }
        body = body.child(row().w_full().gap(8.0).items_baseline().child(name).child(time(sizes::TEXT_XS)));
    }
    let draft = run_draft(id);
    let of = source(&draft, &run.team_name);
    if is_script(post, &view.people) {
        let key = prose_key(id, post);
        // whole while the search is open, so that what it found is in sight
        let whole = view.find.is_some();
        body = body.child(col().w_full().pt(4.0).child(match post_outcome(run, post) {
            Some(outcome) => script::result(&key, outcome, marks.of(1, theme), whole, theme),
            None => script::written(&key, &said.text, marks.of(1, theme), whole, theme),
        }));
    } else {
        let parts = parts(app, id, post, &said, &view.people);
        if !parts.is_empty() {
            let called = called(app, &view.people);
            let lead = lead_of(app, id);
            let mut first = 1;
            let words = parts.iter().enumerate().map(|(at, (key, part))| {
                let start = first;
                if !marks.found.is_empty() {
                    first += texts(app, key, part).len();
                }
                let found = marks.found.iter().filter(|found| (start..first).contains(&found.block));
                let found = found.map(|found| Mark { block: found.block - start, range: found.range.clone(), current: Some(found) == marks.current });
                let prose = Prose::new(key, part).mentions(&called).paths(mine).marks(found);
                let prose = if let Some(lead) = &lead { prose.run_in(lead) } else { prose };
                long(app, id, view, (post.id, at), part, prose.build(app)).pt(if at > 0 { 14.0 } else { 0.0 })
            });
            let words = col().w_full().min_w(0.0).children(words.collect::<Vec<_>>());
            body = body.child(message::layer(app, of, Some(&said), words, cx));
        }
    }
    body = body.children(sent(app, run, view, post, person, cx));
    // the server keeps so much of a report: the rest is where it was written
    let rest = post.cut.then(|| view.people.iter().find(|person| person.id == post.from.as_deref().unwrap_or(LEAD))).flatten();
    if let Some(from) = rest {
        let words = (t().teams.salon.continues)(&from.name);
        let reaches = from.session.is_some() || from.script.is_some();
        let line = row().key(format!("rest-{}", post.id)).w_fit().mt(4.0).gap(4.0).items_center().radius(sizes::RADIUS_XS).hover_group().focus_ring(2.0, 2.0, c.focus);
        let line = line.child(more(&words, theme)).child(icons::sized(icons::chevron_right(), sizes::ICON_XS).color(c.text_muted).group_color(c.text));
        let line = if reaches { line.cursor(Cursor::Pointer) } else { line };
        body = body.child(headless::Button::new(line).label(words).disabled(!reaches).on_press(open_person(id, &from.id)).build());
    }
    let buttons = row().pin(None, Some(0.0), Some(0.0), None).radius(sizes::RADIUS_MD).fill(c.field).group_opacity(0.0, 1.0);
    let buttons = buttons.child(message::buttons(app, of, &said, true, cx));
    row().w_full().gap(12.0).items_start().hover_group().hover_group_focus().child(side).child(body).child(buttons)
}

/// What goes with a message: what the user gave, a page, a card of what was done, pictures made, files.
fn sent(app: &Snowkite, run: &TeamRun, view: &View, post: &TeamPost, person: Option<&Person>, cx: &mut Cx<Snowkite>) -> Vec<El> {
    // what is posted in a room is kept on this computer, whoever sent it
    let here = "";
    let key = format!("file-{}-{}", run.id, post.id);
    let mut all = vec![];
    let apart = |body: El| col().w_full().min_w(0.0).py(sizes::SPACE_2).child(body);
    if let Some(images) = post.images.as_ref().filter(|images| !images.is_empty()) {
        all.push(apart(media::user_pictures(app, &format!("pictures-{}-{}", run.id, post.id), here, images).justify_start()));
    }
    if let Some(given) = post.uploads.as_ref().filter(|given| !given.is_empty()) {
        let cards = given.iter().enumerate().map(|(at, file)| conversation::given(app, &format!("{key}-given-{at}"), here, file, text(file.name.clone())));
        all.push(apart(row().w_full().flex_wrap().items_start().gap(sizes::SPACE_2).children(cards.collect::<Vec<_>>())));
    }
    if let Some(page) = &post.page {
        let copy = page_copy(page.bundle.as_deref(), page.stored.as_deref(), here);
        let title = conversation::page_title(&page.title, &page.url);
        // its link opens beside the room, in the panel of the session that leads
        let lead = lead_of(app, &run.id).unwrap_or_default();
        all.push(apart(conversation::published(app, &key, &lead, copy, &page.url, &title, text(title.clone()))));
    }
    let files = post.files.as_deref().unwrap_or_default();
    if let Some(card) = &post.result {
        let version = view.cards.get(&post.id).copied().unwrap_or(ResultVersion { version: 1, replaced: false });
        all.push(apart(result::card(app, here, &key, files, card, version)));
    } else if let Some(generated) = post.generated.as_ref().filter(|_| !files.is_empty()) {
        let session = person.and_then(|person| person.session.as_deref()).unwrap_or(here);
        all.push(apart(media::sent_pictures(app, cx, &key, session, files, generated)));
    } else if files.len() > 1 && files.iter().all(result::is_visual) {
        all.push(apart(result::strip(app, here, &key, files, &[])));
    } else if !files.is_empty() {
        let caption = post.text.as_deref().unwrap_or_default();
        let cards = files.iter().enumerate().map(|(at, file)| conversation::sent(app, &format!("{key}-{at}"), here, file, caption));
        all.push(apart(row().w_full().flex_wrap().items_start().gap(sizes::SPACE_2).children(cards.collect::<Vec<_>>())));
    }
    all
}

/// The words of a small button under a message.
fn more(words: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    text(words.to_owned()).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD).lh(18.0)).color(c.text_muted).group_color(c.text)
}

/// A part of a message, folded when it is long: not while a search looks in it, nor once the keyboard is in it.
fn long(app: &Snowkite, id: &str, view: &View, (post, at): (u64, usize), words: &str, body: El) -> El {
    let theme = &app.look.theme;
    let whole = col().key(format!("part-{post}-{at}")).w_full().min_w(0.0);
    let searching = view.find.is_some();
    if words.encode_utf16().count() <= LONG || searching {
        return whole.child(body);
    }
    let open = view.unfolded.contains(&(post, at));
    let said = if open { t().teams.salon.show_less } else { t().teams.salon.show_more };
    let button = row().key(format!("fold-{post}-{at}")).w_fit().radius(sizes::RADIUS_XS).hover_group().cursor(Cursor::Pointer).focus_ring(2.0, 2.0, theme.colors.focus);
    let button = headless::Button::new(button.child(more(said, theme))).label(said).on_press(fold(id, post, at)).build().expanded(open);
    let run = id.to_owned();
    let body = col().w_full().child(body).on_focus_within_change(move |app: &mut Snowkite, within, tx: &mut Tx| {
        if within
            && tx.focus_visible()
            && let Some(view) = app.room.views.get_mut(&run)
        {
            view.unfolded.insert((post, at));
        }
    });
    let body = if open { body } else { body.max_h(FOLDED).clip_soft(0.0).mask_fade_y(0.0, FOLDED * 0.3) };
    whole.gap(2.0).child(body).child(button)
}

/// Who is at work, and three dots that beat.
fn typing(app: &Snowkite, id: &str, view: &View, theme: &Theme) -> El {
    let c = &theme.colors;
    let people = at_work(app, view);
    let names: Vec<String> = people.iter().map(|person| person.name.clone()).collect();
    let said = (t().teams.salon.typing)(&names);
    let shown = people.len().min(3);
    let faces = people.iter().take(3).enumerate().map(|(at, person)| {
        let (size, side) = if shown == 1 { (MarkSize::Lg, 36.0) } else { (MarkSize::Sm, 20.0) };
        // one alone, two on a diagonal, three in a triangle
        let (x, y) = match (shown, at) {
            (1, _) => (0.0, 0.0),
            (2, 0) => (0.0, 16.0),
            (2, _) => (16.0, 0.0),
            (_, 0) => (8.0, 16.0),
            (_, 1) => (0.0, 0.0),
            _ => (16.0, 0.0),
        };
        let mark = face(&format!("typing-{}-mark", person.id), person, size, theme);
        // the ground of the card between two faces that overlap
        let body = el().key(format!("typing-{}", person.id)).absolute(x, y).size(side, side).radius(side * 0.3).fill(c.work).cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus);
        headless::Button::new(body.help(person.opens()).child(mark)).label(person.opens()).on_press(open_person(id, &person.id)).build()
    });
    let dot = |at: usize| dot(c.text_muted).looping(beat(at as f64 * 0.15));
    let line = row().grow(1.0).min_w(0.0).gap(8.0).items_center();
    let line = line.child(text(said.clone()).font(sizes::BODY).color(c.text_muted).wrap().shrink().min_w(0.0)).child(row().gap(4.0).a11y_hidden().children((0..3).map(dot)));
    let faces = el().size(36.0, 36.0).children(faces.collect::<Vec<_>>());
    row().w_full().pt(GAP).gap(12.0).items_center().child(faces).child(line.role("status").label(said).live_region(LiveRegion::Polite))
}
