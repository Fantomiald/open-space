//! The terminal engine: `alacritty_terminal` behind what the window needs. The bytes of the server's shell go in,
//! rows of coloured cells come out, and what the user does becomes the bytes the program expects.

mod find;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use alacritty_terminal::Term;
use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line as GridLine, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{Config, Osc52, TermMode, viewport_to_point};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Processor, Rgb};
use serde::Deserialize;

pub use find::Match;

/// Lines kept above the screen, as the page's terminal.
const HISTORY: usize = 5000;
/// Every colour of a text keeps at least this contrast with what is under it (WCAG AA), as the page's terminal.
const CONTRAST: f64 = 4.5;
/// At most this many UTF-16 units per message of input: `MAX_TERMINAL_INPUT` (shared/terminal.ts).
const INPUT: usize = 65_536;

/// The colours, as 0xRRGGBB. The sixteen ANSI ones are those of src/design/terminal-palette.ts.
#[derive(Debug, PartialEq)]
pub struct Palette {
    pub ansi: [u32; 16],
    pub foreground: u32,
    pub background: u32,
    pub cursor: u32,
    pub selection: u32,
    pub found: u32,
    pub found_current: u32,
}

impl Palette {
    /// The page's dark tokens: the sunken surface, the text, the accent and its soft form laid over the surface.
    pub const DARK: Palette = Palette {
        ansi: [0x1d2333, 0xff8f8a, 0x6fdc9b, 0xffb866, 0x8cc2ff, 0xf29bd2, 0x7fd8e0, 0xc9d0e0, 0x5c6580, 0xffb3ae, 0x9cf0bf, 0xffd29e, 0xb5d8ff, 0xf9c1e4, 0xa9ecf1, 0xf3f5fb],
        foreground: 0xe7e9ec,
        background: 0x0a0c10,
        cursor: 0xe8e8ea,
        selection: 0x2f3135,
        found: 0x2f3135,
        found_current: 0xe8e8ea,
    };
    pub const LIGHT: Palette = Palette {
        ansi: [0x1d2333, 0xc4302b, 0x1f8a4c, 0x9a6700, 0x2563c9, 0xa3329b, 0x0e7c86, 0x6b7280, 0x4b5563, 0xd9443f, 0x22a05a, 0xb07a00, 0x3b7ae0, 0xbb44b2, 0x11929d, 0x374151],
        foreground: 0x1d2333,
        background: 0xffffff,
        cursor: 0x1d2333,
        selection: 0xd6dbe6,
        found: 0xd6dbe6,
        found_current: 0x1d2333,
    };

