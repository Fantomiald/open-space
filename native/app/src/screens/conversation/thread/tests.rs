use crate::theme::sizes;
use crate::{Snowkite, app};
use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{self, Link, News};
use snowkite_core::protocol;
use snowkite_core::words::t;

type Window = Runtime<Snowkite>;

mod back;

/// The window on session "a", with `events` as its log.
fn window(events: Vec<Value>) -> Window {
    let (outbox, _) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
    window_on(outbox, events)
}

fn window_on(outbox: link::Outbox, events: Vec<Value>) -> Window {
    let (_, news) = unbounded();
    let mut rt = app(Snowkite::new(outbox, news, None, None)).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
    rt.set_wheel_glide(false);
    let session = |id: &str| json!({ "id": id, "name": id, "title": "Work", "state": "wait" });
    server(&mut rt, json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
    server(&mut rt, json!({ "t": "preferences", "preferences": { "language": "en" } }));
    server(&mut rt, log("a", events));
    rt
}

fn log(id: &str, events: Vec<Value>) -> Value {
    let events: Vec<Value> = events.into_iter().enumerate().map(|(i, ev)| json!({ "seq": i + 1, "ev": ev })).collect();
    json!({ "t": "log", "sessionId": id, "events": events })
}

fn say(text: &str) -> Value {
    json!({ "k": "say", "who": "chef", "text": text })
}

fn start(text: &str) -> Value {
    json!({ "k": "start", "text": text })
}

fn long(rows: usize) -> Vec<Value> {
    (0..rows).map(|i| say(&format!("## Part {i}\n\n- one\n- two"))).collect()
}

/// Enough frames for measures, springs and glides to come to rest.
fn draw(rt: &mut Window) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

/// What the window does with a message of the server.
fn server(rt: &mut Window, message: Value) {
    let news = News::Message(Box::new(protocol::parse(&message.to_string()).expect("a message")));
    rt.update(|app, tx| app.hear(news, tx));
    draw(rt);
}

fn partial(rt: &mut Window, text: &str) {
    server(rt, json!({ "t": "partial", "sessionId": "a", "who": "chef", "text": text }));
}

fn live(rt: &mut Window, seq: usize, ev: Value) {
    server(rt, json!({ "t": "ev", "sessionId": "a", "seq": seq, "ev": ev }));
}

/// Left, top, right, bottom.
fn bounds(rt: &Window, key: &str) -> [f32; 4] {
    let [x, y, w, h] = rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0;
    [x, y, x + w, y + h]
}

fn drawn(rt: &Window, key: &str) -> bool {
    rt.find(key).is_some()
}

fn wheel(rt: &mut Window, up: f32) {
    let [left, top, right, bottom] = bounds(rt, "conversation");
    rt.wheel((left + right) / 2.0, (top + bottom) / 2.0, up);
    draw(rt);
}

fn at_end(rt: &Window) -> bool {
    rt.scroll_at_bottom("feed-a").expect("the list")
}

fn tree(rt: &mut Window) -> String {
    rt.accessibility_json().to_string()
}

/// Drags from the first character of one text to the end of another, then copies.
fn copy(rt: &mut Window, from: &str, to: &str) -> String {
    // a user message is in a bubble: its text starts inside its padding
    let inset = |key: &str| if key.starts_with("said") { (13.0, 10.0) } else { (1.0, 4.0) };
    let (start, end) = (bounds(rt, from), bounds(rt, to));
    let ((dx, dy), (ex, ey)) = (inset(from), inset(to));
    rt.pointer_down(start[0] + dx, start[1] + dy);
    rt.pointer_move(start[0] + dx + 30.0, end[3] - ey);
    rt.pointer_move(end[2] - ex, end[3] - ey);
    rt.pointer_up(end[2] - ex, end[3] - ey);
    draw(rt);
    copied(rt)
}

fn copied(rt: &mut Window) -> String {
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.key(KeyEvent { key: Key::Command('c'), mods: Mods::CMD });
    draw(rt);
    clipboard.text().map(|text| text.to_string()).unwrap_or_default()
}

#[test]
fn only_the_rows_in_view_are_built() {
    let mut rt = window(long(500));
    assert!(drawn(&rt, "row-499") && !drawn(&rt, "row-0") && !drawn(&rt, "row-250"));
    assert!(at_end(&rt));
    let built = |rt: &Window| (0..500).filter(|i| drawn(rt, &format!("row-{i}"))).count();
    assert!((1..60).contains(&built(&rt)), "{}", built(&rt));
    for _ in 0..40 {
        wheel(&mut rt, 400.0);
    }
    assert!((1..60).contains(&built(&rt)), "{}", built(&rt));
}

#[test]
fn text_streamed_in_many_pieces_keeps_the_end_in_view() {
    let mut rt = window(long(30));
    let mut text = String::new();
    // short of what the view holds: a longer answer keeps its top in sight instead
    for i in 0..180 {
        text.push_str(if i % 10 == 9 { "word\n\n" } else { "word " });
        partial(&mut rt, &text);
    }
    let (area, row) = (bounds(&rt, "conversation"), bounds(&rt, "row-30"));
    assert!(row[3] <= area[3] + 0.5 && row[3] > area[3] - 40.0, "{row:?} in {area:?}");
    assert!(at_end(&rt));
    assert!(tree(&mut rt).contains("\"busy\""));
    live(&mut rt, 31, say(&text));
    assert!(!tree(&mut rt).contains("\"busy\""));
    assert!(bounds(&rt, "row-30")[3] <= area[3] + 0.5);
}

#[test]
fn scrolled_up_the_view_stays_while_text_comes() {
    let mut rt = window(long(30));
    partial(&mut rt, "first");
    wheel(&mut rt, 700.0);
    assert!(!at_end(&rt));
    let top = bounds(&rt, "conversation")[1];
    let first = (0..30).map(|i| format!("row-{i}")).find(|key| drawn(&rt, key) && bounds(&rt, key)[3] > top).expect("a row in view");
    let at = bounds(&rt, &first);
    let mut text = String::from("first");
    for _ in 0..50 {
        text.push_str(" and more\n\nand more");
        partial(&mut rt, &text);
    }
    live(&mut rt, 31, say(&text));
    assert_eq!(bounds(&rt, &first), at);
}

#[test]
fn the_users_new_message_brings_the_view_to_the_end() {
    let mut rt = window(long(30));
    wheel(&mut rt, 700.0);
    live(&mut rt, 31, start("sent from up here"));
    assert!(at_end(&rt));
    assert!(bounds(&rt, "said-30")[3] <= bounds(&rt, "conversation")[3] + 0.5);
}

#[test]
fn reading_the_start_of_a_message_being_written_it_grows_below() {
    let mut rt = window(long(3));
    let mut text = "line\n\n".repeat(60);
    partial(&mut rt, &text);
    wheel(&mut rt, 800.0);
    let at = bounds(&rt, "row-3");
    for _ in 0..20 {
        text.push_str("more\n\n");
        partial(&mut rt, &text);
    }
    assert_eq!(bounds(&rt, "row-3")[1], at[1]);
    live(&mut rt, 4, say(&text));
    assert_eq!(bounds(&rt, "row-3")[1], at[1]);
}

#[test]
fn a_button_brings_back_to_the_end() {
    let mut rt = window(long(30));
    assert!(!drawn(&rt, "latest"));
    wheel(&mut rt, 900.0);
    let [left, top, right, bottom] = bounds(&rt, "latest");
    rt.pointer_down((left + right) / 2.0, (top + bottom) / 2.0);
    rt.pointer_up((left + right) / 2.0, (top + bottom) / 2.0);
    draw(&mut rt);
    assert!(at_end(&rt) && !drawn(&rt, "latest"));
}

#[test]
fn the_scrollbar_counts_the_rows_never_drawn() {
    let mut rt = window(long(500));
    let [_, top, right, bottom] = bounds(&rt, "conversation");
    // beside the edge of the panel, which is pulled from 4 px inside
    rt.pointer_move(right - 7.0, bottom - 6.0);
    draw(&mut rt);
    rt.pointer_down(right - 7.0, bottom - 6.0);
    rt.pointer_move(right - 7.0, (top + bottom) / 2.0);
    draw(&mut rt);
    rt.pointer_up(right - 7.0, (top + bottom) / 2.0);
    draw(&mut rt);
    assert!((100..400).any(|i| drawn(&rt, &format!("row-{i}"))));
}

#[test]
fn another_conversation_is_shown_from_its_end() {
    let mut rt = window(long(40));
    wheel(&mut rt, 900.0);
    rt.update(|app, tx| app.show("b", tx));
    draw(&mut rt);
    assert!(!drawn(&rt, "row-0"), "nothing of the one left behind");
    server(&mut rt, log("b", long(40)));
    assert!(drawn(&rt, "row-39") && rt.scroll_at_bottom("feed-b") == Some(true));
}

#[test]
fn selected_text_is_copied_as_it_reads() {
    let mut rt = window(vec![say("Hello **bold** world"), start("what *I* asked"), say("```rust\nfn main() {\n    let x = 1;\n}\n```")]);
    assert_eq!(copy(&mut rt, "row-0", "row-0"), "Hello bold world");
    assert_eq!(copy(&mut rt, "said-1", "said-1"), "what I asked");
    assert_eq!(copy(&mut rt, "row-2", "row-2"), "fn main() {\n    let x = 1;\n}");
}

#[test]
fn a_selection_goes_across_messages() {
    let mut rt = window(vec![say("first answer"), start("then me"), say("last answer")]);
    let text = copy(&mut rt, "row-0", "row-2");
    assert_eq!(text.split('\n').filter(|line| !line.is_empty()).collect::<Vec<_>>(), ["first answer", "then me", "last answer"]);
}

/// Sixty-odd messages, one in three the user's, and what each reads as.
fn talk(count: usize) -> (Vec<Value>, Vec<String>) {
    (0..count)
        .map(|i| if i % 3 == 0 { (start(&format!("question {i}")), format!("question {i}")) } else { (say(&format!("Answer **{i}** is `here`.")), format!("Answer {i} is here.")) })
        .unzip()
}

fn lines(copied: &str) -> Vec<&str> {
    copied.split('\n').filter(|line| !line.is_empty()).collect()
}

fn key_of(row: usize) -> String {
    if row.is_multiple_of(3) { format!("said-{row}") } else { format!("row-{row}") }
}

/// Wheels up until the row is in view, whole.
fn up_to(rt: &mut Window, row: usize) {
    let key = key_of(row);
    for _ in 0..100 {
        if drawn(rt, &key) && bounds(rt, &key)[1] >= bounds(rt, "conversation")[1] {
            return;
        }
        wheel(rt, 300.0);
    }
    panic!("{key} never came into view");
}

/// Presses on the start of row `from`, holds the pointer under the conversation until row `to` has come into
/// view, and lets go at its end.
fn select_down(rt: &mut Window, from: usize, to: usize) {
    up_to(rt, from);
    let start = bounds(rt, &key_of(from));
    let inset = if from.is_multiple_of(3) { 13.0 } else { 1.0 };
    let [left, _, right, bottom] = bounds(rt, "conversation");
    rt.pointer_down(start[0] + inset, start[1] + 10.0);
    rt.pointer_move(start[0] + inset + 30.0, start[1] + 10.0);
    let key = key_of(to);
    let in_view = |rt: &Window| drawn(rt, &key) && bounds(rt, &key)[3] <= bounds(rt, "conversation")[3] - 20.0;
    for _ in 0..2000 {
        if in_view(rt) {
            break;
        }
        rt.pointer_move(f32::midpoint(left, right), bottom + 60.0);
        rt.frame(1.0 / 60.0);
    }
    assert!(in_view(rt), "holding under the conversation scrolls to {key}");
    // back inside, which stops the scroll, then onto the last character
    rt.pointer_move(f32::midpoint(left, right), bottom - 10.0);
    draw(rt);
    let end = bounds(rt, &key);
    let (x, y) = if to.is_multiple_of(3) { (end[2] - 13.0, end[3] - 10.0) } else { (right - 20.0, end[3] - 4.0) };
    rt.pointer_move(x, y);
    rt.pointer_up(x, y);
    draw(rt);
}

#[test]
fn a_selection_dragged_past_the_screen_copies_every_message_whole_and_in_order() {
    let (events, read) = talk(80);
    let mut rt = window(events);
    select_down(&mut rt, 3, 59);
    assert!(!drawn(&rt, "said-3"), "the first one is long gone from the screen");
    let text = copied(&mut rt);
    assert_eq!(lines(&text), read[3..=59]);
}

#[test]
fn a_long_selection_survives_text_arriving_at_the_end() {
    let (events, read) = talk(62);
    let mut rt = window(events);
    select_down(&mut rt, 3, 59);
    partial(&mut rt, "More is coming");
    partial(&mut rt, "More is coming.\n\n- and more\n- and more");
    live(&mut rt, 63, say("More is coming.\n\n- and more\n- and more"));
    live(&mut rt, 64, start("and a question"));
    assert!(at_end(&rt), "a message of the user's own brings the view down");
    assert_eq!(lines(&copied(&mut rt)), read[3..=59]);
}

fn press(rt: &mut Window, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    draw(rt);
}

fn find_in(rt: &mut Window, query: &str) {
    press(rt, Key::Command('f'), Mods::CMD);
    for letter in query.chars() {
        press(rt, Key::Text(letter.to_string()), Mods::default());
    }
}

fn enter(rt: &mut Window, shift: bool) {
    press(rt, Key::Enter, Mods { shift, ..Mods::default() });
}

/// What the bar says it found.
fn count(rt: &Window) -> String {
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some("found-count")).and_then(|status| status.text.map(|text| text.to_string())).unwrap_or_default()
}

