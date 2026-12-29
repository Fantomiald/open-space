//! What every area shares: the settings, the pages connected, and who is told what.

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use shared::accounts::app::DEFAULT_MAX_LIVE;
use shared::lists::app_preferences::wants_news;
use shared::lists::redact::{Redactor, mask_known};
use shared::types::{AppUpdate, AttentionKind, ClaudeDefaults, ClaudeInfo, LogEntry, LogLevel, LogSource, OwnMessage, ServerMessage, SessionInfo, ToastKind};

use super::App;
use crate::base::config::Config;
use crate::base::environment::{Environment, build_claude_environment};
use crate::base::launched::Before;
use crate::base::server_log::{self, Level, MAX_SERVER_LOG, ServerLog, ServerLogOptions, Source};
use crate::claude::asides::{AsideRunner, ResultWriter, Tagger, Titler, create_aside_runner, create_result_writer, create_tagger, create_titler};
use crate::claude::process::{CatalogProbe, ClaudeBinary, ProcessFactory, create_catalog_probe, create_process_factory};
use crate::devices::linked::computer_scope::{Caller, To, fan_out, shown_to};
use crate::devices::push::notifier::{notify, notify_text, tell_desk};
use crate::files::guard::paths::real_path;
use crate::keys::app_port::AppPort;
use crate::settings::agents::Agents;
use crate::settings::crew::Crew;
use crate::settings::preferences::Settings;
use crate::web::http::Client;
use crate::web::security::{AccessPolicy, Principal};

/// The installed Claude Code, and everything that runs it.
pub struct Claude {
    pub binary: ClaudeBinary,
    pub spawn: ProcessFactory,
    pub probe: CatalogProbe,
    pub aside: AsideRunner,
    pub tagger: Tagger,
    pub result_writer: ResultWriter,
    pub titler: Titler,
}

/// What a page last said of itself.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Presence {
    /// it is in front
    pub active: bool,
    /// when its user last touched it (a browser of this computer only), 0 for never
    pub input_at: i64,
}

/// An open WebSocket, and who it is: a browser of this computer, or a linked device.
pub struct Page {
    pub id: u64,
    pub client: Client,
    pub caller: Caller,
    /// where it comes from, for Settings > Devices
    pub address: String,
    pub presence: Cell<Option<Presence>>,
    /// it has Settings > Logs open
    pub reads_log: Cell<bool>,
    /// it is open in a web browser, not in the app
    pub in_browser: Cell<bool>,
}

impl Page {
    /// a linked computer, not a phone
    pub fn computer(&self) -> bool {
        matches!(self.caller, Caller::Device { computer: true, .. })
    }

    pub fn is_master(&self) -> bool {
        matches!(self.caller, Caller::Master)
    }

    pub fn device_id(&self) -> Option<&str> {
        match &self.caller {
            Caller::Master => None,
            Caller::Device { device_id, .. } => Some(device_id),
        }
    }
}

/// What the hub is made of, read once at startup.
pub struct Started {
    pub env: Environment,
    pub home: String,
    /// the compiled UI's version: an open tab reloads itself when it changes
    pub build: String,
    /// only the bridge: Vite serves the page
    pub dev: bool,
    pub config: Config,
    pub settings: Settings,
    pub crew: Crew,
    pub agents: Agents,
    pub claude_defaults: ClaudeDefaults,
    pub policy: AccessPolicy,
    pub app_port: Option<Rc<AppPort>>,
}

pub struct Hub {
    app: Weak<App>,
    pub env: Environment,
    pub home: String,
    pub version: String,
    pub build: String,
    pub dev: bool,
    /// this run of the server, told to a linked computer (hello.boot): what it sent to another run is not sent again
    pub boot: String,
    /// who may call (Host, Origin, cookie), with the secret the keys of the addresses come from
    pub policy: Rc<RefCell<AccessPolicy>>,
    config: RefCell<Rc<Config>>,
    /// Snowkite's own folders as the server started with them (the mods)
    own_roots: Vec<PathBuf>,
    pub settings: RefCell<Settings>,
    pub crew: RefCell<Crew>,
    pub agents: RefCell<Agents>,
    pub claude_defaults: RefCell<ClaudeDefaults>,
    claude: RefCell<Option<Rc<Claude>>>,
    pub app_port: Option<Rc<AppPort>>,
    /// a new Snowkite the desktop app found, as it last said
    pub app_update: RefCell<Option<AppUpdate>>,
    /// the webhooks' own port, once it listens
    pub hooks_port: Cell<Option<u32>>,
    pub before: Cell<Before>,
    pub server_log: ServerLog,
    pages: RefCell<Vec<Rc<Page>>>,
    next_page: Cell<u64>,
    /// set once a stop signal arrived: no new message is handled, no new process starts
    stopping: Cell<bool>,
}

