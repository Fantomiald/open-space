//! Folder and people pickers, drawn as Rune listboxes over the screen.

use std::rc::Rc;

use rune::{Align, Cx, El, Key, KeyEvent, Side, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::{PopupItem, PopupList, TextInput};
use snowkite_core::help::format::{folder_name, home_relative, is_absolute_folder, short_path, split_path, without_trailing_separator};
use snowkite_core::protocol::{FolderRepo, LibraryAgent, StartPoints, Team};
use snowkite_core::state::list::folders::match_folders;
use snowkite_core::state::list::starts::{StartFrom, StartKind, start_groups};
use snowkite_core::words::t;

use super::Open;
use crate::kit::over::over;
use crate::kit::shown::kbd;
use crate::kit::{Button, Field, Tone, icon_button};
use crate::theme::{Colors, Theme, sizes};
use crate::{Snowkite, icons};

/// The person or pipeline which takes a session.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Who {
    #[default]
    Auto,
    Agent(String),
    Pipeline(String),
}

/// The automatic choice, as a constant for screen drafts.
pub const AUTO: Who = Who::Auto;

/// A folder choice for a screen draft. Existing sessions can use `SessionFolderCallback`.
pub type FolderCallback = Rc<dyn Fn(&mut Snowkite, &str, &mut Tx)>;
/// A folder choice with the existing session's id first.
pub type SessionFolderCallback = Rc<dyn Fn(&mut Snowkite, &str, &str, &mut Tx)>;
/// A person choice for a screen draft. Existing sessions can use `SessionWhoCallback`.
pub type WhoCallback = Rc<dyn Fn(&mut Snowkite, Who, &mut Tx)>;
/// A person choice with the existing session's id first.
pub type SessionWhoCallback = Rc<dyn Fn(&mut Snowkite, &str, Who, &mut Tx)>;
/// The caller's field, kept outside the menu state.
pub type FolderEdit = Rc<dyn for<'a> Fn(&'a mut Snowkite) -> &'a mut TextEdit>;

/// The fresh values a FolderMenu reads when it is drawn.
#[derive(Clone, Debug, Default)]
pub struct FolderMenuProps {
    pub directories: Vec<String>,
    pub recent: Vec<String>,
    pub value: String,
    pub start_folder: String,
    pub quick_keys: String,
    pub disabled: bool,
    pub title: Option<String>,
    /// no chevron, where there is little room
    pub bare: bool,
}

/// The fresh values a typed FolderPicker reads when it is drawn.
#[derive(Clone, Debug, Default)]
pub struct FolderPickerProps {
    pub directories: Vec<String>,
    pub value: String,
    pub placeholder: String,
    /// A full-width form field with its list below, rather than a launcher chip with its list above.
    pub field: bool,
}

/// The fresh agents, pipelines and choice a PersonPicker reads when it is drawn.
#[derive(Clone, Debug, Default)]
pub struct PersonPickerProps {
    pub agents: Vec<LibraryAgent>,
    pub teams: Vec<Team>,
    pub chosen: Who,
    /// Rows which remain readable but cannot be activated.
    pub disabled: Vec<Who>,
    /// its icon alone, where there is little room
    pub bare: bool,
}

/// What a StartMenu reads when it is drawn: `points` none until the server answered.
#[derive(Clone, Debug, Default)]
pub struct StartMenuProps {
    pub repo: FolderRepo,
    pub points: Option<StartPoints>,
    /// the row of what is chosen now
    pub chosen: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Emission {
    Folder(String),
    Who(Who),
    Start(StartFrom),
}

#[derive(Clone)]
struct Choice {
    id: String,
    emission: Emission,
}

struct Row {
    item: PopupItem,
    looks: Looks,
    choice: Option<Choice>,
    #[allow(dead_code)] // read by the headless assertions
    selected: bool,
}

/// What is seen of a row: Rune's has the role, the keys and the pointer.
#[derive(Clone, Default)]
struct Looks {
    name: String,
    hint: String,
    /// a path
    code: bool,
    title: bool,
    /// the hint right after the name, and no more
    close: bool,
    /// a name that may be long: it takes the room there is, the hint a part of it at most
    long: bool,
}

impl Looks {
    fn draw(self, c: &Colors) -> El {
        let caption = |weight| TextStyle::new(sizes::TEXT_2XS, weight).lh(sizes::TEXT_2XS * sizes::LEADING);
        let (name, hint, ink) = match (self.title, self.close) {
            (true, _) => (caption(sizes::MEDIUM), caption(sizes::REGULAR), c.text_muted),
            (_, true) => (TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM), sizes::SMALL, c.text),
            _ => (sizes::BODY, sizes::SMALL, c.text),
        };
        let hint = if self.code { hint.mono() } else { hint };
        let name = text(self.name).font(name).color(ink).truncate();
        if self.long {
            let hint = (!self.hint.is_empty()).then(|| text(self.hint).font(hint).color(c.text_muted).truncate().max_w(160.0));
            return row().w_full().min_w(0.0).gap(8.0).items_center().child(name.grow(1.0).shrink().min_w(0.0)).children(hint);
        }
        let hint = text(self.hint).font(hint).color(c.text_muted).truncate().shrink().min_w(0.0);
        let between = if self.close { el() } else { el().grow(1.0) };
        row().min_w(0.0).gap(8.0).items_center().child(name.max_w(240.0)).child(between).child(hint)
    }
}

/// `name` and what is said after it, read out as one.
fn both(name: &str, hint: &str) -> String {
    if hint.is_empty() { name.to_owned() } else { format!("{name}, {hint}") }
}

fn small(icon: El) -> El {
    icons::sized(icon, sizes::ICON_SM)
}

#[derive(Default)]
struct Model {
    rows: Vec<Row>,
}

struct Search {
    edit: TextEdit,
    placeholder: String,
    label: String,
}

/// What is said under the rows, whatever they are scrolled to.
enum Note {
    Loading(String),
    Problem(String),
}

impl Note {
    fn draw(self, c: &Colors) -> El {
        let (icon, said) = match self {
            Self::Loading(said) => (small(icons::starting()).color(c.text_muted), said),
            Self::Problem(said) => (small(icons::alert()).color(c.permission), said),
        };
        row().w_full().px(16.0).py(8.0).gap(8.0).items_start().child(icon).child(text(said).font(sizes::SMALL).color(c.text_muted).wrap().grow(1.0).shrink().min_w(0.0))
    }
}

struct View {
    model: Model,
    search: Option<Search>,
    note: Option<Note>,
    label: String,
    empty: String,
    anchor: String,
    side: Side,
    width: f32,
    max_height: f32,
    active: Option<usize>,
    visible: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    FolderMenu,
    FolderPicker,
    Person,
    Start,
}

