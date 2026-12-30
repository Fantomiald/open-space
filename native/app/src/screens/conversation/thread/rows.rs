//! One row of a conversation, of every kind: the words it shows, which are what a search reads, and how they are drawn.

use rune::time::LocalTime;
use rune::{Cursor, Cx, El, ScrollSpec, Shadow, SurfaceFit, TextHighlight, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format;
use snowkite_core::protocol::{ClientMessage, Compacting, TimeFormat};
use snowkite_core::rules::machines::machine_of;
use snowkite_core::state::list::labels::{self, permission_title};
use snowkite_core::state::store::log::EarlierState;
use snowkite_core::state::thread::elements::apart;
use snowkite_core::state::thread::feed::{
    Call, Notice, Permission, PermissionStatus, Shell, Subagent, SubagentStatus, action_name, author_name, current_turn, last_turn_of, page_copy, turn_phase, turn_word,
};
use snowkite_core::state::thread::search::{Found, Search};
use snowkite_core::state::{Item, Kind, Row};
use snowkite_core::words::t;

use super::list::{At, End, Plan};
use super::{Spot, back, card, entries, files, list, session, speaker};
use crate::kit::{digits, icon_button, ring};
use crate::screens::branches::{self, Branches};
use crate::screens::conversation::message::{self, Message, Source};
use crate::screens::conversation::{blocks, result};
use crate::screens::shared::marks::can_now;
use crate::screens::shared::media::{self, Mark, Prose};
use crate::theme::{Colors, sizes};
use crate::{Panel, Snowkite, icons};

/// What a call shows: its verb, its target, the lines it added and removed, what it gave.
const CALL: usize = 5;
/// What a run of calls shows before the calls themselves.
const RUN: usize = 4;
/// What an agent's line and its folded message show before what is folded.
const AGENT: usize = 4;
const TOLD: usize = 2;
/// The width of an element of a web page in a message.
const ELEMENT: f32 = 280.0;

/// A text of a row, in the order they are read. One that is not there keeps its place, empty.
enum Piece {
    Words(String),
    /// Markdown, by the key of its element
    Prose(String, String),
}

fn words(said: impl Into<String>) -> Piece {
    Piece::Words(said.into())
}

fn none() -> Piece {
    Piece::Words(String::new())
}

/// What the row at `index` is made of.
enum What<'a> {
    Brief(&'a Subagent),
    Earlier(EarlierState),
    Tools(u64, Vec<&'a Call>),
    /// a call with its output, by its place among the items of the session
    Action(usize, &'a Call),
    Pictures(Vec<(u64, &'a Subagent)>),
    Item(&'a Item),
    Draft(&'a str),
    Working,
    Branch,
    Report(&'a Subagent),
}

fn call_of(item: &Item) -> Option<&Call> {
    match &item.kind {
        Kind::Tool(call) => Some(call),
        _ => None,
    }
}

fn what<'a>(app: &'a Snowkite, spot: &Spot, plan: &Plan, index: usize) -> Option<What<'a>> {
    let agent = || card(app, &spot.session, spot.agent.as_deref()?);
    let line = match plan.at(index)? {
        At::Brief => return agent().map(What::Brief),
        At::Earlier(state) => return Some(What::Earlier(state)),
        At::End(End::Draft) => return app.state.store.writing_by(&spot.session, spot.who()).map(What::Draft),
        At::End(End::Working) => return Some(What::Working),
        At::End(End::Branch) => return Some(What::Branch),
        At::End(End::Report) => return agent().map(What::Report),
        At::Line(at) => app.thread.view(spot)?.lines.get(at)?,
    };
    let items = app.state.items(&spot.session);
    Some(match entries(app, spot).get(line.entry)? {
        Row::Item(at) => What::Item(items.get(*at)?),
        Row::Action(at) => What::Action(*at, call_of(items.get(*at)?)?),
        Row::Tools(all) => What::Tools(line.item, all.iter().filter_map(|&at| call_of(items.get(at)?)).collect()),
        Row::Pictures(all) => What::Pictures(
            all.iter()
                .filter_map(|&at| match items.get(at)? {
                    Item { id, kind: Kind::Subagent(card), .. } => Some((*id, &**card)),
                    _ => None,
                })
                .collect(),
        ),
    })
}

/// The Markdown of a message, for the links copied from it.
pub(super) fn source<'a>(app: &'a Snowkite, spot: &Spot, plan: &Plan, index: usize) -> Option<&'a str> {
    let source = match what(app, spot, plan, index)? {
        What::Draft(text) => text,
        What::Report(card) => &card.report,
        What::Item(item) => match &item.kind {
            Kind::User { text, .. } | Kind::Assistant { text, .. } | Kind::Peer { text, .. } => text,
            Kind::Subagent(card) => &card.report,
            _ => return None,
        },
        _ => return None,
    };
    // what has no address in it copies as it reads
    source.contains("](").then_some(source).or_else(|| source.contains("://").then_some(source))
}

fn verb(call: &Call) -> String {
    let verbs = &t().session.feed.verbs;
    if call.tool == "Write" && call.diff.as_ref().is_some_and(|diff| diff.created) {
        return verbs.created.to_owned();
    }
    verbs.get(&call.tool).map_or_else(|| action_name(&call.tool), str::to_owned)
}

/// "Ran ×3, Read": what a run did, the most frequent first.
fn verb_summary(calls: &[&Call]) -> String {
    let mut counts: Vec<(String, usize)> = vec![];
    for call in calls {
        let verb = verb(call);
        match counts.iter_mut().find(|(known, _)| *known == verb) {
            Some((_, count)) => *count += 1,
            None => counts.push((verb, 1)),
        }
    }
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    counts.into_iter().map(|(verb, count)| if count > 1 { format!("{verb} ×{count}") } else { verb }).collect::<Vec<_>>().join(", ")
}

fn call_pieces(call: &Call) -> [Piece; CALL] {
    let feed = &t().session.feed;
    let [mut added, mut removed, mut gave] = [const { String::new() }; 3];
    if call.ok == Some(false) {
        feed.failed.clone_into(&mut gave);
    } else if call.ok.is_some() {
        if let Some(diff) = &call.diff {
            added = format!("+{}", diff.added);
            if diff.removed > 0 {
                removed = format!("−{}", diff.removed);
            }
        } else if let Some(output) = &call.output {
            if output.read {
                gave = (feed.lines)(output.total as f64);
            } else if matches!(call.tool.as_str(), "Grep" | "Glob") {
                gave = (feed.results)(output.total as f64);
            }
        }
    }
    // one line, whatever the command holds
    [words(verb(call)), words(call.detail.replace('\n', " ")), words(added), words(removed), words(gave)]
}

/// "14:05" or "02:05 PM", as the user wants it written.
pub fn clock(app: &Snowkite, at: f64) -> String {
    let time = LocalTime::at(at as i64);
    let format = app.state.store.preferences().and_then(|preferences| preferences.time_format.clone());
    let half = match format {
        Some(TimeFormat::H12) => true,
        Some(TimeFormat::H24) => false,
        _ => snowkite_core::words::language() != "fr",
    };
    if half { format!("{:02}:{:02} {}", (time.hour + 11) % 12 + 1, time.minute, if time.hour < 12 { "AM" } else { "PM" }) } else { format!("{:02}:{:02}", time.hour, time.minute) }
}

/// When a message was written, when the settings show it.
fn stamp(app: &Snowkite, at: f64) -> String {
    let shown = app.state.store.preferences().and_then(|preferences| preferences.timestamps).unwrap_or(false);
    if shown { clock(app, at) } else { String::new() }
}

fn lasted(ms: f64) -> String {
    format::duration(&labels::Words, ms as i64)
}

fn is_open(app: &Snowkite, spot: &Spot, item: u64) -> bool {
    app.thread.open.contains(&(spot.session.clone(), item))
}

/// The key of the words of a message: their sections stay open by it.
fn prose_key(spot: &Spot, plan: &Plan, app: &Snowkite, index: usize) -> String {
    format!("{}-{}", spot.list(), plan.key(app, spot, index))
}

fn author_and_time(app: &Snowkite, author: Option<&str>, at: f64) -> [Piece; 2] {
    match author_name(author) {
        Some(name) => [words(name), words(stamp(app, at))],
        None => [none(), none()],
    }
}

fn item_pieces(app: &Snowkite, spot: &Spot, item: &Item, key: String) -> Vec<Piece> {
    let feed = &t().session.feed;
    match &item.kind {
        Kind::User { text, files, .. } => {
            let at = stamp(app, item.at);
            let you = if at.is_empty() { none() } else { words(feed.you) };
            let named = files.iter().map(|file| words(file.name.clone()));
            [you, words(at)].into_iter().chain(named).chain([Piece::Prose(key, apart(text).1)]).collect()
        }
        Kind::Assistant { text, author, .. } => author_and_time(app, author.as_deref(), item.at).into_iter().chain([Piece::Prose(key, text.clone())]).collect(),
        Kind::Subagent(card) => {
            let state = match card.status {
                SubagentStatus::Working => lasted(app.thread.now - item.at),
                SubagentStatus::Done => feed.subagent_status.done.to_owned(),
                SubagentStatus::Failed => feed.subagent_status.failed.to_owned(),
            };
            let mut all = vec![words(card.name.clone()), words(card.task.clone()), words(state)];
            if !card.report.is_empty() {
                all.extend([words(feed.report), Piece::Prose(key, card.report.clone())]);
            }
            all
        }
        Kind::Permission(asked) => {
            let title = if asked.question { feed.question } else { permission_title(&asked.tool) };
            let title = author_name(asked.author.as_deref()).map_or_else(|| title.to_owned(), |author| format!("{author} · {title}"));
            vec![words(title), words(asked.detail.replace('\n', " ")), words(answered(asked)), words(asked.reason.clone().unwrap_or_default())]
        }
        Kind::Peer { text, subagent: Some((_, name)), .. } => {
            let first = if is_open(app, spot, item.id) { none() } else { words(text.lines().next().unwrap_or_default()) };
            vec![words((feed.subagent_message)(name)), first, Piece::Prose(key, text.clone())]
        }
        Kind::Peer { from, text, .. } => vec![words(from.clone()), words(speaker(app, &spot.session)), Piece::Prose(key, text.clone())],
        Kind::Turn { ok, stopped, ms, start_id } => {
            let (lasted, at) = (lasted(*ms), clock(app, item.at));
            let failed = !ok && !stopped;
            vec![words(if !failed && !super::says_turns(app) {
                String::new()
            } else if *stopped {
                (feed.turn_stopped)(&lasted, &at)
            } else if *ok {
                (feed.turn_done)(turn_word(*start_id, feed.turn_words).map_or("", |word| word.done), &lasted, &at)
            } else {
                (feed.turn_failed)(&lasted, &at)
            })]
        }
        Kind::Notice(notice) => vec![words(notice.text())],
        Kind::Rewound { exchanges, files } => vec![words((t().session.message.rewind.done)(*exchanges as f64, files.map(|files| files as f64)))],
        Kind::Forked { name, .. } => vec![words((t().session.message.forked_from)(name))],
        Kind::Files { author, caption, files, generated: None, result: None, .. } => {
            [words(author_name(author.as_deref()).unwrap_or_default()), words(caption.clone())].into_iter().chain(files.iter().map(|file| words(file.title.clone()))).collect()
        }
        Kind::Artifact { author, title, url, .. } => vec![words(author_name(author.as_deref()).unwrap_or_default()), words(files::page_title(title, url))],
        Kind::Shell(shell) => {
            let output = match (shell.done, shell.output.is_empty()) {
                (false, _) => String::new(),
                (true, true) => feed.shell.empty.to_owned(),
                (true, false) => shell.output.clone(),
            };
            vec![words(shell.command.clone()), words(ended(shell)), words(output), words(if shell.done { feed.shell.note } else { "" })]
        }
        // drawn by their own screens, which mark nothing
        Kind::Tool(_) | Kind::Branch { .. } | Kind::Files { .. } => vec![],
    }
}

fn answered(asked: &Permission) -> &'static str {
    let feed = &t().session.feed;
    let (questions, permissions) = (&feed.question_status, &feed.permission_status);
    match (&asked.status, asked.question) {
        (PermissionStatus::Pending, true) => questions.pending,
        (PermissionStatus::Allowed, true) => questions.allowed,
        (PermissionStatus::Denied, true) => questions.denied,
        (PermissionStatus::Cancelled, true) => questions.cancelled,
        (PermissionStatus::Pending, false) => permissions.pending,
        (PermissionStatus::Allowed, false) => permissions.allowed,
        (PermissionStatus::Denied, false) => permissions.denied,
        (PermissionStatus::Cancelled, false) => permissions.cancelled,
    }
}

fn ended(shell: &Shell) -> String {
    let feed = &t().session.feed.shell;
    match shell.code {
        _ if !shell.done => feed.running.to_owned(),
        None if shell.by_user => feed.stopped_by_user.to_owned(),
        None => feed.stopped.to_owned(),
        Some(0) => lasted(shell.ms),
        Some(code) => (feed.exit)(code as f64),
    }
}

fn pieces(app: &Snowkite, spot: &Spot, plan: &Plan, index: usize, what: &What) -> Vec<Piece> {
    let feed = &t().session.feed;
    let key = prose_key(spot, plan, app, index);
    match what {
        What::Brief(card) => vec![words(feed.mission), words(if card.prompt.is_empty() { &card.task } else { &card.prompt }.clone())],
        What::Report(card) => vec![words(feed.report), none(), Piece::Prose(key, card.report.clone())],
        What::Draft(text) => vec![none(), none(), Piece::Prose(key, (*text).to_owned())],
        What::Tools(_, calls) if calls.len() == 1 => call_pieces(calls[0]).into(),
        What::Tools(item, calls) => {
            let running = calls.iter().rev().find(|call| call.ok.is_none());
            let failed = calls.iter().filter(|call| call.ok == Some(false)).count();
            let mut all = vec![
                words((feed.actions)(calls.len() as f64)),
                words(running.map_or_else(|| verb_summary(calls), |call| verb(call))),
                words(running.map(|call| call.detail.replace('\n', " ")).unwrap_or_default()),
                words(if failed > 0 { (feed.failures)(failed as f64) } else { String::new() }),
            ];
            if is_open(app, spot, *item) {
                all.extend(calls.iter().flat_map(|call| call_pieces(call)));
            }
            all
        }
        What::Action(_, call) => call_pieces(call).into(),
        What::Item(item) => item_pieces(app, spot, item, key),
        What::Earlier(_) | What::Pictures(_) | What::Working | What::Branch => vec![],
    }
}

/// The texts of a row, for the search.
pub(super) fn texts(app: &Snowkite, spot: &Spot, plan: &Plan, index: usize) -> Vec<String> {
    let Some(what) = what(app, spot, plan, index) else { return vec![] };
    pieces(app, spot, plan, index, &what)
        .into_iter()
        .flat_map(|piece| match piece {
            Piece::Words(said) => vec![said],
            Piece::Prose(key, source) => media::texts(app, &key, &source),
        })
        .collect()
}

/// The item to unfold for a match to be seen, when it is in what is folded.
pub(super) fn folded_at(app: &Snowkite, spot: &Spot, plan: &Plan, found: &Found) -> Option<u64> {
    let What::Item(item) = what(app, spot, plan, found.row)? else { return None };
    let folds_from = match &item.kind {
        Kind::Subagent(_) => AGENT,
        Kind::Peer { subagent: Some(_), .. } => TOLD,
        _ => return None,
    };
    (found.block >= folds_from).then_some(item.id)
}

/// Draws the texts of one row, with what a search marks in them.
struct Pen<'a> {
    app: &'a Snowkite,
    spot: &'a Spot,
    pieces: Vec<Piece>,
    /// the first text of each piece, when something is marked
    starts: Vec<usize>,
    found: &'a [Found],
    current: Option<&'a Found>,
}

impl<'a> Pen<'a> {
    fn new(app: &'a Snowkite, spot: &'a Spot, index: usize, pieces: Vec<Piece>) -> Self {
        let search = app.thread.find(spot).map(|find| &find.search);
        let found = search.map_or(&[][..], |search| search.in_row(index));
        let mut starts = vec![];
        if !found.is_empty() {
            let mut next = 0;
            for piece in &pieces {
                starts.push(next);
                next += match piece {
                    Piece::Words(_) => 1,
                    Piece::Prose(key, source) => media::texts(app, key, source).len(),
                };
            }
        }
        Self { app, spot, pieces, starts, found, current: search.and_then(Search::current) }
    }

    fn colors(&self) -> &'a Colors {
        &self.app.look.theme.colors
    }

    fn said(&self, at: usize) -> &str {
        match self.pieces.get(at) {
            Some(Piece::Words(said)) => said,
            _ => "",
        }
    }

    /// The text of this piece; none when it has none.
    fn words(&self, at: usize) -> Option<El> {
        let Some(Piece::Words(said)) = self.pieces.get(at).filter(|piece| !matches!(piece, Piece::Words(said) if said.is_empty())) else { return None };
        let words = text(said.clone());
        let Some(&block) = self.starts.get(at) else { return Some(words) };
        let c = self.colors();
        Some(words.text_highlights(self.found.iter().filter(|found| found.block == block).map(|found| {
            if Some(found) == self.current {
                TextHighlight::new(found.range.clone(), c.accent).color(c.accent_text).key("found")
            } else {
                TextHighlight::new(found.range.clone(), c.mark).color(c.mark_text)
            }
        })))
    }

    fn prose(&self, at: usize, writing: bool) -> El {
        self.prose_with(at, |prose| prose.writing(writing))
    }

    fn prose_with(&self, at: usize, how: impl FnOnce(Prose) -> Prose) -> El {
        let Some(Piece::Prose(key, source)) = self.pieces.get(at) else { return el() };
        let marks: Vec<Mark> = match self.starts.get(at) {
            Some(&start) => {
                let ours = self.found.iter().filter(|found| found.block >= start);
                ours.map(|found| Mark { block: found.block - start, range: found.range.clone(), current: Some(found) == self.current }).collect()
            }
            None => vec![],
        };
        col().w_full().min_w(0.0).child(how(Prose::new(key, source).run_in(&self.spot.session).marks(marks)).build(self.app))
    }

    /// Who said it, and when, over a message.
    fn who(&self) -> Option<El> {
        let c = self.colors();
        let font = TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD).lh(sizes::TEXT_2XS * 1.4);
        let name = self.words(0)?.font(font).color(c.text_muted);
        Some(row().gap(sizes::SPACE_2).child(name).children(self.words(1).map(|at| digits(at.font(font).color(c.text_muted)).opacity(0.8))))
    }
}

