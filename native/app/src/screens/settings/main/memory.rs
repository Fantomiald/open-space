//! Settings > Memory (`src/command/MemoryPanel.tsx`): the notes the agents of a project share, the latest first, each with
//! who wrote it. One opens in place, to be read, corrected or deleted.

use rune::time::LocalTime;
use rune::{Cursor, El, TextEdit, Tx, col, el, row, text};
use snowkite_core::help::format::{Locale, folder_name, home_relative};
use snowkite_core::protocol::{ClientMessage, MemoryNote, Preferences};
use snowkite_core::rules::search::matches_all;
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::list::labels::locale;
use snowkite_core::words::t;

use super::Page;
use super::look::{self, BLOCK_SIDE, HINT};
use crate::kit::frames::empty;
use crate::kit::{Button, Field, Opt, Tone, digits, icon_button, select};
use crate::screens::shared::media::Prose;
use crate::screens::shared::sure::{self, Ask};
use crate::screens::tools::runner_badge;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// How many are drawn before the others are asked for.
const SHOWN: usize = 40;
const PROJECT: &str = "memory-project";
const EDIT: &str = "memory-text";
const TITLE: rune::TextStyle = look::heavier(sizes::BODY, sizes::MEDIUM);

#[derive(Default)]
pub struct Memory {
    /// asked for on this connection
    asked: bool,
    query: TextEdit,
    all: bool,
    /// the note open, by its file, and whether it is being corrected
    open: Option<String>,
    editing: bool,
    typed: TextEdit,
}

#[cfg(test)]
impl Memory {
    pub fn clear_search(&mut self) {
        self.query.clear();
    }
}

fn ask(app: &Snowkite, message: &ClientMessage) -> bool {
    app.connected && serde_json::to_value(message).is_ok_and(|message| app.outbox.send(&message))
}

/// Asks for the notes while their section is shown, and again after a reconnection.
pub fn follow(app: &mut Snowkite) {
    let ui = app.state.desk.ui();
    let wanted = ui.settings_open && ui.settings_section == SettingsSection::Memory && app.connected;
    if wanted && !app.settings.memory.asked {
        ask(app, &ClientMessage::Memory { project: None });
    }
    if !wanted {
        (app.settings.memory.open, app.settings.memory.editing) = (None, false);
    }
    app.settings.memory.asked = wanted;
}

/// The list came again: the open note may have changed with it.
pub fn listed(app: &mut Snowkite) {
    if !app.settings.memory.editing {
        read(app);
    }
}

fn read(app: &Snowkite) {
    let project = app.state.accounts.memory().and_then(|memory| memory.project.clone());
    if let (Some(project), Some(name)) = (project, app.settings.memory.open.clone()) {
        ask(app, &ClientMessage::MemoryNote { project, name });
    }
}

fn toggle(app: &mut Snowkite, name: &str) {
    let memory = &mut app.settings.memory;
    memory.editing = false;
    memory.open = if memory.open.as_deref() == Some(name) { None } else { Some(name.to_owned()) };
    read(app);
}

/// "31/12", or "12/31" (`formatDay`).
fn day(at: f64) -> String {
    let LocalTime { month, day, .. } = LocalTime::at(at as i64);
    if locale() == Locale::En { format!("{month:02}/{day:02}") } else { format!("{day:02}/{month:02}") }
}

pub fn panel(page: &mut Page) -> El {
    let (app, theme) = (page.app, page.theme);
    let words = &t().settings.memory;
    let Some((memory, project)) = app.state.accounts.memory().and_then(|memory| Some((memory, memory.project.as_ref()?))) else {
        let nothing = look::rows([empty(icons::memory(), words.empty_title, Some(words.empty), theme).py(52.0)], theme);
        return look::group("notes", Some(words.title), nothing, theme);
    };
    let kept = &app.settings.memory;
    let query = kept.query.text.trim();
    let found: Vec<&MemoryNote> =
        memory.notes.iter().filter(|note| query.is_empty() || matches_all(&format!("{} {} {}", note.title, note.description, note.name), query)).collect();
    let shown = if kept.all || !query.is_empty() { found.len() } else { found.len().min(SHOWN) };

    let projects = memory.projects.iter().map(|each| Opt::new(each, folder_name(each)).detail(home_relative(each))).collect();
    let choose = select(PROJECT, words.project, projects, Some(project), page.is_open(PROJECT))
        .from_right()
        .on_open(|app: &mut Snowkite, open, _| app.settings.fields.open = open.then(|| PROJECT.to_owned()))
        .on_choose(|app: &mut Snowkite, project, _| {
            let memory = &mut app.settings.memory;
            (memory.open, memory.editing, memory.all) = (None, false, false);
            ask(app, &ClientMessage::Memory { project: Some(project.to_owned()) });
        })
        .build(theme, &mut page.layer);
    let search = Field::new("memory-search", words.search, &kept.query).placeholder(words.search).search().on_edit(|app: &mut Snowkite| &mut app.settings.memory.query);

    let list = if shown == 0 {
        row().w_full().py(24.0).justify_center().child(text(words.none).font(sizes::BODY).color(theme.colors.text_muted))
    } else {
        look::rows(found[..shown].iter().map(|note| line(app, project, note)), theme).role("list")
    };
    let more = (shown < found.len()).then(|| {
        let more = Button::new("memory-more", (words.more)((found.len() - shown) as f64)).on_press(|app: &mut Snowkite, _: &mut Tx| app.settings.memory.all = true);
        row().w_full().child(more.build(theme))
    });
    let body = col().w_full().gap(10.0).child(search.build(theme)).child(list).children(more);
    look::group_with(
        "notes",
        Some(words.title),
        look::Around { count: Some(memory.notes.len()), action: Some(el().w(160.0).child(choose)), ..look::Around::default() },
        body,
        theme,
    )
}