    /// A colour of the 256: the ANSI ones, the 6×6×6 cube, the greys.
    fn indexed(&self, index: u8) -> u32 {
        match index {
            0..16 => self.ansi[usize::from(index)],
            16..232 => {
                let at = u32::from(index - 16);
                let level = |step: u32| if step == 0 { 0 } else { 55 + 40 * step };
                (level(at / 36) << 16) | (level(at / 6 % 6) << 8) | level(at % 6)
            }
            _ => (8 + 10 * u32::from(index - 232)) * 0x010101,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// One character on the screen, its colours already worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub column: u16,
    /// columns it takes: 2 for a wide character
    pub width: u16,
    pub character: char,
    /// what combines with it
    pub marks: String,
    pub foreground: u32,
    /// none: the terminal's own
    pub background: Option<u32>,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: Underline,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Line {
    /// in order, one per character: a blank is there too
    pub cells: Vec<Cell>,
    /// the text runs on into the next line
    pub wraps: bool,
}

impl Line {
    /// What the line reads, without the blanks at its end.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for cell in &self.cells {
            text.push(cell.character);
            text.push_str(&cell.marks);
        }
        text.truncate(text.trim_end().len());
        text
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    Block,
    Hollow,
    Underline,
    Beam,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cursor {
    pub column: u16,
    pub row: u16,
    pub shape: Shape,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub control: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key<'a> {
    Text(&'a str),
    Enter,
    Tab,
    Backspace,
    Delete,
    Insert,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Function(u8),
}

/// What a selection takes from where it starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick {
    Characters,
    Word,
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pointer {
    Press,
    Drag,
    Release,
    /// moved with no button held
    Move,
}

/// A shell of the server (shared/terminal.ts).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub id: String,
    pub session_id: String,
    /// once it has ended
    pub exit_code: Option<i64>,
}

/// What the server says about its shells (shared/protocol.ts).
#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Said {
    TerminalTabs {
        available: bool,
        tabs: Vec<Tab>,
    },
    TerminalOpened {
        request_id: String,
        terminal_id: Option<String>,
        error: Option<String>,
    },
    TerminalOutput {
        terminal_id: String,
        data: String,
        #[serde(default)]
        replay: bool,
    },
}

/// None: a message about something else.
pub fn said(message: &str) -> Option<Said> {
    serde_json::from_str(message).ok()
}

/// Past this many bytes waiting, the oldest output is skipped.
pub const BACKLOG: usize = 2 << 20;
/// What stays of it then, at most.
const KEPT: usize = BACKLOG / 2;
/// Lines that stay after those of the history: more than a screen has.
const SPARE: usize = 1000;

/// Output heard and not read yet. A program can write faster than it can be read: what waits is bounded, so that
/// the window stays close to what the program says now.
#[derive(Default)]
pub struct Backlog {
    pieces: std::collections::VecDeque<String>,
    bytes: usize,
}

impl Backlog {
    /// True when what was skipped leaves a hole in the history.
    pub fn push(&mut self, data: String) -> bool {
        self.bytes += data.len();
        self.pieces.push_back(data);
        self.bytes > BACKLOG && self.skip()
    }

    /// Skips the oldest output: what would have left the history anyway, else all but the last `KEPT` bytes.
    fn skip(&mut self) -> bool {
        let all: String = self.pieces.drain(..).collect();
        let mut floor = all.len().saturating_sub(KEPT);
        let near = &all.as_bytes()[floor..];
        let whole = near.iter().enumerate().rev().filter(|(_, byte)| **byte == b'\n').nth(HISTORY + SPARE);
        let cut = match whole {
            Some((at, _)) => floor + at + 1,
            None => {
                // on a line break or before an escape, never inside a sequence
                match near.iter().take(4096).position(|byte| matches!(byte, b'\n' | 0x1b)) {
                    Some(at) => floor + at + usize::from(near[at] == b'\n'),
                    None => {
                        while !all.is_char_boundary(floor) {
                            floor += 1;
                        }
                        floor
                    }
                }
            }
        };
        // whatever was being read is given up, and the colour with it
        let kept = format!("\x18\x1b[m{}{}", modes(&all[..cut]), &all[cut..]);
        self.bytes = kept.len();
        self.pieces.push_back(kept);
        whole.is_none()
    }

    /// The next piece to read, `most` bytes at most, or a little more to end a character.
    pub fn take(&mut self, most: usize) -> Option<String> {
        let mut piece = self.pieces.pop_front()?;
        if piece.len() > most {
            let cut = (most..=piece.len()).find(|at| piece.is_char_boundary(*at)).unwrap_or(piece.len());
            self.pieces.push_front(piece.split_off(cut));
        }
        self.bytes -= piece.len();
        Some(piece)
    }

    pub fn waiting(&self) -> usize {
        self.bytes
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// What `skipped` asked of the terminal itself and still holds: full screen, bracketed paste, mouse, cursor.
fn modes(skipped: &str) -> String {
    // the last word on each, in the order they were said
    let mut held: Vec<(&str, u8)> = Vec::new();
    for (at, mark) in skipped.match_indices("\x1b[?") {
        let rest = &skipped[at + mark.len()..];
        let Some(end) = rest.find(|c: char| !(c.is_ascii_digit() || c == ';')) else { continue };
        let (number, letter) = (&rest[..end], rest.as_bytes()[end]);
        // 2026 holds the drawing back: nothing to keep
        if matches!(letter, b'h' | b'l') && number != "2026" {
            held.retain(|(known, _)| *known != number);
            held.push((number, letter));
        }
    }
    held.iter().map(|(number, letter)| format!("\x1b[?{number}{}", char::from(*letter))).collect()
}

/// What the parser says as it reads, kept until it is looked at.
#[derive(Clone, Default)]
struct Heard(Rc<RefCell<Vec<Event>>>);

impl EventListener for Heard {
    fn send_event(&self, event: Event) {
        self.0.borrow_mut().push(event);
    }
}

#[derive(Clone, Copy)]
struct Size {
    columns: usize,
    rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

pub struct Engine {
    term: Term<Heard>,
    parser: Processor,
    heard: Heard,
    size: Size,
}

fn rgb(colour: u32) -> Rgb {
    let [_, r, g, b] = colour.to_be_bytes();
    Rgb { r, g, b }
}

fn hex(colour: Rgb) -> u32 {
    u32::from_be_bytes([0, colour.r, colour.g, colour.b])
}

fn contrast(one: u32, other: u32) -> f64 {
    rgb(one).contrast(rgb(other))
}

/// `from` moved `share` of the way to `to`.
fn mix(from: u32, to: u32, share: f64) -> u32 {
    let (from, to) = (rgb(from), rgb(to));
    let channel = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * share).round() as u8;
    hex(Rgb { r: channel(from.r, to.r), g: channel(from.g, to.g), b: channel(from.b, to.b) })
}

/// `text`, darker or lighter until it can be read on `under`: away from it first.
fn readable(text: u32, under: u32, at_least: f64) -> u32 {
    if contrast(text, under) >= at_least {
        return text;
    }
    let darker = rgb(text).luminance() < rgb(under).luminance();
    let ends = if darker { [0x000000, 0xffffff] } else { [0xffffff, 0x000000] };
    ends.iter().flat_map(|end| (1..=10).map(|step| mix(text, *end, f64::from(step) / 10.0))).find(|colour| contrast(*colour, under) >= at_least).unwrap_or(ends[0])
}

fn named(palette: &Palette, index: usize) -> u32 {
    match index {
        0..256 => palette.indexed(index as u8),
        index if index == NamedColor::Background as usize => palette.background,
        index if index == NamedColor::Cursor as usize => palette.cursor,
        _ => palette.foreground,
    }
}

/// The colour a cell names, unless the program gave that name another one.
fn resolve(colour: Color, set: &Colors, palette: &Palette) -> u32 {
    let index = match colour {
        Color::Spec(rgb) => return hex(rgb),
        Color::Indexed(index) => usize::from(index),
        Color::Named(name) => name as usize,
    };
    set[index].map_or_else(|| named(palette, index), hex)
}

/// Bold text in one of the first eight colours is drawn in the bright one.
fn brightened(colour: Color) -> Color {
    match colour {
        Color::Named(name) if (name as usize) < 8 => Color::Indexed(name as u8 + 8),
        Color::Indexed(index) if index < 8 => Color::Indexed(index + 8),
        other => other,
    }
}

fn cell(column: usize, from: &alacritty_terminal::term::cell::Cell, over: Option<u32>, set: &Colors, palette: &Palette) -> Cell {
    let flags = from.flags;
    let bold = flags.contains(Flags::BOLD);
    let mut foreground = resolve(if bold { brightened(from.fg) } else { from.fg }, set, palette);
    let mut background = resolve(from.bg, set, palette);
    if flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut foreground, &mut background);
    }
    if let Some(over) = over {
        background = over;
        if over == palette.found_current {
            foreground = palette.background;
        }
    }
    let dim = flags.contains(Flags::DIM);
    if dim {
        foreground = mix(foreground, background, 0.5);
    }
    foreground = if flags.contains(Flags::HIDDEN) { background } else { readable(foreground, background, if dim { CONTRAST / 2.0 } else { CONTRAST }) };
    let underline = [
        (Flags::UNDERLINE, Underline::Single),
        (Flags::DOUBLE_UNDERLINE, Underline::Double),
        (Flags::UNDERCURL, Underline::Curly),
        (Flags::DOTTED_UNDERLINE, Underline::Dotted),
        (Flags::DASHED_UNDERLINE, Underline::Dashed),
    ]
    .into_iter()
    .find_map(|(flag, underline)| flags.contains(flag).then_some(underline));
    Cell {
        column: column as u16,
        width: if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 },
        // a tab is kept in its first cell, to be copied as one
        character: if from.c == '\t' { ' ' } else { from.c },
        marks: from.zerowidth().into_iter().flatten().collect(),
        foreground,
        background: (background != palette.background).then_some(background),
        bold,
        italic: flags.contains(Flags::ITALIC),
        strike: flags.contains(Flags::STRIKEOUT),
        // a program's link shows as one
        underline: underline.unwrap_or(if from.hyperlink().is_some() { Underline::Dashed } else { Underline::None }),
    }
}

fn web(address: &str) -> bool {
    address.starts_with("http://") || address.starts_with("https://")
}

/// What no address holds.
fn ends_address(character: char) -> bool {
    character.is_whitespace() || character.is_control() || "<>\"'`{}|\\^".contains(character)
}

/// Where a written address ends: the punctuation of the sentence around it is not part of it.
fn address(written: &[char]) -> usize {
    let mut end = written.iter().position(|c| ends_address(*c)).unwrap_or(written.len());
    let count = |wanted: char| written[..end].iter().filter(|c| **c == wanted).count();
    // brackets closed and never opened in the address
    let mut round = count(')').saturating_sub(count('('));
    let mut square = count(']').saturating_sub(count('['));
    while end > 0 {
        match written[end - 1] {
            ')' if round > 0 => round -= 1,
            ']' if square > 0 => square -= 1,
            '.' | ',' | ';' | ':' | '!' | '?' => {}
            _ => break,
        }
        end -= 1;
    }
    end
}

/// What Ctrl and a key send.
fn control(text: &str) -> Option<char> {
    let mut characters = text.chars();
    let character = characters.next().filter(|_| characters.next().is_none())?;
    Some(match character {
        'a'..='z' | 'A'..='Z' => char::from(character as u8 & 0x1f),
        ' ' | '@' | '2' => '\0',
        '[' | '3' => '\x1b',
        '\\' | '4' => '\x1c',
        ']' | '5' => '\x1d',
        '^' | '6' => '\x1e',
        '_' | '/' | '7' => '\x1f',
        '?' | '8' => '\x7f',
        already if already.is_control() => already,
        _ => return None,
    })
}

fn term(size: Size, heard: Heard) -> Term<Heard> {
    Term::new(Config { scrolling_history: HISTORY, osc52: Osc52::Disabled, ..Config::default() }, &size, heard)
}

impl Engine {
    pub fn new(columns: u16, rows: u16) -> Self {
        let size = Size { columns: usize::from(columns.max(2)), rows: usize::from(rows.max(1)) };
        let heard = Heard::default();
        Self { term: term(size, heard.clone()), parser: Processor::new(), heard, size }
    }

