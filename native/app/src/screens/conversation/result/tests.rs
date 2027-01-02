use rune::{Cx, El, Key, KeyEvent, Mods, Runtime, col};
use serde_json::{Value, json};
use snowkite_core::protocol::{ResultInfo, SentFile};
use snowkite_core::state::thread::results::ResultVersion;
use snowkite_core::words::t;

use super::{card, strip};
use crate::Snowkite;
use crate::screens::shared::media::testing::{PNG, Server, TALL, click, draw, pictures_here, until, window};

std::thread_local! {
    static CARDS: std::cell::RefCell<Vec<(Vec<SentFile>, ResultInfo, ResultVersion)>> = const { std::cell::RefCell::new(vec![]) };
}

fn view(app: &Snowkite, _: &mut Cx<Snowkite>) -> El {
    CARDS.with_borrow(|cards| {
        let cards = cards.iter().enumerate().map(|(at, (files, result, version))| match result.title.as_str() {
            "" => strip(app, "s", &format!("card-{at}"), files, &result.labels),
            _ => card(app, "s", &format!("card-{at}"), files, result, *version),
        });
        col().w(800.0).gap(12.0).children(cards.collect::<Vec<_>>())
    })
}

fn files(names: &[&str]) -> Vec<SentFile> {
    let file = |name: &&str| {
        let stored = (!name.starts_with("gone")).then_some(name);
        serde_json::from_value(
            json!({ "title": name, "stored": stored, "image": name.ends_with(".png"), "video": name.ends_with(".mp4"), "page": name.ends_with(".html"), "size": 9 }),
        )
        .unwrap()
    };
    names.iter().map(file).collect()
}

fn result(title: &str, labels: &[&str], checks: Value) -> ResultInfo {
    serde_json::from_value(json!({ "title": title, "labels": labels, "checks": checks })).unwrap()
}

const LAST: ResultVersion = ResultVersion { version: 1, replaced: false };

fn shown(server: Option<&Server>, cards: Vec<(Vec<SentFile>, ResultInfo, ResultVersion)>) -> Runtime<Snowkite> {
    CARDS.set(cards);
    window(server.map(Server::link), view)
}

fn tree(rt: &Runtime<Snowkite>) -> String {
    rt.accessibility_json().to_string()
}

fn rect(rt: &Runtime<Snowkite>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|element| element.path.rsplit('/').next() == Some(key));
    found.unwrap_or_else(|| panic!("no {key}")).rect
}

fn press(rt: &mut Runtime<Snowkite>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    draw(rt);
}

const FIVE: [&str; 5] = ["1.png", "2.png", "3.png", "4.png", "5.png"];

fn five() -> Server {
    Server::start(&FIVE.map(|name| format!("/attachments/{name}")).each_ref().map(|path| (path.as_str(), PNG)))
}

#[test]
fn two_pictures_share_the_card_and_five_scroll_on_one_line() {
    let server = five();
    let two = (files(&FIVE[..2]), result("Two", &["Before", "After"], json!([])), LAST);
    let mut rt = shown(Some(&server), vec![two, (files(&FIVE), result("Five", &["", "Second"], json!([])), LAST)]);
    until(&mut rt, "the pictures", |app| pictures_here(app) == 5);
    let (before, after) = (rect(&rt, "card-0-item-0"), rect(&rt, "card-0-item-1"));
    assert_eq!((before[1], before[2], before[3]), (after[1], after[2], after[3]), "side by side, as large");
    // 200 by 100: not made larger
    assert_eq!((before[2], before[3]), (200.0, 100.0));
    let all: Vec<[f32; 4]> = (0..5).map(|at| rect(&rt, &format!("card-1-item-{at}"))).collect();
    assert!(all.iter().all(|item| item[1] == all[0][1] && item[3] == 152.0 && item[2] == 304.0), "one line: {all:?}");
    assert!(rect(&rt, "card-1")[2] <= 800.0 && all[4][0] > 800.0, "it goes on past the card: {all:?}");
    let seen = tree(&rt);
    for words in ["Before", "After", "Second", "1.png"] {
        assert!(seen.contains(&(t().session.feed.artifact.open)(words)), "{words}: {seen}");
    }
}

#[test]
fn two_pictures_of_other_shapes_have_one_height_and_their_own_widths() {
    let server = Server::start(&[("/attachments/1.png", PNG), ("/attachments/2.png", TALL)]);
    let mut rt = shown(Some(&server), vec![(files(&FIVE[..2]), result("Two", &["Computer", "Phone"], json!([])), LAST)]);
    until(&mut rt, "the pictures", |app| pictures_here(app) == 2);
    let (wide, tall) = (rect(&rt, "card-0-item-0"), rect(&rt, "card-0-item-1"));
    assert!((wide[3] - tall[3]).abs() < 1.0 && wide[1] == tall[1], "{wide:?} {tall:?}");
    assert!(wide[2] > tall[2] * 2.0, "{wide:?} {tall:?}");
}

