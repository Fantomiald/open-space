//! Markdown as the page draws it, without trusting its HTML or its links (`src/lib/markdown.ts`).

use std::collections::BTreeMap;
use std::ops::Range;

use rune::{Align, Color, Cursor, Direction, El, InlineAlign, InlineBox, LiveRegion, Shadow, Span, TextHighlight, TextSelection, TextStyle, Tx, col, el, row, text};
use rune_kit::markdown::{Block, Dialect, Highlight, Inline, InlineTextCtx, MissingImage, Rendered, Style, parse_cached_with};
use rune_kit::syntax::Syntax;
use rune_kit::{InlineBoxItem, InlineDecorations, Kit, Markdown, MarkdownStyle};
use snowkite_core::help::links::{Link, is_safe_url, with_links};
use snowkite_core::help::markdown::{self, Callout, callout};
use snowkite_core::help::shell_code::{command_of, is_shell_language};
use snowkite_core::rules::file_mentions::find_path_mentions;
use snowkite_core::rules::js;
use snowkite_core::rules::mentions::{Named as Session, Names, mention_names};
use snowkite_core::rules::tools::{Served, named_tools, tools_not_sessions};
use snowkite_core::words::t;

use super::Paste;
use crate::Snowkite;
use crate::icons::{self, tools};
use crate::screens::pages;
use crate::theme::{Colors, sizes};

/// Quotes and lists nested deeper than this are shown as written: each level takes room from the next, and a few dozen
/// leave none for the words.
const MAX_NESTING: usize = 40;
/// How wide a section or a callout may be.
const CARD_WIDTH: f32 = 736.0;

/// A place to mark in a message: the bytes `range` of the `block`th of its [`texts`].
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub block: usize,
    pub range: Range<usize>,
    /// the one looked at: its element is keyed "found"
    pub current: bool,
}

/// A message or a report in Markdown: `Prose::new(key, text).writing(true).build(app)`. Raw HTML stays text, a picture
/// its words, and only web and mail links open. `key` is the message's: its open sections are kept by it.
///
/// It is as wide as its parent. Its texts can be selected, as one with those of the nearest `selection_group` around.
pub struct Prose<'a> {
    key: &'a str,
    source: &'a str,
    names: &'a [String],
    writing: bool,
    run_in: Option<&'a str>,
    marks: Vec<Mark>,
    note: bool,
    small: bool,
    paths: bool,
    colors: Option<Colors>,
}

impl<'a> Prose<'a> {
    pub fn new(key: &'a str, source: &'a str) -> Self {
        Self { key, source, names: &[], writing: false, run_in: None, marks: vec![], note: false, small: false, paths: false, colors: None }
    }

    /// What "@" can name here besides the sessions.
    pub fn mentions(mut self, names: &'a [String]) -> Self {
        self.names = names;
        self
    }

    /// The message is still being written.
    pub fn writing(mut self, writing: bool) -> Self {
        self.writing = writing;
        self
    }

    /// The session whose terminal its shell blocks can be pasted into, when it has one: see [`super::Media::paste`].
    pub fn run_in(mut self, session: &'a str) -> Self {
        self.run_in = Some(session);
        self
    }

    /// The words a search found.
    pub fn marks(mut self, marks: impl IntoIterator<Item = Mark>) -> Self {
        self.marks = marks.into_iter().collect();
        self
    }

    /// Smaller than in a conversation, whatever size was chosen for it: the card of a session in the list.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// A note of the board: smaller, its sections as labels (`.cp-board__prose`).
    pub fn note(mut self) -> Self {
        self.note = true;
        self
    }

    /// The files written after an "@" show as such: a message the user wrote.
    pub fn paths(mut self, paths: bool) -> Self {
        self.paths = paths;
        self
    }

    /// Other colours than the theme's own.
    pub fn colors(mut self, colors: Colors) -> Self {
        self.colors = Some(colors);
        self
    }

    pub fn build(self, app: &Snowkite) -> El {
        // a message without "@" names no one
        let (names, tools) = if self.source.contains('@') {
            let sessions = app.state.sessions();
            let tools = tools_of(app, self.source);
            let all: Vec<String> =
                mention_names(sessions.iter().map(|session| Session { name: &session.name, title: session.title.as_deref(), tags: session.tags.as_deref().unwrap_or_default() }))
                    .into_iter()
                    .chain(self.names.iter().cloned())
                    .chain(tools.iter().map(|(name, _)| name.clone()))
                    .collect();
            (Names::new(&all).written(self.source), tools)
        } else {
            (vec![], vec![])
        };
        let mut draw = Draw { app, prose: &self, names, tools, segments: 0, sections: 0, texts: 0 };
        let body = draw.blocks(&markdown::blocks(self.source));
        let source = self.source.to_owned();
        body.key(format!("{}-prose", self.key)).selection_copy(move |selection| copied(selection, &source))
    }
}

