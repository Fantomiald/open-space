//! What choosing a result does.

use rune::Tx;
use snowkite_core::protocol::ClientMessage;
use snowkite_core::rules::folders::default_folder;
use snowkite_core::rules::js;
use snowkite_core::state::desk::{AddonsPage, NewSessionDraft, PanelView, ProjectSearch, SettingsSection, View};
use snowkite_core::state::list::search::Found;
use snowkite_core::state::list::settings_index::SettingsSection as Listed;
use snowkite_core::state::list::worktrees::shown_folder;
use snowkite_core::state::thread::commands::{native_view, own_command, typed_name};
use snowkite_core::state::workspace::mods::{mod_opening, opening_key};

use super::find::{MOD_ACTION, RAIL_ACTION, SNIPPET_ACTION, hidden_pages, selected, target, with};
use super::{close, write};
use crate::Snowkite;
use crate::screens::composer::r#box::{fill, run_own_command};
use crate::screens::rail::toggle_rail_page;

/// A result, with what choosing it needs and nothing of the state.
enum Pick {
    Session(String),
    Message(String),
    Setting(Listed, &'static str),
    Action(String),
    Pipeline { id: String, name: String, request: String },
    Command { name: String, takes: bool },
}

/// Chooses the result at `at` in the list. `keyed`: with Enter, which starts a pipeline only with Command.
pub fn pick(app: &mut Snowkite, at: usize, keyed: bool, tx: &mut Tx) {
    let found = with(app, |found| {
        let result = found.groups.iter().flat_map(|group| &group.results).nth(at)?;
        Some(match &result.found {
            Found::Session { session } => Pick::Session(session.id.clone()),
            Found::Message { session, .. } => Pick::Message(session.id.clone()),
            Found::Setting { entry } => Pick::Setting(entry.section, entry.row),
            Found::Action { action } => Pick::Action(action.id.clone()),
            Found::Pipeline { pipeline, request } => Pick::Pipeline { id: pipeline.id.clone(), name: pipeline.name.clone(), request: (*request).to_owned() },
            Found::Command { command } => Pick::Command { name: format!("/{}", typed_name(command)), takes: command.argument_hint.as_ref().is_some_and(|hint| !hint.is_empty()) },
        })
    });
    let typed = js::trim(&app.palette.query.text).to_owned();
    match found {
        None => {}
        Some(Pick::Session(id)) => {
            close(app, tx);
            app.show(&id, tx);
        }
        Some(Pick::Message(id)) => {
            close(app, tx);
            app.show(&id, tx);
            app.act(tx, |desk| desk.open_search(true, &typed));
        }
        Some(Pick::Setting(section, row)) => {
            let at = Listed::ALL.iter().position(|one| *one == section).unwrap_or_default();
            close(app, tx);
            app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::ALL[at]), Some(row)));
        }
        Some(Pick::Action(id)) => run_action(app, &id, tx),
        Some(Pick::Pipeline { .. }) if keyed => {}
        Some(Pick::Pipeline { id, name, request }) => {
            if request.is_empty() {
                write(app, &format!("{name} "), tx);
                return;
            }
            let (sent, effects) = app.state.launch_team(&id, &request, None);
            app.apply(effects, tx);
            // not sent, and said: the request stays typed
            if sent {
                close(app, tx);
            }
        }
        Some(Pick::Command { name, takes }) => {
            let argued = typed.contains(js::is_space);
            // a command that takes arguments waits for them in the field
            if takes && !argued {
                write(app, &format!("{name} "), tx);
            } else {
                let same = argued && typed.split(js::is_space).next() == Some(name.as_str());
                run_command(app, if same { &typed } else { &name }, tx);
            }
        }
    }
}

