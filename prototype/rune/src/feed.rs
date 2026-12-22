//! The conversation: a list that follows its end, with the Markdown of the rows in view.

use atrium_core::state::{Change, Row};
use rune::tok::{self, type_};
use rune::{Color, Cx, El, GrowthSpec, ScrollSpec, Tx, col, row, text};
use rune_kit::markdown::{Block, Dialect, parse_cached_with};
use rune_kit::{Kit, Markdown, MarkdownStyle, scroll_bar};

use crate::{Atrium, Place};

/// Quotes and lists nested deeper than this are shown as written: each level takes room from the next, and a few
/// dozen leave none for the words.
const MAX_NESTING: usize = 40;
/// What a row not built yet counts for in the scroll bar, until it is.
const GUESS: f32 = 120.0;
/// Rune's theme has no colour of its own for what failed.
const DANGER: u32 = 0xff6b6b;

#[derive(Default)]
pub struct Feed {
    /// scrolled away from the end: the button back to it is shown
    away: bool,
    /// how many rows there were at the last change
    rows: usize,
}

/// The key of the list of one conversation: each has its own, which opens at its end.
fn list(app: &Atrium) -> String {
    format!("feed-{}", app.state.opened().unwrap_or_default())
}

impl Place for Feed {
    fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        let dark = cx.system_dark();
        let count = app.state.rows().len() + usize::from(app.state.writing().is_some());
        let rows = col().key("rows").w_full().px(12.0).py(12.0).gap(12.0).selection_group(true).growth(GrowthSpec::default()).virtual_rows(
            count,
            GUESS,
            |_: &Atrium, i| format!("row-{i}").into(),
            move |app: &Atrium, i| said(app, i, dark),
        );
        let viewport = col().w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::stick_bottom()).on_at_bottom(|app: &mut Atrium, at| app.feed.away = !at).child(rows);
        let area = scroll_bar(&Kit::neutral(dark), "conversation", &list(app), viewport).role("region").label("Conversation").w_full().grow(1.0).min_h(0.0);
        // the same elements around the list whether the button is there or not: a list that moved in the
        // tree would be a new one, which opens at its end
        let mut all = col().key("feed").w_full().grow(1.0).min_h(0.0).child(area);
        if app.feed.away {
            let t = tok::theme(dark);
            let latest = row()
                .key("latest")
                .role("button")
                .label("Jump to the latest message")
                .focusable(true)
                .px(12.0)
                .py(6.0)
                .radius(14.0)
                .fill(t.separator)
                .on_press(|app: &mut Atrium, tx: &mut Tx| tx.scroll_to_bottom(list(app)))
                .child(text("Latest ↓").font(type_::LABEL).color(t.text_secondary));
            all = all.child(row().w_full().justify_center().py(4.0).child(latest));
        }
        all
    }

    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        match change {
            Change::Opened => app.feed = Feed::default(),
            Change::Rows(_) => {
                // a message of the user's own brings the view back down, as the page does
                let rows = app.state.rows();
                let sent = rows.len() > app.feed.rows && matches!(rows.last(), Some(Row::User(_)));
                app.feed.rows = rows.len();
                if sent {
                    tx.scroll_to_bottom(list(app));
                }
            }
            _ => {}
        }
    }
}

