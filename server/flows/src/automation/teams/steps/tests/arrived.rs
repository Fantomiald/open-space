//! What main added to the pipelines since the first carry-over, the tests of `teams.test.ts` for it: whole reports, what
//! the user attached, result cards and pages in the room, blocked agents freed, and tags in answers.

use shared::automation::teams::{MAX_CHATTER, MAX_POST};
use shared::types::{GeneratedPicture, PostPage, ResultInfo, SentFile, TeamPost};

use super::*;

/// A member that ends on its verdict.
fn on_verdict() -> Value {
    json!({ "members": [
        member("m1", "Zoé", json!({})),
        member("m2", "Malo", json!({ "finish": "verdict" })),
    ] })
}

fn sent_file(title: &str) -> SentFile {
    serde_json::from_value(json!({ "title": title, "stored": picture(), "image": true, "size": 1 })).expect("a file")
}

#[test]
fn keeps_a_long_report_whole_in_the_room_and_says_when_one_had_to_be_cut() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        let report = format!("## Report\n\n{}END", "a line of the report\n".repeat(500));
        assert!(report.len() > 6000);
        made.reply("s3", &report).await;
        let whole = feed(&run).into_iter().rfind(|post| post.kind == PostKind::Say).expect("the report");
        assert_eq!((whole.text.as_deref(), whole.cut), (Some(report.as_str()), false));
        assert!(made.was_sent("s1", "END"), "the lead gets it whole too");
        let code = format!("```\n{}```", "const a = 1;\n".repeat(3000));
        made.teams.say("s2", &code, true).await.expect("said");
        let long = last_post(&run);
        let text = long.text.expect("a text");
        assert!(text.encode_utf16().count() <= MAX_POST);
        assert!(text.ends_with("const a = 1;\n```\n\n…"), "{}", &text[text.len() - 40..]);
        assert!(long.cut);
        let again = setup_on(&made.file);
        again.teams.load();
        let kept = |posts: Vec<TeamPost>| posts.into_iter().map(|post| (post.text, post.cut)).collect::<Vec<_>>();
        let after = again.teams.run(&id_of(&run)).expect("the run");
        let before = kept(feed(&run));
        assert_eq!(kept(feed(&after))[..before.len()], before);
    });
}

#[test]
fn shows_more_than_ten_files_an_agent_sent_and_says_when_some_are_left_out() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        let files = |count: usize| (0..count).map(|at| sent_file(&format!("{at}.png"))).collect::<Vec<_>>();
        made.teams.files_sent("s3", "", files(25), None, None);
        assert_eq!(last_post(&run).files.expect("files").len(), 25);
        made.teams.files_sent("s3", "", files(200), None, None);
        let post = last_post(&run);
        assert!(post.files.expect("files").len() < 200);
        assert!(post.cut);
    });
}

#[test]
fn shows_what_the_user_attached_in_their_post_a_message_without_words_too_and_keeps_it_after_a_restart() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        let attached = Attached { images: vec![image()], files: vec![upload().id] };
        assert!(made.teams.user_says(&id_of(&run), "", attached.clone()).await);
        let post = last_post(&run);
        assert_eq!((post.kind, post.images, post.uploads, post.text), (PostKind::User, Some(vec![picture()]), Some(vec![upload()]), None));
        assert_eq!(made.fake.attached.borrow().last(), Some(&("s1".to_owned(), attached)));
        assert!(!made.teams.user_says(&id_of(&run), "  ", Attached::default()).await, "nothing at all is not a message");
        let again = setup_on(&made.file);
        again.teams.load();
        let kept = feed(&again.teams.run(&id_of(&run)).expect("the run")).into_iter().rfind(|post| post.kind == PostKind::User).expect("the post");
        assert_eq!((kept.images, kept.uploads), (Some(vec![picture()]), Some(vec![upload()])));
    });
}

#[test]
fn gives_an_agent_that_starts_later_what_the_user_attached_for_it() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        let attached = Attached { images: vec![image()], files: vec![upload().id] };
        made.teams.user_says(&id_of(&run), "@Léo use these prices", attached.clone()).await;
        made.turn("s3").await;
        let asked = made.asked("Léo");
        assert!(asked.prompt.contains("use these prices"));
        assert_eq!(asked.attached, Some(attached));
        assert_eq!(made.asked("Zoé").attached, None);
    });
}

