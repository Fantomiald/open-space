use serde_json::{Value, json};

use super::{member, read, team};
use crate::protocol::{TeamInput, TeamMember, TeamRecruit, TeamRun, TeamSpot, TeamWait};
use crate::rules::teams::parse_team_input;
use crate::state::teams::edit::*;
use crate::state::teams::graph::{self, LEAD, START};

fn spots(team: &TeamInput) -> graph::Spots {
    graph::flow_spots(&shape(team))
}

fn after<'a>(team: &'a TeamInput, id: &str) -> &'a [String] {
    &team.members.iter().find(|each| each.id == id).expect("a step").after
}

fn spot(x: f64, y: f64) -> TeamSpot {
    TeamSpot { x, y }
}

fn parsed(team: &TeamInput) -> TeamInput {
    parse_team_input(&serde_json::to_value(team).expect("written")).expect("a pipeline that fits")
}

/// flowSpots puts each agent one column after those it waits for
#[test]
fn each_step_one_column_after_those_it_waits_for() {
    let spots = spots(&team(vec![member("a", &[]), member("b", &["a"]), member("c", &["a", "b"])]));
    assert!(spots["a"][0] < spots["b"][0]);
    assert!(spots["b"][0] < spots["c"][0]);
    assert!(spots[START][0] < spots["a"][0]);
    assert!(spots[LEAD][1] < spots["a"][1]);
}

/// linkAfter adds a wait, refuses loops, and the start link clears waits
#[test]
fn a_link_adds_a_wait() {
    let base = team(vec![member("a", &[]), member("b", &["a"])]);
    assert_eq!(link_after(&base, "b", "a"), None);
    assert_eq!(link_after(&base, "a", "b"), None);
    assert_eq!(link_after(&base, "a", "a"), None);
    let third = link_after(&team(vec![member("a", &[]), member("b", &[]), member("c", &[])]), "a", "c").expect("made");
    assert_eq!(after(&third, "c"), ["a"]);
    assert!(after(&link_after(&base, START, "b").expect("made"), "b").is_empty());
}

/// a saved spot survives the parse, a broken one is dropped
#[test]
fn a_saved_spot_survives_the_parse() {
    let mut raw = serde_json::to_value(team(vec![member("a", &[]), member("b", &[])])).expect("written");
    raw["members"][0]["spot"] = json!({ "x": 12.4, "y": -3 });
    raw["members"][1]["spot"] = json!({ "x": "no" });
    raw["lead"]["spot"] = json!({ "x": 1, "y": 2 });
    let parsed = parse_team_input(&raw).expect("fits");
    assert_eq!(parsed.members[0].spot, Some(spot(12.0, -3.0)));
    assert_eq!(parsed.members[1].spot, None);
    assert_eq!(parsed.lead.spot, Some(spot(1.0, 2.0)));
}

/// an agent of the library joins a mission under its name, numbered when it is there already
#[test]
fn a_library_agent_joins_under_its_name() {
    let (once, _) = with_agent(&team(vec![]), "designer", "Lulu");
    let (twice, id) = with_agent(&once, "designer", "Lulu");
    let joined: Vec<_> = twice.members.iter().map(|each| (each.name.as_str(), each.agent.as_deref())).collect();
    assert_eq!(joined, [("Lulu", Some("designer")), ("Lulu 2", Some("designer"))]);
    assert_eq!(id, twice.members[1].id);
}

/// uprightSpots stacks the lead, the launch and each step in one centred column, parallel steps side by side
#[test]
fn an_upright_pipeline_is_one_centred_column() {
    let spots = graph::upright_spots(&shape(&team(vec![member("a", &[]), member("b", &["a"]), member("c", &["a"]), member("d", &["b", "c"])])), graph::UPRIGHT);
    let centre = |id: &str| spots[id][0] + graph::NODE_WIDTH / 2.0;
    for id in [LEAD, START, "a", "d"] {
        assert_eq!(centre(id), 0.0, "{id}");
    }
    assert_eq!(centre("b"), -centre("c"));
    assert_eq!(spots["b"][1], spots["c"][1]);
    let order: Vec<f32> = [LEAD, START, "a", "b", "d"].iter().map(|id| spots[*id][1]).collect();
    assert!(order.is_sorted());
}

