use serde_json::{Value, json};

use super::*;
use crate::protocol::{FileAction, FileEntry, FileOutcome, SessionFile};
use crate::state::workspace::Notice;
use crate::state::workspace::testing::{MACHINE, THERE, asked, connected, hear, machines, notices, with_machine};
use crate::state::{Effects, State};

fn entry(name: &str, folder: bool) -> FileEntry {
    FileEntry { name: name.into(), folder }
}

fn disk(path: &str, text: &str, version: &str) -> SessionFile {
    SessionFile { path: path.into(), text: Some(text.into()), version: version.into(), ..SessionFile::default() }
}

fn opened() -> OpenFile {
    OpenFile { disk: disk("a.ts", "one", "v1"), draft: None, conflict: None, loaded: 1, saving: false, loading: false }
}

fn read(state: &mut State, session: &str, path: &str, text: &str, version: &str, outcome: &str) -> Effects {
    hear(state, json!({ "t": "file", "sessionId": session, "file": { "path": path, "text": text, "version": version }, "outcome": outcome }))
}

fn folder(state: &mut State, session: &str, path: &str, entries: Value) -> Effects {
    hear(state, json!({ "t": "folder", "sessionId": session, "folder": path, "entries": entries }))
}

fn click(state: &mut State, act: impl FnOnce(&mut Files, &Store, &mut Effects)) -> Effects {
    let mut effects = Effects::default();
    act(&mut state.workspace.files, &state.store, &mut effects);
    effects
}

fn file<'a>(state: &'a State, session: &str) -> Option<&'a OpenFile> {
    state.workspace.files.explorer(session).file.as_ref()
}

/// A file read and typed in, on its way to the disk.
fn saving(state: &mut State, session: &str) {
    click(state, |files, store, effects| files.open(session, "a.ts", store, effects));
    read(state, session, "a.ts", "one", "v1", "read");
    click(state, |files, _, effects| files.edit(session, "mine", effects));
    let effects = click(state, |files, store, effects| files.save(session, store, effects));
    assert_eq!(asked(&effects), ["writeFile"]);
}

/// shows the unfolded folders’ contents under them
#[test]
fn shows_the_unfolded_folders_contents() {
    let mut explorer = Explorer::default();
    explorer.folders.insert(String::new(), vec![entry("src", true), entry("a.ts", false)]);
    explorer.folders.insert("src".into(), vec![entry("b.ts", false)]);
    explorer.folders.insert("lib".into(), vec![]);
    explorer.expanded = vec!["src".into()];
    let lines = |explorer: &Explorer| tree_rows(explorer).iter().map(|row| format!("{}:{}", row.depth, row.path)).collect::<Vec<_>>();
    assert_eq!(lines(&explorer), ["0:src", "1:src/b.ts", "0:a.ts"]);
    explorer.expanded.clear();
    assert_eq!(lines(&explorer), ["0:src", "0:a.ts"]);
}

/// tells a file’s kind from its name
#[test]
fn tells_a_files_kind_from_its_name() {
    use FileKind::*;
    let names = ["index.ts", "README.md", "package.json", "package-lock.json", ".env", "vite.config.ts", "logo.PNG", "notes", "Makefile"];
    assert_eq!(names.map(file_kind), [Code, Text, Data, Lock, Config, Config, Image, Other, Config]);
}

/// previews pictures, PDFs, videos and sounds, from a link to the session’s folder
#[test]
fn previews_pictures_pdfs_videos_and_sounds() {
    use Preview::*;
    let names = ["shot.PNG", "logo.svg", "spec.pdf", "demo.mov", "jingle.mp3", "data.zip", "index.ts"];
    assert_eq!(names.map(preview_of), [Some(Image), Some(Image), Some(Pdf), Some(Video), Some(Audio), None, None]);
    assert_eq!(preview_url("s1", "assets/mon logo#2.png", 3), "/files/s1/assets/mon%20logo%232.png?v=3");
}