/// A row, told as one to a screen reader. The one after the last is the message being written.
fn said(app: &Atrium, index: usize, dark: bool) -> El {
    let t = tok::theme(dark);
    let article = |label: String| row().role("article").label(label).w_full();
    match app.state.rows().get(index) {
        Some(Row::User(said)) => {
            let bubble = col()
                .key(format!("said-{index}"))
                .min_w(0.0)
                .shrink()
                .px(12.0)
                .py(8.0)
                .radius(10.0)
                .fill(t.separator)
                .child(text(said.clone()).font(type_::BODY).color(t.text).selectable(true).wrap().wrap_anywhere());
            article(format!("You: {said}")).justify_end().pl(64.0).child(bubble)
        }
        Some(Row::Say(said)) => article("Answer".into()).child(markdown(index, said, false, dark)),
        Some(Row::Actions { count, failed, tool, detail, .. }) => {
            let command = format!("{tool} {}", detail.replace('\n', " "));
            let mut counts = String::new();
            if *count > 1 {
                counts += &format!(" · {count} actions");
            }
            if *failed > 0 {
                counts += &format!(" · {failed} failed");
            }
            let color = if *failed > 0 { Color::srgb(DANGER) } else { t.text_secondary };
            // one line: a long command is cut, what follows it is not
            let line = article(format!("{command}{counts}")).child(col().min_w(0.0).shrink().child(text(command).font(type_::LABEL).color(color).max_lines(1)));
            if counts.is_empty() {
                return line;
            }
            line.child(row().key(format!("counts-{index}")).pl(4.0).child(text(counts.trim_start().to_owned()).font(type_::LABEL).color(color)))
        }
        Some(Row::Error(message)) => {
            let said = format!("Error: {message}");
            article(said.clone()).child(
                col().key(format!("failed-{index}")).w_full().min_w(0.0).child(text(said).font(type_::BODY).color(Color::srgb(DANGER)).selectable(true).wrap().wrap_anywhere()),
            )
        }
        None => match app.state.writing() {
            Some(now) => article("Answer being written".into()).child(markdown(index, now, true, dark)),
            None => col(),
        },
    }
}

/// Whether quotes and lists go on more than `levels` under these blocks. Never calls itself more than that.
fn deeper_than(blocks: &[Block], levels: usize) -> bool {
    blocks.iter().any(|block| match block {
        Block::Quote(inside) => levels == 0 || deeper_than(inside, levels - 1),
        Block::List { items, .. } => levels == 0 || items.iter().any(|item| deeper_than(item, levels - 1)),
        _ => false,
    })
}

