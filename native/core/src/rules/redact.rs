//! What Settings > Logs may show of an error or a toast (shared/redact.ts): the keys it might carry masked, the user's
//! home folder as "~", and no longer than MAX_LOG_TEXT. The server runs it before keeping a line, with the values it
//! knows to be secret.

use std::borrow::Cow;
use std::sync::LazyLock;

use fancy_regex::{Captures, Regex, RegexBuilder};

use super::js::{self, SPACES};

pub const MASK: &str = "•••";
pub const MAX_LOG_TEXT: usize = 2000;
/// A known value this long or longer is masked wherever it is, even inside a word.
const MIN_KNOWN_LENGTH: usize = 4;
/// A short known value is masked only standing alone, never inside a word ("ab" in "table").
const SHORT_KNOWN_LENGTH: usize = 2;
/// How far back from the early cut a whitespace is looked for; without one, that much is dropped.
const CUT_MARGIN: usize = 256;

/// What a rule leaves of a match.
enum Shown {
    /// a template, with the match's groups
    As(&'static str),
    Judged(fn(&Captures<'_, str>) -> String),
}

fn compiled(pattern: &str) -> Regex {
    // the rules run on a few thousand characters at most: room for their worst case, far over the default
    RegexBuilder::new(pattern).backtrack_limit(50_000_000).build().expect("a pattern of this code")
}

fn basic(found: &Captures<'_, str>) -> String {
    let value = &found[3];
    // "Basic dXNlcjpwYXNz", not "Basic settings": a credential holds a digit, a sign of base64, or capitals inside
    let credential = value.contains(|c: char| c.is_ascii_digit() || "=+/".contains(c)) || value.chars().skip(1).any(|c| c.is_ascii_uppercase());
    if credential { format!("{}{}{MASK}", &found[1], &found[2]) } else { found[0].to_owned() }
}

fn long_run(found: &Captures<'_, str>) -> String {
    let run = &found[0];
    let mixed = run.contains(|c: char| c.is_ascii_uppercase()) && run.contains(|c: char| c.is_ascii_lowercase()) && run.contains(|c: char| c.is_ascii_digit());
    if mixed { MASK.to_owned() } else { run.to_owned() }
}

/// Each shape a key takes in a text, and what is left of it. Run in this order: the widest shapes first.
static RULES: LazyLock<Vec<(Regex, Shown)>> = LazyLock::new(|| {
    use Shown::{As, Judged};
    // JavaScript's `\b` before and after a word, which knows ASCII letters alone
    let start = r"(?<![A-Za-z0-9_])";
    let end = r"(?![A-Za-z0-9_])";
    let space = format!("[{SPACES}]");
    let name = r"[A-Za-z0-9_.-]*(?:key|token|secret|password|passwd|pwd|pass|auth(?!or)|cookie|credential|signature)[A-Za-z0-9_.-]*";
    [
        (r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)".to_owned(), As(MASK)),
        // headers: what follows them is a key whatever its shape
        (format!(r"(?i){start}((?:proxy-)?authorization|set-cookie|cookie|x-api-key|api-key)({space}*:{space}*)[^\r\n]+"), As("$1$2•••")),
        (format!(r"(?i){start}(bearer)({space}+)[A-Za-z0-9._~+/=-]{{6,}}"), As("$1$2•••")),
        (format!(r"{start}(Basic|Token)({space}+)([A-Za-z0-9._~+/-]{{6,}}=*)"), Judged(basic)),
        // https://user:password@host
        (format!(r"(?i){start}([a-z][a-z0-9+.-]*://[^{SPACES}/:@]+:)[^{SPACES}/@]+@"), As("$1•••@")),
        // Snowkite's own addresses with a key in them (server/src/web/http/mod.rs, `logged_path`)
        (format!(r#"(/(?:mcp|secrets|hooks)/[^/{SPACES}?#'"]+/|/browser/[^/{SPACES}?#'"]+/(?:cdp|shared)/)[^/{SPACES}?#'"&)]+"#), As("$1•••")),
        // "token": "value", and secret=value in an address, a command line or an environment
        (format!(r#"(?i)("{name}"{space}*:{space}*")[^"]*"#), As("$1•••")),
        (format!(r#"(?i)(?<![A-Za-z0-9_.-])({name}=)("?)[^{SPACES}&"'#,;]+"#), As("$1$2•••")),
        // the shapes of well-known keys
        (format!(r"{start}sk-[A-Za-z0-9_-]{{16,}}"), As(MASK)),
        (format!(r"{start}(?:ghp|gho|ghs|ghu|ghr)_[A-Za-z0-9]{{20,}}|{start}github_pat_[A-Za-z0-9_]{{20,}}"), As(MASK)),
        (format!(r"{start}xox[abprs]-[A-Za-z0-9-]{{10,}}"), As(MASK)),
        (r"(?<![0-9])[0-9]{6,}:[A-Za-z0-9_-]{30,}".to_owned(), As(MASK)),
        (format!(r"{start}(?:AKIA|ASIA)[A-Z0-9]{{16}}{end}"), As(MASK)),
        (format!(r"{start}eyJ[A-Za-z0-9_-]+\.eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]*"), As(MASK)),
        // anything random enough to be one: a long hex, or a long base64 run mixing capitals, small letters and digits
        (r"(?<![A-Za-z0-9])[A-Fa-f0-9]{32,}(?![A-Za-z0-9])".to_owned(), As(MASK)),
        (r"(?<![A-Za-z0-9_+-])[A-Za-z0-9_+-]{40,}={0,2}".to_owned(), Judged(long_run)),
    ]
    .into_iter()
    .map(|(pattern, shown)| (compiled(&pattern), shown))
    .collect()
});

/// A home folder in any user's place on macOS, Linux or Windows (/Users/name, /home/name, C:\Users\name).
static ANY_HOME: LazyLock<Regex> = LazyLock::new(|| {
    compiled(&format!(r#"(?<![A-Za-z0-9_])[A-Za-z]:[\\/][Uu][Ss][Ee][Rr][Ss][\\/][^\\/{SPACES}'"`:;,)]+|(?<![A-Za-z0-9_.:/~-])/(?:Users|home)/[^/{SPACES}'"`:;,)]+"#))
});

/// `home` wherever it starts a path, written with either slash (and in any case, for a Windows one).
fn home_pattern(home: &str) -> Option<Regex> {
    let trimmed = home.trim_end_matches(['\\', '/']);
    if js::len(trimmed) < 2 {
        return None;
    }
    let windows = trimmed.contains('\\') || matches!(trimmed.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    let parts: Vec<_> = trimmed.split(['\\', '/']).enumerate().filter(|(at, part)| *at == 0 || !part.is_empty()).map(|(_, part)| fancy_regex::escape(part)).collect();
    let flags = if windows { "(?i)" } else { "" };
    let source = parts.join(r"[\\/]+");
    Regex::new(&format!(r#"{flags}{source}(?![^\\/{SPACES}'"`:;,)])"#)).ok()
}

/// `value` in base64, without padding.
fn base64_of(value: &str) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(value.len().div_ceil(3) * 4);
    for chunk in value.as_bytes().chunks(3) {
        let mut three = [0; 3];
        three[..chunk.len()].copy_from_slice(chunk);
        let bits = u32::from_be_bytes([0, three[0], three[1], three[2]]);
        out.extend((0..=chunk.len()).map(|at| char::from(DIGITS[(bits >> (18 - 6 * at)) as usize & 63])));
    }
    out
}

/// How a value shows in a text: as it is, in an address, inside a JSON string, in base64 and base64url (without padding).
fn writings_of(value: &str) -> [String; 5] {
    let mut in_address = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            in_address.push(char::from(byte));
        } else {
            in_address.push_str(&format!("%{byte:02X}"));
        }
    }
    let quoted = serde_json::Value::from(value).to_string();
    let base64 = base64_of(value);
    let url_safe = base64.replace('+', "-").replace('/', "_");
    [value.to_owned(), in_address, quoted[1..quoted.len() - 1].to_owned(), base64, url_safe]
}

/// The writings of the known values, ready to be looked for. It has no Debug: it holds the keys.
struct Masker {
    /// longest first, so that one holding another goes whole, each with whether it must stand alone
    writings: Vec<(String, bool)>,
    /// which pairs of bytes a writing starts with, to pass over every other place of a long text at once
    starts: Vec<bool>,
}

fn pair(bytes: &[u8]) -> usize {
    usize::from(bytes[0]) << 8 | usize::from(bytes[1])
}

impl Masker {
    /// `short` false: the values of 2 or 3 characters are left. A 1-character value is never looked for: it would mask
    /// every such letter of the text.
    fn new(known: &[impl AsRef<str>], short: bool) -> Self {
        let shortest = if short { SHORT_KNOWN_LENGTH } else { MIN_KNOWN_LENGTH };
        let mut writings: Vec<String> =
            known.iter().map(AsRef::as_ref).filter(|value| js::len(value) >= shortest).flat_map(writings_of).filter(|writing| js::len(writing) >= shortest).collect();
        writings.sort_by(|a, b| js::len(b).cmp(&js::len(a)).then_with(|| a.cmp(b)));
        writings.dedup();
        let mut starts = vec![false; 1 << 16];
        for writing in &writings {
            // two characters at least, so two bytes
            starts[pair(writing.as_bytes())] = true;
        }
        let writings = writings.into_iter().map(|writing| (js::len(&writing) < MIN_KNOWN_LENGTH, writing)).map(|(alone, writing)| (writing, alone)).collect();
        Self { writings, starts }
    }

    /// One pass over the text: at each place, the longest writing that is there.
    fn mask<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let bytes = text.as_bytes();
        let token = |byte: Option<&u8>| byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-');
        let mut out = String::new();
        let (mut copied, mut at) = (0, 0);
        let last = if self.writings.is_empty() { 0 } else { bytes.len().saturating_sub(1) };
        while at < last {
            let here = |(writing, alone): &&(String, bool)| {
                bytes[at..].starts_with(writing.as_bytes()) && !(*alone && (token(at.checked_sub(1).map(|before| &bytes[before])) || token(bytes.get(at + writing.len()))))
            };
            match self.starts[pair(&bytes[at..])].then(|| self.writings.iter().find(here)).flatten() {
                Some((writing, _)) => {
                    // a writing starts with a character's first byte, so these are boundaries
                    out.push_str(&text[copied..at]);
                    out.push_str(MASK);
                    at += writing.len();
                    copied = at;
                }
                None => at += 1,
            }
        }
        if copied == 0 {
            return Cow::Borrowed(text);
        }
        out.push_str(&text[copied..]);
        Cow::Owned(out)
    }
}

/// `text` with every value of `known`, however it is written (in an address, in JSON, in base64), replaced by MASK.
/// `short` false: the values of 2 or 3 characters are left, for a text the user reads as it is (a toast on screen).
pub fn mask_known(text: &str, known: &[impl AsRef<str>], short: bool) -> String {
    Masker::new(known, short).mask(text).into_owned()
}

/// The text the rules work on: at most twice MAX_LOG_TEXT (masking shortens it; the final cut comes after). It is cut at
/// the last whitespace before that, so a key-like run, which holds none, is never split and left half unmasked; with no
/// whitespace in the last CUT_MARGIN characters, those are dropped.
fn cut_before_rules(text: &str) -> &str {
    let limit = MAX_LOG_TEXT * 2;
    if text.len() <= limit {
        return text;
    }
    let (mut units, mut space, mut margin) = (0, None, 0);
    for (at, c) in text.char_indices() {
        if units <= limit - CUT_MARGIN {
            margin = at;
        } else if js::is_space(c) {
            space = Some(at);
        }
        units += c.len_utf16();
        if units > limit {
            return &text[..space.unwrap_or(margin)];
        }
    }
    text
}

/// `redact` with the known values and the home turned into patterns once, for many texts. It has no Debug: it holds
/// the keys.
pub struct Redactor {
    known: Masker,
    home: Option<Regex>,
}

impl Redactor {
    pub fn new(known: &[impl AsRef<str>], home: Option<&str>) -> Self {
        Self { known: Masker::new(known, true), home: home.and_then(home_pattern) }
    }

    pub fn redact(&self, text: &str) -> String {
        // the known values first, on the whole text (one linear pass), so the cut never splits one, even over several lines
        let masked = self.known.mask(text);
        let mut out = cut_before_rules(&masked).to_owned();
        let homes = self.home.iter().chain([&*ANY_HOME]).map(|home| (home, &Shown::As("~")));
        for (pattern, shown) in homes.chain(RULES.iter().map(|(pattern, shown)| (pattern, shown))) {
            let replaced = match shown {
                Shown::As(template) => pattern.try_replacen(&out, 0, *template),
                Shown::Judged(judge) => pattern.try_replacen(&out, 0, judge),
            };
            match replaced {
                Ok(Cow::Owned(next)) => out = next,
                Ok(Cow::Borrowed(_)) => {}
                // a rule that gives up has not looked everywhere: nothing of the text may show
                Err(_) => return MASK.to_owned(),
            }
        }
        if js::len(&out) > MAX_LOG_TEXT { format!("{}…", js::slice(&out, 0, MAX_LOG_TEXT)) } else { out }
    }
}

/// `text` with every value of `known` and every key-like run replaced by MASK, the home folder (`home`, and any user's
/// home folder) by "~", cut to MAX_LOG_TEXT.
pub fn redact(text: &str, known: &[impl AsRef<str>], home: Option<&str>) -> String {
    Redactor::new(known, home).redact(text)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::js;
    use super::*;

    /// masks every shape of key, keeping what surrounds it
    #[test]
    fn masks_every_shape_of_key() {
        let cases = [
            ("a known value of any shape", "login failed for hunter2!", "hunter2"),
            ("a key in an address", "GET http://127.0.0.1:4848/pair?secret=abc123def&next=/", "abc123def"),
            ("a token in an address", "https://example.com/cb?code=1&access_token=zzTop42", "zzTop42"),
            ("a password in an address", "https://example.com/?password=pa55word", "pa55word"),
            ("an api_key in an address", "https://example.com/?api_key=k9k9k9", "k9k9k9"),
            ("the MCP address", "fetch http://127.0.0.1:4848/mcp/3f1c-session/qwerty-key failed", "qwerty-key"),
            ("the external MCP address", "http://127.0.0.1:4848/mcp/external/abcd_efgh", "abcd_efgh"),
            ("the os-secret address", "POST /secrets/sess-1/deadbeefkey/get refused", "deadbeefkey"),
            ("the browser address", "ws://127.0.0.1:4848/browser/sess-1/cdp/cdpkey77/lane/1/devtools", "cdpkey77"),
            ("a Bearer header", "Authorization: Bearer abc.def.ghi-123", "abc.def.ghi-123"),
            ("a Basic credential", "sent Basic dXNlcjpwYXNz to the proxy", "dXNlcjpwYXNz"),
            ("an Anthropic key", "invalid x sk-ant-api03-AbCdEf0123456789xyz", "sk-ant-api03-AbCdEf0123456789xyz"),
            ("an OpenAI key", "key sk-proj-ABCDEFGH12345678 rejected", "sk-proj-ABCDEFGH12345678"),
            ("a GitHub token", "remote: ghp_ABCDEFGHIJKLMNOPQRSTuvwxyz0123 denied", "ghp_ABCDEFGHIJKLMNOPQRSTuvwxyz0123"),
            ("a GitHub fine-grained token", "github_pat_11ABCDEFG0abcdefghij_klmnop", "github_pat_11ABCDEFG0abcdefghij_klmnop"),
            ("a Telegram bot token", "POST https://api.telegram.org/bot123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw/sendMessage", "123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"),
            ("an AWS key", "using AKIAIOSFODNN7EXAMPLE", "AKIAIOSFODNN7EXAMPLE"),
            ("a JWT", "jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl ok", "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl"),
            ("a long hex", "key 0123456789abcdef0123456789abcdef", "0123456789abcdef0123456789abcdef"),
            ("a long base64url run", "secret is Zm9vYmFyQmF6UXV4MTIzNDU2Nzg5MGFiY2RlZmdoaWpr here", "Zm9vYmFyQmF6UXV4MTIzNDU2Nzg5MGFiY2RlZmdoaWpr"),
            ("an environment assignment", "spawn env GITHUB_TOKEN=tok3n MY_PASSWORD=p4ss", "tok3n"),
            ("an environment password", "spawn env MY_PASSWORD=p4ss", "p4ss"),
            ("a cookie header", "Cookie: office=abc; other=def", "office=abc"),
            ("a password in a URL", "cannot reach https://bob:s3cr3t@example.com/x", "s3cr3t"),
        ];
        for (name, text, secret) in cases {
            let shown = redact(text, &["hunter2"], None);
            assert!(!shown.contains(secret), "{name}: {shown}");
            assert!(shown.contains(MASK), "{name}: {shown}");
        }
    }

    /// The exact text the TypeScript gives, so that the two read the same.
    #[test]
    fn keeps_what_surrounds_a_key_exactly() {
        for (text, shown) in [
            ("-----BEGIN RSA PRIVATE KEY-----\nMIIabc\n-----END RSA PRIVATE KEY----- after", "••• after"),
            ("Proxy-Authorization: x y\r\nnext", "Proxy-Authorization: •••\r\nnext"),
            ("Token abcdefghij and Basic settings", "Token abcdefghij and Basic settings"),
            ("Token abcDefghij", "Token •••"),
            (r#"{"access_token": "abc def", "author": "me"}"#, r#"{"access_token": "•••", "author": "me"}"#),
            (r#"password="hunter 2" auth=1;pwd='x'"#, r#"password="••• 2" auth=•••;pwd='x'"#),
            ("xoxb-1234567890-abc and ASIA0123456789ABCDEF", "••• and •••"),
            ("x1234567:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw", "x•••"),
        ] {
            assert_eq!(redact(text, &[] as &[&str], None), shown, "{text}");
        }
    }

    /// leaves an ordinary error as it is
    #[test]
    fn leaves_an_ordinary_error() {
        for text in [
            "read ECONNRESET",
            "ECONNRESET: impossible de supprimer le dossier, réessaie dans un instant.",
            "Le journal de la session « Morgane » ne s’écrit plus : EPERM, operation not permitted",
            "cannot remove ./node_modules/.vite/deps: EBUSY",
            "session 0ec782ba-8f67-4561-96bc-bc7647995949 is not found",
            "webhooks port 4849 listen EADDRINUSE: address already in use 127.0.0.1:4849",
            "the branch feat/settings-log-viewer cannot merge into main",
            "Invalid token provided, basic settings kept, author=Morgane",
        ] {
            assert_eq!(redact(text, &[] as &[&str], None), text);
        }
    }

    /// writes the home folder as ~, with either slash and in any case on Windows
    #[test]
    fn writes_the_home_folder_as_a_tilde() {
        let at = |text, home| redact(text, &[] as &[&str], Some(home));
        assert_eq!(at("EPERM rmdir C:\\Users\\Alice\\project\\dist", "C:\\Users\\Alice"), "EPERM rmdir ~\\project\\dist");
        assert_eq!(at("open c:/users/alice/project", "C:\\Users\\Alice"), "open ~/project");
        assert_eq!(at("ENOENT /srv/me/notes.md", "/srv/me"), "ENOENT ~/notes.md");
        assert_eq!(at("ENOENT /srv/meta/notes.md", "/srv/me"), "ENOENT /srv/meta/notes.md");
    }

    /// writes any user’s home folder as ~, even without being told it
    #[test]
    fn writes_any_home_folder_as_a_tilde() {
        let shown = |text| redact(text, &[] as &[&str], None);
        assert_eq!(shown("ENOENT: no such file '/Users/alice/Journal/a.md'"), "ENOENT: no such file '~/Journal/a.md'");
        assert_eq!(shown("rmdir /home/bob/work failed"), "rmdir ~/work failed");
        assert_eq!(shown("http://example.com/home/page"), "http://example.com/home/page");
    }

    /// cuts a very long text
    #[test]
    fn cuts_a_very_long_text() {
        let shown = redact(&"a ".repeat(MAX_LOG_TEXT), &[] as &[&str], None);
        assert!(js::len(&shown) <= MAX_LOG_TEXT + 1);
        assert!(shown.ends_with('…'));
    }

    /// masks a known value however it is written
    #[test]
    fn masks_a_known_value_however_it_is_written() {
        let key = "p@ss wörd\"/+";
        let cases = [
            ("URL-encoded", "GET /?q=p%40ss%20w%C3%B6rd%22%2F%2B failed".to_owned()),
            ("JSON-escaped", format!("body {{\"value\":{}}} refused", serde_json::to_string(key).expect("a text"))),
            ("base64", format!("header {} refused", base64_of(key))),
            ("base64url", format!("path /x/{} refused", base64_of(key).replace('+', "-").replace('/', "_"))),
        ];
        for (name, text) in cases {
            let shown = redact(&text, &[key], None);
            assert!(shown.contains(MASK), "{name}: {shown}");
            assert!(!shown.contains("ss"), "{name}: {shown}");
        }
    }

    /// masks a short known value only standing alone, and never a single character
    #[test]
    fn masks_a_short_value_standing_alone() {
        assert_eq!(redact("pin x7q refused", &["x7q"], None), format!("pin {MASK} refused"));
        assert_eq!(redact("the prefix7queue stays", &["x7q"], None), "the prefix7queue stays");
        assert_eq!(redact("a b c", &["a"], None), "a b c");
    }

    /// never splits a known key when a very long text is cut
    #[test]
    fn never_splits_a_known_key() {
        let key = "longsecretvalue1234";
        // each key shrinks to MASK, so what follows the first cut still shows; the cut falls inside a key
        let text = format!(". . . . .{}", format!(" {key}").repeat(400));
        let shown = redact(&text, &[key], None);
        assert_eq!(shown.replace(MASK, "").replace(js::is_space, "").replace('.', ""), "", "{shown}");
    }

    /// never splits a known key of several lines when a very long text is cut
    #[test]
    fn never_splits_a_known_key_of_several_lines() {
        let key = "AAAAkeyline1\nBBBBkeyline2\nCCCCkeyline3";
        let shown = redact(&format!(" {key}").repeat(200), &[key], None);
        assert_eq!(shown.replace(MASK, "").replace(js::is_space, ""), "", "{shown}");
    }

    /// leaves a 2 or 3 character key in a toast on screen, and masks it in the logs
    #[test]
    fn leaves_a_short_key_in_a_toast() {
        assert_eq!(mask_known("Started dev server", &["dev"], false), "Started dev server");
        assert_eq!(mask_known("refused long-key-1", &["long-key-1"], false), format!("refused {MASK}"));
        assert_eq!(redact("Started dev server", &["dev"], None), format!("Started {MASK} server"));
    }

    /// stays fast on a huge text made to backtrack
    #[test]
    fn stays_fast_on_a_text_made_to_backtrack() {
        let none = Redactor::new(&[] as &[&str], None);
        for unit in ["a-", "\"token"] {
            let text = unit.repeat(50_000);
            let start = Instant::now();
            none.redact(&text);
            let spent = start.elapsed().as_millis();
            // under 50 ms on a quiet machine, seconds when the text is not cut before the rules
            assert!(spent < 1000, "{unit}: {spent} ms");
        }
    }

    #[test]
    fn masks_a_megabyte_line_without_a_key_quickly() {
        let known = ["hunter2-long-value", "sk-ant-api03-AbCdEf0123456789xyz", "dev"];
        let redactor = Redactor::new(&known, Some("/Users/alice"));
        for line in ["a".repeat(1 << 20), "a line of log, nothing secret in it. ".repeat(1 << 15), "é".repeat(1 << 19)] {
            // the best of three, and a limit far over the 25 ms it takes: a busy machine slows every run, at times by
            // several times. With the rules run on the whole line, the accented one takes seconds.
            let spent = (0..3).map(|_| {
                let start = Instant::now();
                redactor.redact(&line);
                start.elapsed().as_millis()
            });
            let spent = spent.min().expect("three runs");
            assert!(spent < 500, "{spent} ms");
        }
    }

    #[test]
    fn hides_the_whole_text_rather_than_showing_it_half_read() {
        // the worst case of the assignment rules: every "key" is tried as the name's middle
        let shown = redact(&format!("{} token=abc123", "key".repeat(1300)), &[] as &[&str], None);
        assert!(!shown.contains("abc123"), "{shown}");
    }

    #[test]
    fn writes_base64_as_btoa_does() {
        // node -e 'for (const v of ["", "f", "fo", "foo", "p@ss wörd\\"/+"]) console.log(Buffer.from(v).toString("base64"))'
        for (value, written) in [("", ""), ("f", "Zg"), ("fo", "Zm8"), ("foo", "Zm9v"), ("p@ss wörd\"/+", "cEBzcyB3w7ZyZCIvKw")] {
            assert_eq!(base64_of(value), written, "{value}");
        }
    }
}
