//! What src/state/logic.test.ts says of the queue, of the words of a state and of the sessions' own signals.

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::{ids, read, session};
use crate::protocol::{Preferences, Session};
use crate::state::list::labels::{ContextLevel, Tone, background_label, background_work, context_level, pause_label, permission_title, state_label, tone_of};
use crate::state::list::queue::*;
use crate::state::list::status::{Status, session_status};

fn seen(of: &[(&str, u64)]) -> Seen {
    of.iter().map(|&(id, seq)| (id.to_owned(), seq)).collect()
}

fn none() -> Seen {
    Seen::new()
}

fn waits(id: &str, more: Value) -> Session {
    session(id, "wait", more)
}

/// knows why a session needs the user
#[test]
fn knows_why_a_session_needs_the_user() {
    let asked = |who: &str, tool: &str, more: Value| {
        let mut prompt = json!({ "requestId": "r", "who": who, "tool": tool, "detail": "ls", "canAlways": false });
        for (key, value) in more.as_object().unwrap() {
            prompt[key] = value.clone();
        }
        prompt
    };
    let question = json!({ "questions": [{ "question": "Which?", "header": "Pick", "options": [], "multiSelect": false }] });
    let kind = |session: Session| attention_kind(&session, &none());
    assert_eq!(kind(session("a", "perm", json!({ "permissions": [asked("chef", "Bash", json!({}))] }))), Some(AttentionKind::Permission));
    assert_eq!(kind(session("a", "perm", json!({ "permissions": [asked("chef", "AskUserQuestion", question.clone())] }))), Some(AttentionKind::Question));
    assert_eq!(
        kind(session("a", "perm", json!({ "permissions": [asked("chef", "Bash", json!({ "secrets": ["KEY"] }))] }))),
        Some(AttentionKind::Question),
        "keys asked by os-secret"
    );
    assert_eq!(
        kind(waits("a", json!({ "permissions": [asked("t1", "AskUserQuestion", question)] }))),
        Some(AttentionKind::Question),
        "a background sub-agent asks after the turn ended"
    );
    assert_eq!(kind(waits("a", json!({}))), Some(AttentionKind::Finished));
    assert_eq!(kind(waits("a", json!({ "lastMessage": "Tu veux que je continue ?" }))), Some(AttentionKind::Finished));
    assert_eq!(kind(session("a", "error", json!({}))), Some(AttentionKind::Error));
    assert_eq!(kind(waits("a", json!({ "turns": 0 }))), None);
    let failed = waits("a", json!({ "turnFailed": true }));
    assert_eq!(attention_kind(&failed, &none()), Some(AttentionKind::Error), "a turn that ended on an error waits to be seen as an error");
    assert_eq!(tone_of(&failed, Some(AttentionKind::Error)), Tone::Error);
    assert_eq!(state_label(&failed, Some(AttentionKind::Error)), state_label(&failed, None), "seen or not, it reads as failed");
    for state in ["work", "starting", "closed", "done"] {
        assert_eq!(kind(session("a", state, json!({}))), None);
    }
    let compacted = waits("a", json!({ "lastSeq": 9, "quietFrom": 5 }));
    assert_eq!(attention_kind(&compacted, &seen(&[("a", 5)])), None);
    assert_eq!(attention_kind(&compacted, &seen(&[("a", 3)])), Some(AttentionKind::Finished));
}

/// a finished turn or an error leaves the queue once seen, until something new happens
#[test]
fn a_finished_turn_or_an_error_leaves_the_queue_once_seen() {
    let finished = waits("a", json!({ "lastSeq": 7 }));
    assert_eq!(attention_kind(&finished, &seen(&[("a", 7)])), None);
    assert_eq!(attention_kind(&finished, &seen(&[("a", 6)])), Some(AttentionKind::Finished));
    assert_eq!(attention_kind(&session("e", "error", json!({ "lastSeq": 3 })), &seen(&[("e", 3)])), None);
    assert_eq!(attention_kind(&session("p", "perm", json!({})), &seen(&[("p", 99)])), Some(AttentionKind::Permission));
    let all = [finished.clone(), session("e", "error", json!({ "lastSeq": 3 }))];
    let groups = other_sessions(&all, &seen(&[("a", 7), ("e", 3)]));
    assert_eq!((ids(&groups.idle), ids(&groups.stopped)), (vec!["a"], vec!["e"]));
    assert!(attention_queue([&finished], &seen(&[("a", 7)])).is_empty());
}

