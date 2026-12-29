//! One shell as it is drawn, on Rune's grid: what it said, the keys, the mouse and the selection. What the shell writes is
//! read by `snowkite_core::state::workspace::terminal`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use rune::tok::{Family, TextStyle};
use rune::{Color, Cx, Drag, El, GridRow, ImePurpose, Key, KeyEvent, Phase, PointerEvent, Span, TextDecoration, Tx, WheelEvent, col, el, grid, text};
use serde_json::json;
use snowkite_core::protocol::TerminalTab;
use snowkite_core::rules::shortcuts::KeyPress;
use snowkite_core::state::workspace::tabs::is_terminal_shortcut;
use snowkite_core::state::workspace::terminal::{self as engine, Backlog, Cursor, Engine, Line, Match, Mods, Palette, Pick, Pointer, Shape, Underline, chunks};

use super::{find, reach};
use crate::Snowkite;

/// The height of a row, and the size of the text in it.
pub(super) const LINE: f32 = 17.0;
const FONT: f32 = 13.0;
/// Bytes of output read in one frame: more waits for the next, so that a flood never holds the window.
const PER_FRAME: usize = 256 * 1024;
/// How long the cursor shows, then hides, in seconds.
const BLINK: f64 = 0.6;
/// Lines up to the start of the history, and more.
const ALL: i32 = 100_000;
/// Shaped once to know how wide a cell is.
const MEASURE: &str = "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM";

/// The key of the element that has the keyboard for a shell.
pub(super) fn key_of(shell: &str) -> String {
    format!("shell-{shell}")
}

/// What the server remembers of a shell, said once it is attached: it clears the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Replay {
    #[default]
    Awaited,
    /// since the last frame
    Came,
    At(f64),
}

pub(super) struct View {
    /// as the server last listed it
    pub tab: TerminalTab,
    /// its place in that list
    pub at: usize,
    engine: Engine,
    /// the connection it is attached on (`reach_of`)
    pub attached: Option<u64>,
    /// that connection was lost, and its screen has not come again since
    pub cut: bool,
    pub replay: Replay,
    /// the size the server was last told
    pub told: Option<(u16, u16)>,
    /// written by the shell, not read yet
    output: Backlog,
    /// when it last wrote, and whether it did since the last frame
    last_output: f64,
    wrote: bool,
    pub heard: u64,
    /// something typed was not sent
    pub unsent: bool,
    /// output was skipped that the history would have kept
    pub skipped: bool,
    /// part of a line the wheel turned
    wheel: f32,
    /// the cell the program was last told the pointer is on
    pointed: Option<(u16, u16)>,
    focused: bool,
    /// its window is the one in front
    front: Cell<bool>,
    /// the cursor shows from this time; asked again by a key or by what the shell writes
    blink: f64,
    awake: bool,
    hidden: bool,
    /// the rows as last drawn: an unchanged one keeps its shaped text
    drawn: RefCell<Drawn>,
}

/// The colours and cell width rows are built for.
type Look = ([u32; 16], [u32; 6], u32);

#[derive(Default)]
struct Drawn {
    look: Look,
    rows: Vec<(Line, Option<Cursor>, Rc<GridRow>)>,
}

impl View {
    pub fn new(tab: TerminalTab, (columns, rows): (u16, u16)) -> Self {
        Self {
            tab,
            at: 0,
            engine: Engine::new(columns, rows),
            attached: None,
            cut: false,
            replay: Replay::default(),
            told: None,
            output: Backlog::default(),
            last_output: 0.0,
            wrote: false,
            heard: 0,
            unsent: false,
            skipped: false,
            wheel: 0.0,
            pointed: None,
            focused: false,
            front: Cell::new(false),
            blink: 0.0,
            awake: true,
            hidden: false,
            drawn: RefCell::default(),
        }
    }

