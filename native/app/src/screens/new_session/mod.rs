//! Starting a new session (`src/command/Launcher.tsx`): what to do, where, on what, and the old conversations of the
//! folder to go on with. It shows when no session is open, and beside the open ones when it is asked for.

use std::cell::Cell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use rune::{Cx, El, TextEdit, Tx};
use serde_json::json;
use snowkite_core::help::format::age;
use snowkite_core::protocol::{ClientMessage, Conversation, Effort, PermissionMode, Ticket};
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::state::desk::{self, NewSessionDraft, SwarmPanel, ToastKind};
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::list::starts::{StartFrom, issue_ticket};
use snowkite_core::state::store::{Connection, drafts::LAUNCHER_DRAFT};
use snowkite_core::state::{Change, State};
use snowkite_core::words::t;

use crate::screens::composer::r#box::{self as message_box, Attached};
use crate::screens::composer::dictation;
use crate::screens::menus::{AUTO, TuneChange, Tuned, Who};
use crate::screens::window::tabs;
use crate::{MAIN, Place, Snowkite};

mod choice;
#[cfg(test)]
mod tests;
mod view;

use choice::Choice;
pub use view::launcher;

/// The field, for `tx.focus`.
pub const FIELD: &str = "launcher-field";
/// The computer the last session was started on, under the page's key.
const MACHINE: &str = "launch-machine";
/// In seconds: a folder or words are asked about once their typing rests.
const REST: f64 = 0.25;

/// What the settings say a session starts with, until something else is chosen here.
#[derive(Clone, Default, PartialEq)]
struct Settings {
    model: String,
    effort: Option<Effort>,
    mode: PermissionMode,
}

/// Something typed for one folder, on one computer (its `place_of`).
type For<T> = Option<(String, T)>;

/// Everything chosen, forgotten when the launcher goes; the words typed and the computer stay.
#[derive(Default)]
struct Chosen {
    who: Who,
    /// the computer it was picked on, and the folder
    folder: (Option<String>, String),
    settings: Settings,
    /// the settings of the computer, as they were last taken over
    followed: Option<(Option<String>, Settings)>,
    ultracode: bool,
    fast: bool,
    account: Option<String>,
    provider: Option<String>,
    /// the model of an agent, for that agent alone
    agent_model: Option<(String, String)>,
    agent_options: BTreeMap<String, BTreeMap<String, String>>,
    resume: Option<String>,
    isolated: For<bool>,
    from: For<StartFrom>,
    all_shown: bool,
    everywhere: bool,
    /// what the session is for
    ticket: Option<Ticket>,
}

/// A question for the server that waits for the typing to rest.
#[derive(Default)]
struct Asking<K> {
    about: Option<K>,
    due: Option<f64>,
}

impl<K: PartialEq> Asking<K> {
    /// True when it is about something else than before. `may`: whether it can be asked now.
    fn about(&mut self, about: K, may: bool, tx: &mut Tx) -> bool {
        if self.about.as_ref() == Some(&about) {
            return false;
        }
        self.about = Some(about);
        self.due = may.then(|| tx.clock() + REST);
        if let Some(due) = self.due {
            tx.wake_at(due);
        }
        true
    }

    fn is_due(&mut self, tx: &Tx) -> bool {
        self.due.take_if(|due| tx.clock() >= *due).is_some()
    }
}

/// What a folder's conversations depend on: the folder, the words looked for, what the session runs on.
type Looked = (String, String, bool, bool, bool);

/// What left with a session of this computer, until it shows: a start refused gives it back.
struct Sent {
    text: String,
    resume: Option<String>,
    who: Who,
    /// the sessions there were
    known: HashSet<String>,
    files: Attached,
}

#[derive(Default)]
pub struct NewSession {
    edit: TextEdit,
    /// words to find in the conversations of the folder
    find: TextEdit,
    /// its field has the keyboard: it is wider
    finding: bool,
    chosen: Chosen,
    shown: bool,
    /// it was drawn since it shows: a request is for its field, and stays asked until there is one
    drawn: Cell<bool>,
    /// the state is as it was when this last followed it
    followed: bool,
    repo: Asking<(String, u64)>,
    conversations: Asking<(Looked, u64)>,
    /// by machine, what it lets sessions work in, and whether it can be reached
    directories: Asking<(Option<String>, Vec<String>, u64)>,
    /// the words sent to a machine and the numbers of the files: taken away once its session shows, the words if
    /// they are still these
    asked: Option<(String, Vec<u64>)>,
    sent: Option<Sent>,
}

