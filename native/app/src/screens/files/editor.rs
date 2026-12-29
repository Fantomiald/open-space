//! The code editor (`src/command/CodeEditor.tsx`, CodeMirror 6 on the page): Rune's, dressed as the page's, with the
//! keys, the search and the words proposed that CodeMirror has. The words of the search are those CodeMirror shows, in
//! English in every language.

use std::ops::Range;
use std::time::Duration;

use rune::{Color, Cursor, Cx, El, Key, KeyEvent, LineFill, LiveRegion, Shadow, TextEdit, TextHighlight, TextStyle, Tx, col, el, row, text};
use rune_kit::Kit;
use rune_kit::code_editor::{CodeEditor, CodeLayoutHandle, FoldRange, GutterLineFill, IndentStyle, match_bracket};
use rune_kit::headless;
use rune_kit::headless::text_field::TextField;
use rune_kit::syntax::{Syntax, SyntaxTheme};

use super::code::{self, Change};
use super::find::{self, Query};
use super::{act, file, view};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};
use snowkite_core::words::t;

const LINE: f32 = sizes::TEXT_SM * 1.5;
/// Around the text, and what a line of the search takes.
const PAD: f32 = 8.0;
const FOLDS: f32 = 14.4;
/// More words proposed scroll.
const PROPOSED: usize = 10;
const PROPOSED_LINE: f32 = 22.0;
/// The other places of what is selected are lit when they are no more than this, as CodeMirror does.
const ALIKE: usize = 100;
/// "all" selects no more.
const AT_ONCE: usize = 1000;

#[derive(Clone, Copy, PartialEq)]
enum Bar {
    Find,
    Line,
}

struct Proposed {
    from: usize,
    words: Vec<String>,
    at: usize,
}

/// The editor of an open file. A text read again makes a new one.
pub(super) struct Editor {
    /// of its element: a new editor is another element, back at its top
    key: String,
    pub path: String,
    pub loaded: u64,
    pub edit: TextEdit,
    read_only: bool,
    language: Option<&'static str>,
    pub folds: Vec<FoldRange>,
    /// how many lines there were when the folds were read
    lines: usize,
    pub layout: CodeLayoutHandle,
    pub size: (f32, f32),
    pointed: bool,
    bar: Option<Bar>,
    query: Query,
    search: TextEdit,
    replace: TextEdit,
    line: TextEdit,
    pub found: Vec<Range<usize>>,
    proposed: Option<Proposed>,
    /// the key just pressed, for what is done after a letter and not after a paste
    typed: Option<char>,
    /// to scroll to, and for how many frames more: a fold just opened is laid out first
    reveal: Option<(usize, u8)>,
    /// it goes to the middle even when it is in sight
    centred: bool,
}

impl Editor {
    pub fn new(id: &str, path: &str, loaded: u64, text: &str, read_only: bool) -> Self {
        let mut editor = Self {
            key: format!("files-{id}-editor-{loaded}"),
            path: String::new(),
            loaded,
            edit: TextEdit::new(text),
            read_only,
            language: None,
            folds: vec![],
            lines: 0,
            layout: CodeLayoutHandle::new(),
            size: (0.0, 0.0),
            pointed: false,
            bar: None,
            query: Query::default(),
            search: TextEdit::default(),
            replace: TextEdit::default(),
            line: TextEdit::default(),
            found: vec![],
            proposed: None,
            typed: None,
            reveal: None,
            centred: false,
        };
        editor.edit.set_selection(0, 0);
        editor.named(path);
        editor
    }

    /// The file is called this from now on.
    pub fn named(&mut self, path: &str) {
        if self.path != path {
            self.path = path.to_owned();
            self.language = code::language(path);
            self.fold();
        }
    }

    /// Reads the folds again; those closed stay, moved with their line.
    fn fold(&mut self) {
        let lines = self.edit.text.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let here = self.edit.line_of_byte(self.edit.focus);
        let by = lines as i64 - self.lines as i64;
        // the lines under the one just written moved
        let was = |line: usize| if by != 0 && line as i64 > here as i64 - by.max(0) { (line as i64 + by) as usize } else { line };
        let closed: Vec<usize> = self.folds.iter().filter(|fold| fold.collapsed).map(|fold| was(fold.start_line)).collect();
        self.lines = lines;
        self.folds = code::folds(&self.edit.text, self.language).into_iter().map(|(from, to)| FoldRange::new(from, to, closed.contains(&from))).collect();
    }

    /// Looks for the matches again: the text or what is looked for changed.
    fn look(&mut self) {
        self.found = if self.bar == Some(Bar::Find) { self.query.matches(&self.edit.text) } else { vec![] };
    }