/// The tile of an agent.
pub fn agent_face(app: &Snowkite) -> El {
    let c = &app.look.theme.colors;
    row().size(22.0, 22.0).radius(sizes::RADIUS_SM).items_center().justify_center().fill(c.tint_1).child(icons::sized(icons::agent(), sizes::ICON_XS).color(c.text_secondary))
}

/// The name of an agent, and what it was asked when that says more.
pub fn agent_title(app: &Snowkite, card: &Subagent) -> El {
    named(app, text(card.name.clone()), (!card.task.is_empty()).then(|| text(card.task.clone())))
}

fn named(app: &Snowkite, name: El, task: Option<El>) -> El {
    let c = &app.look.theme.colors;
    let name = name.font(sizes::STRONG).color(c.text).truncate();
    let name = if task.is_some() { name } else { name.shrink().min_w(0.0) };
    row().min_w(0.0).shrink().gap(sizes::SPACE_2).items_center().child(name).children(task.map(|task| task.font(sizes::BODY).color(c.text_muted).truncate().shrink().min_w(0.0)))
}

/// A line of something done: its icon, what it is, and at the right what it gave.
fn act(icon: El, inside: impl IntoIterator<Item = El>, gave: impl IntoIterator<Item = El>) -> El {
    row()
        .w_full()
        .min_w(0.0)
        .min_h(24.0)
        .gap(sizes::SPACE_2)
        .items_center()
        .child(row().w(16.0).justify_center().child(icon))
        .children(inside)
        .child(el().grow(1.0))
        .child(row().gap(sizes::SPACE_1).items_center().pl(sizes::SPACE_2).children(gave))
}