/// The tools this text names by an "@", in lowercase, each with its logo: those whose name no session has.
fn tools_of(app: &Snowkite, source: &str) -> Vec<(String, String)> {
    let preferences = app.state.store.preferences();
    let served: Vec<Served> = app
        .state
        .tools
        .state()
        .map(|state| {
            let connected = state.connected.iter().map(|one| Served { name: one.name.clone(), tool: one.tool.clone(), logo: one.logo.clone() });
            connected.chain(state.servers.iter().map(|one| Served { name: one.name.clone(), tool: one.tool.clone(), logo: one.logo.clone() })).collect()
        })
        .unwrap_or_default();
    let github = preferences.and_then(|all| all.forges.as_ref()).and_then(|forges| forges.get("github")) == Some(&true);
    let written = source.to_lowercase();
    let mut named = named_tools(&served, github);
    named.retain(|tool| written.contains(&format!("@{}", tool.name.to_lowercase())));
    if named.is_empty() {
        return vec![];
    }
    let none = BTreeMap::new();
    let chosen = preferences.and_then(|all| all.tool_logos.as_ref()).unwrap_or(&none);
    let sessions = app.state.sessions();
    tools_not_sessions(&named, sessions.iter().map(|session| (session.name.as_str(), session.title.as_deref())))
        .into_iter()
        .map(|tool| {
            let logo = tools::logo_of(tool.server.as_deref().unwrap_or(&tool.name), tool.tool.as_deref(), tool.logo.as_deref(), chosen).unwrap_or("server");
            (tool.name.to_lowercase(), logo.to_owned())
        })
        .collect()
}

/// The texts a message shows, in the order they are read: what is searched. One that is not on screen (a diagram, what
/// is in a closed section) keeps its place, empty: a match is marked by its place.
pub fn texts(app: &Snowkite, key: &str, source: &str) -> Vec<String> {
    let mut found = vec![];
    collect(app, key, &markdown::blocks(source), true, &mut 0, &mut found);
    found
}

fn collect(app: &Snowkite, key: &str, blocks: &[markdown::Block], shown: bool, sections: &mut usize, found: &mut Vec<String>) {
    let add = |found: &mut Vec<String>, source: &str| found.extend(texts_of(source).into_iter().map(|text| if shown { text } else { String::new() }));
    for block in blocks {
        match block {
            markdown::Block::Text(source) => segments(source).iter().for_each(|segment| add(found, segment.source())),
            markdown::Block::Section { title, blocks } => {
                add(found, title);
                let open = shown && app.media.sections.contains(&section_key(key, *sections, title));
                *sections += 1;
                collect(app, key, blocks, open, sections, found);
            }
        }
    }
}

/// The `index`th section of a message. Its title is in it: a message that changes does not open another one.
fn section_key(key: &str, index: usize, title: &str) -> String {
    format!("{key}-section-{index}:{title}")
}

fn dialect() -> Dialect {
    Dialect::new().html_as_text(true).hard_breaks(true)
}

/// Whether quotes and lists go on more than `levels` under these blocks. Never calls itself more than that.
fn deeper_than(blocks: &[Block], levels: usize) -> bool {
    blocks.iter().any(|block| match block {
        Block::Quote(inside) => levels == 0 || deeper_than(inside, levels - 1),
        Block::List { items, .. } => levels == 0 || items.iter().any(|item| deeper_than(item, levels - 1)),
        _ => false,
    })
}

fn too_deep(source: &str) -> bool {
    // parsed once: the view reads the same cache
    deeper_than(&parse_cached_with(source, dialect()), MAX_NESTING)
}

/// The diagrams that are drawn: their source is not on screen.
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

fn table_in(blocks: &[Block]) -> bool {
    blocks.iter().any(|block| match block {
        Block::Table(_) => true,
        Block::Quote(inside) => table_in(inside),
        Block::List { items, .. } => items.iter().any(|item| table_in(item)),
        _ => false,
    })
}

/// Whether a message shows a table, one in a callout or a section too.
pub fn has_table(source: &str) -> bool {
    fn holds(blocks: &[markdown::Block]) -> bool {
        blocks.iter().any(|block| match block {
            markdown::Block::Text(source) => segments(source).iter().map(Segment::source).any(|source| !too_deep(source) && table_in(&parse_cached_with(source, dialect()))),
            markdown::Block::Section { blocks, .. } => holds(blocks),
        })
    }
    holds(&markdown::blocks(source))
}

fn texts_of(source: &str) -> Vec<String> {
    if too_deep(source) {
        return vec![source.to_owned()];
    }
    let blocks = parse_cached_with(source, dialect());
    let mut drawn = vec![];
    diagrams(&blocks, &mut drawn);
    Rendered::new_with(source, dialect()).texts().map(|text| if drawn.contains(&text) { String::new() } else { text.to_owned() }).collect()
}

