//! The panel in the window of a session, headless, on what the test has the server say.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Instant;

use super::Terminal;
use super::screen::LINE;
use futures::channel::mpsc::unbounded;
use rune::{App, AppSpec, Cx, El, Env, Ime, Key, KeyEvent, Mods, PhysicalInput, Runtime, WheelEvent, col, el, row};
use serde_json::{Value, json};
use snowkite_core::Part;
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::state::workspace::tabs::Paste;
use snowkite_core::state::workspace::terminal::BACKLOG;
use snowkite_core::words::t;

use crate::theme::Choice;
use crate::{Panel, Snowkite, app};

struct Window {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
    up: Arc<AtomicBool>,
}

/// The sessions side by side, each with its panel at the bottom, as the window of a session has it.
fn sessions(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let shown = app.state.desk.shown().to_vec();
    row().w_full().h_full().children(shown.iter().map(|id| {
        let field = el().key("field").w_full().h(40.0).focusable(true).role("textbox").label("Message");
        col().key(format!("s-{id}")).grow(1.0).min_w(0.0).h_full().child(col().w_full().grow(1.0).min_h(0.0).child(field)).child(Terminal::of(app, id, cx))
    }))
}

fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(sessions, app, cx)
}

fn paged(snowkite: Snowkite) -> App<Snowkite> {
    let mut spec = AppSpec::<Snowkite>::without_init("Snowkite", (1200., 800.), page);
    spec.setup = Some(crate::setup);
    spec.poll = Some(crate::poll);
    spec.on_key = Some(crate::key);
    spec.fonts = crate::theme::sizes::FONTS;
    spec.families = crate::theme::sizes::FAMILIES;
    crate::theme::dressed(snowkite, |snowkite| spec.with_state(snowkite).on_ime(crate::composed))
}

