use super::format::{self, ClockFormat, Locale, TimeWords};
use super::images::{self, fit};
use super::links::{Link, is_safe_url, with_links};
use super::lru::Lru;
use super::markdown::{self, Block, Callout};
use super::preferences::{Preferences, Problem};
use super::shell_code::{Family, command_of, is_shell_language, one_line};
use super::submenu::{self, Item, Side, Size, menu_place, submenu_place};
use super::{media, platform};
use jiff::tz::TimeZone;

fn paris() -> TimeZone {
    TimeZone::get("Europe/Paris").unwrap()
}

fn ms(text: &str) -> i64 {
    let local: jiff::civil::DateTime = text.parse().unwrap();
    paris().to_zoned_datetime(local).unwrap().timestamp().as_millisecond()
}

/// The same text as Node's Intl, on the values of `intl-values.ts`.
#[test]
fn numbers_and_dates_are_written_as_intl_writes_them() {
    let cases: serde_json::Value = serde_json::from_str(include_str!("intl-values.json")).unwrap();
    let mut wrong = Vec::new();
    let mut check = |what: String, got: String, want: &serde_json::Value| {
        if want.as_str() != Some(got.as_str()) {
            wrong.push(format!("{what}: {got:?}, the page {want}"));
        }
    };
    for case in cases.as_array().unwrap() {
        let locale = if case["language"] == "fr" { Locale::Fr } else { Locale::En };
        let numbers = case["numbers"].as_array().unwrap();
        assert_eq!(numbers.len(), 200);
        for row in numbers {
            let value = row[0].as_f64().unwrap();
            let whole = value.floor() as u64;
            let share = if value > 100.0 { value % 1.0 } else { value };
            check(format!("{locale:?} count {value}"), format::short_count(locale, whole), &row[1]);
            check(format!("{locale:?} size {value}"), format::size(locale, whole), &row[2]);
            check(format!("{locale:?} dollars {value}"), format::dollars(locale, value, false), &row[3]);
            check(format!("{locale:?} round dollars {value}"), format::dollars(locale, value, true), &row[4]);
            check(format!("{locale:?} tokens {value}"), format::tokens(locale, whole), &row[5]);
            check(format!("{locale:?} percent {share}"), format::percent(locale, share), &row[6]);
        }
        for row in case["times"].as_array().unwrap() {
            let at = row[0].as_i64().unwrap();
            let clock = match row[1].as_str().unwrap() {
                "12h" => ClockFormat::H12,
                "24h" => ClockFormat::H24,
                _ => ClockFormat::Auto,
            };
            let zone = paris();
            check(format!("{locale:?} clock {at}"), format::clock(locale, clock, &zone, at), &row[2]);
            check(format!("{locale:?} log time {at}"), format::log_time(locale, clock, &zone, at), &row[3]);
            check(format!("{locale:?} hour {at}"), format::hour(locale, clock, &zone, at), &row[4]);
            check(format!("{locale:?} day {at}"), format::day(locale, &zone, at), &row[5]);
            check(format!("{locale:?} weekday {at}"), format::weekday(locale, &zone, at).into(), &row[6]);
        }
    }
    assert!(wrong.is_empty(), "{} differ, first: {:#?}", wrong.len(), &wrong[..wrong.len().min(15)]);
}

/// accepts drive and UNC roots, including a drive root, and rejects relative Windows paths
#[test]
fn absolute_folders() {
    for folder in ["C:\\", "D:\\My Projects", "D:/code", "\\\\server\\share", "/home/me"] {
        assert!(format::is_absolute_folder(folder), "{folder}");
    }
    for folder in ["C:relative", "code", "\\relative", "", "é:\\x"] {
        assert!(!format::is_absolute_folder(folder), "{folder}");
    }
}

/// shows and searches Windows folders with spaces and either separator
#[test]
fn windows_folders() {
    assert_eq!(format::folder_name("D:\\My Projects\\garden"), "garden");
    assert_eq!(format::folder_name("/"), "/");
    assert_eq!(format::split_path("D:\\code\\app.ts"), ("D:\\code\\", "app.ts"));
    assert_eq!(format::home_relative("C:\\Users\\Ada\\code\\garden"), "C:\\Users\\Ada\\code\\garden");
    assert_eq!(format::home_relative("C:/Users/Ada/Journal"), "C:\\Users\\Ada\\Journal");
    assert_eq!(format::home_relative("\\\\server\\share\\notes"), "\\\\server\\share\\notes");
    assert_eq!(format::home_relative("/Users/Ada/Journal"), "~/Journal");
    assert_eq!(format::home_relative("/opt/Users/Ada"), "/opt/Users/Ada");
}