fn small_icon(icon: El) -> El {
    icons::sized(icon, sizes::ICON_SM)
}

/// What failed, in its pill.
fn failed_pill(said: El, dot: bool, c: &Colors) -> El {
    let dot = dot.then(|| el().size(5.0, 5.0).radius(2.5).fill(c.error));
    let said = said.font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM).lh(sizes::TEXT_2XS * 1.4)).color(c.error);
    row().h(18.0).px(6.0).gap(sizes::SPACE_1).items_center().radius(sizes::RADIUS_SM).fill(c.error.alpha(0.12)).children(dot).child(said)
}

fn target(words: El, c: &Colors) -> El {
    words.font(sizes::SMALL.mono()).color(c.text_secondary).truncate().shrink().min_w(0.0)
}

/// The icon of a tool.
fn tool_icon(tool: &str) -> El {
    match tool {
        "Read" => icons::file_text(),
        "Edit" | "MultiEdit" | "NotebookEdit" => icons::pencil(),
        "Write" => icons::new_file(),
        "Bash" => icons::terminal(),
        "Grep" => icons::search(),
        "Glob" => icons::reveal(),
        "WebFetch" | "WebSearch" => icons::globe(),
        "TodoWrite" => icons::plan(),
        "Task" | "Agent" => icons::agent(),
        _ if tool.starts_with("mcp__") => icons::mcp(),
        _ => icons::tool(),
    }
}

