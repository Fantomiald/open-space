//! The notes and the recap in a whole window, by real clicks and keys, on messages the tests give.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::words::{self, t};

use crate::{Snowkite, app};

const V1: &str = "00000000000000a1";
const V2: &str = "00000000000000a2";
const V3: &str = "00000000000000a3";

struct Bench {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn session(id: &str, state: &str, more: Value) -> Value {
    let mut session = json!({ "id": id, "name": format!("Name {id}"), "title": null, "state": state, "turns": 1, "lastSeq": 5, "cwd": "/work/app" });
    session.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    session
}

impl Bench {
    fn new(sessions: &[Value], more: &Value) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, none) = unbounded();
        let mut rt = app(Snowkite::new(outbox, none, None, None)).headless_runtime((1440., 900.), Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        let mut bench = Self { rt, up, sent };
        bench.draw();
        bench.hello(sessions, more);
        bench
    }

    fn hello(&mut self, sessions: &[Value], more: &Value) {
        let mut hello = json!({ "t": "hello", "onboarded": true, "sessions": sessions, "preferences": { "language": "en", "favoriteNotes": ["atlas.md"], "absenceRecap": true } });
        hello.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        self.hears(&hello);
    }

    fn draw(&mut self) {
        for _ in 0..3 {
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    fn wait(&mut self, seconds: f64) {
        for _ in 0..(seconds * 60.0).ceil() as usize {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn hears(&mut self, value: &Value) {
        let text = value.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn cut(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.draw();
    }

    fn back(&mut self) {
        self.up.store(true, Ordering::SeqCst);
        self.hello(&[], &json!({}));
    }

    fn there(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting && one.opacity > 0.0)
    }

    fn at(&self, key: &str) -> [f32; 4] {
        let found = self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting);
        found.unwrap_or_else(|| panic!("{key} is not drawn")).rect
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.at(key);
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.draw();
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.draw();
    }

    fn press(&mut self, key: Key) {
        self.key(key, Mods::default());
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
            self.rt.frame(1.0 / 60.0);
        }
        self.draw();
    }

    fn focused(&self) -> Option<String> {
        self.rt.elements().into_iter().find(|one| one.focused).and_then(|one| one.key)
    }

    fn says(&self, words: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(words)
    }

    /// What was sent of the notes and to the sessions since the last look; the folder listed again and again left out.
    fn sent(&self) -> Vec<Value> {
        const KINDS: [&str; 9] = ["readNote", "writeNote", "renameNote", "deleteNote", "searchNotes", "send", "reply", "answer", "runTrigger"];
        self.sent
            .try_iter()
            .map(|text| serde_json::from_str::<Value>(&text).expect("a message"))
            .filter(|message| KINDS.contains(&message["t"].as_str().unwrap_or_default()))
            .collect()
    }

    fn board(&mut self, open: bool) {
        self.rt.update(|app, tx| app.act(tx, |desk| desk.open_board(open)));
        self.draw();
    }

    fn lists(&mut self, files: &[(&str, u64)]) {
        let files: Vec<Value> = files.iter().map(|(name, mtime)| json!({ "name": name, "mtime": mtime })).collect();
        self.hears(&json!({ "t": "notes", "folder": "/Users/someone/notes", "files": files }));
    }

    fn note(&mut self, outcome: &str, name: &str, text: &str, version: &str, mtime: u64) {
        self.hears(&json!({ "t": "note", "outcome": outcome, "note": { "name": name, "text": text, "version": version, "mtime": mtime } }));
    }

    fn recap(&mut self, open: bool) {
        self.rt.update(|app, tx| app.act(tx, |desk| desk.open_recap(open)));
        self.draw();
    }

    fn recap_open(&self) -> bool {
        self.rt.state.state.desk.ui().recap_open
    }

    fn unseen(&self, id: &str) -> bool {
        self.rt.state.state.store.seen().get(id).copied().unwrap_or(0) < 5
    }
}

const FILES: [(&str, u64); 3] = [("meadow.md", 10), ("atlas.md", 5), ("river.md", 20)];

/// The board on three notes, the starred one read.
fn board() -> Bench {
    let mut bench = Bench::new(&[], &json!({}));
    bench.board(true);
    bench.lists(&FILES);
    bench.note("read", "atlas.md", "# Atlas\n\nThe plan of the app.", V1, 5);
    bench.sent();
    bench
}

fn write(name: &str, text: &str, version: Option<&str>) -> Value {
    json!({ "t": "writeNote", "name": name, "text": text, "version": version })
}

/// The board, "Atlas" being written, "!" typed at its end.
fn writing() -> Bench {
    let mut bench = board();
    bench.click("board-edit");
    assert_eq!(bench.focused().as_deref(), Some("board-editor"));
    bench.press(Key::End);
    bench.types("!");
    bench
}

const TYPED: &str = "# Atlas\n\nThe plan of the app.!";

#[test]
fn the_board_opens_on_its_search_with_the_starred_note_read_first() {
    let mut bench = Bench::new(&[], &json!({}));
    bench.board(true);
    assert!(bench.says(t().board.loading));
    assert_eq!(bench.focused().as_deref(), Some("board-search"));
    bench.lists(&FILES);
    assert_eq!(bench.sent(), [json!({ "t": "readNote", "name": "atlas.md" })]);
    bench.note("read", "atlas.md", "# Atlas\n\nThe plan of the app.", V1, 5);
    assert!(bench.says("The plan of the app."));
    let tops = ["tab-atlas.md", "tab-river.md", "tab-meadow.md"].map(|key| bench.at(key)[1]);
    assert!(tops.is_sorted(), "the starred one, then the last changed: {tops:?}");
    bench.click("tab-river.md");
    assert_eq!(bench.sent(), [json!({ "t": "readNote", "name": "river.md" })]);
    bench.press(Key::Escape);
    assert!(!bench.rt.state.state.desk.ui().board_open);
}

#[test]
fn what_is_typed_is_saved_by_itself_from_the_version_it_started_from() {
    let mut bench = writing();
    assert_eq!(bench.sent(), Vec::<Value>::new(), "not at each key");
    bench.wait(1.0);
    assert_eq!(bench.sent(), [write("atlas.md", TYPED, Some(V1))]);
    bench.types("!");
    bench.wait(1.0);
    assert_eq!(bench.sent(), Vec::<Value>::new(), "the next one waits for the version of this one");
    bench.note("saved", "atlas.md", TYPED, V2, 30);
    assert_eq!(bench.sent(), [write("atlas.md", &format!("{TYPED}!"), Some(V2))]);
    bench.note("saved", "atlas.md", &format!("{TYPED}!"), V3, 31);
    bench.press(Key::Escape);
    assert!(!bench.there("board-editor") && bench.rt.state.state.desk.ui().board_open, "Escape goes back to reading");
    assert!(bench.says("The plan of the app.!!"));
    bench.key(Key::Command('e'), Mods { cmd: true, ..Mods::default() });
    assert!(bench.there("board-editor"));
    bench.wait(1.0);
    assert_eq!(bench.sent(), Vec::<Value>::new());
}

#[test]
fn a_new_note_is_named_made_and_written_at_once() {
    let mut bench = board();
    bench.click("board-add");
    assert_eq!(bench.focused().as_deref(), Some("board-new"));
    bench.types("a/b");
    assert!(bench.says(&t().board.bad_name.replace('"', "\\\"")));
    bench.press(Key::Enter);
    assert_eq!(bench.sent(), Vec::<Value>::new());
    bench.press(Key::Escape);
    assert!(!bench.there("board-new") && bench.rt.state.state.desk.ui().board_open);
    bench.click("board-add");
    bench.types("forest");
    bench.press(Key::Enter);
    assert_eq!(bench.sent(), [write("forest.md", "# forest\n\n", None)]);
    // listed without it meanwhile: it is still awaited
    bench.lists(&FILES);
    assert_eq!(bench.sent(), Vec::<Value>::new());
    bench.note("saved", "forest.md", "# forest\n\n", V1, 40);
    bench.lists(&[("forest.md", 40), ("atlas.md", 5)]);
    assert_eq!(bench.focused().as_deref(), Some("board-editor"));
}

#[test]
fn a_note_is_renamed_and_opens_under_its_new_name() {
    let mut bench = board();
    bench.click("board-rename");
    assert_eq!(bench.focused().as_deref(), Some("board-new-name"));
    bench.key(Key::Command('a'), Mods { cmd: true, ..Mods::default() });
    bench.types("river");
    assert!(bench.says(&(t().board.taken)("river")));
    bench.press(Key::Enter);
    assert_eq!(bench.sent(), Vec::<Value>::new());
    bench.types("s");
    bench.press(Key::Enter);
    assert_eq!(bench.sent(), [json!({ "t": "renameNote", "name": "atlas.md", "newName": "rivers.md" })]);
    bench.lists(&[("rivers.md", 5), ("river.md", 20)]);
    assert_eq!(bench.sent(), [json!({ "t": "readNote", "name": "rivers.md" })]);
}

#[test]
fn a_note_is_deleted_after_a_question_and_the_first_one_opens() {
    let mut bench = board();
    bench.click("board-delete");
    assert!(bench.says(&(t().board.delete_ask)("atlas")));
    assert_eq!(bench.focused().as_deref(), Some("sure-yes"));
    bench.click("sure-no");
    assert!(!bench.there("sure-yes"));
    bench.click("board-delete");
    bench.click("sure-yes");
    assert_eq!(bench.sent(), [json!({ "t": "deleteNote", "name": "atlas.md" })]);
    bench.lists(&[("meadow.md", 10), ("river.md", 20)]);
    assert_eq!(bench.sent(), [json!({ "t": "readNote", "name": "river.md" })]);
}

#[test]
fn a_change_the_folder_never_shows_gives_the_note_back() {
    let mut bench = board();
    bench.click("board-delete");
    bench.click("sure-yes");
    bench.sent();
    bench.lists(&FILES);
    assert_eq!(bench.sent(), Vec::<Value>::new(), "it may still come");
    bench.wait(3.2);
    bench.lists(&FILES);
    assert_eq!(bench.sent(), [json!({ "t": "readNote", "name": "atlas.md" })]);
}

#[test]
fn a_note_changed_by_a_session_is_read_again_unless_it_is_being_written() {
    let mut bench = board();
    bench.lists(&[("atlas.md", 50)]);
    assert_eq!(bench.sent(), [json!({ "t": "readNote", "name": "atlas.md" })]);
    bench.note("read", "atlas.md", "From a session", V2, 50);
    assert!(bench.says("From a session"));
    bench.click("board-edit");
    bench.press(Key::End);
    bench.types("!");
    bench.lists(&[("atlas.md", 60)]);
    assert_eq!(bench.sent(), Vec::<Value>::new(), "not over what is typed");
}

#[test]
fn a_note_changed_while_it_is_written_asks_what_to_keep() {
    let conflict = || {
        let mut bench = writing();
        bench.wait(1.0);
        bench.sent();
        bench.note("conflict", "atlas.md", "From a session", V2, 50);
        assert!(bench.says(t().session.explorer.conflict));
        bench.wait(1.0);
        assert_eq!(bench.sent(), Vec::<Value>::new(), "nothing goes before the answer");
        bench
    };
    let mut mine = conflict();
    mine.click("board-keep");
    assert_eq!(mine.sent(), [write("atlas.md", TYPED, Some(V2))]);
    mine.note("saved", "atlas.md", TYPED, V3, 60);
    assert!(!mine.there("board-keep"));

    let mut disk = conflict();
    disk.click("board-take");
    assert!(!disk.there("board-take") && disk.says("From a session"));
    disk.wait(1.0);
    assert_eq!(disk.sent(), Vec::<Value>::new());
}

#[test]
fn a_question_left_without_an_answer_is_asked_again_with_what_was_typed() {
    let mut bench = writing();
    bench.wait(1.0);
    bench.sent();
    bench.click("tab-river.md");
    // the answer comes once another note is open
    bench.note("conflict", "atlas.md", "From a session", V2, 50);
    bench.wait(0.2);
    assert!(!bench.there("board-keep"));
    let toasts: Vec<_> = bench.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.clone()).collect();
    assert_eq!(toasts, [format!("atlas: {}", t().session.explorer.conflict)], "it is said");
    bench.note("read", "river.md", "River", V1, 20);
    bench.sent();
    bench.board(false);
    bench.board(true);
    bench.click("tab-atlas.md");
    bench.note("read", "atlas.md", "From a session", V2, 50);
    bench.click("board-keep");
    assert!(bench.sent().contains(&write("atlas.md", TYPED, Some(V2))));
}

#[test]
fn what_is_typed_with_no_server_is_sent_once_it_is_back_even_closed() {
    let mut bench = writing();
    bench.cut();
    bench.wait(1.0);
    assert!(bench.says(t().settings.no_server));
    bench.board(false);
    assert_eq!(bench.sent(), Vec::<Value>::new());
    bench.back();
    assert_eq!(bench.sent(), [write("atlas.md", TYPED, Some(V1))]);
}

#[test]
fn a_save_whose_answer_was_lost_is_sent_again_and_is_no_conflict_with_itself() {
    let mut bench = writing();
    bench.wait(1.0);
    assert_eq!(bench.sent().len(), 1);
    bench.cut();
    bench.types("?");
    bench.back();
    bench.wait(1.0);
    let sent = bench.sent();
    assert_eq!(sent.first().map(|one| &one["t"]), Some(&json!("writeNote")));
    // the first one had arrived: the disk holds what this window wrote
    bench.note("conflict", "atlas.md", TYPED, V2, 50);
    assert!(!bench.there("board-keep"));
    assert_eq!(bench.sent().last(), Some(&write("atlas.md", &format!("{TYPED}?"), Some(V2))));
}

#[test]
fn a_save_the_server_could_not_make_is_not_taken_for_saved() {
    let mut bench = writing();
    bench.wait(1.0);
    assert_eq!(bench.sent().len(), 1);
    // the disk is full: an error is said, and no note comes back
    bench.lists(&FILES);
    bench.lists(&FILES);
    assert!(bench.says(t().session.explorer.unsaved));
    bench.types("?");
    bench.wait(1.0);
    assert_eq!(bench.sent(), [write("atlas.md", &format!("{TYPED}?"), Some(V1))], "typing tries again");
    bench.lists(&FILES);
    bench.lists(&FILES);
    bench.board(false);
    assert_eq!(bench.rt.state.state.desk.ui().toasts.len(), 1, "closed on it, it is said");
    bench.board(true);
    bench.click("tab-atlas.md");
    bench.note("read", "atlas.md", "# Atlas\n\nThe plan of the app.", V1, 5);
    assert!(bench.there("board-keep"), "and it is still there");
}

#[test]
fn the_search_lists_the_notes_found_and_marks_them() {
    let mut bench = board();
    bench.types("plan");
    assert!(bench.says(t().board.searching));
    bench.wait(0.4);
    assert_eq!(bench.sent(), [json!({ "t": "searchNotes", "query": "plan" })]);
    bench.hears(&json!({ "t": "noteMatches", "query": "plan", "matches": [{ "name": "river.md", "count": 2, "excerpt": "a plan of the river" }] }));
    assert!(bench.there("tab-river.md") && !bench.there("tab-meadow.md") && bench.says("a plan of the river"));
    bench.press(Key::Enter);
    assert_eq!(bench.sent(), [json!({ "t": "readNote", "name": "river.md" })]);
    bench.press(Key::Escape);
    assert!(bench.there("tab-meadow.md") && bench.rt.state.state.desk.ui().board_open, "Escape empties it first");
    bench.press(Key::Escape);
    assert!(!bench.rt.state.state.desk.ui().board_open);
}

#[test]
fn a_star_is_put_and_taken_away() {
    let mut bench = board();
    assert!(bench.at("star-atlas.md")[0] > bench.at("tab-atlas.md")[0] + 150.0, "at the end of its line");
    bench.click("star-river.md");
    let sent = bench.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).unwrap()).find(|one| one["t"] == "preferences");
    assert_eq!(sent.map(|one| one["preferences"].clone()), Some(json!({ "favoriteNotes": ["atlas.md", "river.md"] })));
}

