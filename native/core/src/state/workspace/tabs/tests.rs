use serde_json::{Value, json};

use super::*;
use crate::state::workspace::Notice;
use crate::state::workspace::terminal::chunks_of;
use crate::state::workspace::testing::{MACHINE, THERE, asked, connected, hear, machines, notices, with_machine};
use crate::state::{Effects, State};

fn tab(id: &str, session: &str) -> TerminalTab {
    TerminalTab { id: id.into(), session_id: session.into(), title: id.into(), ..TerminalTab::default() }
}

fn tabs(ids: &[&str]) -> Vec<TerminalTab> {
    ids.iter().map(|id| tab(id, "s1")).collect()
}

fn pairs<V: Clone>(list: &[(&str, V)]) -> BTreeMap<String, V> {
    list.iter().map(|(key, value)| ((*key).to_owned(), value.clone())).collect()
}

fn active(list: &[(&str, &str)]) -> BTreeMap<String, String> {
    list.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect()
}

fn paste(text: &str, run: bool) -> Paste {
    Paste { text: text.into(), run }
}

fn waiting(session: &str, what: Option<Paste>) -> Opening {
    Opening { session_id: session.into(), paste: what, run: None }
}

fn click(state: &mut State, act: impl FnOnce(&mut Tabs, &Store, &mut Effects)) -> Effects {
    let mut effects = Effects::default();
    act(&mut state.workspace.tabs, &state.store, &mut effects);
    effects
}

fn listed(state: &mut State, list: Value, machine: Option<&str>, available: bool) -> Effects {
    hear(state, json!({ "t": "terminalTabs", "available": available, "tabs": list, "machine": machine }))
}

fn told(id: &str, session: &str) -> Value {
    json!({ "id": id, "sessionId": session, "title": id })
}

fn answered(state: &mut State, request: &str, terminal: Option<&str>, error: Option<&str>, machine: Option<&str>) -> Effects {
    hear(state, json!({ "t": "terminalOpened", "requestId": request, "terminalId": terminal, "error": error, "machine": machine }))
}

/// The request asked for by the last click.
fn request(effects: &Effects) -> String {
    let open = effects.send.iter().find(|message| message["t"] == "terminalOpen").expect("a tab asked for");
    open["requestId"].as_str().unwrap().to_owned()
}

fn book(state: &State) -> &Book {
    state.workspace.tabs.book()
}

/// show a session’s first tab when none was shown
#[test]
fn show_a_sessions_first_tab() {
    let after = after_tabs(Book::default(), vec![tab("a", "s1"), tab("b", "s1"), tab("c", "s2")]);
    assert_eq!(after.active, active(&[("s1", "a"), ("s2", "c")]));
}

/// keep the shown tab while it is there, even when another page opens one
#[test]
fn keep_the_shown_tab_while_it_is_there() {
    let before = Book { tabs: tabs(&["a", "b"]), active: active(&[("s1", "b")]), opening: pairs(&[("r1", waiting("s1", Some(paste("ls", false))))]), ..Book::default() };
    let after = after_tabs(before, tabs(&["a", "b", "c"]));
    assert_eq!(after.active["s1"], "b");
    assert!(after.pastes.is_empty());
    assert_eq!(after.opening.keys().collect::<Vec<_>>(), ["r1"]);
}

/// show the tab this page asked for once the server answers its request, with what waited to be pasted in it
#[test]
fn show_the_tab_this_window_asked_for() {
    let what = paste("npm test", false);
    let asked = Book { tabs: tabs(&["a"]), active: active(&[("s1", "a")]), opening: pairs(&[("r1", waiting("s1", Some(what.clone())))]), ..Book::default() };
    // whichever comes first, the answer or the list
    let answer_first = after_tabs(after_opened(asked.clone(), "r1", Some("b")), tabs(&["a", "b"]));
    let list_first = after_opened(after_tabs(asked, tabs(&["a", "b"])), "r1", Some("b"));
    for after in [answer_first, list_first] {
        assert_eq!(after.active["s1"], "b");
        assert_eq!(after.pastes, pairs(&[("b", what.clone())]));
        assert!(after.opening.is_empty());
    }
}

