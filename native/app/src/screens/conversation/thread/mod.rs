//! The conversation of each session shown: a list that follows its end, with the Markdown of the rows in view, and the search over it.

use atrium_core::state::thread::search::{Found, Search};
use std::collections::HashMap;

use atrium_core::state::thread::feed::Notice;
use atrium_core::state::{Change, Item, Kind, Row, desk, store, thread};
use rune::tok::{self, type_};
use rune::{Color, Cx, El, GrowthSpec, Key, KeyEvent, ScrollSpec, TextEdit, TextHighlight, Tx, col, row, text, text_input};
use rune_kit::markdown::{Block, Dialect, Highlight, Rendered, parse_cached_with};
use rune_kit::{Kit, Markdown, MarkdownStyle, scroll_bar};

use crate::screens::window::out;
use crate::{Atrium, Panel, Place};

/// Quotes and lists nested deeper than this are shown as written: each level takes room from the next, and a few
/// dozen leave none for the words.
const MAX_NESTING: usize = 40;
/// What a row not built yet counts for in the scroll bar, until it is.
const GUESS: f32 = 120.0;
/// Rune's theme has no colour of its own for what failed.
const DANGER: u32 = 0xff6b6b;

#[derive(Default)]
pub struct Thread {
    /// by session
    views: HashMap<String, View>,
}

/// Where one conversation is read.
#[derive(Default)]
struct View {
    /// scrolled away from the end: the button back to it is shown
    away: bool,
    /// how many rows there were at the last change
    rows: usize,
    /// the search bar, when it is open
    find: Option<Find>,
}

struct Find {
    edit: TextEdit,
    search: Search,
    /// the texts each row shows, read when the bar opens and as rows change
    shown: Vec<Vec<String>>,
}

/// The key of the list of one conversation: each has its own, which opens at its end.
fn list(session: &str) -> String {
    format!("feed-{session}")
}

impl Thread {
    fn find(&self, session: &str) -> Option<&Find> {
        self.views.get(session)?.find.as_ref()
    }

    fn find_mut(&mut self, session: &str) -> Option<&mut Find> {
        self.views.get_mut(session)?.find.as_mut()
    }

    fn close_find(&mut self, session: &str) {
        if let Some(view) = self.views.get_mut(session) {
            view.find = None;
        }
    }
}

/// How many rows a conversation draws: the message being written is one more.
fn count(app: &Atrium, session: &str) -> usize {
    app.state.rows(session).len() + usize::from(app.state.writing(session).is_some())
}

impl Place for Thread {
    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        match change {
            // the search is of the conversation left behind: it closes with it
            Change::Desk(desk::Change::Shown) => app.thread.views.retain(|id, _| app.state.desk.held().contains(id)),
            Change::Thread(thread::Change::Rows(id, from)) => {
                // asked before reading: the new message may hold the first match
                let looking = app.thread.find(id).is_some_and(|find| find.search.current().is_some());
                reread(app, id, *from);
                // a message of the user's own brings the view back down, as the page does, unless a match is
                // being looked at
                let rows = app.state.rows(id).len();
                let own = rows.checked_sub(1).is_some_and(|last| matches!(drawn(app, id, last), Some(Drawn::User(_))));
                let view = app.thread.views.entry(id.clone()).or_default();
                let sent = rows > view.rows && own;
                view.rows = rows;
                if sent && !looking {
                    tx.scroll_to_bottom(list(id));
                }
            }
            Change::Store(store::Change::Writing(id)) => reread(app, id, app.state.rows(id).len()),
            _ => {}
        }
    }

    /// The search shortcut, and Escape to close its bar, for the conversation that has the keyboard.
    fn key(app: &mut Atrium, event: &KeyEvent, tx: &mut Tx) -> bool {
        if app.part.is_some() {
            return false;
        }
        let Some(id) = out::session_of(tx.window_key()).or(app.state.opened()).map(str::to_owned) else { return false };
        match event.key {
            Key::Command('f') => open(app, &id, tx),
            Key::Escape if app.thread.find(&id).is_some() => app.thread.close_find(&id),
            _ => return false,
        }
        true
    }
}

impl Panel for Thread {
    fn of(app: &Atrium, id: &str, _: &mut Cx<Atrium>) -> El {
        let dark = !app.look.theme.light;
        let (session, bottom) = (id.to_owned(), id.to_owned());
        let rows = col().key("rows").w_full().px(12.0).py(12.0).gap(12.0).selection_group(true).growth(GrowthSpec::default()).virtual_rows(
            count(app, id),
            GUESS,
            |_: &Atrium, i| format!("row-{i}").into(),
            move |app: &Atrium, i| said(app, &session, i, dark),
        );
        let viewport = col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::stick_bottom())
            .on_at_bottom(move |app: &mut Atrium, at| app.thread.views.entry(bottom.clone()).or_default().away = !at)
            .child(rows);
        let area = scroll_bar(&Kit::neutral(dark), "conversation", &list(id), viewport).role("region").label("Conversation").w_full().grow(1.0).min_h(0.0);
        // the same elements around the list whether the button is there or not: a list that moved in the
        // tree would be a new one, which opens at its end
        let mut all = col().key("feed").w_full().grow(1.0).min_h(0.0).child(bar(app, id, dark)).child(area);
        if app.thread.views.get(id).is_some_and(|view| view.away) {
            let t = tok::theme(dark);
            let session = id.to_owned();
            let latest = row()
                .key("latest")
                .role("button")
                .label("Jump to the latest message")
                .focusable(true)
                .px(12.0)
                .py(6.0)
                .radius(14.0)
                .fill(t.separator)
                .on_press(move |_: &mut Atrium, tx: &mut Tx| tx.scroll_to_bottom(list(&session)))
                .child(text("Latest ↓").font(type_::LABEL).color(t.text_secondary));
            all = all.child(row().w_full().justify_center().py(4.0).child(latest));
        }
        all
    }
}

/// A file a session sent, shown in its conversation and in the room of a run.
pub fn sent_file(_: &Atrium, _session: &str, _path: &str, _: &mut Cx<Atrium>) -> El {
    col()
}

/// The thread of one of a session's own agents.
pub fn agent(_: &Atrium, _session: &str, _agent: &str, _: &mut Cx<Atrium>) -> El {
    col()
}

fn dialect() -> Dialect {
    Dialect::new().html_as_text(true)
}

/// Too nested to be drawn as blocks: shown as written.
fn too_deep(source: &str) -> bool {
    // parsed once: the view reads the same cache
    deeper_than(&parse_cached_with(source, dialect()), MAX_NESTING)
}

/// The diagrams Rune draws: their source is not on screen.
fn diagrams<'a>(blocks: &'a [Block], found: &mut Vec<&'a str>) {
    for block in blocks {
        match block {
            Block::Mermaid(code) if rune_kit::mermaid::supported(code) => found.push(code),
            Block::Quote(inside) => diagrams(inside, found),
            Block::List { items, .. } => items.iter().for_each(|item| diagrams(item, found)),
            _ => {}
        }
    }
}