#[test]
fn an_empty_folder_says_what_the_board_is_for() {
    let mut bench = Bench::new(&[], &json!({}));
    bench.board(true);
    bench.lists(&[]);
    assert!(bench.says(&(t().board.empty)("~/notes")));
    bench.click("board-help");
    assert!(bench.says(t().board.help_folder));
}

const DAY: u64 = 86_400_000;

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64
}

/// "here" is the one shown; "ask" waits for a permission, "choose" for a choice, "todo" left something to do, "bad" stopped on an error, "old" and
/// "new" finished.
fn away() -> Vec<Value> {
    let at = |minutes: u64| now() - minutes * 60_000;
    let options = json!([{ "label": "Red (recommended)", "description": "warm" }, { "label": "Blue", "description": "" }]);
    vec![
        session("here", "work", json!({ "stateSince": at(1) })),
        session("old", "wait", json!({ "stateSince": at(50), "result": { "text": "Old result", "turn": 1 } })),
        session("new", "wait", json!({ "stateSince": at(10), "result": { "text": "New result", "turn": 1 } })),
        session("bad", "error", json!({ "stateSince": at(20), "error": "It broke" })),
        session("todo", "wait", json!({ "stateSince": at(30), "pending": [{ "id": "p1", "text": "Buy the domain", "since": at(30) }] })),
        session(
            "choose",
            "perm",
            json!({ "stateSince": at(5), "permissions": [{ "requestId": "r2", "tool": "AskUserQuestion", "questions": [{ "question": "Which color?", "header": "Color", "options": options, "multiSelect": false }] }] }),
        ),
        session("ask", "perm", json!({ "stateSince": at(8), "permissions": [{ "requestId": "r1", "tool": "Bash", "detail": "npm test" }] })),
    ]
}