/// forget a refused request, so the next one asks again
#[test]
fn forget_a_refused_request() {
    let asked = Book { tabs: tabs(&["a"]), active: active(&[("s1", "a")]), opening: pairs(&[("r1", waiting("s1", Some(paste("ls", true))))]), ..Book::default() };
    let after = after_opened(asked, "r1", None);
    assert_eq!(after.active, active(&[("s1", "a")]));
    assert!(after.pastes.is_empty());
    assert_eq!(opening_for(&after, "s1"), None);
}

/// give a closed shown tab’s place to the one after it, else the one before
#[test]
fn give_a_closed_shown_tabs_place_to_a_neighbour() {
    let before = Book { tabs: tabs(&["a", "b", "c"]), active: active(&[("s1", "b")]), ..Book::default() };
    assert_eq!(after_tabs(before.clone(), tabs(&["a", "c"])).active["s1"], "c");
    let last = Book { active: active(&[("s1", "c")]), ..before };
    assert_eq!(after_tabs(last, tabs(&["a", "b"])).active["s1"], "b");
}

/// forget a session whose last tab closed, and the paste of a tab gone
#[test]
fn forget_a_session_whose_last_tab_closed() {
    let before = Book { tabs: vec![tab("a", "s1"), tab("b", "s2")], active: active(&[("s1", "a"), ("s2", "b")]), pastes: pairs(&[("a", paste("ls", true))]), ..Book::default() };
    let after = after_tabs(before, vec![tab("b", "s2")]);
    assert_eq!(after.active, active(&[("s2", "b")]));
    assert!(after.pastes.is_empty());
}

/// are listed apart: neither computer’s list takes the other’s tabs, nor says it has no terminal
#[test]
fn are_listed_apart() {
    let mut state = with_machine();
    let ids = |state: &State| {
        let mut ids: Vec<String> = book(state).tabs.iter().map(|tab| tab.id.clone()).collect();
        ids.sort();
        ids
    };
    listed(&mut state, json!([told("a", "s1")]), None, true);
    listed(&mut state, json!([told("abcd1234_t1", THERE)]), Some(MACHINE), false);
    assert_eq!(ids(&state), ["a", "abcd1234_t1"]);
    assert!(state.workspace.tabs.available());
    listed(&mut state, json!([told("b", "s1")]), None, true);
    assert_eq!(ids(&state), ["abcd1234_t1", "b"]);
    listed(&mut state, json!([]), Some(MACHINE), true);
    assert_eq!(ids(&state), ["b"]);
}

/// is always the built-in one, whatever this computer’s settings and terminal
#[test]
fn a_machines_terminal_is_always_the_built_in_one() {
    let mut state = with_machine();
    let effects = click(&mut state, |tabs, store, effects| tabs.open_terminal(Some(THERE), Some(THERE), store, effects));
    assert!(state.workspace.tabs.shown(THERE));
    assert_eq!(asked(&effects), ["terminalOpen"]);
    click(&mut state, |tabs, store, effects| tabs.open_terminal(Some(THERE), Some(THERE), store, effects));
    assert!(!state.workspace.tabs.shown(THERE));
}

/// opens a window for a session of this computer, as before
#[test]
fn opens_a_window_for_a_session_of_this_computer() {
    let mut state = connected();
    let effects = click(&mut state, |tabs, store, effects| tabs.open_terminal(Some("here"), Some("here"), store, effects));
    assert_eq!(effects.send, [json!({ "t": "openTerminal", "sessionId": "here" })]);
    // and the panel when the settings say so and the server has a terminal
    hear(&mut state, json!({ "t": "preferences", "preferences": { "terminalMode": "internal" } }));
    listed(&mut state, json!([]), None, true);
    let effects = click(&mut state, |tabs, store, effects| tabs.open_terminal(Some("here"), Some("here"), store, effects));
    assert_eq!(asked(&effects), ["terminalOpen"]);
    let effects = click(&mut state, |tabs, store, effects| tabs.open_terminal(None, None, store, effects));
    assert_eq!(effects.send, [json!({ "t": "openTerminal" })]);
}

