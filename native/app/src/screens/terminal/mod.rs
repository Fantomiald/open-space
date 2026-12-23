//! The terminal: one shell of the opened session, run by the server, drawn on Rune's grid. What the shell writes is
//! read by `atrium_core::state::workspace::terminal`; here are the messages to the server, the keys, the mouse and the drawing.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use atrium_core::Part;
use atrium_core::state::workspace::terminal::{self as engine, Backlog, Cursor, Engine, Line, Mods, Palette, Pick, Pointer, Said, Shape, Tab, Underline, chunks, said};
use atrium_core::state::{Change, store};
use rune::tok::{self, Family, TextStyle, type_};
use rune::{Color, Cx, Drag, El, GridRow, Ime, ImePurpose, Key, KeyEvent, Phase, PointerEvent, Span, TextDecoration, Tx, WheelEvent, col, el, grid, row, text};
use serde_json::json;

use crate::{Atrium, Panel, Place};

/// The height of a row, and the size of the text in it.
const LINE: f32 = 17.0;
const FONT: f32 = 13.0;
const PADDING: f32 = 8.0;
/// Bytes of output read in one frame: more waits for the next, so that a flood never holds the window.
const PER_FRAME: usize = 256 * 1024;
/// How long a shell asked for may take before it is said.
const PATIENCE: f64 = 10.0;
const GONE: &str = "Not sent: the server is gone.";
/// The key of what has the keyboard.
const SCREEN: &str = "screen";
/// Shaped once to know how wide a cell is.
const MEASURE: &str = "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM";

/// Where the shell stands.
#[derive(Default, Debug, PartialEq)]
enum Shell {
    /// for the server to say its sessions and shells
    #[default]
    Waiting,
    /// asked for, by this request, since this time (of the first frame after)
    Opening(String, Option<f64>),
    /// asked for so long ago that it is said; its answer is still taken
    Unanswered(String),
    Running(String),
    Ended(String, i64),
    /// not on the server any more
    Closed,
    /// the server's reason
    Failed(String),
}

pub struct Terminal {
    engine: Engine,
    shell: Shell,
    /// as said on this connection
    tabs: Option<(bool, Vec<Tab>)>,
    /// the connection was lost since the shell was attached
    lost: bool,
    /// the shell's screen has come since it was attached
    replayed: bool,
    /// the size the server was last told for this shell
    told: Option<(u16, u16)>,
    /// written by the shell, not read yet
    output: Backlog,
    /// what typing did not reach
    unsent: Option<&'static str>,
    /// output was skipped that the history would have kept
    skipped: bool,
    requests: u32,
    /// the width of a cell, a guess until measured
    cell: f32,
    measured: bool,
    /// the room the screen has
    area: (f32, f32),
    /// what an input method is composing
    composing: String,
    focused: bool,
    asked_focus: bool,
    /// part of a line the wheel turned
    wheel: f32,
    /// the cell the program was last told the pointer is on
    pointed: Option<(u16, u16)>,
    /// the rows as last drawn: an unchanged one keeps its shaped text
    drawn: RefCell<Drawn>,
}

#[derive(Default)]
struct Drawn {
    /// the colours and cell width the rows were built for
    look: (bool, u32),
    rows: Vec<(Line, Option<Cursor>, Rc<GridRow>)>,
}

impl Default for Terminal {
    fn default() -> Self {
        Self {
            engine: Engine::new(80, 24),
            shell: Shell::Waiting,
            tabs: None,
            lost: false,
            replayed: false,
            told: None,
            output: Backlog::default(),
            unsent: None,
            skipped: false,
            requests: 0,
            cell: 7.8,
            measured: false,
            area: (0.0, 0.0),
            composing: String::new(),
            focused: false,
            asked_focus: false,
            wheel: 0.0,
            pointed: None,
            drawn: RefCell::default(),
        }
    }
}

impl Terminal {
    /// The screen's size is known: before that a shell would be asked for, or read, at a size it will not have.
    fn fitted(&self) -> bool {
        self.measured && self.area.0 > 0.0 && self.area.1 > 0.0
    }

    #[cfg(test)]
    fn cell_width(&self) -> f32 {
        self.cell
    }

    /// The cell under a point of the screen, and whether it is in its right half.
    fn at(&self, x: f32, y: f32) -> (u16, u16, bool) {
        let (columns, rows) = self.engine.size();
        let across = (x / self.cell).max(0.0);
        let column = (across as u16).min(columns - 1);
        let row = ((y / LINE).max(0.0) as u16).min(rows - 1);
        (column, row, across - f32::from(column) > 0.5)
    }
}

fn shown(app: &Atrium) -> bool {
    app.part == Some(Part::Terminal)
}

/// The colours follow the system, as the rest of the window.
fn palette(dark: bool) -> &'static Palette {
    if dark { &Palette::DARK } else { &Palette::LIGHT }
}

fn running(app: &Atrium) -> Option<&str> {
    match &app.terminal.shell {
        Shell::Running(id) => Some(id),
        _ => None,
    }
}

/// Sends to the shell, in the pieces the server takes. False when it did not go.
fn send(app: &mut Atrium, data: &str) -> bool {
    let Some(id) = running(app) else { return false };
    chunks(data).all(|piece| app.outbox.send(&json!({ "t": "terminalInput", "terminalId": id, "data": piece })))
}