/// drops the separator ending a parent folder, except for a root
#[test]
fn trailing_separator() {
    for (from, to) in [("D:\\Projets\\", "D:\\Projets"), ("~/code/", "~/code"), ("~/", "~"), ("C:\\", "C:\\"), ("/", "/")] {
        assert_eq!(format::without_trailing_separator(from), to);
    }
}

/// writes a time of day as the user chose, also after the language or the time format changed
#[test]
fn time_of_day() {
    let (zone, at) = (paris(), ms("2026-12-10T14:05"));
    assert_eq!(format::clock(Locale::En, ClockFormat::H12, &zone, at), "02:05 PM");
    assert_eq!(format::clock(Locale::En, ClockFormat::H24, &zone, at), "14:05");
    assert_eq!(format::clock(Locale::Fr, ClockFormat::Auto, &zone, at), "14:05");
}

/// shows a message preview without its markdown marks
#[test]
fn preview_without_marks() {
    assert_eq!(format::without_marks("Fait : `leo.txt` contient **BONJOUR**"), "Fait : leo.txt contient BONJOUR");
    assert_eq!(format::without_marks("## Bilan\n- [la PR](https://example.com) est ~~fermée~~ ouverte"), "Bilan la PR est fermée ouverte");
    assert_eq!(format::without_marks("2 * 3 = 6"), "2 * 3 = 6");
}

/// shortens a count for a chip, cut and never rounded up
#[test]
fn short_counts() {
    let written: Vec<String> = [0, 999, 1000, 1999, 2027, 9999, 11_402, 999_999, 1_250_000].map(|count| format::short_count(Locale::En, count)).into();
    assert_eq!(written, ["0", "999", "1k", "1.9k", "2k", "9.9k", "11k", "999k", "1.2M"]);
    assert_eq!(format::short_count(Locale::Fr, 1402), "1,4k");
}

struct Words;
impl TimeWords for Words {
    fn seconds(&self, count: u64) -> String {
        format!("{count}s")
    }
    fn minutes(&self, count: u64) -> String {
        format!("{count}m")
    }
    fn hours(&self, hours: u64, minutes: &str) -> String {
        format!("{hours}h{minutes}")
    }
    fn days(&self, count: u64) -> String {
        format!("{count}d")
    }
    fn just_now(&self) -> String {
        "now".into()
    }
    fn ago(&self, duration: &str) -> String {
        format!("{duration} ago")
    }
    fn since(&self, duration: &str) -> String {
        format!("for {duration}")
    }
    fn today(&self) -> String {
        "today".into()
    }
    fn tomorrow(&self) -> String {
        "tomorrow".into()
    }
    fn on_date(&self, day: u8, month: &str) -> String {
        format!("on {month}/{day}")
    }
    fn at(&self, day: &str, time: &str) -> String {
        format!("{day} at {time}")
    }
}

#[test]
fn durations_ages_and_countdowns() {
    let written: Vec<String> = [-5, 499, 59_499, 59_500, 3_599_000, 3_600_000 + 300_000, 86_400_000 * 2].map(|span| format::duration(&Words, span)).into();
    assert_eq!(written, ["0s", "0s", "59s", "1m", "59m", "1h05", "2d"]);
    assert_eq!(format::countdown(272_000), "4:32");
    assert_eq!(format::countdown(1), "0:01");
    assert_eq!(format::countdown(-1), "0:00");
    assert_eq!(format::age(&Words, 59_999), "now");
    assert_eq!(format::ago(&Words, 180_000), "3m ago");
    assert_eq!(format::since(&Words, 1000, 181_000), "for 3m");
    assert_eq!(format::minutes(&Words, 40.6), "41m");
    assert_eq!(format::minutes(&Words, 3130.0), "52h10");
}

/// names the windows and says when they free up, relative to today
#[test]
fn a_usage_window_frees_up_today_tomorrow_a_day_or_a_date() {
    use crate::state::accounts::windows::quota_window_name;
    assert_eq!(quota_window_name("seven_day_extra_usage"), "seven day extra usage");
    assert_ne!(quota_window_name("seven_day"), "seven day");
    let (zone, now) = (paris(), ms("2026-12-23T18:00"));
    let label = |at: &str| format::reset_label(&Words, Locale::En, &zone, ms(at), now);
    assert_eq!(label("2026-12-23T19:40"), "today at 19:40");
    assert_eq!(label("2026-12-24T08:00"), "tomorrow at 08:00");
    assert_eq!(label("2026-12-28T14:00"), "Monday at 14:00");
    assert_eq!(label("2027-01-02T14:00"), "on 01/2 at 14:00");
    // Unix seconds
    assert_eq!(format::reset_label(&Words, Locale::En, &zone, ms("2026-12-23T19:40") / 1000, now), "today at 19:40");
    assert!(format::has_reset(Some(now / 1000), now));
    assert!(format::has_reset(Some(now - 1), now));
    assert!(!format::has_reset(Some(now + 1), now));
    assert!(!format::has_reset(None, now));
}