    /// What the server says it wrote; `replay`: all that it remembers of it, once attached.
    pub fn hear(&mut self, data: String, replay: bool) {
        if replay {
            self.output.clear();
            self.skipped = false;
            self.engine.replay(&data);
            self.replay = Replay::Came;
            self.cut = false;
            self.heard += 1;
        } else {
            self.skipped |= self.output.push(data);
        }
        self.wrote = true;
    }

    /// True when the size changed.
    pub fn resize(&mut self, (columns, rows): (u16, u16)) -> bool {
        let changed = self.engine.resize(columns, rows);
        self.heard += u64::from(changed);
        changed
    }

    pub fn find(&self, needle: &str) -> Vec<Match> {
        self.engine.find(needle)
    }

    pub fn nearest(&self, matches: &[Match]) -> Option<usize> {
        self.engine.nearest(matches)
    }

    pub fn show(&mut self, found: Match) {
        self.engine.show(found);
    }

    pub fn unselect(&mut self) {
        self.engine.unselect();
    }

    pub fn size(&self) -> (u16, u16) {
        self.engine.size()
    }

    /// Whether a paste would wait for Enter, however many lines it has.
    pub fn marks_pastes(&self) -> bool {
        !self.engine.paste("").is_empty()
    }

    pub fn quiet_since(&self) -> Option<f64> {
        (self.output.waiting() == 0).then_some(self.last_output)
    }

    /// The cursor as it shows: hollow while the keyboard is elsewhere, none half of the time while it is here.
    pub fn cursor(&self, here: bool) -> Option<Cursor> {
        let cursor = self.engine.cursor()?;
        match here {
            true => (!self.hidden).then_some(cursor),
            false => Some(Cursor { shape: Shape::Hollow, ..cursor }),
        }
    }

    /// The cell under a point of the screen, and whether it is in its right half.
    fn at(&self, x: f32, y: f32, cell: f32) -> (u16, u16, bool) {
        let (columns, rows) = self.engine.size();
        let across = (x / cell).max(0.0);
        let column = (across as u16).min(columns - 1);
        let row = ((y / LINE).max(0.0) as u16).min(rows - 1);
        (column, row, across - f32::from(column) > 0.5)
    }

    fn rows(&self, cell: f32, palette: &Palette, needle: &str) -> Vec<Rc<GridRow>> {
        let cursor = self.cursor(self.focused && self.front.get());
        let mut drawn = self.drawn.borrow_mut();
        let look = (palette.ansi, [palette.foreground, palette.background, palette.cursor, palette.selection, palette.found, palette.found_current], cell.to_bits());
        if drawn.look != look {
            *drawn = Drawn { look, rows: Vec::new() };
        }
        let mut before = std::mem::take(&mut drawn.rows).into_iter();
        for (row, line) in self.engine.lines_with(palette, needle).into_iter().enumerate() {
            let here = cursor.filter(|cursor| usize::from(cursor.row) == row);
            let built = match before.next() {
                Some(kept) if kept.0 == line && kept.1 == here => kept,
                _ => {
                    let built = Rc::new(draw(&line, here, cell, palette));
                    (line, here, built)
                }
            };
            drawn.rows.push(built);
        }
        drawn.rows.iter().map(|row| row.2.clone()).collect()
    }

    /// The rows as they were drawn.
    #[cfg(test)]
    pub fn text(&self) -> String {
        self.drawn.borrow().rows.iter().map(|row| row.0.text()).collect::<Vec<_>>().join("\n")
    }

    #[cfg(test)]
    pub fn selected(&self) -> Option<String> {
        self.engine.selected()
    }

    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.output.waiting()
    }
}

/// How many cells fit in a room.
pub(super) fn cells(room: (f32, f32), cell: f32) -> (u16, u16) {
    let count = |room: f32, each: f32| (room / each).floor().clamp(1.0, 1000.0) as u16;
    (count(room.0, cell), count(room.1, LINE))
}

/// The shell takes what is typed: it runs, and its computer is reached.
fn takes_input(app: &Snowkite, id: &str) -> bool {
    app.terminal.views.get(id).is_some_and(|view| view.tab.exit_code.is_none() && view.attached.is_some() && view.attached == reach(app, id)) && !app.terminal.is_lost(id)
}

