use super::*;

/// The run of an automaton: Zoé then Malo.
async fn automated(auto: bool) -> (Made, Run) {
    let made = setup();
    let chain = input(json!({ "members": [member("m1", "Zoé", json!({})), member("m2", "Malo", json!({ "after": ["m1"] }))] }));
    let team = made.teams.save(None, &chain).await.expect("saved");
    let run = made.teams.launch(&team.id, "Ship it", None, &[], auto, None).await.expect("launched");
    (made, run)
}

/// Both agents end, and every session is at rest.
async fn finish(made: &Made) {
    made.turn("s2").await;
    made.turn("s3").await;
    for session in ["s1", "s2", "s3"] {
        made.state(session, SessionState::Wait);
    }
}

async fn ended_after(made: &Made, run: &Run, seconds: i64) -> bool {
    made.later(seconds).await;
    run.borrow().ended == Some(true)
}

/// closes by itself a minute after its last agent is done, its sessions put to rest, and can be reopened
#[test]
fn closes_by_itself_once_its_last_agent_is_done() {
    local(async {
        let (made, run) = automated(true).await;
        made.turn("s2").await;
        assert!(!ended_after(&made, &run, 600).await, "an agent is still to finish");
        finish(&made).await;
        assert!(!ended_after(&made, &run, 30).await, "the lead may still have a word");
        assert!(ended_after(&made, &run, 40).await);
        assert_eq!(*made.fake.rested.borrow(), [["s1", "s2", "s3"]]);
        assert_eq!(made.teams.reopen(&id_of(&run)).await, Ok(()));
        assert!(!ended_after(&made, &run, 600).await, "reopened by the user: they close it");
    });
}

/// stays open while somebody works, an agent failed, or the user is needed or wrote in the room
#[test]
fn stays_open_while_somebody_works_or_is_needed() {
    local(async {
        let (made, run) = automated(true).await;
        finish(&made).await;
        made.state("s1", SessionState::Work);
        assert!(!ended_after(&made, &run, 600).await, "the lead is at work");
        made.state("s1", SessionState::Perm);
        assert!(!ended_after(&made, &run, 600).await, "it waits for an answer");
        made.state("s1", SessionState::Wait);
        made.pending("s1", &["a key to give"]);
        assert!(!ended_after(&made, &run, 600).await, "something is left to the user");
        made.pending("s1", &[]);
        assert!(ended_after(&made, &run, 600).await);

        let (failed, run) = automated(true).await;
        failed.turn("s2").await;
        failed.teams.turn_ended("s3", TurnEnd::Failed).await;
        for session in ["s1", "s2", "s3"] {
            failed.state(session, SessionState::Wait);
        }
        assert!(!ended_after(&failed, &run, 600).await);

        let (followed, run) = automated(true).await;
        finish(&followed).await;
        assert!(followed.teams.user_says(&id_of(&run), "and the docs?", Attached::default()).await);
        followed.turn("s1").await;
        assert!(!ended_after(&followed, &run, 600).await);
    });
}

/// works while somebody does or waits for their time, not when left open on a failure, a KO, an interruption or a stop
#[test]
fn works_while_somebody_does_or_waits_for_their_time() {
    local(async {
        let (made, run) = automated(true).await;
        let id = id_of(&run);
        assert!(made.teams.is_working(&id));
        made.state("s1", SessionState::Wait);
        assert!(made.teams.is_working(&id), "the first agent");
        made.turn("s2").await;
        made.state("s2", SessionState::Wait);
        assert!(made.teams.is_working(&id), "the next one");
        assert!(!made.teams.only_waits_for_go(&id));
        made.state("s3", SessionState::Wait);
        made.fake.paused.borrow_mut().insert("s3".to_owned());
        assert!(made.teams.is_working(&id), "paused by the usage limit: it goes on by itself");
        made.fake.paused.borrow_mut().clear();
        made.teams.turn_ended("s3", TurnEnd::Failed).await;
        assert!(!ended_after(&made, &run, 600).await);
        assert!(!made.teams.is_working(&id), "failed: the run stays open, nothing goes on");
        made.state("s1", SessionState::Work);
        assert!(made.teams.is_working(&id), "the lead takes it up");
        made.teams.halt(&id);
        assert!(!made.teams.is_working(&id), "stopped by the user");
        assert!(!made.teams.is_working("gone"));

        let (waits, _, waiting) = launched(json!({})).await;
        waits.turn("s2").await;
        for session in ["s1", "s2", "s3"] {
            waits.state(session, SessionState::Wait);
        }
        assert_eq!(step_of(&waiting, "m4"), Ready);
        let id = id_of(&waiting);
        assert!(waits.teams.is_working(&id), "an agent waits for its go");
        assert!(waits.teams.only_waits_for_go(&id), "and nobody is at work");
        waits.state("s3", SessionState::Work);
        assert!(!waits.teams.only_waits_for_go(&id), "another agent still works");

        let (restarted, run) = automated(true).await;
        let again = setup_on(&restarted.file);
        again.teams.load();
        assert!(!again.teams.is_working(&id_of(&run)), "interrupted by a restart");
    });
}

