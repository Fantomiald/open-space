use super::*;

/// wakes the agents waiting for one that finished, tells the lead, and waits for the user's go
#[test]
fn wakes_the_agents_waiting_for_one_that_finished() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        made.reply("s3", "Deployed api.app").await;
        assert_eq!(made.started_last(), "Léo");
        assert!(made.asked("Léo").prompt.contains("Deployed api.app"));
        assert!(made.was_sent("s1", "Malo"));
        made.turn("s2").await;
        assert_eq!(step_of(&run, "m4"), Ready);
        assert_eq!(made.started_times("Lina"), 0);
        assert!(made.teams.approve(&id_of(&run), "m4", "").await);
        assert_eq!(made.started_last(), "Lina");
        made.turn("s2").await;
        assert_eq!(made.started_times("Lina"), 1);
    });
}

/// marks an agent whose session died interrupted, tells the lead, and relaunches it in the same session
#[test]
fn marks_an_agent_whose_session_died_interrupted() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        made.teams.turn_ended("s3", TurnEnd::Exited).await;
        assert_eq!(step_of(&run, "m2"), Interrupted);
        assert_eq!(last_post(&run).kind, PostKind::Interrupted);
        assert!(made.was_sent("s1", "Malo"));
        assert!(made.teams.relaunch(&id_of(&run), "m2").await);
        assert_eq!(step_of(&run, "m2"), Started);
        assert_eq!(made.last_sent().0, "s3");
        assert!(!made.teams.relaunch(&id_of(&run), "m2").await, "only once stopped");
    });
}

/// starts an agent again in a new session when its own is gone
#[test]
fn starts_an_agent_again_in_a_new_session() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        made.teams.turn_ended("s3", TurnEnd::Exited).await;
        made.fake.states.borrow_mut().remove("s3");
        assert!(made.teams.relaunch(&id_of(&run), "m2").await);
        let member = now_of(&run, "m2");
        assert_eq!((member.step, member.session_id.as_deref()), (Started, Some("s4")));
        assert_eq!(made.started_last(), "Malo");
    });
}

/// keeps an agent at work when the usage limit pauses it, and goes on when it resumes
#[test]
fn keeps_an_agent_at_work_when_the_usage_limit_pauses_it() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        made.fake.paused.borrow_mut().insert("s3".to_owned());
        made.fake.said.borrow_mut().insert("s3".to_owned(), "You have hit your limit".to_owned());
        made.teams.turn_ended("s3", TurnEnd::Failed).await;
        assert_eq!(step_of(&run, "m2"), Started);
        made.fake.paused.borrow_mut().clear();
        made.reply("s3", "Deployed").await;
        assert_eq!(step_of(&run, "m2"), Done);
    });
}

/// lets the process of an agent done go, unless it owes an answer
#[test]
fn lets_the_process_of_an_agent_done_go() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        made.turn("s3").await;
        assert_eq!(*made.fake.released.borrow(), ["s3"]);
        made.teams.user_says(&id_of(&run), "@Malo one more thing", Attached::default()).await;
        made.turn("s2").await;
        assert_eq!(*made.fake.released.borrow(), ["s3", "s2"]);
        assert!(run.borrow().reply_due.iter().flatten().any(|each| each == "m2"));
    });
}

/// only counts an agent's turn, not the lead's
#[test]
fn only_counts_an_agents_turn() {
    local(async {
        let (made, _, _) = launched(json!({})).await;
        made.turn("s1").await;
        assert_eq!(made.names().len(), 3);
    });
}

/// runs a mission several times at once, closes one, refuses words to a closed group, and reopens it beside the others
#[test]
fn runs_a_mission_several_times_at_once() {
    local(async {
        let (made, team, run) = launched(json!({})).await;
        let twice = made.teams.launch(&team, "again", None, &[], false, None).await.expect("launched");
        assert_eq!(made.teams.end(&id_of(&run)), ["s1", "s2", "s3"]);
        for session in ["s1", "s2", "s3"] {
            made.state(session, SessionState::Closed);
        }
        assert_eq!(made.teams.say("s2", "still here", false).await.map(|_| ()), Err(crate::automation::teams::TeamGone::Ended));
        assert!(!made.teams.user_says(&id_of(&run), "hello", Attached::default()).await);
        assert_eq!(made.teams.reopen(&id_of(&run)).await, Ok(()));
        assert_eq!(run.borrow().ended, Some(false));
        assert_eq!(twice.borrow().ended, None);
        assert_eq!(steps(&run), [Interrupted, Interrupted, Waiting, Waiting]);
        assert!(made.teams.user_says(&id_of(&run), "hello", Attached::default()).await);
    });
}