    pub fn size(&self) -> (u16, u16) {
        (self.size.columns as u16, self.size.rows as u16)
    }

    /// Reads what the program wrote, however it was cut. What comes back is what a real terminal answers to the
    /// program's questions, to be sent to it.
    pub fn feed(&mut self, data: &str, palette: &Palette) -> String {
        self.parser.advance(&mut self.term, data.as_bytes());
        self.answers(palette)
    }

    fn answers(&mut self, palette: &Palette) -> String {
        let mut answers = String::new();
        for event in self.heard.0.take() {
            match event {
                Event::PtyWrite(text) => answers.push_str(&text),
                Event::ColorRequest(index, write) => answers.push_str(&write(rgb(self.term.colors()[index].map_or_else(|| named(palette, index), hex)))),
                _ => {}
            }
        }
        answers
    }

    /// Starts over from what the server remembers of the shell's output. Its old questions are not answered: the
    /// program has long stopped waiting, and the shell would read the answers as typed.
    pub fn replay(&mut self, data: &str) {
        self.term = term(self.size, self.heard.clone());
        self.parser = Processor::new();
        self.parser.advance(&mut self.term, data.as_bytes());
        self.show_held();
        self.heard.0.take();
    }

    /// When a program holds back its drawing (a synchronized update), the latest time it may be shown.
    pub fn held_until(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    /// Shows what is held back, when the program did not.
    pub fn show_held(&mut self) {
        if self.held_until().is_some() {
            self.parser.stop_sync(&mut self.term);
        }
    }

    /// True when the size changed.
    pub fn resize(&mut self, columns: u16, rows: u16) -> bool {
        let size = Size { columns: usize::from(columns.max(2)), rows: usize::from(rows.max(1)) };
        if (size.columns, size.rows) == (self.size.columns, self.size.rows) {
            return false;
        }
        self.size = size;
        self.term.resize(size);
        true
    }

    /// The grid's point of a cell on screen.
    fn point(&self, column: u16, row: u16) -> Point {
        let column = usize::from(column).min(self.size.columns - 1);
        let row = usize::from(row).min(self.size.rows - 1);
        viewport_to_point(self.scrolled(), Point::new(row, Column(column)))
    }

    /// The rows on screen.
    pub fn lines(&self, palette: &Palette) -> Vec<Line> {
        self.lines_with(palette, "")
    }

    /// The same, with what is searched marked where it is on screen (`needle`, from `fold_query`).
    pub fn lines_with(&self, palette: &Palette, needle: &str) -> Vec<Line> {
        let content = self.term.renderable_content();
        let grid = self.term.grid();
        let found = self.found_on_screen(needle);
        let selected = content.selection.map(|selection| Match { start: selection.start, end: selection.end });
        (0..self.size.rows)
            .map(|row| {
                let line = viewport_to_point(content.display_offset, Point::new(row, Column(0))).line;
                let cells = (0..self.size.columns)
                    .map(|column| (column, &grid[line][Column(column)]))
                    .filter(|(_, from)| !from.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER))
                    .map(|(column, from)| {
                        let at = Point::new(line, Column(column));
                        let over = match found.iter().find(|found| found.contains(at)) {
                            Some(found) if Some(*found) == selected => Some(palette.found_current),
                            _ if content.selection.is_some_and(|selection| selection.contains(at)) => Some(palette.selection),
                            found => found.map(|_| palette.found),
                        };
                        cell(column, from, over, content.colors, palette)
                    })
                    .collect();
                Line { cells, wraps: grid[line][Column(self.size.columns - 1)].flags.contains(Flags::WRAPLINE) }
            })
            .collect()
    }

    pub fn cursor(&self) -> Option<Cursor> {
        let cursor = self.term.renderable_content().cursor;
        let shape = match cursor.shape {
            CursorShape::Block => Shape::Block,
            CursorShape::HollowBlock => Shape::Hollow,
            CursorShape::Underline => Shape::Underline,
            CursorShape::Beam => Shape::Beam,
            CursorShape::Hidden => return None,
        };
        let row = usize::try_from(cursor.point.line.0 + self.scrolled() as i32).ok().filter(|row| *row < self.size.rows)?;
        Some(Cursor { column: cursor.point.column.0 as u16, row: row as u16, shape })
    }