/// Sends to the shell, in the pieces the server takes. False when it did not go.
fn send(app: &Snowkite, id: &str, data: &str) -> bool {
    takes_input(app, id) && chunks(data).all(|piece| app.outbox.send(&json!({ "t": "terminalInput", "terminalId": id, "data": piece })))
}

/// What the user typed or pasted: sent, or said not to be.
pub(super) fn typed(app: &mut Snowkite, id: &str, data: &str) {
    if data.is_empty() {
        return;
    }
    let sent = send(app, id, data);
    let lost = app.terminal.is_lost(id);
    let Some(view) = app.terminal.views.get_mut(id) else { return };
    // a shell that is over says so in its tab
    if view.tab.exit_code.is_some() || lost {
        return;
    }
    view.unsent = !sent;
    view.skipped = false;
    view.awake = true;
    view.engine.to_end();
    view.engine.unselect();
}

pub(super) fn paste(app: &mut Snowkite, id: &str, text: &str) {
    let Some(marked) = app.terminal.views.get(id).map(|view| view.engine.paste(text)) else { return };
    typed(app, id, &marked);
}

/// Reads what the shell wrote, answers its questions and turns its cursor on and off. True when it is drawn otherwise.
pub(super) fn tick(app: &mut Snowkite, id: &str, now: f64, tx: &mut Tx) -> bool {
    let still = app.look.choice().reduce_motion;
    let Some(view) = app.terminal.views.get_mut(id) else { return false };
    let mut changed = false;
    if view.replay == Replay::Came {
        view.replay = Replay::At(now);
        changed = true;
    }
    if std::mem::take(&mut view.wrote) {
        view.last_output = now;
        view.awake = true;
    }
    let mut answers = String::new();
    let mut left = PER_FRAME;
    while left > 0
        && let Some(piece) = view.output.take(left)
    {
        left = left.saturating_sub(piece.len());
        answers += &view.engine.feed(&piece, &app.look.theme.terminal);
        view.heard += 1;
        changed = true;
    }
    if view.output.waiting() > 0 {
        tx.wake_after(Duration::ZERO);
    }
    if let Some(until) = view.engine.held_until() {
        let wait = until.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            view.engine.show_held();
            changed = true;
        } else {
            tx.wake_after(wait);
        }
    }
    if std::mem::take(&mut view.awake) {
        view.blink = now;
    }
    let blinks = view.focused && view.front.get() && !still;
    let turns = ((now - view.blink) / BLINK).max(0.0);
    let hidden = blinks && turns as u64 % 2 == 1;
    changed |= std::mem::replace(&mut view.hidden, hidden) != hidden;
    if blinks {
        tx.wake_after(Duration::from_secs_f64((turns.floor() + 1.0 - turns) * BLINK));
    }
    send(app, id, &answers);
    changed
}

fn copy(view: &View, tx: &mut Tx) -> bool {
    let Some(selected) = view.engine.selected() else { return false };
    tx.copy(selected);
    true
}

/// The shortcut that shows and hides the panel: the one key a shell leaves to the window.
fn shows_and_hides(app: &Snowkite, event: &KeyEvent, tx: &Tx) -> bool {
    let mac = cfg!(target_os = "macos");
    let mods = event.mods;
    let Some(key) = rune::dom_key(&event.key).filter(|_| !(mac && mods.ctrl && !mods.cmd)) else { return false };
    // Option changes what a key types: the shortcut reads its place then, usual when the system gives none
    let usual = if key.len() == 1 { format!("Key{}", key.to_uppercase()) } else { String::new() };
    let code = tx.physical_key().and_then(rune::dom_code).unwrap_or(&usual);
    let press = KeyPress { key: key.as_ref(), code, meta: mac && (mods.cmd || mods.logo), ctrl: !mac && (mods.ctrl || mods.cmd), alt: mods.alt, shift: mods.shift };
    is_terminal_shortcut(&press, &app.state.store)
}