/// runs on the mission and agents as they were at launch
#[test]
fn runs_on_the_mission_and_agents_as_they_were_at_launch() {
    local(async {
        let made = setup();
        let agent = |role: &str, prompt: &str| serde_json::from_value(json!({ "role": role, "prompt": prompt, "model": "", "effort": "", "skills": [] })).expect("an agent");
        made.fake.agents.borrow_mut().insert("designer".to_owned(), agent("Designer", "Old way."));
        let before = json!([
            member("m1", "Zoé", json!({})),
            member("m2", "Lulu", json!({ "agent": "designer", "after": ["m1"], "prompt": "Old part." })),
            member("m3", "Léo", json!({ "after": ["m1"] })),
            member("m4", "Tom", json!({ "after": ["m3"] })),
        ]);
        let (team, run) = launched_on(&made, json!({ "members": before })).await;
        made.fake.agents.borrow_mut().insert("designer".to_owned(), agent("Writer", "New way."));
        let after = json!([
            member("m1", "Zoé", json!({})),
            member("m2", "Lulu", json!({ "agent": "designer", "after": ["m1"], "prompt": "New part." })),
            member("m4", "Tom", json!({})),
            member("m5", "Eve", json!({})),
        ]);
        made.teams.save(Some(&team), &input(json!({ "members": after }))).await.expect("saved");
        let ids: Vec<String> = run.borrow().members.iter().map(|member| member.member_id.clone()).collect();
        assert_eq!(ids, ["m1", "m2", "m4"], "Léo, taken out before starting, is no longer awaited");
        made.turn("s2").await;
        let lulu = made.asked("Lulu");
        for each in ["Old way.", "Old part.", "Designer"] {
            assert!(lulu.prompt.contains(each), "{each}");
        }
        assert_eq!(made.started_times("Eve"), 0, "an agent added since is not part of this run");
    });
}

/// keeps an agent that ends its turn blocked from counting as done, lets the others go on, and frees its chain once it ends clear
#[test]
fn keeps_a_blocked_agent_from_counting_as_done() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        made.pending("s3", &["Pas d’accès à Jira sur ce compte"]);
        made.turn("s3").await;
        assert_eq!(step_of(&run, "m2"), Blocked);
        assert_eq!(now_of(&run, "m2").blocked, Some(vec!["Pas d’accès à Jira sur ce compte".to_owned()]));
        assert_eq!(last_post(&run).kind, PostKind::Blocked);
        assert_eq!(made.started_times("Léo"), 0);
        assert!(made.was_sent("s1", "Jira"));
        made.turn("s2").await;
        assert_eq!(step_of(&run, "m4"), Ready, "Lina does not wait for Malo");
        let posts = feed(&run).len();
        made.turn("s3").await;
        assert_eq!(feed(&run).len(), posts, "the same block is not said twice");
        made.pending("s3", &[]);
        made.turn("s3").await;
        assert_eq!(step_of(&run, "m2"), Done);
        assert_eq!(now_of(&run, "m2").blocked, None);
        assert_eq!(made.started_last(), "Léo");
    });
}

/// shows a blocked agent at work again once someone answers it, and blocked again without a second notice if nothing changed
#[test]
fn shows_a_blocked_agent_at_work_again_once_answered() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        made.pending("s3", &["Docker est planté"]);
        made.turn("s3").await;
        made.teams.user_says(&id_of(&run), "@Malo relance-le toi-même", Attached::default()).await;
        assert_eq!(step_of(&run, "m2"), Started);
        assert_eq!(status_of(&made, &run, 1).get("blockedBy"), None);
        let posts = feed(&run).len();
        made.turn("s3").await;
        assert_eq!(step_of(&run, "m2"), Blocked);
        assert_eq!(feed(&run).len(), posts);
    });
}

/// holds the go after a review while the work goes back and forth, and has the reviewer check the rework first
#[test]
fn holds_the_go_after_a_review_while_the_work_goes_back_and_forth() {
    local(async {
        let pia = member("m5", "Pia", json!({ "after": ["m3"], "wait": { "kind": "you" } }));
        let mut members = input(json!({}))["members"].clone();
        members.as_array_mut().expect("members").push(pia);
        let (made, _, run) = crew(members).await;
        made.reply("s3", "Fix codé.").await;
        assert_eq!(made.started_last(), "Léo");
        let review = format!("s{}", made.names().len());
        made.reply(&review, "Deux retours sécu.").await;
        assert_eq!(step_of(&run, "m5"), Ready);
        assert!(made.teams.send_back(&id_of(&run), "m2", "Corrige les deux retours.", Some("lead")).await.is_ok());
        assert_eq!(step_of(&run, "m5"), Waiting);
        made.reply("s3", "Corrigé. @Léo tu peux relire ?").await;
        assert_eq!(step_of(&run, "m3"), Started);
        assert_eq!(step_of(&run, "m5"), Waiting);
        assert_eq!(made.sent_to(&review).len(), 1, "one message for the reviewer, not two");
        made.reply(&review, "Tout tient.").await;
        assert_eq!(step_of(&run, "m5"), Ready);
    });
}