/// One call, its first text being the piece `at`.
fn call_line(pen: &Pen, at: usize, call: &Call) -> El {
    let c = pen.colors();
    let icon = match call.ok {
        None => small_icon(icons::starting()).color(c.working),
        Some(false) => small_icon(icons::failed()).color(c.error),
        Some(true) => small_icon(tool_icon(&call.tool)).color(c.text_muted).opacity(0.75),
    };
    let count = |words: El| digits(words.font(sizes::CAPTION));
    let gave = [
        pen.words(at + 2).map(|added| count(added).color(c.reply)),
        pen.words(at + 3).map(|removed| count(removed).color(c.error)),
        pen.words(at + 4).map(|said| if call.ok == Some(false) { failed_pill(said, false, c) } else { count(said).color(c.text_muted) }),
    ];
    let inside = [pen.words(at).map(|verb| verb.font(sizes::BODY).color(c.text_muted)), pen.words(at + 1).map(|detail| target(detail, c))];
    act(icon, inside.into_iter().flatten(), gave.into_iter().flatten())
}

/// What one line of calls says to a screen reader.
fn call_name(pen: &Pen, at: usize) -> String {
    (at..at + CALL).map(|at| pen.said(at)).filter(|said| !said.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Opens or folds what an item hides, and keeps its line in view.
fn toggle(spot: &Spot, item: u64, key: String) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    let spot = spot.clone();
    move |app: &mut Snowkite, tx: &mut Tx| {
        let place = (spot.session.clone(), item);
        if !app.thread.open.remove(&place) {
            app.thread.open.insert(place);
        }
        tx.scroll_into_view_in(spot.list(), key.clone());
    }
}

/// A run of calls: one line that opens on them.
fn run(pen: &Pen, key: &str, item: u64, calls: &[&Call]) -> El {
    let c = pen.colors();
    let open = is_open(pen.app, pen.spot, item);
    let icon = if calls.iter().any(|call| call.ok.is_none()) {
        small_icon(icons::starting()).color(c.working)
    } else if calls.iter().any(|call| call.ok == Some(false)) {
        small_icon(icons::failed()).color(c.error)
    } else {
        small_icon(icons::tool()).color(c.text_muted).group_color(c.text).opacity(0.75)
    };
    let quiet = |words: El| words.font(sizes::BODY).color(c.text_muted);
    let what = pen.words(2);
    // the verb of what runs is whole, its target is cut; a summary is cut itself
    let summary = pen.words(1).map(|summary| if what.is_some() { quiet(summary) } else { quiet(summary).truncate().shrink().min_w(0.0) });
    let chevron = small_icon(if open { icons::chevron_up() } else { icons::chevron_down() }).color(c.text_muted).opacity(0.6);
    let head = act(
        icon,
        [pen.words(0).map(|count| quiet(count).group_color(c.text)), summary, what.map(|what| target(what, c))].into_iter().flatten(),
        pen.words(3).map(|failures| failed_pill(failures, true, c).key(format!("counts-{}", number(key)))).into_iter().chain([chevron]),
    );
    let name = (0..RUN).map(|at| pen.said(at)).filter(|said| !said.is_empty()).collect::<Vec<_>>().join(", ");
    let line = format!("{key}-run");
    let head = head
        .key(line.clone())
        .role("button")
        .label(name)
        .expanded(open)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .radius(sizes::RADIUS_SM)
        .hover_group()
        .on_press(toggle(pen.spot, item, line));
    let inside = open.then(|| {
        let lines = calls.iter().enumerate().map(|(n, call)| call_line(pen, RUN + n * CALL, call).role("listitem").label(call_name(pen, RUN + n * CALL)));
        col().key(format!("{key}-calls")).role("list").w_full().mt(4.0).ml(8.0).pl(14.0).pr(8.0).border_sides([0.0, 0.0, 0.0, 1.0], c.border).children(lines)
    });
    col().w_full().min_w(0.0).child(ring(head, &pen.app.look.theme)).children(inside)
}

/// Something folded under a line: `at` is the piece of its label, `preview` of what shows while it is folded.
fn fold(pen: &Pen, key: &str, item: u64, at: usize, preview: Option<usize>, prose: usize) -> El {
    let c = pen.colors();
    let open = is_open(pen.app, pen.spot, item);
    let quiet = |words: El| words.font(sizes::SMALL).color(c.text_muted).group_color(c.text);
    let line = format!("{key}-fold");
    let head = row()
        .key(line.clone())
        .role("button")
        .label(pen.said(at).to_owned())
        .expanded(open)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.0)
        .py(sizes::SPACE_1)
        .gap(sizes::SPACE_1)
        .items_center()
        .radius(sizes::RADIUS_SM)
        .hover_group()
        .on_press(toggle(pen.spot, item, line))
        .child(icons::sized(if open { icons::chevron_down() } else { icons::chevron_right() }, 10.0).color(c.text_muted).group_color(c.text))
        .children(pen.words(at).map(quiet))
        .children(preview.and_then(|at| pen.words(at)).map(|words| quiet(words).opacity(0.8).truncate().shrink().min_w(0.0).pl(sizes::SPACE_1)));
    let inside = open.then(|| col().w_full().ml(2.0).pl(sizes::SPACE_4).pr(2.0).border_sides([0.0, 0.0, 0.0, 1.0], c.border).child(pen.prose(prose, false)));
    col().w_full().min_w(0.0).child(ring(head, &pen.app.look.theme)).children(inside)
}

