use serde_json::json;
use shared::types::{CheckStatus, FileDiff, Num, OfficeEvent, ResultCheck, ResultInfo, ToolOutput};

use super::*;

fn output(lines: &[&str]) -> ToolOutput {
    ToolOutput { lines: lines.iter().map(|line| (*line).to_owned()).collect(), total: Num(lines.len() as f64), read: false, image: None, end: None, tests: None }
}

fn ran(log: &mut CommandLog, id: &str, detail: &str, ok: bool, lines: &[&str]) {
    log.note(&OfficeEvent::Act { who: "chef".into(), id: id.into(), tool: "Bash".into(), detail: detail.into() });
    log.note(&OfficeEvent::ActDone { who: "chef".into(), id: id.into(), ok, output: Some(output(lines)), quiet: false });
}

fn status(log: &CommandLog, command: &str) -> CheckStatus {
    log.check(command).status
}

#[test]
fn reads_how_a_command_ended_alone_or_in_a_chain() {
    let mut log = CommandLog::default();
    ran(&mut log, "1", "cd app && npm test && npm run lint", true, &[]);
    assert_eq!(status(&log, "npm test"), CheckStatus::Passed);
    assert_eq!(status(&log, "npm run build"), CheckStatus::Unseen);
    ran(&mut log, "2", "npm test", false, &[]);
    assert_eq!(status(&log, "npm test"), CheckStatus::Failed);
}

#[test]
fn does_not_trust_an_exit_code_that_is_hidden() {
    for command in ["npm test | tail", "npm test; echo done", "npm test || true", "npm test &", "npm test\necho done", "npm run build || npm test", "echo \"; npm test\""] {
        let mut log = CommandLog::default();
        ran(&mut log, "1", command, true, &[]);
        assert_eq!(status(&log, "npm test"), CheckStatus::Unseen, "{command}");
    }
    let mut log = CommandLog::default();
    ran(&mut log, "1", "npm test", true, &["Command running in background with ID: b1"]);
    assert_eq!(status(&log, "npm test"), CheckStatus::Unseen);
}

#[test]
fn knows_the_last_part_of_a_command_and_one_written_with_its_folder_or_its_environment() {
    for command in ["export PATH=/n/bin:$PATH; npm test", "node server.js & sleep 1\nnpm test", "cd /b && export CI=1 && npm test"] {
        let mut log = CommandLog::default();
        ran(&mut log, "1", command, true, &[]);
        assert_eq!(status(&log, "npm test"), CheckStatus::Passed, "{command}");
    }
    assert_eq!(essence("cd /a/b && export PATH=/n/bin:$PATH && npm test && npm run lint"), "npm test && npm run lint");
    assert_eq!(essence("cd /a"), "cd /a");
    assert_eq!(essence("export PATH=/n/bin:$PATH; node --test"), "node --test");
}

#[test]
fn keeps_what_it_wrote_and_says_it_failed_before() {
    let mut log = CommandLog::default();
    ran(&mut log, "1", "npm test && npm run lint", false, &[]);
    ran(&mut log, "2", "npm test", true, &["ok"]);
    assert!(!log.check("npm test").fixed, "the lint may be what failed");
    ran(&mut log, "3", "cd app && npm test", false, &["# fail 1"]);
    let check = |status, lines: &[&str], fixed| ResultCheck { command: "npm test".into(), label: None, status, output: Some(output(lines)), fixed };
    assert_eq!(log.check("npm test"), check(CheckStatus::Failed, &["# fail 1"], false));
    ran(&mut log, "4", "npm test", true, &["ok"]);
    assert_eq!(log.check("npm test"), check(CheckStatus::Passed, &["ok"], true));
}

#[test]
fn is_stale_once_a_file_changed_after_it() {
    let mut log = CommandLog::default();
    ran(&mut log, "1", "npm test 2>&1", true, &[]);
    let diff: FileDiff = serde_json::from_value(json!({ "path": "a", "created": false, "added": 0, "removed": 0, "hunks": [] })).unwrap();
    log.note(&OfficeEvent::Diff { who: "chef".into(), id: "e1".into(), diff });
    assert_eq!(status(&log, "npm test 2>&1"), CheckStatus::Stale);
    ran(&mut log, "2", "npm test 2>&1", true, &[]);
    assert_eq!(status(&log, "npm test 2>&1"), CheckStatus::Passed);
}

fn read(args: Value) -> Result<ResultRequest, ResultRefusal> {
    read_result(&args)
}

fn check(command: &str, label: &str) -> AskedCheck {
    AskedCheck { command: command.into(), label: label.into() }
}

#[test]
fn a_card_asked_keeps_short_names_and_each_check_once() {
    let picture = json!({ "path": "/a/after.png", "label": " After\n export " });
    let asked = read(json!({ "title": " Export  button ", "items": [picture], "checks": ["npm test", { "command": "cd /a && npm test", "label": "Tests" }, ""] })).unwrap();
    assert_eq!(
        asked,
        ResultRequest { title: "Export button".into(), items: vec![ResultItem { path: "/a/after.png".into(), label: "After export".into() }], checks: vec![check("npm test", "")] }
    );
    // checks alone, for work without a screen
    assert_eq!(read(json!({ "title": "API", "checks": ["npm test"] })).unwrap().checks, [check("npm test", "")]);
}

#[test]
fn a_card_with_nothing_to_see_is_refused() {
    let picture = json!({ "path": "/a/after.png", "label": "After" });
    assert_eq!(read(json!({ "title": "API", "items": [picture, { "path": "/a/server.ts", "label": "Code" }] })), Err(ResultRefusal::NotVisual));
    assert_eq!(read(json!({ "title": "API", "items": [] })), Err(ResultRefusal::NoItems));
    assert_eq!(read(json!({ "items": [picture] })), Err(ResultRefusal::NoTitle));
    assert_eq!(read(json!({ "title": "API", "items": vec![picture; 9] })), Err(ResultRefusal::TooMany));
    assert!(read(json!({ "title": "Page", "items": [{ "path": "/a/page.HTML" }, { "path": "/a/film.mov" }, { "path": "/a/photo.jpeg" }] })).is_ok());
}

#[test]
fn a_card_kept_in_a_room_has_its_outputs_cut_and_is_read_back() {
    let lines: Vec<String> = (1..=30).map(|at| at.to_string()).collect();
    let mut long = output(&[]);
    (long.lines, long.total) = (lines.clone(), Num(90.0));
    long.end = Some(lines[10..].to_vec());
    let card = ResultInfo {
        title: "API".into(),
        labels: vec!["After".into()],
        checks: vec![ResultCheck { command: "npm test".into(), label: Some("Tests".into()), status: CheckStatus::Passed, output: Some(long), fixed: true }],
    };
    let short = short_result(&card);
    let kept = short.checks[0].output.as_ref().unwrap();
    assert_eq!((kept.lines.clone(), kept.end.clone().unwrap(), kept.total), (lines[..8].to_vec(), lines[18..].to_vec(), Num(90.0)));
    assert_eq!(stored_result(&serde_json::to_value(&short).unwrap()), Some(short));
    assert_eq!(stored_result(&json!({ "title": "" })), None);
    let odd = stored_result(&json!({ "title": "T", "labels": [1, "a"], "checks": [{ "command": "x", "status": "great" }, { "status": "passed" }, { "command": "x", "status": "failed", "output": { "lines": [] } }] })).unwrap();
    assert_eq!((odd.labels, odd.checks.len(), odd.checks[0].output.clone()), (vec!["a".to_owned()], 1, None));
}