impl Window {
    fn on(part: Option<Part>) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let snowkite = Snowkite::new(outbox, news, None, part);
        let app = if part.is_some() { app(snowkite) } else { paged(snowkite) };
        let mut rt = app.headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        let mut window = Self { rt, sent, up };
        window.frame();
        window
    }

    /// The window on session "a", its settings putting the terminal in Snowkite.
    fn new() -> Self {
        let mut window = Self::on(None);
        window.hears(hello(&["a"]));
        window.hears(json!({ "t": "preferences", "preferences": { "terminalMode": "internal", "language": "en" } }));
        window
    }

    /// Its panel open on one shell, `said` what it said so far.
    fn attached(said: &str) -> Self {
        let mut window = Self::new();
        window.hears(tabs(&json!([tab("t1", "zsh")])));
        window.toggle();
        window.hears(output("t1", said, true));
        window.sent();
        window
    }

    /// The same with a second shell, shown.
    fn with_two(first: &str, second: &str) -> Self {
        let mut window = Self::attached(first);
        window.press("terminal-new");
        let sent = window.sent();
        window.hears(tabs(&json!([tab("t1", "zsh"), tab("t2", "zsh 2")])));
        window.hears(json!({ "t": "terminalOpened", "requestId": opens(&sent)[0]["requestId"], "terminalId": "t2" }));
        window.hears(output("t2", second, true));
        window.sent();
        window
    }

    /// The server says `message`.
    fn hears(&mut self, message: Value) {
        let text = message.to_string();
        self.rt.update(|app, tx| {
            app.connected = true;
            snowkite_core::net::link::news(&text).for_each(|one| app.hear(one, tx));
        });
        self.frame();
    }

    fn gone(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.frame();
    }

    /// The server is back, with `shells`.
    fn back(&mut self, shells: &Value) {
        self.up.store(true, Ordering::SeqCst);
        self.sent();
        self.hears(hello(&["a"]));
        self.hears(tabs(shells));
    }

    fn frame(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn wait(&mut self, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            self.rt.frame(1.0 / 60.0);
        }
    }

    /// The shortcut that shows and hides the panel.
    fn toggle(&mut self) {
        self.key(
            Key::Command('t'),
            if cfg!(target_os = "macos") { Mods { cmd: true, alt: true, ..Mods::default() } } else { Mods { cmd: true, ctrl: true, alt: true, ..Mods::default() } },
        );
    }

    /// What was sent to the server since the last call.
    fn sent(&mut self) -> Vec<Value> {
        self.sent.try_iter().map(|text| serde_json::from_str(&text).unwrap()).collect()
    }

    /// The kinds of messages about terminals sent since the last call, with the shell each is for.
    fn asked(&mut self) -> Vec<String> {
        let about = |message: &Value| format!("{} {}", message["t"].as_str().unwrap(), message["terminalId"].as_str().or(message["sessionId"].as_str()).unwrap_or_default());
        self.sent().iter().filter(|message| message["t"].as_str().unwrap().to_lowercase().contains("terminal")).map(about).collect()
    }

    /// What `shell` was sent since the last call, the pieces put together.
    fn typed_in(&mut self, shell: &str) -> String {
        self.sent().iter().filter(|message| message["t"] == "terminalInput" && message["terminalId"] == shell).map(|message| message["data"].as_str().unwrap().to_owned()).collect()
    }

    fn typed(&mut self) -> String {
        self.typed_in("t1")
    }

    fn tree(&self) -> Value {
        serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree")
    }

    /// The names of what has `role`, those chosen marked.
    fn names(&self, role: &str) -> Vec<String> {
        fn walk(node: &Value, role: &str, names: &mut Vec<String>) {
            if node["role"] == role {
                names.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, role, names));
        }
        let mut names = vec![];
        walk(&self.tree(), role, &mut names);
        names
    }

    /// The rows of the shells on screen.
    fn screen(&self) -> String {
        let terminal = &self.rt.state.terminal;
        terminal.panels.values().filter_map(|panel| terminal.views.get(panel.visible.as_ref()?)).map(super::screen::View::text).collect::<Vec<_>>().join("\n")
    }

    fn open(&self) -> bool {
        self.rt.presented("terminal-panel").is_some()
    }

    /// On the screen, or said around it.
    fn says(&mut self, words: &str) {
        self.frame();
        assert!(self.screen().contains(words) || self.tree().to_string().contains(words), "{words:?} is not said: {}\n{}", self.screen(), self.tree());
    }

    fn quiet(&mut self, words: &str) {
        self.frame();
        assert!(!self.screen().contains(words) && !self.tree().to_string().contains(words), "{words:?} is said");
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.frame();
    }

    fn text(&mut self, text: &str) {
        for letter in text.chars() {
            self.key(Key::Text(letter.to_string()), Mods::default());
        }
    }

    /// Clicks what is keyed `key`.
    fn press(&mut self, key: &str) {
        let at = self.rt.find(key).unwrap_or_else(|| panic!("{key} is not drawn"));
        self.click(at);
    }

    /// The middle of the left half of a cell of `shell`.
    fn cell_of(&self, shell: &str, column: f32, row: f32) -> (f32, f32) {
        let [x, y, ..] = self.rt.presented(&super::screen::key_of(shell)).expect("the screen").0;
        (x + (column + 0.25) * self.rt.state.terminal.cell, y + (row + 0.5) * LINE)
    }

    fn cell(&self, column: f32, row: f32) -> (f32, f32) {
        self.cell_of("t1", column, row)
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.rt.pointer_move(from.0, from.1);
        self.rt.pointer_down(from.0, from.1);
        self.frame();
        self.rt.pointer_move(to.0, to.1);
        self.rt.pointer_up(to.0, to.1);
        self.frame();
    }

    fn click(&mut self, at: (f32, f32)) {
        self.drag(at, at);
    }

    fn run(&mut self, text: &str, run: bool) {
        self.rt.update(|app, tx| {
            let (_, effects) = app.state.edit(|state, effects| state.workspace.tabs.run("a", Paste { text: text.into(), run }, &state.store, effects));
            app.apply(effects, tx);
        });
        self.frame();
    }

    fn height(&self) -> f32 {
        self.rt.presented("terminal-panel").expect("the panel").0[3]
    }
}

fn hello(ids: &[&str]) -> Value {
    let sessions: Vec<Value> = ids.iter().map(|id| json!({ "id": id, "name": id, "title": null, "state": "wait" })).collect();
    json!({ "t": "hello", "sessions": sessions })
}

fn tab(id: &str, title: &str) -> Value {
    json!({ "id": id, "sessionId": "a", "title": title })
}

fn tabs(tabs: &Value) -> Value {
    json!({ "t": "terminalTabs", "available": true, "tabs": tabs })
}

fn output(id: &str, data: &str, replay: bool) -> Value {
    json!({ "t": "terminalOutput", "terminalId": id, "data": data, "replay": replay })
}

fn opens(sent: &[Value]) -> Vec<&Value> {
    sent.iter().filter(|message| message["t"] == "terminalOpen").collect()
}

// ---- the panel and its tabs

#[test]
fn the_shortcut_opens_the_panel_on_a_new_shell_and_closes_it() {
    let mut window = Window::new();
    window.hears(tabs(&json!([])));
    assert!(!window.open());
    window.sent();
    window.toggle();
    window.says("Opening the terminal…");
    let sent = window.sent();
    let [open] = opens(&sent)[..] else { panic!("{sent:?}") };
    assert_eq!(open["sessionId"], "a");
    window.hears(tabs(&json!([tab("t1", "zsh")])));
    window.hears(json!({ "t": "terminalOpened", "requestId": open["requestId"], "terminalId": "t1" }));
    assert_eq!(window.asked(), ["terminalAttach t1", "terminalResize t1"]);
    window.hears(output("t1", "welcome$ ", true));
    window.says("welcome$");
    window.quiet("Opening the terminal…");
    window.text("ls");
    assert_eq!(window.typed(), "ls", "the shell has the keyboard at once");
    window.toggle();
    assert!(!window.open(), "the shortcut is the window's, even from the shell");
}

