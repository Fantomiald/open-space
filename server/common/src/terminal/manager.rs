//! The tabs of every session: a shell stays running whatever pages are open. A page that attaches gets the last output
//! once (the scrollback), then what follows.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use ring::rand::{SecureRandom, SystemRandom};
use shared::types::{Num, OwnMessage, ProjectCommand, ServerMessage, TerminalChoice, TerminalKind, TerminalTab};
use tokio::task::AbortHandle;

use super::desktop::Platform;
use super::servers::{Launcher, Root};
use super::shell::{MAX_SCROLLBACK, append_scrollback, choose_shell, running, tab_title};
use crate::base::environment::{Environment, without_claude_only};
use crate::base::text;
use crate::i18n::st;

/// Tabs of one session, exited ones included (they stay until the user closes them).
pub const MAX_TABS_PER_SESSION: usize = 8;
/// Output reaches the pages in batches this far apart: a burst (`cat` of a big file) is one message, not thousands.
pub const FLUSH: Duration = Duration::from_millis(16);

/// What a shell is started with.
pub struct Spawn {
    pub file: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    /// all of it: nothing else is inherited
    pub env: Environment,
}

#[derive(Debug, PartialEq)]
pub enum PtyEvent {
    Output(String),
    /// the shell ended, with its exit code: nothing follows
    Exit(i32),
}

pub type PtyEvents = Box<dyn Fn(PtyEvent)>;

/// A shell in a pseudo-terminal. None of these waits for the shell.
pub trait Pty {
    fn pid(&self) -> u32;
    fn write(&self, data: &str);
    fn resize(&self, cols: u16, rows: u16);
    fn kill(&self);
}

pub trait Ptys {
    /// `events` is called on the server's thread, never from within `spawn`. Err: why, for the log.
    fn spawn(&self, spawn: Spawn, events: PtyEvents) -> Result<Box<dyn Pty>, String>;
}

/// One page's way to receive messages (a connection's send).
pub type TerminalListener = Rc<dyn Fn(ServerMessage)>;

/// What could not be done, and why.
pub type Log = Box<dyn Fn(&str, &str)>;

pub struct TerminalDeps {
    /// what a shell inherits: the environment Claude Code gets, less what is for Claude alone
    pub environment: Environment,
    /// the shell picked in the settings
    pub kind: Box<dyn Fn() -> Option<TerminalKind>>,
    pub broadcast: Box<dyn Fn(ServerMessage)>,
    pub log: Log,
    /// None where there is no pseudo-terminal: no tab can open
    pub ptys: Option<Box<dyn Ptys>>,
    pub platform: Platform,
    pub choices: Box<dyn Fn() -> Vec<TerminalChoice>>,
    /// ends a shell and what it started, by its pid (Windows: closing the console leaves some of them)
    pub kill_tree: Box<dyn Fn(u32)>,
}

/// Cloned, it is the same tabs.
#[derive(Clone)]
pub struct TerminalManager(Rc<Inner>);

struct Inner {
    deps: TerminalDeps,
    /// in the order they were opened
    tabs: RefCell<Vec<Tab>>,
    random: SystemRandom,
}

struct Tab {
    info: TerminalTab,
    /// None once the shell ended
    pty: Option<Rc<dyn Pty>>,
    /// each batch with its length
    scrollback: VecDeque<(String, usize)>,
    /// of all of them, in UTF-16 units
    length: usize,
    /// output waiting for the next flush
    pending: String,
    /// the flush to come
    batch: Option<AbortHandle>,
    listeners: Vec<TerminalListener>,
}

impl Tab {
    fn remember(&mut self, batch: String) {
        let length = text::len(&batch);
        self.length += length;
        self.scrollback.push_back((batch, length));
    }

    fn stop_batch(&mut self) {
        if let Some(batch) = self.batch.take() {
            batch.abort();
        }
    }
}

fn say(message: OwnMessage) -> ServerMessage {
    ServerMessage { message, machine: None }
}

fn same(a: &TerminalListener, b: &TerminalListener) -> bool {
    std::ptr::addr_eq(Rc::as_ptr(a), Rc::as_ptr(b))
}

impl TerminalManager {
    pub fn new(deps: TerminalDeps) -> Self {
        Self(Rc::new(Inner { deps, tabs: RefCell::default(), random: SystemRandom::new() }))
    }