#[test]
fn gives_the_lead_what_the_user_wrote_while_it_waited_for_a_place() {
    local(async {
        let made = setup();
        let (place, placed) = oneshot::channel::<()>();
        let placed = RefCell::new(Some(placed));
        *made.fake.starter.borrow_mut() = Some(Rc::new(move |asked: &StartAsked, on_wait: OnWait| {
            if asked.member != "lead" {
                return None;
            }
            let placed = placed.borrow_mut().take()?;
            on_wait(1);
            Some(async move { placed.await.map(|()| "s1".to_owned()).map_err(|error| error.to_string()) }.boxed_local())
        }));
        made.state("s1", SessionState::Work);
        let team = made.teams.save(None, &input(json!({}))).await.expect("saved");
        let run = made.teams.launch(&team.id, "Ship it", None, &[], false, None).await.expect("launched");
        made.teams.user_says(&id_of(&run), "With this file", Attached { images: Vec::new(), files: vec![upload().id] }).await;
        assert_eq!(made.sent_count(), 0);
        place.send(()).expect("the lead waits");
        settle().await;
        assert_eq!(made.sent_to("s1").first().map(String::as_str), Some("With this file"));
        assert_eq!(made.fake.attached.borrow()[0].1.files, [upload().id]);
    });
}

#[test]
fn shows_a_page_an_agent_published_once_however_often_and_who_drew_a_picture() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        let page = PostPage { title: "Plan".to_owned(), url: "https://claude.ai/artifact/abc".to_owned(), stored: Some(format!("{}.html", "e".repeat(64))), bundle: None };
        made.teams.page_published("s3", PostPage { title: "Draft".to_owned(), ..page.clone() });
        let drawn: GeneratedPicture = serde_json::from_value(json!({ "by": "codex", "prompt": "a lighthouse", "width": 10, "height": 20 })).expect("a picture");
        made.teams.files_sent("s2", "By Codex", vec![sent_file("p.png")], None, Some(drawn.clone()));
        made.teams.page_published("s3", page.clone());
        let posts = feed(&run);
        assert_eq!(posts.iter().filter_map(|post| post.page.clone()).collect::<Vec<_>>(), std::slice::from_ref(&page));
        let mut ids: Vec<i64> = posts.iter().map(|post| post.id.0 as i64).collect();
        ids.dedup();
        assert_eq!(ids.len(), posts.len());
        let again = setup_on(&made.file);
        again.teams.load();
        let kept = feed(&again.teams.run(&id_of(&run)).expect("the run"));
        assert_eq!(kept.iter().rev().find_map(|post| post.page.clone()), Some(page));
        assert_eq!(kept.iter().rev().find_map(|post| post.generated.clone()), Some(drawn));
    });
}

#[test]
fn shows_an_agents_result_card_one_without_a_picture_too_and_keeps_it_after_a_restart() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        let lines: Vec<String> = (0..60).map(|at| format!("line {at}")).collect();
        let card = |lines: &[String]| -> ResultInfo {
            serde_json::from_value(json!({ "title": "VAT", "labels": [], "checks": [{ "command": "npm test", "label": "Tests", "status": "passed", "fixed": true,
                "output": { "lines": lines, "total": 90, "end": ["# pass 48"], "tests": { "passed": 48, "failed": 0 } } }] }))
            .expect("a card")
        };
        made.teams.files_sent("s3", "VAT", Vec::new(), Some(&card(&lines)), None);
        let post = last_post(&run);
        assert_eq!((post.from.as_deref(), post.result), (Some("m2"), Some(card(&lines[..8]))));
        let again = setup_on(&made.file);
        again.teams.load();
        let kept = feed(&again.teams.run(&id_of(&run)).expect("the run"));
        assert_eq!(kept.iter().rev().find_map(|post| post.result.clone()), Some(card(&lines[..8])));
    });
}

#[test]
fn shows_a_blocked_agent_at_work_again_as_soon_as_it_leaves_nothing_pending() {
    local(async {
        let (made, _, run) = launched(on_verdict()).await;
        made.pending("s3", &["Say go for the pull request"]);
        made.turn("s3").await;
        assert_eq!(now_of(&run, "m2").step, Blocked);
        made.teams.pending_changed("s3");
        assert_eq!(now_of(&run, "m2").step, Blocked, "the line is still there");
        made.pending("s3", &[]);
        made.teams.pending_changed("s3");
        assert_eq!((now_of(&run, "m2").step, now_of(&run, "m2").blocked), (Started, None));
    });
}