#[test]
fn two_tabs_keep_their_own_screen_and_their_own_keys() {
    let mut window = Window::with_two("first$ ", "second$ ");
    assert_eq!(window.names("tab"), ["zsh", "zsh 2"]);
    window.says("second$");
    assert!(!window.screen().contains("first$"));
    window.text("b");
    assert_eq!(window.typed_in("t2"), "b");
    // what the hidden one says is kept
    window.hears(output("t1", "done meanwhile", false));
    assert!(!window.screen().contains("done meanwhile"));
    window.press("terminal-tab-t1");
    window.says("first$ done meanwhile");
    assert!(!window.screen().contains("second$"));
    assert!(!window.asked().iter().any(|asked| asked.starts_with("terminalAttach")), "it was there all along");
    window.text("a");
    assert_eq!(window.typed(), "a", "the shell shown takes the keyboard");
}

#[test]
fn a_tab_renamed_says_its_new_name() {
    let mut window = Window::attached("$ ");
    window.hears(tabs(&json!([tab("t1", "build")])));
    assert_eq!(window.names("tab"), ["build"]);
    window.says("Close build");
}

#[test]
fn a_closed_tab_gives_way_to_its_neighbour_and_the_last_one_closes_the_panel() {
    let mut window = Window::with_two("first$ ", "second$ ");
    window.press("terminal-close-t2");
    assert_eq!(window.asked(), ["terminalClose t2"]);
    window.hears(tabs(&json!([tab("t1", "zsh")])));
    window.says("first$");
    window.text("x");
    assert_eq!(window.typed(), "x");
    window.press("terminal-close-t1");
    window.hears(tabs(&json!([])));
    assert!(!window.open());
    assert!(opens(&window.sent()).is_empty(), "nothing is opened again by itself");
}

#[test]
fn closing_the_panel_keeps_the_shell_and_opening_it_shows_what_was_said_meanwhile() {
    let mut window = Window::attached("$ make");
    window.press("terminal-hide");
    assert!(!window.open());
    assert_eq!(window.asked(), ["terminalDetach t1"]);
    window.toggle();
    assert_eq!(window.asked(), ["terminalAttach t1", "terminalResize t1"]);
    window.hears(output("t1", "$ make\r\nmade meanwhile", true));
    window.says("made meanwhile");
}

#[test]
fn a_shell_that_ends_keeps_its_screen_and_takes_no_more_keys() {
    let mut window = Window::attached("$ exit 3");
    window.hears(tabs(&json!([{ "id": "t1", "sessionId": "a", "title": "zsh", "exitCode": 3 }])));
    window.says("Ended (code 3)");
    window.says("$ exit 3");
    window.text("ls");
    window.key(Key::Enter, Mods::default());
    assert_eq!(window.asked(), [""; 0]);
}

#[test]
fn a_shell_the_server_cannot_open_says_why_and_the_panel_closes() {
    let mut window = Window::new();
    window.hears(tabs(&json!([])));
    window.sent();
    window.toggle();
    let sent = window.sent();
    window.hears(json!({ "t": "terminalOpened", "requestId": opens(&sent)[0]["requestId"], "error": "Eight shells are open already." }));
    assert!(!window.open());
    let toasts = format!("{:?}", window.rt.state.state.desk.ui());
    assert!(toasts.contains("Eight shells are open already."), "{toasts}");
}

#[test]
fn a_server_without_terminals_has_no_panel() {
    let mut window = Window::attached("$ ");
    window.hears(json!({ "t": "terminalTabs", "available": false, "tabs": [] }));
    assert!(!window.open());
}

#[test]
fn the_terminal_of_the_system_is_asked_for_when_the_user_chose_it() {
    let mut window = Window::new();
    window.hears(tabs(&json!([])));
    window.hears(json!({ "t": "preferences", "preferences": { "terminalMode": "external" } }));
    window.sent();
    window.toggle();
    assert_eq!(window.asked(), ["openTerminal a"]);
    assert!(!window.open());
}

