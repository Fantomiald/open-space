//! The Snowkite screen drawn with Rune.
//!
//! What is not drawing is in `snowkite_core`. Here: what the whole screen keeps, how news reaches it, and where each
//! place plugs in. How a screen and a piece of state are written is in native/README.md.

pub mod access;
pub mod bench;
pub mod desktop;
pub mod icons;
pub mod keys;
pub mod kit;
mod memory;
pub mod screens;
pub mod sound;
pub mod theme;

#[cfg(test)]
mod frame_tests;
#[cfg(test)]
pub(crate) mod testing;

use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};

use futures::channel::mpsc::UnboundedReceiver;
use rune::{App, AppSpec, Cx, El, Ime, KeyEvent, PanicReport, SharedWindowSpec, Tx, Waker, col, el, text};
use snowkite_core::Part;
use snowkite_core::help::preferences::{Preferences, Problem};
use snowkite_core::net::link::{Link, News, Outbox};
use snowkite_core::protocol::Message;
use snowkite_core::state::{Change, Effects, State, desk};
use snowkite_core::words::t;

use crate::kit::{Button, Tone};
use crate::screens::window::{out::Out, root::Root, root::open_link};

/// The key of the main window.
pub const MAIN: &str = "main";

/// A piece of the screen. It keeps what is its own in itself, a field of `Snowkite`, and reads the rest there.
/// Every hook does nothing unless the place says otherwise.
pub trait Place {
    fn view(_: &Snowkite, _: &mut Cx<Snowkite>) -> El {
        el()
    }
    /// What it draws over the whole window: a dialog, a menu, a toast. It positions itself.
    fn overlay(_: &Snowkite, _: &mut Cx<Snowkite>) -> Option<El> {
        None
    }
    /// The state changed.
    fn changed(_: &mut Snowkite, _: &Change, _: &mut Tx) {}
    /// A message of the server the state does not read, as it came.
    fn heard(_: &mut Snowkite, _: &str, _: &mut Tx) {}
    /// Once a frame of each window, and after `Snowkite::waker` was called: true when what is shown changed.
    fn poll(_: &mut Snowkite, _: f64, _: &mut Tx) -> bool {
        false
    }
    /// A key no element took: true when it was for this place.
    fn key(_: &mut Snowkite, _: &KeyEvent, _: &mut Tx) -> bool {
        false
    }
    /// What an input method composes, when no text field has the keyboard.
    fn ime(_: &mut Snowkite, _: &Ime, _: &mut Tx) -> bool {
        false
    }
    /// A paste no text field took.
    fn paste(_: &mut Snowkite, _: &str, _: &mut Tx) -> bool {
        false
    }
}

/// A panel there is once per session, several sessions being open side by side and in windows of their own.
pub trait Panel: Place {
    /// What it draws for this session (the room of a run takes the run's id, a message box its draft's).
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El;
}

struct Hooks {
    overlay: fn(&Snowkite, &mut Cx<Snowkite>) -> Option<El>,
    changed: fn(&mut Snowkite, &Change, &mut Tx),
    heard: fn(&mut Snowkite, &str, &mut Tx),
    poll: fn(&mut Snowkite, f64, &mut Tx) -> bool,
    key: fn(&mut Snowkite, &KeyEvent, &mut Tx) -> bool,
    ime: fn(&mut Snowkite, &Ime, &mut Tx) -> bool,
    paste: fn(&mut Snowkite, &str, &mut Tx) -> bool,
}

const fn hooks<P: Place>() -> Hooks {
    Hooks { overlay: P::overlay, changed: P::changed, heard: P::heard, poll: P::poll, key: P::key, ime: P::ime, paste: P::paste }
}

/// Every place there is, once: what it keeps is a field of `Snowkite`, and its hooks are called in this order.
macro_rules! places {
    ($($field:ident: $place:ty),* $(,)?) => {
        pub struct Snowkite {
            /// one for all the windows
            pub state: State,
            pub outbox: Outbox,
            /// the pair link, for what is fetched over HTTP; none in most tests
            pub link: Option<Link>,
            /// `--part`: shown alone
            pub part: Option<Part>,
            /// the server has spoken, and is still there
            pub connected: bool,
            /// draws the next frame, from any thread: set once the app runs
            pub waker: Option<Waker>,
            news: Option<UnboundedReceiver<News>>,
            queue: Sender<News>,
            inbox: Receiver<News>,
            /// where what is open is remembered between two starts; none for a build run without a folder of its own
            memory: Option<memory::Memory>,
            $(pub $field: $place),*
        }

        impl Snowkite {
            pub fn new(outbox: Outbox, news: UnboundedReceiver<News>, link: Option<Link>, part: Option<Part>) -> Self {
                let (queue, inbox) = std::sync::mpsc::channel();
                Self { state: State::default(), outbox, link, part, connected: false, waker: None, news: Some(news), queue, inbox, memory: None, $($field: Default::default()),* }
            }
        }

        const PLACES: &[Hooks] = &[$(hooks::<$place>()),*];
    };
}