#[test]
fn plurals_capitals_and_usage_levels() {
    assert_eq!(format::plural(Locale::En, 0, "session", "sessions"), "0 sessions");
    assert_eq!(format::plural(Locale::Fr, 0, "session", "sessions"), "0 session");
    assert_eq!(format::plural(Locale::En, 1, "session", "sessions"), "1 session");
    assert_eq!(format::plural(Locale::Fr, 2, "session", "sessions"), "2 sessions");
    assert_eq!(format::capitalized("élan"), "Élan");
    assert_eq!(format::capitalized(""), "");
}

/// says how worrying a usage is
#[test]
fn a_usage_is_calm_rising_or_high() {
    assert_eq!([0.2, 0.69, 0.7, 0.75, 0.9, 0.95].map(format::usage_level), ["calm", "calm", "rising", "rising", "high", "high"]);
}

fn link(text: &'static str, href: &'static str) -> Link<'static> {
    Link { text, href, label: None, before: "" }
}

const PR: &str = "https://github.com/Fantomiald/open-space/pull/52";

/// leaves a copy without links as it is
#[test]
fn no_links() {
    assert_eq!(with_links("Just words,\nover two lines.", &[]), "Just words,\nover two lines.");
}

/// writes a link out as Markdown, keeping the text around it and its line breaks
#[test]
fn a_link_written_out() {
    assert_eq!(with_links("Opened:\nopen-space #52, ready.", &[link("open-space #52", PR)]), format!("Opened:\n[open-space #52]({PR}), ready."));
}

/// gives each of two links with the same text its own address
#[test]
fn two_links_with_one_text() {
    let links = [link("here", "https://example.org/a"), link("here", "https://example.org/b")];
    assert_eq!(with_links("The PR is here and the docs are here.", &links), "The PR is [here](https://example.org/a) and the docs are [here](https://example.org/b).");
}

/// finds the link after the same words written before it in the selection
#[test]
fn a_link_after_its_own_words() {
    let links = [Link { before: "PR #52 is up: ", ..link("PR #52", PR) }];
    assert_eq!(with_links("PR #52 is up: PR #52", &links), format!("PR #52 is up: [PR #52]({PR})"));
}

/// leaves a link whose text is its address, with or without the scheme
#[test]
fn a_bare_address() {
    let links = [
        link(PR, PR),
        link("example.org/docs/", "https://example.org/docs/"),
        link("www.example.org", "http://www.example.org"),
        link("ada@example.org", "mailto:ada@example.org"),
    ];
    let plain = format!("{PR} example.org/docs/ www.example.org ada@example.org");
    assert_eq!(with_links(&plain, &links), plain);
}

/// keeps the address of a link the selection cut, but not of a bare address cut in two
#[test]
fn a_cut_link() {
    let cut = [Link { label: Some("open-space #52"), ..link("en-space #52", PR) }];
    assert_eq!(with_links("en-space #52 and more", &cut), format!("[en-space #52]({PR}) and more"));
    let bare = [Link { label: Some("https://github.com/Fantomiald"), ..link("hub.com/Fantomiald", "https://github.com/Fantomiald") }];
    assert_eq!(with_links("hub.com/Fantomiald and more", &bare), "hub.com/Fantomiald and more");
}

/// writes out only http(s) and mailto addresses
#[test]
fn only_safe_addresses() {
    let links = [link("top", "#top"), link("run", "javascript:alert(1)"), link("file", "/attachments/a.txt"), link("mail", "mailto:ada@example.org")];
    assert_eq!(with_links("top, run, file, mail", &links), "top, run, file, [mail](mailto:ada@example.org)");
    for safe in ["http://a", "HTTPS://a", "MailTo:a@b"] {
        assert!(is_safe_url(safe), "{safe}");
    }
    for unsafe_url in [" https://a", "https:/a", "javascript:https://a", "file:///etc/passwd", "data:text/html,x", "//a.org", "", "éééééé"] {
        assert!(!is_safe_url(unsafe_url), "{unsafe_url}");
    }
}