/// never counts a turn cut with Escape as done, nor starts its chain, and goes on once its next turn ends
#[test]
fn never_counts_a_cut_turn_as_done() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        let told = made.sent_count();
        made.teams.turn_ended("s3", TurnEnd::Interrupted).await;
        assert_eq!(step_of(&run, "m2"), Interrupted);
        assert_eq!(last_post(&run).kind, PostKind::Cut);
        assert_eq!(made.sent_count(), told, "the lead gets no turn to wake it again");
        assert_eq!(made.started_times("Léo"), 0);
        made.turn("s3").await;
        assert_eq!(step_of(&run, "m2"), Done);
        assert_eq!(made.started_last(), "Léo");
    });
}

/// marks an agent whose turn failed failed, and done once a later turn ends clear
#[test]
fn marks_an_agent_whose_turn_failed_failed() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        made.teams.turn_ended("s3", TurnEnd::Failed).await;
        assert_eq!(step_of(&run, "m2"), Failed);
        assert_eq!(made.started_times("Léo"), 0);
        made.turn("s3").await;
        assert_eq!(step_of(&run, "m2"), Done);
        assert_eq!(made.started_last(), "Léo");
    });
}

/// stops the pipeline on a KO and tells the user, holds the next ones after it goes on, until the agent ends OK
#[test]
fn stops_the_pipeline_on_a_ko() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        made.fake.said.borrow_mut().insert("s3".to_owned(), "Tests are red.".to_owned());
        assert_eq!(made.teams.verdict("s3", false, "tests red").await, Ok(()));
        made.turn("s3").await;
        assert!(halted(&run));
        let malo = now_of(&run, "m2");
        assert_eq!((malo.step, malo.verdict, malo.reason.as_deref()), (Done, Some(Verdict::Ko), Some("tests red")));
        let posts = feed(&run);
        assert_eq!(posts[posts.len() - 2..].iter().map(|post| post.kind.clone()).collect::<Vec<_>>(), [PostKind::Ko, PostKind::Halted]);
        assert_eq!(posts[posts.len() - 2].text.as_deref(), Some("tests red"));
        assert_eq!(*made.fake.kos.borrow(), [("Malo".to_owned(), "tests red".to_owned(), true)]);
        assert_eq!(made.started_times("Léo"), 0);
        assert!(made.teams.go_on(&id_of(&run)).await);
        assert!(made.sent_to("s1").iter().any(|text| text.contains("KO") && text.contains("tests red")), "the lead decides once it goes on");
        assert_eq!(made.started_times("Léo"), 0);
        assert_eq!(status_of(&made, &run, 2)["heldByKo"], json!(["Malo"]));
        assert!(made.teams.send_back(&id_of(&run), "m2", "fix the tests", Some("lead")).await.is_ok());
        assert_eq!(now_of(&run, "m2").verdict, None, "a send back clears the verdict");
        made.turn("s3").await;
        assert_eq!(made.started_last(), "Léo");
    });
}

/// holds the next ones on a KO for the lead to decide, or starts them anyway when set so
#[test]
fn holds_the_next_ones_on_a_ko_for_the_lead_or_goes_on() {
    local(async {
        let (made, _, run) = crew(json!([member("m2", "Malo", json!({ "onKo": "lead" })), member("m3", "Léo", json!({ "after": ["m2"] }))])).await;
        made.teams.verdict("s2", false, "QA KO").await.expect("said");
        made.turn("s2").await;
        assert!(!halted(&run));
        assert_eq!(made.fake.kos.borrow().iter().map(|(.., halted)| *halted).collect::<Vec<_>>(), [false]);
        assert!(made.sent_to("s1").iter().any(|text| text.contains("QA KO") && text.contains("start_pipeline_agent")));
        assert_eq!(made.started_times("Léo"), 0);
        assert!(made.teams.start_now(&id_of(&run), "m3").await, "the lead can start them anyway");
        assert_eq!(made.started_last(), "Léo");

        let (going, _, run) = crew(json!([member("m2", "Malo", json!({ "onKo": "continue" })), member("m3", "Léo", json!({ "after": ["m2"] }))])).await;
        going.teams.verdict("s2", false, "lint warnings").await.expect("said");
        going.turn("s2").await;
        assert_eq!(going.started_last(), "Léo");
        assert_eq!(feed(&run).into_iter().find(|post| post.kind == PostKind::Ko).and_then(|post| post.text).as_deref(), Some("lint warnings"));
    });
}