/// The texts with links in them, in the order they are read.
fn linked(blocks: &[Block], found: &mut Vec<Inline>) {
    let has = |inline: &&Inline| !inline.links.is_empty();
    for block in blocks {
        match block {
            Block::Para(inline) | Block::Heading(_, inline) => found.extend(Some(inline).filter(has).cloned()),
            Block::Table(table) => found.extend(table.head.iter().chain(table.rows.iter().flatten()).filter(has).cloned()),
            Block::Quote(inside) => linked(inside, found),
            Block::List { items, .. } => items.iter().for_each(|item| linked(item, found)),
            _ => {}
        }
    }
}

fn linked_in(blocks: &[markdown::Block], found: &mut Vec<Inline>) {
    fn read(source: &str, found: &mut Vec<Inline>) {
        if !too_deep(source) {
            linked(&parse_cached_with(source, dialect()), found);
        }
    }
    for block in blocks {
        match block {
            markdown::Block::Text(source) => segments(source).iter().for_each(|segment| read(segment.source(), found)),
            markdown::Block::Section { title, blocks } => {
                read(title, found);
                linked_in(blocks, found);
            }
        }
    }
}

/// A text and its links as they are copied: without the room Rune puts around code.
fn unpadded(inline: &Inline) -> (String, Vec<(Range<usize>, &str)>) {
    let pads: Vec<Range<usize>> = inline.spans.iter().filter(|span| span.2 == Style::CodePad).map(|&(start, end, _)| start as usize..end as usize).collect();
    let moved = |at: usize| at - pads.iter().map(|pad| pad.end.min(at).saturating_sub(pad.start)).sum::<usize>();
    let kept: String = inline.text.char_indices().filter(|(at, _)| !pads.iter().any(|pad| pad.contains(at))).map(|(_, c)| c).collect();
    (kept, inline.links.iter().map(|(start, end, href)| (moved(*start)..moved(*end), href.as_str())).collect())
}

/// What copying a selection of `source` gives: the text as it is shown, its links written `[text](address)` so that the
/// addresses survive a paste. None when it takes in no link. A list of messages gives it their texts, joined.
pub fn copied(selection: &TextSelection, source: &str) -> Option<String> {
    let mut found = vec![];
    linked_in(&markdown::blocks(source), &mut found);
    // Rune lets a line break at each side of a code span: a mark of three bytes in what it draws
    let long = |inline: &Inline, len: usize| len.checked_sub(inline.text.len()).is_some_and(|more| more <= 6 * inline.spans.len());
    let mut left = &found[..];
    let mut links: Vec<(String, &str, String, String)> = vec![];
    let mut before = String::new();
    // every text the selection could reach is here, in order: the same words twice are told apart by their turn
    for text in selection.texts() {
        let words = text.text();
        if text.is_selected()
            && let Some((at, from, (whole, ranges))) = left.iter().enumerate().find_map(|(at, inline)| {
                let read = unpadded(inline);
                // cut by the selection, the words may be there twice: those nearest to where it starts
                let from = long(inline, text.len()).then(|| read.0.match_indices(words).map(|(from, _)| from).min_by_key(|from| from.abs_diff(text.range().start)))??;
                Some((at, from, read))
            })
        {
            let mut done = from;
            for (range, href) in ranges {
                let (start, end) = (range.start.max(from), range.end.min(from + words.len()));
                if start < end {
                    before.push_str(&whole[done..start]);
                    links.push((whole[start..end].to_owned(), href, whole[range].to_owned(), std::mem::take(&mut before)));
                    done = end;
                }
            }
            before.push_str(&whole[done..from + words.len()]);
            left = &left[at + 1..];
        } else {
            before.push_str(words);
            if !text.is_selected() && left.first().is_some_and(|inline| long(inline, text.len())) {
                left = &left[1..];
            }
        }
        before.push('\n');
    }
    if links.is_empty() {
        return None;
    }
    let links: Vec<Link> = links.iter().map(|(text, href, label, before)| Link { text, href, label: Some(label), before }).collect();
    Some(with_links(selection.text(), &links))
}

/// A piece of a message drawn apart from the Markdown around it.
#[derive(Debug, PartialEq)]
enum Segment {
    Markdown(String),
    Callout(Callout, String),
}

impl Segment {
    fn source(&self) -> &str {
        match self {
            Self::Markdown(source) | Self::Callout(_, source) => source,
        }
    }
}