type MenuProps = Rc<dyn Fn(&Snowkite) -> FolderMenuProps>;
type PickerProps = Rc<dyn Fn(&Snowkite) -> FolderPickerProps>;
type PeopleProps = Rc<dyn Fn(&Snowkite) -> PersonPickerProps>;
type StartProps = Rc<dyn Fn(&Snowkite) -> StartMenuProps>;
type StartCallback = Rc<dyn Fn(&mut Snowkite, StartFrom, &mut Tx)>;

/// The content is a getter, not a captured set of rows: an open picker follows its screen's draft.
#[derive(Clone)]
pub(crate) enum Content {
    FolderMenu { props: MenuProps, on_change: FolderCallback },
    FolderPicker { props: PickerProps, edit: FolderEdit, on_change: FolderCallback },
    Person { props: PeopleProps, on_choose: WhoCallback },
    Start { props: StartProps, on_choose: StartCallback },
}

#[derive(Clone, Default)]
pub(crate) struct PickerState {
    query: TextEdit,
    active: Option<usize>,
    open: bool,
    typed: bool,
    focused: bool,
    select_all: bool,
}

impl PickerState {
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn close(&mut self) {
        self.query.clear();
        self.active = None;
        self.open = false;
        self.typed = false;
        self.focused = false;
        self.select_all = false;
    }
}

pub(crate) struct OpenPicker {
    pub(crate) key: String,
    pub(crate) window: Option<String>,
    pub(crate) return_to: String,
    pub(crate) content: Content,
    pub(crate) state: PickerState,
    /// the menu it was opened from, which a way back reopens
    pub(super) from: Option<Box<super::place::OpenPlace>>,
}

impl Content {
    fn kind(&self) -> Kind {
        match self {
            Self::FolderMenu { .. } => Kind::FolderMenu,
            Self::FolderPicker { .. } => Kind::FolderPicker,
            Self::Person { .. } => Kind::Person,
            Self::Start { .. } => Kind::Start,
        }
    }

    fn view(&self, app: &Snowkite, state: &PickerState, key: &str) -> View {
        match self {
            Self::FolderMenu { props, .. } => {
                let props = props(app);
                let model = folder_menu_model(&props, &state.query.text);
                let active = shown_active(&model, state.active, false);
                View {
                    model,
                    search: Some(Search { edit: state.query.clone(), placeholder: t().composer.folder_menu.search.into(), label: t().composer.folder_menu.search.into() }),
                    note: None,
                    label: t().composer.folder_picker.list.into(),
                    empty: t().composer.folder_menu.none.into(),
                    anchor: format!("{key}-trigger"),
                    side: Side::Bottom,
                    width: 416.0,
                    max_height: 480.0,
                    active,
                    visible: state.open,
                }
            }
            Self::FolderPicker { props, .. } => {
                let props = props(app);
                let raw = if state.focused { &state.query.text } else { &props.value };
                let model = folder_picker_model(&props, raw, state.typed);
                let active = shown_active(&model, state.active, true);
                let visible = state.open && !model.rows.is_empty();
                View {
                    model,
                    search: None,
                    note: None,
                    label: t().composer.folder_picker.list.into(),
                    empty: t().composer.folder_menu.none.into(),
                    anchor: if props.field { format!("{key}-box") } else { key.into() },
                    side: if props.field { Side::Bottom } else { Side::Top },
                    width: if props.field { 0.0 } else { 448.0 },
                    max_height: 352.0,
                    active,
                    visible,
                }
            }
            Self::Person { props, .. } => {
                let props = props(app);
                let model = person_model(&props, &state.query.text);
                let active = shown_active(&model, state.active, false);
                View {
                    model,
                    search: Some(Search { edit: state.query.clone(), placeholder: t().composer.person_picker.search.into(), label: t().composer.person_picker.search.into() }),
                    note: None,
                    label: t().composer.person_picker.label.into(),
                    empty: t().composer.person_picker.none.into(),
                    anchor: format!("{key}-trigger"),
                    side: Side::Bottom,
                    width: 384.0,
                    max_height: 480.0,
                    active,
                    visible: state.open,
                }
            }
            Self::Start { props, .. } => {
                let words = &t().branches.launcher;
                let props = props(app);
                let model = start_model(&props, &state.query.text);
                let active = shown_active(&model, state.active, false);
                View {
                    model,
                    search: Some(Search { edit: state.query.clone(), placeholder: words.search.into(), label: words.search.into() }),
                    note: start_note(props.points.as_ref()),
                    label: words.base.into(),
                    empty: words.none.into(),
                    anchor: format!("{key}-trigger"),
                    side: Side::Bottom,
                    width: 448.0,
                    max_height: 480.0,
                    active,
                    visible: state.open,
                }
            }
        }
    }

    fn emit(&self, app: &mut Snowkite, choice: Choice, tx: &mut Tx) {
        match self {
            Self::FolderMenu { on_change, .. } => {
                if let Emission::Folder(folder) = choice.emission {
                    on_change(app, &folder, tx);
                }
            }
            Self::FolderPicker { edit, on_change, .. } => {
                if let Emission::Folder(folder) = choice.emission {
                    edit(app).replace_text(&folder);
                    on_change(app, &folder, tx);
                }
            }
            Self::Person { on_choose, .. } => {
                if let Emission::Who(who) = choice.emission {
                    on_choose(app, who, tx);
                }
            }
            Self::Start { on_choose, .. } => {
                if let Emission::Start(from) = choice.emission {
                    on_choose(app, from, tx);
                }
            }
        }
    }
}

fn marked(mut item: PopupItem, selected: bool) -> PopupItem {
    item = item.selected(selected);
    if selected {
        item = item.trailing(small(icons::check()));
    }
    item
}

fn folder_row(path: &str, id: String, selected: bool, hint: String, default: bool) -> Row {
    let emission = if default { String::new() } else { home_relative(path) };
    let name = folder_name(path).to_owned();
    let item = PopupItem::new(id.clone(), both(&name, &hint)).leading(small(icons::folder()));
    Row {
        item: marked(item, selected),
        looks: Looks { name, hint, code: !default, ..Looks::default() },
        choice: Some(Choice { id, emission: Emission::Folder(emission) }),
        selected,
    }
}

fn header(id: &str, label: &str, hint: &str) -> Row {
    let looks = Looks { name: label.to_owned(), hint: hint.to_owned(), title: true, ..Looks::default() };
    Row { item: PopupItem::section_header(id, both(label, hint)).height(28.0), looks, choice: None, selected: false }
}