fn recap() -> Bench {
    let mut bench = Bench::new(&away(), &json!({ "absence": { "from": now() - DAY / 2, "to": now() + 1000 } }));
    bench.recap(true);
    bench.wait(0.5);
    bench.sent();
    bench
}

#[test]
fn the_recap_lists_what_waits_then_what_failed_then_what_finished() {
    let bench = recap();
    let tops = |keys: &[&str]| keys.iter().map(|key| bench.at(key)[1]).collect::<Vec<_>>();
    assert!(tops(&["recap-open-ask", "recap-open-choose", "recap-open-todo", "recap-open-bad"]).is_sorted(), "the first to wait first");
    assert!(tops(&["recap-open-bad", "recap-open-new", "recap-open-old"]).is_sorted(), "the last to finish first, under what failed");
    let words = &t().recap;
    assert!(!bench.says(words.last_day), "it says from when to when");
    for said in [words.title, &(words.waiting)(3.0), &(words.failed)(1.0), &(words.finished)(2.0), "New result", "It broke", "Buy the domain", "npm test", words.recommended] {
        assert!(bench.says(said), "{said}");
    }
}

#[test]
fn a_permission_a_choice_and_what_is_left_to_do_are_answered_from_the_recap() {
    let mut bench = recap();
    bench.click("recap-allow-ask");
    assert_eq!(bench.sent(), [json!({ "t": "answer", "sessionId": "ask", "requestId": "r1", "decision": "allow" })]);
    bench.click("recap-allow-ask");
    assert_eq!(bench.sent(), Vec::<Value>::new(), "once");
    bench.wait(0.5);
    // the window answers one request at a time, by the clock of the computer
    std::thread::sleep(std::time::Duration::from_millis(450));
    bench.click("recap-option-choose-0");
    assert_eq!(bench.sent(), [json!({ "t": "reply", "sessionId": "choose", "requestId": "r2", "answers": { "Which color?": "Red (recommended)" } })]);
    bench.click("recap-reply-todo");
    bench.types("It is bought");
    bench.press(Key::Enter);
    assert_eq!(bench.sent(), [json!({ "t": "send", "sessionId": "todo", "text": "It is bought" })]);
}