fn log_entry(entry: &server_log::LogEntry) -> LogEntry {
    LogEntry {
        at: (entry.at as f64).into(),
        level: match entry.level {
            Level::Error => LogLevel::Error,
            Level::Info => LogLevel::Info,
        },
        source: match entry.source {
            Source::Server => LogSource::Server,
            Source::Toast => LogSource::Toast,
        },
        text: entry.text.clone(),
    }
}

impl Hub {
    pub(super) fn new(app: Weak<App>, started: Started) -> Rc<Self> {
        let server_log = ServerLog::new(ServerLogOptions {
            known: {
                let app = app.clone();
                Box::new(move || app.upgrade().map(|app| app.known_secrets()).unwrap_or_default())
            },
            redactor: Box::new(|known, home| {
                let redactor = Redactor::new(known, Some(home));
                Box::new(move |text| redactor.redact(text))
            }),
            home: started.home.clone(),
            on_add: Some({
                let app = app.clone();
                Box::new(move |entry| {
                    if let Some(app) = app.upgrade() {
                        let readers: Vec<_> = app.hub.pages().into_iter().filter(|page| page.reads_log.get()).collect();
                        app.hub.send_to(&readers, OwnMessage::LogEntry { entry: log_entry(entry) }, To::All);
                    }
                })
            }),
            now: Box::new(crate::base::now_ms),
            max: MAX_SERVER_LOG,
        });
        Rc::new(Self {
            app,
            env: started.env,
            home: started.home,
            version: crate::version(),
            build: started.build,
            dev: started.dev,
            boot: crate::agents::specs::limit_question::random_id(),
            policy: Rc::new(RefCell::new(started.policy)),
            own_roots: started.config.own_roots.clone(),
            config: RefCell::new(Rc::new(started.config)),
            settings: RefCell::new(started.settings),
            crew: RefCell::new(started.crew),
            agents: RefCell::new(started.agents),
            claude_defaults: RefCell::new(started.claude_defaults),
            claude: RefCell::default(),
            app_port: started.app_port,
            app_update: RefCell::default(),
            hooks_port: Cell::default(),
            before: Cell::default(),
            server_log,
            pages: RefCell::default(),
            next_page: Cell::default(),
            stopping: Cell::default(),
        })
    }

    /// The areas, for one that needs another. None once the server is gone.
    pub fn app(&self) -> Option<Rc<App>> {
        self.app.upgrade()
    }

    // ── settings ──
    /// Read at each use: the settings change the roots and the number of live sessions.
    pub fn config(&self) -> Rc<Config> {
        self.config.borrow().clone()
    }

    /// The roots and the live sessions: the environment's when it set them, else what the settings say now.
    pub fn apply_settings(&self) {
        let mut config = (*self.config()).clone();
        let settings = self.settings.borrow();
        if !config.roots_locked {
            config.roots = settings.preferences.roots.iter().map(PathBuf::from).filter(|root| root.exists()).collect();
        }
        // the mods' folder, and the one the user chose for the worktrees: sessions run there too
        config.own_roots.clone_from(&self.own_roots);
        let worktrees = &settings.preferences.worktrees_folder;
        if !worktrees.is_empty() {
            match std::fs::create_dir_all(worktrees).and_then(|()| real_path(Path::new(worktrees))) {
                Ok(folder) => config.own_roots.push(folder),
                Err(error) => eprintln!("Snowkite: cannot use the worktrees' folder {worktrees}: {error}"),
            }
        }
        if !config.max_live_locked {
            config.max_live = settings.preferences.max_live.as_ref().map_or(DEFAULT_MAX_LIVE.into(), |max| max.0 as u64);
        }
        *self.config.borrow_mut() = Rc::new(config);
    }

