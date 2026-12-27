//! The board as it is drawn: the notes on the left, or above in a narrow window, and the one open.

use rune::{Cursor, Cx, El, Icon, Key, KeyEvent, LiveRegion, ScrollSpec, Span, TextEdit, TextStyle, Tx, col, el, icon, rich, row, text};
use rune_kit::headless;
use rune_kit::headless::text_field::TextField;
use snowkite_core::help::format::{ago, home_relative};
use snowkite_core::help::platform::shortcut;
use snowkite_core::rules::js;
use snowkite_core::state::list::labels::Words;
use snowkite_core::words::t;

use super::notes::{self, Notes, note_file_name, note_title};
use crate::Snowkite;
use crate::icons;
use crate::kit::autosave::Status;
use crate::kit::shown::{kbd, save_note};
use crate::kit::{Button, Dialog, Field, Tone, digits, icon_button, ring};
use crate::screens::shared::marks::can_set;
use crate::screens::shared::media::{Mark, Prose, texts};
use crate::theme::{Colors, Theme, sizes};

/// Up to this width the notes are above the one open.
const NARROW: f32 = 960.0;
/// `72ch` of a text of 13 points.
const MEASURE: f32 = 590.0;
/// `65ch`, for what the board is.
const HELP: f32 = 533.0;
const MEDIUM: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM);
const PROSE: &str = "board-note";

struct Sheet<'a> {
    app: &'a Snowkite,
    notes: &'a Notes,
    theme: &'a Theme,
    c: &'a Colors,
    narrow: bool,
    now: i64,
}

pub fn dialog(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let window = cx.window_size();
    let narrow = window.0 <= NARROW;
    let sheet = Sheet { app, notes: &app.board.notes, theme: &app.look.theme, c: &app.look.theme.colors, narrow, now: cx.unix_ms() };
    let body = if narrow { col() } else { row() }.key("board").w_full().h_full().min_h(0.0).on_key_preview(key);
    let body = body.child(if narrow { sheet.above() } else { sheet.side() }).child(sheet.main());
    // no larger than the window
    let (width, height) = if narrow { window } else { (sizes::PREFS_WIDTH, sizes::PREFS_HEIGHT) };
    Dialog::new("notes", t().board.title).bare(width, Some(height)).child(body).on_close(close).build(&app.look.theme, window)
}

fn close(app: &mut Snowkite, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_board(false));
}

/// Before the fields read it. Escape gives up what is under way before it closes the board: `Dialog` does that.
pub fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let composing = |edit: &TextEdit| edit.preedit().is_some();
    let notes = &mut app.board.notes;
    if [&notes.text, &notes.name, &notes.new_name, &notes.query].into_iter().any(composing) {
        return false;
    }
    let mods = event.mods;
    if (mods.cmd || mods.ctrl) && !mods.alt && !mods.shift && event.key == Key::Command('e') {
        notes::toggle_editing(app, tx);
        return true;
    }
    let focused = tx.focused().unwrap_or_default().to_owned();
    match (&event.key, focused.as_str()) {
        (Key::Escape, "board-search") if !notes.query.text.is_empty() => {
            notes.query.clear();
            notes::searched(app, tx);
        }
        (Key::Escape, "board-new") => notes.naming = false,
        (Key::Escape, "board-new-name") => notes.renaming = false,
        (Key::Escape, "board-editor") => notes::toggle_editing(app, tx),
        (Key::Enter, "board-search") => {
            let Some(first) = matches(app).and_then(|matches| matches.first()).map(|found| found.name.clone()) else { return false };
            notes::choose(app, &first, tx);
        }
        _ => return false,
    }
    true
}

/// What the search found, none while it is under way.
fn matches(app: &Snowkite) -> Option<&[snowkite_core::protocol::NoteMatch]> {
    let (query, matches) = app.state.desk.ui().note_matches.as_ref()?;
    (*query == app.board.notes.query.text).then_some(matches)
}