/// Raw HTML is shown as the text it is, as the page does.
/// The key is the row's: the message being written keeps it when it is said, so nothing blinks and a selection stays.
fn markdown(index: usize, source: &str, writing: bool, dark: bool) -> El {
    let dialect = Dialect::new().html_as_text(true);
    // parsed once: the view below reads the same cache
    if deeper_than(&parse_cached_with(source, dialect), MAX_NESTING) {
        let written = text(source.to_owned()).font(type_::BODY).color(tok::theme(dark).text).selectable(true).wrap().wrap_anywhere();
        return col().key(format!("md-{index}")).w_full().min_w(0.0).child(written);
    }
    let view = Markdown::new(source)
        .key(format!("md-{index}"))
        .dialect(dialect)
        .selectable(true)
        .streaming(writing)
        .streaming_motion(false)
        // its menu would open an address this filter refuses
        .link_menu(false)
        .on_link_tx(|_: &mut Atrium, url, tx| {
            // a message is not trusted with more than the browser: no file, no other application
            if url.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
                // refused by the system: nothing to add, the link stays where it is
                let _ = tx.open_url(url);
            }
        })
        .render(&MarkdownStyle::neutral(dark))
        // each message would be a selection of its own: without that it is part of the conversation's
        .selection_group(false);
    col().w_full().min_w(0.0).child(view)
}
#[cfg(test)]
mod tests {
    use crate::{Atrium, app};
    use atrium_core::link::{self, Link, News};
    use atrium_core::state;
    use futures::channel::mpsc::unbounded;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};
    use serde_json::{Value, json};

    type Window = Runtime<Atrium>;

    /// The window on session "a", with `events` as its log.
    fn window(events: Vec<Value>) -> Window {
        let (outbox, _) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (_, news) = unbounded();
        let mut rt = app(Atrium::new(outbox, news, None, None)).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        rt.set_wheel_glide(false);
        let session = |id: &str| json!({ "id": id, "name": id, "title": "Work", "state": "wait" });
        server(&mut rt, json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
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
        let news = News::Message(Box::new(state::parse(&message.to_string()).expect("a message")));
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
    fn text_streamed_in_two_hundred_pieces_keeps_the_end_in_view() {
        let mut rt = window(long(30));
        let mut text = String::new();
        for i in 0..200 {
            text.push_str(if i % 10 == 9 { "word\n\n" } else { "word " });
            partial(&mut rt, &text);
        }
        let (area, row) = (bounds(&rt, "conversation"), bounds(&rt, "row-30"));
        assert!(row[3] <= area[3] + 0.5 && row[3] > area[3] - 40.0, "{row:?} in {area:?}");
        assert!(at_end(&rt));
        assert!(tree(&mut rt).contains("Answer being written"));
        live(&mut rt, 31, say(&text));
        assert!(!tree(&mut rt).contains("Answer being written"));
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
        rt.pointer_move(right - 4.0, bottom - 6.0);
        draw(&mut rt);
        rt.pointer_down(right - 4.0, bottom - 6.0);
        rt.pointer_move(right - 4.0, (top + bottom) / 2.0);
        draw(&mut rt);
        rt.pointer_up(right - 4.0, (top + bottom) / 2.0);
        draw(&mut rt);
        assert!((100..400).any(|i| drawn(&rt, &format!("row-{i}"))));
    }

    #[test]
    fn another_conversation_is_shown_from_its_end() {
        let mut rt = window(long(40));
        wheel(&mut rt, 900.0);
        rt.update(|app, tx| app.open("b", tx));
        draw(&mut rt);
        assert!(!drawn(&rt, "row-0"), "nothing of the one left behind");
        server(&mut rt, log("b", long(40)));
        assert!(drawn(&rt, "row-39") && rt.scroll_at_bottom("feed-b") == Some(true));
    }

    #[test]
    fn selected_text_is_copied_as_it_reads() {
        let mut rt = window(vec![say("Hello **bold** world"), start("what *I* asked"), say("```rust\nfn main() {\n    let x = 1;\n}\n```")]);
        assert_eq!(copy(&mut rt, "row-0", "row-0"), "Hello bold world");
        assert_eq!(copy(&mut rt, "said-1", "said-1"), "what *I* asked");
        assert_eq!(copy(&mut rt, "row-2", "row-2"), "fn main() {\n    let x = 1;\n}");
    }

    #[test]
    fn a_selection_goes_across_messages() {
        let mut rt = window(vec![say("first answer"), start("then me"), say("last answer")]);
        let text = copy(&mut rt, "row-0", "row-2");
        assert_eq!(text.split('\n').filter(|line| !line.is_empty()).collect::<Vec<_>>(), ["first answer", "then me", "last answer"]);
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
            assert!(drawn(&rt, &format!("row-{}", seq - 1)));
        }
        assert!(tree(&mut rt).contains("deepest words"));
    }

    #[test]
    fn what_is_nested_too_deep_to_read_as_blocks_is_shown_as_written() {
        let quotes = format!("{}deepest words", "> ".repeat(60));
        let lists: String = (0..80).map(|i| format!("{}- {i}\n", "  ".repeat(i))).collect();
        let nested: String = (0..8).map(|i| format!("{}- level **{i}**\n", "  ".repeat(i))).collect();
        let mut rt = window(vec![say(&nested), say(&lists), say(&quotes)]);
        // there are words to read, with room for them
        let width = rt.elements().iter().find(|e| e.text.as_deref().is_some_and(|text| text.contains("deepest words"))).map(|e| e.rect[2]);
        assert!(width.is_some_and(|width| width > 300.0), "{width:?}");
        let copied_quotes = copy(&mut rt, "row-2", "row-2");
        assert!(copied_quotes.ends_with("deepest words"), "{copied_quotes:?} {:?}", bounds(&rt, "row-2"));
        assert!(!copy(&mut rt, "row-0", "row-0").contains('*'), "a nested list is still a list");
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
        for words in ["please look at the gate", "Bash npm test", "A title", "gate", "first item", "core", "ls -l", "the line was cut", "Still writing this"] {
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
    fn copy_works_after_the_focus_was_elsewhere_and_on_an_error() {
        let mut rt = window(vec![start("my own words"), say("the answer"), json!({ "k": "error", "message": "cut" })]);
        assert_eq!(copy(&mut rt, "said-0", "said-0"), "my own words");
        assert_eq!(copy(&mut rt, "row-2", "row-2"), "Error: cut");
        assert_eq!(copy(&mut rt, "row-1", "row-1"), "the answer");
    }
}