#[test]
fn a_run_command_is_pasted_once_the_shell_is_ready() {
    let mut window = Window::new();
    window.hears(tabs(&json!([tab("t1", "zsh")])));
    window.sent();
    window.run("npm test", true);
    assert!(window.open());
    assert_eq!(window.typed(), "", "the shell has not spoken");
    window.hears(output("t1", "$ ", true));
    window.wait(0.3);
    assert_eq!(window.typed(), "npm test\r");
    // several lines at a shell that would run each at once: one line, that waits for Enter
    window.run("one\ntwo", false);
    window.wait(0.3);
    assert_eq!(window.typed(), "one; two");
    window.hears(output("t1", "\x1b[?2004h", false));
    window.run("one\ntwo", false);
    window.wait(0.3);
    assert_eq!(window.typed(), "\x1b[200~one\rtwo\x1b[201~");
}

#[test]
fn each_session_has_its_own_panel() {
    let mut window = Window::new();
    window.hears(hello(&["a", "b"]));
    window.rt.update(|app, tx| app.show_beside("b", tx));
    window.hears(tabs(&json!([tab("t1", "zsh"), { "id": "t9", "sessionId": "b", "title": "fish" }])));
    for id in ["a", "b"] {
        window.rt.update(|app, tx| {
            let (_, effects) = app.state.edit(|state, effects| state.workspace.tabs.show(id, true, &state.store, effects));
            app.apply(effects, tx);
        });
        window.frame();
    }
    window.hears(output("t1", "mine$ ", true));
    window.hears(output("t9", "other$ ", true));
    window.says("mine$");
    window.says("other$");
    window.sent();
    let at = window.cell(1.0, 0.0);
    window.click(at);
    window.rt.paste("x");
    window.rt.ime(Ime::Commit("é".into()));
    window.frame();
    assert_eq!(window.typed(), "xé", "a paste and an accent go to the shell that has the keyboard");
    let at = window.cell_of("t9", 1.0, 0.0);
    window.click(at);
    window.rt.ime(Ime::Commit("ê".into()));
    window.frame();
    assert_eq!(window.typed_in("t9"), "ê");
}

#[test]
fn many_tabs_narrow_then_scroll_and_leave_the_buttons_in_sight() {
    let mut window = Window::attached("$ ");
    let width = |window: &Window, key: &str| window.rt.presented(key).expect(key).0;
    let face = |window: &Window| width(window, "terminal-tab-t1")[2];
    let alone = face(&window);
    let eight: Vec<Value> = (1..=8).map(|n| tab(&format!("t{n}"), "a shell with a long name")).collect();
    window.hears(tabs(&json!(eight)));
    let shared = face(&window);
    assert!(shared < alone, "{shared} {alone}");
    let last = width(&window, "terminal-close-t8");
    let plus = width(&window, "terminal-new");
    assert!(last[0] + last[2] <= plus[0], "{last:?} {plus:?}");
    window.rt.set_viewport((500., 800.), 1.0);
    window.frame();
    let hide = width(&window, "terminal-hide");
    assert!(hide[0] + hide[2] <= 500.0, "{hide:?}");
    assert!(face(&window) >= 48.0);
}

#[test]
fn a_narrow_tab_keeps_its_name_and_its_cross_beside_how_it_ended() {
    let mut window = Window::attached("$ ");
    window.hears(tabs(&json!([{ "id": "t1", "sessionId": "a", "title": "a shell with a long name", "exitCode": 137 }, tab("t2", "zsh"), tab("t3", "zsh"), tab("t4", "zsh")])));
    window.rt.set_viewport((420., 800.), 1.0);
    window.frame();
    let of = |key: &str| window.rt.presented(key).expect(key).0;
    let (name, ended, cross) = (of("terminal-tab-t1/words"), of("terminal-tab-t1/ended"), of("terminal-close-t1"));
    assert!(name[2] >= 20.0, "{name:?}");
    assert!(name[0] + name[2] <= ended[0] && ended[0] + ended[2] <= cross[0], "{name:?} {ended:?} {cross:?}");
}

// ---- its height

#[test]
fn the_height_is_dragged_nudged_and_kept() {
    let mut window = Window::attached("$ ");
    assert_eq!(window.height(), 260.0);
    let kept = |window: &Window| window.rt.state.state.desk.kept("terminalHeight").cloned();
    let top = |window: &Window| window.rt.find("terminal-grip").expect("the grip");
    let from = top(&window);
    window.drag(from, (from.0, from.1 - 100.0));
    assert_eq!(window.height(), 360.0);
    assert_eq!(kept(&window), Some(json!(360.0)));
    window.text("x");
    assert_eq!(window.typed(), "x", "the shell keeps the keyboard");
    // never more than three quarters of its window, nor less than its least
    let from = top(&window);
    window.drag(from, (from.0, 5.0));
    assert_eq!(window.height(), 600.0);
    let from = top(&window);
    window.drag(from, (from.0, 795.0));
    assert_eq!(window.height(), 120.0);
    window.rt.update(|_, tx| tx.focus("terminal-grip", true));
    window.frame();
    window.key(Key::Up, Mods::default());
    assert_eq!(window.height(), 144.0);
    window.key(Key::Down, Mods::default());
    window.key(Key::Down, Mods::default());
    assert_eq!(kept(&window), Some(json!(120.0)));
    assert_eq!(window.names("splitter"), ["Terminal height"]);
}

