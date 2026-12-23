//! The user's own sections of the session list.

use serde_json::{Value, json};
use shared::types::ListSections;

use super::*;

fn sections(api: &FakeApi) -> ListSections {
    api.preferences.borrow().list_sections.clone().expect("sections")
}

fn titles(api: &FakeApi) -> Vec<String> {
    sections(api).sections.iter().map(|section| section.name.clone()).collect()
}

fn placed(api: &FakeApi) -> Value {
    json!(sections(api).placed)
}

/// pins, renames, moves and deletes sections by name
#[tokio::test]
async fn pins_renames_moves_and_deletes() {
    let (api, server) = made();
    let run = session_of("s5");
    ok(&server, &run, "move_to_section", json!({ "section": "Un", "create": true })).await;
    ok(&server, &EXTERNAL, "move_to_section", json!({ "section": "Deux", "create": true, "sessionId": "s5" })).await;
    assert_eq!(titles(&api), ["Un", "Deux"]);
    refused(&server, &s1(), "manage_section", json!({ "section": "trois", "delete": true })).await;
    assert_eq!(refused(&server, &s1(), "manage_section", json!({ "section": "deux" })).await, said().no_section_change);
    assert_eq!(refused(&server, &s1(), "manage_section", json!({ "section": "deux", "move": "left" })).await, said().bad_move);
    assert_eq!(refused(&server, &s1(), "manage_section", json!({})).await, said().no_section);
    ok(&server, &s1(), "manage_section", json!({ "section": "deux", "move": "up" })).await;
    assert_eq!(titles(&api), ["Deux", "Un"]);
    ok(&server, &s1(), "manage_section", json!({ "section": "un", "rename": " Premier " })).await;
    assert_eq!(titles(&api), ["Deux", "Premier"]);
    assert_eq!(sections(&api).placed.get("s5"), Some(&sections(&api).sections[0].id));
    assert_eq!(answer(&server, &s1(), "manage_section", json!({ "section": "DEUX", "delete": true })).await, json!({ "sections": ["Premier"], "deleted": "Deux" }));
    assert_eq!(sections(&api).placed.get("s5"), None, "its sessions go back to To sort");
    refused(&server, &run, "pin_session", json!({ "pinned": "yes" })).await;
    assert_eq!(refused(&server, &s1(), "pin_session", json!({ "pinned": true })).await, (said().no_session)("s1"));
    assert_eq!(refused(&server, &EXTERNAL, "pin_session", json!({ "pinned": true })).await, said().no_target);
    assert_eq!(ok(&server, &run, "pin_session", json!({ "pinned": true })).await, "pinned");
    assert_eq!(sections(&api).pinned, Some(vec!["s5".to_owned()]));
    ok(&server, &EXTERNAL, "pin_session", json!({ "pinned": true, "runId": "run1" })).await;
    assert_eq!(sections(&api).pinned, Some(vec!["s5".to_owned(), "run:run1".to_owned()]));
    refused(&server, &EXTERNAL, "pin_session", json!({ "pinned": true, "runId": "nope" })).await;
    assert_eq!(ok(&server, &EXTERNAL, "pin_session", json!({ "pinned": false, "sessionId": "s5" })).await, "unpinned");
    assert_eq!(sections(&api).pinned, Some(vec!["run:run1".to_owned()]));
}

/// moves a session into a section by name, and makes one only when asked
#[tokio::test]
async fn moves_into_a_section_by_name() {
    let (api, server) = made();
    let run = session_of("s5");
    assert_eq!(refused(&server, &run, "move_to_section", json!({})).await, said().no_section);
    refused(&server, &s1(), "move_to_section", json!({ "section": "À MEP" })).await;
    refused(&server, &run, "move_to_section", json!({ "section": "À MEP" })).await;
    assert!(api.preferences.borrow().list_sections.is_none());
    assert!(ok(&server, &run, "move_to_section", json!({ "section": "À MEP", "create": true })).await.contains("À MEP"));
    let made = sections(&api);
    assert_eq!(made.sections.len(), 1);
    assert_eq!(made.placed.get("s5"), Some(&made.sections[0].id));
    ok(&server, &EXTERNAL, "move_to_section", json!({ "section": "a mep", "sessionId": "s5" })).await;
    assert_eq!(sections(&api).sections.len(), 1, "matched case and accents aside");
    assert!(refused(&server, &run, "move_to_section", json!({ "section": "A MPE" })).await.contains("À MEP"));
    assert_eq!(sections(&api).sections.len(), 1);
    ok(&server, &run, "move_to_section", json!({ "section": "" })).await;
    assert_eq!(placed(&api), json!({}), "back to To sort");
}