    /// Lines up in the history, 0 at the end.
    pub fn scrolled(&self) -> usize {
        self.term.grid().display_offset()
    }

    /// Positive: back into the history.
    pub fn scroll(&mut self, lines: i32) {
        self.term.scroll_display(Scroll::Delta(lines));
    }

    pub fn to_end(&mut self) {
        self.term.scroll_display(Scroll::Bottom);
    }

    pub fn alternate(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    /// The program hears the mouse itself.
    pub fn takes_mouse(&self) -> bool {
        self.term.mode().intersects(TermMode::MOUSE_MODE)
    }

    pub fn select(&mut self, pick: Pick, column: u16, row: u16, right_half: bool) {
        let kind = match pick {
            Pick::Characters => SelectionType::Simple,
            Pick::Word => SelectionType::Semantic,
            Pick::Line => SelectionType::Lines,
        };
        self.term.selection = Some(Selection::new(kind, self.point(column, row), if right_half { Side::Right } else { Side::Left }));
    }

    pub fn select_to(&mut self, column: u16, row: u16, right_half: bool) {
        let point = self.point(column, row);
        if let Some(selection) = &mut self.term.selection {
            selection.update(point, if right_half { Side::Right } else { Side::Left });
        }
    }

    pub fn unselect(&mut self) {
        self.term.selection = None;
    }

    /// The selected text, without the blanks at the end of its lines.
    pub fn selected(&self) -> Option<String> {
        let text = self.term.selection_to_string()?;
        let text = text.split('\n').map(str::trim_end).collect::<Vec<_>>().join("\n");
        (!text.is_empty()).then_some(text)
    }

    /// The web address at a cell: the program's own link, or one written out.
    pub fn link_at(&self, column: u16, row: u16) -> Option<String> {
        let at = self.point(column, row);
        let grid = self.term.grid();
        if let Some(link) = grid[at.line][at.column].hyperlink() {
            return Some(link.uri().to_owned()).filter(|uri| web(uri));
        }
        // the whole text of the line the cell is part of, over the rows it wraps on
        let last = Column(self.size.columns - 1);
        let wraps = |line: GridLine| grid[line][last].flags.contains(Flags::WRAPLINE);
        let mut line = at.line;
        while line > self.term.topmost_line() && wraps(line - 1) {
            line -= 1;
        }
        let (mut text, mut clicked) = (Vec::new(), None);
        loop {
            for column in 0..self.size.columns {
                let cell = &grid[line][Column(column)];
                if !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                    text.push(cell.c);
                }
                if line == at.line && column == at.column.0 {
                    clicked = Some(text.len().saturating_sub(1));
                }
            }
            if line >= self.term.bottommost_line() || !wraps(line) {
                break;
            }
            line += 1;
        }
        let clicked = clicked?;
        // an address has no blank in it: it starts between the last one and the cell. Found first, then measured
        // once: a line may be very long.
        let starts = |at: &usize| ["http://", "https://"].iter().any(|scheme| text[*at..].iter().take(scheme.len()).copied().eq(scheme.chars()));
        let start = (0..=clicked).rev().take_while(|at| !ends_address(text[*at])).find(starts)?;
        let end = start + address(&text[start..]);
        (clicked < end).then(|| text[start..end].iter().collect())
    }

    /// What a key sends to the program.
    pub fn key(&self, key: Key, mods: Mods) -> Option<String> {
        let code = 1 + u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.control);
        let application = self.term.mode().contains(TermMode::APP_CURSOR);
        let cursor = |letter: char| match code {
            1 if application => format!("\x1bO{letter}"),
            1 => format!("\x1b[{letter}"),
            _ => format!("\x1b[1;{code}{letter}"),
        };
        let numbered = |number: u8| if code == 1 { format!("\x1b[{number}~") } else { format!("\x1b[{number};{code}~") };
        let meta = |sent: &str| if mods.alt { format!("\x1b{sent}") } else { sent.to_owned() };
        Some(match key {
            Key::Text("") => return None,
            Key::Text(text) if mods.control => meta(&control(text)?.to_string()),
            Key::Text(text) => meta(text),
            Key::Enter => meta("\r"),
            Key::Tab if mods.shift => "\x1b[Z".to_owned(),
            Key::Tab => meta("\t"),
            Key::Backspace => meta(if mods.control { "\x08" } else { "\x7f" }),
            Key::Escape => meta("\x1b"),
            Key::Up => cursor('A'),
            Key::Down => cursor('B'),
            Key::Right => cursor('C'),
            Key::Left => cursor('D'),
            Key::Home => cursor('H'),
            Key::End => cursor('F'),
            Key::Insert => numbered(2),
            Key::Delete => numbered(3),
            Key::PageUp => numbered(5),
            Key::PageDown => numbered(6),
            Key::Function(number @ 1..=4) => {
                let letter = char::from(b'P' + number - 1);
                if code == 1 { format!("\x1bO{letter}") } else { format!("\x1b[1;{code}{letter}") }
            }
            Key::Function(number @ 5..=12) => numbered([15, 17, 18, 19, 20, 21, 23, 24][usize::from(number - 5)]),
            Key::Function(_) => return None,
        })
    }

    /// What pasted text sends.
    pub fn paste(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        if !self.term.mode().contains(TermMode::BRACKETED_PASTE) {
            return text;
        }
        // without escapes, the text cannot close the mark and have the rest read as typed
        format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', ""))
    }