fn folder_menu_model(props: &FolderMenuProps, query: &str) -> Model {
    let wanted = query.trim();
    let current = if props.value.trim().is_empty() { props.start_folder.as_str() } else { props.value.trim() };
    let cwd = home_relative(current);
    let mut rows = Vec::new();
    if !wanted.is_empty() {
        let found = match_folders(&props.directories, wanted, 30);
        let typed = (wanted.starts_with('~') || is_absolute_folder(wanted)) && !found.iter().any(|path| home_relative(path) == home_relative(wanted));
        if typed {
            rows.push(folder_row(wanted, format!("typed:{wanted}"), home_relative(wanted) == cwd && !props.value.trim().is_empty(), home_relative(wanted), false));
        }
        if typed || !found.is_empty() {
            rows.insert(0, header("folders", t().composer.folder_menu.folders, ""));
        }
        for path in found {
            let selected = home_relative(path) == cwd && !props.value.trim().is_empty();
            rows.push(folder_row(path, path.to_owned(), selected, home_relative(path), false));
        }
    } else {
        let start = home_relative(&props.start_folder);
        let recent: Vec<_> = props.recent.iter().filter(|path| home_relative(path) != start).take(5).collect();
        if !recent.is_empty() {
            rows.push(header("recent", t().composer.folder_menu.recent, ""));
            for path in recent {
                let selected = home_relative(path) == cwd && !props.value.trim().is_empty();
                rows.push(folder_row(path, path.clone(), selected, home_relative(path), false));
            }
        }
        rows.push(header("default", t().composer.folder_menu.by_default, ""));
        let hint = if props.quick_keys.is_empty() { String::new() } else { (t().composer.folder_menu.quick_hint)(&props.quick_keys) };
        rows.push(folder_row(&props.start_folder, "default".into(), props.value.trim().is_empty(), hint, true));
        // desktop::files::pick_folder is a no-op for now: never offer a Browse row which cannot work.
    }
    Model { rows }
}

fn folder_picker_model(props: &FolderPickerProps, query: &str, typed: bool) -> Model {
    let query = if typed { query } else { "" };
    let rows = match_folders(&props.directories, query, 50)
        .into_iter()
        .map(|path| {
            let relative = home_relative(path);
            let (parent, name) = split_path(&relative);
            let (name, hint) = (name.to_owned(), without_trailing_separator(parent).to_owned());
            Row {
                item: PopupItem::new(path, both(&name, &hint)),
                looks: Looks { name, hint, close: true, ..Looks::default() },
                choice: Some(Choice { id: path.to_owned(), emission: Emission::Folder(relative) }),
                selected: false,
            }
        })
        .collect();
    Model { rows }
}

fn person_model(props: &PersonPickerProps, query: &str) -> Model {
    let words = &t().composer.person_picker;
    let wanted = query.trim().to_lowercase();
    let matches = |label: &str, hint: &str| wanted.is_empty() || format!("{label} {hint}").to_lowercase().contains(&wanted);
    let disabled = |who: &Who| props.disabled.contains(who);
    let mut rows = Vec::new();

    if matches(words.auto, words.auto_hint) {
        let who = Who::Auto;
        let selected = props.chosen == who;
        let item = PopupItem::new("auto", both(words.auto, words.auto_hint)).leading(small(icons::person())).disabled(disabled(&who));
        let looks = Looks { name: words.auto.into(), hint: words.auto_hint.into(), ..Looks::default() };
        rows.push(Row { item: marked(item, selected), looks, choice: Some(Choice { id: "auto".into(), emission: Emission::Who(who) }), selected });
    }

    let pipelines: Vec<_> = props
        .teams
        .iter()
        .filter(|team| {
            let hint = (words.agent_count)(team.input.members.len() as f64);
            matches(&team.input.name, &hint)
        })
        .collect();
    if !pipelines.is_empty() {
        rows.push(header("pipelines", words.pipelines, words.pipelines_hint));
        for team in pipelines {
            let who = Who::Pipeline(team.id.clone());
            let selected = props.chosen == who;
            let hint = (words.agent_count)(team.input.members.len() as f64);
            let item = PopupItem::new(format!("pipeline-{}", team.id), both(&team.input.name, &hint)).leading(small(icons::pipeline())).disabled(disabled(&who));
            let looks = Looks { name: team.input.name.clone(), hint, ..Looks::default() };
            rows.push(Row { item: marked(item, selected), looks, choice: Some(Choice { id: format!("pipeline-{}", team.id), emission: Emission::Who(who) }), selected });
        }
    }

    let agents: Vec<_> = props
        .agents
        .iter()
        .filter(|agent| {
            let role = &agent.agent.role;
            let hint = if role.trim().to_lowercase() == agent.agent.name.trim().to_lowercase() { "" } else { role };
            matches(&agent.agent.name, hint)
        })
        .collect();
    if !agents.is_empty() {
        rows.push(header("agents", words.agents, ""));
        for agent in agents {
            let who = Who::Agent(agent.agent.id.clone());
            let selected = props.chosen == who;
            let role = &agent.agent.role;
            let hint = if role.trim().to_lowercase() == agent.agent.name.trim().to_lowercase() { "" } else { role };
            let item = PopupItem::new(format!("agent-{}", agent.agent.id), both(&agent.agent.name, hint)).leading(small(icons::agent())).disabled(disabled(&who));
            let looks = Looks { name: agent.agent.name.clone(), hint: hint.into(), ..Looks::default() };
            rows.push(Row { item: marked(item, selected), looks, choice: Some(Choice { id: format!("agent-{}", agent.agent.id), emission: Emission::Who(who) }), selected });
        }
    }
    Model { rows }
}

fn start_model(props: &StartMenuProps, query: &str) -> Model {
    let words = &t().branches.launcher;
    let mut rows = Vec::new();
    for (kind, found) in start_groups(&props.repo, props.points.as_ref(), query) {
        let (title, icon): (_, fn() -> El) = match kind {
            StartKind::Worktrees => (words.groups.worktrees, icons::folder),
            StartKind::Branches => (words.groups.branches, icons::branch),
            StartKind::Pulls => (words.groups.pulls, icons::pull_request),
            StartKind::Issues => (words.groups.issues, icons::ticket),
        };
        rows.push(header(title, title, ""));
        for start in found {
            let is_folder = kind == StartKind::Worktrees;
            let hint = if start.remote {
                words.remote.to_owned()
            } else if is_folder {
                folder_name(&start.hint).to_owned()
            } else {
                start.hint
            };
            let selected = start.id == props.chosen;
            let item = PopupItem::new(start.id.clone(), both(&start.name, &hint)).leading(small(icon()));
            rows.push(Row {
                item: marked(item, selected),
                looks: Looks { name: start.name, hint, code: is_folder, long: true, ..Looks::default() },
                choice: Some(Choice { id: start.id, emission: Emission::Start(start.from) }),
                selected,
            });
        }
    }
    Model { rows }
}

fn start_note(points: Option<&StartPoints>) -> Option<Note> {
    match points {
        None => Some(Note::Loading(t().branches.launcher.reading.into())),
        Some(points) => points.why.clone().map(Note::Problem),
    }
}