/// keeps no command for later while the machine is away, and says so
#[test]
fn keeps_no_command_for_later_while_the_machine_is_away() {
    let mut state = with_machine();
    listed(&mut state, json!([told("abcd1234_t1", THERE)]), Some(MACHINE), true);
    machines(&mut state, "offline");
    let effects = click(&mut state, |tabs, store, effects| tabs.run(THERE, paste("rm -r build", true), store, effects));
    assert!(book(&state).pastes.is_empty() && effects.send.is_empty());
    assert_eq!(notices(&effects), [Notice::MachineOffline("Studio".into())]);
}

/// does not blame the machine when this computer’s own connection is down
#[test]
fn does_not_blame_the_machine_for_this_computers_connection() {
    let mut state = with_machine();
    listed(&mut state, json!([told("abcd1234_t1", THERE)]), Some(MACHINE), true);
    state.lost();
    let effects = click(&mut state, |tabs, store, effects| tabs.run(THERE, paste("ls", true), store, effects));
    assert!(book(&state).pastes.is_empty() && effects.send.is_empty());
    assert_eq!(notices(&effects), [Notice::NotConnected]);
}

#[test]
fn no_command_waits_for_this_computer_to_come_back_either() {
    let mut state = connected();
    listed(&mut state, json!([told("t1", "here")]), None, true);
    state.lost();
    let effects = click(&mut state, |tabs, store, effects| tabs.run("here", paste("ls", true), store, effects));
    assert!(book(&state).pastes.is_empty());
    assert_eq!(notices(&effects), [Notice::NotConnected]);
}

/// drops what still waited to be run there when the machine is lost, and says so
#[test]
fn drops_what_waited_for_a_lost_machine() {
    let mut state = with_machine();
    listed(&mut state, json!([told("abcd1234_t1", THERE)]), Some(MACHINE), true);
    listed(&mut state, json!([told("mine", "here")]), None, true);
    click(&mut state, |tabs, store, effects| {
        tabs.run(THERE, paste("ls", true), store, effects);
        tabs.run("here", paste("ls", true), store, effects);
        tabs.open_tab("abcd1234_s2", Some(paste("ls", true)), None, store, effects);
        tabs.open_tab("here", None, None, store, effects);
    });
    let effects = machines(&mut state, "offline");
    assert_eq!(book(&state).pastes.keys().collect::<Vec<_>>(), ["mine"]);
    assert_eq!(book(&state).opening.values().map(|opening| opening.session_id.as_str()).collect::<Vec<_>>(), ["here"]);
    assert_eq!(notices(&effects), [Notice::MachineDropped("Studio".into())]);
}

/// takes the answer of the computer asked only, for a tab here as for one there
#[test]
fn takes_the_answer_of_the_computer_asked_only() {
    for (session, others, from) in [("here", [Some(MACHINE), Some(MACHINE)], None), (THERE, [Some("efgh5678"), None], Some(MACHINE))] {
        let mut state = with_machine();
        let effects = click(&mut state, |tabs, store, effects| tabs.open_tab(session, Some(paste("ls", true)), None, store, effects));
        let request = request(&effects);
        let before = book(&state).clone();
        for machine in others {
            for (terminal, error) in [(Some("planted"), None), (None, Some("planted"))] {
                let effects = answered(&mut state, &request, terminal, error, machine);
                assert_eq!(notices(&effects), [], "{session}");
            }
        }
        assert_eq!(book(&state), &before, "{session}");
        answered(&mut state, &request, Some("t1"), None, from);
        assert_eq!(book(&state).active, active(&[(session, "t1")]));
        assert!(book(&state).opening.is_empty());
    }
}

/// shows no refusal a machine sends for nothing asked of it
#[test]
fn shows_no_refusal_a_machine_sends_for_nothing_asked() {
    let mut state = with_machine();
    let effects = answered(&mut state, "never", None, Some("planted"), Some(MACHINE));
    assert_eq!(notices(&effects), []);
}