#[test]
fn a_request_that_just_appeared_is_not_answered_by_a_double_click() {
    let mut bench = Bench::new(&away(), &json!({}));
    bench.recap(true);
    bench.click("recap-allow-ask");
    assert!(!bench.sent().iter().any(|one| one["t"] == "answer"));
}

#[test]
fn an_answer_that_cannot_leave_stays_in_its_field() {
    let mut bench = recap();
    bench.click("recap-reply-todo");
    bench.types("Bought");
    bench.cut();
    bench.press(Key::Enter);
    assert!(bench.says("Bought"));
    assert_eq!(bench.sent(), Vec::<Value>::new());
    bench.press(Key::Escape);
    assert!(bench.recap_open() && bench.focused().is_none(), "Escape leaves the field first");
    bench.press(Key::Escape);
    assert!(!bench.recap_open());
}

#[test]
fn a_failure_is_resumed_or_put_away_and_the_finished_are_marked_read() {
    let mut bench = recap();
    bench.click("recap-again-bad");
    assert_eq!(bench.sent(), [json!({ "t": "send", "sessionId": "bad", "text": t().recap.resume_message })]);
    bench.click("recap-dismiss-bad");
    assert!(!bench.there("recap-open-bad") && !bench.unseen("bad"));
    bench.click("recap-read");
    assert!(!bench.there("recap-open-new") && !bench.unseen("new") && !bench.unseen("old"));
}

