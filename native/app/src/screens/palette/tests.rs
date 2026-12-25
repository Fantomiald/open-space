//! The palette and the keys in a whole window, with real clicks and keys, and what the server is told.

use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use atrium_core::help::format::Locale;
use atrium_core::net::link::{News, Outbox, news};
use atrium_core::protocol::{self, TimeFormat};
use atrium_core::state::desk::{AddonsPage, PanelView, SettingsSection, View};
use atrium_core::words::{language, t};
use futures::channel::mpsc::unbounded;
use rune::time::LocalTime;
use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::{Value, json};

use super::{find, view};
use crate::screens::settings::main::Settings;
use crate::{Atrium, Place};

const NOW: f64 = 1_797_791_400_000.0;
const FIELD: &str = "palette-query";
const CMD: Mods = Mods::CMD;

fn body(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let shown = app.state.desk.ui().settings_open;
    col().w_full().h_full().children(shown.then(|| Settings::view(app, cx)))
}

fn window(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    crate::frame(body, app, cx)
}

struct Bench {
    rt: Runtime<Atrium>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn session(id: &str, title: &str, minutes: f64, more: Value) -> Value {
    let mut session =
        json!({ "id": id, "name": id, "title": title, "state": "wait", "cwd": "/work/app", "stateSince": NOW - minutes * 60_000.0, "command": "", "lastMessage": "" });
    for (key, value) in more.as_object().expect("fields") {
        session[key] = value.clone();
    }
    session
}

fn sessions() -> Vec<Value> {
    vec![
        session("s1", "Fix the login form", 5.0, json!({ "tags": ["front"], "lastMessage": "The **form** keeps what is typed" })),
        session("s2", "Écran des réglages", 1.0, json!({ "cwd": "/work/design", "lastMessage": "Le menu est prêt" })),
        session("s3", "Release notes", 60.0, json!({ "command": "npm publish", "tags": ["docs", "release"] })),
        session("s4", "Speed up the search", 3000.0, json!({ "machine": "m1", "cwd": "/srv/engine", "lastMessage": "Twice as fast as the login" })),
        session("s5", "Docker image", 90_000.0, json!({ "worktree": { "home": "/work/docker", "branch": "fix/image", "path": "/tmp/x" } })),
    ]
}

fn mods() -> Value {
    json!([{ "id": "clock", "name": "World clock", "description": "Hours elsewhere", "icon": "timer", "folder": "/mods/clock" }, { "id": "coins", "name": "Coins", "description": "What was spent", "icon": "coins", "folder": "/mods/coins" }])
}

fn commands() -> Value {
    json!([
        { "name": "review", "description": "Reviews the change" }, { "name": "compact", "description": "Shortens the conversation", "argumentHint": "[instructions]" },
        { "name": "kit:tidy", "aliases": ["tidy"], "description": "Tidies up" }, { "name": "init", "description": "Writes the notes" },
    ])
}

fn teams() -> Value {
    json!([{ "id": "ship", "name": "Release", "note": "", "members": [{ "id": "a", "name": "Scout" }, { "id": "b", "name": "Builder" }] }, { "id": "read", "name": "Second look", "note": "", "members": [{ "id": "c", "name": "Reader" }] }])
}

impl Bench {
    fn new() -> Self {
        Self::with(&sessions())
    }