/// A message with its callouts taken out of it; their body is still Markdown. The other quotes stay where they are.
// ponytail: a callout inside a list or another quote is drawn as a quote; Rune would have to give its blocks to be drawn
fn segments(source: &str) -> Vec<Segment> {
    fn fence(line: &str) -> Option<(char, usize, &str)> {
        let line = line.trim_start_matches([' ', '\t']);
        let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let count = line.len() - line.trim_start_matches(mark).len();
        (count >= 3).then(|| (mark, count, &line[count..]))
    }
    fn quoted(line: &str) -> Option<&str> {
        let inside = line.trim_start_matches(' ');
        // four spaces make it code
        let rest = inside.strip_prefix('>').filter(|_| line.len() - inside.len() < 4)?;
        Some(rest.strip_prefix(' ').unwrap_or(rest).trim_end_matches(['\r', '\n']))
    }
    let mut parts = vec![];
    let mut markdown = String::new();
    let mut lines = source.split_inclusive('\n').peekable();
    let mut open: Option<(char, usize)> = None;
    let mut in_quote = false;
    while let Some(line) = lines.next() {
        let was_in_quote = std::mem::take(&mut in_quote);
        match (open, fence(line)) {
            (Some((mark, count)), closing) => {
                if closing.is_some_and(|(other, size, after)| other == mark && size >= count && after.trim().is_empty()) {
                    open = None;
                }
            }
            (None, Some((mark, count, after))) if !(mark == '`' && after.contains('`')) => open = Some((mark, count)),
            (None, _) => {
                let content = quoted(line);
                in_quote = content.is_some();
                if let Some((kind, _)) = content.filter(|_| !was_in_quote).and_then(callout) {
                    if !markdown.is_empty() {
                        parts.push(Segment::Markdown(std::mem::take(&mut markdown)));
                    }
                    let mut body = vec![];
                    while let Some(line) = lines.peek().and_then(|line| quoted(line)) {
                        body.push(line);
                        lines.next();
                    }
                    parts.push(Segment::Callout(kind, body.join("\n").trim_matches('\n').to_owned()));
                    in_quote = false;
                    continue;
                }
            }
        }
        markdown.push_str(line);
    }
    if !markdown.is_empty() {
        parts.push(Segment::Markdown(markdown));
    }
    // the empty lines between two callouts are no text
    parts.retain(|part| matches!(part, Segment::Callout(..)) || !part.source().trim().is_empty());
    parts
}

/// The color a code span names.
fn hex_color(code: &str) -> Option<Color> {
    let hex = code.strip_prefix('#').filter(|_| markdown::is_color(code))?;
    let pairs: Vec<u8> = if hex.len() == 3 {
        hex.chars().filter_map(|c| u8::from_str_radix(&format!("{c}{c}"), 16).ok()).collect()
    } else {
        (0..hex.len()).step_by(2).filter_map(|at| u8::from_str_radix(&hex[at..at + 2], 16).ok()).collect()
    };
    Some(Color::srgba_u8(pairs[0], pairs[1], pairs[2], pairs.get(3).copied().unwrap_or(255)))
}

/// Something named by an "@" in words.
#[derive(Debug, PartialEq)]
struct Mention {
    range: Range<usize>,
    /// of a tool or a file; none for a session
    logo: Option<String>,
}

/// What an "@" can name in a message.
struct Mentioned {
    names: Names,
    tools: Vec<(String, String)>,
    paths: bool,
}

impl Mentioned {
    fn find(&self, plain: &str) -> Vec<Mention> {
        let bytes = |start, end| js::byte_at(plain, start)..js::byte_at(plain, end);
        let mut found: Vec<Mention> = (self.names.find(plain).into_iter())
            .map(|mention| {
                let name = mention.name.to_lowercase();
                Mention { range: bytes(mention.start, mention.end), logo: self.tools.iter().find(|(tool, _)| *tool == name).map(|(_, logo)| logo.clone()) }
            })
            .collect();
        if self.paths {
            let paths = find_path_mentions(plain).into_iter();
            found.extend(paths.map(|path| Mention { range: bytes(path.start, path.end), logo: Some(if path.folder { "folder" } else { "file" }.to_owned()) }));
        }
        // a name wins over a path that starts with it
        found.sort_by_key(|mention| mention.range.start);
        let mut end = 0;
        found.retain(|mention| {
            let free = mention.range.start >= end;
            end = if free { mention.range.end } else { end };
            free
        });
        found
    }
}