/// puts permissions first, then finished turns, then errors; longest wait first
#[test]
fn puts_permissions_first_then_finished_turns_then_errors() {
    let at = |id: &str, state: &str, since: u64| session(id, state, json!({ "stateSince": since }));
    let all = [
        at("error", "error", 1),
        at("finished-new", "wait", 900),
        at("perm-new", "perm", 800),
        at("finished-old", "wait", 100),
        at("perm-old", "perm", 50),
        at("working", "work", 0),
    ];
    let queue: Vec<&str> = attention_queue(&all, &none()).iter().map(|item| item.session.id.as_str()).collect();
    assert_eq!(queue, ["perm-old", "perm-new", "finished-old", "finished-new", "error"]);
}

/// groups the others: working, ready, stopped
#[test]
fn groups_the_others_working_ready_stopped() {
    let all = [
        session("w", "work", json!({})),
        session("s", "starting", json!({})),
        waits("ready", json!({ "turns": 0 })),
        session("c", "closed", json!({})),
        session("d", "done", json!({})),
        session("q", "perm", json!({})),
    ];
    let groups = other_sessions(&all, &none());
    let sorted = |sessions: &[&Session]| {
        let mut ids: Vec<String> = sessions.iter().map(|session| session.id.clone()).collect();
        ids.sort();
        ids
    };
    assert_eq!(sorted(&groups.working), ["s", "w"]);
    assert_eq!(sorted(&groups.idle), ["ready"]);
    assert_eq!(sorted(&groups.stopped), ["c", "d"]);
}

/// counts a session between turns as working while its background sub-agents work
#[test]
fn counts_a_session_as_working_while_its_sub_agents_work() {
    let helper = json!([{ "id": "t1", "name": "Bob", "type": "Explore" }]);
    let all = [waits("bg", json!({ "turns": 0, "subagents": helper })), waits("ready", json!({ "turns": 0 }))];
    let groups = other_sessions(&all, &none());
    assert_eq!((ids(&groups.working), ids(&groups.idle)), (vec!["bg"], vec!["ready"]));
    assert_eq!(session_status(&all[0], &none()), Some(Status::Working));
}

/// counts a session between turns as working while a command it sent to the background runs, and says so
#[test]
fn counts_a_session_as_working_while_a_background_command_runs() {
    let rendering = waits("bg", json!({ "turns": 2, "background": [{ "id": "b1", "description": "Render the videos" }] }));
    let read = seen(&[("bg", 5)]);
    assert_eq!(ids(&other_sessions(std::slice::from_ref(&rendering), &read).working), ["bg"]);
    assert_eq!(session_status(&rendering, &read), Some(Status::Working));
    assert_eq!(tone_of(&rendering, None), Tone::Work);
    assert_eq!(state_label(&rendering, None), state_label(&session("w", "work", json!({})), None));
    assert_eq!(attention_kind(&rendering, &none()), Some(AttentionKind::Finished), "what it said before going on still waits to be read");
}

/// lists a session the usage limit paused with those at work, shown as paused, not as a turn to read, and says until when
#[test]
fn lists_a_paused_session_with_those_at_work_and_says_until_when() {
    let at = |day: i8, hour: i8, minute: i8| jiff::civil::date(2026, 11, day).at(hour, minute, 0, 0).to_zoned_datetime(TimeZone::UTC).unwrap().timestamp().as_millisecond();
    let now = at(13, 15, 20);
    let paused = waits("p", json!({ "turns": 3, "lastSeq": 9, "pausedUntil": at(13, 19, 0) }));
    assert_eq!(attention_kind(&paused, &none()), None);
    assert_eq!(ids(&other_sessions(std::slice::from_ref(&paused), &none()).working), ["p"]);
    assert_eq!(session_status(&paused, &none()), Some(Status::Paused));
    assert_eq!(tone_of(&paused, None), Tone::Idle);
    assert_eq!(state_label(&paused, None), "En pause (limite d’usage)");
    assert_eq!(pause_label(at(13, 19, 0), now, &TimeZone::UTC), "en pause jusqu’à 19:00");
    assert_eq!(pause_label(at(14, 8, 5), now, &TimeZone::UTC), "en pause jusqu’à demain à 08:05");
}

/// names what runs in the background as Claude Code does: shells, monitors, or tasks when they are mixed
#[test]
fn names_what_runs_in_the_background() {
    let tasks = |list: Value| -> String { background_label(&read::<Vec<_>>(list)) };
    let shell = |id: &str| json!({ "id": id, "description": id, "kind": "shell" });
    let watch = json!({ "id": "m", "description": "Watch", "kind": "monitor" });
    assert_eq!(tasks(json!([shell("a")])), "1 shell en fond");
    assert_eq!(tasks(json!([shell("a"), shell("b")])), "2 shells en fond");
    assert_eq!(tasks(json!([watch])), "1 moniteur en fond");
    assert_eq!(tasks(json!([shell("a"), watch])), "2 tâches en fond");
    assert_eq!(tasks(json!([{ "id": "old", "description": "Saved before the kind was kept" }])), "1 tâche en fond");
    let resting = waits("bg", json!({ "background": [shell("a"), shell("b")] }));
    assert_eq!(background_work(&resting), ["2 shells en fond"], "the same words before a rest or a switch-off");
}

