//! What Settings > Logs may show of an error or a toast (shared/redact.ts): the keys it might carry masked, the user's
//! home folder as "~", and no longer than MAX_LOG_TEXT. The server runs it before keeping a line, with the values it
//! knows to be secret.

pub use shared::lists::redact::*;

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::rules::js;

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
            ("a Discord bot token", "refused MMMMMMMMMMMMMMMMMMMMMMMMMM.Gabcde.xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx", "Gabcde.xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"),
            ("a Slack app token", "refused xapp-1-A0123-456-abcdef", "xapp-1-A0123-456-abcdef"),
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
            ("base64", "header cEBzcyB3w7ZyZCIvKw refused".to_owned()),
            ("base64url", "path /x/cEBzcyB3w7ZyZCIvKw refused".to_owned()),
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
            assert_eq!(writings_of(value)[3], written, "{value}");
        }
    }
}