    pub fn available(&self) -> bool {
        self.0.deps.ptys.is_some()
    }

    pub fn list(&self) -> Vec<TerminalTab> {
        self.0.tabs.borrow().iter().map(|tab| tab.info.clone()).collect()
    }

    /// The shells that run, for what they start to be known.
    pub fn roots(&self) -> Vec<Root> {
        let root = |tab: &Tab| {
            let launcher = tab.info.run.clone().map_or(Launcher::Shell, Launcher::Command);
            Some(Root { session_id: tab.info.session_id.clone(), pid: tab.pty.as_ref()?.pid(), launcher })
        };
        self.0.tabs.borrow().iter().filter_map(root).collect()
    }

    pub fn message(&self) -> ServerMessage {
        say(OwnMessage::TerminalTabs { available: self.available(), tabs: self.list() })
    }

    fn changed(&self) {
        (self.0.deps.broadcast)(self.message());
    }

    /// A new tab with a shell in `cwd`; Err: what the user should read when it cannot.
    pub fn open(&self, session_id: &str, cwd: &str, cols: u16, rows: u16, run: Option<&ProjectCommand>) -> Result<TerminalTab, String> {
        let deps = &self.0.deps;
        let ptys = deps.ptys.as_ref().ok_or_else(|| st().terminal.unavailable.to_owned())?;
        let mine: Vec<String> = self.list().into_iter().filter(|tab| tab.session_id == session_id).map(|tab| tab.title).collect();
        if mine.len() >= MAX_TABS_PER_SESSION {
            return Err((st().terminal.too_many)(MAX_TABS_PER_SESSION as f64));
        }
        let shell = choose_shell(deps.platform, (deps.kind)().as_ref(), &(deps.choices)(), &deps.environment, |file| Path::new(file).exists());
        let mut env = without_claude_only(&deps.environment);
        let added = shell.env.iter().copied().chain([("TERM", "xterm-256color"), ("COLORTERM", "truecolor")]);
        env.extend(added.map(|(name, value)| (name.to_owned(), value.to_owned())));
        let id = self.new_id();
        let args = run.map_or_else(|| shell.args.clone(), |run| running(&shell, &run.command));
        let spawn = Spawn { file: shell.file, args, cwd: cwd.to_owned(), cols, rows, env };
        // weak: a shell must not keep the tabs alive
        let (inner, of) = (Rc::downgrade(&self.0), id.clone());
        let events: PtyEvents = Box::new(move |event| {
            let Some(manager) = inner.upgrade().map(TerminalManager) else { return };
            match event {
                PtyEvent::Output(data) => manager.output(&of, &data),
                PtyEvent::Exit(code) => manager.exit(&of, code),
            }
        });
        let pty = ptys.spawn(spawn, events).map_err(|why| {
            (deps.log)("cannot start a terminal", &why);
            st().terminal.shell_failed.to_owned()
        })?;
        let taken: Vec<&str> = mine.iter().map(String::as_str).collect();
        let info = TerminalTab {
            id,
            session_id: session_id.to_owned(),
            title: tab_title(run.map_or(&shell.title, |run| &run.name), &taken),
            exit_code: None,
            shell: Some(shell.family),
            run: run.map(|run| run.name.clone()),
        };
        let tab = Tab { info: info.clone(), pty: Some(Rc::from(pty)), scrollback: VecDeque::new(), length: 0, pending: String::new(), batch: None, listeners: Vec::new() };
        self.0.tabs.borrow_mut().push(tab);
        self.changed();
        Ok(info)
    }

    /// `randomUUID()`.
    fn new_id(&self) -> String {
        let mut bytes = [0; 16];
        self.0.random.fill(&mut bytes).expect("the system gives random bytes");
        bytes[6] = bytes[6] & 0x0f | 0x40;
        bytes[8] = bytes[8] & 0x3f | 0x80;
        let hex = format!("{:032x}", u128::from_be_bytes(bytes));
        format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
    }

    /// The tab, if it is still there: one that was closed says nothing more.
    fn tab<T>(&self, terminal_id: &str, with: impl FnOnce(&mut Tab) -> T) -> Option<T> {
        self.0.tabs.borrow_mut().iter_mut().find(|tab| tab.info.id == terminal_id).map(with)
    }

