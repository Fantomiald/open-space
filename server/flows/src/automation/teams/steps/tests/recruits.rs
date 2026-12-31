//! The agents a member adds to its run once it has split the work, the one that judges them, and the user who goes on
//! without one.

use shared::automation::teams::{MAX_MEMBERS, MAX_RECRUIT_KOS};
use shared::types::{PermissionMode, TeamError, TeamMember};

use super::*;
use crate::automation::teams::{Lot, SendBackError, VerdictError};

fn scout(more: Value) -> Value {
    let own = json!({ "recruit": { "max": 4, "models": ["sonnet", "opus"], "agent": "dev" } });
    member("m1", "Scout", with(own, more))
}

fn review(more: Value) -> Value {
    member("m2", "Review", with(json!({ "after": ["m1"] }), more))
}

fn lot(name: &str, folder: &str) -> Lot {
    Lot { name: name.to_owned(), task: format!("Fix {name}."), folders: vec![folder.to_owned()], model: "sonnet".to_owned() }
}

fn four() -> Vec<Lot> {
    vec![lot("Sign in", "auth"), lot("API", "api"), lot("Packages", "package.json"), lot("CORS", "server/config")]
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|&name| name.to_owned()).collect()
}

async fn at_work(members: Value) -> (Made, String, Run) {
    let made = setup();
    let dev = json!({ "name": "Developer", "role": "Developer", "prompt": "You read before you write.", "model": "", "effort": "high", "skills": ["review"] });
    made.fake.agents.borrow_mut().insert("dev".to_owned(), serde_json::from_value(dev).expect("an agent"));
    let (team, run) = launched_on(&made, json!({ "members": members })).await;
    (made, team, run)
}

/// Scout has recruited four, and is done.
async fn recruited(members: Value) -> (Made, String, Run) {
    let (made, team, run) = at_work(members).await;
    made.teams.recruit("s2", &four(), None).expect("recruited");
    made.reply("s2", "Four lots.").await;
    (made, team, run)
}

fn id_named(run: &Run, name: &str) -> String {
    own_of(run, name).id
}

fn own_of(run: &Run, name: &str) -> TeamMember {
    let run = run.borrow();
    run.crew.iter().flat_map(|crew| &crew.members).find(|member| member.name == name).cloned().unwrap_or_else(|| panic!("nobody is called {name}"))
}

fn live(run: &Run, name: &str) -> TeamRunMember {
    now_of(run, &id_named(run, name))
}

fn session_of(run: &Run, name: &str) -> String {
    live(run, name).session_id.expect("a session")
}

async fn all_done(made: &Made, run: &Run, who: &[&str]) {
    for name in who {
        made.reply(&session_of(run, name), &format!("{name} fixed.")).await;
    }
}

async fn ko(made: &Made, run: &Run, reason: &str, who: &[&str]) {
    let judge = session_of(run, "Review");
    made.teams.verdict_on(&judge, false, reason, &names(who)).await.expect("said");
    made.reply(&judge, "Not yet.").await;
}