#[test]
fn the_size_follows_the_window_and_a_window_too_small_holds_the_panel_back() {
    let mut window = Window::attached("$ ");
    window.rt.set_viewport((700., 300.), 1.0);
    window.frame();
    assert_eq!(window.height(), 225.0);
    let sent = window.sent();
    let resize = sent.iter().rfind(|message| message["t"] == "terminalResize").expect("a resize");
    let (cols, rows) = (resize["cols"].as_u64().unwrap(), resize["rows"].as_u64().unwrap());
    assert!((60..100).contains(&cols) && (8..13).contains(&rows), "{resize}");
}

// ---- a server or a machine that goes

#[test]
fn a_lost_server_says_what_is_not_sent_and_the_shell_comes_back() {
    let mut window = Window::attached("work so far");
    window.gone();
    window.says("work so far");
    window.text("x");
    window.says(t().common.notices.not_connected);
    window.back(&json!([tab("t1", "zsh")]));
    assert_eq!(window.asked().iter().filter(|asked| *asked == "terminalAttach t1").count(), 1);
    assert_eq!(window.typed(), "", "what was typed meanwhile is not sent by itself");
    window.hears(output("t1", "work so far and more", true));
    window.says("and more");
    window.quiet(t().common.notices.not_connected);
}

#[test]
fn a_shell_gone_with_its_server_says_so_and_keeps_its_screen() {
    let mut window = Window::with_two("first work", "second work");
    window.gone();
    window.text("x");
    window.says(t().common.notices.not_connected);
    window.back(&json!([]));
    assert!(window.open());
    window.quiet(t().common.notices.not_connected);
    assert_eq!(window.names("tab"), ["zsh Shell stopped", "zsh 2 Shell stopped"]);
    window.says("second work");
    window.press("terminal-tab-t1");
    window.says("first work");
    window.text("ls");
    let asked = window.asked();
    assert!(!asked.iter().any(|asked| asked.starts_with("terminalInput") || asked.starts_with("terminalOpen")), "{asked:?}");
    // a new one is shown once asked for
    window.press("terminal-new");
    let sent = window.sent();
    window.hears(tabs(&json!([tab("t5", "zsh")])));
    window.hears(json!({ "t": "terminalOpened", "requestId": opens(&sent)[0]["requestId"], "terminalId": "t5" }));
    window.hears(output("t5", "fresh$ ", true));
    window.says("fresh$");
    window.press("terminal-close-t1");
    window.press("terminal-close-t2");
    assert_eq!(window.names("tab"), ["zsh"]);
    assert_eq!(window.asked().iter().filter(|asked| asked.starts_with("terminalClose")).count(), 0, "the server knows nothing of them");
}

#[test]
fn a_shell_that_ended_while_the_server_was_away_is_read_to_its_end() {
    let mut window = Window::attached("$ make");
    window.gone();
    window.back(&json!([{ "id": "t1", "sessionId": "a", "title": "zsh", "exitCode": 0 }]));
    window.hears(output("t1", "$ make\r\nmake: done", true));
    window.says("make: done");
    window.says("Ended (code 0)");
}

#[test]
fn a_terminal_of_a_machine_says_when_it_is_away_and_comes_back() {
    let machines =
        |state: &str| json!({ "t": "machines", "machines": [{ "id": "mach0001", "name": "studio", "address": "studio.example.ts.net", "state": state }], "linking": null });
    let greets =
        json!({ "t": "machine", "id": "mach0001", "sessions": [{ "id": "mach0001_s1", "name": "Far", "title": null, "state": "wait", "machine": "mach0001" }], "hello": {} });
    let theirs = json!({ "t": "terminalTabs", "machine": "mach0001", "available": true, "tabs": [{ "id": "mach0001_t1", "sessionId": "mach0001_s1", "title": "bash" }] });
    let mut window = Window::new();
    // this computer has no terminal, and the user chose the system's: the machine's is still here
    window.hears(json!({ "t": "preferences", "preferences": { "terminalMode": "external", "language": "en" } }));
    window.hears(machines("online"));
    window.hears(greets.clone());
    window.hears(theirs.clone());
    window.rt.update(|app, tx| app.show("mach0001_s1", tx));
    window.frame();
    window.sent();
    window.toggle();
    assert_eq!(window.asked(), ["terminalAttach mach0001_t1", "terminalResize mach0001_t1"]);
    window.hears(output("mach0001_t1", "far$ ", true));
    window.says("far$");
    window.hears(machines("offline"));
    window.says("studio is not connected: nothing you type is sent.");
    window.says("far$");
    window.text("ls");
    assert_eq!(window.asked(), [""; 0]);
    window.hears(machines("online"));
    window.hears(greets);
    window.hears(theirs);
    window.quiet("studio is not connected");
    assert!(window.asked().contains(&"terminalAttach mach0001_t1".to_owned()));
}