/// skips a link whose text is not in the copy, and goes on with the next one
#[test]
fn a_missing_link() {
    let links = [link("gone", "https://example.org/gone"), link("docs", "https://example.org/docs")];
    assert_eq!(with_links("Read the docs", &links), "Read the [docs](https://example.org/docs)");
}

/// escapes the brackets of a link text, so the copy reads back as one link
#[test]
fn brackets_in_a_link() {
    assert_eq!(with_links("see a]b", &[link("a]b", "https://x.org/")]), "see [a\\]b](https://x.org/)");
}

/// callouts: title, icon and Markdown inside, any other quote left as a quote
#[test]
fn callouts() {
    assert_eq!(markdown::callout("[!TIP]\nUse **this**.\n\n- one"), Some((Callout::Tip, "Use **this**.\n\n- one")));
    for (mark, kind) in [("NOTE", Callout::Note), ("IMPORTANT", Callout::Important), ("WARNING", Callout::Warning), ("CAUTION", Callout::Caution)] {
        assert_eq!(markdown::callout(&format!("[!{mark}]\nx")), Some((kind, "x")));
    }
    for quote in ["plain", "[!OTHER]\nx", "[!NOTE] same line", "see [!NOTE]"] {
        assert_eq!(markdown::callout(quote), None, "{quote}");
    }
}

fn text(source: &str) -> Block {
    Block::Text(source.into())
}

fn section(title: &str, blocks: Vec<Block>) -> Block {
    Block::Section { title: title.into(), blocks }
}

/// sections: closed, with Markdown inside, nested and followed by the rest of the message
#[test]
fn sections_nested() {
    let source = "Before\n<details>\n<summary>The **title**</summary>\n\n| a |\n|---|\n| 1 |\n\n<details><summary>Inner</summary>\n\ndeep\n\n</details>\n\n> [!NOTE]\n> x\n\n</details>\n\nAfter";
    let inside = vec![text("| a |\n|---|\n| 1 |"), section("Inner", vec![text("deep")]), text("> [!NOTE]\n> x")];
    assert_eq!(markdown::blocks(source), [text("Before"), section("The **title**", inside), text("After")]);
}

/// sections: tags shown as code are not sections, and do not close one
#[test]
fn sections_in_code() {
    let shown = "```html\n<details><summary>x</summary>y</details>\n```";
    assert_eq!(markdown::blocks(shown), [text(shown)]);
    let source = "<details><summary>x</summary>\n\nthe `</details>` tag\n\n```html\n</details>\n```\n\nend\n\n</details>\n\nafter";
    assert_eq!(markdown::blocks(source), [section("x", vec![text("the `</details>` tag\n\n```html\n</details>\n```\n\nend")]), text("after")]);
}

/// sections: no attribute, no HTML in the title or the content
#[test]
fn sections_take_no_attribute() {
    for source in ["<details onclick=\"alert(1)\"><summary>x</summary>y</details>", "<details><summary onclick=\"alert(1)\">x</summary>y</details>"] {
        assert_eq!(markdown::blocks(source), [text(source)]);
    }
}

/// sections: one never closed goes to the end, and a pile of them stays bounded
#[test]
fn sections_bounded() {
    assert_eq!(markdown::blocks("<details><summary>x</summary>\n\nstill writing"), [section("x", vec![text("still writing")])]);
    assert_eq!(markdown::blocks("<details>\n<summary>half a ti"), [text("<details>\n<summary>half a ti")]);
    let mut blocks = markdown::blocks(&"<details><summary>x</summary>\n\n".repeat(5000));
    let mut depth = 0;
    while let Some(Block::Section { blocks: inside, .. }) = blocks.into_iter().next() {
        depth += 1;
        blocks = inside;
    }
    assert_eq!(depth, 8);
}

/// a color code gets its square, only when it is one
#[test]
fn color_codes() {
    for color in ["#FF5733", "#abc", "#AABBCCDD"] {
        assert!(markdown::is_color(color), "{color}");
    }
    for code in ["#ABCD", "#GGGGGG", "#12345", "#FF5733;x", "x #FF5733", "#fff\" onload=\"x", "<b>"] {
        assert!(!markdown::is_color(code), "{code}");
    }
}