    // ── Claude Code ──
    pub fn claude(&self) -> Option<Rc<Claude>> {
        self.claude.borrow().clone()
    }

    /// Claude Code as found now: the next sessions run it.
    pub fn set_claude(&self, binary: ClaudeBinary) {
        let environment = build_claude_environment(&self.env, &self.config().passthrough);
        let claude = Claude {
            spawn: create_process_factory(binary.clone(), environment.clone()),
            probe: create_catalog_probe(binary.clone(), environment.clone()),
            aside: create_aside_runner(binary.clone(), environment.clone()),
            tagger: create_tagger(binary.clone(), environment.clone()),
            result_writer: create_result_writer(binary.clone(), environment.clone()),
            titler: create_titler(binary.clone(), environment),
            binary,
        };
        *self.claude.borrow_mut() = Some(Rc::new(claude));
    }

    pub fn claude_info(&self) -> ClaudeInfo {
        match self.claude() {
            Some(claude) => ClaudeInfo { found: true, version: Some(claude.binary.version.clone()), path: Some(claude.binary.path.clone()) },
            None => ClaudeInfo { found: false, version: None, path: None },
        }
    }

    // ── the pages ──
    pub(super) fn join(&self, client: Client, caller: &Principal, computer: bool, address: String) -> Rc<Page> {
        let caller = match caller {
            Principal::Master => Caller::Master,
            Principal::Device { device_id } => Caller::Device { device_id: device_id.clone(), computer },
        };
        self.next_page.set(self.next_page.get() + 1);
        let page = Rc::new(Page { id: self.next_page.get(), client, caller, address, presence: Cell::default(), reads_log: Cell::default(), in_browser: Cell::default() });
        self.pages.borrow_mut().push(page.clone());
        page
    }

    /// The page is no longer one: what was on its way from it is not run.
    pub fn leave(&self, page: &Page) {
        self.pages.borrow_mut().retain(|each| each.id != page.id);
    }

    pub fn pages(&self) -> Vec<Rc<Page>> {
        self.pages.borrow().clone()
    }

    pub fn connected(&self, page: &Page) -> bool {
        self.pages.borrow().iter().any(|each| each.id == page.id)
    }

    /// The pages of this computer in front: what is on this screen is theirs to show.
    pub fn pages_in_front(&self) -> Vec<Rc<Page>> {
        self.pages().into_iter().filter(|page| page.presence.get().is_some_and(|presence| presence.active)).collect()
    }

    pub fn page_in_front(&self) -> bool {
        !self.pages_in_front().is_empty()
    }