/// The keys a menu of the system has whatever is shown: quit, close, hide, minimise, the size of everything.
fn of_the_system(event: &KeyEvent) -> bool {
    cfg!(target_os = "macos") && event.mods.cmd && matches!(event.key, Key::Command('q' | 'w' | 'h' | 'm' | '=' | '+' | '-' | '0'))
}

pub(super) const FIND_KEYS: &str = if cfg!(target_os = "macos") { "⌘F" } else { "Ctrl+Shift+F" };

fn searches(event: &KeyEvent) -> bool {
    let held = event.mods.cmd && !event.mods.alt && event.mods.shift != cfg!(target_os = "macos");
    held && matches!(event.key, Key::Command('f' | 'F'))
}

/// Keys of the panel's bar: none is a shortcut of the window, but the one that shows and hides the panel. False: not taken.
pub(super) fn panel_key(app: &mut Snowkite, session: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    if searches(event) {
        find::open(app, session, tx);
        return true;
    }
    let taken = match &event.key {
        Key::Text(text) => text != " ",
        Key::Escape | Key::Command(_) => true,
        // the arrows of the window's own shortcuts
        Key::Left | Key::Right | Key::Up | Key::Down => event.mods.cmd,
        _ => false,
    };
    taken && !of_the_system(event) && !shows_and_hides(app, event, tx)
}

/// The keys while the shell has the keyboard. False: the window's own.
fn key(app: &mut Snowkite, id: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    if searches(event) || of_the_system(event) || shows_and_hides(app, event, tx) {
        return false;
    }
    let Some(view) = app.terminal.views.get_mut(id) else { return false };
    let mac = cfg!(target_os = "macos");
    let mut mods = Mods { shift: event.mods.shift, alt: event.mods.alt, control: event.mods.ctrl };
    // Command on macOS is no key of a shell, but for copy, paste and select all; nor is it the window's from here
    if mac && event.mods.cmd && !matches!(event.key, Key::Command('a' | 'c' | 'v')) {
        return true;
    }
    let letter;
    let sent = match &event.key {
        Key::Command('v') => {
            let id = id.to_owned();
            tx.read_clipboard(move |app: &mut Snowkite, content, _| paste(app, &id, content.text()));
            return true;
        }
        Key::Command('c') if copy(view, tx) => {
            // Ctrl+C off macOS: it copies once, as in the page, and the next one interrupts
            if mods.control {
                view.engine.unselect();
            }
            return true;
        }
        Key::Command('a') if mac => {
            let (scrolled, (columns, rows)) = (view.engine.scrolled(), view.engine.size());
            view.engine.scroll(ALL);
            view.engine.select(Pick::Characters, 0, 0, false);
            view.engine.to_end();
            view.engine.select_to(columns - 1, rows - 1, true);
            view.engine.scroll(scrolled as i32);
            return true;
        }
        Key::Command(_) if mac => return true,
        Key::Command(character) => {
            letter = character.to_string();
            engine::Key::Text(&letter)
        }
        // with a selection Ctrl+C copies it, as in the page
        Key::Text(text) if mods.control && text == "c" && copy(view, tx) => {
            view.engine.unselect();
            return true;
        }
        Key::Text(text) => {
            // on macOS, Option types characters of its own
            mods.alt &= !mac;
            engine::Key::Text(text)
        }
        Key::Left if mac && mods.alt => engine::Key::Text("b"),
        Key::Right if mac && mods.alt => engine::Key::Text("f"),
        Key::PageUp | Key::PageDown if mods.shift && !view.engine.alternate() => {
            let page = i32::from(view.engine.size().1) - 1;
            view.engine.scroll(if event.key == Key::PageUp { page } else { -page });
            return true;
        }
        Key::Enter => engine::Key::Enter,
        Key::Tab => engine::Key::Tab,
        Key::Backspace => engine::Key::Backspace,
        Key::Delete => engine::Key::Delete,
        Key::Insert => engine::Key::Insert,
        Key::Escape => engine::Key::Escape,
        Key::Up => engine::Key::Up,
        Key::Down => engine::Key::Down,
        Key::Left => engine::Key::Left,
        Key::Right => engine::Key::Right,
        Key::Home => engine::Key::Home,
        Key::End => engine::Key::End,
        Key::PageUp => engine::Key::PageUp,
        Key::PageDown => engine::Key::PageDown,
        Key::Function(number) => engine::Key::Function(*number),
        _ => return false,
    };
    if let Some(sent) = view.engine.key(sent, mods) {
        typed(app, id, &sent);
    }
    true
}