fn tap(rt: &mut Window, key: &str) {
    let [left, top, right, bottom] = bounds(rt, key);
    rt.pointer_down(f32::midpoint(left, right), f32::midpoint(top, bottom));
    rt.pointer_up(f32::midpoint(left, right), f32::midpoint(top, bottom));
    draw(rt);
}

/// The rectangles marked in the conversation: left, top, right, bottom.
fn marks(rt: &Window) -> Vec<[f32; 4]> {
    rt.elements().iter().filter(|element| element.role == "mark").map(|element| element.rect).map(|[x, y, w, h]| [x, y, x + w, y + h]).collect()
}

fn inside(rt: &Window, key: &str) -> bool {
    let area = bounds(rt, "conversation");
    drawn(rt, key) && bounds(rt, key)[1] >= area[1] - 0.5 && bounds(rt, key)[3] <= area[3] + 0.5
}

/// How many times core finds `query` in texts as they read.
fn times(read: &[String], query: &str) -> usize {
    read.iter().map(|text| snowkite_core::state::thread::search::find(text, &snowkite_core::state::thread::search::fold_query(query)).len()).sum()
}

#[test]
fn every_match_of_every_row_is_counted_and_those_in_view_are_marked() {
    let (events, read): (Vec<_>, Vec<_>) = (0..200)
        .map(|i| {
            if i % 3 == 0 {
                (start(&format!("the question {i}")), format!("the question {i}"))
            } else {
                (say(&format!("Here is **the** answer {i}, then `other` things.")), format!("Here is the answer {i}, then other things."))
            }
        })
        .unzip();
    let mut rt = window(events);
    assert!(marks(&rt).is_empty());
    find_in(&mut rt, "the");
    let all = times(&read, "the");
    assert!(all > 400, "{all}");
    assert_eq!(count(&rt), format!("{all} of {all}"), "the latest is in view first");
    let area = bounds(&rt, "conversation");
    let seen = marks(&rt).into_iter().filter(|mark| mark[1] >= area[1] && mark[3] <= area[3]).count();
    let expected: usize = (0..200).filter(|i| inside(&rt, &key_of(*i))).map(|i| times(&read[i..=i], "the")).sum();
    assert!(expected > 10 && seen >= expected, "{seen} marks for {expected} matches in view");
}

#[test]
fn next_and_previous_go_to_matches_far_from_the_screen() {
    let mut events: Vec<Value> = long(300);
    events[2] = say("A zebra, early.");
    events[150] = start("another zebra in the middle");
    let mut rt = window(events);
    assert!(!drawn(&rt, "row-2"));
    find_in(&mut rt, "zebra");
    assert_eq!(count(&rt), "2 of 2");
    assert!(inside(&rt, "said-150"), "the latest one is brought into view");
    enter(&mut rt, false);
    assert_eq!(count(&rt), "1 of 2");
    assert!(inside(&rt, "row-2") && !marks(&rt).is_empty());
    enter(&mut rt, true);
    assert_eq!(count(&rt), "2 of 2");
    assert!(inside(&rt, "said-150"));
    tap(&mut rt, "found-previous");
    assert!(inside(&rt, "row-2"));
    tap(&mut rt, "found-next");
    assert!(inside(&rt, "said-150"));
}

#[test]
fn a_word_is_found_across_bold_and_code_and_without_its_accents() {
    let mut rt = window(vec![say("It is un**break**`able`."), say("| Un | Résumé |\n| --- | --- |\n| a | b |\n\n```\nresume()\n```"), start("**resume** as typed")]);
    find_in(&mut rt, "unbreakable");
    assert_eq!(count(&rt), "1 of 1");
    let row = bounds(&rt, "row-0");
    assert!(!marks(&rt).is_empty() && marks(&rt).iter().all(|mark| mark[1] >= row[1] - 2.0 && mark[3] <= row[3] + 2.0), "{:?} in {row:?}", marks(&rt));
    press(&mut rt, Key::Escape, Mods::default());
    find_in(&mut rt, "resume");
    assert_eq!(count(&rt), "3 of 3", "a header cell, code, and the user's own words");
    assert_eq!(marks(&rt).len(), 3);
    press(&mut rt, Key::Escape, Mods::default());
    find_in(&mut rt, "nowhere at all");
    assert_eq!(count(&rt), "No results");
    assert!(marks(&rt).is_empty());
}

#[test]
fn the_source_of_a_drawn_diagram_is_not_searched() {
    let mut rt = window(vec![say("```mermaid\ngraph TD\n  Start --> Finish\n```"), say("- item\n\n  ```mermaid\n  graph TD\n    Start --> Stop\n  ```\n\nthe graph after it")]);
    find_in(&mut rt, "graph");
    assert_eq!(count(&rt), "1 of 1");
    assert_eq!(marks(&rt).len(), 1);
}

#[test]
fn errors_commands_and_very_deep_messages_are_searched_too() {
    let act = json!({ "k": "act", "who": "chef", "id": "1", "tool": "Bash", "detail": "grep needle" });
    let failed = json!({ "k": "act_done", "who": "chef", "id": "1", "ok": false });
    let mut rt = window(vec![act, failed, json!({ "k": "error", "message": "no needle there" }), say(&format!("{}a deep needle", "> ".repeat(60)))]);
    find_in(&mut rt, "needle");
    assert_eq!(count(&rt), "3 of 3");
    assert_eq!(marks(&rt).len(), 3);
}

#[test]
fn what_arrives_is_counted_and_moves_nothing() {
    let mut events = long(60);
    events[5] = say("needle");
    let mut rt = window(events);
    find_in(&mut rt, "needle");
    let at = bounds(&rt, "row-5");
    assert!(inside(&rt, "row-5"));
    partial(&mut rt, "Another need");
    assert_eq!(count(&rt), "1 of 1");
    partial(&mut rt, "Another needle");
    assert_eq!(count(&rt), "1 of 2");
    live(&mut rt, 61, say("Another needle, and a needle."));
    assert_eq!(count(&rt), "1 of 3");
    live(&mut rt, 62, start("needle me"));
    assert_eq!(count(&rt), "1 of 4");
    assert_eq!(bounds(&rt, "row-5"), at, "not even a message of the user's own moves the view while searching");
}