/// refuses a KO once the agent's part is done, which would route nothing
#[test]
fn refuses_a_ko_once_the_part_is_done() {
    local(async {
        let (made, _, run) = crew(json!([member("m2", "Malo", json!({})), member("m3", "Léo", json!({ "after": ["m2"] }))])).await;
        made.turn("s2").await;
        assert_eq!(made.started_last(), "Léo");
        assert_eq!(made.teams.verdict("s2", false, "found a bug").await, Err(crate::automation::teams::VerdictError::Done));
        assert_eq!(now_of(&run, "m2").verdict, None);
    });
}

/// counts an agent ending without a verdict OK, refuses one from the lead, and frees the chain once a KO turns OK
#[test]
fn counts_an_agent_ending_without_a_verdict_ok() {
    local(async {
        let members = json!([member("m2", "Malo", json!({ "onKo": "lead" })), member("m3", "Léo", json!({ "after": ["m2"] })), member("m5", "Iris", json!({ "after": ["m3"] }))]);
        let (made, _, _) = crew(members).await;
        assert_eq!(made.teams.verdict("s1", true, "fine").await, Err(crate::automation::teams::VerdictError::Lead));
        made.teams.verdict("s2", false, "build broken").await.expect("said");
        made.turn("s2").await;
        assert_eq!(made.started_times("Léo"), 0);
        made.teams.verdict("s2", true, "fixed").await.expect("said");
        assert_eq!(made.started_last(), "Léo");
        made.turn("s3").await;
        assert_eq!(made.started_last(), "Iris", "no verdict counts as OK");
    });
}

/// stops a run: cuts the turns under way, starts and unlocks nothing, tells no one, until it goes on
#[test]
fn stops_a_run_until_it_goes_on() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        let id = id_of(&run);
        assert!(made.teams.halt(&id));
        assert!(!made.teams.halt(&id));
        assert_eq!(*made.fake.cut.borrow(), ["s1", "s2", "s3"]);
        assert_eq!(last_post(&run).kind, PostKind::Halted);
        let told = made.sent_count();
        made.teams.turn_ended("s1", TurnEnd::Interrupted).await;
        made.teams.turn_ended("s3", TurnEnd::Interrupted).await;
        made.turn("s2").await;
        assert_eq!(step_of(&run, "m2"), Interrupted);
        assert_eq!(step_of(&run, "m1"), Done);
        assert_eq!(step_of(&run, "m4"), Waiting, "nothing unlocks while stopped");
        assert!(!kinds(&run).contains(&PostKind::Cut), "the cut turns are not told one by one");
        assert_eq!(made.sent_count(), told);
        assert!(!made.teams.approve(&id, "m4", "").await);
        assert!(!made.teams.start_now(&id, "m3").await);
        assert!(!made.teams.relaunch(&id, "m2").await);
        let said = made.teams.say("s3", "@Léo à toi", false).await.expect("in the team");
        assert!(said.to.is_empty() && said.halted && !said.paused);
        assert_eq!(made.sent_count(), told);
        assert!(made.teams.go_on(&id).await);
        assert!(!halted(&run));
        assert_eq!(step_of(&run, "m2"), Started);
        assert_eq!(step_of(&run, "m4"), Ready);
        assert!(made.was_sent("s3", "[Pipeline]"));
        assert!(made.was_sent("s1", "Julien"));
        assert!(!made.was_sent("s2", "reprends"), "one done is not told to go on");
        assert_eq!(made.started_times("Léo"), 0);
    });
}

/// refuses one not done, oneself, and past MAX_SEND_BACKS; starts a member again when its session is gone
#[test]
fn refuses_a_send_back_that_cannot_be() {
    use crate::automation::teams::SendBackError;
    local(async {
        let (made, _, run) = launched(json!({})).await;
        let id = id_of(&run);
        assert_eq!(made.teams.send_back(&id, "m2", "again", Some("m1")).await, Err(SendBackError::NotDone));
        made.reply("s3", "done").await;
        assert_eq!(made.teams.send_back(&id, "m2", "again", Some("m2")).await, Err(SendBackError::Own));
        made.fake.states.borrow_mut().remove("s3");
        let before = made.names().len();
        assert_eq!(made.teams.send_back(&id, "m2", "Rework the cache", None).await, Ok(()));
        assert_eq!(made.names().len(), before + 1);
        assert!(made.asked("Malo").prompt.contains("Rework the cache"));
        for round in 1..10 {
            made.turn(&now_of(&run, "m2").session_id.expect("a session")).await;
            assert_eq!(made.teams.send_back(&id, "m2", &format!("round {round}"), None).await, Ok(()));
        }
        made.turn(&now_of(&run, "m2").session_id.expect("a session")).await;
        assert_eq!(made.teams.send_back(&id, "m2", "once more", None).await, Err(SendBackError::TooMany));
    });
}

