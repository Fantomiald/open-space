use serde_json::{Value, json};

use super::{read, team, with};
use crate::protocol::{AutomataState, LibraryAgent, Logged};
use crate::state::State;
use crate::state::teams::agents::*;
use crate::state::teams::graph::LEAD;

/// a new agent gets an id the server takes, and a free name
#[test]
fn a_new_agent() {
    let mut digit = 0.0;
    let mut random = move || {
        digit += 1.0 / 17.0;
        digit % 1.0
    };
    let made = blank_agent("Zed", &mut random);
    assert_eq!(made.id.len(), 12);
    assert!(made.id.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()));
    let library = [LibraryAgent { agent: made.clone(), preset: true, modified: false }];
    assert_eq!(free_agent_name(["Zed", "zed 2"], "Zed"), "Zed 3");
    assert_eq!(agent_of(&library, Some(&made.id)).map(|each| each.agent.name.as_str()), Some("Zed"));
    assert!(agent_of(&library, None).is_none());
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

#[test]
fn a_lead_and_a_step_follow_the_default_agent_unless_they_name_another_or_a_model_of_claude() {
    let on = |more: Value, claude: bool| {
        let mut state = State::default();
        let preferences = json!({ "defaultProvider": "codex" });
        state.hear(&read(json!({ "t": "hello", "sessions": [], "preferences": preferences, "claude": { "found": claude }, "workerStatus": { "codex": "ready" } })));
        let mut team = team(vec![read(with(json!({ "id": "a", "name": "a" }), more.clone()))]);
        team.lead = read(with(json!({ "name": "Nora" }), more));
        let agents = ["a", LEAD].map(|id| crew_agent(&state.store, &[], &team, id).unwrap_or_else(|| "claude".into()));
        assert_eq!(agents[0], agents[1]);
        agents[0].clone()
    };
    assert_eq!(on(json!({}), true), "codex");
    assert_eq!(on(json!({ "provider": "claude" }), true), "claude");
    assert_eq!(on(json!({ "provider": "gemini" }), true), "gemini");
    assert_eq!(on(json!({ "model": "opus" }), true), "claude");
    assert_eq!(on(json!({ "model": "opus" }), false), "codex", "Claude is not here");
}