    /// What the mouse sends, when the program listens. `button`: 0 left, 1 middle, 2 right.
    pub fn mouse(&self, pointer: Pointer, button: u8, column: u16, row: u16, mods: Mods) -> Option<String> {
        let mode = self.term.mode();
        let code = match pointer {
            Pointer::Press | Pointer::Release => button,
            Pointer::Drag if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) => 32 + button,
            Pointer::Move if mode.contains(TermMode::MOUSE_MOTION) => 35,
            _ => return None,
        };
        self.report(code, pointer == Pointer::Release, column, row, mods)
    }

    fn report(&self, code: u8, release: bool, column: u16, row: u16, mods: Mods) -> Option<String> {
        let mode = self.term.mode();
        if !mode.intersects(TermMode::MOUSE_MODE) {
            return None;
        }
        let held = 4 * u8::from(mods.shift) + 8 * u8::from(mods.alt) + 16 * u8::from(mods.control);
        if mode.contains(TermMode::SGR_MOUSE) {
            return Some(format!("\x1b[<{};{};{}{}", code + held, column + 1, row + 1, if release { 'm' } else { 'M' }));
        }
        // the old form says each number as one character; what is sent here is text, so without the UTF-8 form it
        // stops where a character is one byte
        let limit = if mode.contains(TermMode::UTF8_MOUSE) { 2015 } else { 95 };
        if column >= limit || row >= limit {
            return None;
        }
        let code = if release { 3 } else { code } + held;
        let said = |number: u16| char::from_u32(32 + u32::from(number));
        Some(format!("\x1b[M{}{}{}", said(u16::from(code))?, said(column + 1)?, said(row + 1)?))
    }

    /// The wheel turned by `lines`, positive upwards: told to the program that listens, turned into arrows for a
    /// full screen one, else the history scrolls. What comes back is for the program. Shift keeps it for the history.
    pub fn wheel(&mut self, lines: i32, column: u16, row: u16, mods: Mods) -> String {
        let times = (lines.unsigned_abs() as usize).min(self.size.rows);
        let up = lines > 0;
        if !mods.shift && self.takes_mouse() {
            return self.report(if up { 64 } else { 65 }, false, column, row, mods).unwrap_or_default().repeat(times);
        }
        if !mods.shift && self.term.mode().contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            return self.key(if up { Key::Up } else { Key::Down }, Mods::default()).unwrap_or_default().repeat(times);
        }
        self.scroll(lines);
        String::new()
    }
}

/// What is typed or pasted, cut into the pieces the server takes.
pub fn chunks(data: &str) -> impl Iterator<Item = &str> {
    chunks_of(data, INPUT)
}