#[test]
fn the_arrows_go_through_the_pictures_from_the_one_opened() {
    let server = five();
    let labels = ["One", "Two", "Three", "Four", "Five"];
    let mut rt = shown(Some(&server), vec![(files(&FIVE), result("Five", &labels, json!([])), LAST)]);
    rt.update(|_, tx| tx.focus("card-0-item-1", true));
    draw(&mut rt);
    press(&mut rt, Key::Enter);
    assert!(tree(&rt).contains("2 / 5"), "{}", tree(&rt));
    press(&mut rt, Key::Right);
    assert!(tree(&rt).contains("3 / 5"));
    press(&mut rt, Key::Escape);
    click(&mut rt, "card-0-large");
    assert!(tree(&rt).contains("1 / 5"), "the whole card opens on its first one");
}

#[test]
fn a_file_that_is_gone_says_so_and_the_viewer_goes_past_it() {
    let mut rt = shown(None, vec![(files(&["1.png", "gone.png", "a.html", "b.mp4"]), result("Mixed", &[], json!([])), LAST)]);
    let seen = tree(&rt);
    assert!(seen.contains(t().session.feed.files.missing) && rt.find("card-0-item-1").is_none(), "{seen}");
    click(&mut rt, "card-0-item-2");
    assert!(tree(&rt).contains("2 / 3"), "{}", tree(&rt));
}

#[test]
fn files_sent_together_are_a_strip_without_a_title() {
    let mut rt = shown(None, vec![(files(&["1.png", "2.png"]), ResultInfo::default(), LAST)]);
    assert!(rt.find("card-0-large").is_none());
    click(&mut rt, "card-0-item-0");
    assert!(tree(&rt).contains("1 / 2"));
}

fn checks() -> Value {
    let output = |lines: Value, tests: Value| json!({ "lines": lines, "total": 9, "end": ["last"], "tests": tests });
    json!([
        { "command": "npm test", "label": "Tests", "status": "passed", "fixed": true, "output": output(json!(["first"]), json!({ "passed": 12, "failed": 0 })) },
        { "command": "npm run lint", "status": "failed", "output": output(json!(["wrong"]), json!({ "passed": 1, "failed": 2 })) },
        { "command": "npm run build", "status": "stale", "output": output(json!(["old"]), json!({ "passed": 3, "failed": 0 })) },
        { "command": "curl /vat", "status": "unseen", "output": { "lines": [], "total": 0 } },
        { "command": "make", "status": "later" },
    ])
}

#[test]
fn a_card_of_commands_says_how_each_ended() {
    let rt = shown(None, vec![(vec![], result("The rate", &[], checks()), LAST)]);
    let words = &t().session.feed.result;
    let seen = tree(&rt);
    for said in [
        format!("Tests, {}, {}", words.fixed, (words.tests)(12.0, 0.0)),
        format!("npm run lint, {}", (words.tests)(1.0, 2.0)),
        // its tests were counted before the files changed
        format!("npm run build, {}", words.status.stale),
        format!("curl /vat, {}", words.status.unseen),
        format!("make, {}", words.status.unseen),
    ] {
        assert!(seen.contains(&said), "{said}: {seen}");
    }
    assert!(rt.find("card-0-check-3-line").is_none(), "nothing written: nothing to open");
    assert!(!seen.contains("first"));
}

#[test]
fn what_a_command_wrote_opens_and_folds_from_the_keyboard() {
    let mut rt = shown(None, vec![(vec![], result("The rate", &[], checks()), LAST)]);
    rt.update(|_, tx| tx.focus("card-0-check-0-line", true));
    draw(&mut rt);
    press(&mut rt, Key::Enter);
    let seen = tree(&rt);
    let more = (t().session.feed.result.more)(7.0);
    assert!(seen.contains("$ npm test") && seen.contains(&more), "{seen}");
    assert!(!seen.contains("$ npm run lint"), "the others stay folded");
    press(&mut rt, Key::Enter);
    assert!(!tree(&rt).contains("$ npm test"));
}

#[test]
fn a_card_made_again_folds_the_one_before() {
    let first = (files(&["1.png"]), result("The rate", &[], json!([])), ResultVersion { version: 1, replaced: true });
    let second = (files(&["2.png"]), result("The rate", &[], json!([])), ResultVersion { version: 2, replaced: false });
    let mut rt = shown(None, vec![first, second]);
    assert!(rt.find("card-0-item-0").is_none() && rt.find("card-1-item-0").is_some());
    let seen = tree(&rt);
    assert!(seen.contains(&format!("The rate, v1, {}", t().session.feed.result.replaced)) && seen.contains("v2"), "{seen}");
    click(&mut rt, "card-0-old");
    assert!(rt.find("card-0-item-0").is_some(), "it opens where it is");
}