/// runViewport keeps a run between 0.85 and 1, centred, from the top when it is taller than the panel
#[test]
fn a_run_view_stays_near_its_size() {
    let of = |members| graph::bounds(&graph::upright_spots(&shape(&team(members)), graph::UPRIGHT));
    let bounds = of(vec![member("a", &[]), member("b", &["a"]), member("c", &["b"])]);
    let narrow = graph::run_view(bounds, [420.0, 500.0]);
    assert_eq!(narrow.zoom, 0.85);
    assert_eq!(narrow.y, 64.0);
    assert_eq!((narrow.x + (bounds.left + bounds.width / 2.0) * narrow.zoom).round(), 210.0);
    assert_eq!(graph::run_view(bounds, [1200.0, 1400.0]).zoom, 1.0);
    let wide = of(vec![member("a", &[]), member("b", &["a"]), member("c", &["a"]), member("d", &["a"])]);
    assert_eq!(graph::run_view(wide, [360.0, 900.0]).zoom, 0.85);
}

/// adds an agent after one, inserts one on a link, and sets a pause that keeps its name only while on
#[test]
fn an_agent_added_inserted_and_paused() {
    let team = team(vec![member("m1", &[]), member("m2", &["m1"])]);
    let last = |team: &TeamInput| team.members.last().expect("added").after.clone();
    assert_eq!(last(&add_after(&team, "m2", member("m3", &[]))), ["m2"]);
    assert!(last(&add_after(&team, START, member("m3", &[]))).is_empty());
    let between = insert_between(&team, "m1", "m2", member("m3", &[]));
    assert_eq!(after(&between, "m2"), ["m3"]);
    assert_eq!(after(&between, "m3"), ["m1"]);
    let mut pinned = team.clone();
    pinned.members[0].spot = Some(spot(0.0, 0.0));
    let moved = insert_between(&pinned, "m1", "m2", member("m3", &[]));
    let at = spots(&pinned)["m2"];
    let now = spots(&moved);
    assert_eq!(now["m3"], at);
    assert!(now["m2"][0] > at[0]);
    let you = TeamWait::You { label: None };
    let paused = with_wait(&team, "m2", Some(new_wait(&team, "m2", "you")));
    assert_eq!(paused.members[1].wait, Some(you));
    let review = TeamWait::You { label: Some("Review".into()) };
    let named = with_wait(&paused, "m2", Some(review.clone()));
    assert_eq!(parsed(&named).members[1].wait, Some(review));
    assert_eq!(with_wait(&named, "m2", None).members[1].wait, None);
    assert_eq!(serde_json::to_value(new_wait(&team, "m2", "pullRequest")).expect("written"), json!({ "kind": "pullRequest", "event": "merged", "from": "m1" }));
}

fn merged_of(from: &str) -> Option<TeamWait> {
    Some(read(json!({ "kind": "pullRequest", "event": "merged", "from": from })))
}

/// links a KO output to another agent, once, and forgets it with the agent
#[test]
fn a_ko_link_is_made_once_and_forgotten_with_its_agent() {
    let base = team(vec![member("m1", &[]), member("m2", &["m1"]), member("m3", &[])]);
    let routed = link_ko(&base, "m2", "m1").expect("made");
    assert_eq!(routed.members[0].after_ko.as_deref(), Some(&["m2".to_owned()][..]));
    assert_eq!(link_ko(&routed, "m2", "m1"), None);
    assert_eq!(link_ko(&base, "m2", "m2"), None);
    assert_eq!(link_ko(&base, "m1", "m2"), None);
    assert_eq!(link_ko(&routed, "m1", "m2"), None);
    let left = without_member(&with_wait(&base, "m2", merged_of("m1")), "m1");
    assert_eq!(left.members[0].wait, Some(TeamWait::You { label: None }));
    assert_eq!(unlink_ko(&routed, "m2", "m1").members[0].after_ko, None);
    let mut waiting = with_wait(&routed, "m3", merged_of("m2"));
    waiting.members[2].after = vec!["m1".into(), "m2".into()];
    let gone = without_member(&waiting, "m2");
    assert_eq!(gone.members[0].after_ko, None);
    assert_eq!(gone.members[1].wait, merged_of("m1"));
}

/// flowSpots keeps an agent on the row of the one it follows
#[test]
fn a_step_stays_on_the_row_of_the_one_it_follows() {
    let spots = spots(&team(vec![member("a", &[]), member("b", &[]), member("c", &["b"]), member("d", &["c", "a"])]));
    assert_eq!(spots["c"][1], spots["b"][1]);
    assert_eq!(spots["d"][1], spots["c"][1]);
}

/// flowSpots puts an agent that waits for nobody just before the one it feeds
#[test]
fn a_step_that_waits_for_nobody_stands_before_the_one_it_feeds() {
    let spots = spots(&team(vec![member("a", &[]), member("b", &["a"]), member("q", &[]), member("c", &["b", "q"])]));
    assert_eq!(spots["q"][0], spots["b"][0]);
}

