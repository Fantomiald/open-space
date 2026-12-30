use std::cell::RefCell;

use rune::{Cx, El, Key, KeyEvent, Mods, Runtime, col};
use snowkite_core::help::markdown::Callout;
use snowkite_core::words::t;

use snowkite_core::rules::mentions::Names;

use super::{Mark, Mentioned, Prose, Segment, hex_color, segments, texts};
use crate::Snowkite;
use crate::screens::shared::media::Paste;
use crate::screens::shared::media::testing::{click, draw, window};
use crate::testing::inks;
use crate::theme::Choice;
use crate::theme::style::Rgb;

std::thread_local! {
    static SOURCE: RefCell<String> = const { RefCell::new(String::new()) };
    static MARKS: RefCell<Vec<Mark>> = const { RefCell::new(vec![]) };
    static SELECTED: RefCell<Vec<[f32; 4]>> = const { RefCell::new(vec![]) };
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    SELECTED.set(cx.selection_rects());
    let source = SOURCE.with_borrow(Clone::clone);
    let names = ["Alpha".to_owned()];
    col().w_full().selection_group(true).child(Prose::new("m", &source).mentions(&names).run_in("s1").marks(MARKS.with_borrow(Clone::clone)).build(app))
}

fn shown(source: &str) -> Runtime<Snowkite> {
    SOURCE.set(source.to_owned());
    MARKS.set(vec![]);
    window(None, view)
}

fn tree(rt: &Runtime<Snowkite>) -> String {
    rt.accessibility_json().to_string()
}