fn is_terminal(app: &Snowkite) -> bool {
    app.look.choice().terminal_thread
}

/// The dot a line starts with in the terminal look, beside what it is of.
fn dotted(app: &Snowkite, inside: El, room: f32) -> El {
    let c = &app.look.theme.colors;
    let dot = row().w(room).h(app.look.choice().thread_text().line_height).pl(5.0).items_center().child(el().size(6.0, 6.0).radius(3.0).fill(c.text));
    row().w_full().min_w(0.0).items_start().child(dot).child(inside.grow(1.0).min_w(0.0))
}

fn article(name: impl Into<String>) -> El {
    col().role("article").label(name).w_full().min_w(0.0)
}

fn edge(color: rune::Color) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color, inset: true }
}

/// The conversation its messages are of: only the session's own can be gone back in.
pub(super) fn spoken<'a>(spot: &'a Spot, speaker: &'a str) -> Source<'a> {
    Source { field: &spot.session, name: speaker, session: spot.agent.is_none().then_some(&*spot.session), named: false }
}

/// Draws the row at `index`, with the menu of its message. Its key is given by the list.
pub(super) fn draw(app: &Snowkite, spot: &Spot, plan: &Plan, index: usize, cx: &mut Cx<Snowkite>) -> El {
    let Some(what) = what(app, spot, plan, index) else { return col() };
    let body = drawn(app, spot, plan, index, &what, cx);
    let name = speaker(app, &spot.session);
    let said = match &what {
        What::Item(item) => Message::of_item(item, &name),
        _ => None,
    };
    let body = if said.is_some() || matches!(what, What::Draft(_)) { message::layer(app, spoken(spot, &name), said.as_ref(), body, cx) } else { body };
    // the end of a turn shows its buttons with the answer over it
    let turn = match &what {
        What::Item(Item { id, kind: Kind::Turn { .. }, .. }) => Some(*id),
        What::Item(Item { kind: Kind::Assistant { .. }, .. }) => turn_after(app, spot, plan, index),
        _ => None,
    };
    let body = match turn {
        Some(turn) => body.hover_group_shared(format!("turn-{}-{turn}", spot.list())),
        None if matches!(what, What::Item(Item { kind: Kind::User { .. }, .. })) => body.hover_group(),
        None => body,
    };
    let at = match plan.at(index) {
        Some(At::Line(at)) => app.thread.view(spot).and_then(|view| view.lines.get(at)).map(|line| line.item),
        _ => None,
    };
    let leaves = spot.agent.is_none() && message::leaving(app, &spot.session, at);
    body.opacity(if leaves { 0.22 } else { 1.0 }).opacity_motion(sizes::ease(0.16))
}

/// The end of the turn that comes right after this row.
fn turn_after(app: &Snowkite, spot: &Spot, plan: &Plan, index: usize) -> Option<u64> {
    match what(app, spot, plan, index + 1)? {
        What::Item(Item { id, kind: Kind::Turn { .. }, .. }) => Some(*id),
        _ => None,
    }
}

fn drawn(app: &Snowkite, spot: &Spot, plan: &Plan, index: usize, what: &What, cx: &mut Cx<Snowkite>) -> El {
    let pen = Pen::new(app, spot, index, pieces(app, spot, plan, index, what));
    if app.thread.find(spot).is_some_and(|find| find.read_otherwise(index, || texts(app, spot, plan, index))) {
        app.thread.reread.borrow_mut().insert((spot.clone(), index));
        if let Some(waker) = &app.waker {
            waker();
        }
    }
    let key = plan.key(app, spot, index);
    let c = pen.colors();
    match what {
        What::Brief(_) => {
            let task = pen.words(1).map(|task| task.font(sizes::BODY).color(c.text_muted).selectable(true).wrap().wrap_anywhere());
            article(pen.said(0).to_owned()).gap(2.0).children(pen.who_alone()).children(task)
        }
        What::Report(_) => article(pen.said(0).to_owned()).gap(sizes::SPACE_1).children(pen.who()).child(pen.prose(2, false)),
        What::Draft(_) => {
            let grown = spot.clone();
            let said = answer(&pen, true).on_layout_tx(move |app: &mut Snowkite, rect, tx| list::grew(app, &grown, rect[3], tx));
            article(writer(app, spot)).busy(true).child(said)
        }
        What::Tools(_, calls) if calls.len() == 1 => article(call_name(&pen, 0)).child(call_line(&pen, 0, calls[0])),
        What::Tools(item, calls) => article(pen.said(0).to_owned()).child(run(&pen, &key, *item, calls)),
        What::Action(at, _) => article(call_name(&pen, 0)).child(blocks::action(app, &spot.session, *at)),
        What::Pictures(runs) => {
            let of = spot.session.clone();
            article(writer(app, spot))
                .child(media::gallery(app, cx, &format!("{}-{key}", spot.list()), &spot.session, runs, move |app, agent, _| super::show_agent(app, &of, Some(agent))))
        }
        What::Earlier(state) => list::earlier(app, spot, *state),
        What::Working => working(app, spot),
        What::Branch => Branches::of(app, &spot.session, cx),
        What::Item(item) => drawn_item(&pen, &key, item, cx),
    }
}

/// Who says what is said in this list.
fn writer(app: &Snowkite, spot: &Spot) -> String {
    match &spot.agent {
        Some(agent) => card(app, &spot.session, agent).map(|card| card.name.clone()).unwrap_or_default(),
        None => speaker(app, &spot.session),
    }
}