#[test]
fn frees_a_blocked_agent_whose_turn_ends_clear_without_its_verdict() {
    local(async {
        let (made, _, run) = launched(on_verdict()).await;
        made.pending("s3", &["Say go for the pull request"]);
        made.turn("s3").await;
        made.pending("s3", &[]);
        made.turn("s3").await;
        assert_eq!((now_of(&run, "m2").step, now_of(&run, "m2").blocked), (Started, None));
    });
}

#[test]
fn marks_a_block_said_again_after_an_answer_and_not_a_new_one() {
    local(async {
        let (made, _, run) = launched(json!({})).await;
        made.pending("s3", &["Accept it in Sonar"]);
        made.turn("s3").await;
        assert_eq!(now_of(&run, "m2").blocked_again, None);
        made.teams.user_says(&id_of(&run), "@Malo why not you?", Attached::default()).await;
        made.turn("s3").await;
        assert_eq!(now_of(&run, "m2").blocked_again, Some(true));
        made.pending("s3", &["Give an access"]);
        made.turn("s3").await;
        assert_eq!(now_of(&run, "m2").blocked_again, None);
    });
}

fn chain(last_after: &[&str]) -> Value {
    json!({ "members": [
        member("m1", "Dev", json!({})),
        member("m2", "Review", json!({ "after": ["m1"] })),
        member("m3", "QA", json!({ "after": last_after })),
    ] })
}

#[test]
fn hands_on_the_tags_of_an_answer_given_after_its_part_to_those_that_had_finished_too() {
    local(async {
        let (made, _, run) = launched(chain(&["m2"])).await;
        for id in ["s2", "s3", "s4"] {
            made.reply(id, "Done").await;
        }
        made.teams.user_says(&id_of(&run), "@Dev closer to the mockup please", Attached::default()).await;
        let at = made.sent_count();
        made.reply("s2", "Redone. @Review can you read it? @QA the pages still run").await;
        let mut to: Vec<String> = made.sent_from(at).into_iter().map(|(id, _)| id).collect();
        to.sort();
        assert_eq!(to, ["s3", "s4"]);
        assert_eq!(last_post(&run).members, Some(vec!["m2".to_owned(), "m3".to_owned()]));
        made.reply("s3", "Fine by me.").await;
        assert_eq!(last_post(&run).text.as_deref(), Some("Fine by me."));
    });
}

#[test]
fn hands_on_the_tags_of_an_answer_that_ends_its_part_once_each() {
    local(async {
        let (made, _, run) = launched(chain(&[])).await;
        made.reply("s3", "Done").await;
        made.teams.user_says(&id_of(&run), "@Dev closer to the mockup please", Attached::default()).await;
        let at = made.sent_count();
        made.reply("s2", "Redone. @QA have a look").await;
        assert_eq!(made.sent_from(at).iter().filter(|(id, _)| id == "s3").count(), 1);
    });
}

#[test]
fn stops_two_agents_that_keep_tagging_each_other_in_their_answers() {
    local(async {
        let (made, _, run) = launched(json!({ "members": [member("m1", "Dev", json!({})), member("m2", "QA", json!({}))] })).await;
        for id in ["s2", "s3"] {
            made.reply(id, "Done").await;
        }
        made.teams.user_says(&id_of(&run), "@Dev thank QA", Attached::default()).await;
        let at = made.sent_count();
        made.fake.said.borrow_mut().insert("s2".to_owned(), "Thanks @QA".to_owned());
        made.fake.said.borrow_mut().insert("s3".to_owned(), "Thanks @Dev".to_owned());
        for turn in 0..MAX_CHATTER + 10 {
            made.turn(if turn % 2 == 1 { "s3" } else { "s2" }).await;
        }
        let sent = made.sent_from(at);
        assert_eq!(sent.iter().filter(|(id, _)| id != "s1").count(), MAX_CHATTER as usize);
        assert_eq!(sent.iter().filter(|(id, _)| id == "s1").count(), 1, "the lead hears it once");
    });
}