    fn with(sessions: &[Value]) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, inbox) = unbounded();
        let mut rt = Runtime::new(Atrium::new(outbox, inbox, None, None), window, (1200.0, 1400.0), Env::new(true, 1.0));
        rt.window_focus(true);
        rt.frame(0.0);
        let mut bench = Self { rt, up, sent };
        bench.hello(sessions);
        bench.hears(&json!({ "t": "machines", "machines": [{ "id": "m1", "name": "Tower", "state": "online" }] }));
        bench.hears(&json!({ "t": "mods", "mods": mods() }));
        bench.hears(&json!({ "t": "commands", "commands": commands() }));
        bench.hears(&json!({ "t": "teams", "state": { "teams": teams(), "runs": [] } }));
        bench.said();
        bench
    }

    fn hello(&mut self, sessions: &[Value]) {
        self.hears(&json!({ "t": "hello", "sessions": sessions, "roots": ["/work"], "preferences": { "roots": ["/work"], "journalFolder": "~/Journal" } }));
    }

    fn hears(&mut self, value: &Value) {
        let text = value.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn lost(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.draw();
    }

    fn act(&mut self, click: impl FnOnce(&mut atrium_core::state::desk::Click)) {
        self.rt.update(|app, tx| app.act(tx, click));
        self.draw();
    }

    fn draw(&mut self) {
        for _ in 0..3 {
            self.poll();
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn poll(&mut self) {
        self.rt.update(|app, tx| {
            let now = tx.clock();
            crate::poll(app, now, tx);
        });
    }

    fn wait(&mut self, seconds: f64) {
        self.rt.frame(seconds);
        self.draw();
    }

    fn open(&mut self, query: &str) {
        self.act(|desk| desk.open_palette(None));
        self.act(|desk| desk.open_palette(Some(query)));
    }

    fn is_open(&self) -> bool {
        self.rt.state.state.desk.ui().palette.is_some()
    }

    fn query(&self) -> &str {
        &self.rt.state.palette.query.text
    }

    fn press(&mut self, key: Key, mods: Mods) {
        let event = KeyEvent { key, mods };
        self.rt.key(event.clone());
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.press(key, Mods::default());
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
            self.rt.frame(0.001);
        }
        self.poll();
    }

    fn said(&self) -> Vec<Value> {
        let all = self.sent.try_iter().map(|message| serde_json::from_str(&message).expect("a sent message"));
        all.filter(|message: &Value| ["search", "send", "launchTeam", "preferences", "branches", "create", "inspect"].iter().any(|kind| message["t"] == *kind)).collect()
    }

    fn there(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    fn click(&mut self, key: &str) {
        let found = self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting);
        let [x, y, w, h] = found.unwrap_or_else(|| panic!("{key} is not drawn")).rect;
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn has_keyboard(&mut self) -> String {
        let mut path = String::new();
        self.rt.update(|_, tx| path = tx.focused_path().unwrap_or_default().to_owned());
        path
    }

    /// What is shown, as the page keys it.
    fn keys(&self) -> Vec<String> {
        find::with(&self.rt.state, |found| found.groups.iter().flat_map(|group| &group.results).map(|result| result.key.clone()).collect())
    }

    /// The names of what has this role, as they are read.
    fn names(&self, role: &str) -> Vec<String> {
        fn walk(node: &Value, role: &str, names: &mut Vec<String>) {
            if node["role"] == role {
                names.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, role, names));
        }
        let mut names = vec![];
        walk(&serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree"), role, &mut names);
        names
    }

    fn active(&self) -> usize {
        self.rt.state.palette.active
    }

    fn answers(&mut self, asked: &Value, session: &str, words: &str) {
        let hit = json!({ "sessionId": session, "seq": 4, "at": NOW, "who": "user", "snippet": words, "start": 0, "length": 3 });
        self.hears(&json!({ "t": "searchResults", "id": asked["id"], "query": asked["query"], "hits": [hit] }));
    }
}

/// Escape, then Cmd+K again before the last one has gone, on something else.
#[test]
fn it_opens_again_while_the_last_one_still_fades() {
    let mut bench = Bench::new();
    for (query, frames) in [("", 1), ("login", 2), ("réglages", 3), ("/", 1), ("", 4), ("zzzz", 2), ("release the notes now", 1), ("mod", 5)] {
        bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_palette(Some(query))));
        for _ in 0..frames {
            bench.rt.frame(1.0 / 60.0);
        }
        assert_eq!(bench.query(), query);
        bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_palette(None)));
        bench.rt.frame(1.0 / 60.0);
    }
    bench.wait(1.0);
    assert!(!bench.there(FIELD));
}

/// The many elements of the settings go at once: what is left takes other places, while the palette is drawn.
#[test]
fn it_opens_while_the_settings_still_fade() {
    let mut bench = Bench::new();
    bench.act(|desk| desk.open_settings(true, Some(SettingsSection::Usage), None));
    bench.act(|desk| desk.open_settings(false, None, None));
    bench.act(|desk| desk.open_palette(Some(t().settings.prefs.rows.max_live.title)));
    bench.wait(1.0);
    assert!(bench.is_open() && bench.there(FIELD));
}

#[test]
fn it_is_drawn_over_the_notes_as_the_last_one_opened() {
    atrium_core::words::follow(Some("en"));
    let mut bench = Bench::new();
    bench.act(|desk| desk.open_board(true));
    bench.wait(1.0);
    bench.open(t().settings.prefs.rows.max_live.title);
    bench.wait(1.0);
    bench.click("palette-0");
    assert_eq!(bench.rt.state.state.desk.ui().settings_row.as_deref(), Some("maxLive"));
}