/// An answer, whole or being written: the pieces are who, when, and its words.
fn answer(pen: &Pen, writing: bool) -> El {
    let prose = pen.prose(2, writing);
    let prose = if is_terminal(pen.app) { dotted(pen.app, prose, 24.0) } else { prose };
    col().w_full().min_w(0.0).gap(sizes::SPACE_1).children(pen.who()).child(prose)
}

fn drawn_item(pen: &Pen, key: &str, item: &Item, cx: &mut Cx<Snowkite>) -> El {
    let (app, spot, c) = (pen.app, pen.spot, pen.colors());
    match &item.kind {
        Kind::User { images, files, text, .. } => user(pen, key, item, images, files, text, cx),
        Kind::Assistant { author, .. } => article(author_name(author.as_deref()).map_or_else(|| speaker(app, &spot.session), str::to_owned)).child(answer(pen, false)),
        Kind::Subagent(card) => agent_line(pen, key, item.id, card),
        Kind::Permission(asked) => {
            let icon = small_icon(if asked.question { icons::question() } else { icons::terminal() });
            let icon = if asked.status == PermissionStatus::Pending { icon.color(c.permission) } else { icon.color(c.text_muted).opacity(0.75) };
            let tone = match asked.status {
                PermissionStatus::Pending => c.permission,
                PermissionStatus::Allowed => c.reply,
                PermissionStatus::Denied | PermissionStatus::Cancelled => c.error,
            };
            let answer = pen.words(2).map(|said| said.font(sizes::CAPTION).color(tone).pl(sizes::SPACE_2));
            let inside = [pen.words(0).map(|title| title.font(sizes::BODY).color(c.text_muted)), pen.words(1).map(|detail| target(detail, c)), answer];
            let line = act(icon, inside.into_iter().flatten(), []);
            let line = if is_terminal(app) {
                let mark = row().w(18.0).child(text("⎿").font(sizes::SMALL).color(c.text_muted)).a11y_hidden();
                row().w_full().pl(28.0).items_center().child(mark).child(line.grow(1.0))
            } else {
                line
            };
            let why = pen.words(3).map(|why| why.font(sizes::BODY).color(c.text_secondary).selectable(true).wrap_anywhere().w_full());
            let why = why.map(|why| col().w_full().pl(24.0).pt(sizes::SPACE_1).child(why));
            article((0..4).map(|at| pen.said(at)).filter(|said| !said.is_empty()).collect::<Vec<_>>().join(" ")).child(line).children(why)
        }
        Kind::Peer { subagent, .. } => {
            let radius = sizes::RADIUS_LG;
            let card = col().w_full().px(13.0).py(11.0).gap(6.0).corners([radius, radius, radius, 4.0]).fill(c.node).border(1.0, c.tint_2);
            let card = if is_terminal(app) { card } else { card.w_frac(0.9) };
            if subagent.is_some() {
                return article(pen.said(0).to_owned()).child(card.child(fold(pen, key, item.id, 0, Some(1), 2)));
            }
            let icon = |icon: El| icons::sized(icon, sizes::ICON_XS).color(c.text_muted);
            let strong = TextStyle { weight: sizes::SEMIBOLD, ..sizes::SMALL };
            let head = row()
                .w_full()
                .min_w(0.0)
                .gap(6.0)
                .items_center()
                .child(icon(icons::peer()))
                .children(pen.words(0).map(|from| from.font(strong).color(c.text)))
                .child(icon(icons::send()))
                .children(pen.words(1).map(|to| to.font(sizes::SMALL).color(c.text_muted).truncate().shrink().min_w(0.0)));
            article(format!("{} → {}", pen.said(0), pen.said(1))).child(card.child(head).child(pen.prose(2, false)))
        }
        Kind::Turn { ok, stopped, .. } => {
            let failed = !ok && !stopped;
            let font = if failed { sizes::LABEL } else { sizes::SMALL };
            let said = pen.words(0).map(|said| digits(said.font(font).color(if failed { c.error } else { c.text_muted })).selectable(true).wrap().shrink().min_w(0.0));
            let line = row().w_full().gap(sizes::SPACE_2).items_center().children(failed.then(|| small_icon(icons::failed()).color(c.error))).children(said);
            let line = if is_terminal(app) {
                let mark = row().w(20.0).child(text("✻").font(sizes::SMALL).color(if failed { c.error } else { c.text_muted })).a11y_hidden();
                row().w_full().pl(sizes::SPACE_2).items_center().child(mark).child(line.grow(1.0).min_w(0.0))
            } else {
                line.pb(sizes::SPACE_2).border_sides([0.0, 0.0, 1.0, 0.0], c.border)
            };
            let versions = back::versions(app, spot, item.id);
            // they stay while there are several, and when the settings hide what the line says
            let kept = versions.is_some();
            let name = speaker(app, &spot.session);
            let buttons = message::turn_buttons(app, spoken(spot, &name), item.id, last_turn_of(app.state.items(&spot.session)) == Some(item.id), cx);
            // over the end of the line, which keeps its height
            let buttons = row().key("turn-buttons").gap(4.0).items_center().children(versions).child(buttons).pin(None, Some(-4.0), Some(0.0), None);
            let buttons = if kept { buttons } else { buttons.group_opacity(0.0, 1.0) };
            article(pen.said(0).to_owned()).child(line.min_h(26.0)).child(buttons)
        }
        Kind::Notice(notice) => {
            let font = if is_terminal(app) { sizes::BODY } else { sizes::BODY.italic() };
            let said = pen.words(0).map(|said| said.font(font).color(c.idle).selectable(true).wrap().wrap_anywhere());
            let place = if matches!(notice, Notice::Error(_)) { format!("failed-{}", number(key)) } else { format!("note-{}", number(key)) };
            article(pen.said(0).to_owned()).child(col().key(place).w_full().min_w(0.0).children(said))
        }
        Kind::Rewound { .. } => article(pen.said(0).to_owned()).child(back::rewound(app, spot, item.id, pen.words(0))),
        Kind::Forked { from, .. } => article(pen.said(0).to_owned()).child(back::forked(app, spot, item.id, from, pen.words(0))),
        Kind::Branch { .. } => article(String::new()).child(branches_news(app, spot, item.id, cx)),
        Kind::Files { files, generated: Some(generated), .. } => {
            article(speaker(app, &spot.session)).child(media::sent_pictures(app, cx, &format!("{}-{key}", spot.list()), &spot.session, files, generated))
        }
        Kind::Files { files, result: Some(card), .. } => {
            article(card.0.title.clone()).child(attached(pen, result::card(app, &spot.session, &format!("{}-{key}", spot.list()), files, &card.0, card.1)))
        }
        Kind::Files { files, caption, .. } => sent(pen, key, files, caption),
        Kind::Artifact { url, stored, bundle, .. } => {
            let copy = page_copy(bundle.as_deref(), stored.as_deref(), &spot.session);
            let title = pen.said(1).to_owned();
            let card = files::published(app, &format!("{key}-page"), &spot.session, copy, url, &title, pen.words(1).unwrap_or_else(el));
            article(title).child(attached(pen, col().w_full().min_w(0.0).gap(sizes::SPACE_1).children(pen.who_alone()).child(card)))
        }
        Kind::Shell(shell) => shell_block(pen, key, shell),
        // a call is an entry of its own: `What::Tools`
        Kind::Tool(_) => col(),
    }
}