/// Tells a program that listens to the mouse. False: the pointer selects.
fn report(app: &mut Snowkite, id: &str, pointer: Pointer, button: u8, (x, y): (f32, f32), held: rune::Mods) -> bool {
    let cell = app.terminal.cell;
    let Some(view) = app.terminal.views.get_mut(id) else { return false };
    // Shift keeps the mouse for the selection, and the history is not the program's screen
    if !view.engine.takes_mouse() || held.shift || view.engine.scrolled() > 0 {
        return false;
    }
    let (column, row, _) = view.at(x, y, cell);
    let moved = view.pointed.replace((column, row)) != Some((column, row));
    if matches!(pointer, Pointer::Press | Pointer::Release) || moved {
        let mods = Mods { shift: false, alt: held.alt, control: held.ctrl };
        if let Some(sent) = view.engine.mouse(pointer, button, column, row, mods) {
            send(app, id, &sent);
        }
    }
    true
}

fn drag(app: &mut Snowkite, id: &str, drag: &mut Drag, tx: &mut Tx) {
    let pointer = match drag.phase {
        Phase::Down => Pointer::Press,
        Phase::Move => Pointer::Drag,
        _ => Pointer::Release,
    };
    let held = drag.press_mods;
    if report(app, id, pointer, 0, (drag.x, drag.y), held) {
        return;
    }
    let cell = app.terminal.cell;
    let Some(view) = app.terminal.views.get_mut(id) else { return };
    let (column, row, right) = view.at(drag.x, drag.y, cell);
    let engine = &mut view.engine;
    match pointer {
        // Command on macOS, Ctrl elsewhere: for a link, not a selection
        Pointer::Press if held.cmd => engine.unselect(),
        Pointer::Press if held.shift && engine.selected().is_some() => engine.select_to(column, row, right),
        Pointer::Press => {
            let pick = match drag.clicks {
                0 | 1 => Pick::Characters,
                2 => Pick::Word,
                _ => Pick::Line,
            };
            engine.select(pick, column, row, right);
        }
        Pointer::Drag => {
            // the history moves only while the pointer does: holding still would need a timer
            if drag.y < 0.0 {
                engine.scroll(1);
            } else if drag.y > drag.h {
                engine.scroll(-1);
            }
            engine.select_to(column, row, right);
        }
        _ if held.cmd && drag.clicks <= 1 && !drag.cancelled() && engine.selected().is_none() => {
            if let Some(address) = engine.link_at(column, row) {
                // refused: not an address Rune opens
                let _ = tx.open_url(&address);
            }
        }
        _ => {}
    }
}

fn wheel(app: &mut Snowkite, id: &str, event: &WheelEvent) {
    let cell = app.terminal.cell;
    let Some(view) = app.terminal.views.get_mut(id) else { return };
    view.wheel += event.dy / LINE;
    let lines = view.wheel.trunc();
    view.wheel -= lines;
    let (column, row, _) = view.at(event.x, event.y, cell);
    let mods = Mods { shift: event.mods.shift, alt: event.mods.alt, control: event.mods.ctrl };
    let sent = view.engine.wheel(lines as i32, column, row, mods);
    send(app, id, &sent);
}

/// Laid out unseen, to know how wide a cell is.
pub(super) fn measure() -> El {
    text(MEASURE).key("measure").font(style(400.0)).absolute(0.0, 0.0).opacity(0.0).a11y_hidden().on_layout(|app: &mut Snowkite, [_, _, width, _]| {
        if width > 0.0 {
            app.terminal.cell = width / MEASURE.len() as f32;
            app.terminal.measured = true;
        }
    })
}