/// a diagram is drawn only once its block is closed; its text stays there to copy
#[test]
fn a_diagram_once_closed() {
    assert!(!markdown::is_diagram("mermaid", "```mermaid\ngraph TD\nA --> B"));
    assert!(markdown::is_diagram("Mermaid", "```mermaid\ngraph TD\nA --> B\n```\n"));
    assert!(markdown::is_diagram("mermaid", "~~~mermaid\npie\n  ~~~"));
    assert!(!markdown::is_diagram("js", "```js\nx\n```"));
}

// The page's diagrams and colours are made by libraries of the page (mermaid, CodeMirror); the window draws both
// with its toolkit.
// not carried: a diagram: nothing for a wrong one, colors left to the page for a right one
// because: the window's toolkit draws diagrams, no SVG is made here
// not carried: a diagram: a node its text paints light keeps a dark label in every theme
// because: the window's toolkit draws diagrams, no SVG is made here
// not carried: a diagram: a table keeps light text on its own card, a timeline has round cards
// because: the window's toolkit draws diagrams, no SVG is made here
// not carried: a diagram cannot loosen its settings, link, load or run anything
// because: the window's toolkit draws diagrams without a browser: there is nothing to link, load or run
// not carried: wraps the tokens of a known language in the editor classes
// because: the window colours code with its toolkit's highlighter, no HTML
// not carried: escapes the code, inside and outside the tokens
// because: no HTML is written
// not carried: keeps the line breaks of the block
// because: the window colours code with its toolkit's highlighter
// not carried: colours the lines of a file by its name, one HTML line per line
// because: the window colours code with its toolkit's highlighter
// not carried: leaves a block in a language it does not know as it is
// because: the window colours code with its toolkit's highlighter

/// are those in a shell language, whatever its case
#[test]
fn shell_languages() {
    for language in ["bash", "SH", "zsh", "console", "PowerShell", "pwsh", "cmd", "bat"] {
        assert!(is_shell_language(language), "{language}");
    }
    for language in ["js", "ts", "python", "bashful", ""] {
        assert!(!is_shell_language(language), "{language}");
    }
}

/// give the command without the line break that would run it
#[test]
fn no_final_line_break() {
    assert_eq!(command_of("npm install\nnpm test\n", "bash"), "npm install\nnpm test");
}

/// drop the control characters, so a block cannot leave the bracketed paste and run on a click
#[test]
fn no_control_characters() {
    assert_eq!(command_of("echo hi\u{1b}[201~\nrm -rf x\r\n", "bash"), "echo hi[201~\nrm -rf x");
    assert_eq!(command_of("a\u{7f}b\u{9b}c", "sh"), "abc");
    assert_eq!(command_of("printf \"a\tb\"", "sh"), "printf \"a\tb\"");
}

/// keep a shell block’s "$" as it is: only a console block has prompts
#[test]
fn dollar_outside_console() {
    assert_eq!(command_of("echo $ HOME\n$ ls", "sh"), "echo $ HOME\n$ ls");
}

/// keep only the commands of a console block, without their prompt
#[test]
fn console_commands() {
    assert_eq!(command_of("$ npm install\nadded 5 packages\n$ cat <<EOF\n> hello\n> EOF\nhello", "console"), "npm install\ncat <<EOF\nhello\nEOF");
}

/// keep a console block without any prompt whole
#[test]
fn console_without_prompt() {
    assert_eq!(command_of("npm run build\nnpm start", "console"), "npm run build\nnpm start");
}

/// becomes one command line, each command separated as its shell separates them, blank lines dropped
#[test]
fn one_command_line() {
    let lines = [Family::Cmd, Family::PowerShell, Family::Posix].map(|family| one_line("npm install\n\nnpm test\n", family));
    assert_eq!(lines, ["npm install & npm test", "npm install; npm test", "npm install; npm test"]);
}

/// joins a line that goes on to the next one, without its continuation
#[test]
fn continuations() {
    assert_eq!(one_line("dir ^\r\n  /s\r\necho done", Family::Cmd), "dir /s & echo done");
    assert_eq!(one_line("Get-ChildItem `\n  -Recurse", Family::PowerShell), "Get-ChildItem -Recurse");
    assert_eq!(one_line("docker run \\\n  -it ubuntu", Family::Posix), "docker run -it ubuntu");
}

