//! What the palette finds: everything it can search, given to `snowkite_core::state::list::search`.

use snowkite_core::help::media::is_small;
use snowkite_core::protocol::{Session, SlashCommand, Team};
use snowkite_core::rules::js;
use snowkite_core::rules::search::fold_query;
use snowkite_core::rules::shortcuts::ShortcutAction;
use snowkite_core::state::list::search::{Action, Filter, Group, Pipeline, SearchInput, filter_count, is_command_query, search_results};
use snowkite_core::state::list::settings_index::setting_entries;
use snowkite_core::state::store::Store;
use snowkite_core::state::thread::commands::{find_commands, with_own_commands};
use snowkite_core::state::thread::snippets::usable_snippets;
use snowkite_core::words::t;

use super::keys::keys_of;
use crate::Snowkite;
use crate::screens::rail::{Page, dashboards_shown, rail_pages};
use crate::screens::shared::marks::{can, can_set, is_limited};

/// The id of the action that opens a mod: this, then the mod's id.
pub const MOD_ACTION: &str = "mod:";
/// The id of the action that puts a hidden page back in the rail: this, then the page.
pub const RAIL_ACTION: &str = "rail:";
/// The id of the action that writes a saved prompt: this, then the prompt's id.
pub const SNIPPET_ACTION: &str = "snippet:";

/// The pages that can be put back in the rail. A small window shows them all.
pub fn hidden_pages(app: &Snowkite) -> Vec<Page> {
    let store = &app.state.store;
    if is_small(app.palette.width.get() as f32) || !can_set(store, "railHidden") {
        return vec![];
    }
    let hidden = store.preferences().and_then(|preferences| preferences.rail_hidden.as_deref()).unwrap_or_default();
    rail_pages(app).into_iter().filter(|each| hidden.contains(&each.page)).collect()
}

/// Everything the palette can do on its own, in the order shown when nothing is typed.
const ACTIONS: [&str; 20] = [
    "newSession",
    "openFile",
    "searchFiles",
    "tools",
    "mods",
    "pipelines",
    "dashboards",
    "usage",
    "rewind",
    "settings",
    "board",
    "tidyWindows",
    "recap",
    "automata",
    "newAutomaton",
    "shortcuts",
    "terminal",
    "branches",
    "sound",
    "notifications",
];

/// What an action sends, for those a linked device may lack: the others only open a view of this window.
fn allowed(store: &Store, id: &str) -> bool {
    match id {
        "newSession" => can(store, "create", None),
        "usage" | "rewind" => can(store, "costs", None),
        "board" => can(store, "notes", None),
        "automata" => can(store, "saveTrigger", None) || can(store, "runTrigger", None),
        "newAutomaton" => can(store, "saveTrigger", None),
        "terminal" => can(store, "openTerminal", None),
        "openFile" | "searchFiles" => can(store, "searchText", None),
        "tools" => can(store, "tools", None),
        "dashboards" => dashboards_shown(store),
        "branches" => can(store, "branches", None),
        "notifications" => can_set(store, "notifications"),
        "shortcuts" => !is_limited(store),
        "mods" => !is_limited(store) || !store.mods().is_empty(),
        _ => true,
    }
}

fn actions(app: &Snowkite) -> Vec<Action> {
    let (store, words) = (&app.state.store, &t().search);
    let notifications = store.preferences().and_then(|preferences| preferences.notifications).unwrap_or(true);
    let own = ACTIONS.into_iter().filter(|id| allowed(store, id) && (selected(app).is_some() || !matches!(*id, "openFile" | "searchFiles"))).map(|id| {
        let (label, more) = match id {
            "sound" => (if app.state.desk.ui().muted { "soundOn" } else { "soundOff" }, "soundOn"),
            "notifications" => (if notifications { "notificationsOff" } else { "notificationsOn" }, "notificationsOn"),
            _ => (id, id),
        };
        let said = |words: Option<&str>| words.unwrap_or_default().to_owned();
        Action { id: id.to_owned(), label: said(words.actions.get(label)), words: said(words.action_words.get(more)) }
    });
    let mods = store.mods().iter().map(|each| Action { id: format!("{MOD_ACTION}{}", each.id), label: each.name.clone(), words: format!("mod {}", each.description) });
    let back = |each: Page| Action { id: format!("{RAIL_ACTION}{}", each.page.as_str()), label: (words.show_in_rail)(each.label), words: words.show_in_rail_words.to_owned() };
    let kept = store.preferences().and_then(|preferences| preferences.snippets.as_deref()).unwrap_or_default();
    let saved = usable_snippets(kept).into_iter().map(|each| Action {
        id: format!("{SNIPPET_ACTION}{}", each.id),
        label: each.name.clone(),
        words: format!("{} {}", t().settings.prefs.sections.snippets, each.text),
    });
    own.chain(hidden_pages(app).into_iter().map(back)).chain(saved).chain(mods).collect()
}