/// The screen of a shell, which takes the keyboard.
pub(super) fn screen(app: &Snowkite, id: &str, view: &View, needle: &str, cx: &mut Cx<Snowkite>) -> El {
    let (palette, cell) = (&app.look.theme.terminal, app.terminal.cell);
    view.front.set(cx.window_focused());
    let (columns, _) = view.engine.size();
    let at = view.engine.cursor();
    let mut cells = grid(columns, cell, LINE, view.rows(cell, palette, needle)).key("grid").absolute(0.0, 0.0).w(f32::from(columns) * cell + 1.0);
    if let Some(cursor) = at {
        cells = cells.grid_caret(cursor.column, cursor.row);
    }
    // each handler is told which shell it is for
    let own = || id.to_owned();
    let (keyed, focused, dragged, hovered, pressed, wheeled) = (own(), own(), own(), own(), own(), own());
    let mut screen = col()
        .key(key_of(id))
        .role("group")
        .label(view.tab.title.clone())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip_rounded(0.0)
        .focusable(true)
        .cursor(rune::Cursor::Text)
        .on_key(move |app: &mut Snowkite, event, tx| key(app, &keyed, event, tx))
        .on_focus_change(move |app: &mut Snowkite, on, _| {
            app.terminal.composing.clear();
            if let Some(view) = app.terminal.views.get_mut(&focused) {
                view.focused = on;
                view.awake = true;
            }
        })
        .on_drag(move |app: &mut Snowkite, event, tx| drag(app, &dragged, event, tx))
        .on_pointer_move_local(move |app: &mut Snowkite, event: PointerEvent, tx| {
            if !event.pressing {
                report(app, &hovered, Pointer::Move, 0, (event.x, event.y), tx.mods());
            }
        })
        .on_secondary_press_local(move |app: &mut Snowkite, event: PointerEvent, tx| {
            report(app, &pressed, Pointer::Press, 2, (event.x, event.y), tx.mods());
            report(app, &pressed, Pointer::Release, 2, (event.x, event.y), tx.mods());
        })
        .on_wheel(move |app: &mut Snowkite, event: WheelEvent, _| {
            wheel(app, &wheeled, &event);
            true
        })
        .child(cells);
    if view.focused {
        // where the input method shows its choices, and what it composes
        let (column, row) = at.map_or((0, 0), |cursor| (cursor.column, cursor.row));
        let mut caret = el().key("caret").absolute(f32::from(column) * cell, f32::from(row) * LINE).w(cell).h(LINE).ime_cursor().ime_purpose(ImePurpose::Terminal);
        if !app.terminal.composing.is_empty() {
            caret = caret.child(composition(&app.terminal.composing, palette));
        }
        screen = screen.child(caret);
    }
    screen
}

/// What an input method composes, underlined at the cursor, not sent yet.
fn composition(composing: &str, palette: &Palette) -> El {
    text(composing.to_owned()).font(style(400.0)).color(Color::srgb(palette.foreground)).fill(Color::srgb(palette.selection)).absolute(0.0, 0.0)
}

fn style(weight: f32) -> TextStyle {
    TextStyle { family: Family::Mono, line_height: LINE, ..TextStyle::new(FONT, weight) }
}

fn decoration(underline: Underline, range: std::ops::Range<usize>) -> Option<TextDecoration> {
    let line = TextDecoration::underline(range);
    Some(match underline {
        Underline::None => return None,
        Underline::Single => line,
        Underline::Double => line.double(),
        Underline::Curly => line.wavy(),
        Underline::Dotted => line.dotted(),
        Underline::Dashed => line.dashed(),
    })
}