    // ── who is told what ──
    /// A message about to be sent (once per send): a toast leaves with the keys it might name masked (those of 4
    /// characters or more: shorter ones would hide ordinary words) and is kept once for Settings > Logs.
    fn outgoing(&self, message: OwnMessage) -> ServerMessage {
        let message = match message {
            OwnMessage::Toast { kind, text, r#ref, back } => {
                let known = self.app().map(|app| app.known_secrets()).unwrap_or_default();
                let level = match kind {
                    ToastKind::Error => Level::Error,
                    _ => Level::Info,
                };
                self.server_log.add_with(level, Source::Toast, &text, true, Some(&known));
                let text = mask_known(&text, &known, false);
                OwnMessage::Toast { kind, text, r#ref, back }
            }
            other => other,
        };
        ServerMessage { message, machine: None }
    }

    /// Answers one page, what it may see of it.
    pub fn send(&self, page: &Page, message: OwnMessage) {
        if let Some(text) = self.shown(page, message) {
            page.client.answer(text);
        }
    }

    /// The same for what keeps coming, a terminal's output: a page that does not read it is cut off.
    pub fn stream(&self, page: &Page, message: OwnMessage) {
        if let Some(text) = self.shown(page, message) {
            page.client.send(text);
        }
    }

    fn shown(&self, page: &Page, message: OwnMessage) -> Option<String> {
        let message = self.outgoing(message);
        let permissions = self.settings.borrow().preferences.device_permissions.clone();
        shown_to(&page.caller, &message, &permissions).map(|shown| crate::base::json::stringify(shown.as_ref()))
    }

    /// Tells these pages, each what it may see of it; what a phone and a linked computer get is worked out once.
    pub fn send_to(&self, pages: &[Rc<Page>], message: OwnMessage, to: To) {
        let message = self.outgoing(message);
        let permissions = self.settings.borrow().preferences.device_permissions.clone();
        let payload: Rc<str> = crate::base::json::stringify(&message).into();
        let mut payload_for = fan_out(&message, payload, permissions, to);
        for page in pages {
            if let Some(payload) = payload_for(&page.caller) {
                page.client.send(payload.to_string());
            }
        }
    }

    pub fn broadcast(&self, message: OwnMessage) {
        self.broadcast_to(message, To::All);
    }

    pub fn broadcast_to(&self, message: OwnMessage, to: To) {
        let glance = matches!(message, OwnMessage::Session { .. } | OwnMessage::Forgotten { .. });
        self.send_to(&self.pages(), message, to);
        if glance && let Some(app) = self.app() {
            app.devices.glance_changed();
        }
    }

    // ── the user ──
    /// A session starts to wait for the user: the desktop when no page is in front, and the phones.
    pub fn tell_attention(&self, kind: AttentionKind, session: &SessionInfo) {
        let wanted = {
            let preferences = &self.settings.borrow().preferences;
            wants_news(kind.clone(), preferences.notify_asks, preferences.notify_done, preferences.notify_errors)
        };
        if !wanted {
            return;
        }
        if self.settings.borrow().notifications() && !self.page_in_front() {
            let log = self.log_later();
            notify(self.app_port.as_deref(), &self.env, session, &kind, log);
        }
        if let Some(app) = self.app() {
            app.devices.push_attention(kind, session);
        }
    }

    /// Tells the user at this computer, when the bell is on: a toast in the pages in front, else a notification of the
    /// desktop.
    pub fn tell_screen(&self, title: &str, text: &str, session_id: &str) {
        if !self.settings.borrow().notifications() {
            return;
        }
        tell_desk(
            title,
            text,
            self.page_in_front(),
            |words| self.send_to(&self.pages_in_front(), OwnMessage::Toast { kind: ToastKind::Info, text: words.to_owned(), r#ref: None, back: None }, To::All),
            |heading, body| notify_text(self.app_port.as_deref(), &self.env, heading, body, session_id, self.log_later()),
        );
    }

    /// `tell_screen`, and the chat bots.
    pub fn tell_user(&self, title: &str, text: &str, session_id: &str) {
        if let Some(app) = self.app() {
            app.messengers.tell(text, session_id);
        }
        self.tell_screen(title, text, session_id);
    }

    // ── the server's log ──
    /// An unexpected error is logged, never fatal: one bad request must not kill running sessions.
    pub fn log(&self, message: &str, error: Option<&str>) {
        self.record(message, error, true);
    }

    pub fn tell(&self, message: &str) {
        let _ = writeln!(std::io::stderr(), "  {message}");
        self.server_log.add_with(Level::Info, Source::Server, message, false, None);
    }

    /// `live` false: kept for Settings > Logs, not sent to the pages (a failure of their own connection).
    pub fn record(&self, message: &str, error: Option<&str>, live: bool) {
        let line = match error {
            Some(error) if !error.is_empty() => format!("{message} {error}"),
            _ => message.to_owned(),
        };
        // a terminal closed under the server must not stop it
        let _ = writeln!(std::io::stderr(), "  !  {line}");
        self.server_log.add_with(Level::Error, Source::Server, &line, live, None);
    }

    /// Settings > Logs as a page asks for it.
    pub fn logs(&self) -> Vec<LogEntry> {
        self.server_log.list().iter().map(log_entry).collect()
    }

    /// For what logs once it is done, when this call is over.
    fn log_later(&self) -> impl FnOnce(&str) + 'static {
        let app = self.app.clone();
        move |message| {
            if let Some(app) = app.upgrade() {
                app.hub.log(message, None);
            }
        }
    }

    // ── the stop ──
    pub fn stopping(&self) -> bool {
        self.stopping.get()
    }

    pub fn stop(&self) {
        self.stopping.set(true);
    }
}