/// starts the recruits once the one that split the work is done, and what follows once all of them are
#[test]
fn starts_the_recruits_and_what_follows_once_all_are_done() {
    local(async {
        let (made, team, run) = at_work(json!([scout(json!({})), review(json!({}))])).await;
        assert!(made.asked("Scout").prompt.contains("pipeline_recruit") && made.asked("Scout").prompt.contains("Developer"));
        assert_eq!(made.teams.recruit("s2", &four(), None).expect("recruited"), ["Sign in", "API", "Packages", "CORS"]);
        assert_eq!(made.started_times("API"), 0, "its part is not done yet");
        let post = last_post(&run);
        assert_eq!((post.kind, post.from.as_deref(), post.text.as_deref(), post.members.map(|ids| ids.len())), (PostKind::Recruited, Some("m1"), Some("Developer"), Some(4)));
        assert!(made.was_sent("s1", "Sign in, API, Packages, CORS"), "the lead knows the new agents");
        made.reply("s2", "Four lots.").await;
        assert_eq!(made.names()[2..], ["Sign in", "API", "Packages", "CORS"]);
        assert!(made.asked("API").prompt.contains("Fix API.") && made.asked("API").prompt.contains("You read before you write."));
        all_done(&made, &run, &["CORS", "Sign in", "API"]).await;
        assert_eq!(made.started_times("Review"), 0, "one is still at work");
        all_done(&made, &run, &["Packages"]).await;
        let prompt = made.asked("Review").prompt;
        for part in ["Four lots.", "Sign in fixed.", "API fixed.", "Packages fixed.", "CORS fixed."] {
            assert!(prompt.contains(part), "{part}");
        }
        assert_eq!(made.teams.get(&team).expect("saved").input.members.len(), 2, "the saved pipeline is unchanged");
        let status = made.teams.status(&id_of(&run)).expect("a status");
        assert_eq!(status["agents"][1]["recruitedBy"], "Scout");
        assert_eq!(made.teams.names_of(&id_of(&run)).len(), 7, "each can be written to by its name");
    });
}

/// starts each one on the model its own lot asks for
#[test]
fn starts_each_on_the_model_of_its_lot() {
    local(async {
        let (made, ..) = at_work(json!([scout(json!({})), review(json!({}))])).await;
        let lots = [lot("Packages", "package.json"), Lot { model: "opus".to_owned(), ..lot("API", "api") }];
        made.teams.recruit("s2", &lots, None).expect("recruited");
        made.reply("s2", "Two lots.").await;
        assert_eq!((made.asked("Packages").model.as_str(), made.asked("API").model.as_str()), ("sonnet", "opus"));
    });
}

/// goes straight to what follows when nobody was recruited
#[test]
fn may_recruit_nobody() {
    local(async {
        let (made, ..) = at_work(json!([scout(json!({})), review(json!({}))])).await;
        made.reply("s2", "One small fix, done.").await;
        assert_eq!(made.started_last(), "Review");
    });
}

/// waits for all of them with no reviewer, and even where the first of several is enough
#[test]
fn what_follows_waits_for_all_of_them_whatever_it_is() {
    local(async {
        let other = member("m3", "Other", json!({}));
        let ship = member("m4", "Ship", json!({ "after": ["m1", "m3"], "afterAny": true }));
        let check = member("m5", "Check", json!({ "after": ["m1"], "script": { "command": "npm test", "minutes": 5, "keys": [] } }));
        let (made, _, run) = recruited(json!([scout(json!({})), other, ship, check])).await;
        all_done(&made, &run, &["Sign in", "API", "Packages"]).await;
        assert_eq!((step_of(&run, "m4"), step_of(&run, "m5")), (Waiting, Waiting));
        all_done(&made, &run, &["CORS"]).await;
        assert_eq!((step_of(&run, "m4"), step_of(&run, "m5")), (Started, Started));
    });
}

/// refuses a second call, whatever it asks, a run again of the inviter included: it reuses those it has
#[test]
fn recruits_once_per_run() {
    local(async {
        let (made, _, run) = at_work(json!([scout(json!({})), review(json!({}))])).await;
        made.teams.recruit("s2", &four(), None).expect("recruited");
        let again = made.teams.recruit("s2", &four(), None).expect_err("refused");
        assert!(again.contains("Sign in, API, Packages, CORS"), "{again}");
        assert_eq!(run.borrow().members.len(), 6);
        made.reply("s2", "Four lots.").await;
        assert!(made.teams.recruit("s2", &four(), None).is_err(), "done");
        all_done(&made, &run, &["Sign in", "API", "Packages", "CORS"]).await;
        let judge = session_of(&run, "Review");
        made.reply(&judge, "All good.").await;
        assert!(made.teams.send_back(&id_of(&run), "m1", "Look again.", None).await.is_ok());
        assert!(made.teams.recruit("s2", &[lot("More", "more")], None).is_err());
        assert!(made.teams.send_back(&id_of(&run), &id_named(&run, "API"), "One more route.", Some("m1")).await.is_ok());
        let told = made.sent_to(&judge).len();
        made.reply("s2", "API has one more to do.").await;
        assert_eq!(made.sent_to(&judge).len(), told, "its recruit is still at work");
        assert_eq!(live(&run, "CORS").step, Done, "the others are left alone");
        made.reply(&session_of(&run, "API"), "Route fixed.").await;
        assert_eq!(made.sent_to(&judge).len(), told, "Scout looks at it first");
        made.reply("s2", "Now it is all there.").await;
        assert_eq!(made.sent_to(&judge).len(), told + 1);
        assert_eq!(run.borrow().members.len(), 6);
    });
}