fn line(app: &Snowkite, project: &str, note: &MemoryNote) -> El {
    let theme = &app.look.theme;
    let (c, words) = (&theme.colors, &t().settings.memory);
    let key = format!("memory-{}", note.name);
    let open = app.settings.memory.open.as_deref() == Some(note.name.as_str());
    let who = if note.agent == "claude" { "Claude".to_owned() } else { agent_name(&note.agent, app.state.store.preferences().unwrap_or(&Preferences::default())) };
    let when = day(note.at);
    let hint = if open { (words.by)(&who, &when) } else { note.description.clone() };
    let title = text(note.title.clone()).font(TITLE).color(c.text);
    let hint = text(hint).font(HINT).color(c.text_muted);
    let said = if open { [title.wrap(), hint.wrap()] } else { [title.truncate(), hint.truncate()] };
    let mark = row().size(32.0, 32.0).center().child(runner_badge(&note.agent, 24.0, 12.0, theme));
    let name = note.name.clone();
    let press = row().w_full().min_h(56.0).px(BLOCK_SIDE).py(10.0).gap(12.0).items_center().child(mark).child(col().grow(1.0).min_w(0.0).gap(2.0).children(said).a11y_hidden());
    let press = if open { press } else { press.child(digits(text(when).font(HINT)).color(c.text_muted)).hover_fill(c.tint_1) };
    let press = press.key(key.clone()).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus);
    let press = rune_kit::headless::Button::new(press)
        .label(note.title.clone())
        .description(note.description.clone())
        .expanded(open)
        .on_press(move |app: &mut Snowkite, _: &mut Tx| toggle(app, &name))
        .build();
    let one = col().w_full().role("listitem");
    if !open {
        return one.child(press);
    }
    let text = app.state.accounts.memory_note().filter(|said| said.project == project && said.name == note.name).map(|said| said.text.as_str());
    let head = row().w_full().items_center().child(col().grow(1.0).min_w(0.0).child(press)).child(row().gap(4.0).pr(BLOCK_SIDE).children(tools(app, project, note, text)));
    let under = |inside: El| col().w_full().pl(BLOCK_SIDE + 44.0).pr(BLOCK_SIDE).pb(14.0).child(inside);
    let body = match text {
        Some(_) if app.settings.memory.editing => Some(under(editor(app, project, note))),
        Some(text) => Some(under(col().w_full().max_w(672.0).selection_group(true).child(Prose::new(&key, text).build(app)))),
        None => None,
    };
    one.child(head).children(body)
}

fn tools(app: &Snowkite, project: &str, note: &MemoryNote, text: Option<&str>) -> [El; 2] {
    let theme = &app.look.theme;
    let words = &t().settings.memory;
    let written = text.unwrap_or_default().to_owned();
    let edit =
        icon_button("memory-edit", words.edit, icons::pencil()).disabled(text.is_none()).pressed(app.settings.memory.editing).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            let memory = &mut app.settings.memory;
            memory.editing = !memory.editing;
            if memory.editing {
                memory.typed.replace_text(&written);
                tx.focus_when_shown(EDIT, false);
            }
        });
    let gone = ClientMessage::DeleteMemoryNote { project: project.to_owned(), name: note.name.clone() };
    let sure = Ask::new((t().common.sure.delete)(&note.title), t().common.sure.delete_yes).said(words.remove_ask);
    let bin = icon_button("memory-remove", words.remove, icons::remove()).tone(Tone::Danger);
    let bin = sure::button(
        bin,
        sure,
        move |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.send(&gone));
        },
        theme,
    );
    [edit.build(theme), bin]
}

fn save(app: &mut Snowkite, project: &str, name: &str, tx: &mut Tx) {
    let text = app.settings.memory.typed.text.trim().to_owned();
    if text.is_empty() {
        return;
    }
    if !app.connected {
        app.warn(t().common.notices.not_connected, tx);
        return;
    }
    app.settings.memory.editing = false;
    app.act(tx, |desk| desk.send(&ClientMessage::SaveMemoryNote { project: project.to_owned(), name: name.to_owned(), text }));
}

fn editor(app: &Snowkite, project: &str, note: &MemoryNote) -> El {
    let (theme, typed) = (&app.look.theme, &app.settings.memory.typed);
    let (project, name) = (project.to_owned(), note.name.clone());
    let done = move |app: &mut Snowkite, tx: &mut Tx| save(app, &project, &name, tx);
    let field = Field::new(EDIT, note.title.clone(), typed).rows(8, 20).on_edit(|app: &mut Snowkite| &mut app.settings.memory.typed).on_submit(done.clone());
    let cancel = Button::new("memory-cancel", t().common.sure.cancel).on_press(|app: &mut Snowkite, _: &mut Tx| app.settings.memory.editing = false);
    let save = Button::new("memory-save", t().settings.memory.save).tone(Tone::Primary).disabled(typed.text.trim().is_empty()).on_press(done);
    let actions = row().w_full().gap(8.0).child(el().grow(1.0)).child(cancel.build(theme)).child(save.build(theme));
    col().w_full().gap(8.0).child(field.build(theme)).child(actions)
}