fn script_step(id: &str, after: &[&str]) -> TeamMember {
    let mut step = member(id, after);
    step.script = Some(read(json!({ "command": "ls", "minutes": 1 })));
    step
}

/// a new script step holds nothing of a session, and is saved once it has a command
#[test]
fn a_new_script_step_holds_nothing_of_a_session() {
    let mut step = new_script_step(&team(vec![member("m1", &[])]), "Script");
    let written: Value = serde_json::to_value(&step).expect("written");
    assert_eq!(
        written,
        json!({ "id": "m2", "name": "Script", "job": "", "command": "", "prompt": "", "model": "", "effort": "", "after": [], "script": { "command": "", "minutes": 10, "keys": [] } })
    );
    step.script.as_mut().expect("a script").command = "npm test".into();
    let parsed = parsed(&team(vec![member("m1", &[]), step]));
    assert_eq!(parsed.members[1].script.as_ref().expect("kept").command, "npm test");
}

/// a pull request wait never looks at a script step, which links none
#[test]
fn a_pull_request_wait_never_looks_at_a_script() {
    let flow = team(vec![member("m1", &[]), script_step("m2", &["m1"]), member("m3", &["m2"])]);
    assert_eq!(Some(new_wait(&flow, "m3", "pullRequest")), merged_of("m1"));
    let both = team(vec![member("m1", &[]), script_step("m2", &["m1"]), member("m3", &["m2", "m1"])]);
    assert_eq!(Some(new_wait(&both, "m3", "pullRequest")), merged_of("m1"));
}

/// linkRefusal says why a KO link cannot be made
#[test]
fn why_a_ko_link_is_refused() {
    use graph::Refusal::{Linked, Next, Own, Place, Swap};
    let mut fix = member("fix", &[]);
    fix.after_ko = Some(vec!["qa".into()]);
    let base = team(vec![member("dev", &[]), member("qa", &["dev"]), fix, member("ship", &[])]);
    let ko = |from, to| link_refusal(&base, from, to, true);
    assert_eq!(ko("ship", "dev"), None);
    assert_eq!(ko("qa", "dev"), None);
    assert_eq!(ko("dev", "dev"), Some(Own));
    for (from, to) in [("dev", LEAD), ("dev", START), ("dev", "gone"), (START, "dev"), (LEAD, "dev")] {
        assert_eq!(ko(from, to), Some(Place), "{from} {to}");
    }
    assert_eq!(ko("qa", "fix"), Some(Linked));
    assert_eq!(ko("dev", "qa"), Some(Next));
    assert_eq!(ko("fix", "qa"), Some(Swap));
}

/// linkRefusal says why an OK link cannot be made, Launch keeping its own rule
#[test]
fn why_an_ok_link_is_refused() {
    use graph::Refusal::{Ko, Linked, Loop, Own, Place};
    let mut fix = member("fix", &[]);
    fix.after_ko = Some(vec!["c".into()]);
    let base = team(vec![member("a", &[]), member("b", &["a"]), member("c", &["b"]), fix]);
    let ok = |from, to| link_refusal(&base, from, to, false);
    assert_eq!(ok("a", "c"), None);
    assert_eq!(ok(START, "b"), None);
    assert_eq!(ok("a", "a"), Some(Own));
    for (from, to) in [("a", LEAD), (START, LEAD), ("gone", "a")] {
        assert_eq!(ok(from, to), Some(Place), "{from} {to}");
    }
    assert_eq!(ok("a", "b"), Some(Linked));
    assert_eq!(ok("c", "a"), Some(Loop));
    assert_eq!(ok("c", "fix"), Some(Ko));
}

/// moveKo gives the KO to another step, or nothing when it is refused
#[test]
fn a_ko_moves_to_another_step() {
    let base = team(vec![member("dev", &[]), member("plan", &[]), member("qa", &["dev"])]);
    let sent = move_ko(&base, "qa", None, "dev").expect("made");
    let qa = Some(vec!["qa".to_owned()]);
    assert_eq!(sent.members[0].after_ko, qa);
    let moved = move_ko(&sent, "qa", Some("dev"), "plan").expect("made");
    assert_eq!(moved.members[0].after_ko, None);
    assert_eq!(moved.members[1].after_ko, qa);
    assert_eq!(move_ko(&sent, "qa", Some("dev"), "qa"), None);
    assert_eq!(move_ko(&sent, "qa", Some("dev"), "dev").expect("made").members[0].after_ko, qa);
}