fn number(key: &str) -> &str {
    key.strip_prefix("row-").unwrap_or(key)
}

fn branches_news(app: &Snowkite, spot: &Spot, item: u64, cx: &mut Cx<Snowkite>) -> El {
    branches::news_item(app, &spot.session, item, cx)
}

impl Pen<'_> {
    /// The name of an agent over what it sent: the piece after it is not a time.
    fn who_alone(&self) -> Option<El> {
        let c = self.colors();
        Some(self.words(0)?.font(TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD).lh(sizes::TEXT_2XS * 1.4)).color(c.text_muted))
    }
}

/// What was sent, as the terminal look sets it apart.
fn attached(pen: &Pen, inside: El) -> El {
    if is_terminal(pen.app) { dotted(pen.app, inside, 28.0) } else { inside }
}

/// The user's own message: its pictures, its files, its words in a bubble at the right.
fn user(pen: &Pen, key: &str, item: &Item, images: &[String], given: &[snowkite_core::protocol::UploadedFile], said: &str, cx: &mut Cx<Snowkite>) -> El {
    let (app, spot, c) = (pen.app, pen.spot, pen.colors());
    let terminal = is_terminal(app);
    let (elements, words) = apart(said);
    let own = |at: usize| elements.iter().any(|element| element.picture == Some(at));
    let others: Vec<String> = images.iter().enumerate().filter(|(at, _)| !own(*at)).map(|(_, image)| image.clone()).collect();
    let pictures = (!others.is_empty()).then(|| media::user_pictures(app, &format!("{}-{key}-pictures", spot.list()), &spot.session, &others));
    let shown = elements.iter().enumerate().map(|(at, element)| {
        let key = format!("{}-{key}-element-{at}", spot.list());
        let (width, height) = message::THUMBNAIL;
        let picture = element.picture.and_then(|place| images.get(place)).filter(|name| !media::user_picture_lost(app, &spot.session, name));
        let picture = picture.map(|name| media::user_picture(app, format!("{key}-picture"), &spot.session, name, SurfaceFit::Fit).size(width, height));
        message::element_card(key, element.label.clone(), picture, &app.look.theme)
    });
    let shown = (!elements.is_empty()).then(|| col().role("list").label(t().session.message.element).w(ELEMENT).gap(4.0).children(shown));
    let cards = (!given.is_empty()).then(|| {
        let cards = given.iter().enumerate().map(|(n, file)| files::given(app, &format!("{key}-file-{n}"), &spot.session, file, pen.words(2 + n).unwrap_or_else(el)));
        let all = col().w_full().gap(sizes::SPACE_2);
        if terminal { all.items_start() } else { all.items_end() }.children(cards)
    });
    let radius = sizes::RADIUS_LG;
    let bubble = (!words.is_empty() || shown.is_some()).then(|| {
        let bubble = row()
            .key(format!("said-{}", number(key)))
            .min_w(0.0)
            .px(13.0)
            .py(9.0)
            // the corners go round from the top left
            .corners([radius, radius, 4.0, radius])
            .fill(c.field)
            .border(1.0, c.tint_2);
        let prose = if words.is_empty() { el() } else { pen.prose_with(2 + given.len(), |prose| prose.paths(true)) };
        let prose = if let Some(shown) = shown { col().min_w(0.0).gap(sizes::SPACE_2).child(shown).child(prose) } else { prose };
        if terminal {
            let mark = text("❯").font(app.look.choice().thread_text()).color(c.text_muted).a11y_hidden();
            bubble.w_full().pl(9.0).items_start().child(row().w(24.0).child(mark)).child(prose.grow(1.0))
        } else {
            // a table is as wide as its room: in a bubble as wide as its words, it would never widen again
            let table = matches!(pen.pieces.get(2 + given.len()), Some(Piece::Prose(_, source)) if media::has_table(source));
            if table { bubble.grow(1.0) } else { bubble }.shrink().child(prose)
        }
    });
    // nine tenths of the row at most, at its end
    let name = speaker(app, &spot.session);
    let buttons = Message::of_item(item, &name).filter(|message| !message.text.is_empty());
    let buttons = buttons.map(|message| message::buttons(app, spoken(spot, &name), &message, false, cx).group_opacity(0.0, 1.0));
    let bubble = bubble.map(|bubble| {
        if terminal {
            col().w_full().child(bubble).children(buttons.map(|buttons| buttons.pin(None, Some(4.0), Some(6.0), None)))
        } else {
            row().w_frac(0.9).self_end().justify_end().items_center().gap(6.0).children(buttons).child(bubble)
        }
    });
    let who = pen.who().map(|who| if terminal { who } else { row().w_full().justify_end().child(who) });
    article(t().session.feed.you).gap(sizes::SPACE_1).children(who).children(pictures).children(cards).children(bubble)
}