#[test]
fn a_narrow_window_has_it_at_its_top_without_the_keys() {
    let mut bench = Bench::new();
    let top = |bench: &Bench| bench.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(FIELD)).expect("drawn").rect[1];
    bench.open("");
    let esc = |bench: &Bench| bench.names("label").iter().any(|name| name == "esc");
    assert!(top(&bench) > 200.0 && esc(&bench));
    bench.rt.set_viewport((900.0, 1400.0), 1.0);
    bench.wait(1.0);
    assert!(top(&bench) < 60.0 && !esc(&bench), "{} {}", top(&bench), esc(&bench));
    bench.rt.set_viewport((600.0, 1400.0), 1.0);
    bench.wait(1.0);
    bench.click("palette-close");
    assert!(!bench.is_open());
}

/// The page's own search over the same data, its actions read from the palette: the keys found for each query.
const PAGE: &str = r"
import { readFileSync } from 'node:fs';
const given = JSON.parse(process.argv[1]);
Object.defineProperty(globalThis, 'navigator', { value: { platform: given.platform, languages: ['fr'] }, configurable: true });
const { t, setLanguage } = await import('./src/i18n/index.ts');
setLanguage(given.language);
const i18n = await import('./src/i18n/index.ts');
const { searchResults } = await import('./src/state/search.ts');
const { settingEntries } = await import('./src/state/settings-index.ts');
const { withOwnCommands } = await import('./src/state/commands.ts');
const words = i18n.t.search;
const ids = /ACTION_IDS = \[(.+?)\]/s.exec(readFileSync('src/command/SearchPalette.tsx', 'utf8'))[1].match(/\w+/g);
const actions = ids.map((id) => {
  const label = { sound: words.actions.soundOff, notifications: words.actions.notificationsOff }[id] ?? words.actions[id];
  return { id, label, words: words.actionWords[{ sound: 'soundOn', notifications: 'notificationsOn' }[id] ?? id] };
}).concat(given.mods.map((mod) => ({ id: `mod:${mod.id}`, label: mod.name, words: `mod ${mod.description}` })));
const pipelines = given.teams.map((team) => ({ id: team.id, name: team.name, agents: team.members.length }));
const common = { filter: 'all', sessions: given.sessions, hits: [], commands: withOwnCommands(given.commands, true, 'K', undefined), actions, settings: settingEntries(null), pipelines, machines: { m1: { name: 'Tower' } } };
console.log(JSON.stringify(given.queries.map((query) => searchResults({ ...common, query }).flatMap((group) => group.results.map((result) => result.key)))));
";

#[test]
#[ignore = "Main: the settings page by page"]
fn the_results_of_30_searches_are_those_of_the_page() {
    let queries = [
        "",
        "login",
        "form",
        "ecran",
        "réglages",
        "docker",
        "tower",
        "engine",
        "fix/image",
        "npm",
        "docs",
        "RELEASE",
        "release",
        "release the notes now",
        "please look at the login",
        "/",
        "/re",
        "/tidy",
        "/compact now",
        "clock",
        "coins",
        "mod",
        "terminal",
        "langue",
        "language",
        "usage",
        "raccourcis",
        "keyboard",
        "second",
        "zzzz",
    ];
    assert_eq!(queries.len(), 30);
    let mut bench = Bench::new();
    // another test may change the language meanwhile: then once more
    loop {
        let spoken = language();
        let given = json!({
            "language": spoken, "platform": if cfg!(target_os = "macos") { "MacIntel" } else if cfg!(windows) { "Win32" } else { "Linux" },
            "sessions": sessions(), "commands": commands(), "mods": mods(), "teams": teams(), "queries": queries,
        });
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let done = Command::new("node").current_dir(root).args(["--input-type=module", "-e", PAGE, &given.to_string()]).output().expect("Node runs the page's code");
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        let page: Vec<Vec<String>> = serde_json::from_slice(&done.stdout).expect("JSON");
        let ours: Vec<Vec<String>> = queries
            .iter()
            .map(|query| {
                bench.open(query);
                bench.keys()
            })
            .collect();
        if language() != spoken {
            continue;
        }
        for ((query, page), ours) in queries.iter().zip(page).zip(ours) {
            assert_eq!(ours, page, "{query:?}");
        }
        break;
    }
}

#[test]
fn typing_fast_asks_once_and_only_the_last_answer_shows() {
    let mut bench = Bench::new();
    bench.open("");
    bench.types("lo");
    bench.wait(0.05);
    bench.types("gi");
    bench.wait(0.05);
    assert_eq!(bench.said(), Vec::<Value>::new(), "not between two keys");
    assert!(bench.rt.next_wake().is_some_and(|after| after.as_secs_f64() <= 0.14), "a window at rest wakes to ask");
    assert!(bench.names("status").contains(&t().search.searching.to_owned()));
    bench.wait(0.2);
    let first = bench.said();
    assert_eq!(first.iter().map(|asked| &asked["query"]).collect::<Vec<_>>(), ["logi"]);
    bench.types("n");
    bench.wait(0.2);
    let last = bench.said();
    assert_eq!(last[0]["query"], "login");
    bench.answers(&last[0], "s3", "login is here");
    assert!(bench.keys().contains(&"m:s3:4".to_owned()));
    bench.answers(&first[0], "s1", "logi was here");
    assert!(!bench.keys().contains(&"m:s1:4".to_owned()), "overtaken");
    assert!(!bench.names("status").contains(&t().search.searching.to_owned()));
}