#[test]
fn a_failed_command_above_leaves_the_same_match_in_view() {
    let act = json!({ "k": "act", "who": "chef", "id": "1", "tool": "Bash", "detail": "npm test" });
    let mut rt = window(vec![act, say("this one failed"), say("and this failed too")]);
    find_in(&mut rt, "failed");
    tap(&mut rt, "found-previous");
    assert_eq!(count(&rt), "1 of 2");
    // the command's line now says "1 failed": a match before the one in view
    live(&mut rt, 4, json!({ "k": "act_done", "who": "chef", "id": "1", "ok": false }));
    assert_eq!(count(&rt), "2 of 3");
}

#[test]
fn with_no_match_in_view_your_own_message_still_brings_the_view_down() {
    let mut rt = window(long(60));
    find_in(&mut rt, "zebra");
    assert_eq!(count(&rt), "No results");
    for _ in 0..10 {
        wheel(&mut rt, 300.0);
    }
    assert!(!at_end(&rt));
    live(&mut rt, 61, start("a zebra"));
    assert_eq!(count(&rt), "1 of 1");
    assert!(inside(&rt, "said-60"));
}

#[test]
fn opening_and_closing_the_bar_leaves_the_conversation_where_it_was() {
    let mut rt = window(long(30));
    wheel(&mut rt, 700.0);
    let top = bounds(&rt, "conversation")[1];
    let first = (0..30).map(|i| format!("row-{i}")).find(|key| drawn(&rt, key) && bounds(&rt, key)[3] > top).expect("a row in view");
    let at = bounds(&rt, &first);
    press(&mut rt, Key::Command('f'), Mods::CMD);
    let bar = bounds(&rt, "find");
    for letter in "zzz".chars() {
        press(&mut rt, Key::Text(letter.to_string()), Mods::default());
    }
    assert_eq!(count(&rt), "No results", "what is typed goes in the bar");
    // the bar takes its room at the top, as on the page
    assert_eq!(bounds(&rt, &first)[1], at[1] + bar[3] - bar[1]);
    tap(&mut rt, "found-close");
    assert!(!drawn(&rt, "query") && !drawn(&rt, "find"));
    assert_eq!(bounds(&rt, &first), at);
}

#[test]
fn the_shortcut_works_from_the_message_box_and_escape_closes() {
    let mut rt = window(vec![say("hello there")]);
    tap(&mut rt, "message");
    find_in(&mut rt, "hello");
    assert_eq!(count(&rt), "1 of 1");
    assert_eq!(rt.state.message_box.text("a"), "");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(!drawn(&rt, "query") && marks(&rt).is_empty());
    // and again, over the words already there, which the next letter replaces
    find_in(&mut rt, "hello");
    press(&mut rt, Key::Command('f'), Mods::CMD);
    press(&mut rt, Key::Text("t".into()), Mods::default());
    assert_eq!(count(&rt), "1 of 1", "\"t\" is in \"there\"");
}

#[test]
fn another_conversation_is_not_searched_with_the_words_of_the_last() {
    let mut rt = window(vec![say("needle")]);
    find_in(&mut rt, "needle");
    rt.update(|app, tx| app.act(tx, |desk| desk.select(Some("b"))));
    draw(&mut rt);
    assert!(!drawn(&rt, "query") && marks(&rt).is_empty());
    server(&mut rt, log("b", vec![say("needle")]));
    assert!(marks(&rt).is_empty());
}

/// Presses on the first row in view and drags under the conversation, the button still held.
fn hold_past_the_edge(rt: &mut Window, from: usize, frames: usize) {
    up_to(rt, from);
    let start = bounds(rt, &key_of(from));
    let [left, _, right, bottom] = bounds(rt, "conversation");
    rt.pointer_down(start[0] + 14.0, start[1] + 10.0);
    rt.pointer_move(start[0] + 44.0, start[1] + 10.0);
    for _ in 0..frames {
        rt.pointer_move(f32::midpoint(left, right), bottom + 60.0);
        rt.frame(1.0 / 60.0);
    }
}

/// The first row in view and where it is: what moves when something scrolls.
fn view_at(rt: &Window) -> Option<(usize, f32)> {
    let top = bounds(rt, "conversation")[1];
    (0..100).find(|i| drawn(rt, &key_of(*i)) && bounds(rt, &key_of(*i))[3] > top).map(|i| (i, bounds(rt, &key_of(i))[1]))
}

#[test]
fn text_arriving_while_the_selection_is_still_held_takes_nothing_from_it() {
    let (events, mut read) = talk(62);
    let mut rt = window(events);
    hold_past_the_edge(&mut rt, 3, 20);
    // still under the pointer, it may be taken in with the rest
    read.push("More is coming.".into());
    partial(&mut rt, "More is coming.");
    live(&mut rt, 63, say("More is coming."));
    let [left, _, right, bottom] = bounds(&rt, "conversation");
    rt.pointer_up(f32::midpoint(left, right), bottom + 60.0);
    draw(&mut rt);
    let text = copied(&mut rt);
    let got = lines(&text);
    assert!(got.len() > 20, "{got:?}");
    assert_eq!(got, read[3..3 + got.len()]);
}

#[test]
fn a_window_left_while_the_button_is_held_stops_scrolling() {
    let (events, _) = talk(99);
    let mut rt = window(events);
    hold_past_the_edge(&mut rt, 3, 20);
    rt.window_focus(false);
    draw(&mut rt);
    let at = view_at(&rt);
    for _ in 0..5 {
        draw(&mut rt);
    }
    assert_eq!(view_at(&rt), at, "nothing goes on by itself");
}

#[test]
fn a_server_that_goes_while_the_button_is_held_loses_nothing() {
    let (events, read) = talk(62);
    let mut rt = window(events);
    hold_past_the_edge(&mut rt, 3, 30);
    rt.update(|app, tx| app.hear(News::Gone, tx));
    draw(&mut rt);
    let [left, _, right, bottom] = bounds(&rt, "conversation");
    rt.pointer_up(f32::midpoint(left, right), bottom + 60.0);
    draw(&mut rt);
    let text = copied(&mut rt);
    assert!(lines(&text).len() > 20 && lines(&text) == read[3..3 + lines(&text).len()], "{text}");
}

#[test]
fn a_session_removed_while_the_button_is_held_leaves_no_selection_behind() {
    let (events, _) = talk(62);
    let mut rt = window(events);
    hold_past_the_edge(&mut rt, 3, 20);
    server(&mut rt, json!({ "t": "forgotten", "sessionId": "a" }));
    rt.update(|app, tx| app.show("b", tx));
    server(&mut rt, log("b", long(40)));
    assert_eq!(rt.scroll_at_bottom("feed-b"), Some(true), "nothing scrolls the next one");
    let [left, _, right, bottom] = bounds(&rt, "conversation");
    rt.pointer_up(f32::midpoint(left, right), bottom + 60.0);
    draw(&mut rt);
    assert_eq!(rt.scroll_at_bottom("feed-b"), Some(true));
    assert_eq!(copied(&mut rt), "");
}

#[test]
fn the_text_being_written_stays_while_the_server_is_gone_and_its_matches_come_back_with_it() {
    let mut rt = window(vec![say("needle")]);
    partial(&mut rt, "needle, needle");
    find_in(&mut rt, "needle");
    assert_eq!(count(&rt), "3 of 3");
    rt.update(|app, tx| app.hear(News::Gone, tx));
    draw(&mut rt);
    assert_eq!(count(&rt), "3 of 3");
    // a new connection says again what is still being written: the half from before goes
    server(&mut rt, json!({ "t": "hello", "sessions": [{ "id": "a", "name": "a", "title": "Work", "state": "wait" }] }));
    assert_eq!(count(&rt), "1 of 1");
    // what was asked again comes as a log
    server(&mut rt, json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 2, "ev": say("needle, needle") }] }));
    assert_eq!(count(&rt), "1 of 3");
}

#[test]
fn a_selection_stays_on_a_message_while_it_is_written() {
    let mut rt = window(vec![start("go")]);
    partial(&mut rt, "Keep these words.");
    assert_eq!(copy(&mut rt, "row-1", "row-1"), "Keep these words.");
    partial(&mut rt, "Keep these words.\n\nAnd more.");
    assert_eq!(copied(&mut rt), "Keep these words.");
    live(&mut rt, 2, say("Keep these words.\n\nAnd more. Done."));
    assert_eq!(copied(&mut rt), "Keep these words.");
}

#[test]
fn long_messages_of_the_user_and_errors_wrap_inside_the_conversation() {
    let long = "a long thought ".repeat(30);
    let path = "x".repeat(400);
    let rt = window(vec![start(&long), start(&path), json!({ "k": "error", "message": long })]);
    let area = bounds(&rt, "conversation");
    for key in ["said-0", "said-1", "row-2"] {
        let said = if key == "row-2" { bounds(&rt, "failed-2") } else { bounds(&rt, key) };
        assert!(said[3] - said[1] > 50.0, "{key} is on several lines: {said:?}");
        assert!(said[0] >= area[0] && said[2] <= area[2], "{key}: {said:?} in {area:?}");
    }
    assert!(bounds(&rt, "said-0")[0] > area[0] + 50.0, "the user's words are on the right");
}