/// detects sessions that just started waiting, not those already waiting, nor errors
#[test]
fn detects_sessions_that_just_started_waiting() {
    let before = [session("a", "work", json!({})), waits("b", json!({})), session("c", "work", json!({}))];
    let after = [waits("a", json!({})), waits("b", json!({})), session("c", "error", json!({})), session("d", "perm", json!({}))];
    let found: Vec<&str> = newly_waiting(&before, &after, &none()).iter().map(|item| item.session.id.as_str()).collect();
    assert_eq!(found, ["d", "a"]);
}

/// a session marked as unread waits for the user again, without ringing
#[test]
fn a_session_marked_as_unread_waits_for_the_user_again_without_ringing() {
    let read = waits("a", json!({ "lastSeq": 7 }));
    let marked = waits("a", json!({ "lastSeq": 7, "unread": true }));
    let seen_a = seen(&[("a", 7)]);
    assert!(can_mark_unread(&read, &seen_a));
    assert_eq!(attention_kind(&marked, &seen_a), Some(AttentionKind::Finished));
    assert!(newly_waiting(std::slice::from_ref(&read), [&marked], &seen_a).is_empty());
    assert!(!can_mark_unread(&marked, &seen_a), "already unread");
    assert!(!can_mark_unread(&session("w", "work", json!({})), &seen(&[("w", 9)])));
    assert!(!can_mark_unread(&waits("n", json!({ "turns": 0 })), &seen(&[("n", 9)])), "nothing to read yet");
}

#[test]
fn an_agent_of_a_run_is_not_marked_as_unread_its_lead_is() {
    let member = |member: &str| waits("a", json!({ "team": { "runId": "r", "teamId": "t", "name": "Flow", "member": member } }));
    assert!(!can_mark_unread(&member("m1"), &seen(&[("a", 9)])));
    assert!(can_mark_unread(&member("lead"), &seen(&[("a", 9)])));
}

#[test]
fn a_permission_for_an_added_tool_is_titled_in_words() {
    let words = &crate::words::t().composer.permission;
    assert_eq!(permission_title("mcp__open-space__use_mac_apps"), words.use_mac_apps);
    assert_eq!(permission_title("mcp__open-space__connect_tool"), words.connect_tool);
    assert_eq!(permission_title("Bash"), "Bash");
}

/// puts the count in the tab title
#[test]
fn puts_the_count_in_the_tab_title() {
    assert_eq!(tab_title(0, "Snowkite"), "Snowkite");
    assert_eq!(tab_title(3, "Snowkite"), "(3) Snowkite");
}

/// grades how full a context is: by its share of the window, or by its size in a very large one
#[test]
fn grades_how_full_a_context_is() {
    let level = |used: u64, max: u64| context_level(Some(&read(json!({ "used": used, "max": max }))));
    assert_eq!(context_level(None), None);
    assert_eq!(level(50_000, 200_000), Some(ContextLevel::Calm));
    assert_eq!(level(110_000, 200_000), Some(ContextLevel::Rising));
    assert_eq!(level(160_000, 200_000), Some(ContextLevel::High));
    assert_eq!(level(150_000, 1_000_000), Some(ContextLevel::Calm));
    assert_eq!(level(250_000, 1_000_000), Some(ContextLevel::Rising));
    assert_eq!(level(800_000, 1_000_000), Some(ContextLevel::High));
}

fn limit(sessions: &[&str], more: Value) -> crate::protocol::LimitQuestion {
    let mut question = json!({ "id": "q1", "account": "", "direction": "away", "resetsAt": 5000, "sessions": sessions });
    for (key, value) in more.as_object().unwrap() {
        question[key] = value.clone();
    }
    read(question)
}

/// an open question is one line with the sessions it still has
#[test]
fn an_open_limit_question_is_one_line_with_the_sessions_it_still_has() {
    let sessions = [waits("a", json!({})), waits("b", json!({}))];
    let questions = [limit(&["a", "b", "gone"], json!({}))];
    let lines = limit_question_lines(&questions, &sessions);
    assert_eq!(lines.iter().map(|line| (line.question.id.as_str(), ids(&line.sessions))).collect::<Vec<_>>(), [("q1", vec!["a", "b"])]);
}

/// Who takes over from `from`, with these settings and limits.
fn relays(preferences: Value, limited: &[&str], claude: bool, from: &str) -> Vec<String> {
    let preferences: Preferences = read(preferences);
    let status: BTreeMap<_, _> = read(json!({ "codex": "ready", "gemini": "ready", "kimi": "signedOut" }));
    let limited: Vec<String> = limited.iter().map(|&each| each.to_owned()).collect();
    relays_at_limit(&Relays { preferences: &preferences, status: &status, limited: &limited, claude, from })
}