/// sends a done member back with a note, apart from the room's cap, and gives the work back to the sender once done
#[test]
fn sends_a_done_member_back_and_gives_the_work_back() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        made.reply("s3", "API deployed").await;
        assert_eq!(made.started_last(), "Léo");
        assert!(made.teams.send_back(&id_of(&run), "m2", "The login route returns 500", Some("m3")).await.is_ok());
        let malo = now_of(&run, "m2");
        assert_eq!((malo.step, malo.sent_back.map(|times| times.0), malo.return_to.as_deref()), (Started, Some(1.0), Some("m3")));
        let (to, text) = made.last_sent();
        assert_eq!(to, "s3");
        assert!(text.find("Léo").expect("who") < text.find("The login route returns 500").expect("why"));
        made.reply("s4", "Found a 500 on login").await;
        made.reply("s3", "Fixed the login route").await;
        assert_eq!(step_of(&run, "m3"), Started, "Léo takes the work back, in its own session");
        let (to, text) = made.last_sent();
        assert_eq!(to, "s4");
        assert!(text.contains("Fixed the login route"));
        let posts = feed(&run);
        assert!(posts.iter().any(|post| post.kind == PostKind::SentBack && post.from.as_deref() == Some("m3") && post.text.as_deref() == Some("The login route returns 500")));
        assert!(posts.iter().any(|post| post.kind == PostKind::Returned && post.from.as_deref() == Some("m2")));
        assert_eq!(run.borrow().chatter.map_or(0.0, |count| count.0), 0.0, "not counted in the room's messages");
    });
}

/// keeps the words of a go and gives them to the member; a no keeps it waiting and tells the lead
#[test]
fn keeps_the_words_of_a_go() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        made.reply("s2", "Mockups ready").await;
        assert_eq!(step_of(&run, "m4"), Ready);
        assert!(made.teams.decline(&id_of(&run), "m4", "not before the review"));
        assert_eq!(step_of(&run, "m4"), Ready);
        let (to, text) = made.last_sent();
        assert_eq!(to, "s1");
        for part in ["Julien", "Lina", "not before the review"] {
            assert!(text.contains(part), "{part}");
        }
        assert!(made.teams.approve(&id_of(&run), "m4", "ok, ship the mockups only").await);
        assert_eq!(made.started_last(), "Lina");
        assert!(made.asked("Lina").prompt.contains("ok, ship the mockups only"));
        assert!(feed(&run).iter().any(|post| post.kind == PostKind::Go && post.text.as_deref() == Some("ok, ship the mockups only")));
    });
}

/// sends a KO back along its KO output, then lets the work go on once it passes
#[test]
fn sends_a_ko_back_along_its_ko_output() {
    local(async {
        let members = json!([member("m1", "Dev", json!({ "afterKo": ["m2"] })), member("m2", "QA", json!({ "after": ["m1"] })), member("m3", "Ship", json!({ "after": ["m2"] }))]);
        let (made, _, run) = crew(members).await;
        made.turn("s2").await;
        assert_eq!(made.started_last(), "QA");
        made.teams.verdict("s3", false, "bouton cassé").await.expect("said");
        made.turn("s3").await;
        assert!(!halted(&run));
        assert_eq!(step_of(&run, "m1"), Started);
        assert!(made.was_sent("s2", "bouton cassé"));
        made.turn("s2").await;
        assert_eq!(step_of(&run, "m2"), Started);
        made.teams.verdict("s3", true, "").await.expect("said");
        made.turn("s3").await;
        assert_eq!(made.started_last(), "Ship");
    });
}

/// falls back to the KO policy when the agent on the KO output cannot take it back
#[test]
fn falls_back_to_the_ko_policy() {
    local(async {
        let (made, _, run) = crew(json!([member("m1", "Dev", json!({ "afterKo": ["m2"] })), member("m2", "QA", json!({ "after": ["m1"] }))])).await;
        made.turn("s2").await;
        run.borrow_mut().members[0].sent_back = Some(shared::types::Num(10.0));
        made.teams.verdict("s3", false, "toujours cassé").await.expect("said");
        made.turn("s3").await;
        assert!(halted(&run));
    });
}

/// sends a KO that tags the agent taking it back only once, with its whole words
#[test]
fn sends_a_ko_that_tags_the_taker_only_once() {
    local(async {
        let (made, _, _) = crew(json!([member("m1", "Dev", json!({ "afterKo": ["m2"] })), member("m2", "QA", json!({ "after": ["m1"] }))])).await;
        made.turn("s2").await;
        let from = made.sent_count();
        made.teams.verdict("s3", false, "jobs 500").await.expect("said");
        made.reply("s3", "@Dev the job page breaks on a draft without skills, line 87").await;
        let to_dev: Vec<String> = made.sent_from(from).into_iter().filter(|(to, _)| to == "s2").map(|(_, text)| text).collect();
        assert_eq!(to_dev.len(), 1);
        assert!(to_dev[0].contains("without skills, line 87"));
        assert!(!to_dev[0].contains("@Dev"));
    });
}