#[test]
fn a_session_marked_as_unread_is_read_from_the_recap() {
    let mut sessions = away();
    sessions[2]["unread"] = json!(true);
    let mut bench = Bench::new(&sessions, &json!({ "absence": { "from": now() - DAY / 2, "to": now() + 1000 } }));
    bench.recap(true);
    bench.wait(0.5);
    let seen = |bench: &mut Bench| -> Vec<Value> {
        bench.sent.try_iter().map(|one| serde_json::from_str::<Value>(&one).unwrap()).filter(|one| one["t"] == "seen").map(|one| one["sessionId"].clone()).collect()
    };
    seen(&mut bench);
    bench.click("recap-dismiss-bad");
    assert_eq!(seen(&mut bench), ["bad"]);
    bench.click("recap-read");
    assert_eq!(seen(&mut bench), ["new", "old"]);
}

#[test]
fn a_new_user_is_told_what_to_start_with() {
    let mut bench = Bench::new(&[], &json!({}));
    bench.recap(true);
    bench.wait(0.5);
    assert!(bench.says(t().recap.start) && bench.there("recap-first-automaton") && bench.there("recap-first-mod"));
    bench.click("recap-first-session");
    assert!(!bench.recap_open());
}

#[test]
fn a_quiet_recap_leads_back_to_the_last_sessions() {
    let mut bench = Bench::new(&[session("here", "wait", json!({}))], &json!({}));
    bench.recap(true);
    bench.wait(0.5);
    assert!(bench.says(t().recap.nothing_waits) && bench.says(t().recap.recent) && !bench.there("recap-first-session"));
    bench.click("recap-open-here");
    assert!(!bench.recap_open());
}