#[test]
fn a_table_of_the_user_follows_the_window_both_ways() {
    let table = "| Part | What it does |\n| - | - |\n| first | It reads every line of the file and keeps the ones that say something new, in the order they came, so that nothing is read twice |";
    for (at, text) in [table.to_owned(), format!("> [!NOTE]\n> {}", table.replace('\n', "\n> "))].into_iter().enumerate() {
        let mut rt = window(vec![start(&text)]);
        let mut ends = |width: f32| {
            rt.set_viewport((width, 800.0), 1.0);
            draw(&mut rt);
            let (area, said) = (bounds(&rt, "conversation"), bounds(&rt, "said-0"));
            let cell = rt.elements().into_iter().rfind(|element| element.text.as_deref().is_some_and(|text| text.starts_with("It reads"))).expect("the cell").rect;
            assert!(said[0] >= area[0] && cell[0] + cell[2] <= said[2], "{at} at {width}: {cell:?} in {said:?} in {area:?}");
            cell[2]
        };
        let wide = ends(1180.0);
        assert!(ends(700.0) < wide - 50.0, "{at}: narrower");
        assert_eq!(ends(1180.0), wide, "{at}: as wide as before");
    }
}

#[test]
fn a_table_being_written_stays_in_the_conversation() {
    let mut rt = window(vec![start("go")]);
    let row = "| first | It reads every line of the file and keeps the ones that say something new | So that nothing is read twice when the same file comes again |\n";
    let mut text = "| Part | What it does | Why it is there |\n| - | - | - |\n".to_owned();
    for _ in 0..3 {
        text.push_str(row);
        partial(&mut rt, &text);
        let right = bounds(&rt, "conversation")[2];
        let cells: Vec<f32> =
            rt.elements().into_iter().filter(|element| element.text.as_deref().is_some_and(|text| text.starts_with("So that"))).map(|cell| cell.rect[0] + cell.rect[2]).collect();
        assert!(!cells.is_empty() && cells.iter().all(|end| *end <= right), "{cells:?} in {right}");
    }
}

#[test]
fn a_long_command_is_cut_and_its_counts_are_not() {
    let act = |id: &str| json!({ "k": "act", "who": "chef", "id": id, "tool": "Bash", "detail": "npm test --reporter=verbose ".repeat(20) });
    let rt = window(vec![act("1"), act("2"), json!({ "k": "act_done", "who": "chef", "id": "2", "ok": false })]);
    let (row, counts) = (bounds(&rt, "row-0"), bounds(&rt, "counts-0"));
    assert!(row[3] - row[1] < 40.0, "one line: {row:?}");
    assert!(counts[2] - counts[0] > 50.0 && counts[2] <= row[2] + 0.5, "{counts:?} in {row:?}");
}

#[test]
fn words_between_angle_brackets_are_shown_as_written() {
    let words = "Press <Enter> to get a Vec<String> and if a<b then c>d done";
    let tags = "<system-reminder>\nkeep me\n</system-reminder>";
    let mut rt = window(vec![say(words), say(tags)]);
    assert_eq!(copy(&mut rt, "row-0", "row-0"), words);
    assert_eq!(copy(&mut rt, "row-1", "row-1"), tags);
    partial(&mut rt, words);
    assert_eq!(copy(&mut rt, "row-2", "row-2"), words);
}

#[test]
fn text_nested_as_deep_as_anyone_can_write_it_does_not_end_the_program() {
    // as much stack as a window's thread has: a test's has 2 MiB, enough for a release build and not a debug one
    let window_thread = std::thread::Builder::new().stack_size(8 << 20);
    window_thread.spawn(nested_far_too_deep).expect("a thread").join().expect("no crash");
}

fn nested_far_too_deep() {
    let quotes = format!("{}deepest words", "> ".repeat(2000));
    let deep = [
        (0..800).map(|i| format!("{}- {i}\n", "  ".repeat(i))).collect(),
        format!("{}x{}", "**a ~~b ".repeat(3000), " c~~ d**".repeat(3000)),
        format!("{}x", "<ul><li>".repeat(2000)),
        format!("{}x", "> ".repeat(5000)),
        format!("{}x", "1. - ".repeat(3000)),
        format!("{}x", "[^a]: ".repeat(5000)),
        quotes.clone(),
    ];
    let mut rt = window(vec![start("go")]);
    let mut seq = 1;
    for text in &deep {
        partial(&mut rt, text);
        seq += 1;
        live(&mut rt, seq, say(text));
        // one too long to fit stays where it is read from
        rt.update(|_, tx| tx.scroll_to_bottom("feed-a"));
        draw(&mut rt);
        assert!(drawn(&rt, &format!("row-{}", seq - 1)));
    }
    assert!(tree(&mut rt).contains("deepest words"));
}

#[test]
fn what_is_nested_too_deep_to_read_as_blocks_is_shown_as_written() {
    let quotes = format!("{}deepest words", "> ".repeat(60));
    let lists: String = (0..45).map(|i| format!("{}- {i}\n", "  ".repeat(i))).collect();
    let nested: String = (0..4).map(|i| format!("{}- level **{i}**\n", "  ".repeat(i))).collect();
    let mut rt = window(vec![say(&nested)]);
    assert!(!copy(&mut rt, "row-0", "row-0").contains('*'), "a nested list is still a list");
    for (deep, last) in [(lists, "- 44"), (quotes, "deepest words")] {
        let mut rt = window(vec![say(&deep)]);
        // there are words to read, with room for them
        let width = rt.elements().iter().find(|e| e.text.as_deref().is_some_and(|text| text.contains(last))).map(|e| e.rect[2]);
        assert!(width.is_some_and(|width| width > 300.0), "{width:?}");
        assert!(tree(&mut rt).contains(last));
    }
}

#[test]
fn the_accessibility_tree_holds_the_words_and_roles_of_what_is_shown() {
    let events = vec![
        start("please look at the gate"),
        json!({ "k": "act", "who": "chef", "id": "1", "tool": "Bash", "detail": "npm test" }),
        say("## A title\n\nThe **gate** is open.\n\n- first item\n\n| Name | Size |\n| --- | --- |\n| core | small |\n\n```sh\nls -l\n```"),
        json!({ "k": "error", "message": "the line was cut" }),
    ];
    let mut rt = window(events);
    partial(&mut rt, "Still writing this");
    let tree = tree(&mut rt);
    for words in ["please look at the gate", "Ran npm test", "A title", "gate", "first item", "core", "ls -l", "the line was cut", "Still writing this"] {
        assert!(tree.contains(words), "{words} is not in {tree}");
    }
    for role in ["article", "heading", "list", "list-item", "table", "column-header", "cell", "code"] {
        assert!(tree.contains(&format!("\"{role}\"")), "no {role} in {tree}");
    }
    assert!(!tree.contains("**gate**"), "{tree}");
}

#[test]
fn a_mermaid_block_is_drawn_and_not_shown_as_its_source() {
    let mut rt = window(vec![say("```mermaid\ngraph TD\n  Start --> Finish\n```")]);
    let tree = tree(&mut rt);
    // drawn as a figure with its boxes named; the source is only its description
    for words in ["\"figure\"", "\"name\":\"Start\"", "\"name\":\"Finish\""] {
        assert!(tree.contains(words), "{words} is not in {tree}");
    }
}

#[test]
fn only_web_links_open() {
    let links = ["file:///etc/hosts", "javascript:alert(1)", "vscode://open", "/relative", "https://example.com/a", "HTTP://example.com/b"];
    let mut rt = window(links.iter().map(|url| say(&format!("[go]({url})"))).collect());
    for (i, url) in links.iter().enumerate() {
        let row = bounds(&rt, &format!("row-{i}"));
        rt.pointer_down(row[0] + 5.0, row[1] + 10.0);
        rt.pointer_up(row[0] + 5.0, row[1] + 10.0);
        draw(&mut rt);
        // the first four open nothing
        let opened = rt.take_url_requests();
        assert_eq!(opened.first().map(|url| url.to_lowercase()), (i >= 4).then(|| url.to_lowercase()), "{url}");
    }
}

#[test]
fn a_page_opens_beside_the_conversation_and_in_the_browser_with_the_modifier() {
    let url = "https://claude.ai/artifact/abc";
    let other = "https://claude.ai/artifact/def";
    let mut rt = window(vec![
        json!({ "k": "artifact", "who": "chef", "title": "The plan", "url": url, "stored": format!("{}.html", "a".repeat(64)) }),
        say(&format!("[read it]({url})")),
        say(&format!("[no copy]({other})")),
    ]);
    let press = |rt: &mut Window, row: &str, cmd: bool| {
        let [left, top, ..] = bounds(rt, row);
        rt.physical_input(rune::PhysicalInput::Modifiers(Mods { cmd, ..Mods::default() }));
        rt.pointer_down(left + 5.0, top + 10.0);
        rt.pointer_up(left + 5.0, top + 10.0);
        rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
        draw(rt);
        rt.take_url_requests().iter().map(|url| url.as_str().to_owned()).collect::<Vec<_>>()
    };
    let beside = |rt: &Window| rt.state.state.desk.ui().pages.get("a").cloned();
    let title = rt.elements().into_iter().find_map(|element| element.key.filter(|key| key.ends_with("-page-link"))).expect("the title");
    for place in [title.rsplit('/').next().unwrap(), "row-1"] {
        assert_eq!(press(&mut rt, place, true), [url], "{place}");
        assert_eq!(beside(&rt), None, "{place}");
    }
    assert!(press(&mut rt, "row-2", false).is_empty(), "without a copy too");
    assert_eq!(beside(&rt).as_deref(), Some(other));
    assert!(press(&mut rt, "row-1", false).is_empty());
    assert_eq!(beside(&rt).as_deref(), Some(url));
    rt.update(|app, tx| app.act(tx, |desk| desk.show_page("a", other)));
    draw(&mut rt);
    assert!(press(&mut rt, title.rsplit('/').next().unwrap(), false).is_empty(), "the title");
    assert_eq!(beside(&rt).as_deref(), Some(url));
}

#[test]
fn copy_works_after_the_focus_was_elsewhere_and_on_an_error() {
    let mut rt = window(vec![start("my own words"), say("the answer"), json!({ "k": "error", "message": "cut" })]);
    assert_eq!(copy(&mut rt, "said-0", "said-0"), "my own words");
    assert_eq!(copy(&mut rt, "row-2", "row-2"), "cut");
    assert_eq!(copy(&mut rt, "row-1", "row-1"), "the answer");
}