/// runs a script that failed at once again only when the agent it sent the work back to has redone it
#[test]
fn does_not_answer_a_send_back_made_while_the_next_ones_start() {
    local(async {
        let made = setup();
        let gates: Rc<RefCell<Vec<oneshot::Sender<()>>>> = Rc::default();
        slow(&made, &gates);
        let members = json!([
            member("m1", "Dev", json!({ "afterKo": ["m2"] })),
            member("m2", "Tests", json!({ "after": ["m1"], "script": { "command": "npm test", "minutes": 10, "keys": [] } })),
            member("m3", "Slow", json!({ "after": ["m1"] })),
        ]);
        let (_, run) = launched_on(&made, json!({ "members": members })).await;
        let teams = made.teams.clone();
        let ending = spawn_local(async move { teams.turn_ended("s2", TurnEnd::Done).await });
        settle().await;
        // the script fails while the other agent is still starting
        made.end_script(0, script_result(Some(1), "", false)).await;
        assert_eq!(step_of(&run, "m1"), Started);
        open(&gates).await;
        ending.await.expect("ended");
        assert_eq!(made.fake.scripts.borrow().len(), 1, "Dev has redone nothing yet");
        assert_eq!(now_of(&run, "m1").return_to.as_deref(), Some("m2"));
        assert!(!kinds(&run).contains(&PostKind::Returned));
        made.turn("s2").await;
        assert_eq!(made.fake.scripts.borrow().len(), 2);
    });
}

/// keeps the review behind a script that fails before the redone work is given back
#[test]
fn keeps_the_review_behind_a_script_that_fails_before_the_work_is_given_back() {
    local(async {
        let made = setup();
        let gates: Rc<RefCell<Vec<oneshot::Sender<()>>>> = Rc::default();
        slow(&made, &gates);
        let members = json!([
            member("m1", "Dev", json!({ "afterKo": ["m2", "m3"] })),
            member("m2", "Tests", json!({ "after": ["m1"], "script": { "command": "npm test", "minutes": 10, "keys": [] } })),
            member("m3", "Review", json!({ "after": ["m2"] })),
            member("m4", "Slow", json!({ "after": ["m1"], "wait": { "kind": "you" } })),
        ]);
        let (_, run) = launched_on(&made, json!({ "members": members })).await;
        made.turn("s2").await;
        made.end_script(0, script_result(Some(0), "", false)).await;
        made.teams.verdict("s3", false, "a bug").await.expect("said");
        made.turn("s3").await;
        // its go is given, so that the end of Dev's next turn starts it, and waits for it
        run.borrow_mut().members[3].approved = Some(true);
        let teams = made.teams.clone();
        let ending = spawn_local(async move { teams.turn_ended("s2", TurnEnd::Done).await });
        settle().await;
        made.end_script(1, script_result(Some(1), "", false)).await;
        open(&gates).await;
        ending.await.expect("ended");
        assert_eq!(made.fake.scripts.borrow().len(), 2);
        assert_eq!(now_of(&run, "m3").takes_back, Some(vec!["m1".to_owned()]));
        let before = made.sent_to("s3").len();
        made.reply("s2", "Fixed both.").await;
        made.end_script(2, script_result(Some(0), "", false)).await;
        assert_eq!(step_of(&run, "m3"), Started);
        assert!(made.sent_to("s3")[before..].iter().any(|text| text.contains("Fixed both.")));
    });
}

/// gives no work back into a run stopped while the next agents were starting, until it goes on
#[test]
fn gives_no_work_back_into_a_stopped_run() {
    local(async {
        let made = setup();
        let gates: Rc<RefCell<Vec<oneshot::Sender<()>>>> = Rc::default();
        slow(&made, &gates);
        let members = json!([
            member("m1", "Dev", json!({})),
            member("m2", "Review", json!({ "after": ["m1"] })),
            member("m3", "Slow", json!({ "after": ["m1"], "wait": { "kind": "you" } })),
        ]);
        let (_, run) = launched_on(&made, json!({ "members": members })).await;
        made.turn("s2").await;
        made.teams.send_back(&id_of(&run), "m1", "one more thing", Some("m2")).await.expect("sent back");
        made.turn("s3").await;
        run.borrow_mut().members[2].approved = Some(true);
        let teams = made.teams.clone();
        let ending = spawn_local(async move { teams.turn_ended("s2", TurnEnd::Done).await });
        settle().await;
        made.teams.halt(&id_of(&run));
        let before = made.sent_to("s3").len();
        open(&gates).await;
        ending.await.expect("ended");
        assert_eq!(made.sent_to("s3").len(), before, "nothing goes to a stopped run");
        assert_eq!(step_of(&run, "m2"), Done);
        assert_eq!(now_of(&run, "m2").takes_back, Some(vec!["m1".to_owned()]));
        made.teams.go_on(&id_of(&run)).await;
        assert_eq!(step_of(&run, "m2"), Started);
        assert_eq!(made.sent_to("s3").len(), before + 1);
    });
}