/// What is named in the words around code, on its colour and with its logo, and a square of the colour a code span names.
fn decorations(ctx: &InlineTextCtx, content: &str, mentioned: &Mentioned, size: f32, colors: &Colors) -> InlineDecorations {
    let mut out = InlineDecorations::new();
    for run in ctx.plain_runs() {
        for Mention { range, logo } in mentioned.find(&content[run.clone()]) {
            let (start, end) = (run.start + range.start, run.start + range.end);
            let tint = logo.as_deref().map_or(colors.peer, |logo| tools::tint(logo).unwrap_or(colors.text_muted));
            let ink = tint.mix(colors.text, 0.4);
            out.push_span(Span::new(start, end).color(ink).weight(sizes::MEDIUM));
            out.push_highlight(TextHighlight::new(start..end, tint.alpha(0.17)).radius(sizes::RADIUS_SM).pad(4.0));
            // the room its ground takes on both sides
            let mut before = row().w(4.0);
            if let Some(logo) = logo {
                // over the "@", which keeps its place and is still read and copied; the quotes of a path are taken away
                out.push_span(Span::new(start, start + 1).color(Color::TRANSPARENT));
                before = before.child(row().absolute(4.0, 0.0).child(tools::tool_mark(&logo, size * 0.8, true, ink)));
                if content[start..].starts_with("@\"") {
                    for quote in [start + 1, end - 1] {
                        out.push_inline_box(InlineBoxItem::replace(quote..quote + 1, InlineBox::new(0.0, 0.0).keep_with_prev(true), el()));
                    }
                }
            }
            let before_slot = InlineBox::new(4.0, size * 0.8).align(InlineAlign::TextCenter).keep_with_next(true);
            out.push_inline_box(InlineBoxItem::at(start, before_slot, before.h(size * 0.8)));
            out.push_inline_box(InlineBoxItem::at(end, InlineBox::new(4.0, 1.0).keep_with_prev(true), el()));
        }
    }
    for &(start, end, style) in ctx.spans() {
        let range = start as usize..end as usize;
        if style == Style::Code
            && let Some(color) = hex_color(&content[range.clone()])
        {
            let square = el().size(10.0, 10.0).radius(3.0).fill(color).border(1.0, colors.tint_4).a11y_hidden();
            out.push_inline_box(InlineBoxItem::at(range.start, InlineBox::new(15.0, 10.0).align(InlineAlign::TextCenter), row().w(15.0).child(square)));
        }
    }
    out
}

/// A small button in the corner of a code block, there when the block is pointed at or it has the keyboard.
fn corner(key: String, name: &str, help: &str, icon: El, lit: bool, c: &Colors) -> El {
    let ink = if lit { c.accent } else { c.text_muted };
    let button = row()
        .key(key)
        .role("button")
        .label(name.to_owned())
        .help(help.to_owned())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .size(24.0, 24.0)
        .items_center()
        .justify_center()
        .radius(sizes::RADIUS_SM)
        .fill(c.field)
        .border(1.0, c.border)
        .hover_group()
        .focus_ring(2.0, 1.0, c.focus)
        .child(icons::sized(icon, sizes::ICON_SM).color(ink).group_color(if lit { c.accent } else { c.text }));
    if lit { button } else { button.group_opacity(0.0, 1.0) }
}

/// What puts its buttons on a block of code.
struct Corner {
    prefix: String,
    /// the buttons whose code was just copied
    copied: Vec<String>,
    run_in: Option<String>,
    colors: Colors,
}

impl Corner {
    /// `kind` tells the code from the diagrams and the diffs, which are each counted from 0.
    fn over(&self, card: El, kind: &str, index: usize, source: &str, language: Option<&str>) -> El {
        let words = &t().common.code;
        let key = format!("{}-{kind}-{index}-copy", self.prefix);
        let done = self.copied.contains(&key);
        let code = source.strip_suffix('\n').unwrap_or(source).to_owned();
        let icon = if done { icons::check() } else { icons::copy() };
        let copy = corner(key.clone(), words.copy, words.copy_title, icon, done, &self.colors).on_press(move |_: &mut Snowkite, tx: &mut Tx| {
            let key = key.clone();
            tx.copy_then(code.clone(), move |app: &mut Snowkite, copied, tx: &mut Tx| {
                // refused: nothing copied, the button stays as it is
                if copied.is_ok() {
                    app.media.copies.entry(key).or_default().trigger_tx(1.5, tx);
                    tx.announce(t().automata.triggers.copied, LiveRegion::Polite);
                }
            });
        });
        let run = self.run_in.as_ref().zip(language.filter(|language| is_shell_language(language))).map(|(session, language)| {
            let (session, command) = (session.clone(), command_of(source, language));
            corner(format!("{}-{kind}-{index}-run", self.prefix), words.run, words.run_title, icons::run(), false, &self.colors).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                if !command.is_empty() {
                    app.media.paste = Some(Paste { session: session.clone(), text: command.clone(), run: tx.mods().shift });
                }
            })
        });
        let buttons = row().pin(None, Some(5.0), Some(5.0), None).gap(5.0).children(run).child(copy);
        // the card keeps its room; the buttons stay in its corner while the code scrolls under them
        // as wide as its code, with room for the buttons on a short one
        let room = if kind == "diagram" { 0.0 } else { 256.0 };
        col().self_start().min_w(room).max_w_full().hover_group().child(card).child(buttons)
    }
}

struct Draw<'a> {
    app: &'a Snowkite,
    prose: &'a Prose<'a>,
    names: Vec<String>,
    /// the tools "@" can name, in lowercase, each with its logo
    tools: Vec<(String, String)>,
    segments: usize,
    sections: usize,
    /// how many texts were drawn: where the marks of the next are
    texts: usize,
}