#[test]
fn a_refusal_asked_for_is_said_in_the_servers_words() {
    let mut state = connected();
    let effects = click(&mut state, |tabs, store, effects| tabs.open_tab("here", None, None, store, effects));
    let effects = answered(&mut state, &request(&effects), None, Some("no folder"), None);
    assert_eq!(notices(&effects), [Notice::Server("no folder".into())]);
    assert!(book(&state).opening.is_empty());
}

/// says nothing when nothing waited
#[test]
fn says_nothing_when_nothing_waited() {
    let mut state = with_machine();
    listed(&mut state, json!([told("abcd1234_t1", THERE)]), Some(MACHINE), true);
    assert_eq!(notices(&machines(&mut state, "offline")), []);
}

#[test]
fn a_command_waiting_when_the_connection_is_lost_is_dropped_and_said() {
    // one waiting for a tab asked for, one for a tab whose view has not taken it yet
    for listed_tab in [false, true] {
        let mut state = connected();
        if listed_tab {
            listed(&mut state, json!([told("t1", "here")]), None, true);
        }
        click(&mut state, |tabs, store, effects| tabs.run("here", paste("rm -r build", true), store, effects));
        let effects = state.lost();
        assert!(book(&state).opening.is_empty() && book(&state).pastes.is_empty());
        assert_eq!(notices(&effects), [Notice::NotConnected], "{listed_tab}");
    }
}

#[test]
fn a_tab_asked_for_with_no_command_is_forgotten_quietly() {
    let mut state = connected();
    click(&mut state, |tabs, store, effects| tabs.open_tab("here", None, None, store, effects));
    let effects = state.lost();
    assert!(book(&state).opening.is_empty());
    assert_eq!(notices(&effects), []);
}

#[test]
fn a_server_without_a_terminal_answers_nothing_asked() {
    let mut state = connected();
    click(&mut state, |tabs, store, effects| tabs.open_tab("here", None, None, store, effects));
    listed(&mut state, json!([]), None, false);
    assert!(book(&state).opening.is_empty() && !state.workspace.tabs.available());
}

#[test]
fn a_shown_panel_has_a_tab_and_runs_in_it() {
    let mut state = connected();
    let effects = click(&mut state, |tabs, store, effects| tabs.show("here", true, store, effects));
    let request = request(&effects);
    assert!(request.len() > 1);
    assert_eq!(effects.send[0]["cols"], 80);
    // a second click asks nothing more, and a command waits for that tab
    assert!(click(&mut state, |tabs, store, effects| tabs.run("here", paste("ls", false), store, effects)).send.is_empty());
    answered(&mut state, &request, Some("t1"), None, None);
    assert_eq!(book(&state).pastes["t1"], paste("ls", false));
    click(&mut state, |tabs, _, effects| tabs.pasted("t1", effects));
    assert!(book(&state).pastes.is_empty());
    listed(&mut state, json!([told("t1", "here"), told("t2", "here")]), None, true);
    click(&mut state, |tabs, _, effects| tabs.pick("here", "t2", effects));
    click(&mut state, |tabs, store, effects| tabs.run("here", paste("pwd", true), store, effects));
    assert_eq!(book(&state).pastes["t2"], paste("pwd", true));
    let effects = click(&mut state, |tabs, store, effects| tabs.close("t2", store, effects));
    assert_eq!(effects.send, [json!({ "t": "terminalClose", "terminalId": "t2" })]);
}

#[test]
fn a_new_tab_starts_at_the_size_last_fitted() {
    let mut state = connected();
    state.workspace.tabs.note_size(120, 40);
    let effects = click(&mut state, |tabs, store, effects| tabs.open_tab("here", None, None, store, effects));
    assert_eq!((&effects.send[0]["cols"], &effects.send[0]["rows"]), (&json!(120), &json!(40)));
}

#[test]
fn the_panels_height_is_kept_and_never_too_small() {
    let mut tabs = Tabs::default();
    assert_eq!(tabs.height(), 260.0);
    let mut effects = Effects::default();
    tabs.set_height(50.0, &mut effects);
    assert_eq!(tabs.height(), 120.0);
    tabs.set_height(301.4, &mut effects);
    assert_eq!(tabs.height(), 301.0);
}