#[test]
fn shells_gone_with_their_server_stay_in_their_order() {
    let mut window = Window::attached("$ ");
    window.hears(tabs(&json!([tab("t1", "zsh"), tab("c", "zsh 2"), tab("a", "zsh 3"), tab("b", "zsh 4")])));
    window.gone();
    window.back(&json!([]));
    assert_eq!(window.names("tab"), ["zsh Shell stopped", "zsh 2 Shell stopped", "zsh 3 Shell stopped", "zsh 4 Shell stopped"]);
}

// ---- keys

#[test]
fn keys_accents_and_pasted_lines_reach_the_shell_as_typed() {
    let mut window = Window::attached("$ ");
    window.text("echo é");
    assert_eq!(window.typed(), "echo é");
    // ^ then e: the input method holds the accent until the letter comes
    window.rt.ime(Ime::Preedit("^".into(), Some((1, 1)), vec![]));
    window.says("^");
    assert_eq!(window.typed(), "");
    window.rt.ime(Ime::Preedit(String::new(), None, vec![]));
    window.rt.ime(Ime::Commit("ê".into()));
    window.frame();
    assert_eq!(window.typed(), "ê");
    window.rt.paste("one\ntwo\nthree");
    window.frame();
    assert_eq!(window.typed(), "one\rtwo\rthree");
    // the keyboard's paste, with the program marking pastes
    window.hears(output("t1", "\x1b[?2004h", false));
    let clipboard = rune::clipboard::memory();
    window.rt.use_clipboard(&clipboard);
    clipboard.set_text("a\nb\nc");
    window.key(Key::Command('v'), Mods::CMD);
    assert_eq!(window.typed(), "\x1b[200~a\rb\rc\x1b[201~");
}

#[test]
fn escape_interrupt_tab_and_arrows_go_to_the_shell() {
    let mut window = Window::attached("$ ");
    window.key(Key::Escape, Mods::default());
    assert_eq!(window.typed(), "\x1b");
    // Ctrl+C: a text with Control on macOS, a command elsewhere
    let interrupt = if cfg!(target_os = "macos") { (Key::Text("c".into()), Mods::CTRL) } else { (Key::Command('c'), Mods { cmd: true, ctrl: true, ..Mods::default() }) };
    window.key(interrupt.0, interrupt.1);
    assert_eq!(window.typed(), "\x03");
    for key in [Key::Up, Key::Down, Key::Left, Key::Right, Key::Tab, Key::Enter, Key::Backspace] {
        window.key(key, Mods::default());
    }
    assert_eq!(window.typed(), "\x1b[A\x1b[B\x1b[D\x1b[C\t\r\x7f");
}

#[test]
fn the_shortcuts_of_the_window_wait_while_the_panel_has_the_keyboard() {
    let mut window = Window::attached("$ ");
    let mods = if cfg!(target_os = "macos") { Mods::CMD } else { Mods { cmd: true, ctrl: true, ..Mods::default() } };
    let calm = |window: &Window| {
        let ui = window.rt.state.state.desk.ui();
        window.open() && ui.palette.is_none() && !ui.launcher_open && window.rt.state.shortcuts.tag.is_none() && window.rt.state.state.opened() == Some("a")
    };
    for letter in ['t', 'k', 'f'] {
        window.key(Key::Command(letter), mods);
        assert!(calm(&window), "Cmd+{letter}");
    }
    let typed = window.typed();
    assert_eq!(typed, if cfg!(target_os = "macos") { "" } else { "\x14\x0b\x06" });
    // from its bar too
    window.rt.update(|_, tx| tx.focus("terminal-new", true));
    window.frame();
    for key in [Key::Text("n".into()), Key::Text("t".into()), Key::Escape] {
        window.key(key, Mods::default());
        assert!(calm(&window));
    }
    window.toggle();
    assert!(!window.open());
}

// ---- selection, mouse, links

#[test]
fn a_selection_copies_without_trailing_blanks() {
    let mut window = Window::attached("hello world      \r\nsecond   \r\n");
    let clipboard = rune::clipboard::memory();
    window.rt.use_clipboard(&clipboard);
    let (from, to) = (window.cell(0.0, 0.0), window.cell(40.0, 1.0));
    window.drag(from, to);
    window.key(Key::Command('c'), Mods::CMD);
    assert_eq!(clipboard.text().map(|text| text.to_string()).as_deref(), Some("hello world\nsecond"));
    assert_eq!(window.typed(), "", "copying sends nothing");
}