#[test]
fn an_element_of_a_page_is_a_card_in_the_message_without_the_words_for_the_agent() {
    let intro = snowkite_core::state::thread::elements::PAGE_ELEMENT_FR;
    let told = format!("{intro}\n\n```json\n{{\"picture\":2,\"tag\":\"button\",\"attributes\":{{\"id\":\"pay\"}}}}\n```");
    let pictures = ["a", "b"].map(|name| format!("{}.png", name.repeat(64)));
    let mut rt = window(vec![json!({ "k": "start", "text": format!("{told}\n\nMake it blue"), "images": pictures }), json!({ "k": "start", "text": told })]);
    draw(&mut rt);
    let tree = tree(&mut rt);
    assert!(tree.contains("button#pay") && tree.contains("Make it blue"), "{tree}");
    assert!(!tree.contains("instructions") && !tree.contains("attributes"), "{tree}");
    let [left, _, right, bottom] = bounds(&rt, "said-0");
    rt.pointer_down(left + 13.0, bottom - 18.0);
    rt.pointer_move(right - 13.0, bottom - 14.0);
    rt.pointer_up(right - 13.0, bottom - 14.0);
    draw(&mut rt);
    assert_eq!(copied(&mut rt), "Make it blue", "under the card");
}

fn act(id: &str, tool: &str, detail: &str) -> Value {
    json!({ "k": "act", "who": "chef", "id": id, "tool": tool, "detail": detail })
}

fn done(id: &str, ok: bool) -> Value {
    json!({ "k": "act_done", "who": "chef", "id": id, "ok": ok })
}

/// One of every kind of row, "needle" in each text of its own that a search reads.
fn every_kind() -> Vec<Value> {
    let stored = |end: &str| format!("{}.{end}", "a".repeat(64));
    vec![
        json!({ "k": "start", "text": "needle **asked**", "images": [stored("png")], "files": [
            { "id": "1111111111111111/needle.pdf", "name": "needle.pdf", "size": 2_300_000 },
            { "id": "1111111111111111/a.png", "name": "a.png", "size": 9 },
            { "id": "1111111111111111/a.mp4", "name": "a.mp4", "size": 9 },
            { "id": "1111111111111111/a.mp3", "name": "a.mp3", "size": 9 },
            { "id": "1111111111111111/a.bin", "name": "a.bin", "size": 9 },
        ] }),
        json!({ "k": "peer", "from": "Margot", "text": "a needle of mine" }),
        act("c1", "Read", "needle.ts"),
        json!({ "k": "act_done", "who": "chef", "id": "c1", "ok": true, "output": { "lines": ["x"], "total": 120, "read": true } }),
        say("an answer with a needle and [a link](https://example.com/a)"),
        act("c2", "Bash", "one"),
        done("c2", true),
        act("c3", "Write", "two"),
        json!({ "k": "diff", "who": "chef", "id": "c3", "diff": { "path": "two", "created": true, "added": 3, "removed": 1, "hunks": [] } }),
        done("c3", true),
        act("c4", "mcp__browser__go", "three"),
        done("c4", false),
        json!({ "k": "hire", "id": "s1", "type": "x", "name": "Mila", "task": "Looks for a needle", "prompt": "Find the needle" }),
        json!({ "k": "say", "who": "s1", "text": "said by the agent" }),
        json!({ "k": "act", "who": "s1", "id": "k1", "tool": "Grep", "detail": "hay" }),
        json!({ "k": "report", "who": "s1", "text": "the needle is **found**" }),
        json!({ "k": "leave", "who": "s1", "ok": true }),
        json!({ "k": "peer", "from": "Mila", "text": "half way\nneedle soon", "subagent": "s1" }),
        json!({ "k": "ask", "who": "chef", "requestId": "r1", "tool": "Bash", "detail": "rm needle" }),
        json!({ "k": "ask_done", "requestId": "r1", "allow": false }),
        json!({ "k": "ask", "who": "chef", "requestId": "r2", "tool": "AskUserQuestion", "detail": "which needle", "questions": [] }),
        json!({ "k": "end", "ok": true, "text": "", "ms": 42_000 }),
        json!({ "k": "shell", "id": "h1", "command": "echo needle" }),
        json!({ "k": "shell_done", "id": "h1", "code": 1, "output": "needle", "ms": 9 }),
        json!({ "k": "files", "who": "chef", "caption": "a needle for you", "files": [
            { "title": "needle.md", "stored": stored("md"), "size": 15 },
            { "title": "needle.zip", "stored": stored("zip"), "size": 15 },
            { "title": "needle.gone", "size": 15 },
        ] }),
        json!({ "k": "files", "who": "chef", "files": [{ "title": "a.png", "stored": stored("png"), "size": 9, "image": true }, { "title": "b.png", "stored": stored("png"), "size": 9, "image": true }] }),
        json!({ "k": "files", "who": "s1", "files": [{ "title": "s.png", "stored": stored("png"), "size": 9, "image": true }] }),
        json!({ "k": "files", "who": "chef", "files": [{ "title": "needle.html", "stored": stored("html"), "size": 9, "page": true }] }),
        json!({ "k": "files", "who": "chef", "files": [{ "title": "needle.mp4", "stored": stored("mp4"), "size": 9, "video": true }] }),
        json!({ "k": "files", "who": "chef", "files": [{ "title": "a.mp3", "stored": stored("mp3"), "size": 9 }] }),
        json!({ "k": "files", "who": "chef", "files": [{ "title": "made.png", "stored": stored("png"), "size": 9, "image": true }], "generated": { "by": "codex", "prompt": "a cat" } }),
        json!({ "k": "hire", "id": "w", "type": "image", "name": "Codex", "task": "a cat", "worker": "codex" }),
        json!({ "k": "artifact", "who": "chef", "title": "The needle plan", "url": "https://claude.ai/artifact/abc", "stored": stored("html") }),
        json!({ "k": "branch", "what": "merged", "branch": "try", "base": "main" }),
        json!({ "k": "compact", "auto": true, "before": 150_000, "after": 20_000 }),
        json!({ "k": "note", "text": "a needle noted" }),
        json!({ "k": "error", "message": "no needle" }),
        json!({ "k": "end", "ok": false, "text": "", "ms": 3000 }),
        json!({ "k": "end", "ok": false, "stopped": true, "text": "", "ms": 3000 }),
    ]
}

fn prefer(rt: &mut Window, mut preferences: Value) {
    preferences["language"] = json!("en");
    server(rt, json!({ "t": "preferences", "preferences": preferences }));
}

/// The keys of the rows built.
fn rows(rt: &Window) -> Vec<String> {
    let last = |path: &str| path.rsplit('/').next().unwrap_or_default().to_owned();
    rt.elements()
        .iter()
        .filter(|element| element.path.contains("/rows/"))
        .filter_map(|element| element.key.as_ref())
        .map(|key| last(key))
        .filter(|key| key.starts_with("row-"))
        .collect()
}

/// From one end to the other and back.
fn scroll_through(rt: &mut Window) {
    for up in [350.0, -350.0] {
        for _ in 0..25 {
            wheel(rt, up);
            assert!(!rows(rt).is_empty());
        }
    }
}

#[test]
fn every_kind_of_row_is_drawn_in_both_looks_and_each_call_alone_or_not() {
    let mut rt = window(every_kind());
    for preferences in [json!({}), json!({ "terminalThread": true }), json!({ "detailedActions": true, "timestamps": true, "timeFormat": "24h" }), json!({ "turnDuration": false })]
    {
        prefer(&mut rt, preferences);
        rt.update(|app, tx| {
            app.look
                .choose(crate::theme::Choice { terminal_thread: app.state.store.preferences().and_then(|own| own.terminal_thread) == Some(true), ..app.look.choice().clone() }, tx);
        });
        draw(&mut rt);
        scroll_through(&mut rt);
    }
}

#[test]
fn every_word_a_search_counts_is_marked_where_it_is_shown() {
    let mut rt = window(every_kind());
    find_in(&mut rt, "needle");
    let all: usize = count(&rt).split(' ').next_back().and_then(|all| all.parse().ok()).expect("a count");
    assert_eq!(all, every_kind().iter().map(|event| event.to_string().matches("needle").count()).sum::<usize>() - 2, "all but the address of the file and the agent's own task");
    // one after the other, each is on the screen, what was folded unfolded
    for at in (1..=all).rev() {
        assert_eq!(count(&rt), format!("{at} of {all}"));
        let found = rt.elements().into_iter().find(|element| element.key.as_deref() == Some("found")).map(|element| element.rect);
        let area = bounds(&rt, "conversation");
        let [_, y, _, h] = found.unwrap_or_else(|| panic!("match {at} is not marked"));
        assert!(y >= area[1] - 1.0 && y + h <= area[3] + 1.0, "match {at} is out of sight: {y} in {area:?}");
        enter(&mut rt, true);
    }
}

#[test]
fn a_run_of_calls_opens_on_them_and_folds_again() {
    let mut rt = window(every_kind());
    let key = |rt: &Window| rt.elements().iter().filter_map(|element| element.key.clone()).find(|key| key.ends_with("-run"));
    for _ in 0..30 {
        if key(&rt).is_some_and(|key| inside(&rt, &key)) {
            break;
        }
        wheel(&mut rt, 200.0);
    }
    let run = key(&rt).expect("the run");
    assert!(tree(&mut rt).contains("3 actions") && !tree(&mut rt).contains("browser - go (MCP) three"));
    tap(&mut rt, &run);
    let open = tree(&mut rt);
    for said in ["Ran one", "Created two +3 −1", "browser - go (MCP) three failed"] {
        assert!(open.contains(said), "{said} is not in {open}");
    }
    assert!(inside(&rt, &run), "its line stays in view");
    tap(&mut rt, &run);
    assert!(!tree(&mut rt).contains("Created two"));
}