/// One line for a run of tool calls: the last one.
fn command(tool: &str, detail: &str) -> String {
    format!("{tool} {}", detail.replace('\n', " "))
}

/// What follows the command: how many calls, how many failed.
fn counts(count: usize, failed: usize) -> String {
    let mut counts = String::new();
    if count > 1 {
        counts += &format!(" · {count} actions");
    }
    if failed > 0 {
        counts += &format!(" · {failed} failed");
    }
    counts.trim_start().to_owned()
}

fn error(message: &str) -> String {
    format!("Error: {message}")
}

/// What this list draws of an entry.
enum Drawn<'a> {
    User(&'a str),
    Say(&'a str),
    /// a run of tool calls, or one on its own: `tool` and `detail` are the last one's
    Actions {
        count: usize,
        failed: usize,
        tool: &'a str,
        detail: &'a str,
    },
    Error(&'a str),
    /// the kinds that have no drawing yet
    Nothing,
}

/// None past the last entry: the message being written.
fn drawn<'a>(app: &'a Atrium, session: &str, index: usize) -> Option<Drawn<'a>> {
    let items = app.state.items(session);
    let calls = |all: &[usize]| {
        let call = |at: usize| match &items[at] {
            Item { kind: Kind::Tool(call), .. } => Some(call),
            _ => None,
        };
        let failed = all.iter().filter(|&&at| call(at).is_some_and(|call| call.ok == Some(false))).count();
        all.last().and_then(|&at| call(at)).map_or(Drawn::Nothing, |last| Drawn::Actions { count: all.len(), failed, tool: &last.tool, detail: &last.detail })
    };
    Some(match app.state.rows(session).get(index)? {
        Row::Tools(all) => calls(all),
        Row::Action(at) => calls(&[*at]),
        Row::Item(at) => match &items[*at].kind {
            Kind::User { text, .. } => Drawn::User(text),
            Kind::Assistant { text, .. } => Drawn::Say(text),
            Kind::Notice(Notice::Error(message)) => Drawn::Error(message),
            _ => Drawn::Nothing,
        },
        Row::Pictures(_) => Drawn::Nothing,
    })
}

/// The texts row `index` shows, in the order they are read: what is searched. A block of Markdown keeps its place,
/// empty when it shows no text, since it is by its place that a match is marked.
fn shown(app: &Atrium, session: &str, index: usize) -> Vec<String> {
    let markdown = |source: &str| {
        if too_deep(source) {
            return vec![source.to_owned()];
        }
        let blocks = parse_cached_with(source, dialect());
        let mut drawn = vec![];
        diagrams(&blocks, &mut drawn);
        Rendered::new_with(source, dialect()).texts().map(|text| if drawn.contains(&text) { String::new() } else { text.to_owned() }).collect()
    };
    match drawn(app, session, index) {
        Some(Drawn::User(said)) => vec![said.to_owned()],
        Some(Drawn::Say(said)) => markdown(said),
        Some(Drawn::Actions { count, failed, tool, detail }) => vec![command(tool, detail), counts(count, failed)],
        Some(Drawn::Error(message)) => vec![error(message)],
        Some(Drawn::Nothing) => vec![],
        None => app.state.writing(session).map(markdown).unwrap_or_default(),
    }
}

/// Brings the search up to date: the rows from `from` on changed.
fn reread(app: &mut Atrium, session: &str, from: usize) {
    let Some(read) = app.thread.find(session).map(|find| find.shown.len()) else { return };
    let count = count(app, session);
    let from = from.min(count).min(read);
    let fresh: Vec<_> = (from..count).map(|index| shown(app, session, index)).collect();
    if let Some(find) = app.thread.find_mut(session) {
        find.shown.truncate(from);
        find.shown.extend(fresh);
        find.search.read(from, &find.shown);
    }
}

/// Opens the bar, or goes back to it: the words already there are selected, to be typed over.
fn open(app: &mut Atrium, session: &str, tx: &mut Tx) {
    if app.thread.find(session).is_none() {
        app.thread.views.entry(session.to_owned()).or_default().find = Some(Find { edit: TextEdit::default(), search: Search::default(), shown: vec![] });
        reread(app, session, 0);
    }
    if let Some(find) = app.thread.find_mut(session) {
        let end = find.edit.text.len();
        find.edit.set_selection(0, end);
    }
    tx.focus_in(format!("s-{session}"), "query", false);
}

/// Brings the match in view to the middle of the conversation, building its row if it is far away.
fn reveal(app: &Atrium, session: &str, tx: &mut Tx) {
    if let Some(found) = app.thread.find(session).and_then(|find| find.search.current()) {
        tx.scroll_center_in(list(session), format!("row-{}/found", found.row));
    }
}

fn typed(app: &mut Atrium, session: &str, tx: &mut Tx) {
    if let Some(find) = app.thread.find_mut(session) {
        find.search.seek(&find.edit.text, &find.shown);
    }
    reveal(app, session, tx);
}

fn step(app: &mut Atrium, session: &str, forward: bool, tx: &mut Tx) {
    if let Some(find) = app.thread.find_mut(session) {
        find.search.step(forward);
    }
    reveal(app, session, tx);
}

/// Enter and Shift+Enter in the field go to the next match and the previous one, Escape closes the bar.
fn field_key(app: &mut Atrium, session: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    // during a composition, Enter and Escape are its own
    if app.thread.find(session).is_none_or(|find| find.edit.preedit().is_some()) {
        return false;
    }
    match event.key {
        Key::Enter => step(app, session, !event.mods.shift, tx),
        Key::Escape => app.thread.close_find(session),
        _ => return false,
    }
    true
}

fn button(key: &'static str, label: &'static str, words: &'static str, dark: bool, press: impl Fn(&mut Atrium, &mut Tx) + 'static) -> El {
    let t = tok::theme(dark);
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .px(8.0)
        .py(4.0)
        .radius(8.0)
        .on_press(press)
        .child(text(words).font(type_::LABEL).color(t.text_secondary).a11y_hidden())
}

/// The search bar, or the button that opens it: the same height, so that nothing under it moves.
fn bar(app: &Atrium, session: &str, dark: bool) -> El {
    let t = tok::theme(dark);
    let line = row().key("find").w_full().h(40.0).px(12.0).gap(8.0).items_center().justify_end();
    // each handler keeps its own copy of the session
    let of = || session.to_owned();
    let Some(find) = app.thread.find(session) else {
        let id = of();
        return line.child(button("open-search", "Search the conversation", "Search", dark, move |app, tx| open(app, &id, tx)));
    };
    let count = match find.search.position() {
        Some((at, all)) => format!("{at} of {all}"),
        None if find.edit.text.trim().is_empty() => String::new(),
        None => "No results".to_owned(),
    };
    let (edited, changed, keys, previous, next, close) = (of(), of(), of(), of(), of(), of());
    let field = text_input(&find.edit, type_::BODY)
        .key("query")
        .label("Search the conversation")
        .w_full()
        .single_line()
        .on_edit_opt(move |app: &mut Atrium| app.thread.find_mut(&edited).map(|find| &mut find.edit))
        .on_input_change(move |app, tx| typed(app, &changed, tx));
    line.role("search")
        .label("Search the conversation")
        .child(col().grow(1.0).min_w(0.0).px(8.0).py(4.0).radius(8.0).fill(t.separator).on_key_preview(move |app, event, tx| field_key(app, &keys, event, tx)).child(field))
        .child(col().key("found-status").role("status").label(count.clone()).child(text(count).key("found-count").font(type_::LABEL).color(t.text_secondary).a11y_hidden()))
        .child(button("found-previous", "Previous result", "↑", dark, move |app, tx| step(app, &previous, false, tx)))
        .child(button("found-next", "Next result", "↓", dark, move |app, tx| step(app, &next, true, tx)))
        .child(button("found-close", "Close the search", "✕", dark, move |app, _| app.thread.close_find(&close)))
}