#[cfg(target_os = "macos")]
#[test]
fn everything_said_is_selected_at_once() {
    let said: String = (1..=100).map(|n| format!("line {n}\r\n")).collect();
    let mut window = Window::attached(&said);
    let clipboard = rune::clipboard::memory();
    window.rt.use_clipboard(&clipboard);
    window.key(Key::Command('a'), Mods::CMD);
    window.key(Key::Command('c'), Mods::CMD);
    let copied = clipboard.text().expect("a copy").to_string();
    assert!(copied.starts_with("line 1\n") && copied.trim_end().ends_with("line 100"), "{copied}");
    assert_eq!(window.typed(), "");
}

#[test]
fn ctrl_c_copies_a_selection_once_then_interrupts() {
    let mut window = Window::attached("$ sleep 30");
    let clipboard = rune::clipboard::memory();
    window.rt.use_clipboard(&clipboard);
    let (from, to) = (window.cell(2.0, 0.0), window.cell(9.0, 0.0));
    window.drag(from, to);
    // as Linux and Windows report Ctrl+C
    let interrupt = Mods { cmd: true, ctrl: true, ..Mods::default() };
    window.key(Key::Command('c'), interrupt);
    assert_eq!(clipboard.text().map(|text| text.to_string()).as_deref(), Some("sleep 3"));
    assert_eq!(window.typed(), "");
    if cfg!(not(target_os = "macos")) {
        window.key(Key::Command('c'), interrupt);
        assert_eq!(window.typed(), "\x03");
    }
}

#[test]
fn a_program_that_listens_gets_the_mouse_and_the_wheel() {
    let mut window = Window::attached("\x1b[?1000h\x1b[?1006h");
    let at = window.cell(2.0, 1.0);
    window.click(at);
    assert_eq!(window.typed(), "\x1b[<0;3;2M\x1b[<0;3;2m");
    window.rt.wheel_event(WheelEvent::new(0.0, LINE).at(at.0, at.1));
    window.frame();
    assert_eq!(window.typed(), "\x1b[<64;3;2M");
}

#[test]
fn the_wheel_reads_the_history_and_typing_comes_back() {
    let said: String = (1..=200).map(|n| format!("line {n}\r\n")).collect();
    let mut window = Window::attached(&said);
    assert!(!window.screen().contains("line 100\n"));
    let at = window.cell(1.0, 1.0);
    window.rt.wheel_event(WheelEvent::new(0.0, 95.0 * LINE).at(at.0, at.1));
    window.says("line 100");
    window.text("x");
    assert!(!window.screen().contains("line 100\n"), "{}", window.screen());
}

#[test]
fn a_link_opens_on_a_command_click_only() {
    let mut window = Window::attached("see https://example.com/page now");
    let at = window.cell(8.0, 0.0);
    window.click(at);
    assert!(window.rt.take_url_requests().is_empty());
    // past the time of a double click
    window.rt.frame(1.0);
    window.rt.physical_input(PhysicalInput::Modifiers(if cfg!(target_os = "macos") {
        Mods { cmd: true, logo: true, ..Mods::default() }
    } else {
        Mods { cmd: true, ctrl: true, ..Mods::default() }
    }));
    window.click(at);
    assert_eq!(window.rt.take_url_requests(), ["https://example.com/page"]);
}

// ---- what the shell says

#[test]
fn a_replay_answers_no_old_question() {
    let mut window = Window::attached("said before\x1b[6n\x1b[c");
    window.says("said before");
    assert_eq!(window.typed(), "");
    window.hears(output("t1", "\x1b[6n", false));
    assert_eq!(window.typed(), "\x1b[1;12R");
}

#[test]
fn a_program_faster_than_the_window_does_not_pile_up() {
    let mut window = Window::attached("$ yes\r\n");
    let burst = output("t1", &"flood\r\n".repeat(150_000), false).to_string();
    window.rt.update(|app, tx| (0..50).for_each(|_| app.hear(News::Other(burst.clone()), tx)));
    let waiting = window.rt.state.terminal.views["t1"].waiting();
    assert!(waiting <= BACKLOG, "{waiting}");
    // what the program says once interrupted shows at once
    window.hears(output("t1", "^C\r\n$ back", false));
    window.says("$ back");
    window.quiet("too fast");
}

#[test]
fn output_skipped_from_the_history_is_said() {
    let mut window = Window::attached("$ ");
    window.hears(output("t1", &"\x1b[Hframe".repeat(600_000), false));
    window.says("Output came too fast");
    window.text("q");
    window.quiet("Output came too fast");
}