fn first_active(model: &Model) -> Option<usize> {
    model.rows.iter().position(|row| row.item.is_selectable())
}

fn shown_active(model: &Model, active: Option<usize>, external: bool) -> Option<usize> {
    if let Some(at) = active
        && model.rows.get(at).is_some_and(|row| row.item.is_selectable())
    {
        return Some(at);
    }
    if external { None } else { first_active(model) }
}

/// Move by raw row index, since PopupList also uses raw indices when section rows are present.
fn move_active(model: &Model, current: Option<usize>, down: bool) -> Option<usize> {
    let len = model.rows.len();
    if len == 0 {
        return None;
    }
    if current.is_none() {
        return if down { first_active(model) } else { model.rows.iter().rposition(|row| row.item.is_selectable()) };
    }
    let current = current.unwrap();
    for step in 1..=len {
        let at = if down { (current + step) % len } else { (current + len - step) % len };
        if model.rows[at].item.is_selectable() {
            return Some(at);
        }
    }
    None
}

fn active_choice(model: &Model, active: Option<usize>) -> Option<&Choice> {
    active.and_then(|at| model.rows.get(at)).filter(|row| row.item.is_selectable()).and_then(|row| row.choice.as_ref())
}

fn same_window(open: &OpenPicker, tx: &Tx) -> bool {
    open.window.as_deref() == tx.window_key()
}

fn close(app: &mut Snowkite, key: &str) {
    if let Some(Open::Picker(open)) = &mut app.menus.open
        && open.key == key
    {
        open.state.close();
    }
}

fn show(app: &mut Snowkite, tx: &mut Tx, key: String, content: Content, toggle: bool) {
    if toggle
        && let Some(Open::Picker(open)) = &app.menus.open
        && open.key == key
        && same_window(open, tx)
        && open.state.open
    {
        close(app, &key);
        tx.focus(format!("{key}-trigger"), false);
        return;
    }
    let mut state = PickerState { open: true, ..PickerState::default() };
    state.active = first_active(&content.view(app, &state, &key).model);
    app.menus.open =
        Some(Open::Picker(Box::new(OpenPicker { return_to: format!("{key}-trigger"), key: key.clone(), window: tx.window_key().map(str::to_owned), content, state, from: None })));
    tx.focus_when_shown(format!("{key}-search"), false);
}

fn focus_external(app: &mut Snowkite, tx: &mut Tx, key: String, content: Content) {
    let Content::FolderPicker { props, edit, .. } = &content else { return };
    let props = props(app);
    edit(app).replace_text(&props.value);
    let window = tx.window_key().map(str::to_owned);
    let exists = matches!(&app.menus.open, Some(Open::Picker(open)) if open.key == key && open.window.as_deref() == window.as_deref());
    if exists {
        if let Some(Open::Picker(open)) = &mut app.menus.open {
            // Keep the state allocation: a caller's lens may point at its query during this focus callback.
            open.state.query.replace_text(&props.value);
            open.state.open = true;
            open.state.focused = true;
            open.state.typed = false;
            open.state.active = None;
            open.state.select_all = true;
            open.window = window;
            open.return_to = key;
            open.content = content;
        }
    } else {
        let state = PickerState { query: TextEdit::new(&props.value), open: true, focused: true, select_all: true, ..PickerState::default() };
        app.menus.open = Some(Open::Picker(Box::new(OpenPicker { key: key.clone(), window, return_to: key, content, state, from: None })));
    }
}

/// Selects after Rune has focused the inner editor; selecting in the focus callback is overwritten by that focus commit.
pub(crate) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let edit = {
        let Some(Open::Picker(open)) = &app.menus.open else { return false };
        if !open.state.select_all || open.window.as_deref() != tx.window_key() || !tx.text_focused() {
            return false;
        }
        let Content::FolderPicker { edit, .. } = &open.content else { return false };
        edit.clone()
    };
    if let Some(Open::Picker(open)) = &mut app.menus.open {
        open.state.select_all = false;
    }
    let edit = edit(app);
    let end = edit.text.len();
    edit.set_selection(0, end);
    true
}

fn ensure_external(app: &mut Snowkite, tx: &mut Tx, key: &str, content: Content) {
    if let Some(Open::Picker(open)) = &app.menus.open
        && open.key == key
        && same_window(open, tx)
        && open.state.open
    {
        return;
    }
    let Content::FolderPicker { props, .. } = &content else { return };
    let props = props(app);
    let state = PickerState { query: TextEdit::new(&props.value), open: true, focused: true, ..PickerState::default() };
    app.menus.open = Some(Open::Picker(Box::new(OpenPicker { key: key.into(), window: tx.window_key().map(str::to_owned), return_to: key.into(), content, state, from: None })));
}

fn change_external(app: &mut Snowkite, tx: &mut Tx, key: &str, content: Content) {
    let Content::FolderPicker { edit, on_change, .. } = &content else { return };
    let raw = edit(app).text.clone();
    let exists = matches!(&app.menus.open, Some(Open::Picker(open)) if open.key == key && same_window(open, tx) && open.state.open);
    if exists {
        if let Some(Open::Picker(open)) = &mut app.menus.open {
            open.state.query.replace_text(&raw);
            open.state.typed = true;
            open.state.focused = true;
            open.state.active = None;
        }
    } else {
        let state = PickerState { query: TextEdit::new(&raw), open: true, typed: true, focused: true, ..PickerState::default() };
        app.menus.open = Some(Open::Picker(Box::new(OpenPicker {
            key: key.into(),
            window: tx.window_key().map(str::to_owned),
            return_to: key.into(),
            content: content.clone(),
            state,
            from: None,
        })));
    }
    on_change(app, &raw, tx);
}

fn blur_external(app: &mut Snowkite, key: &str, content: Content) {
    let Content::FolderPicker { props, edit, .. } = &content else { return };
    let props = props(app);
    let raw = match &app.menus.open {
        Some(Open::Picker(open)) if open.key == key && open.state.focused => open.state.query.text.clone(),
        _ => edit(app).text.clone(),
    };
    let shown = if props.field { home_relative(&raw) } else { folder_name(&raw).to_owned() };
    edit(app).replace_text(&shown);
    close(app, key);
}

/// In the frame that closes it, one that nobody reads.
fn search_edit<'a>(app: &'a mut Snowkite, key: &str) -> &'a mut TextEdit {
    match &mut app.menus.open {
        Some(Open::Picker(open)) if open.key == key => &mut open.state.query,
        _ => &mut app.menus.typed.find,
    }
}

fn search_changed(app: &mut Snowkite, key: &str) {
    let active = {
        let Some(Open::Picker(open)) = &app.menus.open else { return };
        if open.key != key {
            return;
        }
        first_active(&open.content.view(app, &open.state, key).model)
    };
    if let Some(Open::Picker(open)) = &mut app.menus.open
        && open.key == key
    {
        open.state.active = active;
    }
}