fn click_text(rt: &mut Runtime<Snowkite>, words: &str) {
    let found = rt.elements().into_iter().rfind(|element| element.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no text {words}"));
    let [x, y, width, height] = found.rect;
    rt.pointer_down(x + width.min(16.0) / 2.0, y + height / 2.0);
    rt.pointer_up(x + width.min(16.0) / 2.0, y + height / 2.0);
    draw(rt);
}

const EVERY_FORM: &str = "# Title\n\n**bold** @Alpha `#ff0000`\n\n```rs\nlet x = 1;\n```\n\n```diff\n+added\n```\n\n```mermaid\ngraph TD\n  Start --> Finish\n```\n\n- item\n  1. inside\n- [x] task\n\n> quote\n\n---\n\n> [!TIP]\n> body **strong**\n\n<details><summary>More</summary>\nsection **words**\n</details>\n\n![a drawing](https://example.com/x.png)\n\n| A | B |\n| - | - |\n| 1 | 2 |\n";

#[test]
fn every_form_of_markdown_is_drawn() {
    let mut rt = shown(EVERY_FORM);
    let seen = tree(&rt);
    for words in [
        "Title",
        "bold",
        "@Alpha",
        "let x = 1;",
        "added",
        "Start",
        "Finish",
        "item",
        "inside",
        "task",
        "quote",
        t().common.callouts.tip,
        "body",
        "More",
        "a drawing",
        t().common.code.copy,
        "column-header",
        "cell",
        "\"figure\"",
        "\"check-box\"",
    ] {
        assert!(seen.contains(words), "{words} is not in {seen}");
    }
    assert!(!seen.contains("[!TIP]") && !seen.contains("example.com/x.png"), "{seen}");
    assert!(!seen.contains("section words"), "a closed section shows its body: {seen}");
    click(&mut rt, "m-section-0");
    assert!(tree(&rt).contains("section words"));
    click(&mut rt, "m-section-0");
    assert!(!tree(&rt).contains("section words"));
}

#[test]
fn raw_html_is_the_text_it_is() {
    let rt = shown("<script>alert(1)</script>\n\nand <b onclick=x>inline</b> <img src=x onerror=y>");
    let seen = tree(&rt);
    for words in ["<script>alert(1)</script>", "<b onclick=x>inline</b>", "<img src=x onerror=y>"] {
        assert!(seen.contains(words), "{words} is not in {seen}");
    }
}

#[test]
fn a_named_session_is_no_link() {
    let rt = shown("ask @Alpha now, and `@Alpha`");
    let seen = tree(&rt);
    assert!(seen.contains("@Alpha") && !seen.contains("\"link\""), "{seen}");
}

#[test]
fn only_web_and_mail_links_open() {
    let mut rt = shown(
        "[good](https://example.com)\n\n[mail](mailto:a@example.com)\n\n[script](javascript:alert(1))\n\n[disk](file:///etc/passwd)\n\n[data](data:text/html,x)\n\n[case](JaVaScRiPt:alert(1))",
    );
    for words in ["script", "disk", "data", "case"] {
        click_text(&mut rt, words);
        assert!(rt.take_url_requests().is_empty(), "{words} opened");
    }
    let seen = tree(&rt);
    assert_eq!(seen.matches("\"link\"").count(), 2, "{seen}");
    for (words, address) in [("good", "https://example.com"), ("mail", "mailto:a@example.com")] {
        click_text(&mut rt, words);
        assert_eq!(rt.take_url_requests().iter().map(|url| url.as_str().to_owned()).collect::<Vec<_>>(), [address]);
    }
}

#[test]
fn two_thousand_nested_quotes_do_not_end_the_program() {
    let run = || {
        for source in [
            format!("{}deepest", "> ".repeat(2000)),
            format!("{}deepest", "- ".repeat(2000)),
            format!("> [!NOTE]\n> {}deepest", "> ".repeat(2000)),
            "<details><summary>a</summary>\n".repeat(2000),
        ] {
            let rt = shown(&source);
            assert!(tree(&rt).contains(if source.starts_with('<') { "summary" } else { "deepest" }) || source.starts_with('<'));
            texts(&rt.state, "m", &source);
        }
    };
    // what a thread of the system has, the main one included
    std::thread::Builder::new().stack_size(8 << 20).spawn(run).unwrap().join().expect("no crash");
}

fn mentioned(sessions: &[&str], tools: &[(&str, &str)], paths: bool) -> Mentioned {
    let names: Vec<String> = sessions.iter().chain(tools.iter().map(|(name, _)| name)).map(|name| (*name).to_owned()).collect();
    Mentioned { names: Names::new(&names), tools: tools.iter().map(|(name, logo)| ((*name).to_owned(), (*logo).to_owned())).collect(), paths }
}

/// shows the tools with their logo, and the files of a message the user wrote
#[test]
fn a_tool_and_a_file_are_named_with_their_logo() {
    let text = "ask @Linear about @src/, @\"my notes.txt\" and @Alpha/plan.md, not ana@linear";
    let found = |names: &Mentioned| names.find(text).into_iter().map(|mention| (text[mention.range].to_owned(), mention.logo)).collect::<Vec<_>>();
    let logo = |logo: &str| Some(logo.to_owned());
    let linear = ("@Linear".to_owned(), logo("linear"));
    assert_eq!(
        found(&mentioned(&["Alpha"], &[("linear", "linear")], true)),
        [linear.clone(), ("@src/".into(), logo("folder")), ("@\"my notes.txt\"".into(), logo("file")), ("@Alpha/plan.md".into(), logo("file"))]
    );
    // the files are those of a message the user wrote
    assert_eq!(found(&mentioned(&["Alpha"], &[("linear", "linear")], false)), [linear]);
}

/// Draws `source` once the server told its sessions, its tools and the preferences.
fn told(source: &str, sessions: serde_json::Value) -> Runtime<Snowkite> {
    let mut rt = shown(source);
    let tools = serde_json::json!({ "t": "tools", "state": { "servers": [{ "name": "linear", "kind": "remote", "tool": "linear" }, { "name": "notes", "kind": "local" }] } });
    let hello = serde_json::json!({ "t": "hello", "sessions": sessions, "preferences": { "forges": { "github": true } } });
    for message in [hello, tools] {
        let message = snowkite_core::protocol::parse(&message.to_string()).expect("a message");
        rt.update(|app, tx| app.hear(snowkite_core::net::link::News::Message(Box::new(message)), tx));
    }
    draw(&mut rt);
    rt
}

#[test]
fn the_tools_of_the_server_have_their_mark_unless_a_session_has_the_name() {
    let source = "ask @Linear, @GitHub, @notes and @sentry";
    let logos = |rt: &Runtime<Snowkite>| super::tools_of(&rt.state, source);
    let pair = |name: &str, logo: &str| (name.to_owned(), logo.to_owned());
    let rt = told(source, serde_json::json!([]));
    assert_eq!(logos(&rt), [pair("github", "github"), pair("linear", "linear"), pair("notes", "server")]);
    // the logo stands for the "@", which is still read
    assert!(tree(&rt).contains(source), "{}", tree(&rt));
    let rt = told(source, serde_json::json!([{ "id": "s1", "name": "LINEAR", "state": "idle" }]));
    assert_eq!(logos(&rt), [pair("github", "github"), pair("notes", "server")]);
}

#[test]
fn a_name_with_its_logo_is_copied_as_it_was_written() {
    let mut rt = told("ask @Linear now", serde_json::json!([]));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let (x, y) = rt.find("m-prose").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for key in ['a', 'c'] {
        rt.key(KeyEvent { key: Key::Command(key), mods: Mods { cmd: true, ..Mods::default() } });
        draw(&mut rt);
    }
    assert_eq!(clipboard.text().as_deref().map(|text| &**text), Some("ask @Linear now"));
}

#[test]
fn a_session_is_named_by_its_whole_name() {
    let names = mentioned(&["Alpha", "Été 2"], &[], false);
    let found = |text: &str| names.find(text).into_iter().map(|mention| text[mention.range].to_owned()).collect::<Vec<_>>();
    assert_eq!(found("é ask @Alpha, then @Été 2."), ["@Alpha", "@Été 2"]);
    assert!(found("mail me@Alpha.example").is_empty());
}

#[test]
fn the_code_is_copied_without_its_last_line_break_and_ticked_for_a_moment() {
    let mut rt = shown("```sh\necho one\n\necho two\n```");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    click(&mut rt, "m-0-code-0-copy");
    assert_eq!(clipboard.text().as_deref().map(|text| &**text), Some("echo one\n\necho two"));
    assert_eq!(rt.state.media.copies.len(), 1);
    for _ in 0..200 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state.media.copies.is_empty(), "the tick stays");
}