#[test]
fn one_letter_and_a_command_ask_the_server_nothing() {
    let mut bench = Bench::new();
    for query in ["a", "/review"] {
        bench.open(query);
        bench.wait(0.3);
        assert_eq!(bench.said(), Vec::<Value>::new(), "{query}");
    }
}

#[test]
fn a_search_under_way_is_asked_again_when_the_server_is_back() {
    let mut bench = Bench::new();
    bench.open("login");
    bench.wait(0.2);
    assert_eq!(bench.said().len(), 1);
    bench.lost();
    bench.wait(0.3);
    assert_eq!(bench.query(), "login");
    bench.up.store(true, Ordering::SeqCst);
    bench.hello(&sessions());
    bench.wait(0.2);
    let asked: Vec<Value> = bench.said().into_iter().filter(|message| message["t"] == "search").collect();
    assert_eq!(asked.len(), 1);
    bench.answers(&asked[0], "s3", "login");
    assert!(bench.keys().contains(&"m:s3:4".to_owned()));
}

#[test]
fn closing_forgets_the_search_that_waited() {
    let mut bench = Bench::new();
    bench.open("login");
    bench.key(Key::Escape);
    assert!(!bench.is_open());
    bench.wait(0.3);
    assert_eq!(bench.said(), Vec::<Value>::new());
}

#[test]
fn the_field_keeps_the_keyboard_while_the_list_is_gone_through() {
    let mut bench = Bench::new();
    bench.act(|desk| desk.open_palette(Some("")));
    let field = |bench: &mut Bench| assert!(bench.has_keyboard().contains(FIELD), "{}", bench.has_keyboard());
    field(&mut bench);
    bench.key(Key::Up);
    assert_eq!(bench.active(), 0);
    bench.key(Key::Down);
    bench.key(Key::Down);
    assert_eq!(bench.active(), 2);
    field(&mut bench);
    for _ in 0..80 {
        bench.key(Key::Down);
    }
    let last = bench.keys().len() - 1;
    assert_eq!(bench.active(), last);
    // the last one is brought into view, under the list's own edge
    let rect = |key: &str| bench.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key)).expect("drawn").rect;
    let ([_, top, _, height], [_, y, _, h]) = (rect("palette-list"), rect(&format!("palette-{last}")));
    assert!(y >= top && y + h <= top + height + 1.0, "{y} {h} in {top} {height}");
    bench.types("son");
    assert_eq!(bench.active(), 0, "a new search starts at its first result");
    field(&mut bench);
    bench.click("palette-filters-action");
    field(&mut bench);
    bench.key(Key::Enter);
    assert!(!bench.is_open());
}

#[test]
fn the_pointer_chooses_a_row_and_a_click_opens_it() {
    let mut bench = Bench::new();
    bench.open("");
    bench.click("palette-1");
    assert!(!bench.is_open());
    assert_eq!(bench.rt.state.state.opened(), Some("s1"));
}

#[test]
fn tab_goes_through_the_kinds_that_have_something() {
    let mut bench = Bench::new();
    bench.open("login");
    let counted = bench.keys().len();
    bench.key(Key::Tab);
    assert_eq!(bench.rt.state.palette.filter, atrium_core::state::list::search::Filter::Session);
    assert_eq!(bench.keys(), ["s:s1", "s:s4"]);
    assert!(bench.has_keyboard().contains(FIELD));
    bench.press(Key::Tab, Mods { shift: true, ..Mods::default() });
    assert_eq!(bench.keys().len(), counted);
    bench.press(Key::Tab, Mods { shift: true, ..Mods::default() });
    assert_ne!(bench.rt.state.palette.filter, atrium_core::state::list::search::Filter::All, "from the first to the last");
}

#[test]
fn a_command_is_completed_then_sent_to_the_open_session() {
    let mut bench = Bench::new();
    bench.act(|desk| desk.show("s1"));
    bench.said();
    bench.open("/comp");
    bench.key(Key::Tab);
    assert_eq!(bench.query(), "/compact ");
    bench.open("/comp");
    bench.key(Key::Enter);
    assert!(bench.is_open(), "it waits for its arguments");
    assert_eq!(bench.query(), "/compact ");
    bench.types("now");
    bench.key(Key::Enter);
    assert_eq!(bench.said(), [json!({ "t": "send", "sessionId": "s1", "text": "/compact now" })]);
    assert!(!bench.is_open());
}