    fn on(&self) -> (usize, usize) {
        self.edit.range()
    }

    /// Selects this and brings it in sight, opening what is folded round it.
    fn select(&mut self, (from, to): (usize, usize), tx: &mut Tx) {
        self.edit.set_selection(from, to);
        self.unfold();
        self.reveal = Some((from, 2));
        tx.wake_after(Duration::ZERO);
    }

    /// Shows a line from 1, or the last one when there are fewer, in the middle, with the keyboard.
    pub fn go_to(&mut self, line: u64, tx: &mut Tx) {
        let at = find::go_to(&self.edit.text, 0, &line.to_string()).unwrap_or(0);
        self.edit.clear_extra_carets();
        self.select((at, at), tx);
        // one just opened is drawn a few frames later
        (self.reveal, self.centred) = (Some((at, 8)), true);
        tx.focus_when_shown_in(self.key.clone(), "input", false);
    }

    /// The line the cursor is on, from 1.
    pub fn line(&self) -> usize {
        self.edit.line_of_byte(self.edit.focus) + 1
    }

    fn unfold(&mut self) {
        let line = self.edit.line_of_byte(self.edit.focus);
        for fold in self.folds.iter_mut().filter(|fold| fold.contains_body_line(line)) {
            fold.collapsed = false;
        }
    }

    /// Scrolls to what was just selected.
    pub fn settle(&mut self, tx: &mut Tx) {
        let Some((byte, left)) = self.reveal else { return };
        let place = self.layout.position_for_byte(byte).filter(|_| self.size.1 > 0.0);
        let left = if place.is_some() { left.min(2) } else { left };
        self.reveal = (left > 1).then_some((byte, left - 1));
        if self.reveal.is_some() {
            tx.wake_after(Duration::ZERO);
        }
        let Some([_, y]) = place else { return };
        let [_, top] = self.layout.scroll_offset();
        if self.centred || y < top + LINE || y + 3.0 * LINE > top + self.size.1 {
            tx.scroll_to_y(format!("{}/scroll-scroll-area/scroll", self.key), (y - self.size.1 / 2.0).max(0.0));
        }
        self.centred &= self.reveal.is_some();
    }

    /// Does this to the text, as one step to undo.
    fn change(&mut self, change: Option<Change>) -> bool {
        let Some(Change { at, with, anchor, focus }) = change else { return false };
        self.edit.undo_group(|edit| {
            edit.set_selection(at.start, at.end);
            edit.insert(&with);
            edit.set_selection(anchor, focus);
        });
        true
    }

    fn open_search(&mut self) {
        let (from, to) = self.on();
        if from < to && to - from <= 100 {
            self.query.search = self.edit.text[from..to].replace('\n', "\\n");
            self.search = TextEdit::new(self.query.search.clone());
        }
        self.search.set_selection(0, self.search.text.len());
        self.bar = Some(Bar::Find);
        self.look();
    }

    /// The next match, or the one before.
    fn step(&mut self, back: bool, tx: &mut Tx) -> Option<Range<usize>> {
        let (from, to) = self.on();
        let next = if back { find::previous(&self.found, from) } else { find::next(&self.found, to) }?;
        self.select((next.start, next.end), tx);
        let line = self.edit.line_of_byte(next.start);
        tx.announce(format!("current match. {} on line {}.", self.edit.text[self.edit.line_range(line)].trim(), line + 1), LiveRegion::Polite);
        Some(next)
    }

    /// Replaces the match that is selected, then selects the next one.
    fn replace_one(&mut self, tx: &mut Tx) -> bool {
        let (from, to) = self.on();
        let with = self.query.replacement(&self.edit.text, &(from..to));
        let changed = with.is_some();
        if let Some(with) = with {
            let end = from + with.len();
            self.change(Some(Change { at: from..to, with, anchor: end, focus: end }));
            self.look();
        } else {
            self.edit.set_caret(from);
        }
        self.step(false, tx);
        changed
    }

    fn replace_all(&mut self, tx: &mut Tx) -> bool {
        let Some((with, count)) = self.query.replace_all(&self.edit.text) else { return false };
        let caret = with.floor_char_boundary(self.on().0.min(with.len()));
        self.change(Some(Change { at: 0..self.edit.text.len(), with, anchor: caret, focus: caret }));
        tx.announce(format!("replaced {count} matches."), LiveRegion::Polite);
        true
    }