/// Whether the launcher is on screen.
fn shown(state: &State) -> bool {
    let ui = state.desk.ui();
    ui.launcher_open || ui.swarm_panel() == Some(SwarmPanel::New) || state.desk.shown().is_empty() && ui.columns.is_empty() && !ui.sessions_covered()
}

/// Writes the words of the field, and keeps them for the next start of the app.
fn write(app: &mut Snowkite, words: &str, tx: &mut Tx) {
    if app.new_session.edit.text != words {
        app.new_session.edit.replace_text(words);
    }
    keep(app, tx);
}

/// Keeps what is typed for the next start.
pub fn keep(app: &mut Snowkite, tx: &mut Tx) {
    let effects = app.state.write_draft(LAUNCHER_DRAFT, &app.new_session.edit.text);
    app.apply(effects, tx);
}

/// The field, for the lists of the message box.
pub fn field(app: &Snowkite) -> &TextEdit {
    &app.new_session.edit
}

pub fn field_mut(app: &mut Snowkite) -> &mut TextEdit {
    &mut app.new_session.edit
}

/// What dictation writes into: the words stay when the launcher goes.
fn dictated() -> dictation::Field {
    let write = |app: &mut Snowkite, words: &str, caret, tx: &mut Tx| {
        let edit = &mut app.new_session.edit;
        // an undo away, unlike `replace_text`
        edit.set_selection(0, edit.text.len());
        edit.insert(words);
        edit.set_caret(caret);
        keep(app, tx);
    };
    dictation::Field {
        id: LAUNCHER_DRAFT.to_owned(),
        form: "launcher-box".to_owned(),
        edit: Rc::new(|app| Some(field(app))),
        write: Rc::new(write),
        // its text is always there
        keep: Rc::new(|_, _, _| {}),
        send: Rc::new(start),
        focus: Rc::new(|_, tx| tx.focus(FIELD, false)),
    }
}

/// The computer picked; none: this one.
pub fn computer(app: &Snowkite) -> Option<String> {
    Choice::of(app).machine.map(str::to_owned)
}

/// The folder, the computer and the agent a session would start on, for what the field offers.
pub fn offering(app: &Snowkite) -> (String, Option<String>, String) {
    let now = Choice::of(app);
    (now.cwd.to_owned(), now.machine.map(str::to_owned), now.provider)
}

/// The account a session would start on.
pub fn account(app: &Snowkite) -> String {
    Choice::of(app).account()
}

fn choose_machine(app: &mut Snowkite, machine: &str, tx: &mut Tx) {
    app.act(tx, |desk| desk.keep(MACHINE, json!(machine)));
    let kept = std::mem::take(&mut app.new_session.chosen);
    // a branch, a folder or an account is told apart by its computer, or is no matter on another one
    app.new_session.chosen = Chosen { who: AUTO, provider: None, agent_model: None, agent_options: BTreeMap::new(), resume: None, all_shown: false, ..kept };
    app.new_session.find.clear();
    app.new_session.followed = false;
}

fn choose_who(app: &mut Snowkite, who: Who) {
    if let Who::Agent(id) = &who
        && let Some(agent) = app.state.teams.agents().iter().find(|each| &each.agent.id == id)
    {
        let settings = &mut app.new_session.chosen.settings;
        if !agent.agent.model.is_empty() {
            settings.model.clone_from(&agent.agent.model);
        }
        if !agent.agent.effort.as_str().is_empty() {
            settings.effort = Some(agent.agent.effort.clone());
        }
    }
    app.new_session.chosen.who = who;
    app.new_session.followed = false;
}

/// Where a session of its own starts; an issue is what it is for, written in the empty field.
fn start_from(app: &mut Snowkite, from: StartFrom, tx: &mut Tx) {
    if let StartFrom::Issue { number, title, url } = &from {
        app.new_session.chosen.from = None;
        app.new_session.chosen.ticket = Some(issue_ticket(*number, title, url));
        if app.new_session.edit.text.trim().is_empty() {
            write(app, &format!("{title}\n{url}"), tx);
        }
        tx.focus(FIELD, false);
        return;
    }
    let place = Choice::of(app).place();
    app.new_session.chosen.from = Some((place, from));
}