fn set_active(app: &mut Snowkite, key: &str, active: usize) {
    if let Some(Open::Picker(open)) = &mut app.menus.open
        && open.key == key
    {
        open.state.active = Some(active);
    }
}

fn choose(app: &mut Snowkite, tx: &mut Tx, key: &str, id: &str) {
    let (content, choice, return_to, kind) = {
        let Some(Open::Picker(open)) = &app.menus.open else { return };
        if open.key != key || !open.state.open {
            return;
        }
        let view = open.content.view(app, &open.state, key);
        let choice = view.model.rows.iter().filter(|row| row.item.is_selectable()).find_map(|row| row.choice.as_ref().filter(|choice| choice.id == id).cloned());
        (open.content.clone(), choice, open.return_to.clone(), open.content.kind())
    };
    let Some(choice) = choice else { return };
    content.emit(app, choice, tx);
    close(app, key);
    if kind != Kind::FolderPicker {
        tx.focus(return_to, false);
    }
}

fn handle_key(app: &mut Snowkite, tx: &mut Tx, key: &str, event: &KeyEvent, content: Content) -> bool {
    let kind = content.kind();
    if kind == Kind::FolderPicker && matches!(event.key, Key::Down | Key::Up) {
        ensure_external(app, tx, key, content.clone());
    }
    let view = {
        let Some(Open::Picker(open)) = &app.menus.open else { return false };
        if open.key != key || !open.state.open || open.state.query.preedit().is_some() {
            return false;
        }
        open.content.view(app, &open.state, key)
    };
    match event.key {
        Key::Down | Key::Up => {
            let active = move_active(&view.model, view.active, event.key == Key::Down);
            if let Some(Open::Picker(open)) = &mut app.menus.open
                && open.key == key
            {
                open.state.active = active;
                open.state.open = true;
            }
            true
        }
        Key::Enter => {
            let id = active_choice(&view.model, view.active).map(|choice| choice.id.clone());
            if let Some(id) = id {
                choose(app, tx, key, &id);
                true
            } else {
                kind != Kind::FolderPicker
            }
        }
        Key::Escape => {
            if super::place::back(app, tx) {
                return true;
            }
            let return_to = match &app.menus.open {
                Some(Open::Picker(open)) if open.key == key => Some(open.return_to.clone()),
                _ => None,
            };
            close(app, key);
            if kind != Kind::FolderPicker
                && let Some(return_to) = return_to
            {
                tx.focus(return_to, false);
            }
            true
        }
        _ => false,
    }
}

fn search_header(key: &str, search: Search, content: Content, can_go_back: bool, theme: &Theme) -> El {
    let edited = key.to_owned();
    let changed = key.to_owned();
    let keys = key.to_owned();
    let field = Field::new(format!("{key}-search"), search.label, &search.edit)
        .placeholder(search.placeholder)
        .search()
        .after(kbd("esc", false, theme))
        .bare()
        .on_edit(move |app: &mut Snowkite| search_edit(app, &edited))
        .on_change(move |app: &mut Snowkite, _| search_changed(app, &changed))
        .on_key(move |app: &mut Snowkite, event, tx| handle_key(app, tx, &keys, event, content.clone()));
    let back = can_go_back.then(|| {
        let back = Button::new(format!("{key}-back"), t().composer.tune.back).icon(icons::back()).tone(Tone::Quiet);
        back.on_press(|app: &mut Snowkite, tx: &mut Tx| {
            super::place::back(app, tx);
        })
        .build(theme)
    });
    col().w_full().children(back.map(|back| row().px(4.0).pt(4.0).child(back))).child(field.build(theme))
}

/// The height of a list whose rows still arrive: what there is under its button when that is enough, so that it does not
/// go over the button once they are there.
fn room_under(cx: &Cx<Snowkite>, anchor: &str, most: f32, has_note: bool) -> f32 {
    const LEAST: f32 = 240.0;
    const AROUND: f32 = 112.0;
    const NOTE: f32 = 56.0;
    let bottom = cx.window_layout(anchor).map_or(0.0, |[_, y, _, height]| y + height);
    let room = cx.window_height() - bottom - 14.0;
    if room < LEAST { most } else { most.min(room - AROUND - if has_note { NOTE } else { 0.0 }) }
}

fn build(key: &str, content: &Content, can_go_back: bool, view: View, theme: &Theme, cx: &Cx<Snowkite>, layer: &mut Vec<El>) {
    let View { model, search, note, label, empty, anchor, side, width, max_height, active, .. } = view;
    let c = &theme.colors;
    let rows = model.rows.into_iter().map(|row| row.item.label_with(row.looks.draw(c))).collect::<Vec<_>>();
    // under a field of a form, as wide as it
    let width = if width > 0.0 { width } else { cx.layout_size(&anchor).map_or(320.0, |[width, _]| width) }.min(cx.window_width() - 16.0);
    let max_height = if content.kind() == Kind::Start { room_under(cx, &anchor, max_height, note.is_some()) } else { max_height };
    let mut kit = super::kit(theme);
    kit.c.icon_base = c.text_secondary;
    let active_key = key.to_owned();
    let choose_key = key.to_owned();
    let close_key = key.to_owned();
    let mut list = PopupList::new(format!("{key}-list"), anchor.clone())
        .anchored(anchor, side, Align::Start, 6.0)
        .open(true)
        .width(width)
        .max_height(max_height)
        .items(rows)
        .active(active)
        .empty_message(empty)
        .label(label)
        .padding(4.0)
        .header_divider(true)
        .non_blocking_dismiss(true)
        .exclude_anchor_press(true)
        .on_active(move |app: &mut Snowkite, at| set_active(app, &active_key, at))
        .on_choose(move |app: &mut Snowkite, id, tx| choose(app, tx, &choose_key, id))
        .on_close(move |app: &mut Snowkite| close(app, &close_key));
    if let Some(search) = search {
        list = list.header(search_header(key, search, content.clone(), can_go_back, theme));
    }
    if let Some(note) = note {
        list = list.footer(note.draw(c));
    }
    list.build(&kit, layer);
}

pub(crate) fn overlay(app: &Snowkite, open: &OpenPicker, cx: &mut Cx<Snowkite>) -> Option<El> {
    if open.window.as_deref() != cx.window_key() || !open.state.open {
        return None;
    }
    let view = open.content.view(app, &open.state, &open.key);
    if !view.visible {
        return None;
    }
    let mut layer = Vec::new();
    build(&open.key, &open.content, open.from.is_some(), view, &app.look.theme, cx, &mut layer);
    Some(over(el(), layer).absolute(0.0, 0.0).w_full().h_full())
}

