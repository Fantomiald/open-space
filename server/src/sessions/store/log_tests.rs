use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::json;
use shared::types::{LoggedEvent, Num, OfficeEvent, SessionState};

use super::log::{EARLIER_PAGE, MEMORY_LIMIT, SessionLog};

/// A log in a folder of its own, and what it reports.
struct Kept {
    folder: tempfile::TempDir,
    file: PathBuf,
    errors: Rc<RefCell<Vec<String>>>,
}

impl Kept {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("s.jsonl");
        Self { folder, file, errors: Rc::default() }
    }

    fn log(&self) -> SessionLog {
        opened(&self.file, &self.errors)
    }
}

fn opened(file: &Path, errors: &Rc<RefCell<Vec<String>>>) -> SessionLog {
    let errors = Rc::clone(errors);
    SessionLog::new(file.to_owned(), move |error| errors.borrow_mut().push(error.to_string()))
}

fn event(value: serde_json::Value) -> OfficeEvent {
    serde_json::from_value(value).unwrap()
}

fn start(text: &str) -> OfficeEvent {
    event(json!({ "k": "start", "text": text }))
}

fn state(state: &str) -> OfficeEvent {
    OfficeEvent::State { state: SessionState::from(state), reason: None }
}

fn seqs(events: &[LoggedEvent]) -> Vec<f64> {
    events.iter().map(|event| event.seq.0).collect()
}