/// refuses one not allowed to, a recruit, the lead, one whose part is done, a closed or a stopped run
#[test]
fn refuses_who_may_not_recruit() {
    local(async {
        let (made, _, run) = recruited(json!([scout(json!({})), review(json!({})), member("m3", "Solo", json!({}))])).await;
        let refused = |session: &str| made.teams.recruit(session, &[lot("X", "x")], None).expect_err("refused");
        assert_eq!(refused("s1"), refused("s3"), "the lead, as one without the option");
        assert_eq!(refused(&session_of(&run, "API")), refused("s3"), "a recruit recruits nobody");
        assert_eq!(own_of(&run, "API").recruit, None);
        assert_ne!(refused("nobody"), refused("s3"));
        let (made, _, run) = at_work(json!([scout(json!({}))])).await;
        assert!(made.teams.halt(&id_of(&run)));
        assert!(made.teams.recruit("s2", &four(), None).is_err());
        made.teams.end(&id_of(&run));
        assert!(made.teams.recruit("s2", &four(), None).is_err());
        assert_eq!(run.borrow().members.len(), 1);
    });
}

/// adds nobody once what follows has started: it would not wait for them
#[test]
fn refuses_once_what_follows_has_started() {
    local(async {
        let (made, _, run) = at_work(json!([scout(json!({})), review(json!({}))])).await;
        made.reply("s2", "Nothing to split.").await;
        made.reply("s3", "Look again.").await;
        assert!(made.teams.send_back(&id_of(&run), "m1", "Look again.", None).await.is_ok());
        assert!(made.teams.recruit("s2", &four(), None).is_err());
        assert_eq!(run.borrow().members.len(), 2);
    });
}

/// refuses too many lots, a model not allowed, a shared folder, one outside the project: nothing is added then
#[test]
fn refuses_lots_that_do_not_fit() {
    local(async {
        let (made, _, run) = at_work(json!([scout(json!({ "recruit": { "max": 2, "models": ["sonnet", "opus"] } })), review(json!({}))])).await;
        let with_folders = |name: &str, folders: &[&str]| Lot { folders: names(folders), ..lot(name, "") };
        let bad: Vec<Vec<Lot>> = vec![
            vec![],
            vec![lot("A", "a"), lot("B", "b"), lot("C", "c")],
            vec![Lot { model: "haiku".to_owned(), ..lot("A", "a") }],
            vec![Lot { model: String::new(), ..lot("A", "a") }],
            vec![Lot { task: " ".to_owned(), ..lot("A", "a") }],
            vec![lot(" ", "a")],
            vec![Lot { task: "word ".repeat(2000), ..lot("A", "a") }],
            vec![with_folders("A", &[])],
            vec![lot("A", "../other")],
            vec![lot("A", "/etc")],
            vec![lot("A", "src/*.ts")],
            vec![lot("A", "src"), lot("B", "./src/")],
            vec![lot("A", "src"), lot("B", "src/api/users")],
            vec![with_folders("A", &["web", "Src/Api"]), with_folders("B", &["docs", "src/api"])],
            vec![lot("A", "."), lot("B", "b")],
        ];
        for lots in bad {
            assert!(made.teams.recruit("s2", &lots, None).is_err(), "{lots:?}");
        }
        assert_eq!((run.borrow().members.len(), kinds(&run).contains(&PostKind::Recruited)), (2, false));
        let lots = [with_folders("A", &["src/web", "/work/app/docs"]), Lot { model: "Opus".to_owned(), ..lot("B", "src/webapp") }];
        assert!(made.teams.recruit("s2", &lots, None).is_ok(), "a name that starts like another is another folder");
        assert_eq!(own_of(&run, "B").model, "opus");
    });
}

