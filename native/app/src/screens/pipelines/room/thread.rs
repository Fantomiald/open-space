//! The conversation of a run: what everyone said, what happened between, and who is at work now; with its search.

use atrium_core::protocol::{PostKind, TeamPost, TeamRun};
use atrium_core::state::teams::runs::post_outcome;
use atrium_core::state::thread::search::{Found, Search};
use atrium_core::words::t;
use rune::{Align, Color, Cursor, Cx, El, GrowthSpec, Key, KeyEvent, LiveRegion, LoopSpec, ScrollSpec, Span, TextEdit, TextHighlight, TextStyle, Tx, col, el, rich, row, text};
use rune_kit::headless::{self, TextField};
use rune_kit::{Kit, MarkdownStyle, scroll_bar};

use super::people::{Line, Person, event_text, is_mine, names, types};
use super::{View, clock, files, find_run, open_person, script};
use crate::icons::marks::{MarkSize, agent_mark};
use crate::kit::{digits, frames, icon_button};
use crate::screens::shared::marks::session_face;
use crate::screens::shared::media::{Mark, Prose, texts};
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// What a line not built yet counts for in the scroll bar, until it is.
const GUESS: f32 = 60.0;
/// A message longer than this is folded, to this height.
const LONG: usize = 700;
const FOLDED: f32 = 152.0;
/// Something that happened, longer than this, is cut to two lines.
const LONG_EVENT: usize = 120;
/// Between two lines.
const GAP: f32 = 10.0;

/// The search over a conversation.
pub(super) struct Find {
    pub edit: TextEdit,
    pub search: Search,
    /// the texts each line shows
    shown: Vec<Vec<String>>,
}

pub(super) fn list(run: &str) -> String {
    format!("feed-{run}")
}

/// What the user is called.
fn my_name(app: &Atrium) -> String {
    app.state.store.crew().iter().find(|one| one.own).map(|one| one.name.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| t().session.feed.you.to_owned())
}

/// The words of a message: a work sent back starts with whom it is for.
fn words_of(post: &TeamPost, people: &[Person]) -> String {
    let text = post.text.clone().unwrap_or_default();
    if post.kind != PostKind::SentBack {
        return text;
    }
    let to = post.members.as_ref().and_then(|members| people.iter().find(|person| Some(&person.id) == members.first()));
    format!("@{} {text}", to.map_or("", |person| &person.name))
}

fn author(app: &Atrium, post: &TeamPost, people: &[Person]) -> String {
    if is_mine(post) {
        return my_name(app);
    }
    let id = post.from.clone().unwrap_or_default();
    people.iter().find(|person| person.id == id).map_or(id, |person| person.name.clone())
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
fn shown(app: &Atrium, run: &TeamRun, people: &[Person], line: &Line) -> Vec<String> {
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
            let name = if *follows { String::new() } else { author(app, post, people) };
            let said = if is_script(post, people) { vec![script_words(run, post)] } else { texts(app, &prose_key(&run.id, post), &words_of(post, people)) };
            std::iter::once(name).chain(said).collect()
        }
    }
}

/// Reads the conversation again for the search that is open, if one is.
pub(super) fn reread(app: &mut Atrium, id: &str) {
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
pub(super) fn open_find(app: &mut Atrium, id: &str, seed: &str, tx: &mut Tx) {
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

fn seek(app: &mut Atrium, id: &str, tx: &mut Tx) {
    if let Some(find) = find_of(app, id) {
        find.search.seek(&find.edit.text, &find.shown);
    }
    reveal(app, id, tx);
}

fn step(app: &mut Atrium, id: &str, forward: bool, tx: &mut Tx) {
    if let Some(find) = find_of(app, id) {
        find.search.step(forward);
    }
    reveal(app, id, tx);
}

fn find_of<'a>(app: &'a mut Atrium, id: &str) -> Option<&'a mut Find> {
    app.room.views.get_mut(id)?.find.as_mut()
}

/// Brings the match in view to the middle, unfolding its message.
fn reveal(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let Some(at) = app.room.views.get(id).and_then(|view| view.find.as_ref()?.search.current()).map(|found| found.row) else { return };
    let post = app.room.views.get(id).and_then(|view| view.lines.get(at)).map(Line::post);
    let Some(post) = post.and_then(|post| find_run(app, id)?.feed.as_ref()?.get(post)).map(|post| post.id) else { return };
    if let Some(view) = app.room.views.get_mut(id) {
        view.unfolded.insert(post);
    }
    // a list at its end would follow it again
    tx.release_stick_bottom(list(id));
    tx.scroll_center_highlight_in(list(id), format!("post-{post}"), "found");
}