impl Draw<'_> {
    fn colors(&self) -> &Colors {
        self.prose.colors.as_ref().unwrap_or(&self.app.look.theme.colors)
    }

    fn blocks(&mut self, blocks: &[markdown::Block]) -> El {
        let mut out = col().w_full().min_w(0.0).gap(sizes::SPACE_2);
        for block in blocks {
            match block {
                markdown::Block::Text(source) => {
                    for segment in segments(source) {
                        let key = format!("{}-{}", self.prose.key, self.segments);
                        self.segments += 1;
                        out = out.child(match segment {
                            Segment::Markdown(source) => self.markdown(&key, &source, self.colors().text),
                            Segment::Callout(kind, body) => self.callout(&key, kind, &body),
                        });
                    }
                }
                markdown::Block::Section { title, blocks } => out = out.child(self.section(title, blocks)),
            }
        }
        out
    }

    fn card(&self) -> El {
        let c = self.colors();
        let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
        col().w_full().max_w(CARD_WIDTH).min_w(0.0).radius(sizes::RADIUS_MD).fill(c.canvas).box_shadow(edge)
    }

    fn section(&mut self, title: &str, blocks: &[markdown::Block]) -> El {
        let toggle = section_key(self.prose.key, self.sections, title);
        let key = format!("{}-section-{}", self.prose.key, self.sections);
        self.sections += 1;
        let open = self.app.media.sections.contains(&toggle);
        let c = *self.colors();
        let head = row()
            .key(key.clone())
            .role("button")
            .label(texts_of(title).concat())
            .expanded(open)
            .focusable(true)
            .cursor(Cursor::Pointer)
            .w_full()
            .items_start()
            .gap(sizes::SPACE_2)
            .px(sizes::SPACE_3)
            .py(sizes::SPACE_2)
            .radius(sizes::RADIUS_MD)
            .hover_fill(c.tint_1)
            .focus_ring(2.0, 0.0, c.focus)
            .on_press(move |app: &mut Snowkite, _: &mut Tx| {
                if !app.media.sections.remove(&toggle) {
                    app.media.sections.insert(toggle.clone());
                }
            })
            .child(
                row()
                    .h(self.app.look.choice().thread_text().line_height)
                    .items_center()
                    .child(icons::sized(if open { icons::chevron_down() } else { icons::chevron_right() }, sizes::ICON_SM).color(c.text_muted)),
            )
            .child(self.words(&format!("{key}-title"), title, c.text, true).grow(1.0));
        let card = self.card().key(format!("{key}-card")).child(head);
        if open {
            return card.child(el().w_full().h(1.0).fill(c.tint_2)).child(col().key(format!("{key}-body")).w_full().padding(sizes::SPACE_3).child(self.blocks(blocks)));
        }
        // what is not drawn keeps its places: those after it do not change when it opens
        let mut inside = vec![];
        collect(self.app, self.prose.key, blocks, false, &mut self.sections, &mut inside);
        self.texts += inside.len();
        card
    }

    fn callout(&mut self, key: &str, kind: Callout, body: &str) -> El {
        let c = *self.colors();
        let words = &t().common.callouts;
        // ponytail: the page has a bulb, a bubble and an octagon of its own here, which the icons do not have
        let (icon, tone, title) = match kind {
            Callout::Note => (icons::info(), c.working, words.note),
            Callout::Tip => (icons::sparkles(), c.reply, words.tip),
            Callout::Important => (icons::message(), c.compact, words.important),
            Callout::Warning => (icons::alert(), c.permission, words.warning),
            Callout::Caution => (icons::failed(), c.error, words.caution),
        };
        let written = self.app.look.choice().thread_text();
        let title = text(title).font(TextStyle { weight: sizes::SEMIBOLD, ..written }).color(c.text);
        let inside = col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(self.markdown(key, body, c.text_secondary));
        let icon = row().h(written.line_height).items_center().child(icons::sized(icon, sizes::ICON_MD).color(tone));
        self.card().key(format!("{key}-callout")).role("note").px(sizes::SPACE_3).py(10.0).child(row().w_full().items_start().gap(sizes::SPACE_2).child(icon).child(inside))
    }

    fn markdown(&mut self, key: &str, source: &str, ink: Color) -> El {
        self.words(key, source, ink, false)
    }

    fn words(&mut self, key: &str, source: &str, ink: Color, title: bool) -> El {
        let c = *self.colors();
        let mut font = if self.prose.note || self.prose.small { sizes::BODY } else { self.app.look.choice().thread_text() };
        if title {
            font.weight = sizes::MEDIUM;
        }
        let mut style = style(&c, font, ink);
        if self.prose.note {
            let label = |size: f32| TextStyle { size, weight: sizes::SEMIBOLD, line_height: size * 1.25, ..font };
            style = style.heading_font(2, label(sizes::TEXT_XS)).heading_margin(2, sizes::SPACE_5, sizes::SPACE_2).heading_level_color(2, c.text_muted);
            style = style.heading_margin(3, sizes::SPACE_4, sizes::SPACE_1).rule_margin(sizes::SPACE_4, sizes::SPACE_4);
            // the first place found is no more than the others
            style = style.highlight_current_bg(c.mark).highlight_current_fg(Some(c.mark_text));
        }
        let first = self.texts;
        let marks: Vec<Mark> = if self.prose.marks.is_empty() {
            vec![]
        } else {
            let count = texts_of(source).len();
            self.texts += count;
            self.prose.marks.iter().filter(|mark| (first..first + count).contains(&mark.block)).map(|mark| Mark { block: mark.block - first, ..mark.clone() }).collect()
        };
        if too_deep(source) {
            let marked = marks.iter().map(|mark| {
                let lit = rune::TextHighlight::new(mark.range.clone(), if mark.current { c.accent } else { c.mark });
                if mark.current { lit.key("found") } else { lit }
            });
            let written = text(source.to_owned()).font(font).color(ink).selectable(true).wrap().wrap_anywhere().text_highlights(marked);
            return col().key(key.to_owned()).w_full().min_w(0.0).child(written);
        }
        let block = format!("{key}-block");
        let table = table_in(&parse_cached_with(source, dialect()));
        if let Some(&width) = self.app.media.widths.get(&block).filter(|_| table) {
            style = style.text_width(width);
        }
        let rendered = (!marks.is_empty()).then(|| Rendered::new_with(source, dialect()));
        let highlights: Vec<_> = marks
            .iter()
            .zip(rendered.iter().cycle())
            .map(|(mark, rendered)| {
                let paint = if mark.current { Highlight::current().key("found") } else { Highlight::new() };
                (rendered.source_ranges(source, mark.block, mark.range.clone()), paint)
            })
            .collect();
        let prefix = key.to_owned();
        let corner = std::rc::Rc::new(Corner {
            copied: self.app.media.copies.iter().filter(|(key, copied)| key.starts_with(&prefix) && copied.is_copied()).map(|(key, _)| key.clone()).collect(),
            prefix,
            run_in: self.prose.run_in.map(str::to_owned),
            colors: c,
        });
        let (diagram, diff) = (corner.clone(), corner.clone());
        let mentioned = Mentioned { names: Names::new(&self.names), tools: self.tools.clone(), paths: self.prose.paths };
        let size = font.size;
        let session = self.prose.run_in.map(str::to_owned);
        let view = Markdown::new(source)
            .key(key.to_owned())
            .dialect(dialect())
            .highlights(highlights)
            .selectable(true)
            .streaming(self.prose.writing)
            .streaming_motion(false)
            .wrap_anywhere(true)
            .scroll_wide(true)
            .missing_image(MissingImage::AltText)
            // its menu would open an address this filter refuses
            .link_menu(false)
            .link_targets(is_safe_url)
            .on_link_tx(move |app: &mut Snowkite, url, tx| {
                if let Some(session) = &session {
                    pages::open_link(app, session, url, tx);
                } else if is_safe_url(url) {
                    // refused by the system: nothing to add, the link stays where it is
                    let _ = tx.open_url(url);
                }
            })
            .on_inline_text_key((&self.names, &self.tools, self.prose.paths, format!("{:?}", (c.peer, c.text, c.text_muted, c.tint_4, size))))
            .on_inline_text(move |ctx, content| decorations(ctx, content, &mentioned, size, &c))
            .code_frame(move |card, code| corner.over(card, "code", code.index, code.source, code.language))
            .diagram_frame(move |card, drawn| diagram.over(card, "diagram", drawn.index, drawn.source, None))
            .diff_frame(move |card, code| diff.over(card, "diff", code.index, code.source, None))
            .render(&style)
            // each message would be a selection of its own: without that it is part of the conversation's
            .selection_group(false);
        let body = col().key(block.clone()).w_full().min_w(0.0).child(left_to_right(view));
        if !table {
            return body;
        }
        body.on_layout_tx(move |app: &mut Snowkite, [_, _, width, _], tx| {
            // called at every scroll too: only another width draws again
            if width > 0.0 && app.media.widths.get(&block).is_none_or(|known| (known - width).abs() > 0.5) {
                app.media.widths.insert(block.clone(), width);
            } else {
                tx.live_only();
            }
        })
    }
}