/// A folder button which opens a searchable listbox under it.
pub fn folder_menu(
    app: &Snowkite,
    key: impl Into<String>,
    props: impl Fn(&Snowkite) -> FolderMenuProps + 'static,
    on_change: impl Fn(&mut Snowkite, &str, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let props: MenuProps = Rc::new(props);
    let current = props(app);
    let value = if current.value.trim().is_empty() { current.start_folder.as_str() } else { current.value.trim() };
    let cwd = home_relative(value);
    let bare = current.bare;
    let content = Content::FolderMenu { props, on_change: Rc::new(on_change) };
    let open = content.clone();
    let toggle = key.clone();
    let button = Button::new(format!("{key}-trigger"), folder_name(&cwd)).icon(icons::folder());
    let button = if bare { button } else { button.after(small(icons::chevron_down())) };
    button
        .tone(Tone::Quiet)
        .disabled(current.disabled)
        .help(current.title.unwrap_or_else(|| short_path(&cwd)))
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| show(app, tx, toggle.clone(), open.clone(), true))
        .build(&app.look.theme)
        .label(format!("{}: {cwd}", t().composer.folder_picker.label))
}

/// A typed external folder field. The caller owns `edit` and supplies its mutable lens.
pub fn folder_picker(
    app: &Snowkite,
    key: impl Into<String>,
    edit: &TextEdit,
    props: impl Fn(&Snowkite) -> FolderPickerProps + 'static,
    on_edit: impl for<'a> Fn(&'a mut Snowkite) -> &'a mut TextEdit + 'static,
    on_change: impl Fn(&mut Snowkite, &str, &mut Tx) + 'static,
    cx: &mut Cx<Snowkite>,
) -> El {
    let key = key.into();
    let props: PickerProps = Rc::new(props);
    let edit_lens: FolderEdit = Rc::new(on_edit);
    let content = Content::FolderPicker { props: props.clone(), edit: edit_lens.clone(), on_change: Rc::new(on_change) };
    let current = props(app);
    let open = match &app.menus.open {
        Some(Open::Picker(open)) if open.key == key && open.window.as_deref() == cx.window_key() => open.state.open && open.state.focused,
        _ => false,
    };
    let mut shown = edit.clone();
    if !open {
        let display = if current.field { home_relative(&current.value) } else { folder_name(&current.value).to_owned() };
        if shown.text != display {
            shown.replace_text(&display);
        }
    }
    let placeholder = if open || current.field { current.placeholder.clone() } else { folder_name(&current.placeholder).to_owned() };
    let edited = edit_lens.clone();
    let changed = content.clone();
    let keys = content.clone();
    let focus_content = content.clone();
    let blurred = content.clone();
    let change_key = key.clone();
    let key_key = key.clone();
    let focus_key = key.clone();
    let blur_key = key.clone();
    if current.field {
        let help = if current.value.is_empty() { current.placeholder.clone() } else { current.value.clone() };
        return Field::new(key.clone(), t().composer.folder_picker.label, &shown)
            .placeholder(placeholder)
            .icon(icons::folder())
            .picked_whole()
            .on_edit(move |app: &mut Snowkite| edited(app))
            .on_change(move |app: &mut Snowkite, tx| change_external(app, tx, &change_key, changed.clone()))
            .on_key(move |app: &mut Snowkite, event, tx| handle_key(app, tx, &key_key, event, keys.clone()))
            .on_focus_change(move |app: &mut Snowkite, is_focused, tx| {
                if is_focused {
                    focus_external(app, tx, focus_key.clone(), focus_content.clone());
                }
            })
            .on_blur(move |app: &mut Snowkite, _| blur_external(app, &blur_key, blurred.clone()))
            .build(&app.look.theme)
            .help(help);
    }
    let kit = super::kit(&app.look.theme);
    TextInput::new(&shown)
        .label(t().composer.folder_picker.label)
        .placeholder(placeholder)
        .select_all_on_focus(true)
        .on_edit(move |app: &mut Snowkite| edited(app))
        .on_change(move |app: &mut Snowkite, tx| change_external(app, tx, &change_key, changed.clone()))
        .on_key(move |app: &mut Snowkite, event, tx| handle_key(app, tx, &key_key, event, keys.clone()))
        .on_focus_change(move |app: &mut Snowkite, is_focused, tx| {
            if is_focused {
                focus_external(app, tx, focus_key.clone(), focus_content.clone());
            }
        })
        .on_blur(move |app: &mut Snowkite, _| blur_external(app, &blur_key, blurred.clone()))
        .build(&kit)
        .key(key.clone())
        .help(if current.value.is_empty() { current.placeholder.clone() } else { current.value.clone() })
}

/// A button which opens the web WhoPicker's Default/Pipelines/Agents listbox.
pub fn person_picker(
    app: &Snowkite,
    key: impl Into<String>,
    props: impl Fn(&Snowkite) -> PersonPickerProps + 'static,
    on_choose: impl Fn(&mut Snowkite, Who, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let props: PeopleProps = Rc::new(props);
    let current = props(app);
    let words = &t().composer.person_picker;
    let team = match &current.chosen {
        Who::Pipeline(id) => current.teams.iter().find(|team| &team.id == id),
        _ => None,
    };
    let agent = match &current.chosen {
        Who::Agent(id) => current.agents.iter().find(|agent| &agent.agent.id == id),
        _ => None,
    };
    let (label, icon, title, named) = if let Some(team) = team {
        ((words.pipeline)(&team.input.name), icons::pipeline(), (words.pipeline)(&team.input.name), team.input.name.clone())
    } else if let Some(agent) = agent {
        (agent.agent.name.clone(), icons::agent(), agent.agent.name.clone(), agent.agent.name.clone())
    } else {
        (words.auto.into(), icons::person(), words.auto_title.into(), words.auto_lower.into())
    };
    let bare = current.bare;
    let content = Content::Person { props, on_choose: Rc::new(on_choose) };
    let open = content.clone();
    let toggle = key.clone();
    let id = format!("{key}-trigger");
    let button = if bare { icon_button(id, label.clone(), icon) } else { Button::new(id, label.clone()).icon(icon).after(small(icons::chevron_down())) };
    button
        .tone(Tone::Quiet)
        .help(title)
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| show(app, tx, toggle.clone(), open.clone(), true))
        .build(&app.look.theme)
        .label((words.trigger_label)(&named))
}

/// Opens the menu of what a session can start from, under the element keyed `{key}-trigger`.
pub fn open_start_menu(
    app: &mut Snowkite,
    key: &str,
    props: impl Fn(&Snowkite) -> StartMenuProps + 'static,
    on_choose: impl Fn(&mut Snowkite, StartFrom, &mut Tx) + 'static,
    tx: &mut Tx,
) {
    show(app, tx, key.to_owned(), Content::Start { props: Rc::new(props), on_choose: Rc::new(on_choose) }, true);
}