/// Enter and Shift+Enter in the field go to the next match and the previous one, Escape closes the bar.
fn find_key(app: &mut Atrium, id: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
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
        .on_edit(move |app: &mut Atrium| app.room.edit(&edited, |view| view.find.as_mut().map(|find| &mut find.edit)))
        .on_change(move |app: &mut Atrium, tx| seek(app, &changed, tx))
        .on_key(move |app: &mut Atrium, event: &KeyEvent, tx: &mut Tx| find_key(app, &keys, event, tx))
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
                .on_press(move |app: &mut Atrium, tx: &mut Tx| step(app, &previous, false, tx))
                .build(theme),
        )
        .child(
            icon_button(format!("search-next-{id}"), words.next, icons::chevron_down())
                .help(words.next_title)
                .small()
                .disabled(few)
                .on_press(move |app: &mut Atrium, tx: &mut Tx| step(app, &next, true, tx))
                .build(theme),
        )
        .child(
            icon_button(format!("search-close-{id}"), words.close, icons::close())
                .help(words.close_title)
                .small()
                .on_press(move |app: &mut Atrium, tx: &mut Tx| super::close_find(app, &closed, tx))
                .build(theme),
        )
}

/// Those at work now, told under the last line.
fn at_work<'a>(app: &Atrium, view: &'a View) -> Vec<&'a Person> {
    view.people.iter().filter(|person| person.own(app.state.sessions()).is_some_and(types)).collect()
}

pub(super) fn thread(app: &Atrium, run: &TeamRun, view: &View, _: &mut Cx<Atrium>) -> El {
    let id = &run.id;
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
    let (keyed, drawn) = (id.clone(), id.clone());
    let rows = col().key(format!("rows-{id}")).w_full().px(16.0).pt(14.0 - GAP).pb(14.0).selection_group(true).growth(GrowthSpec::default()).virtual_rows(
        count,
        GUESS,
        move |app: &Atrium, at| {
            let post = app.room.views.get(&keyed).and_then(|view| view.lines.get(at)).map(Line::post);
            match post.and_then(|post| find_run(app, &keyed)?.feed.as_ref()?.get(post)) {
                Some(post) => format!("post-{}", post.id).into(),
                None => "typing".into(),
            }
        },
        move |app: &Atrium, at| line(app, &drawn, at),
    );
    let viewport = col().w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::stick_bottom()).child(rows);
    whole.child(region(scroll_bar(&Kit::neutral(!theme.light), "room", &list(id), viewport)))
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

fn line(app: &Atrium, id: &str, at: usize) -> El {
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
        Line::Message { follows, .. } => return message(app, run, view, post, *follows, &marks).pt(if *follows { 0.0 } else { GAP }),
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

fn event(app: &Atrium, id: &str, view: &View, post: &TeamPost, marks: &Marks) -> El {
    let theme = &app.look.theme;
    let ink = event_color(post, theme);
    let said = event_text(post, &view.people);
    let time = format!("· {}", clock(app, post.at));
    if said.encode_utf16().count() <= LONG_EVENT {
        let whole = format!("{said}  {time}");
        let faded = Span::new(said.len(), whole.len()).color(ink.alpha(0.8));
        let words = digits(rich(whole, vec![faded])).font(sizes::SMALL).color(ink).wrap().align(Align::Center);
        return between(marks.on(0, words, theme), theme);
    }
    let open = view.unfolded.contains(&post.id);
    let words = text(said.clone()).font(sizes::SMALL).color(ink).wrap().align(Align::Center).shrink().min_w(0.0);
    let words = if open { words } else { words.max_lines(2) };
    let time = digits(text(time).font(sizes::SMALL)).color(ink.alpha(0.8));
    let c = &theme.colors;
    let body = row()
        .key(format!("fold-{}", post.id))
        .px(6.0)
        .py(2.0)
        .gap(6.0)
        .items_start()
        .radius(sizes::RADIUS_SM)
        .cursor(Cursor::Pointer)
        .hover_fill(c.tint_1)
        .focus_ring(2.0, 0.0, c.focus);
    let body = body.child(marks.on(0, words, theme)).child(time).help(if open { t().teams.salon.show_less } else { t().teams.salon.show_more });
    between(headless::Button::new(body).label(said).on_press(fold(id, post.id)).build().expanded(open), theme)
}

/// Folds or unfolds what a post says.
fn fold(run: &str, post: u64) -> impl Fn(&mut Atrium, &mut Tx) + 'static {
    let run = run.to_owned();
    move |app: &mut Atrium, _: &mut Tx| {
        if let Some(view) = app.room.views.get_mut(&run)
            && !view.unfolded.remove(&post)
        {
            view.unfolded.insert(post);
        }
    }
}

/// The mark of someone of the run.
pub(super) fn face(key: &str, person: &Person, size: MarkSize, theme: &Theme) -> El {
    session_face(key, &person.name, &[&person.job], size, person.script.is_some(), None, theme)
}