#[test]
fn a_copy_that_was_refused_is_not_ticked() {
    let mut rt = shown("```sh\necho one\n```");
    click(&mut rt, "m-0-code-0-copy");
    let write = rt.take_copy_request().expect("a copy");
    rt.complete_copy(write.id().expect("an answer"), Err(rune::CopyError::Superseded));
    draw(&mut rt);
    assert!(rt.state.media.copies.is_empty());
}

/// marks the shell blocks that get a Run button, so their code makes room for it
#[test]
fn a_shell_block_is_pasted_and_run_only_with_shift() {
    let mut rt = shown("```console\n$ ls -l\ntotal 0\n```\n\n```rs\nfn main() {}\n```");
    assert!(rt.find("m-0-code-1-run").is_none(), "that is no command");
    click(&mut rt, "m-0-code-0-run");
    assert_eq!(rt.state.media.paste.take(), Some(Paste { session: "s1".into(), text: "ls -l".into(), run: false }));
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods { shift: true, ..Mods::default() }));
    click(&mut rt, "m-0-code-0-run");
    assert_eq!(rt.state.media.paste.take(), Some(Paste { session: "s1".into(), text: "ls -l".into(), run: true }));
}

#[test]
fn a_copied_selection_keeps_the_addresses_of_its_links() {
    let mut rt = shown("See [here](https://a.example) and\n\n- [here](https://b.example) with `code`\n\nhttps://c.example");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    click_text(&mut rt, "See here and");
    let press = |rt: &mut Runtime<Snowkite>, key: &str| {
        rt.key(KeyEvent { key: Key::Command(key.chars().next().unwrap()), mods: Mods { cmd: true, ..Mods::default() } });
        draw(rt);
    };
    press(&mut rt, "a");
    press(&mut rt, "c");
    let copied = clipboard.text().expect("a copy").to_string();
    assert!(copied.contains("See [here](https://a.example) and"), "{copied}");
    assert!(copied.contains("[here](https://b.example) with code"), "{copied}");
    assert!(copied.ends_with("https://c.example"), "an address says where it goes: {copied}");
}

#[test]
fn a_link_cut_by_the_selection_is_the_one_selected() {
    let source = "[one](https://a.example)\n\n[one](https://b.example) `x` [two](https://c.example)";
    let mut rt = shown(source);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let line = rt.elements().into_iter().rfind(|element| element.text.as_deref().is_some_and(|text| text.starts_with("one") && text.ends_with("two"))).unwrap().rect;
    let (from, to) = (line[0] + 1.0, line[0] + 60.0);
    let y = line[1] + line[3] / 2.0;
    rt.pointer_down(from, y);
    rt.pointer_move(to, y);
    rt.pointer_up(to, y);
    draw(&mut rt);
    rt.key(KeyEvent { key: Key::Command('c'), mods: Mods { cmd: true, ..Mods::default() } });
    draw(&mut rt);
    let copied = clipboard.text().expect("a copy").to_string();
    assert!(copied.starts_with("[one](https://b.example) x [") && copied.ends_with("](https://c.example)"), "{copied}");
}