#[test]
fn a_session_opens_from_the_recap() {
    let mut bench = recap();
    let [x, y, ..] = bench.at("recap-open-ask");
    bench.rt.wheel(x, y, -2000.0);
    bench.wait(0.5);
    bench.click("recap-open-old");
    assert!(!bench.recap_open());
    bench.wait(0.5);
    assert_eq!(bench.rt.state.state.opened(), Some("old"));
    assert!(!bench.unseen("old"));
}

#[test]
fn leaving_the_recap_marks_the_open_session_seen_as_the_page_does() {
    let mut bench = Bench::new(&away(), &json!({}));
    bench.rt.update(|app, tx| app.show("new", tx));
    bench.recap(true);
    let mut later = session("new", "wait", json!({ "stateSince": now() }));
    later["lastSeq"] = json!(9);
    bench.hears(&json!({ "t": "session", "session": later }));
    let seen = |bench: &Bench| bench.rt.state.state.store.seen().get("new").copied();
    assert_ne!(seen(&bench), Some(9), "not while the recap covers it");
    bench.press(Key::Escape);
    assert_eq!(seen(&bench), Some(9));
}

#[test]
fn a_trigger_that_failed_runs_again_and_those_that_went_well_are_counted() {
    let mut bench = Bench::new(&[], &json!({}));
    let trigger = |id: &str, name: &str| json!({ "id": id, "token": "key", "createdAt": 1, "name": name, "cwd": "/work/app", "prompt": "Look", "kind": "cron", "cron": "0 8 * * *", "enabled": true });
    let run =
        |id: &str, trigger: &str, outcome: &str, end: Value| json!({ "id": id, "triggerId": trigger, "at": now() - 1000, "source": "schedule", "outcome": outcome, "end": end });
    let state = json!({
        "triggers": [trigger("trigger00001", "Nightly"), trigger("trigger00002", "Morning")],
        "runs": [run("r1", "trigger00001", "failed", Value::Null), run("r2", "trigger00002", "started", json!("succeeded"))],
    });
    bench.hears(&json!({ "t": "triggers", "state": state }));
    bench.recap(true);
    bench.wait(0.5);
    assert!(bench.says("Nightly") && bench.says(t().recap.last_day));
    bench.click("recap-again-trigger00001");
    assert_eq!(bench.sent(), [json!({ "t": "runTrigger", "id": "trigger00001" })]);
    bench.click("recap-dismiss-trigger00001");
    assert!(!bench.there("recap-again-trigger00001") && bench.says(&(t().recap.quiet)(1.0)));
}