/// keeps the review's due when a check beside it fails while another agent is still starting
#[test]
fn keeps_the_reviews_due_when_a_check_beside_it_fails_meanwhile() {
    for window in [false, true] {
        local(async move {
            let made = setup();
            let gates: Rc<RefCell<Vec<oneshot::Sender<()>>>> = Rc::default();
            if window {
                slow(&made, &gates);
            }
            let members = json!([
                member("m1", "Dev", json!({ "afterKo": ["m2", "m3"] })),
                member("m2", "Review", json!({ "after": ["m1"] })),
                member("m3", "Check", json!({ "after": ["m1"], "script": { "command": "npm test", "minutes": 10, "keys": [] } })),
                member("m4", "Slow", json!({ "after": ["m1"], "wait": { "kind": "you" } })),
            ]);
            let (_, run) = launched_on(&made, json!({ "members": members })).await;
            made.turn("s2").await;
            made.end_script(0, script_result(Some(0), "", false)).await;
            // the review says KO: Dev is sent back and owes it the redone work
            made.teams.verdict("s3", false, "a bug").await.expect("said");
            made.turn("s3").await;
            run.borrow_mut().members[3].approved = Some(true);
            let teams = made.teams.clone();
            let ending = spawn_local(async move { teams.turn_ended("s2", TurnEnd::Done).await });
            settle().await;
            made.end_script(1, script_result(Some(1), "", false)).await;
            open(&gates).await;
            ending.await.expect("ended");
            let due = made.sent_to("s3").len();
            made.reply("s2", "Fixed both.").await;
            made.end_script(2, script_result(Some(0), "", false)).await;
            assert_eq!(step_of(&run, "m2"), Started, "the review looks at the redone work (window: {window})");
            assert!(!made.sent_to("s3").is_empty());
            // once, not once from each way it is owed
            assert_eq!(made.sent_to("s3").len(), if window { due + 1 } else { due });
            assert_eq!(now_of(&run, "m2").takes_back, None);
        });
    }
}

/// A new session for this agent starts only once the test opens its gate.
fn gated(made: &Made, name: &'static str, gates: &Rc<RefCell<Vec<oneshot::Sender<()>>>>) {
    let gates = gates.clone();
    made.fake.starter.replace(Some(Rc::new(move |asked: &StartAsked, _| {
        if asked.name != name {
            return None;
        }
        let (open, gate) = oneshot::channel::<()>();
        gates.borrow_mut().push(open);
        Some(
            async move {
                let _ = gate.await;
                Ok(format!("again-{name}"))
            }
            .boxed_local(),
        )
    })));
}

/// Back, Front and Side, then a Review whose KO sends the three back.
async fn three_sent_back(made: &Made) -> Run {
    let members = json!([
        member("m1", "Back", json!({ "afterKo": ["m4"] })),
        member("m2", "Front", json!({ "afterKo": ["m4"] })),
        member("m3", "Side", json!({ "afterKo": ["m4"] })),
        member("m4", "Review", json!({ "after": ["m1", "m2", "m3"] })),
    ]);
    let (_, run) = launched_on(made, json!({ "members": members })).await;
    for session in ["s2", "s3", "s4"] {
        made.turn(session).await;
    }
    run
}

/// gives a sent back agent its note once the run goes on, when it was stopped before the note left
#[test]
fn keeps_the_note_of_a_send_back_a_stop_cut_short() {
    for restarted in [false, true] {
        local(async move {
            let made = setup();
            let gates: Rc<RefCell<Vec<oneshot::Sender<()>>>> = Rc::default();
            let run = three_sent_back(&made).await;
            // Back's session is gone: sending it back starts a new one, which takes a while
            made.fake.states.borrow_mut().remove("s2");
            gated(&made, "Back", &gates);
            made.teams.verdict("s5", false, "a bug").await.expect("said");
            let teams = made.teams.clone();
            let ending = spawn_local(async move { teams.turn_ended("s5", TurnEnd::Done).await });
            settle().await;
            assert_eq!(gates.borrow().len(), 1, "Back is starting");
            made.teams.halt(&id_of(&run));
            let before = made.sent_count();
            open(&gates).await;
            ending.await.expect("ended");
            assert_eq!(made.sent_count(), before, "nothing goes to a stopped run");
            assert_eq!([step_of(&run, "m2"), step_of(&run, "m3")], [Interrupted, Interrupted]);
            if restarted {
                let again = setup_on(&made.file);
                *again.fake.states.borrow_mut() = made.fake.states.borrow().clone();
                again.teams.load();
                assert!(again.teams.go_on(&id_of(&run)).await);
                assert!(again.was_sent("s3", "a bug") && again.was_sent("s4", "a bug"));
            } else {
                assert!(made.teams.go_on(&id_of(&run)).await);
                for (session, id) in [("s3", "m2"), ("s4", "m3")] {
                    assert!(made.sent_to(session).iter().any(|text| text.contains("Review") && text.contains("a bug")), "{id} gets its note");
                    assert_eq!((step_of(&run, id), now_of(&run, id).return_to), (Started, Some("m4".to_owned())));
                }
                assert_eq!(run.borrow().cut, None);
            }
        });
    }
}