#[test]
fn what_a_search_finds_is_marked_where_it_is() {
    let source = "one word\n\n> [!NOTE]\n> second word\n\n<details><summary>word title</summary>\nhidden word\n</details>\n\nlast word";
    let mut rt = shown(source);
    let read = texts(&rt.state, "m", source);
    assert_eq!(read, ["one word", "second word", "word title", "", "last word"]);
    // where the one looked at is, on the line it should be on
    let on = |rt: &mut Runtime<Snowkite>, block: usize, range: std::ops::Range<usize>, words: &str| {
        MARKS.set(vec![Mark { block: 0, range: 4..8, current: false }, Mark { block, range, current: true }]);
        rt.update(|_, _| ());
        draw(rt);
        let (x, y) = rt.find("found").unwrap_or_else(|| panic!("nothing marked for {words}"));
        let line = rt.elements().into_iter().rfind(|element| element.text.as_deref() == Some(words)).unwrap().rect;
        assert!(x > line[0] && y >= line[1] && y <= line[1] + line[3], "{words}: {x} {y} in {line:?}");
    };
    on(&mut rt, 1, 7..11, "second word");
    on(&mut rt, 4, 5..9, "last word");
    click(&mut rt, "m-section-0");
    assert_eq!(texts(&rt.state, "m", source)[3], "hidden word");
    on(&mut rt, 3, 7..11, "hidden word");
    on(&mut rt, 4, 5..9, "last word");
}

#[test]
fn a_section_of_a_section_stays_open_when_the_first_one_closes() {
    let mut rt = shown("<details><summary>a</summary>\n<details><summary>b</summary>\ndeep\n</details>\n</details>\n\n<details><summary>c</summary>\nother\n</details>");
    click(&mut rt, "m-section-2");
    assert!(tree(&rt).contains("other"), "the last one is the third, whatever is closed before it");
    click(&mut rt, "m-section-0");
    click(&mut rt, "m-section-1");
    let seen = tree(&rt);
    assert!(seen.contains("deep") && seen.contains("other"), "{seen}");
}

#[test]
fn callouts_are_cut_out_and_other_quotes_are_not() {
    let parts = segments("before\n\n> [!NOTE]\n> **bold** and `code`\n> - one\n\nafter\n\n> ordinary\n> [!TIP]\n");
    assert_eq!(
        parts,
        [
            Segment::Markdown("before\n\n".into()),
            Segment::Callout(Callout::Note, "**bold** and `code`\n- one".into()),
            Segment::Markdown("\nafter\n\n> ordinary\n> [!TIP]\n".into())
        ]
    );
    for code in ["```md\n> [!NOTE]\n> no\n```\n", "    > [!NOTE]\n", "~~~\n```\n> [!NOTE]\n~~~"] {
        assert_eq!(segments(code), [Segment::Markdown(code.into())]);
    }
}

#[test]
fn only_a_whole_color_has_a_square() {
    assert_eq!(hex_color("#abc"), hex_color("#aabbcc"));
    assert_eq!(hex_color("#A1b2C3"), Some(rune::Color::srgba_u8(0xa1, 0xb2, 0xc3, 255)));
    assert_eq!(hex_color("#11223344"), Some(rune::Color::srgba_u8(0x11, 0x22, 0x33, 0x44)));
    for code in ["abc", "#ab", "#abcde", "#ggg", "#123 ", "#éa"] {
        assert_eq!(hex_color(code), None, "{code}");
    }
}

/// gives every code block a copy button, its code escaped
#[test]
fn every_code_block_has_a_copy_button_and_inline_code_none() {
    let mut rt = shown("```js\nif (a < b) run();\n```\n\nun `mot`");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    assert!(rt.find("m-0-code-1-copy").is_none() && rt.find("m-1-code-0-copy").is_none(), "not inline code");
    click(&mut rt, "m-0-code-0-copy");
    assert_eq!(clipboard.text().as_deref().map(|text| &**text), Some("if (a < b) run();"));
}