#[test]
fn a_thread_of_an_agent_opens_from_its_line_and_the_conversation_comes_back() {
    let mut rt = window(vec![
        json!({ "k": "hire", "id": "s1", "type": "x", "name": "Mila", "task": "Reads", "prompt": "Read every test" }),
        json!({ "k": "say", "who": "s1", "text": "Reading them." }),
        say("I wait for her."),
        json!({ "k": "report", "who": "s1", "text": "Three are slow." }),
    ]);
    assert!(!tree(&mut rt).contains("Reading them."));
    tap(&mut rt, "row-0-agent");
    let agent = tree(&mut rt);
    for said in ["Its task", "Read every test", "Reading them.", "Its report", "Three are slow."] {
        assert!(agent.contains(said), "{said} is not in {agent}");
    }
    assert!(!agent.contains("I wait for her."));
    assert_eq!(rt.elements().iter().filter(|element| element.text.as_deref() == Some("Read every test")).count(), 1);
    // it goes on living while it is read
    server(&mut rt, json!({ "t": "partial", "sessionId": "a", "who": "s1", "text": "One more" }));
    assert!(tree(&mut rt).contains("One more"));
    live(&mut rt, 5, json!({ "k": "say", "who": "s1", "text": "One more thing." }));
    assert!(tree(&mut rt).contains("One more thing."));
    find_in(&mut rt, "one more");
    assert_eq!(count(&rt), "1 of 1");
    assert!(tree(&mut rt).contains(snowkite_core::words::t().focus.panel_chat), "the way back says what the page says");
    tap(&mut rt, "thread-back");
    assert!(tree(&mut rt).contains("I wait for her."));
    assert_eq!(count(&rt), "No results", "the bar stays, on what is read now");
}

/// By the button of the agents, or in the panel beside where there is room for it.
fn choose_agent(rt: &mut Window, id: &str) {
    let line = format!("agents-a-row-{id}");
    if !drawn(rt, &line) {
        let list = if drawn(rt, "agents-a-trigger") { "agents-a-trigger" } else { "work-a-agents" };
        tap(rt, list);
    }
    tap(rt, &line);
}

#[test]
fn an_agent_chosen_in_the_tabs_is_searched_in_its_own_thread_and_the_one_chosen_here_gives_way() {
    let hire = |id: &str, name: &str| json!({ "k": "hire", "id": id, "type": "x", "name": name, "task": "Reads", "prompt": "" });
    let told = |id: &str, text: &str| json!({ "k": "say", "who": id, "text": text });
    let mut rt = window(vec![hire("s1", "Mila"), hire("s2", "Theo"), told("s1", "from Mila"), told("s2", "needle of Theo"), say("needle here"), say("needle there")]);
    tap(&mut rt, "row-0-agent");
    assert!(tree(&mut rt).contains("from Mila"));
    choose_agent(&mut rt, "s2");
    assert!(tree(&mut rt).contains("needle of Theo") && !tree(&mut rt).contains("from Mila"));
    find_in(&mut rt, "needle");
    assert_eq!(count(&rt), "1 of 1");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(!drawn(&rt, "query"));
    assert!(super::shown_agent(&rt.state, "a").is_none(), "the conversation is what comes back");
}

/// Writes a message too long to fit, a line at a time.
fn write_long(rt: &mut Window, line: &str) {
    for lines in 1..=50 {
        partial(rt, &format!("{line}\n\n").repeat(lines));
    }
}

#[test]
fn a_long_answer_is_held_at_its_start_after_one_that_was_stopped_midway() {
    let mut rt = window(long(10));
    live(&mut rt, 11, start("go"));
    write_long(&mut rt, "first");
    assert!(!at_end(&rt));
    // stopped: the turn ends and the message is never said
    live(&mut rt, 12, json!({ "k": "end", "ok": true, "stopped": true, "text": "", "ms": 100 }));
    live(&mut rt, 13, start("again"));
    assert!(at_end(&rt));
    write_long(&mut rt, "second");
    assert!(!at_end(&rt), "the second one is held too");
    let writing = rt.elements().iter().filter(|element| element.text.as_deref() == Some("second")).map(|element| element.rect[1]).fold(f32::MAX, f32::min);
    assert!((writing - bounds(&rt, "conversation")[1]).abs() < 30.0, "from its start: {writing}");
}

#[test]
fn what_is_opened_while_searching_is_searched_and_what_is_folded_no_longer() {
    let section = "<details><summary>More</summary>\n\nzebra inside\n\n</details>";
    let mut events = vec![say("intro"), act("1", "Bash", "first zebra"), done("1", true), act("2", "Bash", "second zebra"), done("2", true), say(section)];
    events.extend((0..4).map(|i| say(&format!("after {i}"))));
    let mut rt = window(events);
    find_in(&mut rt, "zebra");
    assert_eq!(count(&rt), "No results");
    let button = |rt: &Window, end: &str| rt.elements().iter().filter_map(|element| element.key.clone()).find(|key| key.ends_with(end)).expect("a button");
    let run = button(&rt, "-run");
    tap(&mut rt, &run);
    assert_eq!((count(&rt).as_str(), marks(&rt).len()), ("2 of 2", 2));
    let more = button(&rt, "-section-0");
    tap(&mut rt, &more);
    assert_eq!((count(&rt).split(' ').next_back(), marks(&rt).len()), (Some("3"), 3));
    tap(&mut rt, &run);
    assert_eq!((count(&rt).as_str(), marks(&rt).len()), ("1 of 1", 1));
}

#[test]
fn the_search_stays_open_from_a_conversation_to_the_thread_of_an_agent_and_back() {
    let mut rt = window(every_kind());
    find_in(&mut rt, "agent");
    let there = |rt: &Window| (drawn(rt, "query"), rt.state.state.desk.ui().search_open, rt.state.thread.views.values().filter(|view| view.find.is_some()).count());
    let whole = count(&rt);
    rt.update(|app, _| super::show_agent(app, "a", Some("s1")));
    draw(&mut rt);
    assert_eq!((there(&rt), count(&rt).as_str()), ((true, true, 1), "1 of 1"), "the same words, in this thread");
    tap(&mut rt, "query");
    press(&mut rt, Key::End, Mods::default());
    press(&mut rt, Key::Text("s".into()), Mods::default());
    assert_eq!(count(&rt), "No results");
    press(&mut rt, Key::Backspace, Mods::default());
    tap(&mut rt, "thread-back");
    assert_eq!((there(&rt), count(&rt)), ((true, true, 1), whole.clone()));
    // from the tabs too, whose screen says nothing of it
    choose_agent(&mut rt, "s1");
    assert_eq!((there(&rt), count(&rt).as_str()), ((true, true, 1), "1 of 1"));
    // closed there, it is closed
    tap(&mut rt, "found-close");
    assert_eq!(there(&rt), (false, false, 0));
}

#[test]
fn a_message_that_heads_the_turn_and_an_old_log_let_go_of_move_nothing_that_is_read() {
    let events: Vec<Value> = (0..3000).map(|i| if i == 2900 { json!({ "k": "end", "ok": true, "text": "", "ms": 1 }) } else { say(&format!("message {i}")) }).collect();
    let mut rt = window(events);
    wheel(&mut rt, 900.0);
    let top = bounds(&rt, "conversation")[1];
    let read = rows(&rt).into_iter().find(|key| bounds(&rt, key)[1] > top).expect("a row in view");
    let at = bounds(&rt, &read);
    let words = |rt: &Window| {
        let [x, y, right, bottom] = at;
        rt.elements()
            .iter()
            .filter_map(|element| element.text.as_ref().filter(|_| element.rect[0] >= x && element.rect[0] < right && element.rect[1] >= y - 1.0 && element.rect[1] < bottom))
            .map(ToString::to_string)
            .collect::<String>()
    };
    let said = words(&rt);
    assert!(said.starts_with("message "), "{said}");
    // told at the head of the turn, above what is read
    live(&mut rt, 3001, json!({ "k": "peer", "from": "Margot", "text": "hello" }));
    assert_eq!((bounds(&rt, &read), words(&rt)), (at, said.clone()));
    // the log lets go of its first events, and so does the thread
    rt.update(|app, tx| {
        for seq in 3002..=3760 {
            let event = json!({ "t": "ev", "sessionId": "a", "seq": seq, "ev": say("more") });
            app.hear(News::Message(Box::new(protocol::parse(&event.to_string()).expect("a message"))), tx);
        }
    });
    draw(&mut rt);
    assert!(rt.state.state.rows("a").len() < 3100, "{}", rt.state.state.rows("a").len());
    assert_eq!((bounds(&rt, &read), words(&rt)), (at, said));
}

#[test]
fn an_answer_too_long_to_fit_is_read_from_its_start_and_what_comes_is_counted() {
    let mut rt = window(long(10));
    let mut text = String::new();
    for _ in 0..80 {
        text.push_str("a line\n\n");
        partial(&mut rt, &text);
    }
    let area = bounds(&rt, "conversation");
    let written = bounds(&rt, "row-10");
    assert!((written[1] - area[1]).abs() < 20.0 && written[3] > area[3], "{written:?} in {area:?}");
    assert!(drawn(&rt, "latest"));
    live(&mut rt, 11, say(&text));
    assert_eq!(bounds(&rt, "row-10")[1], written[1]);
    assert!(!tree(&mut rt).contains("new message"), "it was being read: it is no news");
    live(&mut rt, 12, say("and this"));
    live(&mut rt, 13, act("1", "Bash", "ls"));
    assert!(tree(&mut rt).contains("1 new message"), "what is said counts, an action does not");
    tap(&mut rt, "latest");
    assert!(at_end(&rt) && !drawn(&rt, "latest"));
    // followed again
    live(&mut rt, 14, say("the last"));
    assert!(at_end(&rt));
    // and one gone back down to, while it is written, too
    for lines in 30..45 {
        partial(&mut rt, &"a line\n\n".repeat(lines));
    }
    assert!(!at_end(&rt));
    tap(&mut rt, "latest");
    partial(&mut rt, &"a line\n\n".repeat(60));
    assert!(at_end(&rt));
}