/// takes the only model there is without a word of it, and none where none is offered
#[test]
fn takes_the_only_model_there_is() {
    local(async {
        for (models, asked, given) in [(json!(["opus"]), "", Some("opus")), (json!([]), "", Some("")), (json!([]), "opus", None)] {
            let (made, _, run) = at_work(json!([scout(json!({ "recruit": { "models": models } }))])).await;
            let done = made.teams.recruit("s2", &[Lot { model: asked.to_owned(), ..lot("A", "a") }], None);
            assert_eq!(done.is_ok(), given.is_some());
            if let Some(given) = given {
                assert_eq!(own_of(&run, "A").model, given);
            }
        }
    });
}

/// numbers a name already taken and keeps it within 40 characters, with ids of their own
#[test]
fn names_each_one_apart() {
    local(async {
        let (made, _, run) = at_work(json!([scout(json!({})), review(json!({}))])).await;
        let long = "a very long name for a lot, longer than the room there is";
        let given = made.teams.recruit("s2", &[lot("Review", "a"), lot("review", "b"), lot(long, "c"), lot(long, "d")], None).expect("recruited");
        assert_eq!(given[..2], ["Review 2", "review 3"]);
        assert!(given.iter().all(|name| name.chars().count() <= 40) && given[3].ends_with(" 2"), "{given:?}");
        let ids: Vec<String> = run.borrow().members.iter().map(|member| member.member_id.clone()).collect();
        assert!(ids[1..5].iter().all(|id| shared::automation::teams::is_member_id(id) && id.starts_with('r') && id.len() == 13), "{ids:?}");
        assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), 6);
    });
}

/// gives them the folder, the account, the mode and the rules of the one that adds them, and no script
#[test]
fn gives_them_no_more_than_the_one_that_adds_them() {
    local(async {
        let own = json!({ "cwd": "/work/app/web", "account": "main", "permissionMode": "acceptEdits", "allowedTools": ["Bash(npm test)"], "role": "reader", "restrict": { "tools": ["Workflow"] }, "provider": "codex",
            "limit": { "minutes": 30 }, "ultracode": true, "command": "review", "wait": { "kind": "delay", "minutes": 1 } });
        let (made, _, run) = at_work(json!([scout(own)])).await;
        run.borrow_mut().members[0].step = Started;
        run.borrow_mut().members[0].session_id = Some("s9".to_owned());
        made.teams.recruit("s9", &[lot("A", "a")], None).expect("recruited");
        let (scout, one) = (own_of(&run, "Scout"), own_of(&run, "A"));
        assert_eq!((&one.cwd, &one.account, &one.permission_mode, &one.allowed_tools), (&scout.cwd, &scout.account, &scout.permission_mode, &scout.allowed_tools));
        assert_eq!((&one.role, &one.restrict, &one.provider, &one.limit), (&scout.role, &scout.restrict, &scout.provider, &scout.limit));
        assert_eq!((one.agent.as_deref(), one.script, one.wait, one.ultracode, one.command.as_str()), (Some("dev"), None, None, None, ""));
        let (made, _, run) = at_work(json!([scout_in("auto")])).await;
        made.teams.recruit("s2", &[lot("A", "a")], Some(&PermissionMode::Plan)).expect("recruited");
        assert_eq!(own_of(&run, "A").permission_mode, Some(PermissionMode::Plan), "the user lowered its session meanwhile");
        let (made, _, run) = at_work(json!([scout_in("plan")])).await;
        made.teams.recruit("s2", &[lot("A", "a")], Some(&PermissionMode::Auto)).expect("recruited");
        assert_eq!(own_of(&run, "A").permission_mode, Some(PermissionMode::Plan));
    });
}

fn scout_in(mode: &str) -> Value {
    scout(json!({ "permissionMode": mode }))
}

