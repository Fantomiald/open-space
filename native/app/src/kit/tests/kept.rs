//! What is typed and not lost: saving by itself, undo.

use crate::kit::autosave::{Autosave, Saving, Status};
use crate::kit::undo::{LIMIT, MERGE, Undo};
use rune::{AppSpec, Cx, El, Env, Runtime, Tx, el};

/// An editor on a server that may be gone.
struct Editor {
    draft: String,
    saving: Autosave<String>,
    here: bool,
    server: Vec<String>,
    /// how many times `poll` asked for a frame
    drawn: usize,
}

fn send(server: &mut Vec<String>, here: bool, draft: &str) -> Saving {
    if draft.is_empty() {
        return Saving::Refused("no name".into());
    }
    if !here {
        return Saving::Away("no server".into());
    }
    server.push(draft.to_owned());
    Saving::Sent
}

/// Its window, on the clock of the test.
struct Room {
    rt: Runtime<Editor>,
}

impl Room {
    fn new() -> Self {
        let mut spec = AppSpec::<Editor>::without_init("Editor", (100.0, 100.0), |_, _: &mut Cx<Editor>| -> El { el() });
        spec.poll = Some(|editor, _, tx| {
            let Editor { draft, saving, here, server, drawn } = editor;
            let changed = saving.poll(draft, tx, |draft| send(server, *here, draft));
            *drawn += usize::from(changed);
            changed
        });
        let editor = Editor { draft: "a".into(), saving: Autosave::new("a".into()), here: true, server: vec![], drawn: 0 };
        let mut rt = spec.with_state(editor).headless_runtime((100.0, 100.0), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        Self { rt }
    }

    fn types(&mut self, draft: &str) {
        self.rt.update(|editor, tx: &mut Tx| {
            editor.draft = draft.to_owned();
            editor.saving.changed(&editor.draft, tx);
        });
    }

    fn wait(&mut self, seconds: f64) {
        for _ in 0..(seconds * 60.0).round() as usize {
            self.rt.frame(1.0 / 60.0);
        }
    }

    /// Closes the editor: whether its draft is saved.
    fn closes(&mut self) -> bool {
        let mut saved = false;
        self.rt.update(|editor, tx| {
            let Editor { draft, saving, here, server, .. } = editor;
            saved = saving.flush(draft, tx, |draft| send(server, *here, draft));
        });
        saved
    }

    fn status(&self) -> &Status {
        self.rt.state.saving.status()
    }
}

#[test]
fn a_draft_is_saved_once_a_moment_after_the_last_change() {
    let mut room = Room::new();
    room.types("ab");
    room.wait(0.4);
    room.types("abc");
    room.wait(0.4);
    assert!(room.rt.state.server.is_empty());
    assert_eq!(*room.status(), Status::Pending);
    room.wait(0.2);
    assert_eq!((room.rt.state.server.join(","), room.status()), ("abc".to_owned(), &Status::Saved));
    assert!(room.rt.state.saving.just_saved());
    room.wait(2.1);
    assert!(!room.rt.state.saving.just_saved(), "the tick goes after two seconds");
    let drawn = room.rt.state.drawn;
    room.wait(1.0);
    assert_eq!((drawn, room.rt.state.drawn), (2, 2), "nothing more to draw");
}

/// The server goes while it is typed: nothing is lost, the note says so, and it is saved once the server is back.
#[test]
fn what_is_typed_while_the_server_is_gone_is_kept_and_saved_when_it_is_back() {
    let mut room = Room::new();
    room.types("ab");
    room.rt.state.here = false;
    room.wait(0.6);
    assert_eq!(*room.status(), Status::Blocked("no server".into()));
    room.types("abc");
    room.wait(5.0);
    assert_eq!((room.rt.state.draft.as_str(), room.rt.state.server.len()), ("abc", 0));
    let drawn = room.rt.state.drawn;
    room.wait(1.0);
    assert_eq!(room.rt.state.drawn, drawn, "nothing changes on the screen");
    assert!(!room.closes(), "the editor is told that its draft is not saved");
    room.rt.state.here = true;
    room.wait(0.1);
    assert_eq!((room.rt.state.server.join(","), room.status()), ("abc".to_owned(), &Status::Saved));
    assert!(room.closes());
    assert_eq!(room.rt.state.server.len(), 1);
}

#[test]
fn a_draft_that_cannot_be_saved_says_why_and_waits_for_a_change() {
    let mut room = Room::new();
    room.types("");
    room.wait(0.6);
    assert_eq!(*room.status(), Status::Blocked("no name".into()));
    room.types("b");
    room.wait(0.6);
    assert_eq!(room.rt.state.server, ["b"]);
}

#[test]
fn closing_an_editor_saves_at_once_what_was_waiting() {
    let mut room = Room::new();
    room.types("ab");
    assert!(room.closes());
    room.wait(1.0);
    assert_eq!(room.rt.state.server, ["ab"]);
}

#[test]
fn back_to_what_was_saved_sends_nothing() {
    let mut room = Room::new();
    room.types("ab");
    room.types("a");
    room.wait(1.0);
    assert_eq!((room.rt.state.server.len(), room.status()), (0, &Status::Saved));
}

/// Another member is picked, or the server says another version.
#[test]
fn another_draft_is_the_saved_one_without_being_sent() {
    let mut room = Room::new();
    room.types("ab");
    room.rt.state.draft = "other".into();
    room.rt.state.saving.start("other".into());
    room.wait(1.0);
    assert!(room.rt.state.server.is_empty());
}

/// undoes and redoes each change in order
#[test]
fn undoes_and_redoes_each_change_in_order() {
    let (mut undo, mut value) = (Undo::default(), 1);
    undo.change(&mut value, 2, None, 0.0);
    undo.change(&mut value, 3, None, 0.01);
    assert!(undo.undo(&mut value));
    assert_eq!(value, 2);
    assert!(undo.undo(&mut value));
    assert_eq!(value, 1);
    assert!(!undo.undo(&mut value) && !undo.can_undo());
    assert!(undo.redo(&mut value));
    assert_eq!(value, 2);
    assert!(undo.can_redo() && undo.redo(&mut value));
    assert_eq!((value, undo.redo(&mut value)), (3, false));
}

/// keeps the keystrokes of one field as one step, but not after a pause or in another field
#[test]
fn keeps_the_keystrokes_of_one_field_as_one_step() {
    let (mut undo, mut value) = (Undo::default(), String::new());
    let mut types = |undo: &mut Undo<String>, next: &str, field, at| undo.change(&mut value, next.to_owned(), Some(field), at);
    types(&mut undo, "a", "name", 0.0);
    types(&mut undo, "ab", "name", 0.1);
    types(&mut undo, "abc", "name", 0.2);
    types(&mut undo, "abcd", "name", 0.2 + MERGE);
    types(&mut undo, "abcde", "note", 0.21 + MERGE);
    let mut steps = vec![];
    while undo.undo(&mut value) {
        steps.push(value.clone());
    }
    assert_eq!(steps, ["abcd", "abc", ""]);
}

/// forgets what was undone once something new changes
#[test]
fn forgets_what_was_undone_once_something_new_changes() {
    let (mut undo, mut value) = (Undo::default(), 1);
    undo.change(&mut value, 2, None, 0.0);
    undo.undo(&mut value);
    undo.change(&mut value, 5, None, 0.01);
    assert!(!undo.redo(&mut value));
    assert_eq!(value, 5);
}

/// keeps a bounded number of steps
#[test]
fn keeps_a_bounded_number_of_steps() {
    let (mut undo, mut value) = (Undo::default(), 0);
    for step in 1..=LIMIT + 20 {
        undo.change(&mut value, step, None, step as f64 * MERGE);
    }
    let mut steps = 0;
    while undo.undo(&mut value) {
        steps += 1;
    }
    assert_eq!((steps, value), (LIMIT, 20));
}