/// stops giving notes when the run is stopped again while it goes on
#[test]
fn stops_going_on_when_stopped_again_meanwhile() {
    local(async {
        let made = setup();
        let gates: Rc<RefCell<Vec<oneshot::Sender<()>>>> = Rc::default();
        let run = three_sent_back(&made).await;
        made.fake.states.borrow_mut().remove("s2");
        gated(&made, "Back", &gates);
        made.teams.verdict("s5", false, "a bug").await.expect("said");
        let teams = made.teams.clone();
        let ending = spawn_local(async move { teams.turn_ended("s5", TurnEnd::Done).await });
        settle().await;
        made.teams.halt(&id_of(&run));
        open(&gates).await;
        ending.await.expect("ended");
        // Front's session is gone too: going on starts a new one, and the user stops the run again meanwhile
        made.fake.states.borrow_mut().remove("s3");
        gated(&made, "Front", &gates);
        let (teams, id) = (made.teams.clone(), id_of(&run));
        let going = spawn_local(async move { teams.go_on(&id).await });
        settle().await;
        assert_eq!(gates.borrow().len(), 1, "Front is starting");
        made.teams.halt(&id_of(&run));
        let before = made.sent_count();
        open(&gates).await;
        going.await.expect("went on");
        assert_eq!(made.sent_count(), before, "nothing goes to a stopped run");
        assert_eq!(step_of(&run, "m3"), Interrupted);
        assert!(made.teams.go_on(&id_of(&run)).await);
        assert!(made.was_sent("s4", "a bug"), "Side gets its note in the end");
    });
}

/// gives no other redone work back once the run is stopped while a first one is taken back
#[test]
fn takes_nothing_back_into_a_stopped_run() {
    local(async {
        let made = setup();
        let gates: Rc<RefCell<Vec<oneshot::Sender<()>>>> = Rc::default();
        let members = json!([member("m1", "Dev", json!({})), member("m2", "Review", json!({ "after": ["m1"] })), member("m3", "Audit", json!({ "after": ["m1"] })),]);
        let (_, run) = launched_on(&made, json!({ "members": members })).await;
        for session in ["s2", "s3", "s4"] {
            made.turn(session).await;
        }
        for reviewer in [1, 2] {
            run.borrow_mut().members[reviewer].takes_back = Some(vec!["m1".to_owned()]);
        }
        made.fake.states.borrow_mut().remove("s3");
        gated(&made, "Review", &gates);
        made.teams.halt(&id_of(&run));
        let (teams, id) = (made.teams.clone(), id_of(&run));
        let going = spawn_local(async move { teams.go_on(&id).await });
        settle().await;
        assert_eq!(gates.borrow().len(), 1, "Review is starting");
        made.teams.halt(&id_of(&run));
        let before = made.sent_to("s4").len();
        open(&gates).await;
        going.await.expect("went on");
        assert_eq!(made.sent_to("s4").len(), before, "nothing goes to a stopped run");
        assert_eq!(now_of(&run, "m3").takes_back, Some(vec!["m1".to_owned()]));
        made.teams.go_on(&id_of(&run)).await;
        assert_eq!(made.sent_to("s4").len(), before + 1);
        assert_eq!(now_of(&run, "m3").takes_back, None);
    });
}

/// The session of the agent "Slow" starts only once the test opens its gate.
fn slow(made: &Made, gates: &Rc<RefCell<Vec<oneshot::Sender<()>>>>) {
    let gates = gates.clone();
    made.fake.starter.replace(Some(Rc::new(move |asked: &StartAsked, _| {
        if asked.name != "Slow" {
            return None;
        }
        let (open, gate) = oneshot::channel::<()>();
        gates.borrow_mut().push(open);
        Some(
            async move {
                let _ = gate.await;
                Ok("slow".to_owned())
            }
            .boxed_local(),
        )
    })));
}

async fn open(gates: &Rc<RefCell<Vec<oneshot::Sender<()>>>>) {
    for gate in gates.borrow_mut().drain(..) {
        let _ = gate.send(());
    }
    settle().await;
}