    fn output(&self, terminal_id: &str, data: &str) {
        self.tab(terminal_id, |tab| {
            tab.pending.push_str(data);
            if tab.batch.is_none() {
                let (manager, id) = (self.clone(), tab.info.id.clone());
                let flush = tokio::task::spawn_local(async move {
                    tokio::time::sleep(FLUSH).await;
                    manager.flush(&id);
                });
                tab.batch = Some(flush.abort_handle());
            }
        });
    }

    fn flush(&self, terminal_id: &str) {
        let taken = self.tab(terminal_id, |tab| {
            tab.stop_batch();
            if tab.pending.is_empty() {
                return None;
            }
            let data = std::mem::take(&mut tab.pending);
            tab.remember(data.clone());
            // whole batches leave while what stays is still long enough
            while let Some(&(_, first)) = tab.scrollback.front().filter(|(_, first)| tab.length - first >= MAX_SCROLLBACK) {
                tab.length -= first;
                tab.scrollback.pop_front();
            }
            Some((data, tab.listeners.clone()))
        });
        let Some((data, listeners)) = taken.flatten() else { return };
        for listener in listeners {
            listener(say(OwnMessage::TerminalOutput { terminal_id: terminal_id.to_owned(), data: data.clone(), replay: None }));
        }
    }

    fn exit(&self, terminal_id: &str, code: i32) {
        // what is waiting is sent before the exit is announced
        self.flush(terminal_id);
        let known = self.tab(terminal_id, |tab| {
            tab.pty = None;
            tab.info.exit_code = Some(Num(f64::from(code)));
        });
        if known.is_some() {
            self.changed();
        }
    }

    /// The page shows the tab: it gets the scrollback now (`replay`), then what follows.
    pub fn attach(&self, terminal_id: &str, listener: &TerminalListener) {
        // what is waiting belongs to the replay, not after it
        self.flush(terminal_id);
        let replay = self.tab(terminal_id, |tab| {
            if !tab.listeners.iter().any(|each| same(each, listener)) {
                tab.listeners.push(listener.clone());
            }
            let joined: String = tab.scrollback.drain(..).map(|(batch, _)| batch).collect();
            let scrollback = append_scrollback("", &joined, MAX_SCROLLBACK);
            tab.length = 0;
            tab.remember(scrollback.clone());
            scrollback
        });
        if let Some(data) = replay {
            listener(say(OwnMessage::TerminalOutput { terminal_id: terminal_id.to_owned(), data, replay: Some(true) }));
        }
    }

    pub fn detach(&self, terminal_id: &str, listener: &TerminalListener) {
        self.tab(terminal_id, |tab| tab.listeners.retain(|each| !same(each, listener)));
    }

    /// A page went away.
    pub fn detach_all(&self, listener: &TerminalListener) {
        for tab in self.0.tabs.borrow_mut().iter_mut() {
            tab.listeners.retain(|each| !same(each, listener));
        }
    }

    fn pty(&self, terminal_id: &str) -> Option<Rc<dyn Pty>> {
        self.tab(terminal_id, |tab| tab.pty.clone()).flatten()
    }

    pub fn input(&self, terminal_id: &str, data: &str) {
        if let Some(pty) = self.pty(terminal_id) {
            pty.write(data);
        }
    }

    pub fn resize(&self, terminal_id: &str, cols: u16, rows: u16) {
        if let Some(pty) = self.pty(terminal_id) {
            pty.resize(cols, rows);
        }
    }

    /// Kills the shell (and what it started) and removes the tab.
    pub fn close(&self, terminal_id: &str) {
        if self.dispose(|tab| tab.info.id == terminal_id) {
            self.changed();
        }
    }

    /// Every tab of a session: it is forgotten (its folder may be about to go).
    pub fn close_session(&self, session_id: &str) {
        if self.dispose(|tab| tab.info.session_id == session_id) {
            self.changed();
        }
    }

    /// Every tab: the server stops.
    pub fn shutdown(&self) {
        self.dispose(|_| true);
    }