/// Pieces of `max` UTF-16 units at most, never splitting a character in two (`chunkInput`, src/state/terminals.ts).
pub fn chunks_of(data: &str, max: usize) -> impl Iterator<Item = &str> {
    let mut rest = data;
    std::iter::from_fn(move || {
        let mut units = 0;
        let end = rest.char_indices().find_map(|(at, character)| {
            units += character.len_utf16();
            (units > max && at > 0).then_some(at)
        });
        let (piece, after) = rest.split_at(end.unwrap_or(rest.len()));
        rest = after;
        (!piece.is_empty()).then_some(piece)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(columns: u16, rows: u16) -> Engine {
        Engine::new(columns, rows)
    }

    fn fed(data: &str) -> Engine {
        let mut engine = engine(20, 5);
        engine.feed(data, &Palette::DARK);
        engine
    }

    fn texts(engine: &Engine) -> Vec<String> {
        engine.lines(&Palette::DARK).iter().map(Line::text).collect()
    }

    fn first(engine: &Engine, character: char) -> Cell {
        engine.lines(&Palette::DARK).iter().flat_map(|line| &line.cells).find(|cell| cell.character == character).cloned().unwrap_or_else(|| panic!("no {character:?}"))
    }

    #[test]
    fn the_sixteen_colours_the_256_and_the_true_ones_are_drawn() {
        let engine = fed("\x1b[31ma\x1b[94mb\x1b[38;5;208mc\x1b[38;5;244md\x1b[38;2;10;200;30me\x1b[0m\x1b[48;5;21mf\x1b[0mg");
        let dark = &Palette::DARK;
        assert_eq!(first(&engine, 'a').foreground, dark.ansi[1]);
        assert_eq!(first(&engine, 'b').foreground, dark.ansi[12]);
        assert_eq!(first(&engine, 'c').foreground, 0xff8700);
        assert_eq!(first(&engine, 'd').foreground, 0x808080);
        assert_eq!(first(&engine, 'e').foreground, 0x0ac81e);
        assert_eq!(first(&engine, 'f').background, Some(0x0000ff));
        assert_eq!((first(&engine, 'g').foreground, first(&engine, 'g').background), (dark.foreground, None));
    }

    #[test]
    fn bold_is_bright_reverse_swaps_and_a_colour_too_dim_to_read_is_lifted() {
        let engine = fed("\x1b[1;32ma\x1b[0;7mb\x1b[0;30mc\x1b[0;3;4;9md\x1b[0;4:3me\x1b[0;8;31mf");
        let dark = &Palette::DARK;
        let a = first(&engine, 'a');
        assert_eq!((a.foreground, a.bold), (dark.ansi[10], true));
        let b = first(&engine, 'b');
        assert_eq!((b.foreground, b.background), (dark.background, Some(dark.foreground)));
        // black on the night: not readable as it is
        let c = first(&engine, 'c').foreground;
        assert_ne!(c, dark.ansi[0]);
        assert!(contrast(c, dark.background) >= 4.5, "{c:06x}");
        let d = first(&engine, 'd');
        assert_eq!((d.italic, d.underline, d.strike), (true, Underline::Single, true));
        assert_eq!(first(&engine, 'e').underline, Underline::Curly);
        // hidden text stays hidden: no lift
        assert_eq!(first(&engine, 'f').foreground, dark.background);
    }

    #[test]
    fn a_program_may_change_a_colour() {
        let engine = fed("\x1b]4;1;#123456\x07\x1b[41ma");
        assert_eq!(first(&engine, 'a').background, Some(0x123456));
    }

    #[test]
    fn the_colours_are_those_of_the_page() {
        let page = include_str!("../../../../../src/design/terminal-palette.ts");
        for (table, palette) in [("const ANSI_DARK", &Palette::DARK), ("const ANSI_LIGHT", &Palette::LIGHT)] {
            let written = page.split_once(table).and_then(|(_, rest)| rest.split_once("};")).expect(table).0;
            let colours: Vec<u32> = written.split('#').skip(1).map(|hex| u32::from_str_radix(&hex[..6], 16).unwrap()).collect();
            assert_eq!(colours, palette.ansi, "{table}");
        }
    }

    #[test]
    fn a_wide_character_takes_two_columns_and_marks_stay_with_theirs() {
        let engine = fed("a漢b e\u{301}🚀!");
        let line = &engine.lines(&Palette::DARK)[0];
        assert_eq!(line.text(), "a漢b e\u{301}🚀!");
        let places: Vec<(char, u16, u16)> = line.cells.iter().take(7).map(|cell| (cell.character, cell.column, cell.width)).collect();
        assert_eq!(places, [('a', 0, 1), ('漢', 1, 2), ('b', 3, 1), (' ', 4, 1), ('e', 5, 1), ('🚀', 6, 2), ('!', 8, 1)]);
        assert_eq!(first(&engine, 'e').marks, "\u{301}");
    }

    #[test]
    fn a_full_screen_program_leaves_the_screen_as_it_found_it() {
        let mut engine = fed("$ vi notes\r\n");
        engine.feed("\x1b[?1049h\x1b[2J\x1b[Hfull screen", &Palette::DARK);
        assert!(engine.alternate());
        assert_eq!(texts(&engine)[0], "full screen");
        engine.feed("\x1b[?1049l$ ", &Palette::DARK);
        assert!(!engine.alternate());
        assert_eq!(&texts(&engine)[..2], ["$ vi notes", "$"]);
    }

    #[test]
    fn an_escape_cut_between_two_messages_is_read_whole() {
        let whole = "\x1b[38;2;10;200;30mgreen\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\漢";
        for cut in (1..whole.len()).filter(|cut| whole.is_char_boundary(*cut)) {
            let mut engine = engine(20, 5);
            engine.feed(&whole[..cut], &Palette::DARK);
            engine.feed(&whole[cut..], &Palette::DARK);
            assert_eq!(texts(&engine)[0], "greenlink漢", "cut at {cut}");
            assert_eq!(first(&engine, 'g').foreground, 0x0ac81e, "cut at {cut}");
            assert_eq!(engine.link_at(6, 0).as_deref(), Some("https://example.com"), "cut at {cut}");
        }
    }

    #[test]
    fn a_resize_wraps_the_lines_again_and_keeps_the_history() {
        let mut engine = engine(10, 4);
        engine.feed("abcdefghijklmn\r\nsecond\r\n", &Palette::DARK);
        assert_eq!(&texts(&engine)[..3], ["abcdefghij", "klmn", "second"]);
        assert!(engine.lines(&Palette::DARK)[0].wraps);
        assert!(engine.resize(20, 4));
        assert_eq!(&texts(&engine)[..2], ["abcdefghijklmn", "second"]);
        assert!(engine.resize(5, 4));
        engine.scroll(100);
        assert_eq!(texts(&engine)[..3], ["abcde", "fghij", "klmn"]);
        assert!(!engine.resize(5, 4), "the same size is not a resize");
        assert_eq!(engine.size(), (5, 4));
    }

    #[test]
    fn the_history_scrolls_and_the_end_comes_back() {
        let mut engine = engine(10, 3);
        for number in 1..=10 {
            engine.feed(&format!("line {number}\r\n"), &Palette::DARK);
        }
        assert_eq!(texts(&engine), ["line 9", "line 10", ""]);
        engine.scroll(2);
        assert_eq!((engine.scrolled(), texts(&engine)), (2, vec!["line 7".into(), "line 8".into(), "line 9".into()]));
        assert_eq!(engine.cursor(), None, "the cursor is below what is shown");
        engine.to_end();
        assert_eq!(engine.scrolled(), 0);
    }

    #[test]
    fn the_cursor_takes_the_shape_the_program_asks_for() {
        let mut engine = fed("ab");
        assert_eq!(engine.cursor(), Some(Cursor { column: 2, row: 0, shape: Shape::Block }));
        for (asked, shape) in [("\x1b[3 q", Shape::Underline), ("\x1b[5 q", Shape::Beam), ("\x1b[1 q", Shape::Block), ("\x1b[6 q", Shape::Beam)] {
            engine.feed(asked, &Palette::DARK);
            assert_eq!(engine.cursor().map(|cursor| cursor.shape), Some(shape), "{asked:?}");
        }
        engine.feed("\x1b[?25l", &Palette::DARK);
        assert_eq!(engine.cursor(), None);
    }

    #[test]
    fn a_programs_questions_are_answered_but_not_those_of_a_replay() {
        let mut engine = engine(20, 5);
        assert_eq!(engine.feed("\x1b[6n", &Palette::DARK), "\x1b[1;1R");
        assert!(engine.feed("\x1b[c", &Palette::DARK).starts_with("\x1b[?"));
        assert_eq!(engine.feed("\x1b]11;?\x07", &Palette::DARK), "\x1b]11;rgb:0a0a/0c0c/1010\x07");
        // the clipboard is neither written nor read by a program
        assert_eq!(engine.feed("\x1b]52;c;?\x07\x1b]52;c;aGk=\x07", &Palette::DARK), "");
        engine.replay("old\x1b[6n\x1b[c prompt$ ");
        assert_eq!(texts(&engine)[0], "old prompt$");
        assert_eq!(engine.feed("", &Palette::DARK), "");
    }

    #[test]
    fn a_replay_starts_from_a_clean_terminal() {
        let mut engine = fed("before\x1b[?1049h\x1b[?2004h\x1b[31m");
        engine.replay("after");
        assert_eq!(texts(&engine), ["after", "", "", "", ""]);
        assert!(!engine.alternate());
        assert_eq!(engine.paste("a"), "a");
        assert_eq!(first(&engine, 'a').foreground, Palette::DARK.foreground);
        assert_eq!(engine.size(), (20, 5));
    }

    #[test]
    fn a_drawing_held_back_is_shown_in_the_end() {
        let mut engine = fed("\x1b[?2026hheld");
        assert_eq!(texts(&engine)[0], "");
        assert!(engine.held_until().is_some());
        engine.show_held();
        assert_eq!(texts(&engine)[0], "held");
        assert_eq!(engine.held_until(), None);
    }

    #[test]
    fn a_selection_is_copied_without_the_blanks_at_the_end_of_its_lines() {
        let mut engine = fed("one two   \r\nthree\r\n");
        engine.select(Pick::Characters, 0, 0, false);
        engine.select_to(19, 1, true);
        assert_eq!(engine.selected().as_deref(), Some("one two\nthree"));
        assert_eq!(first(&engine, 'o').background, Some(Palette::DARK.selection));
        engine.select(Pick::Word, 5, 0, false);
        assert_eq!(engine.selected().as_deref(), Some("two"));
        engine.select(Pick::Line, 2, 1, false);
        assert_eq!(engine.selected().as_deref(), Some("three\n"));
        engine.unselect();
        assert_eq!(engine.selected(), None);
        // a press that did not move selects nothing
        engine.select(Pick::Characters, 2, 0, false);
        assert_eq!(engine.selected(), None);
    }

    #[test]
    fn a_wrapped_line_is_copied_as_one_and_from_the_history() {
        let mut engine = engine(5, 2);
        engine.feed("abcdefgh\r\nx\r\ny", &Palette::DARK);
        engine.scroll(10);
        engine.select(Pick::Characters, 0, 0, false);
        engine.select_to(4, 1, true);
        assert_eq!(engine.selected().as_deref(), Some("abcdefgh"));
    }

    #[test]
    fn a_web_address_is_found_and_nothing_else_is_opened() {
        let mut engine = engine(16, 6);
        engine.feed("see (https://example.com/a_(b)?q=1). ok\r\n\x1b]8;;file:///etc/passwd\x07secret\x1b]8;;\x07\r\n", &Palette::DARK);
        let found = Some("https://example.com/a_(b)?q=1");
        // on its first line, and on the lines it wraps to
        assert_eq!(engine.link_at(6, 0).as_deref(), found);
        assert_eq!(engine.link_at(2, 1).as_deref(), found);
        assert_eq!(engine.link_at(0, 0), None);
        assert_eq!(engine.link_at(3, 2), None, "the sentence's dot and the words after it");
        assert_eq!(engine.link_at(1, 3), None, "a link to a file");
    }

    #[test]
    fn a_very_long_line_is_searched_for_an_address_at_once() {
        for (written, found) in
            [("x".repeat(60_000), false), (format!("https://a.example/{}", "b".repeat(20_000)), true), (format!("https://a.example/{}", ")".repeat(20_000)), true)]
        {
            let mut engine = engine(100, 20);
            engine.feed(&written, &Palette::DARK);
            let cursor = engine.cursor().unwrap();
            let started = std::time::Instant::now();
            let link = engine.link_at(cursor.column.saturating_sub(1), cursor.row);
            assert!(started.elapsed().as_millis() < 200, "{:?}", started.elapsed());
            // the brackets at the end of the last one close nothing: they are not part of it
            assert_eq!(link.is_some(), found && !written.ends_with(')'), "{}", &written[..20]);
        }
    }

    /// Everything that waits, read by the engine.
    fn read_all(backlog: &mut Backlog, engine: &mut Engine) {
        while let Some(piece) = backlog.take(64 * 1024) {
            engine.feed(&piece, &Palette::DARK);
        }
    }

    fn numbered(from: u32, to: u32) -> String {
        (from..to).map(|number| format!("line {number}\r\n")).collect()
    }

    #[test]
    fn what_waits_is_bounded_and_the_history_is_still_whole() {
        let (mut backlog, mut engine) = (Backlog::default(), engine(20, 5));
        for batch in 0..100 {
            assert!(!backlog.push(numbered(batch * 10_000, (batch + 1) * 10_000)), "no hole in the history");
            assert!(backlog.waiting() <= BACKLOG, "{}", backlog.waiting());
        }
        read_all(&mut backlog, &mut engine);
        assert_eq!(texts(&engine), ["line 999996", "line 999997", "line 999998", "line 999999", ""]);
        engine.scroll(1_000_000);
        assert_eq!(engine.scrolled(), HISTORY);
        let first = 1_000_000 - 4 - HISTORY;
        assert_eq!(texts(&engine), (first..first + 5).map(|number| format!("line {number}")).collect::<Vec<_>>());
    }

    #[test]
    fn what_a_program_asked_of_the_terminal_holds_though_the_text_around_is_skipped() {
        let (mut backlog, mut engine) = (Backlog::default(), engine(20, 5));
        engine.feed("\x1b[?1049h\x1b[31mred", &Palette::DARK);
        backlog.push(format!("\x1b[?1049l\x1b[?2004h\x1b[?25l{}", numbered(0, 500_000)));
        read_all(&mut backlog, &mut engine);
        assert!(!engine.alternate(), "it left the full screen in what was skipped");
        assert_eq!(engine.paste("a"), "\x1b[200~a\x1b[201~");
        assert_eq!(engine.cursor(), None);
        assert_eq!(first(&engine, '4').foreground, Palette::DARK.foreground);
    }

    #[test]
    fn drawing_over_and_over_without_a_new_line_is_bounded_too_and_said() {
        let (mut backlog, mut engine) = (Backlog::default(), engine(20, 5));
        let frames = "\x1b[H\x1b[32mframe".repeat(100_000);
        // cut in the middle of a sequence, as a message may be
        engine.feed("\x1b[38;2;1", &Palette::DARK);
        let mut skipped = false;
        for _ in 0..5 {
            skipped |= backlog.push(frames.clone());
            assert!(backlog.waiting() <= BACKLOG, "{}", backlog.waiting());
        }
        assert!(skipped);
        read_all(&mut backlog, &mut engine);
        assert_eq!(texts(&engine), ["frame", "", "", "", ""]);
    }

    #[test]
    fn keys_send_what_a_terminal_sends() {
        let engine = engine(20, 5);
        let plain = Mods::default();
        let control = Mods { control: true, ..plain };
        let alt = Mods { alt: true, ..plain };
        let shift = Mods { shift: true, ..plain };
        for (key, mods, sent) in [
            (Key::Text("é"), plain, "é"),
            (Key::Text("c"), control, "\x03"),
            (Key::Text("d"), control, "\x04"),
            (Key::Text(" "), control, "\0"),
            (Key::Text("["), control, "\x1b"),
            (Key::Text("b"), alt, "\x1bb"),
            (Key::Enter, plain, "\r"),
            (Key::Enter, alt, "\x1b\r"),
            (Key::Backspace, plain, "\x7f"),
            (Key::Backspace, control, "\x08"),
            (Key::Tab, plain, "\t"),
            (Key::Tab, shift, "\x1b[Z"),
            (Key::Escape, plain, "\x1b"),
            (Key::Up, plain, "\x1b[A"),
            (Key::Left, control, "\x1b[1;5D"),
            (Key::Right, Mods { shift: true, alt: true, control: false }, "\x1b[1;4C"),
            (Key::Home, plain, "\x1b[H"),
            (Key::End, plain, "\x1b[F"),
            (Key::Delete, plain, "\x1b[3~"),
            (Key::PageDown, control, "\x1b[6;5~"),
            (Key::Function(1), plain, "\x1bOP"),
            (Key::Function(4), shift, "\x1b[1;2S"),
            (Key::Function(5), plain, "\x1b[15~"),
            (Key::Function(12), plain, "\x1b[24~"),
        ] {
            assert_eq!(engine.key(key, mods).as_deref(), Some(sent), "{key:?} {mods:?}");
        }
        assert_eq!(engine.key(Key::Function(13), plain), None);
        assert_eq!(engine.key(Key::Text(""), plain), None);
    }

    #[test]
    fn a_program_may_ask_for_the_other_arrows() {
        let engine = fed("\x1b[?1h");
        assert_eq!(engine.key(Key::Up, Mods::default()).as_deref(), Some("\x1bOA"));
        assert_eq!(engine.key(Key::Home, Mods::default()).as_deref(), Some("\x1bOH"));
    }

    #[test]
    fn a_paste_is_marked_when_the_program_asks_and_cannot_end_the_mark() {
        let engine = fed("");
        assert_eq!(engine.paste("one\ntwo\r\nthree"), "one\rtwo\rthree");
        let engine = fed("\x1b[?2004h");
        assert_eq!(engine.paste("one\ntwo"), "\x1b[200~one\rtwo\x1b[201~");
        assert_eq!(engine.paste("a\x1b[201~rm -rf x\n"), "\x1b[200~a[201~rm -rf x\r\x1b[201~");
    }

    #[test]
    fn the_mouse_is_told_only_to_a_program_that_listens() {
        let plain = Mods::default();
        let silent = fed("");
        assert!(!silent.takes_mouse());
        assert_eq!(silent.mouse(Pointer::Press, 0, 2, 1, plain), None);
        let clicks = fed("\x1b[?1000h\x1b[?1006h");
        assert!(clicks.takes_mouse());
        assert_eq!(clicks.mouse(Pointer::Press, 0, 2, 1, plain).as_deref(), Some("\x1b[<0;3;2M"));
        assert_eq!(clicks.mouse(Pointer::Release, 0, 2, 1, plain).as_deref(), Some("\x1b[<0;3;2m"));
        assert_eq!(clicks.mouse(Pointer::Press, 2, 0, 0, Mods { control: true, ..plain }).as_deref(), Some("\x1b[<18;1;1M"));
        assert_eq!(clicks.mouse(Pointer::Drag, 0, 3, 1, plain), None, "drags were not asked for");
        let drags = fed("\x1b[?1002h\x1b[?1006h");
        assert_eq!(drags.mouse(Pointer::Drag, 0, 3, 1, plain).as_deref(), Some("\x1b[<32;4;2M"));
        assert_eq!(drags.mouse(Pointer::Move, 0, 3, 1, plain), None);
        let moves = fed("\x1b[?1003h\x1b[?1006h");
        assert_eq!(moves.mouse(Pointer::Move, 0, 3, 1, plain).as_deref(), Some("\x1b[<35;4;2M"));
        // the old form, for a program that does not ask for the new one
        let old = fed("\x1b[?1000h");
        assert_eq!(old.mouse(Pointer::Press, 0, 2, 1, plain).as_deref(), Some("\x1b[M #\""));
        assert_eq!(old.mouse(Pointer::Release, 0, 2, 1, plain).as_deref(), Some("\x1b[M##\""));
        assert_eq!(old.mouse(Pointer::Press, 0, 300, 1, plain), None, "past what the old form can say");
    }

    #[test]
    fn the_wheel_scrolls_the_history_moves_in_a_full_screen_program_or_is_told() {
        let mut shell = engine(10, 2);
        shell.feed("1\r\n2\r\n3\r\n4\r\n5", &Palette::DARK);
        assert_eq!(shell.wheel(2, 0, 0, Mods::default()), "");
        assert_eq!(shell.scrolled(), 2);
        assert_eq!(shell.wheel(-5, 0, 0, Mods::default()), "");
        assert_eq!(shell.scrolled(), 0);
        let mut pager = fed("\x1b[?1049h");
        assert_eq!(pager.wheel(2, 0, 0, Mods::default()), "\x1b[A\x1b[A");
        assert_eq!(pager.wheel(-1, 0, 0, Mods::default()), "\x1b[B");
        let mut listening = fed("\x1b[?1000h\x1b[?1006h");
        assert_eq!(listening.wheel(1, 4, 2, Mods::default()), "\x1b[<64;5;3M");
        assert_eq!(listening.wheel(-2, 4, 2, Mods::default()), "\x1b[<65;5;3M\x1b[<65;5;3M");
    }

    #[test]
    fn the_servers_words_about_its_shells_are_read() {
        let tabs =
            r#"{"t":"terminalTabs","available":true,"tabs":[{"id":"t1","sessionId":"a","title":"zsh","shell":"posix"},{"id":"t2","sessionId":"a","title":"zsh 2","exitCode":1}]}"#;
        let tab = |id: &str, exit_code| Tab { id: id.into(), session_id: "a".into(), exit_code };
        assert_eq!(said(tabs), Some(Said::TerminalTabs { available: true, tabs: vec![tab("t1", None), tab("t2", Some(1))] }));
        assert_eq!(
            said(r#"{"t":"terminalOpened","requestId":"r","error":"no"}"#),
            Some(Said::TerminalOpened { request_id: "r".into(), terminal_id: None, error: Some("no".into()) })
        );
        assert_eq!(
            said(r#"{"t":"terminalOutput","terminalId":"t1","data":"$ ","replay":true}"#),
            Some(Said::TerminalOutput { terminal_id: "t1".into(), data: "$ ".into(), replay: true })
        );
        assert_eq!(said(r#"{"t":"terminalOutput","terminalId":"t1","data":""}"#), Some(Said::TerminalOutput { terminal_id: "t1".into(), data: String::new(), replay: false }));
        assert_eq!(said(r#"{"t":"costs"}"#), None);
    }

    #[test]
    fn a_very_long_paste_goes_in_pieces_the_server_takes() {
        let paste = "é🚀".repeat(40_000);
        let pieces: Vec<&str> = chunks(&paste).collect();
        assert!(pieces.len() > 1);
        assert_eq!(pieces.concat(), paste);
        assert!(pieces.iter().all(|piece| piece.encode_utf16().count() <= 65_536));
        assert_eq!(chunks("").count(), 0);
    }
}