    /// Every place of `these` selected at once.
    fn select_all(&mut self, these: &[Range<usize>]) -> bool {
        let Some((first, others)) = these.split_first().filter(|_| these.len() < AT_ONCE) else { return false };
        self.edit.set_selection(first.start, first.end);
        for other in others {
            self.edit.add_selection(other.start, other.end);
        }
        true
    }

    /// The words to propose, after a letter: in code, but not in its comments nor its texts.
    fn propose(&mut self) {
        self.proposed = None;
        let proposes = ["javascript", "typescript", "jsx", "tsx", "python", "css", "scss", "less", "sass", "html", "vue", "sql", "plsql", "php"];
        if self.edit.has_extra_carets() || !self.language.is_some_and(|language| proposes.contains(&language) || proposes.contains(&name_of(language))) {
            return;
        }
        let caret = self.edit.focus;
        let before = &self.edit.text[self.edit.text[..caret].rfind('\n').map_or(0, |at| at + 1)..caret];
        let quoted = ['"', '\'', '`'].iter().any(|quote| before.matches(*quote).count() % 2 == 1);
        let commented = before.contains("//") || before.contains("/*") || before.contains("<!--") || before.trim_start().starts_with(['#', '*']);
        if !quoted && !commented {
            self.proposed = code::proposals(&self.edit.text, caret).map(|(from, words)| Proposed { from, words, at: 0 });
        }
    }

    fn take(&mut self) -> bool {
        let Some(Proposed { from, words, at }) = self.proposed.take() else { return false };
        let word = words[at].clone();
        let caret = from + word.len();
        self.change(Some(Change { at: from..self.edit.focus, with: word, anchor: caret, focus: caret }))
    }

    /// The part of the text that is in sight.
    fn in_sight(&self) -> Range<usize> {
        let whole = 0..self.edit.text.len();
        let Some(rows) = self.layout.snapshot().filter(|_| self.size.1 > 0.0) else { return whole };
        let [_, top] = self.layout.scroll_offset();
        let (first, last) = (rows.visual_row_at_y(top - 2.0 * LINE), rows.visual_row_at_y(top + self.size.1 + 2.0 * LINE));
        let at = |byte: usize| self.edit.text.floor_char_boundary(byte.min(whole.end));
        first.map_or(0, |row| at(row.byte_start))..last.map_or(whole.end, |row| at(row.byte_end)).max(first.map_or(0, |row| at(row.byte_start)))
    }
}

/// The main name of a language, for one written by an alias ("ts").
fn name_of(language: &str) -> &str {
    match language {
        "ts" | "mts" | "cts" => "typescript",
        "js" | "mjs" | "cjs" => "javascript",
        "py" => "python",
        "htm" => "html",
        other => other,
    }
}

fn editor<'a>(app: &'a mut Snowkite, id: &str) -> Option<&'a mut Editor> {
    view(app, id).editor.as_mut()
}

/// The text changed: it is a draft, and what is drawn round it is read again.
fn changed(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(editor) = editor(app, id) else { return };
    let typed = editor.typed.take();
    if typed.is_some_and(|letter| matches!(letter, '}' | ')' | ']')) && editor.on().0 == editor.on().1 && editor.language.is_some() {
        let change = code::close_line(&editor.edit.text, editor.edit.focus);
        editor.change(change);
    }
    if typed.is_some_and(|letter| letter.is_alphanumeric() || letter == '_') || editor.proposed.is_some() {
        editor.propose();
    }
    editor.fold();
    editor.look();
    let text = editor.edit.text.clone();
    act(app, tx, |files, _, effects| files.edit(id, &text, effects));
}

/// A change made by a command: kept when there was one.
fn command(app: &mut Snowkite, id: &str, tx: &mut Tx, act: impl FnOnce(&mut Editor) -> bool) -> bool {
    let Some(editor) = editor(app, id) else { return false };
    editor.typed = None;
    if !editor.read_only && act(editor) {
        editor.proposed = None;
        editor.unfold();
        editor.reveal = Some((editor.edit.focus, 1));
        changed(app, id, tx);
    }
    true
}

fn close_bar(app: &mut Snowkite, id: &str, tx: &mut Tx) -> bool {
    let Some(editor) = editor(app, id).filter(|editor| editor.bar.is_some()) else { return false };
    editor.bar = None;
    editor.look();
    tx.focus_in(editor.key.clone(), "input", false);
    true
}

fn open_bar(app: &mut Snowkite, id: &str, bar: Bar, tx: &mut Tx) -> bool {
    let Some(editor) = editor(app, id) else { return false };
    editor.typed = None;
    match bar {
        Bar::Find => editor.open_search(),
        Bar::Line => {
            let line = (editor.edit.line_of_byte(editor.edit.focus) + 1).to_string();
            editor.line = TextEdit::new(line.clone());
            editor.line.set_selection(0, line.len());
            editor.bar = Some(Bar::Line);
            editor.look();
        }
    }
    tx.focus_when_shown(format!("files-{id}-{}", if bar == Bar::Find { "find" } else { "line" }), false);
    true
}