/// The web component is named WhoPicker; this alias makes that name available to native screens too.
pub use person_picker as who_picker;

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use rune::{Cx, Env, KeyEvent, Mods, Runtime, col, el};
    use snowkite_core::net::link::News;
    use snowkite_core::protocol::{Agent, LibraryAgent, Team, TeamInput};

    use super::*;
    use crate::testing::nowhere;

    fn ids(model: &Model) -> Vec<&str> {
        model.rows.iter().filter_map(|row| row.choice.as_ref().map(|choice| choice.id.as_str())).collect()
    }

    fn folders() -> FolderMenuProps {
        FolderMenuProps {
            directories: vec!["/Users/me/code/alpha".into(), "/Users/me/code/beta".into(), "/tmp/alpha".into()],
            recent: vec!["/Users/me/code/alpha".into(), "/Users/me/code/beta".into(), "/tmp/alpha".into()],
            value: "/Users/me/code/alpha".into(),
            start_folder: "/Users/me/code/alpha".into(),
            quick_keys: "⌘1".into(),
            ..FolderMenuProps::default()
        }
    }

    fn agent(id: &str, name: &str, role: &str) -> LibraryAgent {
        LibraryAgent { agent: Agent { id: id.into(), name: name.into(), role: role.into(), ..Agent::default() }, ..LibraryAgent::default() }
    }

    fn team(id: &str, name: &str, members: usize) -> Team {
        Team { id: id.into(), input: TeamInput { name: name.into(), members: vec![Default::default(); members], ..TeamInput::default() }, ..Team::default() }
    }

    fn people() -> PersonPickerProps {
        PersonPickerProps {
            agents: vec![agent("a", "Alpha", "role"), agent("b", "Beta", "role")],
            teams: vec![team("p", "Pipeline", 2)],
            disabled: vec![Who::Agent("a".into())],
            ..PersonPickerProps::default()
        }
    }

    fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        let _ = cx;
        col()
            .w_full()
            .h_full()
            .child(folder_menu(app, "folders", |_| folders(), |app, folder, tx| app.act(tx, |desk| desk.set_project(folder))))
            .child(person_picker(
                app,
                "who",
                |_| people(),
                |app, who, tx| {
                    let chosen = match who {
                        Who::Auto => "auto".into(),
                        Who::Agent(id) => format!("agent:{id}"),
                        Who::Pipeline(id) => format!("pipeline:{id}"),
                    };
                    app.act(tx, |desk| desk.set_project(&chosen));
                },
            ))
            .child(el().key("outside").w_full().grow(1.0).on_press(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.set_project("outside"))))
    }

    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        crate::frame(body, app, cx)
    }

    fn runtime() -> Runtime<Snowkite> {
        let (outbox, news) = nowhere();
        let mut rt = Runtime::new(Snowkite::new(outbox, news, None, None), view, (500.0, 400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt
    }

    fn settle(rt: &mut Runtime<Snowkite>) {
        rt.update(|app, tx| {
            crate::poll(app, 1.0, tx);
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    }

    fn click(rt: &mut Runtime<Snowkite>, key: &str) {
        rt.click(key);
        settle(rt);
    }

    fn key(rt: &mut Runtime<Snowkite>, key: Key) {
        rt.key(KeyEvent { key, mods: Mods::default() });
        settle(rt);
    }

    fn external_props(app: &Snowkite) -> FolderPickerProps {
        FolderPickerProps {
            directories: vec!["/Users/me/code/alpha".into(), "/Users/me/code/beta".into()],
            value: app.state.desk.ui().project.clone(),
            placeholder: "Choose a folder".into(),
            field: false,
        }
    }

    fn external_edit(app: &mut Snowkite) -> &mut TextEdit {
        match &mut app.menus.open {
            Some(Open::Picker(open)) if open.key == "external" => &mut open.state.query,
            _ => panic!("the external test edit is not mounted"),
        }
    }

    fn external_change(app: &mut Snowkite, raw: &str, tx: &mut Tx) {
        app.act(tx, |desk| desk.set_project(raw));
    }

    fn external_content() -> Content {
        Content::FolderPicker { props: Rc::new(external_props), edit: Rc::new(external_edit), on_change: Rc::new(external_change) }
    }

    fn external_body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        let edit = match &app.menus.open {
            Some(Open::Picker(open)) if open.key == "external" => &open.state.query,
            _ => panic!("the external test edit is not mounted"),
        };
        col()
            .w_full()
            .h_full()
            .child(folder_picker(app, "external", edit, external_props, external_edit, external_change, cx))
            .child(el().key("external-outside").w_full().grow(1.0).on_press(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.set_project("outside"))))
    }

    fn external_view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        crate::frame(external_body, app, cx)
    }

    fn external_runtime() -> Runtime<Snowkite> {
        let (outbox, news) = nowhere();
        let mut app = Snowkite::new(outbox, news, None, None);
        app.menus.open = Some(Open::Picker(Box::new(OpenPicker {
            key: "external".into(),
            window: None,
            return_to: "external".into(),
            content: external_content(),
            state: PickerState { query: TextEdit::new("/Users/me/code/alpha"), ..PickerState::default() },
            from: None,
        })));
        let mut rt = Runtime::new(app, external_view, (500.0, 400.0), Env::new(true, 1.0));
        rt.update(|app, tx| app.act(tx, |desk| desk.set_project("/Users/me/code/alpha")));
        rt.frame(0.0);
        rt.settle_all();
        rt
    }

    #[test]
    fn the_start_menu_marks_what_is_chosen_and_says_what_is_missing_under_its_rows() {
        let repo = FolderRepo { branch: "main".into(), branches: vec!["main".into(), "next".into()], ..FolderRepo::default() };
        let props = StartMenuProps { repo, points: None, chosen: "branch-next".into() };
        let model = start_model(&props, "");
        assert_eq!(ids(&model), ["branch-main", "branch-next"]);
        assert_eq!(model.rows.iter().filter(|row| row.selected).count(), 1);
        assert!(matches!(start_note(None), Some(Note::Loading(_))));
        assert!(matches!(start_note(Some(&StartPoints { why: Some("no".into()), ..StartPoints::default() })), Some(Note::Problem(why)) if why == "no"));
        assert!(start_note(Some(&StartPoints::default())).is_none());
    }

    #[test]
    fn folder_menu_recents_exclude_the_start_and_browse_is_not_invented() {
        let mut props = folders();
        props.value = "/Users/me/code/beta".into();
        let model = folder_menu_model(&props, "");
        assert_eq!(ids(&model), ["/Users/me/code/beta", "/tmp/alpha", "default"]);
        assert!(!ids(&model).contains(&"browse"));
        assert_eq!(model.rows.iter().filter(|row| row.selected).count(), 1);
        let default = model.rows.iter().filter_map(|row| row.choice.as_ref()).find(|choice| choice.id == "default").unwrap();
        assert_eq!(default.emission, Emission::Folder(String::new()));
    }

    #[test]
    fn folder_menu_search_prepends_a_typed_path_and_emits_home_relative_paths() {
        let mut props = folders();
        props.directories = (0..40).map(|at| format!("/Users/me/code/folder-{at}")).collect();
        let model = folder_menu_model(&props, "/Users/me/code/new");
        assert_eq!(ids(&model).first(), Some(&"typed:/Users/me/code/new"));
        let typed = model.rows.iter().filter_map(|row| row.choice.as_ref()).find(|choice| choice.id.starts_with("typed:")).unwrap();
        assert_eq!(typed.emission, Emission::Folder("~/code/new".into()));
        let searched = folder_menu_model(&props, "folder-");
        assert_eq!(ids(&searched).len(), 30);
    }

    #[test]
    fn arrows_wrap_and_skip_headers_dividers_and_disabled_rows() {
        let mut props =
            PersonPickerProps { agents: vec![agent("a", "Alpha", "role"), agent("b", "Beta", "role")], teams: vec![team("p", "Pipeline", 2)], ..PersonPickerProps::default() };
        props.disabled = vec![Who::Agent("a".into())];
        let model = person_model(&props, "");
        let first = model.rows.iter().position(|row| row.choice.as_ref().is_some_and(|choice| choice.id == "auto")).unwrap();
        assert_eq!(move_active(&model, Some(first), false).and_then(|at| model.rows[at].choice.as_ref()).map(|choice| choice.id.as_str()), Some("agent-b"));
        let last = model.rows.iter().rposition(|row| row.item.is_selectable()).unwrap();
        assert_eq!(move_active(&model, Some(last), true), Some(first));
    }

    #[test]
    fn folder_picker_opens_every_match_then_filters_the_typed_value() {
        let props = FolderPickerProps {
            directories: vec!["/Users/me/code/alpha".into(), "/Users/me/code/beta".into()],
            value: "/Users/me/code/alpha".into(),
            ..FolderPickerProps::default()
        };
        assert_eq!(ids(&folder_picker_model(&props, &props.value, false)).len(), 2);
        let model = folder_picker_model(&props, "beta", true);
        assert_eq!(ids(&model), ["/Users/me/code/beta"]);
        assert_eq!(model.rows[0].choice.as_ref().unwrap().emission, Emission::Folder("~/code/beta".into()));
    }

    #[test]
    fn people_search_labels_and_hints_without_changing_input_order() {
        let props = PersonPickerProps {
            agents: vec![agent("a", "Alpha", "Reviewer"), agent("b", "Beta", "Alpha")],
            teams: vec![team("p", "Pipeline", 2)],
            chosen: Who::Agent("a".into()),
            ..PersonPickerProps::default()
        };
        let model = person_model(&props, "alpha");
        assert_eq!(ids(&model), ["agent-a", "agent-b"]);
        assert!(model.rows.iter().any(|row| row.selected && row.choice.as_ref().is_some_and(|choice| choice.id == "agent-a")));
        let chosen = active_choice(&model, model.rows.iter().position(|row| row.choice.as_ref().is_some_and(|choice| choice.id == "agent-b"))).unwrap();
        assert_eq!(chosen.emission, Emission::Who(Who::Agent("b".into())));
    }

    #[test]
    fn folder_menu_arrows_cross_section_rows_and_enter_emits_the_path() {
        let mut rt = runtime();
        click(&mut rt, "folders-trigger");
        assert!(rt.state.menus.is_open());
        assert!(rt.presented("folders-search").is_some());
        key(&mut rt, Key::Down);
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.state.desk.ui().project, "/tmp/alpha");
        assert!(!rt.state.menus.is_open());
    }

    #[test]
    fn folder_menu_search_and_default_choose_then_close() {
        let mut rt = runtime();
        click(&mut rt, "folders-trigger");
        key(&mut rt, Key::Text("beta".into()));
        assert!(rt.presented("folders-list-option-/Users/me/code/beta").is_some());
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.state.desk.ui().project, "~/code/beta");
        assert!(!rt.state.menus.is_open());

        click(&mut rt, "folders-trigger");
        click(&mut rt, "folders-list-option-default");
        assert_eq!(rt.state.state.desk.ui().project, "");
        assert!(!rt.state.menus.is_open());
    }

    #[test]
    fn people_arrows_skip_disabled_rows_and_webview_press_closes() {
        let mut rt = runtime();
        click(&mut rt, "who-trigger");
        key(&mut rt, Key::Down);
        key(&mut rt, Key::Down);
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.state.desk.ui().project, "agent:b");
        assert!(!rt.state.menus.is_open());

        click(&mut rt, "who-trigger");
        rt.update(|app, tx| app.hear(News::Other(r#"{"openSpace":"pressed"}"#.into()), tx));
        settle(&mut rt);
        assert!(!rt.state.menus.is_open());
    }

    #[test]
    fn outside_press_closes_without_swallowing_the_underlying_action() {
        let mut rt = runtime();
        click(&mut rt, "folders-trigger");
        // clear of the menu, which covers the middle
        rt.pointer_down(480.0, 390.0);
        rt.pointer_up(480.0, 390.0);
        settle(&mut rt);
        assert_eq!(rt.state.state.desk.ui().project, "outside");
        assert!(!rt.state.menus.is_open());
    }

    #[test]
    fn external_folder_focus_selects_the_full_value_and_selection_emits_home_relative() {
        let mut rt = external_runtime();
        let rect = rt.presented("external/value/input").expect("the inner editor").0;
        let (x, y) = (rect[0] + 2.0, rect[1] + rect[3] / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        settle(&mut rt);
        assert!(rt.state.menus.is_open());
        assert!(rt.presented("external-list-content").is_some());
        let edit = match &rt.state.menus.open {
            Some(Open::Picker(open)) => &open.state.query,
            _ => panic!("the external picker is not open"),
        };
        assert_eq!(edit.text, "/Users/me/code/alpha");
        assert_eq!(edit.selected(), "/Users/me/code/alpha");

        key(&mut rt, Key::Text("beta".into()));
        assert_eq!(rt.state.state.desk.ui().project, "beta");
        assert!(rt.presented("external-list-option-/Users/me/code/beta").is_some());
        key(&mut rt, Key::Down);
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.state.desk.ui().project, "~/code/beta");
        assert!(!rt.state.menus.is_open());
    }

    #[test]
    fn external_folder_escape_and_outside_press_close() {
        let mut rt = external_runtime();
        click(&mut rt, "external/value/input");
        key(&mut rt, Key::Escape);
        assert!(!rt.state.menus.is_open());

        click(&mut rt, "external/value/input");
        click(&mut rt, "external-outside");
        assert!(!rt.state.menus.is_open());
        assert_eq!(rt.state.state.desk.ui().project, "outside");
    }
}