places! {
    look: theme::Look,
    // before the shortcuts: Escape closes the file open, not its session
    git_code: screens::git::code::GitCode,
    shortcuts: keys::Shortcuts,
    access: access::Access,
    // first of those drawn over the window: a menu, a dialog, the floating browser go over the mods
    mod_windows: screens::mods::windows::ModWindows,
    menus: screens::menus::Menus,
    marks: screens::shared::marks::Marks,
    media: screens::shared::media::Media,
    filed: screens::shared::filed::Filed,
    notices: screens::notices::Notices,
    notch: screens::notch::Notch,
    terminal: screens::terminal::Terminal,
    browser: screens::browser::Browser,
    computer: screens::computer::Computer,
    simulator: screens::simulator::view::Simulator,
    simulator_eyes: screens::simulator::eyes::SimulatorEyes,
    simulator_settings: screens::simulator::settings::SimulatorSettings,
    simulator_app: screens::simulator::app::SimulatorApp,
    android: screens::simulator::android::Android,
    changes: screens::changes::Changes,
    branches: screens::branches::Branches,
    git_panel: screens::git::panel::GitPanel,
    pull_request: screens::git::pull_request::PullRequest,
    graph: screens::pipelines::graph::Graph,
    room: screens::pipelines::room::Room,
    pipelines: screens::pipelines::page::PipelinesPage,
    sessions: screens::sessions::Sessions,
    rail: screens::rail::Rail,
    thread: screens::conversation::thread::Thread,
    blocks: screens::conversation::blocks::Blocks,
    messages: screens::conversation::message::Messages,
    results: screens::conversation::result::Results,
    message_box: screens::composer::r#box::MessageBox,
    dictation: screens::composer::dictation::Dictation,
    questions: screens::questions::Questions,
    new_session: screens::new_session::NewSession,
    root: Root,
    stack: screens::window::stack::Stack,
    session_window: screens::window::session::SessionWindow,
    tab_bar: screens::window::tabs::TabBar,
    out: Out,
    settings: screens::settings::main::Settings,
    links: screens::settings::links::Links,
    tags: screens::settings::tags::Tags,
    programs: screens::settings::programs::Programs,
    saved: screens::settings::saved::Saved,
    claude: screens::accounts::claude::Claude,
    agents: screens::accounts::agents::Agents,
    automations: screens::automations::board::Automations,
    editor: screens::automations::editor::Editor,
    dashboards: screens::mods::dashboards::Dashboards,
    swarm: screens::swarm::Swarm,
    tools_page: screens::tools::ToolsPage,
    mods_page: screens::mods::page::ModsPage,
    mod_connect: screens::mods::connect::ModConnect,
    files: screens::files::Files,
    claude_views: screens::claude_views::ClaudeViews,
    pages: screens::pages::Pages,
    usage: screens::usage::Usage,
    board: screens::board::Board,
    first_steps: screens::first_steps::FirstSteps,
    tour: screens::tour::Tour,
    // after the dialogs it can be opened over
    palette: screens::palette::Palette,
    project_search: screens::project_search::ProjectFiles,
    // over any other
    sure: screens::shared::sure::Sure,
    onboarding: screens::onboarding::Onboarding,
    aquarium: screens::decoration::aquarium::Aquarium,
    banner: screens::decoration::banner::Banner,
    ground: screens::decoration::ground::Ground,
    main_window: desktop::window::MainWindow,
    background: desktop::background::Background,
    notify: desktop::notify::Notify,
    dock: desktop::dock::Dock,
    saved_keys: desktop::keys::SavedKeys,
    updater: desktop::update::Updater,
    server: desktop::server::Server,
    wsl: desktop::wsl::Wsl,
    claude_pages: desktop::claude_pages::ClaudePages,
    system_files: desktop::files::SystemFiles,
    input: desktop::input::Input,
    web_view: desktop::webview::WebView,
    old_data: desktop::old_data::OldData,
}

impl Snowkite {
    /// Remembers what is open in `folder`, and gives back what was at the last start: before the server speaks.
    pub fn remember(&mut self, folder: &Path) {
        let (memory, problem) = Preferences::open(folder);
        match problem {
            Some(Problem::SetAside(kept)) => desktop::old_data::say(&format!("the damaged preferences are now {}", kept.display())),
            Some(Problem::Unreadable(why)) => desktop::old_data::say(&format!("the preferences cannot be read, nothing will be remembered: {why}")),
            None => {}
        }
        self.state.restore(memory.all().map(|(key, value)| (key.to_owned(), value.clone())).collect());
        self.memory = Some(memory::Memory::new(memory));
    }