#[test]
fn a_program_that_asks_for_the_background_gets_the_one_on_screen() {
    let mut window = Window::attached("$ ");
    window.rt.update(|app, tx| app.look.choose(Choice::read(&json!({ "windowStyle": "light" })), tx));
    window.frame();
    let ground = window.rt.state.look.theme.terminal.background;
    window.sent();
    window.hears(output("t1", "\x1b]11;?\x07", false));
    let [_, r, g, b] = ground.to_be_bytes();
    assert_eq!(window.typed(), format!("\x1b]11;rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}\x07"));
}

#[test]
fn the_cursor_blinks_while_the_shell_has_the_keyboard() {
    let mut window = Window::attached("$ ");
    let mut seen = Vec::new();
    for _ in 0..90 {
        window.rt.frame(1.0 / 60.0);
        seen.push(window.rt.state.terminal.views["t1"].cursor(true).is_some());
    }
    assert!(seen.contains(&true) && seen.contains(&false), "{seen:?}");
    // typing shows it at once
    while window.rt.state.terminal.views["t1"].cursor(true).is_some() {
        window.rt.frame(1.0 / 60.0);
    }
    window.rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    window.rt.frame(1.0 / 60.0);
    assert!(window.rt.state.terminal.views["t1"].cursor(true).is_some());
}

// ---- alone, with --part terminal

#[test]
fn shown_alone_it_opens_by_itself() {
    let mut window = Window::on(Some(Part::Terminal));
    window.hears(hello(&["a"]));
    window.sent();
    window.hears(tabs(&json!([])));
    assert!(window.open());
    assert_eq!(opens(&window.sent()).len(), 1);
}

#[test]
fn a_window_that_does_not_show_the_terminal_opens_no_shell() {
    let mut window = Window::new();
    window.sent();
    window.hears(tabs(&json!([tab("t1", "zsh")])));
    assert_eq!(window.asked(), [""; 0]);
}

/// Timed on a release build: `cargo test --release -p snowkite-rune flood -- --ignored --nocapture`.
#[test]
#[ignore = "a timing: meaningful on a release build only"]
fn a_flood_of_lines_keeps_every_frame_short() {
    let mut window = Window::attached("$ ");
    let flood: String = (1..=100_000).map(|n| format!("\x1b[3{}mline {n} of a flood that goes on and on\x1b[0m\r\n", n % 8)).collect();
    let started = Instant::now();
    // as one message, the worst the network can do
    window.rt.update(|app, tx| app.hear(News::Other(output("t1", &flood, false).to_string()), tx));
    let mut longest = started.elapsed();
    let mut frames = 0;
    while !window.screen().contains("line 100000 of") {
        let at = Instant::now();
        window.rt.frame(1.0 / 60.0);
        longest = longest.max(at.elapsed());
        frames += 1;
        assert!(frames < 10_000, "the flood is never read");
    }
    println!("{frames} frames, the longest {longest:?}, {:?} in all", started.elapsed());
    assert!(longest.as_millis() < 50, "{longest:?}");
}

// ---- the search

impl Window {
    fn search(&mut self) {
        let cmd = Mods { cmd: true, ..Mods::default() };
        self.key(Key::Command('f'), if cfg!(target_os = "macos") { cmd } else { Mods { ctrl: true, shift: true, ..cmd } });
    }

    fn found(&self) -> String {
        self.rt.state.terminal.views["t1"].selected().unwrap_or_default()
    }
}

#[test]
fn the_shortcut_searches_the_shell_and_escape_gives_it_back_the_keyboard() {
    let mut window = Window::attached("Error one\r\nfine\r\nerror two\r\n$ ");
    window.search();
    window.text("error");
    assert_eq!(window.typed(), "", "nothing goes to the shell");
    window.says("2 of 2");
    assert_eq!(window.found(), "error");
    window.key(Key::Enter, Mods::default());
    window.says("1 of 2");
    assert_eq!(window.found(), "Error");
    window.key(Key::Enter, Mods { shift: true, ..Mods::default() });
    window.says("2 of 2");
    window.text("zz");
    window.says("No results");
    window.key(Key::Escape, Mods::default());
    window.quiet("No results");
    assert_eq!(window.found(), "");
    window.text("ls");
    assert_eq!(window.typed(), "ls");
}

#[test]
fn the_search_counts_what_the_shell_says_meanwhile_and_stays_where_it_is() {
    let mut window = Window::attached("err a\r\nerr b\r\n");
    window.press("terminal-search");
    window.text("err");
    window.says("2 of 2");
    window.hears(output("t1", "err c\r\n", false));
    window.wait(0.3);
    window.says("2 of 3");
}

#[test]
fn the_search_follows_the_tab_shown() {
    let mut window = Window::with_two("one err$ ", "err err$ ");
    window.search();
    window.text("err");
    window.says("2 of 2");
    window.press("terminal-tab-t1");
    window.wait(0.1);
    window.says("1 of 1");
}