fn show_three(rt: &mut Window) {
    let sessions: Vec<Value> = ["a", "b", "c"].iter().map(|id| json!({ "id": id, "name": id, "title": id, "state": "wait" })).collect();
    server(rt, json!({ "t": "hello", "sessions": sessions }));
    for id in ["b", "c"] {
        rt.update(|app, tx| app.show_beside(id, tx));
        draw(rt);
    }
    for id in ["a", "b", "c"] {
        let said = (0..40).map(|i| say(&format!("{id} says {i}\n\nneedle {id}"))).collect();
        server(rt, log(id, said));
    }
}

#[test]
fn three_sessions_side_by_side_each_keep_their_place_their_search_and_their_selection() {
    let mut rt = window(vec![]);
    show_three(&mut rt);
    let middle = |rt: &Window, id: &str| {
        let [x, y, w, h] = rt.presented(&format!("s-{id}")).expect("a column").0;
        (x + w / 2.0, y + h / 2.0)
    };
    let scroll = |rt: &mut Window, id: &str, up: f32| {
        let (x, y) = middle(rt, id);
        rt.wheel(x, y, up);
        draw(rt);
    };
    scroll(&mut rt, "a", 500.0);
    scroll(&mut rt, "b", 1000.0);
    let ends = |rt: &Window| ["a", "b", "c"].map(|id| rt.scroll_at_bottom(&format!("feed-{id}")).expect("a list"));
    assert_eq!(ends(&rt), [false, false, true]);
    let place = |rt: &Window, id: &str| rt.scroll_offset_f64(&format!("feed-{id}")).expect("a list");
    let (a, b) = (place(&rt, "a"), place(&rt, "b"));
    // a search in the first, another in the second
    for (id, words) in [("a", "needle a"), ("b", "says 1")] {
        rt.update(|app, tx| app.show(id, tx));
        find_in(&mut rt, words);
    }
    let counts = |rt: &Window| -> Vec<String> {
        rt.elements().iter().filter(|element| element.key.as_deref() == Some("found-count")).filter_map(|element| element.text.as_ref().map(ToString::to_string)).collect()
    };
    let mut told = counts(&rt);
    told.sort();
    assert_eq!(told, ["11 of 11", "40 of 40"]);
    assert_ne!((place(&rt, "a"), place(&rt, "b")), (a, b), "each went to its own match");
    let (a, b) = (place(&rt, "a"), place(&rt, "b"));
    // text for the third moves none of the two, and the third follows its end
    for i in 0..5 {
        server(&mut rt, json!({ "t": "ev", "sessionId": "c", "seq": 41 + i, "ev": say("more for c") }));
    }
    assert_eq!((place(&rt, "a"), place(&rt, "b"), ends(&rt)[2]), (a, b, true));
    // what is selected in the third stays there while the first is written to
    let row = rt.elements().into_iter().filter(|element| element.text.as_deref() == Some("more for c")).map(|element| element.rect).next_back().expect("a row of c");
    rt.pointer_down(row[0] + 1.0, row[1] + 4.0);
    rt.pointer_move(row[0] + 30.0, row[1] + 6.0);
    rt.pointer_move(row[0] + row[2] - 1.0, row[1] + row[3] - 4.0);
    rt.pointer_up(row[0] + row[2] - 1.0, row[1] + row[3] - 4.0);
    draw(&mut rt);
    server(&mut rt, json!({ "t": "ev", "sessionId": "a", "seq": 41, "ev": say("for a") }));
    assert_eq!(copied(&mut rt), "more for c");
}

#[test]
fn a_selection_over_several_messages_copies_its_links_with_their_addresses() {
    let mut rt = window(vec![say("see [the notes](https://example.com/notes) first"), say("then the rest")]);
    assert_eq!(copy(&mut rt, "row-0", "row-1"), "see [the notes](https://example.com/notes) first\n\nthen the rest");
}

#[test]
fn what_is_selected_is_copied_at_once_when_the_settings_say_so_and_told_by_the_pointer() {
    let mut rt = window(vec![say("copy these words")]);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let select = |rt: &mut Window| {
        let row = bounds(rt, "row-0");
        rt.pointer_down(row[0] + 1.0, row[1] + 6.0);
        rt.frame(1.0 / 60.0);
        rt.pointer_move(row[0] + 40.0, row[3] - 6.0);
        rt.frame(1.0 / 60.0);
        rt.pointer_move(row[0] + 300.0, row[3] - 6.0);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(row[0] + 300.0, row[3] - 6.0);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
    };
    select(&mut rt);
    assert!(clipboard.text().is_none() && !drawn(&rt, "copied"));
    prefer(&mut rt, json!({ "copyOnSelect": true }));
    // a press on what is selected would carry it: elsewhere first
    tap(&mut rt, "conversation");
    select(&mut rt);
    assert_eq!(clipboard.text().map(|text| text.to_string()).as_deref(), Some("copy these words"));
    assert!(drawn(&rt, "copied"));
    assert!(rt.next_wake().is_some(), "it goes away by itself");
    draw(&mut rt);
    assert!(!drawn(&rt, "copied"));
}

#[test]
fn a_session_at_work_says_what_it_does_and_for_how_long_until_it_writes() {
    let mut rt = window(vec![start("go"), act("1", "Bash", "ls")]);
    let working = |state: &str| json!({ "t": "session", "session": { "id": "a", "name": "a", "title": "Work", "state": state } });
    assert!(!drawn(&rt, "working"));
    server(&mut rt, working("work"));
    assert!(tree(&mut rt).contains(" · Bash"));
    assert!(rt.next_wake().is_some(), "the time goes on");
    partial(&mut rt, "Here");
    assert!(!drawn(&rt, "working"));
    live(&mut rt, 3, say("Here it is."));
    assert!(tree(&mut rt).contains(" · thinking"));
    // it waits for the user, then it is over
    server(&mut rt, working("perm"));
    assert!(!drawn(&rt, "working"));
    server(&mut rt, json!({ "t": "session", "session": { "id": "a", "name": "a", "title": "Work", "state": "work", "compacting": "auto" } }));
    assert!(tree(&mut rt).contains("Auto-compacting"));
    server(&mut rt, working("wait"));
    assert!(!drawn(&rt, "working"));
}

#[test]
fn a_conversation_not_come_yet_or_with_nothing_in_it_says_so() {
    let mut rt = window(vec![]);
    assert!(tree(&mut rt).contains("No messages. Send the first one."));
    rt.update(|app, tx| app.show("b", tx));
    draw(&mut rt);
    assert!(drawn(&rt, "feed-loading"));
    server(&mut rt, log("b", vec![say("here")]));
    assert!(!drawn(&rt, "feed-loading") && rt.find("s-b/feed/feed-body/feed-over").is_none());
}

#[test]
fn the_search_of_everything_opens_the_bar_on_its_words_even_before_the_conversation_is_there() {
    let mut rt = window(vec![]);
    rt.update(|app, tx| {
        app.act(tx, |desk| {
            desk.select(Some("b"));
            desk.open_search(true, "part 3");
        });
    });
    draw(&mut rt);
    assert!(drawn(&rt, "query"));
    server(&mut rt, log("b", (0..60).map(|i| say(&format!("part {i}"))).collect()));
    assert_eq!(count(&rt), "11 of 11");
    assert!(inside(&rt, "row-39"), "the last of them is in view");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(!drawn(&rt, "query") && !rt.state.state.desk.ui().search_open);
    rt.update(|app, tx| app.act(tx, |desk| desk.open_search(true, "")));
    draw(&mut rt);
    assert!(drawn(&rt, "query"));
    rt.update(|app, tx| app.act(tx, |desk| desk.open_search(false, "")));
    draw(&mut rt);
    assert!(!drawn(&rt, "query"));
}

#[test]
fn the_server_gone_in_the_middle_of_a_message_leaves_what_was_written_and_the_view() {
    let mut rt = window(long(30));
    partial(&mut rt, "Half a mess");
    wheel(&mut rt, 600.0);
    let top = bounds(&rt, "conversation")[1];
    let read = rows(&rt).into_iter().find(|key| bounds(&rt, key)[1] > top).expect("a row in view");
    let at = bounds(&rt, &read);
    rt.update(|app, tx| app.hear(News::Gone, tx));
    draw(&mut rt);
    assert_eq!(bounds(&rt, &read), at);
    assert!(rt.state.state.writing("a").is_some());
    // back: the message comes whole, once
    server(&mut rt, json!({ "t": "hello", "sessions": [{ "id": "a", "name": "a", "title": "Work", "state": "wait" }] }));
    server(&mut rt, json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 31, "ev": say("Half a message, whole.") }] }));
    assert_eq!(bounds(&rt, &read), at);
    rt.update(|_, tx| tx.scroll_to_bottom("feed-a"));
    draw(&mut rt);
    let whole = tree(&mut rt);
    assert_eq!(whole.matches("Half a mess").count(), whole.matches("Half a message, whole.").count());
}

#[test]
fn the_conversation_scrolls_with_the_keys_once_it_has_the_keyboard() {
    let mut rt = window(long(60));
    rt.update(|_, tx| tx.focus("feed-a", true));
    draw(&mut rt);
    press(&mut rt, Key::PageUp, Mods::default());
    assert!(!at_end(&rt));
    press(&mut rt, Key::Home, Mods::default());
    assert!(inside(&rt, "row-0"));
    press(&mut rt, Key::End, Mods::default());
    assert!(at_end(&rt));
}

/// Rune ended the program when the button to go down left in the frame where the list changed the rows it has built.
#[test]
fn scrolling_fast_to_the_end_and_back_does_not_end_the_program() {
    let mut rt = window(every_kind());
    let [left, top, right, bottom] = bounds(&rt, "conversation");
    for up in [350.0, -350.0, 350.0, -350.0, 350.0, -350.0] {
        for _ in 0..14 {
            rt.wheel((left + right) / 2.0, (top + bottom) / 2.0, up);
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
        }
    }
    draw(&mut rt);
    assert!(at_end(&rt) && !drawn(&rt, "latest"));
}