/// tells a move a tag holds elsewhere
#[tokio::test]
async fn tells_a_move_a_tag_holds_elsewhere() {
    let (api, server) = among(vec![json!({ "id": "s7", "name": "PROJ-12", "state": "work", "tags": ["lyrics"] })]);
    ok(&server, &EXTERNAL, "move_to_section", json!({ "section": "Lyrics", "create": true, "sessionId": "s7" })).await;
    assert!(!ok(&server, &EXTERNAL, "move_to_section", json!({ "section": "Lyrics", "sessionId": "s7" })).await.contains("heldByTag"));
    let held = answer(&server, &EXTERNAL, "move_to_section", json!({ "section": "À MEP", "create": true, "sessionId": "s7" })).await;
    assert!(held["heldByTag"].as_str().unwrap().starts_with("Lyrics: "), "{held}");
    assert_eq!(sections(&api).sections.len(), 2);
}

/// moves a pipeline run as one, and lists what a section holds
#[tokio::test]
async fn moves_a_run_as_one() {
    let team = |member: &str| json!({ "runId": "abcdefgh12", "teamId": "team1234", "name": "Ship", "member": member });
    let (api, server) = among(vec![
        json!({ "id": "lead1", "name": "Lea", "state": "wait", "team": team("lead") }),
        json!({ "id": "m1", "name": "Bo", "state": "perm", "team": team("m1"), "permissions": [{ "requestId": "r1", "who": "Bo", "tool": "Bash", "detail": "", "canAlways": false }] }),
        json!({ "id": "s7", "name": "PROJ-12", "state": "work", "tags": ["lyrics"] }),
    ]);
    *api.team_runs.borrow_mut() = vec![fake::run(json!({
        "id": "abcdefgh12", "teamId": "team1234", "teamName": "Ship", "task": "Ship the release", "leadSessionId": "lead1", "members": [{ "memberId": "m1", "step": "started", "sessionId": "m1" }],
    }))];
    let lead = session_of("lead1");
    ok(&server, &session_of("m1"), "move_to_section", json!({ "section": "Review", "create": true })).await;
    let review = sections(&api).sections[0].id.clone();
    assert_eq!(placed(&api), json!({ "run:abcdefgh12": review }), "a member moves its whole run");
    ok(&server, &lead, "move_to_section", json!({ "section": "À MEP", "create": true, "sessionId": "s7" })).await;
    ok(&server, &lead, "move_to_section", json!({ "section": "À MEP" })).await;
    let mep = sections(&api).sections[1].id.clone();
    assert_eq!(placed(&api), json!({ "run:abcdefgh12": mep, "s7": mep }));
    let listed = answer(&server, &lead, "list_section", json!({ "section": "a mep" })).await;
    assert_eq!(
        listed,
        json!({ "section": "À MEP", "entries": [
            { "id": "abcdefgh12", "kind": "run", "name": "Ship", "state": "perm", "task": "Ship the release", "sessions": [{ "id": "lead1", "name": "Lea", "state": "wait" }, { "id": "m1", "name": "Bo", "state": "perm" }] },
            { "id": "s7", "kind": "session", "name": "PROJ-12", "state": "work", "tags": ["lyrics"] },
        ] })
    );
    assert!(!listed.to_string().contains("r1\""), "no permission requestIds");
    refused(&server, &lead, "list_section", json!({ "section": "Nope" })).await;
    assert_eq!(refused(&server, &lead, "list_section", json!({})).await, said().no_section);
    ok(&server, &EXTERNAL, "move_to_section", json!({ "section": "Review", "runId": "abcdefgh12" })).await;
    assert_eq!(sections(&api).placed.get("run:abcdefgh12"), Some(&review), "by its runId");
    refused(&server, &EXTERNAL, "move_to_section", json!({ "section": "Review", "runId": "zzzzzzzz99" })).await;
    assert_eq!(answer(&server, &lead, "list_section", json!({ "section": "" })).await["entries"], json!([]), "nothing left to sort");
}

/// lists an ended run filed in a section, until it is sent back to To sort
#[tokio::test]
async fn lists_an_ended_run_in_a_section() {
    let (api, server) =
        among(vec![json!({ "id": "lead1", "name": "Lea", "state": "closed", "team": { "runId": "abcdefgh12", "teamId": "team1234", "name": "Ticket", "member": "lead" } })]);
    *api.team_runs.borrow_mut() =
        vec![fake::run(json!({ "id": "abcdefgh12", "teamId": "team1234", "teamName": "Ticket", "task": "PROJ-1 fix", "leadSessionId": "lead1", "ended": true }))];
    ok(&server, &EXTERNAL, "move_to_section", json!({ "section": "À déployer en prod", "create": true, "runId": "abcdefgh12" })).await;
    let listed = answer(&server, &EXTERNAL, "list_section", json!({ "section": "a deployer en prod" })).await;
    assert_eq!(
        listed["entries"],
        json!([{ "id": "abcdefgh12", "kind": "run", "name": "Ticket", "state": "ended", "task": "PROJ-1 fix", "sessions": [{ "id": "lead1", "name": "Lea", "state": "closed" }] }])
    );
    ok(&server, &EXTERNAL, "move_to_section", json!({ "section": "", "sessionId": "lead1" })).await;
    assert_eq!(placed(&api), json!({}));
    assert_eq!(answer(&server, &EXTERNAL, "list_section", json!({ "section": "" })).await["entries"], json!([]), "an ended run in To sort is gone");
}