fn tune(app: &mut Snowkite, tuned: Tuned) {
    let now = Choice::of(app);
    let provider = now.provider.clone();
    let on_agent = now.on_agent();
    let can = |capability| provider_can(Some(&provider), capability);
    let chosen = &mut app.new_session.chosen;
    match tuned {
        Tuned::Account(account) => chosen.account = Some(account),
        Tuned::Provider(next) => {
            if next != "claude" {
                chosen.resume = None;
            }
            (chosen.provider, chosen.agent_model) = (Some(next), None);
        }
        Tuned::Change(TuneChange { model, effort, ultracode, fast_mode, permission_mode, options }) => {
            match model {
                Some(model) if on_agent => chosen.agent_model = Some((provider.clone(), model)),
                Some(model) => chosen.settings.model = model,
                None => {}
            }
            if let Some(effort) = effort.filter(|_| can(Capability::Effort)) {
                chosen.settings.effort = Some(effort).filter(|effort| !effort.as_str().is_empty());
            }
            if let Some(on) = ultracode.filter(|_| can(Capability::Ultracode)) {
                chosen.ultracode = on;
            }
            if let Some(on) = fast_mode.filter(|_| can(Capability::FastMode)) {
                chosen.fast = on;
            }
            if let Some(mode) = permission_mode {
                chosen.settings.mode = mode;
            }
            if let Some(options) = options.filter(|_| on_agent) {
                chosen.agent_options.entry(provider).or_default().extend(options);
            }
        }
    }
    app.new_session.followed = false;
}

fn pick_conversation(app: &mut Snowkite, id: &str, provider: &str, tx: &mut Tx) {
    if Choice::of(app).provider != provider {
        (app.new_session.chosen.provider, app.new_session.chosen.agent_model) = (Some(provider.to_owned()), None);
    }
    let resume = &mut app.new_session.chosen.resume;
    if resume.as_deref() == Some(id) {
        *resume = None;
        return;
    }
    *resume = Some(id.to_owned());
    tx.focus(FIELD, false);
}

/// A "/" at the start of the words, a "@" at their end.
fn insert(app: &mut Snowkite, mark: char, tx: &mut Tx) {
    let text = &app.new_session.edit.text;
    let next = match mark {
        '/' if text.starts_with('/') => text.clone(),
        '/' => format!("/{text}"),
        _ if text.is_empty() || text.ends_with(char::is_whitespace) => format!("{text}{mark}"),
        _ => format!("{text} {mark}"),
    };
    write(app, &next, tx);
    tx.focus(FIELD, false);
}

/// The quotes left with the message.
fn clear_quotes(app: &mut Snowkite, tx: &mut Tx) {
    let ((), effects) = app.state.edit(|state, effects| state.thread.quotes.clear(LAUNCHER_DRAFT, effects));
    app.apply(effects, tx);
}

/// It left: the launcher is as new.
fn done(app: &mut Snowkite, tx: &mut Tx) {
    write(app, "", tx);
    clear_quotes(app, tx);
    (app.new_session.chosen.resume, app.new_session.chosen.who) = (None, AUTO);
}

fn start(app: &mut Snowkite, tx: &mut Tx) {
    let now = Choice::of(app);
    if !now.ready() {
        return;
    }
    if let Some(why) = now.away.is_some().then(|| now.why_away()) {
        app.act(tx, |desk| desk.toast(ToastKind::Error, &why));
        return;
    }
    if now.cwd.is_empty() {
        return;
    }
    // both as they are sent: a start refused gives the quotes back in the words
    let (text, message) = (app.new_session.edit.text.clone(), now.message());
    if let Some(team) = now.team.map(|team| team.id.clone()) {
        if app.state.store.connection() == Connection::Live {
            let (sent, effects) = app.state.launch_team(&team, &message, None);
            app.apply(effects, tx);
            if sent {
                done(app, tx);
            }
        }
        return;
    }
    let (mut options, machine) = (now.options(), now.machine.map(str::to_owned));
    let on_machine = machine.is_some();
    (options.extras.images, options.extras.files) = app.message_box.attached(LAUNCHER_DRAFT);
    // the words stay when they could not leave (too long, not connected)
    if !app.act(tx, |desk| desk.create(options, machine)) {
        return;
    }
    if on_machine {
        app.new_session.asked = Some((text, app.message_box.numbers(LAUNCHER_DRAFT)));
        return;
    }
    let files = app.message_box.detach(LAUNCHER_DRAFT);
    let known = app.state.sessions().iter().map(|session| session.id.clone()).collect();
    app.new_session.sent = Some(Sent { text: message, resume: app.new_session.chosen.resume.clone(), who: app.new_session.chosen.who.clone(), known, files });
    done(app, tx);
}