/// goes in pieces the server takes, which put back together give it whole
#[test]
fn goes_in_pieces_the_server_takes() {
    let text = "x".repeat(25);
    let chunks: Vec<&str> = chunks_of(&text, 10).collect();
    assert_eq!(chunks.iter().map(|chunk| chunk.len()).collect::<Vec<_>>(), [10, 10, 5]);
    assert_eq!(chunks.concat(), text);
}

/// never cuts a character in two
#[test]
fn never_cuts_a_character_in_two() {
    let text = format!("{}\u{1F600}y", "x".repeat(9));
    assert_eq!(chunks_of(&text, 10).collect::<Vec<_>>(), ["xxxxxxxxx", "\u{1F600}y"]);
}

/// sends nothing for nothing
#[test]
fn sends_nothing_for_nothing() {
    assert_eq!(chunks_of("", 10).count(), 0);
}

#[test]
fn the_terminals_shortcut_is_the_one_of_the_settings() {
    let mut state = connected();
    let press = |key: &'static str| KeyPress { key, code: "", meta: true, ctrl: false, alt: true, shift: false };
    assert!(is_terminal_shortcut(&press("t"), &state.store));
    assert!(!is_terminal_shortcut(&press("y"), &state.store));
    hear(&mut state, json!({ "t": "preferences", "preferences": { "shortcuts": { "terminal": "Mod+Alt+y" } } }));
    assert!(is_terminal_shortcut(&press("y"), &state.store));
}

#[test]
fn a_command_of_the_project_runs_once_in_a_tab_of_its_own() {
    let mut state = connected();
    let dev = ProjectCommand { name: "dev".into(), command: "npm run dev".into() };
    let effects = click(&mut state, |tabs, store, effects| tabs.run_command("here", &dev, store, effects));
    assert_eq!((asked(&effects), &effects.send[0]["run"]), (vec!["terminalOpen"], &json!({ "name": "dev", "command": "npm run dev" })));
    assert!(state.workspace.tabs.shown("here"));
    let effects = click(&mut state, |tabs, store, effects| tabs.run_command("here", &dev, store, effects));
    assert!(effects.send.is_empty(), "it was asked already");
    let ran = |code: Option<i64>| json!([told("t0", "here"), { "id": "t1", "sessionId": "here", "title": "dev", "run": "dev", "exitCode": code }]);
    listed(&mut state, ran(None), None, true);
    state.workspace.tabs.book.opening.clear();
    assert!(state.workspace.tabs.runs("here", "dev") && !state.workspace.tabs.runs("here", "test"));
    let effects = click(&mut state, |tabs, store, effects| tabs.run_command("here", &dev, store, effects));
    assert!(effects.send.is_empty(), "it runs: its tab is shown");
    assert_eq!(book(&state).active["here"], "t1");
    click(&mut state, |tabs, store, effects| tabs.run("here", paste("ls", true), store, effects));
    assert_eq!(book(&state).pastes.keys().collect::<Vec<_>>(), ["t0"], "a code block never goes to a tab that runs a command");
    listed(&mut state, ran(Some(1)), None, true);
    let effects = click(&mut state, |tabs, store, effects| tabs.run_command("here", &dev, store, effects));
    assert_eq!(asked(&effects), ["terminalClose", "terminalOpen"]);
}

#[test]
fn each_computer_lists_its_own_servers() {
    let mut state = with_machine();
    let at = |state: &State| state.workspace.tabs.servers().iter().map(|server| server.port).collect::<Vec<_>>();
    hear(&mut state, json!({ "t": "devServers", "servers": [{ "sessionId": "here", "port": 5173, "name": "dev" }] }));
    hear(&mut state, json!({ "t": "devServers", "machine": MACHINE, "servers": [{ "sessionId": THERE, "port": 3000, "name": "node" }] }));
    assert_eq!(at(&state), [5173, 3000]);
    assert_eq!(servers_of(state.workspace.tabs.servers(), THERE).count(), 1);
    hear(&mut state, json!({ "t": "devServers", "servers": [] }));
    assert_eq!(at(&state), [3000]);
}