/// follows a renamed or deleted folder
#[test]
fn follows_a_renamed_or_deleted_folder() {
    let paths = |paths: &[&str]| paths.iter().map(|path| (*path).to_owned()).collect::<Vec<_>>();
    assert_eq!(move_paths(&paths(&["src", "src/lib", "srcs", "docs"]), "src", Some("app")), ["app", "app/lib", "srcs", "docs"]);
    assert_eq!(move_paths(&paths(&["src", "src/lib", "docs"]), "src", None), ["docs"]);
}

/// keeps the user’s draft over a file read again, and asks when a save meets the session’s change
#[test]
fn keeps_the_draft_over_a_file_read_again() {
    let typed = OpenFile { draft: Some("mine".into()), ..opened() };
    let theirs = disk("a.ts", "theirs", "v2");
    assert_eq!(file_after(typed.clone(), &theirs, FileOutcome::Read), typed);
    let replaced = file_after(opened(), &theirs, FileOutcome::Read);
    assert_eq!(replaced.disk.text.as_deref(), Some("theirs"));
    assert_eq!(replaced.loaded, 2, "the editor starts over on the new text");
    let refused = file_after(OpenFile { saving: true, ..typed.clone() }, &theirs, FileOutcome::Conflict);
    assert_eq!(refused.conflict, Some(theirs));
    assert_eq!(refused.draft.as_deref(), Some("mine"));
    let saved = file_after(OpenFile { saving: true, ..typed }, &disk("a.ts", "mine", "v3"), FileOutcome::Saved);
    assert_eq!((saved.draft, saved.disk.version.as_str(), saved.saving, saved.loaded), (None, "v3", false, 1));
    assert_eq!(file_after(opened(), &disk("b.ts", "x", "v9"), FileOutcome::Read), opened(), "another file’s answer changes nothing");
}

#[test]
fn what_is_typed_on_while_it_saves_stays_a_draft() {
    let typed = OpenFile { draft: Some("mine, and more".into()), saving: true, ..opened() };
    let saved = file_after(typed, &disk("a.ts", "mine", "v3"), FileOutcome::Saved);
    assert_eq!(saved.draft.as_deref(), Some("mine, and more"));
}

/// are previewed through this computer
#[test]
fn are_previewed_through_this_computer() {
    assert_eq!(preview_url(THERE, "a b.png", 2), "/machines/abcd1234/files/abcd1234_s1/a%20b.png?v=2");
}

/// are not shown as being read when nothing could be asked
#[test]
fn are_not_shown_as_being_read_when_nothing_could_be_asked() {
    let mut state = with_machine();
    machines(&mut state, "offline");
    let effects = click(&mut state, |files, store, effects| files.open(THERE, "a.ts", store, effects));
    assert_eq!(file(&state, THERE), None);
    assert_eq!(notices(&effects), [Notice::MachineOffline("Studio".into())]);
    assert!(effects.send.is_empty());
}

/// are asked again when the answer of a read never came
#[test]
fn are_asked_again_when_the_answer_of_a_read_never_came() {
    let mut state = with_machine();
    click(&mut state, |files, store, effects| files.open(THERE, "a.ts", store, effects));
    assert!(file(&state, THERE).is_some_and(|file| file.loading));
    // the same file clicked again is not asked twice
    assert!(click(&mut state, |files, store, effects| files.open(THERE, "a.ts", store, effects)).send.is_empty());
    let effects = click(&mut state, |files, store, effects| files.refresh(THERE, store, effects));
    assert_eq!(asked(&effects), ["listFolder", "readFile"]);
}

/// can be saved again once the machine is lost in the middle of a save, the text kept
#[test]
fn can_be_saved_again_once_the_machine_is_lost() {
    let mut state = with_machine();
    saving(&mut state, THERE);
    machines(&mut state, "offline");
    let open = file(&state, THERE).unwrap();
    assert_eq!((open.saving, open.draft.as_deref()), (false, Some("mine")));
}