/// The keys of the search, in the text and in its fields.
fn search_key(app: &mut Snowkite, id: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = event.mods;
    match &event.key {
        Key::Command('f') if !mods.shift && !mods.alt => open_bar(app, id, Bar::Find, tx),
        Key::Command('g') if mods.alt => open_bar(app, id, Bar::Line, tx),
        Key::Command('g') | Key::Function(3) => {
            let Some(editor) = editor(app, id) else { return false };
            if editor.bar != Some(Bar::Find) || !editor.query.valid() {
                return open_bar(app, id, Bar::Find, tx);
            }
            editor.step(mods.shift, tx);
            true
        }
        Key::Escape => close_bar(app, id, tx),
        _ => false,
    }
}

fn key(app: &mut Snowkite, id: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = event.mods;
    let Some(editor) = editor(app, id) else { return false };
    editor.typed = match &event.key {
        Key::Text(letters) if !mods.cmd && !mods.ctrl => letters.chars().next(),
        _ => None,
    };
    let plain = !mods.cmd && !mods.ctrl && !mods.alt && !mods.shift;
    if let Some(proposed) = editor.proposed.as_mut().filter(|_| plain) {
        let count = proposed.words.len();
        match event.key {
            Key::Down => proposed.at = (proposed.at + 1) % count,
            Key::Up => proposed.at = (proposed.at + count - 1) % count,
            Key::PageDown => proposed.at = (proposed.at + PROPOSED).min(count - 1),
            Key::PageUp => proposed.at = proposed.at.saturating_sub(PROPOSED),
            Key::Escape => editor.proposed = None,
            Key::Enter => return command(app, id, tx, Editor::take),
            Key::Left | Key::Right | Key::Home | Key::End => {
                editor.proposed = None;
                return false;
            }
            _ => return false,
        }
        return true;
    }
    if search_key(app, id, event, tx) {
        return true;
    }
    let language = self::editor(app, id).and_then(|editor| editor.language);
    let on = |act: fn(&str, (usize, usize)) -> Option<Change>| move |editor: &mut Editor| editor.change(act(&editor.edit.text, editor.on()));
    // a letter as it is on the keyboard, for the keys held with Ctrl or Option
    let letter = rune::dom_key(&event.key).map(|key| key.to_lowercase()).unwrap_or_default();
    match &event.key {
        Key::Command('s') if !mods.shift && !mods.alt => file::save_typed(app, id, tx),
        Key::Command('[') if mods.alt => return fold_here(app, id, true),
        Key::Command(']') if mods.alt => return fold_here(app, id, false),
        _ if mods.ctrl && mods.alt && letter == "[" => return fold_all(app, id, true),
        _ if mods.ctrl && mods.alt && letter == "]" => return fold_all(app, id, false),
        Key::Command('[') => return command(app, id, tx, on(|text, on| code::indent(text, on, false))),
        Key::Command(']') => return command(app, id, tx, on(|text, on| code::indent(text, on, true))),
        Key::Tab if !mods.cmd && !mods.ctrl && !mods.alt => {
            let more = !mods.shift;
            return command(app, id, tx, move |editor| editor.change(code::indent(&editor.edit.text, editor.on(), more)));
        }
        Key::Up if mods.alt && mods.shift => return command(app, id, tx, on(|text, on| code::copy_lines(text, on, true))),
        Key::Down if mods.alt && mods.shift => return command(app, id, tx, on(|text, on| code::copy_lines(text, on, false))),
        Key::Up if mods.alt && mods.cmd => return editor_does(app, id, |editor| editor.edit.add_caret_above(None)),
        Key::Down if mods.alt && mods.cmd => return editor_does(app, id, |editor| editor.edit.add_caret_below(None)),
        Key::Up if mods.alt => return command(app, id, tx, on(|text, on| code::move_lines(text, on, true))),
        Key::Down if mods.alt => return command(app, id, tx, on(|text, on| code::move_lines(text, on, false))),
        Key::Enter if mods.cmd => return command(app, id, tx, on(code::blank_line)),
        Key::Enter if plain && language.is_none_or(|language| language == "markdown") => {
            return command(app, id, tx, move |editor| !editor.edit.has_extra_carets() && editor.change(code::enter(&editor.edit.text, editor.on(), language)));
        }
        Key::Command('/') => return command(app, id, tx, move |editor| editor.change(code::toggle_comment(&editor.edit.text, editor.on(), language))),
        Key::Command('k') if mods.shift => return command(app, id, tx, on(code::delete_lines)),
        Key::Command('d') if !mods.shift => return editor_does(app, id, |editor| editor.edit.add_next_occurrence()),
        Key::Command('l') if mods.shift => {
            return editor_does(app, id, |editor| {
                let alike = Query { search: editor.edit.selected().replace('\\', "\\\\"), case: true, ..Query::default() }.matches(&editor.edit.text);
                editor.select_all(&alike)
            });
        }
        Key::Command('\\') if mods.shift => {
            return editor_does(app, id, |editor| {
                let caret = editor.edit.focus;
                let Some((open, close)) = match_bracket(&editor.edit.text, caret) else { return false };
                editor.edit.set_caret(if caret <= open + 1 { close + 1 } else { open });
                true
            });
        }
        _ if letter == "l" && !mods.cmd && (if cfg!(target_os = "macos") { mods.ctrl } else { mods.alt }) => {
            return editor_does(app, id, |editor| {
                let (from, to) = code::select_lines(&editor.edit.text, editor.on());
                editor.edit.set_selection(from, to);
                true
            });
        }
        _ if letter == " " && mods.ctrl => {
            return editor_does(app, id, |editor| {
                editor.propose();
                true
            });
        }
        // several carets become one, then what is selected is let go
        Key::Escape => {
            let Some(editor) = self::editor(app, id) else { return false };
            let (from, to) = editor.on();
            return editor.edit.clear_extra_carets()
                || from < to && {
                    editor.edit.set_caret(editor.edit.focus);
                    true
                };
        }
        _ => return false,
    }
    true
}