/// What the user typed or pasted: sent, or said not to be.
fn typed(app: &mut Atrium, data: &str) {
    // a shell that is over says so already, and how to get another
    if data.is_empty() || matches!(app.terminal.shell, Shell::Ended(..) | Shell::Closed | Shell::Failed(_) | Shell::Unanswered(_)) {
        return;
    }
    let sent = !app.state.gone() && send(app, data);
    app.terminal.unsent = match sent {
        true => None,
        false if app.state.gone() => Some(GONE),
        false => Some("Not sent: there is no shell to send to yet."),
    };
    app.terminal.skipped = false;
    app.terminal.engine.to_end();
    app.terminal.engine.unselect();
}

fn paste(app: &mut Atrium, text: &str) {
    let marked = app.terminal.engine.paste(text);
    typed(app, &marked);
}

fn open(app: &mut Atrium) {
    let Some(session) = app.state.opened().map(str::to_owned) else { return };
    let terminal = &mut app.terminal;
    terminal.requests += 1;
    let request = format!("native-{}-{}", std::process::id(), terminal.requests);
    let (columns, rows) = terminal.engine.size();
    if app.outbox.send(&json!({ "t": "terminalOpen", "sessionId": session, "requestId": request, "cols": columns, "rows": rows })) {
        terminal.shell = Shell::Opening(request, None);
        terminal.told = Some((columns, rows));
        terminal.unsent = None;
        terminal.skipped = false;
        terminal.output.clear();
        terminal.engine = Engine::new(columns, rows);
    } else {
        terminal.unsent = Some(GONE);
    }
}

fn attach(app: &mut Atrium, id: String) {
    if app.outbox.send(&json!({ "t": "terminalAttach", "terminalId": id })) {
        app.terminal.shell = Shell::Running(id);
        app.terminal.lost = false;
        app.terminal.replayed = false;
        app.terminal.unsent = None;
        tell_size(app);
    }
}

fn tell_size(app: &mut Atrium) {
    let size = app.terminal.engine.size();
    if app.terminal.told == Some(size) {
        return;
    }
    let Some(id) = running(app) else { return };
    if app.outbox.send(&json!({ "t": "terminalResize", "terminalId": id, "cols": size.0, "rows": size.1 })) {
        app.terminal.told = Some(size);
    }
}

/// Takes a shell once it is known what there is: the session's running one, else a new one.
fn settle(app: &mut Atrium) {
    if !shown(app) || !app.terminal.fitted() || app.terminal.shell != Shell::Waiting {
        return;
    }
    let (Some(session), Some((true, tabs))) = (app.state.opened(), &app.terminal.tabs) else { return };
    let there = tabs.iter().find(|tab| tab.session_id == session && tab.exit_code.is_none()).map(|tab| tab.id.clone());
    match there {
        Some(id) => {
            app.terminal.told = None;
            attach(app, id);
        }
        None => open(app),
    }
}

/// The server's shells changed: what became of the one shown.
fn follow(app: &mut Atrium, available: bool, tabs: Vec<Tab>) {
    let ours = match &app.terminal.shell {
        Shell::Running(id) | Shell::Ended(id, _) => Some(id.clone()),
        _ => None,
    };
    let found = ours.as_ref().map(|id| tabs.iter().find(|tab| tab.id == *id).map(|tab| tab.exit_code));
    app.terminal.tabs = Some((available, tabs));
    match (ours, found) {
        (Some(id), Some(Some(Some(code)))) => {
            // ended while the server was away: what it said last is still to be read
            if app.terminal.lost {
                attach(app, id.clone());
            }
            app.terminal.shell = Shell::Ended(id, code);
        }
        (Some(id), Some(Some(None))) if app.terminal.lost => attach(app, id),
        (Some(_), Some(None)) => app.terminal.shell = Shell::Closed,
        _ => settle(app),
    }
}

fn hear(app: &mut Atrium, message: Said) {
    match message {
        Said::TerminalTabs { available, tabs } => follow(app, available, tabs),
        Said::TerminalOpened { request_id, terminal_id, error } => {
            if !matches!(&app.terminal.shell, Shell::Opening(asked, _) | Shell::Unanswered(asked) if *asked == request_id) {
                return;
            }
            match terminal_id {
                Some(id) => attach(app, id),
                None => app.terminal.shell = Shell::Failed(error.unwrap_or_default()),
            }
        }
        Said::TerminalOutput { terminal_id, data, replay } => {
            if !matches!(&app.terminal.shell, Shell::Running(id) | Shell::Ended(id, _) if *id == terminal_id) {
                return;
            }
            if replay {
                app.terminal.output.clear();
                app.terminal.skipped = false;
                app.terminal.engine.replay(&data);
                app.terminal.replayed = true;
            } else {
                app.terminal.skipped |= app.terminal.output.push(data);
            }
        }
    }
}

fn copy(app: &mut Atrium, tx: &mut Tx) -> bool {
    let Some(selected) = app.terminal.engine.selected() else { return false };
    tx.copy(selected);
    true
}