/// shows the sessions named with "@" and the bare addresses as links
#[test]
fn a_bare_address_is_a_link_and_an_email_names_no_session() {
    let mut rt = shown("*ok* voit https://a.example/x?y=1");
    click_text(&mut rt, "https://a.example/x?y=1");
    assert_eq!(rt.take_url_requests().iter().map(|url| url.as_str().to_owned()).collect::<Vec<_>>(), ["https://a.example/x?y=1"]);
    assert_eq!(mentioned(&["Alpha"], &[], false).find("@Alpha, ana@Alpha.example").len(), 1);
}

/// Nothing is left in a colour the style was not given: on a light theme it would be written in white on white.
#[test]
fn every_form_reads_on_a_light_theme() {
    let mut rt = shown(EVERY_FORM);
    rt.update(|app, tx| app.look.choose(Choice::read(&serde_json::json!({ "windowStyle": "light" })), tx));
    draw(&mut rt);
    let c = rt.state.look.theme.colors;
    let dim: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|one| Some((one.text.filter(|words| !words.trim().is_empty())?, one.text_color.filter(|ink| ink.a > 0.0)?)))
        .filter(|(_, ink)| Rgb::of(*ink).contrast(Rgb::of(c.work)) < 4.5)
        .collect();
    assert!(dim.is_empty(), "{dim:?}");
    assert_eq!(inks(&rt, "A"), [(c.text, 1.0)], "the head of a table");
}

const SENTENCES: &str = "| Part | What it does | Why it is there |\n| - | - | - |\n| first | It reads every line of the file and keeps the ones that say something new | So that nothing is read twice when the same file comes again |\n| second | It writes what was kept at the end of the page, in the order it came | So that the page can be read from its start to its end |\n";

/// Left and right of these words, and how high they are.
fn place(rt: &Runtime<Snowkite>, words: &str) -> (f32, f32, f32) {
    let found = rt.elements().into_iter().rfind(|element| element.text.as_deref().is_some_and(|text| text.contains(words)));
    let [x, _, width, height] = found.unwrap_or_else(|| panic!("no text {words}")).rect;
    (x, x + width, height)
}

fn resized(rt: &mut Runtime<Snowkite>, width: f32) {
    rt.set_viewport((width, 800.0), 1.0);
    draw(rt);
}

#[test]
fn a_table_of_sentences_follows_the_width_of_the_window() {
    let mut rt = shown(SENTENCES);
    let ends = |rt: &Runtime<Snowkite>, width: f32| {
        let (left, _, height) = place(rt, "It reads every line");
        let (_, right, _) = place(rt, "So that nothing");
        assert!(left > 0.0 && right <= width, "from {left} to {right} in {width}");
        (right, height)
    };
    resized(&mut rt, 1400.0);
    let wide = ends(&rt, 1400.0);
    resized(&mut rt, 500.0);
    let narrow = ends(&rt, 500.0);
    assert!(narrow.1 > 2.0 * wide.1, "wrapped: {narrow:?} after {wide:?}");
    resized(&mut rt, 1400.0);
    assert_eq!(ends(&rt, 1400.0), wide);
}

#[test]
fn a_small_table_is_as_wide_as_its_words() {
    let rt = shown("| a | b |\n| - | - |\n| left | right |");
    assert!(place(&rt, "right").1 < 200.0, "{:?}", place(&rt, "right"));
}

#[test]
fn a_table_of_many_columns_scrolls_to_its_last_one() {
    let row = |word: &str| format!("|{}\n", (1..=12).map(|n| format!(" {word}{n} |")).collect::<String>());
    let mut rt = shown(&format!("{}|{}\n{}", row("heading"), " - |".repeat(12), row("something")));
    resized(&mut rt, 400.0);
    assert!(place(&rt, "something12").0 > 400.0);
    let (x, y) = rt.find("m-0-block").unwrap();
    rt.wheel_xy(x, y, -5000.0, 0.0);
    draw(&mut rt);
    let (left, right, _) = place(&rt, "something12");
    assert!(left > 0.0 && right <= 400.0, "{left} {right}");
}