#[test]
fn a_command_for_a_new_session_goes_to_the_launcher() {
    let mut bench = Bench::new();
    bench.act(|desk| desk.show("s1"));
    bench.said();
    bench.open("/init");
    bench.click("palette-target-new");
    bench.key(Key::Enter);
    assert_eq!(bench.said(), Vec::<Value>::new());
    assert_eq!(bench.rt.state.state.desk.ui().new_session.as_ref().and_then(|draft| draft.command.as_deref()), Some("/init"));
}

#[test]
fn a_command_that_shows_a_view_shows_it() {
    let mut bench = Bench::new();
    bench.act(|desk| desk.show("s1"));
    bench.hears(&json!({ "t": "commands", "commands": [{ "name": "context", "description": "" }] }));
    bench.open("/context");
    bench.key(Key::Enter);
    assert!(matches!(bench.rt.state.state.desk.ui().panel("s1"), PanelView::Inspect(_)));
}

#[test]
fn what_could_not_be_sent_stays_typed() {
    let mut bench = Bench::new();
    bench.act(|desk| desk.show("s1"));
    bench.lost();
    bench.open("/compact the first half");
    bench.key(Key::Enter);
    assert!(bench.is_open());
    assert_eq!(bench.query(), "/compact the first half");
    bench.open("release the notes now");
    bench.press(Key::Enter, CMD);
    assert_eq!(bench.query(), "release the notes now");
    assert!(bench.is_open());
    assert!(!bench.rt.state.state.desk.ui().toasts.is_empty(), "and it is said");
}

#[test]
fn a_pipeline_starts_with_command_enter_only() {
    let mut bench = Bench::new();
    bench.open("release");
    bench.click("palette-filters-pipeline");
    assert_eq!(bench.keys()[0], "t:ship");
    bench.key(Key::Enter);
    assert_eq!(bench.query(), "release", "Enter alone does nothing");
    bench.press(Key::Enter, CMD);
    assert_eq!(bench.query(), "Release ", "it waits for what to do");
    bench.types("ship the notes");
    bench.key(Key::Enter);
    assert!(bench.is_open());
    bench.said();
    bench.press(Key::Enter, CMD);
    let said = bench.said();
    assert_eq!((said.len(), &said[0]["t"], &said[0]["id"], &said[0]["task"]), (1, &json!("launchTeam"), &json!("ship"), &json!("ship the notes")));
    assert!(!bench.is_open());
}

#[test]
fn a_message_opens_its_session_on_what_was_searched() {
    let mut bench = Bench::new();
    bench.open("typed");
    bench.wait(0.2);
    let asked = bench.said();
    bench.answers(&asked[0], "s3", "typed words");
    let at = bench.keys().iter().position(|key| key == "m:s3:4").expect("the message");
    bench.click(&format!("palette-{at}"));
    let desk = &bench.rt.state.state.desk;
    assert_eq!((bench.rt.state.state.opened(), desk.ui().search_open, desk.ui().search_seed.as_str()), (Some("s3"), true, "typed"));
}