/// The line of an agent: its state, its name which opens its thread, how long it has been or what came of it, and its
/// report, folded.
fn agent_line(pen: &Pen, key: &str, item: u64, card: &Subagent) -> El {
    let (app, c) = (pen.app, pen.colors());
    let icon = match card.status {
        SubagentStatus::Working => small_icon(icons::starting()).color(c.working),
        SubagentStatus::Done => small_icon(icons::ready()).color(c.reply),
        SubagentStatus::Failed => small_icon(icons::failed()).color(c.error),
    };
    let (of, agent) = (pen.spot.session.clone(), card.agent_id.clone());
    let button = row()
        .key(format!("{key}-agent"))
        .role("button")
        .label(card.name.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(26.0)
        .pl(sizes::SPACE_1)
        .pr(6.0)
        .gap(sizes::SPACE_2)
        .items_center()
        .min_w(0.0)
        .shrink()
        .radius(sizes::RADIUS_SM)
        .hover_fill(c.tint_2)
        .on_press(move |app: &mut Snowkite, _: &mut Tx| super::show_agent(app, &of, Some(&agent)))
        .child(agent_face(app))
        .child(named(app, pen.words(0).unwrap_or_else(el), pen.words(1)));
    let state = pen.words(2).map(|state| if card.status == SubagentStatus::Failed { failed_pill(state, false, c) } else { digits(state.font(sizes::CAPTION).color(c.text_muted)) });
    let report = (!card.report.is_empty()).then(|| {
        let fold = fold(pen, key, item, 3, None, AGENT);
        if is_terminal(app) { col().w_full().pl(28.0).child(fold) } else { fold }
    });
    let name = (0..3).map(|at| pen.said(at)).filter(|said| !said.is_empty()).collect::<Vec<_>>().join(", ");
    article(name).gap(sizes::SPACE_1).child(act(icon, [ring(button, &app.look.theme)], state)).children(report)
}

/// Files a session sent, under what it says of them.
fn sent(pen: &Pen, key: &str, sent: &[snowkite_core::protocol::SentFile], caption: &str) -> El {
    let (app, spot, c) = (pen.app, pen.spot, pen.colors());
    let many = sent.iter().filter(|file| file.image && file.stored.is_some()).count() > 1;
    let cards = sent.iter().enumerate().map(|(n, file)| {
        let key = format!("{key}-file-{n}");
        let among = many.then(|| files::sent_among(app, &key, &spot.session, file, caption)).flatten();
        among.unwrap_or_else(|| files::sent(app, &key, &spot.session, file, caption, pen.words(2 + n)))
    });
    let all = if many { row().flex_wrap().items_start() } else { col() };
    let said = pen.words(1).map(|said| said.font(sizes::BODY).color(c.text_secondary).selectable(true).wrap().wrap_anywhere());
    // what the viewer can show, sent together, is a card without a title: its arrows go from one to the next
    let shown = if sent.len() > 1 && sent.iter().all(result::is_visual) {
        result::strip(app, &spot.session, &format!("{}-{key}", spot.list()), sent, &[])
    } else {
        all.w_full().gap(sizes::SPACE_2).children(cards)
    };
    let inside = col().w_full().min_w(0.0).gap(sizes::SPACE_1).children(pen.who_alone()).children(said).child(shown);
    let who = Some(pen.said(0)).filter(|who| !who.is_empty()).map_or_else(|| speaker(app, &spot.session), str::to_owned);
    article(who).child(attached(pen, inside))
}

/// A command the user ran with "!", and what it said.
fn shell_block(pen: &Pen, key: &str, shell: &Shell) -> El {
    let (app, spot, c) = (pen.app, pen.spot, pen.colors());
    let words = &t().session.feed.shell;
    let code = TextStyle::new(sizes::TEXT_XS, sizes::MEDIUM).lh(sizes::TEXT_XS * sizes::LEADING).mono();
    let failed = shell.done && shell.code != Some(0);
    let status = pen.words(1).map(|status| digits(status.font(sizes::CAPTION).color(if failed { c.error } else { c.text_muted })));
    let may_stop = !shell.done && can_now(&app.state.store, "stopShell", machine_of(&spot.session));
    let stop = may_stop.then(|| {
        let message = ClientMessage::StopShell { session_id: spot.session.clone(), shell_id: shell.shell_id.clone() };
        icon_button(format!("{key}-stop"), words.stop, icons::pause())
            .small()
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                // refused when the server is away, and said
                app.act(tx, |desk| desk.send(&message));
            })
            .build(&app.look.theme)
    });
    let command = pen.words(0).map(|command| command.font(code).color(c.text).selectable(true).wrap().wrap_anywhere().grow(1.0).min_w(0.0));
    let terminal = is_terminal(app);
    let prompt = row().w(if terminal { 12.0 } else { 8.0 }).justify_center().child(text("!").font(code).color(c.text_muted)).a11y_hidden();
    let head = row().w_full().min_w(0.0).gap(sizes::SPACE_2).items_center().child(prompt).children(command).children(status).children(stop);
    let output = pen.words(2).map(|output| {
        let output = output.font(sizes::SMALL.mono()).color(c.text).selectable(true).wrap().wrap_anywhere();
        col()
            .key(format!("{key}-output"))
            .w_full()
            .max_h(256.0)
            .radius(sizes::RADIUS_MD)
            .fill(c.canvas)
            .box_shadow(edge(c.tint_2))
            .scroll(ScrollSpec::default())
            .child(col().w_full().px(sizes::SPACE_3).py(sizes::SPACE_2).child(output))
    });
    let note = pen.words(3).map(|note| note.font(sizes::CAPTION).color(c.text_muted).wrap());
    let under = |inside: El| if terminal { col().w_full().pl(20.0).child(inside) } else { inside };
    let all = article(format!("! {}, {}", shell.command, pen.said(1))).gap(sizes::SPACE_1).child(head).children(output.map(under)).children(note.map(under));
    if terminal { all.pl(sizes::SPACE_2) } else { all }
}

/// The end of a working session's thread: its word of the turn, how long it has been at it, and what it is doing.
fn working(app: &Snowkite, spot: &Spot) -> El {
    let c = &app.look.theme.colors;
    let feed = &t().session.feed;
    let name = speaker(app, &spot.session);
    let line = article((feed.thinking)(&name)).busy(true);
    if let Some(compacting) = session(app, &spot.session).and_then(|session| session.compacting.as_ref()) {
        let said = if *compacting == Compacting::Auto { feed.compacting.auto } else { feed.compacting.manual };
        let words = text(said).font(sizes::BODY).color(c.compact);
        return line.child(row().gap(sizes::SPACE_2).items_center().child(small_icon(icons::compact()).color(c.compact)).child(words));
    }
    let items = app.state.items(&spot.session);
    let busy_since = session(app, &spot.session).and_then(|session| session.busy_since);
    let said = current_turn(items, busy_since).map(|turn| {
        let word = turn_word(turn.start_id, feed.turn_words).map_or("", |word| word.doing);
        let doing = turn_phase(items).unwrap_or(feed.phases.thinking);
        (feed.working)(word, &lasted(app.thread.now - turn.at), doing)
    });
    line.child(
        row()
            .gap(sizes::SPACE_2)
            .items_center()
            .child(small_icon(icons::starting()).color(c.working))
            .children(said.map(|said| digits(text(said).font(sizes::SMALL).color(if is_terminal(app) { c.accent } else { c.text_muted })))),
    )
}