    /// Whether there was such a tab.
    fn dispose(&self, which: impl Fn(&Tab) -> bool) -> bool {
        let gone: Vec<Tab> = self.0.tabs.borrow_mut().extract_if(.., |tab| which(tab)).collect();
        let found = !gone.is_empty();
        for mut tab in gone {
            tab.stop_batch();
            let Some(pty) = tab.pty.take() else { continue };
            // a pty's kill reaches the shell; on Windows the whole tree goes (a dev server started from the tab would stay)
            if self.0.deps.platform == Platform::Windows {
                (self.0.deps.kill_tree)(pty.pid());
            }
            pty.kill();
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;

    use shared::types::ShellFamily;
    use tokio::task::LocalSet;
    use tokio::time::sleep;

    use super::*;

    /// A pty the test drives by hand.
    #[derive(Default)]
    struct FakePty {
        file: String,
        args: Vec<String>,
        cwd: String,
        size: (u16, u16),
        env: Environment,
        written: Vec<String>,
        resized: Option<(u16, u16)>,
        killed: u32,
    }

    #[derive(Clone)]
    struct Fake(Rc<(RefCell<FakePty>, PtyEvents)>);

    impl Fake {
        fn output(&self, data: &str) {
            (self.0.1)(PtyEvent::Output(data.to_owned()));
        }
        fn exit(&self, code: i32) {
            (self.0.1)(PtyEvent::Exit(code));
        }
        fn pty(&self) -> std::cell::Ref<'_, FakePty> {
            self.0.0.borrow()
        }
    }

    impl Pty for Fake {
        fn pid(&self) -> u32 {
            4242
        }
        fn write(&self, data: &str) {
            self.0.0.borrow_mut().written.push(data.to_owned());
        }
        fn resize(&self, cols: u16, rows: u16) {
            self.0.0.borrow_mut().resized = Some((cols, rows));
        }
        fn kill(&self) {
            self.0.0.borrow_mut().killed += 1;
        }
    }

    #[derive(Clone, Default)]
    struct World {
        spawned: Rc<RefCell<Vec<Fake>>>,
        broadcasts: Rc<RefCell<Vec<ServerMessage>>>,
        killed: Rc<RefCell<Vec<u32>>>,
        logged: Rc<RefCell<Vec<String>>>,
        refuse: Rc<std::cell::Cell<bool>>,
    }

    impl Ptys for World {
        fn spawn(&self, spawn: Spawn, events: PtyEvents) -> Result<Box<dyn Pty>, String> {
            if self.refuse.get() {
                return Err("no such shell".to_owned());
            }
            let pty = FakePty { file: spawn.file, args: spawn.args, cwd: spawn.cwd, size: (spawn.cols, spawn.rows), env: spawn.env, ..FakePty::default() };
            let fake = Fake(Rc::new((RefCell::new(pty), events)));
            self.spawned.borrow_mut().push(fake.clone());
            Ok(Box::new(fake))
        }
    }

    impl World {
        fn manager(&self, platform: Platform, ptys: bool) -> TerminalManager {
            let environment =
                [("PATH", "/bin"), ("LANG", "fr_FR.UTF-8"), ("CLAUDE_CODE_OAUTH_TOKEN", "secret"), ("CLAUDE_CODE_ARTIFACT", "1"), ("ANTHROPIC_API_KEY", "k"), ("GH_TOKEN", "mine")];
            let (broadcasts, killed, logged) = (self.broadcasts.clone(), self.killed.clone(), self.logged.clone());
            TerminalManager::new(TerminalDeps {
                environment: environment.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect(),
                kind: Box::new(|| None),
                broadcast: Box::new(move |message| broadcasts.borrow_mut().push(message)),
                log: Box::new(move |what, error| logged.borrow_mut().push(format!("{what}: {error}"))),
                ptys: ptys.then(|| Box::new(self.clone()) as Box<dyn Ptys>),
                platform,
                choices: Box::new(Vec::new),
                kill_tree: Box::new(move |pid| killed.borrow_mut().push(pid)),
            })
        }
        fn pty(&self, index: usize) -> Fake {
            self.spawned.borrow()[index].clone()
        }
        fn tabs(&self) -> Vec<TerminalTab> {
            let found = self.broadcasts.borrow().iter().rev().find_map(|message| match message {
                ServerMessage { message: OwnMessage::TerminalTabs { tabs, .. }, .. } => Some(tabs.clone()),
                _ => None,
            });
            found.expect("the tabs were announced")
        }
    }

    /// The server's thread, its time moved by hand.
    fn run(test: impl Future<Output = ()>) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().start_paused(true).build().unwrap();
        LocalSet::new().block_on(&runtime, test);
    }