/// Each word with a capital, as the page shows the names of the notes.
fn capitals(name: &str) -> String {
    let mut before = ' ';
    let capital = |c: char| {
        let inside = |c: char| c.is_alphanumeric() || matches!(c, '_' | '\'' | '’');
        if !inside(std::mem::replace(&mut before, c)) { c.to_uppercase().collect::<String>() } else { c.to_string() }
    };
    name.chars().map(capital).collect()
}

fn title(name: &str) -> String {
    capitals(note_title(name))
}

fn start_naming(app: &mut Snowkite, tx: &mut Tx) {
    app.board.notes.naming = true;
    app.board.notes.name.clear();
    tx.focus_when_shown("board-new", false);
}

fn start_renaming(app: &mut Snowkite, tx: &mut Tx) {
    let notes = &mut app.board.notes;
    let Some(name) = &notes.selected else { return };
    notes.new_name = TextEdit::new(note_title(name));
    notes.renaming = true;
    tx.focus_when_shown("board-new-name", false);
}

fn copy(app: &mut Snowkite, tx: &mut Tx) {
    tx.copy_then(app.board.notes.text.text.clone(), |app: &mut Snowkite, copied, tx| {
        if copied.is_ok() {
            app.board.notes.copied.trigger_tx(1.5, tx);
            tx.announce(t().common.copied, LiveRegion::Polite);
        }
    });
}