/// closes when all went well though an agent after a KO never started, its branch not taken
#[test]
fn closes_with_a_branch_not_taken() {
    local(async {
        let made = setup();
        let members = input(json!({ "members": [member("m1", "QA", json!({})), member("m2", "Fix", json!({ "afterKo": ["m1"] }))] }));
        let team = made.teams.save(None, &members).await.expect("saved");
        let run = made.teams.launch(&team.id, "Check it", None, &[], true, None).await.expect("launched");
        made.teams.verdict("s2", true, "all green").await.expect("said");
        made.turn("s2").await;
        for session in ["s1", "s2"] {
            made.state(session, SessionState::Wait);
        }
        made.later(70).await;
        assert_eq!(step_of(&run, "m2"), Waiting);
        assert_eq!(run.borrow().ended, Some(true));
        assert_eq!(*made.fake.rested.borrow(), [["s1", "s2"]]);
    });
}

/// is told from one the user launched, also after a restart
#[test]
fn is_told_from_one_the_user_launched() {
    local(async {
        let (by_hand, run) = automated(false).await;
        finish(&by_hand).await;
        assert!(!ended_after(&by_hand, &run, 600).await);

        let (made, run) = automated(true).await;
        finish(&made).await;
        made.teams.rename(&id_of(&run), "Nightly");
        let again = setup_on(&made.file);
        for session in ["s1", "s2", "s3"] {
            again.state(session, SessionState::Wait);
        }
        again.teams.load();
        assert_eq!(again.teams.run(&id_of(&run)).expect("kept").borrow().auto, Some(true));
    });
}

/// A pull request of the repository, open, its checks under way.
fn link(more: Value) -> shared::types::PullRequestLink {
    let link = json!({ "forge": "github", "host": "github.com", "repo": "acme/back", "number": 12, "url": "https://github.com/acme/back/pull/12", "title": "Release", "state": "open", "checks": "pending", "review": "none", "watched": true, "checkedAt": 0 });
    serde_json::from_value(with(link, more)).expect("a pull request")
}

fn front(state: &str) -> shared::types::PullRequestLink {
    link(json!({ "repo": "acme/front", "url": "https://github.com/acme/front/pull/3", "number": 3, "state": state }))
}

/// Pia, who finishes on her verdict, then Dan once her pull request is merged.
async fn release(wait: Value) -> (Made, Run) {
    let members = json!([member("m1", "Pia", json!({ "finish": "verdict" })), member("m2", "Dan", json!({ "after": ["m1"], "wait": wait }))]);
    let (made, _, run) = crew(members).await;
    (made, run)
}

fn merged_of_back() -> Value {
    json!({ "kind": "pullRequest", "event": "merged", "from": "m1", "repo": "back", "label": "PR back" })
}

fn every_merged() -> Value {
    json!({ "kind": "pullRequest", "event": "merged", "from": "m1", "all": true })
}

/// starts an agent once the pull request it waits for is merged, and watches it
#[test]
fn starts_an_agent_once_its_pull_request_is_merged() {
    local(async {
        let (made, run) = release(merged_of_back()).await;
        made.fake.links.borrow_mut().insert("s2".to_owned(), vec![link(json!({})), front("merged")]);
        made.fake.said.borrow_mut().insert("s2".to_owned(), "PR ouverte".to_owned());
        made.teams.verdict("s2", true, "").await.expect("said");
        made.turn("s2").await;
        assert_eq!(step_of(&run, "m2"), Ready);
        assert_eq!(*made.fake.watched.borrow(), ["s2:back"]);
        made.later(0).await;
        assert_eq!(made.started_times("Dan"), 0, "the front pull request is not the one it waits for");
        made.fake.links.borrow_mut().insert("s2".to_owned(), vec![link(json!({ "state": "merged" }))]);
        made.later(0).await;
        assert_eq!(made.started_last(), "Dan");
        let event = feed(&run).into_iter().rfind(|post| post.kind == PostKind::Event).and_then(|post| post.text).expect("an event");
        assert!(event.contains("acme/back#12"));
    });
}