/// The session that has the keyboard, which the commands go to unless a new one is chosen.
pub fn selected(app: &Snowkite) -> Option<&Session> {
    let id = app.state.opened()?;
    app.state.sessions().iter().find(|session| session.id == id)
}

pub fn target(app: &Snowkite) -> Option<&Session> {
    selected(app).filter(|_| !app.palette.for_new)
}

fn commands(app: &Snowkite) -> Vec<SlashCommand> {
    let session = target(app);
    let theirs = app.state.store.commands_in(session.map(|session| session.cwd.as_str()), session.and_then(|session| session.machine.as_deref()));
    let keys = keys_of(app, ShortcutAction::Search);
    with_own_commands(theirs, session.is_some(), &keys, session.and_then(|session| session.provider.as_deref()))
}

/// What the server searches in the threads for the query: nothing for a command, nor under two letters.
pub fn thread_query(query: &str) -> &str {
    let typed = js::trim(query);
    if is_command_query(query) || js::len(&fold_query(typed)) < 2 { "" } else { typed }
}

/// The threads are still being searched for what is typed.
pub fn searching(app: &Snowkite) -> bool {
    let wanted = thread_query(&app.palette.query.text);
    !wanted.is_empty() && app.state.desk.ui().search_results.as_ref().is_none_or(|results| results.query != wanted)
}

pub struct Findings<'a> {
    pub groups: Vec<Group<'a>>,
    /// how many results each chip has
    pub counts: [usize; Filter::ALL.len()],
}

impl Findings<'_> {
    pub fn len(&self) -> usize {
        self.groups.iter().map(|group| group.results.len()).sum()
    }

    /// The chips to choose from: those with something, and the one chosen.
    pub fn chips(&self, chosen: Option<Filter>) -> Vec<(Filter, usize)> {
        Filter::ALL.into_iter().zip(self.counts).filter(|(filter, count)| *filter == Filter::All || *count > 0 || Some(*filter) == chosen).collect()
    }
}

/// Searches everything for what is typed, and gives what was found to `read`.
pub fn with<R>(app: &Snowkite, read: impl FnOnce(&Findings) -> R) -> R {
    let (store, query, filter) = (&app.state.store, app.palette.query.text.as_str(), app.palette.filter);
    let (commands, actions) = (commands(app), actions(app));
    let settings = setting_entries(store.scope(), cfg!(target_os = "macos"), cfg!(windows));
    let pipeline = |team: &Team| Pipeline { id: team.id.clone(), name: team.input.name.clone(), agents: team.input.members.len() };
    let launch = can(store, "launchTeam", None);
    let pipelines: Vec<Pipeline> = app.state.teams.pipelines().teams.iter().filter(|_| launch).map(pipeline).collect();
    let wanted = thread_query(query);
    let hits = app.state.desk.ui().search_results.as_ref().filter(|results| !wanted.is_empty() && results.query == wanted).map_or(&[][..], |results| &results.hits);
    let find = |filter| {
        search_results(&SearchInput {
            query,
            filter,
            sessions: store.sessions(),
            hits,
            commands: &|word| find_commands(&commands, word),
            actions: &actions,
            settings: &settings,
            pipelines: &pipelines,
            machine_name: &|id| store.machine(id).map(|machine| machine.listed.name.as_str()),
        })
    };
    if js::trim(query).is_empty() || is_command_query(query) {
        return read(&Findings { groups: find(filter), counts: [0; Filter::ALL.len()] });
    }
    // searched once for every kind: the chips count them all
    let mut groups = find(Filter::All);
    let mut counts = Filter::ALL.map(|kind| filter_count(&groups, kind));
    for (kind, count) in Filter::ALL.into_iter().zip(&mut counts) {
        if kind == Filter::Pipeline {
            *count = pipelines.len().min(8);
        }
    }
    match filter {
        Filter::All => {}
        Filter::Pipeline => groups = find(filter),
        _ => groups.retain(|group| filter_count(std::slice::from_ref(group), filter) > 0),
    }
    read(&Findings { groups, counts })
}