impl Sheet<'_> {
    fn folder(&self) -> String {
        home_relative(self.app.state.desk.ui().notes.as_ref().map_or("", |(folder, _)| folder))
    }

    fn small(&self, words: impl Into<String>) -> El {
        text(words.into()).font(sizes::SMALL).color(self.c.text_muted)
    }

    fn add(&self) -> El {
        icon_button("board-add", t().board.add, icons::plus()).small().on_press(start_naming).build(self.theme)
    }

    fn search(&self) -> El {
        let words = &t().board;
        let notes = self.notes;
        let mut field = Field::new("board-search", words.search, &notes.query).tall().icon(icons::search()).placeholder(words.search);
        if !notes.query.text.is_empty() {
            let clear = icon_button("board-search-clear", words.cancel, icons::close()).small().on_press(|app: &mut Snowkite, tx: &mut Tx| {
                app.board.notes.query.clear();
                notes::searched(app, tx);
                tx.focus("board-search", false);
            });
            field = field.after(clear.build(self.theme));
        }
        field.on_edit(|app: &mut Snowkite| &mut app.board.notes.query).on_change(notes::searched).build(self.theme)
    }

    fn naming(&self) -> Option<El> {
        if !self.notes.naming {
            return None;
        }
        let words = &t().board;
        let typed = &self.notes.name;
        let named = note_file_name(&typed.text).is_some();
        let bad = (!named && !js::trim(&typed.text).is_empty()).then_some(words.bad_name);
        let field = Field::new("board-new", words.add, typed).tall().placeholder(words.new_placeholder).error(bad);
        let field = field.on_edit(|app: &mut Snowkite| &mut app.board.notes.name).on_submit(notes::create).build(self.theme);
        let cancel = Button::new("board-new-cancel", words.cancel).tone(Tone::Quiet).on_press(|app: &mut Snowkite, _: &mut Tx| app.board.notes.naming = false);
        let create = Button::new("board-create", words.create).tone(Tone::Primary).disabled(!named).on_press(notes::create);
        let actions = row().w_full().gap(4.0).justify_end().child(cancel.build(self.theme)).child(create.build(self.theme));
        Some(col().key("board-naming").w_full().gap(8.0).child(field).child(actions))
    }

    fn star(&self, key: &str, name: &str) -> Option<El> {
        static FILLED: Icon = Icon::svg("star-filled", include_str!("star-filled.svg"));
        if !can_set(&self.app.state.store, "favoriteNotes") {
            return None;
        }
        let words = &t().board;
        let on = notes::favorites(self.app).iter().any(|each| each == name);
        let label = if on { (words.unstar)(note_title(name)) } else { (words.star)(note_title(name)) };
        let drawn = if on { icon(&FILLED, sizes::ICON_MD).a11y_hidden().color(self.c.permission) } else { icons::star().color(self.c.text_muted) };
        let body = el().key(key.to_owned()).size(24.0, 24.0).center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer).help(label.clone()).child(drawn);
        let starred = name.to_owned();
        let button = headless::Button::new(ring(body, self.theme)).label(label).pressed(on);
        Some(button.on_press(move |app: &mut Snowkite, tx: &mut Tx| notes::star(app, &starred, tx)).build())
    }

    /// A note of the list. `found`: how many times, and where first, it holds what is searched.
    fn tab(&self, name: &str, age: Option<f64>, found: Option<(u64, &str)>) -> El {
        let c = self.c;
        let on = self.notes.selected.as_deref() == Some(name);
        let starred = notes::favorites(self.app).iter().any(|each| each == name);
        let ink = if on { c.text } else { c.text_muted };
        let mut line = row().w_full().gap(8.0).items_center();
        line = line.child(text(title(name)).font(MEDIUM).color(ink).group_color(c.text).truncate().grow(1.0).min_w(0.0));
        if let Some(mtime) = age.filter(|_| !self.narrow) {
            let age = digits(self.small(ago(&Words, self.now - mtime as i64)).nowrap());
            // the star comes over it
            line = line.child(if starred { age } else { age.group_opacity(1.0, 0.0) });
        }
        if let Some((count, _)) = found.filter(|(count, _)| *count > 0) {
            let number = digits(text(count.to_string()).font(sizes::LABEL).color(c.accent));
            line = line.child(row().min_w(20.0).px(5.0).justify_center().radius(9.0).fill(c.accent_soft).help((t().board.hits)(count as f64)).child(number));
        }
        let mut body = col().key(format!("tab-{name}")).min_h(sizes::CONTROL).px(12.0).py(4.0).justify_center().radius(sizes::RADIUS_MD).cursor(Cursor::Pointer);
        body = if self.narrow { body.max_w(256.0) } else { body.w_full().min_w(0.0) };
        body = if on { body.fill(c.field).border(1.0, c.border) } else { body.hover_fill(c.work) };
        if starred && age.is_some() && !self.narrow {
            body = body.pr(32.0);
        }
        body = body.child(line);
        if let Some((_, excerpt)) = found {
            body = body.py(8.0).gap(2.0);
            if !excerpt.is_empty() {
                body = body.child(self.small(excerpt).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).wrap_anywhere().max_lines(2).w_full());
            }
        }
        let chosen = name.to_owned();
        let press = move |app: &mut Snowkite, tx: &mut Tx| {
            if app.board.notes.selected.as_ref() != Some(&chosen) {
                notes::choose(app, &chosen, tx);
            }
        };
        let tab = headless::Button::new(ring(body, self.theme).focus_ring(2.0, -2.0, c.focus)).label(title(name)).on_press(press).build().role("tab").a11y_selected(on);
        let mut item = el().key(format!("item-{name}")).hover_group().child(tab);
        if !self.narrow {
            item = item.w_full();
            if let Some(star) = age.and_then(|_| self.star(&format!("star-{name}"), name)) {
                let star = if starred { star } else { star.group_opacity(0.0, 1.0) };
                item = item.child(col().pin(None, Some(0.0), Some(4.0), Some(0.0)).justify_center().child(star));
            }
        }
        item
    }

    fn list(&self) -> El {
        let words = &t().board;
        let favorites = notes::favorites(self.app);
        let searching = !js::trim(&self.notes.query.text).is_empty();
        let status = |said: String| self.small(said).font(sizes::BODY).wrap().px(12.0).py(8.0);
        let mut rows = vec![];
        if !searching {
            let listed = notes::in_list_order(self.app);
            let starred = listed.iter().filter(|file| favorites.contains(&file.name)).count();
            let line = || if self.narrow { el().w(1.0).h(24.0).mx(2.0) } else { el().w_full().h(1.0).my(2.0) }.fill(self.c.border);
            for (at, file) in listed.iter().enumerate() {
                if at == starred && at > 0 {
                    rows.push(line().key("starred-end"));
                }
                rows.push(self.tab(&file.name, Some(file.mtime), None));
            }
        } else {
            match matches(self.app) {
                None => rows.push(status(words.searching.to_owned())),
                Some([]) => rows.push(status((words.no_match)(js::trim(&self.notes.query.text)))),
                Some(all) => rows.extend(all.iter().map(|found| self.tab(&found.name, None, Some((found.count, &found.excerpt))))),
            }
        }
        if self.narrow {
            let line = row().gap(2.0).items_center().children(rows);
            return row().key("board-list").grow(1.0).min_w(0.0).scroll_x().role("tablist").label(words.tabs).child(line);
        }
        let list = col().key("board-list").w_full().grow(1.0).min_h(0.0).gap(2.0).scroll(ScrollSpec::default());
        list.role("tablist").label(words.tabs).children(rows)
    }

    fn help(&self) -> El {
        let open = self.notes.helping;
        let help = icon_button("board-help", t().board.help, icons::info()).small();
        help.on_press(move |app: &mut Snowkite, _: &mut Tx| app.board.notes.helping = !open).build(self.theme).expanded(open)
    }

    fn side(&self) -> El {
        let c = self.c;
        let name = text(t().board.title).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text).truncate().grow(1.0).min_w(0.0);
        let brand = row().w_full().h(29.0).pl(8.0).gap(8.0).items_center().child(icons::notes().color(c.text)).child(name).child(self.add());
        let folder = self.folder();
        let folder = text(folder.clone()).font(sizes::SMALL.mono()).color(c.text_muted).truncate().grow(1.0).min_w(0.0).help(folder);
        let foot = row().w_full().pl(8.0).pt(8.0).gap(8.0).items_center().child(folder).child(self.help());
        let foot = col().w_full().child(el().w_full().h(1.0).fill(c.border)).child(foot);
        let side = col().w(sizes::PREFS_SIDE).h_full().min_h(0.0).px(12.0).py(16.0).gap(12.0).fill(c.canvas).border_sides([0.0, 1.0, 0.0, 0.0], c.border);
        side.child(brand).child(self.search()).children(self.naming()).child(self.list()).child(foot)
    }

    /// The same in a narrow window: the notes in a line, the search under them.
    fn above(&self) -> El {
        let line = row().w_full().gap(8.0).items_center().child(self.add()).child(self.list()).child(self.help());
        let above = col().w_full().padding(12.0).gap(8.0).fill(self.c.canvas).border_sides([0.0, 0.0, 1.0, 0.0], self.c.border);
        above.child(line).child(self.search()).children(self.naming())
    }

    fn main(&self) -> El {
        let main = col().key("board-main").grow(1.0).min_w(0.0).min_h(0.0).child(self.head());
        let main = if self.narrow { main.w_full() } else { main.h_full() };
        main.children(self.confirm()).children(self.helped()).children(self.conflict()).child(self.content())
    }

    /// Whether the note selected is the one there is a text of.
    fn is_shown(&self) -> bool {
        self.notes.shown.is_some() && self.notes.shown == self.notes.selected
    }

    fn heading(&self) -> El {
        let c = self.c;
        let words = &t().board;
        let notes = self.notes;
        let open = notes.selected.as_ref().and_then(|name| notes::files(self.app).iter().find(|file| file.name == *name));
        let heading = col().min_w(0.0).gap(2.0);
        if notes.renaming {
            let renamed = notes::renamed(self.app);
            let can = matches!(renamed, Ok(Some(_)));
            let field = Field::new("board-new-name", words.rename_label, &notes.new_name).tall().error(renamed.err());
            let field = field.on_edit(|app: &mut Snowkite| &mut app.board.notes.new_name).on_submit(notes::rename).build(self.theme);
            let save = icon_button("board-rename-save", words.rename_save, icons::check()).small().disabled(!can).on_press(notes::rename);
            let cancel = icon_button("board-rename-cancel", words.cancel, icons::close()).small().on_press(|app: &mut Snowkite, _: &mut Tx| app.board.notes.renaming = false);
            return heading.child(row().w_full().gap(4.0).items_start().child(field.grow(1.0).min_w(0.0)).child(save.build(self.theme)).child(cancel.build(self.theme)));
        }
        let said = notes.selected.as_deref().map_or_else(|| words.title.to_owned(), title);
        let name = text(said).font(sizes::HEADING).color(c.text).truncate().shrink().min_w(0.0).role("heading");
        let mut line = row().w_full().gap(4.0).items_center().hover_group();
        line = match open {
            Some(file) => {
                let pencil = icon_button("board-rename", words.rename, icons::pencil()).small().on_press(start_renaming).build(self.theme);
                line.child(name.cursor(Cursor::Default).on_double_press(start_renaming)).children(self.star("board-star", &file.name)).child(pencil.group_opacity(0.0, 1.0))
            }
            None => line.child(name),
        };
        let mut meta = row().w_full().h(18.0).gap(8.0).items_center();
        if self.is_shown() {
            let changed = open.map(|file| self.small((words.changed)(&ago(&Words, self.now - file.mtime as i64))));
            let status = notes::status(self.app);
            let seen = status != Status::Saved || notes.just_saved();
            let point = (seen && changed.is_some()).then(|| self.small("·").a11y_hidden());
            meta = meta.children(changed).children(point).child(save_note("board-saved", &status, notes.just_saved(), self.theme));
        }
        heading.child(line).child(meta)
    }

    fn actions(&self) -> Option<El> {
        if !self.is_shown() {
            return None;
        }
        let words = &t().board;
        let notes = self.notes;
        let copied = notes.copied.is_copied();
        let copy_words = if copied { t().common.copied } else { words.copy };
        let copied_button = Button::new("board-copy", copy_words).tone(Tone::Quiet).icon(if copied { icons::check() } else { icons::copy() });
        let copy = copied_button.disabled(js::trim(&notes.text.text).is_empty()).on_press(copy);
        let editing = notes.editing;
        let mut edit = Button::new("board-edit", if editing { words.view } else { words.edit }).tone(if editing { Tone::Primary } else { Tone::Secondary });
        if editing {
            edit = edit.pressed(true);
        }
        edit = edit.icon(if editing { icons::check() } else { icons::pencil() }).help(if editing { words.view_hint } else { words.edit_hint });
        if !self.narrow {
            edit = edit.after(kbd(&shortcut(cfg!(target_os = "macos"), "E"), editing, self.theme));
        }
        let asks = notes.confirming;
        let delete = icon_button("board-delete", words.delete, icons::remove()).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            app.board.notes.confirming = !asks;
            if !asks {
                tx.focus_when_shown("board-delete-go", false);
            }
        });
        let all = row().gap(4.0).items_center().child(copy.build(self.theme)).child(edit.on_press(notes::toggle_editing).build(self.theme));
        Some(all.child(delete.build(self.theme).expanded(asks)))
    }

    fn head(&self) -> El {
        let leave = icon_button("board-close", t().settings.close, icons::close()).on_press(close).build(self.theme);
        let head = col().w_full().border_sides([0.0, 0.0, 1.0, 0.0], self.c.border);
        let line = row().w_full().gap(12.0).items_center().child(self.heading().grow(1.0));
        if self.narrow {
            return head.pl(16.0).pr(8.0).py(12.0).gap(12.0).child(line.child(leave)).children(self.actions());
        }
        head.pl(24.0).pr(12.0).py(12.0).child(line.children(self.actions()).child(leave))
    }

    /// A band under the head, `edge` its line.
    fn band(&self, key: &str, edge: rune::Color, body: El) -> El {
        let side = if self.narrow { 16.0 } else { 24.0 };
        let body = body.key(key.to_owned()).w_full().px(12.0).py(8.0).radius(sizes::RADIUS_MD).fill(self.c.field).border(1.0, edge);
        col().w_full().px(side).pt(12.0).child(body)
    }

    fn confirm(&self) -> Option<El> {
        let name = self.notes.selected.as_deref().filter(|_| self.notes.confirming)?;
        let words = &t().board;
        let ask = (words.delete_ask)(note_title(name));
        let said = text(ask.clone()).font(sizes::BODY).color(self.c.text).wrap().grow(1.0).min_w(192.0);
        let stay = Button::new("board-delete-stay", words.cancel).tone(Tone::Quiet).on_press(|app: &mut Snowkite, _: &mut Tx| app.board.notes.confirming = false);
        let go = Button::new("board-delete-go", words.delete_confirm).tone(Tone::Danger).icon(icons::remove());
        let go = go.on_press(|app: &mut Snowkite, tx: &mut Tx| notes::change(app, None, tx));
        let line = row().flex_wrap().gap(8.0).items_center().child(said).child(stay.build(self.theme)).child(go.build(self.theme));
        Some(self.band("board-confirm", self.c.error.alpha(0.45), line.role("alertdialog").label(ask)))
    }

    /// `said`, then a line to copy as code.
    fn with_code(&self, said: &str, code: &str) -> El {
        let mono = Span::new(said.len(), said.len() + code.len()).size(sizes::TEXT_XS).mono().bg(self.c.canvas, 4.0);
        rich(format!("{said}{code}"), vec![mono]).font(sizes::BODY).color(self.c.text).wrap_anywhere().selectable(true)
    }

    fn helped(&self) -> Option<El> {
        if !self.notes.helping {
            return None;
        }
        let words = &t().board;
        let folder = self.folder();
        let said = |words: String| text(words).font(sizes::BODY).color(self.c.text).wrap();
        let body = col().gap(4.0).max_w(HELP);
        let body = body.child(said((words.help_what)(&folder))).child(self.with_code(words.help_sessions, &(words.claude_line)(&folder)));
        Some(self.band("board-helped", self.c.border, col().child(body.child(said(words.help_folder.to_owned())))))
    }

    /// A session changed the note while it was written: which of the two is kept.
    fn conflict(&self) -> Option<El> {
        self.notes.conflict.as_ref()?;
        let words = &t().session.explorer;
        let said = text(words.conflict).font(sizes::BODY).color(self.c.text).wrap().grow(1.0).min_w(192.0);
        let disk = Button::new("board-take", words.take_disk).tone(Tone::Quiet).on_press(|app: &mut Snowkite, _: &mut Tx| notes::take_disk(app));
        let mine = Button::new("board-keep", words.keep_mine).tone(Tone::Primary).on_press(notes::keep_mine);
        let line = row().flex_wrap().gap(8.0).items_center().child(icons::alert().color(self.c.error)).child(said);
        let line = line.child(disk.build(self.theme)).child(mine.build(self.theme));
        Some(self.band("board-conflict", self.c.error.alpha(0.45), line.role("alert").label(words.conflict).live_region(LiveRegion::Assertive)))
    }

    fn content(&self) -> El {
        let c = self.c;
        let words = &t().board;
        let notes = self.notes;
        let (side, top, bottom) = if self.narrow { (16.0, 12.0, 24.0) } else { (24.0, 16.0, 40.0) };
        let scrolled = |body: El| {
            let body = body.w_full().px(side).pt(top).pb(bottom);
            col().key("board-content").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body)
        };
        let blank = |said: El, more: Option<El>, button: Button| {
            let body = col().gap(12.0).items_start().child(said).children(more);
            scrolled(body.child(button.build(self.theme)))
        };
        let muted = |said: String| self.small(said).font(sizes::BODY).wrap();
        if self.app.state.desk.ui().notes.is_some() && notes::files(self.app).is_empty() && notes.selected.is_none() {
            let folder = self.folder();
            let hint = self.with_code(words.empty_hint, &(words.claude_line)(&folder)).color(c.text_muted);
            return blank(muted((words.empty)(&folder)), Some(hint), Button::new("board-first", words.add).icon(icons::plus()).on_press(start_naming));
        }
        if !self.is_shown() {
            return scrolled(col().child(muted(words.loading.to_owned())));
        }
        if notes.editing {
            let label = (words.edit_label)(notes.shown.as_deref().map(note_title).unwrap_or_default());
            let code = TextStyle::new(sizes::TEXT_SM, sizes::REGULAR).lh(sizes::TEXT_SM * 1.6).mono();
            let field = TextField::area(&notes.text, code).key("board-editor").label(label).return_inserts_newline(true).indent_with_tab(false);
            let field = field.on_edit(|app: &mut Snowkite| &mut app.board.notes.text).on_change(notes::typed).on_blur(notes::left_text).build();
            let field = field.color(c.text).no_focus_ring().w_full().min_h_frac(1.0).px(side).pt(top).pb(bottom);
            let scroll = col().key("board-writing").w_full().h_full().scroll(ScrollSpec::default()).child(field);
            let page = el().key("board-page").w_full().grow(1.0).min_h(0.0).mt(if notes.helping || notes.conflict.is_some() { 12.0 } else { 0.0 });
            let page = page.radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD).fill(c.field).border(1.0, c.line);
            return page.focus_within_ring(1.0, -1.0, c.accent.alpha(0.6)).child(scroll);
        }
        let source = without_title(&notes.text.text);
        if js::trim(&notes.text.text).is_empty() {
            return blank(muted(words.blank.to_owned()), None, Button::new("board-write", words.write).icon(icons::pencil()).on_press(notes::toggle_editing));
        }
        let found = marks(self.app, source, &notes.query.text);
        let first = !found.is_empty();
        let prose = col().w_full().max_w(MEASURE).selection_group(true).child(Prose::new(PROSE, source).note().marks(found).build(self.app));
        let page = scrolled(col().child(prose));
        // comes to the first place found, for each note and each search
        let shown = notes.shown.as_deref().unwrap_or_default();
        let mark = el().key(format!("found-in-{shown}-{}", if first { notes.query.text.as_str() } else { "" }));
        page.child(if first { mark.on_mount(|_: &mut Snowkite, tx: &mut Tx| tx.scroll_center_in("board-content", "found")) } else { mark })
    }
}

/// The places of a note that hold what is searched.
fn marks(app: &Snowkite, source: &str, query: &str) -> Vec<Mark> {
    if js::trim(query).is_empty() {
        return vec![];
    }
    let texts = texts(app, PROSE, source);
    let places = texts.iter().enumerate().flat_map(|(block, text)| notes::find_in_note(text, query).into_iter().map(move |range| (block, range)));
    places.enumerate().map(|(at, (block, range))| Mark { block, range, current: at == 0 }).collect()
}

/// A note without the title it starts with: the head says its name.
fn without_title(source: &str) -> &str {
    let start = source.trim_start_matches(['\n', '\r']);
    match start.strip_prefix("# ") {
        Some(rest) => rest.split_once('\n').map_or("", |(_, rest)| rest),
        None => source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_its_capitals_and_a_note_leaves_its_title_to_the_head() {
        assert_eq!(capitals("my note-book of l_eau"), "My Note-Book Of L_eau");
        assert_eq!(without_title("# Atlas\n\nThe plan"), "\nThe plan");
        assert_eq!(without_title("## Atlas\nThe plan"), "## Atlas\nThe plan");
        assert_eq!(without_title("# Atlas"), "");
    }
}