/// The keys while the screen has the keyboard. False: the window's own.
fn key(app: &mut Atrium, event: &KeyEvent, tx: &mut Tx) -> bool {
    let mac = cfg!(target_os = "macos");
    let mut mods = Mods { shift: event.mods.shift, alt: event.mods.alt, control: event.mods.ctrl };
    let over = matches!(app.terminal.shell, Shell::Ended(..) | Shell::Closed | Shell::Failed(_) | Shell::Unanswered(_));
    if over && event.key == Key::Enter {
        open(app);
        return true;
    }
    // Command on macOS is the window's, but for copy and paste
    if mac && event.mods.cmd && !matches!(event.key, Key::Command('c' | 'v')) {
        return false;
    }
    let letter;
    let sent = match &event.key {
        Key::Command('v') => {
            tx.read_clipboard(|app: &mut Atrium, content, _| paste(app, content.text()));
            return true;
        }
        Key::Command('c') if copy(app, tx) => {
            // Ctrl+C off macOS: it copies once, as in the page, and the next one interrupts
            if mods.control {
                app.terminal.engine.unselect();
            }
            return true;
        }
        Key::Command(_) if mac => return true,
        Key::Command(character) => {
            letter = character.to_string();
            engine::Key::Text(&letter)
        }
        // with a selection Ctrl+C copies it, as in the page
        Key::Text(text) if mods.control && text == "c" && copy(app, tx) => {
            app.terminal.engine.unselect();
            return true;
        }
        Key::Text(text) => {
            // on macOS, Option types characters of its own
            mods.alt &= !mac;
            engine::Key::Text(text)
        }
        Key::Left if mac && mods.alt => engine::Key::Text("b"),
        Key::Right if mac && mods.alt => engine::Key::Text("f"),
        Key::PageUp | Key::PageDown if mods.shift && !app.terminal.engine.alternate() => {
            let page = i32::from(app.terminal.engine.size().1) - 1;
            app.terminal.engine.scroll(if event.key == Key::PageUp { page } else { -page });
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
    if let Some(sent) = app.terminal.engine.key(sent, mods) {
        typed(app, &sent);
    }
    true
}

/// Tells a program that listens to the mouse. False: the pointer selects.
fn report(app: &mut Atrium, pointer: Pointer, button: u8, x: f32, y: f32, held: rune::Mods) -> bool {
    // Shift keeps the mouse for the selection, and the history is not the program's screen
    if !app.terminal.engine.takes_mouse() || held.shift || app.terminal.engine.scrolled() > 0 {
        return false;
    }
    let (column, row, _) = app.terminal.at(x, y);
    let moved = app.terminal.pointed.replace((column, row)) != Some((column, row));
    if matches!(pointer, Pointer::Press | Pointer::Release) || moved {
        let mods = Mods { shift: false, alt: held.alt, control: held.ctrl };
        if let Some(sent) = app.terminal.engine.mouse(pointer, button, column, row, mods) {
            send(app, &sent);
        }
    }
    true
}

fn drag(app: &mut Atrium, drag: &mut Drag, tx: &mut Tx) {
    let pointer = match drag.phase {
        Phase::Down => Pointer::Press,
        Phase::Move => Pointer::Drag,
        _ => Pointer::Release,
    };
    let held = drag.press_mods;
    if report(app, pointer, 0, drag.x, drag.y, held) {
        return;
    }
    let (column, row, right) = app.terminal.at(drag.x, drag.y);
    let engine = &mut app.terminal.engine;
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
            let (column, row, right) = app.terminal.at(drag.x, drag.y);
            app.terminal.engine.select_to(column, row, right);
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

fn hover(app: &mut Atrium, event: PointerEvent, tx: &mut Tx) {
    if !event.pressing {
        report(app, Pointer::Move, 0, event.x, event.y, tx.mods());
    }
}

fn right_click(app: &mut Atrium, event: PointerEvent, tx: &mut Tx) {
    report(app, Pointer::Press, 2, event.x, event.y, tx.mods());
    report(app, Pointer::Release, 2, event.x, event.y, tx.mods());
}

fn wheel(app: &mut Atrium, event: WheelEvent, _: &mut Tx) -> bool {
    app.terminal.wheel += event.dy / LINE;
    let lines = app.terminal.wheel.trunc();
    app.terminal.wheel -= lines;
    let (column, row, _) = app.terminal.at(event.x, event.y);
    let mods = Mods { shift: event.mods.shift, alt: event.mods.alt, control: event.mods.ctrl };
    let sent = app.terminal.engine.wheel(lines as i32, column, row, mods);
    send(app, &sent);
    true
}

/// Fits the screen to the room it has.
fn fit(app: &mut Atrium) {
    if !app.terminal.fitted() {
        return;
    }
    let (width, height) = app.terminal.area;
    let count = |room: f32, each: f32| (room / each).floor().clamp(1.0, 1000.0) as u16;
    app.terminal.engine.resize(count(width, app.terminal.cell), count(height, LINE));
    tell_size(app);
    settle(app);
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

/// The cursor as it shows: hollow while the keyboard is elsewhere.
fn cursor(terminal: &Terminal) -> Option<Cursor> {
    let cursor = terminal.engine.cursor().filter(|_| matches!(terminal.shell, Shell::Running(_)))?;
    Some(if terminal.focused { cursor } else { Cursor { shape: Shape::Hollow, ..cursor } })
}

fn rows(terminal: &Terminal, dark: bool) -> Vec<Rc<GridRow>> {
    let palette = palette(dark);
    let cursor = cursor(terminal);
    let mut drawn = terminal.drawn.borrow_mut();
    let look = (dark, terminal.cell.to_bits());
    if drawn.look != look {
        *drawn = Drawn { look, rows: Vec::new() };
    }
    let mut before = std::mem::take(&mut drawn.rows).into_iter();
    for (row, line) in terminal.engine.lines(palette).into_iter().enumerate() {
        let here = cursor.filter(|cursor| usize::from(cursor.row) == row);
        let built = match before.next() {
            Some(kept) if kept.0 == line && kept.1 == here => kept,
            _ => {
                let built = Rc::new(draw(&line, here, terminal.cell, palette));
                (line, here, built)
            }
        };
        drawn.rows.push(built);
    }
    drawn.rows.iter().map(|row| row.2.clone()).collect()
}

/// What is said over the screen, when something is to be known.
fn status(app: &Atrium) -> Option<String> {
    let terminal = &app.terminal;
    let gone = app.state.gone();
    Some(match &terminal.shell {
        _ if terminal.unsent.is_some() => terminal.unsent?.to_owned(),
        _ if terminal.skipped => "Output came too fast to be kept whole: some of the history was skipped.".to_owned(),
        _ if gone => return None,
        // not offered again where it cannot work
        shell if matches!(terminal.tabs, Some((false, _))) && !matches!(shell, Shell::Running(_)) => "This server has no terminal.".to_owned(),
        Shell::Waiting => match &terminal.tabs {
            Some(_) if app.state.opened().is_none() => "No session to open a shell in.".to_owned(),
            _ => "Waiting for the server".to_owned(),
        },
        Shell::Unanswered(_) => "The server has not answered. Press Enter to ask again.".to_owned(),
        Shell::Opening(..) => "Opening a shell".to_owned(),
        Shell::Running(_) if !terminal.replayed => "Waiting for the shell".to_owned(),
        Shell::Running(_) => return None,
        Shell::Ended(_, code) => format!("The shell ended (code {code}). Press Enter for a new one."),
        Shell::Closed => "This shell is closed. Press Enter for a new one.".to_owned(),
        Shell::Failed(why) => format!("{why} Press Enter to try again."),
    })
}

impl Place for Terminal {
    fn changed(app: &mut Atrium, change: &Change, _: &mut Tx) {
        if matches!(change, Change::Store(store::Change::Server)) && app.state.gone() {
            app.terminal.lost = true;
            app.terminal.tabs = None;
            // asked for and never answered: looked for again once the server is back
            if matches!(app.terminal.shell, Shell::Opening(..) | Shell::Unanswered(_)) {
                app.terminal.shell = Shell::Waiting;
            }
        }
    }

    fn heard(app: &mut Atrium, message: &str, _: &mut Tx) {
        if shown(app)
            && let Some(message) = said(message)
        {
            hear(app, message);
        }
    }

    fn poll(app: &mut Atrium, now: f64, tx: &mut Tx) -> bool {
        if !shown(app) {
            return false;
        }
        if !std::mem::replace(&mut app.terminal.asked_focus, true) {
            tx.focus_when_shown(SCREEN, false);
        }
        let mut changed = false;
        let asked = palette(app.terminal.drawn.borrow().look.0);
        let mut left = PER_FRAME;
        while left > 0
            && let Some(piece) = app.terminal.output.take(left)
        {
            left = left.saturating_sub(piece.len());
            let answers = app.terminal.engine.feed(&piece, asked);
            send(app, &answers);
            changed = true;
        }
        if app.terminal.output.waiting() > 0 {
            tx.wake_after(Duration::ZERO);
        }
        if let Some(until) = app.terminal.engine.held_until() {
            let wait = until.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                app.terminal.engine.show_held();
                changed = true;
            } else {
                tx.wake_after(wait);
            }
        }
        match &mut app.terminal.shell {
            Shell::Opening(_, since @ None) => {
                *since = Some(now);
                tx.wake_after(Duration::from_secs_f64(PATIENCE));
            }
            Shell::Opening(request, Some(since)) if now - *since >= PATIENCE => {
                app.terminal.shell = Shell::Unanswered(std::mem::take(request));
                changed = true;
            }
            _ => {}
        }
        changed
    }

    /// What an input method composes: dead keys, CJK, the emoji picker, dictation.
    fn ime(app: &mut Atrium, ime: &Ime, _: &mut Tx) -> bool {
        if !shown(app) || !app.terminal.focused {
            return false;
        }
        match ime {
            Ime::Preedit(composing, ..) => app.terminal.composing.clone_from(composing),
            Ime::Commit(text) => {
                app.terminal.composing.clear();
                typed(app, text);
            }
            _ => app.terminal.composing.clear(),
        }
        true
    }

    /// A paste the shell takes as typed.
    fn paste(app: &mut Atrium, text: &str, _: &mut Tx) -> bool {
        if !shown(app) {
            return false;
        }
        paste(app, text);
        true
    }
}

impl Panel for Terminal {
    // ponytail: one shell at a time, the focused session's; a map by session when two are read side by side
    fn of(app: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        let dark = !app.look.theme.light;
        let t = tok::theme(dark);
        let palette = palette(dark);
        let terminal = &app.terminal;
        let (columns, _) = terminal.engine.size();
        let rows = rows(terminal, dark);
        let at = terminal.engine.cursor();
        let measure = text(MEASURE).key("measure").font(style(400.0)).absolute(0.0, 0.0).opacity(0.0).a11y_hidden().on_layout(|app: &mut Atrium, [_, _, width, _]| {
            if width > 0.0 {
                app.terminal.cell = width / MEASURE.len() as f32;
                app.terminal.measured = true;
                fit(app);
            }
        });
        let mut cells = grid(columns, terminal.cell, LINE, rows).key("grid").absolute(0.0, 0.0).w(f32::from(columns) * terminal.cell + 1.0);
        if let Some(cursor) = at {
            cells = cells.grid_caret(cursor.column, cursor.row);
        }
        let mut screen = col()
            .key(SCREEN)
            .role("group")
            .label("Shell")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .clip_rounded(0.0)
            .focusable(true)
            .cursor(rune::Cursor::Text)
            .on_key(key)
            .on_focus_change(|app: &mut Atrium, focused, _| {
                app.terminal.focused = focused;
                app.terminal.composing.clear();
            })
            .on_drag(drag)
            .on_pointer_move_local(hover)
            .on_secondary_press_local(right_click)
            .on_wheel(wheel)
            .on_layout(|app: &mut Atrium, [_, _, width, height]| {
                app.terminal.area = (width, height);
                fit(app);
            })
            .child(measure)
            .child(cells);
        if terminal.focused {
            // where the input method shows its choices, and what it composes
            let (column, row) = at.map_or((0, 0), |cursor| (cursor.column, cursor.row));
            let mut caret =
                el().key("caret").absolute(f32::from(column) * terminal.cell, f32::from(row) * LINE).w(terminal.cell).h(LINE).ime_cursor().ime_purpose(ImePurpose::Terminal);
            if !terminal.composing.is_empty() {
                let composing = row_of_composition(&terminal.composing, palette);
                caret = caret.child(composing);
            }
            screen = screen.child(caret);
        }
        let mut all = col().key("terminal").role("region").label("Terminal").w_full().grow(1.0).min_h(0.0).fill(Color::srgb(palette.background));
        if let Some(words) = status(app) {
            all = all
                .child(row().key("terminal-status").role("status").label(words.clone()).w_full().px(PADDING).py(4.0).child(text(words).font(type_::LABEL).color(t.text_secondary)));
        }
        // keyed: the screen is the same element, with the keyboard, whether or not something is said over it
        all.child(col().key("terminal-body").w_full().grow(1.0).min_h(0.0).padding(PADDING).child(screen))
    }
}

/// What an input method composes, underlined at the cursor, not sent yet.
fn row_of_composition(composing: &str, palette: &Palette) -> El {
    text(composing.to_owned()).font(style(400.0)).color(Color::srgb(palette.foreground)).fill(Color::srgb(palette.selection)).absolute(0.0, 0.0)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Receiver;
    use std::time::Instant;

    use super::LINE;
    use atrium_core::Part;
    use atrium_core::net::link::{News, Outbox};
    use atrium_core::protocol;
    use atrium_core::state::workspace::terminal::BACKLOG;
    use futures::channel::mpsc::unbounded;
    use rune::{Env, Ime, Key, KeyEvent, Mods, PhysicalInput, Runtime, WheelEvent};
    use serde_json::{Value, json};

    use crate::theme::Choice;
    use crate::{Atrium, app};

    struct Window {
        rt: Runtime<Atrium>,
        sent: Receiver<String>,
        up: Arc<AtomicBool>,
    }

    impl Window {
        fn new(part: Option<Part>) -> Self {
            let (outbox, up, sent) = Outbox::kept();
            let (_, news) = unbounded();
            let mut rt = app(Atrium::new(outbox, news, None, part)).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
            rt.frame(0.0);
            let mut window = Self { rt, sent, up };
            window.frame();
            window
        }

        /// The server says `message`.
        fn hears(&mut self, message: Value) {
            let text = message.to_string();
            let news = match protocol::parse(&text) {
                Some(protocol::Message::Unknown) | None => News::Other(text),
                Some(message) => News::Message(Box::new(message)),
            };
            self.rt.update(|app, tx| app.hear(news, tx));
            self.frame();
        }

        fn gone(&mut self) {
            self.up.store(false, Ordering::SeqCst);
            self.rt.update(|app, tx| app.hear(News::Gone, tx));
            self.frame();
        }

        fn frame(&mut self) {
            for _ in 0..3 {
                self.rt.frame(1.0 / 60.0);
                self.rt.settle_all();
            }
        }

        /// What was sent to the server since the last call.
        fn sent(&mut self) -> Vec<Value> {
            self.sent.try_iter().map(|text| serde_json::from_str(&text).unwrap()).collect()
        }

        /// What the shell was sent since the last call, the pieces put together.
        fn typed(&mut self) -> String {
            self.sent().iter().filter(|message| message["t"] == "terminalInput").map(|message| message["data"].as_str().unwrap().to_owned()).collect()
        }

        fn tree(&self) -> String {
            self.rt.accessibility_json().to_string()
        }

        /// The rows as they were drawn.
        fn screen(&self) -> String {
            self.rt.state.terminal.drawn.borrow().rows.iter().map(|row| row.0.text()).collect::<Vec<_>>().join("\n")
        }

        /// On the screen, or said around it.
        fn says(&mut self, words: &str) {
            self.frame();
            assert!(self.screen().contains(words) || self.tree().contains(words), "{words:?} is not said: {}\n{}", self.screen(), self.tree());
        }

        fn key(&mut self, key: Key, mods: Mods) {
            self.rt.key(KeyEvent { key, mods });
            self.frame();
        }

        fn text(&mut self, text: &str) {
            for letter in text.chars() {
                self.key(Key::Text(letter.to_string()), Mods::default());
            }
        }

        /// The window on one session, its server having one running shell, `said` what it said so far.
        fn attached(said: &str) -> Self {
            let mut window = Self::new(Some(Part::Terminal));
            window.hears(hello());
            window.hears(tabs(json!([tab("t1")])));
            window.hears(output("t1", said, true));
            window.sent();
            window
        }

        /// The middle of the left half of a cell.
        fn cell(&self, column: f32, row: f32) -> (f32, f32) {
            let [x, y, ..] = self.rt.presented("screen").expect("the screen").0;
            let width = self.rt.state.terminal.cell_width();
            (x + (column + 0.25) * width, y + (row + 0.5) * LINE)
        }

        fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
            self.rt.pointer_move(from.0, from.1);
            self.rt.pointer_down(from.0, from.1);
            self.frame();
            self.rt.pointer_move(to.0, to.1);
            self.rt.pointer_up(to.0, to.1);
            self.frame();
        }

        fn click(&mut self, at: (f32, f32)) {
            self.rt.pointer_move(at.0, at.1);
            self.rt.pointer_down(at.0, at.1);
            self.rt.pointer_up(at.0, at.1);
            self.frame();
        }
    }

    fn hello() -> Value {
        json!({ "t": "hello", "sessions": [{ "id": "a", "name": "A", "title": null, "state": "wait" }] })
    }

    fn tab(id: &str) -> Value {
        json!({ "id": id, "sessionId": "a", "title": "zsh" })
    }

    fn tabs(tabs: Value) -> Value {
        json!({ "t": "terminalTabs", "available": true, "tabs": tabs })
    }

    fn output(id: &str, data: &str, replay: bool) -> Value {
        json!({ "t": "terminalOutput", "terminalId": id, "data": data, "replay": replay })
    }

    fn opens(sent: &[Value]) -> Vec<&Value> {
        sent.iter().filter(|message| message["t"] == "terminalOpen").collect()
    }

    #[test]
    fn a_shell_of_the_session_is_opened_then_drawn() {
        let mut window = Window::new(Some(Part::Terminal));
        window.hears(hello());
        window.sent();
        window.hears(tabs(json!([])));
        let sent = window.sent();
        let [open] = opens(&sent)[..] else { panic!("{sent:?}") };
        assert_eq!(open["sessionId"], "a");
        assert!(open["cols"].as_u64().unwrap() > 100 && open["rows"].as_u64().unwrap() > 30, "{open}");
        window.hears(json!({ "t": "terminalOpened", "requestId": open["requestId"], "terminalId": "t1" }));
        assert_eq!(window.sent(), [json!({ "t": "terminalAttach", "terminalId": "t1" })]);
        window.hears(output("t1", "welcome$ ", true));
        window.says("welcome$");
        window.hears(output("t1", "ls\r\nnotes.txt", false));
        window.says("notes.txt");
        window.hears(output("other", "not mine", false));
        assert!(!window.screen().contains("not mine"));
    }

    #[test]
    fn no_shell_is_asked_for_or_read_before_the_window_is_measured() {
        // everything the server says is there before the first frame
        let (outbox, _, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut rt = app(Atrium::new(outbox, news, None, Some(Part::Terminal))).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        let message = News::Message(Box::new(protocol::parse(&hello().to_string()).expect("a message")));
        rt.update(|app, tx| {
            app.hear(message, tx);
            app.hear(News::Other(tabs(json!([])).to_string()), tx);
        });
        let mut window = Window { rt, sent, up: Arc::default() };
        window.frame();
        let sent = window.sent();
        let [open] = opens(&sent)[..] else { panic!("{sent:?}") };
        assert!(open["cols"].as_u64().unwrap() > 100 && open["rows"].as_u64().unwrap() > 30, "{open}");
        assert!(!sent.iter().any(|message| message["t"] == "terminalResize"), "{sent:?}");
    }

    #[test]
    fn a_late_window_attaches_and_replays_without_answering_old_questions() {
        let mut window = Window::new(Some(Part::Terminal));
        window.hears(hello());
        window.sent();
        window.hears(tabs(json!([tab("t1")])));
        let sent = window.sent();
        assert!(sent.contains(&json!({ "t": "terminalAttach", "terminalId": "t1" })) && opens(&sent).is_empty(), "{sent:?}");
        window.hears(output("t1", "said before\x1b[6n\x1b[c", true));
        window.says("said before");
        assert_eq!(window.typed(), "");
        window.hears(output("t1", "\x1b[6n", false));
        assert_eq!(window.typed(), "\x1b[1;12R");
    }

    #[test]
    fn keys_accents_and_pasted_lines_reach_the_shell_as_typed() {
        let mut window = Window::attached("$ ");
        window.text("echo é");
        assert_eq!(window.typed(), "echo é");
        // ^ then e: the input method holds the accent until the letter comes
        window.rt.ime(Ime::Preedit("^".into(), Some((1, 1)), vec![]));
        window.says("^");
        assert_eq!(window.typed(), "");
        window.rt.ime(Ime::Preedit(String::new(), None, vec![]));
        window.rt.ime(Ime::Commit("ê".into()));
        window.frame();
        assert_eq!(window.typed(), "ê");
        window.rt.paste("one\ntwo\nthree");
        window.frame();
        assert_eq!(window.typed(), "one\rtwo\rthree");
        // the keyboard's paste, with the program marking pastes
        window.hears(output("t1", "\x1b[?2004h", false));
        let clipboard = rune::clipboard::memory();
        window.rt.use_clipboard(&clipboard);
        clipboard.set_text("a\nb\nc");
        window.key(Key::Command('v'), Mods::CMD);
        assert_eq!(window.typed(), "\x1b[200~a\rb\rc\x1b[201~");
    }

    #[test]
    fn escape_interrupt_tab_and_arrows_go_to_the_shell() {
        let mut window = Window::attached("$ ");
        window.key(Key::Escape, Mods::default());
        assert_eq!(window.typed(), "\x1b");
        // Ctrl+C: a text with Control on macOS, a command elsewhere
        let interrupt = if cfg!(target_os = "macos") { (Key::Text("c".into()), Mods::CTRL) } else { (Key::Command('c'), Mods { cmd: true, ctrl: true, ..Mods::default() }) };
        window.key(interrupt.0, interrupt.1);
        assert_eq!(window.typed(), "\x03");
        for key in [Key::Up, Key::Down, Key::Left, Key::Right, Key::Tab, Key::Enter, Key::Backspace] {
            window.key(key, Mods::default());
        }
        assert_eq!(window.typed(), "\x1b[A\x1b[B\x1b[D\x1b[C\t\r\x7f");
    }

    #[test]
    fn a_selection_copies_without_trailing_blanks() {
        let mut window = Window::attached("hello world      \r\nsecond   \r\n");
        let clipboard = rune::clipboard::memory();
        window.rt.use_clipboard(&clipboard);
        let (from, to) = (window.cell(0.0, 0.0), window.cell(40.0, 1.0));
        window.drag(from, to);
        window.key(Key::Command('c'), Mods::CMD);
        assert_eq!(clipboard.text().map(|text| text.to_string()).as_deref(), Some("hello world\nsecond"));
        assert_eq!(window.typed(), "", "copying sends nothing");
    }

    #[test]
    fn a_program_faster_than_the_window_does_not_pile_up() {
        let mut window = Window::attached("$ yes\r\n");
        let burst = output("t1", &"flood\r\n".repeat(150_000), false).to_string();
        window.rt.update(|app, tx| (0..50).for_each(|_| app.hear(News::Other(burst.clone()), tx)));
        let waiting = window.rt.state.terminal.output.waiting();
        assert!(waiting <= BACKLOG, "{waiting}");
        // what the program says once interrupted shows at once
        window.hears(output("t1", "^C\r\n$ back", false));
        window.says("$ back");
        assert!(!window.tree().contains("skipped"), "nothing that the history would have kept is lost");
    }

    #[test]
    fn output_skipped_from_the_history_is_said() {
        let mut window = Window::attached("$ ");
        window.hears(output("t1", &"\x1b[Hframe".repeat(600_000), false));
        window.says("Output came too fast");
        window.text("q");
        assert!(!window.tree().contains("Output came too fast"));
    }

    #[test]
    fn ctrl_c_copies_a_selection_once_then_interrupts() {
        let mut window = Window::attached("$ sleep 30");
        let clipboard = rune::clipboard::memory();
        window.rt.use_clipboard(&clipboard);
        let (from, to) = (window.cell(2.0, 0.0), window.cell(9.0, 0.0));
        window.drag(from, to);
        // as Linux and Windows report Ctrl+C
        let interrupt = Mods { cmd: true, ctrl: true, ..Mods::default() };
        window.key(Key::Command('c'), interrupt);
        assert_eq!(clipboard.text().map(|text| text.to_string()).as_deref(), Some("sleep 3"));
        assert_eq!(window.rt.state.terminal.engine.selected(), None);
        assert_eq!(window.typed(), "");
        if cfg!(not(target_os = "macos")) {
            window.key(Key::Command('c'), interrupt);
            assert_eq!(window.typed(), "\x03");
        }
    }

    #[test]
    fn a_program_that_listens_gets_the_mouse_and_the_wheel() {
        let mut window = Window::attached("\x1b[?1000h\x1b[?1006h");
        let at = window.cell(2.0, 1.0);
        window.click(at);
        assert_eq!(window.typed(), "\x1b[<0;3;2M\x1b[<0;3;2m");
        window.rt.wheel_event(WheelEvent::new(0.0, LINE).at(at.0, at.1));
        window.frame();
        assert_eq!(window.typed(), "\x1b[<64;3;2M");
    }

    #[test]
    fn the_wheel_reads_the_history_and_typing_comes_back() {
        let said: String = (1..=200).map(|n| format!("line {n}\r\n")).collect();
        let mut window = Window::attached(&said);
        assert!(!window.screen().contains("line 100\n"));
        let at = window.cell(1.0, 1.0);
        window.rt.wheel_event(WheelEvent::new(0.0, 70.0 * LINE).at(at.0, at.1));
        window.says("line 100");
        window.text("x");
        assert!(!window.screen().contains("line 100\n"), "{}", window.screen());
    }

    #[test]
    fn the_size_follows_the_window() {
        let mut window = Window::attached("$ ");
        window.rt.set_viewport((700., 500.), 1.0);
        window.frame();
        let sent = window.sent();
        let resize = sent.iter().find(|message| message["t"] == "terminalResize").expect("a resize");
        let (cols, rows) = (resize["cols"].as_u64().unwrap(), resize["rows"].as_u64().unwrap());
        assert!((60..100).contains(&cols) && (20..30).contains(&rows), "{resize}");
    }

    #[test]
    fn a_link_opens_on_a_command_click_only() {
        let mut window = Window::attached("see https://example.com/page now");
        let at = window.cell(8.0, 0.0);
        window.click(at);
        assert!(window.rt.take_url_requests().is_empty());
        // past the time of a double click
        window.rt.frame(1.0);
        window.rt.physical_input(PhysicalInput::Modifiers(if cfg!(target_os = "macos") {
            Mods { cmd: true, logo: true, ..Mods::default() }
        } else {
            Mods { cmd: true, ctrl: true, ..Mods::default() }
        }));
        window.click(at);
        assert_eq!(window.rt.take_url_requests(), ["https://example.com/page"]);
    }

    #[test]
    fn a_lost_server_is_said_nothing_is_dropped_silently_and_the_shell_comes_back() {
        let mut window = Window::attached("work so far");
        window.gone();
        window.says("work so far");
        window.text("x");
        window.says("Not sent");
        window.up.store(true, Ordering::SeqCst);
        window.sent();
        window.hears(hello());
        window.hears(tabs(json!([tab("t1")])));
        assert!(window.sent().contains(&json!({ "t": "terminalAttach", "terminalId": "t1" })));
        window.hears(output("t1", "work so far and more", true));
        window.says("and more");
        assert!(!window.tree().contains("Not sent"));
    }

    #[test]
    fn a_shell_gone_with_its_server_is_not_replaced_until_asked() {
        let mut window = Window::attached("old work");
        window.gone();
        window.up.store(true, Ordering::SeqCst);
        window.hears(hello());
        window.hears(tabs(json!([])));
        window.says("This shell is closed");
        window.says("old work");
        assert!(opens(&window.sent()).is_empty());
        window.key(Key::Enter, Mods::default());
        assert_eq!(opens(&window.sent()).len(), 1);
    }

    #[test]
    fn a_shell_that_ends_says_so_and_enter_starts_another() {
        let mut window = Window::attached("$ exit 3");
        window.hears(tabs(json!([{ "id": "t1", "sessionId": "a", "title": "zsh", "exitCode": 3 }])));
        window.says("The shell ended (code 3)");
        window.text("ls");
        window.says("The shell ended (code 3)");
        let sent = window.sent();
        assert!(sent.is_empty(), "{sent:?}");
        window.key(Key::Enter, Mods::default());
        assert_eq!(opens(&window.sent()).len(), 1);
    }

    #[test]
    fn a_shell_that_ended_while_the_server_was_away_is_read_to_its_end() {
        let mut window = Window::attached("$ make");
        window.gone();
        window.up.store(true, Ordering::SeqCst);
        window.hears(hello());
        window.hears(tabs(json!([{ "id": "t1", "sessionId": "a", "title": "zsh", "exitCode": 0 }])));
        assert!(window.sent().contains(&json!({ "t": "terminalAttach", "terminalId": "t1" })));
        window.hears(output("t1", "$ make\r\nmake: done", true));
        window.says("make: done");
        window.says("The shell ended (code 0)");
    }

    #[test]
    fn enter_with_the_server_gone_says_it_was_not_sent() {
        let mut window = Window::attached("$ exit");
        window.hears(tabs(json!([{ "id": "t1", "sessionId": "a", "title": "zsh", "exitCode": 0 }])));
        window.gone();
        window.key(Key::Enter, Mods::default());
        window.says("Not sent: the server is gone.");
    }

    #[test]
    fn a_program_that_asks_for_the_background_gets_the_one_on_screen() {
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let rt = app(Atrium::new(outbox, news, None, Some(Part::Terminal))).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        let mut window = Window { rt, sent, up };
        window.rt.update(|app, tx| app.look.choose(Choice::read(&json!({ "windowStyle": "light" })), tx));
        window.frame();
        window.hears(hello());
        window.hears(tabs(json!([tab("t1")])));
        window.hears(output("t1", "$ ", true));
        window.sent();
        window.hears(output("t1", "\x1b]11;?\x07", false));
        assert_eq!(window.typed(), "\x1b]11;rgb:ffff/ffff/ffff\x07");
    }

    #[test]
    fn a_shell_the_server_cannot_open_says_why() {
        let mut window = Window::new(Some(Part::Terminal));
        window.hears(hello());
        window.sent();
        window.hears(tabs(json!([])));
        let sent = window.sent();
        window.hears(json!({ "t": "terminalOpened", "requestId": opens(&sent)[0]["requestId"], "error": "Eight shells are open already." }));
        window.says("Eight shells are open already.");
        window.hears(json!({ "t": "terminalTabs", "available": false, "tabs": [] }));
        window.says("This server has no terminal");
    }

    #[test]
    fn a_window_that_does_not_show_the_terminal_opens_no_shell() {
        let mut window = Window::new(None);
        window.sent();
        window.hears(hello());
        window.hears(tabs(json!([])));
        let sent = window.sent();
        assert!(sent.iter().all(|message| !message["t"].as_str().unwrap().starts_with("terminal")), "{sent:?}");
    }

    /// Timed on a release build: `cargo test --release -p atrium-rune flood -- --ignored --nocapture`.
    #[test]
    #[ignore = "a timing: meaningful on a release build only"]
    fn a_flood_of_lines_keeps_every_frame_short() {
        let mut window = Window::attached("$ ");
        let flood: String = (1..=100_000).map(|n| format!("\x1b[3{}mline {n} of a flood that goes on and on\x1b[0m\r\n", n % 8)).collect();
        let started = Instant::now();
        // as one message, the worst the network can do
        window.rt.update(|app, tx| app.hear(News::Other(output("t1", &flood, false).to_string()), tx));
        let mut longest = started.elapsed();
        let mut frames = 0;
        while !window.screen().contains("line 100000 of") {
            let at = Instant::now();
            window.rt.frame(1.0 / 60.0);
            longest = longest.max(at.elapsed());
            frames += 1;
            assert!(frames < 10_000, "the flood is never read");
        }
        println!("{frames} frames, the longest {longest:?}, {:?} in all", started.elapsed());
        assert!(longest.as_millis() < 50, "{longest:?}");
    }
}