/// Something that changes no text.
fn editor_does(app: &mut Snowkite, id: &str, act: impl FnOnce(&mut Editor) -> bool) -> bool {
    if let Some(editor) = editor(app, id) {
        act(editor);
        editor.unfold();
    }
    true
}

/// The block the caret is in, the smallest first.
fn fold_here(app: &mut Snowkite, id: &str, close: bool) -> bool {
    editor_does(app, id, |editor| {
        let line = editor.edit.line_of_byte(editor.edit.focus);
        let around = editor.folds.iter_mut().filter(|fold| fold.collapsed != close && (fold.start_line == line || close && fold.contains_body_line(line)));
        let Some(fold) = around.min_by_key(|fold| fold.end_line - fold.start_line) else { return false };
        fold.collapsed = close;
        let start = fold.start_line;
        if close && line != start {
            let end = editor.edit.line_range(start).end;
            editor.edit.set_caret(end);
        }
        true
    })
}

fn fold_all(app: &mut Snowkite, id: &str, close: bool) -> bool {
    let Some(editor) = editor(app, id) else { return false };
    editor.folds.iter_mut().for_each(|fold| fold.collapsed = close);
    editor_does(app, id, |editor| {
        if close {
            editor.edit.set_caret(0);
        }
        true
    })
}

fn kit(theme: &Theme) -> Kit {
    let c = &theme.colors;
    let mut kit = Kit::neutral(!theme.light);
    kit.c.text_base = c.text;
    kit.c.text_muted = c.text_muted;
    kit.c.text_faint = c.text.alpha(0.28);
    kit.c.hover = c.tint_1;
    kit.c.icon_weaker = c.text_muted;
    kit.c.border_focus = c.accent;
    // the numbers are on the ground of the text, with no edge
    kit.c.layer_01 = Color::TRANSPARENT;
    kit.c.border_muted = Color::TRANSPARENT;
    kit
}

fn syntax(theme: &Theme) -> SyntaxTheme {
    let c = &theme.colors;
    // the page's `.tok-*`: what CodeMirror calls a function or a variable has the colour of the text
    [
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
    ]
    .into_iter()
    .fold(SyntaxTheme::neutral(!theme.light), |theme, (kind, color)| theme.with(kind, color))
    .with_weight(Syntax::Heading, sizes::SEMIBOLD)
}

