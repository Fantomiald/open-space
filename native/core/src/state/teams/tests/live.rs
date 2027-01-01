use serde_json::json;

use super::{member, read, team, with};
use crate::protocol::{TeamMember, TeamRun};
use crate::state::teams::live::{LinkState, LiveAgent, LiveRun, LiveSize, LiveState, Plan, draw, link_state, plan_of, steps_of};

fn agent(id: &str, state: LiveState) -> LiveAgent {
    LiveAgent { id: id.to_owned(), name: id.to_owned(), state, ..LiveAgent::default() }
}

fn plan(steps: &[&[&str]], ko: &[(&str, &[&str])]) -> Plan {
    Plan {
        steps: steps.iter().map(|step| step.iter().map(|id| agent(id, LiveState::Wait)).collect()).collect(),
        links: None,
        ko: ko.iter().map(|(from, to)| ((*from).to_owned(), to.iter().map(|id| (*id).to_owned()).collect())).collect(),
    }
}

const STEPS: &[&[&str]] = &[&["lead"], &["front", "back"], &["review"]];

#[test]
fn puts_those_of_one_step_side_by_side_each_step_under_the_one_before() {
    let drawing = draw(&plan(STEPS, &[("review", &["front", "back"])]), LiveSize::Page);
    assert_eq!(["lead", "front", "back", "review"].map(|id| drawing.spots[id]), [[131.0, 0.0], [0.0, 116.0], [262.0, 116.0], [131.0, 232.0]]);
    assert_eq!([drawing.width, drawing.height], [558.0, 306.0]);
    let links: Vec<String> = drawing.links.iter().map(|link| format!("{}>{}", link.from, link.to)).collect();
    assert_eq!(links, ["lead>front", "lead>back", "front>review", "back>review"]);
}

#[test]
fn lies_sideways_when_it_is_small_with_no_way_back_for_a_ko() {
    let drawing = draw(&plan(STEPS, &[("review", &["front"])]), LiveSize::Mini);
    assert_eq!(["lead", "front", "back", "review"].map(|id| drawing.spots[id]), [[0.0, 19.0], [54.0, 0.0], [54.0, 38.0], [108.0, 19.0]]);
    assert_eq!((drawing.width, drawing.height, drawing.backs.len()), (138.0, 68.0, 0));
}

#[test]
fn puts_a_crowd_in_several_columns_when_it_is_small_none_taller_than_three() {
    let drawing = draw(&plan(&[&["lead"], &["a", "b", "c", "d", "e"], &["end"]], &[]), LiveSize::Mini);
    assert_eq!([drawing.width, drawing.height], [176.0, 106.0]);
    assert_eq!(["a", "c", "d", "e", "end"].map(|id| drawing.spots[id]), [[54.0, 0.0], [54.0, 76.0], [92.0, 19.0], [92.0, 57.0], [146.0, 38.0]]);
}

#[test]
fn sends_a_ko_back_beside_every_card_between_the_two() {
    let mut wide = plan(&[&["fix"], &["a", "b", "c"], &["proof"]], &[("proof", &["fix"])]);
    wide.steps[2][0].state = LiveState::Ko;
    let drawing = draw(&wide, LiveSize::Page);
    assert_eq!((drawing.backs.len(), drawing.backs[0].lit, drawing.backs[0].side), (1, true, 796.0));
}

#[test]
fn runs_a_light_to_what_just_took_over_and_keeps_green_what_passed() {
    use LiveState::{Go, Ko, Ok, Wait, Work};
    let states = [(Ok, Work), (Ok, Go), (Ok, Ok), (Ok, Ko), (Ok, Wait), (Work, Wait)].map(|(from, to)| link_state(from, to));
    assert_eq!(states, [LinkState::Run, LinkState::Run, LinkState::Done, LinkState::Done, LinkState::Rest, LinkState::Rest]);
}

fn pipeline() -> Vec<TeamMember> {
    vec![
        member("plan", &[]),
        TeamMember { after_ko: Some(vec!["review".into()]), ..member("code", &["plan"]) },
        member("doc", &[]),
        member("review", &["code"]),
        read(with(json!({ "id": "ship", "name": "ship", "after": ["review", "doc"] }), json!({ "wait": { "kind": "you", "label": "Ship it?" } }))),
    ]
}

#[test]
fn puts_each_agent_under_the_last_of_those_it_waits_for() {
    let members = pipeline();
    let steps: Vec<Vec<&str>> = steps_of(&members).iter().map(|step| step.iter().map(|member| member.id.as_str()).collect()).collect();
    assert_eq!(steps, [vec!["plan", "doc"], vec!["code"], vec!["review"], vec!["ship"]]);
    let circle = [member("a", &["b"]), member("b", &["a"])];
    assert_eq!(steps_of(&circle).concat().len(), 2, "two that wait for each other are still drawn");
}

#[test]
fn starts_from_the_lead_and_says_who_gets_a_ko() {
    let drawn = plan_of(&team(pipeline()), &[], None);
    assert_eq!(drawn.steps[0][0].name, "Bob");
    assert_eq!(drawn.links.as_ref().map(|links| links[..2].to_vec()), Some(vec![["lead".to_owned(), "plan".to_owned()], ["plan".to_owned(), "code".to_owned()]]));
    assert_eq!(drawn.ko, [("review".to_owned(), vec!["code".to_owned()])]);
}

#[test]
fn puts_under_an_agent_one_that_only_starts_on_its_ko() {
    let repair = TeamMember { after_ko: Some(vec!["test".into()]), ..member("repair", &[]) };
    let drawn = plan_of(&team(vec![member("test", &[]), repair]), &[], None);
    assert_eq!(drawn.links, Some(vec![["lead".to_owned(), "test".to_owned()], ["test".to_owned(), "repair".to_owned()]]));
}

#[test]
fn shows_nobody_at_work_once_the_run_is_over() {
    let run: TeamRun = read(
        json!({ "id": "r", "teamId": "t", "teamName": "T", "at": 1, "task": "", "ended": true, "members": [{ "memberId": "plan", "step": "started" }, { "memberId": "ship", "step": "ready" }] }),
    );
    let drawn = plan_of(&team(pipeline()), &[], Some(&LiveRun { run: &run, sessions: &[] }));
    assert!(drawn.steps.iter().skip(1).flatten().all(|agent| agent.state == LiveState::Wait));
}

#[test]
fn says_where_the_run_stands_and_what_the_user_is_asked() {
    let run: TeamRun = read(json!({ "id": "r", "teamId": "t", "teamName": "T", "at": 1, "task": "", "members": [
        { "memberId": "plan", "step": "done", "verdict": "ok" }, { "memberId": "code", "step": "started" }, { "memberId": "doc", "step": "done", "verdict": "ko", "reason": "No title" },
        { "memberId": "review", "step": "waiting" }, { "memberId": "ship", "step": "ready" },
    ] }));
    let drawn = plan_of(&team(pipeline()), &[], Some(&LiveRun { run: &run, sessions: &[] }));
    let all: Vec<&LiveAgent> = drawn.steps.iter().flatten().collect();
    use LiveState::{Go, Ko, Ok, Wait, Work};
    assert_eq!(
        all.iter().map(|agent| (agent.id.as_str(), agent.state)).collect::<Vec<_>>(),
        [("lead", Ok), ("plan", Ok), ("doc", Ko), ("code", Work), ("review", Wait), ("ship", Go)]
    );
    assert_eq!(all.iter().filter(|agent| !agent.says.is_empty()).map(|agent| agent.says.as_str()).collect::<Vec<_>>(), ["No title", "Ship it?"]);
}