/// waits for every pull request of the agent when it asks for all of them
#[test]
fn waits_for_every_pull_request() {
    local(async {
        let (made, _) = release(every_merged()).await;
        made.fake.links.borrow_mut().insert("s2".to_owned(), vec![link(json!({ "state": "merged" })), front("open")]);
        made.teams.verdict("s2", true, "").await.expect("said");
        made.turn("s2").await;
        made.later(0).await;
        assert_eq!(made.started_times("Dan"), 0);
        made.fake.links.borrow_mut().insert("s2".to_owned(), vec![link(json!({ "state": "merged" })), front("merged")]);
        made.later(0).await;
        assert_eq!(made.started_last(), "Dan");
    });
}

/// ignores a closed pull request when it waits for all of them
#[test]
fn ignores_a_closed_pull_request() {
    local(async {
        let (made, _) = release(every_merged()).await;
        made.fake.links.borrow_mut().insert("s2".to_owned(), vec![link(json!({ "state": "merged" })), front("closed")]);
        made.teams.verdict("s2", true, "").await.expect("said");
        made.turn("s2").await;
        made.later(0).await;
        assert_eq!(made.started_last(), "Dan");
    });
}

/// keeps an agent that finishes on its verdict at work when its turn ends without one
#[test]
fn keeps_an_agent_without_its_verdict_at_work() {
    local(async {
        let (made, run) = release(merged_of_back()).await;
        made.turn("s2").await;
        assert_eq!(step_of(&run, "m1"), Started);
        assert!(made.was_sent("s1", "sans verdict"));
        made.teams.verdict("s2", true, "").await.expect("said");
        made.turn("s2").await;
        assert_eq!(step_of(&run, "m1"), Done);
    });
}

/// does not repeat an update when the turn ends only to wait, and still posts the rest
#[test]
fn does_not_repeat_an_update() {
    local(async {
        let (made, run) = release(merged_of_back()).await;
        made.teams.user_says(&id_of(&run), "go PR @Pia", Attached::default()).await;
        made.teams.say("s2", "PR ouverte, je surveille la CI.", true).await.expect("said");
        made.reply("s2", "La PR est ouverte et je surveille la CI.").await;
        assert_eq!(texts_of(&run, "m1"), ["PR ouverte, je surveille la CI."]);
        made.reply("s2", "La CI est rouge, je relance.").await;
        assert_eq!(texts_of(&run, "m1").pop().as_deref(), Some("La CI est rouge, je relance."), "a turn without an update posts its words");
        made.teams.say("s2", "Je regarde les checks.", true).await.expect("said");
        made.reply("s2", "Je relance la CI ou pas ?").await;
        assert_eq!(texts_of(&run, "m1").pop().as_deref(), Some("Je relance la CI ou pas ?"), "a question always goes out");
        made.teams.say("s2", "CI verte.", true).await.expect("said");
        made.teams.verdict("s2", true, "").await.expect("said");
        made.reply("s2", "La PR est prête à relire.").await;
        assert_eq!(texts_of(&run, "m1").pop().as_deref(), Some("La PR est prête à relire."), "the final report always goes out");
    });
}

/// starts an agent after a delay once the others are done
#[test]
fn starts_an_agent_after_a_delay() {
    local(async {
        let (made, _, run) = crew(json!([member("m1", "A", json!({})), member("m2", "B", json!({ "after": ["m1"], "wait": { "kind": "delay", "minutes": 60 } }))])).await;
        made.turn("s2").await;
        assert_eq!(step_of(&run, "m2"), Ready);
        made.later(59 * 60).await;
        assert_eq!(made.started_times("B"), 0);
        made.later(60).await;
        assert_eq!(made.started_last(), "B");
    });
}

/// does not start an agent waiting for the lead until the lead starts it
#[test]
fn does_not_start_an_agent_waiting_for_the_lead() {
    local(async {
        let (made, _, run) = crew(json!([member("m1", "A", json!({})), member("m2", "B", json!({ "after": ["m1"], "wait": { "kind": "lead" } }))])).await;
        made.turn("s2").await;
        made.later(0).await;
        assert_eq!(step_of(&run, "m2"), Ready);
        assert!(made.teams.start_now(&id_of(&run), "m2").await);
        assert_eq!(made.started_last(), "B");
    });
}

