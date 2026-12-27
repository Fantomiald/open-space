use std::cell::RefCell;

use rune::{Cx, El, Runtime};
use snowkite_core::net::files::attachment;
use snowkite_core::net::link::Outbox;
use snowkite_core::protocol::{GeneratedPicture, ImageFailure, ImageFailureCause, SentFile};
use snowkite_core::rules::js;
use snowkite_core::state::thread::feed::{DrawnPicture, ImageRun, Subagent, SubagentStatus};
use snowkite_core::words::t;

use super::{gallery, sent_pictures, shortened, user_pictures};
use crate::Snowkite;
use crate::screens::shared::media::testing::{Server, click, draw, until, window};
use crate::screens::shared::media::viewer::{Kind, Source};

/// 200 by 100 pixels.
const PNG: &[u8] = super::super::viewer::tests::PNG;

std::thread_local! {
    static RUN: RefCell<Subagent> = RefCell::new(Subagent::default());
    static OPENED: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}

fn drawn(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    RUN.with_borrow(|run| gallery(app, cx, "g", "s", &[(3, run)], |_, agent, _| OPENED.with_borrow_mut(|opened| opened.push(agent.to_owned()))))
}

fn run(status: SubagentStatus, drawing: bool, failures: Vec<ImageFailure>, pictures: Vec<DrawnPicture>) {
    let report = if status == SubagentStatus::Working { String::new() } else { "done".to_owned() };
    RUN.set(Subagent {
        agent_id: "a1".into(),
        status,
        prompt: "draw a boat 16:9".into(),
        report,
        image: Some(ImageRun { by: "codex".into(), drawing, failures, pictures }),
        ..Subagent::default()
    });
}

fn failure(cause: ImageFailureCause) -> ImageFailure {
    ImageFailure { by: "codex".into(), cause, reason: "the reason".into() }
}

fn picture(stored: Option<&str>) -> DrawnPicture {
    let file = SentFile { title: "boat.png".into(), stored: stored.map(str::to_owned), image: true, size: 2048, ..SentFile::default() };
    DrawnPicture { file, generated: GeneratedPicture { by: "codex".into(), prompt: "a boat".into(), width: Some(1600), height: Some(900), ..GeneratedPicture::default() } }
}

fn tree(rt: &Runtime<Snowkite>) -> String {
    rt.accessibility_json().to_string()
}