/// The processor time this thread took: other programs at work on the computer do not count.
#[cfg(target_os = "macos")]
fn thread_time() -> std::time::Duration {
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: u32) -> u64;
    }
    const THREAD_CPUTIME: u32 = 16;
    // SAFETY: a function of the system's C library that takes a number and gives one
    std::time::Duration::from_nanos(unsafe { clock_gettime_nsec_np(THREAD_CPUTIME) })
}

/// A minute of eight conversations of 10,000 rows in all being written, the first one scrolled up and down. Measures a
/// release build: `cargo test --release -p snowkite-rune --lib -- --ignored no_frame_is_long --nocapture`.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "measures a release build for a minute"]
fn no_frame_is_long_while_eight_sessions_write() {
    use std::time::{Duration, Instant};
    let mut rt = window(vec![]);
    let ids: Vec<String> = (0..8).map(|n| format!("w{n}")).collect();
    let sessions: Vec<Value> = ids.iter().map(|id| json!({ "id": id, "name": id, "title": id, "state": "work" })).collect();
    server(&mut rt, json!({ "t": "hello", "sessions": sessions }));
    let kinds = every_kind();
    for (n, id) in ids.iter().enumerate() {
        rt.update(|app, tx| app.show_beside(id, tx));
        let rows = if n == 0 { 3000 } else { 1000 };
        let events =
            (0..rows).map(|i| if i % 50 < 2 { kinds[i % kinds.len()].clone() } else { say(&format!("## Part {i}\n\n- **one** and `two`\n- [three](https://example.com/{i})")) });
        server(&mut rt, log(id, events.collect()));
    }
    let (from, mut last) = (Instant::now(), 0);
    // what each took: the whole, then hearing, scrolling and drawing
    let mut frames: Vec<(Duration, [Duration; 3], usize)> = vec![];
    let mut texts = vec![String::new(); ids.len()];
    let mut seqs: Vec<u64> = ids.iter().map(|id| rt.state.state.store.log(id).map_or(0, snowkite_core::state::store::Log::last_seq)).collect();
    while from.elapsed() < Duration::from_mins(1) {
        last += 1;
        let (began, started) = (Instant::now(), thread_time());
        // each writes some twenty times a second, and says its message whole every ten seconds
        for (n, id) in ids.iter().enumerate().filter(|(n, _)| (last + n).is_multiple_of(3)) {
            texts[n].push_str(if last % 40 == 0 { "word\n\n" } else { "word " });
            let message = if (last + n).is_multiple_of(600) {
                seqs[n] += 1;
                json!({ "t": "ev", "sessionId": id, "seq": seqs[n], "ev": say(&std::mem::take(&mut texts[n])) })
            } else {
                json!({ "t": "partial", "sessionId": id, "who": "chef", "text": texts[n] })
            };
            rt.update(|app, tx| app.hear(News::Message(Box::new(protocol::parse(&message.to_string()).expect("a message"))), tx));
        }
        let heard = thread_time();
        if let Some(([x, y, w, h], _)) = rt.presented("s-w0") {
            rt.wheel(x + w / 2.0, y + h / 2.0, if last / 300 % 2 == 0 { 40.0 } else { -40.0 });
        }
        let scrolled = thread_time();
        rt.frame(1.0 / 60.0);
        let drawn = thread_time();
        frames.push((drawn - started, [heard - started, scrolled - heard, drawn - scrolled], last));
        std::thread::sleep(Duration::from_millis(16).saturating_sub(began.elapsed()));
    }
    frames.sort();
    let at = |part: usize| frames[(frames.len() - 1) * part / 1000].0;
    println!("{} frames: half under {:?}, 99 in 100 under {:?}, the longest {:?}", frames.len(), at(500), at(990), at(1000));
    let longest = &frames[frames.len().saturating_sub(8)..];
    assert!(at(1000) < Duration::from_millis(50), "{longest:#?}");
}

#[test]
fn an_agents_own_thread_shows_the_short_diff_of_its_edits_too() {
    let mut rt = window(vec![
        json!({ "k": "hire", "id": "s1", "type": "x", "name": "Mila", "task": "Fixes the total", "prompt": "Fix it" }),
        json!({ "k": "act", "who": "s1", "id": "k1", "tool": "Edit", "detail": "bill.rs" }),
        json!({ "k": "diff", "who": "s1", "id": "k1", "diff": { "path": "bill.rs", "created": false, "added": 1, "removed": 0, "hunks": [{ "oldStart": 1, "newStart": 1, "lines": ["+let total = 3;"] }] } }),
        json!({ "k": "act_done", "who": "s1", "id": "k1", "ok": true }),
    ]);
    server(&mut rt, json!({ "t": "preferences", "preferences": { "language": "en", "detailedActions": true } }));
    rt.update(|app, _| super::show_agent(app, "a", Some("s1")));
    draw(&mut rt);
    assert!(tree(&mut rt).contains("let total = 3;"), "{}", tree(&mut rt));
}

#[test]
fn messages_are_written_in_the_size_of_the_settings() {
    let mut rt = window(vec![say("one line")]);
    let tall = |rt: &mut Window, preferences: Value| {
        prefer(rt, preferences);
        let [_, top, _, bottom] = bounds(rt, "row-0");
        bottom - top
    };
    let usual = tall(&mut rt, json!({}));
    for (size, points) in [("small", 13.0), ("medium", 14.0), ("large", 16.0), ("larger", 18.0)] {
        let found = tall(&mut rt, json!({ "threadSize": size })) - usual;
        assert!((found - (points - 14.0) * sizes::LEADING).abs() < 0.6, "{size}: {found}");
    }
}

#[test]
fn the_thread_is_as_wide_as_the_settings_say_in_the_middle_of_its_window() {
    let mut rt = window(long(30));
    let row = |rt: &Window| bounds(rt, "row-29");
    let (area, full) = (bounds(&rt, "conversation"), row(&rt));
    assert_eq!((full[0], full[2]), (area[0] + 16.0, area[2] - 16.0));
    prefer(&mut rt, json!({ "threadWidth": "narrow" }));
    let narrow = row(&rt);
    assert_eq!(narrow[2] - narrow[0], 704.0);
    assert!((narrow[0] + narrow[2] - area[0] - area[2]).abs() < 2.0, "{narrow:?} in {area:?}");
    // the whole width still scrolls
    assert_eq!(bounds(&rt, "conversation"), area);
    // wider than the window: all of it, as before
    prefer(&mut rt, json!({ "threadWidth": "medium" }));
    assert_eq!(row(&rt)[2] - row(&rt)[0], (area[2] - area[0] - 32.0).min(928.0));
}

#[test]
fn the_line_read_stays_where_it_was_when_the_size_or_the_width_changes() {
    let words = |i: usize| say(&format!("## Part {i}\n\n{}", "some words of a paragraph that wraps ".repeat(6 + i % 5)));
    let mut rt = window((0..80).map(words).collect());
    for _ in 0..6 {
        wheel(&mut rt, 700.0);
    }
    let before = view_at(&rt).expect("a row in view");
    for preferences in [json!({ "threadSize": "larger" }), json!({ "threadSize": "larger", "threadWidth": "narrow" }), json!({ "threadSize": "small" }), json!({})] {
        prefer(&mut rt, preferences.clone());
        let after = view_at(&rt).expect("a row in view");
        assert!(after.0 == before.0 && (after.1 - before.1).abs() < 40.0, "{preferences}: {before:?}, then {after:?}");
        assert!(!at_end(&rt));
    }
    for _ in 0..20 {
        wheel(&mut rt, -900.0);
    }
    assert!(at_end(&rt));
    prefer(&mut rt, json!({ "threadSize": "larger", "threadWidth": "narrow" }));
    assert!(at_end(&rt), "who reads the end still does");
}

#[test]
fn what_came_before_joins_the_top_without_a_jump() {
    let (outbox, _, sent) = link::Outbox::kept();
    let mut rt = window_on(outbox, vec![]);
    let numbered = |from: usize, count: usize| -> Vec<Value> { (from..from + count).map(|seq| json!({ "seq": seq, "at": 1, "ev": say(&format!("Line {seq}")) })).collect() };
    server(&mut rt, json!({ "t": "log", "sessionId": "a", "events": numbered(101, 100), "truncated": true }));
    for _ in 0..20 {
        wheel(&mut rt, 2000.0);
    }
    let words = &t().session.feed;
    assert!(tree(&mut rt).contains(words.earlier_loading), "asked once it shows");
    let asked: Vec<Value> = sent.try_iter().map(|text| serde_json::from_str(&text).unwrap()).filter(|value: &Value| value["t"] == "log" && value["before"].is_number()).collect();
    assert_eq!(asked, [json!({ "t": "log", "sessionId": "a", "after": 0, "before": 101 })]);
    let place = |rt: &Window| bounds(rt, "row-5");
    let was = place(&rt);
    server(&mut rt, json!({ "t": "log", "sessionId": "a", "events": numbered(1, 100), "truncated": false, "before": 101 }));
    assert_eq!(place(&rt), was);
    for _ in 0..20 {
        wheel(&mut rt, 2000.0);
    }
    let tree = tree(&mut rt);
    assert!(tree.contains("Line 1\"") && !tree.contains(words.earlier) && !tree.contains(words.earlier_loading));
}

#[test]
fn a_refusal_shows_its_reason() {
    let mut rt = window(vec![
        json!({ "k": "ask", "requestId": "r", "who": "chef", "tool": "Bash", "detail": "npm test" }),
        json!({ "k": "ask_done", "requestId": "r", "allow": false, "reason": "Use the script" }),
    ]);
    draw(&mut rt);
    assert!(tree(&mut rt).contains("Use the script"));
}