/// a KO link replaces the choice made before: Go on no longer starts the next steps
#[test]
fn a_ko_link_replaces_go_on() {
    let mut qa = member("qa", &["dev"]);
    qa.on_ko = Some("continue".into());
    let base = team(vec![member("dev", &[]), qa, member("ship", &["qa"]), member("fix", &[])]);
    let run: graph::Run = read(json!({ "members": [
        { "memberId": "dev", "step": "done" }, { "memberId": "qa", "step": "done", "verdict": "ko" },
        { "memberId": "ship", "step": "waiting" }, { "memberId": "fix", "step": "waiting" },
    ] }));
    assert!(graph::held_by_ko(&shape(&base), &run, "ship").is_empty());
    let sent = move_ko(&base, "qa", None, "fix").expect("made");
    assert_eq!(sent.members[1].on_ko, None);
    assert_eq!(graph::held_by_ko(&shape(&sent), &run, "ship"), ["qa"]);
}

#[test]
fn a_new_pipeline_and_a_new_agent_start_as_the_page_makes_them() {
    let team = new_team_input("/work", "plan".into());
    assert_eq!((team.cwd.as_str(), team.lead.model.as_str(), team.permission_mode.as_str()), ("/work", "", "plan"));
    assert_eq!(team.spawned.as_ref().expect("set").as_str(), "close");
    let made = new_member(&team, "Ada");
    assert_eq!((made.id.as_str(), made.finish.expect("set").as_str()), ("m1", "verdict"));
}

#[test]
fn an_upright_card_keeps_where_it_was_put() {
    let team = team(vec![member("a", &[])]);
    assert_eq!(place_upright(&team, START, spot(1.0, 2.0)).upright_start, Some(spot(1.0, 2.0)));
    assert_eq!(place_upright(&team, LEAD, spot(3.0, 4.0)).lead.upright_spot, Some(spot(3.0, 4.0)));
    assert_eq!(place_upright(&team, "a", spot(5.0, 6.0)).members[0].upright_spot, Some(spot(5.0, 6.0)));
}

fn recruiting() -> TeamInput {
    let mut base = team(vec![member("scout", &[]), member("review", &["scout"]), member("ship", &["review"])]);
    base.members[1].upright_spot = Some(spot(40.0, 300.0));
    with_recruit(&base, "scout", Some(TeamRecruit { max: 4, models: vec!["opus".into()], agent: None }))
}

/// a card stands for the agents that may come, between the one that adds them and those that follow
#[test]
fn a_card_stands_for_those_who_may_come() {
    let team = recruiting();
    assert_eq!(team.members[1].upright_spot, Some(spot(40.0, 424.0)), "what is under it makes room");
    assert_eq!(with_recruit(&team, "scout", None).members[1].upright_spot, Some(spot(40.0, 300.0)));
    let drawn = with_recruit_places(&team, None);
    assert_eq!(drawn.members.iter().map(|member| member.id.as_str()).collect::<Vec<_>>(), ["scout", "scout+", "review", "ship"]);
    assert_eq!((after(&drawn, "scout+"), after(&drawn, "review")), (&["scout".to_owned()][..], &["scout+".to_owned()][..]));
    assert_eq!((inviter_of("scout+"), inviter_of("scout")), (Some("scout"), None));
    assert_eq!(parsed(&team).members[0].recruit, team.members[0].recruit);
}

/// in a run the card is there until they are, or until nobody was needed, and they stand two by two
#[test]
fn a_run_shows_them_once_they_are_there() {
    let mut team = recruiting();
    team.members[2].spot = Some(spot(900.0, 0.0));
    let run = |step: &str| -> TeamRun { serde_json::from_value(json!({ "id": "r", "teamId": "t", "members": [{ "memberId": "scout", "step": step }] })).expect("a run") };
    let ids = |team: &TeamInput| team.members.iter().map(|member| member.id.clone()).collect::<Vec<_>>();
    assert!(ids(&with_recruit_places(&team, Some(&run("started")))).contains(&"scout+".to_owned()));
    let done = with_recruit_places(&team, Some(&run("done")));
    assert_eq!((ids(&done), &done.members[2].spot), (vec!["scout".to_owned(), "review".to_owned(), "ship".to_owned()], &None));
    let added: Vec<TeamMember> =
        (0..3).map(|at| TeamMember { recruited_by: Some("scout".into()), after: vec!["scout".into()], id: format!("r{at}"), ..TeamMember::default() }).collect();
    team.members.splice(1..1, added);
    team.members[4].after = vec!["r0".into(), "r1".into(), "r2".into()];
    let drawn = with_recruit_places(&team, Some(&run("started")));
    assert!(!ids(&drawn).contains(&"scout+".to_owned()));
    let one = with_recruit_groups(&TeamInput { members: drawn.members[..2].to_vec(), ..drawn.clone() });
    assert!(!ids(&one).contains(&"scout+".to_owned()), "one alone needs no group");
}