/// counts the places of those who may come when the pipeline is saved
#[test]
fn keeps_their_places_when_the_pipeline_is_saved() {
    local(async {
        let made = setup();
        let with_others = |others: usize| {
            let mut members = vec![scout(json!({ "recruit": { "max": 8 } }))];
            members.extend((0..others).map(|at| member(&format!("o{at}"), &format!("Other {at}"), json!({}))));
            input(json!({ "members": members }))
        };
        assert!(made.teams.save(None, &with_others(MAX_MEMBERS - 9)).await.is_ok());
        assert_eq!(made.teams.save(None, &with_others(MAX_MEMBERS - 8)).await.err(), Some(TeamError::TooMany));
    });
}

/// sends back only those a KO names, wakes the reviewer once all of them are back, and with all they said
#[test]
fn a_ko_sends_back_those_it_names() {
    local(async {
        let (made, _, run) = recruited(json!([scout(json!({})), review(json!({ "finish": "verdict" })), member("m3", "Ship", json!({ "after": ["m2"] }))])).await;
        all_done(&made, &run, &["Sign in", "API", "Packages", "CORS"]).await;
        assert!(made.asked("Review").prompt.contains("pipeline_verdict ok=false"));
        let judge = session_of(&run, "Review");
        let all = names(&["Sign in", "API", "Packages", "CORS"]);
        assert_eq!(made.teams.verdict(&judge, false, "Not good.").await, Err(VerdictError::Unnamed(all.clone())));
        assert_eq!(made.teams.verdict_on(&judge, false, "Not good.", &names(&["Bob"])).await, Err(VerdictError::Unnamed(all)));
        let api = id_named(&run, "API");
        assert_eq!(made.teams.send_back(&id_of(&run), &api, "Again.", Some("m2")).await, Err(SendBackError::ByVerdict));
        ko(&made, &run, "/export is open", &["API", "@cors"]).await;
        let steps: Vec<MemberStep> = ["Sign in", "API", "Packages", "CORS"].map(|name| live(&run, name).step).into();
        assert_eq!(steps, [Done, Started, Done, Started]);
        assert!(!halted(&run) && made.was_sent(&session_of(&run, "API"), "/export is open"));
        let told = made.sent_to(&judge).len();
        made.reply(&session_of(&run, "API"), "Export closed.").await;
        assert_eq!(made.sent_to(&judge).len(), told, "CORS is still at work");
        assert_eq!(live(&run, "Review").step, Done);
        made.reply(&session_of(&run, "CORS"), "Origin fixed.").await;
        let sent = made.sent_to(&judge);
        assert_eq!(sent.len(), told + 1, "woken once");
        assert!(sent[told].contains("Export closed.") && sent[told].contains("Origin fixed.") && sent[told].contains("pipeline_verdict ok=false"));
        assert_eq!((live(&run, "Review").step, live(&run, "Ship").step), (Started, Waiting));
        made.teams.verdict(&judge, true, "").await.expect("said");
        made.reply(&judge, "All good.").await;
        assert_eq!(made.started_last(), "Ship");
    });
}

/// names them with "@" in the reason too
#[test]
fn a_ko_names_them_in_its_reason() {
    local(async {
        let (made, _, run) = recruited(json!([scout(json!({})), review(json!({}))])).await;
        all_done(&made, &run, &["Sign in", "API", "Packages", "CORS"]).await;
        ko(&made, &run, "@Sign in leaves the cookie open", &[]).await;
        assert_eq!((live(&run, "Sign in").step, live(&run, "API").step), (Started, Done));
    });
}