#[test]
fn it_opens_by_itself_when_the_user_is_back_and_something_waits() {
    let absence = json!({ "t": "absence", "absence": { "from": now() - DAY / 2, "to": now() + 1000 } });
    let mut bench = Bench::new(&away(), &json!({}));
    bench.hears(&absence);
    assert!(bench.recap_open());

    let mut dialog = Bench::new(&away(), &json!({}));
    dialog.board(true);
    dialog.hears(&absence);
    assert!(!dialog.recap_open(), "not over a dialog");

    let mut nothing = Bench::new(&[session("a", "wait", json!({}))], &json!({}));
    nothing.hears(&absence);
    assert!(!nothing.recap_open());

    let mut gone = Bench::new(&away(), &json!({}));
    gone.wait(11.0);
    gone.hears(&absence);
    assert!(!gone.recap_open(), "nobody touched the window for ten seconds");
}

#[test]
fn a_narrow_window_puts_the_cards_and_the_notes_under_each_other() {
    let mut bench = recap();
    bench.rt.set_viewport((900.0, 700.0), 1.0);
    bench.draw();
    assert!(bench.at("recap-open-new")[1] > bench.at("recap-open-bad")[1]);
    bench.recap(false);
    bench.board(true);
    bench.lists(&FILES);
    bench.note("read", "atlas.md", "The plan", V1, 5);
    assert_eq!(bench.at("tab-atlas.md")[1], bench.at("tab-river.md")[1], "the notes in a line");
    assert!(bench.at("board-edit")[1] > bench.at("board-search")[1]);
}