/// keeps a POSIX block valid: no separator right after then, do, else, in, an opened group or an operator
#[test]
fn posix_blocks() {
    for (block, line) in [
        ("if [ -f package.json ]; then\n  echo yes\nelse\n  echo no\nfi", "if [ -f package.json ]; then echo yes; else echo no; fi"),
        ("if [ -f x ]\nthen\n  echo a\nelif [ -f y ]; then\n  echo b\nfi", "if [ -f x ]; then echo a; elif [ -f y ]; then echo b; fi"),
        ("for f in *.ts; do\n  echo \"$f\"\ndone", "for f in *.ts; do echo \"$f\"; done"),
        ("while read -r line\ndo\n  echo \"$line\"\ndone < list.txt", "while read -r line; do echo \"$line\"; done < list.txt"),
        ("git log --oneline |\n  head -5 |\n  wc -l", "git log --oneline | head -5 | wc -l"),
        ("npm ci &&\n  npm test ||\n  echo failed", "npm ci && npm test || echo failed"),
        ("build() {\n  npm run build\n  echo done\n}\nbuild", "build() { npm run build; echo done; }; build"),
        ("echo $(date)\necho next", "echo $(date); echo next"),
    ] {
        assert_eq!(one_line(block, Family::Posix), line);
    }
}

/// keeps a case statement valid, its patterns on their own lines or not
#[test]
fn case_statements() {
    let line = "case \"$1\" in start) echo go ;; *) echo no ;; esac";
    assert_eq!(one_line("case \"$1\" in\n  start) echo go ;;\n  *) echo no ;;\nesac", Family::Posix), line);
    assert_eq!(one_line("case \"$1\" in\n  start)\n    echo go\n    ;;\n  *)\n    echo no\n    ;;\nesac", Family::Posix), line);
}

/// pastes a PowerShell block comment as it is, so its closing line is not taken for a comment
#[test]
fn powershell_block_comment() {
    assert_eq!(one_line("<#\nhelp\n#>\nGet-Date", Family::PowerShell), "<#\nhelp\n#>\nGet-Date");
}

/// keeps a PowerShell pipeline, script block, else and catch valid
#[test]
fn powershell_blocks() {
    for (block, line) in [
        (
            "Get-ChildItem -Recurse |\n  Where-Object {\n    $_.Length -gt 1kb\n  } |\n  Select-Object Name",
            "Get-ChildItem -Recurse | Where-Object { $_.Length -gt 1kb; } | Select-Object Name",
        ),
        ("if ($x -eq 1) {\n  \"one\"\n}\nelse {\n  \"other\"\n}", "if ($x -eq 1) { \"one\"; } else { \"other\"; }"),
        ("try {\n  Get-Item nope\n}\ncatch {\n  \"caught\"\n}", "try { Get-Item nope; } catch { \"caught\"; }"),
        ("$ok = $true -and\n  $false\n$list = 1,\n  2", "$ok = $true -and $false; $list = 1, 2"),
    ] {
        assert_eq!(one_line(block, Family::PowerShell), line);
    }
}

/// keeps a cmd block in parentheses valid
#[test]
fn cmd_blocks() {
    assert_eq!(
        one_line("if exist package.json (\n  echo yes\n  echo again\n) else (\n  echo no\n)", Family::Cmd),
        "if exist package.json ( echo yes & echo again ) else ( echo no )"
    );
    assert_eq!(one_line("npm ci &&\n  npm test", Family::Cmd), "npm ci && npm test");
}

/// drops the lines that are only a comment, and gives a block with a comment after a command as it is
#[test]
fn comments() {
    assert_eq!(one_line("# install\nnpm i\nnpm test", Family::Posix), "npm i; npm test");
    assert_eq!(one_line("# install\nnpm i\nnpm test", Family::PowerShell), "npm i; npm test");
    assert_eq!(one_line("REM go\n:: again\nrem more\ndir", Family::Cmd), "dir");
    assert_eq!(one_line("npm i # deps\nnpm test\n", Family::Posix), "npm i # deps\nnpm test");
    assert_eq!(one_line("dir & REM list\necho done", Family::Cmd), "dir & REM list\necho done");
    assert_eq!(one_line("echo \"a # b\"\necho c#d", Family::Posix), "echo \"a # b\"; echo c#d");
}

/// gives a block with a string left open at the end of a line as it is
#[test]
fn open_strings() {
    assert_eq!(one_line("echo \"a\nb\"", Family::Posix), "echo \"a\nb\"");
    assert_eq!(one_line("echo 'a\nb'\n", Family::PowerShell), "echo 'a\nb'");
    assert_eq!(one_line("echo \"a\nb\"", Family::Cmd), "echo \"a\nb\"");
}

/// does not take a command ending with a parenthesis in a case for a pattern
#[test]
fn case_and_parenthesis() {
    assert_eq!(one_line("case $x in\n a)\n v=$(date)\n echo $v\n ;;\nesac", Family::Posix), "case $x in a) v=$(date); echo $v ;; esac");
}