/// A step named in a line: it opens what the step has.
fn chip(app: &Atrium, id: &str, view: &View, post: &TeamPost, step: &str, name: El) -> El {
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

fn chips(app: &Atrium, id: &str, view: &View, post: &TeamPost, steps: &[String], marks: &Marks) -> Vec<El> {
    let name = |at: usize, step: &String| marks.on(at + 1, text(names(&view.people, std::slice::from_ref(step))), &app.look.theme);
    steps.iter().enumerate().map(|(at, step)| chip(app, id, view, post, step, name(at, step))).collect()
}

fn unlock(app: &Atrium, id: &str, view: &View, post: &TeamPost, marks: &Marks) -> El {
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
fn relay(app: &Atrium, id: &str, view: &View, post: &TeamPost, takers: &[String], done: bool, marks: &Marks) -> El {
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

fn message(app: &Atrium, run: &TeamRun, view: &View, post: &TeamPost, follows: bool, marks: &Marks) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let id = &run.id;
    let mine = is_mine(post);
    let person = view.people.iter().find(|person| !mine && Some(&person.id) == post.from.as_ref());
    let opens = person.filter(|person| person.session.is_some() || person.script.is_some());
    let time = |size: f32| digits(text(clock(app, post.at)).font(TextStyle::new(size, sizes::REGULAR).lh(size * sizes::LEADING)).color(c.text_faint));
    let name = author(app, post, &view.people);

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
        let mut said = marks.on(0, text(name).font(sizes::STRONG).color(c.text), theme);
        if let Some(person) = opens {
            said = said.key(format!("name-{}", post.id)).cursor(Cursor::Pointer).on_press(open_person(id, &person.id));
        }
        body = body.child(row().w_full().gap(8.0).items_baseline().child(said).child(time(sizes::TEXT_XS)));
    }
    let words = words_of(post, &view.people);
    if is_script(post, &view.people) {
        let key = prose_key(id, post);
        // unfolded by the search, so that what it found is in sight
        let whole = view.unfolded.contains(&post.id);
        body = body.child(col().w_full().pt(4.0).child(match post_outcome(run, post) {
            Some(outcome) => script::result(&key, outcome, marks.of(1, theme), whole, theme),
            None => script::written(&key, &words, marks.of(1, theme), whole, theme),
        }));
    } else if post.text.as_ref().is_some_and(|text| !text.is_empty()) {
        body = body.children(prose(app, id, view, post, &words, marks));
    }
    if let Some(sent) = post.files.as_ref().filter(|files| !files.is_empty()) {
        body = body.child(files::cards(app, &format!("file-{id}-{}", post.id), sent, post.text.as_deref().unwrap_or_default()));
    }
    row().w_full().gap(12.0).items_start().hover_group().child(side).child(body)
}

/// Words in Markdown, folded when they are long.
fn prose(app: &Atrium, id: &str, view: &View, post: &TeamPost, words: &str, marks: &Marks) -> Vec<El> {
    let c = &app.look.theme.colors;
    let people: Vec<String> = view.people.iter().filter(|person| person.script.is_none()).map(|person| person.name.clone()).chain([my_name(app)]).collect();
    let key = prose_key(id, post);
    let found = marks.found.iter().filter(|found| found.block > 0);
    let found = found.map(|found| Mark { block: found.block - 1, range: found.range.clone(), current: Some(found) == marks.current });
    let body = Prose::new(&key, words).mentions(&people).marks(found).build(app);
    if words.encode_utf16().count() <= LONG {
        return vec![body];
    }
    let open = view.unfolded.contains(&post.id);
    let said = if open { t().teams.salon.show_less } else { t().teams.salon.show_more };
    let words = text(said).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD).lh(18.0)).color(c.text_muted).group_color(c.text);
    let more = row().key(format!("fold-{}", post.id)).w_fit().radius(sizes::RADIUS_XS).hover_group().cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).child(words);
    let more = headless::Button::new(more).label(said).on_press(fold(id, post.id)).build().expanded(open);
    let body = if open { col().w_full().child(body) } else { col().w_full().max_h(FOLDED).clip_soft(0.0).mask_fade_y(0.0, FOLDED * 0.3).child(body) };
    vec![body, more]
}

/// Who is at work, and three dots that beat.
fn typing(app: &Atrium, id: &str, view: &View, theme: &Theme) -> El {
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
    let dot = |at: usize| el().size(6.0, 6.0).radius(3.0).fill(c.text_muted).looping(LoopSpec { delay: at as f64 * 0.15, ..LoopSpec::opacity(1.2, 0.0, 0.3, 1.0) });
    let line = row().grow(1.0).min_w(0.0).gap(8.0).items_center();
    let line = line.child(text(said.clone()).font(sizes::BODY).color(c.text_muted).wrap().shrink().min_w(0.0)).child(row().gap(4.0).a11y_hidden().children((0..3).map(dot)));
    let faces = el().size(36.0, 36.0).children(faces.collect::<Vec<_>>());
    row().w_full().pt(GAP).gap(12.0).items_center().child(faces).child(line.role("status").label(said).live_region(LiveRegion::Polite))
}
