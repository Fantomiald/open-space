//! "@Name" in a message: another session named, by its name or its tag (shared/mentions.ts). Offsets count UTF-16 units.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use fancy_regex::Regex;

use super::js::{self, SPACES};
use super::search::fold;

/// A session named in a text: where "@Name" starts and ends, in UTF-16 units.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Mention {
    pub start: usize,
    pub end: usize,
    pub name: String,
}

struct Candidate {
    name: String,
    lower: String,
    length: usize,
}

/// The names a text is searched for, by their first letter, longest first: made once, then used on every piece of every
/// message.
pub struct Names(HashMap<char, Vec<Candidate>>);

/// A character made of one UTF-16 unit: what the page's tests of a single unit can match.
fn unit(c: Option<char>) -> Option<char> {
    c.filter(|c| c.len_utf16() == 1)
}

fn is_name_char(c: char) -> bool {
    static NAME_CHAR: LazyLock<Regex> = LazyLock::new(|| js::regex(r"^[\p{L}\p{N}_-]$"));
    NAME_CHAR.is_match(c.encode_utf8(&mut [0; 4])).unwrap_or(false)
}

/// After a name, what makes it a path instead ("@src/app.ts", "@README.md"): a separator, or a dot then a name.
fn path_goes_on(rest: &str) -> bool {
    let mut next = rest.chars();
    match next.next() {
        Some('/' | '\\') => true,
        Some('.') => unit(next.next()).is_some_and(is_name_char),
        _ => false,
    }
}

/// The first `units` UTF-16 units of `text`, when it has them and no character is cut.
fn prefix(text: &str, units: usize) -> Option<&str> {
    let end = js::byte_at(text, units);
    (js::len(&text[..end]) == units).then(|| &text[..end])
}

impl Names {
    pub fn new(names: &[String]) -> Self {
        let mut seen = HashSet::new();
        let mut unique: Vec<Candidate> = names
            .iter()
            .filter(|name| !name.is_empty() && seen.insert(name.as_str()))
            .map(|name| Candidate { name: name.clone(), lower: name.to_lowercase(), length: js::len(name) })
            .collect();
        unique.sort_by_key(|candidate| std::cmp::Reverse(candidate.length));
        let mut by_letter: HashMap<char, Vec<Candidate>> = HashMap::new();
        for candidate in unique {
            if let Some(letter) = candidate.lower.chars().next() {
                by_letter.entry(letter).or_default().push(candidate);
            }
        }
        Self(by_letter)
    }

    /// The names written at the start of `rest`, what follows an "@", in any case, longest first.
    fn written_at<'a>(&'a self, rest: &'a str) -> impl Iterator<Item = &'a Candidate> {
        let letter = rest.chars().next().and_then(|c| c.to_lowercase().next());
        let listed = letter.and_then(|letter| self.0.get(&letter)).into_iter().flatten();
        listed.filter(move |candidate| prefix(rest, candidate.length).is_some_and(|written| written.to_lowercase() == candidate.lower))
    }

    /// Every name written after an "@" of `text`, whatever stands around it: what `find` can find in any part of it.
    pub fn written(&self, text: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        text.match_indices('@')
            .flat_map(|(at, _)| self.written_at(&text[at + 1..]))
            .filter(|candidate| seen.insert(candidate.name.as_str()))
            .map(|candidate| candidate.name.clone())
            .collect()
    }

    /// The sessions named in `text` by "@" and their name, in any case: the longest name that fits wins, and an "@"
    /// inside a word (an email), a name going on ("@Anabelle" for Ana) or a path that starts like a name is none.
    pub fn find(&self, text: &str) -> Vec<Mention> {
        let mut found = Vec::new();
        // where the text was counted up to, and where the last mention ends: an "@" inside it starts none
        let (mut counted, mut units, mut done) = (0, 0, 0);
        for (at, _) in text.match_indices('@') {
            if at < done || unit(text[..at].chars().next_back()).is_some_and(|c| is_name_char(c) || c == '.') {
                continue;
            }
            let rest = &text[at + 1..];
            let name = self.written_at(rest).find_map(|candidate| {
                let written = prefix(rest, candidate.length)?;
                let after = &rest[written.len()..];
                (!unit(after.chars().next()).is_some_and(is_name_char) && !path_goes_on(after)).then_some((candidate, written.len()))
            });
            if let Some((candidate, bytes)) = name {
                units += js::len(&text[counted..at]);
                counted = at;
                done = at + 1 + bytes;
                found.push(Mention { start: units, end: units + 1 + candidate.length, name: candidate.name.clone() });
            }
        }
        found
    }
}

