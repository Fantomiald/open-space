//! Terminals: the tabs inside the page, and the terminal opened on this computer.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::{Rc, Weak};
use std::time::Duration;

use shared::lists::folders::default_folder;
use shared::types::{ClientMessage, DevServer, Hello, Num, OwnMessage, ServerMessage, TerminalKind};

use super::{Area, Asker};
use tokio::task::{AbortHandle, spawn_local};
use tokio::time::sleep;

use crate::app::hub::{Hub, Page};
use crate::base::environment::build_claude_environment;
use crate::base::peer;
use crate::i18n::st;
use crate::terminal::desktop::{Platform, find_terminals, open_terminal, open_terminal_of_wsl};
use crate::terminal::manager::{TerminalDeps, TerminalListener, TerminalManager};
use crate::terminal::processes::{self, Process};
use crate::terminal::pty::{NativePtys, end_tree};
use crate::terminal::servers::{Launcher, Root, Server, Watch};

const LOOK_EVERY: Duration = Duration::from_secs(3);
/// How long a server has to end after it was asked to.
const KILL_AFTER: Duration = Duration::from_secs(3);

pub struct Terminal {
    hub: Rc<Hub>,
    /// the tabs of every session
    manager: TerminalManager,
    /// by page: the one way its tabs reach it, the same to attach and to detach
    listeners: RefCell<HashMap<u64, TerminalListener>>,
    /// which system's terminal is opened on this computer: a test picks one that opens none
    platform: Platform,
    /// the servers the sessions' own programs listen with
    watch: RefCell<Watch>,
    looking: RefCell<Option<AbortHandle>>,
}

fn said(servers: Vec<Server>) -> OwnMessage {
    let servers = servers.into_iter().map(|Server { session_id, port, name, task }| DevServer { session_id, port: Num(f64::from(port)), name, task_id: task });
    OwnMessage::DevServers { servers: servers.collect() }
}

impl Terminal {
    pub fn new(hub: &Rc<Hub>) -> Self {
        // the environment Claude Code gets, so no key of the shell that started the server
        let environment = build_claude_environment(&hub.env, &hub.config().passthrough);
        let (kind, to, log, env) = (hub.clone(), hub.clone(), hub.clone(), hub.env.clone());
        let manager = TerminalManager::new(TerminalDeps {
            environment,
            kind: Box::new(move || kind.settings.borrow().preferences.terminal.clone()),
            broadcast: Box::new(move |message| to.broadcast(message.message)),
            log: Box::new(move |what, why| log.log(what, Some(why))),
            ptys: Some(Box::new(NativePtys)),
            platform: Platform::CURRENT,
            choices: Box::new(move || find_terminals(&env, Path::exists)),
            kill_tree: Box::new(end_tree),
        });
        Self { hub: hub.clone(), manager, listeners: RefCell::default(), platform: Platform::CURRENT, watch: RefCell::default(), looking: RefCell::default() }
    }

    fn roots(&self) -> Vec<Root> {
        let agents = self.hub.app().map(|app| app.sessions.manager.agent_pids()).unwrap_or_default();
        let agents = agents.into_iter().map(|(session_id, pid)| Root { session_id, pid, launcher: Launcher::Agent });
        self.manager.roots().into_iter().chain(agents).collect()
    }

    /// Looks at what the sessions' programs listen on, and tells the pages when it changed.
    async fn look(&self) -> Vec<Process> {
        let roots = self.roots();
        let before = self.watch.borrow().servers();
        if roots.is_empty() && before.is_empty() {
            return Vec::new();
        }
        let running = processes::processes().await;
        let pids = self.watch.borrow_mut().follow(&roots, &running);
        let listening = if pids.is_empty() { Vec::new() } else { processes::listening(&pids).await };
        self.watch.borrow_mut().listen(&listening, &running);
        let serving = self.watch.borrow().serving();
        let outputs = if serving.is_empty() { Vec::new() } else { processes::outputs(&serving).await };
        let now = self.watch.borrow_mut().write(&outputs);
        if now != before {
            self.hub.broadcast(said(now));
        }
        running
    }