#[test]
fn can_be_saved_again_once_this_computers_own_connection_is_lost() {
    let mut state = connected();
    saving(&mut state, "here");
    state.lost();
    let open = file(&state, "here").unwrap();
    assert_eq!((open.saving, open.draft.as_deref()), (false, Some("mine")));
    let effects = click(&mut state, |files, store, effects| files.save("here", store, effects));
    assert_eq!(notices(&effects), [Notice::NotConnected]);
    assert!(!file(&state, "here").unwrap().saving, "nothing left: not shown as saving");
}

#[test]
fn a_folder_unfolded_is_asked_once_and_forgotten_once_gone() {
    let mut state = connected();
    let effects = click(&mut state, |files, store, effects| files.toggle("here", "src", store, effects));
    assert_eq!(effects.send, [json!({ "t": "listFolder", "sessionId": "here", "folder": "src" })]);
    folder(&mut state, "here", "src", json!([{ "name": "lib", "folder": true }]));
    click(&mut state, |files, store, effects| files.reveal("here", "src/lib", store, effects));
    folder(&mut state, "here", "src/lib", json!([{ "name": "a.ts", "folder": false }]));
    assert_eq!(state.workspace.files.explorer("here").expanded, ["src", "src/lib"]);
    folder(&mut state, "here", "src", Value::Null);
    let explorer = state.workspace.files.explorer("here");
    assert!(explorer.expanded.is_empty() && explorer.folders.is_empty(), "{explorer:?}");
    assert!(click(&mut state, |files, store, effects| files.toggle("here", "src", store, effects)).send.len() == 1);
    assert!(click(&mut state, |files, store, effects| files.toggle("here", "src", store, effects)).send.is_empty(), "folding asks nothing");
}

#[test]
fn a_refused_save_is_settled_by_the_user() {
    let mut state = connected();
    saving(&mut state, "here");
    read(&mut state, "here", "a.ts", "theirs", "v2", "conflict");
    assert!(click(&mut state, |files, store, effects| files.save("here", store, effects)).send.is_empty(), "not before the user picked");
    let mine = click(&mut state, |files, store, effects| files.settle("here", Keep::Mine, store, effects));
    assert_eq!(mine.send, [json!({ "t": "writeFile", "sessionId": "here", "path": "a.ts", "text": "mine", "version": "v2" })]);
    let open = file(&state, "here").unwrap();
    assert!(open.saving && open.conflict.is_none() && open.disk.version == "v2");

    read(&mut state, "here", "a.ts", "again", "v3", "conflict");
    let effects = click(&mut state, |files, store, effects| files.settle("here", Keep::Disk, store, effects));
    assert!(effects.send.is_empty());
    let open = file(&state, "here").unwrap();
    assert_eq!((open.disk.text.as_deref(), open.draft.as_deref(), open.saving), (Some("again"), None, false));
}

#[test]
fn what_is_done_to_a_file_is_followed_by_the_tree_and_the_editor() {
    let mut state = connected();
    let act = |state: &mut State, action: FileAction| click(state, |files, store, effects| files.act("here", action, store, effects));
    let effects = act(&mut state, FileAction::NewFile { folder: "src".into(), name: "new.ts".into() });
    assert_eq!(asked(&effects), ["fileAction", "listFolder"]);
    assert_eq!(state.workspace.files.explorer("here").expanded, ["src"], "the new line is in sight");
    assert!(file(&state, "here").is_some_and(|file| file.disk.path == "src/new.ts" && file.loading));

    read(&mut state, "here", "src/new.ts", "", "v1", "read");
    act(&mut state, FileAction::Rename { path: "src".into(), name: "app".into() });
    assert!(state.workspace.files.explorer("here").expanded.is_empty(), "a folder renamed folds up");
    assert_eq!(file(&state, "here").map(|file| file.disk.path.as_str()), Some("app/new.ts"));
    act(&mut state, FileAction::Delete { path: "app".into() });
    assert_eq!(file(&state, "here"), None);
}