#[test]
fn a_long_line_of_code_beside_a_table_stays_one_line() {
    let line = "let words = read(); ".repeat(20);
    let mut rt = shown(&format!("```rs\nshort\n```\n\n```rs\n{line}\n```\n\n{SENTENCES}"));
    resized(&mut rt, 500.0);
    let (left, right, height) = place(&rt, "let words");
    assert!(right - left > 1000.0, "{left} {right}");
    assert_eq!(height, place(&rt, "short").2);
    assert!(place(&rt, "So that nothing").1 <= 500.0);
}

#[test]
fn a_table_fits_the_room_it_has_inside_something_else() {
    let quoted = |before: &str| SENTENCES.lines().map(|line| format!("{before}{line}\n")).collect::<String>();
    let sources =
        [format!("> [!NOTE]\n{}", quoted("> ")), quoted("> "), format!("- item\n\n{}", quoted("  ")), format!("<details><summary>More</summary>\n\n{SENTENCES}\n</details>")];
    for source in sources {
        let mut rt = shown(&source);
        resized(&mut rt, 500.0);
        if source.starts_with('<') {
            click(&mut rt, "m-section-0");
        }
        let (_, right, height) = place(&rt, "So that nothing");
        assert!(right <= 500.0 && height > 40.0, "{right} {height}: {source}");
    }
}

/// Where the first line of the text that holds `words` starts, from the left edge of its element.
fn indent(rt: &mut Runtime<Snowkite>, words: &str) -> f32 {
    let [x, y, width, height] = rt.elements().into_iter().rfind(|element| element.text.as_deref().is_some_and(|text| text.contains(words))).expect(words).rect;
    for _ in 0..3 {
        rt.pointer_down(x + width / 2.0, y + height / 2.0);
        rt.pointer_up(x + width / 2.0, y + height / 2.0);
    }
    draw(rt);
    SELECTED.with_borrow(|lines| lines.first().unwrap_or_else(|| panic!("{words} is not selected"))[0]) - x
}

#[test]
fn every_paragraph_starts_at_the_left_whatever_its_first_word() {
    let mixed = "\u{645}\u{631}\u{62d}\u{628}\u{627} then a few words";
    let arabic = "\u{645}\u{631}\u{62d}\u{628}\u{627} \u{628}\u{627}\u{644}\u{639}\u{627}\u{644}\u{645}";
    for words in [mixed, arabic] {
        for source in [
            words.to_owned(),
            format!("# {words}"),
            format!("- {words}"),
            format!("1. first\n   - {words}"),
            format!("> {words}"),
            format!("> [!NOTE]\n> {words}"),
            format!("| {words} | B |\n| - | - |\n| 1 | 2 |"),
        ] {
            let mut rt = shown(&source);
            let at = indent(&mut rt, words);
            assert!(at.abs() < 2.0, "{source:?} starts {at} from the left");
        }
    }
}

#[test]
fn a_column_keeps_its_side_whatever_the_words_of_its_cells() {
    let arabic = "\u{645}\u{631}\u{62d}\u{628}\u{627} \u{628}\u{627}\u{644}\u{639}\u{627}\u{644}\u{645}";
    let table = |rule: &str, cells: [&str; 6]| {
        let [a, b, c, d, e, f] = cells;
        shown(&format!("| {a} | {b} |\n| - | {rule} |\n| {c} | {d} |\n| {e} | {f} |"))
    };
    let mostly_arabic = [arabic, "Bo", arabic, arabic, arabic, arabic];
    let mostly_latin = ["One", "The second column", "Two", arabic, "Three", "Four"];
    for (cells, words) in [(mostly_arabic, "Bo"), (mostly_latin, arabic)] {
        let left = indent(&mut table("-", cells), words);
        assert!(left.abs() < 2.0, "{words} is {left} from the left of its column");
        let right = indent(&mut table("-:", cells), words);
        assert!(right > 10.0, "{words} is {right} from the left of a column on the right");
    }
}

#[test]
fn the_mark_of_a_list_stays_at_its_left_whatever_its_first_word() {
    let words = "\u{645}\u{631}\u{62d}\u{628}\u{627}";
    let rt = shown(&format!("1. {words}"));
    let left = |text: &str| rt.elements().into_iter().rfind(|element| element.text.as_deref().is_some_and(|all| all.starts_with(text))).expect(text).rect[0];
    assert!(left("1.") < left(words), "{} {}", left("1."), left(words));
}