/// stops at the third KO and asks the user, the ten send backs of the other pipelines unchanged
#[test]
fn stops_after_three_kos() {
    local(async {
        let (made, _, run) = recruited(json!([scout(json!({})), review(json!({ "onKo": "continue" }))])).await;
        all_done(&made, &run, &["Sign in", "API", "Packages", "CORS"]).await;
        for round in 1..MAX_RECRUIT_KOS as usize {
            ko(&made, &run, &format!("round {round}"), &["API"]).await;
            assert_eq!((halted(&run), live(&run, "API").step), (false, Started), "round {round}");
            all_done(&made, &run, &["API"]).await;
        }
        ko(&made, &run, "still open", &["API"]).await;
        assert_eq!((halted(&run), live(&run, "API").step), (true, Done));
        assert_eq!(*made.fake.kos.borrow(), [("Review".to_owned(), "still open".to_owned(), true)]);
        assert!(made.teams.go_on(&id_of(&run)).await);
        let api = id_named(&run, "API");
        assert!(made.teams.send_back(&id_of(&run), &api, "My way.", None).await.is_ok(), "the user decides");
        all_done(&made, &run, &["API"]).await;
        assert_eq!(live(&run, "Review").step, Started);
        ko(&made, &run, "again", &["API"]).await;
        assert!(!halted(&run), "the user's word gives it three more");
    });
}

/// leaves the reviewer waiting for one that stopped, until the user runs it again or goes on without it
#[test]
fn waits_for_the_user_when_one_stops() {
    local(async {
        let (made, _, run) = recruited(json!([scout(json!({})), review(json!({}))])).await;
        let id = id_of(&run);
        made.teams.turn_ended(&session_of(&run, "API"), TurnEnd::Exited).await;
        made.teams.turn_ended(&session_of(&run, "CORS"), TurnEnd::Failed).await;
        made.pending(&session_of(&run, "Packages"), &["No network"]);
        made.turn(&session_of(&run, "Packages")).await;
        all_done(&made, &run, &["Sign in"]).await;
        assert_eq!(["API", "CORS", "Packages"].map(|name| live(&run, name).step), [Interrupted, Failed, Blocked]);
        assert_eq!(live(&run, "Review").step, Waiting);
        assert!(!made.teams.skip(&id, "m1").await && !made.teams.skip(&id, &id_named(&run, "Sign in")).await, "one of the pipeline, one that is done");
        assert!(made.teams.relaunch(&id, &id_named(&run, "API")).await);
        all_done(&made, &run, &["API"]).await;
        assert!(made.teams.skip(&id, &id_named(&run, "CORS")).await);
        assert_eq!(live(&run, "Review").step, Waiting, "Packages is still blocked");
        assert!(made.teams.skip(&id, &id_named(&run, "Packages")).await);
        assert_eq!(last_post_of(&run, &PostKind::Skipped), Some(vec![id_named(&run, "Packages")]));
        let prompt = made.asked("Review").prompt;
        assert!(prompt.contains("API fixed.") && !prompt.contains("CORS fixed."));
        assert_eq!(prompt.matches("[Pipeline] CORS").count(), 1, "it is told whose part is missing");
        assert_eq!((live(&run, "CORS").skipped, live(&run, "CORS").step), (Some(true), Done));
    });
}

fn last_post_of(run: &Run, kind: &PostKind) -> Option<Vec<String>> {
    feed(run).into_iter().rfind(|post| post.kind == *kind).and_then(|post| post.members)
}

/// gives the work back to the reviewer when the user goes on without one it had sent back
#[test]
fn goes_on_without_one_sent_back() {
    local(async {
        let (made, _, run) = recruited(json!([scout(json!({})), review(json!({}))])).await;
        all_done(&made, &run, &["Sign in", "API", "Packages", "CORS"]).await;
        ko(&made, &run, "two to fix", &["API", "CORS"]).await;
        let judge = session_of(&run, "Review");
        let told = made.sent_to(&judge).len();
        made.teams.turn_ended(&session_of(&run, "API"), TurnEnd::Exited).await;
        made.reply(&session_of(&run, "CORS"), "Origin fixed.").await;
        assert_eq!((made.sent_to(&judge).len(), live(&run, "Review").step), (told, Done), "API is not back");
        assert!(made.teams.skip(&id_of(&run), &id_named(&run, "API")).await);
        let sent = made.sent_to(&judge);
        assert_eq!((sent.len(), live(&run, "Review").step), (told + 1, Started));
        assert!(sent[told].contains("Origin fixed.") && sent[told].contains("API"));
        ko(&made, &run, "still two", &["API"]).await;
        assert_eq!((live(&run, "API").step, live(&run, "API").skipped), (Started, None), "it can be named again");
    });
}