#[test]
fn a_setting_and_each_action_open_what_they_say() {
    let mut bench = Bench::new();
    let run = |bench: &mut Bench, id: &str| {
        bench.open("");
        bench.said();
        bench.rt.update(|app, tx| super::act::run_action(app, id, tx));
        bench.draw();
        assert!(!bench.is_open(), "{id}");
    };
    run(&mut bench, "rewind");
    let ui = bench.rt.state.state.desk.ui();
    assert_eq!((ui.settings_open, ui.settings_section, ui.settings_row.as_deref()), (true, SettingsSection::Usage, Some("rewind")));
    run(&mut bench, "shortcuts");
    assert_eq!(bench.rt.state.state.desk.ui().settings_section, SettingsSection::Shortcuts);
    run(&mut bench, "usage");
    assert_eq!(bench.rt.state.state.desk.ui().settings_section, SettingsSection::Usage);
    run(&mut bench, "settings");
    run(&mut bench, "tools");
    assert_eq!(bench.rt.state.state.desk.ui().addons, Some(AddonsPage::Tools));
    run(&mut bench, "mods");
    assert_eq!(bench.rt.state.state.desk.ui().addons, Some(AddonsPage::Mods));
    run(&mut bench, "pipelines");
    assert!(bench.rt.state.state.desk.ui().teams_open);
    run(&mut bench, "dashboards");
    assert_eq!(bench.rt.state.state.desk.ui().view, View::Dashboards);
    run(&mut bench, "board");
    assert!(bench.rt.state.state.desk.ui().board_open);
    run(&mut bench, "recap");
    assert!(bench.rt.state.state.desk.ui().recap_open);
    run(&mut bench, "automata");
    assert!(bench.rt.state.state.desk.ui().automata_open && !bench.rt.state.state.desk.ui().automata_fresh);
    run(&mut bench, "newAutomaton");
    assert!(bench.rt.state.state.desk.ui().automata_fresh);
    run(&mut bench, "newSession");
    assert!(bench.rt.state.state.desk.ui().new_session.is_some());
    run(&mut bench, "tidyWindows");
    run(&mut bench, "terminal");
    let muted = bench.rt.state.state.desk.ui().muted;
    run(&mut bench, "sound");
    assert_ne!(bench.rt.state.state.desk.ui().muted, muted);
    run(&mut bench, "notifications");
    assert_eq!(bench.said(), [json!({ "t": "preferences", "preferences": { "notifications": false } })]);
    run(&mut bench, "mod:clock");
    assert_eq!(bench.rt.state.state.desk.ui().mod_page.as_deref(), Some("clock"));
    bench.act(|desk| desk.show("s5"));
    run(&mut bench, "branches");
    assert_eq!(bench.rt.state.state.desk.ui().branches_for, Some(("/work/docker".to_owned(), None)));

    bench.open("langue language");
    bench.act(|desk| desk.open_settings(false, None, None));
    bench.open(t().settings.prefs.rows.max_live.title);
    let at = bench.keys().iter().position(|key| key == "p:maxLive").expect("the setting");
    bench.click(&format!("palette-{at}"));
    let ui = bench.rt.state.state.desk.ui();
    assert_eq!((ui.settings_open, ui.settings_section, ui.settings_row.as_deref()), (true, SettingsSection::Sessions, Some("maxLive")));
}

#[test]
fn a_page_hidden_from_the_rail_is_found_and_shown_again() {
    let mut bench = Bench::new();
    let keys = |bench: &mut Bench| {
        bench.open(&(t().search.show_in_rail)(t().common.header.tools));
        bench.keys()
    };
    assert!(!keys(&mut bench).iter().any(|key| key.contains("rail:")), "it shows already");
    bench.hears(&json!({ "t": "preferences", "preferences": { "roots": ["/work"], "railHidden": ["mods", "tools"] } }));
    let at = keys(&mut bench).iter().position(|key| key.ends_with("rail:tools")).expect("the page");
    bench.said();
    bench.click(&format!("palette-{at}"));
    assert!(!bench.is_open());
    assert_eq!(bench.said(), [json!({ "t": "preferences", "preferences": { "railHidden": ["mods"] } })]);
    // a small window shows them all: nothing to put back
    bench.rt.set_viewport((600.0, 900.0), 1.0);
    assert!(!keys(&mut bench).iter().any(|key| key.contains("rail:")));
}

#[test]
fn the_help_lists_the_keys_of_the_tabs() {
    let bench = Bench::shortcuts();
    assert!(bench.there("shortcut-nextWaiting") && bench.there("shortcut-lastTab"));
    let words = &t().settings.prefs.shortcuts;
    let said = bench.rt.accessibility_json().to_string();
    assert!(said.contains(words.open_beside) && said.contains(words.close_tab));
}

#[test]
fn a_search_that_finds_nothing_says_so_once_the_server_answered() {
    let mut bench = Bench::new();
    let none = |bench: &Bench| bench.there("palette-none");
    bench.open("zzzz");
    assert!(!none(&bench), "the threads are still searched");
    bench.wait(0.2);
    let asked = bench.said();
    bench.hears(&json!({ "t": "searchResults", "id": asked[0]["id"], "query": "zzzz", "hits": [] }));
    assert!(none(&bench));
    bench.open("/zzzz");
    assert!(none(&bench));
}

#[test]
fn the_list_is_read_with_its_field() {
    let mut bench = Bench::new();
    bench.open("login");
    assert_eq!(bench.names("editable-combo-box"), [t().search.field]);
    assert_eq!(bench.names("list-box"), [t().search.results]);
    let rows = bench.names("list-box-option");
    assert_eq!(rows.len(), bench.keys().len());
    assert!(rows[0].starts_with("Fix the login form"), "{rows:?}");
}