/// What the window sends, said by an outbox that keeps it.
fn kept(rt: &mut Runtime<Snowkite>) -> std::sync::mpsc::Receiver<String> {
    let (outbox, _, sent) = Outbox::kept();
    rt.state.outbox = outbox;
    let hello = snowkite_core::protocol::parse(r#"{"t":"hello","sessions":[]}"#).expect("a message");
    rt.update(|app, tx| app.hear(snowkite_core::net::link::News::Message(Box::new(hello)), tx));
    draw(rt);
    sent.try_iter().for_each(drop);
    sent
}

#[test]
fn a_picture_sent_with_a_message_is_asked_by_its_whole_name() {
    let rt = window(None, |app, _| user_pictures(app, "u", "s", &["one image.png".to_owned(), "two,☃.png".to_owned()]));
    assert_eq!(rt.state.media.pictures.borrow().asked(), ["/attachments/one%20image.png", "/attachments/two%2C%E2%98%83.png"]);
}

#[test]
fn a_picture_comes_with_the_cookie_and_opens_large() {
    let server = Server::start(&[("/attachments/p.png", PNG)]);
    let mut rt = window(Some(server.link()), |app, _| user_pictures(app, "u", "s", &["p.png".to_owned()]));
    until(&mut rt, "the picture", |app| matches!(app.media.pictures.borrow_mut().get(app, "/attachments/p.png"), super::Shown::Here(..)));
    assert!(tree(&rt).contains(t().session.feed.image_alt), "{}", tree(&rt));
    click(&mut rt, "u-0");
    let viewer = rt.state.media.viewer.as_ref().expect("the viewer");
    assert_eq!((&viewer.viewed.source, viewer.viewed.kind), (&Source::Server("/attachments/p.png".into()), Kind::Picture));
}

/// Nothing else changes: the window must draw again by itself.
#[test]
fn a_picture_shows_once_it_is_decoded_with_nothing_else_going_on() {
    let server = Server::start(&[("/attachments/p.png", PNG)]);
    let mut rt = window(Some(server.link()), |app, _| user_pictures(app, "u", "s", &["p.png".to_owned()]));
    super::super::testing::seen(&mut rt, t().session.feed.image_alt);
    rt.update(|app, tx| {
        let source = Source::Server("/attachments/p.png".into());
        let original = crate::screens::shared::media::Original::Itself;
        super::open(app, super::Viewed { source, name: "large one".into(), kind: Kind::Picture, caption: String::new(), original, back: String::new() }, tx);
    });
    super::super::testing::seen(&mut rt, "\"name\":\"large one\",\"role\":\"image\"");
}

/// More at once than are kept: each is asked for once, and all of them come.
#[test]
fn a_view_of_more_pictures_than_are_kept_asks_for_each_once() {
    const MANY: usize = 150;
    let names: Vec<String> = (0..MANY).map(|n| format!("/attachments/{n}.png")).collect();
    let server = Server::start(&names.iter().map(|name| (name.as_str(), PNG)).collect::<Vec<_>>());
    let mut rt = window(Some(server.link()), |app, _| user_pictures(app, "u", "s", &(0..MANY).map(|n| format!("{n}.png")).collect::<Vec<_>>()));
    super::super::testing::all_come(&mut rt, &server, MANY, |app| app.media.pictures.borrow().here());
}

#[test]
fn a_picture_that_fails_says_so_and_is_asked_again_once_the_server_is_back() {
    let server = Server::start(&[("/attachments/p.png", PNG), ("/attachments/bad.png", b"no picture")]);
    let mut rt = window(None, |app, cx| {
        let files = ["p.png", "bad.png"].map(|name| SentFile { title: name.into(), stored: Some(name.into()), image: true, ..SentFile::default() });
        sent_pictures(app, cx, "p", "s", &files, &GeneratedPicture::default())
    });
    let lost = t().session.feed.image.lost;
    assert_eq!(tree(&rt).matches(lost).count(), 2, "{}", tree(&rt));
    rt.state.link = Some(server.link());
    rt.state.connected = true;
    draw(&mut rt);
    until(&mut rt, "the picture", |app| matches!(app.media.pictures.borrow_mut().get(app, "/attachments/p.png"), super::Shown::Here(..)));
    until(&mut rt, "the other", |app| matches!(app.media.pictures.borrow_mut().get(app, "/attachments/bad.png"), super::Shown::Failed));
    assert_eq!(tree(&rt).matches(lost).count(), 1, "{}", tree(&rt));
}

#[test]
fn a_drawing_under_way_says_who_draws_and_can_be_stopped() {
    run(SubagentStatus::Working, true, vec![failure(ImageFailureCause::Limit)], vec![]);
    let mut rt = window(None, drawn);
    let sent = kept(&mut rt);
    let words = &t().session.feed.image;
    let seen = tree(&rt);
    assert!(seen.contains(&(words.drawing)("Codex")) && seen.contains(&(words.relay.limit)("Codex")), "{seen}");
    click(&mut rt, "g-a1-by");
    assert_eq!(OPENED.take(), ["a1"]);
    click(&mut rt, "g-a1-stop");
    let said = sent.try_recv().expect("a message");
    assert!(said.contains("stopWorker") && said.contains("a1"), "{said}");
}

#[test]
fn a_drawn_picture_has_its_caption_and_its_buttons() {
    run(SubagentStatus::Done, false, vec![], vec![picture(Some("p.png"))]);
    let mut rt = window(None, drawn);
    let sent = kept(&mut rt);
    let words = &t().session.feed.image;
    let seen = tree(&rt);
    for said in [(words.by)("Codex").as_str(), "1600 × 900 · PNG · 2", words.expand, words.download, words.again] {
        assert!(seen.contains(said), "{said} is not in {seen}");
    }
    click(&mut rt, "g-a1-again");
    assert!(sent.try_recv().expect("a message").contains("boat.png"));
    click(&mut rt, "g-a1-download");
    assert_eq!(rt.file_dialog().and_then(|(_, options)| options.file_name.clone()).as_deref(), Some("boat.png"));
    click(&mut rt, "g-a1-expand");
    assert_eq!(rt.state.media.viewer.as_ref().map(|viewer| &viewer.viewed.source), Some(&Source::Server(attachment("s", "p.png"))));

    run(SubagentStatus::Done, false, vec![], vec![picture(None)]);
    let rt = window(None, drawn);
    assert!(tree(&rt).contains(words.lost) && !tree(&rt).contains(words.download), "one that was not kept: {}", tree(&rt));
}

#[test]
fn no_picture_says_why_and_what_to_do() {
    let words = &t().session.feed.image;
    let press = |failures: Vec<ImageFailure>, has: &[&str], not: &[&str]| {
        run(SubagentStatus::Done, false, failures, vec![]);
        let rt = window(None, drawn);
        let seen = tree(&rt);
        has.iter().for_each(|said| assert!(seen.contains(said), "{said} is not in {seen}"));
        not.iter().for_each(|said| assert!(!seen.contains(said), "{said} is in {seen}"));
        rt
    };
    press(vec![], &[words.stopped, words.advice.stopped, words.retry], &[words.choose, words.details]);
    press(vec![failure(ImageFailureCause::Limit)], &[&(words.failed.limit)("Codex"), "the reason", words.choose, words.details], &[]);
    press(vec![failure(ImageFailureCause::Error), failure(ImageFailureCause::NoImage)], &[words.nobody, words.advice.no_image], &[words.choose]);
    press(vec![failure(ImageFailureCause::SignedOut)], &["codex login", words.choose], &["the reason"]);
    let mut rt = press(vec![failure(ImageFailureCause::Limit)], &[], &[]);
    let sent = kept(&mut rt);
    click(&mut rt, "g-a1-retry");
    assert!(sent.try_recv().expect("a message").contains("draw a boat 16:9"));
}

#[test]
fn a_long_request_is_cut_at_160_utf16_units() {
    let short = shortened(&"é".repeat(200));
    assert_eq!(js::len(short.strip_suffix('…').unwrap()), 160);
    assert_eq!(shortened("a boat"), "a boat");
}