    /// Writes all that is left to remember: before the app ends.
    pub fn flush(&mut self) {
        self.memory = None;
    }

    /// What the user does: one of the functions of [`desk::Click`], and the places told what it changed.
    pub fn act<R>(&mut self, tx: &mut Tx, click: impl FnOnce(&mut desk::Click) -> R) -> R {
        let (answer, effects) = self.state.act(click);
        self.apply(effects, tx);
        answer
    }

    /// Shows a session in the place of the one that has the keyboard.
    pub fn show(&mut self, id: &str, tx: &mut Tx) {
        let effects = self.state.show(id);
        self.apply(effects, tx);
    }

    /// Shows a session beside those already there.
    pub fn show_beside(&mut self, id: &str, tx: &mut Tx) {
        let effects = self.state.show_beside(id);
        self.apply(effects, tx);
    }

    pub fn close(&mut self, id: &str, tx: &mut Tx) {
        let effects = self.state.close(id);
        self.apply(effects, tx);
    }

    /// Tells the places what changed and the server what is asked of it.
    fn apply(&mut self, effects: Effects, tx: &mut Tx) {
        for change in &effects.changes {
            match change {
                Change::Desk(desk::Change::Keep(key)) => {
                    if let Some(memory) = &self.memory {
                        memory.keep(key, self.state.remembered(key));
                    }
                }
                Change::Desk(desk::Change::Chime { blocked }) => sound::chime(true, *blocked),
                Change::Desk(desk::Change::ErrorChime) => sound::error_chime(true),
                _ => {}
            }
            for place in PLACES {
                (place.changed)(self, change, tx);
            }
        }
        for message in &effects.send {
            // not there: it is asked again when the server is back
            let _ = self.outbox.send(message);
        }
    }

    /// An error said as the server says one, by the place that shows them.
    fn warn(&mut self, words: &str, tx: &mut Tx) {
        let toast = serde_json::json!({ "t": "toast", "kind": "error", "text": words }).to_string();
        snowkite_core::net::link::news(&toast).for_each(|one| self.hear(one, tx));
    }

    /// Everything that waits: the messages of the server are applied together, so that each change is told once.
    fn hear_all(&mut self, news: impl Iterator<Item = News>, tx: &mut Tx) {
        let mut said = vec![];
        for one in news {
            match one {
                News::Message(message) => said.push(*message),
                other => {
                    self.told(std::mem::take(&mut said), tx);
                    self.hear(other, tx);
                }
            }
        }
        self.told(said, tx);
    }

    /// Messages of the server, heard by the state as one.
    fn told(&mut self, said: Vec<Message>, tx: &mut Tx) {
        if said.is_empty() {
            return;
        }
        self.connected = true;
        for message in &said {
            // the shared state reads them and keeps none
            screens::questions::hear_limits(self, message);
        }
        let effects = self.state.hear_all(&said);
        self.apply(effects, tx);
    }

    fn hear(&mut self, news: News, tx: &mut Tx) {
        match news {
            News::Message(message) => self.told(vec![*message], tx),
            News::Gone => {
                self.connected = false;
                let effects = self.state.lost();
                self.apply(effects, tx);
            }
            News::Refused => {
                self.connected = false;
                let effects = self.state.refused();
                self.apply(effects, tx);
                self.warn(t().common.notices.unpaired, tx);
            }
            News::Unsent(_) => self.warn(t().common.notices.not_connected, tx),
            News::Other(text) => {
                for place in PLACES {
                    (place.heard)(self, &text, tx);
                }
            }
        }
    }
}

/// The app on its main window: what `main` and the tests start.
pub fn app(snowkite: Snowkite) -> App<Snowkite> {
    let mut spec = AppSpec::<Snowkite>::without_init("Snowkite", (1200., 800.), main_view);
    spec.setup = Some(setup);
    spec.poll = Some(poll);
    spec.on_key = Some(key);
    spec.fonts = theme::sizes::FONTS;
    spec.families = theme::sizes::FAMILIES;
    // a panic in one screen must not end the process: the server it started would go with it, turns under way and all
    // a window in sight but not in front: what runs by itself (the lights of what works) is drawn far less often, in
    // every window, where the page pauses it
    theme::dressed(snowkite, |snowkite| spec.with_state(snowkite).on_ime(composed).on_open_url(open_link).recover_panics_with(broken).unfocused_fps(10.0))
}

/// Another window on the same state: `window::out` draws it from its key.
pub fn window_spec(key: impl Into<String>, title: impl Into<String>, size: (f32, f32)) -> SharedWindowSpec<Snowkite> {
    let mut spec = SharedWindowSpec::new(key, title, size, out_view).on_ime(composed);
    spec.poll = Some(places_poll);
    spec.on_key = Some(self::key);
    desktop::window::dress(spec)
}