/// stops them all, those not started yet too, and starts these once the run goes on
#[test]
fn halt_stops_them_all() {
    local(async {
        let (made, _, run) = at_work(json!([scout(json!({})), review(json!({}))])).await;
        made.teams.recruit("s2", &four(), None).expect("recruited");
        let (teams, id) = (Rc::downgrade(&made.teams), id_of(&run));
        made.fake.starter.replace(Some(Rc::new(move |asked: &StartAsked, _| {
            if asked.name == "API" {
                teams.upgrade().expect("still there").halt(&id);
                return Some(futures_util::future::ready(Err("no place".to_owned())).boxed_local());
            }
            None
        })));
        made.reply("s2", "Four lots.").await;
        assert_eq!(made.names()[2..], ["Sign in", "API"], "none starts after the stop");
        assert_eq!(["Sign in", "API", "Packages", "CORS"].map(|name| live(&run, name).step), [Started, Waiting, Waiting, Waiting]);
        assert!(made.fake.cut.borrow().contains(&session_of(&run, "Sign in")));
        assert!(!kinds(&run).contains(&PostKind::Failed));
        made.fake.starter.replace(None);
        assert!(made.teams.go_on(&id_of(&run)).await);
        assert_eq!(["API", "Packages", "CORS"].map(|name| live(&run, name).step), [Started, Started, Started]);
    });
}

/// counts its limit from the place it gets among the live sessions, at its start and when it is woken
#[test]
fn a_limit_does_not_count_the_wait_for_a_place() {
    local(async {
        let (made, _, run) = at_work(json!([scout(json!({ "limit": { "minutes": 10 } }))])).await;
        made.teams.recruit("s2", &[lot("API", "api")], None).expect("recruited");
        let (free, place) = oneshot::channel::<()>();
        let place = RefCell::new(Some(place));
        made.fake.starter.replace(Some(Rc::new(move |_: &StartAsked, on_wait: OnWait| {
            on_wait(1);
            let place = place.borrow_mut().take().expect("once");
            Some(
                async move {
                    let _ = place.await;
                    Ok("s9".to_owned())
                }
                .boxed_local(),
            )
        })));
        made.reply("s2", "One lot.").await;
        made.later(3600).await;
        assert!(made.fake.lates.borrow().is_empty());
        let _ = free.send(());
        settle().await;
        made.state("s9", SessionState::Work);
        made.later(9 * 60).await;
        assert!(made.fake.lates.borrow().is_empty());
        made.fake.lined.borrow_mut().insert("s9".to_owned());
        made.later(3600).await;
        made.fake.lined.borrow_mut().clear();
        made.later(9 * 60).await;
        assert!(made.fake.lates.borrow().is_empty());
        made.later(2 * 60).await;
        assert_eq!(*made.fake.lates.borrow(), ["API"]);
        assert_eq!(live(&run, "API").late, Some(true));
    });
}

/// keeps them, their links and where they stand when Snowkite starts again, however many the crew holds
#[test]
fn keeps_them_through_a_restart() {
    local(async {
        let (made, _, run) = recruited(json!([scout(json!({ "recruit": { "max": 4, "models": ["sonnet"], "agent": "dev" } })), review(json!({}))])).await;
        all_done(&made, &run, &["Sign in", "API"]).await;
        let again = setup_on(&made.file);
        let sessions = run.borrow().members.iter().filter_map(|member| member.session_id.clone()).chain(["s1".to_owned()]).collect::<Vec<_>>();
        again.fake.states.borrow_mut().extend(sessions.into_iter().map(|id| (id, SessionState::Wait)));
        again.fake.count.set(20);
        again.teams.load();
        let read = again.teams.run(&id_of(&run)).expect("kept");
        assert_eq!(read.borrow().crew, run.borrow().crew);
        assert_eq!(kinds(&read), kinds(&run));
        all_done(&again, &read, &["Packages", "CORS"]).await;
        assert_eq!(again.started_last(), "Review");
        assert!(again.teams.recruit("s2", &four(), None).is_err(), "still once");
    });
}