/// A session on what the settings say, in a folder of the computer picked. False when it could not leave.
pub fn start_in(app: &mut Snowkite, folder: &str, words: &str, tx: &mut Tx) -> bool {
    let (settings, computer) = (Choice::of(app).settings(), computer(app));
    let kept = std::mem::replace(&mut app.new_session.chosen, Chosen { folder: (computer, folder.to_owned()), settings, ..Chosen::default() });
    let now = Choice::of(app);
    let (mut options, machine) = (now.options(), now.machine.map(str::to_owned));
    app.new_session.chosen = kept;
    options.extras.text = Some(words.to_owned());
    app.act(tx, |desk| desk.create(options, machine))
}

/// How long ago, as the conversations say it.
pub fn said_age(at: f64) -> String {
    age(&Words, choice::now() - at as i64)
}

/// Goes on with a conversation started elsewhere, on this computer.
pub fn resume(app: &mut Snowkite, conversation: Conversation, tx: &mut Tx) -> bool {
    let settings = Choice::of(app).settings();
    let folder = conversation.cwd.unwrap_or_default();
    let kept = std::mem::replace(&mut app.new_session.chosen, Chosen { folder: (None, folder.clone()), settings, ..Chosen::default() });
    let mut options = Choice::of(app).options();
    app.new_session.chosen = kept;
    options.cwd = folder;
    options.extras.text = None;
    options.extras.provider = conversation.provider;
    options.extras.provider_model = None;
    options.extras.resume_id = Some(conversation.id);
    app.act(tx, |desk| desk.create(options, None))
}

/// What was asked of this computer did not start, or nobody can say: it is in the field again, before what was typed
/// since.
fn give_back(app: &mut Snowkite, tx: &mut Tx) {
    let Some(sent) = &app.new_session.sent else { return };
    if app.state.sessions().iter().any(|session| session.machine.is_none() && !sent.known.contains(&session.id)) {
        app.new_session.sent = None;
        return;
    }
    let cut = app.state.store.connection() != Connection::Live;
    if app.state.desk.ui().awaiting_new && !cut {
        return;
    }
    let Some(sent) = app.new_session.sent.take() else { return };
    let since = app.new_session.edit.text.trim();
    let words = if since.is_empty() || sent.text.trim().is_empty() { format!("{}{since}", sent.text) } else { format!("{}\n\n{since}", sent.text) };
    write(app, &words, tx);
    app.message_box.reattach(LAUNCHER_DRAFT, sent.files);
    let chosen = &mut app.new_session.chosen;
    chosen.resume = chosen.resume.take().or(sent.resume);
    if chosen.who == AUTO {
        chosen.who = sent.who;
    }
    if cut {
        let words = &t().composer.launcher;
        app.act(tx, |desk| desk.toast(ToastKind::Error, &(words.may_not_have_started)(words.this_computer)));
    }
}

/// The session just asked for has opened in the launcher's place: the keyboard goes to it, and not back to the session it
/// came from, which would be selected again. Someone who went on elsewhere meanwhile keeps it.
fn hand_over(app: &Snowkite, tx: &mut Tx) {
    if let Some(id) = app.state.opened().filter(|_| tx.focus_within("launcher") && !shown(&app.state)) {
        tabs::focus_session(app, id, tx);
    }
}

/// A request for a new session (its shortcut, the palette, the list) lands here.
fn take_request(app: &mut Snowkite, draft: NewSessionDraft, tx: &mut Tx) {
    let path = [draft.resume_in, draft.folder].into_iter().flatten().find(|path| !path.is_empty());
    // the one already picked keeps what was chosen on it
    if (path.is_some() || draft.machine.is_some()) && draft.machine != computer(app) {
        choose_machine(app, draft.machine.as_deref().unwrap_or_default(), tx);
    }
    if let Some(path) = path {
        app.new_session.chosen.folder = (draft.machine, path);
    }
    if let Some(command) = draft.command.filter(|command| !command.is_empty()) {
        write(app, &command, tx);
        app.new_session.chosen.ticket = draft.ticket;
    }
    tx.focus_when_shown(FIELD, false);
    app.act(tx, |desk| desk.open_new_session(None));
}

