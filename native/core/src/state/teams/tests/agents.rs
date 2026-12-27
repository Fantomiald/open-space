use serde_json::json;

use super::read;
use crate::protocol::{AutomataState, LibraryAgent, Logged, TeamMember};
use crate::state::teams::agents::*;

/// a new agent gets an id the server takes, a copy a free name
#[test]
fn a_new_agent_and_its_copy() {
    let mut digit = 0.0;
    let mut random = move || {
        digit += 1.0 / 17.0;
        digit % 1.0
    };
    let made = blank_agent("Zed", &mut random);
    assert_eq!(made.id.len(), 12);
    assert!(made.id.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()));
    let library = [LibraryAgent { agent: made.clone(), preset: true, modified: false }];
    let copy = copy_of_agent(&library[0], &library, &mut random);
    assert_eq!(copy.name, "Zed 2");
    assert_ne!(copy.id, made.id);
    assert_eq!(free_agent_name(["Zed", "zed 2"], "Zed"), "Zed 3");
    assert_eq!(agent_of(&library, Some(&made.id)).map(|each| each.agent.name.as_str()), Some("Zed"));
    assert!(agent_of(&library, None).is_none());
}

/// counts the copies of an agent in a mission
#[test]
fn the_copies_of_an_agent() {
    let members: Vec<TeamMember> = read(json!([{ "name": "Pico", "agent": "dev" }, { "name": "Rex", "agent": "rev" }, { "name": "Pico 2", "agent": "dev" }]));
    assert_eq!(members.iter().map(|each| agent_copy(&members, &each.name)).collect::<Vec<_>>(), [0, 0, 1]);
}

/// reads its icon from its name, role and command
#[test]
fn an_icon_from_what_an_agent_is_called() {
    use MarkKind::*;
    let cases: [(&[&str], MarkKind); 15] = [
        (&["Lead", "Chef d’orchestre"], Lead),
        (&["QA-staging", "QA staging", "/qa"], Test),
        (&["Deploy-back", "Deploy back", "/release-deploy"], Deploy),
        (&["Health", "Santé", "/release-health"], Health),
        (&["Pico", "Code le paywall"], Code),
        (&["Lulu", "Maquette le paywall"], Design),
        (&["Pricing", "Recherche les prix", "/kit:pricing"], Money),
        (&["Pico", "Développeur"], Code),
        (&["Plume", "Rédacteur"], Write),
        (&["Momo", "Référencement"], Store),
        (&["Bouba", "Marketing"], Grow),
        (&["Lex", "Juridique"], Legal),
        (&["Rex", "Relecteur de code"], Review),
        (&["Nudge stale pull requests"], Merge),
        (&["Open PRs"], Merge),
    ];
    for (about, kind) in cases {
        assert_eq!(mark_kind(about.iter().copied()), kind, "{about:?}");
    }
    assert_eq!(mark_kind(["prune"]), Agent, "pr alone, not at the start of a word");
}

/// falls back to a robot when nothing says what it does
#[test]
fn a_robot_when_nothing_says() {
    assert_eq!(mark_kind(["Margot", ""]), MarkKind::Agent);
    assert_eq!(mark_kind(["Margot"]), MarkKind::Agent);
}

/// keeps one colour per name
#[test]
fn one_colour_per_name() {
    assert_eq!(mark_hue("Pico"), mark_hue("Pico"));
    assert_eq!(mark_hue("  PICO "), mark_hue("pico"));
    assert!(mark_hue("Pico") < 6);
    // as the page's markHue gives them
    assert_eq!([mark_hue("Pico"), mark_hue("Lulu"), mark_hue("Rédacteur")], [4, 5, 0]);
}

/// tells two names of one role and one colour apart by the side their light comes from
#[test]
fn a_side_of_light_per_name() {
    let (links, nightly) = ("Docs link check", "Nightly end-to-end tests");
    assert_eq!((mark_kind([links]), mark_hue(links)), (mark_kind([nightly]), mark_hue(nightly)));
    assert_ne!(mark_side(links), mark_side(nightly));
}

#[test]
fn a_run_log_takes_only_what_is_new_and_keeps_the_last() {
    let events = |seqs: std::ops::RangeInclusive<u64>| seqs.map(|seq| read::<Logged>(json!({ "seq": seq, "ev": { "k": "say", "who": "chef", "text": "a" } }))).collect::<Vec<_>>();
    let mut log = RunLog { events: events(1..=2), truncated: false };
    assert!(!append_run_events(&mut log, &events(1..=2), 3));
    assert!(append_run_events(&mut log, &events(2..=4), 3));
    assert_eq!((log.events.iter().map(|each| each.seq).collect::<Vec<_>>(), log.truncated), (vec![2, 3, 4], true));
}

#[test]
fn each_external_run_and_sub_agent_takes_a_seat() {
    let state: AutomataState =
        read(json!({ "running": [{ "id": "a" }, { "id": "b" }], "recent": [{ "id": "c" }], "roles": [{ "name": "qa" }], "agents": { "a": [{ "id": "x" }] } }));
    let seats: Vec<_> = seated_runs(&state).iter().map(|seat| (seat.run.id.as_str(), seat.agent.map(|agent| agent.id.as_str()))).collect();
    assert_eq!(seats, [("a", None), ("a", Some("x")), ("b", None)]);
    assert_eq!(all_runs(&state).count(), 3);
    assert!(role_of(&state, "qa").is_some() && role_of(&state, "no").is_none());
}