/// the places of those who may come count, and what is out of bounds is brought back
#[test]
fn the_places_of_those_who_may_come_count() {
    let with_max = |others: usize, recruit: Value| {
        let members: Vec<Value> =
            std::iter::once(json!({ "id": "s", "name": "Scout", "recruit": recruit })).chain((0..others).map(|at| json!({ "name": format!("A{at}") }))).collect();
        parse_team_input(&json!({ "name": "T", "cwd": "/w", "lead": { "name": "Lena" }, "members": members }))
    };
    assert!(with_max(7, json!({})).is_ok() && with_max(8, json!({})).is_err());
    let read = with_max(0, json!({ "max": 40, "models": ["opus", "opus", 3], "agent": "dev" })).expect("fits");
    assert_eq!(read.members[0].recruit, Some(TeamRecruit { max: 8, models: vec!["opus".into()], agent: Some("dev".into()) }));
    assert!(with_max(0, json!({ "models": ["a b"] })).is_err());
}

fn covers([x, y]: [f32; 2], [width, height]: [f32; 2], [px, py]: [f32; 2]) -> bool {
    px > x && px < x + width && py > y && py < y + height
}

/// in a column, from two to eight stand in one group with one link in and one out, and no link goes behind a card
#[test]
fn a_group_holds_them_and_no_link_goes_behind_a_card() {
    for count in 2..=8 {
        let id = |at: usize| format!("r{at}");
        let mut members = vec![member("scout", &[])];
        members.extend((0..count).map(|at| {
            let mut own = member(&id(at), &["scout"]);
            own.recruited_by = Some("scout".into());
            own.after_ko = Some(vec!["review".into()]);
            own
        }));
        let all: Vec<String> = (0..count).map(id).collect();
        members.push(member("review", &all.iter().map(String::as_str).collect::<Vec<_>>()));
        let grouped: graph::Team = shape(&with_recruit_groups(&team(members)));
        let links: Vec<String> = graph::links(&grouped).iter().map(graph::Link::id).collect();
        assert_eq!(links, ["start>scout", "scout>scout+", "scout+>review"], "{count}");
        let heights = std::collections::HashMap::from([(id(0), 130.0), (id(count - 1), 90.0)]);
        let spots = graph::run_upright_spots(&grouped, &heights);
        let size = |id: &str| graph::group_size(&grouped, &spots, &heights, id).unwrap_or([graph::NODE_WIDTH, heights.get(id).copied().unwrap_or(66.0)]);
        let ([gx, gy], [width, height]) = (spots["scout+"], size("scout+"));
        for own in &all {
            let ([x, y], [w, h]) = (spots[own], size(own));
            assert!(x > gx && y > gy && x + w < gx + width && y + h < gy + height, "{own} of {count} is in the group");
            assert!(all.iter().filter(|other| *other != own).all(|other| !covers(spots[other], size(other), [x + 1.0, y + 1.0])));
        }
        for (from, to) in [("scout", "scout+"), ("scout+", "review")] {
            let ([x, y], [w, h]) = (spots[from], size(from));
            let (start, end) = ([x + w / 2.0, y + h], [spots[to][0] + size(to)[0] / 2.0, spots[to][1]]);
            assert!((start[0] - end[0]).abs() <= 1.0 && start[1] < end[1], "{from} to {to} of {count}");
            assert!(spots.iter().all(|(id, spot)| !covers(*spot, size(id), [start[0], (start[1] + end[1]) / 2.0])));
        }
    }
}

#[test]
fn a_step_beside_another_starts_and_is_waited_for_with_it() {
    let pipeline = team(vec![member("plan", &[]), member("front", &["plan"]), member("review", &["front"])]);
    let next = super::super::edit::add_beside(&pipeline, "front", member("back", &[]));
    let after: Vec<(&str, Vec<String>)> = next.members.iter().map(|each| (each.id.as_str(), each.after.clone())).collect();
    let one = |id: &str| vec![id.to_owned()];
    assert_eq!(after, [("plan", vec![]), ("front", one("plan")), ("review", vec!["front".to_owned(), "back".to_owned()]), ("back", one("plan"))]);
    assert_eq!(super::super::edit::add_beside(&pipeline, "gone", member("back", &[])), pipeline);
}