/// Takes over what changed in the state, and asks the server what the launcher shows.
fn follow(app: &mut Snowkite, tx: &mut Tx) {
    give_back(app, tx);
    let on = shown(&app.state);
    if on != app.new_session.shown {
        app.new_session.shown = on;
        app.new_session.drawn.set(false);
        app.new_session.chosen = Chosen::default();
        app.new_session.find.clear();
        app.new_session.repo = Asking::default();
        app.new_session.conversations = Asking::default();
        app.new_session.directories = Asking::default();
        let kept = app.state.store.drafts().read(LAUNCHER_DRAFT).to_owned();
        if on && app.new_session.edit.text != kept {
            app.new_session.edit.replace_text(&kept);
        }
    }
    if !on {
        return;
    }
    if app.new_session.drawn.get()
        && let Some(draft) = app.state.desk.ui().new_session.clone()
    {
        take_request(app, draft, tx);
    }
    message_box::follow_computer(app, tx);
    // the settings come with the server's greeting, maybe after the launcher showed
    let now = Choice::of(app);
    let settings = (now.machine.map(str::to_owned), now.settings());
    if app.new_session.chosen.followed.as_ref() != Some(&settings) {
        app.new_session.chosen.settings = settings.1.clone();
        app.new_session.chosen.followed = Some(settings);
    }
    let now = Choice::of(app);
    // 0 while the server or the machine is not there: once back, it is asked again
    let reach = if now.away.is_some() || app.state.store.connection() != Connection::Live { 0 } else { now.reach() };
    let there = reach != 0;
    let (place, may) = (now.place(), there && !now.cwd.is_empty());
    let (team, lists) = (now.team.is_some(), now.lists_conversations());
    let machine = now.machine.map(str::to_owned);
    // the page asks again as the folders a session may work in change
    let roots = app.state.store.home(now.machine).roots.clone();
    let about = (place.clone(), now.query.to_owned(), lists, now.everywhere(), team);
    let new_session = &mut app.new_session;
    new_session.repo.about((place, reach), may, tx);
    let before = new_session.conversations.about.as_ref().map(|(about, _)| about.clone());
    if new_session.conversations.about((about.clone(), reach), may && lists, tx) && before.is_some_and(|before| before != about) {
        new_session.chosen.resume = None;
    }
    if new_session.directories.about((machine.clone(), roots, reach), false, tx) && there {
        app.act(tx, |desk| desk.send(&ClientMessage::Directories { machine }));
    }
}

/// Asks what has waited long enough.
fn ask(app: &mut Snowkite, tx: &mut Tx) {
    let (repo, conversations) = (app.new_session.repo.is_due(tx), app.new_session.conversations.is_due(tx));
    if !repo && !conversations {
        return;
    }
    let now = Choice::of(app);
    let (cwd, machine, query, everywhere) = (now.cwd.to_owned(), now.machine.map(str::to_owned), now.query.to_owned(), now.everywhere());
    app.act(tx, |desk| {
        if repo {
            desk.send(&ClientMessage::FolderInfo { cwd: cwd.clone(), machine: machine.clone() });
        }
        if conversations {
            desk.send(&ClientMessage::Conversations { cwd, query: Some(query).filter(|query| !query.is_empty()), machine, everywhere });
        }
    });
}

impl Place for NewSession {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        launcher(app, None, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        app.new_session.followed = false;
        let opened = |sent: &Sent| app.state.opened().is_some_and(|id| !sent.known.contains(id));
        if *change == Change::Desk(desk::Change::Dialogs) && app.new_session.sent.as_ref().is_some_and(opened) {
            hand_over(app, tx);
        }
        if *change == Change::Desk(desk::Change::Started) {
            hand_over(app, tx);
            // what left with it, and nothing written since
            if let Some((asked, files)) = app.new_session.asked.take() {
                app.message_box.remove_files(LAUNCHER_DRAFT, &files);
                clear_quotes(app, tx);
                if asked == app.new_session.edit.text {
                    write(app, "", tx);
                }
            }
            (app.new_session.chosen.resume, app.new_session.chosen.who) = (None, AUTO);
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        if tx.window_key().unwrap_or(MAIN) != MAIN {
            return false;
        }
        let requested = app.new_session.drawn.get() && app.state.desk.ui().new_session.is_some();
        let stale = !std::mem::replace(&mut app.new_session.followed, true) || requested;
        if stale {
            follow(app, tx);
        }
        ask(app, tx);
        stale
    }
}