    /// What a page was sent: the text, and whether it was a replay.
    type Got = Rc<RefCell<Vec<(String, Option<bool>)>>>;

    fn page() -> (Got, TerminalListener) {
        let got = Rc::new(RefCell::new(Vec::new()));
        let kept = got.clone();
        let listener: TerminalListener = Rc::new(move |message| {
            let OwnMessage::TerminalOutput { data, replay, .. } = message.message else { panic!("only output is sent to a page") };
            kept.borrow_mut().push((data, replay));
        });
        (got, listener)
    }

    fn replayed(data: &str) -> (String, Option<bool>) {
        (data.to_owned(), Some(true))
    }

    fn followed(data: &str) -> (String, Option<bool>) {
        (data.to_owned(), None)
    }

    /// Past the end of a batch.
    async fn tick() {
        sleep(FLUSH * 2).await;
    }

    /// opens no tab, with a message for the user, where node-pty does not load
    #[test]
    fn opens_no_tab_without_a_pseudo_terminal() {
        run(async {
            let manager = World::default().manager(Platform::Linux, false);
            assert!(!manager.available());
            assert_eq!(serde_json::to_value(manager.message()).unwrap(), serde_json::json!({ "t": "terminalTabs", "available": false, "tabs": [] }));
            assert_eq!(manager.open("s1", "/work", 80, 24, None), Err(st().terminal.unavailable.to_owned()));
        });
    }