#[test]
fn an_action_that_did_not_leave_changes_nothing() {
    let mut state = connected();
    click(&mut state, |files, store, effects| files.open("here", "a.ts", store, effects));
    state.lost();
    let effects = click(&mut state, |files, store, effects| files.act("here", FileAction::Delete { path: "a.ts".into() }, store, effects));
    assert_eq!(notices(&effects), [Notice::NotConnected]);
    assert!(file(&state, "here").is_some());
}

#[test]
fn closing_the_editor_forgets_the_file() {
    let mut state = connected();
    click(&mut state, |files, store, effects| files.open("here", "a.ts", store, effects));
    click(&mut state, |files, _, effects| files.close("here", effects));
    assert_eq!(file(&state, "here"), None);
}

/// What a linked computer does not take is refused here, by its name, and nothing is sent.
#[test]
fn what_a_machine_does_not_take_is_refused_with_its_reason() {
    let mut state = with_machine();
    let takes = json!({ "device": { "scope": { "messages": ["readFile"], "preferences": [], "full": false } } });
    hear(&mut state, json!({ "t": "machine", "id": MACHINE, "sessions": [{ "id": THERE, "name": "there", "state": "wait", "cwd": "/w" }], "hello": takes }));
    let effects = click(&mut state, |files, store, effects| files.open(THERE, "a.ts", store, effects));
    assert_eq!((notices(&effects).len(), asked(&effects)), (0, vec!["readFile"]));
    let effects = click(&mut state, |files, store, effects| files.refresh(THERE, store, effects));
    assert!(notices(&effects).contains(&Notice::NotOnMachine("Studio".into())), "{:?}", notices(&effects));
    assert!(!asked(&effects).contains(&"listFolder"));
}

fn asked_line(state: &State) -> Option<&GoTo> {
    state.workspace.files.explorer("here").go_to.as_ref()
}

fn open_at(state: &mut State, path: &str, line: u64) -> bool {
    let mut opened = false;
    click(state, |files, store, effects| opened = files.open_at("here", path, line, store, effects));
    opened
}

/// opens a file at a line, asked again too, and never over changes not saved
#[test]
fn opens_a_file_at_a_line_asked_again_too_and_never_over_changes_not_saved() {
    let mut state = connected();
    assert!(open_at(&mut state, "src/a.swift", 24));
    assert!(open_at(&mut state, "src/a.swift", 24));
    let first = asked_line(&state).cloned().expect("a line to show");
    assert_eq!((file(&state, "here").unwrap().disk.path.as_str(), first.path.as_str(), first.line), ("src/a.swift", "src/a.swift", 24));
    click(&mut state, |files, _, effects| files.line_shown("here", effects));
    assert_eq!(asked_line(&state), None, "a file read again later does not go back to it");
    assert!(open_at(&mut state, "src/a.swift", 24));
    assert_ne!(asked_line(&state).unwrap().asked, first.asked);
    read(&mut state, "here", "src/a.swift", "one", "v1", "read");
    click(&mut state, |files, _, effects| files.edit("here", "typed", effects));
    assert!(!open_at(&mut state, "src/b.swift", 1));
    assert_eq!(file(&state, "here").unwrap().draft.as_deref(), Some("typed"));
    assert!(open_at(&mut state, "src/a.swift", 30), "the one being changed itself");
    assert_eq!(file(&state, "here").unwrap().draft.as_deref(), Some("typed"));
}

#[test]
fn a_line_is_forgotten_with_the_file_it_was_asked_in() {
    let mut state = connected();
    open_at(&mut state, "a.ts", 3);
    click(&mut state, |files, store, effects| files.open("here", "b.ts", store, effects));
    assert_eq!(asked_line(&state), None, "another file was opened meanwhile");
    open_at(&mut state, "a.ts", 3);
    click(&mut state, |files, _, effects| files.close("here", effects));
    assert_eq!(asked_line(&state), None);
    state.lost();
    assert!(!open_at(&mut state, "a.ts", 3), "nothing could be asked: nothing opens later by itself");
    assert_eq!((asked_line(&state), file(&state, "here")), (None, None));
}