/// What to mark in one row.
struct Marks<'a> {
    found: &'a [Found],
    current: Option<&'a Found>,
}

impl Marks<'_> {
    /// Marks a text shown as it is: the `block`th of its row.
    fn on(&self, block: usize, words: El, dark: bool) -> El {
        if self.found.is_empty() {
            return words;
        }
        let colors = MarkdownStyle::neutral(dark).find_highlight_colors();
        words.text_highlights(self.found.iter().filter(|found| found.block == block).map(|found| {
            if Some(found) != self.current {
                return TextHighlight::new(found.range.clone(), colors.bg);
            }
            let mark = TextHighlight::new(found.range.clone(), colors.current_bg).key("found");
            match colors.current_ring {
                Some((color, width)) => mark.ring(color, width),
                None => mark,
            }
        }))
    }

    /// The same marks as places in the Markdown they were read from.
    fn in_source(&self, source: &str) -> Vec<(Vec<std::ops::Range<usize>>, Highlight)> {
        if self.found.is_empty() {
            return vec![];
        }
        let rendered = Rendered::new_with(source, dialect());
        self.found
            .iter()
            .map(|found| {
                let paint = if Some(found) == self.current { Highlight::current().key("found") } else { Highlight::new() };
                (rendered.source_ranges(source, found.block, found.range.clone()), paint)
            })
            .collect()
    }
}

/// A row, told as one to a screen reader. The one after the last is the message being written.
fn said(app: &Atrium, session: &str, index: usize, dark: bool) -> El {
    let t = tok::theme(dark);
    let article = |label: String| row().role("article").label(label).w_full();
    let search = app.thread.find(session).map(|find| &find.search);
    let marks = Marks { found: search.map_or(&[], |search| search.in_row(index)), current: search.and_then(Search::current) };
    match drawn(app, session, index) {
        Some(Drawn::User(said)) => {
            let bubble = col().key(format!("said-{index}")).min_w(0.0).shrink().px(12.0).py(8.0).radius(10.0).fill(t.separator).child(marks.on(
                0,
                text(said.to_owned()).font(type_::BODY).color(t.text).selectable(true).wrap().wrap_anywhere(),
                dark,
            ));
            article(format!("You: {said}")).justify_end().pl(64.0).child(bubble)
        }
        Some(Drawn::Say(said)) => article("Answer".into()).child(markdown(index, said, false, &marks, dark)),
        Some(Drawn::Actions { count, failed, tool, detail }) => {
            let command = command(tool, detail);
            let counts = counts(count, failed);
            let color = if failed > 0 { Color::srgb(DANGER) } else { t.text_secondary };
            // one line: a long command is cut, what follows it is not
            let label = if counts.is_empty() { command.clone() } else { format!("{command} {counts}") };
            let line = article(label).child(col().min_w(0.0).shrink().child(marks.on(0, text(command).font(type_::LABEL).color(color).max_lines(1), dark)));
            if counts.is_empty() {
                return line;
            }
            line.child(row().key(format!("counts-{index}")).pl(4.0).child(marks.on(1, text(counts).font(type_::LABEL).color(color), dark)))
        }
        Some(Drawn::Nothing) => col(),
        Some(Drawn::Error(message)) => {
            let said = error(message);
            article(said.clone()).child(col().key(format!("failed-{index}")).w_full().min_w(0.0).child(marks.on(
                0,
                text(said).font(type_::BODY).color(Color::srgb(DANGER)).selectable(true).wrap().wrap_anywhere(),
                dark,
            )))
        }
        None => match app.state.writing(session) {
            Some(now) => article("Answer being written".into()).child(markdown(index, now, true, &marks, dark)),
            None => col(),
        },
    }
}

/// Whether quotes and lists go on more than `levels` under these blocks. Never calls itself more than that.
fn deeper_than(blocks: &[Block], levels: usize) -> bool {
    blocks.iter().any(|block| match block {
        Block::Quote(inside) => levels == 0 || deeper_than(inside, levels - 1),
        Block::List { items, .. } => levels == 0 || items.iter().any(|item| deeper_than(item, levels - 1)),
        _ => false,
    })
}