/// What is lit in the text: the brackets round the caret, the matches, the other places of what is selected.
fn lit(editor: &Editor, theme: &Theme) -> Vec<TextHighlight> {
    let c = &theme.colors;
    let mut all = vec![];
    let sight = editor.in_sight();
    let (from, to) = editor.on();
    let light = |at: Range<usize>, color| TextHighlight::new(at, color).radius(2.0).vpad(0.0);
    let first = editor.found.partition_point(|at| at.end <= sight.start);
    for at in editor.found[first..].iter().take_while(|at| at.start < sight.end) {
        all.push(light(at.clone(), c.permission.alpha(if (at.start, at.end) == (from, to) { 0.5 } else { 0.22 })));
    }
    if from == to {
        if let Some((open, close)) = match_bracket(&editor.edit.text, from) {
            all.extend([open, close].map(|at| light(at..at + 1, c.tint_3).ring(c.text.alpha(0.3), 1.0)));
        }
    } else if all.is_empty() && to - from <= 200 {
        let selected = editor.edit.selected();
        let alike: Vec<usize> = editor.edit.text[sight.clone()].match_indices(selected).map(|(at, _)| at + sight.start).filter(|at| *at != from).take(ALIKE + 1).collect();
        if alike.len() <= ALIKE && !selected.trim().is_empty() {
            all.extend(alike.into_iter().map(|at| light(at..at + selected.len(), c.tint_2)));
        }
    }
    all
}

pub(super) fn pane(app: &Snowkite, id: &str, editor: &Editor, _: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let name = editor.path.rsplit('/').next().unwrap_or_default();
    let (sized, pointed) = (id.to_owned(), id.to_owned());
    let mut body = col().key(format!("files-{id}-text")).w_full().grow(1.0).min_h(0.0).clip_rounded(0.0);
    body = body.on_layout_tx(move |app: &mut Snowkite, [_, _, width, height]: [f32; 4], _: &mut Tx| {
        if let Some(editor) = self::editor(app, &sized) {
            editor.size = (width, height);
        }
    });
    body = body.on_hover_change(move |app: &mut Snowkite, on, _| {
        if let Some(editor) = self::editor(app, &pointed) {
            editor.pointed = on;
        }
    });
    let whole = col().key(format!("files-{id}-code-pane")).w_full().grow(1.0).min_h(0.0).children(editor.bar.map(|bar| self::bar(id, editor, bar, theme)));
    if editor.size.1 <= 0.0 {
        return whole.child(body);
    }
    let digits = editor.lines.ilog10() as f32 + 1.0;
    let gutter = (20.0 + digits * sizes::TEXT_SM * 0.6).max(44.0) + FOLDS;
    let mut kit = kit(theme);
    if !editor.pointed {
        kit.c.icon_weaker = Color::TRANSPARENT;
    }
    let line = editor.edit.line_of_byte(editor.edit.focus);
    let here = editor.edit.line_range(line);
    let (edited, pressed, wrote, moved, folded) = (id.to_owned(), id.to_owned(), id.to_owned(), id.to_owned(), id.to_owned());
    let code = CodeEditor::new(&editor.edit)
        .key(editor.key.clone())
        .label((t().session.explorer.editor)(name))
        .language_opt(editor.language.map(str::to_owned))
        .syntax_theme(syntax(theme))
        .style(TextStyle::new(sizes::TEXT_SM, sizes::REGULAR).lh(LINE).mono())
        .plain()
        .rows(1)
        .height(editor.size.1)
        .scroll_bar(true)
        .padding(PAD, PAD)
        .gutter_width(gutter)
        .wrap_anywhere(true)
        .indent(IndentStyle::Spaces(2))
        .auto_close_pairs(true)
        .highlight_matching_brackets(false)
        // the line of the caret is lit, not its number's place
        .highlight_active_line(false)
        .line_fill(LineFill::new(here.start, here.end).bg(theme.colors.tint_1).outset(PAD, 0.0))
        .gutter_line_fill(GutterLineFill::line(line).number_color(theme.colors.text))
        .read_only(editor.read_only)
        .caret_color(theme.colors.accent)
        .selection_color(theme.colors.tint_4)
        .text_highlights(lit(editor, theme))
        .folds(&editor.folds)
        .on_fold_toggle(move |app: &mut Snowkite, line, _| {
            if let Some(editor) = self::editor(app, &folded) {
                rune_kit::code_editor::toggle_fold(&mut editor.folds, line);
            }
        })
        .layout_handle(&editor.layout)
        .on_edit_opt(move |app: &mut Snowkite| app.files.views.get_mut(&edited).and_then(|view| view.editor.as_mut()).map(|editor| &mut editor.edit))
        .on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| key(app, &pressed, event, tx))
        .on_change(move |app: &mut Snowkite, tx: &mut Tx| changed(app, &wrote, tx))
        .on_input_selection(move |app: &mut Snowkite, _: &mut Tx| {
            if let Some(editor) = self::editor(app, &moved) {
                editor.unfold();
                let caret = editor.edit.focus;
                let writing = |from: usize| from < caret && editor.edit.text[from..caret].chars().all(|letter| letter.is_alphanumeric() || letter == '_');
                if editor.proposed.as_ref().is_some_and(|proposed| !writing(proposed.from)) {
                    editor.proposed = None;
                }
            }
        })
        .build(&kit);
    whole.child(body.child(code).children(proposals(id, editor, gutter, theme)))
}