#[test]
fn a_moment_is_written_as_the_page_writes_it() {
    let at = |ms: i64| LocalTime::at_offset(NOW as i64 - ms, 0);
    let (now, day) = (at(0), 86_400_000);
    let said = |ago: i64, locale, format: &TimeFormat| view::when(at(ago), now, ago as f64, locale, format);
    let auto = TimeFormat::Auto;
    // Sunday 20 December 2026, 18:30 UTC
    assert_eq!(said(3_600_000, Locale::Fr, &auto), "17:30");
    assert_eq!(said(3_600_000, Locale::En, &auto), "05:30 PM");
    assert_eq!(said(3_600_000, Locale::En, &TimeFormat::H24), "17:30");
    assert_eq!(said(2 * day, Locale::Fr, &auto), "ven. 18");
    assert_eq!(said(2 * day, Locale::En, &auto), "18 Fri");
    assert_eq!(said(18 * day, Locale::Fr, &auto), "2 déc.");
    assert_eq!(said(18 * day, Locale::En, &auto), "Dec 2");
}

#[test]
fn a_preview_is_on_one_line_with_the_words_found_still_marked() {
    let hit = |snippet: &str, start, length| protocol::SearchHit { snippet: snippet.to_owned(), start, length, ..Default::default() };
    assert_eq!(view::on_one_line(&hit("## Part 1\n\nI read  the é😀 files\n", 27, 5)), ("## Part 1 I read the é😀 files ".to_owned(), 25, 5));
    assert_eq!(view::on_one_line(&hit("the first\n\n line", 4, 12)), ("the first line".to_owned(), 4, 10));
}

/// What the desk has to answer a key with 2,300 sessions, in a build like the one that ships.
#[test]
fn two_thousand_sessions_are_searched_within_a_frame() {
    let many: Vec<Value> = (0..2300)
        .map(|at| {
            session(
                &format!("s{at}"),
                &format!("Session {at} of the login"),
                f64::from(at),
                json!({ "lastMessage": "Lorem ipsum dolor sit amet, consectetur adipiscing elit. ".repeat(5), "tags": ["front"] }),
            )
        })
        .collect();
    let mut bench = Bench::with(&many);
    bench.open("");
    let mut best = f64::INFINITY;
    for letter in ["l", "o", "g", "i", "n", " ", "2"] {
        let start = std::time::Instant::now();
        bench.rt.key(KeyEvent { key: Key::Text(letter.to_owned()), mods: Mods::default() });
        bench.rt.frame(1.0 / 60.0);
        let took = start.elapsed().as_secs_f64() * 1000.0;
        println!("{letter:?}: {took:.1} ms");
        best = best.min(took);
        assert_eq!(bench.keys()[0].split(':').next(), Some("s"), "the answer is there at once");
    }
    // a debug build is many times slower
    assert!(cfg!(debug_assertions) || best < 16.0, "{best:.1} ms");
}

// The saved prompts.

const THREE_LINES: &str = "Read it again:\n- the names\n- the tests";

impl Bench {
    fn prompts() -> Self {
        let mut bench = Self::new();
        let kept = |id: &str, name: &str, text: &str| json!({ "id": id, "name": name, "text": text });
        let all = [kept("aaaa", "Second look", THREE_LINES), kept("bbbb", "Nothing", " "), kept("cccc", "", "nameless")];
        bench.hears(&json!({ "t": "preferences", "preferences": { "roots": ["/work"], "journalFolder": "~/Journal", "snippets": all } }));
        bench.said();
        bench
    }
}

#[test]
fn a_saved_prompt_is_found_by_its_name_and_its_text_and_goes_in_the_open_session() {
    let mut bench = Bench::prompts();
    bench.rt.update(|app, tx| app.show("s1", tx));
    bench.draw();
    bench.act(|desk| desk.open_recap(true));
    for words in ["second look", "again names"] {
        bench.open(words);
        assert!(bench.keys().contains(&"a:snippet:aaaa".to_owned()), "{words}: {:?}", bench.keys());
    }
    for words in ["nameless", "nothing"] {
        bench.open(words);
        assert!(!bench.keys().iter().any(|key| key.starts_with("a:snippet:")), "{words}: {:?}", bench.keys());
    }
    bench.open("again names");
    bench.key(Key::Enter);
    assert!(!bench.is_open());
    assert!(!bench.rt.state.state.desk.ui().recap_open, "the session comes back with its box");
    assert_eq!(bench.rt.state.message_box.text("s1"), THREE_LINES);
    assert_eq!(bench.said(), Vec::<Value>::new(), "the user sends it");
}

#[test]
fn a_saved_prompt_goes_in_a_new_session_when_none_is_open() {
    let mut bench = Bench::prompts();
    bench.act(|desk| desk.select(None));
    bench.open("again names");
    bench.key(Key::Enter);
    assert!(!bench.is_open());
    let asked = bench.rt.state.state.desk.ui().new_session.as_ref().and_then(|draft| draft.command.as_deref());
    assert_eq!(asked, Some(THREE_LINES));
    assert_eq!(bench.said(), Vec::<Value>::new(), "the user sends it");
}