/// Raw HTML is shown as the text it is, as the page does.
/// The key is the row's: the message being written keeps it when it is said, so nothing blinks and a selection stays.
fn markdown(index: usize, source: &str, writing: bool, marks: &Marks, dark: bool) -> El {
    if too_deep(source) {
        let written = text(source.to_owned()).font(type_::BODY).color(tok::theme(dark).text).selectable(true).wrap().wrap_anywhere();
        return col().key(format!("md-{index}")).w_full().min_w(0.0).child(marks.on(0, written, dark));
    }
    let view = Markdown::new(source)
        .key(format!("md-{index}"))
        .dialect(dialect())
        .highlights(marks.in_source(source))
        .selectable(true)
        .streaming(writing)
        .streaming_motion(false)
        // its menu would open an address this filter refuses
        .link_menu(false)
        .on_link_tx(|_: &mut Atrium, url, tx| {
            // a message is not trusted with more than the browser: no file, no other application
            if url.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
                // refused by the system: nothing to add, the link stays where it is
                let _ = tx.open_url(url);
            }
        })
        .render(&MarkdownStyle::neutral(dark))
        // each message would be a selection of its own: without that it is part of the conversation's
        .selection_group(false);
    col().w_full().min_w(0.0).child(view)
}
#[cfg(test)]
mod tests {
    use crate::{Atrium, app};
    use atrium_core::net::link::{self, Link, News};
    use atrium_core::protocol;
    use futures::channel::mpsc::unbounded;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};
    use serde_json::{Value, json};

    type Window = Runtime<Atrium>;

    /// The window on session "a", with `events` as its log.
    fn window(events: Vec<Value>) -> Window {
        let (outbox, _) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (_, news) = unbounded();
        let mut rt = app(Atrium::new(outbox, news, None, None)).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        rt.set_wheel_glide(false);
        let session = |id: &str| json!({ "id": id, "name": id, "title": "Work", "state": "wait" });
        server(&mut rt, json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
        server(&mut rt, log("a", events));
        rt
    }

    fn log(id: &str, events: Vec<Value>) -> Value {
        let events: Vec<Value> = events.into_iter().enumerate().map(|(i, ev)| json!({ "seq": i + 1, "ev": ev })).collect();
        json!({ "t": "log", "sessionId": id, "events": events })
    }

    fn say(text: &str) -> Value {
        json!({ "k": "say", "who": "chef", "text": text })
    }

    fn start(text: &str) -> Value {
        json!({ "k": "start", "text": text })
    }

    fn long(rows: usize) -> Vec<Value> {
        (0..rows).map(|i| say(&format!("## Part {i}\n\n- one\n- two"))).collect()
    }

    /// Enough frames for measures, springs and glides to come to rest.
    fn draw(rt: &mut Window) {
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
    }

    /// What the window does with a message of the server.
    fn server(rt: &mut Window, message: Value) {
        let news = News::Message(Box::new(protocol::parse(&message.to_string()).expect("a message")));
        rt.update(|app, tx| app.hear(news, tx));
        draw(rt);
    }

    fn partial(rt: &mut Window, text: &str) {
        server(rt, json!({ "t": "partial", "sessionId": "a", "who": "chef", "text": text }));
    }

    fn live(rt: &mut Window, seq: usize, ev: Value) {
        server(rt, json!({ "t": "ev", "sessionId": "a", "seq": seq, "ev": ev }));
    }

    /// Left, top, right, bottom.
    fn bounds(rt: &Window, key: &str) -> [f32; 4] {
        let [x, y, w, h] = rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0;
        [x, y, x + w, y + h]
    }

    fn drawn(rt: &Window, key: &str) -> bool {
        rt.find(key).is_some()
    }

    fn wheel(rt: &mut Window, up: f32) {
        let [left, top, right, bottom] = bounds(rt, "conversation");
        rt.wheel((left + right) / 2.0, (top + bottom) / 2.0, up);
        draw(rt);
    }

    fn at_end(rt: &Window) -> bool {
        rt.scroll_at_bottom("feed-a").expect("the list")
    }

    fn tree(rt: &mut Window) -> String {
        rt.accessibility_json().to_string()
    }

    /// Drags from the first character of one text to the end of another, then copies.
    fn copy(rt: &mut Window, from: &str, to: &str) -> String {
        // a user message is in a bubble: its text starts inside its padding
        let inset = |key: &str| if key.starts_with("said") { (13.0, 10.0) } else { (1.0, 4.0) };
        let (start, end) = (bounds(rt, from), bounds(rt, to));
        let ((dx, dy), (ex, ey)) = (inset(from), inset(to));
        rt.pointer_down(start[0] + dx, start[1] + dy);
        rt.pointer_move(start[0] + dx + 30.0, end[3] - ey);
        rt.pointer_move(end[2] - ex, end[3] - ey);
        rt.pointer_up(end[2] - ex, end[3] - ey);
        draw(rt);
        copied(rt)
    }

    fn copied(rt: &mut Window) -> String {
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        rt.key(KeyEvent { key: Key::Command('c'), mods: Mods::CMD });
        draw(rt);
        clipboard.text().map(|text| text.to_string()).unwrap_or_default()
    }

    #[test]
    fn only_the_rows_in_view_are_built() {
        let mut rt = window(long(500));
        assert!(drawn(&rt, "row-499") && !drawn(&rt, "row-0") && !drawn(&rt, "row-250"));
        assert!(at_end(&rt));
        let built = |rt: &Window| (0..500).filter(|i| drawn(rt, &format!("row-{i}"))).count();
        assert!((1..60).contains(&built(&rt)), "{}", built(&rt));
        for _ in 0..40 {
            wheel(&mut rt, 400.0);
        }
        assert!((1..60).contains(&built(&rt)), "{}", built(&rt));
    }

    #[test]
    fn text_streamed_in_two_hundred_pieces_keeps_the_end_in_view() {
        let mut rt = window(long(30));
        let mut text = String::new();
        for i in 0..200 {
            text.push_str(if i % 10 == 9 { "word\n\n" } else { "word " });
            partial(&mut rt, &text);
        }
        let (area, row) = (bounds(&rt, "conversation"), bounds(&rt, "row-30"));
        assert!(row[3] <= area[3] + 0.5 && row[3] > area[3] - 40.0, "{row:?} in {area:?}");
        assert!(at_end(&rt));
        assert!(tree(&mut rt).contains("Answer being written"));
        live(&mut rt, 31, say(&text));
        assert!(!tree(&mut rt).contains("Answer being written"));
        assert!(bounds(&rt, "row-30")[3] <= area[3] + 0.5);
    }

    #[test]
    fn scrolled_up_the_view_stays_while_text_comes() {
        let mut rt = window(long(30));
        partial(&mut rt, "first");
        wheel(&mut rt, 700.0);
        assert!(!at_end(&rt));
        let top = bounds(&rt, "conversation")[1];
        let first = (0..30).map(|i| format!("row-{i}")).find(|key| drawn(&rt, key) && bounds(&rt, key)[3] > top).expect("a row in view");
        let at = bounds(&rt, &first);
        let mut text = String::from("first");
        for _ in 0..50 {
            text.push_str(" and more\n\nand more");
            partial(&mut rt, &text);
        }
        live(&mut rt, 31, say(&text));
        assert_eq!(bounds(&rt, &first), at);
    }

    #[test]
    fn the_users_new_message_brings_the_view_to_the_end() {
        let mut rt = window(long(30));
        wheel(&mut rt, 700.0);
        live(&mut rt, 31, start("sent from up here"));
        assert!(at_end(&rt));
        assert!(bounds(&rt, "said-30")[3] <= bounds(&rt, "conversation")[3] + 0.5);
    }

    #[test]
    fn reading_the_start_of_a_message_being_written_it_grows_below() {
        let mut rt = window(long(3));
        let mut text = "line\n\n".repeat(60);
        partial(&mut rt, &text);
        wheel(&mut rt, 800.0);
        let at = bounds(&rt, "row-3");
        for _ in 0..20 {
            text.push_str("more\n\n");
            partial(&mut rt, &text);
        }
        assert_eq!(bounds(&rt, "row-3")[1], at[1]);
        live(&mut rt, 4, say(&text));
        assert_eq!(bounds(&rt, "row-3")[1], at[1]);
    }

    #[test]
    fn a_button_brings_back_to_the_end() {
        let mut rt = window(long(30));
        assert!(!drawn(&rt, "latest"));
        wheel(&mut rt, 900.0);
        let [left, top, right, bottom] = bounds(&rt, "latest");
        rt.pointer_down((left + right) / 2.0, (top + bottom) / 2.0);
        rt.pointer_up((left + right) / 2.0, (top + bottom) / 2.0);
        draw(&mut rt);
        assert!(at_end(&rt) && !drawn(&rt, "latest"));
    }

    #[test]
    fn the_scrollbar_counts_the_rows_never_drawn() {
        let mut rt = window(long(500));
        let [_, top, right, bottom] = bounds(&rt, "conversation");
        // beside the edge of the panel, which is pulled from 4 px inside
        rt.pointer_move(right - 7.0, bottom - 6.0);
        draw(&mut rt);
        rt.pointer_down(right - 7.0, bottom - 6.0);
        rt.pointer_move(right - 7.0, (top + bottom) / 2.0);
        draw(&mut rt);
        rt.pointer_up(right - 7.0, (top + bottom) / 2.0);
        draw(&mut rt);
        assert!((100..400).any(|i| drawn(&rt, &format!("row-{i}"))));
    }

    #[test]
    fn another_conversation_is_shown_from_its_end() {
        let mut rt = window(long(40));
        wheel(&mut rt, 900.0);
        rt.update(|app, tx| app.show("b", tx));
        draw(&mut rt);
        assert!(!drawn(&rt, "row-0"), "nothing of the one left behind");
        server(&mut rt, log("b", long(40)));
        assert!(drawn(&rt, "row-39") && rt.scroll_at_bottom("feed-b") == Some(true));
    }

    #[test]
    fn selected_text_is_copied_as_it_reads() {
        let mut rt = window(vec![say("Hello **bold** world"), start("what *I* asked"), say("```rust\nfn main() {\n    let x = 1;\n}\n```")]);
        assert_eq!(copy(&mut rt, "row-0", "row-0"), "Hello bold world");
        assert_eq!(copy(&mut rt, "said-1", "said-1"), "what *I* asked");
        assert_eq!(copy(&mut rt, "row-2", "row-2"), "fn main() {\n    let x = 1;\n}");
    }

    #[test]
    fn a_selection_goes_across_messages() {
        let mut rt = window(vec![say("first answer"), start("then me"), say("last answer")]);
        let text = copy(&mut rt, "row-0", "row-2");
        assert_eq!(text.split('\n').filter(|line| !line.is_empty()).collect::<Vec<_>>(), ["first answer", "then me", "last answer"]);
    }

    /// Sixty-odd messages, one in three the user's, and what each reads as.
    fn talk(count: usize) -> (Vec<Value>, Vec<String>) {
        (0..count)
            .map(
                |i| {
                    if i % 3 == 0 {
                        (start(&format!("question {i}")), format!("question {i}"))
                    } else {
                        (say(&format!("Answer **{i}** is `here`.")), format!("Answer {i} is here."))
                    }
                },
            )
            .unzip()
    }

    fn lines(copied: &str) -> Vec<&str> {
        copied.split('\n').filter(|line| !line.is_empty()).collect()
    }

    fn key_of(row: usize) -> String {
        if row.is_multiple_of(3) { format!("said-{row}") } else { format!("row-{row}") }
    }

    /// Wheels up until the row is in view, whole.
    fn up_to(rt: &mut Window, row: usize) {
        let key = key_of(row);
        for _ in 0..100 {
            if drawn(rt, &key) && bounds(rt, &key)[1] >= bounds(rt, "conversation")[1] {
                return;
            }
            wheel(rt, 300.0);
        }
        panic!("{key} never came into view");
    }

    /// Presses on the start of row `from`, holds the pointer under the conversation until row `to` has come into
    /// view, and lets go at its end.
    fn select_down(rt: &mut Window, from: usize, to: usize) {
        up_to(rt, from);
        let start = bounds(rt, &key_of(from));
        let inset = if from.is_multiple_of(3) { 13.0 } else { 1.0 };
        let [left, _, right, bottom] = bounds(rt, "conversation");
        rt.pointer_down(start[0] + inset, start[1] + 10.0);
        rt.pointer_move(start[0] + inset + 30.0, start[1] + 10.0);
        let key = key_of(to);
        let in_view = |rt: &Window| drawn(rt, &key) && bounds(rt, &key)[3] <= bounds(rt, "conversation")[3] - 20.0;
        for _ in 0..2000 {
            if in_view(rt) {
                break;
            }
            rt.pointer_move(f32::midpoint(left, right), bottom + 60.0);
            rt.frame(1.0 / 60.0);
        }
        assert!(in_view(rt), "holding under the conversation scrolls to {key}");
        // back inside, which stops the scroll, then onto the last character
        rt.pointer_move(f32::midpoint(left, right), bottom - 10.0);
        draw(rt);
        let end = bounds(rt, &key);
        let (x, y) = if to.is_multiple_of(3) { (end[2] - 13.0, end[3] - 10.0) } else { (right - 20.0, end[3] - 4.0) };
        rt.pointer_move(x, y);
        rt.pointer_up(x, y);
        draw(rt);
    }

    #[test]
    fn a_selection_dragged_past_the_screen_copies_every_message_whole_and_in_order() {
        let (events, read) = talk(80);
        let mut rt = window(events);
        select_down(&mut rt, 3, 59);
        assert!(!drawn(&rt, "said-3"), "the first one is long gone from the screen");
        let text = copied(&mut rt);
        assert_eq!(lines(&text), read[3..=59]);
    }

    #[test]
    fn a_long_selection_survives_text_arriving_at_the_end() {
        let (events, read) = talk(62);
        let mut rt = window(events);
        select_down(&mut rt, 3, 59);
        partial(&mut rt, "More is coming");
        partial(&mut rt, "More is coming.\n\n- and more\n- and more");
        live(&mut rt, 63, say("More is coming.\n\n- and more\n- and more"));
        live(&mut rt, 64, start("and a question"));
        assert!(at_end(&rt), "a message of the user's own brings the view down");
        assert_eq!(lines(&copied(&mut rt)), read[3..=59]);
    }

    fn press(rt: &mut Window, key: Key, mods: Mods) {
        rt.key(KeyEvent { key, mods });
        draw(rt);
    }

    fn find_in(rt: &mut Window, query: &str) {
        press(rt, Key::Command('f'), Mods::CMD);
        for letter in query.chars() {
            press(rt, Key::Text(letter.to_string()), Mods::default());
        }
    }

    fn enter(rt: &mut Window, shift: bool) {
        press(rt, Key::Enter, Mods { shift, ..Mods::default() });
    }

    /// What the bar says it found.
    fn count(rt: &Window) -> String {
        rt.elements().into_iter().find(|element| element.key.as_deref() == Some("found-count")).and_then(|status| status.text.map(|text| text.to_string())).unwrap_or_default()
    }

    fn tap(rt: &mut Window, key: &str) {
        let [left, top, right, bottom] = bounds(rt, key);
        rt.pointer_down(f32::midpoint(left, right), f32::midpoint(top, bottom));
        rt.pointer_up(f32::midpoint(left, right), f32::midpoint(top, bottom));
        draw(rt);
    }

    /// The rectangles marked in the conversation: left, top, right, bottom.
    fn marks(rt: &Window) -> Vec<[f32; 4]> {
        rt.elements().iter().filter(|element| element.role == "mark").map(|element| element.rect).map(|[x, y, w, h]| [x, y, x + w, y + h]).collect()
    }

    fn inside(rt: &Window, key: &str) -> bool {
        let area = bounds(rt, "conversation");
        drawn(rt, key) && bounds(rt, key)[1] >= area[1] - 0.5 && bounds(rt, key)[3] <= area[3] + 0.5
    }

    /// How many times core finds `query` in texts as they read.
    fn times(read: &[String], query: &str) -> usize {
        read.iter().map(|text| atrium_core::state::thread::search::find(text, &atrium_core::state::thread::search::fold_query(query)).len()).sum()
    }

    #[test]
    fn every_match_of_every_row_is_counted_and_those_in_view_are_marked() {
        let (events, read): (Vec<_>, Vec<_>) = (0..200)
            .map(|i| {
                if i % 3 == 0 {
                    (start(&format!("the question {i}")), format!("the question {i}"))
                } else {
                    (say(&format!("Here is **the** answer {i}, then `other` things.")), format!("Here is the answer {i}, then other things."))
                }
            })
            .unzip();
        let mut rt = window(events);
        assert!(marks(&rt).is_empty());
        find_in(&mut rt, "the");
        let all = times(&read, "the");
        assert!(all > 400, "{all}");
        assert_eq!(count(&rt), format!("{all} of {all}"), "the latest is in view first");
        let area = bounds(&rt, "conversation");
        let seen = marks(&rt).into_iter().filter(|mark| mark[1] >= area[1] && mark[3] <= area[3]).count();
        let expected: usize = (0..200).filter(|i| inside(&rt, &key_of(*i))).map(|i| times(&read[i..=i], "the")).sum();
        assert!(expected > 10 && seen >= expected, "{seen} marks for {expected} matches in view");
    }

    #[test]
    fn next_and_previous_go_to_matches_far_from_the_screen() {
        let mut events: Vec<Value> = long(300);
        events[2] = say("A zebra, early.");
        events[150] = start("another zebra in the middle");
        let mut rt = window(events);
        assert!(!drawn(&rt, "row-2"));
        find_in(&mut rt, "zebra");
        assert_eq!(count(&rt), "2 of 2");
        assert!(inside(&rt, "said-150"), "the latest one is brought into view");
        enter(&mut rt, false);
        assert_eq!(count(&rt), "1 of 2");
        assert!(inside(&rt, "row-2") && !marks(&rt).is_empty());
        enter(&mut rt, true);
        assert_eq!(count(&rt), "2 of 2");
        assert!(inside(&rt, "said-150"));
        tap(&mut rt, "found-previous");
        assert!(inside(&rt, "row-2"));
        tap(&mut rt, "found-next");
        assert!(inside(&rt, "said-150"));
    }

    #[test]
    fn a_word_is_found_across_bold_and_code_and_without_its_accents() {
        let mut rt = window(vec![say("It is un**break**`able`."), say("| Un | Résumé |\n| --- | --- |\n| a | b |\n\n```\nresume()\n```"), start("**resume** as typed")]);
        find_in(&mut rt, "unbreakable");
        assert_eq!(count(&rt), "1 of 1");
        let row = bounds(&rt, "row-0");
        assert!(!marks(&rt).is_empty() && marks(&rt).iter().all(|mark| mark[1] >= row[1] - 2.0 && mark[3] <= row[3] + 2.0), "{:?} in {row:?}", marks(&rt));
        press(&mut rt, Key::Escape, Mods::default());
        find_in(&mut rt, "resume");
        assert_eq!(count(&rt), "3 of 3", "a header cell, code, and the user's own words");
        assert_eq!(marks(&rt).len(), 3);
        press(&mut rt, Key::Escape, Mods::default());
        find_in(&mut rt, "nowhere at all");
        assert_eq!(count(&rt), "No results");
        assert!(marks(&rt).is_empty());
    }

    #[test]
    fn the_source_of_a_drawn_diagram_is_not_searched() {
        let mut rt = window(vec![say("```mermaid\ngraph TD\n  Start --> Finish\n```"), say("- item\n\n  ```mermaid\n  graph TD\n    Start --> Stop\n  ```\n\nthe graph after it")]);
        find_in(&mut rt, "graph");
        assert_eq!(count(&rt), "1 of 1");
        assert_eq!(marks(&rt).len(), 1);
    }

    #[test]
    fn errors_commands_and_very_deep_messages_are_searched_too() {
        let act = json!({ "k": "act", "who": "chef", "id": "1", "tool": "Bash", "detail": "grep needle" });
        let failed = json!({ "k": "act_done", "who": "chef", "id": "1", "ok": false });
        let mut rt = window(vec![act, failed, json!({ "k": "error", "message": "no needle there" }), say(&format!("{}a deep needle", "> ".repeat(60)))]);
        find_in(&mut rt, "needle");
        assert_eq!(count(&rt), "3 of 3");
        assert_eq!(marks(&rt).len(), 3);
    }

    #[test]
    fn what_arrives_is_counted_and_moves_nothing() {
        let mut events = long(60);
        events[5] = say("needle");
        let mut rt = window(events);
        find_in(&mut rt, "needle");
        let at = bounds(&rt, "row-5");
        assert!(inside(&rt, "row-5"));
        partial(&mut rt, "Another need");
        assert_eq!(count(&rt), "1 of 1");
        partial(&mut rt, "Another needle");
        assert_eq!(count(&rt), "1 of 2");
        live(&mut rt, 61, say("Another needle, and a needle."));
        assert_eq!(count(&rt), "1 of 3");
        live(&mut rt, 62, start("needle me"));
        assert_eq!(count(&rt), "1 of 4");
        assert_eq!(bounds(&rt, "row-5"), at, "not even a message of the user's own moves the view while searching");
    }

    #[test]
    fn a_failed_command_above_leaves_the_same_match_in_view() {
        let act = json!({ "k": "act", "who": "chef", "id": "1", "tool": "Bash", "detail": "npm test" });
        let mut rt = window(vec![act, say("this one failed"), say("and this failed too")]);
        find_in(&mut rt, "failed");
        tap(&mut rt, "found-previous");
        assert_eq!(count(&rt), "1 of 2");
        // the command's line now says "1 failed": a match before the one in view
        live(&mut rt, 4, json!({ "k": "act_done", "who": "chef", "id": "1", "ok": false }));
        assert_eq!(count(&rt), "2 of 3");
    }

    #[test]
    fn with_no_match_in_view_your_own_message_still_brings_the_view_down() {
        let mut rt = window(long(60));
        find_in(&mut rt, "zebra");
        assert_eq!(count(&rt), "No results");
        for _ in 0..10 {
            wheel(&mut rt, 300.0);
        }
        assert!(!at_end(&rt));
        live(&mut rt, 61, start("a zebra"));
        assert_eq!(count(&rt), "1 of 1");
        assert!(inside(&rt, "said-60"));
    }

    #[test]
    fn opening_and_closing_the_bar_leaves_the_conversation_where_it_was() {
        let mut rt = window(long(30));
        wheel(&mut rt, 700.0);
        let top = bounds(&rt, "conversation")[1];
        let first = (0..30).map(|i| format!("row-{i}")).find(|key| drawn(&rt, key) && bounds(&rt, key)[3] > top).expect("a row in view");
        let at = bounds(&rt, &first);
        tap(&mut rt, "open-search");
        for letter in "zzz".chars() {
            press(&mut rt, Key::Text(letter.to_string()), Mods::default());
        }
        assert_eq!(count(&rt), "No results", "what is typed goes in the bar");
        assert_eq!(bounds(&rt, &first), at);
        tap(&mut rt, "found-close");
        assert!(!drawn(&rt, "query") && drawn(&rt, "open-search"));
        assert_eq!(bounds(&rt, &first), at);
    }

    #[test]
    fn the_shortcut_works_from_the_message_box_and_escape_closes() {
        let mut rt = window(vec![say("hello there")]);
        tap(&mut rt, "message");
        find_in(&mut rt, "hello");
        assert_eq!(count(&rt), "1 of 1");
        assert_eq!(rt.state.message_box.text("a"), "");
        press(&mut rt, Key::Escape, Mods::default());
        assert!(!drawn(&rt, "query") && marks(&rt).is_empty());
        // and again, over the words already there, which the next letter replaces
        find_in(&mut rt, "hello");
        press(&mut rt, Key::Command('f'), Mods::CMD);
        press(&mut rt, Key::Text("t".into()), Mods::default());
        assert_eq!(count(&rt), "1 of 1", "\"t\" is in \"there\"");
    }

    #[test]
    fn another_conversation_is_not_searched_with_the_words_of_the_last() {
        let mut rt = window(vec![say("needle")]);
        find_in(&mut rt, "needle");
        rt.update(|app, tx| app.act(tx, |desk| desk.select(Some("b"))));
        draw(&mut rt);
        assert!(!drawn(&rt, "query") && marks(&rt).is_empty());
        server(&mut rt, log("b", vec![say("needle")]));
        assert!(marks(&rt).is_empty());
    }

    /// Presses on the first row in view and drags under the conversation, the button still held.
    fn hold_past_the_edge(rt: &mut Window, from: usize, frames: usize) {
        up_to(rt, from);
        let start = bounds(rt, &key_of(from));
        let [left, _, right, bottom] = bounds(rt, "conversation");
        rt.pointer_down(start[0] + 14.0, start[1] + 10.0);
        rt.pointer_move(start[0] + 44.0, start[1] + 10.0);
        for _ in 0..frames {
            rt.pointer_move(f32::midpoint(left, right), bottom + 60.0);
            rt.frame(1.0 / 60.0);
        }
    }

    /// The first row in view and where it is: what moves when something scrolls.
    fn view_at(rt: &Window) -> Option<(usize, f32)> {
        let top = bounds(rt, "conversation")[1];
        (0..100).find(|i| drawn(rt, &key_of(*i)) && bounds(rt, &key_of(*i))[3] > top).map(|i| (i, bounds(rt, &key_of(i))[1]))
    }

    #[test]
    fn text_arriving_while_the_selection_is_still_held_takes_nothing_from_it() {
        let (events, mut read) = talk(62);
        let mut rt = window(events);
        hold_past_the_edge(&mut rt, 3, 20);
        // still under the pointer, it may be taken in with the rest
        read.push("More is coming.".into());
        partial(&mut rt, "More is coming.");
        live(&mut rt, 63, say("More is coming."));
        let [left, _, right, bottom] = bounds(&rt, "conversation");
        rt.pointer_up(f32::midpoint(left, right), bottom + 60.0);
        draw(&mut rt);
        let text = copied(&mut rt);
        let got = lines(&text);
        assert!(got.len() > 20, "{got:?}");
        assert_eq!(got, read[3..3 + got.len()]);
    }

    #[test]
    fn a_window_left_while_the_button_is_held_stops_scrolling() {
        let (events, _) = talk(99);
        let mut rt = window(events);
        hold_past_the_edge(&mut rt, 3, 20);
        rt.window_focus(false);
        draw(&mut rt);
        let at = view_at(&rt);
        for _ in 0..5 {
            draw(&mut rt);
        }
        assert_eq!(view_at(&rt), at, "nothing goes on by itself");
    }

    #[test]
    fn a_server_that_goes_while_the_button_is_held_loses_nothing() {
        let (events, read) = talk(62);
        let mut rt = window(events);
        hold_past_the_edge(&mut rt, 3, 30);
        rt.update(|app, tx| app.hear(News::Gone, tx));
        draw(&mut rt);
        let [left, _, right, bottom] = bounds(&rt, "conversation");
        rt.pointer_up(f32::midpoint(left, right), bottom + 60.0);
        draw(&mut rt);
        let text = copied(&mut rt);
        assert!(lines(&text).len() > 20 && lines(&text) == read[3..3 + lines(&text).len()], "{text}");
    }

    #[test]
    fn a_session_removed_while_the_button_is_held_leaves_no_selection_behind() {
        let (events, _) = talk(62);
        let mut rt = window(events);
        hold_past_the_edge(&mut rt, 3, 20);
        server(&mut rt, json!({ "t": "forgotten", "sessionId": "a" }));
        rt.update(|app, tx| app.show("b", tx));
        server(&mut rt, log("b", long(40)));
        assert_eq!(rt.scroll_at_bottom("feed-b"), Some(true), "nothing scrolls the next one");
        let [left, _, right, bottom] = bounds(&rt, "conversation");
        rt.pointer_up(f32::midpoint(left, right), bottom + 60.0);
        draw(&mut rt);
        assert_eq!(rt.scroll_at_bottom("feed-b"), Some(true));
        assert_eq!(copied(&mut rt), "");
    }

    #[test]
    fn the_text_being_written_stays_while_the_server_is_gone_and_its_matches_come_back_with_it() {
        let mut rt = window(vec![say("needle")]);
        partial(&mut rt, "needle, needle");
        find_in(&mut rt, "needle");
        assert_eq!(count(&rt), "3 of 3");
        rt.update(|app, tx| app.hear(News::Gone, tx));
        draw(&mut rt);
        assert_eq!(count(&rt), "3 of 3");
        // a new connection says again what is still being written: the half from before goes
        server(&mut rt, json!({ "t": "hello", "sessions": [{ "id": "a", "name": "a", "title": "Work", "state": "wait" }] }));
        assert_eq!(count(&rt), "1 of 1");
        // what was asked again comes as a log
        server(&mut rt, json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 2, "ev": say("needle, needle") }] }));
        assert_eq!(count(&rt), "1 of 3");
    }

    #[test]
    fn a_selection_stays_on_a_message_while_it_is_written() {
        let mut rt = window(vec![start("go")]);
        partial(&mut rt, "Keep these words.");
        assert_eq!(copy(&mut rt, "row-1", "row-1"), "Keep these words.");
        partial(&mut rt, "Keep these words.\n\nAnd more.");
        assert_eq!(copied(&mut rt), "Keep these words.");
        live(&mut rt, 2, say("Keep these words.\n\nAnd more. Done."));
        assert_eq!(copied(&mut rt), "Keep these words.");
    }

    #[test]
    fn long_messages_of_the_user_and_errors_wrap_inside_the_conversation() {
        let long = "a long thought ".repeat(30);
        let path = "x".repeat(400);
        let rt = window(vec![start(&long), start(&path), json!({ "k": "error", "message": long })]);
        let area = bounds(&rt, "conversation");
        for key in ["said-0", "said-1", "row-2"] {
            let said = if key == "row-2" { bounds(&rt, "failed-2") } else { bounds(&rt, key) };
            assert!(said[3] - said[1] > 50.0, "{key} is on several lines: {said:?}");
            assert!(said[0] >= area[0] && said[2] <= area[2], "{key}: {said:?} in {area:?}");
        }
        assert!(bounds(&rt, "said-0")[0] > area[0] + 50.0, "the user's words are on the right");
    }

    #[test]
    fn a_long_command_is_cut_and_its_counts_are_not() {
        let act = |id: &str| json!({ "k": "act", "who": "chef", "id": id, "tool": "Bash", "detail": "npm test --reporter=verbose ".repeat(20) });
        let rt = window(vec![act("1"), act("2"), json!({ "k": "act_done", "who": "chef", "id": "2", "ok": false })]);
        let (row, counts) = (bounds(&rt, "row-0"), bounds(&rt, "counts-0"));
        assert!(row[3] - row[1] < 40.0, "one line: {row:?}");
        assert!(counts[2] - counts[0] > 50.0 && counts[2] <= row[2] + 0.5, "{counts:?} in {row:?}");
    }

    #[test]
    fn words_between_angle_brackets_are_shown_as_written() {
        let words = "Press <Enter> to get a Vec<String> and if a<b then c>d done";
        let tags = "<system-reminder>\nkeep me\n</system-reminder>";
        let mut rt = window(vec![say(words), say(tags)]);
        assert_eq!(copy(&mut rt, "row-0", "row-0"), words);
        assert_eq!(copy(&mut rt, "row-1", "row-1"), tags);
        partial(&mut rt, words);
        assert_eq!(copy(&mut rt, "row-2", "row-2"), words);
    }

    #[test]
    fn text_nested_as_deep_as_anyone_can_write_it_does_not_end_the_program() {
        // as much stack as a window's thread has: a test's has 2 MiB, enough for a release build and not a debug one
        let window_thread = std::thread::Builder::new().stack_size(8 << 20);
        window_thread.spawn(nested_far_too_deep).expect("a thread").join().expect("no crash");
    }

    fn nested_far_too_deep() {
        let quotes = format!("{}deepest words", "> ".repeat(2000));
        let deep = [
            (0..800).map(|i| format!("{}- {i}\n", "  ".repeat(i))).collect(),
            format!("{}x{}", "**a ~~b ".repeat(3000), " c~~ d**".repeat(3000)),
            format!("{}x", "<ul><li>".repeat(2000)),
            format!("{}x", "> ".repeat(5000)),
            format!("{}x", "1. - ".repeat(3000)),
            format!("{}x", "[^a]: ".repeat(5000)),
            quotes.clone(),
        ];
        let mut rt = window(vec![start("go")]);
        let mut seq = 1;
        for text in &deep {
            partial(&mut rt, text);
            seq += 1;
            live(&mut rt, seq, say(text));
            assert!(drawn(&rt, &format!("row-{}", seq - 1)));
        }
        assert!(tree(&mut rt).contains("deepest words"));
    }

    #[test]
    fn what_is_nested_too_deep_to_read_as_blocks_is_shown_as_written() {
        let quotes = format!("{}deepest words", "> ".repeat(60));
        let lists: String = (0..45).map(|i| format!("{}- {i}\n", "  ".repeat(i))).collect();
        let nested: String = (0..4).map(|i| format!("{}- level **{i}**\n", "  ".repeat(i))).collect();
        let mut rt = window(vec![say(&nested)]);
        assert!(!copy(&mut rt, "row-0", "row-0").contains('*'), "a nested list is still a list");
        for (deep, last) in [(lists, "- 44"), (quotes, "deepest words")] {
            let mut rt = window(vec![say(&deep)]);
            // there are words to read, with room for them
            let width = rt.elements().iter().find(|e| e.text.as_deref().is_some_and(|text| text.contains(last))).map(|e| e.rect[2]);
            assert!(width.is_some_and(|width| width > 300.0), "{width:?}");
            assert!(tree(&mut rt).contains(last));
        }
    }

    #[test]
    fn the_accessibility_tree_holds_the_words_and_roles_of_what_is_shown() {
        let events = vec![
            start("please look at the gate"),
            json!({ "k": "act", "who": "chef", "id": "1", "tool": "Bash", "detail": "npm test" }),
            say("## A title\n\nThe **gate** is open.\n\n- first item\n\n| Name | Size |\n| --- | --- |\n| core | small |\n\n```sh\nls -l\n```"),
            json!({ "k": "error", "message": "the line was cut" }),
        ];
        let mut rt = window(events);
        partial(&mut rt, "Still writing this");
        let tree = tree(&mut rt);
        for words in ["please look at the gate", "Bash npm test", "A title", "gate", "first item", "core", "ls -l", "the line was cut", "Still writing this"] {
            assert!(tree.contains(words), "{words} is not in {tree}");
        }
        for role in ["article", "heading", "list", "list-item", "table", "column-header", "cell", "code"] {
            assert!(tree.contains(&format!("\"{role}\"")), "no {role} in {tree}");
        }
        assert!(!tree.contains("**gate**"), "{tree}");
    }

    #[test]
    fn a_mermaid_block_is_drawn_and_not_shown_as_its_source() {
        let mut rt = window(vec![say("```mermaid\ngraph TD\n  Start --> Finish\n```")]);
        let tree = tree(&mut rt);
        // drawn as a figure with its boxes named; the source is only its description
        for words in ["\"figure\"", "\"name\":\"Start\"", "\"name\":\"Finish\""] {
            assert!(tree.contains(words), "{words} is not in {tree}");
        }
    }

    #[test]
    fn only_web_links_open() {
        let links = ["file:///etc/hosts", "javascript:alert(1)", "vscode://open", "/relative", "https://example.com/a", "HTTP://example.com/b"];
        let mut rt = window(links.iter().map(|url| say(&format!("[go]({url})"))).collect());
        for (i, url) in links.iter().enumerate() {
            let row = bounds(&rt, &format!("row-{i}"));
            rt.pointer_down(row[0] + 5.0, row[1] + 10.0);
            rt.pointer_up(row[0] + 5.0, row[1] + 10.0);
            draw(&mut rt);
            // the first four open nothing
            let opened = rt.take_url_requests();
            assert_eq!(opened.first().map(|url| url.to_lowercase()), (i >= 4).then(|| url.to_lowercase()), "{url}");
        }
    }

    #[test]
    fn copy_works_after_the_focus_was_elsewhere_and_on_an_error() {
        let mut rt = window(vec![start("my own words"), say("the answer"), json!({ "k": "error", "message": "cut" })]);
        assert_eq!(copy(&mut rt, "said-0", "said-0"), "my own words");
        assert_eq!(copy(&mut rt, "row-2", "row-2"), "Error: cut");
        assert_eq!(copy(&mut rt, "row-1", "row-1"), "the answer");
    }
}