/// The words proposed, under the one being written.
fn proposals(id: &str, editor: &Editor, gutter: f32, theme: &Theme) -> Option<El> {
    let c = &theme.colors;
    let proposed = editor.proposed.as_ref()?;
    let [x, y] = editor.layout.position_for_byte(proposed.from)?;
    let first = (proposed.at + 1).saturating_sub(PROPOSED);
    let shown = proposed.words.iter().enumerate().skip(first).take(PROPOSED);
    let lines = shown.map(|(at, word)| {
        let of = id.to_owned();
        let on = at == proposed.at;
        let line = row().w_full().h(PROPOSED_LINE).px(sizes::SPACE_2).items_center().role("option").label(word.clone()).a11y_selected(on).cursor(Cursor::Pointer);
        let line = if on { line.fill(c.accent_soft) } else { line };
        line.child(text(word.clone()).font(sizes::SMALL.mono()).color(c.text).truncate().a11y_hidden()).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            command(app, &of, tx, |editor| {
                if let Some(proposed) = &mut editor.proposed {
                    proposed.at = at;
                }
                editor.take()
            });
        })
    });
    let count = proposed.words.len().min(PROPOSED) as f32;
    let high = count * PROPOSED_LINE + 2.0;
    let line = PAD + y - editor.layout.scroll_offset()[1];
    // above when there is no room under
    let top = if line + LINE + high > editor.size.1 && line > high { line - high } else { line + LINE };
    let shadow = Shadow { x: 0.0, y: 8.0, blur: 24.0, spread: 0.0, color: c.shade_2, inset: false };
    let list = col().key(format!("files-{id}-proposed")).role("listbox").label("Completions").min_w(120.0).max_w(320.0).children(lines);
    let left = (gutter + PAD + x).min((editor.size.0 - 160.0).max(0.0));
    Some(list.absolute(left, top).fill(c.field).border(1.0, c.border).radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD).box_shadow(shadow))
}

/// A field of the search, smaller than the others of the app.
fn field(id: &str, key: &str, name: &str, edit: &TextEdit, theme: &Theme, of: fn(&mut Editor) -> &mut TextEdit, enter: fn(&mut Snowkite, &str, bool, &mut Tx)) -> El {
    let c = &theme.colors;
    let (edited, wrote, pressed) = (id.to_owned(), id.to_owned(), id.to_owned());
    let input = TextField::input(edit, sizes::SMALL)
        .key(format!("files-{id}-{key}"))
        .label(name.to_owned())
        .placeholder(name.to_owned(), c.text_faint)
        .on_edit(move |app: &mut Snowkite| match app.files.views.get_mut(&edited).and_then(|view| view.editor.as_mut()) {
            Some(editor) => of(editor),
            None => &mut app.files.blank,
        })
        .on_change(move |app: &mut Snowkite, _: &mut Tx| {
            if let Some(editor) = self::editor(app, &wrote) {
                editor.query.search.clone_from(&editor.search.text);
                editor.query.replace.clone_from(&editor.replace.text);
                editor.look();
            }
        })
        .on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            if event.key == Key::Enter {
                enter(app, &pressed, event.mods.shift, tx);
                return true;
            }
            search_key(app, &pressed, event, tx)
        })
        .build()
        .color(c.text)
        .no_focus_ring();
    let body = row().w(164.0).h(25.6).px(sizes::SPACE_2).items_center().radius(sizes::RADIUS_SM).fill(c.canvas).border(1.0, c.border);
    body.focus_within_ring(1.0, -1.0, c.accent).child(input.grow(1.0).min_w(0.0))
}

fn press(id: &str, key: &str, words: &str, theme: &Theme, act: impl Fn(&mut Snowkite, &str, &mut Tx) + 'static) -> El {
    let c = &theme.colors;
    let of = id.to_owned();
    let body = row().key(format!("files-{id}-{key}")).h(25.6).px(sizes::SPACE_2).items_center().radius(sizes::RADIUS_SM).fill(c.work).hover_fill(c.field).border(1.0, c.border);
    let body = body.cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).child(text(words.to_owned()).font(sizes::SMALL).color(c.text).a11y_hidden());
    headless::Button::new(body).label(words.to_owned()).on_press(move |app: &mut Snowkite, tx: &mut Tx| act(app, &of, tx)).build()
}

