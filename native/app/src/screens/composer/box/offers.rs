//! What the field offers as it is typed in (`src/command/CommandField.tsx`): the saved prompts and the commands after a
//! "/", and after an "@" the sessions, the tools (`useNamedTools.ts`), then the files and folders of the session
//! (`usePathMentions.ts`).

use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use rune::{Align, Cursor, Cx, El, ScrollSpec, Shadow, Side, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format::folder_name;
use snowkite_core::help::platform::{modifier, option};
use snowkite_core::protocol::{ClientMessage, SlashCommand, Snippet, ToolKind, ToolStatus};
use snowkite_core::rules::file_mentions::{find_path_mentions, folder_of_path, path_mention, rank_paths};
use snowkite_core::rules::js;
use snowkite_core::rules::mentions::{Named, Names, mention_at, mention_names};
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::rules::search::{fold, fold_query};
use snowkite_core::rules::shortcuts::{KeyNames, combo_keys, resolve_shortcuts};
use snowkite_core::rules::tools::{TOOLS, agent_runner, connection_for, named_tools, servers_of, tools_not_sessions};
use snowkite_core::state::list::machines::on_computer;
use snowkite_core::state::store::Connection;
use snowkite_core::state::store::drafts::LAUNCHER_DRAFT;
use snowkite_core::state::teams::agents::agent_name;
use snowkite_core::state::thread::commands::{command_at, command_suggestions, session_commands, typed_name, with_own_commands};
use snowkite_core::state::thread::path_mentions::{PathScope, scope_key};
use snowkite_core::state::thread::snippets::{first_line, snippets_for};
use snowkite_core::state::tools::in_language;
use snowkite_core::words::t;

use super::{edit_of, field, keep, run_of, send, session};
use crate::icons::tools;
use crate::screens::new_session;
use crate::screens::pipelines::room;
use crate::screens::shared::marks::{can, session_pin};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const MOST: usize = 8;
/// How many sessions, then tools, an "@" alone shows before the others.
const AT_FIRST: (usize, usize) = (3, 3);
/// How long the field waits after a key before it asks for paths: one question for a word typed quickly.
const ASK_DELAY: f64 = 0.12;

#[derive(Default)]
pub(super) struct State {
    active: usize,
    /// closed with Escape, until something is typed
    dismissed: bool,
    /// the path being typed, when it is to be asked, and whether it was
    path: Option<(String, f64, bool)>,
}

/// Someone "@" can name.
struct Person {
    name: String,
    title: Option<String>,
    tags: Vec<String>,
    /// the title, the name and the tags to compare with what is typed
    folded: (Option<String>, String, Vec<String>),
    detail: String,
    /// the session whose state it shows
    session: String,
}

/// A tool "@" can name.
struct Tool {
    name: String,
    folded: String,
    detail: String,
    logo: String,
}

/// All that "@" can name but the files.
pub(super) struct People {
    all: Vec<Person>,
    tools: Vec<Tool>,
    names: Vec<String>,
    index: Names,
}

impl People {
    /// The name of a session hides the tool that has the same.
    fn new(all: Vec<Person>, tools: impl FnOnce(&[Person]) -> Vec<Tool>) -> Self {
        let tools = tools(&all);
        let mut names = mention_names(all.iter().map(|person| Named { name: &person.name, title: person.title.as_deref(), tags: &person.tags }));
        names.extend(tools.iter().map(|tool| tool.name.clone()));
        Self { index: Names::new(&names), names, all, tools }
    }
}

/// Who answers in the box of `id`: the account and the agent, whose tools it is offered.
#[derive(Default)]
struct Runner {
    account: String,
    /// none: Claude
    agent: Option<String>,
}

fn runner(app: &Snowkite, id: &str) -> Runner {
    if id == LAUNCHER_DRAFT {
        let (_, _, provider) = new_session::offering(app);
        return Runner { account: new_session::account(app), agent: Some(provider).filter(|provider| provider != "claude") };
    }
    let run = run_of(app, id);
    let speaks = run.map_or(Some(id), |run| run.lead_session_id.as_deref()).and_then(|id| session(app, id));
    speaks.map(|session| Runner { account: session.account.clone().unwrap_or_default(), agent: session.provider.clone() }).unwrap_or_default()
}

/// The tools a session of this computer can be told of, but those `people` have the name of.
fn tools_of(app: &Snowkite, runner: &Runner, people: &[Person]) -> Vec<Tool> {
    let preferences = app.state.store.preferences();
    let (uses, hidden) = (preferences.and_then(|all| all.tool_uses.as_ref()), preferences.and_then(|all| all.hidden_servers.as_ref()));
    let github = preferences.and_then(|all| all.forges.as_ref()).and_then(|forges| forges.get("github")) == Some(&true);
    let state = app.state.tools.state();
    let who = runner.agent.as_deref().map_or_else(|| runner.account.clone(), agent_runner);
    let served = state.map(|state| servers_of(state, &who, runner.agent.is_none(), uses, hidden)).unwrap_or_default();
    let none = BTreeMap::new();
    let chosen = preferences.and_then(|all| all.tool_logos.as_ref()).unwrap_or(&none);
    let words = &t().addons.tools;
    let named = tools_not_sessions(&named_tools(&served, github), people.iter().map(|person| (person.name.as_str(), person.title.as_deref())));
    let shown = named.into_iter().map(|named| {
        let is = |name: &str| Some(name) == named.server.as_deref();
        let connected = state.and_then(|state| state.connected.iter().find(|one| is(&one.name)));
        let server = state.filter(|_| connected.is_none()).and_then(|state| state.servers.iter().find(|one| is(&one.name)));
        let status = match connected {
            Some(tool) => connection_for(tool, uses, &who).map(|one| &one.status),
            None => server.and_then(|server| server.accounts.get(&runner.account)).and_then(|one| one.status.as_ref()),
        };
        let tool = TOOLS.iter().find(|tool| Some(tool.id) == named.tool.as_deref());
        let line = tool.map(|tool| in_language(tool.mentions.iter().find(|mention| mention.name == named.name).map_or(&tool.line, |mention| &mention.line)));
        let line = line.unwrap_or(if server.is_some_and(|server| server.kind == ToolKind::Local) { words.own_local } else { words.own_remote });
        let logo = tools::logo_of(named.server.as_deref().unwrap_or(&named.name), named.tool.as_deref(), named.logo.as_deref(), chosen).unwrap_or("server");
        Tool {
            folded: fold_query(&named.name),
            detail: if status == Some(&ToolStatus::SignedOut) { format!("{line} · {}", words.states.signed_out) } else { line.to_owned() },
            logo: logo.to_owned(),
            name: named.name,
        }
    });
    shown.collect()
}

/// Asks which tools there are, once for a connection, until the server told them: when a box or the launcher is there.
pub(super) fn ask_tools(app: &mut Snowkite, tx: &mut Tx) {
    let live = app.state.store.connection() == Connection::Live;
    let asks = live && !app.state.desk.ui().sessions_covered() && app.state.tools.state().is_none() && can(&app.state.store, "tools", None);
    let asked = app.message_box.tools_asked;
    app.message_box.tools_asked = live && (asks || asked);
    if asks && !asked {
        app.act(tx, |desk| desk.send(&ClientMessage::Tools { again: false, list: true }));
    }
}

fn person(name: &str, title: Option<&str>, tags: &[String], detail: String, session: &str) -> Person {
    let title = title.filter(|title| !title.is_empty());
    Person {
        name: name.to_owned(),
        title: title.map(str::to_owned),
        tags: tags.to_vec(),
        folded: (title.map(fold_query), fold_query(name), tags.iter().map(|tag| fold_query(tag)).collect()),
        detail,
        session: session.to_owned(),
    }
}

/// What the field of `id` is offered: the commands and files of where it writes to.
struct Field {
    machine: Option<String>,
    cwd: String,
    provider: Option<String>,
    /// the commands of the agent a session runs on
    theirs: Vec<SlashCommand>,
    /// a session's box: Snowkite's own commands too
    own: bool,
    paths: Option<PathScope>,
}

fn field_of(app: &Snowkite, id: &str) -> Option<Field> {
    if id == LAUNCHER_DRAFT {
        let (cwd, machine, provider) = new_session::offering(app);
        let paths = (!cwd.is_empty()).then(|| PathScope::Folder { cwd: cwd.clone(), machine: machine.clone() });
        return Some(Field { machine, cwd, provider: Some(provider), theirs: vec![], own: false, paths });
    }
    if let Some(session) = session(app, id) {
        let provider = session.provider.clone();
        let theirs = provider.as_ref().and(session.commands.clone()).unwrap_or_default();
        let paths = Some(PathScope::Session(session.id.clone()));
        return Some(Field { machine: session.machine.clone(), cwd: session.cwd.clone(), provider, theirs, own: true, paths });
    }
    let run = run_of(app, id)?;
    let cwd = run.crew.as_ref().map(|crew| crew.cwd.clone()).unwrap_or_default();
    let lead = run.lead_session_id.as_deref().and_then(|lead| session(app, lead));
    let provider = lead.and_then(|lead| lead.provider.clone());
    let theirs = provider.as_ref().and(lead.and_then(|lead| lead.commands.clone())).unwrap_or_default();
    let paths = run.lead_session_id.clone().map(PathScope::Session);
    Some(Field { machine: None, cwd, provider, theirs, own: false, paths })
}

/// The pipelines at work and the sessions of the same computer, but this one; in a group's box, its agents. With them the
/// tools, but on a machine: this computer does not know its own.
fn people(app: &Snowkite, id: &str) -> Rc<People> {
    let here = session(app, id);
    let machine = match id {
        LAUNCHER_DRAFT => new_session::computer(app),
        _ => here.and_then(|session| session.machine.clone()),
    };
    let machine = machine.as_deref();
    let runner = runner(app, id);
    // the launcher's computer is picked there, and what it runs on: each has its own
    let key = format!("{id}@{}@{}@{}", machine.unwrap_or_default(), runner.account, runner.agent.as_deref().unwrap_or_default());
    if let Some(people) = app.message_box.people.borrow().get(&key) {
        return people.clone();
    }
    let tools = |people: &[Person]| if machine.is_none() { tools_of(app, &runner, people) } else { vec![] };
    if let Some(run) = run_of(app, id) {
        let members = room::mentionable(app, &run.id).into_iter();
        let people = Rc::new(People::new(members.map(|(name, job, session)| person(&name, Some(&name), &[], job, &session)).collect(), tools));
        app.message_box.people.borrow_mut().insert(key, people.clone());
        return people;
    }
    let words = &t().composer.composer;
    let own = here.and_then(|session| session.team.as_ref()).map(|team| team.run_id.as_str());
    // a machine knows none of this computer's pipelines
    let runs = app.state.teams.pipelines().runs.iter().filter(|run| machine.is_none() && run.ended != Some(true) && Some(run.id.as_str()) != own);
    let mut all: Vec<Person> = runs
        .filter_map(|run| {
            let lead = session(app, run.lead_session_id.as_deref()?)?;
            let tags = run.tags.as_deref().unwrap_or_default();
            Some(person(&run.team_name, Some(&run.team_name), tags, (words.pipeline)(&lead.name), &lead.id))
        })
        .collect();
    all.extend(on_computer(app.state.sessions(), machine).into_iter().filter(|other| other.id != id).map(|other| {
        let folder = folder_name(&other.cwd);
        let detail: Vec<&str> = [folder, if other.resting { words.resting } else { "" }].into_iter().filter(|word| !word.is_empty()).collect();
        person(&other.name, other.title.as_deref(), other.tags.as_deref().unwrap_or_default(), detail.join(" · "), &other.id)
    }));
    let people = Rc::new(People::new(all, tools));
    app.message_box.people.borrow_mut().insert(key, people.clone());
    people
}

/// Something named in the text, its place in bytes.
pub(super) struct Mark {
    pub range: Range<usize>,
    /// of a tool or a file; none for a session
    pub logo: Option<String>,
}

/// The sessions, the tools and the files named in the text, in the order they are written.
pub(super) fn marks(app: &Snowkite, id: &str, words: &str) -> Vec<Mark> {
    if !words.contains('@') || field_of(app, id).is_none() {
        return vec![];
    }
    let bytes = |start, end| js::byte_at(words, start)..js::byte_at(words, end);
    let people = people(app, id);
    let named = people.index.find(words).into_iter().map(|mention| {
        let name = mention.name.to_lowercase();
        let tool = people.tools.iter().find(|tool| tool.name.to_lowercase() == name);
        Mark { range: bytes(mention.start, mention.end), logo: tool.map(|tool| tool.logo.clone()) }
    });
    let mut marks: Vec<Mark> = named.collect();
    for path in find_path_mentions(words) {
        let range = bytes(path.start, path.end);
        // a name wins over a path that starts with it
        if !marks.iter().any(|mark| mark.range.start < range.end && range.start < mark.range.end) {
            marks.push(Mark { range, logo: Some(if path.folder { "folder" } else { "file" }.to_owned()) });
        }
    }
    marks.sort_by_key(|mark| mark.range.start);
    marks
}

/// A line of the list. `insert` replaces what is typed, the caret going `caret` units into it; typed as `whole`, Enter sends.
struct Line {
    label: String,
    aside: Option<String>,
    hint: Option<String>,
    description: Option<String>,
    insert: String,
    caret: usize,
    whole: String,
    picture: Picture,
}

enum Picture {
    None,
    Session(String),
    Tool(String),
    File,
    Folder,
    /// a saved prompt
    Saved,
}

/// What is being typed, in UTF-16 units, and what it may become.
struct Offer {
    start: usize,
    end: usize,
    typed: String,
    lines: Vec<Line>,
}

struct Typing {
    start: usize,
    end: usize,
    typed: String,
}

fn typing(app: &Snowkite, id: &str) -> Option<Typing> {
    let edit = edit_of(app, id)?;
    let dismissed = app.message_box.drafts.get(id).is_some_and(|draft| draft.offers.dismissed);
    let shell = session(app, id).is_some_and(|session| send::shell(app, session, &edit.text).is_some());
    if dismissed || !edit.focused || edit.is_composing() || !edit.text.contains(['/', '@']) || shell {
        return None;
    }
    let caret = js::len(&edit.text[..edit.range().0]);
    let mention = edit.text.contains('@').then(|| mention_at(&edit.text, caret, &people(app, id).names)).flatten();
    match mention {
        Some(at) => Some(Typing { start: at.start, end: at.end, typed: format!("@{}", at.typed) }),
        None => command_at(&edit.text, caret).map(|(start, typed)| Typing { start, end: start + js::len(typed), typed: typed.to_owned() }),
    }
}

/// The path typed after an "@", its quote left out.
fn path_typed(typed: &str) -> Option<&str> {
    let path = typed.strip_prefix('@')?;
    path.strip_prefix('"').or_else(|| (!path.contains(js::is_space)).then_some(path))
}

fn offer(app: &Snowkite, id: &str) -> Option<Offer> {
    let field = field_of(app, id)?;
    let Typing { start, end, typed } = typing(app, id)?;
    let lines = if let Some(name) = typed.strip_prefix('@') {
        let mut lines = if name.starts_with('"') { vec![] } else { named(&people(app, id), name) };
        lines.truncate(MOST);
        if let Some(path) = path_typed(&typed) {
            lines.extend(paths(app, &field, path, MOST - lines.len()));
        }
        lines
    } else {
        let mut lines = saved(app, id, start, &typed);
        lines.extend(commands(app, &field, &typed, MOST - lines.len()));
        lines
    };
    (!lines.is_empty()).then_some(Offer { start, end, typed, lines })
}

/// Those whose name or a tag starts with what is typed, then those that hold it, each time the sessions then the tools;
/// after an "@" alone a few of both, then the others. The one that fits is written.
fn named(people: &People, typed: &str) -> Vec<Line> {
    let word = fold(typed).folded;
    let written = |person: &Person, fits: &dyn Fn(&str) -> bool| {
        let (title, name, tags) = &person.folded;
        let title = title.as_deref().filter(|title| fits(title)).and(person.title.as_ref());
        title.or_else(|| fits(name).then_some(&person.name)).or_else(|| tags.iter().position(|tag| fits(tag)).map(|at| &person.tags[at])).cloned()
    };
    let line = |person: &Person, written: String| Line {
        label: format!("@{}", person.title.as_ref().unwrap_or(&person.name)),
        aside: (!person.tags.is_empty()).then(|| person.tags.join(", ")),
        hint: None,
        description: Some(person.detail.clone()).filter(|detail| !detail.is_empty()),
        caret: js::len(&written) + 2,
        insert: format!("@{written} "),
        whole: format!("@{written}"),
        picture: Picture::Session(person.session.clone()),
    };
    let (mut starting, mut holding) = (vec![], vec![]);
    for person in &people.all {
        if let Some(written) = written(person, &|name| name.starts_with(&word)) {
            starting.push(line(person, written));
        } else if holding.len() < MOST
            && let Some(written) = written(person, &|name| name.contains(&word))
        {
            holding.push(line(person, written));
        }
        if starting.len() == MOST {
            break;
        }
    }
    let tool = |tool: &Tool| Line {
        label: format!("@{}", tool.name),
        aside: None,
        hint: None,
        description: Some(tool.detail.clone()),
        caret: js::len(&tool.name) + 2,
        insert: format!("@{} ", tool.name),
        whole: format!("@{}", tool.name),
        picture: Picture::Tool(tool.logo.clone()),
    };
    let tools = |fits: &dyn Fn(usize) -> bool| people.tools.iter().filter(|tool| tool.folded.find(&word).is_some_and(fits)).map(tool).collect::<Vec<_>>();
    let mut first_tools = tools(&|at| at == 0);
    if word.is_empty() {
        let others = starting.split_off(starting.len().min(AT_FIRST.0));
        let other_tools = first_tools.split_off(first_tools.len().min(AT_FIRST.1));
        return starting.into_iter().chain(first_tools).chain(others).chain(other_tools).collect();
    }
    starting.into_iter().chain(first_tools).chain(holding).chain(tools(&|at| at > 0)).collect()
}

fn paths(app: &Snowkite, field: &Field, typed: &str, room: usize) -> Vec<Line> {
    let Some(scope) = &field.paths else { return vec![] };
    // ranked again for what is typed now, while the server is asked
    let Some(latest) = app.state.thread.paths().latest().filter(|latest| latest.scope == scope_key(scope)) else { return vec![] };
    let found = rank_paths(&latest.paths, typed, room).into_iter();
    found
        .map(|entry| {
            let name = entry.path.rsplit('/').next().unwrap_or(&entry.path);
            let folder = folder_of_path(&entry.path);
            let mention = path_mention(entry);
            Line {
                label: if entry.folder { format!("{name}/") } else { name.to_owned() },
                aside: None,
                hint: None,
                description: Some(if folder.is_empty() { folder_name(&field.cwd) } else { folder }.to_owned()),
                insert: mention.insert,
                caret: mention.caret,
                whole: mention.whole,
                picture: if entry.folder { Picture::Folder } else { Picture::File },
            }
        })
        .collect()
}

fn search_keys(app: &Snowkite) -> String {
    let mac = cfg!(target_os = "macos");
    let own = app.state.store.preferences().and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default();
    let names = KeyNames { r#mod: modifier(mac).into(), alt: option(mac).into(), shift: "⇧".into(), mac };
    resolve_shortcuts(&own).get("search").map(|combo| combo_keys(combo, &names).join(if mac { "" } else { "+" })).unwrap_or_default()
}

/// The saved prompts, a terminal command only in the box of a session that runs one.
fn saved(app: &Snowkite, id: &str, start: usize, typed: &str) -> Vec<Line> {
    let kept = app.state.store.preferences().and_then(|preferences| preferences.snippets.as_deref()).unwrap_or_default();
    let shell = session(app, id).is_some_and(|session| can(&app.state.store, "shell", session.machine.as_deref()));
    let line = |snippet: &Snippet| Line {
        label: snippet.name.clone(),
        aside: None,
        hint: None,
        description: Some(first_line(snippet)).filter(|line| !line.is_empty()),
        insert: snippet.text.clone(),
        caret: js::len(&snippet.text),
        whole: String::new(),
        picture: Picture::Saved,
    };
    snippets_for(kept, typed, start == 0, shell).into_iter().map(line).collect()
}

fn commands(app: &Snowkite, field: &Field, typed: &str, room: usize) -> Vec<Line> {
    let (machine, provider) = (field.machine.as_deref(), field.provider.as_deref());
    let theirs: &[SlashCommand] = &field.theirs;
    // the launcher's are those of the computer, not of a folder
    let folder = Some(field.cwd.as_str()).filter(|cwd| !cwd.is_empty());
    let found = app.state.store.commands_in(folder, machine);
    let base = match field.own {
        true => with_own_commands(found, true, &search_keys(app), provider),
        false if provider_can(provider, Capability::SlashCommands) => found.to_vec(),
        false => vec![],
    };
    let words = &t().composer.composer;
    let agent = provider.filter(|provider| *provider != "claude").map(|provider| agent_name(provider, app.state.store.home(machine).preferences.as_deref()));
    let found = command_suggestions(&session_commands(&base, theirs), typed);
    found
        .into_iter()
        .take(room)
        .map(|command| {
            let whole = format!("/{}", typed_name(&command));
            let own = agent.as_deref().filter(|_| theirs.iter().any(|each| each.name == command.name));
            Line {
                aside: own.map(|agent| if command.name.starts_with('$') { (words.agent_skill)(agent) } else { (words.agent_command)(agent) }),
                label: whole.clone(),
                hint: command.argument_hint,
                description: command.description,
                caret: js::len(&whole) + 1,
                insert: format!("{whole} "),
                whole,
                picture: Picture::None,
            }
        })
        .collect()
}

/// Something was typed: the list is offered again, from its first line.
pub fn typed(app: &mut Snowkite, id: &str) {
    let state = &mut app.message_box.draft(id).offers;
    (state.active, state.dismissed) = (0, false);
}

/// Puts a line in place of what is typed, and the caret after it.
fn complete(app: &mut Snowkite, id: &str, at: usize, tx: &mut Tx) {
    let Some(Offer { start, end, lines, .. }) = offer(app, id) else { return };
    let Some(line) = lines.get(at) else { return };
    let edit = match id {
        LAUNCHER_DRAFT => new_session::field_mut(app),
        _ => &mut app.message_box.draft(id).edit,
    };
    let (from, mut to) = (js::byte_at(&edit.text, start), js::byte_at(&edit.text, end));
    // the space it brings, or a prompt, takes the place of the one already there
    if (line.insert.ends_with(' ') || matches!(line.picture, Picture::Saved)) && edit.text[to..].starts_with(' ') {
        to += 1;
    }
    edit.set_selection(from, to);
    edit.insert(&line.insert);
    let caret = js::byte_at(&edit.text, start + line.caret);
    edit.set_selection(caret, caret);
    typed(app, id);
    keep(app, id, tx);
    super::focus(app, id, tx);
}

/// The keys of the list, and Tab for what Claude expects next. True when it was for them.
pub(super) fn key(app: &mut Snowkite, id: &str, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    use rune::Key;
    let mods = event.mods;
    if !matches!(event.key, Key::Tab | Key::Down | Key::Up | Key::Escape | Key::Enter) || mods.cmd || mods.ctrl || mods.alt {
        return false;
    }
    if event.key == Key::Tab
        && !mods.shift
        && let Some(expected) = field::expected(app, id).map(str::to_owned)
    {
        super::write(app, id, &expected, tx);
        return true;
    }
    let Some(offer) = offer(app, id) else { return false };
    let state = &mut app.message_box.draft(id).offers;
    let last = offer.lines.len() - 1;
    let active = state.active.min(last);
    match event.key {
        Key::Down | Key::Up => {
            state.active = if event.key == Key::Down { (active + 1).min(last) } else { active.saturating_sub(1) };
            tx.scroll_into_view(line_key(id, state.active));
        }
        Key::Escape => state.dismissed = true,
        // a name typed in full is sent by Enter
        Key::Enter if mods.shift || offer.typed == offer.lines[active].whole => return false,
        _ => complete(app, id, active, tx),
    }
    true
}

/// Asks for the paths once the user pauses.
pub(super) fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
    let Some(id) = focused(app).find(|id| has_keyboard(id, tx)).map(str::to_owned) else { return false };
    let scope = field_of(app, &id).filter(|field| can(&app.state.store, "findPaths", field.machine.as_deref())).and_then(|field| field.paths);
    let query = scope.as_ref().and_then(|_| typing(app, &id)).and_then(|typing| path_typed(&typing.typed).map(str::to_owned));
    let state = &mut app.message_box.draft(&id).offers;
    let (Some(query), Some(scope)) = (query, scope) else {
        state.path = None;
        return false;
    };
    match &mut state.path {
        Some((asked, due, sent)) if *asked == query => {
            if !*sent && now >= *due {
                *sent = true;
                let effects = app.state.ask_paths(&scope, &query);
                app.apply(effects, tx);
            } else if !*sent {
                tx.wake_after(Duration::from_secs_f64((*due - now).max(0.001)));
            }
        }
        path => {
            *path = Some((query, now + ASK_DELAY, false));
            tx.wake_after(Duration::from_secs_f64(ASK_DELAY));
        }
    }
    false
}

fn line_key(id: &str, at: usize) -> String {
    format!("offer-{id}-{at}")
}

pub(super) fn list_key(id: &str) -> String {
    format!("offers-{id}")
}

/// Which line has the choice, while there is a list.
pub fn chosen(app: &Snowkite, id: &str) -> Option<String> {
    let offer = offer(app, id)?;
    Some(line_key(id, app.message_box.drafts.get(id).map_or(0, |draft| draft.offers.active).min(offer.lines.len() - 1)))
}

/// The fields that say they have the keyboard: one that went away with it still does.
fn focused(app: &Snowkite) -> impl Iterator<Item = &str> {
    let launcher = new_session::field(app).focused.then_some(LAUNCHER_DRAFT);
    launcher.into_iter().chain(app.message_box.drafts.iter().filter(|(_, draft)| draft.edit.focused).map(|(id, _)| id.as_str()))
}

fn has_keyboard(id: &str, tx: &Tx) -> bool {
    if id == LAUNCHER_DRAFT { tx.focused() == Some(new_session::FIELD) } else { tx.focus_within(&format!("s-{id}")) }
}

/// A tool's logo, as large as a session's face.
fn tool_tile(logo: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let ground = [(0.0, c.node.mix(c.text, 0.04)), (1.0, c.node)];
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    let tile = el().size(32.0, 32.0).center().radius(sizes::RADIUS_MD).linear_gradient(std::f32::consts::PI, ground).box_shadow(edge);
    tile.child(tools::tool_mark(logo, 16.0, true, c.text))
}

/// The list over the field that has the keyboard in this window, as wide as it.
pub(super) fn list(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let (id, anchor, width) = focused(app).find_map(|id| {
        let anchor = field::place_key(id);
        let [width, _] = cx.layout_size(&anchor)?;
        Some((id, anchor, width))
    })?;
    let offer = offer(app, id)?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let active = app.message_box.drafts.get(id).map_or(0, |draft| draft.offers.active).min(offer.lines.len() - 1);
    let lines = offer.lines.iter().enumerate().map(|(at, line)| {
        let (chosen, chooser) = (at == active, id.to_owned());
        let name = TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD).lh(sizes::TEXT_XS * sizes::LEADING);
        let mut title = row().w_full().min_w(0.0).child(text(line.label.clone()).font(name).color(c.text).truncate().shrink().min_w(0.0));
        title = title.children(line.aside.as_ref().map(|aside| text(format!(" - {aside}")).font(sizes::SMALL).color(c.text.alpha(0.75)).truncate().shrink().min_w(0.0)));
        let muted = |words: &str, font, ink| text(words.to_owned()).font(font).color(ink).truncate().w_full();
        let mut words = col().grow(1.0).min_w(0.0).child(title);
        words = words
            .children(line.hint.as_deref().map(|hint| muted(hint, sizes::CAPTION, c.text_muted)))
            .children(line.description.as_deref().map(|words| muted(words, sizes::SMALL, c.text_muted.alpha(0.75))));
        let picture = match &line.picture {
            Picture::None => None,
            Picture::Session(id) => {
                session(app, id).map(|session| session_pin(&format!("offer-pin-{at}"), session, app.state.store.seen(), session.resting, None, true, theme).size(32.0, 32.0))
            }
            Picture::Tool(logo) => Some(tool_tile(logo, theme)),
            Picture::File => Some(icons::sized(icons::file(), sizes::ICON_SM).color(c.text_muted)),
            Picture::Folder => Some(icons::sized(icons::folder(), sizes::ICON_SM).color(c.text_muted)),
            Picture::Saved => Some(icons::sized(icons::notes(), sizes::ICON_SM).color(c.text_muted)),
        };
        let gap = if matches!(line.picture, Picture::Session(_) | Picture::Tool(_)) { 12.0 } else { 8.0 };
        let mut said = vec![line.label.as_str()];
        said.extend([&line.aside, &line.hint, &line.description].into_iter().flatten().map(String::as_str));
        let mut shown = row().w_full().min_h(sizes::HEIGHT).items_center().gap(gap).px(8.0).py(6.0).radius(sizes::RADIUS_SM).cursor(Cursor::Pointer);
        if chosen {
            shown = shown.fill(c.tint_2).box_shadow(Shadow { x: 2.0, y: 0.0, blur: 0.0, spread: 0.0, color: c.accent, inset: true });
        }
        let shown = shown.children(picture.map(El::a11y_hidden)).child(words.a11y_hidden());
        shown
            .key(line_key(id, at))
            .role("option")
            .label(said.join(" "))
            .a11y_selected(chosen)
            .focusable(false)
            .preserve_focus_on_press(true)
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| complete(app, &chooser, at, tx))
    });
    let body = col().w_full().min_h(0.0).shrink().padding(4.0).scroll(ScrollSpec::default()).children(lines);
    let ground = col().key(list_key(id)).role("listbox").label(t().common.command_field.commands).w(width).max_h(cx.window_height() * 0.4);
    let ground = ground.radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.field).border(sizes::BORDER, c.line);
    let ground = theme.menu.iter().fold(ground, |ground, shadow| ground.box_shadow(*shadow));
    Some(el().absolute(0.0, 0.0).child(ground.child(body).anchored_fit(anchor, Side::Top, Align::Start, 8.0)))
}