/// gives a here-document as it is, only without its last line break
#[test]
fn here_document() {
    assert_eq!(one_line("cat <<EOF > notes.txt\nhello\nEOF\n", Family::Posix), "cat <<EOF > notes.txt\nhello\nEOF");
}

/// lets go of the entry used least recently once full
#[test]
fn lru_lets_go() {
    let mut cache = Lru::new(2);
    cache.set("a", 1);
    cache.set("b", 2);
    assert_eq!(cache.get(&"a"), Some(&1));
    cache.set("c", 3);
    assert_eq!(cache.get(&"b"), None);
    assert_eq!(cache.get(&"a"), Some(&1));
    assert_eq!(cache.get(&"c"), Some(&3));
    assert_eq!(cache.len(), 2);
}

/// keeps a key set again once, with its new value
#[test]
fn lru_set_again() {
    let mut cache = Lru::new(2);
    cache.set("a", 1);
    cache.set("a", 4);
    cache.set("b", 2);
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.get(&"a"), Some(&4));
    cache.clear();
    assert_eq!(cache.len(), 0);
}

const VIEW: Size = Size { width: 1000.0, height: 800.0 };
const MENU: Size = Size { width: 200.0, height: 150.0 };

fn beside(left: f32, right: f32, top: f32, view: Size) -> (f32, f32, Side) {
    let place = submenu_place(Item { left, right, top }, MENU, view, submenu::GAP);
    (place.0, place.1, place.2)
}

/// opens a submenu on the right of its item when it fits
#[test]
fn submenu_right() {
    assert_eq!(beside(300.0, 500.0, 100.0, VIEW), (504.0, 96.0, Side::Right));
}

/// opens it on the left when the right edge of the window is too close
#[test]
fn submenu_left() {
    assert_eq!(beside(600.0, 900.0, 100.0, VIEW), (396.0, 96.0, Side::Left));
}

/// takes the side with more room and stays inside the window when neither side fits
#[test]
fn submenu_no_room() {
    let narrow = Size { width: 450.0, height: 800.0 };
    assert_eq!(beside(100.0, 300.0, 100.0, narrow), (246.0, 96.0, Side::Right));
    assert_eq!(beside(150.0, 350.0, 100.0, narrow), (4.0, 96.0, Side::Left));
}

/// raises it when it would pass the bottom of the window
#[test]
fn submenu_bottom() {
    assert_eq!(beside(300.0, 500.0, 750.0, VIEW).1, 646.0);
}

/// opens a menu at the pointer, on its left near the right edge, raised near the bottom
#[test]
fn menu_at_the_pointer() {
    let menu = Size { width: 200.0, height: 300.0 };
    let at = |x, y, view| menu_place((x, y), menu, view, submenu::EDGE);
    assert_eq!(at(100.0, 50.0, VIEW), (100.0, 50.0));
    assert_eq!(at(950.0, 50.0, VIEW), (750.0, 50.0));
    assert_eq!(at(100.0, 700.0, VIEW), (100.0, 492.0));
    assert_eq!(at(150.0, 700.0, Size { width: 300.0, height: 200.0 }), (8.0, 8.0));
}

#[test]
fn a_picture_is_shrunk_only_when_it_has_to() {
    assert_eq!(fit(1568, 900, "image/png", 100), None);
    assert_eq!(fit(3136, 1800, "image/png", 100), Some((1568, 900)));
    assert_eq!(fit(100, 100, "image/bmp", 100), Some((100, 100)));
    assert_eq!(fit(100, 100, "image/png", images::PNG_LIMIT_BYTES + 1), Some((100, 100)));
    assert!(images::is_picture("image/heic") && !images::is_picture("text/plain"));
}

#[test]
fn widths_and_shortcuts() {
    assert!(media::is_wide(961.0) && !media::is_wide(960.0));
    assert!(media::is_split_home(705.0) && !media::is_split_home(704.0));
    assert!(media::is_small(640.0) && !media::is_small(641.0));
    assert_eq!(platform::shortcut(true, "E"), "⌘E");
    assert_eq!(platform::shortcut(false, "E"), "Ctrl+E");
    assert_eq!([platform::modifier(true), platform::option(true), platform::shift(true)], ["⌘", "⌥", "⇧"]);
    assert_eq!([platform::modifier(false), platform::option(false), platform::shift(false)], ["Ctrl", "Alt", "Shift"]);
}