fn check(id: &str, key: &str, words: &str, on: bool, theme: &Theme, of: fn(&mut Query) -> &mut bool) -> El {
    let c = &theme.colors;
    let held = id.to_owned();
    let mut mark = el().size(13.0, 13.0).center().radius(2.5);
    mark = if on { mark.fill(c.accent) } else { mark.fill(c.canvas).border(1.0, c.tint_4) };
    let mark = mark.children(on.then(|| icons::sized(icons::check(), 10.0).color(c.accent_text)));
    let body = row().key(format!("files-{id}-{key}")).gap(4.0).items_center().radius(sizes::RADIUS_XS).focus_ring(2.0, 2.0, c.focus).cursor(Cursor::Pointer);
    let body = body.child(mark).child(text(words.to_owned()).font(sizes::SMALL).color(c.text_muted).a11y_hidden());
    let toggle = move |app: &mut Snowkite| {
        if let Some(editor) = self::editor(app, &held) {
            let on = of(&mut editor.query);
            *on = !*on;
            editor.look();
        }
    };
    headless::Checkbox::new(on, body).label(words.to_owned()).on_toggle(toggle).build()
}

/// The line above the text: what to look for and to put in its place, or the line to go to.
fn bar(id: &str, editor: &Editor, bar: Bar, theme: &Theme) -> El {
    let c = &theme.colors;
    let line = row().grow(1.0).min_w(0.0).flex_wrap().items_center().gaps(sizes::SPACE_1, sizes::SPACE_2);
    let line = match bar {
        Bar::Find => {
            let find = field(id, "find", "Find", &editor.search, theme, |editor| &mut editor.search, step);
            let line = line
                .child(find)
                .child(press(id, "next", "next", theme, move |app, id, tx| step(app, id, false, tx)))
                .child(press(id, "previous", "previous", theme, move |app, id, tx| step(app, id, true, tx)))
                .child(press(id, "all", "all", theme, |app, id, tx| {
                    if let Some(editor) = self::editor(app, id) {
                        let found = editor.found.clone();
                        editor.select_all(&found);
                        tx.focus_in(editor.key.clone(), "input", false);
                    }
                }))
                .child(check(id, "case", "match case", editor.query.case, theme, |query| &mut query.case))
                .child(check(id, "regexp", "regexp", editor.query.regexp, theme, |query| &mut query.regexp))
                .child(check(id, "word", "by word", editor.query.word, theme, |query| &mut query.word));
            if editor.read_only {
                line
            } else {
                let one = |app: &mut Snowkite, id: &str, tx: &mut Tx| replace(app, id, false, tx);
                line.child(field(id, "replace", "Replace", &editor.replace, theme, |editor| &mut editor.replace, |app, id, _, tx| replace(app, id, false, tx)))
                    .child(press(id, "replace-one", "replace", theme, one))
                    .child(press(id, "replace-all", "replace all", theme, |app, id, tx| replace(app, id, true, tx)))
            }
        }
        Bar::Line => line
            .child(text("Go to line").font(sizes::SMALL).color(c.text_muted).a11y_hidden())
            .child(field(id, "line", "Go to line", &editor.line, theme, |editor| &mut editor.line, |app, id, _, tx| go(app, id, tx)))
            .child(press(id, "go", "go", theme, go)),
    };
    let of = id.to_owned();
    let cross = crate::kit::icon_button(format!("files-{id}-bar-close"), "close", icons::close()).small();
    let cross = cross
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            close_bar(app, &of, tx);
        })
        .build(theme);
    let body = row().w_full().items_center().gap(sizes::SPACE_2).py(sizes::SPACE_2).pl(sizes::SPACE_3).pr(sizes::SPACE_2).fill(c.field).child(line).child(cross);
    col().key(format!("files-{id}-bar")).w_full().child(body).child(el().w_full().h(sizes::BORDER).fill(c.border))
}

fn step(app: &mut Snowkite, id: &str, back: bool, tx: &mut Tx) {
    if let Some(editor) = editor(app, id) {
        editor.step(back, tx);
    }
}

fn replace(app: &mut Snowkite, id: &str, all: bool, tx: &mut Tx) {
    let Some(editor) = editor(app, id).filter(|editor| !editor.read_only) else { return };
    editor.typed = None;
    if if all { editor.replace_all(tx) } else { editor.replace_one(tx) } {
        changed(app, id, tx);
    }
}

fn go(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(editor) = editor(app, id) else { return };
    if let Some(at) = find::go_to(&editor.edit.text, editor.edit.focus, &editor.line.text) {
        editor.select((at, at), tx);
    }
    close_bar(app, id, tx);
}