fn settings() -> Value {
    json!({ "providerFallbackOrder": ["claude", "gemini", "codex", "kimi"], "defaultProvider": "codex" })
}

/// the default agent takes over first, then the settings’ order, only those signed in
#[test]
fn the_default_agent_takes_over_first_then_the_settings_order() {
    assert_eq!(relays(settings(), &[], true, "claude"), ["codex", "gemini"]);
    assert_eq!(relays(settings(), &[], true, "codex"), ["claude", "gemini"]);
    assert_eq!(relays(settings(), &[], false, "gemini"), ["codex"]);
}

/// never offers an agent at its limit too, nor one switched off
#[test]
fn never_offers_an_agent_at_its_limit_too_nor_one_switched_off() {
    assert_eq!(relays(settings(), &["codex"], true, "claude"), ["gemini"]);
    assert_eq!(relays(json!({ "providerFallbackOrder": ["claude", "codex", "gemini"], "geminiWorker": false }), &[], true, "claude"), ["codex"]);
    assert_eq!(relays(json!({ "providerFallbackOrder": ["claude", "codex", "gemini"], "relaysOff": ["codex"] }), &[], true, "claude"), ["gemini"]);
    let origin = |agent: &str, back_at: u64| read::<crate::protocol::LimitOrigin>(json!({ "agent": agent, "backAt": back_at }));
    let (gemini, kimi) = (origin("gemini", 20), origin("kimi", 5));
    let held = |provider, paused_until, limit_origin| crate::rules::providers::LimitedSession { provider, paused_until, limit_origin, ..Default::default() };
    let all = [held(Some("codex"), Some(20.0), None), held(None, Some(20.0), None), held(None, None, Some(&gemini)), held(None, None, Some(&kimi))];
    assert_eq!(crate::rules::providers::agents_at_limit(&all, 10.0), ["codex", "gemini"]);
}

/// offers Claude back only when it is installed and has room
#[test]
fn offers_claude_back_only_when_it_is_installed_and_has_room() {
    let now = 1_700_000_000_000_i64;
    let soon = now / 1000 + 600;
    let full = read(json!({ "fiveHour": 1, "resetsAt": soon, "windows": [{ "name": "five_hour", "utilization": 1, "resetsAt": soon }] }));
    assert!(claude_can_resume(true, None, None, now));
    assert!(!claude_can_resume(false, None, None, now));
    assert!(!claude_can_resume(true, Some(&full), None, now));
    assert!(claude_can_resume(true, Some(&full), None, now + 601_000));
    assert!(!claude_can_resume(true, None, Some(now as f64 + 1000.0), now));
}

/// answered or without sessions left, it is not there
#[test]
fn an_answered_or_empty_limit_question_is_not_there() {
    let sessions = [waits("a", json!({}))];
    assert!(limit_question_lines(&[limit(&["a"], json!({ "answer": "codex" }))], &sessions).is_empty());
    assert!(limit_question_lines(&[limit(&["gone"], json!({}))], &sessions).is_empty());
}

/// an agent of a pipeline ending its turn does not call the user, its lead and any request do
#[test]
fn an_agent_of_a_pipeline_ending_its_turn_does_not_call_the_user() {
    let of = |member: Option<&str>| match member {
        Some(member) => waits("a", json!({ "team": { "runId": "r", "teamId": "t", "name": "Team", "member": member } })),
        None => waits("a", json!({})),
    };
    let concerns = |session: Session, kind| concerns_user(&AttentionItem { session: &session, kind });
    assert!(!concerns(of(Some("m1")), AttentionKind::Finished));
    assert!(concerns(of(Some("m1")), AttentionKind::Question));
    assert!(concerns(of(Some("lead")), AttentionKind::Finished));
    assert!(concerns(of(None), AttentionKind::Finished));
}

/// puts a question or a permission first, then an error, then a finished turn, then work
#[test]
fn signals_a_question_then_an_error_then_a_finished_turn_then_work() {
    let any = waits("a", json!({}));
    let signal = |kinds: &[AttentionKind], working| sessions_signal(&kinds.iter().map(|&kind| AttentionItem { session: &any, kind }).collect::<Vec<_>>(), working);
    use AttentionKind::{Error, Finished, Permission, Question};
    assert_eq!(signal(&[Finished, Error, Permission], true), Some(SessionsSignal::Ask));
    assert_eq!(signal(&[Finished, Question], false), Some(SessionsSignal::Ask));
    assert_eq!(signal(&[Finished, Error], true), Some(SessionsSignal::Error));
    assert_eq!(signal(&[Finished], true), Some(SessionsSignal::Finished));
    assert_eq!(signal(&[], true), Some(SessionsSignal::Working));
    assert_eq!(signal(&[], false), None);
}