/// Rune turns each block to the side its words are read from, and has no setting against it: the page has them all start
/// at the left. The words of a line keep their own order.
fn left_to_right(drawn: El) -> El {
    fn turned(drawn: &El) -> bool {
        drawn.flags.dir() == Some(Direction::Rtl) || drawn.all_children().any(turned)
    }
    fn straight(mut drawn: El, around: Option<Direction>, in_cell: bool) -> El {
        // the others stay as Rune keeps them from one frame to the next
        if around != Some(Direction::Rtl) && !turned(&drawn) {
            return drawn;
        }
        let own = drawn.flags.dir();
        // a cell read from the other side than its table was given the other alignment, to stay on the side of its column
        if in_cell && own.is_some() && own != around {
            drawn = match drawn.text.as_ref().map(|text| text.align) {
                Some(Align::Start) => drawn.align(Align::End),
                Some(Align::End) => drawn.align(Align::Start),
                _ => drawn,
            };
        }
        drawn.expand_memo();
        let in_cell = in_cell || matches!(drawn.role_name(), "cell" | "columnheader");
        drawn.children = std::mem::take(&mut drawn.children).into_iter().map(|child| straight(child, own.or(around), in_cell)).collect();
        drawn.dir(Direction::Ltr)
    }
    straight(drawn, None, false)
}