/// starts an agent linked to a KO output only on a KO
#[test]
fn starts_an_agent_on_a_ko_output_only_on_a_ko() {
    local(async {
        let (made, _, run) = crew(json!([member("m1", "QA", json!({})), member("m2", "Fix", json!({ "afterKo": ["m1"] }))])).await;
        assert_eq!(made.names(), ["Nora", "QA"]);
        made.teams.verdict("s2", false, "KO").await.expect("said");
        made.turn("s2").await;
        assert_eq!(made.started_last(), "Fix");
        assert!(!halted(&run));
    });
}

/// tells once about an agent past its limit, and stops the run when asked to
#[test]
fn tells_once_about_an_agent_past_its_limit() {
    local(async {
        let (made, _, run) = crew(json!([member("m1", "A", json!({ "limit": { "minutes": 30, "action": "halt" } }))])).await;
        made.later(31 * 60).await;
        made.later(0).await;
        assert_eq!(*made.fake.lates.borrow(), ["A"]);
        assert!(halted(&run));
    });
}

/// the sweep runs by itself once started, and not once stopped
#[test]
fn sweeps_on_its_own_timer() {
    local(async {
        let (made, _, run) = crew(json!([member("m1", "A", json!({ "limit": { "minutes": 30, "action": "tell" } }))])).await;
        made.teams.start();
        made.fake.now.set(made.fake.now.get() + 31 * 60_000);
        tokio::time::sleep(std::time::Duration::from_secs(6)).await;
        assert!(kinds(&run).contains(&PostKind::Late));
        made.teams.stop();
        run.borrow_mut().members[0].late = None;
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        assert_eq!(now_of(&run, "m1").late, None);
    });
}

/// finds what to start from the steps alone
#[test]
fn finds_what_to_start_from_the_steps_alone() {
    let next = steps_of(
        &input(json!({})),
        json!([
            { "memberId": "m1", "step": "done" }, { "memberId": "m2", "step": "started" }, { "memberId": "m3", "step": "waiting" }, { "memberId": "m4", "step": "waiting", "approved": true },
        ]),
    );
    assert_eq!(next, (vec!["m4".to_owned()], Vec::new(), Vec::new()));
}

/// holds those after a reviewer while the work it sent back is being reworked
#[test]
fn holds_those_after_a_reviewer_while_the_work_is_reworked() {
    let team = input(json!({ "members": [member("m1", "Dev", json!({})), member("m2", "Rémi", json!({ "after": ["m1"] })), member("m3", "Pia", json!({ "after": ["m2"] }))] }));
    let state = |dev: Value| json!([dev, { "memberId": "m2", "step": "done" }, { "memberId": "m3", "step": "waiting" }]);
    assert!(steps_of(&team, state(json!({ "memberId": "m1", "step": "started", "returnTo": "m2" }))).0.is_empty());
    assert_eq!(steps_of(&team, state(json!({ "memberId": "m1", "step": "done" }))).0, ["m3"]);
    assert!(steps_of(&team, state(json!({ "memberId": "m1", "step": "started", "sentBack": 1 }))).0.is_empty());
}

/// starts an agent waiting for any of several once the first is done
#[test]
fn starts_an_agent_waiting_for_any_of_several() {
    let team =
        input(json!({ "members": [member("m1", "Zoé", json!({})), member("m2", "Malo", json!({})), member("m3", "Léo", json!({ "after": ["m1", "m2"], "afterAny": true }))] }));
    let state = |second: &str| json!([{ "memberId": "m1", "step": "started" }, { "memberId": "m2", "step": second }, { "memberId": "m3", "step": "waiting" }]);
    assert!(steps_of(&team, state("started")).0.is_empty());
    assert_eq!(steps_of(&team, state("done")).0, ["m3"]);
}

/// keeps the agents after a KO from starting, unless it is set to go on
#[test]
fn keeps_the_agents_after_a_ko_from_starting() {
    use shared::automation::teams::held_by_ko;
    let team = input(json!({}));
    let state = |verdict: &str| json!([{ "memberId": "m1", "step": "started" }, { "memberId": "m2", "step": "done", "verdict": verdict }, { "memberId": "m3", "step": "waiting" }, { "memberId": "m4", "step": "waiting" }]);
    let held = |team: &Value, verdict: &str| held_by_ko(&parsed(team).members, &run_members(state(verdict)), "m3");
    assert_eq!(steps_of(&team, state("ok")).0, ["m3"]);
    assert!(steps_of(&team, state("ko")).0.is_empty());
    assert_eq!(held(&team, "ko"), ["m2"]);
    assert!(held(&team, "ok").is_empty());
    let mut going = team.clone();
    going["members"][1]["onKo"] = json!("continue");
    assert_eq!(steps_of(&going, state("ko")).0, ["m3"]);
    assert!(held(&going, "ko").is_empty());
}