/// Sends a command where the palette says, or does it when it is one of Snowkite's own.
pub fn run_command(app: &mut Snowkite, text: &str, tx: &mut Tx) {
    let session = target(app).map(|session| (session.id.clone(), session.provider.clone()));
    let provider = session.as_ref().and_then(|(_, provider)| provider.as_deref());
    // never sent to a session, nor to a new one
    if own_command(text, provider).is_some() {
        close(app, tx);
        if !run_own_command(app, text, tx) {
            // it could not be done: it stays typed
            app.act(tx, |desk| desk.open_palette(Some(text)));
        }
        return;
    }
    let sent = match session {
        None => {
            app.act(tx, |desk| desk.open_new_session(Some(NewSessionDraft { command: Some(text.to_owned()), ..NewSessionDraft::default() })));
            true
        }
        Some((id, provider)) => match native_view(text, provider.as_deref()) {
            Some(view) => {
                app.act(tx, |desk| desk.show_panel(PanelView::Inspect(view)));
                true
            }
            None => app.act(tx, |desk| desk.send(&ClientMessage::Send { session_id: id, text: text.to_owned(), images: None, files: None })),
        },
    };
    if sent {
        close(app, tx);
    }
}

/// Puts a saved prompt in the box of the open session, else in a new session's: the user reads it again and sends it
/// (`src/command/writeSnippet.ts`).
pub fn write_snippet(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let kept = app.state.store.preferences().and_then(|preferences| preferences.snippets.as_deref()).unwrap_or_default();
    let Some(text) = kept.iter().find(|snippet| snippet.id == id).map(|snippet| snippet.text.clone()).filter(|text| !text.is_empty()) else { return };
    match selected(app).map(|session| session.id.clone()) {
        Some(open) => {
            app.show(&open, tx);
            fill(app, &open, &text, tx);
        }
        None => app.act(tx, |desk| desk.open_new_session(Some(NewSessionDraft { command: Some(text), ..NewSessionDraft::default() }))),
    }
}

pub fn run_action(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    close(app, tx);
    if let Some(id) = id.strip_prefix(MOD_ACTION) {
        let how = mod_opening(app.state.desk.kept(&opening_key(id)).and_then(|kept| kept.as_str()));
        let width = app.palette.width.get();
        app.act(tx, |desk| desk.open_mod_as(id, how, width));
        return;
    }
    if let Some(id) = id.strip_prefix(SNIPPET_ACTION) {
        write_snippet(app, id, tx);
        return;
    }
    if let Some(id) = id.strip_prefix(RAIL_ACTION) {
        if let Some(back) = hidden_pages(app).into_iter().find(|each| each.page.as_str() == id) {
            toggle_rail_page(app, &back.page, tx);
        }
        return;
    }
    match id {
        "terminal" => {
            let id = app.state.opened().map(str::to_owned);
            let (_, effects) = app.state.edit(|state, effects| state.workspace.tabs.open_terminal(id.as_deref(), id.as_deref(), &state.store, effects));
            app.apply(effects, tx);
        }
        // the project of the open session, else of the default folder
        "branches" => {
            let (folder, machine) = match selected(app) {
                Some(session) => (shown_folder(session).to_owned(), session.machine.clone()),
                None => {
                    let store = &app.state.store;
                    let chosen = store.preferences().and_then(|preferences| preferences.default_folder.as_deref()).unwrap_or_default();
                    (default_folder(&store.home(None).roots, chosen).to_owned(), None)
                }
            };
            app.act(tx, |desk| desk.open_branches(Some(&folder), machine.as_deref()));
        }
        _ => app.act(tx, |desk| match id {
            "newSession" => desk.open_new_session(Some(NewSessionDraft::default())),
            "openFile" => desk.open_project_search(Some(ProjectSearch::Files)),
            "searchFiles" => desk.open_project_search(Some(ProjectSearch::Text)),
            "tools" => desk.open_addons(Some(AddonsPage::Tools)),
            "mods" => desk.open_addons(Some(AddonsPage::Mods)),
            "pipelines" => desk.open_teams(true, None),
            "dashboards" => desk.set_view(View::Dashboards),
            "usage" => desk.open_settings(true, Some(SettingsSection::Usage), None),
            "rewind" => desk.open_settings(true, Some(SettingsSection::Usage), Some("rewind")),
            "settings" => desk.open_settings(true, None, None),
            "board" => desk.open_board(true),
            "tidyWindows" => desk.tidy_windows(),
            "recap" => desk.open_recap(true),
            "automata" => desk.open_automata(true, None, None, false),
            "newAutomaton" => desk.open_automata(true, None, None, true),
            "shortcuts" => desk.open_settings(true, Some(SettingsSection::Shortcuts), None),
            "sound" => desk.toggle_sound(),
            "notifications" => desk.toggle_notifications(),
            _ => {}
        }),
    }
}