/// `.cp-prose` (`src/design/components.css`), as a conversation shows it.
fn style(c: &Colors, body: TextStyle, ink: Color) -> MarkdownStyle {
    let heading = |size: f32| TextStyle { size, weight: sizes::SEMIBOLD, line_height: size * 1.25, ..body };
    // what has no setter below takes these: the head of a table, the boxes of a diagram
    let mut kit = Kit::neutral(true);
    (kit.c.text_base, kit.c.text_muted) = (ink, c.text_muted);
    let mut style = MarkdownStyle::from_kit(&kit)
        .text(ink)
        // the marks of the lists; the small headings are muted below
        .muted(ink)
        .strong_color(c.text)
        .strong_weight(sizes::SEMIBOLD)
        .link(c.accent)
        .link_underline(c.accent)
        .body_font(body)
        .paragraph_margin(0.0, sizes::SPACE_2)
        .list(20.0, 2.0)
        .list_markers_outside(true)
        .list_margin(0.0, sizes::SPACE_2)
        .quote(c.line, 3.0, sizes::SPACE_3, c.text_muted)
        .quote_margin(0.0, sizes::SPACE_2)
        .rule(c.line)
        .rule_margin(0.0, sizes::SPACE_2)
        .inline_code_bg(c.tint_2)
        .inline_code_font(0.85, body.weight)
        .code_block(c.canvas, c.tint_2)
        .code_block_font(TextStyle { line_height: sizes::TEXT_XS * 1.45, ..TextStyle::new(sizes::TEXT_XS * 0.92, sizes::REGULAR).mono() })
        .code_block_padding(sizes::SPACE_2, sizes::SPACE_2)
        .code_block_radius(sizes::RADIUS_MD)
        .code_block_text(c.text)
        .code_margin(0.0, sizes::SPACE_2)
        .table(c.line, c.field)
        .table_column_rules(Some(c.line))
        .table_radius(0.0)
        .table_font(TextStyle { size: sizes::TEXT_SM, line_height: sizes::TEXT_SM * 1.5, ..body })
        .table_header_weight(sizes::SEMIBOLD)
        .table_cell_padding(sizes::SPACE_3, sizes::SPACE_1)
        .table_margin(0.0, sizes::SPACE_2)
        .diff(Color::TRANSPARENT, Color::TRANSPARENT)
        .diff_text(c.reply, c.error)
        .diff_hunk(c.text_muted)
        .selection(c.accent.alpha(0.3))
        .highlight_bg(c.mark)
        .highlight_fg(Some(c.mark_text))
        .highlight_current_bg(c.accent)
        .highlight_current_fg(Some(c.accent_text))
        .task_checkbox(13.0, 3.0, 0.0, None, c.accent, c.accent_text, c.field, c.line)
        .diagram(c.node, c.tint_4, c.text_faint)
        .diagram_surface(c.canvas, c.tint_2, c.tint_1)
        .diagram_note(c.permission.alpha(0.1), c.permission.alpha(0.32))
        .diagram_font(TextStyle { weight: sizes::REGULAR, ..sizes::BODY });
    for (level, size) in [sizes::TEXT_LG, sizes::TEXT_MD, sizes::TEXT_SM, sizes::TEXT_SM, sizes::TEXT_SM, sizes::TEXT_SM].into_iter().enumerate() {
        style = style
            .heading_font(level as u8 + 1, heading(size))
            .heading_margin(level as u8 + 1, sizes::SPACE_3, sizes::SPACE_1)
            .heading_level_color(level as u8 + 1, if level < 3 { ink } else { c.text_muted });
    }
    // the colours of the file editor's `.tok-*`
    for (kind, color) in [
        (Syntax::Keyword, c.compact),
        (Syntax::String, c.reply),
        (Syntax::Inserted, c.reply),
        (Syntax::Regex, c.peer),
        (Syntax::Link, c.peer),
        (Syntax::Number, c.permission),
        (Syntax::Comment, c.text_muted),
        (Syntax::Type, c.working),
        (Syntax::Function, c.text),
        (Syntax::Property, c.text),
        (Syntax::Attribute, c.text),
        (Syntax::Variable, c.text),
        (Syntax::Parameter, c.text),
        (Syntax::Punctuation, c.text_muted),
        (Syntax::Operator, c.text_muted),
        (Syntax::Heading, c.accent),
        (Syntax::Deleted, c.error),
    ] {
        style = style.syntax(kind, color);
    }
    style
}

#[cfg(test)]
#[path = "prose_tests.rs"]
mod tests;