    /// Ends a server with what it was launched with, only when it is still one of a session's own.
    async fn stop_server(&self, session_id: &str, port: u16) -> Result<(), String> {
        self.look().await;
        let asked = self.watch.borrow().launch_of(session_id, port);
        if asked.is_empty() {
            return Err(st().terminal.server_gone.to_owned());
        }
        processes::end(&asked, false);
        let (hub, session_id) = (Rc::downgrade(&self.hub), session_id.to_owned());
        spawn_local(async move {
            for waited in [KILL_AFTER / 6, KILL_AFTER] {
                sleep(waited).await;
                let Some(app) = hub.upgrade().and_then(|hub| hub.app()) else { return };
                app.terminal.look().await;
                let left: Vec<u32> = app.terminal.watch.borrow().launch_of(&session_id, port).into_iter().filter(|pid| asked.contains(pid)).collect();
                if left.is_empty() {
                    return;
                }
                if waited == KILL_AFTER {
                    processes::end(&left, true);
                    sleep(KILL_AFTER / 6).await;
                    app.terminal.look().await;
                }
            }
        });
        Ok(())
    }

    /// The session's shells are stopped: it is gone, or its folder is about to be removed.
    pub fn close_session(&self, session_id: &str) {
        self.manager.close_session(session_id);
    }

    fn folder_of(&self, session_id: &str) -> Option<String> {
        self.hub.app()?.sessions.manager.folder_of(session_id)
    }

    fn listener(&self, page: &Rc<Page>) -> TerminalListener {
        let make = || {
            let (hub, page) = (self.hub.clone(), page.clone());
            Rc::new(move |message: ServerMessage| hub.stream(&page, message.message)) as TerminalListener
        };
        self.listeners.borrow_mut().entry(page.id).or_insert_with(make).clone()
    }

    /// The terminal in a window of its own, in the session's folder, else the one new sessions start in.
    async fn open_on_this_computer(&self, session_id: Option<String>) -> Result<(), String> {
        let folder = session_id.and_then(|id| self.folder_of(&id)).unwrap_or_else(|| {
            let roots: Vec<String> = self.hub.config().roots.iter().map(|root| root.to_string_lossy().into_owned()).collect();
            let chosen = self.hub.settings.borrow().preferences.default_folder.clone();
            match default_folder(&roots, &chosen) {
                "" => self.hub.home.clone(),
                folder => folder.to_owned(),
            }
        });
        let kind: Option<TerminalKind> = self.hub.settings.borrow().preferences.terminal.clone();
        // the tests open no window
        if self.platform == Platform::Linux && peer::in_wsl() && !cfg!(test) {
            return open_terminal_of_wsl(&folder).await;
        }
        open_terminal(self.platform, &folder, kind.as_ref()).await
    }
}