/// What a mention is told of a session.
#[derive(Debug, Clone, Copy)]
pub struct Named<'a> {
    pub name: &'a str,
    pub title: Option<&'a str>,
    pub tags: &'a [String],
}

/// What "@" can name a session by: its name, its title, and each of its tags.
pub fn mention_names<'a>(sessions: impl IntoIterator<Item = Named<'a>>) -> Vec<String> {
    let all = sessions.into_iter().flat_map(|session| [session.name, session.title.unwrap_or_default()].into_iter().chain(session.tags.iter().map(String::as_str)));
    all.filter(|name| !name.is_empty()).map(str::to_owned).collect()
}

/// Whether a mention found in a text names this session, by its name, its title or one of its tags.
pub fn is_named_by(mention: &str, session: Named) -> bool {
    let wanted = mention.to_lowercase();
    let is = |name: &str| name.to_lowercase() == wanted;
    is(session.name) || session.title.is_some_and(is) || session.tags.iter().any(|tag| is(tag))
}

/// An "@" being typed: where it starts, where it ends, and what follows it up to the caret.
#[derive(Debug, Clone, PartialEq)]
pub struct Typing {
    pub start: usize,
    pub end: usize,
    pub typed: String,
}

/// The "@" being typed where the caret is ("va voir @Li"), else None. A quoted path (`@"my no`) takes its spaces, and
/// ends after its closing quote when one follows the caret in the same word. A session's name takes its spaces too, as
/// long as one of `names` goes on that way.
pub fn mention_at(text: &str, caret: usize, names: &[String]) -> Option<Typing> {
    static OPENS: LazyLock<String> = LazyLock::new(|| format!(r"(?:^|[{SPACES}(])@"));
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| js::regex(&format!(r#"{}("[^"\n]*)$"#, *OPENS)));
    static CLOSING: LazyLock<Regex> = LazyLock::new(|| js::regex(&format!(r#"^[^"{SPACES}]*""#)));
    static WORD: LazyLock<Regex> = LazyLock::new(|| js::regex(&format!(r"{}([^{SPACES}@]*)$", *OPENS)));
    static SPACED: LazyLock<Regex> = LazyLock::new(|| js::regex(&format!(r#"{}([^{SPACES}@"][^\n@]*)$"#, *OPENS)));

    let split = js::byte_at(text, caret);
    let (before, after) = text.split_at(split);
    let typed_in = |pattern: &Regex| pattern.captures(before).ok().flatten().and_then(|found| found.get(1)).map(|group| group.as_str());
    if let Some(quoted) = typed_in(&QUOTED) {
        let closing = CLOSING.find(after).ok().flatten().map_or(0, |found| js::len(found.as_str()));
        return Some(Typing { start: caret - js::len(quoted) - 1, end: caret + closing, typed: quoted.to_owned() });
    }
    let typed = typed_in(&WORD).or_else(|| typed_in(&SPACED))?;
    if typed.contains(js::is_space) && !names_go_on(names, typed) {
        return None;
    }
    Some(Typing { start: caret - js::len(typed) - 1, end: caret, typed: typed.to_owned() })
}

/// Whether what is typed after an "@", spaces included ("Pull req"), is still part of a session's name, and not a whole
/// one followed by a space.
fn names_go_on(names: &[String], typed: &str) -> bool {
    let wanted = fold(typed).folded;
    let folded: Vec<String> = names.iter().map(|name| fold(name).folded).collect();
    folded.iter().any(|name| name.contains(&wanted)) && !folded.iter().any(|name| name == wanted.trim_end_matches(js::is_space))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;

    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|each| (*each).to_owned()).collect()
    }

    fn names() -> Names {
        Names::new(&words(&["PL", "Ana", "Ana Lou", "Zoé"]))
    }

    fn named(found: &[Mention]) -> Vec<&str> {
        found.iter().map(|mention| mention.name.as_str()).collect()
    }

    fn at(text: &str, caret: usize, names: &[String]) -> serde_json::Value {
        mention_at(text, caret, names).map_or(json!(null), |found| json!({ "start": found.start, "end": found.end, "typed": found.typed }))
    }

    /// finds the sessions named by "@", the longest name first, in any case
    #[test]
    fn finds_the_sessions_named() {
        assert_eq!(serde_json::to_value(names().find("va demander à @pl comment elle a fait")).expect("mentions"), json!([{ "start": 14, "end": 17, "name": "PL" }]));
        assert_eq!(named(&names().find("@Ana Lou et @Ana, puis @zoé.")), ["Ana Lou", "Ana", "Zoé"]);
    }

    /// skips an email, a name that goes on, and a name no session has
    #[test]
    fn skips_what_is_no_mention() {
        assert_eq!(names().find("écris à pl@example.com, @Anabelle ou @Bob"), []);
    }

    /// reads the "@" being typed under the caret
    #[test]
    fn reads_the_at_being_typed() {
        assert_eq!(at("va voir @Li", 11, &[]), json!({ "start": 8, "end": 11, "typed": "Li" }));
        assert_eq!(at("@", 1, &[]), json!({ "start": 0, "end": 1, "typed": "" }));
        assert_eq!(at("pl@exa", 6, &[]), json!(null));
        assert_eq!(at("@Li puis", 8, &[]), json!(null));
        assert_eq!(at("😀 @Li", 6, &[]), json!({ "start": 3, "end": 6, "typed": "Li" }), "in UTF-16 units");
    }

    /// goes on after a space while a session’s name does, accents and case aside
    #[test]
    fn goes_on_after_a_space_while_a_name_does() {
        let long = words(&["Pull requests en attente", "Ana", "Ana Lou", "Équipe été"]);
        let typed = |text: &str| mention_at(text, super::js::len(text), &long).map(|found| found.typed);
        let some = |typed: &str| Some(typed.to_owned());
        assert_eq!(typed("après @pull "), some("pull "));
        assert_eq!(typed("après @pull req"), some("pull req"));
        assert_eq!(typed("@requests en att"), some("requests en att"));
        assert_eq!(typed("@equipe é"), some("equipe é"));
        assert_eq!(typed("@ana l"), some("ana l"));
        assert_eq!(typed("@Ana "), None, "a whole name is done: Enter sends");
        assert_eq!(typed("@Pull requests en attente "), None);
        assert_eq!(typed("@pull puis autre chose"), None);
        assert_eq!(typed("@pull\nreq"), None);
        assert_eq!(typed("@src/app.ts puis"), None);
    }

    /// reads a quoted path being typed, spaces included, up to its closing quote after the caret
    #[test]
    fn reads_a_quoted_path_being_typed() {
        assert_eq!(at("lis @\"my no", 11, &[]), json!({ "start": 4, "end": 11, "typed": "\"my no" }));
        assert_eq!(at("lis @\"my docs/\" vite", 14, &[]), json!({ "start": 4, "end": 15, "typed": "\"my docs/" }));
        assert_eq!(at("lis @\"my f puis \"ceci\"", 10, &[]), json!({ "start": 4, "end": 10, "typed": "\"my f" }));
        assert_eq!(at("lis @\"my notes.txt\" ", 20, &[]), json!(null));
    }

    /// does not take a path for a session of the same name
    #[test]
    fn does_not_take_a_path_for_a_session() {
        let listed = Names::new(&words(&["src", "PL", "README"]));
        assert_eq!(listed.find("lis @src/command/Composer.tsx et @README.md"), []);
        assert_eq!(listed.find("voir @src\\lib"), []);
        assert_eq!(named(&listed.find("demande à @src, puis à @PL.")), ["src", "PL"]);
    }

    /// names a session by any of its tags too
    #[test]
    fn names_a_session_by_its_tags() {
        let tags = words(&["dark mode", "Pro"]);
        let iris = Named { name: "Iris", title: None, tags: &tags };
        let listed = mention_names([iris, Named { name: "PL", title: None, tags: &[] }]);
        assert_eq!(listed, words(&["Iris", "dark mode", "Pro", "PL"]));
        assert_eq!(named(&Names::new(&listed).find("demande à @dark mode, @pro et @pl")), ["dark mode", "Pro", "PL"]);
        assert!(is_named_by("Dark Mode", iris));
        assert!(is_named_by("pro", iris));
        assert!(is_named_by("iris", iris));
        assert!(!is_named_by("PL", iris));
    }

    /// names a session by its title too
    #[test]
    fn names_a_session_by_its_title() {
        let tags = words(&["landing"]);
        let landing = Named { name: "PL", title: Some("Landing page, nom à changer"), tags: &tags };
        let listed = mention_names([landing, Named { name: "Iris", title: None, tags: &[] }]);
        assert_eq!(listed, words(&["PL", "Landing page, nom à changer", "landing", "Iris"]));
        assert_eq!(named(&Names::new(&listed).find("demande à @landing page, nom à changer puis @iris")), ["Landing page, nom à changer", "Iris"]);
        assert!(is_named_by("landing page, nom à changer", landing));
        assert!(!is_named_by("Landing page", landing));
    }

    /// finds nothing in a text without "@", and ignores an empty name
    #[test]
    fn finds_nothing_without_an_at() {
        assert_eq!(names().find("Ana et PL"), []);
        let listed = Names::new(&words(&["", "Ana"]));
        assert_eq!(listed.find("@ seul, @"), []);
        assert_eq!(serde_json::to_value(listed.find("@Ana")).expect("mentions"), json!([{ "start": 0, "end": 4, "name": "Ana" }]));
    }

    /// answers the same on a second call with the same names, whose list it leaves as it was
    #[test]
    fn answers_the_same_twice() {
        let list = words(&["Ana", "Ana Lou", "Élodie", "2nd"]);
        let listed = Names::new(&list);
        let read = || listed.find("@ANA LOU, @élodie, @ÉLODIE, @2nd et @ana").into_iter().map(|mention| mention.name).collect::<Vec<_>>();
        assert_eq!(read(), words(&["Ana Lou", "Élodie", "Élodie", "2nd", "Ana"]));
        assert_eq!(read(), words(&["Ana Lou", "Élodie", "Élodie", "2nd", "Ana"]));
        assert_eq!(list, words(&["Ana", "Ana Lou", "Élodie", "2nd"]));
    }

    /// The processor time this thread took: other programs at work on the computer do not count.
    #[cfg(target_os = "macos")]
    fn thread_time() -> Duration {
        unsafe extern "C" {
            fn clock_gettime_nsec_np(clock: u32) -> u64;
        }
        const THREAD_CPUTIME: u32 = 16;
        // SAFETY: a function of the system's C library that takes a number and gives one
        Duration::from_nanos(unsafe { clock_gettime_nsec_np(THREAD_CPUTIME) })
    }

    /// The time that went by, where the system's own count is not asked.
    #[cfg(not(target_os = "macos"))]
    fn thread_time() -> Duration {
        static FROM: LazyLock<std::time::Instant> = LazyLock::new(std::time::Instant::now);
        FROM.elapsed()
    }

    /// stays quick with thousands of names, called for every piece of every message
    #[test]
    fn stays_quick_with_thousands_of_names() {
        let many: Vec<String> = (0..5000u32).map(|i| format!("{} session {i}{}", char::from(97 + (i % 26) as u8), " b".repeat((i * 7 % 13) as usize))).collect();
        let from = thread_time();
        let listed = Names::new(&many);
        for _ in 0..1000 {
            assert_eq!(listed.find("a piece of a message with no name in it").len(), 0);
            assert_eq!(listed.find(&format!("ask @{} about it", many[25])).len(), 1);
        }
        let spent = (thread_time() - from).as_millis();
        // far over what it takes (a busy machine runs it several times slower), far under rebuilding the list each call
        assert!(spent < 2000, "{spent} ms");
    }

    /// lists every name written after an "@", whatever stands around it: Markdown decides what is a mention
    #[test]
    fn lists_every_name_written() {
        let mut written = names().written("_@ana_ and @Ana Lou");
        written.sort();
        assert_eq!(written, ["Ana", "Ana Lou"]);
        assert_eq!(names().written("Ana, pl@example.com and @Bob"), Vec::<String>::new());
        assert_eq!(names().written("no one here"), Vec::<String>::new());
    }
}