    /// starts the shell in the folder, with the user’s own environment and a terminal type, and announces the tab
    #[test]
    fn starts_the_shell_in_the_folder() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Linux, true);
            let tab = manager.open("s1", "/work/tree", 100, 30, None).unwrap();
            {
                let pty = world.pty(0);
                let pty = pty.pty();
                assert_eq!((pty.file.as_str(), pty.args.as_slice(), pty.cwd.as_str(), pty.size), ("/bin/bash", ["-l".to_owned()].as_slice(), "/work/tree", (100, 30)));
                let expected = [("PATH", "/bin"), ("LANG", "fr_FR.UTF-8"), ("GH_TOKEN", "mine"), ("TERM", "xterm-256color"), ("COLORTERM", "truecolor")];
                let expected: Environment = expected.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
                assert_eq!(pty.env, expected, "nothing that is for Claude Code alone");
            }
            let announced = TerminalTab { id: tab.id.clone(), session_id: "s1".to_owned(), title: "bash".to_owned(), exit_code: None, shell: Some(ShellFamily::Posix), run: None };
            assert_eq!(world.tabs(), [announced]);
            let second = manager.open("s1", "/work", 80, 24, None).unwrap();
            assert_eq!(second.title, "bash 2");
            // an id of its own, written as randomUUID writes one
            assert_ne!(second.id, tab.id);
            let groups: Vec<usize> = tab.id.split('-').map(str::len).collect();
            assert_eq!((groups, &tab.id[14..15]), (vec![8, 4, 4, 4, 12], "4"));
            assert!("89ab".contains(&tab.id[19..20]) && tab.id.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
        });
    }

    /// stops at a number of tabs per session, not for another session
    #[test]
    fn stops_at_a_number_of_tabs_per_session() {
        run(async {
            let manager = World::default().manager(Platform::Linux, true);
            for _ in 0..MAX_TABS_PER_SESSION {
                manager.open("s1", "/work", 80, 24, None).unwrap();
            }
            assert_eq!(manager.open("s1", "/work", 80, 24, None), Err((st().terminal.too_many)(8.0)));
            assert!(manager.open("s2", "/work", 80, 24, None).is_ok());
        });
    }

    #[test]
    fn says_and_logs_when_the_shell_does_not_start() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Linux, true);
            world.refuse.set(true);
            assert_eq!(manager.open("s1", "/work", 80, 24, None), Err(st().terminal.shell_failed.to_owned()));
            assert_eq!(*world.logged.borrow(), ["cannot start a terminal: no such shell"]);
            assert!(manager.list().is_empty() && world.broadcasts.borrow().is_empty());
        });
    }

    /// sends output in one batch to the pages attached, after the earlier output as a replay
    #[test]
    fn sends_output_in_one_batch() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Linux, true);
            let tab = manager.open("s1", "/work", 80, 24, None).unwrap();
            let pty = world.pty(0);
            let (attached, listener) = page();
            pty.output("one ");
            manager.attach(&tab.id, &listener);
            assert_eq!(*attached.borrow(), [replayed("one ")], "what was still waiting is in the replay");
            pty.output("two ");
            pty.output("three");
            assert_eq!(attached.borrow().len(), 1, "held back for the batch");
            tick().await;
            assert_eq!(attached.borrow()[1..], [followed("two three")]);
            let (late, listener) = page();
            manager.attach(&tab.id, &listener);
            assert_eq!(*late.borrow(), [replayed("one two three")]);
        });
    }

    #[test]
    fn a_batch_waits_its_whole_time_after_an_earlier_one_was_taken_early() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Linux, true);
            let tab = manager.open("s1", "/work", 80, 24, None).unwrap();
            let (attached, listener) = page();
            manager.attach(&tab.id, &listener);
            world.pty(0).output("one");
            sleep(Duration::from_millis(10)).await;
            // another page takes it early
            manager.attach(&tab.id, &page().1);
            world.pty(0).output("two");
            sleep(Duration::from_millis(10)).await;
            assert_eq!(attached.borrow()[1..], [followed("one")]);
            tick().await;
            assert_eq!(attached.borrow()[2..], [followed("two")]);
        });
    }

    #[test]
    fn remembers_only_the_end_of_the_output() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Linux, true);
            let tab = manager.open("s1", "/work", 80, 24, None).unwrap();
            for letter in ["a", "b", "c"] {
                world.pty(0).output(&letter.repeat(200_000));
                tick().await;
            }
            let (got, listener) = page();
            manager.attach(&tab.id, &listener);
            let replay = got.borrow()[0].0.clone();
            assert_eq!(replay, format!("{}{}", "b".repeat(62_144), "c".repeat(200_000)));
        });
    }

    /// sends a tab’s output only to the pages attached to that tab
    #[test]
    fn sends_output_only_to_the_pages_of_the_tab() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Linux, true);
            let (first, second) = (manager.open("s1", "/work", 80, 24, None).unwrap(), manager.open("s1", "/work", 80, 24, None).unwrap());
            let ((on_first, one), (on_second, two)) = (page(), page());
            manager.attach(&first.id, &one);
            manager.attach(&second.id, &two);
            // attaching twice is being attached once
            manager.attach(&first.id, &one);
            world.pty(0).output("for the first");
            tick().await;
            assert_eq!(*on_first.borrow(), [replayed(""), replayed(""), followed("for the first")]);
            assert_eq!(*on_second.borrow(), [replayed("")]);
        });
    }

    /// stops sending to a page that detached or went away
    #[test]
    fn stops_sending_to_a_page_that_left() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Linux, true);
            let tab = manager.open("s1", "/work", 80, 24, None).unwrap();
            let ((detached, one), (gone, two)) = (page(), page());
            manager.attach(&tab.id, &one);
            manager.attach(&tab.id, &two);
            manager.detach(&tab.id, &one);
            manager.detach_all(&two);
            world.pty(0).output("later");
            tick().await;
            assert_eq!((detached.borrow().len(), gone.borrow().len()), (1, 1), "the replay only");
        });
    }

    /// gives the page’s keys and size to the shell, and ignores a tab it does not know
    #[test]
    fn gives_keys_and_size_to_the_shell() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Linux, true);
            let tab = manager.open("s1", "/work", 80, 24, None).unwrap();
            manager.input(&tab.id, "echo hi\r");
            manager.resize(&tab.id, 120, 40);
            manager.input("nope", "x");
            manager.resize("nope", 1, 1);
            let none: TerminalListener = Rc::new(|_| -> () { panic!("no such tab") });
            manager.attach("nope", &none);
            manager.close("nope");
            let pty = world.pty(0);
            assert_eq!(pty.pty().written, ["echo hi\r"]);
            assert_eq!(pty.pty().resized, Some((120, 40)));
        });
    }

    /// keeps a tab whose shell ended, with its exit code and what it printed last
    #[test]
    fn keeps_a_tab_whose_shell_ended() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Linux, true);
            let tab = manager.open("s1", "/work", 80, 24, None).unwrap();
            let (got, listener) = page();
            manager.attach(&tab.id, &listener);
            let before = world.broadcasts.borrow().len();
            world.pty(0).output("bye");
            world.pty(0).exit(3);
            assert_eq!(got.borrow().last(), Some(&followed("bye")), "flushed before the exit is announced");
            assert_eq!(world.broadcasts.borrow().len(), before + 1);
            let ended =
                TerminalTab { id: tab.id.clone(), session_id: "s1".to_owned(), title: "bash".to_owned(), exit_code: Some(Num(3.0)), shell: Some(ShellFamily::Posix), run: None };
            assert_eq!(world.tabs(), [ended]);
            manager.input(&tab.id, "ignored");
            manager.resize(&tab.id, 1, 1);
            assert!(world.pty(0).pty().written.is_empty() && world.pty(0).pty().resized.is_none());
            // closing it kills nothing: the shell is gone, and its pid may be another's
            manager.close(&tab.id);
            assert_eq!(world.pty(0).pty().killed, 0);
            assert!(manager.list().is_empty());
        });
    }

    /// kills the shell and removes the tab on close, and every tab of a session when it goes
    #[test]
    fn kills_the_shell_and_removes_the_tab() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Linux, true);
            let first = manager.open("s1", "/work", 80, 24, None).unwrap();
            manager.open("s1", "/work", 80, 24, None).unwrap();
            manager.open("s2", "/work", 80, 24, None).unwrap();
            manager.close(&first.id);
            assert_eq!(world.pty(0).pty().killed, 1);
            assert_eq!(world.tabs().len(), 2);
            manager.close_session("s1");
            assert_eq!(world.tabs().iter().map(|tab| tab.session_id.as_str()).collect::<Vec<_>>(), ["s2"]);
            assert_eq!((world.pty(1).pty().killed, world.pty(2).pty().killed), (1, 0));
            let before = world.broadcasts.borrow().len();
            manager.close_session("s1");
            assert_eq!(world.broadcasts.borrow().len(), before, "nothing changed: nothing is said");
            manager.shutdown();
            assert_eq!(world.pty(2).pty().killed, 1);
            assert!(manager.list().is_empty());
        });
    }

    /// ends the whole process tree of a shell on Windows, where node-pty leaves some, and not elsewhere
    #[test]
    fn ends_the_process_tree_on_windows_only() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Linux, true);
            manager.open("s1", "/work", 80, 24, None).unwrap();
            manager.close_session("s1");
            assert!(world.killed.borrow().is_empty(), "a pty's own kill is enough on a Unix");
            let manager = world.manager(Platform::Windows, true);
            let tab = manager.open("s1", "C:/work", 80, 24, None).unwrap();
            manager.close(&tab.id);
            assert_eq!(*world.killed.borrow(), [4242]);
        });
    }

    /// says nothing more about a tab that was closed when its shell’s exit arrives
    #[test]
    fn says_nothing_of_a_closed_tab() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Linux, true);
            let tab = manager.open("s1", "/work", 80, 24, None).unwrap();
            let (got, listener) = page();
            manager.attach(&tab.id, &listener);
            manager.close(&tab.id);
            let before = world.broadcasts.borrow().len();
            world.pty(0).output("after");
            world.pty(0).exit(0);
            tick().await;
            assert_eq!(world.broadcasts.borrow().len(), before);
            assert_eq!(got.borrow().len(), 1);
        });
    }

    /// a command of the project runs alone in its tab, which has its name and ends with it
    #[test]
    fn a_command_has_a_tab_of_its_own() {
        run(async {
            let world = World::default();
            let manager = world.manager(Platform::Mac, true);
            let dev = ProjectCommand { name: "dev".to_owned(), command: "npm run dev".to_owned() };
            let tab = manager.open("s1", "/work", 80, 24, Some(&dev)).unwrap();
            assert_eq!((tab.title.as_str(), tab.run.as_deref()), ("dev", Some("dev")));
            assert_eq!(world.pty(0).pty().args, ["-l", "-i", "-c", "npm run dev"]);
            manager.open("s1", "/work", 80, 24, None).unwrap();
            let launchers: Vec<Launcher> = manager.roots().into_iter().map(|root| root.launcher).collect();
            assert_eq!(launchers, [Launcher::Command("dev".to_owned()), Launcher::Shell]);
            world.pty(0).exit(1);
            assert_eq!(manager.roots().len(), 1, "a tab that ended starts nothing more");
        });
    }
}