impl Area for Terminal {
    fn listening(&self) {
        let hub: Weak<Hub> = Rc::downgrade(&self.hub);
        let looking = spawn_local(async move {
            loop {
                sleep(LOOK_EVERY).await;
                let Some(hub) = hub.upgrade().filter(|hub| !hub.stopping()) else { return };
                // nobody to tell
                if hub.pages().is_empty() {
                    continue;
                }
                if let Some(app) = hub.app() {
                    app.terminal.look().await;
                }
            }
        });
        self.looking.replace(Some(looking.abort_handle()));
    }

    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        use ClientMessage as M;
        match message {
            // the answer goes to the page that asked, with the reason when there is none
            M::TerminalOpen { session_id, cols, rows, request_id, run } => {
                let opened = match self.folder_of(&session_id) {
                    Some(folder) => self.manager.open(&session_id, &folder, cols.0 as u16, rows.0 as u16, run.as_ref()),
                    None => Err(st().terminal.no_folder.to_owned()),
                };
                let (terminal_id, error) = match opened {
                    Ok(tab) => (Some(tab.id), None),
                    Err(why) => (None, Some(why)),
                };
                self.hub.send(&from.page, OwnMessage::TerminalOpened { request_id, terminal_id, error });
            }
            M::ProjectCommands { session_id } => {
                let commands = self.hub.app().map(|app| app.sessions.manager.project_commands(&session_id)).unwrap_or_default();
                self.hub.send(&from.page, OwnMessage::ProjectCommands { session_id, commands });
            }
            M::StopServer { session_id, port } => self.stop_server(&session_id, port.0 as u16).await?,
            // a page that left meanwhile would never be detached
            M::TerminalAttach { terminal_id } => {
                if self.hub.connected(&from.page) {
                    self.manager.attach(&terminal_id, &self.listener(&from.page));
                }
            }
            M::TerminalDetach { terminal_id } => {
                let listener = self.listeners.borrow().get(&from.page.id).cloned();
                if let Some(listener) = listener {
                    self.manager.detach(&terminal_id, &listener);
                }
            }
            M::TerminalInput { terminal_id, data } => self.manager.input(&terminal_id, &data),
            M::TerminalResize { terminal_id, cols, rows } => self.manager.resize(&terminal_id, cols.0 as u16, rows.0 as u16),
            M::TerminalClose { terminal_id } => self.manager.close(&terminal_id),
            M::OpenTerminal { session_id } => self.open_on_this_computer(session_id).await?,
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn hello(&self, _hello: &mut Hello, _page: &Page) -> Vec<OwnMessage> {
        let mut after = Vec::new();
        if self.platform == Platform::Windows {
            after.push(OwnMessage::Terminals { choices: find_terminals(&self.hub.env, Path::exists) });
        }
        after.push(self.manager.message().message);
        after.push(said(self.watch.borrow().servers()));
        after
    }

    fn closed(&self, page: &Page) {
        if let Some(listener) = self.listeners.borrow_mut().remove(&page.id) {
            self.manager.detach_all(&listener);
        }
    }

    async fn shutdown(&self) {
        if let Some(looking) = self.looking.take() {
            looking.abort();
        }
        self.manager.shutdown();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::future::Future;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::time::Duration;

    use futures_util::StreamExt;
    use serde_json::{Value, json};
    use tokio::io::{DuplexStream, duplex};
    use tokio::task::LocalSet;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::protocol::Role;

    use super::{Area, Asker, Platform, Terminal};
    use crate::app::App;
    use crate::app::hub::Page;
    use crate::i18n::st;
    use crate::web::http::socket;
    use crate::web::security::Principal;

    /// A page's end of its connection.
    pub(crate) struct Screen(WebSocketStream<DuplexStream>);

    impl Screen {
        pub(crate) async fn next(&mut self) -> Value {
            let message = tokio::time::timeout(Duration::from_secs(20), self.0.next()).await.expect("a message").expect("connected").unwrap();
            match message {
                Message::Text(text) => serde_json::from_str(&text).unwrap(),
                other => panic!("{other:?}"),
            }
        }

        /// The next message of this kind, what comes before it left aside.
        pub(crate) async fn until(&mut self, kind: &str) -> Value {
            loop {
                let message = self.next().await;
                if message["t"] == kind {
                    return message;
                }
            }
        }
    }

    /// A page of this computer.
    pub(crate) async fn screen(app: &App) -> (Rc<Page>, Screen) {
        let (near, far) = duplex(1 << 20);
        let (client, _) = socket::open(WebSocketStream::from_raw_socket(socket::Metered::new(near), Role::Server, None).await);
        let page = app.hub.join(client, &Principal::Master, false, "127.0.0.1".to_owned());
        (page, Screen(WebSocketStream::from_raw_socket(far, Role::Client, None).await))
    }

    /// An app on a folder of its own, with one saved session "kept" that works in `work`.
    pub(crate) async fn on_a_session<F: Future<Output = ()>>(test: impl FnOnce(Rc<App>, PathBuf) -> F) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let work = root.join("work");
        std::fs::create_dir(&work).unwrap();
        let saved = json!({ "sessions": [{ "id": "kept", "name": "Alpha", "cwd": work, "state": "wait" }] });
        std::fs::write(root.join("sessions.json"), saved.to_string()).unwrap();
        let app = crate::app::tests::app(&root);
        app.hub.settings.borrow_mut().preferences.roots = vec![work.to_string_lossy().into_owned()];
        app.hub.apply_settings();
        LocalSet::new()
            .run_until(async {
                app.sessions.manager.init().await.unwrap();
                test(app, work).await;
            })
            .await;
    }

    fn say(app: &Rc<App>, page: &Rc<Page>, message: Value) {
        app.hear(page, message.to_string());
    }

    /// What the tab wrote to this page, once it holds `wanted`.
    #[cfg(unix)]
    async fn written(screen: &mut Screen, wanted: &str) -> String {
        let mut all = String::new();
        while !all.contains(wanted) {
            all.push_str(screen.until("terminalOutput").await["data"].as_str().unwrap());
        }
        all
    }

    fn open(app: &App, folder: &Path) -> String {
        app.terminal.manager.open("kept", &folder.to_string_lossy(), 80, 24, None).unwrap().id
    }

    #[tokio::test]
    async fn a_new_page_is_told_there_is_a_terminal_and_its_tabs() {
        on_a_session(|app, _| async move {
            let (page, mut screen) = screen(&app).await;
            app.greet(&page);
            let told = screen.until("terminalTabs").await;
            assert_eq!((&told["available"], &told["tabs"]), (&json!(true), &json!([])));
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_page_opens_a_tab_in_the_sessions_folder_types_in_it_and_closes_it() {
        on_a_session(|app, _| async move {
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "terminalOpen", "sessionId": "kept", "cols": 80, "rows": 24, "requestId": "r1" }));
            let opened = screen.until("terminalOpened").await;
            assert_eq!(opened["requestId"], "r1");
            let id = opened["terminalId"].clone();
            say(&app, &page, json!({ "t": "terminalAttach", "terminalId": id }));
            assert_eq!(screen.until("terminalOutput").await["replay"], true);
            say(&app, &page, json!({ "t": "terminalResize", "terminalId": id, "cols": 100, "rows": 30 }));
            say(&app, &page, json!({ "t": "terminalInput", "terminalId": id, "data": "stty size; echo at=${PWD##*/}.\n" }));
            let said = written(&mut screen, "at=work.").await;
            assert!(said.contains("30 100"), "{said}");
            say(&app, &page, json!({ "t": "terminalClose", "terminalId": id }));
            assert_eq!(screen.until("terminalTabs").await["tabs"], json!([]));
        })
        .await;
    }

    #[tokio::test]
    async fn a_tab_for_no_session_is_refused_with_its_reason_to_the_page_that_asked() {
        on_a_session(|app, _| async move {
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "terminalOpen", "sessionId": "nobody", "cols": 80, "rows": 24, "requestId": "r2" }));
            assert_eq!(screen.next().await, json!({ "t": "terminalOpened", "requestId": "r2", "error": st().terminal.no_folder }));
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_page_that_detaches_or_leaves_hears_no_more_of_the_tab() {
        on_a_session(|app, work| async move {
            let (leaving, mut left) = screen(&app).await;
            let (detaching, mut detached) = screen(&app).await;
            let (staying, mut stayed) = screen(&app).await;
            let id = open(&app, &work);
            for page in [&leaving, &detaching, &staying] {
                say(&app, page, json!({ "t": "terminalAttach", "terminalId": id }));
            }
            left.until("terminalOutput").await;
            detached.until("terminalOutput").await;
            app.terminal.closed(&leaving);
            say(&app, &detaching, json!({ "t": "terminalDetach", "terminalId": id }));
            tokio::task::yield_now().await;
            say(&app, &staying, json!({ "t": "terminalInput", "terminalId": id, "data": "echo $((8*8))\n" }));
            written(&mut stayed, "64\r").await;
            for (page, screen) in [(&leaving, &mut left), (&detaching, &mut detached)] {
                app.hub.send(page, shared::types::OwnMessage::RootSuggestions { suggestions: Vec::new() });
                loop {
                    let message = screen.next().await;
                    assert!(!message["data"].as_str().unwrap_or_default().contains("64"), "{message}");
                    if message["t"] == "rootSuggestions" {
                        break;
                    }
                }
            }
        })
        .await;
    }

    #[tokio::test]
    async fn an_attach_heard_after_its_page_left_is_not_kept() {
        on_a_session(|app, work| async move {
            let (page, _screen) = screen(&app).await;
            let id = open(&app, &work);
            app.hub.leave(&page);
            app.terminal.closed(&page);
            let attach = shared::types::ClientMessage::TerminalAttach { terminal_id: id };
            app.terminal.handle(attach, &Asker { page: page.clone(), from_device: false }).await.unwrap();
            assert!(app.terminal.listeners.borrow().is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn a_forgotten_sessions_shells_go_and_so_do_all_at_the_stop() {
        on_a_session(|app, work| async move {
            open(&app, &work);
            app.terminal.close_session("kept");
            assert_eq!(app.terminal.manager.list(), []);
            open(&app, &work);
            app.terminal.shutdown().await;
            assert_eq!(app.terminal.manager.list(), []);
        })
        .await;
    }

    // never with a system that has a terminal: it would open one on this computer
    #[tokio::test]
    async fn the_terminal_of_this_computer_is_refused_where_there_is_none() {
        on_a_session(|app, _| async move {
            let (page, _screen) = screen(&app).await;
            let terminal = Terminal { platform: Platform::Linux, ..Terminal::new(&app.hub) };
            let asked = shared::types::ClientMessage::OpenTerminal { session_id: Some("kept".to_owned()) };
            let refused = terminal.handle(asked, &Asker { page, from_device: false }).await;
            assert_eq!(refused.unwrap_err(), st().terminal.unsupported);
        })
        .await;
    }
}