// The keys the user can change.

const SEARCH: &str = "shortcut-search";

impl Bench {
    fn shortcuts() -> Self {
        let mut bench = Self::new();
        bench.act(|desk| desk.open_settings(true, Some(SettingsSection::Shortcuts), None));
        bench.said();
        bench
    }

    fn saved(&mut self) -> Option<Value> {
        self.wait(2.0);
        self.said().into_iter().find(|message| message["t"] == "preferences").map(|message| message["preferences"].clone())
    }

    fn listens(&self) -> bool {
        self.rt.state.palette.listening.is_some()
    }

    fn told(&self) -> Option<&str> {
        self.rt.state.palette.problem.as_ref().map(|(_, words)| words.as_str())
    }
}

#[test]
fn a_shortcut_is_set_by_its_keys_and_put_back() {
    let mut bench = Bench::shortcuts();
    bench.click(SEARCH);
    assert!(bench.listens());
    bench.press(Key::Command('p'), CMD);
    assert!(!bench.listens());
    assert_eq!(bench.saved(), Some(json!({ "shortcuts": { "search": "Mod+p" } })));
    assert!(!bench.is_open());
    bench.hears(&json!({ "t": "preferences", "preferences": { "roots": ["/work"], "journalFolder": "~/Journal", "shortcuts": { "search": "Mod+p" } } }));
    bench.click("shortcut-search-reset");
    assert_eq!(bench.saved(), Some(json!({ "shortcuts": {} })));
    assert!(!bench.there("shortcut-search-reset"));
}

#[test]
fn a_shortcut_that_is_taken_or_kept_by_the_page_is_refused_with_its_reason() {
    let mut bench = Bench::shortcuts();
    let words = &t().settings.prefs.shortcuts;
    assert!(bench.there("shortcut-dictate"));
    bench.click(SEARCH);
    assert!(bench.names("status").contains(&(words.listening_for)(words.search)), "{:?}", bench.names("status"));
    bench.press(Key::Command(','), CMD);
    assert_eq!(bench.told(), Some((words.taken)(words.settings).as_str()));
    assert!(bench.listens(), "it waits for others");
    bench.press(Key::Command('c'), CMD);
    assert_eq!(bench.told(), Some(words.reserved));
    // Enter and Space do not press the button that listens
    bench.key(Key::Enter);
    bench.key(Key::Text(" ".to_owned()));
    assert!(bench.listens());
    bench.key(Key::Escape);
    assert!(!bench.listens() && bench.told().is_none());
    assert!(bench.rt.state.state.desk.ui().settings_open, "Escape stops the listening, not the settings");
    assert_eq!(bench.saved(), None);
}

#[test]
fn the_keys_of_the_window_do_nothing_while_a_row_listens() {
    let mut bench = Bench::shortcuts();
    bench.click("shortcut-newSession");
    bench.press(Key::Command('k'), CMD);
    assert!(!bench.is_open());
    // Tab is a key like another
    bench.key(Key::Tab);
    assert_eq!(bench.saved(), Some(json!({ "shortcuts": { "newSession": "Tab" } })));
}

#[test]
fn a_row_stops_listening_when_the_user_goes_elsewhere() {
    let mut bench = Bench::shortcuts();
    bench.click(SEARCH);
    bench.click(SEARCH);
    assert!(!bench.listens(), "a second click");
    bench.click(SEARCH);
    bench.click("shortcut-settings");
    assert_eq!(bench.rt.state.palette.listening.map(|action| action.as_str()), Some("settings"));
    bench.act(|desk| desk.open_settings(true, Some(SettingsSection::General), None));
    assert!(!bench.listens(), "another section");
    bench.act(|desk| desk.open_settings(true, Some(SettingsSection::Shortcuts), None));
    bench.click(SEARCH);
    bench.act(|desk| desk.open_settings(false, None, None));
    assert!(!bench.listens(), "the settings closed");
}

#[test]
fn all_the_shortcuts_are_put_back_at_once() {
    let mut bench = Bench::shortcuts();
    assert!(!bench.there("shortcuts-reset-all"));
    bench.click(SEARCH);
    bench.press(Key::Command('p'), CMD);
    bench.click("shortcut-tagSession");
    bench.key(Key::Text("g".to_owned()));
    bench.saved();
    bench.click("shortcuts-reset-all");
    assert_eq!(bench.saved(), Some(json!({ "shortcuts": {} })));
    assert!(!bench.there("shortcuts-reset-all"));
}