fn parsed(input: &Value) -> shared::types::TeamInput {
    shared::automation::teams::parse_team_input(input).expect("a pipeline")
}

fn run_members(members: Value) -> Vec<TeamRunMember> {
    serde_json::from_value(members).expect("members")
}

/// What `next_steps` finds: those to start, those ready, those no longer.
fn steps_of(team: &Value, members: Value) -> (Vec<String>, Vec<String>, Vec<String>) {
    let next = shared::automation::teams::next_steps(&parsed(team).members, &run_members(members));
    (next.start, next.ready, next.unready)
}

/// refuses loops, unknown waits and repeated names
#[test]
fn refuses_loops_unknown_waits_and_repeated_names() {
    use shared::types::TeamError;
    let refused = |members: Value| shared::automation::teams::parse_team_input(&input(json!({ "members": members }))).map(|_| ());
    assert_eq!(refused(json!([member("m1", "A", json!({ "after": ["m2"] })), member("m2", "B", json!({ "after": ["m1"] }))])), Err(TeamError::Cycle));
    assert_eq!(refused(json!([member("m1", "A", json!({ "after": ["m9"] }))])), Err(TeamError::After));
    assert_eq!(refused(json!([member("m1", "Nora", json!({}))])), Err(TeamError::Member));
    assert_eq!(refused(json!([member("m1", "A", json!({ "command": "rm -rf" }))])), Err(TeamError::Command));
    assert!(shared::automation::teams::parse_team_input(&input(json!({}))).is_ok());
}

/// takes an agent's own model id such as provider/model, but only for a member on that agent
#[test]
fn takes_an_agents_own_model_id() {
    let own = parsed(&input(json!({ "members": [member("m1", "Codie", json!({ "provider": "opencode", "model": "acme/model-1:fast" }))] })));
    assert_eq!(own.members[0].model, "acme/model-1:fast");
    let other = input(json!({ "members": [member("m1", "Clo", json!({ "model": "acme/model-1" }))] }));
    assert_eq!(shared::automation::teams::parse_team_input(&other).map(|_| ()), Err(shared::types::TeamError::Model));
}

/// reads the KO setting of an agent, the stop by default
#[test]
fn reads_the_ko_setting_of_an_agent() {
    use shared::types::KoPolicy;
    let read = parsed(&input(
        json!({ "members": [member("m1", "A", json!({ "onKo": "lead" })), member("m2", "B", json!({ "onKo": "halt" })), member("m3", "C", json!({ "onKo": "later" }))] }),
    ));
    assert_eq!(read.members.into_iter().map(|member| member.on_ko).collect::<Vec<_>>(), [Some(KoPolicy::Lead), None, None]);
}

/// keeps a pull request wait on an agent before it
#[test]
fn keeps_a_pull_request_wait_on_an_agent_before_it() {
    let read = parsed(&input(json!({ "members": [
        member("m1", "A", json!({})),
        member("m2", "B", json!({ "after": ["m1"], "wait": { "kind": "pullRequest", "event": "merged", "from": "m3" } })),
        member("m3", "C", json!({ "after": ["m2"] })),
    ] })));
    let from = read.members[1].wait.clone().map(|wait| serde_json::to_value(wait).expect("a wait"));
    assert_eq!(from, Some(json!({ "kind": "pullRequest", "event": "merged", "from": "m1" })));
}

/// reads the older afterYou as a wait for the user
#[test]
fn reads_the_older_after_you() {
    let read = parsed(&input(json!({ "members": [{ "id": "m1", "name": "A", "after": [], "afterYou": true, "pause": "go MEP" }] })));
    let wait = read.members[0].wait.clone().map(|wait| serde_json::to_value(wait).expect("a wait"));
    assert_eq!(wait, Some(json!({ "kind": "you", "label": "go MEP" })));
}

/// keeps a stored member without its own run settings, drops the ones turned off, refuses an unknown mode
#[test]
fn keeps_a_stored_member_without_its_own_run_settings() {
    let off = json!([member("m1", "Zoé", json!({ "fastMode": false, "ultracode": false })), member("m2", "Malo", json!({ "permissionMode": "" }))]);
    for member in parsed(&input(json!({ "members": off }))).members {
        assert_eq!((member.fast_mode, member.ultracode, member.permission_mode), (None, None, None));
    }
    let unknown = input(json!({ "members": [member("m1", "Zoé", json!({ "permissionMode": "bypassPermissions" }))] }));
    assert_eq!(shared::automation::teams::parse_team_input(&unknown).map(|_| ()), Err(shared::types::TeamError::Mode));
}