/// A row of the grid: plain characters in one shaped line, the others each on its own column.
fn draw(line: &Line, cursor: Option<Cursor>, width: f32, palette: &Palette) -> GridRow {
    let mut text = String::new();
    let mut column = 0;
    // runs of the same look, to shape as few pieces as can be: (bytes, colour, bold, italic)
    let mut looks: Vec<(usize, usize, u32, bool, bool)> = Vec::new();
    let mut marks: Vec<(usize, usize, Underline, bool)> = Vec::new();
    let mut fills: Vec<(u16, u16, u32)> = Vec::new();
    let mut pinned = Vec::new();
    for cell in &line.cells {
        while column < cell.column {
            text.push(' ');
            column += 1;
        }
        let block = cursor.is_some_and(|cursor| cursor.shape == Shape::Block && cursor.column == cell.column);
        let colour = if block { palette.background } else { cell.foreground };
        let background = if block { Some(palette.cursor) } else { cell.background };
        let end = cell.column + cell.width;
        if let Some(background) = background {
            match fills.last_mut() {
                Some(fill) if fill.1 == cell.column && fill.2 == background => fill.1 = end,
                _ => fills.push((cell.column, end, background)),
            }
        }
        let from = text.len();
        // a character of another font may be of another width: it stays on its own column
        if cell.character.is_ascii() && cell.width == 1 && cell.marks.is_empty() {
            text.push(cell.character);
            match looks.last_mut() {
                Some(look) if look.1 == from && (look.2, look.3, look.4) == (colour, cell.bold, cell.italic) => look.1 = text.len(),
                _ => looks.push((from, text.len(), colour, cell.bold, cell.italic)),
            }
            if cell.underline != Underline::None || cell.strike {
                match marks.last_mut() {
                    Some(mark) if mark.1 == from && (mark.2, mark.3) == (cell.underline, cell.strike) => mark.1 = text.len(),
                    _ => marks.push((from, text.len(), cell.underline, cell.strike)),
                }
            }
        } else {
            (0..cell.width).for_each(|_| text.push(' '));
            pinned.push((cell, colour));
        }
        column = end;
    }
    let spans = looks
        .into_iter()
        .map(|(start, end, colour, bold, italic)| {
            let span = Span::new(start, end).color(Color::srgb(colour));
            let span = if bold { span.bold() } else { span };
            if italic { span.italic() } else { span }
        })
        .collect();
    let mut drawn = GridRow::new(text, spans, style(400.0)).color(Color::srgb(palette.foreground)).byte_order(true).wraps(line.wraps);
    for (cell, colour) in pinned {
        let written = format!("{}{}", cell.character, cell.marks);
        let length = written.len();
        let mut look = style(if cell.bold { 700.0 } else { 400.0 });
        look.italic = cell.italic;
        drawn = drawn.cell(cell.column, cell.width, written, look, Color::srgb(colour));
        if let Some(underline) = decoration(cell.underline, 0..length) {
            drawn = drawn.cell_decoration(cell.column, underline);
        }
        if cell.strike {
            drawn = drawn.cell_decoration(cell.column, TextDecoration::strikethrough(0..length));
        }
    }
    for (start, end, underline, strike) in marks {
        drawn = drawn.text_decorations(decoration(underline, start..end).into_iter().chain(strike.then(|| TextDecoration::strikethrough(start..end))));
    }
    for (start, end, background) in fills {
        drawn = drawn.fill(start, end, Color::srgb(background));
    }
    if let Some(cursor) = cursor.filter(|cursor| cursor.shape != Shape::Block) {
        let (x, colour) = (f32::from(cursor.column) * width, Color::srgb(palette.cursor));
        let shape = rune::Shape::new();
        drawn = drawn.shape(match cursor.shape {
            Shape::Beam => shape.rect([x, 0.0, 2.0, LINE], colour),
            Shape::Underline => shape.rect([x, LINE - 2.0, width, 2.0], colour),
            _ => {
                shape.rect([x, 0.0, width, 1.0], colour).rect([x, LINE - 1.0, width, 1.0], colour).rect([x, 0.0, 1.0, LINE], colour).rect([x + width - 1.0, 0.0, 1.0, LINE], colour)
            }
        });
    }
    drawn
}