fn lines(file: &Path) -> Vec<serde_json::Value> {
    fs::read_to_string(file).unwrap().trim().split('\n').map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// reports a write error, then reopens the file on the next append
#[test]
fn reports_a_write_error_then_reopens_the_file() {
    let kept = Kept::new();
    let file = kept.folder.path().join("logs/s.jsonl");
    let log = opened(&file, &kept.errors);
    log.append(1.0, start("lost")); // the folder does not exist yet: the write fails
    assert_eq!(kept.errors.borrow().len(), 1);
    fs::create_dir(file.parent().unwrap()).unwrap();
    log.append(2.0, start("kept"));
    log.close();
    assert_eq!(lines(&file), [json!({ "seq": 2, "at": 2, "ev": { "k": "start", "text": "kept" } })]);
}

/// knows the last event that went out of memory, appended or loaded
#[tokio::test]
async fn knows_the_last_event_that_went_out_of_memory() {
    let kept = Kept::new();
    let log = kept.log();
    assert_eq!(log.dropped_up_to(), 0.0);
    for index in 0..MEMORY_LIMIT + 3 {
        log.append(index as f64, start(&format!("m{}", index + 1)));
    }
    assert_eq!(log.dropped_up_to(), 3.0);
    log.close();
    let again = kept.log();
    again.load().await;
    assert_eq!(again.dropped_up_to(), 3.0);
}

/// loads only the last events of a long file, with the last seq
#[tokio::test]
async fn loads_only_the_last_events_of_a_long_file() {
    let kept = Kept::new();
    let total = MEMORY_LIMIT * 3 + 17;
    let written: Vec<String> = (1..=total).map(|seq| json!({ "seq": seq, "at": seq - 1, "ev": { "k": "start", "text": format!("m{seq}") } }).to_string()).collect();
    fs::write(&kept.file, written.join("\n")).unwrap();
    let log = kept.log();
    log.load().await;
    let since = log.since(0.0);
    assert_eq!(since.events.len(), MEMORY_LIMIT);
    assert_eq!(since.events[0].seq, Num((total - MEMORY_LIMIT + 1) as f64));
    assert_eq!(log.last_seq(), total as f64);
    assert!(since.truncated);
}

/// once released keeps only what people said in memory, and reads the rest again from the file when asked
#[tokio::test]
async fn once_released_reads_the_rest_again_from_the_file() {
    let kept = Kept::new();
    let log = kept.log();
    log.append(1.0, start("hello"));
    log.append(2.0, state("work"));
    log.append(3.0, event(json!({ "k": "say", "who": "chef", "text": "done" })));
    log.close();
    log.release();
    log.append(4.0, state("closed"));
    assert_eq!(seqs(&log.in_memory()), [1.0, 3.0, 4.0]);
    assert!(log.since(0.0).truncated);
    assert_eq!(seqs(&log.since(3.0).events), [4.0], "what came after is still in memory");
    let read = log.read(0.0, 9.0).await;
    assert_eq!(seqs(&read.events), [1.0, 2.0, 3.0, 4.0]);
    assert!(!read.truncated);
    assert_eq!(log.last_seq(), 4.0);
    assert_eq!(log.used_at(), 9.0);
}

/// once released keeps what a handoff reads: the main agent's commands, reads and edits
#[test]
fn once_released_keeps_what_a_handoff_reads() {
    let kept = Kept::new();
    let log = kept.log();
    let act = |who: &str, id: &str, tool: &str| event(json!({ "k": "act", "who": who, "id": id, "tool": tool, "detail": "d" }));
    log.append(1.0, start("fix it"));
    log.append(2.0, act("chef", "a1", "Bash"));
    log.append(3.0, event(json!({ "k": "act_done", "who": "chef", "id": "a1", "ok": true })));
    log.append(4.0, act("chef", "a2", "Read"));
    log.append(5.0, act("chef", "a3", "Edit"));
    log.append(6.0, act("sub-1", "a4", "Bash"));
    log.release();
    assert_eq!(seqs(&log.in_memory()), [1.0, 2.0, 4.0, 5.0]);
}

/// keeps in memory on release what is not written yet
#[tokio::test]
async fn keeps_in_memory_on_release_what_is_not_written() {
    // a line is written as soon as it is appended: what is not written is what the disk refused
    let kept = Kept::new();
    let log = opened(&kept.folder.path().join("missing/s.jsonl"), &kept.errors);
    log.append(1.0, state("work"));
    log.release();
    assert_eq!(seqs(&log.in_memory()), [1.0]);
    assert_eq!(seqs(&log.read(0.0, 2.0).await.events), [1.0]);
}

#[tokio::test]
async fn skips_the_lines_a_crash_cut_and_keeps_the_events_it_does_not_know() {
    let kept = Kept::new();
    let unknown = json!({ "k": "of_tomorrow", "much": [1.5] });
    let written = [
        r#"{"seq":7,"at":1,"ev":{"k":"start","text":"a\u2028b"}}"#.to_owned(),
        // JSON.stringify leaves U+2028 as it is: the line is one all the same
        "{\"seq\":8,\"at\":1,\"ev\":{\"k\":\"start\",\"text\":\"c\u{2028}d \\ud83d\"}}\r".to_owned(),
        "a line cut by a crash {\"seq\":3,".to_owned(),
        "[1]".to_owned(),
        r#"{"seq":50,"at":1,"ev":[]}"#.to_owned(),
        format!("{{\"at\":\"soon\",\"ev\":{unknown}}}"),
        r#"{"seq":2,"at":3,"ev":{"k":"say","who":"chef"}}"#.to_owned(),
        "{\"seq\":60,\"at\":1,\"ev\":{\"k\":\"start\",\"text\":\"cu".to_owned(),
    ];
    fs::write(&kept.file, written.join("\n")).unwrap();
    let log = kept.log();
    log.load().await;
    let events = log.in_memory();
    assert_eq!(seqs(&events), [7.0, 8.0, 9.0, 2.0], "a seq that is missing goes after the highest");
    assert_eq!((events[1].ev.clone(), events[2].at), (start("c\u{2028}d \u{fffd}"), Num(0.0)));
    assert_eq!(serde_json::to_value(&events[2].ev).unwrap(), unknown);
    assert_eq!(log.last_seq(), 9.0);
    assert_eq!(log.dropped_up_to(), 6.0);
    assert!(kept.errors.borrow().is_empty());
}

/// The old server glues the next line to the one a crash cut, and loses both.
#[tokio::test]
async fn writes_on_a_line_of_its_own_after_a_line_a_crash_cut() {
    let kept = Kept::new();
    fs::write(&kept.file, "{\"seq\":1,\"at\":1,\"ev\":{\"k\":\"cleared\"}}\n{\"seq\":2,\"at\":1,\"ev\":{\"k\":\"sta").unwrap();
    let log = kept.log();
    log.load().await;
    log.append(3.0, start("after the crash"));
    log.close();
    log.append(4.0, start("and after"));
    let again = kept.log();
    again.load().await;
    assert_eq!(seqs(&again.in_memory()), [1.0, 2.0, 3.0]);
    assert_eq!(again.in_memory()[1].ev, start("after the crash"));
    assert_eq!(fs::read_to_string(&kept.file).unwrap().matches("\n\n").count(), 0);
}

#[tokio::test]
async fn says_when_the_file_cannot_be_read_and_tries_again_at_the_next_read() {
    let kept = Kept::new();
    let log = kept.log();
    log.append(1.0, state("work"));
    log.close();
    log.release();
    fs::rename(&kept.file, kept.file.with_extension("away")).unwrap();
    fs::create_dir(&kept.file).unwrap();
    let read = log.read(0.0, 1.0).await;
    assert_eq!((read.events.len(), read.truncated, kept.errors.borrow().len()), (0, true, 1));
    fs::remove_dir(&kept.file).unwrap();
    fs::rename(kept.file.with_extension("away"), &kept.file).unwrap();
    let read = log.read(0.0, 1.0).await;
    assert_eq!((seqs(&read.events), read.truncated), (vec![1.0], false));
}

#[tokio::test]
async fn keeps_what_happens_while_the_file_is_read_back() {
    let kept = Kept::new();
    let log = kept.log();
    log.append(1.0, state("work"));
    log.append(2.0, state("wait"));
    log.release();
    let (first, second, ()) = tokio::join!(log.read(0.0, 1.0), log.read(1.0, 1.0), async {
        log.release(); // nothing is let go while it comes back
        log.append(3.0, state("work"));
    });
    assert_eq!((seqs(&first.events), seqs(&second.events)), (vec![1.0, 2.0, 3.0], vec![2.0, 3.0]));
    assert_eq!(seqs(&log.in_memory()), [1.0, 2.0, 3.0]);
}

#[cfg(unix)]
#[test]
fn writes_for_this_account_only() {
    use std::os::unix::fs::PermissionsExt;
    let kept = Kept::new();
    kept.log().append(1.0, state("work"));
    assert_eq!(fs::metadata(&kept.file).unwrap().permissions().mode() & 0o777, 0o600);
}

/// a released log keeps what hides the thread, read with it
#[tokio::test]
async fn keeps_the_cuts_in_memory_once_released() {
    let kept = Kept::new();
    let log = kept.log();
    log.append(1.0, event(json!({ "k": "cut", "why": "rewind", "from": 1, "to": 1 })));
    log.append(2.0, event(json!({ "k": "note", "text": "n" })));
    log.append(3.0, event(json!({ "k": "uncut", "of": 1 })));
    log.release();
    assert_eq!(seqs(&log.in_memory()), [1.0, 3.0]);
}

#[tokio::test]
async fn reads_what_came_before() {
    let kept = Kept::new();
    let log = kept.log();
    let count = EARLIER_PAGE * 2;
    for seq in 1..=count {
        log.append(seq as f64, state("work"));
    }
    let page = log.earlier(count as f64).await;
    assert_eq!((page.events.len(), page.truncated), (EARLIER_PAGE, true));
    assert_eq!(page.events.last().unwrap().seq.0, (count - 1) as f64);
    let first = page.events[0].seq.0;
    let page = log.earlier(first).await;
    assert_eq!((seqs(&page.events)[0], page.events.last().unwrap().seq.0, page.truncated), (1.0, first - 1.0, false));
    assert!(log.earlier(1.0).await.events.is_empty());
}