/// What a window shows in place of a screen that panicked (the page's `ErrorBoundary`): why, and a way back.
fn broken(app: &Snowkite, report: &PanicReport, cx: &mut Cx<Snowkite>) -> El {
    theme::dress(app, cx);
    let (theme, words) = (&app.look.theme, &t().common.error_boundary);
    let c = &theme.colors;
    let said = |words: &str, color| text(words.to_owned()).font(theme::sizes::BODY).color(color).wrap().max_w(440.0).align(rune::Align::Center);
    let reload = Button::new("panic-reload", words.reload).tone(Tone::Primary).on_press(|_: &mut Snowkite, tx: &mut Tx| tx.recover_panic());
    col()
        .key("panic")
        .role("alert")
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .gap(theme::sizes::SPACE_3)
        .padding(theme::sizes::SPACE_6)
        .fill(c.floor)
        .child(text(words.title).font(theme::sizes::HEADING).color(c.text))
        .child(said(words.body, c.text_muted))
        .child(said(report.message(), c.text_muted))
        .child(reload.build(theme))
}

fn setup(app: &mut Snowkite, waker: Waker) {
    app.waker = Some(waker.clone());
    if let Some(news) = app.news.take() {
        pump(news, app.queue.clone(), waker);
    }
}

/// Brings the news to the frame: queued for `poll`, and the window woken.
fn pump(news: UnboundedReceiver<News>, queue: Sender<News>, waker: Waker) {
    std::thread::spawn(move || {
        for one in futures::executor::block_on_stream(news) {
            if queue.send(one).is_err() {
                return;
            }
            waker();
        }
    });
}

/// The main window reads the news, so that every place hears it once; then each place has its turn.
fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
    let waiting: Vec<News> = app.inbox.try_iter().collect();
    // a server this app starts has a link once it listens: had before anything it says is heard
    if let Some(link) = app.server.link() {
        app.link = Some(link);
    }
    let changed = !waiting.is_empty();
    app.hear_all(waiting.into_iter(), tx);
    changed | places_poll(app, now, tx)
}

fn places_poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    for place in PLACES {
        changed |= (place.poll)(app, now, tx);
    }
    changed
}

fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    PLACES.iter().any(|place| (place.key)(app, event, tx))
}

fn composed(app: &mut Snowkite, ime: &Ime, tx: &mut Tx) -> bool {
    PLACES.iter().any(|place| (place.ime)(app, ime, tx))
}

/// Files are dragged over a window, or no longer are.
fn files_over(app: &mut Snowkite, over: bool, tx: &mut Tx) {
    app.simulator_app.files_over(tx.drag_paths().filter(|_| over).unwrap_or_default());
}

fn window_focus(app: &mut Snowkite, focused: bool, tx: &mut Tx) {
    screens::browser::window_focus(app, focused, tx);
    screens::notch::window_focus(app, focused, tx);
}

fn pasted(app: &mut Snowkite, words: &str, tx: &mut Tx) {
    PLACES.iter().any(|place| (place.paste)(app, words, tx));
}

fn main_view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    frame(Root::view, app, cx)
}

fn out_view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    frame(Out::view, app, cx)
}

/// What every window has around what it shows: the paste no field took, and what is drawn over it.
fn frame(view: fn(&Snowkite, &mut Cx<Snowkite>) -> El, app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let window = cx.window_key().unwrap_or(MAIN).to_owned();
    keys::noting_modals(app, &window, || drawn(view, app, cx))
}

fn drawn(view: fn(&Snowkite, &mut Cx<Snowkite>) -> El, app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    // first: the view reads its size and its motion
    theme::dress(app, cx);
    kit::over::cover_dialogs(screens::shared::sure::is_open(app, cx.window_key()));
    let body = view(app, cx);
    // a paste with no text field focused is heard by the root only
    let mut window = col()
        .w_full()
        .h_full()
        .instant_changes()
        .fill(app.look.theme.colors.floor)
        .on_paste(pasted)
        .on_pointer_move_local(screens::composer::r#box::pointer_moved)
        .on_drop_hover_within(files_over)
        .on_window_focus(window_focus)
        .child(app.look.floor())
        .child(body);
    for place in PLACES {
        if let Some(over) = (place.overlay)(app, cx) {
            window = window.child(over);
        }
    }
    window
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lights run as long as something works: a window in sight but not in front draws them far less often. Rune ignores
    /// the cap without a screen, so what is asked of it is read back.
    #[test]
    fn a_window_that_is_not_in_front_draws_less_often() {
        let (outbox, news) = testing::nowhere();
        let asked = app(Snowkite::new(outbox, news, None, None)).unfocused_period;
        assert_eq!(asked, Some(std::time::Duration::from_millis(100)));
    }
}