/// A folder of its own for one test, removed at its end.
struct Folder(std::path::PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("atrium-preferences-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn preferences_are_kept_between_two_starts_under_the_page_s_keys() {
    let folder = Folder::new("kept");
    let (mut first, problem) = Preferences::open(&folder.0.join("app"));
    assert!(problem.is_none());
    assert_eq!(first.read("listWidth", 300), 300);
    first.write("listWidth", &420, false).unwrap();
    first.write("listFolded", &["a"], false).unwrap();
    let (second, problem) = Preferences::open(&folder.0.join("app"));
    assert!(problem.is_none());
    assert_eq!(second.read("listWidth", 0), 420);
    assert_eq!(second.read("listFolded", Vec::<String>::new()), ["a"]);
    // another shape than asked: the fallback
    assert_eq!(second.read("listFolded", 7), 7);
    let file: serde_json::Value = serde_json::from_slice(&std::fs::read(folder.0.join("app/preferences.json")).unwrap()).unwrap();
    assert_eq!(file, serde_json::json!({ "poste:listWidth": 420, "poste:listFolded": ["a"] }));
    assert_eq!(std::fs::read_dir(folder.0.join("app")).unwrap().count(), 1);
}

#[test]
fn a_preferences_file_cut_in_half_opens_as_empty_and_the_old_one_is_kept_beside() {
    let folder = Folder::new("cut");
    let file = folder.0.join("preferences.json");
    for (round, cut) in ["{\"poste:drafts\":{\"s1\":\"half a mes", "[1]"].into_iter().enumerate() {
        std::fs::create_dir_all(&folder.0).unwrap();
        std::fs::write(&file, cut).unwrap();
        let (mut preferences, problem) = Preferences::open(&folder.0);
        let Some(Problem::SetAside(aside)) = problem else { panic!("{problem:?}") };
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), cut, "round {round}");
        assert_eq!(preferences.read("drafts", 1), 1);
        preferences.write("sound", &false, false).unwrap();
    }
    assert_eq!(folder.names(), ["preferences.json", "preferences.json.broken", "preferences.json.broken-2"]);
}

#[test]
fn a_preferences_file_that_cannot_be_read_is_never_written_over() {
    let folder = Folder::new("unread");
    // a folder where the file should be: reading it fails, though something is there
    std::fs::create_dir_all(folder.0.join("preferences.json/inside")).unwrap();
    let (mut preferences, problem) = Preferences::open(&folder.0);
    assert!(matches!(problem, Some(Problem::Unreadable(_))), "{problem:?}");
    assert!(preferences.write("sound", &false, false).is_err());
    // kept for as long as the app runs
    assert!(!preferences.read("sound", true));
    assert!(folder.0.join("preferences.json/inside").exists());
}

#[test]
fn a_window_taken_out_never_writes_the_main_window_s_own_values() {
    let folder = Folder::new("out");
    let (mut out, _) = Preferences::open(&folder.0);
    for key in ["layout", "windows", "seen", "mods-open", "pip", "view", "project"] {
        out.write(key, &1, true).unwrap();
        assert_eq!(out.read(key, 0), 0, "{key}");
    }
    out.write("sound", &1, true).unwrap();
    out.write("view", &2, false).unwrap();
    assert_eq!((out.read("sound", 0), out.read("view", 0)), (1, 2));
}

/// A save the app was stopped in leaves one half-written file, which the next save takes over: they do not pile up.
#[test]
fn a_save_cut_short_leaves_nothing_behind() {
    let folder = Folder::new("stopped");
    std::fs::create_dir_all(&folder.0).unwrap();
    std::fs::write(folder.0.join("preferences.json"), "{\"poste:sound\":false}").unwrap();
    std::fs::write(folder.0.join("preferences.json.next"), "{\"poste:so").unwrap();
    let (mut preferences, problem) = Preferences::open(&folder.0);
    assert!(problem.is_none() && !preferences.read("sound", true));
    preferences.write("sound", &true, false).unwrap();
    assert_eq!(folder.names(), ["preferences.json"]);
}

#[test]
fn a_time_gone_by_is_told_to_the_second_then_to_the_minute() {
    assert_eq!(format::elapsed(&Words, -5), "0 s");
    assert_eq!(format::elapsed(&Words, 59_999), "59 s");
    assert_eq!(format::elapsed(&Words, 61_000), "1 min 01");
    assert_eq!(format::elapsed(&Words, 3_600_000), format::duration(&Words, 3_600_000));
    assert_eq!(format::rounded_minutes(0), "1 min");
    assert_eq!(format::rounded_minutes(150_000), "3 min");
}