/// a crew past the cap of a pipeline is kept through a restart
#[test]
fn keeps_a_crew_past_the_cap() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        {
            let run = &mut *run.borrow_mut();
            let crew = run.crew.as_mut().expect("a crew");
            for at in 0..MAX_MEMBERS {
                let own = TeamMember { id: format!("x{at}"), name: format!("X {at}"), recruited_by: Some("m2".to_owned()), ..crew.members[1].clone() };
                run.members.push(TeamRunMember { member_id: own.id.clone(), session_id: None, step: Waiting, ..run.members[1].clone() });
                crew.members.push(own);
            }
        }
        made.teams.store();
        let again = setup_on(&made.file);
        again.teams.load();
        let read = again.teams.run(&id_of(&run)).expect("kept");
        let kept = read.borrow().crew.as_ref().map(|crew| crew.members.len());
        assert_eq!(kept, Some(4 + MAX_MEMBERS));
    });
}

/// saving the pipeline while it runs takes out who it no longer holds, never those added since
#[test]
fn a_save_does_not_take_them_out() {
    local(async {
        let (made, team, run) = at_work(json!([scout(json!({})), review(json!({})), member("m3", "Ship", json!({ "after": ["m2"] }))])).await;
        made.teams.recruit("s2", &four(), None).expect("recruited");
        made.teams.save(Some(&team), &input(json!({ "members": [scout(json!({})), review(json!({ "prompt": "New." }))] }))).await.expect("saved");
        let left: Vec<String> = run.borrow().crew.iter().flat_map(|crew| &crew.members).map(|member| member.name.clone()).collect();
        assert_eq!(left, ["Scout", "Sign in", "API", "Packages", "CORS", "Review"]);
        assert_eq!(run.borrow().members.len(), 6);
    });
}

/// an agent that sent several back is woken once, when all are, in a pipeline without recruits too
#[test]
fn a_reviewer_waits_for_all_those_its_ko_sent_back() {
    local(async {
        let members =
            json!(
                [member("m1", "Web", json!({ "afterKo": ["m3"] })), member("m2", "Api", json!({ "afterKo": ["m3"] })), member("m3", "Review", json!({ "after": ["m1", "m2"] })),]
            );
        let (made, _, run) = crew(members).await;
        all_done(&made, &run, &["Web", "Api"]).await;
        let judge = session_of(&run, "Review");
        made.teams.verdict(&judge, false, "both").await.expect("said");
        made.reply(&judge, "Both of you.").await;
        let told = made.sent_to(&judge).len();
        made.reply(&session_of(&run, "Web"), "Web again.").await;
        assert_eq!((made.sent_to(&judge).len(), step_of(&run, "m3")), (told, Done));
        made.reply(&session_of(&run, "Api"), "Api again.").await;
        let sent = made.sent_to(&judge);
        assert_eq!((sent.len(), step_of(&run, "m3")), (told + 1, Started));
        assert!(sent[told].contains("Web again.") && sent[told].contains("Api again."));
    });
}

/// an automaton's run closes by itself once all is done, one left out and still blocked included
#[test]
fn a_run_with_one_left_out_closes_by_itself() {
    local(async {
        let (made, _, run) = recruited(json!([scout(json!({}))])).await;
        run.borrow_mut().auto = Some(true);
        made.pending(&session_of(&run, "API"), &["No key"]);
        all_done(&made, &run, &["Sign in", "API", "Packages", "CORS"]).await;
        assert!(made.teams.skip(&id_of(&run), &id_named(&run, "API")).await);
        for at in 1..=6 {
            made.state(&format!("s{at}"), SessionState::Wait);
        }
        made.later(120).await;
        assert_eq!(run.borrow().ended, Some(true));
    });
}
